//! The writer: a recording's items in, the file's bytes out, with no I/O of its own.
//!
//! A caller declares the recording, then hands in each channel's items in that channel's order,
//! in its source's ticks, and promises as it goes that every item before a tick is in. Each
//! channel's block closes at a promise once it reaches its size, or at `flush`, which a live
//! recorder calls on its own clock and which writes a known-through record. Frames are
//! compressed a slice at a time over the calls that follow, on the caller's thread, or on other
//! threads by option. The caller drains the bytes as they come: `output` and `consume`, or
//! `take_output`. `snapshot` gives a view in the same process what is held so far. `finish`
//! closes each channel's last block and writes each generator's last annotation part, the last
//! pages, the annotation bundle where it took any annotation, the footer and the trailer.

use std::collections::{BTreeMap, VecDeque};
use std::ops::Range;
use std::sync::{Arc, Mutex};

use crate::annotations::View;
use crate::codec::{get_uleb, put_uleb};
use crate::compress::{Holds, Making, SLICE, Slicer, Slot, compress};
use crate::decode::{
    check_declaration, inflate_limited, level_after, lost_after_end, lost_before_start,
};
use crate::hash::{self, ChannelHasher, ListHasher};
use crate::header::{
    AnalogCoding, BlockRow, ChannelHeader, ChannelKind, ContentId, Declaration, DeclaredChannel,
    DeclaredKind, DerivedHeader, Header, INLINE_LIST, JSON_SAFE, LEVEL_BIT, OverviewLevel,
    OverviewRow, Preamble,
};
use crate::index::{Due, Entry, Row, Table, TableIndex, TableWriter};
use crate::mapping::Mapping;
use crate::model::{Batch, Break, Gap, Grid, Sample};
use crate::overview::{self, Column, Ladder, Pair, Settled, Unpaired};
use crate::parts::{Part, PartRow, placed_span};
use crate::record::{
    self, BlockHead, Kind, MAX_BLOCK, MAX_DECLARATION, MAX_GENERATORS, MAX_PART,
    MAX_WAITING_GAP_COUNT, OverviewHead,
};
use crate::samples::{self, code_of};
use crate::snapshot::{
    Annotations, ChannelSnapshot, LevelSnapshot, ListSnapshot, OverviewSnapshot, Snapshot,
    Unwritten,
};

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum WriteError {
    #[error("{what} {value} does not fit the header, which holds integers below 2^53")]
    TooLarge { what: &'static str, value: u64 },
    #[error("the block size target must lie between 1 byte and 2 MiB, half the most a block holds")]
    BlockSize,
    #[error("the declaration: {0}")]
    Declaration(String),
    #[error("no channel {0}")]
    NoChannel(usize),
    #[error("{channel} is {kind}")]
    Kind { channel: String, kind: &'static str },
    #[error("{channel}: an item at tick {tick} comes before tick {previous}, which is already in")]
    Order {
        channel: String,
        tick: i64,
        previous: i64,
    },
    #[error(
        "{channel}: an item at axis tick {tick} comes before tick {promise}, before which every \
         item was promised in"
    )]
    BeforePromise {
        channel: String,
        tick: i64,
        promise: i64,
    },
    #[error("a promise or flush at tick {before} comes before the latest, at {last}")]
    Promise { before: i64, last: i64 },
    #[error("{channel}: an edge at tick {tick} lies inside the gap to {to}")]
    EdgeInGap { channel: String, tick: i64, to: i64 },
    #[error("{channel}: a gap from {from} to {to} is empty or runs backwards")]
    GapSpan { channel: String, from: i64, to: i64 },
    #[error(
        "{channel}: a gap from {from} does not lie past the channel's last edge or gap, {last}"
    )]
    GapOrder {
        channel: String,
        from: i64,
        last: i64,
    },
    #[error("{channel}: a gap from the channel's start needs an initial level of false")]
    GapFromStart { channel: String },
    #[error("{channel}: source tick {tick} lies outside 0 to 2^53")]
    SourceTick { channel: String, tick: i64 },
    #[error("{channel}: source tick {tick} maps outside the axis's 0 to 2^53")]
    AxisTick { channel: String, tick: i64 },
    #[error("{channel}: an item at source tick {tick} comes before the channel's start, {start}")]
    BeforeStart {
        channel: String,
        tick: i64,
        start: i64,
    },
    #[error(
        "{channel}: a gap ending at {to} comes after the block that holds it, which ended at {closed}"
    )]
    GapLate {
        channel: String,
        to: i64,
        closed: i64,
    },
    #[error(
        "{channel}: a run at tick {tick} starts before the channel's last sample, at {previous}"
    )]
    RunOrder {
        channel: String,
        tick: i64,
        previous: i64,
    },
    #[error(
        "{channel}: a run at tick {tick} states {lost} lost samples, but starts no later than \
         where the first of them would sit"
    )]
    LostRunStart {
        channel: String,
        tick: i64,
        lost: u64,
    },
    #[error(
        "{channel}: a run's phase of {phase} is not below the channel's grid, {d}, or the first \
         run's is not the declared one"
    )]
    RunPhase { channel: String, phase: u32, d: u64 },
    #[error("{channel}: a sample before the channel's first run")]
    NoRun { channel: String },
    #[error(
        "{channel}: the {lost} samples lost before the first run would start before source or \
         axis tick 0"
    )]
    LostBefore { channel: String, lost: u64 },
    #[error(
        "{channel}: the {lost} samples lost after the last would end past the length, or the \
         channel has no sample"
    )]
    LostAfter { channel: String, lost: u64 },
    #[error("channel {0} is not an analog channel, so it loses no samples after its last")]
    LostAfterChannel(usize),
    #[error("{channel}: sample {index}: {why}")]
    Sample {
        channel: String,
        index: u64,
        why: String,
    },
    #[error(transparent)]
    Derived(#[from] Unpaired),
    #[error("{channel}: sample {index}, {value}, is not exactly a code of {coding:?}")]
    Coding {
        channel: String,
        index: u64,
        value: f32,
        coding: AnalogCoding,
    },
    #[error("a flush at tick {before} comes before the latest promise or flush, at {last}")]
    Flush { before: i64, last: i64 },
    #[error(
        "{channel}: a flush at tick {before} comes before the end of the block its promise closed, \
         at {end}"
    )]
    FlushBehindBlock {
        channel: String,
        before: i64,
        end: i64,
    },
    #[error("a block of {0} items or bytes, more than its index word or length holds")]
    BlockTooLarge(usize),
    #[error(
        "{channel}: an item at axis tick {tick} would take its open block past 4 MiB, and the \
         block can't close before it: promise or flush past the items it holds"
    )]
    BlockFull { channel: String, tick: i64 },
    #[error(
        "{channel}: a sample would leave more than 4 MiB of its samples waiting for {partner}'s, \
         with which derived channel {derived} pairs it"
    )]
    OperandAhead {
        channel: String,
        partner: String,
        derived: String,
    },
    #[error(
        "{channel}: a gap would leave more than 4 MiB of gaps waiting for the blocks that hold \
         their ends: promise or flush past them"
    )]
    GapsWaiting { channel: String },
    #[error("the length {length} does not lie past every item and block in, the last at {last}")]
    Length { length: i64, last: i64 },
    #[error("{given} digital channel ends given, {expected} expected")]
    Ends { given: usize, expected: usize },
    #[error(
        "{channel}: its end, source tick {end}, lies outside its start to the length, {length}"
    )]
    End {
        channel: String,
        end: i64,
        length: i64,
    },
    #[error("{channel}: an edge at tick {tick} lies at or past the channel's end, {end}")]
    EdgePastEnd {
        channel: String,
        tick: i64,
        end: i64,
    },
    #[error("{channel}: the gap to {to} lies inside the recording but not before the end, {end}")]
    GapPastEnd { channel: String, to: i64, end: i64 },
    #[error(
        "{channel}: the end, source tick {end}, leaves out the gap from {from} to {to}, which is \
         already in the content id and the overview"
    )]
    EndLeavesOutGap {
        channel: String,
        from: i64,
        to: i64,
        end: i64,
    },
    #[error("source {index}'s extra already holds {key}")]
    Extra { index: usize, key: String },
    #[error("extra keys for {given} sources, but the recording has {sources}")]
    Extras { given: usize, sources: usize },
    /// A caller's annotation that would not resolve in a sidecar: which, and the rule it breaks.
    #[error("{0}")]
    Annotation(String),
    /// The annotation bundle the finish would write: none asked for where the writer took
    /// annotations, or files it can't split into parts.
    #[error("the annotation bundle: {0}")]
    Bundle(String),
    #[error(transparent)]
    FooterTooLarge(#[from] record::FooterTooLarge),
    #[error("the header would not read back: {0}")]
    Header(String),
    #[error("zstd: {0}")]
    Zstd(#[from] std::io::Error),
    /// A copied block refused (`Writer::copy_block`): why, as `Display` gives it.
    #[error("{channel}: a copied block {why}")]
    Copied { channel: String, why: String },
}

/// The overview blocks a ladder settles before the writer compresses what waits: a call that
/// settles a long span holds this many at a time.
const SETTLE_STEP: usize = 16;

/// The zstd level overview blocks are compressed at, whatever `WriteOptions::level`.
pub const OVERVIEW_BLOCK_LEVEL: i32 = 3;

/// The most a writer's block size target can be: half the most a block holds, so a block can
/// take the items that come before it can close (WRITER.md).
pub const MAX_TARGET: usize = MAX_BLOCK / 2;

pub use crate::record::MAX_WAITING_GAPS;

/// The most edges `Writer::edges` takes in one step: few enough that a step is short, and that a
/// block near its target has room for them all, at 10 bytes each.
const EDGES_AT_ONCE: usize = 1 << 14;

/// The most samples `Writer::samples` takes in one step.
const SAMPLES_AT_ONCE: usize = 1 << 12;

/// The edges that are worth another thread, to `Writer::edges_all` and to a cutter: waking one
/// takes some microseconds, as long as some thousands of edges do.
pub(crate) const EDGES_A_THREAD: usize = 1 << 14;

/// Which threads do a writer's work.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Threads {
    /// The caller's. It compresses a slice of 8 or 32 KiB of decoded bytes a call, so no call does
    /// much work however large a block is. `Writer::edges` compresses a slice for each edge.
    #[default]
    Caller,
    /// Rayon's too: they compress, channels in parallel, and help where a call has enough to fill
    /// or a cutter to cut. The bytes are those `Caller` gives. A call waits only when more frames
    /// are being compressed than twice the threads and two more.
    Pool,
}

impl Threads {
    /// Rayon's too, but in WASM, which has none.
    pub const fn usual() -> Self {
        if cfg!(target_family = "wasm") {
            Threads::Caller
        } else {
            Threads::Pool
        }
    }

    /// The most frames compressing on other threads at once.
    pub(crate) fn most_elsewhere(self) -> usize {
        match self {
            Threads::Pool => 2 * rayon::current_num_threads().max(1) + 2,
            Threads::Caller => 0,
        }
    }
}

#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct WriteOptions {
    /// The zstd level for blocks, annotation parts, strips and the annotation bundle.
    pub level: i32,
    /// The decoded size at which a channel's block closes, at its next promise: 1 byte to
    /// `MAX_TARGET`.
    pub block_bytes: usize,
    /// Each item promises its own axis tick: for a caller that hands items in axis order across
    /// the channels, as the encoder does.
    pub promise_with_items: bool,
    pub threads: Threads,
}

impl Default for WriteOptions {
    fn default() -> Self {
        Self {
            level: 19,
            block_bytes: 1 << 20,
            promise_with_items: false,
            threads: Threads::Caller,
        }
    }
}

impl WriteOptions {
    /// The zstd level for blocks, annotation parts, strips and the annotation bundle.
    #[must_use]
    pub fn with_level(mut self, level: i32) -> Self {
        self.level = level;
        self
    }

    /// The decoded size at which a channel's block closes: 1 byte to `MAX_TARGET`.
    #[must_use]
    pub fn with_block_bytes(mut self, block_bytes: usize) -> Self {
        self.block_bytes = block_bytes;
        self
    }

    /// Whether each item promises its own axis tick.
    #[must_use]
    pub fn with_promise_with_items(mut self, promise_with_items: bool) -> Self {
        self.promise_with_items = promise_with_items;
        self
    }

    /// Which threads do its work.
    #[must_use]
    pub fn with_threads(mut self, threads: Threads) -> Self {
        self.threads = threads;
        self
    }
}

fn uleb_len(v: u64) -> usize {
    (64 - v.leading_zeros() as usize).div_ceil(7).max(1)
}

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// A digital channel's edges in its open block, in its source's ticks, and the size its section
/// comes to (FORMAT.md, "Blocks"): `step`, the first edge, then each later interval over `step`.
#[derive(Clone, Debug, Default)]
struct EdgeRun {
    ticks: Vec<i64>,
    /// The greatest common divisor of the intervals that are not zero; 0 while there is none.
    step: u64,
    /// How many edges there were once the step was what it is: any more of them have it too.
    stepped: usize,
    /// The section's size.
    size: usize,
}

/// The inverse of `a`, odd, modulo 2^64: `a × it` is 1. Each step of Newton's method doubles the
/// bits it is right in, from the 3 that `a` itself is (an odd number is its own inverse modulo 8).
fn odd_inverse(a: u64) -> u64 {
    debug_assert!(a % 2 == 1, "{a} is even");
    let mut x = a;
    for _ in 0..5 {
        x = x.wrapping_mul(2u64.wrapping_sub(a.wrapping_mul(x)));
    }
    x
}

/// The bytes the intervals between `ticks`, none of them negative, take over `step`, a divisor of
/// each: one, and one more for each `step × 2^7j` an interval reaches. Counted in passes the
/// compiler vectorises.
fn interval_bytes(ticks: &[i64], step: u64) -> usize {
    const RUN: usize = 512;
    let mut bytes = ticks.len().saturating_sub(1);
    for from in (0..bytes).step_by(RUN) {
        let run = &ticks[from..ticks.len().min(from + RUN + 1)];
        let intervals = || run[1..].iter().zip(run).map(|(b, a)| (b - a) as u64);
        let any = intervals().fold(0, |any, i| any | i);
        for j in 1..10 {
            let Some(reach) = step.checked_mul(1 << (7 * j)).filter(|&r| r <= any) else {
                break;
            };
            // Both are below 2^63, so the difference's top bit says that the interval is less.
            let less: u64 = intervals().map(|i| i.wrapping_sub(reach) >> 63).sum();
            bytes += run.len() - 1 - less as usize;
        }
    }
    bytes
}

impl EdgeRun {
    fn of(ticks: &[i64]) -> Self {
        let mut run = Self::default();
        run.extend(ticks);
        run
    }

    /// The section's size for the edges before the one at `at`. Those that follow are counted off
    /// it, most often the fewer, where the step was set before them.
    fn size_to(&self, at: usize) -> usize {
        if at < self.stepped.max(1) {
            return Self::of(&self.ticks[..at]).size;
        }
        self.size - interval_bytes(&self.ticks[at - 1..], self.step())
    }

    /// Keeps the edges before the one at `at`, and returns the others.
    fn split_off(&mut self, at: usize) -> Self {
        let rest = Self::of(&self.ticks[at..]);
        if at < self.stepped.max(1) {
            *self = Self::of(&self.ticks[..at]);
        } else {
            self.size = self.size_to(at);
            self.ticks.truncate(at);
        }
        rest
    }

    /// Becomes `next`. An empty one fills the list there is, which took as long to grow as to fill.
    fn go_on_as(&mut self, next: Self) {
        let mut ticks = std::mem::replace(self, next).ticks;
        if self.ticks.is_empty() {
            ticks.clear();
            self.ticks = ticks;
        }
    }

    fn step(&self) -> u64 {
        self.step.max(1)
    }

    /// The size of a section of `ticks`, one at least, over `step`.
    fn size_over(ticks: &[i64], step: u64) -> usize {
        uleb_len(step) + uleb_len(ticks[0] as u64) + interval_bytes(ticks, step)
    }

    /// Whether `more` edges taken in could make the section larger than `limit`: each number it
    /// codes takes at most 10 bytes, and a smaller step adds at most the step's own to each
    /// interval's.
    fn may_pass(&self, more: usize, limit: usize) -> bool {
        let numbers = more.saturating_add(2).saturating_mul(10);
        let longer = self.ticks.len() * uleb_len(self.step());
        self.size.saturating_add(longer).saturating_add(numbers) > limit
    }

    /// The step once an interval of `interval` is in.
    fn step_with(&self, interval: u64) -> u64 {
        if self.step == 1 || self.step > 0 && interval.is_multiple_of(self.step) {
            self.step
        } else {
            gcd(self.step, interval)
        }
    }

    /// The section's size with an edge at `tick`, no earlier than the last, taken in.
    fn size_with(&self, tick: i64) -> usize {
        let Some(&last) = self.ticks.last() else {
            return uleb_len(1) + uleb_len(tick as u64);
        };
        let interval = (tick - last) as u64;
        let step = self.step_with(interval);
        if step == self.step {
            self.size + uleb_len(interval / self.step())
        } else {
            Self::size_over(&self.ticks, step) + uleb_len(interval / step)
        }
    }

    /// Takes an edge at `tick`, no earlier than the last, and returns the section's new size.
    fn push(&mut self, tick: i64) -> usize {
        if let Some(&last) = self.ticks.last() {
            let interval = (tick - last) as u64;
            let step = self.step_with(interval);
            self.ticks.push(tick);
            if step != self.step {
                // A smaller step codes every interval again, at most 64 times a block: the step
                // only shrinks, by a factor of 2 at least each time.
                self.step = step;
                self.stepped = self.ticks.len();
                self.size = Self::size_over(&self.ticks, step);
            } else {
                self.size += uleb_len(interval / self.step());
            }
        } else {
            self.ticks.push(tick);
            self.size = Self::size_over(&self.ticks, 1);
        }
        self.size
    }

    /// `push` for each of `ticks`, in order.
    fn extend(&mut self, ticks: &[i64]) {
        let mut rest = ticks;
        while let Some(&next) = rest.first() {
            let n = self.on_step(rest);
            if n == 0 {
                // It sets the step, or makes it smaller: at most 64 times a block.
                self.push(next);
                rest = &rest[1..];
                continue;
            }
            let last = self.ticks.len() - 1;
            self.ticks.extend_from_slice(&rest[..n]);
            self.size += interval_bytes(&self.ticks[last..], self.step);
            rest = &rest[n..];
        }
    }

    /// How many of `ticks`, from the first on, leave the step as it is.
    fn on_step(&self, ticks: &[i64]) -> usize {
        let mut before = match self.ticks.last() {
            Some(&last) if self.step > 0 => last,
            _ => return 0,
        };
        if self.step == 1 {
            return ticks.len();
        }
        // The interval times the inverse of the step's odd part, turned right by its factors of 2,
        // is the quotient where the step divides it, and past every quotient where it doesn't.
        let shift = self.step.trailing_zeros();
        let inverse = odd_inverse(self.step >> shift);
        let most = u64::MAX / self.step;
        let off = |&tick: &i64| {
            let interval = (tick - std::mem::replace(&mut before, tick)) as u64;
            interval.wrapping_mul(inverse).rotate_right(shift) > most
        };
        ticks.iter().position(off).unwrap_or(ticks.len())
    }

    fn section(&self) -> Vec<u8> {
        let mut raw = Vec::with_capacity(self.size);
        self.encode(&mut raw);
        raw
    }

    fn encode(&self, out: &mut Vec<u8>) {
        let Some(&first) = self.ticks.first() else {
            return;
        };
        let step = self.step();
        put_uleb(out, step);
        put_uleb(out, first as u64);
        // Every interval is a multiple of the step, so it divides exactly as a shift by the step's
        // factors of 2 and a product with the inverse of its odd part, modulo 2^64.
        let shift = step.trailing_zeros();
        let inverse = odd_inverse(step >> shift);
        let over = |a: i64, b: i64| (((b - a) as u64) >> shift).wrapping_mul(inverse);
        const RUN: usize = 64;
        for from in (0..self.ticks.len() - 1).step_by(RUN) {
            let run = &self.ticks[from..self.ticks.len().min(from + RUN + 1)];
            let intervals = || run.iter().zip(&run[1..]).map(|(&a, &b)| over(a, b));
            // A fast wire's intervals take a byte each, whole runs of them written at once.
            if intervals().fold(0, |any, i| any | i) < 0x80 {
                out.extend(intervals().map(|i| i as u8));
            } else {
                intervals().for_each(|i| put_uleb(out, i));
            }
        }
    }
}

