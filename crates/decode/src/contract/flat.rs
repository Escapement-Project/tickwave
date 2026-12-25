//! What goes between a host and a decoder in a module of its own, as bytes: a wire run's input, a
//! stacked run's items and what a call gave. Every number is little-endian, and every record has one
//! size. [`crate::external`] says what each is for.
//!
//! The host reads a module's bytes as it reads a file: they are a batch it can index, or none.

#[cfg(feature = "guest")]
use super::{
    Edge, Raw,
    wire::{LINES_AT_MOST, Levels, Origin},
};
use super::{
    out::{Batch, FRAME_GIVES, FieldRec, Held, ItemRec, Range, SeqRec},
    run::{Input, Reads},
    state::TICK_BOUND,
};
use crate::output::{
    Cause, CutBy, Element, FieldId, Id, KindId, LinkId, MAX_BITS, MAX_TEXT, Need, Reason, Ref,
    Role, SeqId, Span, Status, Tick,
};

/// The bytes left to read. A read past them gives None.
pub(crate) struct From<'a>(pub &'a [u8]);

impl<'a> From<'a> {
    #[inline]
    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (now, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*now)
    }

    pub fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_le_bytes)
    }

    pub fn u64(&mut self) -> Option<u64> {
        self.array().map(u64::from_le_bytes)
    }

    pub fn i64(&mut self) -> Option<i64> {
        self.array().map(i64::from_le_bytes)
    }

    /// So many records of `N` bytes, which must be there: a count is held to the bytes.
    #[inline]
    fn records<const N: usize>(&mut self, n: usize) -> Option<&'a [[u8; N]]> {
        let (now, rest) = self.0.split_at_checked(n.checked_mul(N)?)?;
        self.0 = rest;
        Some(now.as_chunks().0)
    }

    #[cfg(feature = "guest")]
    pub fn ticks(&mut self, n: usize) -> Option<Vec<Tick>> {
        let all = self.records::<8>(n)?;
        Some(all.iter().map(|&r| i64::from_le_bytes(r)).collect())
    }
}

/// Room for `n` records of `N` bytes at the end of `out`.
#[inline]
fn room<const N: usize>(out: &mut Vec<u8>, n: usize) -> &mut [[u8; N]] {
    let at = out.len();
    out.resize(at + n * N, 0);
    out[at..].as_chunks_mut().0
}

/// A number's bytes at `at` in a record.
macro_rules! fields {
    ($($put:ident $get:ident $ty:ty;)*) => {$(
        #[inline]
        fn $put<const N: usize>(r: &mut [u8; N], at: usize, v: $ty) {
            r[at..at + size_of::<$ty>()].copy_from_slice(&v.to_le_bytes());
        }

        #[inline]
        fn $get<const N: usize>(r: &[u8; N], at: usize) -> $ty {
            let mut b = [0; size_of::<$ty>()];
            b.copy_from_slice(&r[at..at + size_of::<$ty>()]);
            <$ty>::from_le_bytes(b)
        }
    )*};
}

fields! {
    put16 get16 u16;
    put32 get32 u32;
    put64 get64 u64;
    puts64 gets64 i64;
}

pub(crate) fn put_cut(by: Option<CutBy>) -> u32 {
    match by {
        None => 0,
        Some(CutBy::Gap) => 1,
        Some(CutBy::RecordingEnd) => 2,
        Some(CutBy::TooDense) => 3,
    }
}

/// None where `n` says none of them.
pub(crate) fn get_cut(n: u32) -> Option<Option<CutBy>> {
    Some(match n {
        0 => None,
        1 => Some(CutBy::Gap),
        2 => Some(CutBy::RecordingEnd),
        3 => Some(CutBy::TooDense),
        _ => return None,
    })
}

// ---- A wire run's input -------------------------------------------------------------------------

const EDGE: usize = 24;

