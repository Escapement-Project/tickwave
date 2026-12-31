//! The digital channel that two levels give of an analog one, read from the recording as it's asked for.
//! An overview's bucket says whether the samples in it reach either level, so only those that may
//! turn it are read.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use escapement_tickwave_view::format::model::Break;
use escapement_tickwave_view::runs::{Runs, index_at_or_after, place_after, sample_holding};
use escapement_tickwave_view::{Error, Overview, Recording};

use crate::thresholds::{Level, Thresholds, Turn, time_ends};

/// How many samples a read takes whole before it asks an overview which of them matter.
const FEW: u64 = 1 << 16;
/// The most samples a bucket holds, on average, where buckets pick the samples to read.
const A_BUCKET: f64 = 256.0;
/// The most samples a look back reads at once.
const TAIL: u64 = 1 << 14;
/// The most values that `Tails` holds.
const TAILS: usize = 1 << 18;

/// What the look backs in a recording found, for others at other levels: with it kept from one trace to
/// the next, levels are dragged without reading the samples again.
#[derive(Default)]
pub struct Tails(Mutex<Found>);

#[derive(Default)]
struct Found {
    /// By the channel and the samples.
    tails: HashMap<(usize, Range<u64>), Vec<f64>>,
    values: usize,
}

/// An analog channel, stored or worked out from others, between two levels.
#[derive(Clone, Copy)]
pub struct Crossings<'a> {
    pub(crate) rec: &'a Recording,
    pub(crate) channel: usize,
    pub(crate) at: Thresholds,
    pub(crate) cancel: &'a AtomicBool,
    tails: &'a Tails,
    pub(crate) runs: Runs<'a>,
    /// Where the channel's data lies, in axis ticks.
    pub(crate) data: (i64, i64),
}

/// A place where the level changes, starts being known or stops. Ticks are the recording's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Crossing {
    Edge(Edge),
    Known { tick: i64, high: bool },
    Unknown { tick: i64 },
}

/// An edge, and the sample that makes it: the first to reach the other level.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    pub tick: i64,
    pub value: f64,
    /// The level it goes to.
    pub high: bool,
}

/// Buckets of an analog channel's overview.
pub(crate) struct Buckets {
    /// The first's start and how many ticks each has, in axis ticks.
    pub start: i64,
    pub wide: i64,
    /// Whether samples in each set the low level, and the high one.
    pub reach: Vec<[bool; 2]>,
}

impl Buckets {
    pub fn ticks(&self, k: usize) -> Range<i64> {
        let start = self
            .start
            .saturating_add(self.wide.saturating_mul(k as i64));
        start..start.saturating_add(self.wide)
    }
}

/// The axis tick where the time of the samples before `next` ends.
pub(crate) fn ended(runs: &Runs<'_>, next: Break) -> i64 {
    let after = place_after(runs, next.index.saturating_sub(1));
    after.min(runs.at(runs.grid.start(next)))
}

/// The level along a span's samples, and the runs they're in.
struct Walk<'a> {
    runs: Runs<'a>,
    level: Level,
    /// Those to come.
    breaks: &'a [Break],
    /// The axis tick where the span starts, or the time of the last run since that ended at a known
    /// level did.
    ended: i64,
    /// The level given last.
    given: Option<bool>,
}

