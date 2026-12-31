//! What the side panel reads of one analysis's store, kept as the store changes: its ids in order,
//! by kind and holding a condition, the links its items hold to the analysis it is stacked on, by
//! the item read, and the text of each kind joined into lines. Each frame it takes in the ids the store's log
//! says changed. A store it has not read, or one whose log no longer reaches back to where it
//! read, it reads `READ_AT_MOST` ids a frame, so no frame's work grows with the store.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::Bound::{Excluded, Included, Unbounded};
use std::ops::Range;

use escapement_tickwave_decode::{
    FieldId, Id, Item, KindId, LinkId, Ref, Revision, Schema, Store, Tick, Value,
};
use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_words::tr_n;
use indexset::BTreeSet as Ranked;

use crate::{condition, doubted};

/// The most ids the panel reads from its stores in a frame, taking in changes or reading a store
/// in full, shared between its analyses: a millisecond's work or less where an id costs 100 to
/// 200 ns, as one does here.
pub const READ_AT_MOST: usize = 1 << 12;

/// The most characters a line of text holds before it wraps.
pub const LINE_AT_MOST: usize = 120;

/// The most items that read an item `Found` lists; the rest are counted.
const READERS_AT_MOST: usize = 32;

/// Before every id.
const FIRST: Id = Id::new(KindId(0), Tick::MIN);

/// A line of text: where it starts, the item and the byte in it its first character came from,
/// each character with its item, and which of those items' text is in doubt (`doubted`), in order.
#[derive(Clone, Debug)]
pub struct Line {
    pub start: Tick,
    pub at: (Id, usize),
    pub text: String,
    pub from: Vec<Id>,
    pub doubted: Vec<Id>,
}

/// `lines` as rows of at most `columns` characters, as a panel that wide shows them: each row's
/// line, by its place, and which of the line's characters it starts with. An empty line has a row
/// too.
pub fn wrapped(lines: &[Line], columns: usize) -> Vec<(usize, usize)> {
    let columns = columns.max(1);
    let rows = |(k, l): (usize, &Line)| {
        let n = l.from.len().div_ceil(columns).max(1);
        (0..n).map(move |row| (k, row * columns))
    };
    lines.iter().enumerate().flat_map(rows).collect()
}

impl Line {
    /// Whether the text of any item its characters `part` came from is in doubt.
    pub fn doubts(&self, part: Range<usize>) -> bool {
        let part = part.start.min(self.from.len())..part.end.min(self.from.len());
        !self.doubted.is_empty() && self.from[part].iter().any(|id| self.doubted.contains(id))
    }

    /// The items its characters came from, each once in the order they first come, and each
    /// character's item by its place among them.
    pub fn items(&self) -> (Vec<Id>, Vec<usize>) {
        let mut items: Vec<Id> = vec![];
        let from = (self.from.iter())
            .map(|&id| match items.iter().position(|&i| i == id) {
                Some(k) => k,
                None => {
                    items.push(id);
                    items.len() - 1
                }
            })
            .collect();
        (items, from)
    }
}

/// One analysis's store as the panel reads it.
#[derive(Clone, Debug, Default)]
pub struct Index {
    /// The store's revision taken in; None before the first frame.
    seen: Option<Revision>,
    /// The last id read in full; None before the first.
    read_to: Option<Id>,
    /// Every id the store held has been read. Until then a change past `read_to` waits for it.
    read: bool,
    /// Changed ids already read, to take in again.
    pending: VecDeque<Id>,
    all: Ranked<Id>,
    kinds: Vec<Ranked<Id>>,
    marked: Ranked<Id>,
    marked_kinds: Vec<Ranked<Id>>,
    /// How far each kind's closed items reach from their anchors: the most one ends after its
    /// anchor, and the most one starts before it. They only grow.
    reach: Vec<(i128, i128)>,
    /// The items taken in open.
    open: BTreeSet<Id>,
    /// The links its items hold upstream, by the item read: (read, reader, link).
    reads: Ranked<(Id, Id, LinkId)>,
    /// The same by reader, to drop a reader's links when it changes: (reader, link, read).
    readers: Ranked<(Id, LinkId, Id)>,
    /// By kind, the text of those whose schema declares it.
    lines: Vec<Vec<Line>>,
}

impl Index {
    /// The text of its items of kind `kind` joined into lines; none where its schema declares none
    /// (`texts`).
    pub fn lines(&self, kind: KindId) -> &[Line] {
        (self.lines.get(usize::from(kind.0))).map_or(&[], Vec::as_slice)
    }

    /// Whether it holds what its store does, as of this frame's step.
    pub fn current(&self) -> bool {
        self.read && self.pending.is_empty()
    }

    /// Whether it has read its store through once, so that only changes are left to take in.
    pub fn read(&self) -> bool {
        self.read
    }

    /// Takes in what `store` changed since the last step, then reads on: `budget` ids at most,
    /// and returns how many it read. `stacked` where the analysis reads another, whose items its
    /// links name.
    pub fn step(&mut self, store: &Store, schema: &Schema, stacked: bool, budget: usize) -> usize {
        let changed = self.seen.and_then(|s| store.changed_since(s));
        match changed {
            Some(ids) => {
                for &id in ids {
                    if self.read || self.read_to.is_some_and(|r| id <= r) {
                        self.pending.push_back(id);
                    }
                }
            }
            // The first step, another store, or one whose log no longer reaches back.
            None => *self = Index::default(),
        }
        self.seen = Some(store.revision());
        // Taking in more changes than the store holds items costs more than reading it again.
        if self.pending.len() > store.items().len().max(budget) {
            *self = Index {
                seen: self.seen,
                ..Index::default()
            };
        }
        let text: Vec<(KindId, FieldId)> = texts(schema).collect();
        // Of each, the first and the last id taken in.
        let mut joined: Vec<Option<(Id, Id)>> = vec![None; text.len()];
        let mut widen = |id: Id| {
            if let Some(k) = text.iter().position(|(kind, _)| *kind == id.kind) {
                joined[k] = Some(joined[k].map_or((id, id), |(a, b)| (a.min(id), b.max(id))));
            }
        };
        let mut left = budget;
        while left > 0
            && let Some(id) = self.pending.pop_front()
        {
            match store.items().get(&id) {
                Some(item) => self.put(item, stacked, true),
                None => self.forget(id, stacked),
            }
            widen(id);
            left -= 1;
        }
        if !self.read {
            let from = self.read_to.map_or(Unbounded, Excluded);
            for (id, item) in store.items().range((from, Unbounded)).take(left) {
                self.put(item, stacked, false);
                self.read_to = Some(*id);
                widen(*id);
                left -= 1;
            }
            let from = self.read_to.map_or(Unbounded, Excluded);
            self.read = store.items().range((from, Unbounded)).next().is_none();
        }
        for (&of, met) in text.iter().zip(joined) {
            if let Some((first, last)) = met {
                self.join(store, schema, of, first, last);
            }
        }
        budget - left
    }

