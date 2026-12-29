//! A row of pulse lengths as both viewers draw it: which grid its window's pulses go in, what their dots
//! cover, where there is room to write how long one is, and which one is at a place. All of it is in
//! points, a page's CSS pixels, from the row's corner. A cell of the grid is a point either way.

use std::ops::Range;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_view::{Error, Recording};

use crate::lasts::{Dots, Grid, Lasts, Scale, Spot};
use crate::pieces::Piece;
use crate::room::{Room, Sizes};

/// A dot's radius, and that of one unlike the rest.
const DOT: f64 = 1.9;
const ODD: f64 = 3.6;
/// Between a dot unlike the rest and how long it is.
const GAP: f64 = 4.0;

#[derive(Clone, Debug)]
pub struct DotRow<'a> {
    pub lasts: &'a Lasts,
    pub scale: Scale,
    pub window: Range<i64>,
    pub wide: f64,
    pub tall: f64,
}

/// Where how long a pulse is begins, and the middle of its line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LengthLabel {
    pub pulse: Piece,
    pub left: f64,
    pub middle: f64,
}

impl DotRow<'_> {
    /// From its top to the dots of the longest pulses, and from those of the shortest to its foot.
    pub const INSET: f64 = 6.0;
    /// The radius of a ring about a dot, which clears one unlike the rest.
    pub const RING: f64 = ODD + 1.5;

    /// From the dots of the longest pulses to those of the shortest.
    fn span(&self) -> f64 {
        (self.tall - 2.0 * Self::INSET).max(1.0)
    }

    pub fn grid(&self) -> Grid {
        Grid {
            window: self.window.clone(),
            across: self.wide,
            down: self.span().round() as usize + 1,
            scale: self.scale,
        }
    }

    /// How far down it a pulse of ten to the `power` of a second is.
    pub fn mark(&self, power: i32) -> f64 {
        Self::INSET + self.scale.down(f64::from(power)) * self.span()
    }

    /// The middle of the dot of `p`.
    pub fn at(&self, p: &Piece) -> (f64, f64) {
        let ticks = (self.window.end - self.window.start).max(1) as f64;
        let x = (p.from.axis - self.window.start) as f64 * self.wide / ticks;
        let down = self.lasts.down(p, &self.scale);
        (x, Self::INSET + down * self.span())
    }

    /// The pulse whose dot is nearest to the place `at`, and `reach` from it at most.
    pub fn near(
        &self,
        rec: &Recording,
        at: (f64, f64),
        reach: f64,
        cancel: &AtomicBool,
    ) -> Result<Option<Piece>, Error> {
        let spot = Spot {
            across: self.wide,
            tall: self.span(),
            at: (at.0, at.1 - Self::INSET),
        };
        (self.lasts).near(rec, &self.window, (&spot, reach), &self.scale, cancel)
    }

    /// How long each of the pulses unlike the rest in `dots` is, where there is room beside its dot for
    /// words `high`, and as wide as `wide` says of each.
    pub fn labels(
        &self,
        dots: &Dots,
        high: f64,
        mut wide: impl FnMut(&Piece) -> f64,
    ) -> Vec<LengthLabel> {
        let sizes = Sizes {
            cell: 1.0,
            dot: ODD,
            gap: GAP,
            words: high,
            across: self.wide,
        };
        let from_first = |p: &Piece| {
            let (x, y) = self.at(p);
            (x, y - Self::INSET)
        };
        let places: Vec<(f64, f64)> = dots.odd.iter().map(from_first).collect();
        let mut room = Room::new(dots, sizes, &places);
        let label = |(&pulse, &(x, y)): (&Piece, &(f64, f64))| {
            let left = room.beside((x, y), wide(&pulse))?;
            let middle = y + Self::INSET;
            Some(LengthLabel {
                pulse,
                left,
                middle,
            })
        };
        (dots.odd.iter().zip(&places)).filter_map(label).collect()
    }
}

impl Dots {
    /// How much of each pixel the dots of a [`DotRow`] cover, of 255, line by line in an image `wide` by
    /// `tall` pixels with `per_point` of them to a point: a dot for each cell that has any of `which`.
    pub fn covers(&self, which: u8, (wide, tall): (usize, usize), per_point: f64) -> Vec<u8> {
        let radius = if which == Self::ODD { ODD } else { DOT } * per_point;
        let mut covered = vec![0; wide * tall];
        let of = (self.cells.iter().enumerate()).filter(|(_, cell)| **cell & which != 0);
        for (k, _) in of {
            let x = ((k % self.across) as f64 + 0.5) * per_point;
            let y = ((k / self.across) as f64 + DotRow::INSET) * per_point;
            let reach = |at: f64, most: usize| {
                let from = (at - radius - 0.5).floor().max(0.0) as usize;
                from..((at + radius + 0.5).ceil() as usize).min(most)
            };
            for line in reach(y, tall) {
                for column in reach(x, wide) {
                    let far = (column as f64 + 0.5 - x).hypot(line as f64 + 0.5 - y);
                    let covers = (radius + 0.5 - far).clamp(0.0, 1.0);
                    let pixel = &mut covered[line * wide + column];
                    *pixel += (f64::from(255 - *pixel) * covers).round() as u8;
                }
            }
        }
        covered
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each dot is where its cell is, a high and a low one in a cell both show, and one unlike the rest is
    /// larger.
    #[test]
    fn a_dot_is_painted_for_each_cell_that_has_a_pulse() {
        let mut cells = vec![0; 40 * 9];
        cells[5] = Dots::HIGH;
        cells[4 * 40 + 25] = Dots::HIGH | Dots::LOW;
        cells[4 * 40 + 35] = Dots::HIGH | Dots::ODD;
        let dots = Dots {
            across: 40,
            cells,
            odd: Vec::new(),
        };
        for per_point in [1.0, 2.0] {
            let [wide, tall] = [40.0, 20.0].map(|n: f64| (n * per_point) as usize);
            let seen = |which: u8, places: [(f64, f64); 3]| {
                let covered = dots.covers(which, (wide, tall), per_point);
                places.map(|(x, y)| {
                    let [x, y] = [x, y].map(|n| (n * per_point) as usize);
                    covered[y * wide + x]
                })
            };
            let places = [(5.5, 6.2), (25.5, 10.2), (35.5, 10.2)];
            assert_eq!(seen(Dots::HIGH, places), [255, 255, 255], "at {per_point}");
            assert_eq!(seen(Dots::LOW, places), [0, 255, 0]);
            assert_eq!(seen(Dots::ODD, places), [0, 0, 255]);
            let beside = places.map(|(x, y)| (x + 3.0, y));
            assert_eq!(seen(Dots::HIGH, beside), [0, 0, 0]);
            assert_eq!(seen(Dots::ODD, beside), [0, 0, 255]);
        }
    }
}
