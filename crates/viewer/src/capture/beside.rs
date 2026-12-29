//! What the recording's corner reads of it (`crate::corner`).

use eframe::egui::{Context, Rect, Vec2, vec2};
use escapement_tickwave_egui::view::readouts::format_count;
use escapement_tickwave_egui::{RecordLine, Shown};

use super::Capture;
use crate::facts::Described;

/// What the corner takes where no strip is drawn, and over it: as the graph has it at first.
const ALONE: Vec2 = vec2(232.0, 40.0);
const OVER: f32 = 8.0;

/// Where the corner lies: left of the strip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beside {
    pub name: Rect,
}

impl Beside {
    /// At the top left of `at`, where no strip is drawn.
    pub fn alone(at: Rect) -> Self {
        let name = Rect::from_min_size(at.min + vec2(0.0, OVER), ALONE);
        Self { name }
    }
}

impl Capture {
    /// Where the corner lies, once the graph has drawn the strip it stands beside.
    pub fn beside(&self) -> Option<Beside> {
        self.corner
    }

    /// Takes where the graph has `shown` it to lie, which the next frame draws it at.
    pub(super) fn lies_beside(&mut self, ctx: &Context, shown: &Shown) {
        let Some(corner) = &shown.corner else {
            return;
        };
        let lies = Some(Beside { name: corner.name });
        if self.corner != lies {
            self.corner = lies;
            ctx.request_repaint();
        }
    }

    pub fn described(&self) -> &Described {
        &self.described
    }

    /// How many notes it has, in words, once they are read.
    pub fn notes_counted(&self) -> String {
        let navigation = &self.navigating.navigation;
        if navigation.failed().is_some() {
            return "could not be read".into();
        }
        if navigation.reading() && navigation.notes().is_empty() {
            return "…".into();
        }
        let count = format_count(navigation.notes().len() as i64);
        match navigation.left_out().len() {
            0 => count,
            n => format!("{count}, {} left out", format_count(n as i64)),
        }
    }

    /// Which decoders' items the decode record doesn't give, and why, where any.
    pub fn decoded_from(&self) -> Option<RecordLine> {
        (self.decoding.decode.as_ref()).and_then(|(decode, _)| decode.record_line())
    }
}