    /// Takes in `item` as its store holds it now; `again` where it may have been taken in before.
    fn put(&mut self, item: &Item, stacked: bool, again: bool) {
        let id = item.id;
        let k = usize::from(id.kind.0);
        if self.kinds.len() <= k {
            self.kinds.resize_with(k + 1, Ranked::new);
            self.marked_kinds.resize_with(k + 1, Ranked::new);
            self.reach.resize(k + 1, (0, 0));
            self.lines.resize_with(k + 1, Vec::new);
        }
        self.all.insert(id);
        self.kinds[k].insert(id);
        let anchor = i128::from(id.anchor);
        let (back, lead) = &mut self.reach[k];
        *lead = (*lead).max(anchor - i128::from(item.start));
        match item.end {
            Some(end) => {
                *back = (*back).max(i128::from(end) - anchor);
                self.open.remove(&id);
            }
            None => {
                self.open.insert(id);
            }
        }
        if condition(item) {
            self.marked.insert(id);
            self.marked_kinds[k].insert(id);
        } else if again {
            self.marked.remove(&id);
            self.marked_kinds[k].remove(&id);
        }
        if stacked {
            if again {
                self.unlink(id);
            }
            for &(link, r) in &item.links {
                if let Ref::Upstream(read) = r {
                    self.reads.insert((read, id, link));
                    self.readers.insert((id, link, read));
                }
            }
        }
    }

    /// Drops an id its store no longer holds.
    fn forget(&mut self, id: Id, stacked: bool) {
        let k = usize::from(id.kind.0);
        self.all.remove(&id);
        self.marked.remove(&id);
        self.open.remove(&id);
        if let Some(set) = self.kinds.get_mut(k) {
            set.remove(&id);
        }
        if let Some(set) = self.marked_kinds.get_mut(k) {
            set.remove(&id);
        }
        if stacked {
            self.unlink(id);
        }
    }

    fn unlink(&mut self, reader: Id) {
        let held: Vec<(Id, LinkId, Id)> = (self.readers.range((reader, LinkId(0), FIRST)..))
            .take_while(|(r, ..)| *r == reader)
            .copied()
            .collect();
        for (r, link, read) in held {
            self.readers.remove(&(r, link, read));
            self.reads.remove(&(read, r, link));
        }
    }

    /// The items of `id`'s kind just before and after it. Ids order by anchor first, so these are
    /// the nearest in time. None for one not read yet: until it has read up to `id`, an item
    /// between the last read and `id` may be its previous.
    pub fn neighbours(&self, id: Id) -> (Option<Id>, Option<Id>) {
        self.beside(id, |k| k == usize::from(id.kind.0))
    }

    /// The items just before and after `id` among all that its row holds, of whatever kind, as
    /// `neighbours` gives those of its own.
    pub fn in_row(&self, schema: &Schema, id: Id) -> (Option<Id>, Option<Id>) {
        let row = |k: usize| schema.kinds.get(k).map(|kind| kind.row);
        self.beside(id, |k| row(k) == row(usize::from(id.kind.0)))
    }

    /// The items just before and after `id` among those of the kinds `of` holds for.
    fn beside(&self, id: Id, of: impl Fn(usize) -> bool) -> (Option<Id>, Option<Id>) {
        let known = self.read || self.read_to.is_some_and(|r| r >= id);
        let sets = || (self.kinds.iter().enumerate()).filter_map(|(k, set)| of(k).then_some(set));
        let previous = sets().filter_map(|set| set.range(..id).next_back()).max();
        let next = sets().filter_map(|set| set.range((Excluded(id), Unbounded)).next());
        (previous.copied().filter(|_| known), next.min().copied())
    }

    /// The items that read `read`, an item of the analysis this one is stacked on, by the link
    /// they read it by.
    pub fn readers_of(&self, read: Id) -> impl Iterator<Item = (Id, LinkId)> + '_ {
        (self.reads.range((read, FIRST, LinkId(0))..))
            .take_while(move |(r, ..)| *r == read)
            .map(|&(_, reader, link)| (reader, link))
    }

    /// The rows of a list of its items: every kind but `hidden`, all of them or only those
    /// holding a condition.
    pub fn shown<'a>(&'a self, hidden: &'a [KindId], marked: bool) -> Shown<'a> {
        Shown {
            index: self,
            hidden,
            marked,
            met: None,
            part: None,
        }
    }

    /// The items of `store`, as it was last read, that meet `window`, axis ticks `map` places them
    /// on: each that starts before its end and ends after its start, an open one as though it
    /// never ended.
    pub fn meeting(&self, store: &Store, map: &Mapping, window: &Range<i64>) -> Meeting {
        let least = |t: i128| {
            let t = t.clamp(i128::from(Tick::MIN), i128::from(Tick::MAX));
            Id::new(KindId(0), t as Tick)
        };
        let (from, to) = (map.first_at(window.start), map.first_at(window.end));
        let ended = map.first_at(window.start.saturating_add(1));
        let anchors = least(from.into())..least(to.into());
        let mut before: Vec<Id> = self.open.range(..anchors.start).copied().collect();
        let mut after = vec![];
        for (ids, &(back, lead)) in self.kinds.iter().zip(&self.reach) {
            let met = |id: &&Id, meets: fn(&Item, Tick) -> bool, at| {
                store.items().get(id).is_some_and(|i| meets(i, at))
            };
            let ends = |i: &Item, at| i.end.is_some_and(|e| e >= at);
            let near = ids.range(least(i128::from(from) - back)..anchors.start);
            before.extend(near.filter(|id| met(id, ends, ended)));
            let near = ids.range(anchors.end..least(i128::from(to) + lead));
            after.extend(near.filter(|id| met(id, |i, at| i.start < at, to)));
        }
        before.sort_unstable();
        after.sort_unstable();
        Meeting {
            before,
            anchors,
            after,
        }
    }

    /// Joins a kind's text again from the last line starting before `first`, which holds the byte
    /// before `first`'s and so a carriage return that may wait on them, until a line starts past
    /// `last` where one started before: from there the lines are as they were.
    fn join(
        &mut self,
        store: &Store,
        schema: &Schema,
        (kind, field): (KindId, FieldId),
        first: Id,
        last: Id,
    ) {
        let k = usize::from(kind.0);
        // An id forgotten before any of its kind was taken in has no lines.
        let (Some(lines), Some(ids)) = (self.lines.get_mut(k), self.kinds.get(k)) else {
            return;
        };
        let from = lines.partition_point(|l| l.at.0 < first).saturating_sub(1);
        let (start, skip) = match from {
            0 => (FIRST, 0),
            _ => lines[from].at,
        };
        let mut after = lines.split_off(from);
        let aligned =
            |at: (Id, usize)| at.0 > last && after.binary_search_by(|l| l.at.cmp(&at)).is_ok();
        let mut j = Joiner::new(Cow::Borrowed(schema), field);
        // Past its last taken in, the rest are other kinds', or wait to be read.
        let to = ids.last().copied().filter(|to| *to >= start);
        let items = to.map(|to| store.items().range(start..=to));
        let mut resumed = None;
        for (id, item) in items.into_iter().flatten() {
            if id.kind != kind {
                continue;
            }
            let skip = if *id == start { skip } else { 0 };
            if let Some(at) = j.item(item, skip, &aligned) {
                resumed = Some(at);
                break;
            }
        }
        match resumed {
            Some(at) => {
                lines.append(&mut j.lines);
                let k = after.partition_point(|l| l.at < at);
                lines.extend(after.drain(k..));
            }
            None => {
                j.finish();
                lines.append(&mut j.lines);
            }
        }
    }
}

