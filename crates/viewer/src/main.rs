#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod annotation_bundle;
mod annotation_edit;
mod capture;
mod explain;
mod facts;
#[cfg(feature = "figures")]
mod figures;
mod files;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "no control opens an address yet")
)]
mod http;
mod lines;
mod measurements;
mod navigation;
mod settings;
mod sidecar;
mod source;
mod stepper;
mod steps;
#[cfg(test)]
mod testing;

use std::io::{self, Write};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use capture::{Capture, filename};
use clap::Parser;
use eframe::egui::{self, Context, Ui};
use escapement_tickwave_desktop::rfd::AsyncFileDialog;
use escapement_tickwave_desktop::{
    self as desktop, FaceChoice, KeptFace, Pending, Role, Stopped, picker,
};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::panel::Export;
use escapement_tickwave_egui::view::time::TimeSpec;
use escapement_tickwave_import::repair;
use explain::Failure;
use files::{Set, Taken};
use navigation::{OpenAt, parse_window};
use settings::Settings;
use source::{At, Hand, Item, Source};
use std::ops::Range;

const APP_ID: &str = "io.github.escapement_project.Tickwave";
const TITLE: &str = "tickwave";
/// The most the empty window's words and errors take across.
const EMPTY_WIDTH: f32 = 560.0;
/// What the empty window says opens: the Open page's words, less its sentence on captures,
/// since only the page converts them.
const HINT: &str = "Choose Open… or drop files here: a .tickwave recording, with its sidecar's \
                    .toml and .jsonl files if it has them. A folder or a .zip of any of these \
                    opens too.";
/// The most the pick list takes of the window's height; past it, it scrolls.
const PICK_HEIGHT: f32 = 160.0;
/// The names Open… offers: a recording, its sidecar's files, and a zip of them.
const PICKED: [&str; 4] = ["tickwave", "toml", "jsonl", "zip"];
/// What a capture dropped or picked says: the Open page converts one, the viewer doesn't.
const CONVERT_FIRST: &str = "The viewer opens .tickwave recordings. Convert the capture first, \
                             with tickwave convert or on the Open page.";
const OPEN: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::O);

#[derive(Parser)]
#[command(version, about = "Open a tickwave capture in the native viewer")]
struct Args {
    /// A finished .tickwave capture to open.
    capture: Option<PathBuf>,
    /// Open with this annotation sidecar.
    #[arg(long, requires = "capture")]
    annotations: Option<PathBuf>,
    /// Open at an annotation ID or decoded citation.
    #[arg(long, requires = "capture", value_name = "ID")]
    at: Option<String>,
    /// Open at START..END in ticks or with time units.
    #[arg(long, requires = "capture", value_parser = parse_window, value_name = "START..END")]
    window: Option<Range<TimeSpec>>,
}

struct Opening {
    path: PathBuf,
    source: Source,
    replace_annotations: bool,
    result: Pending<Result<Capture, Failure>>,
}

/// A repaired copy being written: of the file at `from`, `size` bytes, into `to`, `read` the bytes
/// of `from` read so far in the pass under way.
struct Repairing {
    from: PathBuf,
    to: PathBuf,
    size: u64,
    read: Arc<AtomicU64>,
    /// The words to show where it fails.
    result: Pending<Result<(), String>>,
}

/// Zips being unzipped, `names` theirs, before their files are taken with the rest of a set.
struct Unzipping {
    names: String,
    result: Pending<Result<Vec<Item>, String>>,
}

/// The zstd level for what a repair writes, as `tickwave repair` takes by default.
const REPAIR_LEVEL: i32 = 19;

/// A file dialog that is open, and what its answer is for.
enum Dialog {
    /// Files to open, as many as the reader picks.
    Open(Pending<Option<Vec<PathBuf>>>),
    /// A folder whose own files to open.
    Folder(Pending<Option<PathBuf>>),
    Annotations {
        capture: Source,
        picked: Pending<Option<PathBuf>>,
    },
    Export {
        export: Export,
        picked: Pending<Option<PathBuf>>,
    },
    /// Where to write a repaired copy of the recording at `from`.
    Repair {
        from: PathBuf,
        picked: Pending<Option<PathBuf>>,
    },
}

/// What the reader asked for that loses the annotations' unsaved changes: the ask waits on them.
enum Leave {
    /// The window's close, cancelled while the ask waits.
    Close,
    /// Another capture: by Open… or its shortcut, Open annotations…, or a drop.
    Open(Next),
}

enum Next {
    Pick,
    Folder,
    Annotations,
    /// The files dropped, a dropped folder's own files in its place.
    Dropped(Vec<PathBuf>),
    /// The pick list's recording at this place.
    Member(usize),
}

/// The asks' words: the web's before another recording opens (site/site.ts `leaveEdits`), and the
/// same for the window's close.
const LOSE_ON_CLOSE: &str =
    "The annotations have changes that aren't saved. Close the window and lose them?";
const LOSE_ON_OPEN: &str =
    "The annotations have changes that aren't saved. Open another recording and lose them?";

impl Dialog {
    /// What the reader picked once the dialog has closed: none where they cancelled it.
    fn picked(&self) -> Option<Result<Option<Vec<PathBuf>>, Stopped>> {
        let one = |picked: &Pending<Option<PathBuf>>| {
            (picked.poll()).map(|answer| answer.map(|path| path.map(|p| vec![p])))
        };
        match self {
            Dialog::Open(picked) => picked.poll(),
            Dialog::Folder(picked)
            | Dialog::Annotations { picked, .. }
            | Dialog::Export { picked, .. }
            | Dialog::Repair { picked, .. } => one(picked),
        }
    }
}

struct App {
    /// The day's palette and the night's.
    palettes: [Palette; 2],
    face: KeptFace,
    /// The viewer's own settings, kept beside the face.
    settings: Settings,
    capture: Option<Capture>,
    opening: Option<Opening>,
    dialog: Option<Dialog>,
    saving: Option<Pending<Result<(), String>>>,
    error: Option<String>,
    /// The recordings of the last set taken that held several, which the pick list shows.
    set: Option<Set>,
    /// The local file the last open found cut off, which Repair a copy… repairs.
    repairable: Option<PathBuf>,
    repairing: Option<Repairing>,
    unzipping: Option<Unzipping>,
    /// Where a zip's deflated files are unzipped to: the user's cache folder's `tickwave`.
    spools: PathBuf,
    /// What waits on the reader's answer to losing the annotations' unsaved changes.
    leaving: Option<Leave>,
    /// The reader chose to close without saving: the next close goes through.
    closing: bool,
    #[cfg(feature = "figures")]
    figures: Option<figures::Figures>,
}

impl App {
    fn new(ctx: &Context, args: Args) -> Self {
        desktop::install(ctx);
        desktop::follow_desktop_face(ctx);
        desktop::follow_desktop_motion(ctx);
        // Spool files a run that stopped left behind, off the window's thread.
        let spools = spools_folder();
        let _ = std::thread::Builder::new()
            .name("tickwave spools".into())
            .spawn(move || source::clean_spools(&spools, source::SPOOL_AGE, SystemTime::now()));
        let path = settings_path();
        let (settings, error) = match path.as_deref().map(|p| (p, desktop::kept(p))) {
            Some((_, Ok(settings))) => (settings, None),
            Some((p, Err(error))) => (
                Settings::default(),
                Some(settings_problem("read", p, &error)),
            ),
            None => (Settings::default(), None),
        };
        let mut app = Self {
            palettes: [Palette::from(&desktop::DAY), Palette::from(&desktop::NIGHT)],
            face: KeptFace::load(path),
            settings,
            capture: None,
            opening: None,
            dialog: None,
            saving: None,
            error,
            set: None,
            repairable: None,
            repairing: None,
            unzipping: None,
            spools: spools_folder(),
            leaving: None,
            closing: false,
            #[cfg(feature = "figures")]
            figures: figures::Figures::from_env(),
        };
        if let Some(path) = args.capture {
            app.open(
                ctx,
                path,
                args.annotations,
                OpenAt {
                    id: args.at,
                    window: args.window,
                },
            );
        }
        app
    }

    /// Keeps the settings in their file; where it can't, they last until the window closes.
    fn keep_settings(&mut self) {
        if let Some(path) = settings_path()
            && let Err(error) = desktop::keep(&path, &self.settings)
        {
            self.error = Some(settings_problem("keep", &path, &error));
        }
    }

    fn open(&mut self, ctx: &Context, path: PathBuf, annotations: Option<PathBuf>, target: OpenAt) {
        self.open_source(ctx, Source::File(path), annotations.map(Hand::Path), target);
    }

    /// Opens the recording `source` holds on a worker, with the sidecar `hand` or the one beside
    /// it, at `target`.
    fn open_source(&mut self, ctx: &Context, source: Source, hand: Option<Hand>, target: OpenAt) {
        let replace_annotations = self.capture.is_some() && hand.is_some();
        let path = source.path();
        let worker_source = source.clone();
        let worker_ctx = ctx.clone();
        self.error = None;
        self.repairable = None;
        match Pending::spawn(ctx, "tickwave open", move || {
            Capture::open_source(&worker_ctx, worker_source, hand).map(|mut capture| {
                capture.open_at(target);
                capture
            })
        }) {
            Ok(result) => {
                self.opening = Some(Opening {
                    path,
                    source,
                    replace_annotations,
                    result,
                });
            }
            Err(error) => self.error = Some(format!("Could not open {}: {error}", filename(&path))),
        }
    }

    /// Day, night, or the desktop's: one dropdown, kept across launches.
    fn face_choice(&mut self, ui: &mut Ui) {
        let mut chosen = self.face.choice();
        let words = |choice| {
            FaceChoice::ALL
                .iter()
                .find(|(c, _)| *c == choice)
                .map_or("", |(_, words)| *words)
        };
        egui::ComboBox::from_id_salt("face")
            .selected_text(words(chosen))
            .show_ui(ui, |ui| {
                for (choice, words) in FaceChoice::ALL {
                    ui.selectable_value(&mut chosen, choice, words);
                }
            })
            .response
            .on_hover_text("Day or night: as the desktop is set, or always one of them");
        if chosen != self.face.choice() {
            self.face.choose(chosen);
        }
    }

