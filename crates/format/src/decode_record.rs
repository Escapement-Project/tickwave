//! The decode record (FORMAT.md, "Decode record"): what decoding a recording gives, kept beside it
//! in an auxiliary record of kind 192. Its payload's prefix, its head, its density overview and its
//! checkpoint frames, written and read, every tick on its analysis's timeline. This module holds
//! the record to its own rules: lengths, bounds, order and ranges. What an item means, its kind,
//! fields and values against its analysis's schema, the decode crate holds it to.

use crate::decode::{DecodeError, inflate_limited};
use crate::record::{self, CHECK_LEN, compress_bound};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::ops::Range;

/// The record's kind.
pub const KIND: u8 = 192;
/// The version of the record this module writes and reads.
pub const VERSION: u16 = 2;
/// The most the head, the density overview, one checkpoint and one checkpoint frame decode to.
pub const MAX_HEAD: usize = 64 << 20;
pub const MAX_DENSITY: usize = 64 << 20;
pub const MAX_CHECKPOINT: usize = 4 << 20;
pub const MAX_FRAME: usize = 8 << 20;
/// A writer closes a checkpoint frame once its checkpoints' decoded bytes reach this.
pub const FRAME_AT: usize = 32 << 10;
/// The most analyses a record holds.
pub const MAX_ANALYSES: usize = 64;
/// The most items, fields and links a head's summaries hold, every analysis's together. A reader
/// holds each several times over once it binds them, so this bounds that as the head's decoded
/// length alone doesn't.
pub const MAX_SUMMARIES: usize = 1 << 20;
/// Every tick, and every tick it is against, lies in `-TICK_LIMIT..TICK_LIMIT`.
pub const TICK_LIMIT: i64 = 1 << 62;
/// The coarsest density level's shift.
pub const MAX_SHIFT: u8 = 62;
/// The payload's fixed fields before the frames' lengths.
pub const PREFIX: usize = 22;
/// The most frames a head can list: each takes at least 5 of its decoded bytes (its wire
/// analysis, its count of checkpoints and the first checkpoint's three numbers, a byte each), and
/// a head decodes to at most `MAX_HEAD`.
const FRAMES_AT_MOST: usize = MAX_HEAD / 5;
/// The most bytes a record's head can take, as `Opened::open` takes it from the record's start to
/// its density frame's end: the record's kind and length, the payload's prefix, a frame length
/// for each frame a head can list, and the head and density frames, each at zstd's bound for its
/// largest decoded length. A reader that fetches the head refuses a place whose head is longer.
pub const HEAD_AT_MOST: usize = record::PAYLOAD_AT
    + PREFIX
    + 4 * FRAMES_AT_MOST
    + compress_bound(MAX_HEAD)
    + compress_bound(MAX_DENSITY);
/// zstd's level and window log for every frame of the record.
pub const LEVEL: i32 = 19;
pub const WINDOW_LOG: u32 = 17;

/// Why a record, or part of one, is not taken: a reader decodes as it would without it.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct RecordError(pub String);

fn bad<T>(why: impl Into<String>) -> Result<T, RecordError> {
    Err(RecordError(why.into()))
}

fn check(holds: bool, why: &str) -> Result<(), RecordError> {
    if holds { Ok(()) } else { bad(why) }
}

impl From<DecodeError> for RecordError {
    fn from(e: DecodeError) -> Self {
        Self(e.to_string())
    }
}

/// Where a header's `auxiliary` places the decode record: its offset in the file, its length with
/// its framing, and its bytes from its start to the end of its density frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Place {
    pub offset: u64,
    pub length: u64,
    pub head: u64,
}

impl Place {
    pub const fn new(offset: u64, length: u64, head: u64) -> Self {
        Self {
            offset,
            length,
            head,
        }
    }
}

/// What a reader holds a record against: the header's content id, and the axis's length, which
/// bounds the density overview's buckets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Expect {
    pub content_id: [u8; 32],
    pub length: i64,
}

impl Expect {
    pub const fn new(content_id: [u8; 32], length: i64) -> Self {
        Self { content_id, length }
    }
}

/// An item of another analysis or of this one, by its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Id {
    pub anchor: i64,
    pub kind: u16,
    pub disc: u32,
}

/// An item as an analysis's store holds it, without elements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: Id,
    pub start: i64,
    pub parent: Option<Id>,
    pub state: ItemState,
    pub fields: Vec<Field>,
    pub links: Vec<Link>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemState {
    /// Where the latest of its spans, elements and closed children ends, and how many elements
    /// each sequence its kind declares has had, in order.
    Open { latest: i64, elements: Vec<u32> },
    /// Where it ended, and the cause where it closed incomplete.
    Closed { end: i64, cause: Option<u16> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub field: u16,
    pub value: Value,
    pub span: Option<(i64, i64)>,
    pub driver: Option<u16>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Phase,
    Flag(bool),
    Word { bits: u8, value: u64 },
    Name(u16),
    Text(String),
    Bits { bits: u32, bytes: Vec<u8> },
    Unknown { reason: u16, need: Option<u16> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    pub link: u16,
    /// Whether it names an item of the analysis this one reads.
    pub upstream: bool,
    pub id: Id,
}

/// One analysis of the recipe, as its `[[decode]]` table bound it, and its summaries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Analysis {
    pub id: String,
    pub decoder: String,
    pub major: u32,
    pub output: u32,
    pub state: u32,
    /// Each input, in the byte order of their names.
    pub inputs: Vec<(String, Input)>,
    /// Each setting its decoder declares, in the order it declares them.
    pub settings: Vec<(String, Setting)>,
    /// Every item of its summary kinds, in order of id.
    pub summaries: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    Channel(String),
    /// An earlier analysis, by its index in the head.
    Analysis(u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Setting {
    Flag(bool),
    Int(i64),
    Choice(String),
    List(Vec<i64>),
    /// A time, in the analysis's ticks.
    Time(i64),
    /// A decimal, in 10^-`places` units.
    Decimal {
        places: u8,
        value: i64,
    },
}

/// One checkpoint as the head lists it: the input its chain's wire analysis had taken, how many
/// observations that was from the start, and its decoded length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub consumed: i64,
    pub observed: u64,
    pub length: u32,
}

/// A checkpoint frame as the head lists it: the wire analysis of its chain, by its index in the
/// head, and its checkpoints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub wire: u32,
    pub checkpoints: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    pub content_id: [u8; 32],
    pub host_version: u32,
    pub analyses: Vec<Analysis>,
    pub frames: Vec<Frame>,
}

/// One analysis's density overview: each of its rows' that counts an item, in order of row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Density {
    pub rows: Vec<RowDensity>,
}

/// One row's density overview: the row, its finest level's shift, and its counts, in order of
/// what they count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowDensity {
    pub row: u8,
    pub shift: u8,
    pub counts: Vec<Count>,
}

/// What a row's count counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CountOf {
    /// The starts of the row's items that have no parent.
    Tops,
    /// The starts of those that have one.
    Children,
    /// The row's conditions.
    Conditions,
}

impl CountOf {
    /// As the record writes it.
    pub fn byte(self) -> u8 {
        self as u8
    }

    pub fn from_byte(b: u8) -> Option<Self> {
        [Self::Tops, Self::Children, Self::Conditions]
            .get(usize::from(b))
            .copied()
    }
}

/// How many of a row's items start in each bucket of its finest level, as `of` says: each bucket
/// that isn't 0, by its index, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Count {
    pub of: CountOf,
    pub buckets: Vec<(u64, u64)>,
}

/// What a host restores of one analysis of a chain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub run: Run,
    pub items: Vec<Item>,
    pub recent: Vec<Id>,
    pub decoder: Vec<u8>,
}

/// A run's frontiers and losses, None where it has had none yet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Run {
    pub frontier: Option<i64>,
    pub settled: Option<i64>,
    pub input: Option<i64>,
    pub finished: Option<i64>,
    /// Its losses not yet settled, each its start and end.
    pub lost: Vec<(i64, i64)>,
    pub lost_end: Option<i64>,
    pub lost_total: u64,
    pub lost_input: Option<i64>,
}

/// A chain's checkpoint, each analysis's state in the chain's order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkpoint {
    pub analyses: Vec<State>,
}

// ---- The encoding: postcard's, of these structs, every tick against its base ----------------

#[derive(Serialize, Deserialize)]
struct WId {
    kind: u16,
    anchor: i64,
    disc: u32,
}

#[derive(Serialize, Deserialize)]
struct WItem {
    start: i64,
    kind: u16,
    anchor: u64,
    disc: u32,
    parent: Option<WId>,
    state: WState,
    fields: Vec<WField>,
    links: Vec<WLink>,
}

#[derive(Serialize, Deserialize)]
enum WState {
    Open { latest: u64, elements: Vec<u32> },
    Closed { end: u64, cause: Option<u16> },
}

#[derive(Serialize, Deserialize)]
struct WField {
    field: u16,
    value: WValue,
    span: Option<(u64, u64)>,
    driver: Option<u16>,
}

#[derive(Serialize, Deserialize)]
enum WValue {
    Phase,
    Flag(bool),
    Word {
        bits: u8,
        value: u64,
    },
    Name(u16),
    Text(String),
    Bits {
        bits: u32,
        #[serde(with = "serde_bytes")]
        bytes: Vec<u8>,
    },
    Unknown {
        reason: u16,
        need: Option<u16>,
    },
}

#[derive(Serialize, Deserialize)]
struct WLink {
    link: u16,
    upstream: bool,
    id: WId,
}

/// The head as a writer writes it; a reader reads it as `RHead`, with the same encoding.
#[derive(Serialize, Deserialize)]
struct WHead<A = Vec<WAnalysis>, F = Vec<WFrame>> {
    content_id: [u8; 32],
    host_version: u32,
    analyses: A,
    frames: F,
}

#[derive(Serialize, Deserialize)]
struct WAnalysis<S = Vec<WItem>> {
    id: String,
    decoder: String,
    major: u32,
    output: u32,
    state: u32,
    inputs: Vec<(String, WInput)>,
    settings: Vec<(String, WSetting)>,
    summaries: S,
}

/// The head as a reader reads it: its summaries and frames each read into their final form as
/// they come, never held as a list of what was written first.
type RHead = WHead<Analyses, Frames>;

#[derive(Serialize, Deserialize)]
enum WInput {
    Channel(String),
    Analysis(u32),
}

#[derive(Serialize, Deserialize)]
enum WSetting {
    Flag(bool),
    Int(i64),
    Choice(String),
    List(Vec<i64>),
    Time(i64),
    Decimal(u8, i64),
}

#[derive(Serialize, Deserialize)]
struct WFrame {
    wire: u32,
    checkpoints: Vec<WEntry>,
}

