//! What a tab writes: the recording or its notes, an export, a picture, a repaired copy; and what it
//! serves to a browser.

use std::path::PathBuf;

use eframe::egui::Context;
use escapement_tickwave_desktop::{Pending, Stopped};

use super::Tab;
use crate::annotation_edit::{Elsewhere, NOTHING_TO_SAVE};
use crate::capture::{Capture, Offer, Saved, Saves, Stage};
use crate::dialog::{Contents, Picked, Wants};
use crate::folders::filename;
use crate::jobs::{landed, start};
use crate::navigation::OpenAt;
use crate::repairing::Repairing;
use crate::shared::Shared;
#[cfg(test)]
use crate::testing;
use crate::{export_form, picker, recent};

impl Tab {
    /// Asks where to write `contents`, offering `name`.
    pub fn save_export(
        &mut self,
        ctx: &Context,
        frame: &eframe::Frame,
        name: String,
        contents: Contents,
    ) {
        #[cfg(test)]
        if let Some(to) = testing::save_to(ctx) {
            return self.export(ctx, to.with_file_name(name), contents);
        }
        let (title, kinds) = match &contents {
            Contents::Picture(taken) => ("Save a picture of the plot", taken.kinds().collect()),
            Contents::Text(_) if name.ends_with(".tsv") => {
                ("Save decoded data", vec![("Tab-separated values", "tsv")])
            }
            Contents::Text(_) => ("Save decoded data", vec![("Text", "txt")]),
        };
        let mut dialog = self.file_dialog(frame, title).set_file_name(name);
        for (kind, extension) in kinds {
            dialog = dialog.add_filter(kind, &[extension]);
        }
        let picked = picker::save_file(ctx, dialog);
        self.ask(Wants::Export(contents), picked.map(Picked::One));
    }

    /// The export's form, while it is open: Export asks where, and then writes.
    pub fn export_form(
        &mut self,
        shared: &mut Shared,
        ctx: &Context,
        frame: &eframe::Frame,
        theme: usize,
    ) {
        let idle = self.dialog.is_none();
        let Some(capture) = &mut self.capture else {
            return;
        };
        let Some(form) = &mut capture.exporting else {
            return;
        };
        let export = form.show(ctx, &shared.palettes[theme], idle);
        if form.gone(ctx) {
            capture.exporting = None;
            // A file named in a dialog still open is not the next form's.
            (self.dialog).take_if(|dialog| matches!(dialog.wants, Wants::ExportForm));
            return;
        }
        if !export {
            return;
        }
        let (name, format) = form.offers();
        #[cfg(test)]
        if let Some(to) = testing::save_to(ctx) {
            return form.start(ctx, to.with_file_name(name));
        }
        let (title, kind) = match format {
            export_form::Format::Vcd => ("Export a VCD", "VCD"),
            export_form::Format::Sr => ("Export a sigrok session file", "sigrok session"),
        };
        let dialog = (self.file_dialog(frame, title))
            .set_file_name(name)
            .add_filter(kind, &[format.extension()]);
        let picked = picker::save_file(ctx, dialog);
        self.ask(Wants::ExportForm, picked.map(Picked::One));
    }

    /// Saves the notes, or the capture shaped, whichever Save writes now, or the notes where `to`
    /// says. A Save that can't, though there is something to save, says why.
    pub fn save(
        &mut self,
        shared: &mut Shared,
        ctx: &Context,
        frame: &eframe::Frame,
        to: Option<Elsewhere>,
    ) {
        let asked = self.asked(shared);
        let Some(capture) = &mut self.capture else {
            return;
        };
        let saves = match to {
            Some(to) => {
                let offer = match to {
                    Elsewhere::Stretch { .. } => Offer::Trim,
                    _ => Offer::CopyNotes,
                };
                capture.off(offer).map_or(Ok(Saves::Notes), Err)
            }
            None => capture.to_save(),
        };
        match asked.map_or(saves, Err) {
            Ok(Saves::Capture) => self.save_capture(ctx, frame),
            Ok(Saves::Notes) => {
                capture.save_notes(ctx, Some(frame), to);
                self.error = None;
            }
            Err(NOTHING_TO_SAVE) => {}
            Err(why) => self.error = Some(why.into()),
        }
    }