    /// The folder a dialog starts in: the open capture's.
    fn folder(&self, dialog: AsyncFileDialog) -> AsyncFileDialog {
        match self
            .capture
            .as_ref()
            .and_then(|capture| capture.path.parent())
        {
            Some(parent) => dialog.set_directory(parent),
            None => dialog,
        }
    }

    fn ask(&mut self, dialog: io::Result<Dialog>) {
        match dialog {
            Ok(dialog) => self.dialog = Some(dialog),
            Err(why) => self.error = Some(format!("Could not show the file dialog: {why}")),
        }
    }

    /// Files to open: a recording with its sidecar's files, or several recordings to choose from.
    fn pick(&mut self, ctx: &Context, frame: &eframe::Frame) {
        let dialog = AsyncFileDialog::new()
            .set_parent(frame)
            .set_title("Open tickwave recordings")
            .add_filter("tickwave recording, sidecar or zip", &PICKED);
        let picked = picker::pick_files(ctx, self.folder(dialog));
        self.ask(picked.map(Dialog::Open));
    }

    /// A folder whose own files to open.
    fn pick_folder(&mut self, ctx: &Context, frame: &eframe::Frame) {
        let dialog = AsyncFileDialog::new()
            .set_parent(frame)
            .set_title("Open a folder of tickwave recordings");
        let picked = picker::pick_folder(ctx, self.folder(dialog));
        self.ask(picked.map(Dialog::Folder));
    }

    /// Opens what the files at `paths` take, as the Open page takes a set (`files::taken`): a
    /// recording with its sidecar, the pick list for several, a sidecar over the recording shown;
    /// or says why not. A new set puts the last one's list away.
    fn take(&mut self, ctx: &Context, paths: Vec<PathBuf>) {
        self.take_items(ctx, paths.into_iter().map(Item::path).collect());
    }

    /// `take` over a set's files, files from a zip among them.
    fn take_items(&mut self, ctx: &Context, items: Vec<Item>) {
        self.set = None;
        let names: Vec<String> = items.iter().map(|i| i.name.clone()).collect();
        let shown = self.capture.as_ref().map(|c| c.source.clone());
        match files::taken(&names, shown.is_some()) {
            Taken::Open { recording, sidecar } => {
                let Some(source) = items[recording].source() else {
                    return;
                };
                let jsonl: Vec<&Item> = sidecar.iter().skip(1).map(|&j| &items[j]).collect();
                let hand = (sidecar.first())
                    .and_then(|&h| source::hand(&items[h], &jsonl, &source.path()));
                self.open_source(ctx, source, hand, OpenAt::default());
            }
            Taken::Pick { members, jsonl } => {
                self.error = None;
                self.set = Some(Set::of(&members, &jsonl, &items));
            }
            Taken::Annotate { hand } => {
                if let Some(shown) = shown {
                    let hand = source::hand(&items[hand], &[], &shown.path());
                    self.open_source(ctx, shown, hand, OpenAt::default());
                }
            }
            Taken::Convert => self.error = Some(CONVERT_FIRST.into()),
            Taken::Unzip { zips, rest } => {
                let zips = (zips.iter())
                    .filter_map(|&z| match &items[z].at {
                        At::Path(path) => Some(path.clone()),
                        _ => None,
                    })
                    .collect();
                let rest = rest.iter().map(|&r| items[r].clone()).collect();
                self.unzip(ctx, zips, rest);
            }
            Taken::Refuse(say) => self.error = Some(say.into()),
        }
    }

    /// Unzips `zips` on a worker, their deflated files into spool files; their files are then
    /// taken with `rest`, as the Open page's unzip worker hands them on.
    fn unzip(&mut self, ctx: &Context, zips: Vec<PathBuf>, rest: Vec<Item>) {
        let names = zips
            .iter()
            .map(|z| filename(z))
            .collect::<Vec<_>>()
            .join(", ");
        let spools = self.spools.clone();
        let started = Pending::spawn(ctx, "tickwave unzip", move || {
            let mut items = rest;
            for zip in &zips {
                items.extend(source::unzip(zip, &spools)?);
            }
            Ok(items)
        });
        match started {
            Ok(result) => {
                self.error = None;
                self.unzipping = Some(Unzipping { names, result });
            }
            Err(why) => self.error = Some(format!("Could not start unzipping {names}: {why}")),
        }
    }

    /// Takes the zips' files once they are unzipped; where unzipping failed, says why.
    fn poll_unzip(&mut self, ctx: &Context) {
        let Some(done) = self.unzipping.as_ref().and_then(|u| u.result.poll()) else {
            return;
        };
        let Some(unzipping) = self.unzipping.take() else {
            return;
        };
        match done {
            Ok(Ok(items)) => self.take_items(ctx, items),
            Ok(Err(words)) => self.error = Some(words),
            Err(Stopped) => {
                let names = unzipping.names;
                self.error = Some(format!("Unzipping {names} stopped without an answer."));
            }
        }
    }