impl Walk<'_> {
    /// Whether sample `i`, of `x`, says nothing.
    #[inline]
    fn stays(&self, i: u64, x: f64) -> bool {
        self.breaks.first().is_none_or(|b| i < b.index) && self.level.stays(x)
    }

    /// Ends the runs that end before sample `i`.
    fn passes(&mut self, i: u64) {
        while let Some((next, rest)) = self.breaks.split_first()
            && next.index <= i
        {
            let Runs {
                grid,
                first,
                breaks,
                ..
            } = self.runs;
            self.level.stops(|| {
                self.ended = ended(&self.runs, *next).max(self.ended);
                let run = grid.run_of(first, breaks, next.index - 1);
                time_ends(grid, run, next.index, grid.start(*next))
            });
            self.breaks = rest;
        }
    }

    /// Takes sample `i`, of `x`, and gives `f` what it says.
    // Apart from the samples that say nothing, or its frame is set up for each of them.
    #[inline(never)]
    fn takes(
        &mut self,
        i: u64,
        x: f64,
        f: &mut dyn FnMut(Crossing) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.passes(i);
        let (high, turn) = match self.level.reads(x, || self.runs.source_tick(i)) {
            Some((high, _, turn)) => (high, Some(turn)),
            // As it was in the run before, which ended in this tick, before the span.
            None => match self.level.now() {
                Some(high) if self.given.is_none() => (high, None),
                _ => return Ok(()),
            },
        };
        if let (Some(Turn::Known { .. }), Some(_)) = (turn, self.given) {
            f(Crossing::Unknown { tick: self.ended })?;
        }
        self.given = Some(high);
        let tick = self.runs.tick(i);
        f(match turn {
            Some(Turn::Edge) => Crossing::Edge(Edge {
                tick,
                value: x,
                high,
            }),
            _ => Crossing::Known { tick, high },
        })
    }
}

impl<'a> Crossings<'a> {
    pub fn new(
        rec: &'a Recording,
        channel: usize,
        at: Thresholds,
        tails: &'a Tails,
        cancel: &'a AtomicBool,
    ) -> Result<Self, Error> {
        let runs = rec.runs(channel)?;
        let known = rec.known(channel)?;
        Ok(Self {
            rec,
            channel,
            at,
            cancel,
            tails,
            runs,
            data: (known.start(), known.end()),
        })
    }

    /// The edge nearest `tick`, no more than `within` ticks from it.
    pub fn nearest(&self, tick: i64, within: i64) -> Result<Option<Edge>, Error> {
        let mut nearest: Option<Edge> = None;
        let away = |e: &Edge| e.tick.abs_diff(tick);
        let span = tick.saturating_sub(within)..tick.saturating_add(within).saturating_add(1);
        self.each(&span, &mut |c| {
            if let Crossing::Edge(e) = c
                && nearest.is_none_or(|n| away(&e) < away(&n))
            {
                nearest = Some(e);
            }
            Ok(())
        })?;
        Ok(nearest)
    }

    /// How many edges samples `of` make: those of stretches side by side add up to the whole's. Samples that
    /// share a tick go with the first of them.
    pub fn count(&self, of: Range<u64>) -> Result<u64, Error> {
        let tick = |i| match i < self.runs.count {
            true => self.runs.tick(i),
            false => i64::MAX,
        };
        let mut edges = 0;
        self.each(&(tick(of.start)..tick(of.end)), &mut |c| {
            edges += u64::from(matches!(c, Crossing::Edge(_)));
            Ok(())
        })?;
        Ok(edges)
    }

    /// Gives `f` the level that `span` starts at, before an edge at its very start, and then each place
    /// in it that says something of the level, in order. Ends with the channel's data, where the level
    /// stops being known, and at `f`'s first error.
    pub fn each(
        &self,
        span: &Range<i64>,
        f: &mut dyn FnMut(Crossing) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let start = span.start.max(self.data.0);
        let of = self.index(start)..self.index(span.end);
        // The last samples can lie at the very end of the data.
        if start >= span.end || start >= self.data.1 && of.is_empty() {
            return Ok(());
        }
        let before = self.before(of.start)?;
        let given = before.filter(|_| self.holds(start.saturating_sub(1)));
        f(match given {
            Some(high) => Crossing::Known { tick: start, high },
            None => Crossing::Unknown { tick: start },
        })?;
        let first = (self.runs.breaks).partition_point(|b| b.index < of.start.max(1));
        let mut walk = Walk {
            runs: self.runs,
            level: Level::new(self.at, before, self.runs.source_tick(of.start)),
            breaks: &self.runs.breaks[first..],
            ended: start,
            given,
        };
        let mut read = Ok(());
        for some in self.turning(&of)? {
            let one = |i, x, _| match walk.stays(i, x) {
                true => Ok(()),
                false => walk.takes(i, x, f),
            };
            let samples =
                (self.rec).each_sample(self.channel, some.start, some.end, self.cancel, one);
            // The rest are asked for too, so that what isn't here is known at once.
            read = read.and(samples);
            if self.cancel.load(Ordering::Relaxed) {
                break;
            }
        }
        read?;
        walk.passes(of.end);
        let ended = match walk.level.now() {
            Some(_) => self.data.1,
            None => walk.ended,
        };
        if walk.given.is_some() && ended < span.end {
            f(Crossing::Unknown { tick: ended })?;
        }
        Ok(())
    }

