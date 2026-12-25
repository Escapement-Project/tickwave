//! The menu a right click on a row opens: a second way to what the list, the toolbar and the value
//! scale do for that channel.

use eframe::egui;
use escapement_tickwave_egui::Y;
use escapement_tickwave_egui::panel::menu_item;

use super::{Capture, analog};

impl Capture {
    /// The menu over the plot `response` is of, opened by a right click this frame on the row of
    /// `clicked`'s channels, and drawn until it closes.
    pub(super) fn row_menu(&mut self, response: &egui::Response, clicked: Option<Vec<usize>>) {
        let open = clicked.is_some().then_some(true);
        // A click on the plot closes it, as one anywhere else does.
        let set = open.or(response.clicked().then_some(false));
        if let Some(row) = clicked {
            self.menu_row = row;
        }
        let row = self.menu_row.clone();
        egui::Popup::menu(response)
            .open_memory(set.map(egui::SetOpenCommand::Bool))
            .at_pointer_fixed()
            .show(|ui| match row[..] {
                [channel] => {
                    let name = self.named()[channel].name.clone();
                    let words = egui::Label::new(egui::RichText::new(name).weak());
                    // Over the items' words, which stand in from their buttons' edges.
                    let inset = ui.spacing().button_padding.x;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(inset);
                        ui.add(words);
                    });
                    self.row_items(ui, channel);
                }
                _ => {
                    for &channel in &row {
                        let name = self.named()[channel].name.clone();
                        ui.menu_button(name, |ui| self.row_items(ui, channel));
                    }
                }
            });
    }

    fn row_items(&mut self, ui: &mut egui::Ui, channel: usize) {
        if let Some(shaping) = self.stage.shaping_mut() {
            let idle = !shaping.saving();
            if shaping.lists(channel) && menu_item(ui, idle, egui::Button::new("Rename…")) {
                shaping.rename(channel);
            }
            let reading = egui::Button::new("Add a sensor's reading from it…");
            if shaping.reads(channel) && menu_item(ui, idle, reading) {
                shaping.add_reading(channel);
            }
        }
        if analog(self.channels[channel].kind) {
            let trace = self.traces.iter_mut().find(|t| t.channel == channel);
            // Kept fitted, the rows take no scale of their own.
            let trace = trace.filter(|t| !self.fitted && t.y != Y::Fit);
            if menu_item(ui, trace.is_some(), egui::Button::new("Fit its values"))
                && let Some(trace) = trace
            {
                trace.y = Y::Fit;
            }
        }
        if menu_item(ui, true, egui::Button::new("Hide")) {
            self.set_shown(channel, false);
        }
    }
}
