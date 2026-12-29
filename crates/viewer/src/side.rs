//! The channels' panel beside the capture, and where it lies with the capture and the row at the foot.

use eframe::egui::{Context, CursorIcon, Id, Rect, Sense, Stroke, Ui};
use escapement_tickwave_egui::{Palette, grip};

/// The width of the panel's edge, which the pointer drags.
pub const EDGE: f32 = 9.0;
/// The panel's width beside the capture: at first, and at least.
pub const WIDTH: f32 = 468.0;
const NARROWEST: f32 = 360.0;
/// The least the capture keeps beside it.
pub const PLOT_LEAST: f32 = 480.0;
/// Its height under the capture: at first, and at least.
const HEIGHT: f32 = 280.0;
const LOWEST: f32 = 240.0;
/// The room between the capture and what is round it.
pub const MARGIN: f32 = 12.0;

/// Where the panel is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seat {
    Beside,
    /// Across the capture's foot, where the window is too narrow for both.
    Under,
    /// In the capture's place, where the window is too low for that too.
    Over,
}

/// Where what is under the toolbar lies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub capture: Rect,
    pub foot: Rect,
    /// The panel, its seat, and its edge where it meets the capture.
    pub panel: Option<(Seat, Rect, Rect)>,
}

/// The panel's size and the shelf's as the reader set them, one for every tab and every capture.
#[derive(Clone, Copy, Debug)]
pub struct Size {
    pub width: f32,
    /// None where the shelf is as tall as what is in it.
    pub shelf: Option<f32>,
    height: f32,
    /// The most the window leaves the panel, where it was last laid out.
    most: f32,
    /// How far from the edge's middle the pointer took hold of it.
    held: f32,
}

impl Default for Size {
    fn default() -> Self {
        Self::new(WIDTH, None)
    }
}

impl Size {
    pub fn new(width: f32, shelf: Option<f32>) -> Self {
        Self {
            width,
            shelf,
            height: HEIGHT,
            most: f32::INFINITY,
            held: 0.0,
        }
    }

    pub fn edge() -> Id {
        Id::unique("the edge of the panel")
    }

    /// Lays out `all`: a row `foot` tall across it, and over that the capture, with the panel where it
    /// is `open`. Under the capture, the panel leaves it `keeps`. Follows the panel's edge first;
    /// whether the reader has just let go of it.
    pub fn room(
        &mut self,
        ctx: &Context,
        all: Rect,
        foot: f32,
        open: bool,
        keeps: f32,
    ) -> (Room, bool) {
        let foot = all.with_min_y((all.bottom() - foot).max(all.top()));
        let above = all.with_max_y(foot.top());
        let mut room = Room {
            capture: above,
            foot,
            panel: None,
        };
        if !open {
            return (room, false);
        }
        let widest = above.width() - EDGE - PLOT_LEAST - 2.0 * MARGIN;
        let tallest = above.height() - EDGE - keeps;
        let seat = match (widest >= NARROWEST, tallest >= LOWEST) {
            (true, _) => Seat::Beside,
            (_, true) => Seat::Under,
            _ => Seat::Over,
        };
        let mut resized = false;
        if seat != Seat::Over {
            let (size, least, most) = match seat {
                Seat::Beside => (&mut self.width, NARROWEST, widest),
                _ => (&mut self.height, LOWEST, tallest),
            };
            self.most = most;
            let now = size.clamp(least, most);
            let mut to = grip::asked(ctx, Self::edge(), now);
            resized = to.is_some();
            if let Some(edge) = ctx.read_response(Self::edge()) {
                resized |= edge.drag_stopped();
                if let Some(at) = edge.interact_pointer_pos() {
                    let at = match seat {
                        Seat::Beside => above.right() - at.x,
                        _ => above.bottom() - at.y,
                    };
                    if edge.drag_started() {
                        self.held = at - now;
                    }
                    if edge.dragged() {
                        to = Some(at - self.held);
                    }
                }
            }
            if let Some(to) = to {
                *size = to.clamp(least, most).round();
            }
        }
        let (capture, edge_at, panel) = match seat {
            Seat::Beside => {
                let x = above.right() - self.width.clamp(NARROWEST, widest).floor();
                let edge = above.with_max_x(x).with_min_x(x - EDGE);
                (above.with_max_x(x - EDGE), edge, above.with_min_x(x))
            }
            Seat::Under => {
                let y = above.bottom() - self.height.clamp(LOWEST, tallest).floor();
                let edge = above.with_max_y(y).with_min_y(y - EDGE);
                (above.with_max_y(y - EDGE), edge, above.with_min_y(y))
            }
            Seat::Over => (above, above.with_max_y(above.top()), above),
        };
        room.capture = capture;
        room.panel = Some((seat, panel, edge_at));
        (room, resized)
    }

    /// Draws the panel's ground and its edge, which the pointer drags.
    pub fn ground(&self, ui: &Ui, palette: &Palette, (seat, panel, edge): (Seat, Rect, Rect)) {
        let painter = ui.painter();
        painter.rect_filled(panel, 0.0, palette.raised);
        if seat == Seat::Over {
            return;
        }
        let down = seat == Seat::Beside;
        let response = ui.interact(edge, Self::edge(), Sense::DRAG);
        let (name, now, least) = match down {
            true => ("Width of the panel", panel.width(), NARROWEST),
            false => ("Height of the panel", panel.height(), LOWEST),
        };
        grip::splitter(&response, name, now, least..=self.most.floor());
        let lit = response.hovered() || response.dragged();
        if lit {
            ui.set_cursor_icon(match down {
                true => CursorIcon::ResizeHorizontal,
                false => CursorIcon::ResizeVertical,
            });
        }
        painter.rect_filled(edge, 0.0, ui.visuals().panel_fill);
        let hair = Stroke::new(1.0, palette.hair);
        if down {
            painter.vline(edge.left() + 0.5, edge.y_range(), hair);
            painter.vline(edge.right() - 0.5, edge.y_range(), hair);
        } else {
            painter.hline(edge.x_range(), edge.top() + 0.5, hair);
            painter.hline(edge.x_range(), edge.bottom() - 0.5, hair);
        }
        let room = if down { edge.height() } else { edge.width() };
        grip::bar(palette, painter, grip::EDGE, edge.center(), down, room, lit);
    }
}