#[derive(Serialize, Deserialize)]
struct WEntry {
    consumed: i64,
    observed: u64,
    length: u32,
}

#[derive(Serialize, Deserialize)]
struct WAnalysisState {
    run: WRun,
    items: Vec<WItem>,
    recent: Vec<WId>,
    #[serde(with = "serde_bytes")]
    decoder: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
struct WRun {
    frontier: Option<i64>,
    settled: Option<i64>,
    input: Option<i64>,
    finished: Option<i64>,
    lost: Vec<(i64, u64)>,
    lost_end: Option<i64>,
    lost_total: u64,
    lost_input: Option<i64>,
}

fn to_bytes<T: Serialize>(v: &T) -> Result<Vec<u8>, RecordError> {
    postcard::to_allocvec(v).map_err(|e| RecordError(e.to_string()))
}

/// The value `bytes` spell whole: none left after its last field.
fn from_bytes<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, RecordError> {
    let (v, rest) =
        postcard::take_from_bytes::<T>(bytes).map_err(|e| RecordError(format!("{what}: {e}")))?;
    if !rest.is_empty() {
        return bad(format!("{what}: {} bytes after its last field", rest.len()));
    }
    Ok(v)
}

fn in_range(t: i64) -> bool {
    (-TICK_LIMIT..TICK_LIMIT).contains(&t)
}

/// The tick `d` after `base`, held to the range.
fn tick(base: i64, d: i64) -> Result<i64, RecordError> {
    match base.checked_add(d) {
        Some(t) if in_range(t) => Ok(t),
        _ => bad("a tick past its range"),
    }
}

/// The tick `d` after `start`, held to the range.
fn after(start: i64, d: u64) -> Result<i64, RecordError> {
    tick(
        start,
        i64::try_from(d).map_err(|_| RecordError("a tick past its range".into()))?,
    )
}

/// `t` against `base`, both held to the range.
fn delta(base: i64, t: i64) -> Result<i64, RecordError> {
    check(in_range(base) && in_range(t), "a tick past its range")?;
    Ok(t - base)
}

/// How far `t` lies after `start`.
fn offset(start: i64, t: i64) -> Result<u64, RecordError> {
    check(t >= start, "a tick before what it is after")?;
    Ok(delta(start, t)? as u64)
}

fn maybe_delta(base: i64, t: Option<i64>) -> Result<Option<i64>, RecordError> {
    t.map(|t| delta(base, t)).transpose()
}

fn maybe_tick(base: i64, d: Option<i64>) -> Result<Option<i64>, RecordError> {
    d.map(|d| tick(base, d)).transpose()
}

fn read_id(w: WId, base: i64) -> Result<Id, RecordError> {
    Ok(Id {
        anchor: tick(base, w.anchor)?,
        kind: w.kind,
        disc: w.disc,
    })
}

fn write_id(i: &Id, base: i64) -> Result<WId, RecordError> {
    Ok(WId {
        kind: i.kind,
        anchor: delta(base, i.anchor)?,
        disc: i.disc,
    })
}

fn read_value(w: WValue) -> Result<Value, RecordError> {
    Ok(match w {
        WValue::Phase => Value::Phase,
        WValue::Flag(b) => Value::Flag(b),
        WValue::Word { bits, value } => {
            check((1..=64).contains(&bits), "a word of no bits or past 64")?;
            check(bits == 64 || value >> bits == 0, "a word past its bits")?;
            Value::Word { bits, value }
        }
        WValue::Name(n) => Value::Name(n),
        WValue::Text(t) => Value::Text(t),
        WValue::Bits { bits, bytes } => {
            check(
                bytes.len() as u64 == u64::from(bits).div_ceil(8),
                "a bit string's bytes don't fit its length",
            )?;
            let pad = bits % 8;
            check(
                pad == 0 || bytes.last().is_none_or(|b| b >> pad == 0),
                "a bit string's padding is set",
            )?;
            Value::Bits { bits, bytes }
        }
        WValue::Unknown { reason, need } => Value::Unknown { reason, need },
    })
}

fn write_value(v: &Value) -> WValue {
    match v {
        Value::Phase => WValue::Phase,
        &Value::Flag(b) => WValue::Flag(b),
        &Value::Word { bits, value } => WValue::Word { bits, value },
        &Value::Name(n) => WValue::Name(n),
        Value::Text(t) => WValue::Text(t.clone()),
        Value::Bits { bits, bytes } => WValue::Bits {
            bits: *bits,
            bytes: bytes.clone(),
        },
        &Value::Unknown { reason, need } => WValue::Unknown { reason, need },
    }
}

/// An item from its encoding, its start against `base`.
fn read_item(w: WItem, base: i64) -> Result<Item, RecordError> {
    let start = tick(base, w.start)?;
    let id = Id {
        anchor: after(start, w.anchor)?,
        kind: w.kind,
        disc: w.disc,
    };
    let parent = w.parent.map(|p| read_id(p, start)).transpose()?;
    let state = match w.state {
        WState::Open { latest, elements } => ItemState::Open {
            latest: after(start, latest)?,
            elements,
        },
        WState::Closed { end, cause } => ItemState::Closed {
            end: after(start, end)?,
            cause,
        },
    };
    let reach = match &state {
        ItemState::Open { latest, .. } => *latest,
        ItemState::Closed { end, .. } => *end,
    };
    let mut fields = Vec::with_capacity(w.fields.len());
    for f in w.fields {
        check(
            !fields.iter().any(|g: &Field| g.field == f.field),
            "a field set twice",
        )?;
        let span = match f.span {
            Some((s, len)) => {
                let s = after(start, s)?;
                let e = after(s, len)?;
                check(e <= reach, "a span past where its item reaches")?;
                Some((s, e))
            }
            None => None,
        };
        fields.push(Field {
            field: f.field,
            value: read_value(f.value)?,
            span,
            driver: f.driver,
        });
    }
    let links = (w.links.into_iter())
        .map(|l| {
            Ok(Link {
                link: l.link,
                upstream: l.upstream,
                id: read_id(l.id, start)?,
            })
        })
        .collect::<Result<_, RecordError>>()?;
    Ok(Item {
        id,
        start,
        parent,
        state,
        fields,
        links,
    })
}

fn write_item(i: &Item, base: i64) -> Result<WItem, RecordError> {
    let start = i.start;
    let state = match &i.state {
        ItemState::Open { latest, elements } => WState::Open {
            latest: offset(start, *latest)?,
            elements: elements.clone(),
        },
        ItemState::Closed { end, cause } => WState::Closed {
            end: offset(start, *end)?,
            cause: *cause,
        },
    };
    let fields = (i.fields.iter())
        .map(|f| {
            let span = match f.span {
                Some((s, e)) => Some((offset(start, s)?, offset(s, e)?)),
                None => None,
            };
            Ok(WField {
                field: f.field,
                value: write_value(&f.value),
                span,
                driver: f.driver,
            })
        })
        .collect::<Result<_, RecordError>>()?;
    let links = (i.links.iter())
        .map(|l| {
            Ok(WLink {
                link: l.link,
                upstream: l.upstream,
                id: write_id(&l.id, start)?,
            })
        })
        .collect::<Result<_, RecordError>>()?;
    Ok(WItem {
        start: delta(base, start)?,
        kind: i.id.kind,
        anchor: offset(start, i.id.anchor)?,
        disc: i.id.disc,
        parent: i.parent.as_ref().map(|p| write_id(p, start)).transpose()?,
        state,
        fields,
        links,
    })
}

/// A list of items in order of id, none twice, each start against `base`, or against the start of
/// the item before it where `chained`: read an item at a time, or the first rule one breaks.
struct Items {
    out: Result<Vec<Item>, RecordError>,
    base: i64,
    chained: bool,
    /// The items, fields and links it may still hold.
    room: usize,
}

impl Items {
    fn new(base: i64, chained: bool, capacity: usize, room: usize) -> Self {
        Self {
            out: Ok(Vec::with_capacity(capacity)),
            base,
            chained,
            room,
        }
    }

    /// The next item. Once one has broken a rule, those built are let go and the rest dropped.
    fn push(&mut self, w: WItem) {
        let Ok(out) = &mut self.out else {
            return;
        };
        let Some(room) = self.room.checked_sub(1 + w.fields.len() + w.links.len()) else {
            return self.out = bad(PAST_SUMMARIES);
        };
        let item = match read_item(w, self.base) {
            Ok(item) if out.last().is_none_or(|p| p.id < item.id) => item,
            Ok(_) => return self.out = bad("items out of order of id, or one twice"),
            Err(e) => return self.out = Err(e),
        };
        if self.chained {
            self.base = item.start;
        }
        self.room = room;
        out.push(item);
    }
}

fn read_items(ws: Vec<WItem>, base: i64, chained: bool) -> Result<Vec<Item>, RecordError> {
    let mut items = Items::new(base, chained, ws.len(), usize::MAX);
    for w in ws {
        items.push(w);
    }
    items.out
}

const PAST_SUMMARIES: &str = "summaries of more than 2^20 items, fields and links in all";

/// How many items, fields and links `items` holds.
fn entries(items: &[Item]) -> usize {
    (items.iter())
        .map(|i| 1 + i.fields.len() + i.links.len())
        .sum()
}

/// The entries a list read as it comes makes room for at first, as serde's own lists do: no more
/// than a MiB of them, whatever count the bytes state.
fn cautious<T>(hint: Option<usize>) -> usize {
    hint.unwrap_or(0)
        .min((1 << 20) / std::mem::size_of::<T>().max(1))
}

/// An analysis's summaries, read into items as postcard hands each over, at most `MAX_SUMMARIES`
/// items, fields and links of them.
struct Summaries(Result<Vec<Item>, RecordError>);

/// A head's analyses as read: how many the list states, and each one, or why they are refused
/// before their checks. Past `MAX_ANALYSES` of them, or `MAX_SUMMARIES` items, fields and links of
/// their summaries together, those built are let go and the rest only read.
struct Analyses {
    count: usize,
    read: Result<Vec<WAnalysis<Summaries>>, RecordError>,
}

impl<'de> Deserialize<'de> for Analyses {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Each;
        impl<'de> serde::de::Visitor<'de> for Each {
            type Value = Analyses;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a list of analyses")
            }

