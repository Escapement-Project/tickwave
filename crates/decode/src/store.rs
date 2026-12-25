//! One analysis's output as the host admits it: the open items, each checked against its lifecycle,
//! and whole items kept only where they meet a span a view asked for. A store logs
//! which items each change touched, so a view that keeps its own reading of them (an index, the
//! rows of a list) takes in only what changed.

use crate::output::{
    CutBy, Element, FieldId, Id, KindId, LinkId, MAX_LINKS, Ref, Role, SeqId, Span, Status, Tick,
    Value,
};
use foldhash::HashMap;

mod admit;

pub use admit::ItemFault;
#[cfg(feature = "record")]
pub(crate) use admit::holds;
pub(crate) use admit::{Seen, value};

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Why an item breaks its lifecycle.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Refused {
    #[error("the item is not open")]
    NotOpen,
    #[error("the parent is not open")]
    ParentNotOpen,
    #[error("the field was set before")]
    FieldTwice,
    #[error("the sequence is past what a count holds")]
    SequenceTooLong,
    #[error("a span or cell starts before its item")]
    BeforeStart,
    #[error("the item ends before what it holds")]
    PastEnd,
    #[error("an end before its start")]
    EndBeforeStart,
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
    /// An item that leaves more open than its analysis declares.
    #[error("{open} items open, past the {at_most} declared")]
    TooManyOpen { open: usize, at_most: usize },
}

/// What a checkpoint keeps of an open item's bookkeeping: where the latest of its spans, elements
/// and closed children ends, and each sequence's elements so far, by index.
#[cfg(feature = "record")]
pub(crate) type OpenState = (Tick, [u32; crate::MAX_SEQUENCES]);

/// Bookkeeping for an open item: enough to check what is yet to come of it, nothing more.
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
    pub cut: Option<CutBy>,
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
    pub cut: Option<CutBy>,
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

    /// An item of `id` from `start`, still open and holding nothing.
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
    /// Where the batch under way logged its first id, so an item it touches twice in a row is
    /// logged once. No reader looks in during a batch.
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

/// Checks items and keeps them: every open one, its fields and links, so that a checkpoint carries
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
    checked: admit::Checked,
    /// Each item as it closed, where the host tallies the run, until the host hands them over.
    pub(crate) tally: Option<Vec<Closed>>,
    /// Each item whole as it closed, where the host hands the run's items over, until it does.
    pub(crate) handed: Option<Vec<Item>>,
    /// The kinds it hands over, by kind; every kind where None.
    pub(crate) handed_kinds: Option<Vec<bool>>,
}

impl Store {
    pub fn with_keep(keep: Vec<Span>) -> Self {
        Self {
            keep,
            ..Self::default()
        }
    }

