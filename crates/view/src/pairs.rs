//! From each edge of one kind to the next edge of another, on one digital channel or two: how long
//! each pair took, the shortest and the longest of them, and the edges in none. An edge of the
//! first kind and an edge of the second are a pair where no other edge of either kind lies between
//! them. Two edges at one time are a pair of 0, the first kind's taken as the earlier: the
//! recording can't say which came first.
//!
//! Where either channel's level isn't known, an edge may be missing, so nothing pairs across it: an
//! edge whose partner may lie there, or outside the span read, is counted apart.

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::ops::{ControlFlow, Range};
use std::sync::atomic::AtomicBool;

use escapement_tickwave_format::model::Ratio;

use crate::cursor::{Budget, DigitalCursor, Seen, Until};
use crate::readouts::{Counts, DISTINCT_AT_MOST, Tally, format_interval, format_source_interval};
use crate::recording::{Error, Recording};
use crate::time::{TimeSpec, ticks_around};

/// The most pairs, and edges in none, an answer lists of a kind: the shortest and the longest
/// pairs, and the first edges left out.
pub const LISTED: usize = 1000;

/// The most distinct durations an answer read so far carries with it: a finished one keeps every
/// count.
const CARRIED: usize = 1 << 16;

/// How many observations a channel's cursor reads at a time.
const BATCH: usize = 4096;

/// Which of a digital channel's edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EdgeKind {
    Rise,
    Fall,
    /// Either.
    Edge,
}

impl EdgeKind {
    fn takes(self, level: bool) -> bool {
        match self {
            EdgeKind::Rise => level,
            EdgeKind::Fall => !level,
            EdgeKind::Edge => true,
        }
    }

    /// The word a reader sees and a sidecar holds.
    pub fn word(self) -> &'static str {
        match self {
            EdgeKind::Rise => "rise",
            EdgeKind::Fall => "fall",
            EdgeKind::Edge => "edge",
        }
    }
}

/// One end of a pair: which edges of which channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PairEnd {
    pub channel: usize,
    pub kind: EdgeKind,
}

/// A pair: the axis ticks of its edges, and the time between them in the answer's `PairUnit`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pair {
    pub from: i64,
    pub to: i64,
    pub ticks: i64,
}

/// What the ticks between a pair's edges are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairUnit {
    /// Ticks of the source both channels are of, each this many of the recording's.
    Source(Ratio),
    /// The recording's, between two sources: a reading keeps to the coarser one's tick, this many
    /// of them.
    Axis(Ratio),
}

impl PairUnit {
    pub fn format(self, ticks: i64, timebase: Ratio) -> String {
        match self {
            PairUnit::Source(m) => format_source_interval(ticks, timebase, m),
            PairUnit::Axis(step) => format_interval(ticks, timebase, step),
        }
    }

    /// `limit` in this unit.
    pub fn limit(self, limit: &TimeSpec, timebase: Ratio) -> Limit {
        let m = match self {
            PairUnit::Source(m) => m,
            PairUnit::Axis(_) => Ratio::ONE,
        };
        let (floor, ceil) = ticks_around(limit, timebase, m);
        Limit { floor, ceil }
    }
}

/// A time to hold pairs against, between two whole ticks of an answer's `PairUnit` or on one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limit {
    pub floor: i64,
    pub ceil: i64,
}

/// Edges in no pair: how many, and the first `LISTED` of them by their axis ticks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LeftOut {
    pub count: u64,
    pub first: Vec<i64>,
}

impl LeftOut {
    fn add(&mut self, at: i64) {
        self.count += 1;
        if self.first.len() < LISTED {
            self.first.push(at);
        }
    }
}

/// How many pairs are under a limit and how many over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Past {
    pub under: u64,
    pub over: u64,
}

/// The pairs there are more of with both edges of one end's channel.
#[derive(Clone, Debug)]
pub struct Wider {
    /// Which end: 0 the first, 1 the second.
    pub end: usize,
    pub count: u64,
    pub shortest: Pair,
    counts: Option<Counts>,
}