            fn visit_seq<S: serde::de::SeqAccess<'de>>(
                self,
                mut seq: S,
            ) -> Result<Analyses, S::Error> {
                let capacity = cautious::<WAnalysis<Summaries>>(seq.size_hint());
                let mut read = Ok(Vec::with_capacity(capacity.min(MAX_ANALYSES)));
                let (mut count, mut held) = (0, 0);
                while let Some(a) = seq.next_element::<WAnalysis<Summaries>>()? {
                    count += 1;
                    let Ok(out) = &mut read else {
                        continue;
                    };
                    held += (a.summaries.0.as_deref()).map_or(0, entries);
                    if count > MAX_ANALYSES {
                        read = bad("no analysis, or more than 64");
                    } else if held > MAX_SUMMARIES {
                        read = bad(PAST_SUMMARIES);
                    } else {
                        out.push(a);
                    }
                }
                Ok(Analyses { count, read })
            }
        }
        d.deserialize_seq(Each)
    }
}

impl<'de> Deserialize<'de> for Summaries {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Each;
        impl<'de> serde::de::Visitor<'de> for Each {
            type Value = Summaries;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a list of items")
            }

            fn visit_seq<S: serde::de::SeqAccess<'de>>(
                self,
                mut seq: S,
            ) -> Result<Summaries, S::Error> {
                let capacity = cautious::<Item>(seq.size_hint());
                let mut items = Items::new(0, true, capacity, MAX_SUMMARIES);
                while let Some(w) = seq.next_element()? {
                    items.push(w);
                }
                Ok(Summaries(items.out))
            }
        }
        d.deserialize_seq(Each)
    }
}

fn write_items(items: &[Item], base: i64, chained: bool) -> Result<Vec<WItem>, RecordError> {
    check(
        items.windows(2).all(|w| w[0].id < w[1].id),
        "items out of order of id, or one twice",
    )?;
    let mut b = base;
    let mut out = Vec::with_capacity(items.len());
    for i in items {
        out.push(write_item(i, b)?);
        if chained {
            b = i.start;
        }
    }
    Ok(out)
}

fn read_run(w: WRun, consumed: i64) -> Result<Run, RecordError> {
    let mut lost = Vec::with_capacity(w.lost.len());
    for (s, len) in w.lost {
        check(len >= 1, "a loss of no length")?;
        let s = tick(consumed, s)?;
        lost.push((s, after(s, len)?));
    }
    Ok(Run {
        frontier: maybe_tick(consumed, w.frontier)?,
        settled: maybe_tick(consumed, w.settled)?,
        input: maybe_tick(consumed, w.input)?,
        finished: maybe_tick(consumed, w.finished)?,
        lost,
        lost_end: maybe_tick(consumed, w.lost_end)?,
        lost_total: w.lost_total,
        lost_input: maybe_tick(consumed, w.lost_input)?,
    })
}

fn write_run(r: &Run, consumed: i64) -> Result<WRun, RecordError> {
    let lost = (r.lost.iter())
        .map(|&(s, e)| {
            check(e > s, "a loss of no length")?;
            Ok((delta(consumed, s)?, offset(s, e)?))
        })
        .collect::<Result<_, RecordError>>()?;
    Ok(WRun {
        frontier: maybe_delta(consumed, r.frontier)?,
        settled: maybe_delta(consumed, r.settled)?,
        input: maybe_delta(consumed, r.input)?,
        finished: maybe_delta(consumed, r.finished)?,
        lost,
        lost_end: maybe_delta(consumed, r.lost_end)?,
        lost_total: r.lost_total,
        lost_input: maybe_delta(consumed, r.lost_input)?,
    })
}

/// A checkpoint's decoded bytes, every tick against `consumed`.
pub fn encode_checkpoint(c: &Checkpoint, consumed: i64) -> Result<Vec<u8>, RecordError> {
    let states = (c.analyses.iter())
        .map(|s| {
            check(
                s.recent.windows(2).all(|w| w[0] < w[1]),
                "recent ids out of order, or one twice",
            )?;
            Ok(WAnalysisState {
                run: write_run(&s.run, consumed)?,
                items: write_items(&s.items, consumed, false)?,
                recent: (s.recent.iter())
                    .map(|i| write_id(i, consumed))
                    .collect::<Result<_, RecordError>>()?,
                decoder: s.decoder.clone(),
            })
        })
        .collect::<Result<Vec<_>, RecordError>>()?;
    to_bytes(&states)
}

/// A checkpoint from its decoded bytes, every tick against `consumed`.
pub fn decode_checkpoint(bytes: &[u8], consumed: i64) -> Result<Checkpoint, RecordError> {
    let states: Vec<WAnalysisState> = from_bytes(bytes, "a checkpoint")?;
    let mut analyses = Vec::with_capacity(states.len());
    for s in states {
        let mut recent: Vec<Id> = Vec::with_capacity(s.recent.len());
        for w in s.recent {
            let id = read_id(w, consumed)?;
            check(
                recent.last().is_none_or(|p| *p < id),
                "recent ids out of order, or one twice",
            )?;
            recent.push(id);
        }
        analyses.push(State {
            run: read_run(s.run, consumed)?,
            items: read_items(s.items, consumed, false)?,
            recent,
            decoder: s.decoder,
        });
    }
    Ok(Checkpoint { analyses })
}

fn write_analysis(a: &Analysis, index: usize) -> Result<WAnalysis, RecordError> {
    check(
        a.inputs
            .windows(2)
            .all(|w| w[0].0.as_bytes() < w[1].0.as_bytes()),
        "inputs out of the byte order of their names",
    )?;
    let inputs = (a.inputs.iter())
        .map(|(n, i)| {
            let i = match i {
                Input::Channel(c) => WInput::Channel(c.clone()),
                &Input::Analysis(k) => {
                    check(
                        (k as usize) < index,
                        "an input of an analysis not before it",
                    )?;
                    WInput::Analysis(k)
                }
            };
            Ok((n.clone(), i))
        })
        .collect::<Result<_, RecordError>>()?;
    let settings = (a.settings.iter())
        .map(|(n, s)| {
            let s = match s {
                &Setting::Flag(b) => WSetting::Flag(b),
                &Setting::Int(i) => WSetting::Int(i),
                Setting::Choice(c) => WSetting::Choice(c.clone()),
                Setting::List(l) => WSetting::List(l.clone()),
                &Setting::Time(t) => WSetting::Time(t),
                &Setting::Decimal { places, value } => WSetting::Decimal(places, value),
            };
            (n.clone(), s)
        })
        .collect();
    Ok(WAnalysis {
        id: a.id.clone(),
        decoder: a.decoder.clone(),
        major: a.major,
        output: a.output,
        state: a.state,
        inputs,
        settings,
        summaries: write_items(&a.summaries, 0, true)?,
    })
}

fn read_analysis(w: WAnalysis<Summaries>, index: usize) -> Result<Analysis, RecordError> {
    check(
        w.inputs
            .windows(2)
            .all(|p| p[0].0.as_bytes() < p[1].0.as_bytes()),
        "inputs out of the byte order of their names",
    )?;
    let mut inputs = Vec::with_capacity(w.inputs.len());
    for (n, i) in w.inputs {
        let i = match i {
            WInput::Channel(c) => Input::Channel(c),
            WInput::Analysis(k) => {
                check(
                    (k as usize) < index,
                    "an input of an analysis not before it",
                )?;
                Input::Analysis(k)
            }
        };
        inputs.push((n, i));
    }
    let settings = (w.settings.into_iter())
        .map(|(n, s)| {
            let s = match s {
                WSetting::Flag(b) => Setting::Flag(b),
                WSetting::Int(i) => Setting::Int(i),
                WSetting::Choice(c) => Setting::Choice(c),
                WSetting::List(l) => Setting::List(l),
                WSetting::Time(t) => Setting::Time(t),
                WSetting::Decimal(places, value) => Setting::Decimal { places, value },
            };
            (n, s)
        })
        .collect();
    Ok(Analysis {
        id: w.id,
        decoder: w.decoder,
        major: w.major,
        output: w.output,
        state: w.state,
        inputs,
        settings,
        summaries: w.summaries.0?,
    })
}

/// Whether analysis `k` of `analyses` reads the wire: it has no input from another analysis.
fn wire(analyses: &[Analysis], k: usize) -> bool {
    analyses
        .get(k)
        .is_some_and(|a| (a.inputs.iter()).all(|(_, i)| matches!(i, Input::Channel(_))))
}

/// A head's checkpoint frames, each read into its final form as postcard hands it over, held to its
/// chain's order; or the first rule one breaks, after which the rest are dropped as they come.
/// Whether each names a wire analysis waits for the analyses (`read_head`).
struct Frames(Result<Vec<Frame>, RecordError>);

impl<'de> Deserialize<'de> for Frames {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Each;
        impl<'de> serde::de::Visitor<'de> for Each {
            type Value = Frames;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a list of checkpoint frames")
            }

            fn visit_seq<S: serde::de::SeqAccess<'de>>(
                self,
                mut seq: S,
            ) -> Result<Frames, S::Error> {
                let mut frames = Ok(Vec::with_capacity(cautious::<Frame>(seq.size_hint())));
                // Where the chain under way stands: its wire analysis, its last consumed and
                // observations.
                let mut chain: Option<(u32, i64, u64)> = None;
                while let Some(f) = seq.next_element::<WFrame>()? {
                    if let Ok(out) = &mut frames {
                        match read_frame(f, &mut chain) {
                            Ok(f) => out.push(f),
                            Err(e) => frames = Err(e),
                        }
                    }
                }
                Ok(Frames(frames))
            }
        }
        d.deserialize_seq(Each)
    }
}

/// Frame `f` after the chain `chain` stood at, which it moves on.
fn read_frame(f: WFrame, chain: &mut Option<(u32, i64, u64)>) -> Result<Frame, RecordError> {
    check(
        !f.checkpoints.is_empty(),
        "a checkpoint frame of no checkpoint",
    )?;
    let (mut consumed, mut observed) = match *chain {
        Some((w, c, o)) if w == f.wire => (c, o),
        Some((w, ..)) => {
            check(
                w < f.wire,
                "a chain's checkpoints out of the order of the analyses",
            )?;
            (0, 0)
        }
        None => (0, 0),
    };
    let first = chain.is_none_or(|(w, ..)| w != f.wire);
    let mut entries = Vec::with_capacity(f.checkpoints.len());
    let mut decoded = 0usize;
    for (k, e) in f.checkpoints.into_iter().enumerate() {
        let c = tick(consumed, e.consumed)?;
        check(
            (first && k == 0) || c > consumed,
            "a chain's checkpoints out of the order of their input",
        )?;
        observed = (observed.checked_add(e.observed))
            .ok_or_else(|| RecordError("observations past their count".into()))?;
        check(
            (e.length as usize) <= MAX_CHECKPOINT,
            "a checkpoint past 4 MiB",
        )?;
        decoded += e.length as usize;
        check(decoded <= MAX_FRAME, "a checkpoint frame past 8 MiB")?;
        consumed = c;
        entries.push(Entry {
            consumed: c,
            observed,
            length: e.length,
        });
    }
    *chain = Some((f.wire, consumed, observed));
    Ok(Frame {
        wire: f.wire,
        checkpoints: entries,
    })
}

