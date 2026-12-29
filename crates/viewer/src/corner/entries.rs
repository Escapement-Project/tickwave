//! What can be done with the recording, under what it is in the sheet its name drops down.

use eframe::egui::{Id, Ui};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::icons::Mark;
use escapement_tickwave_egui::sheet::{Entry, group};

use crate::annotation_edit::Elsewhere;
use crate::capture::{Capture, NO_SETUP, Offer, Saves, Stage, UNREAD};
use crate::command::{Command, Next};
use crate::help::Page;
use crate::keys;
use crate::links::links;
use crate::picture::Picture;

const ANNOTATIONS: &str = "In place of the notes and decoders shown";
const ADD: &str = "Add a capture or recording to merge with this one";
const SETUP: &str =
    "Take the channels' names and order, and the decoders, of a recording you saved";
/// What the entry of `Capture::back_words` puts back.
const BACK: &str = "The stretch you see, the channels and the decoders. Your notes stay";
const AS_IT_STANDS: &str = "The window, the rows' order, what is hidden and the persistence views";
const OPENING: &str = "Something is still opening";

/// Why some of it can't be done now, whatever is open.
#[derive(Clone, Copy, Default)]
pub struct Off {
    /// Why nothing can be asked now, where a dialog waits for its answer.
    pub asked: Option<&'static str>,
    /// Why nothing can be opened now, where nothing can.
    pub busy: Option<&'static str>,
    pub opening: bool,
}

/// Lays them out. `by`, which opened the sheet, has the focus back once the export's form is shut.
pub fn show(
    ui: &mut Ui,
    p: &Palette,
    by: Id,
    (capture, off): (&mut Capture, Off),
    pressed: &mut Vec<Command>,
) {
    // What saves them elsewhere needs them read.
    capture.read_notes(ui.ctx());
    ui.spacing_mut().item_spacing.y = 6.0;
    group(ui, p, |ui| files(ui, p, (capture, off), pressed));
    group(ui, p, |ui| rows(ui, p, (capture, off), pressed));
    group(ui, p, |ui| {
        let words = capture.back_words();
        let back = Entry::new(Mark::Back, words).says(Some(BACK));
        if back.off(capture.off(Offer::GoBack)).show(ui, p) {
            capture.go_back(ui.ctx());
        }
    });
    group(ui, p, |ui| out(ui, p, by, capture, pressed));
    group(ui, p, |ui| {
        let settings = Entry::new(Mark::Setup, "Settings…").key(Some(keys::SETTINGS));
        if settings.show(ui, p) {
            pressed.push(Command::Settings);
        }
    });
    group(ui, p, |ui| {
        ui.add_space(6.0);
        ui.horizontal(|ui| links(ui, p, pressed));
    });
}

/// What opens in its place or beside it, and what writes its notes elsewhere.
fn files(ui: &mut Ui, p: &Palette, (capture, off): (&Capture, Off), pressed: &mut Vec<Command>) {
    let another = Entry::new(Mark::File, "Open another…").key(Some(keys::OPEN));
    if another.off(off.busy).show(ui, p) {
        pressed.push(Command::Open(Next::Pick));
    }
    let setup = capture.off(Offer::SetUp);
    if setup != Some(NO_SETUP) {
        let words = "Take names and decoders from a recording…";
        let take = Entry::new(Mark::Copy, words).says(Some(SETUP));
        if take.off(setup.or(off.busy)).show(ui, p) {
            pressed.push(Command::Setup);
        }
    }
    // What isn't a recording yet has its notes from its editor alone, and Save writes them.
    if capture.stage.shaping().is_some() {
        return;
    }
    let annotations = Entry::new(Mark::Note, "Open annotations from a file…");
    let reads = capture.off(Offer::OpenNotes).or(off.busy);
    if annotations.says(Some(ANNOTATIONS)).off(reads).show(ui, p) {
        pressed.push(Command::Open(Next::Annotations));
    }
    if matches!(capture.stage, Stage::Saved(_)) {
        let again = Entry::new(Mark::Scissors, "Shape again");
        if again.off(off.asked).show(ui, p) {
            pressed.push(Command::Open(Next::ShapeAgain));
        }
    }
    // With something changed, Save stands beside the name, with these behind it.
    if capture.editing_changed() {
        return;
    }
    if capture.to_save() == Ok(Saves::Notes) {
        let save = Entry::new(Mark::Save, "Save how it opens").key(Some(keys::SAVE));
        if save.says(Some(AS_IT_STANDS)).off(off.asked).show(ui, p) {
            pressed.push(Command::Save(None));
        }
    }
    let writes = capture.off(Offer::CopyNotes).or(off.asked);
    let reading = writes == Some(UNREAD);
    let writes = writes.filter(|_| !reading);
    for (words, to) in [
        (
            "Save the notes and decoders on their own…",
            Elsewhere::Sidecar,
        ),
        (
            "Save a copy of the recording with the notes…",
            Elsewhere::Copy,
        ),
    ] {
        let save = Entry::new(Mark::Save, words).off(writes).waits(reading);
        if save.show(ui, p) {
            pressed.push(Command::Save(Some(to)));
        }
    }
}

/// What adds to its rows, and the panel of its channels.
fn rows(ui: &mut Ui, p: &Palette, (capture, off): (&mut Capture, Off), pressed: &mut Vec<Command>) {
    let opening = off.opening.then_some(OPENING);
    let add = capture.off(Offer::Add).or(off.busy).or(opening);
    for (words, folder) in [
        ("Add a recording to this one…", false),
        ("Add a Logic 2 export to this one…", true),
    ] {
        if Entry::new(Mark::Join, words)
            .says(Some(ADD))
            .off(add)
            .show(ui, p)
        {
            pressed.push(Command::Open(Next::Add { folder }));
        }
    }
    let channels = Entry::new(Mark::Order, "Channels").on(capture.channels_open);
    if channels.show(ui, p) {
        capture.channels_open = !capture.channels_open;
    }
}

/// What makes something else of it, and every key.
fn out(ui: &mut Ui, p: &Palette, by: Id, capture: &mut Capture, pressed: &mut Vec<Command>) {
    let picture = Entry::new(Mark::Channel, "Save a picture of this window…");
    if picture.off(capture.off(Offer::Picture)).show(ui, p) {
        capture.picture = Picture::Asked;
    }
    let export = Entry::new(Mark::Copy, "Export as VCD or sigrok…");
    if export.off(capture.off(Offer::Export)).show(ui, p) {
        capture.exporting = Some(capture.export_form(by));
    }
    let every = Entry::new(Mark::Keyboard, "Keys").key(Some(keys::EVERY));
    if every.show(ui, p) {
        pressed.push(Command::Help(Page::Keys));
    }
}