    /// Of samples `of`, those among which the level may turn.
    fn turning(&self, of: &Range<u64>) -> Result<Vec<Range<u64>>, Error> {
        if of.end - of.start <= FEW {
            return Ok(vec![of.clone()]);
        }
        let mut out: Vec<Range<u64>> = Vec::new();
        let mut read = Ok(());
        for from in (of.start..of.end).step_by(FEW as usize) {
            let some = from..of.end.min(from + FEW);
            let ticks = self.ticks(&some);
            let sample = (ticks.end - ticks.start) as f64 / (some.end - some.start) as f64;
            let buckets = match self.buckets(ticks, sample * A_BUCKET) {
                Ok(Some(buckets)) => buckets,
                Ok(None) => {
                    out.push(some);
                    continue;
                }
                Err(e) => {
                    read = read.and(Err(e));
                    continue;
                }
            };
            let mut runs = self.starts(buckets.start);
            // The level where all since the last one read leaves it, if that says it.
            let mut sure = None;
            for (k, reach) in buckets.reach.iter().enumerate() {
                let ticks = buckets.ticks(k);
                let mut starts = false;
                while runs < self.runs.breaks.len() && self.runs.break_tick(runs) < ticks.end {
                    (runs, starts) = (runs + 1, true);
                }
                let one = match reach {
                    [false, false] => {
                        sure = sure.filter(|_| !starts);
                        continue;
                    }
                    [low, high] => (low != high).then_some(*high),
                };
                if starts || one.is_none() || one != sure {
                    let some = self.index(ticks.start).max(some.start)
                        ..self.index(ticks.end).min(some.end);
                    match out.last_mut() {
                        Some(last) if last.end >= some.start => last.end = some.end,
                        _ => out.push(some),
                    }
                }
                sure = one.filter(|_| !starts);
            }
        }
        read.map(|()| out)
    }

    /// Whether a sample's time holds axis tick `tick`.
    fn holds(&self, tick: i64) -> bool {
        sample_holding(&self.runs, self.data.1, tick as f64).is_some()
    }

    /// The level at `tick` before any edge there: None where the channel isn't known just before it.
    pub fn comes_in(&self, tick: i64) -> Result<Option<bool>, Error> {
        match self.holds(tick.saturating_sub(1)) {
            true => self.before(self.index(tick)),
            false => Ok(None),
        }
    }

    /// The level after sample `i - 1`.
    fn before(&self, i: u64) -> Result<Option<bool>, Error> {
        let run = (self.runs.breaks).partition_point(|b| b.index < i);
        let from = run.checked_sub(1).map_or(0, |k| self.runs.breaks[k].index);
        self.settled(from..i, f64::INFINITY)
    }

    /// The level the last of samples `of` to reach one sets, which overview levels of `at_most` ticks a
    /// bucket lead to.
    pub(crate) fn settled(&self, of: Range<u64>, at_most: f64) -> Result<Option<bool>, Error> {
        let buckets = match of.end - of.start {
            ..=TAIL => None,
            _ => self.buckets(self.ticks(&of), at_most)?,
        };
        let Some(buckets) = buckets else {
            let (mut level, mut to) = (None, of.end);
            while level.is_none() && to > of.start {
                let from = to.saturating_sub(TAIL).max(of.start);
                level = self.last(from..to)?;
                to = from;
            }
            return Ok(level);
        };
        for (k, &[low, high]) in buckets.reach.iter().enumerate().rev() {
            if !low && !high {
                continue;
            }
            let ticks = buckets.ticks(k);
            let all = self.index(ticks.start)..self.index(ticks.end);
            let some = all.start.max(of.start)..all.end.min(of.end);
            if low != high && some == all {
                return Ok(Some(high));
            }
            let level = self.settled(some, buckets.wide as f64 / 2.0)?;
            if level.is_some() {
                return Ok(level);
            }
        }
        Ok(None)
    }

