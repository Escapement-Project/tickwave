//! What is said under the rows while a capture is shaped, beside the button that adds one: what it is
//! and offers, what its reader left out, what a setup gave it, and what its conversion found.

use eframe::egui::{Label, Ui};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_words::{of, tr};

use super::storing::RATE_MISSING;
use super::{Shaping, Storing};
use crate::lines::live;
use crate::links::link;
use crate::look;

impl Shaping {
    /// Lays it out, a line each. `idle` where what it offers to type can be, and `along` what a merge
    /// says of the notes on its recordings.
    pub fn beneath(&mut self, ui: &mut Ui, p: &Palette, idle: bool, along: Option<String>) {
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
                ui.label(look::quiet(ui, of(RATE_MISSING)));
                let give = ui
                    .add_enabled_ui(idle, |ui| link(ui, p, tr!("Give it…")))
                    .inner;
                if give.clicked() {
                    self.storing = Some(Storing::Rate);
                }
            });
        }
        if let Some(along) = along {
            say(ui, &along);
        }
        let found = self.found().unwrap_or_default();
        for words in [&self.beside_facts, &self.taken, &found] {
            say(ui, words);
        }
    }
}