/// Each kind that declares its text, with the field holding it.
fn texts(schema: &Schema) -> impl Iterator<Item = (KindId, FieldId)> {
    (schema.kinds.iter().enumerate()).filter_map(|(k, d)| Some((KindId(k as u16), d.text?)))
}

/// The texts the Text offers of an analysis named `name`, each kind's apart, so that what two lines
/// carried at once doesn't read as one: the kind, and what to call it, which is `name` alone where
/// it's the only one.
pub fn named_texts(name: &str, schema: &Schema) -> Vec<(KindId, String)> {
    let kinds: Vec<KindId> = texts(schema).map(|(k, _)| k).collect();
    let alone = kinds.len() == 1;
    let named = |k: KindId| match alone {
        true => name.to_owned(),
        false => format!("{name}, {}", schema.kinds[usize::from(k.0)].name),
    };
    kinds.into_iter().map(|k| (k, named(k))).collect()
}

/// What to call a file of an analysis's text of kind `kind`, before its ending: its id, and the
/// kind where it has more than one.
pub fn text_file(id: &str, schema: &Schema, kind: KindId) -> String {
    match (texts(schema).nth(1), schema.kinds.get(usize::from(kind.0))) {
        (Some(_), Some(k)) => format!("{id}-{}", k.name),
        _ => id.to_owned(),
    }
}

/// The items that meet a window (`Index::meeting`), in id order: those anchored before it that
/// reach into it, the ids it holds the anchors of, and those anchored past its end that start in
/// it.
#[derive(Clone, Debug)]
pub struct Meeting {
    before: Vec<Id>,
    anchors: Range<Id>,
    after: Vec<Id>,
}

/// Joins the text of one kind's items into lines: a newline ends a line, shown as `\n` with a carriage return
/// before it dropped, and a line wraps at `LINE_AT_MOST` characters.
struct Joiner<'a> {
    schema: Cow<'a, Schema>,
    /// The field holding it.
    field: FieldId,
    lines: Vec<Line>,
    line: Option<Line>,
    /// The most characters of a line.
    most: usize,
    /// A carriage return waiting on the next byte: dropped before a newline, unless its item's
    /// text is in doubt, else shown.
    cr: Option<Byte>,
}

/// Where a byte of text came from: its item, its place in it, the item's start, and whether the
/// item's text is in doubt.
#[derive(Clone, Copy)]
struct Byte {
    id: Id,
    n: usize,
    start: Tick,
    doubted: bool,
}

/// A kind's text joined into the lines `Index::lines` holds, for a reader that keeps no store: it is
/// given each item of the kind in the order of their ids, and gives each line once it ends.
pub struct Lines<'a> {
    kind: KindId,
    joiner: Joiner<'a>,
}

impl<'a> Lines<'a> {
    /// Those of each kind whose text `schema` declares.
    pub fn of(schema: &'a Schema) -> Vec<Self> {
        texts(schema)
            .map(|(kind, field)| Self {
                kind,
                joiner: Joiner::new(Cow::Borrowed(schema), field),
            })
            .collect()
    }

    /// Those of `kind`, which hold on to `schema`: none where that declares it no text.
    pub fn held(schema: &Schema, kind: KindId) -> Option<Lines<'static>> {
        let (kind, field) = texts(schema).find(|(k, _)| *k == kind)?;
        Some(Lines {
            kind,
            joiner: Joiner::new(Cow::Owned(schema.clone()), field),
        })
    }

    /// The kind whose items it takes.
    pub fn kind(&self) -> KindId {
        self.kind
    }

    /// Takes the next item, and gives the lines it ends.
    pub fn push(&mut self, item: &Item) -> Vec<Line> {
        self.joiner.item(item, 0, &|_| false);
        std::mem::take(&mut self.joiner.lines)
    }

    /// Where the line under way starts.
    pub fn under_way(&self) -> Option<Tick> {
        let cr = self.joiner.cr.as_ref().map(|b| b.start);
        self.joiner.line.as_ref().map(|l| l.start).or(cr)
    }

    /// The last line, where the items end inside one.
    pub fn finish(&mut self) -> Vec<Line> {
        self.joiner.finish();
        std::mem::take(&mut self.joiner.lines)
    }
}

/// How wide a silence is that parts what a row says (`said_in_row`), in points: one a reader can see.
pub const SAID_APART: f64 = 24.0;

/// A stretch of a row that says its items' text (`KindDecl::text_in_row`), one box for them all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    /// Its items, by their places in the row.
    pub items: Range<usize>,
    pub text: String,
    /// The item each character of it came from, by its place in the row.
    pub from: Vec<usize>,
}

/// What `row` says as text, where any of its kinds is read as that: its items in the order of their ids,
/// each with where it starts and ends. A stretch ends with its line, at an item that has no text, and
/// where nothing comes for `apart` or longer. No line is wrapped: where it wraps would move with the
/// first item there is.
pub fn said_in_row(schema: &Schema, row: &[(&Item, Range<f64>)], apart: f64) -> Vec<Said> {
    let read_as_text = |k: KindId| schema.kind(k).filter(|d| d.text_in_row)?.text;
    let mut said = Vec::new();
    let mut at = 0;
    while let Some((first, _)) = row.get(at) {
        let kind = first.id.kind;
        let more = |two: &[(&Item, Range<f64>)]| {
            two[1].0.id.kind == kind && two[1].1.start - two[0].1.end < apart
        };
        let len = 1 + row[at..].windows(2).take_while(|two| more(two)).count();
        if let Some(field) = read_as_text(kind) {
            let mut joiner = Joiner::new(Cow::Borrowed(schema), field);
            joiner.most = usize::MAX;
            for (item, _) in &row[at..at + len] {
                joiner.item(item, 0, &|_| false);
            }
            joiner.finish();
            let (mut n, mut first) = (at, at);
            said.extend(joiner.lines.into_iter().map(|line| {
                let place = |id: &Id| {
                    n += row[n..].iter().take_while(|(i, _)| i.id != *id).count();
                    n
                };
                let from: Vec<usize> = line.from.iter().map(place).collect();
                // From where the last ended: the carriage return of an empty line is in no text.
                let items = first..from[from.len() - 1] + 1;
                first = items.end;
                Said {
                    items,
                    text: line.text,
                    from,
                }
            }));
        }
        at += len;
    }
    said
}

/// The widest letter, which an item needs the room for to say its own text (`rows_said`).
pub const SAID_WIDEST: &str = "W";

/// The rows that say their items' text a stretch at a time (`said_in_row`): those whose widest item of
/// text is narrower than `least`, a box around `SAID_WIDEST`. `items` are what the window meets, each its
/// kind and its width, so the zoom alone decides, and not the letters in sight.
pub fn rows_said(
    schema: &Schema,
    items: impl IntoIterator<Item = (KindId, f64)>,
    least: impl FnOnce() -> f64,
) -> Vec<usize> {
    if !schema.kinds.iter().any(|k| k.text_in_row) {
        return vec![];
    }
    let mut widest: BTreeMap<usize, f64> = BTreeMap::new();
    for (kind, wide) in items {
        if let Some(kind) = schema.kind(kind).filter(|k| k.text_in_row) {
            let of = widest.entry(kind.row).or_default();
            *of = of.max(wide);
        }
    }
    let least = least();
    widest.retain(|_, wide| *wide < least);
    widest.into_keys().collect()
}

