//! The digital trace that two levels give of an analog channel, for the columns of a grid.
//!
//! Where a column holds a sample or none, or the overview has no bucket as narrow as a column, it's drawn
//! from the samples and is exact. Else it's drawn from the buckets the analog trace is drawn from. Every
//! bucket has the least and the greatest value of its samples, which say of the level:
//!
//! - neither reaches a level: it stays as it was;
//! - one level is reached: it's that one after the bucket, by one edge if it was the other before;
//! - both are: it has one edge at least, and what it's after the bucket is in the samples alone.

use std::iter;
use std::ops::Range;

use escapement_tickwave_view::Error;
use escapement_tickwave_view::columns::{
    DigitalColumns, DigitalOverview, Grid, State, digital_from_overview,
};
use escapement_tickwave_view::spans::known_spans;

use crate::crossings::{Buckets, Crossing, Crossings, ended};

/// A bucket's duty at the low level, at both, at the high one and at none that is known.
const LOW: u8 = 0;
const BOTH: u8 = 7;
const HIGH: u8 = 14;
const NONE: u8 = 15;

/// A digital trace over the columns of a grid.
#[derive(Clone, Debug, PartialEq)]
pub struct Trace {
    /// What each column shows. From buckets, no edge is drawn that isn't there:
    ///
    /// - `Low` and `High` have no edge, but that the first sample to reach a level may turn it to this
    ///   one where the column before is `Busy`, or a run of samples starts in the bucket or the one before;
    /// - `Busy` has the level change in a bucket that lies in it, at least in part;
    /// - `edges` are as many as there are for sure, and `high` takes a bucket with an edge as half high.
    pub columns: DigitalColumns,
    /// The level it comes in with: None where it isn't known just before the grid.
    pub before: Option<bool>,
    /// Where in the channel's data the level isn't known, in axis ticks: no sample has reached either
    /// since its start, a pause or a loss. From buckets, to the start of the one it's known in.
    pub unknown: Vec<Range<i64>>,
}

impl Crossings<'_> {
    /// The trace over `grid`'s columns.
    pub fn trace(&self, grid: &Grid) -> Result<Trace, Error> {
        let end = grid.x0 + grid.count as f64 * grid.per;
        let span = (grid.x0.ceil() as i64).max(self.data.0)..(end.ceil() as i64).min(self.data.1);
        if span.is_empty() || self.index(span.end) - self.index(span.start) <= grid.count as u64 {
            return Trace::from_samples(self, grid, &span);
        }
        match self.buckets(span.clone(), grid.per)? {
            Some(buckets) => Trace::from_buckets(self, grid, &span, &buckets),
            None => Trace::from_samples(self, grid, &span),
        }
    }
}

impl Trace {
    fn from_samples(of: &Crossings<'_>, grid: &Grid, span: &Range<i64>) -> Result<Self, Error> {
        let mut columns = Exact::new(grid);
        let (mut before, mut unknown) = (None, Vec::new());
        // The level since the last place that said something of it.
        let (mut from, mut level) = (span.start, None);
        let mut until = |columns: &mut Exact, tick: i64, next: Option<bool>| {
            match level {
                Some(high) => columns.flat(from..tick, high),
                None => adds(&mut unknown, from..tick),
            }
            (from, level) = (tick, next);
        };
        of.each(span, &mut |c| {
            let (tick, next) = match c {
                Crossing::Edge(e) => (e.tick, Some(e.high)),
                Crossing::Known { tick, high } => (tick, Some(high)),
                Crossing::Unknown { tick } => (tick, None),
            };
            before.get_or_insert(next);
            until(&mut columns, tick, next);
            if let Crossing::Edge(e) = c {
                columns.edge(e.tick, e.high);
            }
            Ok(())
        })?;
        until(&mut columns, span.end, None);
        Ok(Self {
            columns: columns.columns,
            before: before.flatten(),
            unknown,
        })
    }

