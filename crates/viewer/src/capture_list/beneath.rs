//! What is said under the rows while a capture is shaped, beside the button that adds one: what it is
//! and offers, what its reader left out, what a setup gave it, and what its conversion found.

use eframe::egui::{Label, Ui};
use escapement_tickwave_egui::Palette;

use super::storing::RATE_MISSING;
use super::{Shaping, Storing};
use crate::lines::live;
use crate::links::link;
use crate::look;

/// What a merge does with the recordings' notes, as the page says it.
pub const MERGE_NOTE: &str = "A recording's generated annotations come with it; annotations written \
                              by hand don't, as their times are the recording's own.";

impl Shaping {
    /// Lays it out, a line each. `idle` where what it offers to type can be.
    pub fn beneath(&mut self, ui: &mut Ui, p: &Palette, idle: bool) {
        ui.spacing_mut().item_spacing.y = 2.0;
        let merges = self.merged().is_some();
        let facts = match merges {
            true => format!("{}. {}", self.name, self.facts),
            false => self.facts.clone(),
        };
        let say = |ui: &mut Ui, words: &str| {
            if !words.is_empty() {
                let said = ui.add(Label::new(look::quiet(ui, words)).wrap());
                live(ui, said.id);
            }
        };
        say(ui, &facts);
        if self.rate_missing {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(look::quiet(ui, RATE_MISSING));
                let give = ui.add_enabled_ui(idle, |ui| link(ui, p, "Give it…")).inner;
                if give.clicked() {
                    self.storing = Some(Storing::Rate);
                }
            });
        }
        if merges {
            say(ui, MERGE_NOTE);
        }
        let found = self.found().unwrap_or_default();
        for words in [&self.beside_facts, &self.taken, &found] {
            say(ui, words);
        }
    }
}