    /// Save on the capture bar: where the list can be saved, asks where, offering where the last
    /// Save wrote, `<stem>.tickwave` beside the capture or a merge's name beside its first
    /// recording; where it can't, the toolbar says why.
    pub fn save_capture(&mut self, ctx: &Context, frame: &eframe::Frame) {
        let Some(capture) = &mut self.capture else {
            return;
        };
        if !capture.save_check() {
            return;
        }
        #[cfg(test)]
        if let Some(to) = testing::save_to(ctx) {
            return self.start_save(ctx, to);
        }
        let destination = capture.save_destination();
        let title = match capture.stage.merging() {
            Some(_) => "Save the merge as a recording",
            None => "Save the capture as a recording",
        };
        let mut dialog = (self.file_dialog(frame, title))
            .set_file_name(filename(&destination))
            .add_filter("tickwave recording", &["tickwave"]);
        if let Some(folder) = destination.parent().filter(|p| p.is_absolute()) {
            dialog = dialog.set_directory(folder);
        }
        let picked = picker::save_file(ctx, dialog);
        self.ask(Wants::Save, picked.map(Picked::One));
    }

    /// Saves the shaped capture or merge to `destination`, the toolbar's line saying why where it
    /// can't.
    pub fn start_save(&mut self, ctx: &Context, destination: PathBuf) {
        if let Some(capture) = &mut self.capture {
            capture.start_save(ctx, destination);
        }
    }

    /// Shows the recording Save wrote, once it has, with the capture or merge it came from kept for
    /// Shape again.
    pub fn poll_save(&mut self, shared: &mut Shared, ctx: &Context) {
        let done = self.capture.as_mut().and_then(Capture::poll_save);
        let Some((mut saved, written)) = done else {
            return;
        };
        let Some(shaped) = self.capture.take() else {
            return;
        };
        saved.keep_fitted(shared.settings.keep_values_fitted);
        saved.carry_view(&shaped);
        saved.stage = Stage::Saved(Saved {
            again: Box::new(shaped),
            written,
        });
        if let Some(place) = saved.source.file().and_then(recent::file) {
            self.kept(shared, |recent| recent.add(&place));
        }
        self.show(ctx, saved);
    }

    /// Shape again: the recording Save wrote put away for the capture or merge it came from, with
    /// its list and its view's shape as they were.
    pub fn shape_again(&mut self, shared: &mut Shared, ctx: &Context) {
        let Some(saved) = self.capture.as_mut().and_then(|c| c.stage.take_saved()) else {
            return;
        };
        self.keep_left(shared);
        let mut again = *saved.again;
        if let Some(shown) = &self.capture {
            again.carry_view(shown);
        }
        self.show(ctx, again);
    }

    pub fn export(&mut self, ctx: &Context, path: PathBuf, contents: Contents) {
        let started = Pending::spawn(ctx, "tickwave export", move || {
            let refused =
                |why: &dyn std::fmt::Display| format!("Could not save {}: {why}", filename(&path));
            let bytes = match contents {
                Contents::Text(text) => text.into_bytes(),
                Contents::Picture(taken) => taken.written(&path).map_err(|why| refused(&why))?,
            };
            escapement_tickwave_files::write(&path, &bytes).map_err(|why| refused(&why))
        });
        let started = started.map_err(|why| format!("Could not start the export: {why}"));
        self.error = start(&mut self.saving, started);
    }

