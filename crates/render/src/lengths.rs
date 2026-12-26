//! A row under a digital channel's own, of its pulse lengths: a dot for each pulse, where it begins
//! across and how long it lasts up, on a logarithmic scale with a mark at each decade.
//!
//! The dots are the filled cells of a grid. So one pulse shows as well as a million in one cell, and
//! neither the memory nor the drawing grows with the window.

use std::ops::Range;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_look::{Piece, pulses};
use escapement_tickwave_view::Recording;
use escapement_tickwave_view::readouts::{TIME_UNITS, format_scaled};

use crate::Error;
use crate::analog::{self, INSET};
use crate::plot::{self, AXIS_PX, LABEL_PX, Layout, View};
use crate::scene::{Item, Paint};
use crate::text::{Face, Text};

/// A dot's side, in CSS px.
const DOT: f64 = 2.0;
/// How many dots fit one above another: an odd number, so that a steady clock's are the middle ones.
const DOWN: usize = 43;
pub(crate) const ROW: f64 = DOWN as f64 * DOT + 2.0 * INSET;
const NAME: &str = "lengths";
/// Between the row's name and its marks' labels, in CSS px.
const GAP: f64 = 10.0;
/// From one label to the next, at least, in CSS px.
const LABEL_STEP: f64 = AXIS_PX + 1.0;

/// What the lowest and the highest line of dots stand for, as powers of ten of a second.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Scale {
    lo: f64,
    hi: f64,
}

impl Scale {
    /// From the `shortest` pulse to the `longest`, both in seconds, or the decade about them where that
    /// is more.
    fn over(shortest: f64, longest: f64) -> Self {
        let (lo, hi) = (shortest.log10(), longest.log10());
        let (middle, half) = ((lo + hi) / 2.0, ((hi - lo) / 2.0).max(0.5));
        Self {
            lo: middle - half,
            hi: middle + half,
        }
    }

    /// How many lines of dots `power` is below the highest.
    fn down(&self, power: f64) -> f64 {
        (self.hi - power) / (self.hi - self.lo) * (DOWN - 1) as f64
    }

    /// The whole powers in it. A pulse of 10 µs is on its mark however its power was rounded.
    fn decades(&self) -> Range<i32> {
        (self.lo - 1e-9).ceil() as i32..(self.hi + 1e-9).floor() as i32 + 1
    }

    /// Each mark's label, with its power.
    fn labels(&self) -> impl Iterator<Item = (i32, String)> {
        let apart = self.down(self.hi - 1.0) * DOT;
        let each = (LABEL_STEP / apart).ceil().max(1.0) as i32;
        let labelled = self.decades().filter(move |p| p.rem_euclid(each) == 0);
        labelled.map(|p| (p, format_scaled(1, p, TIME_UNITS, None)))
    }
}

/// How long one of channel `c`'s own ticks is, in seconds.
fn tick(rec: &Recording, c: usize) -> Result<f64, Error> {
    let (own, timebase) = (rec.mapping(c)?.m(), rec.timebase());
    let ticks = own.num() as f64 / own.den() as f64;
    Ok(ticks * timebase.den() as f64 / timebase.num() as f64)
}

/// A pulse's length in its own ticks. Two edges may share a tick: a pulse shorter than one is drawn as
/// long as one.
fn ticks(p: &Piece) -> i64 {
    p.length().max(1)
}

/// The row of a channel's pulse lengths.
pub(crate) struct Row {
    channel: usize,
    /// None where no pulse begins in the window.
    scale: Option<Scale>,
}

impl Row {
    /// For channel `c`'s pulses that begin in `window`.
    pub fn of(
        rec: &Recording,
        c: usize,
        window: &Range<i64>,
        cancel: &AtomicBool,
    ) -> Result<Self, Error> {
        let (mut shortest, mut longest) = (i64::MAX, 0);
        pulses(rec, c, window, cancel, |p| {
            shortest = shortest.min(ticks(p));
            longest = longest.max(ticks(p));
        })?;
        let tick = tick(rec, c)?;
        let seconds = |ticks: i64| ticks as f64 * tick;
        Ok(Self {
            channel: c,
            scale: (longest > 0).then(|| Scale::over(seconds(shortest), seconds(longest))),
        })
    }

