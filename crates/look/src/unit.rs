//! The unit a line's lengths are whole multiples of, such as a UART's bit, and the pulses that are no
//! whole multiple of it.
//!
//! [`find`] works the unit out from a channel's lengths. [`Odd`] then goes through its pulses in order
//! for the ones that don't fit, and for whether the multiples come mixed, as data's do: a clock that
//! runs at a half, a third and a quarter of its speed has the same lengths, but one after another.

use crate::lengths::{Class, Lengths};
use crate::pieces::Piece;

/// How many lengths it takes to tell.
const FEWEST: u64 = 40;
/// Only lengths under this many units are held to it: longer ones are idle time.
const NEAR: f64 = 12.0;
/// How many places are kept.
const PLACES: usize = 1024;

/// What a line's lengths are whole multiples of.
#[derive(Clone, Debug, PartialEq)]
pub struct Unit {
    /// How long it is, in the channel's source's ticks.
    pub ticks: f64,
    /// How many pulses are shorter than 12 units.
    pub pulses: u64,
    /// How many of those are no whole multiple of it.
    pub odd: u64,
    /// How many places those are in, ten units apart or more.
    pub places: u64,
    /// The end of the first odd pulse in each of the first 1,024 places, in the recording's ticks:
    /// what cut it short is there.
    pub at: Vec<i64>,
}

/// The whole number of units nearest `r`, where it's near enough.
fn whole(r: f64) -> Option<usize> {
    let n = r.round();
    (n >= 1.0 && (r - n).abs() <= 0.12 + 0.02 * r).then_some(n as usize)
}

/// The unit of `lengths`: the shortest length that is common, if all but one in twenty are a whole
/// multiple of it, and one, two, three and four of it all occur.
pub fn find(lengths: &Lengths, classes: &[Class]) -> Option<f64> {
    let count: u64 = classes.iter().map(|c| c.count).sum();
    let common = classes
        .iter()
        .find(|c| count >= FEWEST && 10 * c.count >= count)?;
    let about = common.total as f64 / common.count as f64;
    let (mut near, mut odd, mut total, mut units) = (0, 0, 0.0, 0.0);
    let mut seen = [false; NEAR as usize + 1];
    for b in lengths.sorted() {
        let r = b.mean() / about;
        if r >= NEAR {
            break;
        }
        near += b.count;
        match whole(r) {
            Some(n) => {
                seen[n] = true;
                total += b.total as f64;
                units += n as f64 * b.count as f64;
            }
            None => odd += b.count,
        }
    }
    // Under four ticks to a unit, every length is near a whole multiple.
    let fits = about >= 4.0 && 20 * odd <= near && seen[1..=4].iter().all(|s| *s);
    fits.then_some(total / units)
}

/// Goes through a line's pulses in order for those that are no whole multiple of its unit.
pub struct Odd {
    unit: Unit,
    /// How many pulses are of another multiple than the one before.
    mixed: u64,
    last: Option<usize>,
    /// The source tick of the last odd pulse's end.
    odd_at: Option<i64>,
}

impl Odd {
    pub fn new(ticks: f64) -> Self {
        Self {
            unit: Unit {
                ticks,
                pulses: 0,
                odd: 0,
                places: 0,
                at: Vec::new(),
            },
            mixed: 0,
            last: None,
            odd_at: None,
        }
    }

    #[inline]
    pub fn add(&mut self, p: &Piece) {
        let r = p.length() as f64 / self.unit.ticks;
        if !p.is_pulse() || r >= NEAR {
            return;
        }
        self.unit.pulses += 1;
        let units = whole(r);
        if units.is_some() {
            self.mixed += u64::from(units != self.last);
            self.last = units;
            return;
        }
        self.unit.odd += 1;
        let apart = (10.0 * self.unit.ticks) as i64;
        if self
            .odd_at
            .is_none_or(|t| p.to.source.saturating_sub(t) >= apart)
        {
            self.unit.places += 1;
            if self.unit.at.len() < PLACES {
                self.unit.at.push(p.to.axis);
            }
        }
        self.odd_at = Some(p.to.source);
    }

    pub fn finish(self) -> Option<Unit> {
        (4 * self.mixed >= self.unit.pulses).then_some(self.unit)
    }
}
