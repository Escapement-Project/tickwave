//! The Channels tab: a recording's channels, each with a tick that shows its row and the menu that
//! a right click on that opens; or the list that says what a converted capture's Save writes.

use eframe::egui::{self, RichText, Ui};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::view::ChannelKind;

use super::{Capture, analog};
use crate::capture_list::Listed;
use crate::capture_words::recording_about;
use crate::look;

/// A channel's row that says only whether it shows.
pub struct Ticked {
    pub channel: usize,
    name: String,
    about: String,
    pub shown: bool,
}

impl Ticked {
    /// The tick, what the channel is, and the button of its menu. Whether the tick changed, and
    /// where the menu goes once it's asked for.
    pub fn show(&mut self, ui: &mut Ui, palette: &Palette) -> (bool, Option<egui::Pos2>) {
        let row = |ui: &mut Ui| {
            let room = ui.available_width() - look::MORE - ui.spacing().item_spacing.x;
            let from_right = egui::Layout::right_to_left(egui::Align::Center);
            let from_left = egui::Layout::left_to_right(egui::Align::Center);
            let ticked = |ui: &mut Ui| {
                ui.label(look::quiet(ui, &self.about));
                let tick = |ui: &mut Ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                    let words = RichText::new(&self.name).font(palette.labels.clone());
                    ui.checkbox(&mut self.shown, words).changed()
                };
                ui.with_layout(from_left, tick).inner
            };
            let changed = look::cell(ui, room, |ui| ui.with_layout(from_right, ticked).inner);
            (changed, look::more(ui, &self.name))
        };
        look::entry(ui, |ui| ui.horizontal(row).inner)
    }
}

impl Capture {
    pub(super) fn channels_tab(
        &mut self,
        ui: &mut Ui,
        palette: &Palette,
        converting: bool,
    ) -> Listed {
        if self.stage.shaping().is_some() {
            return self.shaped_channels(ui, palette, converting);
        }
        look::head(ui, "Channels", None, |_| {});
        look::page(ui);
        egui::ScrollArea::vertical()
            .id_salt("channels")
            .auto_shrink([false, false])
            .show(ui, |ui| self.recorded_channels(ui, palette));
        Listed::default()
    }

    fn recorded_channels(&mut self, ui: &mut Ui, palette: &Palette) {
        self.section(ui, palette, "Analog and derived traces", analog);
        self.section(ui, palette, "Digital lanes", |kind| {
            kind == ChannelKind::Digital
        });
        self.section(ui, palette, "Unavailable to this version", |kind| {
            kind == ChannelKind::Unavailable
        });
    }

    fn section(
        &mut self,
        ui: &mut Ui,
        palette: &Palette,
        title: &str,
        kind: fn(ChannelKind) -> bool,
    ) {
        let channels = self.ordered(kind);
        if channels.is_empty() {
            return;
        }
        look::heading(ui, title);
        for channel in channels {
            self.channel_row(ui, palette, channel);
        }
    }

    fn channel_row(&mut self, ui: &mut Ui, palette: &Palette, channel: usize) {
        let mut ticked = self.ticked(channel);
        let (changed, menu) = ticked.show(ui, palette);
        if changed {
            self.set_shown(channel, ticked.shown);
        }
        if let Some(at) = menu {
            self.right_click.ask_row(at, channel);
        }
    }

    fn ticked(&self, channel: usize) -> Ticked {
        let info = &self.channels[channel];
        let about = match info.kind {
            ChannelKind::Unavailable => String::new(),
            ChannelKind::Derived { .. } => {
                recording_about(true, &info.unit).replacen("analog", "derived", 1)
            }
            kind => recording_about(kind == ChannelKind::Analog, &info.unit),
        };
        Ticked {
            channel,
            name: info.name.clone(),
            about,
            shown: self.shows(channel),
        }
    }

    /// The list of the capture as it is shaped. A channel taken shows in the plot, one not taken
    /// doesn't.
    fn shaped_channels(&mut self, ui: &mut Ui, palette: &Palette, converting: bool) -> Listed {
        let selection = self.state.selection.clone();
        let merge = self.stage.merging().is_some();
        // A merge's derived channels have no row of its own.
        let others: Vec<Ticked> = (0..self.channels.len())
            .filter(|&c| merge && self.stage.shaping().is_some_and(|s| !s.lists(c)))
            .map(|c| self.ticked(c))
            .collect();
        let Some(shaping) = self.stage.shaping_mut() else {
            return Listed::default();
        };
        let listed = shaping.list(ui, palette, (selection, others), converting);
        if let Some((channel, at)) = listed.menu {
            self.right_click.ask_row(at, channel);
        }
        for &(channel, shown) in listed.taken.iter().chain(&listed.shown) {
            self.set_shown(channel, shown);
        }
        if !listed.taken.is_empty() {
            self.show_derived();
        }
        listed
    }
}