/// The pairs of a span, or of as much of it as is read.
#[derive(Clone, Debug)]
pub struct Pairs {
    pub ends: [PairEnd; 2],
    pub unit: PairUnit,
    /// The axis ticks read.
    pub read: Range<i64>,
    /// Whether that is the whole span.
    pub done: bool,
    pub count: u64,
    /// How many edges there are of each kind.
    pub edges: [u64; 2],
    /// The lower middle of an even count, so it is a pair's. None where there is no pair, or more
    /// than `DISTINCT_AT_MOST` distinct times between them.
    pub median: Option<i64>,
    /// The shortest pairs, the shortest first, and the longest, the longest first; of equal ones,
    /// the earliest first. `LISTED` of each at most.
    pub shortest: Vec<Pair>,
    pub longest: Vec<Pair>,
    /// The first kind's edges with another of that kind before any of the second, and the second
    /// kind's with no edge of the first since the last pair.
    pub alone: [LeftOut; 2],
    /// Edges whose partner may be where a channel's level isn't known, or outside the span.
    pub unsure: LeftOut,
    pub wider: Option<Wider>,
    counts: Option<Counts>,
}

impl Pairs {
    /// How many pairs are under `limit` and how many over it; one at it is neither. None where the
    /// answer doesn't hold every distinct time: one still being read with very many of them.
    pub fn past(&self, limit: Limit) -> Option<Past> {
        past(self.counts.as_ref()?, limit)
    }

    /// `past` of the pairs in `wider`.
    pub fn wider_past(&self, limit: Limit) -> Option<Past> {
        past(self.wider.as_ref()?.counts.as_ref()?, limit)
    }
}

fn past(counts: &Counts, limit: Limit) -> Option<Past> {
    Some(Past {
        under: counts.below(limit.ceil),
        over: counts.total() - counts.below(limit.floor.saturating_add(1)),
    })
}

/// The `keep` least of the keys given, the earliest of equal ones.
#[derive(Clone, Debug)]
struct Least {
    keep: usize,
    /// The greatest on top. A key is a time and where the pair starts and ends.
    heap: BinaryHeap<(i64, i64, i64)>,
}

impl Least {
    fn new(keep: usize) -> Self {
        let heap = BinaryHeap::with_capacity(keep);
        Self { keep, heap }
    }

    #[inline]
    fn add(&mut self, key: (i64, i64, i64)) {
        if self.heap.len() < self.keep {
            self.heap.push(key);
        } else if let Some(mut most) = self.heap.peek_mut()
            && key.0 < most.0
        {
            // Pairs come in time order, so an equal one is later than those held.
            *most = key;
        }
    }

    fn sorted(&self) -> Vec<(i64, i64, i64)> {
        self.heap.clone().into_sorted_vec()
    }
}

/// An edge waiting for its partner.
#[derive(Clone, Copy, Debug)]
struct Waiting {
    axis: i64,
    key: i64,
    /// Whether it ended a pair itself, being of both kinds: then it is left out of nothing.
    paired: bool,
}

/// One rule's walk over the edges, in time order.
#[derive(Clone, Debug)]
struct Walk {
    kinds: [EdgeKind; 2],
    waiting: Option<Waiting>,
    /// Whether an edge may be missing since the last one given.
    doubt: bool,
    /// How many edges there are of each kind.
    edges: [u64; 2],
    count: u64,
    tally: Tally,
    shortest: Least,
    longest: Least,
    alone: [LeftOut; 2],
    unsure: LeftOut,
}

impl Walk {
    fn new(kinds: [EdgeKind; 2], listed: usize) -> Self {
        Self {
            kinds,
            waiting: None,
            doubt: true,
            edges: [0; 2],
            count: 0,
            tally: Tally::new(DISTINCT_AT_MOST),
            shortest: Least::new(listed),
            longest: Least::new(listed),
            alone: Default::default(),
            unsure: LeftOut::default(),
        }
    }

