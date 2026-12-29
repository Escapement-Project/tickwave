//! How long each of a channel's pulses lasts, as a row of dots under the channel shows it: on what
//! scale, in which cells of a grid, and which pulses are unlike the rest.
//!
//! [`Lasts::of`] goes over the whole recording once, so a pulse is as odd in one window as in another.
//! [`Lasts::dots`] fills a [`Grid`] for one window. One pulse shows in it as well as a million in one
//! cell, and neither the memory nor the drawing grows with the window. A reader that has a part of the
//! recording at a time goes over it with [`Counted`], and has a window's grid from [`Lasts::fill`].

use std::ops::Range;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_view::readouts::{TIME_UNITS, format_scaled};
use escapement_tickwave_view::{Error, Recording};

use crate::lengths::{Class, Lengths};
use crate::pieces::{Piece, pulses};
use crate::stretches;
use crate::unit;

/// What it takes for some lengths to be few among others.
struct Few {
    /// A class is few where it is one length, or one in this many.
    per: u64,
    /// All that are few are no more than one in this many: else there is no rest to be unlike.
    rest: u64,
}

const PULSES: Few = Few { per: 200, rest: 20 };
/// Of pauses, held against each other where there are so many.
const PAUSES: Few = Few { per: 20, rest: 2 };
const PAUSED: u64 = 3;
/// How many pulses of a level are odd at most: marked by the thousand, none would stand out.
const MOST: u64 = 100;
/// A length within an eighth of a usual one, or two ticks, is as usual.
const NEAR: f64 = 1.12;
const TICKS: f64 = 2.0;
/// How many of a window's odd pulses are given one by one.
const EACH: usize = 1000;

/// How long a channel's pulses last over all of a recording.
#[derive(Clone, Debug, PartialEq)]
pub struct Lasts {
    channel: usize,
    /// One of the ticks its lengths are in, in seconds.
    tick: f64,
    /// The shortest pulse and the longest. None where it has none.
    ends: Option<(i64, i64)>,
    /// What its lengths are whole multiples of, in ticks.
    unit: Option<f64>,
    /// The lengths unlike the rest, from the least to the most of each class: of low pulses, and of high.
    odd: [Vec<(i64, i64)>; 2],
}

/// What a dot high and one low in a row stand for, as powers of ten of a second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    lo: f64,
    hi: f64,
}

/// The pulses of a recording by how long they last, counted a part of it at a time.
#[derive(Clone, Debug)]
pub struct Counted {
    channel: usize,
    /// Of low pulses, and of high.
    levels: [Lengths; 2],
}

/// Which cell a pulse is in.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    pub window: Range<i64>,
    /// How many cells wide the window is, its last one cut where that is no whole number, and how many
    /// high.
    pub across: f64,
    pub down: usize,
    pub scale: Scale,
}

/// A window's pulses in the cells of a grid, line by line from the longest down.
#[derive(Clone, Debug, PartialEq)]
pub struct Dots {
    pub across: usize,
    /// What begins in each cell: [`Dots::LOW`], [`Dots::HIGH`], [`Dots::ODD`] or more than one.
    pub cells: Vec<u8>,
    /// The first 1,000 pulses that are unlike the rest.
    pub odd: Vec<Piece>,
}

/// A place in a row whose window is `across` wide, and that is `tall` from its longest pulses to its
/// shortest, all in one unit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub across: f64,
    pub tall: f64,
    /// From the row's left and from its top.
    pub at: (f64, f64),
}

impl Dots {
    pub const LOW: u8 = 1;
    pub const HIGH: u8 = 2;
    /// A pulse unlike the rest, high or low.
    pub const ODD: u8 = 4;
}

impl Grid {
    fn columns(&self) -> usize {
        (self.across.ceil() as usize).max(1)
    }

    /// Its cells before any pulse is in them.
    pub fn empty(&self) -> Dots {
        Dots {
            across: self.columns(),
            cells: vec![0; self.columns() * self.down],
            odd: Vec::new(),
        }
    }
}

impl Counted {
    /// None yet, of digital channel `channel`.
    pub fn new(channel: usize) -> Self {
        let levels = <[Lengths; 2]>::default();
        Self { channel, levels }
    }

    /// Counts those that begin in `part` too, all of them, or none where it can't read them.
    pub fn add(
        &mut self,
        rec: &Recording,
        part: &Range<i64>,
        cancel: &AtomicBool,
    ) -> Result<(), Error> {
        let mut levels = <[Lengths; 2]>::default();
        pulses(rec, self.channel, part, cancel, |p| {
            levels[usize::from(p.level)].add(ticks(p), p.from.axis);
        })?;
        for (all, more) in self.levels.iter_mut().zip(&levels) {
            all.merge(more);
        }
        Ok(())
    }

