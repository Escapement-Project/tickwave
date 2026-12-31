//! The links to what tells of the program itself: under what can be done with a recording, and at the
//! foot of a tab with nothing open.

use eframe::egui::{Link, OpenUrl, Response, RichText, Ui};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_words::{Marked, of, tr, tr_mark};

use crate::command::Command;
use crate::help::{DOCUMENTATION, Page};

pub const DOCUMENTS: Marked = tr_mark!("Documentation");
pub const ABOUT: Marked = tr_mark!("About tickwave");
/// How far apart they stand.
pub const APART: f32 = 16.0;

/// The documentation, in the reader's browser, and About tickwave.
pub fn links(ui: &mut Ui, p: &Palette, pressed: &mut Vec<Command>) {
    ui.spacing_mut().item_spacing.x = APART;
    let documents = link(ui, p, of(DOCUMENTS));
    if documents.clicked() {
        ui.ctx().open_url(OpenUrl::new_tab(DOCUMENTATION));
        ui.close();
    }
    documents.on_hover_text(tr!("Opens {link} in your browser", link = DOCUMENTATION));
    if link(ui, p, of(ABOUT)).clicked() {
        pressed.push(Command::Help(Page::About));
        ui.close();
    }
}

pub fn link(ui: &mut Ui, p: &Palette, words: impl Into<RichText>) -> Response {
    ui.add(Link::new(words.into().color(p.ink).underline()))
}
