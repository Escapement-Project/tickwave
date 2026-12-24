//! One analysis's output as the host admits it: the open items, checked op by op against their
//! lifecycle, and whole items kept only where they meet a span a view asked for. A store logs
//! which items each change touched, so a view that keeps its own reading of them (an index, the
//! rows of a list) takes in only what changed.

use crate::output::{
    Cut, Element, FieldId, Id, KindId, LinkId, MAX_BITS, MAX_CHUNK, MAX_FIELDS, MAX_LINKS,
    MAX_TEXT, Op, Ref, Role, SeqId, Span, Status, Tick, Value,
};
use foldhash::HashMap;

mod admit;

pub use admit::ItemFault;
pub(crate) use admit::{Seen, cut_of, element, value};

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Why an operation breaks its item's lifecycle.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Refused {
    #[error("the item was opened before")]
    Reopened,
    #[error("the item is not open")]
    NotOpen,
    #[error("the parent is not open")]
    ParentNotOpen,
    #[error("the field was set before")]
    FieldTwice,
    #[error("more than {MAX_FIELDS} fields")]
    TooManyFields,
    #[error("more than {MAX_CHUNK} elements in one extend")]
    ChunkTooLong,
    #[error("the sequence's next element is {expected}, not {got}")]
    OffsetGap { expected: u32, got: u32 },
    #[error("the sequence is past what a count holds")]
    SequenceTooLong,
    #[error("a span or cell starts before its item")]
    BeforeStart,
    #[error("the item ends before what it holds")]
    PastEnd,
    #[error("an end before its start")]
    EndBeforeStart,
    #[error("a value past its bounds")]
    ValueTooLong,
    /// Bits past a bit string's length, in its last byte, are set: equal strings would differ.
    #[error("a bit string's padding is set")]
    Padding,
    #[error("more than {MAX_LINKS} links")]
    TooManyLinks,
    /// A child starting before its parent.
    #[error("a child starts before its parent")]
    OutsideParent,
    /// A parent closing while a child is open.
    #[error("a parent closes while a child is open")]
    ChildOpen,
    /// A batch that leaves more items open than its analysis declares.
    #[error("{open} items open, past the {at_most} declared")]
    TooManyOpen { open: usize, at_most: usize },
}

/// What a checkpoint keeps of an open item's bookkeeping: where the latest of its spans, elements
/// and closed children ends, and each sequence's elements so far, by index.
#[cfg(feature = "record")]
pub(crate) type OpenState = (Tick, [u32; crate::MAX_SEQUENCES]);

/// Bookkeeping for an open item: enough to check its remaining ops, nothing more.
#[derive(Clone, Debug)]
struct Open {
    start: Tick,
    parent: Option<Id>,
    /// Children still open; a closed child's end counts towards `latest`.
    children: u32,
    /// The fields set, one bit each.
    fields: u32,
    latest: Tick,
    /// Each sequence's next offset, by its index in the kind's sequences.
    next: [u32; crate::MAX_SEQUENCES],
    links: usize,
    /// The batch that last backed it up, so a batch backs an item up once.
    stamp: u64,
}

impl Open {
    fn new(start: Tick, parent: Option<Id>) -> Self {
        Self {
            start,
            parent,
            children: 0,
            fields: 0,
            latest: start,
            next: [0; crate::MAX_SEQUENCES],
            links: 0,
            stamp: 0,
        }
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct Field {
    pub field: FieldId,
    pub value: Value,
    pub span: Option<Span>,
    pub driver: Option<Role>,
}

impl Field {
    /// Field `field` holding `value`, over no span.
    pub fn new(field: FieldId, value: Value) -> Self {
        Self {
            field,
            value,
            span: None,
            driver: None,
        }
    }
}

/// An item as it closed: what a view counts of a forward pass that keeps no items
/// (`Host::tally`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Closed {
    pub id: Id,
    pub start: Tick,
    pub end: Tick,
    pub cut: Option<Cut>,
    pub status: Status,
    /// Whether a field of it holds a value it could not know.
    pub unknown: bool,
    /// The item it is a part of, if any.
    pub parent: Option<Id>,
}

impl Closed {
    /// What `item` closed as; None while it is open.
    pub fn of(item: &Item) -> Option<Self> {
        Some(Self {
            id: item.id,
            start: item.start,
            end: item.end?,
            cut: item.cut,
            status: item.status?,
            unknown: (item.fields.iter()).any(|f| matches!(f.value, Value::Unknown { .. })),
            parent: item.parent,
        })
    }
}

#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Item {
    pub id: Id,
    pub parent: Option<Id>,
    pub start: Tick,
    pub end: Option<Tick>,
    pub cut: Option<Cut>,
    pub status: Option<Status>,
    pub fields: Vec<Field>,
    pub seqs: Vec<(SeqId, Vec<Element>)>,
    pub links: Vec<(LinkId, Ref)>,
}

impl Item {
    /// The observed end. A cut has only a drawing extent.
    pub fn recorded_end(&self) -> Option<Tick> {
        self.end.filter(|_| self.cut.is_none())
    }

    /// An item of `id` from `start`, still open and holding nothing: what a stacked decoder
    /// builds of an item it read in pieces, to label it as its own analysis would.
    pub fn new(id: Id, start: Tick) -> Self {
        Self {
            id,
            parent: None,
            start,
            end: None,
            cut: None,
            status: None,
            fields: vec![],
            seqs: vec![],
            links: vec![],
        }
    }

