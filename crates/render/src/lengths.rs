//! A row under a digital channel's own, of its pulse lengths: a dot for each pulse, where it begins
//! across and how long it lasts up, on a logarithmic scale with a mark at each decade. A pulse unlike
//! the rest (`look::Lasts`) stands out, with how long it is beside it.

use std::ops::Range;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_look::{Dots, Grid, Lasts, Room, Scale, Sizes};
use escapement_tickwave_view::Recording;
use escapement_tickwave_view::readouts::format_brief;

use crate::Error;
use crate::analog::{self, INSET};
use crate::plot::{AXIS_PX, Layout, View};
use crate::scene::{Item, Paint};
use crate::text::{Face, Text};

/// A dot's side, in CSS px, and the radius of one unlike the rest.
const DOT: f64 = 2.0;
const ODD: f64 = 3.5;
/// How many dots fit one above another: an odd number, so that a steady clock's are the middle ones.
const DOWN: usize = 43;
/// From the lowest line of dots to the highest, in CSS px.
const SPAN: f64 = (DOWN - 1) as f64 * DOT;
pub(crate) const ROW: f64 = DOWN as f64 * DOT + 2.0 * INSET;
pub(crate) const NAME: &str = "lengths";
/// From one label to the next, at least, in CSS px.
const LABEL_STEP: f64 = AXIS_PX + 1.0;
/// Between a dot and how long it is.
const GAP: f64 = 4.0;

/// The marks of `scale` that have a label, and what each says.
fn labels(scale: &Scale) -> impl Iterator<Item = (i32, String)> {
    scale.labels(LABEL_STEP / SPAN)
}

/// The row of a channel's pulse lengths.
pub(crate) struct Row {
    channel: usize,
    lasts: Lasts,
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
        let lasts = Lasts::of(rec, c, cancel)?;
        let scale = lasts.scale_in(rec, window, cancel)?;
        Ok(Self {
            channel: c,
            lasts,
            scale,
        })
    }

    /// The width of its marks' labels.
    pub fn marks_width(&self, text: &Text) -> f64 {
        let width = |label: &str| f64::from(text.width(Face::Text400, AXIS_PX as f32, label));
        let labels = self.scale.iter().flat_map(labels);
        labels.map(|(_, label)| width(&label)).fold(0.0, f64::max)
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
        if let Some(scale) = &self.scale {
            marks(text, l, rect.0, scale, s, out);
            let grid = Grid {
                window: v.window.clone(),
                across: (l.right - l.left) / DOT,
                down: DOWN,
                scale: *scale,
            };
            let dots = self.lasts.dots(rec, &grid, cancel)?;
            strips(&dots, (l, rect.0), (false, Paint::Role("ink-2")), s, out);
            strips(&dots, (l, rect.0), (true, Paint::Trace), s, out);
            self.odd(rec, text, (v, rect.0), (&dots, scale), s, out)?;
        }
        analog::washes(v, rect, gaps, s, out);
        Ok(())
    }

    /// The pulses unlike the rest, in a row at `top`, each with how long it is where there's room.
    fn odd(
        &self,
        rec: &Recording,
        text: &Text,
        (v, top): (&View, f64),
        (dots, scale): (&Dots, &Scale),
        s: f64,
        out: &mut Vec<Item>,
    ) -> Result<(), Error> {
        let l = v.layout;
        let odd = (dots.cells.iter().enumerate()).filter(|(_, cell)| **cell & Dots::ODD != 0);
        let middle = |cell: usize| (cell as f64 + 0.5) * DOT;
        let at = odd.map(|(k, _)| {
            let x = (l.left + middle(k % dots.across)).min(l.right);
            (x * s, (top + INSET + middle(k / dots.across)) * s)
        });
        let at: Vec<_> = at.collect();
        if at.is_empty() {
            return Ok(());
        }
        let paint = Paint::Role("attention-fill");
        out.push(Item::Dots {
            at,
            radius: ODD * s,
            paint,
        });
        let (timebase, m) = (rec.timebase(), rec.mapping(self.channel)?.m());
        let places = dots.odd.iter().map(|p| {
            let y = DOT / 2.0 + self.lasts.down(p, scale) * SPAN;
            (v.x(p.from.axis as f64) - l.left, y)
        });
        let places: Vec<(f64, f64)> = places.collect();
        let sizes = Sizes {
            cell: DOT,
            dot: ODD,
            gap: GAP,
            words: AXIS_PX,
            across: l.right - l.left,
        };
        let mut room = Room::new(dots, sizes, &places);
        for (p, at) in dots.odd.iter().zip(places) {
            let words = format_brief(p.to.axis - p.from.axis, timebase, m);
            let wide = f64::from(text.width(Face::Figures, AXIS_PX as f32, &words));
            let Some(left) = room.beside(at, wide) else {
                continue;
            };
            text.draw(Face::Figures, &words);
            out.push(Item::Text {
                x: (l.left + left) * s,
                y: (top + INSET + at.1 + 4.0) * s,
                face: Face::Figures,
                size: AXIS_PX * s,
                paint: Paint::Role("ink"),
                text: words,
                squeeze: None,
            });
        }
        Ok(())
    }
}

/// Each mark's label, in a row at `top`, and a hairline across the plot at each mark.
fn marks(text: &Text, l: &Layout, top: f64, scale: &Scale, s: f64, out: &mut Vec<Item>) {
    let y = |power: i32| top + INSET + DOT / 2.0 + scale.down(f64::from(power)) * SPAN;
    for (power, label) in labels(scale) {
        analog::right_aligned(text, l.left - 6.0, y(power) + 4.0, &label, s, out);
    }
    let rules: Vec<f64> = (scale.decades())
        .map(|p| (y(p) - 0.5).round() + 0.5)
        .collect();
    analog::rules(l, &rules, s, out);
}

/// The cells of `dots` with a `high` pulse in them, or those with only low ones, in a row at `top`, each
/// at least a device px either way.
fn strips(
    dots: &Dots,
    (l, top): (&Layout, f64),
    (high, paint): (bool, Paint),
    s: f64,
    out: &mut Vec<Item>,
) {
    let px = |css: f64| (css * s).round();
    let left = px(l.left);
    let x = |cell: usize| (px((l.left + cell as f64 * DOT).min(l.right)) - left) as usize;
    let filled = |cell: &u8| *cell != 0 && (cell & Dots::HIGH != 0) == high;
    for (k, line) in dots.cells.chunks(dots.across).enumerate() {
        if !line.iter().any(filled) {
            continue;
        }
        let y = |line: usize| px(top + INSET + line as f64 * DOT);
        let mut alpha = vec![0; x(dots.across) + 1];
        for (cell, _) in line.iter().enumerate().filter(|(_, cell)| filled(cell)) {
            alpha[x(cell)..x(cell + 1).max(x(cell) + 1)].fill(u8::MAX);
        }
        out.push(Item::Strip {
            left,
            y: y(k),
            depth: (y(k + 1) - y(k)).max(1.0),
            alpha,
            paint,
        });
    }
}