/// The list a channel fills next, once the thread that codes its last block gives it back.
#[derive(Clone)]
struct Spare(Arc<Mutex<Option<Vec<i64>>>>);

impl Spare {
    fn put(&self, list: Option<Vec<i64>>) -> Option<Vec<i64>> {
        let mut held = self.0.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::replace(&mut *held, list)
    }
}

/// What a closed block's frame decodes to.
enum Section {
    Coded(Arc<Vec<u8>>),
    /// Edges still to code, for whichever thread compresses them, their list then the channel's.
    Edges(EdgeRun, Spare),
}

impl Section {
    fn len(&self) -> usize {
        match self {
            Section::Coded(raw) => raw.len(),
            Section::Edges(run, _) => run.size,
        }
    }

    fn code(self) -> Arc<Vec<u8>> {
        match self {
            Section::Coded(raw) => raw,
            Section::Edges(run, spare) => {
                let raw = run.section();
                let mut list = run.ticks;
                list.clear();
                spare.put(Some(list));
                Arc::new(raw)
            }
        }
    }
}

/// A block's decoded payload from an analog channel's samples as the writer holds them, each
/// sample's bytes together: codes split into byte planes.
pub(crate) fn analog_raw(section: &[u8], coding: AnalogCoding) -> Vec<u8> {
    if coding.planes() {
        let mut out = Vec::with_capacity(section.len());
        samples::to_planes(section, coding.sample_len(), &mut out);
        out
    } else {
        section.to_vec()
    }
}

struct DigitalState {
    initial: bool,
    /// The level at the open block's start.
    level: bool,
    /// The channel's start, in its source's ticks.
    start: i64,
    /// The last edge's source tick, or the channel's start before the first.
    last_edge: i64,
    edges: u64,
    open: EdgeRun,
    spare: Spare,
    /// The last gap taken, and how many.
    last_gap: Option<Gap>,
    gap_count: u64,
    /// Gaps whose `to` no closed block has passed, each with its `to` on the axis. They are
    /// hashed and listed once one has.
    pending: VecDeque<(Gap, i64)>,
    /// The gaps hashed, in the header's order, and the last one's `to`.
    listed: ListHasher,
    last_listed: Option<Gap>,
    list: TableWriter<Gap>,
}

impl DigitalState {
    fn new(c: usize, initial: bool, start: i64) -> Self {
        Self {
            initial,
            level: initial,
            start,
            last_edge: start,
            edges: 0,
            open: EdgeRun::default(),
            spare: Spare(Arc::new(Mutex::new(Some(Vec::new())))),
            last_gap: None,
            gap_count: 0,
            pending: VecDeque::new(),
            listed: ListHasher::new(),
            last_listed: None,
            list: TableWriter::new(c as u32, Table::Gaps, true),
        }
    }

    /// The open block's section, the channel going on with `next`. `elsewhere` leaves its coding
    /// to the thread that compresses it, except while that thread still has the channel's last:
    /// then there is no list to go on with, and it is coded here.
    fn close(&mut self, next: EdgeRun, elsewhere: bool) -> Section {
        match elsewhere.then(|| self.spare.put(None)).flatten() {
            Some(list) => {
                let closing = std::mem::replace(&mut self.open, next);
                if self.open.ticks.is_empty() {
                    self.open.ticks = list;
                }
                Section::Edges(closing, self.spare.clone())
            }
            None => {
                let raw = self.open.section();
                self.open.go_on_as(next);
                Section::Coded(Arc::new(raw))
            }
        }
    }
}

struct AnalogState {
    grid: Grid,
    coding: AnalogCoding,
    /// The runs a sample still needs: from the run holding the open block's first sample, or a
    /// lagging partner's next sample, on.
    runs: VecDeque<Break>,
    /// The first run, and how many runs there are.
    first_run: Option<Break>,
    run_count: u64,
    /// A run the next sample starts, its `index` the sample's.
    next_run: Option<Break>,
    count: u64,
    /// The breaks hashed, in order: each with its first sample's block.
    listed: ListHasher,
    /// The open block's samples, each one's bytes together.
    open: Vec<u8>,
    list: TableWriter<Break>,
}

enum Data {
    Digital(DigitalState),
    Analog(AnalogState),
}

struct Chan {
    map: Mapping,
    /// Every item before this axis tick is in: the channel's own promise, or a later global one.
    promise: i64,
    /// The open block's start, where the last closed block ended.
    start: i64,
    /// The open block's items, its decoded size, and its first and last item's axis ticks.
    items: u32,
    size: usize,
    first_tick: i64,
    last_tick: i64,
    /// The items in the blocks closed.
    closed_items: u64,
    blocks_closed: u64,
    blocks: TableWriter<BlockRow>,
    hasher: ChannelHasher,
    data: Data,
    full: bool,
}

/// An overview channel's ladder and the tables of its levels in overview blocks.
struct OChan {
    ladder: Option<Ladder>,
    column: Column,
    levels: Vec<Option<TableWriter<OverviewRow>>>,
}

/// What a record's place in the file settles besides its bytes: the gaps and breaks a closed
/// block lists, whose list pages come after it.
enum Placed {
    Nothing,
    Gaps(usize, Vec<Gap>),
    Breaks(usize, Vec<Break>),
}

enum State {
    /// Compressed here, a slice a call, from the first on `making`.
    Here {
        raw: Arc<Vec<u8>>,
        level: i32,
        holds: Holds,
        making: Option<Making>,
    },
    Done {
        raw: Arc<Vec<u8>>,
        frame: Vec<u8>,
    },
    Off(Arc<Slot>),
}

impl State {
    /// What the frame decodes to, once another thread has made it.
    fn raw(&self) -> &Arc<Vec<u8>> {
        match self {
            State::Here { raw, .. } | State::Done { raw, .. } => raw,
            State::Off(slot) => slot.raw(),
        }
    }
}

enum FrameOf {
    Block {
        head: BlockHead,
        first_index: u64,
    },
    Overview {
        o: usize,
        li: usize,
        head: OverviewHead,
    },
    /// An annotation part, its frame decoding to `raw`, its annotations covering `span`.
    Part {
        span: (i64, i64),
    },
}

enum Item {
    Record(Vec<u8>, Placed),
    Frame(FrameOf, State),
}

impl Item {
    fn pending(&self) -> bool {
        matches!(self, Item::Frame(_, State::Here { .. }))
    }

    /// The frame another thread makes, where this is one.
    fn slot(&self) -> Option<&Slot> {
        match self {
            Item::Frame(_, State::Off(slot)) => Some(slot),
            _ => None,
        }
    }

    fn is_ready(&self) -> bool {
        !self.pending() && self.slot().is_none_or(Slot::is_done)
    }
}

/// What a finished recording comes to.
#[derive(Debug)]
pub struct Finished {
    pub header: Header,
    /// The bytes not yet taken: the end of the file.
    pub tail: Vec<u8>,
}

impl Finished {
    pub fn content_id(&self) -> ContentId {
        self.header.content_id
    }
}

/// What a writer's `finish` is told besides the length and the digital channels' ends.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct Finish {
    /// What each source states only at its end, such as a probe's totals, added to its `extra`,
    /// by source index. It may list fewer sources than the recording has.
    pub extra: Vec<BTreeMap<String, String>>,
    /// How to bundle the annotations the writer took, so the recording is one file. A writer
    /// that took any, or is given a `view`, bundles them whatever this says, its files named
    /// after `DEFAULT_STEM` where it is None.
    pub bundle: Option<Bundle>,
    /// Samples the instrument lost after an analog channel's last, by channel index.
    pub lost_after: BTreeMap<usize, u64>,
    /// The stored view (ANNOTATIONS.md, "The stored view"): the `[view]` table of the hand-written
    /// file in a generated bundle, which the writer then writes even with no annotation. A view
    /// `annotations check` would refuse is refused with the problems it names, and so is any
    /// view with `Bundle::Files`, whose hand-written file holds its own.
    pub view: Option<View>,
}

/// What a finished file bundles in its annotation bundle record.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Bundle {
    /// The writer's own annotations: each source's generator file `<stem>.<source>.jsonl`, its
    /// first line alone, the rest in its parts, and a hand-written `<stem>.annotations.toml` that
    /// holds no annotation and includes them in the order of their first annotations, where
    /// `<stem>` names the recording `<stem>.tickwave`.
    #[non_exhaustive]
    Generated { stem: String },
    /// These files, for a writer that took no annotation of its own: each generator file the
    /// hand-written file includes goes in parts that stand alone, in its order, its first line in
    /// the bundle, and every other file in the bundle whole. A generator file it doesn't include
    /// is refused.
    Files(BTreeMap<String, String>),
}

impl Finish {
    /// What each source states only at its end, by source index.
    #[must_use]
    pub fn with_extra(mut self, extra: Vec<BTreeMap<String, String>>) -> Self {
        self.extra = extra;
        self
    }

    /// How to bundle the annotations the writer took.
    #[must_use]
    pub fn with_bundle(mut self, bundle: Option<Bundle>) -> Self {
        self.bundle = bundle;
        self
    }

    /// Samples the instrument lost after an analog channel's last, by channel index.
    #[must_use]
    pub fn with_lost_after(mut self, lost_after: BTreeMap<usize, u64>) -> Self {
        self.lost_after = lost_after;
        self
    }

    /// The stored view.
    #[must_use]
    pub fn with_view(mut self, view: Option<View>) -> Self {
        self.view = view;
        self
    }
}

impl Bundle {
    /// The writer's own annotations, its files named after `stem` (`Bundle::Generated`).
    pub fn generated(stem: String) -> Self {
        Self::Generated { stem }
    }
}

/// The decoded size past which a writer writes a generator's lines as a part (FORMAT.md,
/// "tickwave's writer").
pub const PART_TARGET: usize = 64 << 10;

/// A part as a writer holds it before compressing it: what its frame decodes to, and the span
/// its annotations cover.
pub(crate) type RawPart = (Vec<u8>, (i64, i64));

/// One generator's lines since its last part, and the span they cover.
#[derive(Clone, Debug)]
pub(crate) struct Pending {
    pub source: String,
    /// Each line with its newline.
    pub lines: String,
    pub span: Option<(i64, i64)>,
}

impl Pending {
    pub fn new(source: &str) -> Self {
        Self {
            source: source.to_owned(),
            lines: String::new(),
            span: None,
        }
    }

    /// What a part of its lines and `more` bytes of lines more decodes to.
    pub fn part_len(&self, more: usize) -> usize {
        2 + self.source.len() + self.lines.len() + more
    }

    /// `line`, without its newline, covering `span`.
    pub fn push(&mut self, line: &str, span: (i64, i64)) {
        self.lines.push_str(line);
        self.lines.push('\n');
        self.span = Some(
            self.span
                .map_or(span, |(s, e)| (s.min(span.0), e.max(span.1))),
        );
    }

    /// Its lines as a part's decoded bytes, and their span; None while it holds none.
    pub fn take(&mut self) -> Option<RawPart> {
        let span = self.span.take()?;
        let part = Part {
            source: self.source.clone(),
            lines: std::mem::take(&mut self.lines),
        };
        Some((part.to_raw(), span))
    }
}

/// The lines of generator `source`, without their newlines, as parts that stand alone: each
/// part's decoded bytes and span, about `PART_TARGET` bytes each and none past 4 MiB. Blank
/// lines are skipped. Err where a line's times don't read or a line alone passes 4 MiB.
pub(crate) fn split_into_parts<'a>(
    source: &str,
    lines: impl IntoIterator<Item = &'a str>,
    timebase: crate::model::Ratio,
) -> Result<Vec<RawPart>, String> {
    let mut parts = Vec::new();
    let mut pending = Pending::new(source);
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        let span = placed_span(line, timebase).map_err(|e| format!("generator {source:?}: {e}"))?;
        if Pending::new(source).part_len(line.len() + 1) > MAX_PART {
            return Err(format!(
                "generator {source:?}: a line of {} bytes, past what a part holds, 4 MiB",
                line.len()
            ));
        }
        if pending.part_len(line.len() + 1) > MAX_PART {
            parts.extend(pending.take());
        }
        pending.push(line, span);
        if pending.lines.len() >= PART_TARGET {
            parts.extend(pending.take());
        }
    }
    parts.extend(pending.take());
    Ok(parts)
}

/// A part record for `raw`, which covers `span`, compressed at `level`, appended to `out`, whose
/// first byte is at `at` in the file; its row.
pub(crate) fn write_part_record(
    out: &mut Vec<u8>,
    at: u64,
    raw: &[u8],
    span: (i64, i64),
    level: i32,
) -> Result<PartRow, WriteError> {
    Ok(write_part_frame(
        out,
        at,
        raw.len() as u32,
        span,
        &compress(raw, level)?,
    ))
}

/// A part record of `frame`, which holds `decoded_length` bytes that cover `span`, appended to `out`
/// as `write_part_record` does.
pub(crate) fn write_part_frame(
    out: &mut Vec<u8>,
    at: u64,
    decoded_length: u32,
    span: (i64, i64),
    frame: &[u8],
) -> PartRow {
    let row = PartRow {
        offset: at + out.len() as u64 + (record::PAYLOAD_AT + 4) as u64,
        length: frame.len() as u32,
        decoded_length,
        start: span.0,
        end: span.1,
    };
    record::write(out, Kind::Part, &[&decoded_length.to_le_bytes(), frame]);
    row
}

/// The name a bundle gives its files where a writer that took annotations is asked for none:
/// `recording.annotations.toml` and `recording.<source>.jsonl`.
pub const DEFAULT_STEM: &str = "recording";

/// What a finish bundles given `bundle`: the bundle's files but the parts' lines, and the
/// generator files' other lines as parts that stand alone, in the order the hand-written file
/// includes them. `generators` are the writer's own, in the order of their first annotations,
/// which a bundle of given files can't hold too.
pub(crate) enum Bundling {
    None,
    Generated {
        stem: String,
    },
    Files {
        files: BTreeMap<String, String>,
        parts: Vec<RawPart>,
    },
}

impl Bundling {
    /// `generators` are the writer's, `records` whether it wrote annotation records. A writer's
    /// parts that stand alone may go with given files, a re-cutter's carrying its input's bundle,
    /// where each generator has a file among them.
    pub fn of(
        bundle: Option<Bundle>,
        generators: &[Pending],
        records: bool,
        timebase: crate::model::Ratio,
    ) -> Result<Self, WriteError> {
        match bundle {
            None if generators.is_empty() => Ok(Self::None),
            // A recording that holds annotations ends with them bundled, whatever the caller
            // asked: under names of its own where it named none.
            None => Ok(Self::Generated {
                stem: DEFAULT_STEM.into(),
            }),
            Some(Bundle::Generated { stem }) => Ok(Self::Generated { stem }),
            Some(Bundle::Files(_)) if records => Err(WriteError::Bundle(
                "files given to bundle, and the writer took annotations of its own".into(),
            )),
            Some(Bundle::Files(files))
                if generators.iter().any(|g| {
                    !files.values().any(|t| {
                        crate::annotations::generator_source(t).as_deref() == Some(&g.source)
                    })
                }) =>
            {
                Err(WriteError::Bundle(
                    "files given to bundle, and a generator of the writer's parts has none".into(),
                ))
            }
            Some(Bundle::Files(mut files)) => {
                for (name, text) in &files {
                    let first = text.lines().next().unwrap_or_default();
                    if crate::json::head_source(text).is_some()
                        && let Ok(Some(key)) = crate::json::line_object(first)
                    {
                        return Err(WriteError::Bundle(format!(
                            "{name:?}: its first line names key {key:?} twice"
                        )));
                    }
                }
                // ANNOTATIONS.md, "Checks": every provided file is included.
                let included = included_generators(&files);
                if included.len() > MAX_GENERATORS {
                    return Err(WriteError::Bundle(format!(
                        "{} generators' files, more than the {MAX_GENERATORS} a recording has",
                        included.len()
                    )));
                }
                if let Some(name) = files.iter().find_map(|(name, text)| {
                    (crate::annotations::generator_source(text).is_some()
                        && !included.contains(name))
                    .then_some(name)
                }) {
                    return Err(WriteError::Bundle(format!(
                        "{name}: provided but not included"
                    )));
                }
                let mut parts = Vec::new();
                let mut sources: BTreeMap<String, String> = BTreeMap::new();
                for name in included {
                    let text = files.get_mut(&name).expect("an included file");
                    let source = crate::annotations::generator_source(text)
                        .expect("an included generator file");
                    // A re-cut carries its input's bundle as it was.
                    if let Some(first) = sources.insert(source.clone(), name.clone())
                        && generators.is_empty()
                    {
                        let why = crate::annotations::two_files(&source, &first);
                        return Err(WriteError::Bundle(format!("{name}: {why}")));
                    }
                    let mut lines = text.lines();
                    let first = lines.next().unwrap_or_default().to_owned();
                    parts.extend(
                        split_into_parts(&source, lines, timebase).map_err(WriteError::Bundle)?,
                    );
                    *text = format!("{first}\n");
                }
                Ok(Self::Files { files, parts })
            }
        }
    }
}

/// The generator files among `files` that its hand-written file, its one TOML file, includes, in
/// its order. None where they hold no TOML file or more than one, or its TOML doesn't read.
fn included_generators(files: &BTreeMap<String, String>) -> Vec<String> {
    let Ok(hand) = crate::annotations::hand_written(files.keys().map(String::as_str)) else {
        return Vec::new();
    };
    let hand = &files[hand];
    let mut seen = std::collections::BTreeSet::new();
    crate::annotations::include_order(hand)
        .unwrap_or_default()
        .into_iter()
        .filter(|name| {
            files
                .get(name)
                .is_some_and(|t| crate::annotations::generator_source(t).is_some())
                && seen.insert(name.clone())
        })
        .collect()
}

/// `view` as the `[view]` table `bundled_files` writes reads: its fields as JSON, as a hand-written
/// file's TOML gives them to the checks.
fn view_table(v: &View) -> serde_json::Value {
    let mut table = serde_json::Map::new();
    if let Some(channels) = &v.channels {
        table.insert("channels".into(), channels.clone().into());
    }
    if let Some(start) = v.start {
        table.insert("start".into(), start.into());
    }
    if let Some(end) = v.end {
        table.insert("end".into(), end.into());
    }
    if let Some(c) = &v.colour {
        table.insert("colour".into(), vec![c.day.clone(), c.night.clone()].into());
    }
    if !v.expected.is_empty() {
        table.insert("expected".into(), v.expected.clone().into());
    }
    if !v.expected_kinds.is_empty() {
        table.insert("expected_kinds".into(), kinds_expected(v).into());
    }
    if !v.hidden_decoders.is_empty() {
        table.insert("hidden_decoders".into(), v.hidden_decoders.clone().into());
    }
    table.into()
}

/// The kinds of which `v` expects every error, as `[view]` writes them.
fn kinds_expected(v: &View) -> Vec<String> {
    (v.expected_kinds.iter().map(|(a, k)| format!("{a}/{k}"))).collect()
}

/// The format of the hand-written file that holds `view`: the first version that has all of it.
fn format_for(view: Option<&View>) -> String {
    let later = view.is_some_and(|v| {
        !(v.expected.is_empty() && v.expected_kinds.is_empty() && v.hidden_decoders.is_empty())
    });
    let minor = if later { ".4" } else { "" };
    format!("{}{minor}", crate::annotations::FORMAT)
}

