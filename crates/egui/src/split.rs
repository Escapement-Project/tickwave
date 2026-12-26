//! A list and what is chosen in it, one over the other with a grip between them, by which the
//! reader sets how much of the room each has. A host that has several keeps one `Split` for all of
//! them, so the edge stays where it is from one to the next.

use egui::{CursorIcon, Rect, Sense, Stroke, Ui};

use crate::grip;
use crate::palette::Palette;

/// The least height of either part, in points.
pub const LEAST: f32 = 120.0;
/// The height of the strip between them, which the pointer drags.
pub const STRIP: f32 = 11.0;

/// Where the reader has the edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Split {
    /// The lower part's height, as the reader last set it: the room may leave it less.
    pub height: f32,
    /// How far from the edge's middle the pointer took hold of it.
    held: f32,
}

impl Default for Split {
    fn default() -> Self {
        Self::new(280.0)
    }
}

impl Split {
    /// The lower part `height` points tall.
    pub fn new(height: f32) -> Self {
        Self { height, held: 0.0 }
    }

    /// Whether `room` points hold both parts.
    pub fn fits(room: f32) -> bool {
        room >= 2.0 * LEAST + STRIP
    }

    /// The parts of `room`, which `fits`, over the edge and under it, with the edge between them:
    /// drawn, dragged and, for assistive technology, named `name`.
    pub fn show(&mut self, ui: &Ui, palette: &Palette, room: Rect, name: &str) -> (Rect, Rect) {
        let id = ui.unique_id().with("split");
        let most = (room.height() - STRIP - LEAST).max(LEAST);
        let edge = |height: f32| {
            let foot = room.bottom() - height.clamp(LEAST, most).round();
            room.with_min_y(foot - STRIP).with_max_y(foot)
        };
        let response = ui.interact(edge(self.height), id, Sense::DRAG);
        let mut to = grip::asked(ui.ctx(), id, self.height.clamp(LEAST, most));
        if let Some(at) = response.interact_pointer_pos() {
            let at = room.bottom() - at.y;
            if response.drag_started() {
                self.held = at - self.height.clamp(LEAST, most);
            }
            if response.dragged() {
                to = Some(at - self.held);
            }
        }
        if let Some(to) = to {
            self.height = to.clamp(LEAST, most).round();
        }
        let strip = edge(self.height);
        let now = room.bottom() - strip.bottom();
        grip::splitter(&response, name, now, LEAST..=most);
        let lit = response.hovered() || response.dragged();
        if lit {
            ui.set_cursor_icon(CursorIcon::ResizeVertical);
        }
        let painter = ui.painter();
        painter.rect_filled(strip, 0.0, palette.raised);
        let hair = Stroke::new(1.0, palette.hair);
        painter.hline(strip.x_range(), strip.top() + 0.5, hair);
        let (middle, wide) = (strip.center(), strip.width());
        grip::bar(palette, painter, grip::EDGE, middle, false, wide, lit);
        (
            room.with_max_y(strip.top()),
            room.with_min_y(strip.bottom()),
        )
    }
}
