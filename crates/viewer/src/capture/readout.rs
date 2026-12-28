//! What stands beside the cursors' flags and does what the reader presses there: every pair of
//! edges like the cursors', in the panel. And a persistence view's own marks, in the row at the
//! window's foot.

use eframe::egui::{self, Response, Ui};
use escapement_tickwave_egui::controls::{end, joined};
use escapement_tickwave_egui::shelf::List;
use escapement_tickwave_egui::view::ChannelKind;
use escapement_tickwave_egui::view::readouts::format_interval;
use escapement_tickwave_egui::view::shape::ChannelShape;
use escapement_tickwave_egui::{CursorTool, CursorTools, Graph, Palette};

use super::{Capture, Offer};
use crate::lines::Line;
use crate::look;
use crate::pairs::Reads;
use crate::side::Tab;

/// The room between two lines of the pairs' card.
const LINES: f32 = 6.0;

impl Capture {
    /// `ticks` as the readouts write a time between edges or cursors.
    pub(super) fn time(&self, ticks: i64) -> String {
        format_interval(ticks, self.timebase, self.cursor_step)
    }

    /// What `with` reads of the capture for the pairs of edges.
    pub(super) fn of_pairs<R>(&self, with: impl FnOnce(&Reads) -> R) -> R {
        let (names, shape): (_, Vec<ChannelShape>) = (self.named(), self.decoding.shape());
        with(&Reads {
            names: &|c| names[c].name.clone(),
            timebase: self.timebase,
            shape: &shape,
        })
    }

    /// Reads the pairs the reader asked for, and opens the panel once the cursors' edges are found.
    /// They go with the panel, and a persistence view has none. Where a cursor is on no edge,
    /// `plot` says so.
    pub(super) fn read_pairs(&mut self, ctx: &egui::Context, plot: Option<&Response>) {
        let shut = self.pairs.open() && self.tabs.open != Some(Tab::Pairs);
        if shut || self.folding.persistence.is_some() {
            self.close_pairs();
        }
        let cursors = self.cursors.resolved_ticks();
        self.wants_pairs &= self.cursors.ticks()[1].is_some();
        // Until a drag's last search is done, they are where the one before it left them.
        if let [Some(a), Some(b)] = cursors
            && !self.cursors.moving()
            && std::mem::take(&mut self.wants_pairs)
        {
            let [on_a, on_b] = self.cursors.channels();
            let digital = |c: &usize| self.channels[*c].kind == ChannelKind::Digital;
            let digital = self.rows.lanes.iter().copied().filter(digital).collect();
            self.pairs.ask([(a, on_a), (b, on_b)], digital);
        }
        if self.pairs.at_rest() {
            return;
        }
        let was = self.pairs.open();
        let mut pairs = std::mem::take(&mut self.pairs);
        let says = self.of_pairs(|reads| pairs.update(ctx, &self.viewer, reads));
        self.pairs = pairs;
        if !was && self.pairs.open() {
            self.tab_before = self.tabs.open;
            self.tabs.show(Tab::Pairs);
            ctx.request_repaint();
        }
        if let Some((plot, why)) = plot.zip(says) {
            Graph::say(plot, &why);
        }
    }

    /// Puts the pairs away, and has the panel as it was before them.
    fn close_pairs(&mut self) {
        self.wants_pairs = false;
        self.pairs.close();
        if self.tabs.open == Some(Tab::Pairs) {
            self.tabs.open = self.tab_before.take();
        }
    }

    pub(super) fn pairs_tab(&mut self, ui: &mut Ui, palette: &Palette) {
        look::head(ui, Tab::Pairs.words(), None, |ui| {
            let copy = ui.button("Copy").on_hover_text("Copy these lines");
            if copy.clicked() {
                let lines = self.of_pairs(|reads| self.pairs.text(reads));
                ui.ctx().copy_text(lines.join("\n"));
            }
        });
        look::page(ui);
        let mut pairs = std::mem::take(&mut self.pairs);
        let went = egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                look::card(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = LINES;
                    self.of_pairs(|reads| pairs.show(ui, palette, reads))
                })
            })
            .inner;
        self.pairs = pairs;
        if let Some(went) = went {
            self.go_to_pair(went);
        }
    }

    /// What stands beside the cursors' flags.
    pub(super) fn tools(&self) -> CursorTools {
        let mut tools = CursorTools::default();
        tools.measure = Some(self.shelf.opened() == Some(&List::Cursors));
        tools.pairs = Some(self.wants_pairs || !self.pairs.at_rest());
        tools.save = Some(self.off(Offer::Trim).map_or(Ok(()), Err));
        tools
    }

    /// Does what the reader pressed there. The shelf opens the list A to B itself.
    pub(super) fn press_tool(&mut self, tool: CursorTool) {
        match tool {
            CursorTool::Pairs if self.tools().pairs == Some(true) => self.close_pairs(),
            CursorTool::Pairs => self.wants_pairs = true,
            CursorTool::Save => {
                if let Some(span) = self.stretch() {
                    self.save_stretch(span);
                }
            }
            _ => {}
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
