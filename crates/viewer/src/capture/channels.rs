//! The channels' panel: a recording's channels, each with a tick that shows its row and the menu that
//! a right click on that opens.

use eframe::egui::{self, Ui};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::view::ChannelKind;

use super::{Capture, analog};
use crate::capture_list::Ticked;
use crate::capture_words::recording_about;
use crate::look;

impl Capture {
    /// Lays it out, and whether its cross was pressed.
    pub(super) fn channels_panel(&mut self, ui: &mut Ui, palette: &Palette) -> bool {
        let mut shut = false;
        look::head(ui, "Channels", None, |ui| {
            shut = look::cross(ui, palette);
        });
        look::page(ui);
        egui::ScrollArea::vertical()
            .id_salt("channels")
            .auto_shrink([false, false])
            .show(ui, |ui| self.recorded_channels(ui, palette));
        shut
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
        let of_kind = |&c: &usize| kind(self.channels[c].kind);
        let channels: Vec<usize> = (self.rows.order.iter().copied()).filter(of_kind).collect();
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
            self.rows.set(channel, ticked.shown);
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
            name: info.name.clone(),
            about,
            shown: self.rows.shows(channel),
        }
    }
}
