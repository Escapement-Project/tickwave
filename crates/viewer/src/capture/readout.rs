//! What stands beside the cursors' flags, and does what the reader presses there. And a persistence
//! view's own marks, in the row at the window's foot.

use eframe::egui::{self, Ui};
use escapement_tickwave_egui::controls::{end, joined};
use escapement_tickwave_egui::shelf::List;
use escapement_tickwave_egui::view::readouts::format_interval;
use escapement_tickwave_egui::{CursorTool, CursorTools, Palette};

use super::{Capture, Offer};
use crate::lines::Line;

impl Capture {
    /// `ticks` as the readouts write a time between edges or cursors.
    pub(super) fn time(&self, ticks: i64) -> String {
        format_interval(ticks, self.timebase, self.cursor_step)
    }

    /// What stands beside the cursors' flags.
    pub(super) fn tools(&self) -> CursorTools {
        let mut tools = CursorTools::default();
        tools.measure = Some(self.shelf.opened() == Some(&List::Cursors));
        tools.pairs = Some(self.shelf.every_pair());
        tools.save = Some(self.off(Offer::Trim).map_or(Ok(()), Err));
        tools
    }

    /// Does what the reader pressed there. The shelf opens its lists itself.
    pub(super) fn press_tool(&mut self, tool: CursorTool) {
        if tool == CursorTool::Save
            && let Some(span) = self.stretch()
        {
            self.save_stretch(span);
        }
    }

    /// Whether `view_marks` draws anything.
    pub fn has_view_marks(&self) -> bool {
        self.folding.persistence.is_some()
    }

    /// The marks of the persistence view shown, with Clear and Copy; nothing while the rows show,
    /// whose cursors have their flags and the list A to B.
    pub fn view_marks(&mut self, ui: &mut Ui, palette: &Palette) {
        let Some(marks) = self.folding.view_marks(self.timebase, self.cursor_step) else {
            return;
        };
        let [clear, copy] = joined(ui, |ui| {
            ["Clear", "Copy"].map(|words| {
                let button = egui::Button::new(words).corner_radius(end(ui, words == "Clear"));
                ui.add_enabled(!marks.is_empty(), button)
            })
        });
        if clear.on_hover_text("Take the marks away").clicked() {
            // The graph clears them as it takes the key.
            self.press = Some(egui::Key::Escape);
            ui.request_repaint();
        }
        if copy.on_hover_text("Copy these lines").clicked() {
            let lines: Vec<String> = marks.iter().map(Line::text).collect();
            ui.ctx().copy_text(lines.join("\n"));
        }
        for line in &marks {
            line.show(ui, palette);
        }
    }
}
