//! What can be done with the recording, under what it is in the sheet its name drops down.

use eframe::egui::{Id, Ui};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::icons::Mark;
use escapement_tickwave_egui::sheet::{Entry, group};

use crate::annotation_edit::Elsewhere;
use crate::capture::{Capture, NO_SETUP, Offer, SAVING, Saves, Stage, UNREAD};
use crate::command::{Command, Next};
use crate::help::Page;
use crate::keys;
use crate::links::links;

const ANNOTATIONS: &str = "In place of the notes and decoders shown";
const SETUP: &str =
    "Take the channels' names and order, and the decoders, of a recording you saved";
/// What the entry of `Capture::back_words` puts back.
const BACK: &str = "The stretch you see, the channels and the decoders. Your notes stay";
const SETTINGS_ALIKE: &str = "The decoders are as the recording has them";
const AS_IT_STANDS: &str = "The window, the rows' order, what is hidden and the persistence views";

/// Why some of it can't be done now, whatever is open.
#[derive(Clone, Copy, Default)]
pub struct Off {
    /// Why nothing can be asked now, where a dialog waits for its answer.
    pub asked: Option<&'static str>,
    /// Why nothing can be opened now, where nothing can.
    pub busy: Option<&'static str>,
}

/// Lays them out, with the way back to the list of as many recordings as are `listed` that it was
/// chosen from. `by`, which opened the sheet, has the focus back once the export's form is shut.
pub fn show(
    ui: &mut Ui,
    p: &Palette,
    by: Id,
    (capture, off, listed): (&mut Capture, Off, Option<usize>),
    pressed: &mut Vec<Command>,
) {
    // What saves them elsewhere needs them read.
    capture.read_notes(ui.ctx());
    capture.heed_presses(ui.ctx());
    ui.spacing_mut().item_spacing.y = 6.0;
    group(ui, p, |ui| {
        if let Some(count) = listed {
            let words = format!("Back to the list of {count} recordings");
            if Entry::new(Mark::Order, &words).off(off.busy).show(ui, p) {
                pressed.push(Command::List);
            }
        }
        files(ui, p, (capture, off), pressed);
    });
    group(ui, p, |ui| {
        turns(ui, p, capture);
        let words = capture.back_words();
        let back = Entry::new(Mark::Reset, words).says(Some(BACK));
        if back.off(capture.off(Offer::GoBack)).show(ui, p) {
            capture.go_back(ui.ctx());
        }
        settings(ui, p, capture);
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
    // Send has the copy with them in it.
    let alone = Entry::new(Mark::Save, "Save the notes and decoders on their own…");
    if alone.off(writes).waits(reading).show(ui, p) {
        pressed.push(Command::Save(Some(Elsewhere::Sidecar)));
    }
}

/// Undo and Redo, which say what each would.
fn turns(ui: &mut Ui, p: &Palette, capture: &mut Capture) {
    let ways = [
        (Mark::Undo, "Undo", keys::UNDO, false),
        (Mark::Redo, "Redo", keys::REDO, true),
    ];
    for (mark, word, key, forth) in ways {
        let does = capture.undoes(forth);
        let words = does.map_or_else(|| word.to_owned(), |does| format!("{word}: {does}"));
        let entry = Entry::new(mark, &words).key(Some(key));
        let off = capture.saving().then_some(SAVING);
        if entry.off(off).waits(does.is_none()).show(ui, p) {
            capture.undo(ui.ctx(), forth);
        }
    }
}

/// Whose settings the decoders have, where it has any of its own.
fn settings(ui: &mut Ui, p: &Palette, capture: &mut Capture) {
    let Some(settings) = capture.decoder_settings() else {
        return;
    };
    let off = (!settings.can_switch).then_some(SETTINGS_ALIKE);
    if Entry::new(Mark::Sliders, settings.switch)
        .off(off)
        .show(ui, p)
    {
        capture.switch_settings();
    }
}

/// What makes something else of it, and every key.
fn out(ui: &mut Ui, p: &Palette, by: Id, capture: &mut Capture, pressed: &mut Vec<Command>) {
    let picture = Entry::new(Mark::Channel, "Save a picture of this window…");
    if picture.off(capture.off(Offer::Picture)).show(ui, p) {
        capture.picture.ask(ui.ctx());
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