impl<'a> Joiner<'a> {
    fn new(schema: Cow<'a, Schema>, field: FieldId) -> Self {
        Self {
            schema,
            field,
            lines: Vec::new(),
            line: None,
            most: LINE_AT_MOST,
            cr: None,
        }
    }

    /// Takes `item`'s bytes past the first `skip`. Stops, and returns where, before starting a
    /// line where `aligned` holds.
    fn item(
        &mut self,
        item: &Item,
        skip: usize,
        aligned: &impl Fn((Id, usize)) -> bool,
    ) -> Option<(Id, usize)> {
        let from = Byte {
            id: item.id,
            n: 0,
            start: item.start,
            doubted: doubted(&self.schema, item),
        };
        match item.field(self.field).map(|x| &x.value) {
            Some(&Value::Word { value, .. }) if skip == 0 => {
                self.byte(Some(value as u8), from, aligned)
            }
            Some(Value::Bits { bytes, bits }) => {
                let whole = (*bits as usize / 8).min(bytes.len());
                (bytes[..whole].iter().enumerate().skip(skip))
                    .find_map(|(n, &b)| self.byte(Some(b), Byte { n, ..from }, aligned))
            }
            Some(Value::Unknown { .. }) if skip == 0 => self.byte(None, from, aligned),
            _ => None,
        }
    }

    fn byte(
        &mut self,
        b: Option<u8>,
        from: Byte,
        aligned: &impl Fn((Id, usize)) -> bool,
    ) -> Option<(Id, usize)> {
        if let Some(cr) = self.cr.take()
            && (b != Some(b'\n') || cr.doubted)
            && let Some(at) = self.put("\\r", false, cr, aligned)
        {
            return Some(at);
        }
        let shown = match b {
            Some(b'\r') => {
                self.cr = Some(from);
                return None;
            }
            Some(b'\n') => "\\n".to_owned(),
            Some(b'\t') => "\\t".to_owned(),
            Some(c @ 0x20..=0x7e) => char::from(c).to_string(),
            Some(c) => format!("\\x{c:02x}"),
            None => "\u{b7}".to_owned(),
        };
        self.put(&shown, b == Some(b'\n'), from, aligned)
    }

    fn put(
        &mut self,
        shown: &str,
        ends: bool,
        from: Byte,
        aligned: &impl Fn((Id, usize)) -> bool,
    ) -> Option<(Id, usize)> {
        let at = (from.id, from.n);
        if self.line.is_none() && aligned(at) {
            return Some(at);
        }
        let l = self.line.get_or_insert_with(|| Line {
            start: from.start,
            at,
            text: String::new(),
            from: Vec::new(),
            doubted: Vec::new(),
        });
        for c in shown.chars() {
            l.text.push(c);
            l.from.push(at.0);
        }
        if from.doubted && l.doubted.last() != Some(&at.0) {
            l.doubted.push(at.0);
        }
        if ends || l.from.len() >= self.most {
            self.lines.extend(self.line.take());
        }
        None
    }

    /// Shows a carriage return still waiting, and ends the last line.
    fn finish(&mut self) {
        if let Some(cr) = self.cr.take() {
            self.put("\\r", false, cr, &|_| false);
        }
        self.lines.extend(self.line.take());
    }
}

/// The rows of a list over an index: its ids in order, but for kinds left out, all of them or
/// only those holding a condition; or those of them that meet a window. Rows are found by rank, so
/// a list of any length shows any row in a few lookups.
pub struct Shown<'a> {
    index: &'a Index,
    hidden: &'a [KindId],
    marked: bool,
    /// The window's items among them (`within`).
    met: Option<Meeting>,
    /// Of all those, the rows alone at these places (`part`).
    part: Option<Range<usize>>,
}