    /// An edge of the first kind, of the second or of both, at `axis`; `key` places it for the
    /// time between two. `known` is whether both channels' levels are. Gives `each` the pair it ends.
    #[inline]
    fn edge(
        &mut self,
        first: bool,
        second: bool,
        axis: i64,
        key: i64,
        known: bool,
        each: &mut impl FnMut(Pair),
    ) {
        let mut paired = false;
        if second {
            self.edges[1] += 1;
            match self.waiting.take() {
                Some(w) => {
                    let ticks = key - w.key;
                    self.count += 1;
                    self.tally.add(ticks);
                    self.shortest.add((ticks, w.axis, axis));
                    self.longest.add((-ticks, w.axis, axis));
                    let (from, to) = (w.axis, axis);
                    each(Pair { from, to, ticks });
                    paired = true;
                }
                None if first => {}
                None if self.doubt => self.unsure.add(axis),
                None => self.alone[1].add(axis),
            }
        }
        if first {
            self.edges[0] += 1;
            if let Some(w) = self.waiting.take()
                && !w.paired
            {
                self.alone[0].add(w.axis);
            }
            match known {
                true => self.waiting = Some(Waiting { axis, key, paired }),
                false if !paired => self.unsure.add(axis),
                false => {}
            }
        }
        self.doubt = !known;
    }

    /// Edges may be missing from here.
    fn unknown(&mut self) {
        if let Some(w) = self.waiting.take()
            && !w.paired
        {
            self.unsure.add(w.axis);
        }
        self.doubt = true;
    }
}

struct Port {
    cursor: DigitalCursor,
    /// Read from the cursor; those before `taken` are walked.
    seen: Vec<Seen>,
    taken: usize,
    /// Every observation before this axis tick is read.
    reached: i64,
    known: bool,
}

impl Port {
    fn new(rec: &Recording, channel: usize, at: i64, cancel: &AtomicBool) -> Result<Self, Error> {
        let cursor = DigitalCursor::seek(rec, channel, at, &BUDGET, cancel)?;
        Ok(Self {
            known: cursor.level().is_some(),
            cursor,
            seen: Vec::with_capacity(BATCH),
            taken: 0,
            reached: at,
        })
    }

    /// Reads on where everything read is walked, up to axis tick `until`.
    #[inline]
    fn fill(&mut self, rec: &Recording, until: i64, cancel: &AtomicBool) -> Result<(), Error> {
        while self.taken >= self.seen.len() && self.reached < until {
            self.seen.clear();
            self.taken = 0;
            let until = Until::Axis(until);
            let batch = (self.cursor).next_in(rec, until, &BUDGET, cancel, &mut self.seen)?;
            self.reached = match batch.taken {
                // A live recording is settled no further.
                0 => until.limit(),
                _ => batch.reached,
            };
        }
        Ok(())
    }

    #[inline]
    fn next(&self) -> Option<&Seen> {
        self.seen.get(self.taken)
    }
}

const BUDGET: Budget = Budget {
    items: BATCH,
    block_bytes: u32::MAX,
    keep: false,
};

/// Reads the pairs of a span a stretch at a time.
pub struct PairReader {
    ends: [PairEnd; 2],
    span: Range<i64>,
    read: i64,
    /// The first end's channel, and the second's where that is another.
    ports: Vec<Port>,
    /// Whether the channels share a source's timeline, which then orders their edges and times
    /// them.
    shared: bool,
    unit: PairUnit,
    /// The rule asked for, then with both edges of each end that takes one kind.
    walks: Vec<(Option<usize>, Walk)>,
}

impl PairReader {
    /// A reader of the pairs whose edges both lie in axis ticks `span`, which may reach past the
    /// recording.
    pub fn new(
        rec: &Recording,
        ends: [PairEnd; 2],
        span: Range<i64>,
        cancel: &AtomicBool,
    ) -> Result<Self, Error> {
        let start = span.start;
        let span = start..span.end.max(start);
        let [first, second] = ends;
        let mut ports = vec![Port::new(rec, first.channel, start, cancel)?];
        if second.channel != first.channel {
            ports.push(Port::new(rec, second.channel, start, cancel)?);
        }
        let (a, b) = (&ports[0].cursor, &ports[ports.len() - 1].cursor);
        let (m, n) = (a.map(), b.map());
        let shared = a.source() == b.source() && m.origin() == n.origin() && m.m() == n.m();
        let unit = match shared {
            true => PairUnit::Source(m.m()),
            false => PairUnit::Axis(coarser(m.m(), n.m())),
        };
        let kinds = ends.map(|e| e.kind);
        let mut walks = vec![(None, Walk::new(kinds, LISTED))];
        for end in 0..2 {
            if kinds[end] != EdgeKind::Edge {
                let mut wide = kinds;
                wide[end] = EdgeKind::Edge;
                walks.push((Some(end), Walk::new(wide, 1)));
            }
        }
        Ok(Self {
            ends,
            read: start,
            span,
            ports,
            shared,
            unit,
            walks,
        })
    }