pub(crate) fn put_input(input: &Input<'_>, room_for: usize, out: &mut Vec<u8>) {
    let head = &mut room::<48>(out, 1)[0];
    puts64(head, 0, input.at);
    puts64(head, 8, input.known);
    put64(head, 16, input.levels);
    put32(head, 24, put_cut(input.cut));
    put32(head, 28, input.origin.is_some().into());
    put32(head, 32, input.since.len() as u32);
    put32(head, 36, input.edges.len() as u32);
    put32(head, 40, room_for as u32);
    put_ticks(input.since, out);
    if let Some(o) = input.origin {
        out.extend_from_slice(&o.levels.0.to_le_bytes());
        put_ticks(&o.since, out);
    }
    for (r, e) in (room::<EDGE>(out, input.edges.len()).iter_mut()).zip(input.edges) {
        puts64(r, 0, e.at);
        put64(r, 8, e.levels);
        put64(r, 16, e.changed);
    }
}

fn put_ticks(ticks: &[Tick], out: &mut Vec<u8>) {
    for t in ticks {
        out.extend_from_slice(&t.to_le_bytes());
    }
}

/// An input that a module was given: what it reads of it is kept from call to call, for its room.
#[cfg(feature = "guest")]
#[derive(Default)]
pub(crate) struct Taken {
    edges: Vec<Edge>,
    since: Vec<Tick>,
    levels: Levels,
    at: Tick,
    known: Tick,
    cut: Option<CutBy>,
    origin: Option<Origin>,
    pub room: usize,
}

#[cfg(feature = "guest")]
impl Taken {
    /// Reads an input. None where the bytes are none.
    pub fn read(&mut self, bytes: &[u8]) -> Option<()> {
        let mut from = From(bytes);
        let head = &from.records::<48>(1)?[0];
        (self.at, self.known) = (gets64(head, 0), gets64(head, 8));
        self.levels = get64(head, 16);
        self.cut = get_cut(get32(head, 24))?;
        let lines = get32(head, 32) as usize;
        if lines > LINES_AT_MOST {
            return None;
        }
        self.room = get32(head, 40) as usize;
        self.since = from.ticks(lines)?;
        self.origin = match get32(head, 28) {
            0 => None,
            _ => Some(Origin {
                levels: Raw(from.u64()?),
                since: from.ticks(lines)?,
            }),
        };
        let edges = from.records::<EDGE>(get32(head, 36) as usize)?;
        self.edges.clear();
        self.edges.extend(edges.iter().map(|r| Edge {
            at: gets64(r, 0),
            levels: get64(r, 8),
            changed: get64(r, 16),
        }));
        Some(())
    }

    pub fn input(&self) -> Input<'_> {
        Input {
            edges: &self.edges,
            levels: self.levels,
            since: &self.since,
            at: self.at,
            known: self.known,
            cut: self.cut,
            origin: self.origin.as_ref(),
        }
    }
}

// ---- What a call gave ---------------------------------------------------------------------------

const ITEM: usize = 96;
const FIELD: usize = 32;
const SEQ: usize = 16;
const ELEMENT: usize = 32;
const LINK: usize = 24;

// An item's flags. Its cut is in the two bits from `CUT_AT`.
const OPENS: u16 = 1;
const INSIDE: u16 = 2;
const PARENT: u16 = 4;
const CLOSES: u16 = 8;
const INCOMPLETE: u16 = 16;
const CUT_AT: u16 = 5;

// A field's.
const SPAN: u8 = 1;
const DRIVER: u8 = 2;
const NEEDS: u8 = 4;

#[inline]
fn put_range<const N: usize>(r: &mut [u8; N], at: usize, v: Range) {
    put32(r, at, v.at);
    put32(r, at + 4, v.n);
}