fn read_head(w: RHead) -> Result<Head, RecordError> {
    check(
        (1..=MAX_ANALYSES).contains(&w.analyses.count),
        "no analysis, or more than 64",
    )?;
    let read = w.analyses.read?;
    let mut analyses: Vec<Analysis> = Vec::with_capacity(read.len());
    for (k, a) in read.into_iter().enumerate() {
        let a = read_analysis(a, k)?;
        check(
            !analyses.iter().any(|b| b.id == a.id),
            "two analyses of one id",
        )?;
        analyses.push(a);
    }
    let frames = w.frames.0?;
    for f in &frames {
        check(
            wire(&analyses, f.wire as usize),
            "a checkpoint frame of an analysis that doesn't read the wire",
        )?;
    }
    Ok(Head {
        content_id: w.content_id,
        host_version: w.host_version,
        analyses,
        frames,
    })
}

/// The head its decoded bytes `raw` spell.
fn head_from(raw: &[u8]) -> Result<Head, RecordError> {
    read_head(from_bytes(raw, "the head")?)
}

fn write_head(head: &Head) -> Result<WHead, RecordError> {
    check(
        (1..=MAX_ANALYSES).contains(&head.analyses.len()),
        "no analysis, or more than 64",
    )?;
    let analyses = (head.analyses.iter().enumerate())
        .map(|(k, a)| write_analysis(a, k))
        .collect::<Result<_, RecordError>>()?;
    let mut last: Option<(u32, i64, u64)> = None;
    let mut frames = Vec::with_capacity(head.frames.len());
    for f in &head.frames {
        let (mut consumed, mut observed) = match last {
            Some((w, c, o)) if w == f.wire => (c, o),
            _ => (0, 0),
        };
        let mut entries = Vec::with_capacity(f.checkpoints.len());
        for e in &f.checkpoints {
            let since = (e.observed.checked_sub(observed))
                .ok_or_else(|| RecordError("observations that go back".into()))?;
            entries.push(WEntry {
                consumed: delta(consumed, e.consumed)?,
                observed: since,
                length: e.length,
            });
            (consumed, observed) = (e.consumed, e.observed);
        }
        last = Some((f.wire, consumed, observed));
        frames.push(WFrame {
            wire: f.wire,
            checkpoints: entries,
        });
    }
    Ok(WHead {
        content_id: head.content_id,
        host_version: head.host_version,
        analyses,
        frames,
    })
}

/// One row's density overview as a walk finds it before its buckets: the row, its finest level's
/// shift, its first and last bucket that isn't 0 over its counts, None where none is, and how many
/// buckets each count holds that aren't 0, by `CountOf`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowSpan {
    pub row: u8,
    pub shift: u8,
    pub span: Option<(u64, u64)>,
    pub buckets: [u64; 3],
}

/// A density overview as a reader walks it: the writer's `Density`, or one analysis's read from
/// a record's bytes as it goes (`Opened::density`).
pub trait DensityWalk {
    /// Each row's, in order of row.
    fn rows(&self) -> Vec<RowSpan>;
    /// Each count's buckets that aren't 0, in order, as `(row, of, bucket, n)`: the row's place
    /// in `rows`, what the count counts, the bucket's index at the row's shift and how many start
    /// in it.
    fn walk(&self, each: impl FnMut(usize, CountOf, u64, u64));
}

impl DensityWalk for Density {
    fn rows(&self) -> Vec<RowSpan> {
        (self.rows.iter())
            .map(|r| {
                let first = r.counts.iter().filter_map(|c| c.buckets.first()).min();
                let last = r.counts.iter().filter_map(|c| c.buckets.last()).max();
                let mut buckets = [0; 3];
                for c in &r.counts {
                    buckets[c.of as usize] += c.buckets.len() as u64;
                }
                RowSpan {
                    row: r.row,
                    shift: r.shift,
                    span: first.zip(last).map(|(&(a, _), &(b, _))| (a, b)),
                    buckets,
                }
            })
            .collect()
    }

    fn walk(&self, mut each: impl FnMut(usize, CountOf, u64, u64)) {
        for (k, r) in self.rows.iter().enumerate() {
            for c in &r.counts {
                for &(j, n) in &c.buckets {
                    each(k, c.of, j, n);
                }
            }
        }
    }
}

/// What a walk over one analysis's encoded density sees, in order: each row's row and shift, then
/// each of its counts' byte saying what it counts and how many buckets it holds, followed by its
/// buckets, each as its distance past the one before and its count; and its end.
trait Sink {
    fn row(&mut self, row: u8, shift: u8);
    fn count(&mut self, of: u8, buckets: usize);
    fn bucket(&mut self, zeros: u64, n: u64);
    fn end(&mut self);
}

/// The density overview's encoding, read a value at a time as postcard reads it, by postcard's
/// rules and with its errors: what `encode_density` writes, without serde's visitors between.
struct Enc<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Enc<'_> {
    #[inline(always)]
    fn byte(&mut self) -> postcard::Result<u8> {
        let b = *(self.bytes.get(self.at)).ok_or(postcard::Error::DeserializeUnexpectedEnd)?;
        self.at += 1;
        Ok(b)
    }

    /// A varint of at most `max` bytes, its last at most `last`.
    #[inline(always)]
    fn varint(&mut self, max: usize, last: u8) -> postcard::Result<u64> {
        // Most of an overview's numbers take a byte.
        if let Some(&b) = self.bytes.get(self.at)
            && b < 0x80
        {
            self.at += 1;
            return Ok(u64::from(b));
        }
        let mut out = 0u64;
        for i in 0..max {
            let b = self.byte()?;
            out |= u64::from(b & 0x7f) << (7 * i);
            if b & 0x80 == 0 {
                return match i == max - 1 && b > last {
                    true => Err(postcard::Error::DeserializeBadVarint),
                    false => Ok(out),
                };
            }
        }
        Err(postcard::Error::DeserializeBadVarint)
    }

    #[inline(always)]
    fn u64(&mut self) -> postcard::Result<u64> {
        self.varint(10, 1)
    }

    /// A sequence's length: a `usize` varint, as wide as the platform's.
    fn len(&mut self) -> postcard::Result<usize> {
        self.len_of(usize::BITS).map(|v| v as usize)
    }

    /// A length as a platform whose `usize` is `bits` wide reads it.
    fn len_of(&mut self, bits: u32) -> postcard::Result<u64> {
        match bits {
            64 => self.varint(10, 1),
            _ => self.varint(5, 15).map(|v| v & u64::from(u32::MAX)),
        }
    }

    /// One analysis's density: its rows, each its row, its shift and its counts, each a byte
    /// saying what it counts and its buckets. `WRowOut` writes it.
    fn density(&mut self, sink: &mut impl Sink) -> postcard::Result<()> {
        for _ in 0..self.len()? {
            let (row, shift) = (self.byte()?, self.byte()?);
            sink.row(row, shift);
            for _ in 0..self.len()? {
                let of = self.byte()?;
                let buckets = self.len()?;
                sink.count(of, buckets);
                for _ in 0..buckets {
                    let zeros = self.u64()?;
                    sink.bucket(zeros, self.u64()?);
                }
            }
        }
        sink.end();
        Ok(())
    }
}

/// One row's density as a walk placed it: the row, its shift, what each of its counts counts, its
/// span, and its counts' buckets that aren't 0, by `CountOf`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct RowPlaced {
    row: u8,
    shift: u8,
    counts: Vec<CountOf>,
    span: Option<(u64, u64)>,
    buckets: [u64; 3],
}

/// One analysis's density held to its rules as it is walked, its buckets to the `length` of the
/// axis: what reading it whole held them to.
struct Check {
    length: i64,
    /// The row's buckets at its shift.
    buckets: u64,
    rows: Vec<RowPlaced>,
    next: u64,
    /// The count's first bucket.
    first: Option<u64>,
    broke: Option<String>,
}

impl Check {
    fn new(length: i64) -> Self {
        Self {
            length,
            buckets: 0,
            rows: vec![],
            next: 0,
            first: None,
            broke: None,
        }
    }

    fn broke(&mut self, why: &str) {
        self.broke.get_or_insert_with(|| why.to_owned());
    }

    /// The count's buckets into its row's span.
    fn ended(&mut self) {
        if let Some(a) = self.first.take()
            && let Some(r) = self.rows.last_mut()
        {
            let b = self.next - 1;
            r.span = Some(r.span.map_or((a, b), |(x, y)| (x.min(a), y.max(b))));
        }
    }
}

impl Sink for Check {
    fn row(&mut self, row: u8, shift: u8) {
        self.ended();
        if self.rows.last().is_some_and(|p| p.row >= row) {
            self.broke("density rows out of order, or one twice");
        }
        match shift <= MAX_SHIFT {
            true => self.buckets = (self.length.max(0) as u64).div_ceil(1u64 << shift),
            false => self.broke("a density shift past 62"),
        }
        // Rows in order number at most 256. Past a broken rule the density is refused, and the
        // rest of its bytes are only read.
        if self.broke.is_none() {
            self.rows.push(RowPlaced {
                row,
                shift,
                counts: vec![],
                span: None,
                buckets: [0; 3],
            });
        }
    }

    fn count(&mut self, of: u8, buckets: usize) {
        self.ended();
        self.next = 0;
        let Some(of) = CountOf::from_byte(of) else {
            return self.broke("a density count of nothing a row counts");
        };
        let Some(r) = self.rows.last_mut().filter(|_| self.broke.is_none()) else {
            return;
        };
        if r.counts.last().is_some_and(|&p| p >= of) {
            return self.broke("density counts out of order, or one twice");
        }
        r.counts.push(of);
        // Its buckets by the length listed: where one then breaks a rule, the density is refused.
        r.buckets[of as usize] = buckets as u64;
    }

    #[inline(always)]
    fn bucket(&mut self, zeros: u64, n: u64) {
        if self.broke.is_some() {
            return;
        }
        let Some(at) = (self.next.checked_add(zeros)).filter(|&at| at < self.buckets) else {
            return self.broke("a density bucket past the level's last");
        };
        if n == 0 {
            return self.broke("a density bucket of 0");
        }
        self.first.get_or_insert(at);
        self.next = at + 1;
    }

    fn end(&mut self) {
        self.ended();
    }
}

/// Each bucket of one analysis's density, its index from the distances before it, handed on with
/// its row's place and what its count counts.
struct Each<F> {
    row: usize,
    /// Every count's byte was held to `CountOf` as the record opened.
    of: Option<CountOf>,
    next: u64,
    each: F,
}

