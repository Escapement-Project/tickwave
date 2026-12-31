//! What stands beside the cursors' flags, and does what the reader presses there.

use escapement_tickwave_egui::shelf::List;
use escapement_tickwave_egui::view::readouts::format_interval;
use escapement_tickwave_egui::{CursorTool, CursorTools};
use escapement_tickwave_words::of;

use super::{Capture, Offer};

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
        tools.save = Some(self.off(Offer::Trim).map_or(Ok(()), |why| Err(of(why))));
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
}