    fn from_buckets(
        of: &Crossings<'_>,
        grid: &Grid,
        span: &Range<i64>,
        buckets: &Buckets,
    ) -> Result<Self, Error> {
        let (density, mut duty) = levels(of, grid, buckets)?;
        let known = known_spans(&of.rec.known(of.channel)?, span.start, span.end);
        let bucket = |tick: i64| (tick - buckets.start) as u64 as f64 / buckets.wide as f64;
        let mut gaps = Vec::new();
        let mut from = span.start;
        // The last bucket ends past the grid, and lies in a gap that goes on there.
        let end = buckets.ticks(duty.len()).start;
        for known in known.into_iter().chain(iter::once(end..end)) {
            let inside = bucket(from).ceil() as usize..bucket(known.start).floor() as usize;
            if let Some(duty) = duty.get_mut(inside) {
                duty.fill(NONE);
            }
            gaps.push(from..known.start.min(span.end));
            from = known.end;
        }
        let mut unknown = Vec::new();
        let none = (0..duty.len()).filter(|&k| duty[k] == NONE);
        let none = none.map(|k| buckets.ticks(k));
        let mut none = (none.map(|t| t.start.max(span.start)..t.end.min(span.end))).peekable();
        for gap in gaps {
            while let Some(ticks) = none.next_if(|t| t.start < gap.start) {
                adds(&mut unknown, ticks);
            }
            adds(&mut unknown, gap);
        }
        none.for_each(|ticks| adds(&mut unknown, ticks));
        let overview = DigitalOverview {
            bucket: buckets.wide,
            start: buckets.start,
            density: &density,
            duty: &duty,
        };
        Ok(Self {
            columns: digital_from_overview(grid, &overview, span.start as f64, span.end as f64),
            before: of.comes_in(span.start)?,
            unknown,
        })
    }
}

/// Adds `next` to `spans`, none of which starts past it: to the last one, where they touch.
fn adds(spans: &mut Vec<Range<i64>>, next: Range<i64>) {
    match spans.last_mut() {
        _ if next.is_empty() => {}
        Some(last) if next.start <= last.end => last.end = last.end.max(next.end),
        _ => spans.push(next),
    }
}

/// Each bucket's density and duty, as a digital channel's overview has them: a density of one edge
/// where there's one at least.
fn levels(of: &Crossings<'_>, grid: &Grid, buckets: &Buckets) -> Result<(Vec<u8>, Vec<u8>), Error> {
    let count = buckets.reach.len();
    let (mut density, mut duty) = (vec![0; count], vec![NONE; count]);
    let breaks = of.runs.breaks;
    let mut run = of.starts(buckets.start);
    // The bucket that the next run starts in.
    let starts_in = |run: usize| match run < breaks.len() {
        true => ((of.runs.break_tick(run) - buckets.start) / buckets.wide) as usize,
        false => usize::MAX,
    };
    let mut read = Ok(());
    let mut level = of.comes_in(buckets.start)?;
    // The bucket that the level after it is in the samples of, where nothing said it since.
    let mut unsure: Option<usize> = None;
    let mut k = 0;
    while k < count {
        let from = run.checked_sub(1).map_or(0, |r| breaks[r].index);
        // Whether time of a run before the last that starts in it lies in it too.
        let mut mixed = false;
        if starts_in(run) == k {
            let start = buckets.ticks(k).start;
            let reaches_in = |run: usize| ended(&of.runs, breaks[run]) > start;
            if !reaches_in(run) {
                (level, unsure) = (None, None);
            }
            while starts_in(run) == k {
                run += 1;
            }
            mixed = reaches_in(run - 1);
        }
        let next = match buckets.reach[k] {
            [false, false] => {
                let still = |&m: &usize| buckets.reach[m] == [false; 2] && starts_in(run) != m;
                let to = match mixed {
                    true => k + 1,
                    false => (k + 1..count).find(|m| !still(m)).unwrap_or(count),
                };
                let mut now = level_of(level);
                if let Some(after) = unsure {
                    let column = |k: usize| {
                        let ticks = buckets.ticks(k);
                        grid.columns_meeting(ticks.start, ticks.end).end
                    };
                    // A column that the level changes in is busy whatever it is here.
                    if duty[after] == BOTH && column(to - 1) == column(after) {
                        now = BOTH;
                    } else {
                        let some = of.index(buckets.ticks(after).start).max(from)
                            ..of.index(buckets.ticks(k).start);
                        match of.settled(some, buckets.wide as f64 / 2.0) {
                            Ok(settled) => (level, unsure) = (settled, None),
                            // The others are asked for too, so that what isn't here is known at once.
                            Err(e) => read = read.and(Err(e)),
                        }
                        now = level_of(level);
                    }
                }
                duty[k..to].fill(now);
                if mixed {
                    (level, unsure) = (None, None);
                }
                k = to;
                continue;
            }
            [true, true] => None,
            [_, high] => Some(high),
        };
        let turns = match next {
            Some(high) => unsure.is_none() && level == Some(!high),
            None => true,
        };
        density[k] = u8::from(turns && !mixed);
        duty[k] = if turns { BOTH } else { level_of(next) };
        (level, unsure) = match mixed {
            true => (None, Some(k)),
            false => (next, next.is_none().then_some(k)),
        };
        k += 1;
    }
    read.map(|()| (density, duty))
}