/// The files a bundle holds for a recording `<stem>.tickwave` with `id` whose generators are
/// `sources`, each with its file's first line, in the order of their first annotations: each
/// one's file, its first line alone, and a hand-written file that includes them in that order,
/// holds `view` as its `[view]` where there is one, and holds no annotation of its own.
pub(crate) fn bundled_files<'a>(
    stem: &str,
    id: ContentId,
    sources: impl IntoIterator<Item = (&'a str, String)>,
    view: Option<&View>,
) -> BTreeMap<String, String> {
    // A JSON string is a TOML basic string: serde_json escapes nothing TOML lacks.
    let quoted = |s: &str| serde_json::to_string(s).expect("a string serialises");
    let mut files = BTreeMap::new();
    let mut include = Vec::new();
    for (source, head) in sources {
        let name = generator_file_name(stem, source);
        files.insert(name.clone(), head + "\n");
        include.push(quoted(&name));
    }
    let mut hand = format!(
        "format = {}\nrecording_id = {}\ninclude = [{}]\n",
        quoted(&format_for(view)),
        quoted(&id.to_string()),
        include.join(", ")
    );
    if let Some(v) = view {
        hand.push_str("\n[view]\n");
        if let Some(channels) = &v.channels {
            let names: Vec<String> = channels.iter().map(|c| quoted(c)).collect();
            hand.push_str(&format!("channels = [{}]\n", names.join(", ")));
        }
        // Ticks, which a time in the table may be.
        if let Some(start) = v.start {
            hand.push_str(&format!("start = {start}\n"));
        }
        if let Some(end) = v.end {
            hand.push_str(&format!("end = {end}\n"));
        }
        if let Some(c) = &v.colour {
            hand.push_str(&format!(
                "colour = [{}, {}]\n",
                quoted(&c.day),
                quoted(&c.night)
            ));
        }
        let kinds = kinds_expected(v);
        for (key, list) in [
            ("expected", &v.expected),
            ("expected_kinds", &kinds),
            ("hidden_decoders", &v.hidden_decoders),
        ] {
            if !list.is_empty() {
                let list: Vec<String> = list.iter().map(|t| quoted(t)).collect();
                hand.push_str(&format!("{key} = [{}]\n", list.join(", ")));
            }
        }
    }
    files.insert(format!("{stem}.annotations.toml"), hand);
    files
}

/// The name a bundle gives generator `source`'s file for the recording `<stem>.tickwave`.
pub fn generator_file_name(stem: &str, source: &str) -> String {
    format!("{stem}.{source}.jsonl")
}

/// Generator `source`'s first line, without its newline, in a bundle the writer makes of its own
/// annotations: the head `carried` from another recording's bundle where there is one, else its
/// own with `roles`.
pub fn bundled_head(
    source: &str,
    recording_id: ContentId,
    carried: Option<&serde_json::Map<String, serde_json::Value>>,
    roles: &[serde_json::Value],
) -> String {
    match carried {
        Some(keys) => carried_head(source, recording_id, keys),
        None => generator_head(source, None, recording_id, roles),
    }
}

