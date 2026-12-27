//! Where a document's notes are kept, and Save or another way to save them writes them there on a
//! worker.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui;
use escapement_tickwave_desktop::Stopped;
use escapement_tickwave_desktop::rfd::AsyncFileDialog;
use escapement_tickwave_import::sidecar;

use super::{After, Document, Outcome, check, message};
use crate::annotation_bundle;
use crate::folders::filename;
use crate::sidecar::Sidecar;

/// Where a document's notes are kept, and Save writes them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Home {
    /// A sidecar of its own at the baseline's path, on disk there where `placed`. One read by its
    /// address or from a zip isn't, and the first Save asks where.
    File { placed: bool },
    /// The recording's file `at`; None for a recording read by its address or from a zip, whose
    /// first Save asks where.
    Recording { at: Option<PathBuf>, has: Has },
}

/// What of a document's notes the recording's file has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Has {
    /// None: they were started here.
    Nothing,
    /// Those it opened with, as the viewer has them.
    Opened,
    /// Those Save has put there since, which the viewer's own reading of the file doesn't have.
    Saved,
}

/// Another way to save the notes than Save's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Elsewhere {
    /// The sidecar as a file of its own, which Save writes from then on where the notes were in
    /// the recording.
    Sidecar,
    /// A copy of the recording with the notes in it.
    Copy,
}

/// What a write leaves, and where Save then writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    /// The sidecar as a file of its own, which Save writes from then on.
    Sidecar,
    /// The recording with the notes in it, which Save writes from then on.
    Recording,
    /// A copy of the sidecar and its includes.
    SidecarCopy,
    /// A copy of the recording with the notes in it.
    RecordingCopy,
}

impl Document {
    /// Save: the notes where they are kept, or, for what is on no disk, where a file dialog says.
    pub(super) fn save(&mut self, ctx: &egui::Context, frame: Option<&eframe::Frame>) {
        let (output, to) = match &self.home {
            Home::File { placed } => (Output::Sidecar, placed.then(|| self.baseline.path.clone())),
            Home::Recording { at, .. } => (Output::Recording, at.clone()),
        };
        match to {
            Some(path) => self.write(ctx, path, output, false),
            None => self.save_where(ctx, frame, output),
        }
    }

    pub(super) fn save_elsewhere(
        &mut self,
        ctx: &egui::Context,
        frame: Option<&eframe::Frame>,
        to: Elsewhere,
    ) {
        let output = match (to, &self.home) {
            (Elsewhere::Sidecar, Home::File { placed: true }) => Output::SidecarCopy,
            (Elsewhere::Sidecar, _) => Output::Sidecar,
            (Elsewhere::Copy, _) => Output::RecordingCopy,
        };
        self.save_where(ctx, frame, output);
    }

    /// Asks where `output` goes: a file dialog that starts beside the recording, or the sidecar it
    /// copies, and in the Downloads folder for one read by its address.
    fn save_where(&mut self, ctx: &egui::Context, frame: Option<&eframe::Frame>, output: Output) {
        #[cfg(test)]
        if let Some(to) = crate::testing::save_to(ctx) {
            return self.write(ctx, to, output, true);
        }
        let (title, kind, extension) = match output {
            Output::Sidecar | Output::SidecarCopy => ("Save sidecar", "Annotation sidecar", "toml"),
            Output::Recording | Output::RecordingCopy => {
                ("Save recording", "Recording", "tickwave")
            }
        };
        let recording = self.capture.path();
        let offered = match output {
            Output::Sidecar => sidecar::beside(&recording),
            Output::SidecarCopy => self.baseline.path.clone(),
            Output::Recording => recording,
            Output::RecordingCopy => {
                let stem = recording.file_stem().unwrap_or_default().to_string_lossy();
                recording.with_file_name(format!("{stem}-annotated.tickwave"))
            }
        };
        let mut dialog = AsyncFileDialog::new()
            .set_title(title)
            .set_file_name(filename(&offered))
            .add_filter(kind, &[extension]);
        if let Some(frame) = frame {
            dialog = dialog.set_parent(frame);
        }
        let beside = offered.parent().filter(|p| p.is_absolute());
        if let Some(folder) = beside
            .map(Path::to_owned)
            .or_else(crate::folders::downloads)
        {
            dialog = dialog.set_directory(folder);
        }
        match crate::picker::save_file(ctx, dialog) {
            Ok(picked) => self.dialog = Some((picked, output)),
            Err(error) => self.problem = Some(format!("Could not show the file dialog: {error}")),
        }
    }