fn level_of(level: Option<bool>) -> u8 {
    match level {
        Some(false) => LOW,
        Some(true) => HIGH,
        None => NONE,
    }
}

/// Columns drawn from the samples, whose places come in order.
struct Exact<'a> {
    grid: &'a Grid,
    columns: DigitalColumns,
    /// The column it's at.
    k: usize,
}

impl<'a> Exact<'a> {
    fn new(grid: &'a Grid) -> Self {
        let zeros = || vec![0.0; grid.count];
        let columns = DigitalColumns {
            state: vec![State::None; grid.count],
            at: zeros(),
            edges: zeros(),
            high: zeros(),
            known: zeros(),
        };
        Self {
            grid,
            columns,
            k: 0,
        }
    }

    fn start(&self, k: usize) -> f64 {
        self.grid.x0 + k as f64 * self.grid.per
    }

    /// Goes to the column that has `tick`, which lies in the grid.
    fn to(&mut self, tick: i64) {
        while self.k + 1 < self.grid.count && self.start(self.k + 1) <= tick as f64 {
            self.k += 1;
        }
    }

    /// The level is `high` over `ticks`, which lie in the grid.
    fn flat(&mut self, ticks: Range<i64>, high: bool) {
        if ticks.is_empty() {
            return;
        }
        let (mut from, to) = (ticks.start as f64, ticks.end as f64);
        self.to(ticks.start);
        loop {
            let (k, end) = (self.k, self.start(self.k + 1));
            let known = end.min(to) - from;
            let columns = &mut self.columns;
            columns.known[k] += known;
            columns.high[k] += if high { known } else { 0.0 };
            columns.state[k] = match (columns.state[k], high) {
                (State::None, true) => State::High,
                (State::None, false) => State::Low,
                (s @ (State::High | State::Rise), true) => s,
                (s @ (State::Low | State::Fall), false) => s,
                _ => State::Busy,
            };
            if columns.state[k] == State::Busy {
                columns.at[k] = 0.0;
            }
            if end >= to || k + 1 >= self.grid.count {
                return;
            }
            (self.k, from) = (k + 1, end);
        }
    }

    /// The level turns to `high` at `tick`, which lies in the grid.
    fn edge(&mut self, tick: i64, high: bool) {
        self.to(tick);
        let k = self.k;
        let at = (tick as f64 - self.start(k)) / self.grid.per;
        let columns = &mut self.columns;
        columns.edges[k] += 1.0;
        (columns.state[k], columns.at[k]) = match (columns.state[k], high) {
            (State::None | State::Low, true) => (State::Rise, at),
            (State::None | State::High, false) => (State::Fall, at),
            _ => (State::Busy, 0.0),
        };
    }
}
