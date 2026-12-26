//! What a decoder emits: items, each built whole in one go or left open for a later frame.

use super::{Breach, Broke};
use crate::output::{
    Cause, CutBy, Element, FieldId, Id, KindId, LinkId, MAX_BITS, MAX_TEXT, Need, Reason, Ref,
    Role, SeqId, Span, Status, Tick,
};
use serde::{Deserialize, Serialize};

/// A field's value. Text and bits are borrowed, and copied as the field is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Val<'a> {
    /// A spanned part that carries no value, such as a turnaround.
    Phase,
    Bool(bool),
    /// A number, as wide as its field declares.
    Word(u64),
    /// An enumerated value, by its index in the field's names.
    Name(u16),
    Text(&'a str),
    /// So many bits, the first shifted in the lowest of the first byte. A label writes them as the
    /// digits of one number, the last bit first: bytes 11 22 33 44 as `44332211`. Bytes to be read
    /// in the order they were sent are a [`Val::Text`].
    Bits(&'a [u8], u32),
    Unknown(Reason, Option<Need>),
}

impl From<bool> for Val<'_> {
    fn from(b: bool) -> Self {
        Val::Bool(b)
    }
}

impl<'a> From<&'a str> for Val<'a> {
    fn from(t: &'a str) -> Self {
        Val::Text(t)
    }
}

impl From<Reason> for Val<'_> {
    fn from(why: Reason) -> Self {
        Val::Unknown(why, None)
    }
}

/// A value in a batch: `Val`, what it borrowed copied to the batch's bytes.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Held {
    Phase,
    Bool(bool),
    Word(u64),
    Name(u16),
    Text { at: u32, len: u32 },
    Bits { at: u32, bits: u32 },
    Unknown(Reason, Option<Need>),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct FieldRec {
    pub field: FieldId,
    pub value: Held,
    pub span: Option<Span>,
    pub driver: Option<Role>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SeqRec {
    pub seq: SeqId,
    pub elements: Range,
    /// How many the sequence had before these. The host counts them.
    pub offset: u32,
}

/// A run of one of a batch's lists.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Range {
    pub(super) at: u32,
    pub(super) n: u32,
}

impl Range {
    pub fn of<T>(self, all: &[T]) -> &[T] {
        &all[self.at as usize..][..self.n as usize]
    }

    /// Its places in the list.
    pub fn places(self) -> std::ops::Range<usize> {
        let at = self.at as usize;
        at..at + self.n as usize
    }

    /// Adds `x`, moving the range to the end of `all` first where something else follows it.
    #[inline]
    pub(super) fn push<T: Copy>(&mut self, all: &mut Vec<T>, x: T) {
        let end = (self.at + self.n) as usize;
        if end != all.len() {
            let at = all.len();
            all.extend_from_within(self.at as usize..end);
            self.at = at as u32;
        }
        all.push(x);
        self.n += 1;
    }
}

/// An item, or what one frame adds to one left open.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ItemRec {
    pub id: Id,
    /// The tick of the frame that gave it.
    pub given: Tick,
    /// The host puts back the parent and start of an item an earlier frame opened.
    pub parent: Option<Id>,
    pub start: Tick,
    pub opens: bool,
    /// Built inside its parent (`Draft::child`), which comes after it.
    pub inside: bool,
    /// Its end, where this closes it.
    pub closes: Option<(Tick, Status, Option<CutBy>)>,
    pub fields: Range,
    pub seqs: Range,
    pub links: Range,
    /// The fields and links that earlier frames gave an item this closes, where the host puts them
    /// back for a decoder that reads it whole.
    pub earlier: (Range, Range),
}

/// What a call of a run emitted, flat, so that it's filled again without allocating. Its items are
/// in the order they closed or were left.
#[derive(Clone, Debug)]
pub struct Batch {
    pub(crate) items: Vec<ItemRec>,
    pub(crate) fields: Vec<FieldRec>,
    pub(crate) seqs: Vec<SeqRec>,
    pub(crate) elements: Vec<Element>,
    pub(crate) links: Vec<(LinkId, Ref)>,
    pub(super) bytes: Vec<u8>,
    /// The records after which a call ends.
    pub(super) room: usize,
}

