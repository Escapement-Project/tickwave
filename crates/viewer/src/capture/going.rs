//! Back and forward among the windows a capture's plot has shown.

use eframe::egui;
use escapement_tickwave_egui::{Goes, Shown, Window};

use super::Capture;
use crate::keys;

impl Capture {
    /// Notes the window the plot goes to as a place, and goes where a press beside its strip asks.
    pub(super) fn going(&mut self, ctx: &egui::Context, shown: &Shown) {
        // Before an answer the whole recording's window isn't known.
        if shown.grid.is_none() || shown.persistence.is_some() {
            return;
        }
        let follows = matches!(self.state.window, Window::Follow { .. });
        match self.stage.followed().is_some() && follows {
            true => self.trail.follows(shown.target.clone()),
            false => {
                let now = ctx.input(|i| i.time) * 1e3;
                self.trail.shows(shown.target.clone(), now);
            }
        }
        if let Some(to) = shown.goes {
            self.go(ctx, to);
        }
    }

    /// Backspace goes back, and with Shift forward: called after the capture is drawn, as `home` is.
    pub fn back(&mut self, ctx: &egui::Context) {
        if ctx.text_edit_focused() || self.folding.persistence.is_some() {
            return;
        }
        // Back's key is taken with Shift held too, so forward's is looked for first.
        for (key, to) in [(keys::FORWARD, Goes::Forward), (keys::BACK, Goes::Back)] {
            if keys::APP.take(ctx, keys::ANYWHERE, key) {
                self.go(ctx, to);
            }
        }
    }

    fn go(&mut self, ctx: &egui::Context, to: Goes) {
        let window = match to {
            Goes::Back => self.trail.back(),
            Goes::Forward => self.trail.forward(),
        };
        if let Some(window) = window {
            self.state.window = Window::At(window);
            ctx.request_repaint();
        }
    }
}
