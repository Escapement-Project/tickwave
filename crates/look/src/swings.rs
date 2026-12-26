//! An analog channel's rises and falls from one value to another, and how long each takes. One that
//! turns back before it's there is neither, and is counted apart with how far it got.

use std::ops::Range;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_view::spans::Tick;
use escapement_tickwave_view::{Error, Recording};

use crate::edges::Unseen;
use crate::lengths::Lengths;
use crate::levels::samples;

/// How often a channel goes from a low value to a high one, or back. A length is from the last sample at
/// or past the one to the first at or past the other, in the channel's source's ticks.
#[derive(Clone, Debug)]
pub struct Swings {
    pub rises: Lengths,
    pub falls: Lengths,
    /// Those that left the low value and came back to it, and never reached the high one.
    pub low_and_back: Back,
    pub high_and_back: Back,
    /// How many were under way at the span's start or its end.
    pub open: u64,
    /// How many have lost samples in them.
    pub across: u64,
    pub samples: u64,
    /// The least value and the greatest.
    pub range: Option<[f64; 2]>,
    pub unseen: Unseen,
    /// From one sample to the next, in the source's ticks.
    pub step: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Back {
    pub lengths: Lengths,
    /// The farthest value any of them got to, and where it first did, in the recording's ticks.
    pub farthest: Option<(f64, i64)>,
}

struct Walk {
    low: f32,
    high: f32,
    found: Swings,
    /// Whether the last sample at or past one of the values was at the high one, and its place.
    at: Option<(bool, Tick)>,
    /// How far it got from there since.
    away: Option<(f64, i64)>,
    /// Whether samples were lost since.
    lost: bool,
}

impl Walk {
    #[inline]
    fn sample(&mut self, tick: Tick, value: f64) {
        self.found.samples += 1;
        let [least, most] = self.found.range.get_or_insert([value; 2]);
        (*least, *most) = (least.min(value), most.max(value));
        // A sample of 2.8 V may be held as 2.7999999, and is at 2.8 V all the same.
        let single = value as f32;
        let high = single >= self.high;
        if high || single <= self.low {
            self.reached(high, tick);
            return;
        }
        let farther = match (self.at, self.away) {
            (_, None) => true,
            (Some((true, _)), Some((so_far, _))) => value < so_far,
            (_, Some((so_far, _))) => value > so_far,
        };
        if farther {
            self.away = Some((value, tick.axis));
        }
    }

    #[inline]
    fn reached(&mut self, high: bool, tick: Tick) {
        let (at, away) = (self.at.replace((high, tick)), self.away.take());
        let lost = std::mem::take(&mut self.lost);
        let found = &mut self.found;
        let Some((was_high, from)) = at else {
            found.open += u64::from(away.is_some());
            return;
        };
        if was_high == high && away.is_none() {
            return;
        }
        if lost {
            found.across += 1;
            return;
        }
        let long = tick.source.saturating_sub(from.source);
        match (was_high, high) {
            (false, true) => found.rises.add(long, from.axis),
            (true, false) => found.falls.add(long, from.axis),
            (false, false) => found.low_and_back.add(long, from.axis, away, false),
            (true, true) => found.high_and_back.add(long, from.axis, away, true),
        }
    }

    fn finish(mut self, unseen: Unseen) -> Swings {
        if self.away.is_some() {
            match self.lost {
                true => self.found.across += 1,
                false => self.found.open += 1,
            }
        }
        self.found.unseen = unseen;
        self.found
    }
}

impl Back {
    fn add(&mut self, long: i64, at: i64, got: Option<(f64, i64)>, down: bool) {
        self.lengths.add(long, at);
        let farther = |a: f64, b: f64| if down { a < b } else { a > b };
        if let Some(got) = got
            && self.farthest.is_none_or(|so_far| farther(got.0, so_far.0))
        {
            self.farthest = Some(got);
        }
    }
}

/// How analog channel `channel` goes between the values `low` and `high`, in its unit, over axis ticks
/// `span`. Values are compared as single-precision numbers.
pub fn swings(
    rec: &Recording,
    channel: usize,
    [low, high]: [f64; 2],
    span: &Range<i64>,
    cancel: &AtomicBool,
) -> Result<Swings, Error> {
    let grid = rec.runs(channel)?.grid;
    let mut walk = Walk {
        low: low as f32,
        high: high as f32,
        found: Swings {
            rises: Lengths::default(),
            falls: Lengths::default(),
            low_and_back: Back::default(),
            high_and_back: Back::default(),
            open: 0,
            across: 0,
            samples: 0,
            range: None,
            unseen: Unseen::default(),
            step: grid.step() as f64 / grid.d() as f64,
        },
        at: None,
        away: None,
        lost: false,
    };
    let unseen = samples(rec, channel, span, cancel, |tick, value| match value {
        Some(value) => walk.sample(tick, value),
        None => walk.lost = true,
    })?;
    Ok(walk.finish(unseen))
}