    /// Keeps, tallies and hands over what `was` did, whose place it takes.
    pub(crate) fn take_over(&mut self, was: Self) {
        self.keep = was.keep;
        self.tally = was.tally.map(|_| vec![]);
        self.handed = was.handed.map(|_| vec![]);
        self.handed_kinds = was.handed_kinds;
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
    pub(crate) fn restored(items: Vec<(Item, Option<OpenState>)>) -> Self {
        let mut s = Self::default();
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
    /// was open: a decode record's closed summary item, where a window chain that has settled holds
    /// it open. For a store that takes no batch after it: an open parent's count of its open
    /// children stays as it was.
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

    /// Drops the items open that start at `end` or after, logging them: for a window chain that
    /// has settled, whose window ends there.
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
    use crate::contract::{Out, Val};
    use crate::schema::{FieldDecl, FieldType, KindDecl, LinkDecl, LinkTo, Schema};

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

    const K: KindId = KindId(0);

    fn id(anchor: Tick) -> Id {
        Id::new(K, anchor)
    }

    fn span(start: Tick, end: Tick) -> Span {
        Span { start, end }
    }

    /// Has `store` take what `f` gives of a kind with bits and a link.
    fn fill(store: &mut Store, f: impl FnOnce(&mut Out<'_>)) -> Result<(), String> {
        let bits = FieldDecl::new("bits", FieldType::Bits { max: 16 });
        let to = LinkDecl::new("to", vec![LinkTo::Own("a".into())]);
        let kind = KindDecl::new("a").with_fields(vec![bits]);
        let schema = Schema::new(vec![kind.with_links(vec![to])]).with_open_at_most(4);
        store.fill(&schema, None, f)
    }

    /// Gives `store` a whole item.
    fn put(store: &mut Store, start: Tick, end: Tick) {
        fill(store, |out| {
            out.item(K, start).close(end);
        })
        .unwrap();
    }

    fn open(store: &mut Store, start: Tick) {
        fill(store, |out| drop(out.item(K, start))).unwrap();
    }

    fn close(store: &mut Store, anchor: Tick, end: Tick) -> Result<(), String> {
        fill(store, |out| {
            out.again(id(anchor)).close(end);
        })
    }

    #[test]
    fn an_item_is_kept_where_it_meets_a_kept_span_wherever_it_starts() {
        let mut store = Store::with_keep(vec![span(100, 200)]);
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
            put(&mut store, start, end);
        }
        let kept: Vec<Tick> = store.items.keys().map(|id| id.anchor).collect();
        assert_eq!(kept, [20, 50, 150, 170, 180]);
        open(&mut store, 60);
        assert!(
            store.items.contains_key(&id(60)),
            "open, it could still meet the span"
        );
    }

    #[test]
    fn a_store_takes_whole_items_up_to_the_first_it_refuses() {
        let mut store = Store::with_keep(vec![span(0, 100)]);
        let refused = fill(&mut store, |out| {
            out.item(K, 10).close(20);
            out.item(K, 30).close(25);
            out.item(K, 40).close(50);
        });
        assert!(refused.unwrap_err().contains("an end before its start"));
        let anchors = |s: &Store| s.items.keys().map(|id| id.anchor).collect::<Vec<_>>();
        assert_eq!(anchors(&store), [10]);
        let again = fill(&mut store, |out| {
            out.item(K, 10).close(20);
        });
        assert!(again.unwrap_err().contains("is there already"));
        assert!(close(&mut store, 10, 20).is_err(), "it isn't open");
    }

    #[test]
    fn a_bit_strings_padding_must_be_clear() {
        let set = |bytes: &[u8], bits| {
            let bits = Val::Bits(bytes, bits);
            fill(&mut Store::default(), |out| {
                out.item(K, 0).set(FieldId(0), bits);
            })
        };
        let padding = |r: Result<(), String>| r.is_err_and(|e| e.contains("padding"));
        assert_eq!(set(&[0x0F], 4), Ok(()));
        assert!(padding(set(&[0x1F], 4)));
        assert_eq!(set(&[0xFF, 0x01], 9), Ok(()));
        assert!(padding(set(&[0xFF, 0x03], 9)));
        assert_eq!(set(&[0xFF], 8), Ok(()), "a whole byte has none");
    }

    #[test]
    fn an_item_open_at_a_checkpoint_is_kept_by_a_window_restored_from_it() {
        let mut forward = Store::with_keep(vec![]);
        forward.pass(Tick::MIN);
        open(&mut forward, 100);
        let mut window = forward.clone();
        window.keep = vec![span(150, 200)];
        let end = |store: &mut Store| {
            fill(store, |out| {
                let mut item = out.again(id(100));
                item.set(FieldId(0), Val::Bits(&[1], 1));
                item.close(160);
            })
            .unwrap();
        };
        end(&mut window);
        assert!(
            (window.items.get(&id(100))).is_some_and(|i| i.end == Some(160) && i.fields.len() == 1)
        );
        end(&mut forward);
        forward.pass(159);
        assert!(
            forward.items.contains_key(&id(100)),
            "held until the input passes its end"
        );
        forward.pass(160);
        assert!(
            forward.items.is_empty(),
            "closed, it meets no span of the forward pass"
        );
    }

    fn changed(store: &Store, since: Revision) -> Vec<Tick> {
        let ids = store.changed_since(since).expect("the log reaches back");
        ids.iter().map(|i| i.anchor).collect()
    }

    /// Until a reader asks how far its changes have gone, a store logs nothing: no reader can
    /// ask about them.
    #[test]
    fn a_store_no_reader_has_asked_logs_nothing() {
        let mut store = Store::default();
        put(&mut store, 1, 2);
        store.retain(|_| false);
        assert_eq!(store.log.ids.capacity(), 0, "no reader yet");
        let r = store.revision();
        put(&mut store, 3, 4);
        assert_eq!(changed(&store, r), [3]);
    }

    #[test]
    fn a_store_logs_each_item_a_batch_touches_and_each_it_drops() {
        let mut store = Store::with_keep(vec![span(100, 200)]);
        let before = store.revision();
        assert_eq!(changed(&store, before), Vec::<Tick>::new());
        // Kept, and added to; then closed outside every kept span, and dropped at its close.
        fill(&mut store, |out| {
            let held = out.item(K, 150).id();
            out.again(held).close(160);
            out.item(K, 300).close(310);
        })
        .unwrap();
        assert_eq!(
            changed(&store, before),
            [150, 300],
            "once each, though touched twice in a row"
        );
        assert!(!store.items().contains_key(&id(300)));
        // Two items added to in turns are each logged again.
        let r = store.revision();
        fill(&mut store, |out| {
            let first = out.item(K, 170).id();
            out.item(K, 180);
            out.again(first).link(LinkId(0), Ref::Own(id(150)));
        })
        .unwrap();
        assert_eq!(changed(&store, r), [170, 180, 170]);
        // An item refused changes nothing, so it logs nothing.
        let r = store.revision();
        close(&mut store, 150, 400).unwrap_err();
        assert_eq!(store.revision(), r);
        // Held for a checkpoint past where the host has passed it, then dropped by a later pass.
        store.pass(0);
        let r = store.revision();
        put(&mut store, 400, 410);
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
        close(&mut store, 170, 175).unwrap();
        close(&mut store, 180, 185).unwrap();
        let r = store.revision();
        store.retain(|i| i.id != id(170) && i.id != id(150));
        assert_eq!(changed(&store, r), [150, 170]);
    }

    #[test]
    fn a_revision_is_answered_only_by_its_own_store() {
        let mut store = Store::with_keep(vec![span(0, Tick::MAX)]);
        open(&mut store, 1);
        let read = store.revision();
        let mut copy = store.clone();
        assert_eq!(copy.items().len(), 1, "a clone holds the same items");
        assert!(
            copy.changed_since(read).is_none(),
            "a clone is another store"
        );
        assert_eq!(copy.changed_since(copy.revision()), Some(&[][..]));
        open(&mut copy, 2);
        assert!(store.changed_since(copy.revision()).is_none());
        assert!(Store::default().changed_since(read).is_none());
        assert_eq!(changed(&store, read), Vec::<Tick>::new());
    }

    #[test]
    fn a_reader_further_back_than_the_log_holds_reads_the_items_again() {
        let filled = |n: usize| {
            let mut store = Store::with_keep(vec![span(0, Tick::MAX)]);
            let first = store.revision();
            fill(&mut store, |out| {
                for k in 0..n as Tick {
                    out.item(K, k).close(k);
                }
            })
            .unwrap();
            (store, first)
        };
        // As many as the log holds: a reader from before them still reads only what changed.
        let (full, before) = filled(CHANGES_AT_MOST);
        assert!(full.changed_since(before).is_some());
        let n = CHANGES_AT_MOST + 1;
        let (mut store, first) = filled(n);
        assert!(store.changed_since(first).is_none());
        let r = store.revision();
        put(&mut store, n as Tick, n as Tick);
        assert_eq!(changed(&store, r), [n as Tick]);
        let logged = store.log.ids.len();
        assert!(logged <= CHANGES_AT_MOST, "{logged} ids logged");
    }
}