    /// The pick list under the toolbar while a set of several recordings is taken: the web's
    /// lead, a row a recording, ", with its annotations" where it has its own sidecar, and Close.
    /// It stays while recordings open from it. The place of the recording chosen this frame.
    fn pick_list(&mut self, ui: &mut Ui, idle: bool) -> Option<usize> {
        let set = self.set.as_ref()?;
        let mut chosen = None;
        let mut close = false;
        egui::Panel::top("pick list")
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(ui.visuals().panel_fill)
                    .inner_margin(egui::Margin::symmetric(16, 8)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(set.title());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = ui.button("Close").clicked();
                    });
                });
                egui::ScrollArea::vertical()
                    .id_salt("pick list")
                    .max_height(PICK_HEIGHT)
                    // Past the 64 points it takes by default, which in a panel sized to its last
                    // frame is all the room it gets: the rows that fit would scroll.
                    .min_scrolled_height(PICK_HEIGHT)
                    .show(ui, |ui| {
                        for (place, member) in set.members.iter().enumerate() {
                            ui.horizontal(|ui| {
                                // The note reads on from the name, as the web's label does.
                                ui.spacing_mut().item_spacing.x = 0.0;
                                let row = egui::Button::selectable(
                                    set.chosen == Some(place),
                                    member.source.name(),
                                );
                                if ui.add_enabled(idle, row).clicked() {
                                    chosen = Some(place);
                                }
                                if member.hand.is_some() {
                                    ui.weak(", with its annotations");
                                }
                            });
                        }
                    });
            });
        if close {
            self.set = None;
        }
        chosen
    }

    /// Opens the pick list's recording at `place`, which the list marks as chosen.
    fn open_member(&mut self, ctx: &Context, place: usize) {
        let Some(set) = &mut self.set else { return };
        let Some(member) = set.members.get(place).cloned() else {
            return;
        };
        set.chosen = Some(place);
        self.open_source(ctx, member.source, member.hand, OpenAt::default());
    }

    fn pick_annotations(&mut self, ctx: &Context, frame: &eframe::Frame) {
        let Some(capture) = self.capture.as_ref().map(|capture| capture.source.clone()) else {
            return;
        };
        let dialog = AsyncFileDialog::new()
            .set_parent(frame)
            .set_title("Open annotations for this capture")
            .add_filter("Annotation sidecar", &["toml"]);
        let picked = picker::pick_file(ctx, self.folder(dialog));
        self.ask(picked.map(|picked| Dialog::Annotations { capture, picked }));
    }

    fn save_export(&mut self, ctx: &Context, frame: &eframe::Frame, export: Export) {
        let mut dialog = AsyncFileDialog::new()
            .set_parent(frame)
            .set_title("Save decoded data")
            .set_file_name(&export.filename);
        dialog = if export.filename.ends_with(".tsv") {
            dialog.add_filter("Tab-separated values", &["tsv"])
        } else {
            dialog.add_filter("Text", &["txt"])
        };
        let picked = picker::save_file(ctx, self.folder(dialog));
        self.ask(picked.map(|picked| Dialog::Export { export, picked }));
    }

    fn poll_dialog(&mut self, ctx: &Context) {
        let Some(picked) = self.dialog.as_ref().and_then(Dialog::picked) else {
            return;
        };
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        let mut paths = match picked {
            Ok(Some(paths)) => paths,
            Ok(None) => return,
            Err(Stopped) => {
                self.error = Some("The file dialog stopped.".into());
                return;
            }
        };
        if let Dialog::Open(_) = dialog {
            self.take(ctx, paths);
            return;
        }
        if let Dialog::Folder(_) = dialog {
            let folder = paths.pop().unwrap_or_default();
            match own_files(&folder) {
                Ok(paths) => self.take(ctx, paths),
                Err(why) => {
                    self.error = Some(format!("Could not read {}: {why}", folder.display()))
                }
            }
            return;
        }
        let Some(path) = paths.pop() else { return };
        match dialog {
            Dialog::Open(_) | Dialog::Folder(_) => {}
            Dialog::Annotations { capture, .. } => {
                self.open_source(ctx, capture, Some(Hand::Path(path)), OpenAt::default())
            }
            Dialog::Export { export, .. } => self.export(ctx, path, export),
            Dialog::Repair { from, .. } => self.repair(ctx, from, path),
        }
    }

    fn export(&mut self, ctx: &Context, path: PathBuf, export: Export) {
        match Pending::spawn(ctx, "tickwave export", move || {
            write_export(&path, &export.text)
                .map_err(|why| format!("Could not save {}: {why}", filename(&path)))
        }) {
            Ok(saving) => {
                self.error = None;
                self.saving = Some(saving);
            }
            Err(why) => self.error = Some(format!("Could not start the export: {why}")),
        }
    }

    /// Asks before what loses the annotations' unsaved changes: the window's close, cancelled
    /// meanwhile, or another capture. Close without saving or Open without saving goes on;
    /// Keep editing, Escape or a click off the ask stays.
    fn ask_to_leave(&mut self, ctx: &Context, frame: &eframe::Frame) {
        let Some(leave) = &self.leaving else {
            return;
        };
        let (words, go) = match leave {
            Leave::Close => (LOSE_ON_CLOSE, "Close without saving"),
            Leave::Open(_) => (LOSE_ON_OPEN, "Open without saving"),
        };
        let mut answer = None;
        let modal =
            egui::Modal::new(egui::Id::unique("lose unsaved annotations")).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(words);
                ui.horizontal(|ui| {
                    if ui.button(go).clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Keep editing").clicked() {
                        answer = Some(false);
                    }
                });
            });
        if modal.should_close() && answer.is_none() {
            answer = Some(false);
        }
        let Some(go) = answer else { return };
        let Some(leave) = self.leaving.take() else {
            return;
        };
        if !go {
            return;
        }
        match leave {
            Leave::Close => {
                self.closing = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Leave::Open(next) => self.go(ctx, frame, next),
        }
    }

    /// Opens what the reader asked for: a dropped capture, or a file dialog for one or for
    /// annotations.
    fn go(&mut self, ctx: &Context, frame: &eframe::Frame, next: Next) {
        match next {
            Next::Dropped(paths) => self.take(ctx, paths),
            Next::Member(place) => self.open_member(ctx, place),
            Next::Pick => self.pick(ctx, frame),
            Next::Folder => self.pick_folder(ctx, frame),
            Next::Annotations => self.pick_annotations(ctx, frame),
        }
    }

    /// Asks where to write a repaired copy of the recording at `from`: beside it by default, as
    /// `<stem>-repaired.tickwave`.
    fn pick_repair(&mut self, ctx: &Context, frame: &eframe::Frame, from: PathBuf) {
        let stem = from.file_stem().unwrap_or_default().to_string_lossy();
        let mut dialog = AsyncFileDialog::new()
            .set_parent(frame)
            .set_title("Save a repaired copy")
            .set_file_name(format!("{stem}-repaired.tickwave"))
            .add_filter("tickwave recording", &["tickwave"]);
        if let Some(folder) = from.parent() {
            dialog = dialog.set_directory(folder);
        }
        let picked = picker::save_file(ctx, dialog);
        self.ask(picked.map(|picked| Dialog::Repair { from, picked }));
    }

    /// Writes a repaired copy of the recording at `from` to `to` on a worker, then opens the copy.
    /// `from` is only read: a `to` that names it is refused.
    fn repair(&mut self, ctx: &Context, from: PathBuf, to: PathBuf) {
        let name = filename(&from);
        if same_file(&from, &to) {
            self.error = Some(format!(
                "Choose another file for the copy: {name} stays as it is."
            ));
            return;
        }
        let size = std::fs::metadata(&from).map_or(0, |m| m.len());
        let read = Arc::new(AtomicU64::new(0));
        let (worker_from, worker_to) = (from.clone(), to.clone());
        let (worker_read, worker_ctx) = (Arc::clone(&read), ctx.clone());
        let started = Pending::cancellable(ctx, "tickwave repair", move |stop| {
            let mut progress = |n| {
                worker_read.store(n, Ordering::Relaxed);
                worker_ctx.request_repaint();
                match stop.load(Ordering::Relaxed) {
                    true => ControlFlow::Break(()),
                    false => ControlFlow::Continue(()),
                }
            };
            match repair::repair_file(&worker_from, &worker_to, REPAIR_LEVEL, &mut progress) {
                Ok(_) => Ok(()),
                Err(e @ (repair::Error::Shaped | repair::Error::Damaged { .. })) => {
                    Err(format!("{name} {e}"))
                }
                Err(repair::Error::Stopped) => {
                    Err(format!("The repair of {name} stopped, and wrote nothing."))
                }
                Err(e) => Err(format!("Could not repair {name}: {e}")),
            }
        });
        match started {
            Ok(result) => {
                self.error = None;
                self.repairing = Some(Repairing {
                    from,
                    to,
                    size,
                    read,
                    result,
                });
            }
            Err(why) => self.error = Some(format!("Could not start the repair: {why}")),
        }
    }

    /// Opens the repaired copy once it is written; where the repair failed, says why.
    fn poll_repair(&mut self, ctx: &Context) {
        let Some(done) = self.repairing.as_ref().and_then(|r| r.result.poll()) else {
            return;
        };
        let Some(repairing) = self.repairing.take() else {
            return;
        };
        match done {
            Ok(Ok(())) => {
                self.repairable = None;
                self.open(ctx, repairing.to, None, OpenAt::default());
            }
            Ok(Err(words)) => self.error = Some(words),
            Err(Stopped) => {
                let name = filename(&repairing.from);
                self.error = Some(format!("The repair of {name} stopped without an answer."));
            }
        }
    }

    fn poll_export(&mut self) {
        let Some(saved) = self.saving.as_ref().and_then(Pending::poll) else {
            return;
        };
        match saved {
            Ok(Ok(())) => {}
            Ok(Err(problem)) => self.error = Some(problem),
            Err(Stopped) => self.error = Some("The export writer stopped.".into()),
        }
        self.saving = None;
    }
}

/// Where a zip's deflated files are unzipped to: the user's cache folder's `tickwave`, or the
/// temporary folder's where there is no cache folder.
fn spools_folder() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("tickwave")
}

/// The files a dropped or picked folder holds itself, by name: not those in folders inside it,
/// as the Open page takes a folder.
fn own_files(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            out.push(entry.path());
        }
    }
    out.sort();
    Ok(out)
}

/// The files dropped, as a set to take: a folder dropped alone stands for its own files, as the
/// Open page takes one; with other things, a folder is left out.
fn dropped_set(dropped: Vec<PathBuf>) -> io::Result<Vec<PathBuf>> {
    match dropped.as_slice() {
        [one] if one.is_dir() => own_files(one),
        _ => Ok(dropped.into_iter().filter(|p| !p.is_dir()).collect()),
    }
}

/// Whether `a` and `b` name one file, `b` perhaps not there yet: a link or another spelling of the
/// path included.
fn same_file(a: &Path, b: &Path) -> bool {
    let real = |p: &Path| {
        std::fs::canonicalize(p).ok().or_else(|| {
            let folder = std::fs::canonicalize(p.parent()?).ok()?;
            Some(folder.join(p.file_name()?))
        })
    };
    a == b || real(a).is_some_and(|a| Some(a) == real(b))
}

/// Whether a capture that finished opening takes the shown one's place. One read `over` the
/// shown capture with a sidecar Open annotations chose doesn't where the sidecar has problems:
/// the shown capture keeps its annotations and lists them (`Capture::refuse_sidecar`).
fn takes_place(shown: Option<&mut Capture>, opened: &mut Capture, over: bool) -> bool {
    !(over && shown.is_some_and(|shown| shown.refuse_sidecar(opened)))
}

/// What `add` lays out, in the room left on the toolbar's row, left to right: a line and what
/// comes and goes with it never start a row of their own, so the toolbar keeps its height. A
/// line in it is cut to what is left (`line`).
fn rest_of_row<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    // As tall as the row's controls so far, so what comes in it lines up with them.
    let room = egui::vec2(
        ui.available_size_before_wrap().x.max(0.0),
        ui.min_rect().height().max(ui.spacing().interact_size.y),
    );
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(room, layout, add).inner
}

/// `text` cut to the room left, the whole of it on hover.
fn line(ui: &mut Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    ui.add(egui::Label::new(text).truncate())
}

fn write_export(path: &Path, text: &str) -> io::Result<()> {
    stage(path, text)?.persist(path)?;
    Ok(())
}

/// The viewer's settings, in the user's config directory: `~/.config/tickwave` on Linux.
fn settings_path() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join("tickwave").join("tickwave-viewer.json"))
}

/// Why the settings in `path` could not be read or kept: `what` is "read" or "keep".
fn settings_problem(what: &str, path: &Path, error: &io::Error) -> String {
    format!(
        "Could not {what} the settings in {}: {error}",
        path.display()
    )
}

fn temporary_at(path: &Path) -> io::Result<tempfile::NamedTempFile> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    tempfile::NamedTempFile::new_in(parent.unwrap_or(Path::new(".")))
}

