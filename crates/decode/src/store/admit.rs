//! How a store takes what a decoder emits: an item at a time, with the parts built
//! inside it, all held to the schema and to what the item holds so far before any of it is recorded.

use super::{Closed, Field, Item, Open, Refused, Store, hands_over, meets};
use crate::{
    contract::{self, Batch, Giving, Held, ItemRec, Val, Why},
    output::{Cut, Element, FieldId, Id, MAX_LINKS, Observation, Ref, Span, Status, Tick, Value},
    schema::{ElementType, FieldType, KindDecl, MAX_SEQUENCES, Mismatch, Resolved, Schema},
};
use foldhash::HashMap;
use std::collections::VecDeque;

/// Why the host refused an item.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ItemFault {
    #[error("{0}")]
    Schema(#[from] Mismatch),
    #[error("{0}")]
    Lifecycle(#[from] Refused),
    #[error("its anchor is before its start")]
    AnchorBeforeStart,
    /// The host numbers a kind's items that share an anchor as they come. This one's decoder went
    /// back to an anchor the kind had before its last.
    #[error("an item of its kind took its anchor before, with others in between")]
    IdTwice,
}

/// The ids a run gave whose anchors aren't behind its start frontier, by kind and in order. An
/// older one can't come again: its item would start too late.
#[derive(Clone, Debug, Default)]
pub(crate) struct Seen {
    kinds: Vec<VecDeque<(Tick, u32)>>,
    held: usize,
}

impl Seen {
    /// Takes `id` as given. False where it was before.
    #[inline]
    pub fn see(&mut self, id: Id) -> bool {
        let k = usize::from(id.kind.0);
        if self.kinds.len() <= k {
            self.kinds.resize_with(k + 1, VecDeque::new);
        }
        let (ids, new) = (&mut self.kinds[k], (id.anchor, id.disc));
        // Nearly every kind's come in order.
        match ids.back() {
            Some(&last) if last >= new => match ids.binary_search(&new) {
                Ok(_) => return false,
                Err(at) => ids.insert(at, new),
            },
            _ => ids.push_back(new),
        }
        self.held += 1;
        true
    }

    pub fn forget(&mut self, frontier: Tick) {
        for ids in &mut self.kinds {
            while ids.front().is_some_and(|&(anchor, _)| anchor < frontier) {
                ids.pop_front();
                self.held -= 1;
            }
        }
    }

    pub fn len(&self) -> usize {
        self.held
    }

    /// Those it holds, by anchor.
    #[cfg(feature = "record")]
    pub fn ids(&self) -> Vec<Id> {
        let kinds = self.kinds.iter().zip(0..);
        let mut ids: Vec<Id> = kinds
            .flat_map(|(ids, kind)| {
                let kind = crate::KindId(kind);
                ids.iter()
                    .map(move |&(anchor, disc)| Id { anchor, kind, disc })
            })
            .collect();
        ids.sort_unstable();
        ids
    }
}

/// An item as it is checked, with the parts built inside it before it: room kept between batches.
#[derive(Clone, Debug, Default)]
pub(super) struct Checked {
    /// The item last.
    items: Vec<Made>,
    parts: Vec<Parts>,
}

/// An item as a batch leaves it, and what the batch gave it.
#[derive(Clone, Debug)]
struct Made {
    open: Open,
    elements: usize,
    spanned: usize,
    /// Whether a field given it says it isn't known.
    unknown: bool,
}

/// What the parts built inside an item ask of it: they come before it does.
#[derive(Clone, Copy, Debug)]
struct Parts {
    of: Id,
    start: Tick,
    end: Tick,
    open: u32,
}

impl Made {
    fn new(open: Open) -> Self {
        Self {
            open,
            elements: 0,
            spanned: 0,
            unknown: false,
        }
    }

    /// Takes what `r` adds, held to its kind and to what the item has.
    #[inline]
    fn add(&mut self, s: &Schema, to: &Resolved, b: &Batch, r: &ItemRec) -> Result<(), ItemFault> {
        let k = r.id.kind;
        let kind = s.kind(k).ok_or(Mismatch::Kind(k))?;
        let o = &mut self.open;
        for f in r.fields.of(&b.fields) {
            let field = f.field.0;
            let decl =
                (kind.fields.get(usize::from(field))).ok_or(Mismatch::Field { kind: k, field })?;
            match (f.value, &decl.ty) {
                (Held::Unknown(why, needs), _) => {
                    self.unknown = true;
                    if usize::from(why.0) >= s.reasons.len() {
                        return Err(Mismatch::Reason(why.0).into());
                    }
                    if let Some(n) = needs.filter(|n| usize::from(n.0) >= s.needs.len()) {
                        return Err(Mismatch::Need(n.0).into());
                    }
                }
                (value, ty) if !fits(value, ty) => {
                    return Err(Mismatch::Type { kind: k, field }.into());
                }
                (Held::Bits { bits, .. }, _) if bits % 8 != 0 => {
                    let Val::Bits(bytes, _) = b.value(f.value) else {
                        continue;
                    };
                    if bytes.last().is_some_and(|last| last >> (bits % 8) != 0) {
                        return Err(Refused::Padding.into());
                    }
                }
                _ => {}
            }
            if (matches!(f.value, Held::Phase) || f.driver.is_some()) && f.span.is_none() {
                return Err(Mismatch::Unspanned { kind: k, field }.into());
            }
            if let Some(role) = f.driver.filter(|d| usize::from(d.0) >= s.roles.len()) {
                return Err(Mismatch::Role(role.0).into());
            }
            // A kind declares at most `MAX_FIELDS`, 32: a bit for each.
            let bit = 1u32 << field;
            if o.fields & bit != 0 {
                return Err(Refused::FieldTwice.into());
            }
            o.fields |= bit;
            if let Some(span) = f.span {
                o.over(span)?;
                self.spanned += 1;
            }
        }
        for q in r.seqs.of(&b.seqs) {
            let seq = q.seq.0;
            let decl = (kind.sequences.get(usize::from(seq)))
                .ok_or(Mismatch::Sequence { kind: k, seq })?;
            let most = match &decl.element {
                ElementType::Bit => 1,
                ElementType::Name(names) => names.len().saturating_sub(1),
            };
            let elements = q.elements.of(&b.elements);
            let (mut start, mut end, mut value) = (Tick::MAX, Tick::MIN, 0);
            let mut backwards = false;
            for e in elements {
                start = start.min(e.cell.start);
                end = end.max(e.cell.end);
                value = value.max(e.value);
                backwards |= e.cell.end < e.cell.start;
            }
            if backwards {
                return Err(Refused::EndBeforeStart.into());
            }
            if usize::from(value) > most {
                return Err(Mismatch::Element {
                    kind: k,
                    seq,
                    value,
                }
                .into());
            }
            if !elements.is_empty() {
                o.over(Span { start, end })?;
            }
            self.elements += elements.len();
            let n = &mut o.next[usize::from(seq)];
            *n = (n.checked_add(elements.len() as u32)).ok_or(Refused::SequenceTooLong)?;
        }
        let links = r.links.of(&b.links);
        o.links += links.len();
        if o.links > MAX_LINKS {
            return Err(Refused::TooManyLinks.into());
        }
        for &(link, other) in links {
            let targets = to.link(k, link).ok_or(Mismatch::Link {
                kind: k,
                link: link.0,
            })?;
            let target = match other {
                Ref::Own(id) => (false, id.kind),
                Ref::Upstream(id) => (true, id.kind),
            };
            if !targets.contains(&target) {
                return Err(Mismatch::LinkTarget {
                    kind: k,
                    link: link.0,
                    to: other,
                }
                .into());
            }
        }
        Ok(())
    }
}

impl Open {
    #[inline]
    fn over(&mut self, span: Span) -> Result<(), Refused> {
        if span.start < self.start {
            return Err(Refused::BeforeStart);
        }
        if span.end < span.start {
            return Err(Refused::EndBeforeStart);
        }
        self.latest = self.latest.max(span.end);
        Ok(())
    }

    fn close(&self, s: &Schema, end: Tick, status: Status) -> Result<(), ItemFault> {
        if let Status::Incomplete(cause) = status
            && usize::from(cause.0) >= s.causes.len()
        {
            return Err(Mismatch::Cause(cause.0).into());
        }
        if end < self.start {
            return Err(Refused::EndBeforeStart.into());
        }
        if self.latest > end {
            return Err(Refused::PastEnd.into());
        }
        if self.children > 0 {
            return Err(Refused::ChildOpen.into());
        }
        Ok(())
    }
}

#[inline]
fn fits(value: Held, ty: &FieldType) -> bool {
    match (value, ty) {
        (Held::Phase, FieldType::Phase) | (Held::Bool(_), FieldType::Bool) => true,
        (Held::Word(v), &FieldType::Word { bits }) => bits >= 64 || v >> bits == 0,
        (Held::Name(n), FieldType::Name(names)) => usize::from(n) < names.len(),
        (Held::Text { len, .. }, FieldType::Text { max }) => len as usize <= *max,
        (Held::Bits { bits, .. }, FieldType::Bits { max }) => bits <= *max,
        _ => false,
    }
}

/// Holds `item`, read back from a record, to its schema and to its own bounds as one a decoder
/// gives is, but for whether its parent is there.
#[cfg(feature = "record")]
pub(crate) fn holds(s: &Schema, to: &Resolved, item: &Item) -> Result<(), ItemFault> {
    let k = item.id.kind;
    let kind = s.kind(k).ok_or(Mismatch::Kind(k))?;
    if item.id.anchor < item.start {
        return Err(ItemFault::AnchorBeforeStart);
    }
    if let Some(p) = item.parent.filter(|p| !to.parent(k, p.kind)) {
        let parent = p.kind;
        return Err(Mismatch::Parent { kind: k, parent }.into());
    }
    let (mut b, mut ids) = (Batch::default(), Default::default());
    let _ = Giving::new(&mut b, &mut ids).frame(item.start, Tick::MIN, |out| {
        out.again(item.id);
        None
    });
    let fields = (item.fields.iter()).map(|f| (f.field, Val::from(&f.value), f.span, f.driver));
    b.put_back(0, fields, &item.links);
    let mut r = b.items[0];
    (r.fields, r.links) = r.earlier;
    let mut made = Made::new(Open::new(item.start, None));
    made.add(s, to, &b, &r)?;
    // A word is as wide as its field, and a bit string has as many bytes as its bits fill.
    let spelt = |f: &&Field| value(Val::from(&f.value), kind, f.field) != f.value;
    if let Some(f) = item.fields.iter().find(spelt) {
        let field = f.field.0;
        return Err(Mismatch::Type { kind: k, field }.into());
    }
    match (item.end, item.status) {
        (Some(end), Some(status)) => made.open.close(s, end, status),
        _ => Ok(()),
    }
}

impl Store {
    /// Takes what `f` emits as a host's store takes what a decoder does: each item held to
    /// `schema`, whose links may name the kinds of `upstream`, and closed, kept only where it meets
    /// a span kept. For a store that a program fills by itself. What came before the first item
    /// refused stays.
    pub fn fill(
        &mut self,
        schema: &Schema,
        upstream: Option<&Schema>,
        f: impl FnOnce(&mut contract::Out<'_>),
    ) -> Result<(), String> {
        let to = schema.resolve(upstream, usize::MAX);
        let to = to.map_err(|e| e.to_string())?;
        let (mut b, mut ids, mut seen) = <(Batch, _, Seen)>::default();
        let given = Giving::new(&mut b, &mut ids).frame(0, Tick::MIN, |out| {
            f(out);
            None
        });
        given.map_err(|e| e.why.to_string())?;
        if let Some(r) = (b.items.iter()).find(|r| r.opens && self.items.contains_key(&r.id)) {
            return Err(format!("{:?} is there already", r.id));
        }
        match self.admit(schema, &to, &mut b, &mut seen, false) {
            (_, Some((id, why))) => Err(format!("{id:?}: {why}")),
            _ => Ok(()),
        }
    }

    /// Admits `b`'s items in order, up to the first that breaks a rule: how many, and which one
    /// that was and why. What the batch leaves out of an item an earlier one opened is put back in
    /// it, and where `whole`, all that earlier ones gave each it closes.
    pub(crate) fn admit(
        &mut self,
        s: &Schema,
        to: &Resolved,
        b: &mut Batch,
        seen: &mut Seen,
        whole: bool,
    ) -> (usize, Option<(Id, ItemFault)>) {
        self.log.start_batch();
        let mut checked = std::mem::take(&mut self.checked);
        let done = self.admit_checked(s, to, b, seen, whole, &mut checked);
        self.checked = checked;
        done
    }

    fn admit_checked(
        &mut self,
        s: &Schema,
        to: &Resolved,
        b: &mut Batch,
        seen: &mut Seen,
        whole: bool,
        checked: &mut Checked,
    ) -> (usize, Option<(Id, ItemFault)>) {
        let mut from = 0;
        while from < b.items.len() {
            // An item's parts come right before it, nested ones before those that hold them.
            let parts = b.items[from..].iter().take_while(|r| r.inside).count();
            let at = from + parts;
            let fits = match b.items.get(at) {
                Some(_) => self.check_item(s, to, b, from..at + 1, seen, checked),
                None => Err((at - 1, Refused::ParentNotOpen.into())),
            };
            if let Err((k, why)) = fits {
                return (from, Some((b.items[k].id, why)));
            }
            for (k, made) in (from..).zip(checked.items.drain(..)) {
                self.take_item(s, b, k, made, whole);
            }
            from = at + 1;
        }
        (from, None)
    }

    /// Checks one item, the last of `places`, and the parts built inside it, the rest.
    #[inline]
    fn check_item(
        &self,
        s: &Schema,
        to: &Resolved,
        b: &Batch,
        places: std::ops::Range<usize>,
        seen: &mut Seen,
        checked: &mut Checked,
    ) -> Result<(), (usize, ItemFault)> {
        let Checked { items, parts } = checked;
        items.clear();
        parts.clear();
        let mut open = self.open.len();
        for k in places {
            let r = &b.items[k];
            self.check_one(s, to, b, r, seen, items, parts)
                .map_err(|why| (k, why))?;
            open += usize::from(r.opens && r.closes.is_none());
            open -= usize::from(!r.opens && r.closes.is_some());
            if open > s.open_at_most {
                let at_most = s.open_at_most;
                return Err((k, Refused::TooManyOpen { open, at_most }.into()));
            }
            debug_assert!(
                r.inside || parts.is_empty(),
                "a part comes before its own item"
            );
        }
        Ok(())
    }

    #[inline]
    #[expect(
        clippy::too_many_arguments,
        reason = "the loop's own, and called from it alone"
    )]
    fn check_one(
        &self,
        s: &Schema,
        to: &Resolved,
        b: &Batch,
        r: &ItemRec,
        seen: &mut Seen,
        items: &mut Vec<Made>,
        parts: &mut Vec<Parts>,
    ) -> Result<(), ItemFault> {
        let open = if r.opens {
            if r.id.anchor < r.start {
                return Err(ItemFault::AnchorBeforeStart);
            }
            if !seen.see(r.id) {
                return Err(ItemFault::IdTwice);
            }
            Open::new(r.start, r.parent)
        } else {
            self.open.get(&r.id).ok_or(Refused::NotOpen)?.clone()
        };
        let made = items.push_mut(Made::new(open));
        made.add(s, to, b, r)?;
        let o = &mut made.open;
        if let Some(p) = parts.pop_if(|p| p.of == r.id) {
            if p.start < o.start {
                return Err(Refused::OutsideParent.into());
            }
            o.latest = o.latest.max(p.end);
            o.children = o.children.saturating_add(p.open);
        }
        if let Some((end, status, _)) = r.closes {
            o.close(s, end, status)?;
        }
        let Some(p) = r.parent.filter(|_| r.opens) else {
            return Ok(());
        };
        let (kind, parent) = (r.id.kind, p.kind);
        if !to.parent(kind, parent) {
            return Err(Mismatch::Parent { kind, parent }.into());
        }
        if !r.inside {
            let p = self.open.get(&p).ok_or(Refused::ParentNotOpen)?;
            return match o.start < p.start {
                true => Err(Refused::OutsideParent.into()),
                false => Ok(()),
            };
        }
        let end = r.closes.map_or(o.start, |(end, ..)| end);
        let open = u32::from(r.closes.is_none());
        match parts.last_mut().filter(|x| x.of == p) {
            Some(x) => {
                x.start = x.start.min(o.start);
                x.end = x.end.max(end);
                x.open += open;
            }
            None => parts.push(Parts {
                of: p,
                start: o.start,
                end,
                open,
            }),
        }
        Ok(())
    }

    /// Records item `k` of `b`, which that leaves as `made`.
    #[inline]
    fn take_item(&mut self, s: &Schema, b: &mut Batch, k: usize, made: Made, whole: bool) {
        let r = b.items[k];
        let o = &made.open;
        (b.items[k].start, b.items[k].parent) = (o.start, o.parent);
        let seqs = &mut b.seqs[r.seqs.places()];
        if !seqs.is_empty() {
            let had = (!r.opens).then(|| self.open.get(&r.id)).flatten();
            let mut had = had.map_or([0; MAX_SEQUENCES], |was| was.next);
            for q in seqs {
                let n = &mut had[usize::from(q.seq.0)];
                q.offset = *n;
                *n += q.elements.places().len() as u32;
            }
        }
        if whole
            && !r.opens
            && r.closes.is_some()
            && let Some(item) = self.items.get(&r.id)
        {
            // Who drives a field is no input of a decoder's.
            let fields = item.fields.iter();
            let fields = fields.map(|f| (f.field, Val::from(&f.value), f.span, None));
            b.put_back(k, fields, &item.links);
        }
        if let Some(kind) = s.kind(r.id.kind) {
            self.record_item(kind, b, &r, &made);
        }
        // Parts built inside an item are counted in it already.
        if let Some(p) = o.parent.filter(|_| !r.inside)
            && let Some(p) = self.open.get_mut(&p)
        {
            match r.closes {
                Some((end, ..)) => {
                    p.latest = p.latest.max(end);
                    p.children = p.children.saturating_sub(u32::from(!r.opens));
                }
                None => p.children = p.children.saturating_add(u32::from(r.opens)),
            }
        }
        match r.closes {
            Some(_) if r.opens => {}
            Some(_) => drop(self.open.remove(&r.id)),
            None => drop(self.open.insert(r.id, made.open)),
        }
        self.counts.peak_open = self.counts.peak_open.max(self.open.len());
    }

    /// Counts a checked item, and keeps it while it's open, where a view wants it, and where it ends
    /// past the input its chain has taken.
    #[inline]
    fn record_item(&mut self, kind: &KindDecl, b: &Batch, r: &ItemRec, made: &Made) {
        let o = &made.open;
        self.log.touch(r.id);
        let fields = r.fields.of(&b.fields);
        let (seqs, links) = (r.seqs.of(&b.seqs), r.links.of(&b.links).len());
        let c = &mut self.counts;
        c.opens += u64::from(r.opens);
        c.sets += fields.len() as u64;
        c.spanned_sets += made.spanned as u64;
        c.extends += seqs.len() as u64;
        c.elements += made.elements as u64;
        c.links += links as u64;
        c.closes += u64::from(r.closes.is_some());
        c.incomplete += u64::from(matches!(r.closes, Some((_, Status::Incomplete(_), _))));
        c.ops += (fields.len() + seqs.len() + links) as u64
            + u64::from(r.opens)
            + u64::from(r.closes.is_some());

        let (mut keep, mut handed) = (true, false);
        if let Some((end, ..)) = r.closes {
            keep = self.keep.iter().any(|s| meets(o.start, end, s));
            if !keep && self.passed.is_some_and(|p| end > p) {
                self.ahead.insert((end, r.id));
                keep = true;
            }
            handed = self.handed.is_some() && hands_over(self.handed_kinds.as_deref(), r.id.kind);
        }
        if r.opens
            && !keep
            && !handed
            && let Some((end, status, cut)) = r.closes
        {
            // Nothing holds it: the tally alone hears of it.
            if let Some(tally) = &mut self.tally {
                tally.push(Closed {
                    id: r.id,
                    start: o.start,
                    end,
                    cut: cut.map(cut_of),
                    status,
                    unknown: made.unknown,
                    parent: o.parent,
                });
            }
            return;
        }
        let held = match r.opens {
            true => None,
            false => self.items.remove(&r.id),
        };
        let mut item = held.unwrap_or_else(|| Item::new(r.id, o.start));
        item.parent = o.parent;
        self.add_to(&mut item, kind, b, r);
        if let Some(tally) = &mut self.tally {
            tally.extend(Closed::of(&item));
        }
        let to = self.handed.as_mut().filter(|_| handed);
        match (to, keep) {
            (Some(to), true) => to.push(item.clone()),
            (Some(to), false) => return to.push(item),
            (None, true) => {}
            (None, false) => return,
        }
        self.items.insert(r.id, item);
    }

    /// Adds to `item` what `r` gives it, but for the elements no view keeps.
    fn add_to(&self, item: &mut Item, kind: &KindDecl, b: &Batch, r: &ItemRec) {
        let fields = r.fields.of(&b.fields);
        item.fields.reserve_exact(fields.len());
        item.fields.extend(fields.iter().map(|f| Field {
            field: f.field,
            value: value(b.value(f.value), kind, f.field),
            span: f.span,
            driver: f.driver,
        }));
        item.links.extend(r.links.of(&b.links));
        let seqs = r.seqs.of(&b.seqs).iter();
        for q in seqs.filter(|_| !self.keep.is_empty()) {
            let elements = q.elements.of(&b.elements);
            let kept = (elements.iter())
                .filter(|e| (self.keep.iter()).any(|s| meets(e.cell.start, e.cell.end, s)))
                .map(element);
            match item.seqs.iter_mut().find(|(s, _)| *s == q.seq) {
                Some((_, v)) => v.extend(kept),
                None => {
                    // Nearly always all of them.
                    let mut v: Vec<Element> = Vec::with_capacity(elements.len());
                    v.extend(kept);
                    if !v.is_empty() {
                        item.seqs.push((q.seq, v));
                    }
                }
            }
        }
        if let Some((end, status, cut)) = r.closes {
            (item.end, item.status, item.cut) = (Some(end), Some(status), cut.map(cut_of));
        }
    }

    /// Fills `b` with the end of every item open, cut where the input is, parts before what holds
    /// them.
    pub(crate) fn close_rest(&self, cut: contract::Cut, b: &mut Batch) {
        b.clear();
        let mut rest: Vec<(usize, Id)> = (self.open.iter())
            .map(|(id, o)| {
                let up = |p: &Id| self.open.get(p)?.parent;
                (std::iter::successors(o.parent, up).count(), *id)
            })
            .collect();
        rest.sort_unstable_by_key(|&(depth, id)| (std::cmp::Reverse(depth), id));
        // What holds a part ends no sooner than the part.
        let mut ends: HashMap<Id, Tick> = HashMap::default();
        let mut ids = Default::default();
        let _ = Giving::new(b, &mut ids).frame(cut.at, Tick::MIN, |out| {
            for (_, id) in rest {
                let o = &self.open[&id];
                let end = (ends.get(&id).copied().unwrap_or(cut.at)).max(o.latest);
                if let Some(p) = o.parent {
                    let to = ends.entry(p).or_insert(end);
                    *to = end.max(*to);
                }
                out.again(id).cut(end, Status::Complete, cut.why);
            }
            None
        });
    }
}

