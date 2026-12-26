#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod annotation_bundle;
mod annotation_edit;
mod asked;
mod capture;
mod capture_list;
mod capture_words;
mod carry;
mod convert;
mod derive_form;
mod explain;
mod export_form;
mod facts;
#[cfg(feature = "figures")]
mod figures;
mod files;
mod folders;
mod http;
mod lines;
mod measurements;
mod merge;
mod merge_settings;
mod navigation;
mod pairs;
mod picture;
mod save;
mod settings;
mod setup;
mod sidecar;
mod source;
mod spool;
mod stepper;
mod steps;
#[cfg(test)]
mod testing;

use std::borrow::Cow;
use std::io;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::SystemTime;

use asked::Asking;
use capture::{Capture, MERGE_UNEDITED, Stage};
use capture_list::Pressed as BarPressed;
use clap::Parser;
use eframe::egui::{self, Context, Ui};
use escapement_tickwave_decode::recipe::{Entry, Registry};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_desktop::rfd::AsyncFileDialog;
use escapement_tickwave_desktop::{
    self as desktop, FaceChoice, KeptFace, Pending, Role, Stopped, picker,
};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::panel::menu_item;
use escapement_tickwave_egui::view::readouts::format_bytes;
use escapement_tickwave_egui::view::time::TimeSpec;
use escapement_tickwave_import::repair;
use escapement_tickwave_viewing::Places;
use explain::Failure;
use files::{Added, CAPTURE_SIDECAR, Set, Shown, Taken};
use http::Http;
use navigation::{OpenAt, parse_window};
use settings::Settings;
use source::{At, Hand, Item, Source, filename};
use std::ops::Range;

const APP_ID: &str = "io.github.escapement_project.Tickwave";
const TITLE: &str = "tickwave";
/// The most the empty window's words and errors take across.
const EMPTY_WIDTH: f32 = 560.0;
/// What Use the setup of a recording… does, and when it does nothing.
const SETUP: &str =
    "Take the channels' names and order, and the decoders, of a recording you saved";
const NO_SETUP: &str = "A capture you've just opened takes one, before you save it";
/// What the empty window says opens: the Open page's words.
const HINT: &str = "Choose Open… or drop files here: a .tickwave recording, with its sidecar's \
                    .toml and .jsonl files if it has them. Or convert a capture: a Saleae \
                    export's folder, a sigrok .sr file, or a .vcd or .csv file. A folder or a \
                    .zip of any of these opens too.";
/// The most the pick list takes of the window's height; past it, it scrolls.
const PICK_HEIGHT: f32 = 160.0;
/// The names Open… and Add… offer: a recording, its sidecar's files, a capture's, and a zip of
/// them.
const PICKED: [&str; 10] = [
    "tickwave", "toml", "jsonl", "zip", "sr", "vcd", "csv", "bin", "sal", "dsl",
];
/// What Add… does, on hover and for a screen reader: the page's words for its control.
const ADD: &str = "Add a capture or recording to merge with this one";
const MORE_TO_ADD: &str = "More ways to add";
const OPEN: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::O);
/// Open an address…: the desktop's open-location key.
const ADDRESS: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::L);
/// Seconds of input time an open, or the plot's data, may take before the toolbar says it is
/// still loading: the web's `STALL_MS`.
const STALL: f64 = 5.0;
const STILL_LOADING: &str = "Still loading after 5 s.";

#[derive(Parser)]
#[command(
    name = "tickwave-viewer",
    version,
    about = "Open a tickwave capture in the native viewer"
)]
struct Args {
    /// What to open: a finished .tickwave recording, a file or an http:// or https:// address; or
    /// a capture to convert, a folder or a zip, as Open… takes them.
    capture: Option<PathBuf>,
    /// Open with this sidecar's hand-written TOML file: a file, or an address.
    #[arg(long, requires = "capture", value_name = "FILE")]
    sidecar: Option<PathBuf>,
    /// Open at an annotation ID or decoded citation.
    #[arg(long, requires = "capture", value_name = "ID")]
    at: Option<String>,
    /// Open at START..END, both in ticks or both with time units.
    #[arg(long, requires = "capture", value_parser = parse_window, value_name = "START..END")]
    window: Option<Range<TimeSpec>>,
    /// Open on the persistence view the sidecar's `[[persistence]]` table of this ID gives, in
    /// place of the plot. With an ID the sidecar lacks, the plot shows and the toolbar says so.
    #[arg(long, requires = "capture", value_name = "ID")]
    persistence: Option<String>,
}

impl Args {
    /// Where the capture given opens: `--at`, `--window` and `--persistence`.
    fn target(&mut self) -> OpenAt {
        OpenAt {
            id: self.at.take(),
            window: self.window.take(),
            persistence: self.persistence.take(),
        }
    }
}

struct Opening {
    /// As the toolbar names it.
    name: String,
    /// The local file it is, which Repair a copy… repairs where it is cut off.
    file: Option<PathBuf>,
    /// Read by its address: it can take a while, and Stop stops it.
    address: bool,
    replace_annotations: bool,
    /// What wasn't saved as it began, which the reader was asked about then.
    unsaved: Unsaved,
    /// When it began, in input time.
    began: f64,
    received: Arc<Received>,
    /// A capture converting as it opens: how far it has got, stopped when the open is put away.
    converting: Option<convert::Converting>,
    /// The shown capture converted again to add a channel, with the notes and decoders on it as
    /// that began.
    again: Option<Option<String>>,
    result: Pending<Result<Capture, Failure>>,
}

/// What another capture in the shown one's place would lose.
#[derive(Clone, Copy, Default)]
struct Unsaved {
    /// The annotations' changes.
    annotations: bool,
    /// Those, or a shaped capture that isn't saved as it stands.
    any: bool,
}

impl Unsaved {
    fn of(shown: Option<&Capture>) -> Self {
        shown.map_or_else(Self::default, |c| Self {
            annotations: c.editing_changed(),
            any: c.unsaved(),
        })
    }

    /// Whether it holds something that `before` didn't.
    fn more_than(self, before: Self) -> bool {
        (self.annotations && !before.annotations) || (self.any && !before.any)
    }
}

/// What has come of a file a server sends whole, and the size it states (`u64::MAX` where it
/// states none).
struct Received {
    got: AtomicU64,
    of: AtomicU64,
}

/// Open an address…'s form: the Open page's two fields, and why the last Open was refused.
#[derive(Default)]
struct AddressForm {
    recording: String,
    sidecar: String,
    problem: Option<String>,
    /// The form's first frame has put the keyboard in the recording's field.
    focused: bool,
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

/// Zips being unzipped, `names` theirs, before their files are taken with the rest of a set, or
/// added to a merge where `adding`: a Saleae export among them is named after `folder`.
struct Unzipping {
    names: String,
    folder: Option<String>,
    adding: bool,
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
        contents: Contents,
        picked: Pending<Option<PathBuf>>,
    },
    /// Where to write a repaired copy of the recording at `from`.
    Repair {
        from: PathBuf,
        picked: Pending<Option<PathBuf>>,
    },
    /// Where Export…'s form writes.
    ExportAs(Pending<Option<PathBuf>>),
    /// Where Save writes the shaped capture.
    Save(Pending<Option<PathBuf>>),
    /// A recording whose setup the capture shaped takes.
    Setup(Pending<Option<PathBuf>>),
    /// Files to add to merge with the recording shown.
    Add(Pending<Option<Vec<PathBuf>>>),
    /// A folder whose own files to add.
    AddFolder(Pending<Option<PathBuf>>),
    /// A WASM module of decoders to load.
    Module(Pending<Option<PathBuf>>),
}

/// What an export writes.
enum Contents {
    /// Decoded rows or lines.
    Text(String),
    /// The plot, as a PNG.
    Picture(egui::ColorImage),
}

/// What the reader asked for that loses the annotations' unsaved changes: the ask waits on them.
enum Leave {
    /// The window's close, cancelled while the ask waits.
    Close,
    /// Another capture: by Open… or its shortcut, Open annotations…, a drop, or Shape again.
    Open(Next),
    /// A capture that has opened, in place of one the reader changed while it did: `over` where it
    /// is the one shown, with another sidecar.
    Place { opened: Box<Capture>, over: bool },
}

enum Next {
    Pick,
    Folder,
    Annotations,
    /// The files dropped, a dropped folder's own files in its place, with its name.
    Dropped(Vec<PathBuf>, Option<String>),
    /// The pick list's recording at this place.
    Member(usize),
    /// The capture the recording shown was saved from, back in its place (Shape again).
    ShapeAgain,
    /// Repair a copy… of the file the last open found cut off, which then opens.
    Repair,
    /// Files to add to merge with the recording shown, or a folder's where `folder`.
    Add {
        folder: bool,
    },
    /// A recording by its address, with its sidecar's: an address or a path.
    Address {
        recording: String,
        sidecar: Option<String>,
    },
}

const REPAIR: &str = "Repair a copy…";

/// The asks' words: the web's before another recording opens (site/site.ts `leaveEdits`), and the
/// same for the window's close.
const LOSE_ON_CLOSE: &str =
    "The annotations have changes that aren't saved. Close the window and lose them?";
const LOSE_ON_OPEN: &str =
    "The annotations have changes that aren't saved. Open another recording and lose them?";
/// The same before Shape again puts away the recording Save wrote, and its notes with it.
const LOSE_ON_SHAPE_AGAIN: &str =
    "The annotations have changes that aren't saved. Shape again and lose them?";
/// The same where they were saved: the capture still has them as they were.
const LEAVE_ON_SHAPE_AGAIN: &str =
    "The annotations saved since aren't on the capture. Shape again without them?";
/// The asks' words where a capture shaped isn't saved as it stands.
const LOSE_CAPTURE_ON_CLOSE: &str = "The capture isn't saved: its channels' settings, moves, trims, \
                                     notes and decoders go with it. Close the window and lose them?";
const LOSE_CAPTURE_ON_OPEN: &str = "The capture isn't saved: its channels' settings, moves, trims, \
                                    notes and decoders go with it. Open another and lose them?";

impl Dialog {
    /// What the reader picked once the dialog has closed: none where they cancelled it.
    fn picked(&self) -> Option<Result<Option<Vec<PathBuf>>, Stopped>> {
        let one = |picked: &Pending<Option<PathBuf>>| {
            (picked.poll()).map(|answer| answer.map(|path| path.map(|p| vec![p])))
        };
        match self {
            Dialog::Open(picked) | Dialog::Add(picked) => picked.poll(),
            Dialog::Folder(picked)
            | Dialog::AddFolder(picked)
            | Dialog::Annotations { picked, .. }
            | Dialog::Export { picked, .. }
            | Dialog::Repair { picked, .. }
            | Dialog::Setup(picked)
            | Dialog::Module(picked)
            | Dialog::ExportAs(picked)
            | Dialog::Save(picked) => one(picked),
        }
    }
}

/// A module's decoders, or why it gives none.
type Loaded = Result<Vec<Entry>, String>;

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
    /// The decoders any recording's tables may name: those built in, and those of the modules
    /// loaded since the window opened. A module loading, by its file's name.
    registry: Arc<Registry>,
    loading: Option<(String, Pending<Loaded>)>,
    error: Option<String>,
    /// The recordings of the last set taken that held several, which the pick list shows.
    set: Option<Set>,
    /// The local file the last open found cut off, which Repair a copy… repairs.
    repairable: Option<PathBuf>,
    repairing: Option<Repairing>,
    unzipping: Option<Unzipping>,
    /// Where a zip's deflated files are unzipped to: the user's cache folder's `tickwave`.
    spools: PathBuf,
    /// Open an address…'s form, while it shows.
    address: Option<AddressForm>,
    /// What waits on the reader's answer to losing the annotations' unsaved changes.
    leaving: Option<Leave>,
    /// The reader chose to close without saving: the next close goes through.
    closing: bool,
    /// What a program asking what the viewer shows is told, and the reader of it.
    asking: Asking,
    #[cfg(feature = "figures")]
    figures: Option<figures::Figures>,
}

