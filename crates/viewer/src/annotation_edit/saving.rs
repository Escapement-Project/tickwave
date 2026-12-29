//! Where a document's notes are kept, and Save or another way to save them writes them there on a
//! worker.

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui;
use escapement_tickwave_desktop::Stopped;
use escapement_tickwave_desktop::rfd::AsyncFileDialog;
use escapement_tickwave_egui::view::format::annotations;
use escapement_tickwave_egui::view::format::header::Header;
use escapement_tickwave_files::{Staged, same_file};
use escapement_tickwave_import::convert::{Pass, Progress, Step};
use escapement_tickwave_import::merge::{self, trim::trim};
use escapement_tickwave_import::sidecar;

use super::{After, Document, Outcome, check, message};
use crate::annotation_bundle;
use crate::carry::Opens;
use crate::folders::filename;
use crate::merge::stem_of;
use crate::sidecar::Sidecar;
use crate::source::Source;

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
    /// The ticks `from` to `to` as a recording of their own, with the notes there in it.
    Stretch { from: i64, to: i64 },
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
    Stretch {
        from: i64,
        to: i64,
    },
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

    /// Whether `output` is without the agents' notes there are: only a copy ever is.
    fn leaves_agents(&self, output: Output) -> bool {
        let copies = matches!(output, Output::SidecarCopy | Output::RecordingCopy);
        copies && !self.agents_too && self.list.agents > 0
    }

    pub(super) fn save_elsewhere(
        &mut self,
        ctx: &egui::Context,
        frame: Option<&eframe::Frame>,
        to: Elsewhere,
    ) {
        let output = match (to, &self.home) {
            (Elsewhere::Sidecar, Home::File { placed: true }) => Output::SidecarCopy,
            // They are still on the capture, and Save keeps them where it writes.
            (Elsewhere::Sidecar, _) if self.leaves_agents(Output::SidecarCopy) => {
                Output::SidecarCopy
            }
            (Elsewhere::Sidecar, _) => Output::Sidecar,
            (Elsewhere::Copy, _) => Output::RecordingCopy,
            (Elsewhere::Stretch { from, to }, _) => Output::Stretch { from, to },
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
            Output::Stretch { .. } => ("Save the stretch", "Recording", "tickwave"),
        };
        let offered = self.offered(output);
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

    /// Where the dialog for `output` starts.
    pub(super) fn offered(&self, output: Output) -> PathBuf {
        let recording = self.capture.path();
        let named = |end: &str| {
            let stem = recording.file_stem().unwrap_or_default().to_string_lossy();
            recording.with_file_name(format!("{stem}-{end}.tickwave"))
        };
        match output {
            Output::Sidecar => sidecar::beside(&recording),
            Output::SidecarCopy => self.baseline.path.clone(),
            Output::RecordingCopy => {
                let sidecar = (&self.standing, &*self.gone);
                let kept = opening(&self.opens, &self.hand, sidecar, &self.home, &self.header);
                match kept.is_ok_and(|(hand, was, _)| as_it_came(&self.home, &was, &hand)) {
                    true => named("copy"),
                    false => named("annotated"),
                }
            }
            Output::Stretch { .. } => named("part"),
            Output::Recording => recording,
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
        let (standing, gone) = (Arc::clone(&self.standing), self.gone.clone());
        let leaves = self.leaves_agents(output);
        let capture = self.capture.clone();
        let viewer = Arc::clone(&self.viewer);
        let header = Arc::clone(&self.header);
        let hand = self.hand.clone();
        let opens = self.opens.clone();
        let home = self.home.clone();
        self.run(ctx, "write annotations", After::Other, move || {
            let (hand, mut sidecar, said) =
                opening(&opens, &hand, (&standing, &gone), &home, &header)?;
            if leaves {
                sidecar = Arc::new(without_agents(&sidecar, &hand, &header)?);
            }
            match output {
                Output::Sidecar => {
                    still_shown(&capture, &viewer)?;
                    // A sidecar of its own on disk is replaced; anything else is written new, with
                    // its includes, where it is to go, and over a file there once the reader says.
                    if home == (Home::File { placed: true }) {
                        sidecar.replace(&hand, &gone, |new| {
                            new.check_size(&hand)?;
                            check(&hand, &new.included(), &header, false).map(drop)
                        })?;
                    } else {
                        sidecar.copy_to(&path, &hand, over)?;
                    }
                    // As the next save reads the disk to check it: its includes in the file's
                    // order, which a bundle's need not be. The file itself isn't read back, as what
                    // an editor has saved there since isn't what this wrote.
                    let saved = Sidecar::including(path, hand);
                    Ok(Outcome::saved(
                        saved,
                        Home::File { placed: true },
                        said,
                        &header,
                    ))
                }
                Output::SidecarCopy => {
                    sidecar.copy_to(&path, &hand, over)?;
                    Ok(Outcome::Copied(path))
                }
                Output::Stretch { from, to } => {
                    // A recording with no notes gets none in its stretch.
                    let held = !annotations::hand_written_holds(&hand).is_empty();
                    let files = (held || !sidecar.files.is_empty())
                        .then(|| sidecar.bundle_files(hand.clone()));
                    trimmed(&capture, from..to, &path, files, over)
                }
                Output::Recording | Output::RecordingCopy => {
                    let expected = viewer.recording(|r| r.content_id());
                    let expected = expected.ok_or("Recording has no content ID.")?;
                    if output == Output::RecordingCopy && as_it_came(&home, &sidecar, &hand) {
                        annotation_bundle::copy(&capture, &path, expected, over)
                            .map_err(message)?;
                        return Ok(Outcome::Copied(path));
                    }
                    let files = sidecar.bundle_files(hand.clone());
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
                    Ok(Outcome::saved(
                        saved,
                        Home::Recording { at, has },
                        said,
                        &header,
                    ))
                }
            }
        });
    }
}

/// Whether `hand` adds nothing to a recording that has nothing of a sidecar: a copy is the file as it
/// is then.
fn as_it_came(home: &Home, baseline: &Sidecar, hand: &str) -> bool {
    let had = !matches!(
        home,
        Home::Recording {
            has: Has::Nothing,
            ..
        }
    );
    !had && baseline.files.is_empty() && baseline.hand == hand
}

/// The capture on disk is the one `viewer` shows.
fn still_shown(capture: &Source, viewer: &escapement_tickwave_egui::Viewer) -> Result<(), String> {
    let bytes = capture.bytes().map_err(message)?;
    let footer = annotation_bundle::footer(&*bytes).map_err(message)?;
    if viewer.recording(|r| r.content_id()) != Some(footer.header.content_id) {
        return Err("The capture changed on disk. Reopen it before saving.".into());
    }
    Ok(())
}

/// `sidecar` without the notes of agents, where its files check with `hand` then.
fn without_agents(sidecar: &Sidecar, hand: &str, header: &Header) -> Result<Sidecar, String> {
    let mut sidecar = sidecar.clone();
    sidecar::take_agents(&mut sidecar.files);
    match check(hand, &sidecar.included(), header, true) {
        Ok(_) => Ok(sidecar),
        Err(why) => Err(format!(
            "Without the agents' notes, the sidecar doesn't check: {why}"
        )),
    }
}

/// `hand` with how the recording opens as `opens` has it, the sidecar it goes in, `standing` without
/// the notes `gone`, and what Save says of it.
fn opening(
    opens: &Opens,
    hand: &str,
    (standing, gone): (&Arc<Sidecar>, &[String]),
    home: &Home,
    header: &Header,
) -> Result<(String, Arc<Sidecar>, Option<String>), String> {
    let (hand, view) = opens.kept_in(hand, header)?;
    let (hand, laid) = opens.laid_in(&hand, &standing.included(), header)?;
    // A program may have written to a file it includes since: that's no change to what the person
    // wrote, which is checked with the includes as they are now.
    let sidecar = match home {
        Home::File { placed: true } => {
            let now = Sidecar::including(standing.path.clone(), hand.clone()).without(gone);
            Arc::new(Sidecar {
                hand: standing.hand.clone(),
                ..now
            })
        }
        _ => Arc::clone(standing),
    };
    sidecar.check_size(&hand)?;
    check(&hand, &sidecar.included(), header, false)?;
    let said: Vec<String> = view.into_iter().chain(laid).collect();
    let said = (!said.is_empty()).then(|| said.join(" "));
    Ok((hand, sidecar, said))
}

/// The editor's worker shows no passes.
struct Unseen;

impl Progress for Unseen {
    fn start(&self, _: Pass<'_>, _: u64) -> Step {
        Arc::new(|_| {})
    }
}

/// Writes the ticks `stretch` of the recording `capture` holds, with what of its sidecar `files` lies
/// there, at `path`; over a file there where `over`.
fn trimmed(
    capture: &Source,
    stretch: Range<i64>,
    path: &Path,
    files: Option<BTreeMap<String, String>>,
    over: bool,
) -> Result<Outcome, String> {
    if over && same_file(&capture.path(), path) {
        return Err("The stretch can't take the place of the recording it's cut from.".into());
    }
    let open = || {
        let bytes = capture.input();
        let bytes = bytes.map_err(|e| merge::Error::Io(capture.name(), e))?;
        let mut input = merge::Input::read(bytes, stem_of(&capture.name()))?;
        input.bundled = files.clone();
        Ok(input)
    };
    let out = match over {
        true => Staged::replacing(path),
        false => Staged::creating(path),
    };
    let mut out = out.map_err(message)?;
    let done = trim(&open, stretch, &filename(path), &Unseen, out.file()).map_err(message)?;
    out.place().map_err(message)?;
    let mut said = format!("Saved {}", path.display());
    let notes = |n: usize| format!("{n} annotation{}", if n == 1 { "" } else { "s" });
    if done.kept > 0 {
        said += &format!(", with {}", notes(done.kept));
    }
    for note in &done.notes {
        said += &format!(". {note}");
    }
    Ok(Outcome::Trimmed(said))
}
