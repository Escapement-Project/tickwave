//! The rule a digital channel is worked out from an analog one by: high from the first sample at or over
//! one level until one at or under another. It isn't known until a sample reaches either, nor again after
//! samples were lost or the capture paused.

use escapement_tickwave_view::format::model::{Break, Grid};

/// The two levels, `low` at most `high`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thresholds {
    pub low: f64,
    pub high: f64,
}

impl Thresholds {
    /// A third and two thirds of the way between the values a channel rests at.
    pub(crate) fn thirds([low, high]: [f64; 2]) -> Self {
        let third = (high - low) / 3.0;
        Self {
            low: low + third,
            high: high - third,
        }
    }

    /// The two to start on for a channel that rests at two values: a third and two thirds of the way
    /// between them, as round as they get where a scale tells values `apart`.
    pub fn between(rests: [f64; 2], apart: f64) -> Self {
        let Self { low, high } = Self::thirds(rests);
        let third = high - low;
        // A step at most half as wide as they lie apart keeps them apart.
        let apart = apart.min(third / 5.0);
        let place = apart.log10().floor().clamp(-300.0, 300.0) as i32;
        let ten = 10f64.powi(place.abs());
        // A whole number divided by a power of ten is the double its decimals read as.
        let scaled = |n: f64| if place < 0 { n / ten } else { n * ten };
        let nice = [1.0, 2.0, 5.0].into_iter().find(|&n| scaled(n) >= apart);
        let step = nice.unwrap_or(10.0);
        let round = |x: f64| scaled((x / scaled(step)).round() * step);
        Self {
            low: round(low),
            high: round(high),
        }
    }

    /// The level a sample of `x` sets: None between the two, and for a NaN.
    #[inline]
    pub fn reached(self, x: f64) -> Option<bool> {
        (x >= self.high || x <= self.low).then_some(x >= self.high)
    }

    /// Whether any of the samples whose least and greatest values are `min` and `max` sets the low
    /// level, and the high one.
    pub(crate) fn reach(self, min: f64, max: f64) -> [bool; 2] {
        // In this order, a bucket with no sample, from +∞ to −∞, reaches neither.
        [
            self.reached(min) == Some(false),
            self.reached(max) == Some(true),
        ]
    }
}

/// What a sample does to the level, where it does anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Edge,
    /// The level is known from this sample on, and wasn't from `since` on.
    Known {
        since: i64,
    },
    /// It's another from the tick on where it last became known, which is this sample's too.
    Instead,
}

/// The level as an analog channel's samples set it in turn. Ticks are the channel's source's.
#[derive(Clone, Debug)]
pub struct Level {
    at: Thresholds,
    now: Option<bool>,
    /// Where it stopped being known: past every tick while it is.
    since: i64,
    /// The last one that was known.
    last: Option<bool>,
    /// Where it last became known.
    known: Option<i64>,
}

impl Level {
    /// At `now`, or not known from `start` on.
    pub fn new(at: Thresholds, now: Option<bool>, start: i64) -> Self {
        Self {
            at,
            now,
            since: now.map_or(start, |_| i64::MAX),
            last: now,
            known: None,
        }
    }

    pub fn now(&self) -> Option<bool> {
        self.now
    }

    /// Where it stopped being known: past every tick while it is.
    pub fn since(&self) -> i64 {
        self.since
    }

    /// Whether a sample of `x` leaves it as it is.
    #[inline]
    pub(crate) fn stays(&self, x: f64) -> bool {
        self.at.reached(x).is_none_or(|now| self.now == Some(now))
    }

    /// The samples in a row end at `at` ([`time_ends`]).
    pub fn stops(&mut self, at: impl FnOnce() -> i64) {
        if self.now.take().is_some() {
            self.since = at();
        }
    }

    /// Takes the next sample, `x` at `tick`, and gives the level it sets, its tick and what that says,
    /// where it says anything.
    #[inline]
    pub fn reads(&mut self, x: f64, tick: impl FnOnce() -> i64) -> Option<(bool, i64, Turn)> {
        let now = self.at.reached(x).filter(|&now| self.now != Some(now))?;
        self.turns(now, tick())
    }

    fn turns(&mut self, now: bool, tick: i64) -> Option<(bool, i64, Turn)> {
        self.now = Some(now);
        let last = self.last.replace(now);
        let since = std::mem::replace(&mut self.since, i64::MAX);
        if tick > since || last.is_none() {
            self.known = Some(tick);
            return Some((now, tick, Turn::Known { since }));
        }
        // A pause can end in the tick it began in, which leaves no time the level isn't known.
        if last == Some(now) {
            return None;
        }
        let turn = match self.known == Some(tick) {
            true => Turn::Instead,
            false => Turn::Edge,
        };
        Some((now, tick, turn))
    }
}

/// Where the time of sample `index - 1` of `run` ends, or `cap`, in `1/d` ticks, if that is sooner: past
/// the source tick the sample lies in.
pub fn time_ends(grid: Grid, run: Break, index: u64, cap: i128) -> i64 {
    let last = grid.floor(grid.place(run, index.saturating_sub(1)));
    (grid.floor(grid.place(run, index).min(cap))).max(last.saturating_add(1))
}
