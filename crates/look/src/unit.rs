//! The unit a line's lengths are whole multiples of, such as a UART's bit, and the pulses that are no
//! whole multiple of it.
//!
//! [`find`] works the unit out from a channel's lengths. [`Odd`] then goes through its pulses in order
//! for the ones that don't fit, and for whether the multiples come mixed, as data's do: a clock that
//! runs at a half, a third and a quarter of its speed has the same lengths, but one after another.

use crate::beside::Place;
use crate::lengths::{Class, Lengths};
use crate::pieces::Piece;

/// How many lengths it takes to tell.
const FEWEST: u64 = 40;
/// Only lengths under this many units are held to it: longer ones are idle time.
const NEAR: f64 = 12.0;
/// How many places are kept.
const PLACES: usize = 1024;
/// How far from a whole number of units a level that was split may add up to, in units.
const ADDS_UP: f64 = 0.12;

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
    /// Where what doesn't belong begins, in each of the first 1,024 places.
    pub at: Vec<Place>,
}

/// The whole number of units nearest `r`, where it's near enough.
fn whole(r: f64) -> Option<usize> {
    let n = r.round();
    (n >= 1.0 && (r - n).abs() <= 0.12 + 0.02 * r).then_some(n as usize)
}

/// Whether `length` is a rest between multiples of `unit`: too long to be held to it.
pub fn is_rest(length: i64, unit: f64) -> bool {
    length as f64 / unit >= NEAR
}

/// Whether `length` is a whole number of units.
pub fn fits(length: i64, unit: f64) -> bool {
    whole(length as f64 / unit).is_some()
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

/// Whether pieces add up to a whole number of units, or None where a rest is among them.
fn adds_up(units: [Option<f64>; 3]) -> Option<bool> {
    let sum: f64 = units.into_iter().sum::<Option<f64>>()?;
    Some(sum.round() >= 1.0 && (sum - sum.round()).abs() <= ADDS_UP)
}

/// The first odd pulse of a place, until the two pieces after it are in. Lengths are in units, and None for
/// a rest: a piece of 12 units or more, or one whose whole length wasn't seen.
struct First {
    pulse: Piece,
    units: f64,
    before: Option<f64>,
    next: Option<f64>,
}

impl First {
    /// Where what doesn't belong begins. A spike splits a level in three that add up to a whole number of
    /// units, and the pulse is either the spike or the part of the level before it.
    ///
    /// The place is sure where only one of those can be. Both can where a single edge is out of its place:
    /// it came early or late, or one end of a spike is where a bit's edge would be. The last pulse before a
    /// rest may be a spike or a bit that ended late.
    fn place(&self, after: Option<f64>) -> Place {
        let pulse = Some(self.units);
        let spike = adds_up([self.before, pulse, self.next]);
        let before_spike = match self.next {
            Some(_) => adds_up([pulse, self.next, after]),
            None => Some(false),
        };
        let (begins, sure) = match (spike, before_spike) {
            (Some(false), other) => (false, other != Some(false)),
            (_, Some(false)) => (true, self.before.is_none() || self.next.is_some()),
            (None, _) => (self.next >= Some(1.0), false),
            (Some(true), _) => (self.units < 0.5 && pulse < self.next, false),
        };
        let edge = if begins {
            self.pulse.from
        } else {
            self.pulse.to
        };
        Place {
            at: edge.axis,
            sure,
        }
    }
}

/// Goes through a line's pulses in order for those that are no whole multiple of its unit.
pub struct Odd {
    unit: Unit,
    /// How many pulses are of another multiple than the one before.
    mixed: u64,
    last: Option<usize>,
    /// The source tick of the last odd pulse's end.
    odd_at: Option<i64>,
    /// The last piece's length, as `First` has it.
    before: Option<f64>,
    first: Option<First>,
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
            before: None,
            first: None,
        }
    }

    #[inline]
    pub fn add(&mut self, p: &Piece) {
        let r = p.length() as f64 / self.unit.ticks;
        let length = (p.is_pulse() && r < NEAR).then_some(r);
        if let Some(first) = self.first.take() {
            self.after(first, length);
        }
        let before = std::mem::replace(&mut self.before, length);
        if length.is_none() {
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
            .is_none_or(|t| p.from.source.saturating_sub(t) >= apart)
        {
            self.unit.places += 1;
            self.first = Some(First {
                pulse: *p,
                units: r,
                before,
                next: None,
            });
        }
        self.odd_at = Some(p.to.source);
    }

    /// Takes the length of a piece after `first`, the next or the one after that.
    #[cold]
    fn after(&mut self, first: First, length: Option<f64>) {
        if first.next.is_none() && length.is_some() {
            self.first = Some(First {
                next: length,
                ..first
            });
        } else if self.unit.at.len() < PLACES {
            self.unit.at.push(first.place(length));
        }
    }

    pub fn finish(self) -> Option<Unit> {
        debug_assert!(self.first.is_none(), "a channel's last piece is no pulse");
        (4 * self.mixed >= self.unit.pulses).then_some(self.unit)
    }
}