impl Shown<'_> {
    /// Only those of its items that `window` holds, which `Index::meeting` gave of the same index.
    pub fn within(mut self, mut window: Meeting) -> Self {
        window.before.retain(|&id| self.holds(id));
        window.after.retain(|&id| self.holds(id));
        self.met = Some(window);
        self
    }

    /// Only its rows at `rows`, which count from the first of them.
    pub fn part(mut self, rows: Range<usize>) -> Self {
        self.part = Some(rows);
        self
    }

    fn holds(&self, id: Id) -> bool {
        !self.hidden.contains(&id.kind) && self.base().contains(&id)
    }

    /// How many of its items come before `id`, wherever they lie.
    fn place(&self, id: &Id) -> usize {
        self.base().rank(id) - self.hidden_before(id)
    }

    /// The items anchored in the window, by their places wherever they lie, after how many it
    /// lists before them and before how many after.
    fn runs(&self) -> (&[Id], Range<usize>, &[Id]) {
        match &self.met {
            Some(m) => {
                let anchored = self.place(&m.anchors.start)..self.place(&m.anchors.end);
                (&m.before, anchored, &m.after)
            }
            None => (&[], 0..self.every(), &[]),
        }
    }

    fn base(&self) -> &Ranked<Id> {
        if self.marked {
            &self.index.marked
        } else {
            &self.index.all
        }
    }

    fn kind(&self, k: KindId) -> Option<&Ranked<Id>> {
        let kinds = if self.marked {
            &self.index.marked_kinds
        } else {
            &self.index.kinds
        };
        kinds.get(usize::from(k.0))
    }

    /// The ids of the kinds left out that come before `id`.
    fn hidden_before(&self, id: &Id) -> usize {
        (self.hidden.iter())
            .filter_map(|&k| self.kind(k))
            .map(|s| s.rank(id))
            .sum()
    }

    pub fn len(&self) -> usize {
        let (before, anchored, after) = self.runs();
        let all = before.len() + anchored.len() + after.len();
        (self.part.as_ref()).map_or(all, |p| p.end.min(all).saturating_sub(p.start))
    }

    fn every(&self) -> usize {
        let hidden: usize = (self.hidden.iter())
            .filter_map(|&k| self.kind(k))
            .map(|s| s.len())
            .sum();
        self.base().len() - hidden
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The row `id` is shown in, if it is.
    pub fn row(&self, id: Id) -> Option<usize> {
        let row = self.row_of_all(id)?;
        match &self.part {
            Some(part) => part.contains(&row).then(|| row - part.start),
            None => Some(row),
        }
    }

    fn row_of_all(&self, id: Id) -> Option<usize> {
        if !self.holds(id) {
            return None;
        }
        let (before, anchored, after) = self.runs();
        let place = self.place(&id);
        if anchored.contains(&place) {
            return Some(before.len() + place - anchored.start);
        }
        let past = before.len() + anchored.len();
        (before.binary_search(&id).ok()).or_else(|| Some(past + after.binary_search(&id).ok()?))
    }

    /// The ids in `rows`.
    pub fn rows(&self, rows: Range<usize>) -> Vec<Id> {
        let rows = match &self.part {
            Some(part) => {
                let at = |row: usize| part.start.saturating_add(row).min(part.end);
                at(rows.start)..at(rows.end)
            }
            None => rows,
        };
        let (before, anchored, after) = self.runs();
        let past = before.len() + anchored.len();
        // `rows` of the `len` rows from `at` on, counted from there.
        let part = |at: usize, len: usize| {
            let from = |row: usize| row.saturating_sub(at).min(len);
            from(rows.start)..from(rows.end).max(from(rows.start))
        };
        let mut out = before[part(0, before.len())].to_vec();
        let middle = part(before.len(), anchored.len());
        out.extend(self.of_every(anchored.start + middle.start..anchored.start + middle.end));
        out.extend(&after[part(past, after.len())]);
        out
    }

    /// The ids in `rows` of them all, wherever they lie.
    fn of_every(&self, rows: Range<usize>) -> Vec<Id> {
        let base = self.base();
        let want = rows.end.min(self.every()).saturating_sub(rows.start);
        if self.hidden.is_empty() {
            return base
                .range_idx(rows.start..rows.start + want)
                .copied()
                .collect();
        }
        if want == 0 {
            return Vec::new();
        }
        // The least place in the base past which `rows.start` ids are shown: the first row's.
        let shown_before = |p: usize| match base.get_index(p) {
            Some(id) => p - self.hidden_before(id),
            None => self.every(),
        };
        let (mut lo, mut hi) = (0, base.len());
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if shown_before(mid + 1) > rows.start {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        let Some(first) = base.get_index(lo) else {
            return Vec::new();
        };
        // The rows after it from each kind shown, merged in order.
        let kinds = self.index.kinds.len().max(self.index.marked_kinds.len());
        let mut runs: Vec<_> = (0..kinds as u16)
            .map(KindId)
            .filter(|k| !self.hidden.contains(k))
            .filter_map(|k| self.kind(k))
            .map(|s| s.range((Included(*first), Unbounded)).peekable())
            .collect();
        let mut out = Vec::with_capacity(want);
        while out.len() < want {
            let next = (runs.iter_mut().enumerate())
                .filter_map(|(r, run)| Some((**run.peek()?, r)))
                .min();
            let Some((id, r)) = next else {
                break;
            };
            runs[r].next();
            out.push(id);
        }
        out
    }
}

/// What the Selected tab shows around an item, found in the indexes of the analyses.
#[derive(Clone, Debug)]
pub struct Found {
    /// The items of its kind just before and after it, as `Index::neighbours` gives them.
    pub previous: Option<Id>,
    pub next: Option<Id>,
    /// The first `READERS_AT_MOST` items that read it: each one's analysis, id, and the link by
    /// which it reads it.
    pub readers: Vec<(usize, Id, LinkId)>,
    /// How many read it in all.
    pub read_by: usize,
    /// An index these come from is still reading its store: some may be missing.
    pub reading: bool,
}

impl Found {
    /// Nothing, while the analyses' indexes are not there yet to look in: `reading`.
    pub fn reading() -> Self {
        Found {
            previous: None,
            next: None,
            readers: vec![],
            read_by: 0,
            reading: true,
        }
    }

    /// The neighbours of item `id` of analysis `a`, and the items that read it. `indexes` holds
    /// each analysis's index, and `reads` gives, analysis by analysis, the one it is stacked on.
    pub fn of(
        indexes: &[Index],
        reads: impl IntoIterator<Item = Option<usize>>,
        (a, id): (usize, Id),
    ) -> Self {
        let (previous, next) = indexes[a].neighbours(id);
        let mut found = Found {
            previous,
            next,
            readers: Vec::new(),
            read_by: 0,
            reading: !indexes[a].current(),
        };
        for (b, read) in reads.into_iter().enumerate() {
            if read != Some(a) {
                continue;
            }
            found.reading |= !indexes[b].current();
            for (r, link) in indexes[b].readers_of(id) {
                found.read_by += 1;
                if found.readers.len() < READERS_AT_MOST {
                    found.readers.push((b, r, link));
                }
            }
        }
        found
    }

    /// How many more items read it than `readers` lists, where it lists fewer.
    pub fn more_readers(&self) -> Option<String> {
        let more = self.read_by.checked_sub(self.readers.len())?;
        (more > 0).then(|| tr_n!(more, "and {more} more that read it", more))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use escapement_tickwave_decode::{FieldType, KindDecl, LinkDecl, LinkTo, Out, Span, Val};
    use std::collections::BTreeSet;

    /// A small generator, so the cases repeat.
    struct Rng(u64);

    impl Rng {
        fn below(&mut self, n: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % n
        }
    }

    /// Two kinds that read as text in rows of their own, one either side of one that doesn't.
    fn schema() -> Schema {
        let text = |name: &'static str| {
            KindDecl::new(name)
                .with_fields(vec![escapement_tickwave_decode::FieldDecl::new(
                    "b",
                    FieldType::Bits { max: 64 },
                )])
                .with_text(FieldId(0))
        };
        Schema::new(vec![
            text("a"),
            KindDecl::new("b").with_links(vec![LinkDecl::new(
                "of",
                vec![LinkTo::Upstream(escapement_tickwave_decode::name("x"))],
            )]),
            text("c").with_row(1),
        ])
        .with_reasons(["a reason"])
        .with_causes(["a cause"])
    }

    /// The schema of what the items of kind b link to.
    fn upstream() -> Schema {
        Schema::new(vec![KindDecl::new("x")])
    }

    /// Has `store` take what `f` gives of `schema`.
    fn give(store: &mut Store, f: impl FnOnce(&mut Out<'_>)) -> bool {
        store.fill(&schema(), Some(&upstream()), f).is_ok()
    }

    /// Does one random thing to `store`: opens an item, sets its bytes or a link, or closes it
    /// complete or not, which drops it where it meets no kept span.
    fn churn(
        store: &mut Store,
        rng: &mut Rng,
        open: &mut Vec<Id>,
        at: &mut Tick,
        dropped: &mut Vec<Id>,
    ) {
        let pick = rng.below(10);
        // An id the store dropped, opened again: a decoder may, and its content is new.
        if pick == 3 && !dropped.is_empty() {
            // The latest, often dropped since the index last stepped.
            let Some(id) = dropped.pop() else {
                return;
            };
            if give(store, |out| drop(out.item(id.kind, id.anchor))) {
                open.push(id);
            }
            return;
        }
        if pick < 4 || open.is_empty() {
            *at += 1 + rng.below(3) as Tick;
            // Now and then an anchor behind the others.
            let anchor = if rng.below(8) == 0 { *at - 40 } else { *at };
            let id = Id::new(KindId(rng.below(3) as u16), anchor);
            let start = anchor - rng.below(3) as Tick;
            if give(store, |out| drop(out.anchored(id.kind, start, anchor))) {
                open.push(id);
            }
            return;
        }
        let k = rng.below(open.len() as u64) as usize;
        let id = open[k];
        let close = !matches!((pick, id.kind.0), (4..=5, _));
        let done = give(store, |out| {
            let mut item = out.again(id);
            match id.kind.0 {
                _ if close => {
                    let end = *at + rng.below(5) as Tick;
                    match rng.below(3) {
                        0 => item.incomplete(end, escapement_tickwave_decode::Cause(0)),
                        _ => item.close(end),
                    };
                }
                1 => {
                    let of = Id::new(KindId(0), rng.below(200) as Tick);
                    item.link(LinkId(0), Ref::Upstream(of));
                }
                // A value not known makes an open item a condition.
                _ if rng.below(4) == 0 => {
                    item.set(FieldId(0), escapement_tickwave_decode::Reason(0));
                }
                _ => {
                    let n = rng.below(4) as usize;
                    let bytes: Vec<u8> = (0..n)
                        .map(|_| [b'\r', b'\n', b'q', 0x15][rng.below(4) as usize])
                        .collect();
                    let bits = Val::Bits(&bytes, 8 * n as u32);
                    item.set(FieldId(0), bits);
                }
            }
        });
        if done && close {
            open.swap_remove(k);
            if !store.items().contains_key(&id) {
                dropped.push(id);
            }
        }
    }

    /// A stretch is a line's, or as much of it as comes before a wide gap or an item that has no text;
    /// and one line's however long. An empty line's holds its carriage return too. A kind that isn't
    /// read as text says none.
    #[test]
    fn a_row_says_its_text_a_stretch_at_a_time() {
        let mut schema = schema();
        schema.kinds[0].text_in_row = true;
        let mut store = Store::with_keep(vec![Span {
            start: 0,
            end: 3000,
        }]);
        let mut at = 0;
        let mut byte = |kind: u16, byte: u8| {
            let id = Id::new(KindId(kind), at);
            assert!(give(&mut store, |out| {
                let mut item = out.anchored(id.kind, at, at);
                if kind != 1 {
                    item.set(FieldId(0), Val::Bits(&[byte], 8));
                }
                item.close(at + 10);
            }));
            at += 10;
        };
        "hi\r\n\r\nyou".bytes().for_each(|b| byte(0, b));
        byte(1, 0);
        byte(2, b'c');
        (0..200).for_each(|_| byte(0, b'q'));
        let said = |row: &[(&Item, Range<f64>)]| -> Vec<(Range<usize>, String)> {
            let said = said_in_row(&schema, row, 5.0).into_iter();
            said.map(|s| (s.items, s.text)).collect()
        };
        let row: Vec<_> = (store.items().values())
            .map(|i| (i, i.start as f64..i.end.unwrap() as f64))
            .collect();
        let long = (11..211, "q".repeat(200));
        let [hi, empty] = [(0..4, "hi\\n".to_owned()), (4..6, "\\n".to_owned())];
        let you = (6..9, "you".to_owned());
        assert_eq!(said(&row), [hi.clone(), empty.clone(), you, long.clone()]);
        assert_eq!(said_in_row(&schema, &row, 5.0)[0].from, [0, 1, 3, 3]);
        // The second half of "you" comes 5 later, the row's kinds and lines as they were.
        let mut later = row.clone();
        let moved = |r: &mut (&Item, Range<f64>)| r.1 = r.1.start + 5.0..r.1.end + 5.0;
        later[7..].iter_mut().for_each(moved);
        let [y, ou] = [(6..7, "y".to_owned()), (7..9, "ou".to_owned())];
        assert_eq!(said(&later), [hi, empty, y, ou, long]);
    }

    type Joined = (Tick, (Id, usize), String, Vec<Id>);

    fn joined(store: &Store, schema: &Schema, kind: KindId) -> Vec<Joined> {
        let mut all = Lines::of(schema).into_iter();
        let mut j = all.find(|l| l.kind() == kind).unwrap();
        let mut lines = vec![];
        for item in store.items().values().filter(|i| i.id.kind == kind) {
            lines.extend(j.push(item));
        }
        lines.extend(j.finish());
        (lines.into_iter())
            .map(|l| (l.start, l.at, l.text, l.doubted))
            .collect()
    }

    /// The index against the store read afresh.
    fn check(index: &Index, store: &Store, schema: &Schema, rng: &mut Rng) {
        let items = store.items();
        let all: Vec<Id> = items.keys().copied().collect();
        assert_eq!(index.all.iter().copied().collect::<Vec<_>>(), all);
        let marked: Vec<Id> = items
            .values()
            .filter(|i| condition(i))
            .map(|i| i.id)
            .collect();
        assert_eq!(index.marked.iter().copied().collect::<Vec<_>>(), marked);
        let reads: BTreeSet<(Id, Id, LinkId)> = (items.values())
            .flat_map(|i| {
                (i.links.iter()).filter_map(move |&(l, r)| match r {
                    Ref::Upstream(read) => Some((read, i.id, l)),
                    _ => None,
                })
            })
            .collect();
        assert_eq!(index.reads.iter().copied().collect::<BTreeSet<_>>(), reads);
        for &id in all.iter().step_by(7) {
            let same: Vec<Id> = all.iter().copied().filter(|i| i.kind == id.kind).collect();
            let k = same.binary_search(&id).unwrap();
            let want = (k.checked_sub(1).map(|p| same[p]), same.get(k + 1).copied());
            assert_eq!(index.neighbours(id), want, "around {id:?}");
            let row = |i: Id| schema.kinds[usize::from(i.kind.0)].row;
            let beside: Vec<Id> = all.iter().copied().filter(|&i| row(i) == row(id)).collect();
            let k = beside.binary_search(&id).unwrap();
            let want = (
                k.checked_sub(1).map(|p| beside[p]),
                beside.get(k + 1).copied(),
            );
            assert_eq!(index.in_row(schema, id), want, "in the row of {id:?}");
        }
        for &(read, ..) in reads.iter().step_by(3) {
            let want: Vec<(Id, LinkId)> = (reads.iter())
                .filter(|r| r.0 == read)
                .map(|r| (r.1, r.2))
                .collect();
            assert_eq!(index.readers_of(read).collect::<Vec<_>>(), want);
        }
        // Rows under a filter, against the filter applied to every id.
        let hidden: Vec<KindId> = (0..3).filter(|_| rng.below(2) == 0).map(KindId).collect();
        let only = rng.below(2) == 0;
        let want: Vec<Id> = (items.values())
            .filter(|i| !hidden.contains(&i.id.kind) && (!only || condition(i)))
            .map(|i| i.id)
            .collect();
        let shown = index.shown(&hidden, only);
        assert_eq!(
            shown.len(),
            want.len(),
            "hidden {hidden:?}, conditions only {only}"
        );
        assert_eq!(shown.is_empty(), want.is_empty());
        for _ in 0..4 {
            let a = rng.below(want.len() as u64 + 2) as usize;
            let b = a + rng.below(12) as usize;
            let end = b.min(want.len());
            let rows = want.get(a.min(end)..end).unwrap_or(&[]);
            assert_eq!(shown.rows(a..b), rows, "rows {a}..{b}");
        }
        for (r, &id) in want.iter().enumerate().step_by(5) {
            assert_eq!(shown.row(id), Some(r));
        }
        if let Some(&id) = all.iter().find(|i| !want.contains(i)) {
            assert_eq!(shown.row(id), None);
        }
        // The same over a window, each tick 3 of the axis's.
        let three = escapement_tickwave_view::format::model::Ratio::integer(3).unwrap();
        let map = Mapping::new(0, 0, three);
        let last = all.last().map_or(0, |i| i.anchor);
        let from = rng.below(3 * last.max(0) as u64 + 9) as i64 - 4;
        let window = from..from + 1 + rng.below(90) as i64;
        let met: Vec<Id> = (want.iter().copied())
            .filter(|id| {
                let i = &items[id];
                let ends = i.end.map_or(i64::MAX, |e| 3 * e);
                let within = window.contains(&(3 * id.anchor));
                within || (3 * i.start < window.end && ends > window.start)
            })
            .collect();
        let shown = shown.within(index.meeting(store, &map, &window));
        assert_eq!(shown.rows(0..shown.len()), met, "over {window:?}");
        assert_eq!(shown.len(), met.len());
        for &id in &all {
            assert_eq!(shown.row(id), met.iter().position(|m| *m == id));
        }
        // And of those, some rows alone.
        let part = met.len() / 3..met.len() - met.len() / 4;
        let (some, all) = (index.shown(&hidden, only), &met[part.clone()]);
        let some = (some.within(index.meeting(store, &map, &window))).part(part);
        assert_eq!(some.rows(0..some.len()), all);
        assert_eq!(
            some.rows(1..3),
            all.get(1..all.len().clamp(1, 3)).unwrap_or(&[])
        );
        for &id in &met {
            assert_eq!(some.row(id), all.iter().position(|m| *m == id));
        }
        for a in [0, 1, met.len() / 2, met.len() + 1] {
            let b = a + rng.below(9) as usize;
            let end = b.min(met.len());
            assert_eq!(shown.rows(a..b), met.get(a.min(end)..end).unwrap_or(&[]));
        }
        for (kind, _) in texts(schema) {
            let lines = index.lines(kind).iter();
            assert_eq!(
                lines
                    .map(|l| (l.start, l.at, l.text.clone(), l.doubted.clone()))
                    .collect::<Vec<_>>(),
                joined(store, schema, kind)
            );
        }
        for l in index.lines.iter().flatten() {
            assert_eq!(l.from.len(), l.text.chars().count());
            let (items, from) = l.items();
            assert_eq!(from.len(), l.from.len());
            let each: Vec<Id> = from.iter().map(|&k| items[k]).collect();
            assert_eq!(each, l.from, "each character's item by its place");
            let mut first: Vec<Id> = vec![];
            for &id in &l.from {
                if !first.contains(&id) {
                    first.push(id);
                }
            }
            assert_eq!(items, first, "each once, as they first come");
        }
    }

    /// A decoder with two kinds of text offers each by its kind's name, in the tab and in the name of
    /// its file; one with a single kind goes by its own name.
    #[test]
    fn two_kinds_of_text_are_named_apart() {
        let two = named_texts("SPI", &schema());
        let said = |k, name: &str| (KindId(k), name.to_owned());
        assert_eq!(two, [said(0, "SPI, a"), said(2, "SPI, c")]);
        assert_eq!(text_file("spi", &schema(), KindId(2)), "spi-c");
        let mut one = schema();
        one.kinds.pop();
        assert_eq!(named_texts("UART", &one), [said(0, "UART")]);
        assert_eq!(text_file("uart", &one, KindId(0)), "uart");
        assert_eq!(named_texts("x", &upstream()), []);
    }

    /// A newline shows at its line's end, the return before it dropped. A tab and any other return
    /// show by their letters, and every other byte that doesn't print in hex.
    #[test]
    fn a_byte_that_doesnt_print_shows_as_its_escape() {
        let mut store = Store::with_keep(vec![Span { start: 0, end: 10 }]);
        let bytes = b"a\tb\r\n\r\x1b\0";
        assert!(give(&mut store, |out| {
            out.item(KindId(0), 1).set(FieldId(0), Val::Bits(bytes, 64));
        }));
        let lines = joined(&store, &schema(), KindId(0));
        let text: Vec<&str> = lines.iter().map(|l| l.2.as_str()).collect();
        assert_eq!(text, ["a\\tb\\n", "\\r\\x1b\\x00"]);
    }

    /// A byte whose item holds a value its schema calls wrong is in doubt, and so are a line's
    /// return that would be dropped and a byte its track marks. One that holds another value isn't.
    #[test]
    fn a_byte_with_a_wrong_field_is_in_doubt() {
        use escapement_tickwave_decode::{FieldDecl, name};
        let schema = Schema::new(vec![
            KindDecl::new("a")
                .with_fields(vec![
                    FieldDecl::new("b", FieldType::Word { bits: 8 }),
                    FieldDecl::new("p", FieldType::Name(vec![name("ok"), name("bad")]))
                        .with_wrong(1),
                ])
                .with_text(FieldId(0)),
        ])
        .with_reasons(["a reason"]);
        let mut store = Store::with_keep(vec![Span { start: 0, end: 10 }]);
        let sent = [
            (b'a', 0),
            (b'b', 1),
            (b'\r', 1),
            (b'\n', 0),
            (b'\r', 0),
            (b'\n', 0),
        ];
        let given = store.fill(&schema, None, |out| {
            let mut marked = out.item(KindId(0), 0);
            let why = escapement_tickwave_decode::Reason(0);
            marked
                .set(FieldId(0), Val::Word(b'?'.into()))
                .set(FieldId(1), why);
            marked.close(0);
            for (at, (b, p)) in (1..).zip(sent) {
                let mut item = out.item(KindId(0), at);
                item.set(FieldId(0), Val::Word(u64::from(b)))
                    .set(FieldId(1), Val::Name(p));
                item.close(at);
            }
        });
        given.unwrap();
        let lines = joined(&store, &schema, KindId(0));
        let of = |at| Id::new(KindId(0), at);
        let said: Vec<_> = lines.iter().map(|l| (l.2.as_str(), &l.3[..])).collect();
        assert_eq!(
            said,
            [("?ab\\r\\n", &[of(0), of(2), of(3)][..]), ("\\n", &[])]
        );
    }

    /// A line of two items, the first again at its end: each once, in the order they first come.
    #[test]
    fn a_lines_items_are_each_once_and_each_character_names_its_own() {
        let (a, b) = (Id::new(KindId(0), 10), Id::new(KindId(0), 20));
        let line = Line {
            start: 10,
            at: (a, 0),
            text: "abcd".into(),
            from: vec![a, a, b, a],
            doubted: vec![],
        };
        assert_eq!(line.items(), (vec![a, b], vec![0, 0, 1, 0]));
    }

    /// A line longer than a row goes on in the rows under it, one that just fits has the one row,
    /// and an empty line keeps its own.
    #[test]
    fn a_long_line_goes_on_in_the_rows_under_it() {
        let id = Id::new(KindId(0), 10);
        let line = |text: &str| Line {
            start: 10,
            at: (id, 0),
            text: text.into(),
            from: vec![id; text.chars().count()],
            doubted: vec![],
        };
        let lines = [line("abcdefg"), line("abc"), line("")];
        let rows = [(0, 0), (0, 3), (0, 6), (1, 0), (2, 0)];
        assert_eq!(wrapped(&lines, 3), rows);
        assert_eq!(wrapped(&lines, usize::MAX), [(0, 0), (1, 0), (2, 0)]);
    }

    #[test]
    fn an_index_holds_what_its_store_does_through_every_change() {
        let schema = schema();
        for seed in [0x51e7_u64, 0x7ac4, 0xbeef] {
            let mut rng = Rng(seed);
            let mut store = Store::with_keep(vec![Span { start: 0, end: 300 }]);
            let (mut open, mut at, mut dropped) = (Vec::new(), 0, Vec::new());
            let mut index = Index::default();
            for round in 0..300 {
                for _ in 0..rng.below(12) {
                    churn(&mut store, &mut rng, &mut open, &mut at, &mut dropped);
                }
                // A small budget now and then, so reading in full spans frames between changes.
                let budget = if rng.below(4) == 0 { 3 } else { READ_AT_MOST };
                index.step(&store, &schema, true, budget);
                while !index.current() {
                    for _ in 0..rng.below(3) {
                        churn(&mut store, &mut rng, &mut open, &mut at, &mut dropped);
                    }
                    index.step(&store, &schema, true, budget);
                }
                if round % 3 == 0 {
                    check(&index, &store, &schema, &mut rng);
                }
                // A panel opened late reads the store a few ids a frame while it changes.
                if round % 20 == 19 {
                    let mut late = Index::default();
                    while !late.current() {
                        for _ in 0..rng.below(4) {
                            churn(&mut store, &mut rng, &mut open, &mut at, &mut dropped);
                        }
                        late.step(&store, &schema, true, 5);
                    }
                    check(&late, &store, &schema, &mut rng);
                }
            }
            assert!(
                store.items().len() > 50,
                "the store kept {}",
                store.items().len()
            );
        }
    }

    #[test]
    fn an_index_reads_another_store_afresh() {
        let schema = schema();
        let mut rng = Rng(9);
        let (mut a, mut b) = (Store::with_keep(vec![]), Store::with_keep(vec![]));
        for s in [&mut a, &mut b] {
            s.keep = vec![Span {
                start: 0,
                end: Tick::MAX,
            }];
            let (mut open, mut at, mut dropped) = (Vec::new(), 0, Vec::new());
            for _ in 0..200 {
                churn(s, &mut rng, &mut open, &mut at, &mut dropped);
            }
        }
        let mut index = Index::default();
        index.step(&a, &schema, true, READ_AT_MOST);
        check(&index, &a, &schema, &mut rng);
        index.step(&b, &schema, true, READ_AT_MOST);
        check(&index, &b, &schema, &mut rng);
        // A clone is another store too.
        let c = b.clone();
        index.step(&c, &schema, true, 5);
        assert!(!index.current(), "five ids a frame read the copy anew");
        while !index.current() {
            index.step(&c, &schema, true, 5);
        }
        check(&index, &c, &schema, &mut rng);
    }

    /// Of 33 items that read one, `Found` lists the first 32 and counts the one more; and while an
    /// index of an analysis stacked on it is still reading, says some may be missing.
    #[test]
    fn found_lists_the_first_readers_and_counts_the_rest() {
        let schema = Schema::new(vec![KindDecl::new("x")]);
        let all = || {
            Store::with_keep(vec![Span {
                start: 0,
                end: Tick::MAX,
            }])
        };
        let read = Id::new(KindId(0), 5);
        let mut up = all();
        up.fill(&schema, None, |out| {
            out.item(KindId(0), 5).close(6);
        })
        .unwrap();
        let to = LinkDecl::new("of", vec![LinkTo::Upstream("x".into())]);
        let stacks = Schema::new(vec![KindDecl::new("reader").with_links(vec![to])]);
        let mut stacked = all();
        stacked
            .fill(&stacks, Some(&schema), |out| {
                for k in 0..33 {
                    let mut reader = out.item(KindId(0), 10 + k);
                    reader.link(LinkId(0), Ref::Upstream(read));
                    reader.close(11 + k);
                }
            })
            .unwrap();
        let mut indexes = [Index::default(), Index::default()];
        indexes[0].step(&up, &schema, false, READ_AT_MOST);
        indexes[1].step(&stacked, &schema, true, READ_AT_MOST);
        let found = Found::of(&indexes, [None, Some(0)], (0, read));
        assert_eq!((found.readers.len(), found.read_by), (32, 33));
        assert_eq!(found.readers[0], (1, Id::new(KindId(0), 10), LinkId(0)));
        assert_eq!(
            found.more_readers().as_deref(),
            Some("and 1 more that read it")
        );
        assert!(!found.reading);
        // Read five ids of the stacked store: its readers past them may be missing.
        indexes[1] = Index::default();
        indexes[1].step(&stacked, &schema, true, 5);
        let found = Found::of(&indexes, [None, Some(0)], (0, read));
        assert!(found.reading && found.read_by == 5, "{found:?}");
        assert_eq!(found.more_readers(), None);
    }
}

/// What reading a store in full costs an id, the figure `READ_AT_MOST` is set from. Run with
/// `--release -- --ignored --nocapture`.
#[cfg(test)]
mod cost {
    use super::*;
    use escapement_tickwave_decode::{FieldDecl, FieldType, KindDecl, LinkDecl, LinkTo, Span, Val};

    /// `n` items of `schema`'s one kind, each with a byte of text or a link upstream where asked.
    fn store(schema: &Schema, n: i64, text: bool, link: bool) -> Store {
        let mut s = Store::with_keep(vec![Span {
            start: 0,
            end: Tick::MAX,
        }]);
        let up = Schema::new(vec![KindDecl::new("x")]);
        for from in (0..n).step_by(1 << 10) {
            s.fill(schema, Some(&up), |out| {
                for k in from..n.min(from + (1 << 10)) {
                    let mut item = out.item(KindId(0), k * 1000);
                    if text {
                        item.set(FieldId(0), Val::Word(u64::from(b'a' + (k % 26) as u8)));
                    }
                    if link {
                        let of = Id::new(KindId(0), k * 1000);
                        item.link(LinkId(0), Ref::Upstream(of));
                    }
                    item.close(k * 1000 + 800);
                }
            })
            .unwrap();
        }
        s
    }

    #[test]
    #[ignore = "a measurement"]
    fn reading_cost_per_id() {
        let n = 1 << 20;
        let to = LinkDecl::new("of", vec![LinkTo::Upstream("x".into())]);
        let plain = Schema::new(vec![KindDecl::new("x").with_links(vec![to])]);
        let texted = Schema::new(vec![
            KindDecl::new("x")
                .with_fields(vec![FieldDecl::new("d", FieldType::Word { bits: 8 })])
                .with_text(FieldId(0)),
        ]);
        for (name, schema, text, link) in [
            ("plain", &plain, false, false),
            ("text", &texted, true, false),
            ("stacked, one link", &plain, false, true),
        ] {
            let s = store(schema, n, text, link);
            let mut index = Index::default();
            let t = std::time::Instant::now();
            let mut frames = 0;
            while !index.current() {
                index.step(&s, schema, link, READ_AT_MOST);
                frames += 1;
            }
            let ns = t.elapsed().as_nanos() as f64 / n as f64;
            println!("{name}: {ns:.0} ns an id, {frames} steps");
        }
    }
}