    /// The level the last of samples `of` to reach one sets.
    fn last(&self, of: Range<u64>) -> Result<Option<bool>, Error> {
        let reached = |tail: &Vec<f64>| tail.iter().find_map(|&x| self.at.reached(x));
        let found = || self.tails.0.lock().unwrap_or_else(PoisonError::into_inner);
        let key = (self.channel, of.clone());
        if let Some(tail) = found().tails.get(&key) {
            return Ok(reached(tail));
        }
        let mut tail = Vec::new();
        self.values(of, &mut |x| tail.push(x))?;
        // From the last, only those past all after them: whatever the levels, it's one of these.
        let (mut least, mut most) = (f64::INFINITY, f64::NEG_INFINITY);
        tail.reverse();
        tail.retain(|&x| {
            let past = x < least || x > most;
            (least, most) = (least.min(x), most.max(x));
            past
        });
        tail.shrink_to_fit();
        let level = reached(&tail);
        let mut found = found();
        if found.values > TAILS {
            *found = Found::default();
        }
        found.values += tail.len();
        found.tails.insert(key, tail);
        Ok(level)
    }

    /// Gives `f` the values of samples `of`, a call apiece.
    pub(crate) fn values(&self, of: Range<u64>, f: &mut dyn FnMut(f64)) -> Result<(), Error> {
        (self.rec).each_sample(self.channel, of.start, of.end, self.cancel, |_, x, _| {
            f(x);
            Ok(())
        })
    }

    /// The first sample of a bucket by whose end samples have reached both levels: None where none do.
    pub(crate) fn both_by(&self) -> Result<Option<u64>, Error> {
        let (mut span, mut at_most) = (self.data.0..self.data.1, f64::INFINITY);
        let (mut seen, mut found) = ([false; 2], None);
        while let Some(buckets) = self.buckets(span, at_most)? {
            let both = buckets.reach.iter().position(|reach| {
                let both = [seen[0] | reach[0], seen[1] | reach[1]];
                seen = if both == [true; 2] { seen } else { both };
                both == [true; 2]
            });
            let Some(k) = both else { break };
            span = buckets.ticks(k);
            at_most = buckets.wide as f64 / 2.0;
            found = Some(self.index(span.start));
        }
        Ok(found)
    }

    /// The buckets over axis ticks `span` of the coarsest level with `at_most` ticks in each: None where
    /// there's none.
    pub(crate) fn buckets(&self, span: Range<i64>, at_most: f64) -> Result<Option<Buckets>, Error> {
        let read = (self.rec).overview(self.channel, span, at_most, self.cancel)?;
        let Some(Overview::Analog {
            bucket,
            start,
            min,
            max,
            ..
        }) = read
        else {
            return Ok(None);
        };
        let reach = (min.iter().zip(&max)).map(|(&min, &max)| self.at.reach(min, max));
        Ok(Some(Buckets {
            start,
            wide: bucket,
            reach: reach.collect(),
        }))
    }

    /// The first sample at or after axis tick `tick`.
    pub(crate) fn index(&self, tick: i64) -> u64 {
        index_at_or_after(&self.runs, tick as f64)
    }

    /// The first break whose run starts at axis tick `tick` or later.
    pub(crate) fn starts(&self, tick: i64) -> usize {
        let runs = &self.runs;
        (runs.breaks).partition_point(|b| runs.at(runs.grid.start(*b)) < tick)
    }

    /// The axis ticks from the first of samples `of` to the last, which there must be.
    fn ticks(&self, of: &Range<u64>) -> Range<i64> {
        self.runs.tick(of.start)..self.runs.tick(of.end - 1).saturating_add(1)
    }
}