fn stage(path: &Path, text: &str) -> io::Result<tempfile::NamedTempFile> {
    let mut out = temporary_at(path)?;
    out.write_all(text.as_bytes())?;
    out.as_file().sync_all()?;
    Ok(out)
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.face.wear(ctx);
        self.poll_export();
        self.poll_dialog(ctx);
        self.poll_repair(ctx);
        self.poll_unzip(ctx);
        let Some(opening) = &self.opening else { return };
        let result = match opening.result.poll() {
            Some(Ok(result)) => result,
            None => return,
            Some(Err(Stopped)) => Err(Failure::Other {
                message: format!(
                    "Could not open {}: The file reader stopped",
                    filename(&opening.path)
                ),
            }),
        };
        match result {
            Ok(mut capture) => {
                if !takes_place(
                    self.capture.as_mut(),
                    &mut capture,
                    opening.replace_annotations,
                ) {
                    self.opening = None;
                    return;
                }
                let title = capture.title();
                ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("{title} · {TITLE}")));
                capture.keep_fitted(self.settings.keep_values_fitted);
                if let Some(shown) = &self.capture {
                    capture.carry_view(shown);
                }
                self.capture = Some(capture);
            }
            Err(failure) => {
                if matches!(failure, Failure::Unfinished { .. }) {
                    self.repairable = opening.source.file().map(Path::to_path_buf);
                }
                self.error = Some(failure.words());
            }
        }
        self.opening = None;
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        #[cfg(feature = "figures")]
        let began = figures::now();
        if let Some(capture) = &mut self.capture {
            capture.poll_navigation();
        }
        let dropped: Vec<PathBuf> = ui.input(|input| {
            (input.raw.dropped_files.iter())
                .map(|file| file.path().to_owned())
                .collect()
        });
        // No other file can open while one is opening, a dialog is open or an ask waits.
        let idle = self.opening.is_none()
            && self.dialog.is_none()
            && self.leaving.is_none()
            && self.repairing.is_none()
            && self.unzipping.is_none();
        let unsaved = self.capture.as_ref().is_some_and(Capture::unsaved);
        let shortcut = ui.input_mut(|input| input.consume_shortcut(&OPEN));
        let ctx = ui.ctx().clone();
        // The window's close asks first where it would lose the annotations' changes.
        if ctx.input(|i| i.viewport().close_requested()) && unsaved && !self.closing {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.leaving = Some(Leave::Close);
        }
        let theme = usize::from(ctx.theme() == egui::Theme::Dark);
        let mut pick = false;
        let mut pick_folder = false;
        let mut pick_annotations = false;
        let mut repair = false;
        egui::Panel::top("capture controls")
            .frame(
                egui::Frame::new()
                    .fill(ui.visuals().panel_fill)
                    .inner_margin(egui::Margin::symmetric(16, 8)),
            )
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let shortcut_text = ctx.format_shortcut(&OPEN);
                    pick = ui
                        .add_enabled(idle, egui::Button::new("Open…"))
                        .on_hover_text(shortcut_text)
                        .clicked();
                    // The web's split control, "Choose files ▾": the other ways to open.
                    ui.add_enabled_ui(idle, |ui| {
                        ui.menu_button("▾", |ui| {
                            if ui.button("Open a folder…").clicked() {
                                pick_folder = true;
                            }
                        })
                        .response
                        .on_hover_text("More ways to open");
                    });
                    pick_annotations = ui
                        .add_enabled(
                            self.capture.is_some() && idle,
                            egui::Button::new("Open annotations…"),
                        )
                        .clicked();
                    ui.separator();
                    if let Some(capture) = &mut self.capture {
                        capture.controls(ui, &self.palettes[theme]);
                        if capture.fitted() != self.settings.keep_values_fitted {
                            self.settings.keep_values_fitted = capture.fitted();
                            self.keep_settings();
                        }
                    } else {
                        ui.add_enabled_ui(false, |ui| {
                            let _ = ui.button("Channels");
                            let _ = ui.button("Decoders");
                            let _ = ui.button("Annotations");
                            let _ = ui.button("Select");
                            let _ = ui.button("View");
                        });
                    }

                    ui.separator();
                    self.face_choice(ui);

                    rest_of_row(ui, |ui| {
                        // One place: Repair a copy… after an open finds the file cut off, and
                        // Stop repair while the copy is written.
                        if let Some(repairing) = &self.repairing {
                            if ui.button("Stop repair").clicked() {
                                repairing.result.cancel();
                            }
                        } else if self.repairable.is_some() {
                            repair = ui
                                .add_enabled(idle, egui::Button::new("Repair a copy…"))
                                .on_hover_text(
                                    "Writes a repaired copy where you choose, then opens it",
                                )
                                .clicked();
                        }
                        if let Some(repairing) = &self.repairing {
                            let read = repairing.read.load(Ordering::Relaxed);
                            let share = (read * 100).checked_div(repairing.size).unwrap_or(0);
                            let name = filename(&repairing.from);
                            line(ui, format!("Repairing {name}: {share} %"));
                        } else if let Some(unzipping) = &self.unzipping {
                            line(ui, format!("Unzipping {}…", unzipping.names));
                        } else if let Some(opening) = &self.opening {
                            line(ui, format!("Opening {}", opening.source.name()));
                        } else if let Some(error) = self
                            .error
                            .clone()
                            .or_else(|| self.capture.as_ref().and_then(Capture::failure))
                        {
                            let text =
                                egui::RichText::new(&error).color(ui.visuals().error_fg_color);
                            let said = line(ui, text);
                            lines::live(ui, said.id);
                            said.on_hover_text(error);
                        } else if let Some(status) =
                            self.capture.as_ref().and_then(Capture::status_line)
                        {
                            line(ui, status);
                        }
                    });
                });
            });
        if let Some(capture) = &mut self.capture {
            capture.sidecar_problems(ui);
        }
        if let Some(from) = self.repairable.clone().filter(|_| repair) {
            self.pick_repair(&ctx, frame, from);
        }
        let member = self.pick_list(ui, idle);
        let next = if !dropped.is_empty() {
            match dropped_set(dropped) {
                Ok(paths) => Some(Next::Dropped(paths)),
                Err(why) => {
                    self.error = Some(format!("Could not read the folder dropped: {why}"));
                    None
                }
            }
        } else if let Some(place) = member {
            Some(Next::Member(place))
        } else if pick || shortcut {
            Some(Next::Pick)
        } else if pick_folder {
            Some(Next::Folder)
        } else if pick_annotations {
            Some(Next::Annotations)
        } else {
            None
        };
        if idle && let Some(next) = next {
            // Another capture, or annotations in place of these, asks first where it would lose
            // their changes.
            match unsaved {
                true => self.leaving = Some(Leave::Open(next)),
                false => self.go(&ctx, frame, next),
            }
        }
        self.ask_to_leave(&ctx, frame);
        let idle = self.opening.is_none() && self.dialog.is_none();

        if let Some(capture) = &mut self.capture {
            capture.editor_panel(ui, Some(frame), &self.palettes[theme]);
            capture.annotation_panel(ui, &self.palettes[theme]);
            capture.details_panel(ui, &self.palettes[theme]);
        }
        let palette = &self.palettes[theme];
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(palette.surface).inner_margin(16))
            .show(ui, |ui| {
                if let Some(capture) = &mut self.capture {
                    capture.enable_export(self.saving.is_none() && idle);
                    capture.show(ui, palette);
                    capture.home(&ctx);
                } else {
                    ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                        ui.add_space((ui.available_height() - 50.0).max(0.0) / 2.0);
                        if self.opening.is_none() {
                            ui.label(desktop::text(Role::Title, "Open a capture"));
                            ui.allocate_ui_with_layout(
                                egui::vec2(EMPTY_WIDTH, 0.0),
                                egui::Layout::top_down(egui::Align::Center),
                                |ui| ui.add(egui::Label::new(HINT).wrap()),
                            );
                            // In full, under what the window says, which keeps its place; the
                            // toolbar's line is the one read out.
                            if let Some(error) = &self.error {
                                ui.add_space(12.0);
                                let text =
                                    egui::RichText::new(error).color(ui.visuals().error_fg_color);
                                ui.allocate_ui_with_layout(
                                    egui::vec2(EMPTY_WIDTH, 0.0),
                                    egui::Layout::top_down(egui::Align::Center),
                                    |ui| ui.add(egui::Label::new(text).wrap()),
                                );
                            }
                        }
                    });
                }
            });
        desktop::focus_ring(&ctx);
        if self.saving.is_none()
            && self.dialog.is_none()
            && let Some(export) = self.capture.as_mut().and_then(Capture::take_export)
        {
            self.save_export(&ctx, frame, export);
        }
        #[cfg(feature = "figures")]
        if let Some(figures) = &mut self.figures {
            let drawn = self.capture.as_ref().map(Capture::figures_line);
            figures.frame(
                began,
                frame.info().cpu_usage,
                drawn.as_deref().unwrap_or(""),
            );
        }
    }
}

/// tickwave's app icon, the design tokens' 128 px rendering.
fn icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../icons/tickwave-128.png"))
        .expect("the icon is a PNG; tests::the_icon_decodes checks it")
}