    pub fn field(&self, f: FieldId) -> Option<&Field> {
        self.fields.iter().find(|x| x.field == f)
    }

    pub fn seq(&self, s: SeqId) -> &[Element] {
        self.seqs
            .iter()
            .find(|x| x.0 == s)
            .map_or(&[], |x| x.1.as_slice())
    }

    /// Whether the item holds its anchor, the tick its citation names: it starts at or before
    /// the anchor and ends after it, or, of no length, lies at it, as a store's keep span of one
    /// tick there meets it. Open, it holds an anchor it starts at or before. The host lets a
    /// decoder anchor an item past its end, and an alias of such an item resolves to nothing
    /// (ANNOTATIONS.md, "Decoded items").
    pub fn holds_anchor(&self) -> bool {
        let a = self.id.anchor;
        let at = Span {
            start: a,
            end: a.saturating_add(1),
        };
        self.start <= a && self.end.is_none_or(|end| meets(self.start, end, &at))
    }

    /// Why an alias of the item resolves to nothing where it doesn't hold its anchor
    /// (`holds_anchor`), as `annotations check` and a view say it.
    pub fn off_anchor(&self) -> String {
        let end = (self.end).map_or_else(|| "open".to_owned(), |e| e.to_string());
        format!(
            "the item there doesn't hold its anchor: it lies over {}..{end} of its timeline",
            self.start
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Counts {
    pub ops: u64,
    pub opens: u64,
    pub sets: u64,
    pub spanned_sets: u64,
    pub extends: u64,
    pub elements: u64,
    pub links: u64,
    pub closes: u64,
    pub incomplete: u64,
    pub peak_open: usize,
    /// Every op so far, in order, hashed, to compare two runs' output: different digests mean
    /// different output. Stable across builds. 0 of a decoder on `contract`, whose items come whole.
    pub digest: u64,
}

/// FNV-1a over bytes, and its step over whole words: a digest that stays the same across builds
/// and platforms.
struct Fnv(u64);

impl Fnv {
    fn bytes(&mut self, b: &[u8]) {
        for &x in b {
            self.0 ^= u64::from(x);
            self.0 = self.0.wrapping_mul(0x100_0000_01b3);
        }
    }
    /// A whole word in one step, rotated after the multiply so its high bits reach the low ones.
    fn u64(&mut self, v: u64) {
        self.0 = (self.0 ^ v).wrapping_mul(0x100_0000_01b3).rotate_left(29);
    }
    fn i64(&mut self, v: i64) {
        self.u64(v as u64);
    }
    fn id(&mut self, id: &Id) {
        self.i64(id.anchor);
        self.u64(u64::from(id.kind.0));
        self.u64(u64::from(id.disc));
    }
    fn span(&mut self, s: &Option<Span>) {
        match s {
            None => self.bytes(&[0]),
            Some(s) => {
                self.bytes(&[1]);
                self.i64(s.start);
                self.i64(s.end);
            }
        }
    }
    fn value(&mut self, v: &Value) {
        match v {
            Value::Phase => self.bytes(&[0]),
            Value::Bool(b) => self.bytes(&[1, u8::from(*b)]),
            Value::Word { value, bits } => {
                self.bytes(&[2, *bits]);
                self.u64(*value);
            }
            Value::Name(n) => {
                self.bytes(&[3]);
                self.u64(u64::from(*n));
            }
            Value::Text(t) => {
                self.bytes(&[4]);
                self.u64(t.len() as u64);
                self.bytes(t.as_bytes());
            }
            Value::Bits { bytes, bits } => {
                self.bytes(&[5]);
                self.u64(u64::from(*bits));
                self.bytes(bytes);
            }
            Value::Unknown { reason, needs } => {
                self.bytes(&[6]);
                self.u64(u64::from(reason.0));
                self.u64(needs.map_or(u64::MAX, |n| u64::from(n.0)));
            }
        }
    }
    fn op(&mut self, op: &Op) {
        self.bytes(&[op.letter() as u8]);
        self.id(op.id());
        match op {
            Op::Open { parent, start, .. } => {
                match parent {
                    None => self.bytes(&[0]),
                    Some(p) => {
                        self.bytes(&[1]);
                        self.id(p);
                    }
                }
                self.i64(*start);
            }
            Op::Set {
                field,
                value,
                span,
                driver,
                ..
            } => {
                self.u64(u64::from(field.0));
                self.value(value);
                self.span(span);
                self.u64(driver.map_or(u64::MAX, |d| u64::from(d.0)));
            }
            Op::Extend {
                seq,
                offset,
                elements,
                ..
            } => {
                self.u64(u64::from(seq.0));
                self.u64(u64::from(*offset));
                for e in elements {
                    self.bytes(&[e.value]);
                    match e.at {
                        crate::Observation::Wire(t) => {
                            self.bytes(&[0]);
                            self.i64(t);
                        }
                        crate::Observation::Upstream { id, seq, index } => {
                            self.bytes(&[1]);
                            self.id(&id);
                            self.u64(u64::from(seq.0));
                            self.u64(u64::from(index));
                        }
                    }
                    self.span(&Some(e.cell));
                }
            }
            Op::Link { link, other, .. } => {
                self.u64(u64::from(link.0));
                match other {
                    Ref::Own(o) => {
                        self.bytes(&[0]);
                        self.id(o);
                    }
                    Ref::Upstream(o) => {
                        self.bytes(&[1]);
                        self.id(o);
                    }
                }
            }
            Op::Close {
                end, status, cut, ..
            } => {
                match cut {
                    None => self.bytes(&[0]),
                    Some(Cut::Gap) => self.bytes(&[1]),
                    Some(Cut::RecordingEnd) => self.bytes(&[2]),
                    Some(Cut::TooDense) => self.bytes(&[3]),
                }
                self.i64(*end);
                match status {
                    Status::Complete => self.bytes(&[0]),
                    Status::Incomplete(c) => {
                        self.bytes(&[1]);
                        self.u64(u64::from(c.0));
                    }
                }
            }
        }
    }
}

/// The open items as a batch changes them, in place: each item it touches is backed up once into
/// `undo` first, so a refused batch is put back without copying every open item.
struct Staged<'a> {
    open: &'a mut HashMap<Id, Open>,
    undo: &'a mut Vec<(Id, Option<Open>)>,
    batch: u64,
}

impl Staged<'_> {
    fn len(&self) -> usize {
        self.open.len()
    }

    fn contains(&self, id: &Id) -> bool {
        self.open.contains_key(id)
    }

    fn get_mut(&mut self, id: &Id) -> Option<&mut Open> {
        let o = self.open.get_mut(id)?;
        if o.stamp != self.batch {
            self.undo.push((*id, Some(o.clone())));
            o.stamp = self.batch;
        }
        Some(o)
    }

    fn insert(&mut self, id: Id, mut o: Open) {
        o.stamp = self.batch;
        self.undo.push((id, None));
        self.open.insert(id, o);
    }

    fn remove(&mut self, id: &Id) -> Option<Open> {
        self.get_mut(id)?;
        self.open.remove(id)
    }

    /// Puts back what the batch changed.
    fn rollback(&mut self) {
        while let Some((id, was)) = self.undo.pop() {
            match was {
                Some(o) => {
                    self.open.insert(id, o);
                }
                None => {
                    self.open.remove(&id);
                }
            }
        }
    }
}

/// The most ids a store's change log holds. A reader further behind than this reads the items
/// again in full.
pub const CHANGES_AT_MOST: usize = 1 << 18;

/// How far a store's changes had gone when a reader last took them in. Only the store it came
/// from answers it: another store, a clone included, has changes of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Revision {
    store: u64,
    at: u64,
}

