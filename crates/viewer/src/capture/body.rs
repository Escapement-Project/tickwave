//! The capture as the window lays it out: the plot, and under it the shelf with its foot.

use eframe::egui::{self, Rect, Ui, UiBuilder, vec2};
use escapement_tickwave_egui::Palette;

use super::reworked::{Refused, Rework};
use super::{Capture, Drawn};
use crate::capture_list::Asked;

/// The room between the capture and what is round it.
pub const MARGIN: f32 = 12.0;

/// What `Capture::body` laid out.
pub struct Body {
    /// What the reader asked of a capture that is shaped that makes it anew.
    pub asked: Option<Asked>,
    /// The reader wants another recording to join this one, from a folder where true.
    pub joins: Option<bool>,
    /// Other channels worked out from a recording's own, or why not.
    pub rework: Option<Result<Rework, Refused>>,
    /// The reader has just set the shelf's height.
    pub resized: bool,
}

impl Capture {
    /// Lays the capture out in `ui`: its foot and the shelf over that, as tall as `shelf` where the
    /// reader set it, and above them the plot. What a capture is shaped with takes nothing while
    /// `converting`.
    pub fn body(
        &mut self,
        ui: &mut Ui,
        palette: &Palette,
        shelf: &mut Option<f32>,
        converting: bool,
    ) -> Body {
        let ctx = ui.ctx().clone();
        self.follow_document(&ctx);
        if let Some(first) = &mut self.begun.first {
            first.capture.follow_document(&ctx);
        }
        self.stand_note();
        self.folding.take_notes(&self.navigating.navigation);
        self.shelf.set_height(*shelf);
        let parts = self.shelf.room(ui.available_rect_before_wrap());
        // The corner and the strip leave room of their own over them.
        let inside = Rect {
            min: parts.above.min + vec2(MARGIN, 0.0),
            max: parts.above.max - vec2(MARGIN, MARGIN),
        };
        let plot = UiBuilder::new()
            .id_salt("plot")
            .max_rect(inside)
            .layout(egui::Layout::top_down(egui::Align::Min));
        // Save writes what the rows said when it was pressed, and a capture converted again takes
        // them as they stand once it's done.
        let idle = !self.saving() && !converting;
        let Drawn { shown, focus } = ui
            .scope_builder(plot, |ui| {
                self.show(ui, palette, parts.shelf.height(), idle)
            })
            .inner;
        self.follow_ends(&ctx);
        let resized = self.shelved(ui, palette, parts, (&shown, focus));
        *shelf = self.shelf.height();
        self.ask_of_note(&ctx, palette);
        self.right_click_menu(&ctx);
        self.note_parts(&ctx);
        self.say(&ctx, palette, parts.foot);
        Body {
            rework: self.take_rework(&ctx),
            asked: self.take_asked(),
            joins: self.joins.take(),
            resized,
        }
    }
}