#[inline]
fn put_item(r: &mut [u8; ITEM], i: &ItemRec) {
    puts64(r, 0, i.id.anchor);
    put32(r, 8, i.id.disc);
    put16(r, 12, i.id.kind.0);
    let mut flags = (u16::from(i.opens) * OPENS) | (u16::from(i.inside) * INSIDE);
    puts64(r, 16, i.given);
    puts64(r, 24, i.start);
    if let Some((end, status, cut)) = i.closes {
        flags |= CLOSES | (put_cut(cut) as u16) << CUT_AT;
        puts64(r, 32, end);
        if let Status::Incomplete(cause) = status {
            flags |= INCOMPLETE;
            put16(r, 40, cause.0);
        }
    }
    if let Some(p) = i.parent {
        flags |= PARENT;
        put16(r, 42, p.kind.0);
        put32(r, 44, p.disc);
        puts64(r, 48, p.anchor);
    }
    put16(r, 14, flags);
    put_range(r, 56, i.fields);
    put_range(r, 64, i.seqs);
    put_range(r, 72, i.links);
}

#[inline]
fn put_field(r: &mut [u8; FIELD], f: &FieldRec) {
    put16(r, 0, f.field.0);
    let pair = |at: u32, n: u32| u64::from(n) << 32 | u64::from(at);
    let mut flags = 0;
    let (tag, value) = match f.value {
        Held::Phase => (0, 0),
        Held::Bool(b) => (1, b.into()),
        Held::Word(n) => (2, n),
        Held::Name(n) => (3, n.into()),
        Held::Text { at, len } => (4, pair(at, len)),
        Held::Bits { at, bits } => (5, pair(at, bits)),
        Held::Unknown(why, needs) => {
            if let Some(n) = needs {
                flags |= NEEDS;
                put16(r, 6, n.0);
            }
            (6, why.0.into())
        }
    };
    r[2] = tag;
    put64(r, 8, value);
    if let Some(d) = f.driver {
        flags |= DRIVER;
        put16(r, 4, d.0);
    }
    if let Some(s) = f.span {
        flags |= SPAN;
        puts64(r, 16, s.start);
        puts64(r, 24, s.end);
    }
    r[3] = flags;
}

#[inline]
fn put_seq(r: &mut [u8; SEQ], s: &SeqRec) {
    put16(r, 0, s.seq.0);
    put_range(r, 4, s.elements);
    put32(r, 12, s.offset);
}

#[inline]
fn put_element(r: &mut [u8; ELEMENT], e: &Element) {
    puts64(r, 0, e.at);
    puts64(r, 8, e.cell.start);
    puts64(r, 16, e.cell.end);
    r[24] = e.value;
}

#[inline]
fn put_link(r: &mut [u8; LINK], &(link, to): &(LinkId, Ref)) {
    let (up, id) = match to {
        Ref::Own(id) => (0, id),
        Ref::Upstream(id) => (1, id),
    };
    put16(r, 0, link.0);
    put16(r, 2, up);
    put16(r, 4, id.kind.0);
    put32(r, 8, id.disc);
    puts64(r, 16, id.anchor);
}

fn put_all<T, const N: usize>(list: &[T], out: &mut Vec<u8>, put: impl Fn(&mut [u8; N], &T)) {
    for (r, x) in room::<N>(out, list.len()).iter_mut().zip(list) {
        put(r, x);
    }
}

/// Appends `b`, whose items have nothing earlier frames gave.
pub(crate) fn put_batch(b: &Batch, out: &mut Vec<u8>) {
    let lists = [
        b.items.len(),
        b.fields.len(),
        b.seqs.len(),
        b.elements.len(),
        b.links.len(),
        b.bytes.len(),
    ];
    for n in lists {
        out.extend_from_slice(&(n as u32).to_le_bytes());
    }
    put_all(&b.items, out, put_item);
    put_all(&b.fields, out, put_field);
    put_all(&b.seqs, out, put_seq);
    put_all(&b.elements, out, put_element);
    put_all(&b.links, out, put_link);
    out.extend_from_slice(&b.bytes);
}

