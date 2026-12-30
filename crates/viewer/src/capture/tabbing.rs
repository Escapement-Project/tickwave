//! Where Tab goes among the rows: what it comes to is scrolled into sight, and passed by where the
//! shelf leaves it no room.

use eframe::egui::{Event, FocusDirection, Id, Key, Rangef, Rect, Ui, WidgetRect};
use escapement_tickwave_egui::Shown;

use super::Capture;

/// The least of a control that shows where the focus is, and of the rows for them to be scrolled to
/// one; and the room of the ring round it.
const SEEN: f32 = 16.0;
const RING: f32 = 3.0;

/// Where Tab has the focus go.
#[derive(Default)]
pub struct Tabbing {
    /// Whether it went back, where it was pressed in the last frame: going back, the focus comes a
    /// frame later.
    last: Option<bool>,
    /// What stands in for one passed by. It takes the focus as a frame begins, so that it knows it
    /// gained it.
    to: Option<Id>,
}

impl Capture {
    /// Has the rows `shown` follow Tab to one of their controls, the widgets from the `first` on: they
    /// are scrolled `offset` now, in `view`.
    pub(super) fn follow_tab(
        &mut self,
        ui: &Ui,
        first: usize,
        shown: &Shown,
        (view, offset): (Rect, f32),
    ) {
        let rows = Rangef::new(shown.rows_from, view.bottom());
        if let Some(by) = self.tabbing.follow(ui, first, rows) {
            self.scroll = Some((offset + by).max(0.0));
            ui.ctx().request_repaint();
        }
    }
}

impl Tabbing {
    /// Before the rows are drawn: how many widgets `ui`'s layer has by then.
    pub fn begin(&mut self, ui: &Ui) -> usize {
        if let Some(to) = self.to.take() {
            ui.memory_mut(|m| m.request_focus(to));
        }
        let layer = ui.layer_id();
        (ui.ctx()).viewport(|v| v.this_pass.widgets.get_layer(layer).count())
    }

    /// Where Tab came to a control of the rows, the widgets from the `first` on, that is out of sight:
    /// how far to scroll them, or on it goes. They show in `rows`.
    fn follow(&mut self, ui: &Ui, first: usize, rows: Rangef) -> Option<f32> {
        let tab = |e: &Event| match *e {
            Event::Key {
                key: Key::Tab,
                pressed: true,
                modifiers,
                ..
            } => Some(modifiers.shift),
            _ => None,
        };
        let now = ui.input(|i| i.events.iter().find_map(tab));
        let back = now.or(std::mem::replace(&mut self.last, now))?;
        let new = ui.memory(|m| m.focused().filter(|&on| !m.had_focus_last_frame(on)))?;
        let layer = ui.layer_id();
        let widgets: Vec<WidgetRect> = (ui.ctx()).viewport(|v| {
            let all = v.this_pass.widgets.get_layer(layer);
            all.skip(first).copied().collect()
        });
        let at = widgets.iter().position(|w| w.id == new)?;
        let seen = |w: &WidgetRect, of| w.interact_rect.height() >= w.rect.height().min(of);
        let on = &widgets[at];
        if seen(on, rows.span().max(SEEN)) {
            return None;
        }
        if rows.span() >= SEEN {
            let y = on.rect.y_range().expand(RING);
            // Its top, where there is no room for all of it.
            let (over, under) = (y.min - rows.min, y.max - rows.max);
            return Some(if under > 0.0 { under.min(over) } else { over });
        }
        let stands = |w: &&WidgetRect| w.enabled && w.sense.is_focusable() && seen(w, SEEN);
        let to = match back {
            true => widgets[..at].iter().rev().find(stands),
            false => widgets[at + 1..].iter().find(stands),
        };
        self.to = to.map(|w| w.id);
        if to.is_none() && !back {
            // The next that is drawn takes it.
            ui.memory_mut(|m| {
                m.surrender_focus(new);
                m.move_focus(FocusDirection::Next);
            });
        }
        ui.ctx().request_repaint();
        None
    }
}