    /// The file a repaired copy is offered of: one that didn't open for being cut off, or the one
    /// followed once nothing more comes, while the row says that rather than something of another.
    pub fn to_repair(&self) -> Option<PathBuf> {
        let says = self.opening.is_none() && self.unzipping.is_none() && self.error.is_none();
        let followed = self.capture.as_ref().filter(|_| says);
        (self.repairable.clone()).or_else(|| followed?.repairable())
    }

    /// Writes a repaired copy of the recording at `from` to `to`, then opens the copy; of one
    /// followed, as its finished recording.
    pub fn repair(&mut self, ctx: &Context, from: PathBuf, to: PathBuf) {
        self.error = start(&mut self.repairing, Repairing::start(ctx, from, to));
    }

    /// Opens the repaired copy once it is written; where the repair failed, says why.
    pub fn poll_repair(&mut self, shared: &mut Shared, ctx: &Context) {
        let Some((repairing, done)) = landed(&mut self.repairing, |r| &r.result) else {
            return;
        };
        match done {
            Ok(Ok(())) => {
                self.repairable = None;
                let followed =
                    (self.capture.as_mut()).filter(|c| c.follows() == Some(&*repairing.from));
                match followed {
                    Some(capture) => {
                        let place = recent::file(&repairing.to);
                        capture.finish_as(repairing.to);
                        if let Some(place) = place {
                            self.kept(shared, |recent| recent.add(&place));
                        }
                    }
                    None => self.open(shared, ctx, repairing.to, None, OpenAt::default()),
                }
            }
            Ok(Err(words)) => self.error = Some(words),
            Err(Stopped) => {
                let name = filename(&repairing.from);
                self.error = Some(format!("The repair of {name} stopped without an answer."));
            }
        }
    }

    /// Lets go of what stopped being served, and says why where the command failed.
    pub fn poll_served(&mut self) {
        self.served.retain_mut(|served| {
            let ended = served.ended();
            if let Some(Some(why)) = &ended {
                self.error = Some(unserved(why));
            }
            ended.is_none()
        });
    }

    pub fn poll_export(&mut self) {
        let Some((_, saved)) = landed(&mut self.saving, |saving| saving) else {
            return;
        };
        match saved {
            Ok(Ok(())) => {}
            Ok(Err(problem)) => self.error = Some(problem),
            Err(Stopped) => self.error = Some("The export writer stopped.".into()),
        }
    }

    /// What the capture asks of the window: a file to write, a page to serve, or a module of
    /// decoders.
    pub fn hand_on(&mut self, shared: &mut Shared, ctx: &Context, frame: &eframe::Frame) {
        if self.saving.is_none()
            && self.dialog.is_none()
            && let Some((name, contents)) = self.capture.as_mut().and_then(exported)
        {
            self.save_export(ctx, frame, name, contents);
        }
        if let Some(to) = self.capture.as_mut().and_then(Capture::take_stretch) {
            self.save(shared, ctx, frame, Some(to));
        }
        if let Some(serve) = self.capture.as_mut().and_then(Capture::take_serve) {
            match serve.start(ctx) {
                Ok(served) => self.served.push(served),
                Err(why) => self.error = Some(unserved(&why)),
            }
        }
        if self.dialog.is_none()
            && !shared.loading()
            && (self.capture.as_mut()).is_some_and(Capture::take_module_asked)
        {
            self.pick_module(ctx, frame);
        }
    }
}

fn unserved(why: &dyn std::fmt::Display) -> String {
    format!("Could not open the recording in the browser: {why}")
}

/// What `capture` has to save beside itself, and the name it offers: the decoder panel's rows or
/// lines, or the picture View asked for.
fn exported(capture: &mut Capture) -> Option<(String, Contents)> {
    if let Some(export) = capture.take_export() {
        return Some((export.filename, Contents::Text(export.text)));
    }
    let picture = capture.picture.take()?;
    let name = capture.source.name();
    let stem = name.strip_suffix(".tickwave").unwrap_or(&name);
    Some((format!("{stem}.png"), Contents::Picture(Box::new(picture))))
}
