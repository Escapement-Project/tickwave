//! The levels an analog channel keeps, how long it's at each, and its bursts above the lower ones.
//!
//! Each of three passes needs what the one before found: the range of the values, then how many samples
//! there are of each value, then where the channel goes from one side of a step to the other.

use std::ops::Range;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_view::cursor::{AnalogCursor, Seen};
use escapement_tickwave_view::format::model::{Exact, Sample};
use escapement_tickwave_view::{Error, Recording, Resolution};

use crate::lengths::{Bucket, Class, Lengths, quantile};
use crate::pieces::BATCH;
use crate::stretches::alike;

/// A value held by no more of the samples than this is on the way from one level to another.
const PASSING: f64 = 2e-4;
/// The share of the samples it takes to make a level, and the share all levels have together.
const LEVEL: f64 = 1e-3;
const LEVELS: f64 = 0.25;
/// How many kinds of burst are told apart, and how many changes of the level between them.
const KINDS: usize = 32;

/// What an analog channel does. Values are in the channel's unit, and places in the recording's ticks.
#[derive(Clone, Debug, PartialEq)]
pub struct Levels {
    /// How many samples were read.
    pub samples: u64,
    /// The levels it keeps, the lowest first. Values it only sweeps over are in none.
    pub kept: Vec<Level>,
    pub bursts: Option<Bursts>,
}

/// A level a channel keeps: four fifths of its samples lie within a quarter of each other.
#[derive(Clone, Debug, PartialEq)]
pub struct Level {
    pub least: f64,
    pub most: f64,
    pub median: f64,
    pub samples: u64,
    /// How much of the channel's sum it makes up, of 1, where no sample is below zero.
    pub of_sum: Option<f64>,
}

/// The times a channel goes over the widest step between its values.
#[derive(Clone, Debug, PartialEq)]
pub struct Bursts {
    /// A value in the middle of that step.
    pub over: f64,
    pub count: u64,
    /// Each kind of burst, in the order of their first ones, 32 at most.
    pub kinds: Vec<Burst>,
    /// How many bursts are like none of `kinds`.
    pub others: u64,
    /// The level between bursts, and each change of it by a tenth or more. Empty where it changes more
    /// than 32 times.
    pub between: Vec<Between>,
}

/// Bursts alike: about as long, and about as high on average, to 5 %.
#[derive(Clone, Debug, PartialEq)]
pub struct Burst {
    pub count: u64,
    /// The first one, its samples, and their mean.
    pub first: Range<i64>,
    pub samples: u64,
    pub mean: f64,
    /// Whether both ends of each were seen.
    pub whole: bool,
}

/// The level between one burst and the next.
#[derive(Clone, Debug, PartialEq)]
pub struct Between {
    /// The median from `from` to the first burst after it.
    pub level: f64,
    pub from: i64,
    /// How many times in a row the channel comes back to it.
    pub count: u64,
}

/// Values as whole numbers, for [`Lengths`] to keep, and how two of them compare.
#[derive(Clone, Copy)]
struct Scale {
    zero: f64,
    per: f64,
    range: f64,
    /// Values are compared by their ratio, else by their difference over the whole range.
    ratio: bool,
}

impl Scale {
    /// A scale for `samples` values from `least` to `most`, on which their sum fits an i64.
    fn new(least: f64, most: f64, samples: u64) -> Option<Self> {
        let ratio = least > 0.0;
        // By its difference from the lowest, a value there would have needlessly fine buckets.
        let zero = if ratio {
            0.0
        } else {
            least - (most - least) / 8.0
        };
        let range = most - zero;
        let steps = (2f64.powi(62) / samples.max(1) as f64).min(2f64.powi(50));
        let per = steps / range;
        (range > 0.0 && range.is_finite()).then_some(Self {
            // A whole number of steps from 0, which then reads back as 0.
            zero: (zero * per).round() / per,
            per,
            range,
            ratio,
        })
    }

    #[inline]
    fn whole(&self, value: f64) -> i64 {
        ((value - self.zero) * self.per).round() as i64
    }

    fn value(&self, whole: f64) -> f64 {
        self.zero + whole / self.per
    }

    /// How far above `a` the higher value `b` is, of 1.
    fn step(&self, a: f64, b: f64) -> f64 {
        let base = if self.ratio { a } else { self.range };
        (b - a) / base.max(f64::MIN_POSITIVE)
    }
}

