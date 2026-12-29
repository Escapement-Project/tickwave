//! Where there is room beside the dots of the pulses unlike the rest (`Lasts::dots`) to write how long
//! each of them is.

use crate::Dots;

/// A part of a row, by its left and its right, its top and its foot.
type Area = [f64; 4];

fn meet(a: &Area, b: &Area) -> bool {
    a[0] < b[1] && b[0] < a[1] && a[2] < b[3] && b[2] < a[3]
}

/// What stands in a row, in the unit that everything there is measured in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sizes {
    /// A cell of the grid, either way.
    pub cell: f64,
    /// The radius of a dot that is unlike the rest, and from it to its words.
    pub dot: f64,
    pub gap: f64,
    /// How tall words are.
    pub words: f64,
    /// How wide the row is.
    pub across: f64,
}

/// The room that is left in a row, whose places are from the corner of its first cell.
#[derive(Clone, Debug)]
pub struct Room<'a> {
    dots: &'a Dots,
    sizes: Sizes,
    /// The dots unlike the rest, and the words that have a place.
    taken: Vec<Area>,
}

impl<'a> Room<'a> {
    /// In the row of `dots`, those unlike the rest about the middles `odd`.
    pub fn new(dots: &'a Dots, sizes: Sizes, odd: &[(f64, f64)]) -> Self {
        let r = sizes.dot;
        let dot = |(x, y): &(f64, f64)| [x - r, x + r, y - r, y + r];
        Self {
            dots,
            sizes,
            taken: odd.iter().map(dot).collect(),
        }
    }

    /// Where words `wide` begin beside the dot about (`x`, `y`): at its right, else at its left, or None
    /// where they would lie over a dot or other words. The place is theirs then.
    pub fn beside(&mut self, (x, y): (f64, f64), wide: f64) -> Option<f64> {
        let Sizes {
            dot,
            gap,
            words,
            across,
            ..
        } = self.sizes;
        let sides = [x + dot + gap, x - dot - gap - wide];
        let mut places = sides.map(|x| [x, x + wide, y - words / 2.0, y + words / 2.0]);
        let place = places.iter_mut().find(|p| {
            let inside = p[0] >= 0.0 && p[1] <= across;
            inside && !self.taken.iter().any(|t| meet(p, t)) && !self.covers(p)
        })?;
        self.taken.push(*place);
        Some(place[0])
    }

    fn covers(&self, [left, right, top, foot]: &Area) -> bool {
        let across = self.dots.across;
        let down = self.dots.cells.len() / across.max(1);
        let cells = |a: f64, b: f64, most: usize| {
            let [a, b] = [a, b].map(|end| (end / self.sizes.cell).max(0.0));
            a.floor() as usize..(b.ceil() as usize).min(most)
        };
        let columns = cells(*left, *right, across);
        cells(*top, *foot, down).any(|line| {
            let line = &self.dots.cells[line * across..][..across];
            line[columns.clone()].iter().any(|cell| *cell != 0)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Words go at the right of their dot, or at its left where another dot, other words or the row's
    /// end is in the way, or nowhere.
    #[test]
    fn what_is_said_of_a_pulse_lies_over_nothing() {
        let sizes = Sizes {
            cell: 2.0,
            dot: 3.5,
            gap: 4.0,
            words: 11.0,
            across: 200.0,
        };
        let mut dots = Dots {
            across: 100,
            cells: vec![0; 100 * 43],
            odd: Vec::new(),
        };
        dots.cells[20 * 100 + 60] = Dots::LOW;
        let mut room = Room::new(&dots, sizes, &[(180.0, 60.0)]);
        let mut left = |at: (f64, f64)| room.beside(at, 30.0);
        assert_eq!(left((100.0, 40.0)), Some(62.5), "the dot at 120");
        assert_eq!(left((100.0, 60.0)), Some(107.5));
        assert_eq!(
            left((140.0, 60.0)),
            None,
            "words at one side, a dot at the other"
        );
        assert_eq!(left((180.0, 20.0)), Some(142.5), "the row's end");
        assert_eq!(left((20.0, 20.0)), Some(27.5));
    }
}