static STORES: AtomicU64 = AtomicU64::new(0);

/// The ids a store's changes touched, oldest first, and the store's identity. A clone starts a
/// log of its own under a new identity: a checkpoint's copy, restored, is a store no reader has
/// read.
#[derive(Debug)]
struct Log {
    store: u64,
    ids: Vec<Id>,
    /// The revision before `ids[0]`.
    from: u64,
    /// Where the batch under way logged its first id, so an item that several of its ops touch
    /// one after another is logged once. No reader looks in during a batch.
    batch: usize,
    /// Whether a reader has asked how far the changes have gone. Until one has, none can ask
    /// what changed since, so nothing is logged: a forward pass that keeps nothing has no reader.
    read: AtomicBool,
}

impl Default for Log {
    fn default() -> Self {
        Self {
            store: STORES.fetch_add(1, Ordering::Relaxed),
            ids: Vec::new(),
            from: 0,
            batch: 0,
            read: AtomicBool::new(false),
        }
    }
}

impl Clone for Log {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl Log {
    fn revision(&self) -> Revision {
        self.read.store(true, Ordering::Relaxed);
        Revision {
            store: self.store,
            at: self.from + self.ids.len() as u64,
        }
    }

    fn start_batch(&mut self) {
        self.batch = self.ids.len();
    }

    fn touch(&mut self, id: Id) {
        if !*self.read.get_mut() {
            return;
        }
        if self.ids.len() > self.batch && self.ids.last() == Some(&id) {
            return;
        }
        self.ids.push(id);
        if self.ids.len() > CHANGES_AT_MOST {
            let half = CHANGES_AT_MOST / 2;
            self.ids.drain(..half);
            self.from += half as u64;
            self.batch = self.batch.saturating_sub(half);
        }
    }
}

/// Checks ops and keeps items: every open one, its fields and links, so that a checkpoint carries
/// what a later window needs of it, and once closed those that meet a retained span, and in a
/// host's store those that end past where the host has passed it. An item keeps the elements
/// whose cells meet a retained span.
#[derive(Clone, Debug, Default)]
pub struct Store {
    open: HashMap<Id, Open>,
    items: BTreeMap<Id, Item>,
    log: Log,
    pub keep: Vec<Span>,
    pub counts: Counts,
    /// Closed items that meet no retained span, by end, held until `pass` goes past their ends: a
    /// checkpoint taken meanwhile needs an item that ends past the input it had consumed.
    ahead: BTreeSet<(Tick, Id)>,
    /// Where `pass` last went. Until a host passes the store, such an item is dropped at once.
    passed: Option<Tick>,
    /// What the batch under way changed, to put back if it is refused.
    undo: Vec<(Id, Option<Open>)>,
    batch: u64,
    checked: admit::Checked,
    /// Each item as it closed, where the host tallies the run, until the host hands them over.
    pub(crate) tally: Option<Vec<Closed>>,
    /// Each item whole as it closed, where the host hands the run's items over, until it does.
    pub(crate) handed: Option<Vec<Item>>,
    /// The kinds it hands over, by kind; every kind where None.
    pub(crate) handed_kinds: Option<Vec<bool>>,
    /// How many fields each kind declares, by kind: the room an item takes for its fields when it
    /// is first given one. Empty, each item's fields grow as they come.
    pub(crate) fields_of: Vec<u8>,
}

impl Store {
    pub fn with_keep(keep: Vec<Span>) -> Self {
        Self {
            keep,
            ..Self::default()
        }
    }