/// Neighbouring values, on their scale.
struct Group {
    least: f64,
    most: f64,
    /// All but the lowest and the highest tenth.
    middle: (f64, f64),
    all: Class,
}

/// The values that more than a few samples have, in groups with a step between them.
fn groups(scale: &Scale, buckets: &[Bucket], samples: u64) -> Vec<Group> {
    let few = PASSING * samples as f64;
    let held: Vec<Bucket> = buckets
        .iter()
        .filter(|b| b.count as f64 > few)
        .copied()
        .collect();
    let value = |whole: i64| scale.value(whole as f64);
    let one = |b: &[Bucket]| {
        let all = Class::of(b);
        Group {
            least: value(all.least),
            most: value(all.most),
            middle: (scale.value(quantile(b, 0.1)), scale.value(quantile(b, 0.9))),
            all,
        }
    };
    held.chunk_by(|a, b| scale.step(value(a.most), value(b.least)) <= 0.04)
        .map(one)
        .collect()
}

/// Analog channel `channel`'s levels and bursts over axis ticks `span`, or None where it keeps no level.
pub fn levels(
    rec: &Recording,
    channel: usize,
    span: &Range<i64>,
    cancel: &AtomicBool,
) -> Result<Option<Levels>, Error> {
    let range = rec.channel_statistics(channel, span.clone(), cancel)?;
    let (Some(least), Some(most)) = (range.min, range.max) else {
        return Ok(None);
    };
    let Some(scale) = Scale::new(least, most, range.samples) else {
        return Ok(None);
    };
    let mut values = Lengths::default();
    samples(rec, channel, span, cancel, |at, value| {
        if let Some(v) = value {
            values.add(scale.whole(v), at);
        }
    })?;
    let buckets = values.sorted();
    let count: u64 = buckets.iter().map(|b| b.count).sum();
    // By their ratios first. Noise around zero has no level by that, and may by differences.
    let by_range = Scale {
        ratio: false,
        ..scale
    };
    let sum_of = |total: i64, count: u64| total as f64 / scale.per + scale.zero * count as f64;
    let sum: f64 = buckets.iter().map(|b| sum_of(b.total, b.count)).sum();
    for scale in [scale, by_range] {
        let groups = groups(&scale, &buckets, count);
        let kept: Vec<Level> = groups
            .iter()
            .filter(|g| g.all.count as f64 >= LEVEL * count as f64)
            .filter(|g| scale.step(g.middle.0, g.middle.1) <= 0.25)
            .map(|g| Level {
                least: g.least,
                most: g.most,
                median: scale.value(g.all.median),
                samples: g.all.count,
                of_sum: (least >= 0.0 && sum > 0.0)
                    .then(|| (sum_of(g.all.total, g.all.count) / sum).max(0.0)),
            })
            .collect();
        let held: u64 = kept.iter().map(|l| l.samples).sum();
        if kept.is_empty() || (held as f64) < LEVELS * count as f64 {
            continue;
        }
        let bursts = match step_of(&scale, &groups) {
            Some(over) => bursts(rec, channel, span, cancel, &scale, over)?,
            None => None,
        };
        return Ok(Some(Levels {
            samples: count,
            kept,
            bursts,
        }));
    }
    Ok(None)
}

/// The middle of the widest step from one group to the next, where it's a quarter at least.
fn step_of(scale: &Scale, groups: &[Group]) -> Option<f64> {
    let steps = groups.windows(2).map(|w| (w[0].most, w[1].least));
    let (a, b) = steps.max_by(|x, y| scale.step(x.0, x.1).total_cmp(&scale.step(y.0, y.1)))?;
    let middle = match scale.ratio {
        true => (a * b).sqrt(),
        false => (a + b) / 2.0,
    };
    (scale.step(a, b) >= 0.25).then_some(middle)
}

