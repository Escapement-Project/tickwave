//! How what an article came to is brought into sight: in its own rows, where they scroll, and in the
//! app's page.

use egui::scroll_area::ScrollAreaOutput;
use egui::{Rangef, Rect, Response, Ui, Vec2, vec2};

use super::Article;
use super::stands::Stands;
use crate::graph::{Graph, Shown};

/// How long, in seconds, what is read late may have the view grow, and what it came to brought in again.
const FOLLOWS: f64 = 1.0;

/// It came to something, which stays in sight for a while.
pub(super) struct Sight {
    /// The app's page scrolls to it too.
    page: bool,
    until: Option<f64>,
    /// How tall its rows and the room they scroll in were as they were scrolled last.
    rows: Option<Vec2>,
    /// Where they are to be scrolled to next.
    to: Option<f32>,
    view: Brought,
}

/// The view in an app's page that scrolls.
#[derive(Default)]
struct Brought {
    /// Where its top was in the last frame, and how tall it was and the page's room.
    last: Option<(f32, Vec2)>,
    /// As it was brought in last, and whether that was in the last frame.
    size: Option<Vec2>,
    asked: bool,
}

impl Sight {
    pub fn new(page: bool) -> Self {
        Self {
            page,
            until: None,
            rows: None,
            to: None,
            view: Brought::default(),
        }
    }
}

impl Brought {
    /// Whether to bring it in now, with its top at `top` and of this `size`: once more for each size
    /// that it comes to, and only while it rests. egui's `ScrollArea` lays out what it has where the
    /// frame before left it, but adds a target to where the next one will have it: one that is asked
    /// for on the way to another overshoots by a frame's worth of it.
    fn due(&mut self, ui: &Ui, top: f32, size: Vec2) -> bool {
        let rests = self.last.replace((top, size)) == Some((top, size));
        let asked = std::mem::take(&mut self.asked);
        if self.size == Some(size) {
            return false;
        }
        if !rests || asked {
            ui.ctx().request_repaint();
            return false;
        }
        (self.size, self.asked) = (Some(size), true);
        true
    }
}

impl Article {
    /// Lets go of it after a while, or as soon as the reader scrolls or presses something.
    pub(super) fn lets_go(&mut self, ui: &Ui) {
        let Some(until) = self.sight.as_ref().and_then(|sight| sight.until) else {
            return;
        };
        let own = |i: &egui::InputState| {
            let key = |e: &egui::Event| matches!(e, egui::Event::Key { pressed: true, .. });
            let scrolls = i.smooth_scroll_delta() != Vec2::ZERO;
            i.time > until || scrolls || i.pointer.any_pressed() || i.events.iter().any(key)
        };
        if ui.input(own) {
            self.sight = None;
        }
    }

    /// Where its rows are to be scrolled to in this frame, if anywhere.
    pub(super) fn rows_to(&mut self) -> Option<f32> {
        self.sight.as_mut()?.to.take()
    }

    /// Has the next frame scroll the rows, in the height given, to where the one it came to is in sight.
    pub(super) fn rows_in_sight(&mut self, ui: &Ui, rows: &ScrollAreaOutput<Response>) {
        let (Some(shown), Some(sight)) = (Graph::shown(&rows.inner), &mut self.sight) else {
            return;
        };
        let (graph, room) = (rows.inner.rect, rows.inner_rect.height());
        let size = vec2(graph.height(), room);
        if sight.rows.replace(size) == Some(size) {
            return;
        }
        let row = self.row(&shown);
        let (top, foot) = (row.min - graph.top(), row.max - graph.top());
        let was = rows.state.clamped_offset().y;
        let to = was.max(foot - room).min(top);
        if let Some(sight) = self.sight.as_mut().filter(|_| to != was) {
            sight.to = Some(to);
            ui.ctx().request_repaint();
        }
    }

    /// Brings the view, which lies in `all` with its rows from `over` on, into sight in the app's page:
    /// all of it, or where that has no room for it, its rows and its card, or the row it came to and
    /// what is under that.
    pub(super) fn view_in_sight(&mut self, ui: &Ui, shown: &Shown, all: Rect, over: f32) {
        let Some(sight) = &mut self.sight else {
            return;
        };
        let now = ui.input(|i| i.time);
        sight.until.get_or_insert(now + FOLLOWS);
        let clip = ui.clip_rect();
        let size = vec2(all.height(), clip.height());
        if !sight.page || !sight.view.due(ui, all.top(), size) {
            return;
        }
        let row = self.row(shown).min.clamp(over, all.bottom());
        let tops = [all.top(), over, row];
        let holds = |top: &f32| all.bottom() - top <= clip.height();
        let top = tops.into_iter().find(holds).unwrap_or(row);
        let down = Rangef::new(top, all.bottom().min(top + clip.height()));
        ui.scroll_to_rect(Rect::from_x_y_ranges(clip.x_range(), down), None);
    }

    /// Where the row of what it came to lies down the graph: an item's own, a note's over them all.
    fn row(&self, shown: &Shown) -> Rangef {
        let decoded = self.decoded.as_ref();
        let item = decoded.filter(|_| matches!(self.stands, Stands::Item));
        let item = item.and_then(|(_, state)| state.chosen.row);
        let top = shown.ground.top();
        let first = shown.rows.first().map_or(top, |(_, row)| row.at.min);
        item.map_or(Rangef::new(top, first), |row| row.at)
    }
}