    /// Every item held: those open, and those closed that it keeps.
    pub fn items(&self) -> &BTreeMap<Id, Item> {
        &self.items
    }

    /// How far its changes have gone, for a reader to ask `changed_since` later.
    pub fn revision(&self) -> Revision {
        self.log.revision()
    }

    /// The ids of the items changed since `since`, oldest first: opened, given a field, elements
    /// or a link, closed, or dropped. An id comes once for each batch that touched it, or more.
    /// Read each in `items`: one not there was dropped. None where `since` is another store's, or
    /// further back than the log holds (`CHANGES_AT_MOST`): read the items again in full.
    pub fn changed_since(&self, since: Revision) -> Option<&[Id]> {
        if since.store != self.log.store || since.at < self.log.from {
            return None;
        }
        let k = usize::try_from(since.at - self.log.from).ok()?;
        self.log.ids.get(k..)
    }

    /// Keeps only the items `keep` holds to, logging each one dropped.
    pub(crate) fn retain(&mut self, mut keep: impl FnMut(&Item) -> bool) {
        self.log.start_batch();
        let log = &mut self.log;
        self.items.retain(|id, i| {
            let kept = keep(i);
            if !kept {
                log.touch(*id);
            }
            kept
        });
    }

    pub fn open_count(&self) -> usize {
        self.open.len()
    }

    /// Open item `id`'s bookkeeping a checkpoint keeps: where the latest of its spans, elements
    /// and closed children ends, and each sequence's elements so far, by index.
    #[cfg(feature = "record")]
    pub(crate) fn open_state(&self, id: &Id) -> Option<OpenState> {
        self.open.get(id).map(|o| (o.latest, o.next))
    }

    /// A store holding `items` as a checkpoint gives them: those open with their bookkeeping
    /// (`open_state`), and those closed, which it drops once a pass goes past their ends, as it
    /// does those it closes. Each item's parent and children are held as its open ones give them.
    #[cfg(feature = "record")]
    pub(crate) fn restored(items: Vec<(Item, Option<OpenState>)>, keep: Vec<Span>) -> Self {
        let mut s = Self::with_keep(keep);
        for (item, open) in items {
            let id = item.id;
            match open {
                Some((latest, next)) => {
                    let fields = (item.fields.iter()).fold(0u32, |b, f| {
                        b | 1u32.checked_shl(u32::from(f.field.0)).unwrap_or(0)
                    });
                    s.open.insert(
                        id,
                        Open {
                            start: item.start,
                            parent: item.parent,
                            children: 0,
                            fields,
                            latest,
                            next,
                            links: item.links.len(),
                            stamp: 0,
                        },
                    );
                }
                None => {
                    if let Some(end) = item.end {
                        s.ahead.insert((end, id));
                    }
                }
            }
            s.items.insert(id, item);
        }
        let parents: Vec<Id> = s.open.values().filter_map(|o| o.parent).collect();
        for p in parents {
            if let Some(o) = s.open.get_mut(&p) {
                o.children = o.children.saturating_add(1);
            }
        }
        s
    }

    /// The ids of the items open.
    #[cfg(feature = "record")]
    pub(crate) fn open_ids(&self) -> Vec<Id> {
        self.open.keys().copied().collect()
    }

    /// Puts closed `item` in place of the open item of its id, logging it, and returns whether one
    /// was open: a decode record's closed summary item, where a window chain that takes no more
    /// turns holds it open. For a store that applies no batch after it: an open parent's count of
    /// its open children stays as it was.
    #[cfg(feature = "record")]
    pub(crate) fn close_from(&mut self, item: Item) -> bool {
        if item.end.is_none() || self.open.remove(&item.id).is_none() {
            return false;
        }
        self.log.start_batch();
        self.log.touch(item.id);
        self.items.insert(item.id, item);
        true
    }

    /// Drops the items open that start at `end` or after, logging them: for a window chain that takes
    /// no more turns, whose window ends there.
    #[cfg(feature = "record")]
    pub(crate) fn drop_open_from(&mut self, end: Tick) {
        let past = self.open.iter().filter(|(_, o)| o.start >= end);
        let past: Vec<Id> = past.map(|(id, _)| *id).collect();
        if past.is_empty() {
            return;
        }
        self.log.start_batch();
        for id in past {
            self.open.remove(&id);
            self.items.remove(&id);
            self.log.touch(id);
        }
    }

    /// Puts closed `item` in, logging it: for a store of closed items alone, as a view keeps the
    /// summary items a forward pass hands over (`Host::hand_over_summaries`). Such a store applies
    /// no batch.
    pub fn put_closed(&mut self, item: Item) {
        debug_assert!(item.end.is_some(), "a closed item");
        self.log.start_batch();
        self.log.touch(item.id);
        self.items.insert(item.id, item);
    }

    /// Where the earliest open item starts: nothing before it can still change.
    pub fn earliest_open(&self) -> Option<Tick> {
        self.open.values().map(|o| o.start).min()
    }

    /// Where the earliest open item of the kinds that `of` takes starts.
    pub(crate) fn earliest_open_of(&self, of: impl Fn(KindId) -> bool) -> Option<Tick> {
        let open = self.open.iter().filter(|(id, _)| of(id.kind));
        open.map(|(_, o)| o.start).min()
    }