impl<F: FnMut(usize, CountOf, u64, u64)> Sink for Each<F> {
    fn row(&mut self, _: u8, _: u8) {
        self.row = self.row.wrapping_add(1);
    }

    fn count(&mut self, of: u8, _: usize) {
        self.of = CountOf::from_byte(of);
        self.next = 0;
    }

    #[inline(always)]
    fn bucket(&mut self, zeros: u64, n: u64) {
        let at = self.next.saturating_add(zeros);
        self.next = at.saturating_add(1);
        if let Some(of) = self.of {
            (self.each)(self.row, of, at, n);
        }
    }

    fn end(&mut self) {}
}

/// One analysis's density in a record's density overview, held to its rules: its rows and its
/// place in the overview's decoded bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Placed {
    rows: Vec<RowPlaced>,
    at: Range<usize>,
}

/// A record's density overview as its decoded bytes, and each analysis's place in them or why it
/// breaks a rule. Its buckets are read as a reader walks them, never held as a list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Densities {
    raw: Vec<u8>,
    each: Vec<Result<Placed, RecordError>>,
}

impl Densities {
    /// The `n` analyses' densities in `raw`, the overview's decoded bytes, each held to its rules
    /// and to the axis's `length`. Where the bytes don't spell the overview whole, or spell another
    /// number of densities, every analysis is without one.
    fn read(raw: Vec<u8>, n: usize, length: i64) -> Self {
        let mut e = Enc { bytes: &raw, at: 0 };
        let read = (|| -> postcard::Result<_> {
            let len = e.len()?;
            let mut each = vec![];
            // Past the head's analyses the overview is refused whole: their bytes are only read.
            for k in 0..len {
                let (from, mut c) = (e.at, Check::new(length));
                e.density(&mut c)?;
                if k < n {
                    each.push(match c.broke {
                        Some(why) => Err(RecordError(why)),
                        None => Ok(Placed {
                            rows: c.rows,
                            at: from..e.at,
                        }),
                    });
                }
            }
            Ok((len, each))
        })();
        let placed = match read {
            Err(err) => Err(RecordError(format!("the density overview: {err}"))),
            Ok(_) if e.at < raw.len() => Err(RecordError(format!(
                "the density overview: {} bytes after its last field",
                raw.len() - e.at
            ))),
            Ok(read) => Ok(read),
        };
        let each = match placed {
            Ok((len, each)) if len == n => each,
            Ok(_) => (0..n)
                .map(|_| bad("a density overview not of each analysis"))
                .collect(),
            Err(e) => (0..n).map(|_| Err(e.clone())).collect(),
        };
        match each.iter().any(Result::is_ok) {
            true => Self { raw, each },
            false => Self { raw: vec![], each },
        }
    }

    /// Every analysis without a density overview, for `why`.
    fn broken(why: &RecordError, n: usize) -> Self {
        Self {
            raw: vec![],
            each: (0..n).map(|_| Err(why.clone())).collect(),
        }
    }
}

/// One analysis's density overview in a record, read from the overview's decoded bytes as it is
/// walked: none of its buckets is held.
#[derive(Clone, Copy, Debug)]
pub struct DensityRead<'a> {
    placed: &'a Placed,
    bytes: &'a [u8],
}

impl DensityRead<'_> {
    /// Each bucket with its row's place in `rows` and what its count counts.
    fn each(&self, each: impl FnMut(usize, CountOf, u64, u64)) {
        let mut sink = Each {
            row: usize::MAX,
            of: None,
            next: 0,
            each,
        };
        let mut e = Enc {
            bytes: self.bytes,
            at: 0,
        };
        // It read whole as the record opened, so it reads whole again.
        let _ = e.density(&mut sink);
    }

    /// The overview as the writer's `Density`, its buckets in lists.
    pub fn to_density(&self) -> Density {
        let mut rows: Vec<RowDensity> = (self.placed.rows.iter())
            .map(|r| RowDensity {
                row: r.row,
                shift: r.shift,
                counts: (r.counts.iter())
                    .map(|&of| Count {
                        of,
                        buckets: vec![],
                    })
                    .collect(),
            })
            .collect();
        self.each(|row, of, j, n| {
            let count = (rows.get_mut(row)).and_then(|r| r.counts.iter_mut().find(|c| c.of == of));
            if let Some(c) = count {
                c.buckets.push((j, n));
            }
        });
        Density { rows }
    }
}

impl DensityWalk for DensityRead<'_> {
    fn rows(&self) -> Vec<RowSpan> {
        (self.placed.rows.iter())
            .map(|r| RowSpan {
                row: r.row,
                shift: r.shift,
                span: r.span,
                buckets: r.buckets,
            })
            .collect()
    }

    fn walk(&self, each: impl FnMut(usize, CountOf, u64, u64)) {
        self.each(each);
    }
}

/// `d` as the record writes it, each bucket's index as its distance from the one before: what
/// `Enc::density` reads back. Checked first, so that it writes from `d` itself.
fn write_density(d: &Density) -> Result<Vec<WRowOut<'_>>, RecordError> {
    for (k, r) in d.rows.iter().enumerate() {
        check(
            r.shift <= MAX_SHIFT && (k == 0 || d.rows[k - 1].row < r.row),
            "density rows out of order, or a shift past 62",
        )?;
        for (i, c) in r.counts.iter().enumerate() {
            check(
                i == 0 || r.counts[i - 1].of < c.of,
                "density counts out of order",
            )?;
            let mut next = 0u64;
            for &(at, n) in &c.buckets {
                check(
                    at >= next && n >= 1,
                    "density buckets out of order, or of 0",
                )?;
                next = at + 1;
            }
        }
    }
    let rows = (d.rows.iter())
        .map(|r| WRowOut {
            row: r.row,
            shift: r.shift,
            counts: (r.counts.iter())
                .map(|c| WCountOut {
                    of: c.of.byte(),
                    buckets: Deltas(&c.buckets),
                })
                .collect(),
        })
        .collect();
    Ok(rows)
}

/// A row's density as written, from the density's own buckets.
#[derive(Serialize)]
struct WRowOut<'a> {
    row: u8,
    shift: u8,
    counts: Vec<WCountOut<'a>>,
}

#[derive(Serialize)]
struct WCountOut<'a> {
    of: u8,
    buckets: Deltas<'a>,
}

/// Buckets in order, each written as its index less the one after the bucket before, and its
/// count.
struct Deltas<'a>(&'a [(u64, u64)]);

impl Serialize for Deltas<'_> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq;
        let mut seq = s.serialize_seq(Some(self.0.len()))?;
        let mut next = 0u64;
        for &(at, n) in self.0 {
            seq.serialize_element(&(at - next, n))?;
            next = at + 1;
        }
        seq.end()
    }
}

/// The density overview's decoded bytes.
pub fn encode_density(density: &[Density]) -> Result<Vec<u8>, RecordError> {
    let ws = density
        .iter()
        .map(write_density)
        .collect::<Result<Vec<_>, _>>()?;
    to_bytes(&ws)
}

/// `raw` as one zstd frame at the record's level and window log, with its content size and
/// checksum, compressed in one call.
pub fn compress_frame(raw: &[u8]) -> Result<Vec<u8>, RecordError> {
    use zstd::zstd_safe::{CCtx, CParameter};
    let zstd = |code: usize| RecordError(zstd::zstd_safe::get_error_name(code).to_owned());
    let mut c = CCtx::try_create().ok_or_else(|| RecordError("no zstd context".into()))?;
    c.set_parameter(CParameter::CompressionLevel(LEVEL))
        .map_err(zstd)?;
    c.set_parameter(CParameter::WindowLog(WINDOW_LOG))
        .map_err(zstd)?;
    c.set_parameter(CParameter::ChecksumFlag(true))
        .map_err(zstd)?;
    c.set_parameter(CParameter::ContentSizeFlag(true))
        .map_err(zstd)?;
    let mut out = Vec::with_capacity(compress_bound(raw.len()));
    c.compress2(&mut out, raw).map_err(zstd)?;
    Ok(out)
}

/// A frame's decoded bytes: exactly `len` of them, at most `max`, the frame stating its size and
/// its checksum matching.
pub fn inflate_frame(frame: &[u8], len: usize, max: usize) -> Result<Vec<u8>, RecordError> {
    check(len <= max, "a frame past what it decodes to at most")?;
    match zstd::zstd_safe::get_frame_content_size(frame) {
        Ok(Some(n)) if n == len as u64 => {}
        _ => return bad("a frame that doesn't state its decoded length"),
    }
    Ok(inflate_limited(frame, len, max)?)
}

/// One chain's checkpoints, encoded, for a writer to frame: each with the input it had taken and
/// the observations that was from the start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chain {
    pub wire: u32,
    pub checkpoints: Vec<(i64, u64, Vec<u8>)>,
}

/// The payload of a decode record holding `head`'s content id, host version and analyses, the
/// density overview `density` (one entry an analysis) and `chains`' checkpoints, in frames that
/// close once their checkpoints reach `FRAME_AT` and at each chain's last. `head.frames` is
/// ignored: the frames are these. Returns the payload and the head it states.
pub fn payload(
    head: &Head,
    density: &[Density],
    chains: &[Chain],
) -> Result<(Vec<u8>, Head), RecordError> {
    check(
        density.len() == head.analyses.len(),
        "a density entry not for each analysis",
    )?;
    let mut frames: Vec<Frame> = vec![];
    let mut raws: Vec<Vec<u8>> = vec![];
    for c in chains {
        check(
            wire(&head.analyses, c.wire as usize),
            "checkpoints of an analysis that doesn't read the wire",
        )?;
        let mut open: Option<(Frame, Vec<u8>)> = None;
        for (consumed, observed, bytes) in &c.checkpoints {
            check(bytes.len() <= MAX_CHECKPOINT, "a checkpoint past 4 MiB")?;
            let (f, raw) = open.get_or_insert_with(|| {
                (
                    Frame {
                        wire: c.wire,
                        checkpoints: vec![],
                    },
                    vec![],
                )
            });
            f.checkpoints.push(Entry {
                consumed: *consumed,
                observed: *observed,
                length: bytes.len() as u32,
            });
            raw.extend_from_slice(bytes);
            if raw.len() >= FRAME_AT {
                let (f, raw) = open.take().expect("just filled");
                frames.push(f);
                raws.push(raw);
            }
        }
        if let Some((f, raw)) = open {
            frames.push(f);
            raws.push(raw);
        }
    }
    let head = Head {
        frames,
        ..head.clone()
    };
    let head_raw = to_bytes(&write_head(&head)?)?;
    // Held as a reader holds it, so a writer never states what a reader refuses.
    head_from(&head_raw)?;
    check(head_raw.len() <= MAX_HEAD, "a head past 64 MiB")?;
    let density_raw = encode_density(density)?;
    check(
        density_raw.len() <= MAX_DENSITY,
        "a density overview past 64 MiB",
    )?;
    let head_frame = compress_frame(&head_raw)?;
    let density_frame = compress_frame(&density_raw)?;
    let frame_bytes = raws
        .iter()
        .map(|r| compress_frame(r))
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    out.extend_from_slice(&VERSION.to_le_bytes());
    for n in [
        frame_bytes.len(),
        head_raw.len(),
        head_frame.len(),
        density_raw.len(),
        density_frame.len(),
    ] {
        out.extend_from_slice(&(n as u32).to_le_bytes());
    }
    for f in &frame_bytes {
        out.extend_from_slice(&(f.len() as u32).to_le_bytes());
    }
    out.extend_from_slice(&head_frame);
    out.extend_from_slice(&density_frame);
    for f in &frame_bytes {
        out.extend_from_slice(f);
    }
    Ok((out, head))
}