    /// Where to stop on the way through the span, each stretch of about `edges` edges: its start,
    /// the start of a stored block after every so many, and its end. A page asks for one stretch's
    /// blocks while it reads the one before.
    pub fn stretches(&self, rec: &Recording, edges: u64) -> Result<Vec<i64>, Error> {
        let starts = |channel: usize| {
            let mut out = vec![];
            rec.visit_frames(channel, self.span.clone(), |b| {
                out.push((b.start, b.row.items(true)));
                ControlFlow::Continue(())
            })?;
            Ok::<_, Error>(out)
        };
        let [a, b] = self.ends.map(|e| e.channel);
        // Both are asked, so a reader that has the bytes of neither learns of them together.
        let more = if a == b { Ok(vec![]) } else { starts(b) };
        let mut blocks = starts(a)?.into_iter().peekable();
        let mut more = more?.into_iter().peekable();
        let mut cuts = vec![self.span.start];
        let mut held = 0;
        while let Some((at, items)) = match (blocks.peek(), more.peek()) {
            (Some(x), Some(y)) if y < x => more.next(),
            (Some(_), _) => blocks.next(),
            (None, _) => more.next(),
        } {
            if held >= edges && at > cuts[cuts.len() - 1] {
                cuts.push(at);
                held = 0;
            }
            held += u64::from(items);
        }
        cuts.push(self.span.end);
        Ok(cuts)
    }

    /// Reads on up to axis tick `until`. Whether that is the end of the span. Cancelled or refused,
    /// it stands where it stopped, and goes on from there when called again.
    pub fn read(
        &mut self,
        rec: &Recording,
        until: i64,
        cancel: &AtomicBool,
    ) -> Result<bool, Error> {
        self.read_each(rec, until, cancel, &mut |_| {})
    }

    /// `read`, which gives `each` every pair as it ends, in order.
    pub fn read_each(
        &mut self,
        rec: &Recording,
        until: i64,
        cancel: &AtomicBool,
        each: &mut impl FnMut(Pair),
    ) -> Result<bool, Error> {
        let until = until.min(self.span.end);
        loop {
            for p in &mut self.ports {
                p.fill(rec, until, cancel)?;
            }
            let order = match &self.ports[..] {
                [a] => a.next().map(|_| Ordering::Less),
                [a, b, ..] => match (a.next(), b.next()) {
                    (Some(x), Some(y)) => Some(self.order(x, y)),
                    (Some(_), None) => Some(Ordering::Less),
                    (None, Some(_)) => Some(Ordering::Greater),
                    (None, None) => None,
                },
                [] => None,
            };
            match order {
                None => break,
                Some(Ordering::Less) => self.walk(0, each),
                Some(Ordering::Greater) => self.walk(1, each),
                Some(Ordering::Equal) => self.together(each),
            }
        }
        self.read = self.read.max(until);
        let done = self.read >= self.span.end;
        if done {
            // A partner past the end is one that isn't read.
            self.walks.iter_mut().for_each(|(_, w)| w.unknown());
        }
        Ok(done)
    }

    /// Which of the two channels' next observations is earlier: by axis tick, and where they share
    /// one, by their source's ticks or their exact times.
    #[inline]
    fn order(&self, x: &Seen, y: &Seen) -> Ordering {
        x.axis().cmp(&y.axis()).then_with(|| {
            let (a, b) = (&self.ports[0].cursor, &self.ports[1].cursor);
            let (j, k) = (x.source_tick(), y.source_tick());
            match self.shared {
                true => a.timeline(j).cmp(&b.timeline(k)),
                false => a.exact_tick(j).cmp(&b.exact_tick(k)),
            }
        })
    }