/// What `get_batch` holds what it reads to, noting whether all of it kept.
struct Holds {
    kept: bool,
}

impl Holds {
    /// A tick, or a state's sums of one might overflow.
    #[inline]
    fn tick(&mut self, t: Tick) -> Tick {
        self.kept &= t.wrapping_add(TICK_BOUND) as u64 <= 2 * TICK_BOUND as u64;
        t
    }

    #[inline]
    fn range<const N: usize>(&mut self, r: &[u8; N], at: usize, of: usize) -> Range {
        let range = Range {
            at: get32(r, at),
            n: get32(r, at + 4),
        };
        self.kept &= u64::from(range.at) + u64::from(range.n) <= of as u64;
        range
    }

    #[inline]
    fn item(&mut self, r: &[u8; ITEM], of: [usize; 3]) -> Option<ItemRec> {
        let flags = get16(r, 14);
        let has = |flag| flags & flag != 0;
        let id = |anchor, kind, disc| Id {
            anchor,
            kind: KindId(kind),
            disc,
        };
        let closes = match has(CLOSES) {
            true => {
                let status = match has(INCOMPLETE) {
                    true => Status::Incomplete(Cause(get16(r, 40))),
                    false => Status::Complete,
                };
                let end = self.tick(gets64(r, 32));
                Some((end, status, get_cut((flags >> CUT_AT & 3).into())?))
            }
            false => None,
        };
        Some(ItemRec {
            id: id(self.tick(gets64(r, 0)), get16(r, 12), get32(r, 8)),
            given: self.tick(gets64(r, 16)),
            parent: has(PARENT).then(|| id(gets64(r, 48), get16(r, 42), get32(r, 44))),
            start: self.tick(gets64(r, 24)),
            opens: has(OPENS),
            inside: has(INSIDE),
            closes,
            fields: self.range(r, 56, of[0]),
            seqs: self.range(r, 64, of[1]),
            links: self.range(r, 72, of[2]),
            earlier: Default::default(),
        })
    }

    #[inline]
    fn field(&mut self, r: &[u8; FIELD], bytes: &[u8]) -> Option<FieldRec> {
        let flags = r[3];
        let value = get64(r, 8);
        let (at, n) = (value as u32, (value >> 32) as u32);
        let held = |n: u32| bytes.get(at as usize..)?.get(..n as usize);
        let value = match r[2] {
            0 => Held::Phase,
            1 => Held::Bool(value != 0),
            2 => Held::Word(value),
            3 => Held::Name(u16::try_from(value).ok()?),
            4 => {
                std::str::from_utf8(held(n).filter(|_| n as usize <= MAX_TEXT)?).ok()?;
                Held::Text { at, len: n }
            }
            5 => {
                held(n.div_ceil(8)).filter(|_| n <= MAX_BITS)?;
                Held::Bits { at, bits: n }
            }
            6 => Held::Unknown(
                Reason(u16::try_from(value).ok()?),
                (flags & NEEDS != 0).then(|| Need(get16(r, 6))),
            ),
            _ => return None,
        };
        Some(FieldRec {
            field: FieldId(get16(r, 0)),
            value,
            span: (flags & SPAN != 0).then(|| Span {
                start: self.tick(gets64(r, 16)),
                end: self.tick(gets64(r, 24)),
            }),
            driver: (flags & DRIVER != 0).then(|| Role(get16(r, 4))),
        })
    }

    #[inline]
    fn element(&mut self, r: &[u8; ELEMENT]) -> Element {
        Element {
            at: self.tick(gets64(r, 0)),
            cell: Span {
                start: self.tick(gets64(r, 8)),
                end: self.tick(gets64(r, 16)),
            },
            value: r[24],
        }
    }
}

