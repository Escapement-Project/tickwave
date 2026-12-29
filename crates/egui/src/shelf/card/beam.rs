//! What joins a card to the plot: from the ends of its item, over the shelf's upper edge, to the
//! cells that say what it holds, and from the stretch of the cell under the pointer to that cell.
//! The item's stretch and the cell's are washed over the plot's rows.

use std::ops::Range;

use egui::{Color32, Painter, Rangef, Rect, Shape, pos2};

use super::cells::Edge;
use crate::graph::Shown;
use crate::graph::overview::curves;
use crate::palette::Palette;

/// The narrowest an item is drawn whose cells are joined to it one by one, in points.
const JOINED: f32 = 40.0;

/// From an item to its cells.
pub(in crate::shelf) struct Beam {
    pub item: Range<i64>,
    /// What its cells were read from.
    pub read: Range<i64>,
    /// Its cells across the card and their top: none where they are not in sight.
    pub cells: Option<Rect>,
    /// The cell the pointer or the focus is on.
    pub lit: Option<Edge>,
}

impl Beam {
    /// Where `span` lies across the plot, a point wide at least, where the window shows some of
    /// it.
    fn across(shown: &Shown, span: &Range<i64>) -> Option<Rangef> {
        let (w, plot) = (&shown.window, &shown.plot);
        let per = f64::from(plot.end - plot.start) / (w.end - w.start).max(1) as f64;
        let at = |t: i64| plot.start + (t.saturating_sub(w.start) as f64 * per) as f32;
        let (from, to) = (at(span.start), at(span.end).max(at(span.start) + 1.0));
        let meets = to >= plot.start && from <= plot.end;
        meets.then(|| Rangef::new(from.max(plot.start), to.min(plot.end)))
    }

    /// The ground and the lines from what the cells were read from to them, over the shelf from
    /// its edge `top` down: for under what the shelf holds.
    pub fn shapes(&self, shown: &Shown, top: f32, p: &Palette) -> Vec<Shape> {
        let (Some(from), Some(cells)) = (Self::across(shown, &self.read), self.cells) else {
            return Vec::new();
        };
        let lane = Rect::from_min_max(pos2(cells.left(), top), cells.right_top());
        let mut shapes = curves(from, lane, cells.x_range(), (p.raised, p.rule));
        // Of an item too narrow on the plot no line would tell its cells apart.
        let joined = self.lit.as_ref().filter(|_| from.span() >= JOINED);
        if let Some((edge, from)) =
            joined.and_then(|edge| Some((edge, Self::across(shown, &edge.at)?)))
        {
            shapes.extend(curves(from, lane, edge.x, (p.wash, p.ink_2)));
        }
        shapes
    }

    /// Washes the item's stretch over the plot's rows down to the shelf's edge `foot`, from where
    /// the graph's own wash of it ends, and the lit cell's again. One longer than the window has
    /// no ends there to show.
    pub fn wash(&self, painter: &Painter, shown: &Shown, foot: f32, wash: Color32) {
        let Some(rows) = &shown.column.held else {
            return;
        };
        let whole = self.item.start < shown.window.start && self.item.end > shown.window.end;
        // The graph washes from A to B too.
        let washed = rows.washed || shown.cursor_span.as_ref() == Some(&self.item);
        let spans = [
            (!whole).then_some((
                &self.item,
                [rows.shows.min, rows.shows.max][usize::from(washed)],
            )),
            self.lit.as_ref().map(|edge| (&edge.at, rows.shows.min)),
        ];
        for (span, top) in spans.into_iter().flatten() {
            if let Some(x) = Self::across(shown, span).filter(|_| top < foot) {
                painter.rect_filled(Rect::from_x_y_ranges(x, top..=foot), 0.0, wash);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_out_of_the_window_has_no_place_on_the_plot() {
        let shown = Shown::new(100..200, 0.0..100.0);
        let across = |span| Beam::across(&shown, &span).map(|x| (x.min, x.max));
        assert_eq!(across(210..220), None);
        assert_eq!(across(50..60), None);
        assert_eq!(across(120..140), Some((20.0, 40.0)));
        assert_eq!(across(50..150), Some((0.0, 50.0)));
        assert_eq!(across(130..130), Some((30.0, 31.0)));
    }
}