impl App {
    fn new(ctx: &Context, mut args: Args) -> Self {
        desktop::install(ctx);
        desktop::follow_desktop_face(ctx);
        desktop::follow_desktop_motion(ctx);
        // Spool files a run that stopped left behind, off the window's thread.
        let spools = spool::folder();
        let _ = std::thread::Builder::new()
            .name("tickwave spools".into())
            .spawn(move || spool::clean(&spools, spool::AGE, SystemTime::now()));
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
            registry: Arc::new(registry()),
            loading: None,
            error,
            set: None,
            repairable: None,
            repairing: None,
            unzipping: None,
            spools: spool::folder(),
            address: None,
            leaving: None,
            closing: false,
            asking: Asking::default(),
            #[cfg(feature = "figures")]
            figures: figures::Figures::from_env(),
        };
        // Without it the viewer is whole but for `tickwave viewing`, which then finds none.
        let _ = app.asking.start(ctx, Places::of_user());
        let target = args.target();
        if let Some(capture) = args.capture {
            app.open_given(ctx, capture, args.sidecar, target);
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

    /// Opens what the command line gave: a file or an address, with a sidecar that is either;
    /// with neither a sidecar nor a place to open at, a folder, a capture or a zip as Open… takes
    /// it. Any other file opens as a recording, whatever its name.
    fn open_given(
        &mut self,
        ctx: &Context,
        capture: PathBuf,
        annotations: Option<PathBuf>,
        target: OpenAt,
    ) {
        let text = |p: &PathBuf| p.to_string_lossy().into_owned();
        let sidecar = annotations.as_ref().map(text);
        let plain = sidecar.is_none() && target.id.is_none() && target.window.is_none();
        if plain && !is_address(&text(&capture)) {
            if capture.is_dir() {
                match own_files(&capture) {
                    Ok(paths) => self.take(ctx, paths, folder_name(&capture)),
                    Err(why) => {
                        self.error = Some(format!("Could not read {}: {why}", capture.display()))
                    }
                }
                return;
            }
            let taken = files::taken(&[filename(&capture)], Shown::Nothing);
            match taken {
                Taken::Convert | Taken::Unzip { .. } => return self.take(ctx, vec![capture], None),
                _ => {
                    if let Some(why) = files::unread_own(&[filename(&capture)]) {
                        self.error = Some(why.into());
                        return;
                    }
                }
            }
        }
        match (is_address(&text(&capture)), &sidecar) {
            (true, _) => self.open_address(ctx, text(&capture), sidecar, target),
            (false, Some(sidecar)) if is_address(sidecar) => {
                let (sidecar, options) = (sidecar.clone(), self.reading());
                let source = Source::File(capture);
                let name = source.name();
                let file = source.file().map(Path::to_path_buf);
                self.begin(ctx, name, file, false, true, move |ctx, _, _| {
                    let hand = sidecar_at(&sidecar, &options);
                    open_at(ctx, source, Some(hand), target)
                });
            }
            (false, _) => self.open(ctx, capture, annotations, target),
        }
    }

    /// How the viewer reads an address: a file sent whole goes where a zip's deflated files do.
    fn reading(&self) -> http::Options {
        let options = http::Options {
            // The tests' servers are on this machine, whatever proxy the environment names.
            proxies: !cfg!(test),
            ..http::Options::new(self.spools.clone())
        };
        #[cfg(test)]
        let options = tests::READING.with(|tuned| (tuned.borrow())(options));
        options
    }

    /// Opens the recording `source` holds on a worker, with the sidecar `hand` or the one beside
    /// it, at `target`.
    fn open_source(&mut self, ctx: &Context, source: Source, hand: Option<Hand>, target: OpenAt) {
        let replace = self.capture.is_some() && hand.is_some();
        let name = source.name();
        let file = source.file().map(Path::to_path_buf);
        self.begin(ctx, name, file, replace, false, move |ctx, _, _| {
            open_at(ctx, source, hand, target)
        });
    }

    /// Opens the recording at the address `url` on a worker, with the sidecar `sidecar` gives,
    /// an address or a path, at `target`.
    fn open_address(
        &mut self,
        ctx: &Context,
        url: String,
        sidecar: Option<String>,
        target: OpenAt,
    ) {
        let replace = self.capture.is_some() && sidecar.is_some();
        let options = self.reading();
        let name = http::name_of_address(&url);
        self.begin(
            ctx,
            name,
            None,
            replace,
            true,
            move |ctx, stop, received| {
                let mut heard = |got, of: Option<u64>| {
                    received.got.store(got, Ordering::Relaxed);
                    received.of.store(of.unwrap_or(u64::MAX), Ordering::Relaxed);
                    ctx.request_repaint();
                };
                let http = Http::open(&url, options.clone(), stop, &mut heard)
                    .map_err(|e| Failure::of_http(&e))?;
                let hand = sidecar.map(|sidecar| sidecar_at(&sidecar, &options));
                open_at(ctx, Source::Url(Arc::new(http)), hand, target)
            },
        );
    }

    /// Runs `job` on a worker as the open under way, in place of any other: the one it replaces
    /// is dropped, which stops it, and what it was reading goes with it, a spool file included.
    fn begin(
        &mut self,
        ctx: &Context,
        name: String,
        file: Option<PathBuf>,
        replace_annotations: bool,
        address: bool,
        job: impl FnOnce(&Context, &AtomicBool, &Received) -> Result<Capture, Failure> + Send + 'static,
    ) {
        self.opening = None;
        self.error = None;
        self.repairable = None;
        let received = Arc::new(Received {
            got: AtomicU64::new(0),
            of: AtomicU64::new(u64::MAX),
        });
        let (worker_received, worker_ctx) = (Arc::clone(&received), ctx.clone());
        let started = Pending::cancellable(ctx, "tickwave open", move |stop| {
            job(&worker_ctx, stop, &worker_received)
        });
        match started {
            Ok(result) => {
                self.opening = Some(Opening {
                    name,
                    file,
                    address,
                    replace_annotations,
                    unsaved: Unsaved::of(self.capture.as_ref()),
                    began: ctx.input(|i| i.time),
                    received,
                    converting: None,
                    again: None,
                    result,
                });
            }
            Err(error) => self.error = Some(format!("Could not open {name}: {error}")),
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

    /// What is shown, as a set of files is taken over it.
    fn shown(&self) -> Shown {
        match &self.capture {
            None => Shown::Nothing,
            Some(c) => match c.stage {
                Stage::Merge { .. } => Shown::Merge,
                Stage::Shaped(_) => Shown::Capture,
                Stage::Recording | Stage::Saved(_) => Shown::Recording,
            },
        }
    }

    /// Why the files at `paths`, dropped, can't be opened over what is shown, where they can't.
    fn refused(&self, paths: &[PathBuf]) -> Option<Cow<'static, str>> {
        let names: Vec<String> = paths.iter().map(|p| filename(p)).collect();
        match files::taken(&names, self.shown()) {
            Taken::Refuse(say) => Some(say),
            _ => None,
        }
    }

    /// The folder a dialog starts in: the open capture's, where it is a file's or a zip's.
    fn folder(&self, dialog: AsyncFileDialog) -> AsyncFileDialog {
        let path = self.capture.as_ref().map(Capture::path);
        match path
            .as_deref()
            .and_then(Path::parent)
            .filter(|p| p.is_absolute())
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
            .set_title("Open tickwave recordings or a capture")
            .add_filter("tickwave recording, sidecar, capture or zip", &PICKED);
        let picked = picker::pick_files(ctx, self.folder(dialog));
        self.ask(picked.map(Dialog::Open));
    }

    /// A folder whose own files to open.
    fn pick_folder(&mut self, ctx: &Context, frame: &eframe::Frame) {
        let dialog = AsyncFileDialog::new()
            .set_parent(frame)
            .set_title("Open a folder of tickwave recordings, or a Saleae export");
        let picked = picker::pick_folder(ctx, self.folder(dialog));
        self.ask(picked.map(Dialog::Folder));
    }

    /// Opens what the files at `paths` take, as the Open page takes a set (`files::taken`): a
    /// recording with its sidecar, the pick list for several, a sidecar over the recording shown,
    /// a capture converted; or says why not. A new set puts the last one's list away.
    /// `folder` names the folder they are the files of, where a folder was dropped or chosen.
    fn take(&mut self, ctx: &Context, paths: Vec<PathBuf>, folder: Option<String>) {
        self.take_items(ctx, paths.into_iter().map(Item::path).collect(), folder);
    }

    /// `take` over a set's files, files from a zip among them, `folder` the name of the folder or
    /// zip they came from.
    fn take_items(&mut self, ctx: &Context, items: Vec<Item>, folder: Option<String>) {
        self.set = None;
        let names: Vec<String> = items.iter().map(|i| i.name.clone()).collect();
        let taken = files::taken(&names, self.shown());
        let shown = self.capture.as_ref().map(|c| c.source.clone());
        match taken {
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
            Taken::Convert => match files::capture(&names, folder.as_deref()) {
                Ok(chosen) => self.convert(ctx, chosen, items),
                Err(say) => self.error = Some(say.into()),
            },
            Taken::Unzip { zips, rest } => self.unzip(ctx, &items, &zips, &rest, folder, false),
            Taken::Refuse(say) => self.error = Some(say.into()),
        }
    }

    /// Unzips the zips at places `zips` of `items` on a worker, their deflated files into spool
    /// files; their files are then taken, or added to the merge where `adding`, with the items
    /// at places `rest`, as the Open page's unzip worker hands them on, named after `folder` or
    /// else the first zip.
    fn unzip(
        &mut self,
        ctx: &Context,
        items: &[Item],
        zips: &[usize],
        rest: &[usize],
        folder: Option<String>,
        adding: bool,
    ) {
        let zips: Vec<PathBuf> = (zips.iter())
            .filter_map(|&z| match &items[z].at {
                At::Path(path) => Some(path.clone()),
                _ => None,
            })
            .collect();
        let rest: Vec<Item> = rest.iter().map(|&r| items[r].clone()).collect();
        let stem = |z: &PathBuf| z.file_stem().map(|s| s.to_string_lossy().into_owned());
        let folder = folder.or_else(|| zips.first().and_then(stem));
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
                self.unzipping = Some(Unzipping {
                    names,
                    folder,
                    adding,
                    result,
                });
            }
            Err(why) => self.error = Some(format!("Could not start unzipping {names}: {why}")),
        }
    }

    /// Takes the zips' files once they are unzipped; where unzipping failed, says why.
    fn poll_unzip(&mut self, ctx: &Context) {
        let Some((unzipping, done)) = landed(&mut self.unzipping, |u| &u.result) else {
            return;
        };
        match done {
            Ok(Ok(items)) if unzipping.adding => self.add_items(ctx, items, unzipping.folder),
            Ok(Ok(items)) => self.take_items(ctx, items, unzipping.folder),
            Ok(Err(words)) => self.error = Some(words),
            Err(Stopped) => {
                let names = unzipping.names;
                self.error = Some(format!("Unzipping {names} stopped without an answer."));
            }
        }
    }

    /// Converts the capture `chosen` names among `items` on a worker as the open under way, and
    /// opens it, the toolbar saying how far each pass has got.
    fn convert(&mut self, ctx: &Context, chosen: files::CaptureFiles, items: Vec<Item>) {
        let first = chosen.files.first().map_or("", |&i| items[i].name.as_str());
        let name = capture_words::capture_name(chosen.kind, &chosen.stem, first);
        let progress = convert::Progress::new(ctx);
        let (spools, worker) = (self.spools.clone(), Arc::clone(&progress));
        self.begin(ctx, name, None, false, false, move |ctx, cancelled, _| {
            convert::open(ctx, &chosen, &items, &spools, &worker, cancelled)
        });
        if let Some(opening) = &mut self.opening {
            opening.converting = Some(convert::Converting(progress));
        }
    }

    /// Converts the shown capture again with `adding`'s channels, worked out from its own, as the
    /// open under way; Cancel leaves what is shown.
    fn add_channel(&mut self, ctx: &Context, adding: capture_list::Adding) {
        let Some(again) = self.capture.as_ref().and_then(|c| c.again(adding)) else {
            return;
        };
        let name = again.first.name.clone();
        let hand = again.carrying.as_ref().map(|c| c.hand.clone());
        let progress = convert::Progress::new(ctx);
        let (spools, worker) = (self.spools.clone(), Arc::clone(&progress));
        self.begin(ctx, name, None, false, false, move |ctx, _, _| {
            convert::again(ctx, again, &spools, &worker)
        });
        if let Some(opening) = &mut self.opening {
            opening.converting = Some(convert::Converting(progress));
            opening.again = Some(hand);
        }
    }

    /// Shows `opened`, the shown capture converted again to add a channel, as the shown one
    /// stands. Where its notes or decoders changed since the conversion began with `hand`, it is
    /// opened again with those first.
    fn place_again(&mut self, ctx: &Context, mut opened: Capture, hand: Option<String>) {
        let Some(shown) = &mut self.capture else {
            return;
        };
        let carrying = shown.carried();
        let now = carrying.as_ref().map(|c| c.hand.clone());
        if now != hand
            && let Some(first) = opened.stage.shaping().and_then(|s| s.first()).cloned()
        {
            let (name, source) = (first.name.clone(), opened.source.clone());
            drop(opened);
            self.begin(ctx, name, None, false, false, move |ctx, _, _| {
                convert::reopened(ctx, source, first, carrying)
            });
            if let Some(opening) = &mut self.opening {
                opening.again = Some(now);
            }
            return;
        }
        opened.take_over(ctx, shown);
        self.place(ctx, opened, false);
    }

    /// Add…'s dialog, files to add, or with `folder` its ▾'s, a folder whose own files to add.
    fn pick_add(&mut self, ctx: &Context, frame: &eframe::Frame, folder: bool) {
        let dialog = AsyncFileDialog::new().set_parent(frame);
        if folder {
            let dialog = dialog.set_title("Add a Saleae export's folder to merge with this one");
            let picked = picker::pick_folder(ctx, self.folder(dialog));
            self.ask(picked.map(Dialog::AddFolder));
        } else {
            let dialog = (dialog.set_title("Add a capture or recording to merge with this one"))
                .add_filter("tickwave recording, sidecar, capture or zip", &PICKED);
            let picked = picker::pick_files(ctx, self.folder(dialog));
            self.ask(picked.map(Dialog::Add));
        }
    }

    /// Adds the files at `paths` to merge with what is shown, as the Open page's Add takes them
    /// (`files::added`): a recording joins as it is, a capture converts whole first, zips are
    /// unzipped first; or says why not, leaving what is shown. `folder` names the folder they
    /// are the files of, where one was chosen.
    fn add(&mut self, ctx: &Context, paths: Vec<PathBuf>, folder: Option<String>) {
        self.add_items(ctx, paths.into_iter().map(Item::path).collect(), folder);
    }