/// A generator file's first line, `roles` its role tables, without its newline (ANNOTATIONS.md).
pub fn generator_head(
    source: &str,
    version: Option<&str>,
    recording_id: ContentId,
    roles: &[serde_json::Value],
) -> String {
    // In the order ANNOTATIONS.md shows it.
    let json = |s: &str| serde_json::to_string(s).expect("a string serialises");
    let version = version.map_or(String::new(), |v| format!(r#","version":{}"#, json(v)));
    let roles = if roles.is_empty() {
        String::new()
    } else {
        format!(
            r#","role":{}"#,
            serde_json::to_string(roles).expect("roles serialise")
        )
    };
    format!(
        r#"{{"format":"tickwave-annotations/1","source":{}{version},"recording_id":{}{roles}}}"#,
        json(source),
        json(&recording_id.to_string())
    )
}

/// A carried generator file's first line (`Writer::head`), without its newline: `keys` as they
/// stand, with `source` and `recording_id` given, in the order ANNOTATIONS.md shows a first line's
/// keys, the others after.
pub fn carried_head(
    source: &str,
    recording_id: ContentId,
    keys: &serde_json::Map<String, serde_json::Value>,
) -> String {
    let given = [
        ("source", serde_json::Value::from(source)),
        ("recording_id", recording_id.to_string().into()),
    ];
    let value = |k: &str| {
        given
            .iter()
            .find(|(g, _)| *g == k)
            .map(|(_, v)| v)
            .or_else(|| keys.get(k))
    };
    let shown = ["format", "source", "version", "recording_id", "role"];
    let rest = keys
        .keys()
        .map(String::as_str)
        .filter(|k| !shown.contains(k));
    let fields: Vec<String> = shown
        .into_iter()
        .chain(rest)
        .filter_map(|k| {
            let key = serde_json::to_string(k).expect("a string serialises");
            Some(format!("{key}:{}", value(k)?))
        })
        .collect();
    format!("{{{}}}", fields.join(","))
}

/// The annotation bundle record's payload for `files`, compressed at `level`.
pub(crate) fn bundle_payload(
    files: &BTreeMap<String, String>,
    level: i32,
) -> Result<Vec<u8>, WriteError> {
    crate::compress::bundle_payload(files, level).map_err(|e| match e {
        crate::error::DecodeError::Corrupt(why) => WriteError::Bundle(why),
        e => WriteError::Zstd(std::io::Error::other(e.to_string())),
    })
}

/// A generator file: its first line, then `lines` (ANNOTATIONS.md).
pub fn generator_file(
    source: &str,
    version: Option<&str>,
    recording_id: ContentId,
    lines: &[String],
) -> String {
    let mut out = generator_head(source, version, recording_id, &[]);
    out.push('\n');
    for line in lines {
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// A copied block's items, once its checks have let them in.
enum Taken {
    /// With the first and last one's axis ticks, where there are any.
    Edges(Vec<i64>, Option<(i64, i64)>),
    /// With their run, and whether they start it.
    Samples(samples::Values, Break, bool),
}

/// The edges a digital block's section holds, in its source's ticks (FORMAT.md, "Blocks"): its
/// step, its first edge, then each later interval over the step. None for an empty section.
fn section_edges(section: &[u8]) -> Result<Vec<i64>, &'static str> {
    const PAST: &str = "an edge lies past source tick 2^53";
    // Each number ends in its one byte below 128.
    let mut edges = Vec::with_capacity(section.iter().filter(|&&b| b < 0x80).count());
    if section.is_empty() {
        return Ok(edges);
    }
    let mut at = 0;
    let step = get_uleb(section, &mut at).ok_or("its step is cut short")?;
    if step == 0 {
        return Err("its step is 0");
    }
    let mut k = get_uleb(section, &mut at).ok_or("its first edge is cut short")?;
    loop {
        if k >= JSON_SAFE {
            return Err(PAST);
        }
        edges.push(k as i64);
        if at == section.len() {
            return Ok(edges);
        }
        let interval = get_uleb(section, &mut at).ok_or("an interval is cut short")?;
        k = (interval.checked_mul(step))
            .and_then(|d| k.checked_add(d))
            .ok_or(PAST)?;
    }
}

fn check_safe(what: &'static str, value: u64) -> Result<(), WriteError> {
    if value < JSON_SAFE {
        Ok(())
    } else {
        Err(WriteError::TooLarge { what, value })
    }
}

/// The run that holds sample `index` of a channel whose runs from one at or before `index` on
/// are `runs`.
#[inline(always)]
fn run_of(runs: &VecDeque<Break>, index: u64) -> Option<Break> {
    let after = runs.partition_point(|r| r.index <= index);
    runs.get(after.checked_sub(1)?).copied()
}

/// Sample `index`'s axis tick on the run `run` starts, saturating at the ends of i64.
#[inline]
fn axis_in(map: &Mapping, grid: Grid, run: Break, index: u64) -> i64 {
    map.axis_place(grid.place(run, index), grid.d())
        .unwrap_or(i64::MAX)
}

/// Writes `due`, and any directory pages it fills, to `out`, whose first byte is at `taken`.
pub(crate) fn place_dues<R: Row>(
    table: &mut TableWriter<R>,
    mut due: Option<Due>,
    out: &mut Vec<u8>,
    taken: u64,
) {
    while let Some(d) = due {
        let at = taken + out.len() as u64;
        out.extend_from_slice(&d.record);
        due = table.placed(&d, at);
    }
}

/// Which channels close their blocks together: each derived channel's operands, and theirs in
/// turn. Each channel's partners.
pub(crate) fn groups(
    channels: usize,
    products: &[(usize, usize, samples::Product)],
) -> Vec<Vec<usize>> {
    let mut group: Vec<usize> = (0..channels).collect();
    fn root(g: &[usize], mut c: usize) -> usize {
        while g[c] != c {
            c = g[c];
        }
        c
    }
    for &(a, b, _) in products {
        let (ra, rb) = (root(&group, a), root(&group, b));
        if ra != rb {
            group[ra] = rb;
        }
    }
    let roots: Vec<usize> = (0..channels).map(|c| root(&group, c)).collect();
    (0..channels)
        .map(|c| {
            (0..channels)
                .filter(|&p| p != c && roots[p] == roots[c])
                .collect()
        })
        .collect()
}

/// Where source tick `k` of the channel `name` names, whose mapping is `map`, lies on the axis,
/// refusing either tick outside `0..2^53` (FORMAT.md, "Times"), as a reader would.
#[inline]
fn place(map: &Mapping, name: impl Fn() -> String, k: i64) -> Result<i64, WriteError> {
    let safe = 0..JSON_SAFE as i64;
    if !safe.contains(&k) {
        return Err(WriteError::SourceTick {
            channel: name(),
            tick: k,
        });
    }
    match map.axis(k) {
        Some(t) if safe.contains(&t) => Ok(t),
        _ => Err(WriteError::AxisTick {
            channel: name(),
            tick: k,
        }),
    }
}

impl Chan {
    /// Where an edge at source tick `tick` of the channel `name` lies on the axis, refusing one
    /// out of the channel's order, and any on an analog channel.
    #[inline]
    fn place_edge(&self, tick: i64, name: impl Fn() -> String) -> Result<i64, WriteError> {
        let Data::Digital(d) = &self.data else {
            return Err(WriteError::Kind {
                channel: name(),
                kind: "analog",
            });
        };
        let t = place(&self.map, &name, tick)?;
        if tick < d.start {
            return Err(WriteError::BeforeStart {
                channel: name(),
                tick,
                start: d.start,
            });
        }
        if tick < d.last_edge {
            return Err(WriteError::Order {
                channel: name(),
                tick,
                previous: d.last_edge,
            });
        }
        match d.last_gap {
            Some(g) if tick <= g.to => Err(WriteError::EdgeInGap {
                channel: name(),
                tick,
                to: g.to,
            }),
            _ => Ok(t),
        }
    }

    /// The open block's decoded size with the next item taken: an edge at source tick `edge`, or
    /// else a sample. An edge's is worked out only near the limit.
    #[inline]
    fn size_with(&self, edge: Option<i64>) -> usize {
        match (&self.data, edge) {
            (Data::Digital(d), Some(tick)) if d.open.may_pass(1, MAX_BLOCK) => {
                d.open.size_with(tick)
            }
            (Data::Digital(_), Some(_)) => 0,
            (Data::Analog(a), _) => self.size + a.coding.sample_len(),
            (Data::Digital(_), None) => unreachable!("a digital channel's item is an edge"),
        }
    }

    /// Refuses an item at axis tick `t` before the latest promise to the channel `name`, `promise`
    /// the one to every channel, or before its open block.
    #[inline]
    fn is_open_at(
        &self,
        t: i64,
        promise: i64,
        name: impl Fn() -> String,
    ) -> Result<(), WriteError> {
        let promise = self.promise.max(promise);
        if t < promise {
            return Err(WriteError::BeforePromise {
                channel: name(),
                tick: t,
                promise,
            });
        }
        if t < self.start {
            return Err(WriteError::Order {
                channel: name(),
                tick: t,
                previous: self.start,
            });
        }
        Ok(())
    }
}

/// One of a writer's digital channels, lent by `Writer::channels`.
pub struct DigitalChannel<'w> {
    index: usize,
    name: &'w str,
    ch: &'w mut Chan,
    ladder: &'w mut Ladder,
    /// The latest promise to every channel.
    promise: i64,
}

impl DigitalChannel<'_> {
    /// Its place among the declaration's channels.
    pub fn index(&self) -> usize {
        self.index
    }

    /// `Writer::edges` for this channel. It can't close a block, so it refuses an edge past what
    /// one holds, 4 MiB, until the writer has a promise that lets the block close.
    pub fn edges(&mut self, ticks: &[i64]) -> Result<(), WriteError> {
        let mut ticks = ticks;
        while !ticks.is_empty() {
            self.fill(&mut ticks);
            // One at a time, which says what is wrong with the one refused.
            let some = ticks.split_off(..ticks.len().min(EDGES_AT_ONCE));
            for &tick in some.unwrap_or_default() {
                let t = self.ch.place_edge(tick, || self.name.to_owned())?;
                self.ch
                    .is_open_at(t, self.promise, || self.name.to_owned())?;
                if self.ch.size_with(Some(tick)) > MAX_BLOCK {
                    let channel = self.name.to_owned();
                    return Err(WriteError::BlockFull { channel, tick: t });
                }
                self.take(&[tick], (t, t));
            }
        }
        Ok(())
    }

    /// Takes `ticks` from the first on, up to a step of them that doesn't go in whole, and leaves
    /// the rest.
    fn fill(&mut self, ticks: &mut &[i64]) {
        while let Some((some, rest)) = ticks.split_at_checked(ticks.len().min(EDGES_AT_ONCE))
            && let Some(span) = self.lets_in(some)
        {
            self.take(some, span);
            *ticks = rest;
        }
    }

    /// The first and last axis tick of `ticks`, where each of them can go in and none needs a
    /// block closed before it.
    fn lets_in(&self, ticks: &[i64]) -> Option<(i64, i64)> {
        let (&first, &last) = (ticks.first()?, ticks.last()?);
        // The mapping keeps their order, so the rest lie between these two.
        let name = || self.name.to_owned();
        let at = |tick| self.ch.place_edge(tick, name).ok();
        let (from, to) = (at(first)?, at(last)?);
        self.ch.is_open_at(from, self.promise, name).ok()?;
        let fits = match &self.ch.data {
            Data::Digital(d) => !d.open.may_pass(ticks.len(), MAX_BLOCK),
            Data::Analog(_) => false,
        };
        (fits && ticks.is_sorted()).then_some((from, to))
    }

    /// Takes edges the channel's rules have let in, from its first axis tick to its last.
    fn take(&mut self, ticks: &[i64], (first, last): (i64, i64)) {
        let ch = &mut *self.ch;
        let Data::Digital(d) = &mut ch.data else {
            unreachable!("only a digital channel is lent")
        };
        d.open.extend(ticks);
        d.last_edge = ticks[ticks.len() - 1];
        d.edges += ticks.len() as u64;
        ch.hasher.edges(ticks);
        if ch.map.is_identity() {
            self.ladder.edges(ticks, ticks);
        } else {
            let axis: Vec<i64> = ticks.iter().map(|&k| ch.map.axis_saturating(k)).collect();
            self.ladder.edges(ticks, &axis);
        }
        if ch.items == 0 {
            ch.first_tick = first;
        }
        ch.items += ticks.len() as u32;
        ch.size = d.open.size;
        ch.last_tick = last;
    }
}

/// One channel to fill, and the slices of its ticks, each with the channel's index.
type Work<'c, 't> = (DigitalChannel<'c>, &'c mut [(usize, &'t [i64])]);

/// Fills each channel with its ticks, slice after slice, and leaves those it doesn't let in. With
/// `threads`, on rayon's: the busiest channel on this one, and the others shared out so that no
/// thread has much more to do.
fn fill_all<'c, 't: 'c>(work: impl Iterator<Item = Work<'c, 't>>, threads: bool) {
    let count = |(channel, slices): Work<'c, 't>| {
        let edges: usize = slices.iter().map(|(_, ticks)| ticks.len()).sum();
        (edges, (channel, slices))
    };
    let mut work: Vec<_> = work.map(count).collect();
    work.sort_by_key(|&(edges, _)| std::cmp::Reverse(edges));
    let most = match work.first() {
        Some(&(busiest, _)) if threads => busiest + EDGES_A_THREAD,
        _ => usize::MAX,
    };
    let mut shares: Vec<(usize, Vec<_>)> = Vec::new();
    for (edges, work) in work {
        match shares.iter_mut().find(|(held, _)| held + edges <= most) {
            Some((held, share)) => {
                *held += edges;
                share.push(work);
            }
            None => shares.push((edges, vec![work])),
        }
    }
    let fill = |share: Vec<Work>| {
        for (mut channel, slices) in share {
            for (_, ticks) in slices {
                channel.fill(ticks);
                if !ticks.is_empty() {
                    break;
                }
            }
        }
    };
    let mut shares = shares.into_iter().map(|(_, share)| share);
    let Some(here) = shares.next() else { return };
    if shares.len() == 0 {
        return fill(here);
    }
    rayon::in_place_scope(|scope| {
        for share in shares {
            scope.spawn(move |_| fill(share));
        }
        fill(here);
    });
}

/// Writes one recording (see the module's documentation).
///
/// Its memory follows the channels, the block size and the frames waiting for compression, not
/// the recording's length (FORMAT.md, "Memory"): a snapshot's gaps, breaks and annotations come
/// from the file's list pages and parts. A coarse overview level's open block takes days to fill
/// and a directory's open page months, so it rises slowly toward its bound.
pub struct Writer {
    declaration: Arc<Declaration>,
    options: WriteOptions,
    chans: Vec<Chan>,
    ochans: Vec<OChan>,
    pairs: Vec<Pair>,
    /// Each channel's derived channels, by derived index.
    operand_of: Vec<Vec<usize>>,
    /// Each channel's partners, which close their blocks with it.
    partners: Vec<Vec<usize>>,
    /// Channels whose open block has reached its size, waiting for a promise past their first
    /// item.
    full: Vec<usize>,
    /// The latest promise to every channel.
    promise: i64,
    /// The edges taken before the channels were lent out, until the next promise.
    lent: Option<u64>,
    /// The latest known-through record's tick; 0 before the first.
    known: i64,
    out: Vec<u8>,
    /// Bytes handed out before `out`.
    taken: u64,
    queue: VecDeque<Item>,
    /// The sequence number of the queue's first item, and of the first frame still to compress.
    head: u64,
    cursor: u64,
    slicers: Vec<Slicer>,
    /// The queue's frames in `State::Off`.
    offloaded: usize,
    /// The most frames compressing on other threads before a call waits for the oldest.
    offload_limit: usize,
    lines: crate::annotations::Lines,
    /// Each generator's lines since its last part, in the order of its first annotation.
    generators: Vec<Pending>,
    /// The roles each generator declares in its file's first line, by its name (`roles`).
    roles: BTreeMap<String, Vec<serde_json::Value>>,
    /// Each carried generator's file's first line's keys, by its name (`head`).
    heads: BTreeMap<String, serde_json::Map<String, serde_json::Value>>,
    /// Whether it wrote an annotation record, which a bundle of given files can't hold.
    took_records: bool,
    parts: TableWriter<PartRow>,
    /// A compression that failed where no error could be returned.
    failed: Option<String>,
}

impl Writer {
    /// Writes the preamble and the declaration to the output. The declaration is held to the
    /// rules a reader holds it to.
    pub fn new(declaration: Declaration, options: WriteOptions) -> Result<Self, WriteError> {
        if options.block_bytes == 0 || options.block_bytes > MAX_TARGET {
            return Err(WriteError::BlockSize);
        }
        check_declaration(&declaration).map_err(|e| WriteError::Declaration(e.to_string()))?;
        // This version defines no feature, codec or further operation: it writes none.
        let unknown = |what: String| {
            WriteError::Declaration(format!(
                "{what}, which this version doesn't define, so it writes no such channel"
            ))
        };
        if let Some(c) = declaration.channels.iter().find(|c| !c.available()) {
            return Err(unknown(match &c.data {
                DeclaredKind::Other { kind } => format!("channel {} is of kind {kind}", c.name),
                _ => format!("channel {} states a feature or codec", c.name),
            }));
        }
        if let Some(d) = (0..declaration.derived.len())
            .find(|&d| !declaration.available(declaration.channels.len() + d))
        {
            return Err(unknown(format!(
                "derived channel {} states an operation, params or features",
                declaration.derived[d].name
            )));
        }
        let unmapped = || WriteError::Declaration("a channel has no mapping to the axis".into());
        let mut chans = Vec::with_capacity(declaration.channels.len());
        for (c, channel) in declaration.channels.iter().enumerate() {
            let hasher = ChannelHasher::declared(&declaration, c).ok_or_else(unmapped)?;
            let map = declaration.mapping(c).ok_or_else(unmapped)?;
            let data = match &channel.data {
                DeclaredKind::Digital { initial } => {
                    let start = declaration.start(c).ok_or_else(unmapped)?;
                    Data::Digital(DigitalState::new(c, *initial, start))
                }
                DeclaredKind::Analog { coding, .. } => Data::Analog(AnalogState {
                    grid: channel.grid().ok_or_else(unmapped)?,
                    coding: *coding,
                    runs: VecDeque::new(),
                    first_run: None,
                    run_count: 0,
                    next_run: None,
                    count: 0,
                    listed: ListHasher::new(),
                    open: Vec::new(),
                    list: TableWriter::new(c as u32, Table::Breaks, false),
                }),
                DeclaredKind::Other { .. } => {
                    unreachable!("an unavailable channel is refused above")
                }
            };
            let digital = matches!(data, Data::Digital(_));
            chans.push(Chan {
                map,
                promise: 0,
                start: 0,
                items: 0,
                size: 0,
                first_tick: 0,
                last_tick: 0,
                closed_items: 0,
                blocks_closed: 0,
                blocks: TableWriter::new(c as u32, Table::Blocks, digital),
                hasher,
                data,
                full: false,
            });
        }
        let columns = overview::columns(&declaration.channels, &declaration.derived);
        let ochans = columns
            .iter()
            .enumerate()
            .map(|(o, &column)| OChan {
                ladder: Some(overview::ladder_of(&declaration, o, column)),
                column,
                levels: Vec::new(),
            })
            .collect();
        let pairs = Pair::of(&declaration.channels, &declaration.derived);
        let products = overview::products(&declaration.channels, &declaration.derived);
        let mut operand_of = vec![Vec::new(); chans.len()];
        for (d, &(a, b, _)) in products.iter().enumerate() {
            operand_of[a].push(d);
            if b != a {
                operand_of[b].push(d);
            }
        }
        let partners = groups(chans.len(), &products);
        let json = serde_json::to_vec(&declaration).expect("a declaration serialises");
        if json.len() > MAX_DECLARATION {
            return Err(WriteError::Declaration(format!(
                "{} bytes, more than the {MAX_DECLARATION} one holds",
                json.len()
            )));
        }
        let version = Preamble::stating(&declaration.channels, &declaration.derived);
        let mut out = version.to_bytes().to_vec();
        record::write(&mut out, Kind::Declaration, &[&json]);
        let lines = crate::annotations::Lines::declared(&declaration);
        Ok(Self {
            declaration: Arc::new(declaration),
            offload_limit: options.threads.most_elsewhere(),
            options,
            chans,
            ochans,
            pairs,
            operand_of,
            partners,
            full: Vec::new(),
            promise: 0,
            lent: None,
            known: 0,
            out,
            taken: 0,
            queue: VecDeque::new(),
            head: 0,
            cursor: 0,
            slicers: Vec::new(),
            offloaded: 0,
            lines,
            generators: Vec::new(),
            roles: BTreeMap::new(),
            heads: BTreeMap::new(),
            took_records: false,
            parts: TableWriter::new(0, Table::Parts, false),
            failed: None,
        })
    }

    /// The bytes written and not yet taken.
    pub fn output(&self) -> &[u8] {
        &self.out
    }

    /// Takes the first `n` bytes of `output`, then compresses the next slice of what waits. A
    /// compression that fails here is the next fallible call's error.
    pub fn consume(&mut self, n: usize) {
        self.out.drain(..n);
        self.taken += n as u64;
        self.advance_quietly();
    }

    /// Compresses the next slice of what waits, then takes every byte written so far. A
    /// compression that fails here is the next fallible call's error.
    pub fn take_output(&mut self) -> Vec<u8> {
        self.advance_quietly();
        self.taken += self.out.len() as u64;
        std::mem::take(&mut self.out)
    }

    fn advance_quietly(&mut self) {
        if self.failed.is_none()
            && let Err(e) = self.advance()
        {
            self.failed = Some(e.to_string());
        }
    }

    /// A compression that failed in a call that returns no error: the writer stops there.
    #[inline]
    fn check_failed(&self) -> Result<(), WriteError> {
        match &self.failed {
            Some(e) => Err(WriteError::Zstd(std::io::Error::other(e.clone()))),
            None => Ok(()),
        }
    }

    /// The file's length so far: the bytes taken and those in `output`.
    pub fn position(&self) -> u64 {
        self.taken + self.out.len() as u64
    }

    pub fn declaration(&self) -> &Declaration {
        &self.declaration
    }

    /// The latest promise to every channel.
    pub fn promised(&self) -> i64 {
        self.promise
    }

    /// The latest known-through record's tick, 0 before the first.
    pub fn known_through(&self) -> i64 {
        self.known
    }

    /// Whether frames wait to be compressed or written: the bytes of every record made so far are
    /// in `output` once this is false.
    pub fn pending(&self) -> bool {
        !self.queue.is_empty()
    }

    fn name(&self, c: usize) -> String {
        self.declaration.channels[c].name.clone()
    }

    #[inline]
    fn check_channel(&self, c: usize) -> Result<(), WriteError> {
        if c < self.chans.len() {
            Ok(())
        } else {
            Err(WriteError::NoChannel(c))
        }
    }

    /// How many items channel `c` has taken: its closed blocks' and its open block's.
    pub(crate) fn taken(&self, c: usize) -> u64 {
        let ch = &self.chans[c];
        ch.closed_items + u64::from(ch.items)
    }

    /// The latest promise made to channel `c` alone, which `promise_channel` can't go back from.
    pub(crate) fn promised_to(&self, c: usize) -> i64 {
        self.chans[c].promise
    }

    fn promise_of(&self, c: usize) -> i64 {
        self.chans[c].promise.max(self.promise)
    }

    #[inline]
    fn place(&self, c: usize, k: i64) -> Result<i64, WriteError> {
        place(&self.chans[c].map, || self.name(c), k)
    }

    /// Where a sample's place of `units / d` source ticks lies on the axis, refusing a place whose
    /// whole tick lies outside `0..2^53`, or that maps outside it.
    #[inline(always)]
    fn place_units(&self, c: usize, units: i128, grid: Grid) -> Result<i64, WriteError> {
        let safe = 0..JSON_SAFE as i64;
        let k = grid.floor(units);
        if !safe.contains(&k) {
            return Err(WriteError::SourceTick {
                channel: self.name(c),
                tick: k,
            });
        }
        match self.chans[c].map.axis_place(units, grid.d()) {
            Some(t) if safe.contains(&t) => Ok(t),
            _ => Err(WriteError::AxisTick {
                channel: self.name(c),
                tick: k,
            }),
        }
    }

    /// Sample `index` of channel `c`, on the run `run`, against derived channel `d`'s other
    /// operand: it sits on the run the partner's sample `index` sits on, where the partner has
    /// one, and it leaves no more than `MAX_AHEAD` bytes of `c`'s samples waiting.
    #[inline(always)]
    fn check_partner(&self, c: usize, d: usize, index: u64, run: Break) -> Result<(), WriteError> {
        let pair = &self.pairs[d];
        let [(a, _), (b, _)] = pair.operands;
        let p = if a == c { b } else { a };
        if p == c {
            return Ok(());
        }
        if pair.too_far_ahead(c) {
            return Err(WriteError::OperandAhead {
                channel: self.name(c),
                partner: self.name(p),
                derived: pair.name.clone(),
            });
        }
        if let Data::Analog(pa) = &self.chans[p].data
            && pa.count > index
            && run_of(&pa.runs, index) != Some(run)
        {
            return Err(Unpaired(
                pair.name.clone(),
                format!(
                    "{}'s sample {index} starts or sits on another run than {}'s",
                    self.name(c),
                    self.name(p)
                ),
            )
            .into());
        }
        Ok(())
    }

    /// An item of channel `c` at axis tick `t`, an edge at source tick `edge` or else a sample, is
    /// about to go in: promise it where every item promises its own tick, and refuse it before
    /// the channel's promise or open block, or past what a block's word and length hold.
    #[inline]
    fn before_item(&mut self, c: usize, t: i64, edge: Option<i64>) -> Result<(), WriteError> {
        if self.options.promise_with_items && t > self.promise {
            self.promise(t)?;
        }
        self.chans[c].is_open_at(t, self.promise, || self.name(c))?;
        if self.chans[c].size_with(edge) > MAX_BLOCK {
            // Closing at the latest promise to the channel and its partners may make room.
            let p = self.partners[c]
                .iter()
                .map(|&x| self.promise_of(x))
                .fold(self.promise_of(c), i64::min);
            let ch = &self.chans[c];
            if p > ch.start && ch.items > 0 && ch.first_tick < p {
                self.close(c, p)?;
            }
            if self.chans[c].size_with(edge) > MAX_BLOCK {
                return Err(WriteError::BlockFull {
                    channel: self.name(c),
                    tick: t,
                });
            }
        }
        Ok(())
    }

    /// An item of channel `c` at axis tick `t` went in, its open block now `size` bytes.
    #[inline]
    fn after_item(&mut self, c: usize, t: i64, size: usize) -> Result<(), WriteError> {
        self.took(c, t, size);
        self.mark_full(c);
        self.advance()
    }

    /// Channel `c`'s open block holds one more item, at axis tick `t`, and comes to `size` bytes.
    #[inline(always)]
    fn took(&mut self, c: usize, t: i64, size: usize) {
        let ch = &mut self.chans[c];
        if ch.items == 0 {
            ch.first_tick = t;
        }
        ch.items += 1;
        ch.size = size;
        ch.last_tick = t;
    }

    /// Channel `c`'s open block, once what it holds reaches the target: full, closing at the next
    /// promise past what it holds. No promise there is can close it: an item comes after every
    /// one, and what the block held before was too little. Whether it is full just now.
    fn mark_full(&mut self, c: usize) -> bool {
        let fills = !self.chans[c].full
            && self.chans[c].size + self.waiting_bytes(c, i64::MAX) >= self.options.block_bytes;
        if fills {
            self.chans[c].full = true;
            self.full.push(c);
        }
        fills
    }

    /// The gaps digital channel `c` has taken that end before axis tick `p` and wait for their
    /// block, at 17 bytes each: they count toward the target (WRITER.md).
    fn waiting_bytes(&self, c: usize, p: i64) -> usize {
        match &self.chans[c].data {
            // In order of their ends, as they come.
            Data::Digital(d) => 17 * d.pending.partition_point(|&(_, t)| t < p),
            Data::Analog(_) => 0,
        }
    }

    /// Whether channel `c`'s open block holds an item, or the end of a gap it has taken, before
    /// axis tick `p`: a block a promise or flush there can close.
    fn holds_before(&self, c: usize, p: i64) -> bool {
        let ch = &self.chans[c];
        (ch.items > 0 && ch.first_tick < p) || self.waiting_bytes(c, p) > 0
    }

    /// Every item of every channel before axis tick `before` is in. A channel's open block that
    /// has reached its size closes there. Promises go forward.
    pub fn promise(&mut self, before: i64) -> Result<(), WriteError> {
        self.check_failed()?;
        self.take_back()?;
        if before < self.promise {
            return Err(WriteError::Promise {
                before,
                last: self.promise,
            });
        }
        if before == self.promise {
            return Ok(());
        }
        self.promise = before;
        if self.full.is_empty() {
            return Ok(());
        }
        let full = self.full.clone();
        for c in full {
            self.try_close(c)?;
        }
        let chans = &self.chans;
        self.full.retain(|&c| chans[c].full);
        Ok(())
    }

    /// Every item of channel `c` before axis tick `before` is in: its open block closes there if
    /// it has reached its size, and so does a full partner's that waited on `c`. A channel's
    /// promises go forward.
    pub fn promise_channel(&mut self, c: usize, before: i64) -> Result<(), WriteError> {
        self.check_failed()?;
        self.check_channel(c)?;
        self.take_back()?;
        if before < self.chans[c].promise {
            return Err(WriteError::Promise {
                before,
                last: self.chans[c].promise,
            });
        }
        self.chans[c].promise = before;
        for i in 0..=self.partners[c].len() {
            let x = if i == 0 { c } else { self.partners[c][i - 1] };
            if self.chans[x].full {
                self.try_close(x)?;
                if !self.chans[x].full {
                    self.full.retain(|&y| y != x);
                }
            }
        }
        Ok(())
    }

    /// Closes channel `c`'s full block at the latest promise to it and its partners, once its
    /// items before that tick reach the target size. Whether it is still full after is its
    /// `full`.
    fn try_close(&mut self, c: usize) -> Result<(), WriteError> {
        let p = self.partners[c]
            .iter()
            .map(|&x| self.promise_of(x))
            .fold(self.promise_of(c), i64::min);
        if p > self.chans[c].start
            && self.holds_before(c, p)
            && self.size_before(c, p) + self.waiting_bytes(c, p) >= self.options.block_bytes
        {
            self.close(c, p)?;
        }
        let held = self.chans[c].size + self.waiting_bytes(c, i64::MAX);
        self.chans[c].full = held >= self.options.block_bytes;
        Ok(())
    }

    /// The decoded size of channel `c`'s open block's items before axis tick `p`.
    fn size_before(&self, c: usize, p: i64) -> usize {
        let ch = &self.chans[c];
        if ch.last_tick < p {
            return ch.size;
        }
        match &ch.data {
            Data::Digital(d) => {
                let before = |&k: &i64| ch.map.axis_saturating(k) < p;
                d.open.size_to(d.open.ticks.partition_point(before))
            }
            Data::Analog(a) => {
                let len = a.coding.sample_len();
                let n = a.open.len() / len;
                let first = ch.closed_items;
                let (mut lo, mut hi) = (0usize, n);
                while lo < hi {
                    let mid = (lo + hi) / 2;
                    let index = first + mid as u64;
                    let run = run_of(&a.runs, index).expect("a sample follows its run");
                    if axis_in(&ch.map, a.grid, run, index) < p {
                        lo = mid + 1;
                    } else {
                        hi = mid;
                    }
                }
                lo * len
            }
        }
    }

    /// An edge of digital channel `c` at source tick `tick`. An edge at the channel's start flips
    /// the level from the declared `initial`, as any edge does.
    pub fn edge(&mut self, c: usize, tick: i64) -> Result<(), WriteError> {
        self.check_failed()?;
        self.check_channel(c)?;
        let t = self.chans[c].place_edge(tick, || self.name(c))?;
        self.before_item(c, t, Some(tick))?;
        let size = self.take_edge(c, tick, t);
        self.after_item(c, t, size)
    }

    /// `edge` for each of `ticks`, in order: the file is the one those calls would write. A
    /// recorder with many edges at hand gives them here, at a fraction of those calls' cost. Where
    /// an edge is refused, those before it are in.
    pub fn edges(&mut self, c: usize, ticks: &[i64]) -> Result<(), WriteError> {
        for some in ticks.chunks(EDGES_AT_ONCE) {
            self.check_failed()?;
            let alone = self.options.promise_with_items;
            let mut channel = self.channel(c)?;
            let Some(span) = channel.lets_in(some).filter(|_| !alone) else {
                // One at a time, which says what is wrong with the one refused.
                some.iter().try_for_each(|&tick| self.edge(c, tick))?;
                continue;
            };
            channel.take(some, span);
            self.mark_full(c);
            if !self.queue.is_empty() {
                // What the single calls would compress, so no more waits than after them.
                self.compress(some.len() * SLICE)?;
            }
        }
        Ok(())
    }

    /// `edges` for many channels at once, each with its ticks, on rayon's threads where the writer
    /// uses them and there are enough edges to pay for waking one. The file is the one `edges`
    /// writes, called for each channel in turn, in the declaration's order. A channel can come more
    /// than once, its ticks going on from those before. Where an edge is refused, its channel's
    /// before it are in, and other channels' may be.
    pub fn edges_all<'a>(
        &mut self,
        edges: impl IntoIterator<Item = (usize, &'a [i64])>,
    ) -> Result<(), WriteError> {
        let mut edges: Vec<_> = edges.into_iter().filter(|(_, t)| !t.is_empty()).collect();
        // Its slices stay in their order.
        edges.sort_by_key(|&(c, _)| c);
        if let Some(&(last, _)) = edges.last() {
            self.check_channel(last)?;
        }
        // Where each edge promises its own tick, they all wait for `edges`.
        if !self.options.promise_with_items {
            // With a frame for each thread already, a fill would wait behind their compression.
            let threads = self.options.threads == Threads::Pool
                && self.offloaded < rayon::current_num_threads();
            let mut lent = self.lend()?;
            let work = edges.chunk_by_mut(|a, b| a.0 == b.0).map(move |slices| {
                let channel = lent.find(|channel| channel.index == slices[0].0);
                (channel.expect("a channel checked above"), slices)
            });
            fill_all(work, threads);
            self.take_back()?;
        }
        // What a channel couldn't take while the others filled, `edges` takes or refuses.
        (edges.into_iter()).try_for_each(|(c, ticks)| self.edges(c, ticks))
    }

    /// Lends out the digital channels, in the declaration's order, for a recorder to fill side by
    /// side on threads of its own. Then `promise` closes the blocks they filled: the file is the
    /// one `edges` would write, called for each channel in turn. `promise_with_items` doesn't
    /// reach these edges.
    ///
    /// Waking a thread takes some microseconds, so this pays with thousands of edges a channel.
    pub fn channels(&mut self) -> Result<Vec<DigitalChannel<'_>>, WriteError> {
        let digital = |lent: &DigitalChannel| matches!(lent.ch.data, Data::Digital(_));
        Ok(self.lend()?.filter(digital).collect())
    }

    /// Every channel, as `channels` lends the digital ones: an analog one refuses edges.
    fn lend(&mut self) -> Result<impl Iterator<Item = DigitalChannel<'_>>, WriteError> {
        self.check_failed()?;
        self.take_back()?;
        self.lent = Some(self.edges_taken());
        let promise = self.promise;
        let states = self.chans.iter_mut().zip(&mut self.ochans);
        Ok(
            (self.declaration.channels.iter().zip(states).enumerate()).map(
                move |(index, (channel, (ch, o)))| DigitalChannel {
                    index,
                    name: &channel.name,
                    ch,
                    ladder: o.ladder.as_mut().expect("a ladder until the finish"),
                    promise,
                },
            ),
        )
    }

    /// Channel `c`, as `channels` lends a digital one: it refuses an analog one's edges.
    #[inline]
    fn channel(&mut self, c: usize) -> Result<DigitalChannel<'_>, WriteError> {
        self.check_channel(c)?;
        let ladder = self.ochans[c].ladder.as_mut();
        Ok(DigitalChannel {
            index: c,
            name: &self.declaration.channels[c].name,
            ch: &mut self.chans[c],
            ladder: ladder.expect("a ladder until the finish"),
            promise: self.promise,
        })
    }

    fn edges_taken(&self) -> u64 {
        let edges = |ch: &Chan| match &ch.data {
            Data::Digital(d) => d.edges,
            Data::Analog(_) => 0,
        };
        self.chans.iter().map(edges).sum()
    }

    /// Does for the edges the channels took while they were lent what `edges` does for its own.
    fn take_back(&mut self) -> Result<(), WriteError> {
        let Some(before) = self.lent.take() else {
            return Ok(());
        };
        for c in 0..self.chans.len() {
            self.mark_full(c);
        }
        let taken = (self.edges_taken() - before) as usize;
        self.compress(taken.saturating_mul(SLICE))
    }

    /// Takes an edge of digital channel `c` at source tick `tick`, axis tick `t`, that the
    /// channel's rules have let in, and returns its open block's new size.
    #[inline(always)]
    fn take_edge(&mut self, c: usize, tick: i64, t: i64) -> usize {
        let ch = &mut self.chans[c];
        let Data::Digital(d) = &mut ch.data else {
            unreachable!()
        };
        let size = d.open.push(tick);
        d.last_edge = tick;
        d.edges += 1;
        ch.hasher.edge(tick);
        self.ochans[c]
            .ladder
            .as_mut()
            .expect("a ladder until the finish")
            .edge(tick, t);
        size
    }

    /// A gap of digital channel `c`, in its source's ticks. It may start in a block already
    /// written, but not end in one.
    pub fn gap(&mut self, c: usize, gap: Gap) -> Result<(), WriteError> {
        self.check_failed()?;
        self.check_channel(c)?;
        let name = self.name(c);
        if !matches!(self.chans[c].data, Data::Digital(_)) {
            return Err(WriteError::Kind {
                channel: name,
                kind: "analog",
            });
        }
        if gap.to <= gap.from {
            return Err(WriteError::GapSpan {
                channel: name,
                from: gap.from,
                to: gap.to,
            });
        }
        self.place(c, gap.from)?;
        let to = self.place(c, gap.to)?;
        let Data::Digital(d) = &self.chans[c].data else {
            unreachable!()
        };
        if gap.from < d.start {
            return Err(WriteError::BeforeStart {
                channel: name,
                tick: gap.from,
                start: d.start,
            });
        }
        let last = d.last_gap.map_or(d.last_edge, |g| g.to.max(d.last_edge));
        let after_last = if d.gap_count == 0 && d.edges == 0 {
            true
        } else {
            gap.from > last
        };
        if !after_last {
            return Err(WriteError::GapOrder {
                channel: name,
                from: gap.from,
                last,
            });
        }
        if gap.from == d.start && d.initial {
            return Err(WriteError::GapFromStart { channel: name });
        }
        // Its end can't lie where the overview has settled: before the channel's last block's
        // end or the latest known-through tick.
        let settled = self.known_of(c);
        if to < settled {
            return Err(WriteError::GapLate {
                channel: name,
                to: gap.to,
                closed: settled,
            });
        }
        if d.pending.len() >= MAX_WAITING_GAP_COUNT {
            return Err(WriteError::GapsWaiting { channel: name });
        }
        let Data::Digital(d) = &mut self.chans[c].data else {
            unreachable!()
        };
        d.last_gap = Some(gap);
        d.gap_count += 1;
        d.pending.push_back((gap, to));
        self.ochans[c]
            .ladder
            .as_mut()
            .expect("a ladder until the finish")
            .gap(gap, to);
        let mut bytes = Vec::new();
        record::write(&mut bytes, Kind::Gap, &[&record::gap_bytes(c as u32, gap)]);
        self.put(bytes, Placed::Nothing);
        // Unlike an item, it may end before a promise.
        if self.mark_full(c) {
            self.try_close(c)?;
            if !self.chans[c].full {
                self.full.retain(|&x| x != c);
            }
        }
        self.advance()
    }

    /// Analog channel `c`'s next sample starts a run at source tick `tick` plus the channel's
    /// declared phase, after `lost` samples the instrument lost: 0 when it only paused. The first
    /// run's `lost` are samples lost before the channel's first. A run no sample has followed yet
    /// is replaced.
    pub fn run(&mut self, c: usize, tick: i64, lost: u64) -> Result<(), WriteError> {
        self.check_channel(c)?;
        let phase = match &self.chans[c].data {
            Data::Analog(a) => a.grid.phase(),
            Data::Digital(_) => 0,
        };
        self.run_at(c, tick, phase, lost)
    }

    /// `run` at another phase: sample `index` starts a run at `tick` plus `phase / D`, `D` the
    /// channel's grid, as a run after a pause on a clock that kept running, or a cut inside a
    /// run, can. The first run's phase is the declared one. Each run starts at or after the place
    /// of the sample before it, and where it states lost samples, past where the first of them
    /// would sit (FORMAT.md, "Gaps").
    pub fn run_at(&mut self, c: usize, tick: i64, phase: u32, lost: u64) -> Result<(), WriteError> {
        self.check_failed()?;
        self.check_channel(c)?;
        let name = self.name(c);
        if !matches!(self.chans[c].data, Data::Analog(_)) {
            return Err(WriteError::Kind {
                channel: name,
                kind: "digital",
            });
        }
        self.place(c, tick)?;
        check_safe("lost count", lost)?;
        let map = self.chans[c].map;
        let Data::Analog(a) = &mut self.chans[c].data else {
            unreachable!()
        };
        let grid = a.grid;
        let first = a.count == 0;
        if u64::from(phase) >= grid.d() || (first && phase != grid.phase()) {
            return Err(WriteError::RunPhase {
                channel: name,
                phase,
                d: grid.d(),
            });
        }
        let run = Break {
            index: a.count,
            tick,
            lost,
            phase,
        };
        let start = grid.start(run);
        if map
            .axis_place(start, grid.d())
            .is_none_or(|t| !(0..JSON_SAFE as i64).contains(&t))
        {
            return Err(WriteError::AxisTick {
                channel: name,
                tick,
            });
        }
        if let Some(&last) = a.runs.back().filter(|_| !first) {
            if start < grid.place(last, a.count - 1) {
                return Err(WriteError::RunOrder {
                    channel: name,
                    tick,
                    previous: grid.floor(grid.place(last, a.count - 1)),
                });
            }
            if lost > 0 && start <= grid.place(last, a.count) {
                return Err(WriteError::LostRunStart {
                    channel: name,
                    tick,
                    lost,
                });
            }
        }
        if first && lost > 0 {
            let start = lost_before_start(grid, tick, lost);
            if start.is_none_or(|u| map.axis_place(u, grid.d()).is_none_or(|t| t < 0)) {
                return Err(WriteError::LostBefore {
                    channel: name,
                    lost,
                });
            }
        }
        a.next_run = Some(run);
        self.advance()
    }

    /// The next sample of analog channel `c`, in the type its coding stores: an f32 for an `f32`
    /// channel, or for a `codes` one if a code reproduces it exactly; an f64 for an `f64` one; a
    /// u64 or an i64 code for an `int` one, in its range. Its place, a source tick, follows from
    /// its run and the period.
    pub fn sample(&mut self, c: usize, value: impl Into<Sample>) -> Result<(), WriteError> {
        self.sample_one(c, value.into())
    }

    /// `sample` for each of `samples`, in order: the file is the one those calls would write. A
    /// recorder with many samples at hand gives them here, at a fraction of those calls' cost.
    /// Where a sample is refused, those before it are in.
    pub fn samples<'a>(
        &mut self,
        c: usize,
        samples: impl Into<Batch<'a>>,
    ) -> Result<(), WriteError> {
        let mut rest: Batch<'a> = samples.into();
        while !rest.is_empty() {
            self.check_failed()?;
            self.check_channel(c)?;
            // The sample that starts a run goes in alone.
            let starts = match &self.chans[c].data {
                Data::Analog(a) => a.next_run.is_some(),
                Data::Digital(_) => true,
            };
            let most = if starts { 1 } else { SAMPLES_AT_ONCE };
            let (some, after) = rest.split_at(most.min(rest.len()));
            rest = after;
            if starts || !self.take_samples(c, some) {
                // One at a time, which says what is wrong with the one refused.
                some.iter().try_for_each(|s| self.sample_one(c, s))?;
                continue;
            }
            self.mark_full(c);
            if !self.queue.is_empty() {
                // What the single calls would compress, so no more waits than after them.
                self.compress(some.len() * SLICE)?;
            }
        }
        Ok(())
    }

    /// Takes `samples` into channel `c`'s open block and run together. False, and nothing taken,
    /// where one of them can't go in, or needs a block closed before it.
    fn take_samples(&mut self, c: usize, samples: Batch<'_>) -> bool {
        let n = samples.len();
        let Some((from, to, run)) = self.lets_in(c, n) else {
            return false;
        };
        let ch = &mut self.chans[c];
        let Data::Analog(a) = &mut ch.data else {
            unreachable!("`lets_in` lets samples in an analog channel alone")
        };
        if !samples::put_batch(&mut a.open, samples, a.coding) {
            return false;
        }
        let (index, size) = (a.count, a.open.len());
        a.count += n as u64;
        ch.hasher.samples(samples);
        let (map, grid) = (ch.map, a.grid);
        // Whole ticks apart, as nearly every channel's are, they need no more than this.
        let whole = grid.d() == 1 && map.m().den() == 1;
        let apart = whole.then(|| grid.step() * u128::from(map.m().num()));
        let apart = apart.and_then(|apart| i64::try_from(apart).ok());
        let at = |i: usize| match apart {
            Some(apart) => from + i as i64 * apart,
            None => axis_in(&map, grid, run, index + i as u64),
        };
        let ladder = |o: &mut OChan, samples: Batch<'_>| {
            let ladder = o.ladder.as_mut().expect("a ladder until the finish");
            ladder.samples(samples, at);
        };
        ladder(&mut self.ochans[c], samples);
        for &d in &self.operand_of[c] {
            if let Some(product) = self.pairs[d].take_batch(c, samples) {
                ladder(&mut self.ochans[self.chans.len() + d], product.as_batch());
            }
        }
        let ch = &mut self.chans[c];
        if ch.items == 0 {
            ch.first_tick = from;
        }
        ch.items += n as u32;
        ch.size = size;
        ch.last_tick = to;
        true
    }

    /// The first and last axis tick of analog channel `c`'s next `n` samples and the run they lie
    /// on, where `sample` would let each of them in whatever its value, and none needs a block
    /// closed before it.
    fn lets_in(&self, c: usize, n: usize) -> Option<(i64, i64, Break)> {
        let ch = &self.chans[c];
        let Data::Analog(a) = &ch.data else {
            return None;
        };
        let run = *a.runs.back()?;
        let last = a.count + n as u64 - 1;
        // The mapping keeps their order, so the rest lie between these two.
        let at = |index| self.place_units(c, a.grid.place(run, index), a.grid).ok();
        let (from, to) = (at(a.count)?, at(last)?);
        ch.is_open_at(from, self.promise, || self.name(c)).ok()?;
        let paired = self.operand_of[c].iter().all(|&d| {
            let [(x, _), (y, _)] = self.pairs[d].operands;
            let Data::Analog(partner) = &self.chans[if x == c { y } else { x }].data else {
                return false;
            };
            // Those the partner has sit on one run where the first and the last of them do.
            let same = |index| run_of(&partner.runs, index) == Some(run);
            let there = partner.count.min(last + 1);
            self.pairs[d].holds(c, n) && (there <= a.count || (same(a.count) && same(there - 1)))
        });
        let fits = ch.size + n * a.coding.sample_len() <= MAX_BLOCK;
        (paired && fits && !self.options.promise_with_items).then_some((from, to, run))
    }

    /// `sample`, compiled in this crate whatever the caller's type, so the item path inlines.
    fn sample_one(&mut self, c: usize, sample: Sample) -> Result<(), WriteError> {
        self.check_failed()?;
        self.check_channel(c)?;
        // The channel's name only for an error: a sample is the writer's commonest call.
        let Data::Analog(a) = &self.chans[c].data else {
            return Err(WriteError::Kind {
                channel: self.name(c),
                kind: "digital",
            });
        };
        let index = a.count;
        let (run, starts) = match (a.next_run, a.runs.back()) {
            (Some(run), _) => (run, true),
            (None, Some(run)) => (*run, false),
            (None, None) => {
                return Err(WriteError::NoRun {
                    channel: self.name(c),
                });
            }
        };
        let grid = a.grid;
        let coding = a.coding;
        let tick = self.place_units(c, grid.place(run, index), grid)?;
        if let Some(why) = samples::misfit(sample, coding) {
            return Err(WriteError::Sample {
                channel: self.name(c),
                index,
                why,
            });
        }
        let code = match (coding, sample) {
            (coding @ AnalogCoding::Codes { .. }, Sample::F32(value)) => {
                Some(code_of(value, coding).ok_or_else(|| WriteError::Coding {
                    channel: self.name(c),
                    index,
                    value,
                    coding,
                })?)
            }
            _ => None,
        };
        for &d in &self.operand_of[c] {
            self.check_partner(c, d, index, run)?;
        }
        self.before_item(c, tick, None)?;
        let size = self.take_sample(c, sample, tick, (run, starts), coding, code);
        self.after_item(c, tick, size)
    }

    /// Takes the next sample of analog channel `c`, at axis tick `tick`, that the channel's rules
    /// have let in, on `run`, which it starts where `starts`: its `code` for a `codes` channel.
    /// Returns its open block's new size.
    #[inline(always)]
    fn take_sample(
        &mut self,
        c: usize,
        sample: Sample,
        tick: i64,
        (run, starts): (Break, bool),
        coding: AnalogCoding,
        code: Option<u16>,
    ) -> usize {
        if starts {
            let mut bytes = Vec::new();
            record::write(&mut bytes, Kind::Run, &[&record::run_bytes(c as u32, run)]);
            self.put(bytes, Placed::Nothing);
        }
        let ch = &mut self.chans[c];
        let Data::Analog(a) = &mut ch.data else {
            unreachable!()
        };
        if starts {
            a.runs.push_back(run);
            a.first_run.get_or_insert(run);
            a.run_count += 1;
            a.next_run = None;
        }
        samples::put(&mut a.open, sample, coding, code);
        let size = a.open.len();
        a.count += 1;
        ch.hasher.sample(sample);
        self.ochans[c]
            .ladder
            .as_mut()
            .expect("a ladder until the finish")
            .sample(tick, sample);
        let stored = self.chans.len();
        for i in 0..self.operand_of[c].len() {
            let d = self.operand_of[c][i];
            if let Some(product) = self.pairs[d].take(c, sample) {
                self.ochans[stored + d]
                    .ladder
                    .as_mut()
                    .expect("a ladder until the finish")
                    .sample(tick, product);
            }
        }
        size
    }

    /// Channel `c`'s block over axis ticks `span`, taken whole from another recording of the
    /// channel's source: `frame` is that block's zstd frame, and `decoded_length` the length its
    /// row states. The writer decodes the frame and takes its items as `edge` and `sample` take
    /// them, so the content id, the overview, any derived channel over `c` and every check are
    /// as they would be. Then it writes `frame` as the block's payload, without compressing the
    /// items again. Items in the frame keep their source ticks; this recording's declaration
    /// places them, so each must map into `span`.
    ///
    /// Blocks still tile the axis. Where `span` starts past the channel's open block, that block
    /// closes at `span.start`, with whatever items it holds, none included. A digital channel's
    /// gaps, and an analog channel's runs, go in before the block that needs them (`gap`,
    /// `run_at`): a gap before the block that lists it, a run before its first sample. So a
    /// block that lists a gap ending after its first edge, or holds a run that starts after its
    /// first sample, can't be copied. `edge`'s checks refuse the first, or `gap` does where it
    /// comes after the block. The second can't be refused, since its samples would sit on the
    /// run before: the caller gives such a block as items.
    ///
    /// `WriteError::Copied` for a frame that isn't one zstd frame with a checksum, that decodes to
    /// another length or past 4 MiB, or that isn't a section of the channel's kind and coding.
    /// The same applies to a `span` that starts before the open block or ends before its last
    /// item. Every other refusal is the one `edge` or `sample` gives for the same item. Where a
    /// sample is refused partway through, the samples before it are in, as `sample` took them,
    /// and the frame is not used.
    pub fn copy_block(
        &mut self,
        c: usize,
        span: Range<i64>,
        frame: &[u8],
        decoded_length: u32,
    ) -> Result<(), WriteError> {
        self.check_failed()?;
        self.check_channel(c)?;
        let copied = |why: String| WriteError::Copied {
            channel: self.declaration.channels[c].name.clone(),
            why,
        };
        if span.end <= span.start {
            return Err(copied(format!(
                "spans axis ticks {} to {}, which is empty or runs backwards",
                span.start, span.end
            )));
        }
        let ch = &self.chans[c];
        if span.start < ch.start {
            return Err(copied(format!(
                "starts at axis tick {}, before the channel's open block, at {}",
                span.start, ch.start
            )));
        }
        if ch.items > 0 && ch.last_tick >= span.start {
            return Err(copied(format!(
                "starts at axis tick {}, at or before the open block's last item, at {}",
                span.start, ch.last_tick
            )));
        }
        check_safe("a copied block's end", span.end as u64)?;
        let raw = inflate_limited(frame, decoded_length as usize, MAX_BLOCK)
            .map_err(|e| copied(format!("doesn't decode: {e}")))?;
        // Every check the items' first and last can fail, before anything is taken: the items
        // ascend, and a channel's mapping keeps their order.
        let promise = self.promise_of(c);
        // The first and last items' axis ticks, against the promise and the span.
        let within = |t0: i64, t1: i64| {
            let outside = |t: i64| {
                copied(format!(
                    "holds an item at axis tick {t}, outside its span, {} to {}",
                    span.start, span.end
                ))
            };
            if t0 < promise {
                return Err(WriteError::BeforePromise {
                    channel: self.name(c),
                    tick: t0,
                    promise,
                });
            }
            if t0 < span.start {
                return Err(outside(t0));
            }
            if t1 >= span.end {
                return Err(outside(t1));
            }
            Ok(())
        };
        let taken = match &self.chans[c].data {
            Data::Digital(d) => {
                let edges = section_edges(&raw)
                    .map_err(|why| copied(format!("isn't a digital channel's section: {why}")))?;
                let mut span = None;
                if let (Some(&first), Some(&last)) = (edges.first(), edges.last()) {
                    let (t0, t1) = (self.place(c, first)?, self.place(c, last)?);
                    if first < d.start {
                        return Err(WriteError::BeforeStart {
                            channel: self.name(c),
                            tick: first,
                            start: d.start,
                        });
                    }
                    if first < d.last_edge {
                        return Err(WriteError::Order {
                            channel: self.name(c),
                            tick: first,
                            previous: d.last_edge,
                        });
                    }
                    if let Some(g) = d.last_gap
                        && first <= g.to
                    {
                        return Err(WriteError::EdgeInGap {
                            channel: self.name(c),
                            tick: first,
                            to: g.to,
                        });
                    }
                    within(t0, t1)?;
                    span = Some((t0, t1));
                }
                Taken::Edges(edges, span)
            }
            Data::Analog(a) => {
                let len = a.coding.sample_len();
                if raw.len() % len != 0 {
                    return Err(copied(format!(
                        "decodes to {} bytes, not a whole number of {}'s {len}-byte samples",
                        raw.len(),
                        samples::coding_name(a.coding)
                    )));
                }
                let n = raw.len() / len;
                let values = samples::decode(&raw, n, a.coding).map_err(|why| {
                    copied(format!(
                        "isn't a section of {} samples: {why}",
                        samples::coding_name(a.coding)
                    ))
                })?;
                let run = match a.next_run.or(a.runs.back().copied()) {
                    Some(run) => run,
                    // With no sample, it places nothing.
                    None if n == 0 => a.grid.first_run(0, 0),
                    None => {
                        return Err(WriteError::NoRun {
                            channel: self.name(c),
                        });
                    }
                };
                if n > 0 {
                    let grid = a.grid;
                    let at = |i: u64| self.place_units(c, grid.place(run, a.count + i), grid);
                    within(at(0)?, at(n as u64 - 1)?)?;
                }
                Taken::Samples(values, run, a.next_run.is_some())
            }
        };
        if self.chans[c].start < span.start {
            self.close(c, span.start)?;
        }
        match taken {
            Taken::Edges(edges, Some(at)) => self.channel(c)?.take(&edges, at),
            Taken::Edges(_, None) => {}
            Taken::Samples(values, run, starts) => {
                // The one that starts a run goes in alone.
                let alone = usize::from(starts).min(values.len());
                let (first, rest) = values.as_batch().split_at(alone);
                self.take_each(c, first, (run, starts))?;
                if !rest.is_empty() && !self.take_samples(c, rest) {
                    // One at a time, which says what is wrong with the one refused.
                    self.take_each(c, rest, (run, false))?;
                }
            }
        }
        self.close_with::<true>(c, span.end, Some((frame.to_vec(), raw)))?;
        self.advance()
    }

    /// Takes a copied block's samples of analog channel `c` one at a time, on `run`, which the
    /// first of them starts where `starts`.
    fn take_each(
        &mut self,
        c: usize,
        samples: Batch<'_>,
        (run, starts): (Break, bool),
    ) -> Result<(), WriteError> {
        let Data::Analog(a) = &self.chans[c].data else {
            unreachable!("samples on an analog channel")
        };
        let (grid, coding, first) = (a.grid, a.coding, a.count);
        for (i, sample) in samples.iter().enumerate() {
            let index = first + i as u64;
            let tick = self.place_units(c, grid.place(run, index), grid)?;
            let code = match (coding, sample) {
                (coding @ AnalogCoding::Codes { .. }, Sample::F32(value)) => {
                    Some(code_of(value, coding).ok_or_else(|| WriteError::Coding {
                        channel: self.name(c),
                        index,
                        value,
                        coding,
                    })?)
                }
                _ => None,
            };
            for &d in &self.operand_of[c] {
                self.check_partner(c, d, index, run)?;
            }
            let size = self.take_sample(c, sample, tick, (run, starts && i == 0), coding, code);
            self.took(c, tick, size);
        }
        Ok(())
    }

    /// The paint roles generator `source` declares (ANNOTATIONS.md, "Roles"), each a role's table,
    /// for its file's first line in a bundle the writer makes of its own annotations. They are
    /// held to the schema there, by whatever resolves the bundle.
    pub fn roles(&mut self, source: &str, roles: Vec<serde_json::Value>) {
        self.roles.insert(source.to_owned(), roles);
    }

    /// Generator `source`'s file's first line as another recording's bundle gives it, for the
    /// bundle the writer makes of its own annotations, which carries it (ANNOTATIONS.md,
    /// "Merging"): its keys as they stand, `format`, `version` and `role` among them, with
    /// `source` and `recording_id` the writer's own. It takes the place of the generator's
    /// `roles`, and is held to the schema by whatever resolves the bundle.
    pub fn head(&mut self, source: &str, keys: serde_json::Map<String, serde_json::Value>) {
        self.heads.insert(source.to_owned(), keys);
    }

    /// One generated annotation, from generator `source`. Its times are axis ticks. Its record
    /// goes out at once; its generator's lines go in a part once they reach `PART_TARGET` bytes,
    /// after its record, and before a line that would take them past 4 MiB.
    pub fn annotation(
        &mut self,
        source: &str,
        annotation: serde_json::Map<String, serde_json::Value>,
    ) -> Result<(), WriteError> {
        self.check_failed()?;
        // As `resolve` reads a generator's line, so a bundle of them resolves.
        self.lines
            .take(source, &annotation)
            .map_err(WriteError::Annotation)?;
        self.annotation_record(source, annotation)
    }

    /// As `annotation`, for a line carried from another recording's generator file, as a merge
    /// carries one (ANNOTATIONS.md, "Merging"): a key or a `measure` this version doesn't know,
    /// which a later minor version may add, is carried rather than refused.
    pub fn carried_annotation(
        &mut self,
        source: &str,
        annotation: serde_json::Map<String, serde_json::Value>,
    ) -> Result<(), WriteError> {
        self.check_failed()?;
        self.lines
            .take_carried(source, &annotation)
            .map_err(WriteError::Annotation)?;
        self.annotation_record(source, annotation)
    }

    /// `annotation`'s record and line, once the line is taken.
    fn annotation_record(
        &mut self,
        source: &str,
        annotation: serde_json::Map<String, serde_json::Value>,
    ) -> Result<(), WriteError> {
        let line = serde_json::to_string(&annotation).expect("a map serialises");
        let span = placed_span(&line, self.declaration.timebase)
            .map_err(|e| WriteError::Annotation(format!("generator {source:?}: {e}")))?;
        let g = self.generator_for(source, &line)?;
        let a = record::Annotation {
            source: source.to_owned(),
            line,
        };
        let mut bytes = Vec::new();
        record::write(&mut bytes, Kind::Annotation, &[&a.to_payload()]);
        self.put(bytes, Placed::Nothing);
        self.took_records = true;
        self.generators[g].push(&a.line, span);
        if self.generators[g].lines.len() >= PART_TARGET {
            self.write_part(g);
        }
        self.advance()
    }

    /// One line of generator `source`'s file, which goes in a part that stands alone, with no
    /// annotation record: a re-cutter's (FORMAT.md, "Re-cutting"). Its parts go out as
    /// `annotation`'s do, and its times may be decimals with a unit.
    pub(crate) fn standalone_line(&mut self, source: &str, line: &str) -> Result<(), WriteError> {
        self.check_failed()?;
        let span = placed_span(line, self.declaration.timebase)
            .map_err(|e| WriteError::Annotation(format!("generator {source:?}: {e}")))?;
        let g = self.generator_for(source, line)?;
        self.generators[g].push(line, span);
        if self.generators[g].lines.len() >= PART_TARGET {
            self.write_part(g);
        }
        self.advance()
    }

    /// Generator `source`'s place among the writer's, met for the first time or not, ready to
    /// take `line`: one no part can hold, or a 257th generator, is refused, and the lines held
    /// go in a part first where `line` would take them past 4 MiB.
    fn generator_for(&mut self, source: &str, line: &str) -> Result<usize, WriteError> {
        if Pending::new(source).part_len(line.len() + 1) > MAX_PART {
            return Err(WriteError::Annotation(format!(
                "generator {source:?}: a line of {} bytes, past what a part holds, 4 MiB",
                line.len()
            )));
        }
        let g = match self.generators.iter().position(|g| g.source == source) {
            Some(g) => g,
            None if self.generators.len() == MAX_GENERATORS => {
                return Err(WriteError::Annotation(format!(
                    "generator {source:?}: a recording has at most {MAX_GENERATORS} generators"
                )));
            }
            None => {
                self.generators.push(Pending::new(source));
                self.generators.len() - 1
            }
        };
        if self.generators[g].part_len(line.len() + 1) > MAX_PART {
            self.write_part(g);
        }
        Ok(g)
    }

    /// Generator `g`'s lines since its last part, as a part queued for compression.
    fn write_part(&mut self, g: usize) {
        if let Some((raw, span)) = self.generators[g].take() {
            self.queue_frame(
                FrameOf::Part { span },
                Section::Coded(Arc::new(raw)),
                self.options.level,
            );
        }
    }

    /// Every item before axis tick `before` is in: promises it, closes there every channel's open
    /// block that holds an item, or the end of a gap it has taken, before it, and writes a
    /// known-through record after those blocks.
    /// Items at or after `before` stay in the open blocks. A flush at the latest known-through
    /// tick writes nothing new. A live recorder calls this so a crash loses little.
    pub fn flush(&mut self, before: i64) -> Result<(), WriteError> {
        self.check_failed()?;
        check_safe("flush tick", before.max(0) as u64)?;
        if before < self.promise {
            return Err(WriteError::Flush {
                before,
                last: self.promise,
            });
        }
        // Its known-through record says every block before it ends by its tick (FORMAT.md,
        // "Known-through records"), and a channel's own promise can have closed one past it.
        if let Some(c) = (0..self.chans.len()).max_by_key(|&c| self.chans[c].start)
            && self.chans[c].start > before
        {
            return Err(WriteError::FlushBehindBlock {
                channel: self.name(c),
                before,
                end: self.chans[c].start,
            });
        }
        self.promise(before)?;
        for c in 0..self.chans.len() {
            if self.chans[c].start < before && self.holds_before(c, before) {
                self.close(c, before)?;
            }
        }
        if before > self.known {
            self.known = before;
            let mut bytes = Vec::new();
            record::write(
                &mut bytes,
                Kind::KnownThrough,
                &[&record::known_through_bytes(before)],
            );
            self.put(bytes, Placed::Nothing);
            for o in 0..self.ochans.len() {
                self.settle(o)?;
            }
        }
        self.advance()
    }

    /// Where overview channel `o` is known to: every item before it is in. A channel is known to
    /// the end of its last closed block and to the latest known-through tick; a derived channel
    /// where both operands are.
    fn known_of(&self, o: usize) -> i64 {
        match self.chans.get(o) {
            Some(ch) => ch.start.max(self.known),
            None => {
                let d = o - self.chans.len();
                let [(a, _), (b, _)] = &self.pairs[d].operands;
                self.known_of(*a).min(self.known_of(*b))
            }
        }
    }

    /// Settles overview channel `o` to where it is known, and queues the overview blocks that
    /// settles.
    fn settle(&mut self, o: usize) -> Result<(), WriteError> {
        let to = self.known_of(o);
        loop {
            let Some(ladder) = self.ochans[o].ladder.as_mut() else {
                return Ok(());
            };
            let reached = ladder.settle_some(to, SETTLE_STEP);
            for s in ladder.take_settled() {
                self.queue_overview(o, s);
            }
            if reached {
                return Ok(());
            }
            // A long span settles many blocks: what waits is compressed before more settle, so
            // the queue holds a few.
            self.drain_all()?;
        }
    }

    fn queue_overview(&mut self, o: usize, s: Settled) {
        let head = OverviewHead {
            channel: o as u32,
            shift: s.shift,
            k: s.k,
            n: s.n,
        };
        self.queue_frame(
            FrameOf::Overview { o, li: s.li, head },
            Section::Coded(s.raw),
            OVERVIEW_BLOCK_LEVEL,
        );
    }

    /// Closes channel `c`'s open block at axis tick `end`: its items before `end` go in the
    /// closed block, those at or after it stay. Its partners close there too where they can.
    fn close(&mut self, c: usize, end: i64) -> Result<(), WriteError> {
        self.close_with::<false>(c, end, None)
    }

    /// `close`, the block's payload `copied` where it is given: a frame and what it decodes to,
    /// every item the open block holds. `COPIED` says whether it is, so the item path's
    /// `close` compiles without the copy's branches.
    fn close_with<const COPIED: bool>(
        &mut self,
        c: usize,
        end: i64,
        copied: Option<(Vec<u8>, Vec<u8>)>,
    ) -> Result<(), WriteError> {
        let ch = &mut self.chans[c];
        let start = ch.start;
        debug_assert!(end > start, "a block ends after it starts");
        let (frame, copied) = copied.filter(|_| COPIED).unzip();
        let listed;
        let (section, word, kept, kept_size) = match &mut ch.data {
            Data::Digital(d) => {
                let map = ch.map;
                let split = d
                    .open
                    .ticks
                    .partition_point(|&k| map.axis_saturating(k) < end);
                let kept = d.open.split_off(split);
                let closing = &d.open;
                debug_assert!(copied.is_none() || kept.ticks.is_empty());
                let word = closing.ticks.len() as u32 | if d.level { LEVEL_BIT } else { 0 };
                let ending = d.pending.iter().take_while(|&&(_, t)| t < end).count();
                let gaps: Vec<Gap> = d.pending.drain(..ending).map(|(g, _)| g).collect();
                d.level = level_after(d.level, &closing.ticks, &gaps);
                // The gaps this block ends go in the content id and the list now.
                for &g in &gaps {
                    d.listed.gap(g);
                }
                if let Some(&g) = gaps.last() {
                    d.last_listed = Some(g);
                }
                listed = Placed::Gaps(c, gaps);
                let n = closing.ticks.len();
                let size = kept.size;
                let section = match copied {
                    Some(raw) => {
                        d.open.go_on_as(kept);
                        Section::Coded(Arc::new(raw))
                    }
                    None => d.close(kept, self.options.threads == Threads::Pool),
                };
                (section, word, n as u32, size)
            }
            Data::Analog(a) => {
                let first = ch.closed_items;
                let len = a.coding.sample_len();
                let n = a.open.len() / len;
                // The first sample at or after `end`.
                let (mut lo, mut hi) = (0usize, n);
                while lo < hi {
                    let mid = (lo + hi) / 2;
                    let index = first + mid as u64;
                    let run = run_of(&a.runs, index).expect("a sample follows its run");
                    if axis_in(&ch.map, a.grid, run, index) < end {
                        lo = mid + 1;
                    } else {
                        hi = mid;
                    }
                }
                let rest = a.open.split_off(lo * len);
                debug_assert!(copied.is_none() || rest.is_empty());
                let raw = copied.unwrap_or_else(|| analog_raw(&a.open, a.coding));
                let size = rest.len();
                a.open = rest;
                // The breaks whose first sample this block holds.
                let to = first + lo as u64;
                let breaks: Vec<Break> = a
                    .runs
                    .iter()
                    .rev()
                    .take_while(|r| r.index >= first)
                    .filter(|r| r.index > 0 && r.index < to)
                    .copied()
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                for &b in &breaks {
                    a.listed.brk(b);
                }
                listed = Placed::Breaks(c, breaks);
                (Section::Coded(Arc::new(raw)), lo as u32, lo as u32, size)
            }
        };
        let decoded_length =
            u32::try_from(section.len()).map_err(|_| WriteError::BlockTooLarge(section.len()))?;
        let ch = &mut self.chans[c];
        let items_left = ch.items - kept;
        let head = BlockHead {
            channel: c as u32,
            start,
            end,
            word,
            decoded_length,
        };
        let first_index = ch.closed_items;
        ch.closed_items += u64::from(kept);
        ch.blocks_closed += 1;
        self.prune_runs(c);
        let ch = &mut self.chans[c];
        ch.start = end;
        ch.items = items_left;
        ch.size = kept_size;
        if items_left > 0 {
            self.chans[c].first_tick = self.first_open_tick(c);
        }
        let level = self.options.level;
        let of = FrameOf::Block { head, first_index };
        match frame {
            Some(frame) => {
                let raw = section.code();
                let done = State::Done { raw, frame };
                self.queue.push_back(Item::Frame(of, done));
            }
            None => self.queue_frame(of, section, level),
        }
        // Its list's entries follow the block, so a list page comes after it.
        self.put(Vec::new(), listed);
        self.settle(c)?;
        for i in 0..self.operand_of[c].len() {
            let d = self.operand_of[c][i];
            self.settle(self.chans.len() + d)?;
        }
        for i in 0..self.partners[c].len() {
            let p = self.partners[c][i];
            if self.chans[p].start < end && self.promise_of(p) >= end {
                self.close(p, end)?;
            }
        }
        Ok(())
    }

    /// Drops the runs of channel `c` before the one holding its open block's first sample. A
    /// lagging partner's next sample, which `check_partner` places on these runs, comes no
    /// earlier: a block closes only at a promise, and the partner's samples before it are in.
    fn prune_runs(&mut self, c: usize) {
        let from = self.chans[c].closed_items;
        if let Data::Analog(a) = &mut self.chans[c].data {
            while a.runs.get(1).is_some_and(|r| r.index <= from) {
                a.runs.pop_front();
            }
        }
    }

    /// The axis tick of the first item in channel `c`'s open block, which holds one.
    fn first_open_tick(&self, c: usize) -> i64 {
        let ch = &self.chans[c];
        match &ch.data {
            Data::Digital(d) => ch.map.axis_saturating(d.open.ticks[0]),
            Data::Analog(a) => {
                let index = ch.closed_items;
                let run = run_of(&a.runs, index).expect("a sample follows its run");
                axis_in(&ch.map, a.grid, run, index)
            }
        }
    }

    /// A record that needs no compressing: straight out, unless records before it still wait.
    fn put(&mut self, bytes: Vec<u8>, placed: Placed) {
        if self.queue.is_empty() {
            let at = self.position();
            self.out.extend_from_slice(&bytes);
            self.placed(placed, at);
        } else {
            self.queue.push_back(Item::Record(bytes, placed));
        }
    }

    fn queue_frame(&mut self, of: FrameOf, section: Section, level: i32) {
        let holds = match &of {
            FrameOf::Block { head, .. } => match self.chans[head.channel as usize].data {
                Data::Digital(_) => Holds::Edges,
                Data::Analog(_) => Holds::Samples,
            },
            _ => Holds::Other,
        };
        let state = match self.options.threads {
            Threads::Caller => State::Here {
                raw: section.code(),
                level,
                holds,
                making: None,
            },
            Threads::Pool => {
                self.offloaded += 1;
                State::Off(Slot::spawn(level, holds, || section.code()))
            }
        };
        self.queue.push_back(Item::Frame(of, state));
    }

    /// A record without a frame now in the file at `at`: its list takes what it lists.
    fn placed(&mut self, placed: Placed, _at: u64) {
        let taken = self.taken;
        match placed {
            Placed::Nothing => {}
            Placed::Gaps(c, gaps) => {
                if let Data::Digital(d) = &mut self.chans[c].data {
                    for gap in gaps {
                        let due = d.list.push(gap);
                        place_dues(&mut d.list, due, &mut self.out, taken);
                    }
                }
            }
            Placed::Breaks(c, breaks) => {
                if let Data::Analog(a) = &mut self.chans[c].data {
                    for run in breaks {
                        let due = a.list.push(run);
                        place_dues(&mut a.list, due, &mut self.out, taken);
                    }
                }
            }
        }
    }

    /// Which of `slicers` is `level`'s, made the first time it's needed.
    fn slicer(&mut self, level: i32) -> Result<usize, WriteError> {
        Ok(match self.slicers.iter().position(|s| s.level() == level) {
            Some(i) => i,
            None => {
                self.slicers.push(Slicer::new(level)?);
                self.slicers.len() - 1
            }
        })
    }

    /// The next slices of what waits to be compressed, at most `budget` decoded bytes of them
    /// (the first slice always runs), then every record now ready.
    fn compress(&mut self, budget: usize) -> Result<(), WriteError> {
        if self.options.threads == Threads::Caller {
            let mut spent = 0usize;
            loop {
                // The first frame still to compress, from the cursor on.
                let mut at = (self.cursor - self.head) as usize;
                while at < self.queue.len() && !self.queue[at].pending() {
                    at += 1;
                }
                self.cursor = self.head + at as u64;
                if at == self.queue.len() {
                    break;
                }
                let Item::Frame(_, State::Here { raw, level, .. }) = &self.queue[at] else {
                    unreachable!("a pending item is a frame to compress here")
                };
                let next = SLICE.min(raw.len());
                if spent > 0 && spent + next > budget {
                    break;
                }
                spent += next;
                let level = *level;
                let si = self.slicer(level)?;
                let slicer = &mut self.slicers[si];
                let Item::Frame(_, state) = &mut self.queue[at] else {
                    unreachable!()
                };
                let State::Here {
                    raw, holds, making, ..
                } = state
                else {
                    unreachable!()
                };
                if making.is_none() {
                    *making = Some(slicer.begin(raw, *holds)?);
                }
                let making = making.as_mut().expect("begun above");
                if let Some(frame) = slicer.step(raw, making)? {
                    let raw = Arc::clone(raw);
                    *state = State::Done { raw, frame };
                }
            }
        } else {
            debug_assert_eq!(
                self.offloaded,
                self.queue.iter().filter_map(Item::slot).count(),
                "the frames compressing on other threads"
            );
            // Wait for the oldest frames while more are being compressed than the threads hold.
            while self.offloaded > self.offload_limit {
                let oldest = self.queue.iter().find_map(Item::slot);
                oldest.expect("a frame of those counted").frame()?;
                self.emit()?;
            }
        }
        self.emit()
    }

    /// What every call does: the next slice of compression, then the records ready.
    fn advance(&mut self) -> Result<(), WriteError> {
        if self.queue.is_empty() {
            return Ok(());
        }
        self.compress(SLICE)
    }

    /// Writes the queue's ready records, in order, up to the first frame not yet compressed.
    fn emit(&mut self) -> Result<(), WriteError> {
        while self.queue.front().is_some_and(Item::is_ready) {
            let item = self.queue.pop_front().expect("a front item");
            self.head += 1;
            self.cursor = self.cursor.max(self.head);
            let at = self.position();
            match item {
                Item::Record(bytes, placed) => {
                    self.out.extend_from_slice(&bytes);
                    self.placed(placed, at);
                }
                Item::Frame(of, State::Done { raw, frame }) => {
                    self.write_frame(of, &raw, &frame, at)?;
                }
                Item::Frame(of, State::Off(slot)) => {
                    self.offloaded -= 1;
                    self.write_frame(of, slot.raw(), slot.frame()?, at)?;
                }
                Item::Frame(..) => unreachable!("only a compressed frame is ready"),
            }
        }
        Ok(())
    }

    /// A compressed frame's record, at `at` in the file, and its row in its table.
    fn write_frame(
        &mut self,
        of: FrameOf,
        raw: &[u8],
        frame: &[u8],
        at: u64,
    ) -> Result<(), WriteError> {
        let length =
            u32::try_from(frame.len()).map_err(|_| WriteError::BlockTooLarge(frame.len()))?;
        let taken = self.taken;
        match of {
            FrameOf::Block { head, .. } => {
                record::write(&mut self.out, Kind::Block, &[&head.to_bytes(), frame]);
                let row = BlockRow {
                    start: head.start,
                    offset: at + (record::PAYLOAD_AT + BlockHead::LEN) as u64,
                    length,
                    decoded_length: head.decoded_length,
                    word: head.word,
                };
                let c = head.channel as usize;
                let due = self.chans[c].blocks.push(row);
                place_dues(&mut self.chans[c].blocks, due, &mut self.out, taken);
            }
            FrameOf::Overview { o, li, head } => {
                record::write(
                    &mut self.out,
                    Kind::OverviewBlock,
                    &[&head.to_bytes(), frame],
                );
                let row = OverviewRow {
                    offset: at + (record::PAYLOAD_AT + OverviewHead::LEN) as u64,
                    length,
                    decoded_length: raw.len() as u32,
                    n: head.n,
                };
                let levels = &mut self.ochans[o].levels;
                if levels.len() <= li {
                    levels.resize_with(li + 1, || None);
                }
                let table = levels[li].get_or_insert_with(|| {
                    TableWriter::new(o as u32, Table::Level(head.shift), false)
                });
                let due = table.push(row);
                place_dues(table, due, &mut self.out, taken);
            }
            FrameOf::Part { span } => {
                let decoded = raw.len() as u32;
                record::write(&mut self.out, Kind::Part, &[&decoded.to_le_bytes(), frame]);
                let row = PartRow {
                    offset: at + (record::PAYLOAD_AT + 4) as u64,
                    length,
                    decoded_length: decoded,
                    start: span.0,
                    end: span.1,
                };
                let due = self.parts.push(row);
                place_dues(&mut self.parts, due, &mut self.out, taken);
            }
        }
        Ok(())
    }

    /// Compresses and writes everything that waits.
    fn drain_all(&mut self) -> Result<(), WriteError> {
        for slot in self.queue.iter().filter_map(Item::slot) {
            slot.frame()?;
        }
        while !self.queue.is_empty() {
            self.compress(usize::MAX)?;
        }
        Ok(())
    }

    /// What the writer holds so far, for a view of the recording while it is written: each
    /// channel's blocks in the file through its index's pages and the rows no page holds yet,
    /// the blocks closed but not yet written and the open block, each decoded, its gap or break
    /// list's pages and open page and the entries not yet listed, each overview level's rows,
    /// blocks not yet written, open run and settled buckets, and the annotation parts' table, the
    /// parts not yet written and each generator's lines since its last part. Its cost follows
    /// the channels and what waits to be written, not the recording's length.
    ///
    /// What it lists in the file may sit in bytes still in `output`: publish a snapshot to a view
    /// only once those bytes are in the file the view reads.
    pub fn snapshot(&self) -> Snapshot {
        let mut unwritten: Vec<Vec<Unwritten>> = vec![Vec::new(); self.chans.len()];
        let mut queued: Vec<Vec<Vec<Settled>>> = vec![Vec::new(); self.ochans.len()];
        let mut queued_parts = Vec::new();
        // The gaps and breaks a closed block took off its channel's waiting ones, which its list
        // takes once the block is written.
        let mut queued_gaps: Vec<Vec<Gap>> = vec![Vec::new(); self.chans.len()];
        let mut queued_breaks: Vec<Vec<Break>> = vec![Vec::new(); self.chans.len()];
        for item in &self.queue {
            match item {
                Item::Record(_, Placed::Gaps(c, gaps)) => queued_gaps[*c].extend_from_slice(gaps),
                Item::Record(_, Placed::Breaks(c, breaks)) => {
                    queued_breaks[*c].extend_from_slice(breaks)
                }
                _ => {}
            }
            if let Item::Frame(of, state) = item {
                let raw = state.raw();
                match of {
                    FrameOf::Block { head, first_index } => {
                        unwritten[head.channel as usize].push(Unwritten {
                            head: *head,
                            raw: Arc::clone(raw),
                            first_index: *first_index,
                        });
                    }
                    FrameOf::Overview { o, li, head } => {
                        let q = &mut queued[*o];
                        if q.len() <= *li {
                            q.resize_with(li + 1, Vec::new);
                        }
                        q[*li].push(Settled {
                            li: *li,
                            shift: head.shift,
                            k: head.k,
                            n: head.n,
                            raw: Arc::clone(raw),
                        });
                    }
                    FrameOf::Part { .. } => queued_parts.push(Arc::clone(raw)),
                }
            }
        }
        let channels = self
            .chans
            .iter()
            .zip(unwritten)
            .enumerate()
            .map(|(c, (ch, mut unwritten))| {
                let (raw, word, gaps, breaks, first_run) = match &ch.data {
                    Data::Digital(d) => {
                        let raw = d.open.section();
                        let word = ch.items | if d.level { LEVEL_BIT } else { 0 };
                        let mut waiting = std::mem::take(&mut queued_gaps[c]);
                        waiting.extend(d.pending.iter().map(|&(g, _)| g));
                        let gaps = ListSnapshot {
                            table: Some(TableIndex::of(&d.list)),
                            open: d.list.open().clone(),
                            waiting,
                        };
                        (raw, word, gaps, ListSnapshot::default(), None)
                    }
                    Data::Analog(a) => {
                        // Then the breaks whose first sample no closed block holds yet.
                        let mut waiting = std::mem::take(&mut queued_breaks[c]);
                        waiting.extend(
                            a.runs
                                .iter()
                                .filter(|r| r.index > 0 && r.index >= ch.closed_items),
                        );
                        let breaks = ListSnapshot {
                            table: Some(TableIndex::of(&a.list)),
                            open: a.list.open().clone(),
                            waiting,
                        };
                        let raw = analog_raw(&a.open, a.coding);
                        (raw, ch.items, ListSnapshot::default(), breaks, a.first_run)
                    }
                };
                unwritten.push(Unwritten {
                    head: BlockHead {
                        channel: c as u32,
                        start: ch.start,
                        end: i64::MAX,
                        word,
                        decoded_length: raw.len() as u32,
                    },
                    raw: Arc::new(raw),
                    first_index: ch.closed_items,
                });
                ChannelSnapshot {
                    promise: ch.promise.max(self.promise),
                    blocks: TableIndex::of(&ch.blocks),
                    rows: ch.blocks.open().clone(),
                    rows_first: ch.blocks.paged_sum(),
                    unwritten,
                    gaps,
                    breaks,
                    first_run,
                }
            })
            .collect();
        let overview = self
            .ochans
            .iter()
            .zip(queued)
            .map(|(oc, queued)| OverviewSnapshot {
                column: oc.column,
                levels: oc
                    .ladder
                    .as_ref()
                    .map(|l| l.held())
                    .unwrap_or_default()
                    .into_iter()
                    .enumerate()
                    .map(|(li, held)| {
                        let table = oc.levels.get(li).and_then(Option::as_ref);
                        LevelSnapshot {
                            shift: held.shift,
                            in_blocks: held.blocks,
                            table: table.map(TableIndex::of),
                            rows: table.map(|t| t.open().clone()).unwrap_or_default(),
                            rows_first: table.map_or(0, TableWriter::paged_sum),
                            queued: queued.get(li).cloned().unwrap_or_default(),
                            run: held.run,
                            held: held.held,
                        }
                    })
                    .collect(),
            })
            .collect();
        Snapshot::new(
            Arc::clone(&self.declaration),
            channels,
            overview,
            Annotations {
                table: TableIndex::of(&self.parts),
                rows: self.parts.open().clone(),
                queued: queued_parts,
                generators: self
                    .generators
                    .iter()
                    .map(|g| (g.source.clone(), g.lines.clone()))
                    .collect(),
            },
            self.position(),
            self.promise,
            self.known,
        )
    }

    /// The recording ends at axis tick `length`. `ends` gives each digital channel's `end`, a
    /// source tick, in channel order. Closes each channel's last block, then writes each
    /// generator's last annotation part, the last pages, the annotation bundle where it took any
    /// annotation or was given files, the footer and the trailer, with `finish`'s extras and
    /// losses.
    pub fn finish(
        mut self,
        length: i64,
        ends: &[i64],
        mut finish: Finish,
    ) -> Result<Finished, WriteError> {
        self.check_finish(length, ends, &finish)?;
        let view = finish.view.take();
        let mut bundling = self.bundling(finish.bundle.take(), view.as_ref())?;
        // Every channel's end, before anything is closed, so a refusal leaves no half-written
        // footer.
        let settled = self.settle_ends(length, ends)?;
        self.leave_out_gaps(&settled);
        self.close_all(length)?;
        let (strips, ladders) = self.last_overview(length);
        self.last_parts(&mut bundling)?;
        self.last_pages(&settled);
        let header = self.header(length, &settled, &ladders, finish)?;
        self.bundle_and_footer(header, bundling, view, &strips, &ladders)
    }

    /// `finish`'s refusals of what it is told: a length its items reach past, ends for other than
    /// the digital channels, extras that don't fit the sources, a derived channel's operands that
    /// don't pair, and losses after the last sample that aren't an analog channel's or don't fit
    /// before the length.
    fn check_finish(&self, length: i64, ends: &[i64], finish: &Finish) -> Result<(), WriteError> {
        self.check_failed()?;
        let last = self
            .chans
            .iter()
            .map(|ch| {
                if ch.items > 0 {
                    ch.last_tick.max(ch.start - 1)
                } else {
                    ch.start - 1
                }
            })
            .max()
            .unwrap_or(-1)
            .max(self.known - 1);
        if length < 1 || length <= last {
            return Err(WriteError::Length {
                length,
                last: last.max(0),
            });
        }
        check_safe("length", length as u64)?;
        let digital = self
            .chans
            .iter()
            .filter(|c| matches!(c.data, Data::Digital(_)))
            .count();
        if ends.len() != digital {
            return Err(WriteError::Ends {
                given: ends.len(),
                expected: digital,
            });
        }
        if finish.extra.len() > self.declaration.sources.len() {
            return Err(WriteError::Extras {
                given: finish.extra.len(),
                sources: self.declaration.sources.len(),
            });
        }
        for (s, extra) in finish.extra.iter().enumerate() {
            for key in extra.keys() {
                if self.declaration.sources[s].extra.contains_key(key) {
                    return Err(WriteError::Extra {
                        index: s,
                        key: key.clone(),
                    });
                }
            }
        }
        if let Some(e) = self.pairs.iter().find_map(Pair::unpaired) {
            return Err(e.into());
        }
        for (&c, &lost) in &finish.lost_after {
            let Some(Data::Analog(a)) = self.chans.get(c).map(|ch| &ch.data) else {
                return Err(WriteError::LostAfterChannel(c));
            };
            if lost == 0 {
                continue;
            }
            check_safe("lost count", lost)?;
            let fits = a.runs.back().is_some_and(|&run| {
                lost_after_end(a.grid, run, a.count, lost)
                    .filter(|&u| (0..JSON_SAFE as i64).contains(&a.grid.floor(u)))
                    .and_then(|u| self.chans[c].map.axis_place(u, a.grid.d()))
                    .is_some_and(|t| t <= length)
            });
            if !fits {
                return Err(WriteError::LostAfter {
                    channel: self.name(c),
                    lost,
                });
            }
        }
        Ok(())
    }

    /// How the annotations are bundled: as `asked`, or as generated files where only a view is
    /// given; refused for a view with given files, whose hand-written file holds its own.
    fn bundling(&self, asked: Option<Bundle>, view: Option<&View>) -> Result<Bundling, WriteError> {
        let asked = match (asked, view) {
            (Some(Bundle::Files(_)), Some(_)) => {
                return Err(WriteError::Bundle(
                    "a view given with files to bundle, whose hand-written file holds its own"
                        .into(),
                ));
            }
            (None, Some(_)) => Some(Bundle::Generated {
                stem: DEFAULT_STEM.into(),
            }),
            (asked, _) => asked,
        };
        Bundling::of(
            asked,
            &self.generators,
            self.took_records,
            self.declaration.timebase,
        )
    }

    /// Each digital channel's end, settled from `ends`, and the gaps it keeps; None for an analog
    /// channel. Refused where an end lies outside the channel or the length, or leaves out what
    /// the file holds already.
    fn settle_ends(
        &self,
        length: i64,
        ends: &[i64],
    ) -> Result<Vec<Option<(i64, usize)>>, WriteError> {
        let mut settled = Vec::with_capacity(self.chans.len());
        let mut ends = ends.iter();
        for (c, ch) in self.chans.iter().enumerate() {
            let Data::Digital(d) = &ch.data else {
                settled.push(None);
                continue;
            };
            let name = self.declaration.channels[c].name.clone();
            let Some(&given) = ends.next() else {
                unreachable!("one end a digital channel, counted above")
            };
            let mut end = given;
            let on_axis = ch
                .map
                .axis(end)
                .filter(|_| (0..JSON_SAFE as i64).contains(&end));
            if end < d.start || on_axis.is_none_or(|t| !(0..=length).contains(&t)) {
                return Err(WriteError::End {
                    channel: name,
                    end,
                    length,
                });
            }
            // A gap already hashed, its block closed, is in the header whatever the end.
            if let Some(g) = d.last_listed
                && g.to >= end
            {
                return Err(WriteError::EndLeavesOutGap {
                    channel: name,
                    from: g.from,
                    to: g.to,
                    end,
                });
            }
            // A waiting gap that reaches the end is left out: the level is not known from its
            // `from` on. A flush past a gap's end closes its block, so the overview never takes
            // the end of a gap still waiting. Its record is written, so its `to` must map at or
            // past the length (FORMAT.md, "Gap and run records").
            let mut kept = d.gap_count as usize;
            if let Some((i, &(g, to))) =
                d.pending.iter().enumerate().find(|(_, (g, _))| g.to >= end)
            {
                if to < length {
                    return Err(WriteError::GapPastEnd {
                        channel: name,
                        to: g.to,
                        end,
                    });
                }
                end = end.min(g.from);
                kept = d.gap_count as usize - (d.pending.len() - i);
            }
            if d.edges > 0 && d.last_edge >= end {
                return Err(WriteError::EdgePastEnd {
                    channel: name,
                    tick: d.last_edge,
                    end,
                });
            }
            check_safe("edge count", d.edges)?;
            settled.push(Some((end, kept)));
        }
        for ch in &self.chans {
            if let Data::Analog(a) = &ch.data {
                check_safe("analog sample count", a.count)?;
            }
        }
        Ok(settled)
    }

    /// The gaps the ends leave out: out of what the last blocks list, and out of the overview.
    fn leave_out_gaps(&mut self, settled: &[Option<(i64, usize)>]) {
        for (c, end) in settled.iter().enumerate() {
            if let (Some((_, kept)), Data::Digital(d)) = (end, &mut self.chans[c].data) {
                let out = d.gap_count as usize - kept;
                let first_out = d.pending.len() - out;
                if let Some(&(g, _)) = d.pending.get(first_out) {
                    d.pending.truncate(first_out);
                    self.ochans[c]
                        .ladder
                        .as_mut()
                        .expect("a ladder until the finish")
                        .forget_gaps(g.from);
                }
            }
        }
    }

    /// Closes each channel's last block at the length.
    fn close_all(&mut self, length: i64) -> Result<(), WriteError> {
        for c in 0..self.chans.len() {
            if self.chans[c].start < length {
                self.close(c, length)?;
            }
        }
        // A file a crash cuts off in its last pages or its footer repairs to the length, where
        // known-through records would cut it at the last flush.
        if self.known > 0 && length > self.known {
            self.known = length;
            let mut bytes = Vec::new();
            record::write(
                &mut bytes,
                Kind::KnownThrough,
                &[&record::known_through_bytes(length)],
            );
            self.put(bytes, Placed::Nothing);
        }
        Ok(())
    }

    /// The overview to the length: each ladder's last blocks, and its strip and its levels in
    /// overview blocks.
    fn last_overview(&mut self, length: i64) -> (Vec<overview::Level>, Vec<Vec<u8>>) {
        let mut strips = Vec::with_capacity(self.ochans.len());
        let mut ladders = Vec::with_capacity(self.ochans.len());
        for o in 0..self.ochans.len() {
            let ladder = self.ochans[o]
                .ladder
                .take()
                .expect("a ladder until the finish");
            let end = ladder.finish(length);
            for s in end.settled {
                self.queue_overview(o, s);
            }
            strips.push(end.strip);
            ladders.push(end.levels);
        }
        (strips, ladders)
    }

    /// Each generator's last part, in the order of its first annotation, then the parts a bundle
    /// of given files holds.
    fn last_parts(&mut self, bundling: &mut Bundling) -> Result<(), WriteError> {
        for g in 0..self.generators.len() {
            self.write_part(g);
        }
        if let Bundling::Files { parts, .. } = bundling {
            for (raw, span) in parts.drain(..) {
                self.queue_frame(
                    FrameOf::Part { span },
                    Section::Coded(Arc::new(raw)),
                    self.options.level,
                );
            }
        }
        self.drain_all()?;
        Ok(())
    }

    /// Each table's last pages.
    fn last_pages(&mut self, settled: &[Option<(i64, usize)>]) {
        let taken = self.taken;
        for c in 0..self.chans.len() {
            let ch = &mut self.chans[c];
            loop {
                let due = ch.blocks.finish_next(0);
                if due.is_none() {
                    break;
                }
                place_dues(&mut ch.blocks, due, &mut self.out, taken);
            }
            match (&mut ch.data, settled[c]) {
                (Data::Digital(d), Some((_, kept))) => {
                    debug_assert_eq!(d.list.count(), kept as u64, "the gaps the header lists");
                    loop {
                        let due = d.list.finish_next(INLINE_LIST as u64);
                        if due.is_none() {
                            break;
                        }
                        place_dues(&mut d.list, due, &mut self.out, taken);
                    }
                }
                (Data::Analog(a), _) => loop {
                    let due = a.list.finish_next(INLINE_LIST as u64);
                    if due.is_none() {
                        break;
                    }
                    place_dues(&mut a.list, due, &mut self.out, taken);
                },
                _ => unreachable!("a digital channel's end was settled"),
            }
        }
        for oc in &mut self.ochans {
            for table in oc.levels.iter_mut().flatten() {
                loop {
                    let due = table.finish_next(0);
                    if due.is_none() {
                        break;
                    }
                    place_dues(table, due, &mut self.out, taken);
                }
            }
        }
        loop {
            let due = self.parts.finish_next(0);
            if due.is_none() {
                break;
            }
            place_dues(&mut self.parts, due, &mut self.out, taken);
        }
    }

    /// The footer's header: each channel's end, list and counts, the derived channels, the
    /// sources with `finish`'s extras, and the content id; held to the reader's rules.
    fn header(
        &self,
        length: i64,
        settled: &[Option<(i64, usize)>],
        ladders: &[Vec<u8>],
        finish: Finish,
    ) -> Result<Header, WriteError> {
        let mut digests = Vec::with_capacity(self.chans.len());
        let mut channels = Vec::with_capacity(self.chans.len());
        for (c, (ch, declared)) in self
            .chans
            .iter()
            .zip(&self.declaration.channels)
            .enumerate()
        {
            let ended = match &ch.data {
                Data::Digital(d) => {
                    let (end, kept) = settled[c].expect("a digital channel's end");
                    debug_assert_eq!(d.listed.count(), kept as u64, "the gaps hashed");
                    Ended::Digital {
                        initial: d.initial,
                        end,
                        edges: d.edges,
                        listed: d.listed.finish(),
                        inline: d.list.inline(),
                    }
                }
                Data::Analog(a) => {
                    debug_assert_eq!(a.listed.count(), a.run_count.saturating_sub(1));
                    Ended::Analog {
                        first: a.first_run.map_or(0, |r| r.tick),
                        count: a.count,
                        lost: (
                            a.first_run.map_or(0, |r| r.lost),
                            finish.lost_after.get(&c).copied().unwrap_or(0),
                        ),
                        coding: a.coding,
                        listed: a.listed.finish(),
                        inline: a.list.inline(),
                    }
                }
            };
            let levels = levels_of(&self.ochans[c], &ladders[c], length);
            let (entry, digest) =
                channel_entry(declared, ch.hasher.clone(), ended, ch.blocks_closed, levels);
            channels.push(entry);
            digests.push(digest);
        }
        let stored = self.chans.len();
        digests.extend(self.declaration.derived.iter().map(hash::derived_digest));
        let derived = self
            .declaration
            .derived
            .iter()
            .enumerate()
            .map(|(d, x)| DerivedHeader {
                name: x.name.clone(),
                unit: x.unit.clone(),
                op: x.op.clone(),
                operands: x.operands.clone(),
                params: x.params.clone(),
                significant: x.significant,
                requires: x.requires.clone(),
                overview_blocks: levels_of(&self.ochans[stored + d], &ladders[stored + d], length),
            })
            .collect();
        let mut sources = self.declaration.sources.clone();
        for (source, extra) in sources.iter_mut().zip(finish.extra) {
            source.extra.extend(extra);
        }
        let header = Header {
            timebase: self.declaration.timebase,
            length,
            channels,
            derived,
            sources,
            title: self.declaration.title.clone(),
            meta: self.declaration.meta.clone(),
            content_id: hash::content_id(self.declaration.timebase, length, &digests),
            overview_shift: self.declaration.overview_shift,
            requires: Vec::new(),
            annotation_parts: (self.parts.count() > 0).then_some(self.parts.count()),
            auxiliary: None,
        };
        // The reader's own rules, so the writer never writes a header the reader refuses.
        crate::decode::check_header(&header).map_err(|e| WriteError::Header(e.to_string()))?;
        Ok(header)
    }

    /// The annotation bundle where there is one, then the footer and the trailer.
    fn bundle_and_footer(
        mut self,
        header: Header,
        bundling: Bundling,
        view: Option<View>,
        strips: &[overview::Level],
        ladders: &[Vec<u8>],
    ) -> Result<Finished, WriteError> {
        let files = match bundling {
            Bundling::None => None,
            Bundling::Generated { .. } if self.generators.is_empty() && view.is_none() => None,
            Bundling::Generated { stem } => {
                let files = bundled_files(
                    &stem,
                    header.content_id,
                    self.generators.iter().map(|g| {
                        let roles = self.roles.get(&g.source).map_or(&[][..], Vec::as_slice);
                        let carried = self.heads.get(&g.source);
                        let head = bundled_head(&g.source, header.content_id, carried, roles);
                        (g.source.as_str(), head)
                    }),
                    view.as_ref(),
                );
                // Held as `annotations check` holds the table, so the bundle never holds a view a
                // reader refuses. Held as a value, not read back from the file's TOML, so the
                // writer needs no parser for a hand-written file.
                if let Some(v) = &view {
                    crate::annotations::view::view(&view_table(v), &format_for(Some(v)), &header)
                        .map_err(|problems| WriteError::Bundle(problems.join("; ")))?;
                }
                Some(files)
            }
            Bundling::Files { files, .. } => Some(files),
        };
        let bundle = match files {
            None => (0, 0),
            Some(files) => {
                let at = self.position();
                let payload = bundle_payload(&files, self.options.level)?;
                record::write(&mut self.out, Kind::Bundle, &[&payload]);
                (at, (self.position() - at) as u32)
            }
        };
        let tops: Vec<ChannelTops> = (0..self.ochans.len())
            .map(|o| ChannelTops {
                blocks: self.chans.get(o).and_then(|ch| ch.blocks.top()),
                levels: self.ochans[o]
                    .levels
                    .iter()
                    .take(ladders[o].len())
                    .map(|t| t.as_ref().and_then(TableWriter::top))
                    .collect(),
                list: self.chans.get(o).and_then(|ch| match &ch.data {
                    Data::Digital(d) => d.list.top(),
                    Data::Analog(a) => a.list.top(),
                }),
            })
            .collect();
        let footer = footer_payload(
            &header,
            bundle,
            self.parts.top(),
            &tops,
            strips,
            &self.ochans_columns(),
            self.options.level,
        )?;
        let taken = self.taken;
        let version = Preamble::stating(&self.declaration.channels, &self.declaration.derived);
        record::write_footer(&mut self.out, taken, &footer, version);
        Ok(Finished {
            header,
            tail: std::mem::take(&mut self.out),
        })
    }

    fn ochans_columns(&self) -> Vec<Column> {
        self.ochans.iter().map(|o| o.column).collect()
    }
}