/// The record around `payload`, its framing included.
pub fn record(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(record::FRAMING + payload.len());
    record::write_of(&mut out, KIND, &[payload]);
    out
}

/// The record's bytes from its start to the end of its density frame, as a header places it: what
/// a reader with random access fetches first.
pub fn head_length(payload: &[u8]) -> Option<u64> {
    let p = Prefix::of(payload).ok()?;
    Some(record::PAYLOAD_AT as u64 + p.frames_at as u64)
}

/// A record's result (FORMAT.md, "Payload"): its version, and its head, density overview and
/// checkpoint frames decoded. Two records hold the same result where these are equal, whatever
/// their frames' compressed bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unpacked {
    pub version: u16,
    pub head: Vec<u8>,
    pub density: Vec<u8>,
    pub frames: Vec<Vec<u8>>,
}

/// The result of the record whose payload is `payload`, every frame decoded whole and held to the
/// lengths the prefix and the head give it.
pub fn result(payload: &[u8]) -> Result<Unpacked, RecordError> {
    let p = Prefix::of(payload)?;
    let frames_total: u64 = p.frame_lens.iter().map(|&l| u64::from(l)).sum();
    check(
        p.frames_at as u64 + frames_total == payload.len() as u64,
        "frames that don't fill the payload to its end",
    )?;
    let lens_end = PREFIX + 4 * p.frame_lens.len();
    let head_frame = &payload[lens_end..lens_end + p.head_frame as usize];
    let density_frame = &payload[lens_end + p.head_frame as usize..p.frames_at];
    let head = inflate_frame(head_frame, p.head_len as usize, MAX_HEAD)?;
    let read = head_from(&head)?;
    check(
        read.frames.len() == p.frame_lens.len(),
        "a head that lists another number of frames than the payload",
    )?;
    let density = inflate_frame(density_frame, p.density_len as usize, MAX_DENSITY)?;
    let mut frames = Vec::with_capacity(p.frame_lens.len());
    let mut at = p.frames_at;
    for (f, &len) in read.frames.iter().zip(&p.frame_lens) {
        let decoded: usize = f.checkpoints.iter().map(|e| e.length as usize).sum();
        frames.push(inflate_frame(
            &payload[at..at + len as usize],
            decoded,
            MAX_FRAME,
        )?);
        at += len as usize;
    }
    Ok(Unpacked {
        version: VERSION,
        head,
        density,
        frames,
    })
}

/// The payload's fixed fields and the frames' lengths.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Prefix {
    head_len: u32,
    head_frame: u32,
    density_len: u32,
    density_frame: u32,
    frame_lens: Vec<u32>,
    /// Where the checkpoint frames start, in the payload.
    frames_at: usize,
}

impl Prefix {
    /// From the payload's first bytes: at least up to its density frame's end.
    fn of(bytes: &[u8]) -> Result<Self, RecordError> {
        let u32_at = |k: usize| {
            bytes
                .get(k..k + 4)
                .map(|b| u32::from_le_bytes(b.try_into().expect("4 bytes")))
                .ok_or_else(|| RecordError("a record too short for its prefix".into()))
        };
        let version = (bytes.get(..2)).map(|b| u16::from_le_bytes([b[0], b[1]]));
        check(
            version == Some(VERSION),
            "a record of a version this reader doesn't know",
        )?;
        let f = u32_at(2)? as usize;
        let (head_len, head_frame, density_len, density_frame) =
            (u32_at(6)?, u32_at(10)?, u32_at(14)?, u32_at(18)?);
        check(head_len as usize <= MAX_HEAD, "a head past 64 MiB")?;
        check(
            density_len as usize <= MAX_DENSITY,
            "a density overview past 64 MiB",
        )?;
        check(
            head_frame as usize <= compress_bound(head_len as usize)
                && density_frame as usize <= compress_bound(density_len as usize),
            "a frame longer than zstd's bound for its decoded length",
        )?;
        // Each length takes 4 bytes, so the bytes bound the count.
        let lens_end = (f.checked_mul(4))
            .and_then(|n| n.checked_add(PREFIX))
            .filter(|&n| n <= bytes.len())
            .ok_or_else(|| RecordError("a record too short for its frames' lengths".into()))?;
        let frame_lens = (0..f)
            .map(|k| u32_at(PREFIX + 4 * k))
            .collect::<Result<_, _>>()?;
        let frames_at = lens_end + head_frame as usize + density_frame as usize;
        Ok(Self {
            head_len,
            head_frame,
            density_len,
            density_frame,
            frame_lens,
            frames_at,
        })
    }
}

/// A decode record opened: its head, each analysis's density overview, and where each checkpoint
/// frame lies, for a reader to fetch as a window needs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    pub head: Head,
    /// Each analysis's density overview, in the head's order, or the reason it breaks a rule.
    density: Densities,
    /// Each checkpoint frame's offset and length in the record, from its start.
    frames: Vec<(u64, u32)>,
    length: u64,
}

impl Opened {
    /// The record placed at `place`, from its first `place.head` bytes, `head`: its framing, prefix,
    /// head and density frame. Its own check covers bytes a reader with random access doesn't
    /// fetch, so each frame's checksum stands for it.
    pub fn open(head: &[u8], place: Place, expect: &Expect) -> Result<Self, RecordError> {
        check(
            head.len() as u64 == place.head,
            "the record's head bytes are not all there",
        )?;
        check(place.head <= place.length, "a head past its record")?;
        check(
            place.length >= record::FRAMING as u64,
            "a record shorter than its framing",
        )?;
        check(head.first() == Some(&KIND), "not a decode record")?;
        let n = (head.get(1..5))
            .map(|b| u32::from_le_bytes(b.try_into().expect("4 bytes")) as u64)
            .ok_or_else(|| RecordError("a record too short for its framing".into()))?;
        check(
            n + record::FRAMING as u64 == place.length,
            "a record whose length isn't the one its header places",
        )?;
        let payload = &head[record::PAYLOAD_AT..];
        let p = Prefix::of(payload)?;
        check(
            (record::PAYLOAD_AT + p.frames_at) as u64 == place.head,
            "a head that doesn't end at its density frame's end",
        )?;
        let frames_total: u64 = p.frame_lens.iter().map(|&l| u64::from(l)).sum();
        check(
            p.frames_at as u64 + frames_total == n,
            "frames that don't fill the payload to its end",
        )?;
        let lens_end = PREFIX + 4 * p.frame_lens.len();
        let head_frame = &payload[lens_end..lens_end + p.head_frame as usize];
        let density_frame = &payload[lens_end + p.head_frame as usize..p.frames_at];
        let raw = inflate_frame(head_frame, p.head_len as usize, MAX_HEAD)?;
        let head = head_from(&raw)?;
        check(
            head.content_id == expect.content_id,
            "a record of another recording's content",
        )?;
        check(
            head.frames.len() == p.frame_lens.len(),
            "a head that lists another number of frames than the payload",
        )?;
        for (f, &len) in head.frames.iter().zip(&p.frame_lens) {
            let decoded: usize = f.checkpoints.iter().map(|e| e.length as usize).sum();
            check(
                len as usize <= compress_bound(decoded),
                "a frame longer than zstd's bound for its decoded length",
            )?;
        }
        let n = head.analyses.len();
        let density = match inflate_frame(density_frame, p.density_len as usize, MAX_DENSITY) {
            Ok(raw) => Densities::read(raw, n, expect.length),
            Err(e) => Densities::broken(&e, n),
        };
        let mut at = (record::PAYLOAD_AT + p.frames_at) as u64;
        let mut frames = Vec::with_capacity(p.frame_lens.len());
        for &len in &p.frame_lens {
            frames.push((at, len));
            at += u64::from(len);
        }
        Ok(Self {
            head,
            density,
            frames,
            length: place.length,
        })
    }

    /// The whole record, `bytes`, its check verified, as `open` reads its head.
    pub fn open_whole(bytes: &[u8], expect: &Expect) -> Result<Self, RecordError> {
        let len = match record::next(bytes, u32::MAX as usize) {
            record::Next::Record { kind, len, .. } if kind == KIND && len == bytes.len() => len,
            _ => return bad("not one whole decode record"),
        };
        let payload = &bytes[record::PAYLOAD_AT..len - CHECK_LEN];
        let head = head_length(payload).ok_or_else(|| RecordError("a record's prefix".into()))?;
        // `head_length` fails where the prefix does, so this only bounds it.
        let head = head.min(bytes.len() as u64);
        let place = Place {
            offset: 0,
            length: bytes.len() as u64,
            head,
        };
        Self::open(&bytes[..head as usize], place, expect)
    }

    /// Checkpoint frame `k`'s offset and length in the record, from its start.
    pub fn frame_at(&self, k: usize) -> Option<(u64, u32)> {
        self.frames.get(k).copied()
    }

    /// The checkpoints of frame `k`, from its bytes `frame`.
    pub fn checkpoints(&self, k: usize, frame: &[u8]) -> Result<Vec<Checkpoint>, RecordError> {
        let f = (self.head.frames.get(k)).ok_or_else(|| RecordError("no such frame".into()))?;
        let (_, len) = self.frames[k];
        check(frame.len() == len as usize, "a frame of another length")?;
        let decoded: usize = f.checkpoints.iter().map(|e| e.length as usize).sum();
        let raw = inflate_frame(frame, decoded, MAX_FRAME)?;
        let mut at = 0;
        let mut out = Vec::with_capacity(f.checkpoints.len());
        for e in &f.checkpoints {
            let bytes = &raw[at..at + e.length as usize];
            at += e.length as usize;
            out.push(decode_checkpoint(bytes, e.consumed)?);
        }
        Ok(out)
    }

