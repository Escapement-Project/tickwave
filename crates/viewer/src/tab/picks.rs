//! What the reader picks in a file dialog, or drops, and what is then done with it.

use std::borrow::Cow;
use std::io;
use std::path::{Path, PathBuf};

use eframe::egui::Context;
use escapement_tickwave_desktop::Stopped;
use escapement_tickwave_desktop::rfd::AsyncFileDialog;
use escapement_tickwave_words::tr;

use super::Tab;
use crate::capture::{Capture, Offer};
use crate::dialog::{Dialog, OPENS, Picked, Wants};
use crate::files::{self, Added, SIDECAR_ALONE, Taken};
use crate::folders::{filename, folder_name, own_files};
use crate::jobs::{landed, start};
use crate::navigation::OpenAt;
use crate::opening::Opens;
use crate::pick_list::Set;
use crate::shared::{Asked, Shared, What};
use crate::source::{self, Files, Hand, Item, items};
use crate::unzipping::Unzipping;
use crate::{merge, picker};

impl Tab {
    /// What the files named `names` open as, over what's shown.
    pub fn taken(&self, names: &[String]) -> Taken {
        let off = (self.capture.as_ref()).map_or(Some(SIDECAR_ALONE), |c| c.off(Offer::OpenNotes));
        files::taken(names, off.map_or(Ok(()), Err))
    }

    /// What the annotations dropped, the files at `paths`, are called, and why they don't go with what
    /// is shown, where they don't; `folder` names the one they are all of. Not of other files.
    pub fn refused(
        &self,
        paths: &[PathBuf],
        folder: Option<&str>,
    ) -> Option<(String, Cow<'static, str>)> {
        let names: Vec<String> = paths.iter().map(|p| filename(p)).collect();
        match self.taken(&names) {
            Taken::Refuse(say) if files::only_sidecars(&names) => {
                Some((files::together(&names, folder), say))
            }
            _ => None,
        }
    }

    /// The files the folder at `folder` holds itself, and its name; says why where it can't be
    /// read.
    pub fn read_folder(&mut self, folder: &Path) -> Option<(Vec<PathBuf>, Option<String>)> {
        match own_files(folder) {
            Ok(files) => Some((files, folder_name(folder))),
            Err(why) => {
                let why = tr!("Could not read {file}: {why}", file = folder.display(), why);
                self.unopen(filename(folder), why);
                None
            }
        }
    }

    /// A file dialog over the window, which starts in the open capture's folder, where it is a
    /// file's or a zip's.
    pub fn file_dialog(&self, frame: &eframe::Frame, title: &str) -> AsyncFileDialog {
        let dialog = AsyncFileDialog::new().set_parent(frame).set_title(title);
        let path = self.capture.as_ref().map(Capture::path);
        let folder = path.as_deref().and_then(Path::parent);
        match folder.filter(|folder| folder.is_absolute()) {
            Some(folder) => dialog.set_directory(folder),
            None => dialog,
        }
    }

    /// Waits for the answer of a file dialog that shows; or says why it doesn't.
    pub fn ask(&mut self, wants: Wants, picked: io::Result<Picked>) {
        match picked {
            Ok(picked) => self.dialog = Some(Dialog { wants, picked }),
            Err(why) => self.error = Some(tr!("Could not show the file dialog: {why}", why)),
        }
    }

    /// Files to open: a recording with its sidecar's files, or several recordings to choose from;
    /// or where `add`, to merge with the recording shown.
    pub fn pick_files(&mut self, ctx: &Context, frame: &eframe::Frame, add: bool) {
        let title = match add {
            true => tr!("Add a capture or recording to merge with this one"),
            false => tr!("Open tickwave recordings or a capture"),
        };
        let dialog = (self.file_dialog(frame, title))
            .add_filter(tr!("tickwave recording, sidecar, capture or zip"), &OPENS);
        let picked = picker::pick_files(ctx, dialog);
        self.ask(Wants::Files { add }, picked.map(Picked::Several));
    }

    /// A folder whose own files to open, or where `add`, to merge with the recording shown.
    pub fn pick_folder(&mut self, ctx: &Context, frame: &eframe::Frame, add: bool) {
        let title = match add {
            true => tr!("Add a Saleae export's folder to merge with this one"),
            false => tr!("Open a folder of tickwave recordings, or a Saleae export"),
        };
        let picked = picker::pick_folder(ctx, self.file_dialog(frame, title));
        self.ask(Wants::Folder { add }, picked.map(Picked::One));
    }

    pub fn pick_annotations(&mut self, ctx: &Context, frame: &eframe::Frame) {
        let Some(capture) = self.capture.as_ref().map(|capture| capture.source.clone()) else {
            return;
        };
        let dialog = (self.file_dialog(frame, tr!("Open annotations for this capture")))
            .add_filter(tr!("Annotation sidecar"), &["toml"]);
        let picked = picker::pick_file(ctx, dialog);
        self.ask(Wants::Annotations(capture), picked.map(Picked::One));
    }