/// How a stored channel ends, for its footer entry: a digital channel's level at its start, its
/// end and its edges, or an analog channel's first tick, its samples, losses and coding; with its
/// gaps or breaks counted and hashed, and as the header lists them inline.
pub(crate) enum Ended {
    Digital {
        initial: bool,
        end: i64,
        edges: u64,
        listed: hash::Listed,
        inline: Vec<Gap>,
    },
    Analog {
        first: i64,
        count: u64,
        lost: (u64, u64),
        coding: AnalogCoding,
        listed: hash::Listed,
        inline: Vec<Break>,
    },
}

/// A stored channel's footer entry and its digest, from how it ends: its gaps or breaks in the
/// header where there are at most `INLINE_LIST` of them, else in list pages and counted
/// (FORMAT.md, "Gaps").
pub(crate) fn channel_entry(
    declared: &DeclaredChannel,
    hasher: ChannelHasher,
    ended: Ended,
    blocks: u64,
    overview_blocks: Vec<OverviewLevel>,
) -> (ChannelHeader, blake3::Hash) {
    let paged = |listed: &hash::Listed| listed.count > INLINE_LIST as u64;
    let (data, digest) = match ended {
        Ended::Digital {
            initial,
            end,
            edges,
            listed,
            inline,
        } => {
            let paged = paged(&listed);
            let data = ChannelKind::Digital {
                initial,
                end,
                edges,
                gap_count: paged.then_some(listed.count),
                gaps: if paged { Vec::new() } else { inline },
            };
            (data, hasher.finish_digital(end, listed))
        }
        Ended::Analog {
            first,
            count,
            lost,
            coding,
            listed,
            inline,
        } => {
            let DeclaredKind::Analog {
                unit,
                significant,
                period,
                phase,
                ..
            } = &declared.data
            else {
                unreachable!("states follow the declaration")
            };
            let paged = paged(&listed);
            let data = ChannelKind::Analog {
                unit: unit.clone(),
                first,
                period: *period,
                phase: *phase,
                count,
                break_count: paged.then_some(listed.count),
                breaks: if paged { Vec::new() } else { inline },
                coding,
                significant: *significant,
                lost_before: lost.0,
                lost_after: lost.1,
            };
            (data, hasher.finish_analog(first, count, listed, lost))
        }
    };
    let entry = ChannelHeader {
        name: declared.name.clone(),
        source_name: declared.source_name.clone(),
        source: declared.source,
        data,
        shaping: declared.shaping.clone(),
        overview_shift: declared.overview_shift,
        blocks,
        overview_blocks,
        requires: Vec::new(),
        codec: None,
    };
    (entry, digest)
}

