//! A capture that isn't saved, set up in its rows: which of them the graph draws, what the list's
//! fields at them have done, and the sheets that drop down there.

use eframe::egui::{Context, Response, Ui};
use escapement_tickwave_egui::{Palette, RowSays, Shown};

use super::Capture;
use super::decoding::shapes_now;
use crate::capture_list::{Asked, AtSheet, Shaping};

/// The names' column of a capture that is shaped, where its channels' names are short.
pub(super) const NAMES: f32 = 240.0;

impl Capture {
    /// The channels Save writes, and what the rows say, for the graph to draw as the table of them;
    /// None where the rows aren't one.
    pub fn takes(&self) -> Option<(Vec<usize>, Vec<RowSays>)> {
        let shaping = self.stage.shaping()?;
        let taken = (0..self.channels.len()).filter(|&c| self.saves(c));
        Some((taken.collect(), shaping.says()))
    }

    /// The channels of what is shaped that have a row and aren't drawn now, put away under their
    /// recordings' names.
    pub(super) fn left_out(&self) -> Vec<usize> {
        (self.stage.shaping()).map_or_else(Vec::new, Shaping::folded)
    }

    /// The sheets of what is shaped, before the graph is drawn, which would have their Escape.
    /// `idle` where the list takes changes.
    pub(super) fn shaping_sheets(&mut self, ctx: &Context, palette: &Palette, idle: bool) {
        let trimmed = self.last_trim.is_some();
        let Some(shaping) = self.stage.shaping_mut() else {
            return;
        };
        match shaping.show_sheet(ctx, palette, (idle, trimmed)) {
            Some(AtSheet::Removed(channel)) => self.rows.set(channel, false),
            Some(AtSheet::Levels(channel)) => self.change_levels(ctx, channel),
            None => {}
        }
    }

    /// Lays the list's fields out at the rows that the graph `plot` has `shown`.
    pub(super) fn fields_at_rows(
        &mut self,
        ui: &mut Ui,
        palette: &Palette,
        (plot, shown): (&Response, &Shown),
        idle: bool,
    ) {
        let Some(shaping) = self.stage.shaping_mut() else {
            return;
        };
        let asked = shaping.at_rows(ui, palette, shown, idle);
        if let Some((channel, at)) = asked.menu {
            self.right_click.ask_row(at, channel);
        }
        if asked.left {
            plot.request_focus();
        }
    }

    /// Whether a merge is to be made again, once the reader lets go of what stretched a recording, or a
    /// capture, once they've typed a unit.
    pub fn is_stale(&mut self, ctx: &Context) -> bool {
        let settled = !shapes_now(ctx) && (self.stage.merging().is_some() || self.setup_noted());
        let shaping = self.stage.shaping_mut().filter(|_| settled);
        shaping.is_some_and(Shaping::is_stale)
    }

    /// What the reader asked of the list that makes the capture anew.
    pub fn take_asked(&mut self) -> Option<Asked> {
        self.stage.shaping_mut()?.take_asked()
    }
}