/// Reads into `b`, which it empties first, what `put_batch` writes. None where the bytes are no
/// batch: every range in one that is lies in its list, every text is UTF-8, every tick is one, and
/// each part is in its item.
pub(crate) fn get_batch(from: &mut From<'_>, b: &mut Batch) -> Option<()> {
    b.clear();
    let head = &from.records::<24>(1)?[0];
    let [items, fields, seqs, elements, links, bytes] =
        std::array::from_fn(|k| get32(head, 4 * k) as usize);
    let all: u64 = [items, fields, seqs, elements, links]
        .map(|n| n as u64)
        .iter()
        .sum();
    if all > (FRAME_GIVES + (1 << 15)) as u64 {
        return None;
    }
    let mut holds = Holds { kept: true };
    let of = [fields, seqs, links];
    let item_recs = from.records::<ITEM>(items)?;
    let field_recs = from.records::<FIELD>(fields)?;
    let seq_recs = from.records::<SEQ>(seqs)?;
    let element_recs = from.records::<ELEMENT>(elements)?;
    let link_recs = from.records::<LINK>(links)?;
    let (held, rest) = from.0.split_at_checked(bytes)?;
    from.0 = rest;

    for r in item_recs {
        b.items.push(holds.item(r, of)?);
    }
    for r in field_recs {
        b.fields.push(holds.field(r, held)?);
    }
    for r in seq_recs {
        b.seqs.push(SeqRec {
            seq: SeqId(get16(r, 0)),
            elements: holds.range(r, 4, elements),
            offset: get32(r, 12),
        });
    }
    b.elements
        .extend(element_recs.iter().map(|r| holds.element(r)));
    for r in link_recs {
        let id = Id {
            anchor: gets64(r, 16),
            kind: KindId(get16(r, 4)),
            disc: get32(r, 8),
        };
        let to = match get16(r, 2) {
            0 => Ref::Own(id),
            1 => Ref::Upstream(id),
            _ => return None,
        };
        b.links.push((LinkId(get16(r, 0)), to));
    }
    b.bytes.extend_from_slice(held);
    (holds.kept && nests(&b.items)).then_some(())
}

/// Whether each item built inside another opens there and comes before it, right after any built
/// inside itself, as `Draft::child` leaves them. The store counts on it.
fn nests(items: &[ItemRec]) -> bool {
    let mut holders: Vec<Id> = vec![];
    // The item after this one, from the last back.
    let mut after: Option<Id> = None;
    for i in items.iter().rev() {
        if !i.inside {
            holders.clear();
            after = Some(i.id);
            continue;
        }
        holders.extend(after.take());
        while holders.last().is_some_and(|h| Some(*h) != i.parent) {
            holders.pop();
        }
        if holders.is_empty() || !i.opens {
            return false;
        }
        after = Some(i.id);
    }
    true
}

/// Whether every item of `b` starts no earlier than `floor`, and so does all that it adds to one an
/// earlier call left open.
pub(crate) fn starts_from(b: &Batch, floor: Tick) -> bool {
    b.items.iter().all(|i| match i.opens {
        true => i.start >= floor,
        false => {
            let spans = i.fields.of(&b.fields).iter().filter_map(|f| f.span);
            let seqs = i.seqs.of(&b.seqs).iter();
            let cells = seqs
                .flat_map(|s| s.elements.of(&b.elements))
                .map(|e| e.cell);
            spans.chain(cells).all(|s| s.start >= floor)
        }
    })
}

/// Sets how many records a call may give before it ends.
#[cfg(feature = "guest")]
pub(crate) fn set_room(b: &mut Batch, room: usize) {
    b.room = room;
}

pub(crate) fn room_of(b: &Batch) -> usize {
    b.room
}

// ---- A stacked run's items ----------------------------------------------------------------------

/// The upstream's items as a stacked run is given them, and which of the upstream's each was.
#[derive(Default)]
pub(crate) struct Chosen {
    batch: Batch,
    places: Vec<usize>,
}