/// A cut as an item holds it.
fn cut_of(why: Why) -> Cut {
    match why {
        Why::Gap => Cut::Gap,
        Why::RecordingEnd => Cut::RecordingEnd,
        Why::TooDense => Cut::TooDense,
    }
}

fn element(e: &contract::Element) -> Element {
    Element::new(e.value, Observation::Wire(e.at), e.cell)
}

/// `v` as field `field` of `kind` holds it.
pub(crate) fn value(v: Val<'_>, kind: &KindDecl, field: FieldId) -> Value {
    match v {
        Val::Phase => Value::Phase,
        Val::Bool(b) => Value::Bool(b),
        Val::Word(value) => {
            let bits = match kind.fields.get(usize::from(field.0)).map(|f| &f.ty) {
                Some(&FieldType::Word { bits }) => bits,
                _ => 64,
            };
            Value::Word { value, bits }
        }
        Val::Name(n) => Value::Name(n),
        Val::Text(t) => Value::Text(t.to_owned()),
        Val::Bits(bytes, bits) => Value::Bits {
            bytes: bytes.into(),
            bits,
        },
        Val::Unknown(reason, needs) => Value::Unknown { reason, needs },
    }
}

/// A held value as a decoder gives it.
impl<'a> From<&'a Value> for Val<'a> {
    fn from(v: &'a Value) -> Self {
        match v {
            Value::Phase => Val::Phase,
            &Value::Bool(b) => Val::Bool(b),
            &Value::Word { value, .. } => Val::Word(value),
            &Value::Name(n) => Val::Name(n),
            Value::Text(t) => Val::Text(t),
            Value::Bits { bytes, bits } => Val::Bits(bytes, *bits),
            &Value::Unknown { reason, needs } => Val::Unknown(reason, needs),
        }
    }
}