    /// About how many bytes the store holds, for a checkpoint budget: its open items, its kept
    /// items with their fields, elements and links, and what it has tallied or holds to hand
    /// over. An estimate, not an exact figure.
    pub fn bytes(&self) -> usize {
        use std::mem::size_of;
        let open = self.open.capacity() * (size_of::<Id>() + size_of::<Open>());
        let items: usize = (self.items.values())
            .map(|i| {
                let seqs: usize = (i.seqs.iter())
                    .map(|(_, e)| {
                        size_of::<(SeqId, Vec<Element>)>() + e.capacity() * size_of::<Element>()
                    })
                    .sum();
                size_of::<(Id, Item)>()
                    + i.fields.capacity() * size_of::<Field>()
                    + i.links.capacity() * size_of::<(LinkId, Ref)>()
                    + seqs
            })
            .sum();
        let log = self.log.ids.capacity() * size_of::<Id>();
        let tally = (self.tally.as_ref()).map_or(0, |t| t.capacity() * size_of::<Closed>());
        let handed = (self.handed.as_ref()).map_or(0, |h| h.capacity() * size_of::<Item>());
        size_of::<Self>()
            + open
            + items
            + log
            + tally
            + handed
            + self.keep.capacity() * size_of::<Span>()
    }

    /// Drops the closed items held past the retained spans whose ends are at or before `to`, and
    /// holds those that close from now on until a pass goes past their ends.
    pub(crate) fn pass(&mut self, to: Tick) {
        self.passed = Some(to);
        self.log.start_batch();
        while let Some(&(end, id)) = self.ahead.first() {
            if end > to {
                break;
            }
            self.ahead.pop_first();
            let keep = &self.keep;
            if (self.items.get(&id)).is_some_and(|i| !keep.iter().any(|s| meets(i.start, end, s))) {
                self.items.remove(&id);
                self.log.touch(id);
            }
        }
    }

    /// Applies a batch whole or not at all. Every op is checked against the open items as the
    /// batch leaves them so far before any is recorded. The whole batch is refused, at the op that
    /// does it, if it ever holds more than `at_most` items open. Returns the index of the first
    /// refused op.
    pub fn apply_batch(&mut self, ops: &[Op], at_most: usize) -> Result<(), (usize, Refused)> {
        self.batch = self.batch.wrapping_add(1);
        self.undo.clear();
        let mut staged = Staged {
            open: &mut self.open,
            undo: &mut self.undo,
            batch: self.batch,
        };
        let mut peak = staged.len();
        for (k, op) in ops.iter().enumerate() {
            let refused = match Self::check(&mut staged, &self.items, op) {
                Err(why) => Some(why),
                Ok(()) if staged.len() > at_most => Some(Refused::TooManyOpen {
                    open: staged.len(),
                    at_most,
                }),
                Ok(()) => None,
            };
            if let Some(why) = refused {
                staged.rollback();
                return Err((k, why));
            }
            peak = peak.max(staged.len());
        }
        self.undo.clear();
        self.log.start_batch();
        for op in ops {
            self.record(op);
        }
        self.counts.peak_open = self.counts.peak_open.max(peak);
        Ok(())
    }

    fn check(staged: &mut Staged, items: &BTreeMap<Id, Item>, op: &Op) -> Result<(), Refused> {
        match op {
            Op::Open { id, parent, start } => {
                if staged.contains(id) || items.contains_key(id) {
                    return Err(Refused::Reopened);
                }
                if let Some(p) = parent {
                    let p = staged.get_mut(p).ok_or(Refused::ParentNotOpen)?;
                    if *start < p.start {
                        return Err(Refused::OutsideParent);
                    }
                    p.children = p.children.saturating_add(1);
                }
                staged.insert(*id, Open::new(*start, *parent));
            }
            Op::Set {
                id,
                field,
                value,
                span,
                ..
            } => {
                let o = staged.get_mut(id).ok_or(Refused::NotOpen)?;
                let bit = 1u32
                    .checked_shl(u32::from(field.0))
                    .filter(|_| usize::from(field.0) < MAX_FIELDS)
                    .ok_or(Refused::TooManyFields)?;
                if o.fields & bit != 0 {
                    return Err(Refused::FieldTwice);
                }
                match value {
                    Value::Bits { bytes, bits }
                        if *bits > MAX_BITS || bytes.len() != bits.div_ceil(8) as usize =>
                    {
                        return Err(Refused::ValueTooLong);
                    }
                    // Lowest bit first: the last byte's bits past the length are padding.
                    Value::Bits { bytes, bits }
                        if bits % 8 != 0 && bytes.last().is_some_and(|b| b >> (bits % 8) != 0) =>
                    {
                        return Err(Refused::Padding);
                    }
                    Value::Text(t) if t.len() > MAX_TEXT => return Err(Refused::ValueTooLong),
                    _ => {}
                }
                if let Some(s) = span {
                    if s.start < o.start {
                        return Err(Refused::BeforeStart);
                    }
                    if s.end < s.start {
                        return Err(Refused::EndBeforeStart);
                    }
                    o.latest = o.latest.max(s.end);
                }
                o.fields |= bit;
            }
            Op::Extend {
                id,
                seq,
                offset,
                elements,
            } => {
                let o = staged.get_mut(id).ok_or(Refused::NotOpen)?;
                if elements.len() > MAX_CHUNK {
                    return Err(Refused::ChunkTooLong);
                }
                let slot = o
                    .next
                    .get_mut(usize::from(seq.0))
                    .ok_or(Refused::SequenceTooLong)?;
                let next = *slot;
                if *offset != next {
                    return Err(Refused::OffsetGap {
                        expected: next,
                        got: *offset,
                    });
                }
                for e in elements {
                    if e.cell.start < o.start {
                        return Err(Refused::BeforeStart);
                    }
                    if e.cell.end < e.cell.start {
                        return Err(Refused::EndBeforeStart);
                    }
                    o.latest = o.latest.max(e.cell.end);
                }
                let after = next
                    .checked_add(elements.len() as u32)
                    .ok_or(Refused::SequenceTooLong)?;
                if let Some(slot) = o.next.get_mut(usize::from(seq.0)) {
                    *slot = after;
                }
            }
            Op::Link { id, .. } => {
                let o = staged.get_mut(id).ok_or(Refused::NotOpen)?;
                if o.links >= MAX_LINKS {
                    return Err(Refused::TooManyLinks);
                }
                o.links += 1;
            }
            Op::Close { id, end, .. } => {
                let o = staged.get_mut(id).ok_or(Refused::NotOpen)?;
                if *end < o.start {
                    return Err(Refused::EndBeforeStart);
                }
                if o.latest > *end {
                    return Err(Refused::PastEnd);
                }
                if o.children > 0 {
                    return Err(Refused::ChildOpen);
                }
                if let Some(p) = staged.remove(id).and_then(|o| o.parent)
                    && let Some(p) = staged.get_mut(&p)
                {
                    p.children = p.children.saturating_sub(1);
                    p.latest = p.latest.max(*end);
                }
            }
        }
        Ok(())
    }

