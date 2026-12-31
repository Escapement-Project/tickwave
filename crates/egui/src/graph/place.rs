//! Where a graph's rows stand among one another, for a host's own ways to move them, such as a sheet at
//! a row's name or its menu: the grips do the same by a drag and by their keys.

use escapement_tickwave_words::tr;

use super::column::{RowsMoved, moved_to};
use super::{Graph, ShapeChange};
use crate::layout::Layout;

/// Where rows that move as one stand among the others (`Shown::place_of`): a channel's, an overlaid
/// one's, or a decoder's with its wires.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Place {
    /// Every channel they stand for, in the host's order.
    pub channels: Vec<usize>,
    /// Whether they stay in sight at the top while the others scroll; None where rows can't be kept so
    /// (`Graph::kept`).
    pub kept: Option<bool>,
    /// What moves them one place up, or down, among those of their own standing: None where they have
    /// nowhere to go.
    pub up: Option<RowsMoved>,
    pub down: Option<RowsMoved>,
}

/// What the reader has rows do among the others, for the host to do (`Place::ways`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Placing {
    /// As a grip's `Shown::rows_moved` does.
    Move(RowsMoved),
    /// The rows of these channels to stay in sight at the top, or with false to scroll with the rest.
    Keep(Vec<usize>, bool),
}

impl Place {
    /// What can be done with them, each by its words: with None where that has nothing to do now.
    pub fn ways(&self) -> Vec<(&'static str, Option<Placing>)> {
        let mut ways = vec![
            (tr!("Move up"), self.up.clone().map(Placing::Move)),
            (tr!("Move down"), self.down.clone().map(Placing::Move)),
        ];
        ways.extend(self.kept.map(|kept| {
            let words = match kept {
                true => tr!("Let it scroll with the rest"),
                false => tr!("Keep it at the top"),
            };
            (words, Some(Placing::Keep(self.channels.clone(), !kept)))
        }));
        ways
    }
}

impl Graph<'_> {
    /// The rows of `layout`, from the top, as the reader moves them: none without the names' column.
    pub(super) fn places(&self, layout: &Layout) -> Vec<Place> {
        let Some(placed) = &layout.column else {
            return Vec::new();
        };
        if self.shape.is_some() {
            return self.shaped_places(layout);
        }
        let blocks = &placed.blocks;
        let to = |at: usize, to: Option<usize>| {
            let to = to.filter(|to| placed.mates(at).contains(to))?;
            Some(moved_to(blocks, at, to))
        };
        (blocks.iter().enumerate())
            .map(|(at, b)| Place {
                channels: b.channels.clone(),
                kept: self.kept.map(|_| at < placed.kept),
                up: to(at, at.checked_sub(1)),
                down: to(at, Some(at + 1)),
            })
            .collect()
    }

    /// Those of a graph whose rows are shaped, each channel's by its own and among its group's.
    fn shaped_places(&self, layout: &Layout) -> Vec<Place> {
        let channels = self.row_channels(layout);
        let to = |at: usize, to: Option<usize>| match self.reordered(&channels, at, to?)? {
            ShapeChange::Reordered { channel, before } => Some(RowsMoved {
                channels: vec![channel],
                before,
            }),
            _ => None,
        };
        (channels.iter().enumerate())
            .map(|(at, &c)| Place {
                channels: vec![c],
                kept: None,
                up: to(at, at.checked_sub(1)),
                down: to(at, Some(at + 1)),
            })
            .collect()
    }
}