    /// The width the names column needs for it.
    pub fn gutter(&self, text: &Text) -> f64 {
        let name = f64::from(text.width(Face::Text500, LABEL_PX as f32, NAME));
        name + self.marks_width(text)
    }

    /// The width of its marks' labels, and the space before them.
    fn marks_width(&self, text: &Text) -> f64 {
        let Some(scale) = &self.scale else {
            return 0.0;
        };
        let widths = (scale.labels())
            .map(|(_, label)| f64::from(text.width(Face::Text400, AXIS_PX as f32, &label)));
        GAP + widths.fold(0.0, f64::max)
    }

    /// Draws it at `rect`, with the channel's `gaps` washed as in its own row.
    #[expect(
        clippy::too_many_arguments,
        reason = "the window, the place, what to draw and where to"
    )]
    pub fn draw(
        &self,
        rec: &Recording,
        text: &Text,
        v: &View,
        rect: (f64, f64),
        gaps: &[Range<i64>],
        s: f64,
        cancel: &AtomicBool,
        out: &mut Vec<Item>,
    ) -> Result<(), Error> {
        let l = v.layout;
        plot::name_in(
            text,
            l.left - 10.0 - self.marks_width(text),
            rect,
            NAME,
            s,
            out,
        );
        if let Some(scale) = &self.scale {
            marks(text, l, rect.0, scale, s, out);
            Grid::read(rec, self.channel, v, scale, cancel)?.draw(l, rect.0, s, out);
        }
        analog::washes(v, rect, gaps, s, out);
        Ok(())
    }
}

/// Each mark's label, in a row at `top`, and a hairline across the plot at each mark.
fn marks(text: &Text, l: &Layout, top: f64, scale: &Scale, s: f64, out: &mut Vec<Item>) {
    let y = |power: i32| top + INSET + (scale.down(f64::from(power)) + 0.5) * DOT;
    for (power, label) in scale.labels() {
        analog::right_aligned(text, l.left - 6.0, y(power) + 4.0, &label, s, out);
    }
    let rules: Vec<f64> = (scale.decades())
        .map(|p| (y(p) - 0.5).round() + 0.5)
        .collect();
    analog::rules(l, &rules, s, out);
}

/// Which cells have a dot, line by line from the longest pulses down.
struct Grid {
    across: usize,
    filled: Vec<bool>,
}

impl Grid {
    /// The cells that channel `c`'s pulses begin in, over `v`'s window.
    fn read(
        rec: &Recording,
        c: usize,
        v: &View,
        scale: &Scale,
        cancel: &AtomicBool,
    ) -> Result<Self, Error> {
        let l = v.layout;
        let across = ((l.right - l.left) / DOT).ceil() as usize;
        let mut filled = vec![false; across * DOWN];
        let tick = tick(rec, c)?;
        pulses(rec, c, v.window, cancel, |p| {
            let x = (v.x(p.from.axis as f64) - l.left) / DOT;
            let y = scale.down((ticks(p) as f64 * tick).log10()).round();
            // A pulse at the very end of a long window can round to the place after the last cell.
            let x = (x as usize).min(across - 1);
            filled[y as usize * across + x] = true;
        })?;
        Ok(Self { across, filled })
    }

    /// The dots of a row at `top`, each at least a device px either way.
    fn draw(&self, l: &Layout, top: f64, s: f64, out: &mut Vec<Item>) {
        let px = |css: f64| (css * s).round();
        let left = px(l.left);
        let x = |cell: usize| (px((l.left + cell as f64 * DOT).min(l.right)) - left) as usize;
        for (k, line) in self.filled.chunks(self.across).enumerate() {
            if !line.contains(&true) {
                continue;
            }
            let y = |line: usize| px(top + INSET + line as f64 * DOT);
            let mut alpha = vec![0; x(self.across) + 1];
            for (cell, _) in line.iter().enumerate().filter(|(_, filled)| **filled) {
                alpha[x(cell)..x(cell + 1).max(x(cell) + 1)].fill(u8::MAX);
            }
            out.push(Item::Strip {
                left,
                y: y(k),
                depth: (y(k + 1) - y(k)).max(1.0),
                alpha,
                paint: Paint::Trace,
            });
        }
    }
}