/// The most records one frame gives.
pub(super) const FRAME_GIVES: usize = 1 << 20;

impl Default for Batch {
    fn default() -> Self {
        Self {
            items: vec![],
            fields: vec![],
            seqs: vec![],
            elements: vec![],
            links: vec![],
            bytes: vec![],
            room: 1 << 14,
        }
    }
}

impl Batch {
    pub fn clear(&mut self) {
        self.items.clear();
        self.fields.clear();
        self.seqs.clear();
        self.elements.clear();
        self.links.clear();
        self.bytes.clear();
    }

    #[inline]
    fn records(&self) -> usize {
        self.items.len()
            + self.fields.len()
            + self.seqs.len()
            + self.elements.len()
            + self.links.len()
    }

    #[inline]
    pub(super) fn hold(&mut self, value: Val<'_>) -> Held {
        let at = self.bytes.len() as u32;
        match value {
            Val::Phase => Held::Phase,
            Val::Bool(b) => Held::Bool(b),
            Val::Word(n) => Held::Word(n),
            Val::Name(n) => Held::Name(n),
            Val::Text(t) => {
                self.bytes.extend_from_slice(t.as_bytes());
                let len = t.len() as u32;
                Held::Text { at, len }
            }
            Val::Bits(b, bits) => {
                // As many bytes as the bits fill, whatever came with them.
                let n = bits.div_ceil(8) as usize;
                let given = &b[..n.min(b.len())];
                self.bytes.extend_from_slice(given);
                self.bytes.resize(at as usize + n, 0);
                Held::Bits { at, bits }
            }
            Val::Unknown(why, needs) => Held::Unknown(why, needs),
        }
    }

    /// Puts back what earlier frames gave item `k`: `fields` and `links`.
    pub(crate) fn put_back<'v>(
        &mut self,
        k: usize,
        fields: impl Iterator<Item = (FieldId, Val<'v>, Option<Span>, Option<Role>)>,
        links: &[(LinkId, Ref)],
    ) {
        let mut earlier = (Range::default(), Range::default());
        for (field, value, span, driver) in fields {
            let value = self.hold(value);
            let rec = FieldRec {
                field,
                value,
                span,
                driver,
            };
            earlier.0.push(&mut self.fields, rec);
        }
        for &link in links {
            earlier.1.push(&mut self.links, link);
        }
        self.items[k].earlier = earlier;
    }

    pub(crate) fn value(&self, held: Held) -> Val<'_> {
        let bytes = |at: u32, n: u32| &self.bytes[at as usize..][..n as usize];
        match held {
            Held::Phase => Val::Phase,
            Held::Bool(b) => Val::Bool(b),
            Held::Word(n) => Val::Word(n),
            Held::Name(n) => Val::Name(n),
            Held::Text { at, len } => {
                Val::Text(std::str::from_utf8(bytes(at, len)).unwrap_or_default())
            }
            Held::Bits { at, bits } => Val::Bits(bytes(at, bits.div_ceil(8)), bits),
            Held::Unknown(why, needs) => Val::Unknown(why, needs),
        }
    }
}

/// Each kind's last anchor, and how many of its items took it before: what tells apart the items
/// that share one, as a line that changes several times at a tick gives them.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Ids(Vec<Option<(Tick, u32)>>);

impl Ids {
    #[inline]
    fn next(&mut self, kind: KindId, anchor: Tick) -> Id {
        let k = usize::from(kind.0);
        if self.0.len() <= k {
            self.0.resize(k + 1, None);
        }
        let disc = match self.0[k] {
            Some((last, disc)) if last == anchor => disc.saturating_add(1),
            _ => 0,
        };
        self.0[k] = Some((anchor, disc));
        Id { anchor, kind, disc }
    }
}

/// Where a decoder puts its items.
///
/// The host numbers the items of a kind that share an anchor as they come. A decoder that goes back
/// to an anchor the kind had before its last gives an id twice, which the host refuses.
pub struct Out<'a> {
    batch: &'a mut Batch,
    ids: &'a mut Ids,
    /// The frame's tick.
    at: Tick,
    /// Where what the frame emits may start, at the earliest.
    floor: Tick,
    pub(super) broke: Option<Breach>,
}