    /// Port `p`'s next observation, walked alone.
    #[inline]
    fn walk(&mut self, p: usize, each: &mut impl FnMut(Pair)) {
        let seen = self.ports[p].seen[self.ports[p].taken];
        self.ports[p].taken += 1;
        let level = match seen {
            Seen::Edge(e) => e.level,
            Seen::Known { .. } => {
                self.ports[p].known = true;
                return;
            }
            Seen::Unknown { .. } => {
                self.ports[p].known = false;
                self.walks.iter_mut().for_each(|(_, w)| w.unknown());
                return;
            }
            Seen::Sample(_) | Seen::Break { .. } | Seen::Lost { .. } => return,
        };
        let (axis, key) = match self.shared {
            true => (
                seen.axis(),
                self.ports[p].cursor.timeline(seen.source_tick()),
            ),
            false => (seen.axis(), seen.axis()),
        };
        let known = self.ports.iter().all(|p| p.known);
        let last = self.ports.len() - 1;
        for (wider, w) in &mut self.walks {
            let first = p == 0 && w.kinds[0].takes(level);
            let second = p == last && w.kinds[1].takes(level);
            match (first || second, &wider) {
                (false, _) => {}
                (true, None) => w.edge(first, second, axis, key, known, each),
                (true, Some(_)) => w.edge(first, second, axis, key, known, &mut |_| {}),
            }
        }
    }

    /// Both ports' next observations, at one time: what is known there before the edges, and the
    /// first end's edge before the second's.
    #[cold]
    fn together(&mut self, each: &mut impl FnMut(Pair)) {
        let edge = |p: &Port| matches!(p.next(), Some(Seen::Edge(_)));
        // The other's edge follows in its turn, no longer beside an observation at its time.
        match (edge(&self.ports[0]), edge(&self.ports[1])) {
            (true, false) => self.walk(1, each),
            _ => self.walk(0, each),
        }
    }

    /// The pairs of what is read so far.
    pub fn pairs(&mut self) -> Pairs {
        let done = self.read >= self.span.end;
        let carried = |t: &mut Tally| {
            let counts = t.counts()?;
            (done || counts.len() <= CARRIED).then(|| counts.clone())
        };
        let mut walks = self.walks.iter_mut();
        let (_, w) = walks.next().expect("the rule asked for");
        let median = match w.count {
            0 => None,
            n => w.tally.counts().map(|c| c.at((n - 1) / 2)),
        };
        let pair = |(ticks, from, to): (i64, i64, i64)| Pair { from, to, ticks };
        let count = w.count;
        let wider = walks
            .filter(|(_, wide)| wide.count > count)
            .max_by_key(|(_, wide)| wide.count)
            .and_then(|(end, wide)| {
                Some(Wider {
                    end: (*end)?,
                    count: wide.count,
                    shortest: pair(*wide.shortest.sorted().first()?),
                    counts: carried(&mut wide.tally),
                })
            });
        let (_, w) = &mut self.walks[0];
        Pairs {
            ends: self.ends,
            unit: self.unit,
            read: self.span.start..self.read,
            done,
            count,
            edges: w.edges,
            median,
            shortest: w.shortest.sorted().into_iter().map(pair).collect(),
            longest: (w.longest.sorted().into_iter())
                .map(|(t, from, to)| pair((-t, from, to)))
                .collect(),
            alone: w.alone.clone(),
            unsure: w.unsure.clone(),
            wider,
            counts: carried(&mut w.tally),
        }
    }
}

/// The larger of two ratios.
fn coarser(a: Ratio, b: Ratio) -> Ratio {
    let cross = |x: Ratio, y: Ratio| u128::from(x.num()) * u128::from(y.den());
    match cross(a, b) >= cross(b, a) {
        true => a,
        false => b,
    }
}

impl Recording {
    /// The pairs whose edges both lie in axis ticks `span` (`PairReader`). It blocks while it reads
    /// both channels there, so call it from a worker or a query thread, never a frame.
    pub fn pairs(
        &self,
        ends: [PairEnd; 2],
        span: Range<i64>,
        cancel: &AtomicBool,
    ) -> Result<Pairs, Error> {
        let mut reader = PairReader::new(self, ends, span, cancel)?;
        reader.read(self, i64::MAX, cancel)?;
        Ok(reader.pairs())
    }
}
