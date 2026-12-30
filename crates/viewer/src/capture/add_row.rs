//! `+ Row`, under the last row's name: what can have a row and has none; and beside it, what is said
//! of the rows.

use eframe::egui::{Align, Button, Context, Id, Layout, RichText, Ui, vec2};
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_egui::icons::Mark;
use escapement_tickwave_egui::sheet::Entry;
use escapement_tickwave_egui::{OtherRows, Palette, RowAsk};

use super::off::{OPENING, SAVING, UNFINISHED};
use super::shelved::Reveal;
use super::{Capture, Offer, Stage};
use crate::capture_list::Shaping;
use crate::look;
use crate::source::Source;

/// Its least height under the rows.
pub(super) const TALL: f32 = 28.0;
/// Over the words beside it, so that the first line is level with its own.
const BESIDE: f32 = 6.0;
const WORKED_OUT: &str = "A current, a power or a difference";
const NOT_OF_AN_ADDRESS: &str =
    "Not of a recording read by its address: download it, then open the file";
const JOINS: &str = "On one time axis. You can drop it on the recording too";
const JOINS_EXPORT: &str = "Its folder, on one time axis. You can drop it on the recording too";

/// A way to a row besides those of the decoders and the channels hidden.
#[derive(Clone, Copy)]
enum Way {
    WorkedOut,
    /// Another recording's rows with these.
    Join {
        folder: bool,
    },
}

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

    /// The button. Its id.
    fn add_row(&mut self, ui: &mut Ui, palette: &Palette) -> Id {
        let words = RichText::new("+ Row").font(palette.labels.clone());
        let button = Button::new(words.color(palette.ink_2)).frame_when_inactive(false);
        let response = ui.add(button);
        let response = response.on_hover_text("A decoder, a hidden channel, or another row");
        if response.clicked() && !self.works.sheet.shut() {
            // The list has the decoders of a recording that has none, once a decode of none is bound.
            if self.decoding.decode.is_none() {
                self.decode(ui.ctx(), Recipe::default());
            }
            if let Some((_, state)) = &mut self.decoding.decode {
                state.add_row(&response);
            }
        }
        let id = response.id;
        self.adds_from = Some(response);
        id
    }

    /// The sheet that the button drops down, or a decoder's by its name, before the graph is drawn,
    /// which would have its Escape. What is shaped takes changes while `idle`.
    pub(super) fn decoders_sheet(&mut self, ctx: &Context, palette: &Palette, idle: bool) {
        let hidden = self.hidden();
        let own = self.own_ways(idle);
        let entries: Vec<Entry<'_>> = own.iter().map(|(_, entry)| *entry).collect();
        let typed = self.stage.shaping().map(Shaping::names).unwrap_or_default();
        let names: Vec<(usize, &str)> = typed.iter().map(|(c, n)| (*c, n.as_str())).collect();
        // A capture's rows move each by its own.
        let places = self.stage.shaping().is_none();
        let others = (OtherRows::new().names(&names).hidden(&hidden))
            .own(&entries)
            .places(places)
            .hides(true);
        let asked = match &mut self.decoding.decode {
            Some((decode, state)) => decode.sheet(ctx, palette, &self.viewer, state, &others),
            None => None,
        };
        match asked {
            None => {}
            Some(RowAsk::Shown(channels)) => self.show_rows(ctx, channels),
            Some(RowAsk::Own(way)) => self.go_own_way(own[way].0),
            Some(RowAsk::Placed(placing)) => self.place_rows(placing),
        }
    }

    /// The window's own ways to a row, as it stands.
    fn own_ways(&self, idle: bool) -> Vec<(Way, Entry<'static>)> {
        let mut ways = Vec::new();
        if self.choices().iter().any(|c| !c.added) {
            let words = "A channel worked out from others…";
            let entry = Entry::new(Mark::Worked, words).says(Some(WORKED_OUT));
            // Or a capture converts again.
            let busy = if self.saving() { SAVING } else { OPENING };
            let off = match (&self.stage, &self.source) {
                (Stage::Followed(_), _) => Some(UNFINISHED),
                (_, Source::Url(_)) => Some(NOT_OF_AN_ADDRESS),
                _ => (!idle).then_some(busy),
            };
            ways.push((Way::WorkedOut, entry.off(off)));
        }
        let off = self.off(Offer::Add).or(self.joins_off);
        for (words, says, folder) in [
            ("Add a recording to this one…", JOINS, false),
            ("Add a Logic 2 export to this one…", JOINS_EXPORT, true),
        ] {
            let entry = Entry::new(Mark::Join, words).says(Some(says));
            ways.push((Way::Join { folder }, entry.off(off)));
        }
        ways
    }

    fn go_own_way(&mut self, way: Way) {
        match way {
            Way::WorkedOut => self.works.sheet.open(),
            Way::Join { folder } => self.joins = Some(folder),
        }
    }

    /// Whether another recording can be opened to join this one, or why not now.
    pub fn enable_joins(&mut self, off: Option<&'static str>) {
        self.joins_off = off;
    }

    /// Has these channels shown, and brings their rows into sight.
    pub(super) fn show_rows(&mut self, ctx: &Context, channels: Vec<usize>) {
        for &channel in &channels {
            self.rows.set(channel, true);
        }
        self.reveal = Some(Reveal::Channels(channels));
        ctx.request_repaint();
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