fn main() -> eframe::Result {
    let args = Args::parse();
    let icon = icon();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id(APP_ID)
            .with_title(TITLE)
            .with_inner_size([1120.0, 680.0])
            .with_min_inner_size([480.0, 320.0])
            .with_drag_and_drop(true)
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native(
        TITLE,
        options,
        Box::new(move |cc| Ok(Box::new(App::new(&cc.egui_ctx, args)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{generated, labelled};

    /// A capture read with a sidecar Open annotations chose over the shown one takes its place
    /// where the sidecar opened, and not where it has problems; a capture opened afresh always
    /// does.
    #[test]
    fn a_sidecar_with_problems_opened_over_a_capture_leaves_it_shown() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let fixtures = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fixtures"));
        let recording = fixtures.join("identify-swd.tickwave");
        let dir = tempfile::tempdir().unwrap();
        let problems = dir.path().join("problems.annotations.toml");
        std::fs::write(
            &problems,
            "format = \"tickwave-annotations/1\"\n\n[[annotation]]\nid = \"late\"\nstart = 999999999999\n",
        )
        .unwrap();
        let ctx = Context::default();
        let open =
            |sidecar: Option<PathBuf>| Capture::open(&ctx, recording.clone(), sidecar).unwrap();
        let mut shown = open(None);
        let mut good = open(Some(fixtures.join("identify-swd.annotations.toml")));
        assert!(takes_place(Some(&mut shown), &mut good, true));
        let mut bad = open(Some(problems.clone()));
        assert!(
            takes_place(Some(&mut shown), &mut bad, false),
            "opened afresh"
        );
        let mut bad = open(Some(problems));
        assert!(takes_place(None, &mut bad, true), "nothing shown");
        assert!(!takes_place(Some(&mut shown), &mut bad, true));
    }

    /// A file dropped on the window, in a test.
    #[derive(Debug)]
    struct Dropped(PathBuf);

    impl egui::DroppedFile for Dropped {
        fn path(&self) -> &Path {
            &self.0
        }

        fn bytes(&self) -> Result<Vec<u8>, String> {
            std::fs::read(&self.0).map_err(|e| e.to_string())
        }
    }

    const SIZE: egui::Vec2 = egui::vec2(1600.0, 900.0);

    /// The app showing `capture`, with no settings file read or kept.
    fn app(capture: Option<Capture>) -> App {
        App {
            palettes: [Palette::from(&desktop::DAY), Palette::from(&desktop::NIGHT)],
            face: KeptFace::load(None),
            settings: Settings::default(),
            capture,
            opening: None,
            dialog: None,
            saving: None,
            error: None,
            set: None,
            repairable: None,
            repairing: None,
            unzipping: None,
            spools: std::env::temp_dir().join("tickwave-viewer-tests"),
            leaving: None,
            closing: false,
            #[cfg(feature = "figures")]
            figures: None,
        }
    }

    /// One of the app's frames: `events`, the window's close asked for where `close`, and a file
    /// dropped where `dropped`.
    fn frame(
        app: &mut App,
        ctx: &Context,
        events: Vec<egui::Event>,
        close: bool,
        dropped: Option<&Path>,
    ) -> egui::FullOutput {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SIZE)),
            events,
            ..Default::default()
        };
        if close {
            let root = input.viewports.entry(egui::ViewportId::ROOT).or_default();
            root.events.push(egui::ViewportEvent::Close);
        }
        if let Some(path) = dropped {
            input
                .dropped_files
                .push(std::sync::Arc::new(Dropped(path.to_owned())));
        }
        let mut eframe = eframe::Frame::_new_kittest();
        annotation_edit::tests::as_frame(|| {
            if let Some(capture) = &mut app.capture {
                capture.poll_navigation();
            }
            ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut eframe))
        })
    }

    fn quiet(app: &mut App, ctx: &Context) -> Vec<(String, egui::Rect)> {
        let out = frame(app, ctx, vec![], false, None);
        let nodes = labelled(&out);
        out.drop_without_applying_deltas();
        nodes
    }

    /// Clicks `at`, a frame for each of the click's events.
    fn click(app: &mut App, ctx: &Context, at: egui::Pos2) {
        for events in crate::testing::click(at) {
            frame(app, ctx, events, false, None).drop_without_applying_deltas();
        }
    }

    fn press(app: &mut App, ctx: &Context, label: &str) {
        let nodes = quiet(app, ctx);
        let at = (nodes.iter())
            .find(|(l, _)| l == label)
            .unwrap_or_else(|| panic!("{label} in {nodes:?}"))
            .1
            .center();
        click(app, ctx, at);
    }

    /// Frames until `done`, each with a moment for the workers.
    fn until(app: &mut App, ctx: &Context, what: &str, done: impl Fn(&App) -> bool) {
        let t = std::time::Instant::now();
        while !done(app) {
            assert!(t.elapsed() < std::time::Duration::from_secs(20), "{what}");
            quiet(app, ctx);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    /// The app showing a copy of identify-swd, a capture with no sidecar, with one annotation
    /// added in the editor and not saved, or none where not `changed`.
    fn shown(changed: bool) -> (tempfile::TempDir, Context, App) {
        let fixtures = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fixtures"));
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("identify-swd.tickwave");
        std::fs::copy(fixtures.join("identify-swd.tickwave"), &recording).unwrap();
        let ctx = Context::default();
        desktop::install(&ctx);
        ctx.enable_accesskit();
        let capture = Capture::open(&ctx, recording, None).unwrap();
        let mut app = app(Some(capture));
        if changed {
            press(&mut app, &ctx, "Edit");
            let t = std::time::Instant::now();
            while !quiet(&mut app, &ctx)
                .iter()
                .any(|(l, _)| l == "New annotation")
            {
                assert!(
                    t.elapsed() < std::time::Duration::from_secs(20),
                    "the editor"
                );
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            // Cursor A placed with a click in the plot, then a note there.
            let plot = (quiet(&mut app, &ctx).into_iter())
                .find(|(l, _)| l.starts_with("Plot."))
                .unwrap()
                .1;
            click(&mut app, &ctx, plot.center());
            let nodes = quiet(&mut app, &ctx);
            let button = (nodes.iter())
                .filter(|(l, _)| l == "New annotation")
                .map(|(_, r)| *r)
                .min_by(|a, b| a.top().total_cmp(&b.top()))
                .unwrap();
            click(&mut app, &ctx, button.center());
            press(&mut app, &ctx, "Add");
            until(&mut app, &ctx, "the change", |app| {
                app.capture.as_ref().is_some_and(Capture::unsaved)
            });
        }
        // Frames as a window draws before the reader can close it.
        for _ in 0..5 {
            quiet(&mut app, &ctx);
        }
        (dir, ctx, app)
    }

    /// The commands `output` gives the window, the output dropped first: dropped as a failing
    /// assertion unwinds, an output that carries texture changes panics and aborts the run.
    fn commands(output: egui::FullOutput) -> Vec<egui::ViewportCommand> {
        let commands = (output.viewport_output.get(&egui::ViewportId::ROOT))
            .map(|v| v.commands.clone())
            .unwrap_or_default();
        output.drop_without_applying_deltas();
        commands
    }

    /// The window's close with changes not saved is cancelled, and asks in the web's words:
    /// Keep editing stays; Close without saving closes, and lets the next close through. With
    /// nothing unsaved, the close goes through at once.
    #[test]
    fn closing_with_unsaved_changes_asks_first() {
        let (_dir, ctx, mut app) = shown(true);
        let out = frame(&mut app, &ctx, vec![], true, None);
        assert!(commands(out).contains(&egui::ViewportCommand::CancelClose));
        let said = quiet(&mut app, &ctx);
        assert!(said.iter().any(|(l, _)| l == LOSE_ON_CLOSE), "{said:?}");
        press(&mut app, &ctx, "Keep editing");
        assert!(app.leaving.is_none());
        let out = frame(&mut app, &ctx, vec![], true, None);
        assert!(commands(out).contains(&egui::ViewportCommand::CancelClose));
        let nodes = quiet(&mut app, &ctx);
        let at = (nodes.iter())
            .find(|(l, _)| l == "Close without saving")
            .unwrap()
            .1
            .center();
        let mut events = crate::testing::click(at);
        let release = events.pop().unwrap();
        for events in events {
            frame(&mut app, &ctx, events, false, None).drop_without_applying_deltas();
        }
        let out = frame(&mut app, &ctx, release, false, None);
        assert!(commands(out).contains(&egui::ViewportCommand::Close));
        let out = frame(&mut app, &ctx, vec![], true, None);
        assert!(!commands(out).contains(&egui::ViewportCommand::CancelClose));

        let (_dir, ctx, mut app) = shown(false);
        let out = frame(&mut app, &ctx, vec![], true, None);
        assert!(!commands(out).contains(&egui::ViewportCommand::CancelClose));
        assert!(app.leaving.is_none());
    }

    /// Another capture dropped, or Open annotations…, with changes not saved asks first, in the
    /// web's words: Keep editing opens nothing; Open without saving opens the dropped one. With
    /// nothing unsaved, a drop opens at once. No file dialog is opened.
    #[test]
    fn opening_another_with_unsaved_changes_asks_first() {
        let fixtures = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fixtures"));
        let other = fixtures.join("energy.tickwave");
        let (_dir, ctx, mut app) = shown(true);
        frame(&mut app, &ctx, vec![], false, Some(&other)).drop_without_applying_deltas();
        assert!(app.opening.is_none());
        let said = quiet(&mut app, &ctx);
        assert!(said.iter().any(|(l, _)| l == LOSE_ON_OPEN), "{said:?}");
        press(&mut app, &ctx, "Keep editing");
        assert!(app.leaving.is_none() && app.opening.is_none());
        press(&mut app, &ctx, "Open annotations…");
        assert!(matches!(app.leaving, Some(Leave::Open(Next::Annotations))));
        assert!(app.dialog.is_none(), "no file dialog");
        press(&mut app, &ctx, "Keep editing");
        assert!(app.dialog.is_none() && app.leaving.is_none());
        frame(&mut app, &ctx, vec![], false, Some(&other)).drop_without_applying_deltas();
        press(&mut app, &ctx, "Open without saving");
        assert_eq!(
            app.opening.as_ref().map(|o| o.path.clone()),
            Some(other.clone())
        );

        let (_dir, ctx, mut app) = shown(false);
        frame(&mut app, &ctx, vec![], false, Some(&other)).drop_without_applying_deltas();
        assert!(app.leaving.is_none());
        assert_eq!(app.opening.as_ref().map(|o| o.path.clone()), Some(other));
    }

    /// A frame of `app` with `paths` dropped on its window together.
    fn dropping(app: &mut App, ctx: &Context, paths: &[PathBuf]) {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SIZE)),
            ..Default::default()
        };
        for path in paths {
            (input.dropped_files).push(std::sync::Arc::new(Dropped(path.clone())));
        }
        let mut eframe = eframe::Frame::_new_kittest();
        annotation_edit::tests::as_frame(|| {
            ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut eframe))
        })
        .drop_without_applying_deltas();
    }

    /// A context with AccessKit on, in the desktop face.
    fn desktop_context() -> Context {
        let ctx = Context::default();
        desktop::install(&ctx);
        ctx.enable_accesskit();
        ctx
    }

    /// Copies of fixtures `names` in a folder of their own, each under the name it is given.
    fn copies(names: &[(&str, &str)]) -> tempfile::TempDir {
        let fixtures = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fixtures"));
        let dir = tempfile::tempdir().unwrap();
        for (from, to) in names {
            std::fs::copy(fixtures.join(from), dir.path().join(to)).unwrap();
        }
        dir
    }

    /// Two recordings dropped with one's sidecar make the pick list: the web's lead, the
    /// recordings in order, ", with its annotations" by the one that has its sidecar. Choosing one
    /// opens it with that sidecar, and the list stays, marking it; Close puts the list away.
    #[test]
    fn several_recordings_dropped_make_a_list_each_opens_from() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let dir = copies(&[
            ("identify-swd.tickwave", "identify-swd.tickwave"),
            (
                "identify-swd.annotations.toml",
                "identify-swd.annotations.toml",
            ),
            ("identify-swd.swd.jsonl", "identify-swd.swd.jsonl"),
            ("identify-jtag.tickwave", "identify-jtag.tickwave"),
        ]);
        let d = dir.path();
        let ctx = desktop_context();
        let mut app = app(None);
        let names = [
            "identify-swd.tickwave",
            "identify-swd.annotations.toml",
            "identify-jtag.tickwave",
        ];
        dropping(&mut app, &ctx, &names.map(|n| d.join(n)));
        let nodes = quiet(&mut app, &ctx);
        let said: Vec<&str> = nodes.iter().map(|(l, _)| l.as_str()).collect();
        let at = |l: &str| {
            said.iter()
                .position(|s| *s == l)
                .unwrap_or_else(|| panic!("{l} in {said:?}"))
        };
        at("There are 2 recordings here. Choose one to open:");
        let (jtag, swd) = (at("identify-jtag.tickwave"), at("identify-swd.tickwave"));
        let row = |l: &str| nodes.iter().find(|(s, _)| s == l).unwrap().1;
        assert!(
            row("identify-jtag.tickwave").top() < row("identify-swd.tickwave").top(),
            "{jtag} {swd}"
        );
        assert_eq!(
            said.iter()
                .filter(|s| **s == ", with its annotations")
                .count(),
            1
        );
        assert!(
            row(", with its annotations").center().y == row("identify-swd.tickwave").center().y
        );
        press(&mut app, &ctx, "identify-swd.tickwave");
        run_until(&mut app, &ctx, SIZE, "the open", |app| {
            app.opening.is_none() && app.capture.is_some()
        });
        let sidecar = app
            .capture
            .as_ref()
            .and_then(|c| c.sidecar_path().map(Path::to_path_buf));
        assert_eq!(sidecar, Some(d.join("identify-swd.annotations.toml")));
        assert_eq!(
            app.set.as_ref().and_then(|s| s.chosen),
            Some(1),
            "marked, and still shown"
        );
        press(&mut app, &ctx, "Close");
        assert!(app.set.is_none());
    }

    /// The pick list holds its rows whole: with a few, every row shows in full and the list
    /// doesn't scroll, so nothing is cut at the panel's edge and no scroll bar shows; with more
    /// than its height holds, it scrolls.
    #[test]
    fn the_pick_list_shows_its_rows_whole_and_scrolls_past_its_height() {
        let ctx = desktop_context();
        for (count, scrolls) in [(2, false), (12, true)] {
            let mut app = app(None);
            let items: Vec<Item> = (0..count)
                .map(|i| Item::path(PathBuf::from(format!("/nowhere/r{i}.tickwave"))))
                .collect();
            let members: Vec<_> = (0..count).map(|i| (i, None)).collect();
            let mut set = Set::of(&members, &[], &items);
            set.chosen = Some(count - 1);
            app.set = Some(set);
            let row = |app: &mut App| {
                let nodes = quiet(app, &ctx);
                (nodes.iter())
                    .find(|(l, _)| l == "r0.tickwave")
                    .unwrap_or_else(|| panic!("{nodes:?}"))
                    .1
            };
            for _ in 0..3 {
                row(&mut app);
            }
            let before = row(&mut app);
            let wheel = vec![
                egui::Event::PointerMoved(before.center()),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -200.0),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                    modifiers: egui::Modifiers::NONE,
                },
            ];
            frame(&mut app, &ctx, wheel, false, None).drop_without_applying_deltas();
            for _ in 0..30 {
                row(&mut app);
            }
            let after = row(&mut app);
            assert_eq!(
                after != before,
                scrolls,
                "{count} rows: {before:?} then {after:?}"
            );
        }
    }

    /// A recording dropped with the only sidecar beside it opens with that sidecar, whatever its
    /// name; a folder dropped alone opens as its own files would, those in folders inside it left
    /// out.
    #[test]
    fn a_recording_opens_with_the_sidecar_dropped_with_it_and_a_folder_as_its_files() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let dir = copies(&[
            ("identify-swd.tickwave", "capture.tickwave"),
            ("identify-swd.annotations.toml", "notes.toml"),
            ("identify-swd.swd.jsonl", "identify-swd.swd.jsonl"),
        ]);
        let d = dir.path();
        std::fs::create_dir(d.join("inside")).unwrap();
        std::fs::copy(
            d.join("capture.tickwave"),
            d.join("inside").join("other.tickwave"),
        )
        .unwrap();
        let ctx = desktop_context();
        for drop in [
            vec![d.join("capture.tickwave"), d.join("notes.toml")],
            vec![d.to_path_buf()],
        ] {
            let mut app = app(None);
            dropping(&mut app, &ctx, &drop);
            assert!(app.set.is_none(), "{drop:?}: one recording, no list");
            run_until(&mut app, &ctx, SIZE, "the open", |app| {
                app.opening.is_none()
            });
            let sidecar = app
                .capture
                .as_ref()
                .and_then(|c| c.sidecar_path().map(Path::to_path_buf));
            assert_eq!(sidecar, Some(d.join("notes.toml")), "{drop:?}");
        }
    }

    fn zip(name: &str) -> PathBuf {
        PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/fixtures/zip"
        ))
        .join(name)
    }

    /// A zip opens as its files would, whichever tool wrote it: its recording with the sidecar
    /// beside it in the zip, said to stand beside the zip. The toolbar says it is unzipping
    /// meanwhile.
    #[test]
    fn a_zip_opens_as_its_files_would_whichever_tool_wrote_it() {
        let ctx = desktop_context();
        for name in ["stored.zip", "deflated.zip", "streamed.zip", "macos.zip"] {
            let mut app = app(None);
            dropping(&mut app, &ctx, &[zip(name)]);
            assert!(app.unzipping.is_some(), "{name}");
            let nodes = quiet(&mut app, &ctx);
            let said = format!("Unzipping {name}…");
            assert!(nodes.iter().any(|(l, _)| *l == said), "{name}: {nodes:?}");
            run_until(&mut app, &ctx, SIZE, name, |app| {
                app.unzipping.is_none() && app.opening.is_none()
            });
            assert_eq!(app.error, None, "{name}");
            let capture = app.capture.as_ref().expect(name);
            assert_eq!(capture.path, zip("identify-swd.tickwave"), "{name}");
            assert_eq!(
                capture.sidecar_path(),
                Some(zip("identify-swd.annotations.toml").as_path()),
                "{name}: the zip's"
            );
            assert_eq!(capture.annotation_failure(), None, "{name}");
            assert_eq!(app.repairable, None, "{name}");
        }
    }

    /// A zip of several recordings, or one dropped with a recording beside it, makes the pick
    /// list, each recording with its own sidecar from the zip.
    #[test]
    fn a_zip_of_several_recordings_makes_the_list() {
        let fixtures = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fixtures"));
        let ctx = desktop_context();
        for (drop, names) in [
            (
                vec![zip("set.zip")],
                ["identify-jtag.tickwave", "identify-swd.tickwave"],
            ),
            (
                vec![zip("deflated.zip"), fixtures.join("energy.tickwave")],
                ["energy.tickwave", "identify-swd.tickwave"],
            ),
        ] {
            let mut app = app(None);
            dropping(&mut app, &ctx, &drop);
            run_until(&mut app, &ctx, SIZE, "the unzip", |app| {
                app.unzipping.is_none()
            });
            let set = app
                .set
                .as_ref()
                .unwrap_or_else(|| panic!("{drop:?}: {:?}", app.error));
            let listed: Vec<String> = set.members.iter().map(|m| m.source.name()).collect();
            assert_eq!(listed, names, "{drop:?}");
            let hands: Vec<bool> = set.members.iter().map(|m| m.hand.is_some()).collect();
            assert_eq!(hands, [false, true], "{drop:?}");
            press(&mut app, &ctx, "identify-swd.tickwave");
            run_until(&mut app, &ctx, SIZE, "the open", |app| {
                app.opening.is_none() && app.capture.is_some()
            });
            let sidecar = app.capture.as_ref().and_then(|c| c.sidecar_path());
            assert_eq!(
                sidecar,
                Some(
                    drop[0]
                        .with_file_name("identify-swd.annotations.toml")
                        .as_path()
                ),
                "{drop:?}"
            );
        }
    }

    /// A sidecar from a zip reads the files it includes from the zip too, not from beside where
    /// its recording stands, whether the recording opens alone or from the list.
    #[test]
    fn a_zips_sidecar_reads_its_includes_from_the_zip() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let fixtures = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fixtures"));
        // The recordings in a folder of their own, without the sidecar's files.
        let dir = copies(&[
            ("identify-swd.tickwave", "identify-swd.tickwave"),
            ("identify-jtag.tickwave", "identify-jtag.tickwave"),
        ]);
        let d = dir.path();
        let read = |name: &str| Item {
            name: name.into(),
            at: At::Text(std::fs::read_to_string(fixtures.join(name)).unwrap()),
        };
        let sidecar = [
            read("identify-swd.annotations.toml"),
            read("identify-swd.swd.jsonl"),
        ];
        let ctx = desktop_context();
        for recordings in [
            vec!["identify-swd.tickwave"],
            vec!["identify-swd.tickwave", "identify-jtag.tickwave"],
        ] {
            let mut items: Vec<Item> = recordings.iter().map(|r| Item::path(d.join(r))).collect();
            items.extend(sidecar.iter().cloned());
            let mut app = app(None);
            app.take_items(&ctx, items);
            if app.set.is_some() {
                press(&mut app, &ctx, "identify-swd.tickwave");
            }
            run_until(&mut app, &ctx, SIZE, "the open", |app| {
                app.opening.is_none() && app.capture.is_some()
            });
            let capture = app.capture.as_ref().unwrap();
            assert_eq!(capture.annotation_failure(), None, "{recordings:?}");
            assert_eq!(
                capture.sidecar_path(),
                Some(d.join("identify-swd.annotations.toml").as_path()),
                "{recordings:?}"
            );
        }
    }

    /// A recording cut off inside a zip says so, and offers no Repair a copy…: there is no file
    /// of its own to repair.
    #[test]
    fn a_cut_off_recording_in_a_zip_offers_no_repair() {
        let mut bytes = std::fs::read(zip("stored.zip")).unwrap();
        let central = (0..bytes.len() - 4)
            .find(|&i| bytes[i..i + 4] == *b"PK\x01\x02")
            .unwrap();
        // The stored recording's sizes, both of them, cut to its first 3000 bytes.
        for field in [20, 24] {
            bytes[central + field..central + field + 4].copy_from_slice(&3000u32.to_le_bytes());
        }
        let dir = tempfile::tempdir().unwrap();
        let cut = dir.path().join("cut.zip");
        std::fs::write(&cut, bytes).unwrap();
        let ctx = desktop_context();
        let mut app = app(None);
        dropping(&mut app, &ctx, &[cut]);
        let nodes = run_until(&mut app, &ctx, SIZE, "the open", |app| {
            app.unzipping.is_none() && app.opening.is_none()
        });
        let says = Failure::Unfinished {
            name: "identify-swd.tickwave".into(),
        }
        .words();
        assert_eq!(app.error.as_deref(), Some(says.as_str()));
        assert_eq!(app.repairable, None);
        assert!(
            !nodes.iter().any(|(l, _)| l == "Repair a copy…"),
            "{nodes:?}"
        );
    }

    /// A zip the viewer can't take says why on the toolbar, in the Open page's words.
    #[test]
    fn a_zip_it_cannot_take_says_why() {
        let ctx = desktop_context();
        let mut app = app(None);
        dropping(&mut app, &ctx, &[zip("duplicate.zip")]);
        let nodes = run_until(&mut app, &ctx, SIZE, "the unzip", |app| {
            app.unzipping.is_none()
        });
        let says = "duplicate.zip couldn't be unzipped: a/identify-swd.tickwave and \
                    b/identify-swd.tickwave share a name, so either could be the one meant.";
        assert_eq!(app.error.as_deref(), Some(says));
        assert!(nodes.iter().any(|(l, _)| l == says), "{nodes:?}");
        assert!(app.capture.is_none() && app.set.is_none());
    }

    /// A sidecar dropped alone is read over the recording shown, as Open annotations… reads one;
    /// with nothing shown it says, in the Open page's words, that it has nothing to draw. A capture
    /// says to convert it first.
    #[test]
    fn a_sidecar_dropped_alone_reads_over_the_recording_shown() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let dir = copies(&[
            ("identify-swd.tickwave", "identify-swd.tickwave"),
            ("identify-swd.annotations.toml", "notes.annotations.toml"),
            ("identify-swd.swd.jsonl", "identify-swd.swd.jsonl"),
        ]);
        let d = dir.path();
        let ctx = desktop_context();
        let mut nothing = app(None);
        dropping(&mut nothing, &ctx, &[d.join("notes.annotations.toml")]);
        assert_eq!(nothing.error.as_deref(), Some(files::SIDECAR_ALONE));
        assert!(nothing.opening.is_none());
        let shown = Capture::open(&ctx, d.join("identify-swd.tickwave"), None).unwrap();
        assert_eq!(shown.sidecar_path(), None);
        let mut app = app(Some(shown));
        dropping(&mut app, &ctx, &[d.join("notes.annotations.toml")]);
        assert!(
            app.opening.as_ref().is_some_and(|o| o.replace_annotations),
            "read over it"
        );
        run_until(&mut app, &ctx, SIZE, "the open", |app| {
            app.opening.is_none()
        });
        let sidecar = app
            .capture
            .as_ref()
            .and_then(|c| c.sidecar_path().map(Path::to_path_buf));
        assert_eq!(sidecar, Some(d.join("notes.annotations.toml")));
        let vcd = PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/import/demo-logic.vcd"
        ));
        dropping(&mut app, &ctx, &[vcd]);
        assert_eq!(app.error.as_deref(), Some(CONVERT_FIRST));
    }

    /// Choosing from the list with the annotations' changes not saved asks first, in the web's
    /// words, as another recording dropped does.
    #[test]
    fn choosing_from_the_list_with_unsaved_changes_asks_first() {
        let (_dir, ctx, mut app) = shown(true);
        let fixtures = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fixtures"));
        let paths = [
            fixtures.join("energy.tickwave"),
            fixtures.join("phased.tickwave"),
        ];
        let items: Vec<Item> = paths.into_iter().map(Item::path).collect();
        app.set = Some(Set::of(&[(0, None), (1, None)], &[], &items));
        press(&mut app, &ctx, "phased.tickwave");
        assert!(matches!(app.leaving, Some(Leave::Open(Next::Member(1)))));
        assert!(app.opening.is_none());
        let said = quiet(&mut app, &ctx);
        assert!(said.iter().any(|(l, _)| l == LOSE_ON_OPEN), "{said:?}");
    }

    /// A line on the toolbar takes the room left on the controls' row, cut to fit: with a
    /// capture shown in a window too narrow for the words, a failed open of another file leaves
    /// the toolbar one row high and the plot where it was.
    #[test]
    fn a_long_line_leaves_the_toolbar_and_the_plot_in_place() {
        let fixtures = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fixtures"));
        let ctx = Context::default();
        desktop::install(&ctx);
        ctx.enable_accesskit();
        let shown = Capture::open(&ctx, fixtures.join("energy.tickwave"), None).unwrap();
        let mut app = app(Some(shown));
        let size = egui::vec2(1400.0, 700.0);
        let drawn = |app: &mut App| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            let mut eframe = eframe::Frame::_new_kittest();
            let out = annotation_edit::tests::as_frame(|| {
                ctx.run_ui(input, |ui| {
                    eframe::App::logic(app, ui.ctx(), &mut eframe);
                    eframe::App::ui(app, ui, &mut eframe)
                })
            });
            let nodes = labelled(&out);
            out.drop_without_applying_deltas();
            nodes
        };
        let at = |nodes: &[(String, egui::Rect)], label: &str| {
            (nodes.iter())
                .find(|(l, _)| l.starts_with(label))
                .unwrap_or_else(|| panic!("{label} in {nodes:?}"))
                .1
        };
        for _ in 0..5 {
            drawn(&mut app);
        }
        let before = drawn(&mut app);
        let dir = tempfile::tempdir().unwrap();
        let missing = dir
            .path()
            .join("a-recording-whose-name-is-long-enough-not-to-fit.tickwave");
        app.open(&ctx, missing, None, OpenAt::default());
        let t = std::time::Instant::now();
        let after = loop {
            let nodes = drawn(&mut app);
            if app.opening.is_none() {
                break drawn(&mut app);
            }
            assert!(
                t.elapsed() < std::time::Duration::from_secs(20),
                "{nodes:?}"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
        };
        let error = app.error.clone().expect("the open failed");
        let line = at(&after, &error);
        let open = at(&after, "Open…");
        assert_eq!(line.center().y, open.center().y, "on the controls' row");
        assert!(line.right() <= size.x, "cut to the window: {line:?}");
        assert_eq!(at(&after, "Plot."), at(&before, "Plot."), "the plot stays");
    }

    /// Frames of `app` in a window `size` points, the app's logic run in each, until `done`.
    /// Returns the last frame's labelled nodes.
    fn run_until(
        app: &mut App,
        ctx: &Context,
        size: egui::Vec2,
        what: &str,
        done: impl Fn(&App) -> bool,
    ) -> Vec<(String, egui::Rect)> {
        let t = std::time::Instant::now();
        loop {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            let mut eframe = eframe::Frame::_new_kittest();
            let out = annotation_edit::tests::as_frame(|| {
                ctx.run_ui(input, |ui| {
                    eframe::App::logic(app, ui.ctx(), &mut eframe);
                    eframe::App::ui(app, ui, &mut eframe)
                })
            });
            let nodes = labelled(&out);
            out.drop_without_applying_deltas();
            if done(app) {
                return nodes;
            }
            assert!(
                t.elapsed() < std::time::Duration::from_secs(20),
                "{what}: {nodes:?}"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    /// An open that finds a local file cut off offers Repair a copy… on the toolbar's row,
    /// leaving the toolbar and the plot where they were; another failure offers nothing. The copy
    /// written opens, and the file repaired keeps its bytes.
    #[test]
    fn a_cut_off_file_offers_a_repaired_copy_that_opens() {
        let fixtures = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fixtures"));
        let dir = tempfile::tempdir().unwrap();
        let cut = dir.path().join("cut.tickwave");
        let bytes = std::fs::read(fixtures.join("swd50-cut.tickwave")).unwrap()[..60_000].to_vec();
        std::fs::write(&cut, &bytes).unwrap();
        let notes = dir.path().join("notes.tickwave");
        std::fs::write(&notes, "not a recording\n".repeat(4000)).unwrap();
        let ctx = Context::default();
        desktop::install(&ctx);
        ctx.enable_accesskit();
        let shown = Capture::open(&ctx, fixtures.join("energy.tickwave"), None).unwrap();
        let mut app = app(Some(shown));
        let size = egui::vec2(1400.0, 700.0);
        let at = |nodes: &[(String, egui::Rect)], label: &str| {
            (nodes.iter())
                .find(|(l, _)| l.starts_with(label))
                .map(|(_, r)| *r)
        };
        let before = run_until(&mut app, &ctx, size, "drawn", |_| true);
        app.open(&ctx, cut.clone(), None, OpenAt::default());
        run_until(&mut app, &ctx, size, "the open", |app| {
            app.opening.is_none()
        });
        let offered = run_until(&mut app, &ctx, size, "drawn", |_| true);
        let button = at(&offered, "Repair a copy…").expect("offered");
        assert_eq!(button.center().y, at(&offered, "Open…").unwrap().center().y);
        assert_eq!(
            at(&offered, "Plot."),
            at(&before, "Plot."),
            "the plot stays"
        );
        app.open(&ctx, notes, None, OpenAt::default());
        run_until(&mut app, &ctx, size, "the open", |app| {
            app.opening.is_none()
        });
        let refused = run_until(&mut app, &ctx, size, "drawn", |_| true);
        assert_eq!(
            at(&refused, "Repair a copy…"),
            None,
            "not for a file that isn't one"
        );
        let copy = dir.path().join("cut-repaired.tickwave");
        app.repair(&ctx, cut.clone(), copy.clone());
        run_until(
            &mut app,
            &ctx,
            size,
            "the repair and the copy's open",
            |app| app.repairing.is_none() && app.opening.is_none(),
        );
        assert_eq!(app.error, None);
        let title = app.capture.as_ref().map(|c| c.title().to_owned());
        assert_eq!(title.as_deref(), Some("cut-repaired.tickwave"));
        assert_eq!(
            std::fs::read(&cut).unwrap(),
            bytes,
            "the file repaired is read only"
        );
    }

    /// A copy named as the file repaired, however the path spells it, is refused before anything
    /// runs: the file stays as it is.
    #[test]
    fn a_repair_never_writes_over_the_file_it_repairs() {
        let fixtures = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fixtures"));
        let dir = tempfile::tempdir().unwrap();
        let cut = dir.path().join("cut.tickwave");
        let bytes = std::fs::read(fixtures.join("swd50-cut.tickwave")).unwrap()[..60_000].to_vec();
        std::fs::write(&cut, &bytes).unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        let ctx = Context::default();
        let mut app = app(None);
        let around = dir.path().join("sub").join("..").join("cut.tickwave");
        assert_ne!(around, cut, "another spelling");
        for to in [cut.clone(), around] {
            app.repair(&ctx, cut.clone(), to);
            assert!(app.repairing.is_none(), "nothing runs");
            assert_eq!(
                app.error.as_deref(),
                Some("Choose another file for the copy: cut.tickwave stays as it is.")
            );
        }
        assert_eq!(std::fs::read(&cut).unwrap(), bytes);
    }

    /// While a copy is written, Stop repair stands where Repair a copy… was, and stops it: its
    /// words come to the toolbar's line.
    #[test]
    fn stop_repair_stops_the_copy() {
        let ctx = Context::default();
        desktop::install(&ctx);
        ctx.enable_accesskit();
        let mut app = app(None);
        let from = PathBuf::from("cut.tickwave");
        app.repairable = Some(from.clone());
        let offered = quiet(&mut app, &ctx);
        let place = (offered.iter())
            .find(|(l, _)| l == "Repair a copy…")
            .unwrap()
            .1;
        let result = Pending::cancellable(&ctx, "held repair", |stop| {
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            Err("The repair of cut.tickwave stopped, and wrote nothing.".to_owned())
        })
        .unwrap();
        app.repairing = Some(Repairing {
            from,
            to: PathBuf::from("copy.tickwave"),
            size: 100,
            read: Arc::new(AtomicU64::new(40)),
            result,
        });
        let running = quiet(&mut app, &ctx);
        let stop = (running.iter())
            .find(|(l, _)| l == "Stop repair")
            .unwrap()
            .1;
        // Nothing else opens meanwhile: the copy opens once it is written.
        let fixtures = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fixtures"));
        frame(
            &mut app,
            &ctx,
            vec![],
            false,
            Some(&fixtures.join("energy.tickwave")),
        )
        .drop_without_applying_deltas();
        assert!(
            app.opening.is_none(),
            "a drop opens nothing while the copy is written"
        );
        assert_eq!(stop.min, place.min, "in Repair a copy…'s place");
        assert!(
            running
                .iter()
                .any(|(l, _)| l == "Repairing cut.tickwave: 40 %"),
            "{running:?}"
        );
        press(&mut app, &ctx, "Stop repair");
        run_until(&mut app, &ctx, SIZE, "the stop", |app| {
            app.repairing.is_none()
        });
        assert_eq!(
            app.error.as_deref(),
            Some("The repair of cut.tickwave stopped, and wrote nothing.")
        );
    }

    /// An open that fails says why in the Open page's words: on the toolbar's line, read out as
    /// it changes, and with nothing shown, in full in the empty window too, under what it says,
    /// which keeps its place.
    #[test]
    fn a_failed_open_says_why_on_the_toolbar_and_in_the_empty_window() {
        let dir = tempfile::tempdir().unwrap();
        let notes = dir.path().join("notes.tickwave");
        std::fs::write(&notes, "not a recording\n".repeat(4000)).unwrap();
        let said = "notes.tickwave isn't a tickwave recording. The viewer reads .tickwave files, \
                    and converts a capture into one first.";
        let ctx = Context::default();
        desktop::install(&ctx);
        ctx.enable_accesskit();
        let mut app = app(None);
        let hint = HINT;
        let place = |app: &mut App| {
            let nodes = quiet(app, &ctx);
            (nodes.iter()).find(|(l, _)| l == hint).unwrap().1
        };
        let before = place(&mut app);
        app.open(&ctx, notes, None, OpenAt::default());
        let t = std::time::Instant::now();
        while app.opening.is_some() {
            assert!(t.elapsed() < std::time::Duration::from_secs(20), "the open");
            ctx.run_ui(egui::RawInput::default(), |ui| {
                eframe::App::logic(&mut app, ui.ctx(), &mut eframe::Frame::_new_kittest())
            })
            .drop_without_applying_deltas();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(app.error.as_deref(), Some(said));
        let out = frame(&mut app, &ctx, vec![], false, None);
        let update = out.platform_output.accesskit_update.as_ref().unwrap();
        let shown: Vec<(String, bool)> = (update.nodes.iter())
            .filter(|(_, n)| n.role() == egui::accesskit::Role::Label)
            .filter_map(|(_, n)| {
                let text = n.label().or(n.value())?;
                (text == said).then(|| {
                    (
                        text.to_owned(),
                        n.live() == Some(egui::accesskit::Live::Polite),
                    )
                })
            })
            .collect();
        out.drop_without_applying_deltas();
        assert_eq!(
            shown.iter().filter(|(_, live)| *live).count(),
            1,
            "the toolbar's line, read out: {shown:?}"
        );
        assert_eq!(shown.len(), 2, "and in the window: {shown:?}");
        let nodes = quiet(&mut app, &ctx);
        let widest = (nodes.iter())
            .filter(|(l, _)| l == said)
            .map(|(_, r)| r.width())
            .fold(f32::INFINITY, f32::min);
        assert!(widest <= EMPTY_WIDTH, "the window's, wrapped: {widest}");
        assert_eq!(
            place(&mut app),
            before,
            "what the window says keeps its place"
        );
    }

    /// View → Recording details stays as the reader set it when another recording opens: the
    /// panel shows the new recording's details.
    #[test]
    fn recording_details_stay_shown_across_an_open() {
        let fixtures = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fixtures"));
        let ctx = Context::default();
        desktop::install(&ctx);
        ctx.enable_accesskit();
        let shown = Capture::open(&ctx, fixtures.join("identify-swd.tickwave"), None).unwrap();
        let mut app = app(Some(shown));
        press(&mut app, &ctx, "View");
        press(&mut app, &ctx, "Recording details");
        let said = |app: &mut App, words: &str| quiet(app, &ctx).iter().any(|(l, _)| l == words);
        assert!(said(&mut app, "identify-swd.tickwave"), "the panel is on");
        app.open(
            &ctx,
            fixtures.join("energy.tickwave"),
            None,
            OpenAt::default(),
        );
        let t = std::time::Instant::now();
        while app.opening.is_some() {
            assert!(
                t.elapsed() < std::time::Duration::from_secs(20),
                "energy opens"
            );
            ctx.run_ui(egui::RawInput::default(), |ui| {
                eframe::App::logic(&mut app, ui.ctx(), &mut eframe::Frame::_new_kittest())
            })
            .drop_without_applying_deltas();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(said(&mut app, "Recording details"), "still shown");
        assert!(
            said(&mut app, "A synthetic energy capture"),
            "the new recording's"
        );
    }

    /// The window takes the recording's title once it opens, its file's name where it states
    /// none.
    #[test]
    fn the_window_is_titled_by_the_recording() {
        let fixtures = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fixtures"));
        for (name, title) in [
            ("energy.tickwave", "A synthetic energy capture · tickwave"),
            ("identify-swd.tickwave", "identify-swd.tickwave · tickwave"),
        ] {
            let ctx = Context::default();
            let mut app = app(None);
            app.open(&ctx, fixtures.join(name), None, OpenAt::default());
            let t = std::time::Instant::now();
            loop {
                let out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    eframe::App::logic(&mut app, ui.ctx(), &mut eframe::Frame::_new_kittest())
                });
                let titled = commands(out).contains(&egui::ViewportCommand::Title(title.into()));
                if titled {
                    break;
                }
                assert!(app.opening.is_some(), "{name} opened without the title");
                assert!(t.elapsed() < std::time::Duration::from_secs(20), "{name}");
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
    }

    #[test]
    fn the_icon_decodes() {
        let icon = icon();
        assert_eq!((icon.width, icon.height), (128, 128));
        assert_eq!(icon.rgba.len(), 128 * 128 * 4);
    }

    #[test]
    fn export_replaces_a_file_and_cleans_up_if_the_rename_fails() {
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("decode.tsv");
        write_export(&destination, "time\tlabel\n").unwrap();
        write_export(&destination, "1 µs\tread\n").unwrap();
        assert_eq!(
            std::fs::read_to_string(destination).unwrap(),
            "1 µs\tread\n"
        );
        let directory = dir.path().join("directory");
        std::fs::create_dir(&directory).unwrap();
        assert!(write_export(&directory, "ignored").is_err());
        assert!(directory.is_dir());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }
}