impl Chosen {
    /// Picks from `of`, from its `from`th item on, those that `reads` names, with what it reads of
    /// each. Gives where the first of what a decoder makes of them may start.
    pub fn pick(&mut self, reads: &[Reads], of: &Batch, from: usize) -> Tick {
        let b = &mut self.batch;
        b.clear();
        self.places.clear();
        let mut starts = Tick::MAX;
        for (k, item) in of.items.iter().enumerate().skip(from) {
            let read = |r: &&Reads| r.kind == item.id.kind && (r.follows || item.closes.is_some());
            let Some(reads) = reads.iter().find(read) else {
                continue;
            };
            let got = super::Got {
                batch: of,
                item,
                reads,
            };
            starts = starts.min(got.from());
            let mut i = *item;
            i.earlier = Default::default();
            (i.fields, i.seqs, i.links) = Default::default();
            // One that follows its kind may start what it makes at any field's span.
            let whole = !reads.follows;
            let earlier = |r: Range| if whole { r } else { Range::default() };
            let fields = item.fields.of(&of.fields).iter();
            for f in fields.chain(earlier(item.earlier.0).of(&of.fields)) {
                if whole && !reads.fields.contains(&f.field) {
                    continue;
                }
                let value = b.hold(of.value(f.value));
                i.fields.push(&mut b.fields, FieldRec { value, ..*f });
            }
            for s in item.seqs.of(&of.seqs).iter().filter(|_| !whole) {
                let at = b.elements.len() as u32;
                b.elements.extend_from_slice(s.elements.of(&of.elements));
                let n = b.elements.len() as u32 - at;
                let elements = Range { at, n };
                i.seqs.push(&mut b.seqs, SeqRec { elements, ..*s });
            }
            let links = earlier(item.earlier.1).of(&of.links).iter();
            for &l in links.chain(item.links.of(&of.links)) {
                i.links.push(&mut b.links, l);
            }
            b.items.push(i);
            self.places.push(k);
        }
        starts
    }

    pub fn is_empty(&self) -> bool {
        self.places.is_empty()
    }

    pub fn put(&self, out: &mut Vec<u8>) {
        put_batch(&self.batch, out);
    }

    /// How far a run that took so many of those picked came in an upstream's batch of `all`. None
    /// where that is more than it was given.
    pub fn came_to(&self, taken: u64, all: usize) -> Option<usize> {
        match self
            .places
            .len()
            .checked_sub(usize::try_from(taken).ok()?)?
        {
            0 => Some(all),
            left => Some(self.places[self.places.len() - left]),
        }
    }
}

pub(crate) fn put_reads(reads: &[Reads], out: &mut Vec<u8>) {
    let mut n = |v: u32| out.extend_from_slice(&v.to_le_bytes());
    n(reads.len() as u32);
    for r in reads {
        n(r.kind.0.into());
        n(r.follows.into());
        n(r.fields.len() as u32);
        n(r.seqs.len() as u32);
        r.fields.iter().for_each(|f| n(f.0.into()));
        (r.seqs.iter()).for_each(|s| n(s.map_or(u32::MAX, |s| s.0.into())));
    }
}

#[cfg(feature = "guest")]
pub(crate) fn get_reads(from: &mut From<'_>) -> Option<Vec<Reads>> {
    let n = from.u32()?;
    let mut reads = vec![];
    for _ in 0..n {
        let kind = KindId(from.u32()?.try_into().ok()?);
        let follows = from.u32()? != 0;
        let (fields, seqs) = (from.u32()?, from.u32()?);
        let id = |n: u32| u16::try_from(n).ok();
        let fields = (0..fields).map(|_| from.u32().and_then(id).map(FieldId));
        let fields = fields.collect::<Option<_>>()?;
        let seqs = (0..seqs).map(|_| from.u32().map(|n| id(n).map(SeqId)));
        let seqs = seqs.collect::<Option<_>>()?;
        reads.push(Reads {
            kind,
            fields,
            seqs,
            follows,
        });
    }
    Some(reads)
}