    pub(super) fn poll_dialog(&mut self, ctx: &egui::Context) {
        let Some(picked) = self.dialog.as_ref().and_then(|(picked, _)| picked.poll()) else {
            return;
        };
        let Some((_, output)) = self.dialog.take() else {
            return;
        };
        // The dialog asked before it gave a file that is there: Linux's portal, Windows' and
        // macOS' dialogs each do.
        match picked {
            Ok(Some(path)) => self.write(ctx, path, output, true),
            Ok(None) => {}
            Err(Stopped) => self.problem = Some("The file dialog stopped.".into()),
        }
    }

    /// Writes `output` at `path`; over a file there where `over`, as the reader said to replace it,
    /// in the save dialog or the editor's own ask.
    pub(super) fn write(&mut self, ctx: &egui::Context, path: PathBuf, output: Output, over: bool) {
        let baseline = Arc::clone(&self.baseline);
        let capture = self.capture.clone();
        let viewer = Arc::clone(&self.viewer);
        let header = Arc::clone(&self.header);
        let mut hand = self.hand.clone();
        let opens = self.opens.clone();
        let home = self.home.clone();
        self.run(ctx, "write annotations", After::Other, move || {
            if let Output::Recording | Output::RecordingCopy = output {
                hand = opens.kept_in(&hand, &header)?;
            }
            // A program may have written to a file it includes since: that's no change to what the
            // person wrote, which is checked with the includes as they are now.
            let baseline = match home {
                Home::File { placed: true } => Arc::new(Sidecar {
                    hand: baseline.hand.clone(),
                    ..Sidecar::including(baseline.path.clone(), hand.clone())
                }),
                _ => baseline,
            };
            baseline.check_size(&hand)?;
            check(&hand, &baseline.included(), &header, false)?;
            match output {
                Output::Sidecar => {
                    let source = capture.bytes().map_err(message)?;
                    let id = annotation_bundle::footer(&*source)
                        .map_err(message)?
                        .header
                        .content_id;
                    if viewer.recording(|r| r.content_id()) != Some(id) {
                        return Err("The capture changed on disk. Reopen it before saving.".into());
                    }
                    // A sidecar of its own on disk is replaced; anything else is written new, with
                    // its includes, where it is to go, and over a file there once the reader says.
                    if home == (Home::File { placed: true }) {
                        baseline.replace(&hand, |new| {
                            new.check_size(&hand)?;
                            check(&hand, &new.included(), &header, false).map(drop)
                        })?;
                    } else {
                        baseline.copy_to(&path, &hand, over)?;
                    }
                    // As the next save reads the disk to check it: its includes in the file's
                    // order, which a bundle's need not be. The file itself isn't read back, as what
                    // an editor has saved there since isn't what this wrote.
                    let saved = Sidecar::including(path, hand);
                    Ok(Outcome::saved(saved, Home::File { placed: true }, &header))
                }
                Output::SidecarCopy => {
                    baseline.copy_to(&path, &hand, over)?;
                    Ok(Outcome::Copied(path))
                }
                Output::Recording | Output::RecordingCopy => {
                    let expected = viewer
                        .recording(|r| r.content_id())
                        .ok_or("Recording has no content ID.")?;
                    let files = baseline.bundle_files(hand.clone());
                    let written = match &home {
                        Home::Recording { at: Some(at), has } if output == Output::Recording => {
                            let held = (*has != Has::Nothing).then_some(&*baseline);
                            annotation_bundle::put_in(at, expected, held, files)
                        }
                        _ => annotation_bundle::write(&capture, &path, expected, files, over),
                    }
                    .map_err(message)?;
                    if output == Output::RecordingCopy {
                        return Ok(Outcome::Copied(path));
                    }
                    // As the next save reads the file to check it, under the name it would have.
                    let saved = Sidecar {
                        path: baseline.path.clone(),
                        ..written
                    };
                    let (at, has) = (Some(path), Has::Saved);
                    Ok(Outcome::saved(saved, Home::Recording { at, has }, &header))
                }
            }
        });
    }
}