    /// What they come to, once all of `rec` is counted.
    pub fn lasts(&self, rec: &Recording) -> Result<Lasts, Error> {
        let mut both = self.levels[0].clone();
        both.merge(&self.levels[1]);
        let all = both.classes();
        let unit = unit::find(&both, &all);
        let pause = stretches::pause_of(&all).map(|pause| pause.shortest());
        let odd = (self.levels.each_ref()).map(|level| odd_among(&level.classes(), unit, pause));
        let (own, timebase) = (rec.mapping(self.channel)?.m(), rec.timebase());
        let ticks = own.num() as f64 / own.den() as f64;
        Ok(Lasts {
            channel: self.channel,
            tick: ticks * timebase.den() as f64 / timebase.num() as f64,
            ends: all.first().zip(all.last()).map(|(a, b)| (a.least, b.most)),
            unit,
            odd,
        })
    }
}

/// Two edges may share a tick: a pulse shorter than one is drawn as long as one.
fn ticks(p: &Piece) -> i64 {
    p.length().max(1)
}

impl Few {
    /// The classes that are few and lie beside none that is more. Where those would be too many, only
    /// the rarest of them.
    fn among(&self, classes: &[Class]) -> Vec<(i64, i64)> {
        let count: u64 = classes.iter().map(|c| c.count).sum();
        let most = (count / self.rest).min(MOST);
        let first = (count / self.per).max(1);
        let halves = std::iter::successors(Some(first), |few| (*few > 1).then_some(few / 2));
        let odd = halves
            .map(|few| apart(classes, few))
            .find(|odd| odd.iter().map(|c| c.count).sum::<u64>() <= most);
        (odd.iter().flatten()).map(|c| (c.least, c.most)).collect()
    }
}

/// The classes of `few` lengths or less that lie beside none of more.
fn apart(classes: &[Class], few: u64) -> Vec<&Class> {
    let (rare, usual): (Vec<_>, Vec<_>) = classes.iter().partition(|c| c.count <= few);
    let reaches = |a: i64, b: i64| a as f64 <= b as f64 * NEAR + TICKS;
    let beside = |c: &Class, u: &Class| reaches(c.least, u.most) && reaches(u.least, c.most);
    (rare.into_iter())
        .filter(|c| !usual.iter().any(|u| beside(c, u)))
        .collect()
}

impl Lasts {
    /// Of digital channel `channel`, over all of `rec`.
    pub fn of(rec: &Recording, channel: usize, cancel: &AtomicBool) -> Result<Self, Error> {
        let mut counted = Counted::new(channel);
        counted.add(rec, &(0..rec.length()), cancel)?;
        counted.lasts(rec)
    }

    /// Whether a pulse is unlike the channel's others by how long it lasts: no whole number of the
    /// unit that they are multiples of, or one of a few beside the usual lengths of its level.
    pub fn is_odd(&self, p: &Piece) -> bool {
        let length = ticks(p);
        if let Some(unit) = self.unit.filter(|unit| !unit::is_rest(length, *unit)) {
            return !unit::fits(length, unit);
        }
        let odd = &self.odd[usize::from(p.level)];
        odd.iter()
            .any(|(least, most)| (*least..=*most).contains(&length))
    }

    /// The scale that holds every pulse of the recording. None where there is none.
    pub fn scale(&self) -> Option<Scale> {
        self.ends.map(|ends| self.over(ends))
    }

    /// The scale that holds those that begin in `window`.
    pub fn scale_in(
        &self,
        rec: &Recording,
        window: &Range<i64>,
        cancel: &AtomicBool,
    ) -> Result<Option<Scale>, Error> {
        let mut ends: Option<(i64, i64)> = None;
        pulses(rec, self.channel, window, cancel, |p| {
            let (least, most) = ends.unwrap_or((i64::MAX, 0));
            ends = Some((least.min(ticks(p)), most.max(ticks(p))));
        })?;
        Ok(ends.map(|ends| self.over(ends)))
    }

    fn over(&self, (shortest, longest): (i64, i64)) -> Scale {
        let power = |ticks: i64| (ticks as f64 * self.tick).log10();
        Scale::over(power(shortest), power(longest))
    }

    /// The pulses that begin in the window of `grid`, in its cells.
    pub fn dots(&self, rec: &Recording, grid: &Grid, cancel: &AtomicBool) -> Result<Dots, Error> {
        let mut dots = grid.empty();
        self.fill(rec, grid, &grid.window, &mut dots, cancel)?;
        Ok(dots)
    }

