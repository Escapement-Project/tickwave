//! `+ Row`, under the last row's name: what can have a row and has none; and beside it, what is said
//! of the rows.

use eframe::egui::containers::menu::MenuButton;
use eframe::egui::{Align, Button, Id, Layout, RichText, ScrollArea, Ui, vec2};
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::controls::menu_item;

use super::Capture;
use super::shelved::Reveal;
use crate::look;

/// Its least height under the rows.
pub(super) const TALL: f32 = 28.0;
/// The most of its menu that the channels take before they scroll.
const CHANNELS: f32 = 320.0;
/// Over the words beside it, so that the first line is level with its own.
const BESIDE: f32 = 6.0;

impl Capture {
    /// The channels with no row, in the order of the rows.
    pub(super) fn hidden(&self) -> Vec<usize> {
        let shaping = self.stage.shaping();
        let holds = |c| shaping.is_none_or(|shaping| shaping.holds(c));
        let hides = |&c: &usize| holds(c) && !self.rows.shows(c);
        self.rows.order.iter().copied().filter(hides).collect()
    }

    /// The button, and beside it how many channels it can show and what is said of a capture that is
    /// shaped, whose fields take changes while `idle`.
    pub(super) fn under_rows(&mut self, ui: &mut Ui, palette: &Palette, idle: bool) {
        let row = Layout::left_to_right(Align::Min);
        let laid = ui.allocate_ui_with_layout(vec2(ui.available_width(), 0.0), row, |ui| {
            ui.set_min_height(TALL);
            self.add_row(ui, palette);
            ui.vertical(|ui| {
                ui.add_space(BESIDE);
                let hidden = self.hidden().len();
                if hidden > 0 {
                    let s = if hidden == 1 { "" } else { "s" };
                    ui.label(look::quiet(ui, format!("{hidden} channel{s} hidden")));
                }
                if let Some(shaping) = self.stage.shaping_mut() {
                    shaping.beneath(ui, palette, idle);
                }
            });
        });
        let tall = laid.response.rect.height();
        if self.under_rows != tall {
            self.under_rows = tall;
            ui.request_repaint();
        }
    }

    /// The button, whose menu has the channels hidden and then the decoders. Its id.
    fn add_row(&mut self, ui: &mut Ui, palette: &Palette) -> Id {
        let words = RichText::new("+ Row").font(palette.labels.clone());
        let button = Button::new(words.color(palette.ink_2)).frame_when_inactive(false);
        let (response, _) = MenuButton::from_button(button).ui(ui, |ui| {
            self.hidden_items(ui);
            self.decoder_items(ui);
            self.shaping_items(ui);
        });
        let id = response.id;
        self.adds_from = Some(response.clone());
        response.on_hover_text("Show a hidden channel, or add a decoder");
        id
    }

    fn hidden_items(&mut self, ui: &mut Ui) {
        let hidden = self.hidden();
        if hidden.is_empty() {
            return;
        }
        ScrollArea::vertical().max_height(CHANNELS).show(ui, |ui| {
            for channel in hidden {
                let name = self.named()[channel].name.clone();
                if menu_item(ui, true, Button::new(name)) {
                    self.rows.set(channel, true);
                    self.reveal = Some(Reveal::Channels(vec![channel]));
                }
            }
        });
        ui.separator();
    }

    fn decoder_items(&mut self, ui: &mut Ui) {
        let decode = self.decoding.decode.as_ref().map(|(decode, _)| decode);
        if decode.is_some_and(|decode| decode.failure().is_some()) {
            if menu_item(ui, true, Button::new("Start with no decoders")) {
                self.decoding.problem = None;
                self.decode(ui.ctx(), Recipe::default());
            }
            return;
        }
        let settings = decode.and_then(|decode| decode.settings());
        // One that is still being bound takes none yet.
        let ready = decode.is_none() || settings.is_some();
        if menu_item(ui, ready, Button::new("Decoder…")) {
            self.add_decoder(ui);
        }
        if let Some(settings) = settings.filter(|settings| settings.can_switch)
            && menu_item(ui, true, Button::new(settings.switch))
            && let Some((decode, state)) = &mut self.decoding.decode
        {
            decode.switch_settings(state);
        }
    }

    /// What a capture that isn't saved can have besides.
    fn shaping_items(&mut self, ui: &mut Ui) {
        let idle = !self.saving();
        let Some(shaping) = self.stage.shaping_mut().filter(|s| s.derives()) else {
            return;
        };
        ui.separator();
        let words = "A channel worked out from others…";
        if menu_item(ui, idle, Button::new(words)) {
            shaping.derive();
        }
    }

    /// Opens the decoder dialog on what can be added, over a decode of none where nothing decodes.
    fn add_decoder(&mut self, ui: &Ui) {
        if self.decoding.decode.is_none() {
            self.decoding.problem = None;
            self.decode(ui.ctx(), Recipe::default());
        }
        if let Some((_, state)) = &mut self.decoding.decode {
            state.add_decoder(ui);
        }
    }

    /// In place of the rows, where none shows: says so, and has the button.
    pub(super) fn no_rows(&mut self, ui: &mut Ui, palette: &Palette) -> Id {
        ui.add_space((ui.available_height() / 2.0 - TALL).max(0.0));
        ui.vertical_centered(|ui| {
            ui.label(look::quiet(ui, "Choose a channel to display."));
            self.add_row(ui, palette)
        })
        .inner
    }
}