    /// A recording whose channels' names and order and decoders the capture shaped takes.
    pub fn pick_setup(&mut self, ctx: &Context, frame: &eframe::Frame) {
        let dialog = (self.file_dialog(frame, tr!("Take names and decoders from a recording")))
            .add_filter(tr!("tickwave recording"), &["tickwave"]);
        let picked = picker::pick_file(ctx, dialog);
        self.ask(Wants::Setup, picked.map(Picked::One));
    }

    /// A WASM module, whose decoders the list of rows then offers.
    pub fn pick_module(&mut self, ctx: &Context, frame: &eframe::Frame) {
        let dialog = (self.file_dialog(frame, tr!("Load a module of decoders")))
            .add_filter(tr!("WASM module"), &["wasm"]);
        let picked = picker::pick_file(ctx, dialog);
        self.ask(Wants::Module, picked.map(Picked::One));
    }

    /// Asks where to write a repaired copy of the recording at `from`: beside it by default, as
    /// `<stem>-repaired.tickwave`.
    pub fn pick_repair(&mut self, ctx: &Context, frame: &eframe::Frame, from: PathBuf) {
        let stem = from.file_stem().unwrap_or_default().to_string_lossy();
        let mut dialog = (self.file_dialog(frame, tr!("Save a repaired copy")))
            .set_file_name(format!("{stem}-repaired.tickwave"))
            .add_filter(tr!("tickwave recording"), &["tickwave"]);
        if let Some(folder) = from.parent() {
            dialog = dialog.set_directory(folder);
        }
        let picked = picker::save_file(ctx, dialog);
        self.ask(Wants::Repair(from), picked.map(Picked::One));
    }

    /// Goes on with what the reader picked, once the dialog has closed.
    pub fn poll_dialog(&mut self, shared: &mut Shared, ctx: &Context) {
        let Some(answer) = self.dialog.as_ref().and_then(|d| d.picked.poll()) else {
            return;
        };
        let Some(Dialog { wants, .. }) = self.dialog.take() else {
            return;
        };
        match answer {
            Ok(Some(paths)) => self.picked(shared, ctx, wants, paths),
            Ok(None) => {}
            Err(Stopped) => self.error = Some(tr!("The file dialog stopped.").into()),
        }
    }

    pub fn picked(
        &mut self,
        shared: &mut Shared,
        ctx: &Context,
        wants: Wants,
        mut paths: Vec<PathBuf>,
    ) {
        let mut path = || paths.pop().unwrap_or_default();
        match wants {
            Wants::Files { add: true } => self.add(shared, ctx, paths, None),
            Wants::Files { add: false } => self.ask_for(shared, Files::of(items(paths), None)),
            Wants::Folder { add } => match (self.read_folder(&path()), add) {
                (Some((paths, name)), true) => self.add(shared, ctx, paths, name),
                (Some((paths, name)), false) => self.ask_for(shared, Files::of(items(paths), name)),
                (None, _) => {}
            },
            Wants::Annotations(capture) => self.open_source(
                shared,
                ctx,
                capture,
                Some(Hand::Path(path())),
                OpenAt::default(),
            ),
            Wants::Export(contents) => self.export(ctx, path(), contents),
            Wants::Repair(from) => self.repair(ctx, from, path()),
            Wants::ExportForm => {
                if let Some(form) = self.capture.as_mut().and_then(|c| c.exporting.as_mut()) {
                    form.start(ctx, path());
                }
            }
            Wants::Save => self.start_save(ctx, path()),
            Wants::Setup => {
                if let Some(capture) = &mut self.capture {
                    capture.read_setup(ctx, path());
                }
            }
            Wants::Module => {
                if let Some(problem) = shared.load_module(ctx, path(), false) {
                    self.error = Some(problem);
                }
            }
        }
    }