impl Out<'_> {
    /// An item of `kind` from `start`, anchored there. It starts no earlier than its frame, or than
    /// what the decoder `holds`.
    pub fn item(&mut self, kind: KindId, start: Tick) -> Draft<'_> {
        self.anchored(kind, start, start)
    }

    /// An item anchored at `anchor`, where a citation should name a tick after its start.
    pub fn anchored(&mut self, kind: KindId, start: Tick, anchor: Tick) -> Draft<'_> {
        let id = self.ids.next(kind, anchor);
        self.build(id, start, true)
    }

    /// More of item `id`, which an earlier frame left open.
    pub fn again(&mut self, id: Id) -> Draft<'_> {
        self.build(id, 0, false)
    }

    fn build(&mut self, id: Id, start: Tick, opens: bool) -> Draft<'_> {
        let mut item = Draft {
            batch: self.batch,
            ids: self.ids,
            floor: self.floor,
            broke: &mut self.broke,
            rec: ItemRec::new(id, self.at, None, start, opens),
        };
        if opens {
            item.starts(start);
            // The item is held to the frame, and the host holds what's in it to the item.
            item.floor = Tick::MIN;
        }
        item
    }
}

impl ItemRec {
    fn new(id: Id, given: Tick, parent: Option<Id>, start: Tick, opens: bool) -> Self {
        Self {
            id,
            given,
            parent,
            start,
            opens,
            inside: false,
            closes: None,
            fields: Range::default(),
            seqs: Range::default(),
            links: Range::default(),
            earlier: Default::default(),
        }
    }
}

/// An item being built. It goes to the host once this is dropped: ended by `close`, `incomplete`,
/// `cut` or `end`, and otherwise left open for a later frame ([`Out::again`]).
pub struct Draft<'a> {
    batch: &'a mut Batch,
    ids: &'a mut Ids,
    floor: Tick,
    broke: &'a mut Option<Breach>,
    rec: ItemRec,
}