    /// `add` over a set's files, files from a zip among them, `folder` the name of the folder or
    /// zip they came from.
    fn add_items(&mut self, ctx: &Context, items: Vec<Item>, folder: Option<String>) {
        let names: Vec<String> = items.iter().map(|i| i.name.clone()).collect();
        let (recordings, capture) = match files::added(&names, folder.as_deref()) {
            Added::Unzip { zips, rest } => {
                return self.unzip(ctx, &items, &zips, &rest, folder, true);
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
            fields: shown.table_fields(),
        };
        self.merge(ctx, adding);
    }

    /// Takes recording `k` out of the merge shown, its list's fields kept: with two or more left,
    /// merges them again as Add does; with one, shows it alone, a capture shaped again from its
    /// first conversion, a recording with its sidecar.
    fn remove(&mut self, ctx: &Context, k: usize) {
        let Some(shown) = &self.capture else { return };
        let Some(merging) = shown.stage.merging() else {
            return;
        };
        let fields = shown.table_fields();
        let mut inputs = merging.inputs.clone();
        if k >= inputs.len() {
            return;
        }
        inputs.remove(k);
        if inputs.len() >= 2 {
            let adding = merge::Adding {
                inputs,
                recordings: Vec::new(),
                capture: None,
                items: Vec::new(),
                fields,
            };
            return self.merge(ctx, adding);
        }
        let Some(last) = inputs.pop() else { return };
        let (name, file) = (last.name.clone(), last.source.file().map(Path::to_path_buf));
        self.begin(ctx, name, file, false, false, move |ctx, _, _| {
            merge::alone(ctx, last, fields)
        });
    }

    /// Merges what `adding` merges on a worker as the open under way, the toolbar saying how far
    /// each pass has got; Cancel puts it away and leaves what is shown.
    fn merge(&mut self, ctx: &Context, adding: merge::Adding) {
        let name = format!("{}.tickwave", adding.name());
        let progress = convert::Progress::new(ctx);
        let (spools, worker) = (self.spools.clone(), Arc::clone(&progress));
        self.begin(ctx, name, None, false, false, move |ctx, cancelled, _| {
            merge::add(ctx, adding, &spools, &worker, cancelled)
        });
        if let Some(opening) = &mut self.opening {
            opening.converting = Some(convert::Converting(progress));
        }
    }

    /// The pick list under the toolbar while a set of several recordings is taken: the web's
    /// lead, a row a recording, "with its annotations" where it has its own sidecar, and Close.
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
                                    ui.weak("with its annotations");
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

    /// A recording whose channels' names and order and decoders the capture shaped takes.
    fn pick_setup(&mut self, ctx: &Context, frame: &eframe::Frame) {
        let dialog = AsyncFileDialog::new()
            .set_parent(frame)
            .set_title("Use the setup of a recording for this capture")
            .add_filter("tickwave recording", &["tickwave"]);
        let picked = picker::pick_file(ctx, self.folder(dialog));
        self.ask(picked.map(Dialog::Setup));
    }

    /// A WASM module, whose decoders the decoder dialog then offers.
    fn pick_module(&mut self, ctx: &Context, frame: &eframe::Frame) {
        let dialog = AsyncFileDialog::new()
            .set_parent(frame)
            .set_title("Load a module of decoders")
            .add_filter("WASM module", &["wasm"]);
        let picked = picker::pick_file(ctx, self.folder(dialog));
        self.ask(picked.map(Dialog::Module));
    }

    /// Loads the module at `path` on a worker, for `poll_module`.
    fn load_module(&mut self, ctx: &Context, path: PathBuf) {
        let name = filename(&path);
        let started = Pending::spawn(ctx, "tickwave module", move || {
            let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
            let hear = |decoder: &str, words: &str| {
                eprintln!("tickwave-viewer: {decoder} failed: {words}");
            };
            escapement_tickwave_external::load(&bytes, Arc::new(hear)).map_err(|e| e.to_string())
        });
        match started {
            Ok(result) => self.loading = Some((name, result)),
            Err(why) => self.error = Some(format!("Could not load {name}: {why}")),
        }
    }

    /// The decoders of a module that has loaded join the others, for this capture and each opened
    /// after it.
    fn poll_module(&mut self) {
        let Some(((name, _), loaded)) = landed(&mut self.loading, |(_, loading)| loading) else {
            return;
        };
        let loaded = loaded.unwrap_or_else(|Stopped| Err("its loader stopped".into()));
        let gave = loaded.map(|decoders| {
            let names = (decoders.iter())
                .map(|e| e.definition().name.to_string())
                .collect();
            escapement_tickwave_external::put(Arc::make_mut(&mut self.registry), decoders);
            names
        });
        if let Some(capture) = &mut self.capture {
            capture.take_registry(&self.registry);
            capture.module_loaded(&name, gave);
        }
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

    /// Asks where to write `contents`, offering `name`.
    fn save_export(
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
        let (title, (kind, extension)) = match &contents {
            Contents::Picture(_) => ("Save a picture of the plot", ("PNG picture", "png")),
            Contents::Text(_) if name.ends_with(".tsv") => {
                ("Save decoded data", ("Tab-separated values", "tsv"))
            }
            Contents::Text(_) => ("Save decoded data", ("Text", "txt")),
        };
        let dialog = AsyncFileDialog::new()
            .set_parent(frame)
            .set_title(title)
            .set_file_name(name)
            .add_filter(kind, &[extension]);
        let picked = picker::save_file(ctx, self.folder(dialog));
        self.ask(picked.map(|picked| Dialog::Export { contents, picked }));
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
        match dialog {
            Dialog::Open(_) => return self.take(ctx, paths, None),
            Dialog::Add(_) => return self.add(ctx, paths, None),
            Dialog::Folder(_) | Dialog::AddFolder(_) => {
                let folder = paths.pop().unwrap_or_default();
                match own_files(&folder) {
                    Ok(paths) if matches!(dialog, Dialog::AddFolder(_)) => {
                        self.add(ctx, paths, folder_name(&folder))
                    }
                    Ok(paths) => self.take(ctx, paths, folder_name(&folder)),
                    Err(why) => {
                        self.error = Some(format!("Could not read {}: {why}", folder.display()))
                    }
                }
                return;
            }
            _ => {}
        }
        let Some(path) = paths.pop() else { return };
        match dialog {
            Dialog::Open(_) | Dialog::Folder(_) | Dialog::Add(_) | Dialog::AddFolder(_) => {}
            Dialog::Annotations { capture, .. } => {
                self.open_source(ctx, capture, Some(Hand::Path(path)), OpenAt::default())
            }
            Dialog::Export { contents, .. } => self.export(ctx, path, contents),
            Dialog::Module(_) => self.load_module(ctx, path),
            Dialog::Repair { from, .. } => self.repair(ctx, from, path),
            Dialog::ExportAs(_) => {
                if let Some(form) = self.capture.as_mut().and_then(|c| c.exporting.as_mut()) {
                    form.start(ctx, path);
                }
            }
            Dialog::Save(_) => self.start_save(ctx, path),
            Dialog::Setup(_) => {
                if let Some(capture) = &mut self.capture {
                    capture.read_setup(ctx, path);
                }
            }
        }
    }

    /// Export…'s form, while it is open: Export asks where, and then writes.
    fn export_form(&mut self, ctx: &Context, frame: &eframe::Frame, theme: usize) {
        let idle = self.dialog.is_none();
        let Some(capture) = &mut self.capture else {
            return;
        };
        let Some(form) = &mut capture.exporting else {
            return;
        };
        let export = form.show(ctx, &self.palettes[theme], idle);
        if form.gone(ctx) {
            capture.exporting = None;
            // A file named in a dialog still open is not the next form's.
            self.dialog.take_if(|d| matches!(d, Dialog::ExportAs(_)));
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
        let dialog = AsyncFileDialog::new()
            .set_parent(frame)
            .set_title(title)
            .set_file_name(name)
            .add_filter(kind, &[format.extension()]);
        let picked = picker::save_file(ctx, self.folder(dialog));
        self.ask(picked.map(Dialog::ExportAs));
    }

    /// Save on the capture bar: where the list can be saved, asks where, offering where the last
    /// Save wrote, `<stem>.tickwave` beside the capture or a merge's name beside its first
    /// recording; where it can't, the toolbar says why.
    fn save_capture(&mut self, ctx: &Context, frame: &eframe::Frame) {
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
        let title = match capture.stage {
            Stage::Merge { .. } => "Save the merge as a recording",
            _ => "Save the capture as a recording",
        };
        let mut dialog = AsyncFileDialog::new()
            .set_parent(frame)
            .set_title(title)
            .set_file_name(filename(&destination))
            .add_filter("tickwave recording", &["tickwave"]);
        if let Some(folder) = destination.parent().filter(|p| p.is_absolute()) {
            dialog = dialog.set_directory(folder);
        }
        let picked = picker::save_file(ctx, dialog);
        self.ask(picked.map(Dialog::Save));
    }

    /// Saves the shaped capture or merge to `destination`, the toolbar's line saying why where it
    /// can't.
    fn start_save(&mut self, ctx: &Context, destination: PathBuf) {
        let progress = convert::Progress::new(ctx);
        if let Some(capture) = &mut self.capture {
            capture.start_save(ctx, destination, progress);
        }
    }

    /// Shows the recording Save wrote, once it has, with the capture or merge it came from kept for
    /// Shape again.
    fn poll_save(&mut self, ctx: &Context) {
        let Some(written) = self.capture.as_mut().and_then(Capture::poll_save) else {
            return;
        };
        let Some(shaped) = self.capture.take() else {
            return;
        };
        let mut saved = written.capture;
        let title = saved.title();
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("{title} · {TITLE}")));
        saved.keep_fitted(self.settings.keep_values_fitted);
        saved.carry_view(&shaped);
        saved.stage = Stage::Saved(capture_list::Saved {
            again: Box::new(shaped),
            took: written.took,
            stored: written.stored,
            carried: written.carried,
        });
        self.capture = Some(saved);
    }

    /// Shape again: the recording Save wrote put away for the capture or merge it came from, with
    /// its list and its view's shape as they were.
    fn shape_again(&mut self, ctx: &Context) {
        let Some(saved) = self.capture.as_mut().and_then(|c| c.stage.take_saved()) else {
            return;
        };
        let mut again = *saved.again;
        let title = again.title();
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("{title} · {TITLE}")));
        if let Some(shown) = &self.capture {
            again.carry_view(shown);
        }
        self.capture = Some(again);
    }

    /// Export…'s form is open.
    fn exporting(&self) -> bool {
        (self.capture.as_ref()).is_some_and(|c| c.exporting.is_some())
    }

    fn export(&mut self, ctx: &Context, path: PathBuf, contents: Contents) {
        match Pending::spawn(ctx, "tickwave export", move || {
            let refused =
                |why: &dyn std::fmt::Display| format!("Could not save {}: {why}", filename(&path));
            let bytes = match contents {
                Contents::Text(text) => text.into_bytes(),
                Contents::Picture(image) => picture::png(&image).map_err(|why| refused(&why))?,
            };
            escapement_tickwave_files::write(&path, &bytes).map_err(|why| refused(&why))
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
        // On a capture shaped, its notes and decoders go with the list's settings, moves and trims.
        let capture = (self.capture.as_ref()).is_some_and(|c| c.stage.shaping().is_some());
        let (words, go) = match (leave, capture) {
            // The list's settings, moves and trims go into the merge; the notes don't.
            (Leave::Open(Next::Add { .. }), _) => (LOSE_ON_OPEN, "Add without saving"),
            (Leave::Close, true) => (LOSE_CAPTURE_ON_CLOSE, "Close without saving"),
            (Leave::Open(_) | Leave::Place { .. }, true) => {
                (LOSE_CAPTURE_ON_OPEN, "Open without saving")
            }
            (Leave::Close, false) => (LOSE_ON_CLOSE, "Close without saving"),
            (Leave::Open(Next::ShapeAgain), false) => {
                match (self.capture.as_ref()).is_some_and(Capture::unsaved) {
                    true => (LOSE_ON_SHAPE_AGAIN, "Shape again without saving"),
                    false => (LEAVE_ON_SHAPE_AGAIN, "Shape again without them"),
                }
            }
            (Leave::Open(_) | Leave::Place { .. }, false) => (LOSE_ON_OPEN, "Open without saving"),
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
            Leave::Place { opened, over } => self.place(ctx, *opened, over),
        }
    }

    /// Shows `opened` in the shown capture's place: `over` where it is the same one, with another
    /// sidecar.
    fn place(&mut self, ctx: &Context, mut opened: Capture, over: bool) {
        let title = opened.title();
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("{title} · {TITLE}")));
        opened.keep_fitted(self.settings.keep_values_fitted);
        if let Some(shown) = &self.capture {
            opened.carry_view(shown);
            // Another capture starts at the rows; the same with another sidecar keeps the table
            // where it still has it.
            if over {
                opened.carry_table(shown);
            }
        }
        self.capture = Some(opened);
    }

    /// Opens what the reader asked for: a dropped capture, or a file dialog for one or for
    /// annotations.
    fn go(&mut self, ctx: &Context, frame: &eframe::Frame, next: Next) {
        match next {
            Next::Dropped(paths, folder) => self.take(ctx, paths, folder),
            Next::Member(place) => self.open_member(ctx, place),
            Next::Pick => self.pick(ctx, frame),
            Next::Folder => self.pick_folder(ctx, frame),
            Next::Annotations => self.pick_annotations(ctx, frame),
            Next::Repair => {
                if let Some(from) = self.repairable.clone() {
                    self.pick_repair(ctx, frame, from);
                }
            }
            Next::Address { recording, sidecar } => {
                self.open_address(ctx, recording, sidecar, OpenAt::default())
            }
            Next::ShapeAgain => self.shape_again(ctx),
            Next::Add { folder } => self.pick_add(ctx, frame, folder),
        }
    }

    /// Open an address…'s form while it shows: the recording's address and, optionally, its
    /// sidecar's, as the Open page's form takes them. Open, or Enter in a field, hands them on
    /// where each is an address; Cancel, Escape or a click off it puts it away.
    fn address_form(&mut self, ctx: &Context) -> Option<Next> {
        let form = self.address.as_mut()?;
        let mut open = false;
        let mut cancel = false;
        let modal = egui::Modal::new(egui::Id::unique("open an address")).show(ctx, |ui| {
            ui.set_width(EMPTY_WIDTH);
            ui.label(desktop::text(Role::Title, "Open an address"));
            ui.add_space(8.0);
            let field = |ui: &mut Ui, label: &str, text: &mut String, hint: &str| {
                let said = ui.label(label);
                let edit = ui.add(
                    egui::TextEdit::singleline(text)
                        .hint_text(hint)
                        .desired_width(f32::INFINITY),
                );
                let edit = edit.labelled_by(said.id);
                let entered = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                (edit, entered)
            };
            let (first_field, first) = field(
                ui,
                "The recording's address",
                &mut form.recording,
                "https://example.org/capture.tickwave",
            );
            let (_, second) = field(
                ui,
                "Its sidecar's address, if it has one",
                &mut form.sidecar,
                "https://example.org/capture.annotations.toml",
            );
            if !form.focused {
                first_field.request_focus();
                form.focused = true;
            }
            open = first || second;
            if let Some(problem) = &form.problem {
                let text = egui::RichText::new(problem).color(ui.visuals().error_fg_color);
                let said = ui.label(text);
                lines::live(ui, said.id);
            }
            ui.horizontal(|ui| {
                open |= ui
                    .add_enabled(!form.recording.trim().is_empty(), egui::Button::new("Open"))
                    .clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
        if cancel || (modal.should_close() && !open) {
            self.address = None;
            return None;
        }
        if !open {
            return None;
        }
        let recording = form.recording.trim().to_owned();
        let sidecar = Some(form.sidecar.trim().to_owned()).filter(|s| !s.is_empty());
        let not_address = |a: &str| !is_address(a);
        if not_address(&recording) || sidecar.as_deref().is_some_and(not_address) {
            form.problem = Some(NOT_AN_ADDRESS.into());
            return None;
        }
        self.address = None;
        Some(Next::Address { recording, sidecar })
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
        if escapement_tickwave_files::same_file(&from, &to) {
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

    /// The toolbar: the ways to open, the capture's controls, the face, and what is under way at
    /// input time `now`. What was pressed.
    fn toolbar(&mut self, ui: &mut Ui, idle: bool, now: f64, theme: usize) -> Pressed {
        let mut pressed = Pressed::default();
        let ctx = ui.ctx().clone();
        let mut cut = false;
        let bar = egui::Panel::top("capture controls")
            .frame(
                egui::Frame::new()
                    .fill(ui.visuals().panel_fill)
                    .inner_margin(egui::Margin::symmetric(16, 8)),
            )
            .show(ui, |ui| {
                self.asking.mark(ui, 16.0);
                ui.horizontal_wrapped(|ui| {
                    group(ui, "open", |ui| {
                        pressed.pick = ui
                            .add_enabled(idle, egui::Button::new("Open…"))
                            .on_hover_text(ctx.format_shortcut(&OPEN))
                            .clicked();
                        // The web's split control, "Choose files ▾": the other ways to open.
                        ui.add_enabled_ui(idle, |ui| {
                            ui.menu_button("▾", |ui| {
                                pressed.folder =
                                    menu_item(ui, true, egui::Button::new("Open a folder…"));
                                let key = ctx.format_shortcut(&ADDRESS);
                                let address =
                                    egui::Button::new("Open an address…").shortcut_text(key);
                                pressed.address = menu_item(ui, true, address);
                                ui.separator();
                                let shaped = matches!(self.shown(), Shown::Capture);
                                let setup = |ui: &mut egui::Ui| {
                                    ui.button("Use the setup of a recording…")
                                        .on_hover_text(SETUP)
                                        .on_disabled_hover_text(NO_SETUP)
                                };
                                pressed.setup = menu_item(ui, shaped, setup);
                            })
                            .response
                            .on_hover_text("More ways to open");
                        });
                    });
                    let shown = self.shown();
                    let annotations = ui.add_enabled(
                        matches!(shown, Shown::Recording) && idle,
                        egui::Button::new("Open annotations…"),
                    );
                    pressed.annotations = match shown {
                        Shown::Capture => annotations.on_disabled_hover_text(CAPTURE_SIDECAR),
                        Shown::Merge => annotations.on_disabled_hover_text(MERGE_UNEDITED),
                        _ => annotations,
                    }
                    .clicked();
                    (pressed.add, pressed.add_folder) = self.add_buttons(ui, idle);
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
                    // Last, after the face chooser: as it comes and goes with the sidecar's
                    // tables, no control moves.
                    if let Some(capture) = &mut self.capture {
                        capture.picker(ui);
                    }
                    rest_of_row(ui, |ui| {
                        let said = self.toolbar_says(now);
                        cut = matches!(&said, Some(Said::Problem(text)) if self.cuts(ui, text));
                        if !cut {
                            (pressed.repair, pressed.stop) = self.toolbar_buttons(ui, idle);
                        }
                        if let Some(said) = said {
                            said.draw(ui);
                        }
                    });
                });
            });
        if cut && self.whole_problem(&ctx, bar.response.rect, idle, &mut pressed) {
            self.error = None;
        }
        pressed
    }

    /// Add…, the page's "Add a capture or recording", and its ▾, which holds Add an export's
    /// folder…: on while what is shown can take another to merge with and nothing is opening,
    /// and off, in its place, otherwise. Whether each was pressed.
    fn add_buttons(&self, ui: &mut Ui, idle: bool) -> (bool, bool) {
        let takes = (self.capture.as_ref()).is_some_and(Capture::takes_another);
        let on = idle && takes && self.opening.is_none();
        let mut pressed = (false, false);
        group(ui, "add", |ui| {
            ui.add_enabled_ui(on, |ui| {
                let add = ui.button("Add…");
                ui.ctx()
                    .accesskit_node_builder(add.id, |node| node.set_label(ADD));
                pressed.0 = add.on_hover_text(ADD).clicked();
                let more = ui.menu_button("▾", |ui| {
                    pressed.1 = menu_item(ui, true, egui::Button::new("Add an export's folder…"));
                });
                // Its own name, where Open's ▾ is ▾ alone.
                ui.ctx()
                    .accesskit_node_builder(more.response.id, |node| node.set_label(MORE_TO_ADD));
                more.response.on_hover_text(MORE_TO_ADD);
            });
        });
        pressed
    }

    /// What the reader asked to open this frame, the first of: the files `dropped`, the pick
    /// list's `member`, then what was `pressed`: Open… or its key, ▾'s folder, Open
    /// annotations…, Add… or its ▾'s folder, Repair a copy…; else the address form's
    /// `addressed`.
    fn next(
        &mut self,
        dropped: Vec<PathBuf>,
        member: Option<usize>,
        pressed: &Pressed,
        addressed: Option<Next>,
    ) -> Option<Next> {
        if !dropped.is_empty() {
            return match dropped_set(dropped) {
                Ok((paths, folder)) => Some(Next::Dropped(paths, folder)),
                Err(why) => {
                    self.error = Some(format!("Could not read the folder dropped: {why}"));
                    None
                }
            };
        }
        if let Some(place) = member {
            return Some(Next::Member(place));
        }
        if pressed.pick {
            return Some(Next::Pick);
        }
        if pressed.folder {
            return Some(Next::Folder);
        }
        if pressed.annotations {
            return Some(Next::Annotations);
        }
        if pressed.add || pressed.add_folder {
            return Some(Next::Add {
                folder: pressed.add_folder,
            });
        }
        // The copy opens in place of what is shown: the ask comes at the press, as for every
        // other open, so a declined repair writes nothing.
        if pressed.repair && self.repairable.is_some() {
            return Some(Next::Repair);
        }
        addressed
    }

    /// Whether the room left on the toolbar's row cuts `problem` short, or the button to its left.
    fn cuts(&self, ui: &Ui, problem: &str) -> bool {
        let font = egui::TextStyle::Body.resolve(ui.style());
        let wide = |words: &str| {
            let laid =
                ui.painter()
                    .layout_no_wrap(words.to_owned(), font.clone(), egui::Color32::BLACK);
            laid.size().x
        };
        let room = &ui.spacing().button_padding.x;
        let button = (self.repairable.as_ref()).map_or(0.0, |_| wide(REPAIR) + 2.0 * room);
        self.error.is_some() && wide(problem) + button + 8.0 > ui.available_width()
    }

    /// The problem the toolbar's row cuts short, whole, in a box under `bar` over what is there, so
    /// nothing moves for it, with the row's buttons. Whether Dismiss was pressed.
    fn whole_problem(
        &self,
        ctx: &Context,
        bar: egui::Rect,
        idle: bool,
        pressed: &mut Pressed,
    ) -> bool {
        let Some(problem) = &self.error else {
            return false;
        };
        let area = egui::Area::new(egui::Id::unique("the whole problem"))
            .order(egui::Order::Foreground)
            .fixed_pos(bar.left_bottom() + egui::vec2(16.0, 4.0));
        let shown = area.show(ctx, |ui| {
            let frame = egui::Frame::popup(ui.style()).inner_margin(10.0);
            let shown = frame.show(ui, |ui| {
                ui.set_max_width(bar.width() - 60.0);
                ui.label(egui::RichText::new(problem).color(ui.visuals().error_fg_color));
                let row = ui.horizontal(|ui| {
                    (pressed.repair, pressed.stop) = self.toolbar_buttons(ui, idle);
                    ui.button("Dismiss").clicked()
                });
                row.inner
            });
            shown.inner
        });
        shown.inner
    }

    /// The toolbar's buttons for what is under way, in one place on its row: Stop repair while a
    /// copy is written, else Repair a copy… after an open finds a local file cut off; and Stop
    /// while an address opens, Cancel while a capture converts. Whether Repair a copy… and Stop or
    /// Cancel were pressed.
    fn toolbar_buttons(&self, ui: &mut Ui, idle: bool) -> (bool, bool) {
        let mut repair = false;
        if let Some(repairing) = &self.repairing {
            if ui.button("Stop repair").clicked() {
                repairing.result.cancel();
            }
        } else if self.repairable.is_some() {
            repair = ui
                .add_enabled(idle, egui::Button::new(REPAIR))
                .on_hover_text("Writes a repaired copy where you choose, then opens it")
                .clicked();
        }
        let stops = (self.opening.as_ref()).filter(|o| o.address || o.converting.is_some());
        let words = match stops {
            Some(o) if o.converting.is_some() => "Cancel",
            _ => "Stop",
        };
        let stop = self.repairing.is_none()
            && self.unzipping.is_none()
            && stops.is_some()
            && ui.button(words).clicked();
        (repair, stop)
    }

    /// What the toolbar's line says at input time `now`, the first of: a repair's progress, an
    /// unzip, an open (what has come of a file sent whole, or that it is still loading after
    /// `STALL`), a problem, the plot's data still loading, the capture's status.
    fn toolbar_says(&self, now: f64) -> Option<Said> {
        if let Some(repairing) = &self.repairing {
            let read = repairing.read.load(Ordering::Relaxed);
            let share = (read * 100).checked_div(repairing.size).unwrap_or(0);
            let name = filename(&repairing.from);
            return Some(Said::Plain(format!("Repairing {name}: {share} %")));
        }
        if let Some(unzipping) = &self.unzipping {
            return Some(Said::Plain(format!("Unzipping {}…", unzipping.names)));
        }
        if let Some(converting) = self.opening.as_ref().and_then(|o| o.converting.as_ref()) {
            return Some(Said::Live(converting.0.line()));
        }
        if let Some(opening) = &self.opening {
            let got = opening.received.got.load(Ordering::Relaxed);
            let of = opening.received.of.load(Ordering::Relaxed);
            let name = &opening.name;
            return Some(Said::Live(match (got, of) {
                (0, _) if now - opening.began >= STALL => STILL_LOADING.into(),
                (0, _) => format!("Opening {name}"),
                (got, u64::MAX) => format!("Opening {name}: {}", format_bytes(got)),
                (got, of) => format!(
                    "Opening {name}: {} of {}",
                    format_bytes(got),
                    format_bytes(of)
                ),
            }));
        }
        let failure = || self.capture.as_ref().and_then(Capture::failure);
        if let Some(problem) = self.error.clone().or_else(failure) {
            return Some(Said::Problem(problem));
        }
        if self.capture.as_ref().is_some_and(|c| c.stalled(now)) {
            return Some(Said::Live(STILL_LOADING.into()));
        }
        (self.capture.as_ref())
            .and_then(Capture::status_line)
            .map(Said::Plain)
    }

    /// Opens the repaired copy once it is written; where the repair failed, says why.
    fn poll_repair(&mut self, ctx: &Context) {
        let Some((repairing, done)) = landed(&mut self.repairing, |r| &r.result) else {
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
        let Some((_, saved)) = landed(&mut self.saving, |saving| saving) else {
            return;
        };
        match saved {
            Ok(Ok(())) => {}
            Ok(Err(problem)) => self.error = Some(problem),
            Err(Stopped) => self.error = Some("The export writer stopped.".into()),
        }
    }
}

/// What the toolbar was pressed for this frame.
#[derive(Default)]
struct Pressed {
    /// Open…, or its key.
    pick: bool,
    folder: bool,
    /// Open an address…, or its key.
    address: bool,
    annotations: bool,
    /// Use the setup of a recording….
    setup: bool,
    /// Add…, and its ▾'s Add an export's folder….
    add: bool,
    add_folder: bool,
    repair: bool,
    /// Stop, while an address opens, or Cancel, while a capture converts.
    stop: bool,
}

/// What the toolbar's line says, and how.
enum Said {
    Plain(String),
    /// Read out as it changes.
    Live(String),
    /// A problem: in the error's colour, read out, and in full on hover.
    Problem(String),
}

impl Said {
    fn draw(self, ui: &mut Ui) {
        match self {
            Said::Plain(text) => {
                line(ui, text);
            }
            Said::Live(text) => {
                let said = line(ui, text);
                lines::live(ui, said.id);
            }
            Said::Problem(text) => {
                let colored = egui::RichText::new(&text).color(ui.visuals().error_fg_color);
                let said = line(ui, colored);
                lines::live(ui, said.id);
                said.on_hover_text(text);
            }
        }
    }
}

/// What the job in `slot` gave, once it has, the job taken out of the slot with it.
fn landed<J, T>(
    slot: &mut Option<J>,
    pending: impl Fn(&J) -> &Pending<T>,
) -> Option<(J, Result<T, Stopped>)> {
    let done = pending(slot.as_ref()?).poll()?;
    slot.take().map(|job| (job, done))
}

/// Whether `text` is an address the viewer reads: http:// or https://.
fn is_address(text: &str) -> bool {
    let lower = text.get(..8).unwrap_or(text).to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// What Open an address… says to a field that holds no address.
const NOT_AN_ADDRESS: &str = "Give an address starting http:// or https://.";

/// The sidecar `given` names, an address or a path, as a capture opens with it. One by its
/// address that can't be read is said why in the Open page's words, and the recording opens
/// without it.
fn sidecar_at(given: &str, options: &http::Options) -> Hand {
    if !is_address(given) {
        return Hand::Path(PathBuf::from(given));
    }
    match http::sidecar(given, options) {
        Ok(sidecar) => Hand::Read(Arc::new(sidecar)),
        Err(e) => Hand::Unread {
            path: PathBuf::from(given),
            why: Failure::of_http(&e).words(),
        },
    }
}

/// The recording `source` holds, with the sidecar `hand`, opened at `target`.
fn open_at(
    ctx: &Context,
    source: Source,
    hand: Option<Hand>,
    target: OpenAt,
) -> Result<Capture, Failure> {
    Capture::open_source(ctx, source, hand).map(|mut capture| {
        capture.open_at(target);
        capture
    })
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

/// A folder's name, as a Saleae export in it is named after it.
fn folder_name(folder: &Path) -> Option<String> {
    Some(folder.file_name()?.to_string_lossy().into_owned())
}

/// The files dropped, as a set to take, with the name of the folder they are the files of: a
/// folder dropped alone stands for its own files, as the Open page takes one; with other things,
/// a folder is left out.
fn dropped_set(dropped: Vec<PathBuf>) -> io::Result<(Vec<PathBuf>, Option<String>)> {
    match dropped.as_slice() {
        [one] if one.is_dir() => Ok((own_files(one)?, folder_name(one))),
        _ => Ok((dropped.into_iter().filter(|p| !p.is_dir()).collect(), None)),
    }
}

/// Whether a capture that finished opening takes the shown one's place. One read `over` the
/// shown capture with a sidecar Open annotations chose doesn't where the sidecar has problems:
/// the shown capture keeps its annotations and lists them (`Capture::refuse_sidecar`).
fn takes_place(shown: Option<&mut Capture>, opened: &mut Capture, over: bool) -> bool {
    !(over && shown.is_some_and(|shown| shown.refuse_sidecar(opened)))
}

/// What `add` lays out, in the room left on the toolbar's row, left to right: a line and what
/// comes and goes with it never start a row of their own, so the toolbar keeps its height. A line
/// in it is cut to what is left (`line`).
fn rest_of_row<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    // As tall as the row's controls so far, so what comes in it lines up with them: the row the
    // cursor is on, not every row the toolbar has wrapped to, which the toolbar would grow by.
    let row = Some(ui.cursor().height()).filter(|h| h.is_finite());
    let room = egui::vec2(
        ui.available_size_before_wrap().x.max(0.0),
        row.unwrap_or(0.0).max(ui.spacing().interact_size.y),
    );
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(room, layout, add).inner
}

/// What `add` lays out, as one group of a wrapping row: its controls stay on one row, lined up
/// with the row's controls so far. Where the room left on the row is less than the group took as
/// last laid out, the group starts the next row; where that changes how it lies, the frame is laid
/// out again before it shows.
fn group<R>(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let id = ui.make_persistent_id(("toolbar group", name));
    let last = ui.ctx().data(|d| d.get_temp::<f32>(id));
    let first = ui.cursor().min.x <= ui.max_rect().min.x;
    let room = ui.available_size_before_wrap().x;
    let wraps = |width: f32| !first && width > room;
    let wrapped = last.is_some_and(wraps);
    if wrapped {
        ui.end_row();
    }
    // As tall as the row so far, as `rest_of_row` is; a row it starts takes its height from it.
    let row = Some(ui.cursor().height()).filter(|h| h.is_finite() && *h > 0.0);
    let height = row.unwrap_or(ui.spacing().interact_size.y);
    let size = egui::vec2(ui.available_size_before_wrap().x, height);
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    let laid = ui.allocate_ui_with_layout(size, layout, add);
    let took = laid.response.rect.width();
    if last != Some(took) {
        ui.ctx().data_mut(|d| d.insert_temp(id, took));
        if wraps(took) != wrapped {
            ui.ctx().request_discard("a toolbar group's place changed");
        }
    }
    laid.inner
}

/// `text` cut to the room left, the whole of it on hover.
fn line(ui: &mut Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    ui.add(egui::Label::new(text).truncate())
}

/// The viewer's settings, in the user's config directory: `~/.config/tickwave` on Linux.
fn settings_path() -> Option<PathBuf> {
    folders::config().map(|dir| dir.join("tickwave").join("tickwave-viewer.json"))
}

/// Why the settings in `path` could not be read or kept: `what` is "read" or "keep".
fn settings_problem(what: &str, path: &Path, error: &io::Error) -> String {
    format!(
        "Could not {what} the settings in {}: {error}",
        path.display()
    )
}

impl Drop for App {
    /// A Save or an export under way when the window closes is cancelled, and its partial file goes
    /// before the process does, as the capture's spool file does.
    fn drop(&mut self) {
        if let Some(capture) = &mut self.capture {
            capture.stop_save();
            if let Some(form) = &mut capture.exporting {
                form.stop();
            }
            capture.remove_spools();
        }
    }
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
    Some((format!("{stem}.png"), Contents::Picture(picture)))
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _: &Context, raw: &mut egui::RawInput) {
        if let Some(capture) = &mut self.capture {
            capture.picture.before(raw);
        }
    }

    fn logic(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.asking.hear(ctx);
        self.asking.answer(self.capture.as_ref());
        self.face.wear(ctx);
        self.poll_export();
        self.poll_dialog(ctx);
        self.poll_module();
        self.poll_repair(ctx);
        self.poll_unzip(ctx);
        self.poll_save(ctx);
        if let Some(capture) = &mut self.capture {
            capture.poll_setup(ctx);
        }
        // One that opens while an ask waits keeps until it is answered, and while the export form is
        // open until it closes: they are about the capture shown.
        let landed = match self.leaving.is_none() && !self.exporting() {
            true => landed(&mut self.opening, |o| &o.result),
            false => None,
        };
        let Some((opening, done)) = landed else {
            // The frame that says it is still loading.
            if let Some(opening) = &self.opening {
                let waited = ctx.input(|i| i.time) - opening.began;
                if waited < STALL {
                    ctx.request_repaint_after_secs((STALL - waited) as f32);
                }
            }
            return;
        };
        let result = done.unwrap_or_else(|Stopped| {
            Err(Failure::Other {
                message: format!("Could not open {}: The file reader stopped", opening.name),
            })
        });
        match result {
            Ok(opened) if opening.again.is_some() => {
                self.place_again(ctx, opened, opening.again.flatten());
            }
            Ok(mut opened) => {
                let over = opening.replace_annotations;
                if !takes_place(self.capture.as_mut(), &mut opened, over) {
                    return;
                }
                match Unsaved::of(self.capture.as_ref()).more_than(opening.unsaved) {
                    true => {
                        let opened = Box::new(opened);
                        self.leaving = Some(Leave::Place { opened, over });
                    }
                    false => self.place(ctx, opened, over),
                }
            }
            Err(failure) => {
                if matches!(failure, Failure::Unfinished { .. }) {
                    self.repairable = opening.file;
                }
                self.error = Some(failure.words());
            }
        }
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
        // No other file can open while a dialog is open or an ask waits; one opening is replaced.
        let idle = self.dialog.is_none()
            && !self.exporting()
            && self.address.is_none()
            && self.leaving.is_none()
            && self.repairing.is_none()
            && self.unzipping.is_none();
        let unsaved = self.capture.as_ref().is_some_and(Capture::unsaved);
        let shortcut = ui.input_mut(|input| input.consume_shortcut(&OPEN));
        let address_key = ui.input_mut(|input| input.consume_shortcut(&ADDRESS));
        let now = ui.input(|i| i.time);
        let ctx = ui.ctx().clone();
        // The window's close asks first where it would lose the annotations' changes.
        if ctx.input(|i| i.viewport().close_requested()) && unsaved && !self.closing {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.leaving = Some(Leave::Close);
        }
        let theme = usize::from(ctx.theme() == egui::Theme::Dark);
        let mut pressed = self.toolbar(ui, idle, now, theme);
        let bar = self.capture.as_mut().and_then(|c| c.capture_bar(ui));
        pressed.pick |= shortcut;
        pressed.address |= address_key;
        if let Some(capture) = &mut self.capture {
            capture.sidecar_problems(ui);
        }
        if pressed.stop {
            self.opening = None;
        }
        if pressed.address && idle {
            self.address = Some(AddressForm::default());
        }
        if pressed.setup && idle {
            self.pick_setup(&ctx, frame);
        }
        match bar {
            Some(BarPressed::Save) if self.dialog.is_none() => self.save_capture(&ctx, frame),
            Some(BarPressed::ShapeAgain) => {
                match unsaved || (self.capture.as_ref()).is_some_and(Capture::sidecar_since) {
                    true => self.leaving = Some(Leave::Open(Next::ShapeAgain)),
                    false => self.shape_again(&ctx),
                }
            }
            _ => {}
        }
        let addressed = self.address_form(&ctx);
        let member = self.pick_list(ui, idle);
        let next = self.next(dropped, member, &pressed, addressed);
        let addressing = matches!(next, Some(Next::Address { .. }));
        if (idle || addressing)
            && let Some(next) = next
        {
            // Another capture, or annotations in place of these, asks first where it would lose
            // their changes; an Add, where it would lose the annotations'. Files that can't open
            // lose nothing: they say why at once.
            let refused = match &next {
                Next::Dropped(paths, _) => self.refused(paths),
                _ => None,
            };
            let loses = match next {
                Next::Add { .. } => (self.capture.as_ref()).is_some_and(Capture::editing_changed),
                _ => unsaved,
            };
            match (refused, loses) {
                (Some(say), _) => self.error = Some(say.into()),
                (None, true) => self.leaving = Some(Leave::Open(next)),
                (None, false) => self.go(&ctx, frame, next),
            }
        }
        self.ask_to_leave(&ctx, frame);
        self.export_form(&ctx, frame, theme);
        let can_export = self.saving.is_none() && self.opening.is_none() && self.dialog.is_none();

        let converting = self.opening.as_ref().is_some_and(|o| o.again.is_some());
        let mut listed = None;
        if let Some(capture) = &mut self.capture {
            listed = capture.capture_list(ui, &self.palettes[theme], converting);
            capture.editor_panel(ui, Some(frame), &self.palettes[theme]);
            capture.annotation_panel(ui, &self.palettes[theme]);
            capture.details_panel(ui, &self.palettes[theme], &self.asking.line());
        }
        let listed = listed.unwrap_or_default();
        if let Some(k) = listed.removed {
            self.remove(&ctx, k);
        }
        if let Some(adding) = listed.add {
            self.add_channel(&ctx, adding);
        }
        let palette = &self.palettes[theme];
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(palette.surface).inner_margin(16))
            .show(ui, |ui| {
                if let Some(capture) = &mut self.capture {
                    capture.enable_export(can_export);
                    capture.take_registry(&self.registry);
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
            && let Some((name, contents)) = self.capture.as_mut().and_then(exported)
        {
            self.save_export(&ctx, frame, name, contents);
        }
        if self.dialog.is_none()
            && self.loading.is_none()
            && (self.capture.as_mut()).is_some_and(Capture::take_module_asked)
        {
            self.pick_module(&ctx, frame);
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
    use crate::testing::{NOBODY, generated, labelled};

    /// A capture read with a sidecar Open annotations chose over the shown one takes its place
    /// where the sidecar opened, and not where none of it is the recording's; a capture opened
    /// afresh always does.
    #[test]
    fn a_sidecar_with_problems_opened_over_a_capture_leaves_it_shown() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let fixtures = crate::testing::fixtures();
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
            registry: Arc::new(registry()),
            loading: None,
            error: None,
            set: None,
            repairable: None,
            repairing: None,
            unzipping: None,
            spools: std::env::temp_dir().join("tickwave-viewer-tests"),
            address: None,
            leaving: None,
            closing: false,
            asking: Asking::default(),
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
            assert!(t.elapsed() < crate::testing::HANGS, "{what}");
            quiet(app, ctx);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    /// The app showing a copy of identify-swd, a capture with no sidecar, with one annotation
    /// added in the editor and not saved, or none where not `changed`.
    fn shown(changed: bool) -> (tempfile::TempDir, Context, App) {
        let fixtures = crate::testing::fixtures();
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("identify-swd.tickwave");
        std::fs::copy(fixtures.join("identify-swd.tickwave"), &recording).unwrap();
        let ctx = Context::default();
        desktop::install(&ctx);
        ctx.enable_accesskit();
        let capture = Capture::open(&ctx, recording, None).unwrap();
        let mut app = app(Some(capture));
        if changed {
            add_a_note(&mut app, &ctx);
        }
        // Frames as a window draws before the reader can close it.
        for _ in 0..5 {
            quiet(&mut app, &ctx);
        }
        (dir, ctx, app)
    }

    /// A note added in the editor where a click in the plot put cursor A: the annotations then
    /// have a change not saved.
    fn add_a_note(app: &mut App, ctx: &Context) {
        press(app, ctx, "Edit");
        let t = std::time::Instant::now();
        while !quiet(app, ctx).iter().any(|(l, _)| l == "New annotation") {
            assert!(
                t.elapsed() < std::time::Duration::from_secs(20),
                "the editor"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let plot = (quiet(app, ctx).into_iter())
            .find(|(l, _)| l.starts_with("Plot."))
            .unwrap()
            .1;
        click(app, ctx, plot.center());
        // A new annotation starts at A once A has snapped, which the viewer's thread looks up.
        until(app, ctx, "cursor A", |app| {
            app.capture
                .as_ref()
                .is_some_and(|c| c.placed()[0].is_some())
        });
        let nodes = quiet(app, ctx);
        let button = (nodes.iter())
            .filter(|(l, _)| l == "New annotation")
            .map(|(_, r)| *r)
            .min_by(|a, b| a.top().total_cmp(&b.top()))
            .unwrap();
        click(app, ctx, button.center());
        press(app, ctx, "Add");
        until(app, ctx, "the change", |app| {
            app.capture.as_ref().is_some_and(|c| c.editing_changed())
        });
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
        let fixtures = crate::testing::fixtures();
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
            app.opening.as_ref().and_then(|o| o.file.clone()),
            Some(other.clone())
        );

        let (_dir, ctx, mut app) = shown(false);
        frame(&mut app, &ctx, vec![], false, Some(&other)).drop_without_applying_deltas();
        assert!(app.leaving.is_none());
        assert_eq!(
            app.opening.as_ref().and_then(|o| o.file.clone()),
            Some(other)
        );
    }

    /// A note added while another capture opens isn't in what the reader agreed to lose as it
    /// began, so the ask comes when it has opened: Keep editing keeps the capture and the note, and
    /// puts away the one opened; Open without saving shows that. Changes the reader agreed to lose
    /// as the open began aren't asked about again.
    #[test]
    fn a_change_made_while_another_opens_asks_before_it_goes() {
        let other = crate::testing::fixtures().join("energy.tickwave");
        let (_dir, ctx, mut app) = shown(false);
        let first = app.capture.as_ref().unwrap().path();
        let land = |app: &mut App, ctx: &Context| {
            let t = std::time::Instant::now();
            while app.opening.is_some() {
                assert!(t.elapsed() < std::time::Duration::from_secs(20), "opening");
                std::thread::sleep(std::time::Duration::from_millis(2));
                eframe::App::logic(app, ctx, &mut eframe::Frame::_new_kittest());
            }
            // The ask's first frame only sizes it.
            quiet(app, ctx);
        };
        let path = |app: &App| app.capture.as_ref().unwrap().path();
        let dropped = |app: &mut App, ctx: &Context| {
            frame(app, ctx, vec![], false, Some(&other)).drop_without_applying_deltas()
        };

        dropped(&mut app, &ctx);
        assert!(app.opening.is_some() && app.leaving.is_none());
        add_a_note(&mut app, &ctx);
        land(&mut app, &ctx);
        assert_eq!(path(&app), first, "the capture stays while the ask waits");
        let said = quiet(&mut app, &ctx);
        assert!(said.iter().any(|(l, _)| l == LOSE_ON_OPEN), "{said:?}");
        press(&mut app, &ctx, "Keep editing");
        assert!(app.leaving.is_none() && app.opening.is_none());
        assert_eq!(path(&app), first);
        assert!(app.capture.as_ref().unwrap().editing_changed(), "the note");

        // With the note there as the open begins, the ask comes then, and only then.
        dropped(&mut app, &ctx);
        press(&mut app, &ctx, "Open without saving");
        land(&mut app, &ctx);
        assert!(app.leaving.is_none());
        assert_eq!(path(&app), other);

        let (_dir, ctx, mut app) = shown(false);
        dropped(&mut app, &ctx);
        add_a_note(&mut app, &ctx);
        land(&mut app, &ctx);
        press(&mut app, &ctx, "Open without saving");
        assert!(app.leaving.is_none());
        assert_eq!(path(&app), other);

        // One that opens while an ask shows waits for the answer, and doesn't put its own there.
        let (_dir, ctx, mut app) = shown(false);
        dropped(&mut app, &ctx);
        add_a_note(&mut app, &ctx);
        press(&mut app, &ctx, "Open annotations…");
        for _ in 0..100 {
            std::thread::sleep(std::time::Duration::from_millis(2));
            eframe::App::logic(&mut app, &ctx, &mut eframe::Frame::_new_kittest());
        }
        assert!(matches!(app.leaving, Some(Leave::Open(Next::Annotations))));
        press(&mut app, &ctx, "Keep editing");
        land(&mut app, &ctx);
        assert!(matches!(app.leaving, Some(Leave::Place { .. })));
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
        let fixtures = crate::testing::fixtures();
        let dir = tempfile::tempdir().unwrap();
        for (from, to) in names {
            std::fs::copy(fixtures.join(from), dir.path().join(to)).unwrap();
        }
        dir
    }

    /// Two recordings dropped with one's sidecar make the pick list: the web's lead, the
    /// recordings in order, "with its annotations" by the one that has its sidecar. Choosing one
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
                .filter(|s| **s == "with its annotations")
                .count(),
            1
        );
        assert!(row("with its annotations").center().y == row("identify-swd.tickwave").center().y);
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
        crate::testing::fixture("zip").join(name)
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
            assert_eq!(capture.path(), zip("identify-swd.tickwave"), "{name}");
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
        let fixtures = crate::testing::fixtures();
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
        let fixtures = crate::testing::fixtures();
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
            app.take_items(&ctx, items, None);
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
        let says = "identify-swd.tickwave is a tickwave recording cut off before its end, or still \
                    being written. Unzip it, and the command tickwave repair finishes the copy.";
        assert_eq!(app.error.as_deref(), Some(says));
        assert_eq!(app.repairable, None);
        assert!(
            !nodes.iter().any(|(l, _)| l == "Repair a copy…"),
            "{nodes:?}"
        );
    }

    /// A server for `files`, each at `/f/<name>`, keeping to RFC 9110; anything else is a 404.
    fn site(files: Vec<(String, Vec<u8>)>) -> crate::http::tests::Server {
        use crate::http::tests::{Reply, head, ranged, serve};
        serve(move |asked| {
            let found = (files.iter()).find(|(name, _)| asked.path == format!("/f/{name}"));
            match found {
                Some((_, file)) if asked.range.is_some() => ranged(file, asked, "\"v1\""),
                Some((_, file)) => Reply::Answer {
                    head: head("200 OK", &[("Content-Length", file.len().to_string())]),
                    body: file.clone(),
                },
                None => Reply::Answer {
                    head: head("404 Not Found", &[("Content-Length", "0".into())]),
                    body: Vec::new(),
                },
            }
        })
    }

    /// The toolbar's line, by the labels of the last frame drawn.
    fn toolbar_says(app: &mut App, ctx: &Context, words: &str) -> bool {
        quiet(app, ctx).iter().any(|(l, _)| l == words)
    }

    /// A problem too long for the toolbar's row shows whole over the plot, which stays, until
    /// Dismiss. What fits the row has no box.
    #[test]
    fn a_problem_cut_short_shows_whole_until_dismissed() {
        let ctx = desktop_context();
        let path = crate::testing::fixtures().join("energy.tickwave");
        let mut app = app(Some(Capture::open(&ctx, path, None).unwrap()));
        let plot = |nodes: &[(String, egui::Rect)]| {
            let mut plots = nodes.iter().filter(|(l, _)| l.starts_with("Plot."));
            plots.next().expect("the plot").1
        };
        let shown = |nodes: &[(String, egui::Rect)], words: &str| {
            nodes.iter().filter(|(l, _)| l == words).count()
        };
        let before = plot(&quiet(&mut app, &ctx));
        let long = "Could not open broken.tickwave: no trailer at the end: a tickwave recording cut \
                    off or still being written, or not one at all";
        app.error = Some(long.into());
        // The box is measured in its first frame.
        quiet(&mut app, &ctx);
        let nodes = quiet(&mut app, &ctx);
        assert_eq!(shown(&nodes, long), 2, "in the row, and whole: {nodes:?}");
        assert_eq!(plot(&nodes), before, "the plot stays");
        press(&mut app, &ctx, "Dismiss");
        let nodes = quiet(&mut app, &ctx);
        assert_eq!((shown(&nodes, long), app.error.as_deref()), (0, None));
        app.error = Some("No".into());
        let nodes = quiet(&mut app, &ctx);
        assert_eq!((shown(&nodes, "No"), shown(&nodes, "Dismiss")), (1, 0));
    }

    /// Open an address… opens the recording at the address given with the sidecar at the one
    /// given, its includes read from beside it; nothing is guessed beside an address without one.
    #[test]
    fn an_address_opens_with_the_sidecar_at_its_address() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let names = [
            "identify-swd.tickwave",
            "identify-swd.annotations.toml",
            "identify-swd.swd.jsonl",
        ];
        let server = site(
            names
                .map(|n| (n.to_owned(), crate::testing::fixture_bytes(n)))
                .into(),
        );
        let ctx = desktop_context();
        let mut app = app(None);
        app.address = Some(AddressForm {
            recording: server.url("/f/identify-swd.tickwave"),
            sidecar: server.url("/f/identify-swd.annotations.toml"),
            ..AddressForm::default()
        });
        // A modal lays itself out in its first frame and shows from the next.
        quiet(&mut app, &ctx);
        press(&mut app, &ctx, "Open");
        assert!(app.address.is_none(), "the form put away");
        run_until(&mut app, &ctx, SIZE, "the open", |app| {
            app.opening.is_none() && (app.capture.is_some() || app.error.is_some())
        });
        assert_eq!(app.error, None);
        let capture = app.capture.as_ref().unwrap();
        assert_eq!(capture.source.name(), "identify-swd.tickwave");
        assert_eq!(capture.annotation_failure(), None, "its includes read");
        assert_eq!(
            capture.sidecar_path(),
            Some(Path::new("identify-swd.annotations.toml"))
        );
        let paths: Vec<String> = server.asked().into_iter().map(|a| a.path).collect();
        assert!(
            paths.contains(&"/f/identify-swd.swd.jsonl".to_owned()),
            "{paths:?}"
        );
        // Without a sidecar's address, none beside the recording's is asked for.
        let before = server.asked().len();
        app.open_given(
            &ctx,
            PathBuf::from(server.url("/f/identify-swd.tickwave")),
            None,
            OpenAt::default(),
        );
        run_until(&mut app, &ctx, SIZE, "the open", |app| {
            app.opening.is_none()
        });
        assert_eq!(app.capture.as_ref().unwrap().sidecar_path(), None);
        let asked: Vec<String> = server.asked()[before..]
            .iter()
            .map(|a| a.path.clone())
            .collect();
        assert!(
            asked.iter().all(|p| p == "/f/identify-swd.tickwave"),
            "{asked:?}"
        );
    }

    /// A sidecar's address that gives nothing, a 404 or no answer, doesn't stop the recording
    /// opening: it opens without the sidecar, and the problems panel says why in the Open page's
    /// words.
    #[test]
    fn a_sidecar_address_that_fails_leaves_the_recording_opened() {
        let server = site(vec![(
            "identify-swd.tickwave".into(),
            crate::testing::fixture_bytes("identify-swd.tickwave"),
        )]);
        let missing = server.url("/f/missing.annotations.toml");
        let gone = format!("{NOBODY}/gone.annotations.toml");
        let ctx = desktop_context();
        for (sidecar, says) in [
            (
                missing.clone(),
                format!("There's no file at {missing}: the server answered 404."),
            ),
            (
                gone.clone(),
                "gone.annotations.toml didn't arrive: the server gave no answer.".into(),
            ),
        ] {
            let mut app = app(None);
            let recording = server.url("/f/identify-swd.tickwave");
            app.open_address(&ctx, recording, Some(sidecar.clone()), OpenAt::default());
            run_until(&mut app, &ctx, SIZE, "the open", |app| {
                app.opening.is_none()
            });
            assert_eq!(app.error, None, "{sidecar}");
            let capture = app.capture.as_ref().expect("opened");
            assert_eq!(
                capture.annotation_failure(),
                Some(format!("Could not load annotations from {sidecar}: {says}")),
            );
            let nodes = quiet(&mut app, &ctx);
            assert!(nodes.iter().any(|(l, _)| *l == says), "{nodes:?}");
        }
    }

    /// The command line takes an address for the recording and for its sidecar, and a local
    /// recording with its sidecar's address.
    #[test]
    fn the_command_line_takes_addresses() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let names = ["identify-swd.annotations.toml", "identify-swd.swd.jsonl"];
        let server = site(
            names
                .map(|n| (n.to_owned(), crate::testing::fixture_bytes(n)))
                .into(),
        );
        let dir = copies(&[("identify-swd.tickwave", "identify-swd.tickwave")]);
        let ctx = desktop_context();
        let mut app = app(None);
        app.open_given(
            &ctx,
            dir.path().join("identify-swd.tickwave"),
            Some(PathBuf::from(
                server.url("/f/identify-swd.annotations.toml"),
            )),
            OpenAt::default(),
        );
        run_until(&mut app, &ctx, SIZE, "the open", |app| {
            app.opening.is_none()
        });
        assert_eq!(app.error, None);
        let capture = app.capture.as_ref().unwrap();
        assert_eq!(capture.annotation_failure(), None);
        assert_eq!(
            capture.source.file(),
            Some(dir.path().join("identify-swd.tickwave").as_path())
        );
        assert!(is_address("HTTPS://example.org/a.tickwave"));
        assert!(!is_address("httpx://example.org/a.tickwave"));
        assert!(!is_address("http:/"));
    }

    /// Ctrl+L (Cmd+L on macOS), and ▾ → Open an address…, show the form; an Open with something
    /// that isn't an address says so and keeps the form; Cancel puts it away.
    #[test]
    fn open_an_address_shows_its_form_and_says_what_isnt_an_address() {
        let ctx = desktop_context();
        let mut app = app(None);
        let ctrl_l = egui::Event::Key {
            key: egui::Key::L,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        };
        frame(&mut app, &ctx, vec![ctrl_l], false, None).drop_without_applying_deltas();
        assert!(app.address.is_some());
        // The keyboard goes to the recording's field: typing fills it.
        quiet(&mut app, &ctx);
        frame(
            &mut app,
            &ctx,
            vec![egui::Event::Text("https://e.org/x".into())],
            false,
            None,
        )
        .drop_without_applying_deltas();
        assert_eq!(app.address.as_ref().unwrap().recording, "https://e.org/x");
        for (recording, sidecar) in [
            ("example.org/a.tickwave", ""),
            ("https://e.org/a.tickwave", "a.toml"),
        ] {
            let form = app.address.as_mut().unwrap();
            form.recording = recording.into();
            form.sidecar = sidecar.into();
            press(&mut app, &ctx, "Open");
            assert!(app.opening.is_none(), "{recording}");
            assert!(toolbar_says(&mut app, &ctx, NOT_AN_ADDRESS), "{recording}");
        }
        press(&mut app, &ctx, "Cancel");
        assert!(app.address.is_none());
        press(&mut app, &ctx, "▾");
        let item = format!("Open an address… {}", ctx.format_shortcut(&ADDRESS));
        press(&mut app, &ctx, &item);
        assert!(app.address.is_some());
    }

    /// An address that doesn't give a recording says why in the Open page's words: a 404, no
    /// answer; one cut off says to download it, and offers no repair.
    #[test]
    fn an_address_that_fails_says_why_in_the_open_pages_words() {
        let cut = crate::testing::fixture_bytes("swd50-cut.tickwave")[..60_000].to_vec();
        let server = site(vec![("cut.tickwave".into(), cut)]);
        let ctx = desktop_context();
        let missing = server.url("/f/missing.tickwave");
        for (url, says) in [
            (
                missing.clone(),
                format!("There's no file at {missing}: the server answered 404."),
            ),
            (
                format!("{NOBODY}/gone.tickwave"),
                "gone.tickwave didn't arrive: the server gave no answer.".to_owned(),
            ),
            (
                server.url("/f/cut.tickwave"),
                "cut.tickwave is a tickwave recording cut off before its end, or still being \
                 written. Download it, and the command tickwave repair finishes the copy."
                    .to_owned(),
            ),
        ] {
            let mut app = app(None);
            app.open_address(&ctx, url.clone(), None, OpenAt::default());
            run_until(&mut app, &ctx, SIZE, "the open", |app| {
                app.opening.is_none()
            });
            assert_eq!(app.error.as_deref(), Some(says.as_str()), "{url}");
            assert!(toolbar_says(&mut app, &ctx, &says), "{url}");
            assert_eq!(app.repairable, None, "{url}");
        }
    }

    /// A server that ignores Range dribbling the whole file: the app's open of it, a spool file
    /// begun, and the spool folder.
    fn dribbling(ctx: &Context) -> (crate::http::tests::Server, tempfile::TempDir, App) {
        use crate::http::tests::{Reply, head, serve};
        let file = crate::testing::fixture_bytes("swd-long.tickwave");
        let server = serve(move |_| Reply::Dribble {
            head: head("200 OK", &[("Content-Length", file.len().to_string())]),
            body: file.clone(),
        });
        let spools = tempfile::tempdir().unwrap();
        let mut app = app(None);
        app.spools = spools.path().to_owned();
        app.open_address(
            ctx,
            server.url("/f/swd-long.tickwave"),
            None,
            OpenAt::default(),
        );
        let spooled = |dir: &Path| std::fs::read_dir(dir).map_or(0, |d| d.count());
        let t = std::time::Instant::now();
        while app
            .opening
            .as_ref()
            .is_none_or(|o| o.received.got.load(Ordering::Relaxed) == 0)
            || spooled(spools.path()) == 0
        {
            assert!(
                t.elapsed() < std::time::Duration::from_secs(10),
                "the spool begun"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        (server, spools, app)
    }

    /// Frames until the folder `dir` holds no file: within 2 s, well inside the 4.7 s the server
    /// takes to send the whole file, so a stop that isn't heard shows.
    fn emptied(app: &mut App, ctx: &Context, dir: &Path) {
        let empty = |dir: &Path| std::fs::read_dir(dir).map_or(true, |mut d| d.next().is_none());
        let t = std::time::Instant::now();
        while !empty(dir) {
            quiet(app, ctx);
            assert!(
                t.elapsed() < std::time::Duration::from_secs(2),
                "{dir:?} emptied"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// A file a server sends whole says how much has come; another open replaces it, which
    /// stops it, and its spool file goes.
    #[test]
    fn a_new_open_replaces_one_under_way_leaving_no_spool() {
        if !generated("swd-long.tickwave") {
            return;
        }
        let ctx = desktop_context();
        let (_server, spools, mut app) = dribbling(&ctx);
        let nodes = quiet(&mut app, &ctx);
        assert!(
            nodes
                .iter()
                .any(|(l, _)| l.starts_with("Opening swd-long.tickwave: ") && l.contains(" of ")),
            "{nodes:?}"
        );
        // Open… and ▾ stay ready while it opens.
        let out = frame(&mut app, &ctx, vec![], false, None);
        let ready = crate::testing::nodes_of(&out);
        out.drop_without_applying_deltas();
        for label in ["Open…", "▾"] {
            let node = ready.iter().find(|n| n.label == label).unwrap();
            assert!(!node.off, "{label}");
        }
        let dir = copies(&[("identify-swd.tickwave", "identify-swd.tickwave")]);
        app.open(
            &ctx,
            dir.path().join("identify-swd.tickwave"),
            None,
            OpenAt::default(),
        );
        run_until(&mut app, &ctx, SIZE, "the open", |app| {
            app.opening.is_none()
        });
        assert_eq!(
            app.capture.as_ref().unwrap().source.name(),
            "identify-swd.tickwave"
        );
        emptied(&mut app, &ctx, spools.path());
    }

    /// Stop stops an address's open, and its spool file goes.
    #[test]
    fn stop_stops_an_address_and_leaves_no_spool() {
        if !generated("swd-long.tickwave") {
            return;
        }
        let ctx = desktop_context();
        let (_server, spools, mut app) = dribbling(&ctx);
        press(&mut app, &ctx, "Stop");
        assert!(app.opening.is_none());
        emptied(&mut app, &ctx, spools.path());
        assert!(app.capture.is_none() && app.error.is_none());
    }

    /// A frame of `app` at input time `time`, its logic run too.
    fn frame_at(app: &mut App, ctx: &Context, time: f64) -> Vec<(String, egui::Rect)> {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SIZE)),
            time: Some(time),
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
    }

    /// An open that hasn't answered after 5 s of input time says it is still loading, as the
    /// web's notice does; before that it names what it opens.
    #[test]
    fn an_open_slow_to_answer_says_it_is_still_loading_after_five_seconds() {
        let server = crate::http::tests::serve(|_| crate::http::tests::Reply::Silent);
        let ctx = desktop_context();
        let mut app = app(None);
        frame_at(&mut app, &ctx, 100.0);
        app.open_address(
            &ctx,
            server.url("/f/slow.tickwave"),
            None,
            OpenAt::default(),
        );
        let said = |nodes: &[(String, egui::Rect)], w: &str| nodes.iter().any(|(l, _)| l == w);
        let early = frame_at(&mut app, &ctx, 104.9);
        assert!(said(&early, "Opening slow.tickwave"), "{early:?}");
        assert!(!said(&early, STILL_LOADING));
        let late = frame_at(&mut app, &ctx, 105.0);
        assert!(said(&late, STILL_LOADING), "{late:?}");
        app.opening = None;
    }

    /// The plot's data that hasn't come after 5 s of input time says it is still loading, and a
    /// read that fails says the data did not load.
    #[test]
    fn data_slow_or_failing_to_come_says_so_on_the_toolbar() {
        use crate::http::tests::{Reply, head, ranged, serve, written_once};
        let file = written_once();
        let tail = format!("bytes=-{}", 32 << 10);
        let failing = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let server = {
            let failing = Arc::clone(&failing);
            serve(move |asked| {
                if asked.range.as_deref() == Some(tail.as_str()) {
                    return ranged(file, asked, "\"v1\"");
                }
                if failing.load(Ordering::SeqCst) {
                    return Reply::Answer {
                        head: head(
                            "500 Internal Server Error",
                            &[("Content-Length", "0".into())],
                        ),
                        body: Vec::new(),
                    };
                }
                std::thread::sleep(std::time::Duration::from_millis(1500));
                ranged(file, asked, "\"v1\"")
            })
        };
        let ctx = desktop_context();
        let mut app = app(None);
        app.open_address(&ctx, server.url("/f/r.tickwave"), None, OpenAt::default());
        run_until(&mut app, &ctx, SIZE, "the open", |app| {
            app.opening.is_none()
        });
        assert!(app.capture.is_some(), "{:?}", app.error);
        let said = |nodes: &[(String, egui::Rect)], w: &str| nodes.iter().any(|(l, _)| l == w);
        let first = frame_at(&mut app, &ctx, 200.0);
        assert!(
            app.capture.as_ref().unwrap().viewer_busy(),
            "the first frame's data on its way"
        );
        assert!(!said(&first, STILL_LOADING));
        frame_at(&mut app, &ctx, 204.9);
        let late = frame_at(&mut app, &ctx, 205.0);
        assert!(said(&late, STILL_LOADING), "{late:?}");
        failing.store(true, Ordering::SeqCst);
        let t = std::time::Instant::now();
        let mut time = 205.0;
        loop {
            time += 0.016;
            let nodes = frame_at(&mut app, &ctx, time);
            if let Some((l, _)) = nodes
                .iter()
                .find(|(l, _)| l.starts_with("Data did not load: "))
            {
                assert!(l.ends_with("HTTP 500"), "{l}");
                break;
            }
            assert!(
                t.elapsed() < std::time::Duration::from_secs(20),
                "{nodes:?}"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// The counts for each fixture opened by its address through the app, as a table in
    /// `TICKWAVE_COUNTS` where it is set: requests and bytes from Open to the first frame drawn
    /// with its data, then to zoom to its middle tenth, then to pan one window right.
    #[test]
    fn counts_by_address() {
        let Some(out) = std::env::var_os("TICKWAVE_COUNTS") else {
            return;
        };
        let root = crate::testing::fixtures().join("..");
        let mut files: Vec<(String, Vec<u8>)> = ["fixtures", "fixtures-local"]
            .iter()
            .filter_map(|d| std::fs::read_dir(root.join(d)).ok())
            .flatten()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "tickwave") && p.is_file())
            .map(|p| {
                (
                    p.strip_prefix(&root).unwrap().display().to_string(),
                    std::fs::read(&p).unwrap(),
                )
            })
            .collect();
        files.sort();
        files.push((
            "written in the test".into(),
            crate::http::tests::written_once().to_vec(),
        ));
        let mut table = String::from(
            "| recording | size | open and first frame | zoom to the middle tenth | pan one window |\n\
             | --- | ---: | ---: | ---: | ---: |\n",
        );
        for (name, file) in files {
            let size = file.len();
            let server = crate::http::tests::serve(move |asked| {
                crate::http::tests::ranged(&file, asked, "\"v1\"")
            });
            let ctx = desktop_context();
            let mut app = app(None);
            app.open_address(&ctx, server.url("/r.tickwave"), None, OpenAt::default());
            // Frames until the app's data has come and the server has taken no request for 300 ms.
            let settled = |app: &mut App| {
                let t = std::time::Instant::now();
                let mut last = (server.counts(), std::time::Instant::now());
                loop {
                    quiet(app, &ctx);
                    let input = egui::RawInput::default();
                    ctx.run_ui(input, |ui| {
                        eframe::App::logic(app, ui.ctx(), &mut eframe::Frame::_new_kittest())
                    })
                    .drop_without_applying_deltas();
                    if server.counts() != last.0 {
                        last = (server.counts(), std::time::Instant::now());
                    }
                    let busy = app.capture.as_ref().is_some_and(|c| c.viewer_busy());
                    let quiet_for = last.1.elapsed() > std::time::Duration::from_millis(300);
                    if app.opening.is_none() && !busy && quiet_for {
                        return last.0;
                    }
                    assert!(t.elapsed() < std::time::Duration::from_secs(30), "{name}");
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
            };
            let cell = |(r, b): (usize, u64)| format!("{r} / {:.1} KiB", b as f64 / 1024.0);
            let first = settled(&mut app);
            let Some(extent) = app.capture.as_ref().map(|c| c.extent().unwrap_or(0..1)) else {
                let words = app.error.clone().unwrap_or_default();
                table.push_str(&format!(
                    "| {name} | {:.1} KiB | {words} | | |\n",
                    size as f64 / 1024.0
                ));
                continue;
            };
            let window = |app: &mut App, window| {
                if let Some(capture) = app.capture.as_mut() {
                    capture.set_window(window);
                }
                settled(app)
            };
            let tenth = (extent.end - extent.start) / 10;
            let mid = extent.start + 4 * tenth + tenth / 2;
            let zoomed = window(&mut app, mid..mid + tenth);
            let panned = window(&mut app, mid + tenth..mid + 2 * tenth);
            let delta = |a: (usize, u64), b: (usize, u64)| (b.0 - a.0, b.1 - a.1);
            let row = format!(
                "{} | {} | {}",
                cell(first),
                cell(delta(first, zoomed)),
                cell(delta(zoomed, panned))
            );
            table.push_str(&format!(
                "| {name} | {:.1} KiB | {row} |\n",
                size as f64 / 1024.0
            ));
        }
        std::fs::write(out, table).unwrap();
    }

    thread_local! {
        /// What a test changes of the reader's options on its thread.
        pub static READING: std::cell::RefCell<fn(http::Options) -> http::Options> =
            const { std::cell::RefCell::new(|o| o) };
        static PAGE: std::cell::Cell<u64> = const { std::cell::Cell::new(64 << 10) };
    }

    /// Wall-clock time to the first frame with its data, in a table in `TICKWAVE_TIMING` where it
    /// is set: each recording opened by its path, and by its address with every request answered
    /// after an added wait (20 or 80 ms: the test server sleeps before it answers, a round trip
    /// with no limit on bandwidth), at 16, 64 and 256 KiB pages. The median of
    /// `TICKWAVE_TIMING_RUNS` (5) opens, each in an app of its own; run it with `--release`.
    #[test]
    fn time_to_first_frame() {
        let Some(out) = std::env::var_os("TICKWAVE_TIMING") else {
            return;
        };
        let runs: usize = std::env::var("TICKWAVE_TIMING_RUNS")
            .ok()
            .and_then(|r| r.parse().ok())
            .unwrap_or(5);
        let mut files: Vec<(String, Vec<u8>)> = ["swd-long.tickwave", "energy.tickwave"]
            .into_iter()
            .filter(|f| crate::testing::generated(f))
            .map(|f| (format!("fixtures/{f}"), crate::testing::fixture_bytes(f)))
            .collect();
        files.push((
            "written in the test".into(),
            crate::http::tests::written_once().to_vec(),
        ));
        files.push((
            "usual blocks, 6 M noisy samples".into(),
            crate::http::tests::written_with(1 << 20, 6_000_000, true),
        ));
        let ready = |app: &mut App, ctx: &Context, t: std::time::Instant, name: &str| {
            loop {
                quiet(app, ctx);
                let input = egui::RawInput::default();
                ctx.run_ui(input, |ui| {
                    eframe::App::logic(app, ui.ctx(), &mut eframe::Frame::_new_kittest())
                })
                .drop_without_applying_deltas();
                let drawn =
                    (app.capture.as_ref()).is_some_and(|c| c.viewer_answered() && !c.viewer_busy());
                if app.opening.is_none() && drawn {
                    return t.elapsed();
                }
                assert!(t.elapsed() < std::time::Duration::from_secs(60), "{name}");
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        };
        let median = |mut times: Vec<std::time::Duration>| {
            times.sort();
            format!("{:.0}", times[times.len() / 2].as_secs_f64() * 1000.0)
        };
        let mut table = String::from(
            "| recording | size | by path | by address: wait, page | ms |\n| --- | ---: | ---: | --- | ---: |\n",
        );
        for (name, file) in files {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("r.tickwave");
            std::fs::write(&path, &file).unwrap();
            let by_path = median(
                (0..runs)
                    .map(|_| {
                        let ctx = desktop_context();
                        let mut app = app(None);
                        let t = std::time::Instant::now();
                        app.open(&ctx, path.clone(), None, OpenAt::default());
                        ready(&mut app, &ctx, t, &name)
                    })
                    .collect(),
            );
            let size = format!("{:.1} MiB", file.len() as f64 / (1 << 20) as f64);
            let file = Arc::new(file);
            for wait in [20u64, 80] {
                for page in [16u64, 64, 256] {
                    PAGE.set(page << 10);
                    READING.with(|r| {
                        *r.borrow_mut() = |o| http::Options {
                            page: PAGE.get(),
                            ..o
                        }
                    });
                    let file = Arc::clone(&file);
                    let server = crate::http::tests::serve(move |asked| {
                        std::thread::sleep(std::time::Duration::from_millis(wait));
                        crate::http::tests::ranged(&file, asked, "\"v1\"")
                    });
                    let ms = median(
                        (0..runs)
                            .map(|_| {
                                let ctx = desktop_context();
                                let mut app = app(None);
                                let t = std::time::Instant::now();
                                let url = server.url("/r.tickwave");
                                app.open_address(&ctx, url, None, OpenAt::default());
                                ready(&mut app, &ctx, t, &name)
                            })
                            .collect(),
                    );
                    table.push_str(&format!(
                        "| {name} | {size} | {by_path} | {wait} ms, {page} KiB | {ms} |\n"
                    ));
                }
            }
            READING.with(|r| *r.borrow_mut() = |o| o);
        }
        std::fs::write(out, table).unwrap();
    }

    /// The toolbar's line says what is under way before a problem, and a problem before the
    /// capture's status.
    #[test]
    fn the_toolbar_line_says_what_is_under_way_before_a_problem() {
        let ctx = desktop_context();
        let mut app = app(None);
        assert!(app.toolbar_says(0.0).is_none());
        app.error = Some("broken".into());
        assert!(matches!(app.toolbar_says(0.0), Some(Said::Problem(p)) if p == "broken"));
        let server = crate::http::tests::serve(|_| crate::http::tests::Reply::Silent);
        app.open_address(
            &ctx,
            server.url("/f/slow.tickwave"),
            None,
            OpenAt::default(),
        );
        app.error = Some("broken".into());
        let said = app.toolbar_says(0.0);
        assert!(matches!(said, Some(Said::Live(l)) if l == "Opening slow.tickwave"));
        app.opening = None;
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
    /// dropped converts.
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
        assert_eq!(app.error, None);
        assert!(app.opening.as_ref().is_some_and(|o| o.converting.is_some()));
    }

    /// Choosing from the list with the annotations' changes not saved asks first, in the web's
    /// words, as another recording dropped does.
    #[test]
    fn choosing_from_the_list_with_unsaved_changes_asks_first() {
        let (_dir, ctx, mut app) = shown(true);
        let fixtures = crate::testing::fixtures();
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
        let fixtures = crate::testing::fixtures();
        let ctx = Context::default();
        desktop::install(&ctx);
        ctx.enable_accesskit();
        let shown = Capture::open(&ctx, fixtures.join("energy.tickwave"), None).unwrap();
        let mut app = app(Some(shown));
        let size = egui::vec2(1500.0, 700.0);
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
        // The box under the row says it too, whole.
        let said = after.iter().filter(|(l, _)| *l == error).map(|(_, r)| *r);
        let line = said.min_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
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
            assert!(t.elapsed() < crate::testing::HANGS, "{what}: {nodes:?}");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    /// An open that finds a local file cut off offers Repair a copy… with what it says,
    /// leaving the toolbar and the plot where they were; another failure offers nothing. The copy
    /// written opens, and the file repaired keeps its bytes.
    #[test]
    fn a_cut_off_file_offers_a_repaired_copy_that_opens() {
        let fixtures = crate::testing::fixtures();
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
        let size = egui::vec2(1500.0, 700.0);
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
        assert!(button.right() <= size.x, "whole in the window: {button:?}");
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
        let fixtures = crate::testing::fixtures();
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
        let fixtures = crate::testing::fixtures();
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

    /// Repair a copy… opens the copy in place of the recording shown, so where the annotations
    /// have changes not saved it asks first, as every other open does, before anything is
    /// written; Keep editing leaves both as they were.
    #[test]
    fn repair_a_copy_asks_first_where_changes_arent_saved() {
        let (dir, ctx, mut app) = shown(true);
        let cut = dir.path().join("cut.tickwave");
        let bytes = std::fs::read(crate::testing::fixture("swd50-cut.tickwave")).unwrap();
        std::fs::write(&cut, &bytes[..60_000]).unwrap();
        app.repairable = Some(cut);
        press(&mut app, &ctx, "Repair a copy…");
        assert!(matches!(app.leaving, Some(Leave::Open(Next::Repair))));
        assert!(app.dialog.is_none(), "no file dialog before the answer");
        let said = quiet(&mut app, &ctx);
        assert!(said.iter().any(|(l, _)| l == LOSE_ON_OPEN), "{said:?}");
        press(&mut app, &ctx, "Keep editing");
        assert!(app.leaving.is_none() && app.dialog.is_none());
        assert!(app.repairable.is_some(), "still offered");
        assert!(app.capture.as_ref().is_some_and(Capture::unsaved));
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
        let fixtures = crate::testing::fixtures();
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
        let fixtures = crate::testing::fixtures();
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

    /// The toolbar's groups each keep to one row as it wraps, at 1280 points wide, where the
    /// stepper reached the row's end, and narrower: Open… and its ▾, Add… and its ▾, and the
    /// stepper's kind, ‹, place and ›. The controls on a row line up.
    #[test]
    fn the_toolbars_groups_keep_together_as_it_wraps() {
        let (_dir, ctx, mut app) = shown(false);
        let count = |l: &str| {
            l.split(" of ").count() == 2 && l.starts_with(|c: char| c == '–' || c.is_ascii_digit())
        };
        for width in [1280.0, 1180.0, 600.0, 420.0] {
            let size = egui::vec2(width, 800.0);
            let mut nodes = Vec::new();
            for _ in 0..3 {
                nodes = run_until(&mut app, &ctx, size, "a frame", |_| true);
            }
            let at = |found: Option<&(String, egui::Rect)>, what: &str| {
                found
                    .unwrap_or_else(|| panic!("{what} at {width}: {nodes:?}"))
                    .1
            };
            let labelled = |label: &str| at(nodes.iter().find(|(l, _)| l == label), label);
            let open_more = (nodes.iter().filter(|(l, _)| l == "▾"))
                .min_by(|a, b| a.1.left().total_cmp(&b.1.left()));
            let groups = [
                vec![labelled("Open…"), at(open_more, "Open's ▾")],
                vec![labelled(ADD), labelled(MORE_TO_ADD)],
                vec![
                    labelled("Step through"),
                    labelled("‹"),
                    at(nodes.iter().find(|(l, _)| count(l)), "the place"),
                    labelled("›"),
                ],
            ];
            let controls = (groups.iter().flatten().copied()).chain(
                [
                    "Open annotations…",
                    "Channels",
                    "Decoders",
                    "Select",
                    "View",
                ]
                .map(labelled),
            );
            let controls: Vec<egui::Rect> = controls.collect();
            for a in &controls {
                let row = (controls.iter()).filter(|b| b.y_range().intersects(a.y_range()));
                for b in row {
                    let even = (a.center().y - b.center().y).abs() < 0.5;
                    assert!(even, "a row at {width}: {a:?} {b:?}");
                }
            }
            for rects in groups {
                let rows: Vec<f32> = rects.iter().map(|r| r.center().y).collect();
                let one = rows.iter().all(|y| (y - rows[0]).abs() < 1.0);
                assert!(one, "at {width}: {rects:?}");
                let order = rects.windows(2).all(|p| p[0].right() <= p[1].left());
                assert!(order, "left to right at {width}: {rects:?}");
                let inside = rects.iter().all(|r| r.right() <= width);
                assert!(inside, "within the window at {width}: {rects:?}");
            }
        }
    }

    /// The mode of a file `File::create` makes in `dir`: what the umask leaves of 0666.
    #[cfg(unix)]
    fn new_file_mode(dir: &Path) -> u32 {
        let made = dir.join("made by File::create");
        std::fs::File::create(&made).unwrap();
        let mode = file_mode(&made);
        std::fs::remove_file(made).unwrap();
        mode
    }

    #[cfg(unix)]
    fn file_mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    mod adding;
    mod asked;
    mod carrying;
    mod converting;
    mod deriving;
    mod exporting;
    mod merging;
    mod saving;
    mod setup;
    mod shaping;
}