/// Each sample's axis tick and value, and None where samples are missing before the next, in order.
fn samples(
    rec: &Recording,
    channel: usize,
    span: &Range<i64>,
    cancel: &AtomicBool,
    mut each: impl FnMut(i64, Option<f64>),
) -> Result<(), Error> {
    let f = |e: Exact| e.num() as f64 / e.den() as f64;
    let (scale, offset) = match rec.channels()[channel].resolution {
        Some(Resolution::Code { scale, offset }) => (f(scale), f(offset)),
        _ => (1.0, 0.0),
    };
    let mut cursor = AnalogCursor::seek(rec, channel, span.start, cancel)?;
    let mut batch = Vec::new();
    loop {
        batch.clear();
        let read = cursor.next(rec, span.end, &BATCH, cancel, &mut batch)?;
        for seen in &batch {
            let value = match seen {
                Seen::Sample(s) => match s.value {
                    Sample::F32(v) => f64::from(v),
                    Sample::F64(v) => v,
                    Sample::U64(code) => code as f64 * scale + offset,
                    Sample::I64(code) => code as f64 * scale + offset,
                },
                _ => f64::NAN,
            };
            each(seen.axis(), value.is_finite().then_some(value));
        }
        if read.taken == 0 || read.reached >= span.end {
            return Ok(());
        }
    }
}

/// The samples since the channel last went over the step, or under it.
struct Run {
    over: bool,
    from: i64,
    samples: u64,
    sum: f64,
    /// Whether it began with the step, not with the first sample there is.
    begun: bool,
}

struct Cutter<'a> {
    scale: &'a Scale,
    run: Option<Run>,
    /// The values in the run, where it's under the step.
    values: Lengths,
    found: Bursts,
    changes: usize,
}

fn bursts(
    rec: &Recording,
    channel: usize,
    span: &Range<i64>,
    cancel: &AtomicBool,
    scale: &Scale,
    over: f64,
) -> Result<Option<Bursts>, Error> {
    let mut cutter = Cutter {
        scale,
        run: None,
        values: Lengths::default(),
        found: Bursts {
            over,
            count: 0,
            kinds: Vec::new(),
            others: 0,
            between: Vec::new(),
        },
        changes: 0,
    };
    let mut last = span.start;
    samples(rec, channel, span, cancel, |at, value| {
        cutter.add(at, value);
        last = at;
    })?;
    cutter.close(last, false);
    let mut found = cutter.found;
    if cutter.changes > KINDS {
        found.between.clear();
    }
    Ok((found.count >= 2).then_some(found))
}

impl Cutter<'_> {
    #[inline]
    fn add(&mut self, at: i64, value: Option<f64>) {
        let Some(value) = value else {
            self.close(at, false);
            return;
        };
        let over = value > self.found.over;
        let mut begun = false;
        if self.run.as_ref().is_some_and(|r| r.over != over) {
            self.close(at, true);
            begun = true;
        }
        let run = self.run.get_or_insert(Run {
            over,
            from: at,
            samples: 0,
            sum: 0.0,
            begun,
        });
        run.samples += 1;
        run.sum += value;
        if !over {
            self.values.add(self.scale.whole(value), at);
        }
    }

    /// Ends the run at `to`, with the step if `ended`.
    fn close(&mut self, to: i64, ended: bool) {
        let Some(run) = self.run.take() else {
            return;
        };
        if run.over {
            self.burst(&run, to, run.begun && ended);
        } else {
            let level = self.scale.value(quantile(&self.values.sorted(), 0.5));
            self.values.clear();
            self.between(run.from, level);
        }
    }

    fn burst(&mut self, run: &Run, to: i64, whole: bool) {
        self.found.count += 1;
        let mean = run.sum / run.samples as f64;
        let like = |b: &&mut Burst| {
            b.whole == whole
                && alike(b.samples as f64, run.samples as f64, 0.05)
                && alike(b.mean, mean, 0.05)
        };
        if let Some(kind) = self.found.kinds.iter_mut().find(like) {
            kind.count += 1;
        } else if self.found.kinds.len() < KINDS {
            self.found.kinds.push(Burst {
                count: 1,
                first: run.from..to,
                samples: run.samples,
                mean,
                whole,
            });
        } else {
            self.found.others += 1;
        }
    }

    fn between(&mut self, from: i64, level: f64) {
        if let Some(last) = self.found.between.last_mut()
            && self
                .scale
                .step(last.level.min(level), last.level.max(level))
                <= 0.1
        {
            last.count += 1;
            return;
        }
        self.changes += 1;
        if self.changes <= KINDS {
            self.found.between.push(Between {
                level,
                from,
                count: 1,
            });
        }
    }
}