impl Draft<'_> {
    pub fn id(&self) -> Id {
        self.rec.id
    }

    /// Makes it a part of `parent`, which an earlier frame left open.
    pub fn within(mut self, parent: Id) -> Self {
        self.rec.parent = Some(parent);
        self
    }

    pub fn set<'v>(&mut self, field: FieldId, value: impl Into<Val<'v>>) -> &mut Self {
        self.put(field, value.into(), None, None)
    }

    /// A field over a span of its own.
    pub fn part<'v>(&mut self, field: FieldId, value: impl Into<Val<'v>>, span: Span) -> &mut Self {
        self.put(field, value.into(), Some(span), None)
    }

    /// A field over a span of its own, which `driver` drives the line through.
    pub fn driven<'v>(
        &mut self,
        field: FieldId,
        value: impl Into<Val<'v>>,
        span: Span,
        driver: Role,
    ) -> &mut Self {
        self.put(field, value.into(), Some(span), Some(driver))
    }

    #[inline]
    fn put(
        &mut self,
        field: FieldId,
        value: Val<'_>,
        span: Option<Span>,
        driver: Option<Role>,
    ) -> &mut Self {
        if let Some(s) = span {
            self.starts(s.start);
        }
        if matches!(value, Val::Text(t) if t.len() > MAX_TEXT)
            || matches!(value, Val::Bits(_, n) if n > MAX_BITS)
        {
            self.broke.get_or_insert(Breach::TooMuch);
            return self;
        }
        let rec = FieldRec {
            field,
            value: self.batch.hold(value),
            span,
            driver,
        };
        self.rec.fields.push(&mut self.batch.fields, rec);
        self
    }

    /// More elements of sequence `seq`, after those it has.
    pub fn elements(
        &mut self,
        seq: SeqId,
        elements: impl IntoIterator<Item = Element>,
    ) -> &mut Self {
        let at = self.batch.elements.len();
        let elements = elements.into_iter().take(FRAME_GIVES + 1);
        self.batch.elements.extend(elements);
        let new = &self.batch.elements[at..];
        if self.floor > Tick::MIN
            && let Some(first) = new.iter().map(|e| e.cell.start).min()
        {
            self.starts(first);
        }
        let n = self.batch.elements.len() - at;
        let rec = SeqRec {
            seq,
            elements: Range {
                at: at as u32,
                n: n as u32,
            },
            offset: 0,
        };
        self.rec.seqs.push(&mut self.batch.seqs, rec);
        self
    }

    pub fn link(&mut self, link: LinkId, to: Ref) -> &mut Self {
        self.rec.links.push(&mut self.batch.links, (link, to));
        self
    }

    /// A part of it that is an item of its own kind. It ends before this one does.
    pub fn child(&mut self, kind: KindId, start: Tick) -> Draft<'_> {
        self.starts(start);
        let id = self.ids.next(kind, start);
        Draft {
            batch: self.batch,
            ids: self.ids,
            floor: Tick::MIN,
            broke: self.broke,
            rec: ItemRec {
                inside: true,
                ..ItemRec::new(id, self.rec.given, Some(self.rec.id), start, true)
            },
        }
    }

    #[inline]
    fn starts(&mut self, at: Tick) {
        if at < self.floor {
            self.broke.get_or_insert(Breach::Late);
        }
    }

    /// Ends it at `end`, complete.
    pub fn close(self, end: Tick) -> Id {
        self.end(end, Status::Complete, None)
    }

    /// Ends it at `end`, incomplete for `cause`, by something the recording shows.
    pub fn incomplete(self, end: Tick, cause: Cause) -> Id {
        self.end(end, Status::Incomplete(cause), None)
    }

    /// Ends it as the input does: `end` says only how far to draw it.
    pub fn cut(self, end: Tick, status: Status, by: CutBy) -> Id {
        self.end(end, status, Some(by))
    }

    /// Ends it as `cut` does where there is one, and as `close` or `incomplete` does otherwise.
    pub fn end(mut self, end: Tick, status: Status, cut: Option<CutBy>) -> Id {
        self.rec.closes = Some((end, status, cut));
        self.rec.id
    }
}

impl Drop for Draft<'_> {
    #[inline]
    fn drop(&mut self) {
        self.batch.items.push(self.rec);
    }
}

/// What the frames of one call emit, each held to its rules as it comes, so that where a call ends
/// makes no difference to what is refused.
pub(crate) struct Giving<'a> {
    out: Out<'a>,
    /// The batch before the frame.
    items: usize,
    records: usize,
}

impl<'a> Giving<'a> {
    pub fn new(batch: &'a mut Batch, ids: &'a mut Ids) -> Self {
        Self {
            items: batch.items.len(),
            records: batch.records(),
            out: Out {
                batch,
                ids,
                at: Tick::MIN,
                floor: Tick::MIN,
                broke: None,
            },
        }
    }

    /// Has `f` emit what the frame, edge or item at `at` means, none of it from before `floor`. `f`
    /// gives where what its decoder then holds back may start, which is no earlier either. Whether
    /// the call has given enough; where a rule was broken, nothing `f` emitted stays.
    #[inline]
    pub fn frame(
        &mut self,
        at: Tick,
        floor: Tick,
        f: impl FnOnce(&mut Out<'_>) -> Tick,
    ) -> Result<bool, Broke> {
        (self.out.at, self.out.floor) = (at, floor);
        if f(&mut self.out) < floor {
            self.out.broke.get_or_insert(Breach::Back);
        }
        if self.out.broke.is_none() && self.out.batch.items.len() == self.items {
            return Ok(false);
        }
        let records = self.out.batch.records();
        if records - self.records > FRAME_GIVES {
            self.out.broke.get_or_insert(Breach::TooMuch);
        }
        if let Some(why) = self.out.broke.take() {
            self.out.batch.items.truncate(self.items);
            return Err(Broke { at, why });
        }
        (self.items, self.records) = (self.out.batch.items.len(), records);
        Ok(records >= self.out.batch.room)
    }
}