    /// Records a checked op: counts it, keeps it where its item is retained, and logs its item.
    fn record(&mut self, op: &Op) {
        self.log.touch(*op.id());
        let c = &mut self.counts;
        c.ops += 1;
        let mut h = Fnv(c.digest ^ 0xcbf2_9ce4_8422_2325);
        h.op(op);
        c.digest = h.0;
        match op {
            Op::Open { id, parent, start } => {
                c.opens += 1;
                // Held while open, whatever the spans: a checkpoint taken now carries it, and a
                // window restored from that checkpoint keeps it if it meets the window.
                {
                    self.items.insert(
                        *id,
                        Item {
                            id: *id,
                            parent: *parent,
                            start: *start,
                            end: None,
                            cut: None,
                            status: None,
                            fields: vec![],
                            seqs: vec![],
                            links: vec![],
                        },
                    );
                }
            }
            Op::Set {
                id,
                field,
                value,
                span,
                driver,
            } => {
                c.sets += 1;
                if span.is_some() {
                    c.spanned_sets += 1;
                }
                if let Some(item) = self.items.get_mut(id) {
                    if item.fields.capacity() == 0
                        && let Some(&n) = self.fields_of.get(usize::from(id.kind.0))
                    {
                        item.fields.reserve_exact(usize::from(n));
                    }
                    item.fields.push(Field {
                        field: *field,
                        value: value.clone(),
                        span: *span,
                        driver: *driver,
                    });
                }
            }
            Op::Extend {
                id, seq, elements, ..
            } => {
                c.extends += 1;
                c.elements += elements.len() as u64;
                let keep = &self.keep;
                if let Some(item) = self.items.get_mut(id) {
                    let kept = (elements.iter())
                        .filter(|e| keep.iter().any(|s| meets(e.cell.start, e.cell.end, s)));
                    match item.seqs.iter_mut().find(|(s, _)| s == seq) {
                        Some((_, v)) => v.extend(kept.copied()),
                        None => {
                            let v: Vec<Element> = kept.copied().collect();
                            if !v.is_empty() {
                                item.seqs.push((*seq, v));
                            }
                        }
                    }
                }
            }
            Op::Link { id, link, other } => {
                c.links += 1;
                if let Some(item) = self.items.get_mut(id) {
                    item.links.push((*link, *other));
                }
            }
            Op::Close {
                id,
                end,
                status,
                cut,
            } => {
                c.closes += 1;
                if matches!(status, Status::Incomplete(_)) {
                    c.incomplete += 1;
                }
                if let Some(item) = self.items.get_mut(id) {
                    item.end = Some(*end);
                    item.status = Some(*status);
                    item.cut = *cut;
                    if let Some(tally) = &mut self.tally {
                        tally.extend(Closed::of(item));
                    }
                    let handed = (self.handed.as_mut())
                        .filter(|_| hands_over(self.handed_kinds.as_deref(), id.kind));
                    if self.keep.iter().any(|s| meets(item.start, *end, s)) {
                        if let Some(h) = handed {
                            h.push(item.clone());
                        }
                    } else {
                        match self.passed {
                            Some(p) if *end > p => {
                                if let Some(h) = handed {
                                    h.push(item.clone());
                                }
                                self.ahead.insert((*end, *id));
                            }
                            _ => match handed {
                                Some(h) => h.extend(self.items.remove(id)),
                                None => {
                                    self.items.remove(id);
                                }
                            },
                        }
                    }
                }
            }
        }
    }
}

/// Whether a store that hands over the items of `kinds`, every kind's where None, does `kind`'s.
fn hands_over(kinds: Option<&[bool]>, kind: KindId) -> bool {
    kinds.is_none_or(|k| k.get(usize::from(kind.0)).copied().unwrap_or(false))
}

/// Whether an item over `start..end` meets span `s`. An item of no length meets a span it lies in.
fn meets(start: Tick, end: Tick, s: &Span) -> bool {
    start < s.end && s.start < end.max(start.saturating_add(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An item holds its anchor from its start to before its end, and of no length, at its
    /// start; not one it ends at or before, nor one before its start. Open, from its start on.
    #[test]
    fn an_item_holds_its_anchor_where_a_tick_there_meets_it() {
        let item = |start: Tick, end: Option<Tick>, anchor: Tick| {
            let mut i = Item::new(Id::new(KindId(0), anchor), start);
            i.end = end;
            i.holds_anchor()
        };
        let rows = [
            (10, Some(20), 10, true),
            (10, Some(20), 19, true),
            (10, Some(20), 20, false),
            (10, Some(20), 30, false),
            (10, Some(10), 10, true),
            (10, Some(10), 11, false),
            (10, None, 10, true),
            (10, None, 1_000, true),
            (10, None, 9, false),
            (10, Some(20), 9, false),
        ];
        for (start, end, anchor, holds) in rows {
            assert_eq!(
                item(start, end, anchor),
                holds,
                "{start}..{end:?} anchored at {anchor}"
            );
        }
    }

    #[test]
    fn an_item_is_kept_where_it_meets_a_kept_span_wherever_it_starts() {
        let span = Span {
            start: 100,
            end: 200,
        };
        let mut store = Store::with_keep(vec![span]);
        let item = |anchor| Id::new(KindId(0), anchor);
        let ops = |anchor: Tick, end: Tick| {
            [
                Op::Open {
                    id: item(anchor),
                    parent: None,
                    start: anchor,
                },
                Op::Close {
                    cut: None,
                    id: item(anchor),
                    end,
                    status: Status::Complete,
                },
            ]
        };
        for (start, end) in [
            (50, 120),
            (150, 160),
            (180, 250),
            (20, 300),
            (40, 90),
            (200, 210),
            (170, 170),
            (70, 100),
        ] {
            store.apply_batch(&ops(start, end), 8).unwrap();
        }
        let kept: Vec<Tick> = store.items.keys().map(|id| id.anchor).collect();
        assert_eq!(kept, [20, 50, 150, 170, 180]);
        let open = Op::Open {
            id: item(60),
            parent: None,
            start: 60,
        };
        store.apply_batch(&[open], 8).unwrap();
        assert!(
            store.items.contains_key(&item(60)),
            "open, it could still meet the span"
        );
    }

    #[test]
    fn a_bit_strings_padding_must_be_clear() {
        let id = Id::new(KindId(0), 0);
        let set = |bytes: Vec<u8>, bits| {
            let mut store = Store::default();
            let ops = [
                Op::Open {
                    id,
                    parent: None,
                    start: 0,
                },
                Op::Set {
                    id,
                    field: crate::FieldId(0),
                    value: Value::Bits {
                        bytes: bytes.into(),
                        bits,
                    },
                    span: None,
                    driver: None,
                },
            ];
            store.apply_batch(&ops, 8).map_err(|e| e.1)
        };
        assert_eq!(set(vec![0x0F], 4), Ok(()));
        assert_eq!(set(vec![0x1F], 4), Err(Refused::Padding));
        assert_eq!(set(vec![0xFF, 0x01], 9), Ok(()));
        assert_eq!(set(vec![0xFF, 0x03], 9), Err(Refused::Padding));
        assert_eq!(set(vec![0xFF], 8), Ok(()), "a whole byte has none");
    }

    #[test]
    fn an_item_open_at_a_checkpoint_is_kept_by_a_window_restored_from_it() {
        let id = Id::new(KindId(0), 100);
        let mut forward = Store::with_keep(vec![]);
        forward.pass(Tick::MIN);
        forward
            .apply_batch(
                &[Op::Open {
                    id,
                    parent: None,
                    start: 100,
                }],
                8,
            )
            .unwrap();
        let mut window = forward.clone();
        window.keep = vec![Span {
            start: 150,
            end: 200,
        }];
        let set = Op::Set {
            id,
            field: crate::FieldId(0),
            value: Value::Bool(true),
            span: None,
            driver: None,
        };
        let close = Op::Close {
            cut: None,
            id,
            end: 160,
            status: Status::Complete,
        };
        window
            .apply_batch(&[set.clone(), close.clone()], 8)
            .unwrap();
        assert!(
            window
                .items
                .get(&id)
                .is_some_and(|i| i.end == Some(160) && i.fields.len() == 1)
        );
        forward.apply_batch(&[set, close], 8).unwrap();
        forward.pass(159);
        assert!(
            forward.items.contains_key(&id),
            "held until the input passes its end"
        );
        forward.pass(160);
        assert!(
            forward.items.is_empty(),
            "closed, it meets no span of the forward pass"
        );
    }

    fn open(id: Id) -> Op {
        Op::Open {
            id,
            parent: None,
            start: id.anchor,
        }
    }

    fn close(id: Id, end: Tick) -> Op {
        Op::Close {
            cut: None,
            id,
            end,
            status: Status::Complete,
        }
    }

    fn changed(store: &Store, since: Revision) -> Vec<Tick> {
        let ids = store.changed_since(since).expect("the log reaches back");
        ids.iter().map(|i| i.anchor).collect()
    }

    /// Until a reader asks how far its changes have gone, a store logs nothing: no reader can
    /// ask about them.
    #[test]
    fn a_store_no_reader_has_asked_logs_nothing() {
        let id = |anchor| Id::new(KindId(0), anchor);
        let mut store = Store::default();
        store
            .apply_batch(&[open(id(1)), close(id(1), 2)], 8)
            .unwrap();
        store.retain(|_| false);
        assert_eq!(store.log.ids.capacity(), 0, "no reader yet");
        let r = store.revision();
        store
            .apply_batch(&[open(id(3)), close(id(3), 4)], 8)
            .unwrap();
        assert_eq!(changed(&store, r), [3]);
    }

    #[test]
    fn a_store_logs_each_item_a_batch_touches_and_each_it_drops() {
        let id = |anchor| Id::new(KindId(0), anchor);
        let mut store = Store::with_keep(vec![Span {
            start: 100,
            end: 200,
        }]);
        let before = store.revision();
        assert_eq!(changed(&store, before), Vec::<Tick>::new());
        let set = Op::Set {
            id: id(150),
            field: FieldId(0),
            value: Value::Bool(true),
            span: None,
            driver: None,
        };
        // Kept; then closed outside every kept span, and dropped at its close.
        let ops = [
            open(id(150)),
            set,
            close(id(150), 160),
            open(id(300)),
            close(id(300), 310),
        ];
        store.apply_batch(&ops, 8).unwrap();
        assert_eq!(
            changed(&store, before),
            [150, 300],
            "once each, though touched by several ops"
        );
        assert!(!store.items().contains_key(&id(300)));
        // Ops on two items interleaved log each again.
        let r = store.revision();
        let link = |at, other| Op::Link {
            id: id(at),
            link: LinkId(0),
            other: Ref::Own(id(other)),
        };
        store
            .apply_batch(&[open(id(170)), open(id(180)), link(170, 150)], 8)
            .unwrap();
        assert_eq!(changed(&store, r), [170, 180, 170]);
        // A refused batch changes nothing, so it logs nothing.
        let r = store.revision();
        store.apply_batch(&[close(id(150), 400)], 8).unwrap_err();
        assert_eq!(store.revision(), r);
        // Held for a checkpoint past where the host has passed it, then dropped by a later pass.
        store.pass(0);
        let r = store.revision();
        store
            .apply_batch(&[open(id(400)), close(id(400), 410)], 8)
            .unwrap();
        assert!(store.items().contains_key(&id(400)));
        assert_eq!(changed(&store, r), [400]);
        let r = store.revision();
        store.pass(500);
        assert!(!store.items().contains_key(&id(400)));
        assert_eq!(changed(&store, r), [400]);
        // A pass that drops nothing logs nothing; nor does dropping with nothing to drop.
        let r = store.revision();
        store.pass(600);
        store.retain(|_| true);
        assert_eq!(store.revision(), r);
        // What `retain` drops is logged.
        store
            .apply_batch(&[close(id(170), 175), close(id(180), 185)], 8)
            .unwrap();
        let r = store.revision();
        store.retain(|i| i.id != id(170) && i.id != id(150));
        assert_eq!(changed(&store, r), [150, 170]);
    }

    #[test]
    fn a_revision_is_answered_only_by_its_own_store() {
        let id = |anchor| Id::new(KindId(0), anchor);
        let mut store = Store::with_keep(vec![Span {
            start: 0,
            end: Tick::MAX,
        }]);
        store.apply_batch(&[open(id(1))], 8).unwrap();
        let read = store.revision();
        let mut copy = store.clone();
        assert_eq!(copy.items().len(), 1, "a clone holds the same items");
        assert!(
            copy.changed_since(read).is_none(),
            "a clone is another store"
        );
        assert_eq!(copy.changed_since(copy.revision()), Some(&[][..]));
        copy.apply_batch(&[open(id(2))], 8).unwrap();
        assert!(store.changed_since(copy.revision()).is_none());
        assert!(Store::default().changed_since(read).is_none());
        assert_eq!(changed(&store, read), Vec::<Tick>::new());
    }

    #[test]
    fn a_reader_further_back_than_the_log_holds_reads_the_items_again() {
        let id = |anchor| Id::new(KindId(0), anchor);
        let mut store = Store::with_keep(vec![Span {
            start: 0,
            end: Tick::MAX,
        }]);
        let first = store.revision();
        // As many as the log holds: a reader from before them still reads only what changed.
        let mut full = Store::with_keep(vec![Span {
            start: 0,
            end: Tick::MAX,
        }]);
        let before = full.revision();
        let ops: Vec<Op> = (0..CHANGES_AT_MOST as Tick)
            .flat_map(|k| [open(id(k)), close(id(k), k)])
            .collect();
        full.apply_batch(&ops, 8).unwrap();
        assert!(full.changed_since(before).is_some());
        let n = CHANGES_AT_MOST as Tick + 1;
        let ops: Vec<Op> = (0..n)
            .flat_map(|k| [open(id(k)), close(id(k), k)])
            .collect();
        store.apply_batch(&ops, 8).unwrap();
        assert!(store.changed_since(first).is_none());
        let r = store.revision();
        store
            .apply_batch(&[open(id(n)), close(id(n), n)], 8)
            .unwrap();
        assert_eq!(changed(&store, r), [n]);
        let logged = store.log.ids.len();
        assert!(logged <= CHANGES_AT_MOST, "{logged} ids logged");
    }
}