    /// Puts the pulses that begin in `part` of the window of `grid` into `dots`, its cells, the parts from
    /// the first on. One that can't be read can be filled again.
    pub fn fill(
        &self,
        rec: &Recording,
        grid: &Grid,
        part: &Range<i64>,
        dots: &mut Dots,
        cancel: &AtomicBool,
    ) -> Result<(), Error> {
        let Range { start, end } = grid.window;
        let each = grid.across / (end - start).max(1) as f64;
        let had = dots.odd.len();
        let filled = pulses(rec, self.channel, part, cancel, |p| {
            let x = (p.from.axis - start) as f64 * each;
            let y = self.down(p, &grid.scale) * (grid.down - 1) as f64;
            // A pulse at the very end of a long window can round to the place after the last cell.
            let x = (x as usize).min(dots.across - 1);
            let cell = &mut dots.cells[y.round() as usize * dots.across + x];
            *cell |= if p.level { Dots::HIGH } else { Dots::LOW };
            if self.is_odd(p) {
                *cell |= Dots::ODD;
                if dots.odd.len() < EACH {
                    dots.odd.push(*p);
                }
            }
        });
        if filled.is_err() {
            dots.odd.truncate(had);
        }
        filled
    }

    /// The pulse among those that begin in `window` whose dot is nearest to `spot`, and `reach` from it
    /// at most.
    pub fn near(
        &self,
        rec: &Recording,
        window: &Range<i64>,
        (spot, reach): (&Spot, f64),
        scale: &Scale,
        cancel: &AtomicBool,
    ) -> Result<Option<Piece>, Error> {
        let each = (window.end - window.start).max(1) as f64 / spot.across;
        let (x, y) = spot.at;
        let tick = |x: f64| window.start.saturating_add((x * each).floor() as i64);
        let from = tick(x - reach).max(window.start);
        let to = tick(x + reach).saturating_add(1).min(window.end);
        let mut nearest: Option<(f64, Piece)> = None;
        pulses(rec, self.channel, &(from..to.max(from)), cancel, |p| {
            let across = (p.from.axis - window.start) as f64 / each - x;
            let far = across.hypot(self.down(p, scale) * spot.tall - y);
            if far <= reach && nearest.is_none_or(|(least, _)| far < least) {
                nearest = Some((far, *p));
            }
        })?;
        Ok(nearest.map(|(_, p)| p))
    }

    /// How far down a row on `scale` the dot of `p` is: 0 at its top, 1 at its foot.
    pub fn down(&self, p: &Piece, scale: &Scale) -> f64 {
        let power = (ticks(p) as f64 * self.tick).log10();
        scale.down(power).clamp(0.0, 1.0)
    }
}

/// The odd lengths among `classes`, those of one level. A line whose lengths are multiples of `unit` has
/// its rests alone looked at here. `pause` is the shortest pause.
fn odd_among(classes: &[Class], unit: Option<f64>, pause: Option<i64>) -> Vec<(i64, i64)> {
    let is_pause = |c: &Class| pause.is_some_and(|pause| c.least >= pause);
    let held = |c: &Class| unit.is_some_and(|unit| !unit::is_rest(c.least, unit));
    let classes: Vec<Class> = classes.iter().filter(|c| !held(c)).cloned().collect();
    let (pauses, others): (Vec<_>, Vec<_>) = classes.iter().cloned().partition(is_pause);
    match pauses.iter().map(|c| c.count).sum::<u64>() >= PAUSED {
        true => [PULSES.among(&others), PAUSES.among(&pauses)].concat(),
        false => PULSES.among(&classes),
    }
}

impl Scale {
    /// From power `lo` to power `hi`, or the decade about them where that is more.
    fn over(lo: f64, hi: f64) -> Self {
        let (middle, half) = ((lo + hi) / 2.0, ((hi - lo) / 2.0).max(0.5));
        Self {
            lo: middle - half,
            hi: middle + half,
        }
    }

    /// How far down a row ten to the `power` of a second is: 0 at its top, 1 at its foot.
    pub fn down(&self, power: f64) -> f64 {
        (self.hi - power) / (self.hi - self.lo)
    }

    /// The whole powers in it. A pulse of 10 µs is on its mark however its power was rounded.
    pub fn decades(&self) -> Range<i32> {
        (self.lo - 1e-9).ceil() as i32..(self.hi + 1e-9).floor() as i32 + 1
    }

    /// Those with a label in a row that has room for one every `share` of it, each with what it says.
    pub fn labels(&self, share: f64) -> impl Iterator<Item = (i32, String)> {
        let each = (share * (self.hi - self.lo)).ceil().max(1.0) as i32;
        let labelled = self.decades().filter(move |p| p.rem_euclid(each) == 0);
        labelled.map(|p| (p, format_scaled(1, p, TIME_UNITS, None)))
    }
}