/// A channel's levels in overview blocks, as its header states them.
fn levels_of(oc: &OChan, shifts: &[u8], length: i64) -> Vec<OverviewLevel> {
    shifts
        .iter()
        .enumerate()
        .map(|(li, &shift)| OverviewLevel {
            shift,
            blocks: overview::block_count(length, shift),
            rows: oc
                .levels
                .get(li)
                .and_then(Option::as_ref)
                .map_or(0, TableWriter::count),
        })
        .collect()
}

/// One channel's tables in the top index: its blocks', its levels', its list's, each a depth and
/// its entries where it has pages.
pub(crate) struct ChannelTops {
    pub blocks: Option<(u8, Vec<Entry>)>,
    pub levels: Vec<Option<(u8, Vec<Entry>)>>,
    pub list: Option<(u8, Vec<Entry>)>,
}

/// The footer's payload: the header, the top index from `bundle`, the annotation parts table's
/// `parts` and each channel's `tops`, and each channel's strip compressed at `level`.
pub(crate) fn footer_payload(
    header: &Header,
    bundle: (u64, u32),
    parts: Option<(u8, Vec<Entry>)>,
    tops: &[ChannelTops],
    strips: &[overview::Level],
    columns: &[Column],
    level: i32,
) -> Result<Vec<u8>, WriteError> {
    let json = serde_json::to_vec(header).expect("a header always serialises");
    let mut top = Vec::new();
    top.extend_from_slice(&bundle.0.to_le_bytes());
    top.extend_from_slice(&bundle.1.to_le_bytes());
    let mut frames = Vec::new();
    let table = |top: &mut Vec<u8>, t: &(u8, Vec<Entry>)| {
        top.push(t.0);
        top.push(t.1.len() as u8);
        for e in &t.1 {
            e.write(top);
        }
    };
    if let Some(t) = &parts {
        table(&mut top, t);
    }
    for ((tops, strip), &column) in tops.iter().zip(strips).zip(columns) {
        let raw = strip.to_bytes(column);
        let frame = compress(&raw, level)?;
        top.extend_from_slice(&(frame.len() as u32).to_le_bytes());
        top.extend_from_slice(&(raw.len() as u32).to_le_bytes());
        frames.extend_from_slice(&frame);
        if let Some(t) = &tops.blocks {
            table(&mut top, t);
        }
        for t in tops.levels.iter().flatten() {
            table(&mut top, t);
        }
        if let Some(t) = &tops.list {
            table(&mut top, t);
        }
    }
    Ok(record::footer_bytes(&json, &top, &frames)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::header::{DeclaredChannel, IntCoding, SourceFormat, SourceHeader};
    use crate::model::Ratio;

    fn writer() -> Writer {
        let timebase = Ratio::integer(1000).unwrap();
        let d = Declaration {
            timebase,
            channels: vec![
                DeclaredChannel {
                    name: "V".into(),
                    source_name: "v".into(),
                    source: 0,
                    data: DeclaredKind::Analog {
                        unit: "V".into(),
                        period: Ratio::integer(1).unwrap(),
                        coding: AnalogCoding::Int(IntCoding::new(32, false)),
                        significant: None,
                        phase: None,
                    },
                    shaping: Default::default(),
                    overview_shift: None,
                    codec: None,
                    requires: Vec::new(),
                },
                DeclaredChannel {
                    name: "D".into(),
                    source_name: "d".into(),
                    source: 0,
                    data: DeclaredKind::Digital { initial: false },
                    shaping: Default::default(),
                    overview_shift: None,
                    codec: None,
                    requires: Vec::new(),
                },
            ],
            derived: Vec::new(),
            sources: vec![SourceHeader::new(SourceFormat::Other("t".into()), timebase)],
            title: None,
            meta: Default::default(),
            overview_shift: 4,
            requires: Vec::new(),
        };
        Writer::new(d, WriteOptions::default()).unwrap()
    }

    /// FORMAT.md, "Annotations": a re-cutter's lines go in parts that stand alone and carry its
    /// input's bundle as files given, which must hold a file for each of their generators. A
    /// writer that wrote records of its own can't take files given.
    #[test]
    fn standalone_lines_go_with_given_files_that_name_their_generators() {
        let line = r#"{"id":"g/1","start":1}"#;
        let id = "blake3:00ff000000000000000000000000000000000000000000000000000000000000";
        let files = |source: &str| {
            let hand = format!(
                "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\
                 include = [\"rec.g.jsonl\"]\n"
            );
            BTreeMap::from([
                ("rec.annotations.toml".to_owned(), hand),
                (
                    "rec.g.jsonl".to_owned(),
                    generator_file(source, None, id.parse().unwrap(), &[]),
                ),
            ])
        };
        let finish = |files| Finish {
            bundle: Some(Bundle::Files(files)),
            ..Finish::default()
        };
        let mut w = writer();
        w.standalone_line("g", line).unwrap();
        let f = w.finish(10, &[10], finish(files("g"))).unwrap();
        assert_eq!(f.header.annotation_parts, Some(1));
        let mut w = writer();
        w.standalone_line("g", line).unwrap();
        match w.finish(10, &[10], finish(files("other"))) {
            Err(WriteError::Bundle(e)) => assert!(e.ends_with("has none"), "{e}"),
            other => panic!("{other:?}"),
        }
        let mut w = writer();
        w.annotation("g", serde_json::from_str(line).unwrap())
            .unwrap();
        match w.finish(10, &[10], finish(files("g"))) {
            Err(WriteError::Bundle(e)) => assert!(e.ends_with("of its own"), "{e}"),
            other => panic!("{other:?}"),
        }
        // ANNOTATIONS.md, "Checks": every provided file is included.
        let mut given = files("g");
        given.insert(
            "rec.h.jsonl".into(),
            generator_file("h", None, id.parse().unwrap(), &[line.into()]),
        );
        let mut w = writer();
        w.standalone_line("g", line).unwrap();
        match w.finish(10, &[10], finish(given)) {
            Err(WriteError::Bundle(e)) => assert_eq!(e, "rec.h.jsonl: provided but not included"),
            other => panic!("{other:?}"),
        }
        // The hand-written file is the files' one TOML file, never the first by name: beside a
        // recipe, no file is the hand-written one, so none includes the generator file.
        let mut beside = files("g");
        beside.insert(
            "z.recipe.toml".into(),
            "[[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\n".into(),
        );
        let mut w = writer();
        w.standalone_line("g", line).unwrap();
        match w.finish(10, &[10], finish(beside)) {
            Err(WriteError::Bundle(e)) => assert_eq!(e, "rec.g.jsonl: provided but not included"),
            Err(e) => panic!("{e}"),
            Ok(_) => panic!("bundled, the hand-written file taken from beside a recipe"),
        }
    }

    /// An item that would take its open block's decoded size past 4 MiB, the most a block
    /// holds, is refused at the item where the block can't close before it: here the open
    /// blocks are said to be that full already. Once a promise lets the block close, the item
    /// goes in.
    #[test]
    fn an_item_past_the_most_a_block_holds_is_refused_unless_the_block_can_close() {
        let mut w = writer();
        w.run(0, 0, 0).unwrap();
        w.sample(0, 1u64).unwrap();
        // Two edges, so a third two ticks on keeps the step and adds an interval's byte.
        w.edge(1, 5).unwrap();
        w.edge(1, 7).unwrap();
        w.chans[0].size = MAX_BLOCK - 3;
        let Data::Digital(d) = &mut w.chans[1].data else {
            unreachable!()
        };
        // A step byte, the first edge's byte and these: one more interval's byte passes 4 MiB.
        d.open.size = MAX_BLOCK;
        assert!(matches!(
            w.sample(0, 2u64),
            Err(WriteError::BlockFull { tick: 1, .. })
        ));
        assert!(matches!(
            w.edge(1, 9),
            Err(WriteError::BlockFull { tick: 9, .. })
        ));
        // A sample that still fits goes in.
        w.chans[0].size = MAX_BLOCK - 4;
        w.sample(0, 2u64).unwrap();
        // A promise past the items held lets each block close before the item: it goes in.
        w.chans[0].size = MAX_BLOCK - 3;
        let Data::Digital(d) = &mut w.chans[1].data else {
            unreachable!()
        };
        d.open.size = MAX_BLOCK;
        w.promise_channel(0, 2).unwrap();
        w.promise_channel(1, 8).unwrap();
        w.sample(0, 3u64).unwrap();
        w.edge(1, 9).unwrap();
        assert_eq!((w.chans[0].start, w.chans[1].start), (2, 8));
    }

    /// A gap can be told of once a promise is past its end. One that fills its block then closes it
    /// there, not at the next promise.
    #[test]
    fn a_gap_that_fills_a_block_closes_it_at_the_promise_there_is() {
        let mut w = writer();
        w.edge(1, 5).unwrap();
        w.promise(50).unwrap();
        w.chans[1].size = w.options.block_bytes - 17;
        let gap = |from| Gap {
            from,
            to: from + 5,
            level: false,
        };
        w.gap(1, gap(20)).unwrap();
        assert_eq!((w.chans[1].start, w.chans[1].items), (50, 0));
        assert!(!w.chans[1].full && w.full.is_empty());
    }

    /// A block closed while another thread still codes the channel's last is coded by the caller,
    /// so a channel never holds more than two lists; once that one is back, it is used again.
    #[test]
    fn a_channel_closes_elsewhere_with_one_list_to_spare() {
        let mut d = DigitalState::new(0, false, 0);
        let fill = |d: &mut DigitalState, from: i64| {
            let ticks: Vec<i64> = (from..from + 100).collect();
            d.open.extend(&ticks);
            EdgeRun::of(&ticks).section()
        };
        let want = [fill(&mut d, 0)];
        let first = d.close(EdgeRun::default(), true);
        assert!(matches!(first, Section::Edges(..)));
        let second = fill(&mut d, 100);
        let closed = d.close(EdgeRun::default(), true);
        assert!(matches!(&closed, Section::Coded(raw) if **raw == second));
        assert_eq!(first.len(), want[0].len());
        assert_eq!(*first.code(), want[0]);
        let third = fill(&mut d, 200);
        let closed = d.close(EdgeRun::of(&[300, 301]), true);
        assert!(matches!(closed, Section::Edges(..)));
        assert_eq!(
            (d.open.ticks.as_slice(), closed.len()),
            (&[300, 301][..], third.len())
        );
        assert_eq!(*closed.code(), third);
        assert!(matches!(
            d.close(EdgeRun::default(), false),
            Section::Coded(_)
        ));
    }

    /// The section's size worked out from the edges alone, as FORMAT.md defines it.
    fn section_size(ticks: &[i64]) -> usize {
        let intervals = || ticks.windows(2).map(|w| (w[1] - w[0]) as u64);
        let step = intervals().fold(0, gcd).max(1);
        uleb_len(step)
            + uleb_len(ticks[0] as u64)
            + intervals().map(|i| uleb_len(i / step)).sum::<usize>()
    }

    /// Each edge's size, and the size `size_with` gives first, are the section's, through steps
    /// that shrink by powers of two and not, with intervals over the new step on both sides of
    /// each byte's reach and sharing its bit length.
    #[test]
    fn a_shrinking_steps_size_is_the_sections() {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = move |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        // Intervals over 60 of 5 and 7, 300 and 420, sit either side of the reach 384 of a step
        // of 3, both 9 bits long.
        let mut cases: Vec<Vec<i64>> = vec![vec![0, 300, 720, 1020, 1083]];
        for _ in 0..400 {
            let base = [96u64, 960, 60, 1000, 3 << 10, 7 * 128][next(6) as usize];
            let mut t = next(1 << 20) as i64;
            let mut ticks = vec![t];
            for _ in 0..1 + next(300) {
                // Quotients around 2^7 and 2^14 over the base and over its divisors.
                let q = [
                    1 + next(4),
                    100 + next(60),
                    16_000 + next(800),
                    next(1 << 30),
                ][next(4) as usize];
                t += (base * q) as i64;
                ticks.push(t);
            }
            // An edge off the grid: the step shrinks to a divisor of the base, or to 1.
            t += [1, 2, 3, 5, base as i64 / 2, base as i64 / 3][next(6) as usize].max(1);
            ticks.push(t);
            for _ in 0..next(20) {
                t += (base * (1 + next(200))) as i64;
                ticks.push(t);
            }
            cases.push(ticks);
        }
        for ticks in cases {
            let mut run = EdgeRun::default();
            for (i, &t) in ticks.iter().enumerate() {
                let ahead = run.size_with(t);
                let size = run.push(t);
                let want = section_size(&ticks[..=i]);
                assert_eq!(size, want, "{:?} at {i}", &ticks[..=i]);
                assert_eq!(ahead, want, "size_with at {i}");
            }
            // Cut anywhere, before the step came to what it is or after, each part has its own.
            for at in (1..ticks.len()).step_by(7) {
                let mut kept = EdgeRun::of(&ticks);
                let (before, after) = (section_size(&ticks[..at]), section_size(&ticks[at..]));
                assert_eq!(kept.size_to(at), before, "{ticks:?} to {at}");
                let rest = kept.split_off(at);
                for (run, ticks, size) in
                    [(kept, &ticks[..at], before), (rest, &ticks[at..], after)]
                {
                    let mut coded = Vec::new();
                    run.encode(&mut coded);
                    assert_eq!((run.size, coded.len()), (size, size), "{ticks:?}");
                    assert_eq!(run.ticks, ticks);
                }
            }
        }
    }

    #[test]
    fn an_odd_numbers_inverse_times_it_is_one() {
        for a in [
            1u64,
            3,
            5,
            7,
            95,
            99,
            255,
            3 * 128 + 1,
            u64::MAX,
            u64::MAX - 2,
            1 << 63 | 1,
        ] {
            assert_eq!(a.wrapping_mul(odd_inverse(a)), 1, "{a}");
        }
    }

    /// A section's bytes are the step, the first edge and each interval over the step, divided as
    /// integers, whatever the step: odd, even, a power of two, or 1.
    #[test]
    fn a_section_codes_each_interval_over_the_step() {
        // Runs of a byte each, one with a 200 among them, and longer ones.
        let bytes = (0..150).map(|k| 1 + k % 127);
        let quotients: Vec<i64> = (bytes.clone().chain([200]).chain(bytes))
            .chain([5, 5, 6, 12, 300, 301, 16_400, 1 << 20])
            .collect();
        for step in [1u64, 2, 3, 96, 960, 1 << 20, 7 * 128, 3 << 40] {
            let ticks: Vec<i64> = (quotients.iter())
                .scan(1_000i64, |t, &q| {
                    *t += q * step as i64;
                    Some(*t)
                })
                .collect();
            let mut want = Vec::new();
            put_uleb(&mut want, step);
            put_uleb(&mut want, ticks[0] as u64);
            for w in ticks.windows(2) {
                put_uleb(&mut want, (w[1] - w[0]) as u64 / step);
            }
            let mut got = Vec::new();
            let run = EdgeRun::of(&ticks);
            assert_eq!(run.step(), step, "{ticks:?}");
            run.encode(&mut got);
            assert_eq!(got, want, "step {step}");
            assert_eq!(got.len(), run.size, "step {step}");
        }
    }

    /// `size_with` gives the size `push` then gives, through a step that shrinks.
    #[test]
    fn an_edges_size_with_is_its_size_once_pushed() {
        let mut run = EdgeRun::default();
        for t in [
            1000i64,
            3000,
            5000,
            5000,
            6001,
            70_000_000_000,
            70_000_000_003,
        ] {
            let ahead = run.size_with(t);
            assert_eq!(run.push(t), ahead, "at {t}");
        }
    }
}
