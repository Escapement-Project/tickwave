//! The names' column of a graph that keeps its time axis and its lane of notes over its rows
//! (`Graph::names_column`): the rows a decode lists among the graph's own, those that move as one,
//! and where the parts of a row's cell lie. `cells` draws them.

use std::ops::Range;

use egui::{Id, Rangef, Rect, pos2, vec2};

use escapement_tickwave_view::format::annotations::Role;

use crate::rows::Row;

/// How wide the column is, in points, and the most of a narrow graph it takes.
const WIDTH: f32 = 232.0;
const SHARE: f32 = 0.4;
/// From a row's left: the middle of its grip's dots and of its chevron.
pub(crate) const GRIP_AT: f32 = 9.0;
#[cfg(feature = "decode")]
const CHEVRON_AT: f32 = 28.0;
/// The room at the column's right for an analog row's scale, left of which its reading ends.
pub(crate) const MARKS: f32 = 46.0;

/// How wide the column is in a graph that has `room` across, `least` what the host asks for.
pub(crate) fn width(room: f32, least: f32) -> f32 {
    WIDTH.min((room * SHARE).round()).max(least)
}

/// The rows a decode lists from the top: the graph's channels, and rows it draws itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Listing {
    pub rows: Vec<Listed>,
    /// The channels and rows that move as one (`Listed::block`): a name for them, and every
    /// channel they stand for, one folded away or hidden among them.
    pub blocks: Vec<(String, Vec<usize>)>,
    /// The channels the host shows that a decoder shut folds away: they have no row, but the lane
    /// of notes still has theirs.
    pub folded: Vec<usize>,
}

/// A row of a `Listing`: what it is, the block it moves with, and how far its name is set in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Listed {
    pub row: ListedRow,
    pub block: usize,
    pub inset: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    not(feature = "decode"),
    expect(dead_code, reason = "a decode draws the others")
)]
pub(crate) enum ListedRow {
    Channel(usize),
    /// A row the decode draws, `height` tall, the same `key` from frame to frame.
    Held {
        height: f32,
        key: Id,
    },
}

impl Listing {
    /// Its rows as a graph of `traces` and `lanes` orders them: a channel in neither has none.
    pub(crate) fn order(&self, traces: &[usize], lanes: &[usize]) -> Vec<Row> {
        let mut held = 0;
        (self.rows.iter())
            .filter_map(|r| match r.row {
                ListedRow::Channel(c) => (traces.iter().position(|&t| t == c).map(Row::Trace))
                    .or_else(|| lanes.iter().position(|&l| l == c).map(Row::Lane)),
                ListedRow::Held { .. } => {
                    held += 1;
                    Some(Row::Held(held - 1))
                }
            })
            .collect()
    }

    /// Its `k`th row that the decode draws, how tall it is, and what it is from frame to frame.
    pub(crate) fn held(&self, k: usize) -> Option<(&Listed, f32, Id)> {
        (self.rows.iter())
            .filter_map(|r| match r.row {
                ListedRow::Held { height, key } => Some((r, height, key)),
                ListedRow::Channel(_) => None,
            })
            .nth(k)
    }

    pub(crate) fn channel(&self, c: usize) -> Option<&Listed> {
        (self.rows.iter()).find(|r| r.row == ListedRow::Channel(c))
    }
}

/// When the column's readings are for, as its corner says it: a tick of the axis, its time and
/// how long, and whether a condition marks the item they are for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Moment {
    pub tick: i64,
    /// An item's span, washed down the rows.
    pub span: Option<Range<i64>>,
    pub time: String,
    pub long: Option<String>,
    pub marked: bool,
}

/// What a graph with the column is given for it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Column<'a> {
    pub listing: Option<&'a Listing>,
    /// The channels a decode paints by who drives them, each with its roles, the key of which stands
    /// in the channel's row.
    pub keyed: &'a [(usize, Vec<Role>)],
    /// What the rows read at while the pointer is on none of them.
    pub at: Option<Moment>,
}

/// The column as a frame lays it out.
#[derive(Clone, Debug)]
pub(crate) struct Placed {
    /// The left of the analog rows' scales.
    pub marks: f32,
    /// Over the first name: when the readings are for.
    pub corner: Rect,
    pub blocks: Vec<Block>,
    /// How many of those the reader keeps at the top (`Graph::kept`), from the first.
    pub kept: usize,
    /// How far each row's name is set in, in the rows' order.
    pub insets: Vec<f32>,
}

impl Placed {
    /// The blocks that block `at` moves among: those kept at the top, or the others.
    pub(crate) fn mates(&self, at: usize) -> Range<usize> {
        match at < self.kept {
            true => 0..self.kept,
            false => self.kept..self.blocks.len(),
        }
    }
}

/// Rows that move as one: their places in the order, where they lie down the graph, the channels
/// they stand for, in the host's order, and a name for them, a channel's whole.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Block {
    pub rows: Range<usize>,
    pub span: Rangef,
    pub channels: Vec<usize>,
    pub name: String,
}

/// Where block `at` of blocks as tall as `heights`, the first from `top`, goes while the pointer
/// that holds it is at `y`: past each neighbour whose middle the pointer has passed.
pub(crate) fn landed(heights: &[f32], top: f32, at: usize, y: f32) -> usize {
    let mut start = top + heights[..at].iter().sum::<f32>();
    let (own, mut to) = (heights[at], at);
    for &next in &heights[at + 1..] {
        if y <= start + own + next / 2.0 {
            break;
        }
        start += next;
        to += 1;
    }
    if to == at {
        for &before in heights[..at].iter().rev() {
            if y >= start - before / 2.0 {
                break;
            }
            start -= before;
            to -= 1;
        }
    }
    to
}

/// Where the grip of the row whose cell is `cell` lies.
pub(crate) fn grip_rect(cell: Rect) -> Rect {
    let at = pos2(cell.left() + GRIP_AT, cell.center().y);
    Rect::from_center_size(at, vec2(16.0, cell.height().min(22.0)))
}

/// Where the chevron of a decoder's row lies, its cell `cell`.
#[cfg(feature = "decode")]
pub(crate) fn chevron_rect(cell: Rect) -> Rect {
    let at = pos2(cell.left() + CHEVRON_AT, cell.center().y);
    Rect::from_center_size(at, vec2(20.0, cell.height().min(22.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three blocks 30, 100 and 20 tall from 10: a held one goes past a neighbour as the pointer
    /// passes that one's middle, and doesn't come straight back where it lands.
    #[test]
    fn a_held_block_passes_a_neighbour_at_its_middle_and_stays_there() {
        let heights = [30.0, 100.0, 20.0];
        assert_eq!(landed(&heights, 10.0, 0, 25.0), 0);
        // The second lies from 40 to 140.
        assert_eq!(landed(&heights, 10.0, 0, 90.0), 0);
        assert_eq!(landed(&heights, 10.0, 0, 91.0), 1);
        // There, the tall one lies from 10 to 110 over it.
        let after = [100.0, 30.0, 20.0];
        assert_eq!(landed(&after, 10.0, 1, 91.0), 1);
        assert_eq!(landed(&after, 10.0, 1, 59.0), 0);
        // One long move passes both.
        assert_eq!(landed(&heights, 10.0, 0, 400.0), 2);
        assert_eq!(landed(&heights, 10.0, 2, -400.0), 0);
    }
}