    /// Opens what `files` hold, as the Open page takes a set (`files::taken`): a recording with its
    /// sidecar, the pick list for several, a sidecar over the recording shown, a capture converted;
    /// or says why not.
    pub fn take(&mut self, shared: &mut Shared, ctx: &Context, files: Files) {
        let Files {
            items,
            folder,
            target,
        } = files;
        let names: Vec<String> = items.iter().map(|i| i.name.clone()).collect();
        let taken = self.taken(&names);
        let together = files::together(&names, folder.as_deref());
        let shown = self.capture.as_ref().map(|c| c.source.clone());
        match taken {
            Taken::Open { recording, sidecar } => {
                let Some(source) = items[recording].source() else {
                    return;
                };
                let jsonl: Vec<&Item> = sidecar.iter().skip(1).map(|&j| &items[j]).collect();
                let hand = (sidecar.first())
                    .and_then(|&h| source::hand(&items[h], &jsonl, &source.path()));
                self.open_source(shared, ctx, source, hand, target);
            }
            Taken::Pick { members, jsonl } => {
                self.error = None;
                let mut set = Set::of(&members, &jsonl, &items);
                set.target = target;
                self.set = Some(set);
            }
            Taken::Annotate { hand } => {
                if let Some(shown) = shown {
                    let hand = source::hand(&items[hand], &[], &shown.path());
                    let what = Opens {
                        over: hand.is_some(),
                        unasked: true,
                        ..Opens::of(&shown)
                    };
                    self.open_as(shared, ctx, what, (shown, hand), OpenAt::default());
                }
            }
            Taken::Convert => match files::capture(&names, folder.as_deref()) {
                Ok(chosen) => self.convert(shared, ctx, (chosen, items), target),
                Err(say) => self.unopen(together, say.into()),
            },
            Taken::Unzip { zips, rest } => {
                self.unzip(shared, ctx, &items, (&zips, &rest), folder, false);
                if let Some(unzipping) = &mut self.unzipping {
                    unzipping.target = target;
                }
            }
            Taken::Refuse(say) => self.unopen(together, say.into()),
        }
    }

    /// Unzips the zips among `items`; their files are then taken, or added to the merge where
    /// `adding`, with the `rest`.
    pub fn unzip(
        &mut self,
        shared: &mut Shared,
        ctx: &Context,
        items: &[Item],
        zips_and_rest: (&[usize], &[usize]),
        folder: Option<String>,
        adding: bool,
    ) {
        let started = Unzipping::start(ctx, items, zips_and_rest, folder, adding, &shared.spools);
        self.error = start(&mut self.unzipping, started);
    }

    /// Takes the zips' files once they are unzipped; where unzipping failed, says why.
    pub fn poll_unzip(&mut self, shared: &mut Shared, ctx: &Context) {
        let Some((unzipping, done)) = landed(&mut self.unzipping, |u| &u.result) else {
            return;
        };
        match done {
            Ok(Ok(items)) if unzipping.adding => {
                self.add_items(shared, ctx, items, unzipping.folder)
            }
            Ok(Ok(items)) => {
                let (folder, target) = (unzipping.folder, unzipping.target);
                let files = Files {
                    items,
                    folder,
                    target,
                };
                self.ask_for(shared, files);
            }
            Ok(Err(words)) => self.not_unzipped(shared, unzipping, words),
            Err(Stopped) => {
                let words = tr!(
                    "Unzipping {name} stopped without an answer.",
                    name = unzipping.names
                );
                self.not_unzipped(shared, unzipping, words);
            }
        }
    }

    /// Says `why` its files can't be had: here where they were to join what is shown, else in a tab of
    /// their own.
    fn not_unzipped(&mut self, shared: &mut Shared, unzipping: Unzipping, why: String) {
        if unzipping.adding {
            self.error = Some(why);
            return;
        }
        let (by, what) = (self.id, What::Unopened(unzipping.names, why));
        shared.asked.push(Asked { by, what });
    }

    /// Adds the files at `paths` to merge with what is shown, as the Open page's Add takes them
    /// (`files::added`): a recording joins as it is, a capture converts whole first, zips are
    /// unzipped first; or says why not, leaving what is shown. `folder` names the folder they
    /// are the files of, where one was chosen.
    pub fn add(
        &mut self,
        shared: &mut Shared,
        ctx: &Context,
        paths: Vec<PathBuf>,
        folder: Option<String>,
    ) {
        self.add_items(shared, ctx, items(paths), folder);
    }

    /// `add` over a set's files, files from a zip among them, `folder` the name of the folder or
    /// zip they came from.
    pub fn add_items(
        &mut self,
        shared: &mut Shared,
        ctx: &Context,
        items: Vec<Item>,
        folder: Option<String>,
    ) {
        let names: Vec<String> = items.iter().map(|i| i.name.clone()).collect();
        let (recordings, capture) = match files::added(&names, folder.as_deref()) {
            Added::Unzip { zips, rest } => {
                return self.unzip(shared, ctx, &items, (&zips, &rest), folder, true);
            }
            Added::Refuse(say) => {
                self.error = Some(say.into());
                return;
            }
            Added::Join {
                capture: Some(Err(say)),
                ..
            } => {
                self.error = Some(say.into());
                return;
            }
            Added::Join {
                recordings,
                capture,
            } => (recordings, capture.and_then(Result::ok)),
        };
        let Some(shown) = &self.capture else { return };
        let adding = merge::Adding {
            inputs: shown.merged_so_far(),
            recordings,
            capture,
            items,
        };
        self.merge(shared, ctx, adding);
    }
}