    /// The record's length, its framing included.
    pub fn length(&self) -> u64 {
        self.length
    }

    /// Analysis `k`'s density overview, `k` in the head's order, or the reason it breaks a rule,
    /// which leaves the analysis without one. None past the head's analyses, and once
    /// `forget_densities` has let them go.
    pub fn density(&self, k: usize) -> Option<Result<DensityRead<'_>, &RecordError>> {
        let placed = self.density.each.get(k)?;
        Some(placed.as_ref().map(|placed| DensityRead {
            placed,
            bytes: self.density.raw.get(placed.at.clone()).unwrap_or(&[]),
        }))
    }

    /// How many density overviews it holds, read or broken: the head's analyses', until
    /// `forget_densities`.
    pub fn densities(&self) -> usize {
        self.density.each.len()
    }

    /// The density overview's decoded bytes it holds, from which each analysis's is walked.
    pub fn density_bytes(&self) -> usize {
        self.density.raw.len()
    }

    /// Lets go of the density overview's bytes, once a reader has walked what it needs of them.
    pub fn forget_densities(&mut self) {
        self.density = Densities::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::header::Auxiliary;

    /// A header's `auxiliary` places the record by `decode`, leaves out every other key, and
    /// reads one it can't take as none.
    #[test]
    fn a_headers_decode_key_places_the_record_or_says_nothing() {
        let read = |json: &str| serde_json::from_str::<Auxiliary>(json).unwrap().decode;
        let place = Place {
            offset: 10,
            length: 200,
            head: 60,
        };
        assert_eq!(
            read(r#"{"decode":{"offset":10,"length":200,"head":60}}"#),
            Some(place)
        );
        assert_eq!(
            read(r#"{"later":[1],"decode":{"offset":10,"length":200,"head":60,"x":1}}"#),
            Some(place)
        );
        assert_eq!(read(r#"{}"#), None);
        assert_eq!(
            read(r#"{"decode":{"offset":-1,"length":200,"head":60}}"#),
            None
        );
        assert_eq!(read(r#"{"decode":"there"}"#), None);
        assert_eq!(read(r#"{"decode":[1,2,3]}"#), None);
        assert_eq!(
            read(r#"{"decode":{"offset":1.5,"length":200,"head":60}}"#),
            None
        );
        assert_eq!(
            read(r#"{"decode":{"offset":{"a":[1]},"length":200,"head":60}}"#),
            None
        );
        assert_eq!(read(r#"{"decode":{"length":200,"head":60}}"#), None);
        assert_eq!(read(r#"{"decode":{"offset":10,"length":200}}"#), None);
        assert_eq!(read(r#"{"decode":null,"x":{"decode":1}}"#), None);
        assert_eq!(read(r#"{"decode":true}"#), None);
        assert_eq!(read(r#"{"decode":5}"#), None);
        assert_eq!(
            read(r#"{"decode":{"offset":"10","length":200,"head":60}}"#),
            None
        );
        assert_eq!(
            read(r#"{"decode":{"offset":1e20,"length":200,"head":60}}"#),
            None
        );
    }

    /// A density overview reads back as it was written: each bucket's index from its distance
    /// to the one before, its counts, what each counts, and each row's row and shift. The buckets
    /// lie far enough apart that an index written in place of its distance reads back as another.
    #[test]
    fn a_density_overview_reads_back_as_written() {
        let d = Density {
            rows: vec![
                RowDensity {
                    row: 0,
                    shift: 3,
                    counts: vec![Count {
                        of: CountOf::Tops,
                        buckets: vec![(0, 2), (5, 1), (6, 7), (900, 1)],
                    }],
                },
                RowDensity {
                    row: 3,
                    shift: 5,
                    counts: vec![
                        Count {
                            of: CountOf::Children,
                            buckets: vec![(4, 1), (40, 3)],
                        },
                        Count {
                            of: CountOf::Conditions,
                            buckets: vec![(40, 1)],
                        },
                    ],
                },
            ],
        };
        let raw = encode_density(std::slice::from_ref(&d)).unwrap();
        let read = Densities::read(raw, 1, 1 << 16);
        assert_eq!(walked(&read), [Ok(d.clone())]);
        let placed = read.each[0].as_ref().unwrap();
        let rows: Vec<_> = (placed.rows.iter())
            .map(|r| (r.row, r.shift, r.counts.clone(), r.span, r.buckets))
            .collect();
        assert_eq!(
            rows,
            [
                (0, 3, vec![CountOf::Tops], Some((0, 900)), [4, 0, 0]),
                (
                    3,
                    5,
                    vec![CountOf::Children, CountOf::Conditions],
                    Some((4, 40)),
                    [0, 2, 1]
                ),
            ],
            "each row's first and last bucket, and its buckets by count"
        );
        let walked = DensityRead {
            placed,
            bytes: &read.raw[placed.at.clone()],
        };
        assert_eq!(walked.rows(), d.rows(), "as the writer's density says");
    }

    /// A varint reads as postcard reads it: each width's, the 32-bit platform's lengths too
    /// (the browser's), over every value's encoding, cuts of it and bytes past its last.
    #[test]
    fn a_varint_reads_as_postcard_reads_it() {
        let mut inputs: Vec<Vec<u8>> = vec![];
        for v in [
            0u64,
            1,
            127,
            128,
            300,
            65_535,
            65_536,
            u32::MAX as u64,
            1 << 35,
            u64::MAX,
        ] {
            let b = postcard::to_allocvec(&v).unwrap();
            inputs.extend((0..=b.len()).map(|k| b[..k].to_vec()));
        }
        for len in 1..=11 {
            for last in [0u8, 1, 2, 3, 4, 15, 16, 0x7f, 0x80] {
                inputs.push([vec![0xffu8; len - 1], vec![last]].concat());
                inputs.push([vec![0x80u8; len - 1], vec![last]].concat());
            }
        }
        let ours = |b: &[u8], read: fn(&mut Enc) -> postcard::Result<u64>| {
            let mut e = Enc { bytes: b, at: 0 };
            read(&mut e).map(|v| (v, e.at))
        };
        let theirs = |r: postcard::Result<(u64, &[u8])>, b: &[u8]| {
            r.map(|(v, rest)| (v, b.len() - rest.len()))
        };
        for b in &inputs {
            let p64 = theirs(postcard::take_from_bytes::<u64>(b), b);
            assert_eq!(ours(b, |e| e.u64()), p64, "u64 {b:?}");
            assert_eq!(ours(b, |e| e.len_of(64)), p64, "a 64-bit length {b:?}");
            let p32 = postcard::take_from_bytes::<u32>(b).map(|(v, r)| (u64::from(v), r));
            assert_eq!(
                ours(b, |e| e.len_of(32)),
                theirs(p32, b),
                "a 32-bit length {b:?}"
            );
        }
    }

    /// The density overview read whole by serde, as a model of the walk in place: every
    /// analysis's buckets in lists, each held to its rules.
    #[derive(Deserialize)]
    struct WRow {
        row: u8,
        shift: u8,
        counts: Vec<WCount>,
    }

    #[derive(Deserialize)]
    struct WCount {
        of: u8,
        buckets: Vec<(u64, u64)>,
    }

    fn whole(raw: &[u8], n: usize, length: i64) -> Vec<Result<Density, RecordError>> {
        let row = |w: WRow| -> Result<RowDensity, RecordError> {
            check(w.shift <= MAX_SHIFT, "a density shift past 62")?;
            let buckets = (length.max(0) as u64).div_ceil(1u64 << w.shift);
            let mut counts: Vec<Count> = vec![];
            for c in w.counts {
                let of = CountOf::from_byte(c.of)
                    .ok_or_else(|| RecordError("a density count of nothing a row counts".into()))?;
                check(
                    counts.last().is_none_or(|p| p.of < of),
                    "density counts out of order, or one twice",
                )?;
                let (mut out, mut next) = (vec![], 0u64);
                for (zeros, n) in c.buckets {
                    let at = (next.checked_add(zeros))
                        .filter(|&at| at < buckets)
                        .ok_or_else(|| {
                            RecordError("a density bucket past the level's last".into())
                        })?;
                    check(n >= 1, "a density bucket of 0")?;
                    out.push((at, n));
                    next = at + 1;
                }
                counts.push(Count { of, buckets: out });
            }
            Ok(RowDensity {
                row: w.row,
                shift: w.shift,
                counts,
            })
        };
        let one = |ws: Vec<WRow>| -> Result<Density, RecordError> {
            let mut rows: Vec<RowDensity> = vec![];
            for w in ws {
                let ordered = rows.last().is_none_or(|p| p.row < w.row);
                let r = row(w);
                check(ordered, "density rows out of order, or one twice")?;
                rows.push(r?);
            }
            Ok(Density { rows })
        };
        match from_bytes::<Vec<Vec<WRow>>>(raw, "the density overview") {
            Ok(ws) if ws.len() == n => ws.into_iter().map(one).collect(),
            Ok(_) => (0..n)
                .map(|_| bad("a density overview not of each analysis"))
                .collect(),
            Err(e) => (0..n).map(|_| Err(e.clone())).collect(),
        }
    }

    /// Each analysis's density as the walk gives it back, in lists.
    fn walked(d: &Densities) -> Vec<Result<Density, RecordError>> {
        (d.each.iter())
            .map(|p| {
                let p = p.as_ref().map_err(Clone::clone)?;
                let read = DensityRead {
                    placed: p,
                    bytes: &d.raw[p.at.clone()],
                };
                Ok(read.to_density())
            })
            .collect()
    }

    /// Read in place, an overview reads as it did read whole: each analysis's buckets, or the
    /// same reason it breaks a rule, over overviews that keep them, break one, or end early or
    /// late, and over every cut and every changed byte of one that holds.
    #[test]
    fn a_density_overview_read_in_place_reads_as_it_did_whole() {
        let count = |of, buckets: Vec<(u64, u64)>| Count { of, buckets };
        let row = |row, shift, counts| RowDensity { row, shift, counts };
        let good = vec![
            Density {
                rows: vec![
                    row(
                        0,
                        3,
                        vec![
                            count(CountOf::Tops, vec![(0, 2), (5, 1), (6, 7), (900, 1)]),
                            count(CountOf::Conditions, vec![(5, 1)]),
                        ],
                    ),
                    row(2, 4, vec![count(CountOf::Children, vec![(40, 3)])]),
                ],
            },
            Density::default(),
            Density {
                rows: vec![
                    row(1, 10, vec![count(CountOf::Tops, vec![])]),
                    row(
                        4,
                        10,
                        vec![
                            count(CountOf::Children, vec![(2, 1)]),
                            count(CountOf::Conditions, vec![(5, 300)]),
                        ],
                    ),
                ],
            },
        ];
        let raw = encode_density(&good).unwrap();
        let length = 8 * 1000;
        // Written as the writer writes them, the reader's rules broken one at a time. A density
        // as postcard writes it: each row's row, shift and counts, each count's byte saying what
        // it counts and its buckets, each bucket's distance past the one before and its count.
        type Written = Vec<(u8, u8, Vec<(u8, Vec<(u64, u64)>)>)>;
        let as_written = |ds: &[Written]| postcard::to_allocvec(&ds.to_vec()).unwrap();
        let broken = [
            as_written(&[vec![(0, 63, vec![(0, vec![(0, 1)])])]]),
            as_written(&[vec![(2, 3, vec![]), (1, 3, vec![])]]),
            as_written(&[vec![(2, 3, vec![]), (2, 3, vec![])]]),
            as_written(&[vec![(0, 3, vec![(2, vec![]), (1, vec![])])]]),
            as_written(&[vec![(0, 3, vec![(1, vec![]), (1, vec![])])]]),
            as_written(&[vec![(0, 3, vec![(3, vec![(0, 1)])])]]),
            as_written(&[vec![(0, 3, vec![(0, vec![(999, 1), (0, 1)])])]]),
            as_written(&[vec![(0, 3, vec![(0, vec![(1, 1), (u64::MAX, 1)])])]]),
            as_written(&[vec![(0, 3, vec![(0, vec![(1, 0)])])]]),
            // A bucket past the last at its own row's shift, inside the last at the row's before.
            as_written(&[vec![
                (0, 3, vec![(0, vec![(999, 1)])]),
                (1, 4, vec![(0, vec![(999, 1)])]),
            ]]),
            as_written(&[vec![(0, 3, vec![(0, vec![(1, 1)])])], vec![]]),
            [&raw[..], &[0]].concat(),
            vec![],
            vec![1, 1, 0, 3, 1, 0, 2, 0],
        ];
        let mut cases: Vec<(Vec<u8>, usize)> = vec![(raw.clone(), 3), (raw.clone(), 2)];
        cases.extend(broken.into_iter().map(|b| (b, 1)));
        for cut in 0..raw.len() {
            cases.push((raw[..cut].to_vec(), 3));
        }
        for at in 0..raw.len() {
            for byte in [0, 1, 2, 3, 0x7f, 0x80, 0xff] {
                let mut b = raw.clone();
                b[at] = byte;
                cases.push((b, 3));
            }
        }
        let mut differ = 0;
        for (b, n) in &cases {
            let read = Densities::read(b.clone(), *n, length);
            assert_eq!(walked(&read), whole(b, *n, length), "{b:?} as {n}");
            if read.each.iter().all(Result::is_err) {
                assert!(
                    read.raw.is_empty(),
                    "bytes kept with nothing to walk in them"
                );
            }
            differ += usize::from(walked(&read).iter().any(Result::is_err));
        }
        assert_eq!(
            walked(&Densities::read(raw.clone(), 3, length)),
            good.into_iter().map(Ok).collect::<Vec<_>>()
        );
        assert!(differ > cases.len() / 2, "few cases broke a rule: {differ}");
    }

    /// A row's count listed twice is refused before its length is added to the row's buckets: a
    /// second length of 2^64 - 1 would overflow them.
    #[test]
    fn a_count_listed_twice_is_refused_before_its_buckets_are_added() {
        // One analysis, one row (row 0, shift 0), its tops with one bucket, then its tops again
        // with 2^64 - 1 buckets, which the bytes end before.
        let mut raw = vec![1, 1, 0, 0, 2, 0, 1, 0, 1, 0];
        raw.extend_from_slice(&[0xff; 9]);
        raw.push(1);
        let read = Densities::read(raw.clone(), 1, 100);
        assert_eq!(walked(&read), whole(&raw, 1, 100));
        let why = read.each[0].as_ref().unwrap_err();
        assert!(why.0.starts_with("the density overview: "), "{why:?}");
    }

    /// `HEAD_AT_MOST` counts a frame length for each frame a head can list: the least a listed
    /// frame takes of the head is a byte for each of five numbers, as it holds at least one
    /// checkpoint.
    #[test]
    fn the_least_frame_a_head_lists_takes_five_of_its_bytes() {
        let least = WFrame {
            wire: 0,
            checkpoints: vec![WEntry {
                consumed: 0,
                observed: 0,
                length: 0,
            }],
        };
        assert_eq!(postcard::to_allocvec(&least).unwrap().len(), 5);
        let head = |checkpoints| WHead {
            content_id: [0; 32],
            host_version: 1,
            analyses: vec![WAnalysis {
                id: "a".into(),
                decoder: "d".into(),
                major: 1,
                output: 1,
                state: 1,
                inputs: vec![("p".into(), WInput::Channel("c".into()))],
                settings: vec![],
                summaries: vec![],
            }],
            frames: vec![WFrame {
                wire: 0,
                checkpoints,
            }],
        };
        let e = read(&head(vec![])).unwrap_err();
        assert!(e.0.contains("no checkpoint"), "{e:?}");
        let one = WEntry {
            consumed: 1,
            observed: 1,
            length: 1,
        };
        read(&head(vec![one])).unwrap();
    }

    /// A chain's frames lie together: one whose wire analysis comes before the frame's before it
    /// is refused, so a chain listed again after another's never reads.
    #[test]
    fn a_chains_frames_apart_are_refused_by_their_order() {
        let wire = |id: &str| WAnalysis {
            id: id.into(),
            decoder: "d".into(),
            major: 1,
            output: 1,
            state: 1,
            inputs: vec![("p".into(), WInput::Channel("c".into()))],
            settings: vec![],
            summaries: vec![],
        };
        let frame = |wire| WFrame {
            wire,
            checkpoints: vec![WEntry {
                consumed: 1,
                observed: 1,
                length: 1,
            }],
        };
        let head = |wires: &[u32]| WHead {
            content_id: [0; 32],
            host_version: 1,
            analyses: vec![wire("a"), wire("b")],
            frames: wires.iter().map(|&w| frame(w)).collect(),
        };
        read(&head(&[0, 0, 1])).unwrap();
        assert_eq!(
            read(&head(&[0, 1, 0])),
            bad("a chain's checkpoints out of the order of the analyses")
        );
    }

    /// FORMAT.md, the record's analyses: a setting's choice, then its value; a decimal is 5, its
    /// places as a u8, then its value in units as an i64. A head holding one reads it back.
    #[test]
    fn a_decimal_setting_is_written_as_its_choice_its_places_and_its_units() {
        let bytes = postcard::to_allocvec(&WSetting::Decimal(2, 50)).unwrap();
        assert_eq!(
            bytes,
            [5, 2, 100],
            "choice 5, 2 places, 50 as a zigzag varint"
        );
        assert_eq!(postcard::to_allocvec(&WSetting::Time(3)).unwrap(), [4, 6]);
        let head = WHead {
            content_id: [0; 32],
            host_version: 1,
            analyses: vec![WAnalysis {
                id: "a".into(),
                decoder: "clock".into(),
                major: 1,
                output: 1,
                state: 1,
                inputs: vec![("clock".into(), WInput::Channel("c".into()))],
                settings: vec![("share".into(), WSetting::Decimal(2, 50))],
                summaries: vec![],
            }],
            frames: vec![WFrame {
                wire: 0,
                checkpoints: vec![WEntry {
                    consumed: 1,
                    observed: 1,
                    length: 1,
                }],
            }],
        };
        let read = read(&head).unwrap();
        assert_eq!(
            read.analyses[0].settings,
            [(
                "share".to_owned(),
                Setting::Decimal {
                    places: 2,
                    value: 50
                }
            )]
        );
    }

    /// `head` written, then read as a reader reads it.
    fn read(head: &WHead) -> Result<Head, RecordError> {
        head_from(&postcard::to_allocvec(head).unwrap())
    }

    fn item(w: WItem) -> Result<Item, RecordError> {
        let bytes = postcard::to_allocvec(&w).unwrap();
        read_item(from_bytes(&bytes, "an item")?, 0)
    }

    fn plain(value: WValue, start: i64) -> WItem {
        WItem {
            start,
            kind: 0,
            anchor: 0,
            disc: 0,
            parent: None,
            state: WState::Closed {
                end: 10,
                cause: None,
            },
            fields: vec![WField {
                field: 0,
                value,
                span: Some((2, 3)),
                driver: None,
            }],
            links: vec![],
        }
    }

    /// An item's value is held to its type's bounds, its ticks to their range, and its spans to
    /// where it reaches.
    #[test]
    fn an_items_values_ticks_and_spans_are_held_to_their_bounds() {
        let word = |bits, value| WValue::Word { bits, value };
        assert!(item(plain(word(8, 255), 0)).is_ok());
        assert!(item(plain(word(8, 256), 0)).is_err(), "past its bits");
        assert!(item(plain(word(0, 0), 0)).is_err(), "no bits");
        assert!(item(plain(word(64, u64::MAX), 0)).is_ok());
        let bits = |bits, bytes: &[u8]| WValue::Bits {
            bits,
            bytes: bytes.to_vec(),
        };
        assert!(item(plain(bits(12, &[0xFF, 0x0F]), 0)).is_ok());
        assert!(
            item(plain(bits(12, &[0xFF, 0x1F]), 0)).is_err(),
            "padding set"
        );
        assert!(item(plain(bits(12, &[0xFF]), 0)).is_err(), "bytes short");
        assert!(item(plain(WValue::Phase, TICK_LIMIT - 20)).is_ok());
        assert!(
            item(plain(WValue::Phase, TICK_LIMIT - 5)).is_err(),
            "its end past the range"
        );
        assert!(item(plain(WValue::Phase, -TICK_LIMIT)).is_ok());
        assert!(
            item(plain(WValue::Phase, -TICK_LIMIT - 1)).is_err(),
            "its start past the range"
        );
        let mut past = plain(WValue::Phase, 0);
        past.fields[0].span = Some((8, 3));
        assert!(item(past).is_err(), "a span past its end");
        let open = |span| {
            let mut w = plain(WValue::Phase, 0);
            w.state = WState::Open {
                latest: 10,
                elements: vec![],
            };
            w.fields[0].span = Some(span);
            w
        };
        assert!(item(open((2, 8))).is_ok());
        assert!(
            item(open((8, 3))).is_err(),
            "a span past an open item's latest"
        );
        let mut twice = plain(WValue::Phase, 0);
        twice.fields.push(WField {
            field: 0,
            value: WValue::Flag(true),
            span: None,
            driver: None,
        });
        assert!(item(twice).is_err(), "a field set twice");
    }
}
