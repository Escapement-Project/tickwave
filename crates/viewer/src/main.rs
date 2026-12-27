#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod address;
mod annotation_bundle;
mod annotation_edit;
mod asked;
mod browser;
mod capture;
mod capture_list;
mod capture_words;
mod carry;
mod command;
mod convert;
mod derive_form;
mod explain;
mod export_form;
mod facts;
#[cfg(feature = "figures")]
mod figures;
mod files;
mod folders;
mod following;
mod handed;
mod help;
mod http;
mod keys;
mod leaving;
mod left;
mod lines;
mod look;
mod markup;
mod measurements;
mod menus;
mod merge;
mod merge_settings;
mod navigation;
mod opening;
mod pairs;
mod pick_list;
mod picture;
mod question;
mod read;
mod recent;
mod repairing;
mod row;
mod save;
mod settings;
mod setup;
mod side;
mod sidecar;
mod source;
mod spool;
mod stepper;
mod steps;
#[cfg(test)]
mod testing;
mod toolbar;
mod unzipping;

use std::borrow::Cow;
use std::io;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::SystemTime;

use address::{AddressForm, NOT_AN_ADDRESS};
use annotation_edit::{Elsewhere, NOTHING_TO_SAVE};
use asked::Asking;
use browser::Served;
use capture::{Capture, Offer, STALL, Saved, Saves, Stage, made};
use capture_list::{Listed, Pressed as BarPressed, TableFields};
use clap::Parser;
use command::Next;
use eframe::egui::{self, Context, Ui};
use escapement_tickwave_decode::recipe::{Entry, Registry};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_desktop::rfd::AsyncFileDialog;
use escapement_tickwave_desktop::{self as desktop, KeptFace, Pending, Stopped};
use escapement_tickwave_egui::{Palette, modal};
use escapement_tickwave_import::repair;
use escapement_tickwave_viewing::Places;
use escapement_tickwave_viewing::open::hand_over;
use explain::Failure;
use files::{Added, SIDECAR_ALONE, Taken};
use folders::{dropped_set, filename, folder_name, own_files};
use handed::Handed;
use help::{Help, Page};
use http::{Http, is_address};
use keys::VIEWS;
use leaving::{
    LEAVE_ON_SHAPE_AGAIN, LOSE_CAPTURE_ON_CLOSE, LOSE_CAPTURE_ON_OPEN, LOSE_ON_CLOSE, LOSE_ON_OPEN,
    LOSE_ON_SHAPE_AGAIN, Leave, Unsaved,
};
use left::{LEFT_OFF, Memory};
use menus::{Menus, NOTHING_OPEN, Pressed};
use navigation::{OpenAt, parse_window};
use opening::{Opening, Received, open_at, sidecar_at, takes_place};
use pick_list::Set;
use recent::{Chosen, Recent};
use repairing::{REPAIR_LEVEL, Repairing};
use settings::{Settings, settings_path, settings_problem};
use source::{At, Hand, Item, Source};
use unzipping::Unzipping;

#[cfg(not(test))]
use escapement_tickwave_desktop::picker;
#[cfg(test)]
use testing::{new_window, picker};

const APP_ID: &str = "io.github.escapement_project.Tickwave";
const TITLE: &str = "tickwave";

/// How wide the form for an address is, which has room beside its names for a long one.
const ADDRESS_WIDTH: f32 = 640.0;

/// The most the pick list takes of the window's height; past it, it scrolls.
const PICK_HEIGHT: f32 = 160.0;
/// The names Open… and Add… offer: a recording, its sidecar's files, a capture's, and a zip of
/// them.
const PICKED: [&str; 10] = [
    "tickwave", "toml", "jsonl", "zip", "sr", "vcd", "csv", "bin", "sal", "dsl",
];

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
    #[arg(long, requires = "capture", value_parser = as_window, value_name = "START..END")]
    window: Option<String>,
    /// Open on the persistence view the sidecar's `[[persistence]]` table of this ID gives, in
    /// place of the plot. With an ID the sidecar lacks, the plot shows and the toolbar says so.
    #[arg(long, requires = "capture", value_name = "ID")]
    persistence: Option<String>,
    /// Open a window of its own. Without it, the window that has the recording open comes to the
    /// front, else an empty window takes what's given.
    #[arg(long)]
    new_window: bool,
}

/// `text`, where it reads as a window: another viewer is handed it as given.
fn as_window(text: &str) -> Result<String, String> {
    parse_window(text).map(|_| text.to_owned())
}

impl Args {
    /// Where the capture given opens: `--at`, `--window` and `--persistence`.
    fn target(&mut self) -> OpenAt {
        OpenAt {
            id: self.at.take(),
            window: self.window.take().and_then(|w| parse_window(&w).ok()),
            persistence: self.persistence.take(),
        }
    }
}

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
    /// The size of the panel beside the capture.
    size: side::Size,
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
    menus: Menus,
    help: Help,
    recent: Recent,
    /// Where the reader left off in the recordings opened last.
    left: Memory,
    /// What a program asking what the viewer shows is told, and the reader of it.
    asking: Asking,
    /// The programs that have a recording for this window to open.
    handed: Handed,
    /// The files this window has open in the browser, which stop being served as it closes.
    served: Vec<Served>,
    #[cfg(feature = "figures")]
    figures: Option<figures::Figures>,
}

impl App {
    fn new(ctx: &Context, mut args: Args) -> Self {
        desktop::install(ctx);
        look::install(ctx);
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
        let recent = Recent::load(path.clone());
        let left = Memory::new(path.as_ref().map(|p| p.with_file_name(LEFT_OFF)));
        let mut app = Self {
            palettes: [Palette::from(&desktop::DAY), Palette::from(&desktop::NIGHT)],
            face: KeptFace::load(path),
            size: side::Size::new(settings.panel_width as f32, settings.panel_split as f32),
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
            menus: Menus::default(),
            help: Help::default(),
            recent,
            left,
            asking: Asking::default(),
            handed: Handed::default(),
            served: Vec::new(),
            #[cfg(feature = "figures")]
            figures: figures::Figures::from_env(),
        };
        // Without it the viewer is whole but for `tickwave viewing`, which then finds none.
        let _ = app.asking.start(ctx, Places::of_user());
        // And without it, a recording opened from outside gets a window of its own.
        let _ = app.handed.start(ctx, Places::of_user());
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
            let taken = files::taken(&[filename(&capture)], Err(SIDECAR_ALONE));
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
                let place = file.as_deref().and_then(recent::file);
                let left = self.left.file().map(Path::to_path_buf);
                let spools = self.spools.clone();
                self.begin(ctx, name, file, false, true, move |ctx, _, _| {
                    let hand = sidecar_at(&sidecar, &options);
                    open_at(ctx, source, Some(hand), left, target, &spools)
                });
                self.opens(place);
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
        let place = source.read_from().and_then(recent::file);
        let left = self.left.file().map(Path::to_path_buf);
        let spools = self.spools.clone();
        self.begin(ctx, name, file, replace, false, move |ctx, _, _| {
            open_at(ctx, source, hand, left, target, &spools)
        });
        self.opens(place);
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
        let place = recent::address(&url);
        let left = self.left.file().map(Path::to_path_buf);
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
                let hand = (sidecar.as_ref()).map(|sidecar| sidecar_at(sidecar, &options));
                let source = Source::Url(Arc::new(http));
                let mut capture = open_at(ctx, source, hand, left, target, &options.spools)?;
                capture.sidecar_from(sidecar.filter(|sidecar| is_address(sidecar)));
                Ok(capture)
            },
        );
        self.opens(place);
    }

    /// The open under way is of what the list of recent ones has by `place`, once it is shown.
    fn opens(&mut self, place: Option<String>) {
        if let Some(opening) = &mut self.opening {
            opening.place = place;
        }
    }

    /// Opens one of the recent ones again.
    fn open_recent(&mut self, ctx: &Context, place: String) {
        if !is_address(&place) && matches!(Path::new(&place).try_exists(), Ok(false)) {
            return self.gone(&place, format!("There's nothing at {place} any more."));
        }
        self.set = None;
        self.open_given(ctx, place.into(), None, OpenAt::default());
    }

    /// Says `why` nothing is at `place`, which leaves the list where it was on it.
    fn gone(&mut self, place: &str, why: String) {
        let off = match self.recent.has(place) {
            true => " It's off the list now.",
            false => "",
        };
        self.kept(|recent| recent.remove(place));
        self.error = Some(why + off);
    }

    /// Changes the list of recent ones, and says where it can't be kept.
    fn kept(&mut self, change: impl FnOnce(&mut Recent) -> Option<String>) {
        if let Some(problem) = change(&mut self.recent) {
            self.error = Some(problem);
        }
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
        // The recording open may be the one that opens.
        let kept = self.keep_left();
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
                    unsaved: Unsaved::of(self.capture.as_ref(), kept),
                    began: ctx.input(|i| i.time),
                    received,
                    converting: None,
                    again: None,
                    place: None,
                    result,
                });
            }
            Err(error) => self.error = Some(format!("Could not open {name}: {error}")),
        }
    }

    /// What the files named `names` open as, over what's shown.
    fn taken(&self, names: &[String]) -> Taken {
        let off = (self.capture.as_ref()).map_or(Some(SIDECAR_ALONE), |c| c.off(Offer::OpenNotes));
        files::taken(names, off.map_or(Ok(()), Err))
    }

    /// Why the files at `paths`, dropped, can't be opened over what is shown, where they can't.
    fn refused(&self, paths: &[PathBuf]) -> Option<Cow<'static, str>> {
        let names: Vec<String> = paths.iter().map(|p| filename(p)).collect();
        match self.taken(&names) {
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
        let taken = self.taken(&names);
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
        let place = recent::capture(&chosen, &items);
        let progress = convert::Progress::new(ctx);
        let (spools, worker) = (self.spools.clone(), Arc::clone(&progress));
        self.begin(ctx, name, None, false, false, move |ctx, cancelled, _| {
            made::converted(ctx, &chosen, &items, &spools, &worker, cancelled)
        });
        self.opens(place);
        if let Some(opening) = &mut self.opening {
            opening.converting = Some(convert::Converting(progress));
        }
    }

    /// Converts the shown capture again with `adding`'s channels, worked out from its own, as the
    /// open under way; Cancel leaves what is shown.
    fn add_channel(&mut self, ctx: &Context, adding: convert::Adding) {
        let Some(again) = self.capture.as_ref().and_then(|c| c.again(adding)) else {
            return;
        };
        let name = again.first.name.clone();
        let hand = again.carrying.as_ref().map(|c| c.hand.clone());
        let progress = convert::Progress::new(ctx);
        let (spools, worker) = (self.spools.clone(), Arc::clone(&progress));
        self.begin(ctx, name, None, false, false, move |ctx, _, _| {
            made::again(ctx, again, &spools, &worker)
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
                made::reopened(ctx, source, first, carrying)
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
        };
        let fields = shown.table_fields();
        self.merge(ctx, adding, fields);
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
            };
            return self.merge(ctx, adding, fields);
        }
        let Some(last) = inputs.pop() else { return };
        let (name, file) = (last.name.clone(), last.source.file().map(Path::to_path_buf));
        self.begin(ctx, name, file, false, false, move |ctx, _, _| {
            made::alone(ctx, last, fields)
        });
    }

    /// Merges what `adding` merges on a worker as the open under way, the toolbar saying how far
    /// each pass has got; Cancel puts it away and leaves what is shown. The merge's list has
    /// `fields`.
    fn merge(&mut self, ctx: &Context, adding: merge::Adding, fields: Option<TableFields>) {
        let name = format!("{}.tickwave", adding.name());
        let progress = convert::Progress::new(ctx);
        let (spools, worker) = (self.spools.clone(), Arc::clone(&progress));
        self.begin(ctx, name, None, false, false, move |ctx, cancelled, _| {
            made::merged(ctx, adding, fields, &spools, &worker, cancelled)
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

    /// Saves the notes, or the capture shaped, whichever Save writes now, or the notes where `to`
    /// says. A Save that can't, though there is something to save, says why.
    fn save(&mut self, ctx: &Context, frame: &eframe::Frame, to: Option<Elsewhere>) {
        let asked = self.asked();
        let Some(capture) = &mut self.capture else {
            return;
        };
        let saves = match to {
            Some(_) => capture.off(Offer::CopyNotes).map_or(Ok(Saves::Notes), Err),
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
        if let Some(capture) = &mut self.capture {
            capture.start_save(ctx, destination);
        }
    }

    /// Shows the recording Save wrote, once it has, with the capture or merge it came from kept for
    /// Shape again.
    fn poll_save(&mut self, ctx: &Context) {
        let done = self.capture.as_mut().and_then(Capture::poll_save);
        let Some((mut saved, written)) = done else {
            return;
        };
        let Some(shaped) = self.capture.take() else {
            return;
        };
        let title = saved.title();
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("{title} · {TITLE}")));
        saved.keep_fitted(self.settings.keep_values_fitted);
        saved.carry_view(&shaped);
        saved.stage = Stage::Saved(Saved {
            again: Box::new(shaped),
            written,
        });
        if let Some(place) = saved.source.file().and_then(recent::file) {
            self.kept(|recent| recent.add(&place));
        }
        self.capture = Some(saved);
    }

    /// Shape again: the recording Save wrote put away for the capture or merge it came from, with
    /// its list and its view's shape as they were.
    fn shape_again(&mut self, ctx: &Context) {
        let Some(saved) = self.capture.as_mut().and_then(|c| c.stage.take_saved()) else {
            return;
        };
        self.keep_left();
        let mut again = *saved.again;
        let title = again.title();
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("{title} · {TITLE}")));
        if let Some(shown) = &self.capture {
            again.carry_view(shown);
        }
        self.capture = Some(again);
    }

    /// Why nothing more can be asked of the reader, where a dialog waits for its answer.
    fn asked(&self) -> Option<&'static str> {
        let asks = self.dialog.is_some()
            || self.exporting()
            || self.address.is_some()
            || self.leaving.is_some();
        asks.then_some("Answer the dialog that's open first")
    }

    /// Why no other file can open, where none can; one that is opening is replaced.
    fn busy(&self) -> Option<&'static str> {
        (self.asked())
            .or((self.repairing.is_some()).then_some("A copy is still being repaired"))
            .or((self.unzipping.is_some()).then_some("A zip is still being unzipped"))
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
    fn ask_to_leave(&mut self, ctx: &Context, frame: &eframe::Frame, theme: usize) {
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
        let answer = question::ask(ctx, &self.palettes[theme], words, &[go, "Keep editing"], 1);
        let Some(go) = answer.map(|answer| answer == 0) else {
            return;
        };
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
        opened.keep_fitted(self.settings.keep_values_fitted);
        if let Some(shown) = &self.capture {
            // Another capture starts at the rows, with the tab it opens with; the same with another
            // sidecar keeps the table where it still has it, and the tab open.
            if over {
                opened.carry_table(shown);
                if shown.tab().is_some() {
                    opened.carry_view(shown);
                }
            }
        }
        self.keep_left();
        self.capture = Some(opened);
        self.name_window(ctx);
    }

    fn name_window(&self, ctx: &Context) {
        if let Some(capture) = &self.capture {
            let title = format!("{} · {TITLE}", capture.title());
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
    }

    /// Keeps where the reader left off in the recording open, for it to open so again. Whether the
    /// file has it, the decoders with it.
    fn keep_left(&mut self) -> bool {
        let written = self.left.wait();
        let Some(capture) = &mut self.capture else {
            return false;
        };
        if let Some((id, left)) = written {
            capture.kept_as(&id, left);
        }
        let Some(open) = capture.leaving() else {
            return false;
        };
        let Some(left) = self.left.keep(&open) else {
            return false;
        };
        capture.kept_as(&open.id, left);
        true
    }

    /// Whether the window's close, or another opened in its place, would lose changes: not the
    /// decoders', which the recording opens with again once they're kept.
    fn loses(&mut self) -> bool {
        let kept = self.keep_left();
        Unsaved::of(self.capture.as_ref(), kept).any
    }

    /// Keeps it while it's open too, on a worker.
    fn keep_up(&mut self, ctx: &Context) {
        let Some(capture) = &mut self.capture else {
            return;
        };
        if let Some((id, left)) = self.left.written() {
            capture.kept_as(&id, left);
        }
        self.left.keep_up(ctx, || capture.leaving());
    }

    /// Clears the list of recent ones, and where the reader left off in each recording: the one open
    /// is kept again once it's opened again.
    fn forget(&mut self) {
        self.kept(Recent::clear);
        self.left.wait();
        if let Some(problem) = self.left.clear() {
            self.error = Some(problem);
        }
        if let Some(capture) = &mut self.capture {
            capture.forget();
        }
    }

    /// Opens what the reader asked for: a dropped capture, or a file dialog for one or for
    /// annotations.
    fn go(&mut self, ctx: &Context, frame: &eframe::Frame, next: Next) {
        match next {
            Next::Dropped(paths, folder) => self.take(ctx, paths, folder),
            Next::Member(place) => self.open_member(ctx, place),
            Next::Recent(place) => self.open_recent(ctx, place),
            Next::Pick => self.pick(ctx, frame),
            Next::Folder => self.pick_folder(ctx, frame),
            Next::Annotations => self.pick_annotations(ctx, frame),
            Next::Repair => {
                if let Some(from) = self.to_repair() {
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
    fn address_form(&mut self, ctx: &Context, theme: usize) -> Option<Next> {
        let palette = &self.palettes[theme];
        let form = self.address.as_mut()?;
        let mut open = false;
        let mut cancel = false;
        let id = egui::Id::unique("open an address");
        let modal = modal::show(ctx, palette, id, ADDRESS_WIDTH, |ui| {
            modal::title(ui, palette, "Open an address");
            let names = [
                "The recording's address",
                "Its sidecar's address, if it has one",
            ];
            let rows = modal::Rows::new(ui, names);
            let field = |ui: &mut Ui, name: &str, text: &mut String, hint: &str| {
                rows.row(ui, name, |ui, said| {
                    let edit = ui.add(
                        egui::TextEdit::singleline(text)
                            .hint_text(hint)
                            .desired_width(f32::INFINITY),
                    );
                    let edit = edit.labelled_by(said.id);
                    let entered =
                        edit.lost_focus() && VIEWS.pressed(ui.ctx(), keys::FORM, egui::Key::Enter);
                    (edit, entered)
                })
            };
            let (first_field, first) = field(
                ui,
                names[0],
                &mut form.recording,
                "https://example.org/capture.tickwave",
            );
            let (_, second) = field(
                ui,
                names[1],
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
            modal::buttons(ui, &["Cancel", "Open"], |ui| {
                cancel = ui.button("Cancel").clicked();
                let given = !form.recording.trim().is_empty();
                open |= modal::primary(ui, palette, given, "Open").clicked();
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

    /// The file a repaired copy is offered of: one that didn't open for being cut off, or the one
    /// followed once nothing more comes, while the row says that rather than something of another.
    pub(crate) fn to_repair(&self) -> Option<PathBuf> {
        let says = self.opening.is_none() && self.unzipping.is_none() && self.error.is_none();
        let followed = self.capture.as_ref().filter(|_| says);
        (self.repairable.clone()).or_else(|| followed?.repairable())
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

    /// Writes a repaired copy of the recording at `from` to `to` on a worker, then opens the copy;
    /// of one followed, as its finished recording.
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
        if let Some(Chosen::Place(place)) = &pressed.recent {
            return Some(Next::Recent(place.clone()));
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
        if pressed.repair && self.to_repair().is_some() {
            return Some(Next::Repair);
        }
        addressed
    }

    /// Opens another window, closes this one, or opens or shuts Help's, as `pressed` has it.
    fn window_asked(&mut self, ctx: &Context, pressed: &Pressed) {
        if pressed.new_window
            && let Err(why) = new_window()
        {
            self.error = Some(format!("Could not open a new window: {why}"));
        }
        if pressed.close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if let Some(page) = pressed.help
            && ctx.memory(|m| m.top_modal_layer().is_none())
        {
            self.help.toggle(ctx, page);
        }
    }

    /// Opens the repaired copy once it is written; where the repair failed, says why.
    fn poll_repair(&mut self, ctx: &Context) {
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
                            self.kept(|recent| recent.add(&place));
                        }
                    }
                    None => self.open(ctx, repairing.to, None, OpenAt::default()),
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
    fn poll_served(&mut self) {
        self.served.retain_mut(|served| {
            let ended = served.ended();
            if let Some(Some(why)) = &ended {
                self.error = Some(unserved(why));
            }
            ended.is_none()
        });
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

/// What the job in `slot` gave, once it has, the job taken out of the slot with it.
fn landed<J, T>(
    slot: &mut Option<J>,
    pending: impl Fn(&J) -> &Pending<T>,
) -> Option<(J, Result<T, Stopped>)> {
    let done = pending(slot.as_ref()?).poll()?;
    slot.take().map(|job| (job, done))
}

impl Drop for App {
    /// Where the reader left off is kept. A Save or an export under way when the window closes is
    /// cancelled, and its partial file goes before the process does, as the capture's spool file does.
    fn drop(&mut self) {
        self.keep_left();
        if let Some(capture) = &mut self.capture {
            capture.stop_save();
            if let Some(form) = &mut capture.exporting {
                form.stop();
            }
            capture.remove_spools();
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
    Some((format!("{stem}.png"), Contents::Picture(picture)))
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _: &Context, raw: &mut egui::RawInput) {
        if let Some(capture) = &mut self.capture {
            capture.picture.before(raw);
        }
    }

    fn logic(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        self.asking.hear(ctx);
        self.asking.answer(self.capture.as_ref());
        self.take_handed(ctx, frame);
        self.face.wear(ctx);
        self.poll_export();
        self.poll_dialog(ctx);
        self.poll_module();
        self.poll_repair(ctx);
        self.poll_unzip(ctx);
        self.poll_save(ctx);
        self.poll_served();
        self.keep_up(ctx);
        // Its finished recording takes its place once nothing asks about the one shown.
        let held = self.leaving.is_some() || self.exporting();
        if let Some(capture) = &mut self.capture {
            capture.poll_setup(ctx);
            if capture.keep_following(ctx, held) {
                self.name_window(ctx);
            }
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
                if let Some(place) = &opening.place {
                    self.kept(|recent| recent.add(place));
                }
                let kept = self.keep_left();
                match Unsaved::of(self.capture.as_ref(), kept).more_than(opening.unsaved) {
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
                match &opening.place {
                    Some(place) if failure.gone() => self.gone(place, failure.words()),
                    _ => self.error = Some(failure.words()),
                }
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
        let idle = self.busy().is_none();
        let unsaved = self.capture.as_ref().is_some_and(Capture::unsaved);
        let key = |press| keys::APP.take_once(ui.ctx(), keys::ANYWHERE, press);
        let keyed = Pressed {
            pick: key(keys::OPEN),
            address: key(keys::ADDRESS),
            save: key(keys::SAVE),
            new_window: key(keys::NEW),
            close: key(keys::CLOSE),
            help: key(keys::EVERY).then_some(Page::Keys),
            ..Pressed::default()
        };
        let now = ui.input(|i| i.time);
        let ctx = ui.ctx().clone();
        // The window's close asks first where it would lose the annotations' changes.
        let closing = ctx.input(|i| i.viewport().close_requested()) && !self.closing;
        if closing && unsaved && self.loses() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.leaving = Some(Leave::Close);
        }
        let theme = usize::from(ctx.theme() == egui::Theme::Dark);
        let mut pressed = self.toolbar(ui, keyed, theme);
        if let Some(capture) = &mut self.capture {
            capture.sidecar_problems(ui);
        }
        let member = self.pick_list(ui, idle);
        let (chosen, listed) = self.under_the_bar(ui, &mut pressed, now, theme);
        if pressed.stop {
            self.opening = None;
        }
        if pressed.address && idle {
            self.address = Some(AddressForm::default());
        }
        if pressed.setup && idle {
            self.pick_setup(&ctx, frame);
        }
        if pressed.discard
            && let Some(capture) = &mut self.capture
        {
            capture.ask_discard();
        }
        if pressed.save || pressed.save_to.is_some() {
            self.save(&ctx, frame, pressed.save_to);
        }
        self.window_asked(&ctx, &pressed);
        match pressed.capture {
            Some(BarPressed::Save) if self.dialog.is_none() => self.save_capture(&ctx, frame),
            Some(BarPressed::Cancel) => {
                if let Some(capture) = &mut self.capture {
                    capture.cancel_save();
                }
            }
            Some(BarPressed::ShapeAgain) => {
                match unsaved || (self.capture.as_ref()).is_some_and(Capture::sidecar_since) {
                    true => self.leaving = Some(Leave::Open(Next::ShapeAgain)),
                    false => self.shape_again(&ctx),
                }
            }
            _ => {}
        }
        let addressed = self.address_form(&ctx, theme);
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
                _ => unsaved && refused.is_none() && self.loses(),
            };
            match (refused, loses) {
                (Some(say), _) => self.error = Some(say.into()),
                (None, true) => self.leaving = Some(Leave::Open(next)),
                (None, false) => self.go(&ctx, frame, next),
            }
        }
        self.ask_to_leave(&ctx, frame, theme);
        self.export_form(&ctx, frame, theme);
        if let Some(k) = listed.removed {
            self.remove(&ctx, k);
        }
        if let Some(adding) = listed.add {
            self.add_channel(&ctx, adding);
        }
        if [&chosen, &pressed.recent].contains(&&Some(Chosen::Clear)) {
            self.forget();
        }
        match chosen {
            Some(Chosen::Place(place)) => self.open_recent(&ctx, place),
            Some(Chosen::Pick) => self.pick(&ctx, frame),
            _ => {}
        }
        self.help.show(&ctx);
        desktop::focus_ring(&ctx);
        if self.saving.is_none()
            && self.dialog.is_none()
            && let Some((name, contents)) = self.capture.as_mut().and_then(exported)
        {
            self.save_export(&ctx, frame, name, contents);
        }
        if let Some(serve) = self.capture.as_mut().and_then(Capture::take_serve) {
            match serve.start(&ctx) {
                Ok(served) => self.served.push(served),
                Err(why) => self.error = Some(unserved(&why)),
            }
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

impl App {
    /// The window under the toolbar: the capture with its panel and the strip of tabs, or where
    /// none is open, the recordings opened last; and the row at the foot. What was chosen of those,
    /// and pressed in a converted capture's list.
    fn under_the_bar(
        &mut self,
        ui: &mut Ui,
        pressed: &mut Pressed,
        now: f64,
        theme: usize,
    ) -> (Option<Chosen>, Listed) {
        let idle = self.busy().is_none();
        let can_export = self.saving.is_none() && self.opening.is_none() && self.dialog.is_none();
        let converting = self.opening.as_ref().is_some_and(|o| o.again.is_some());
        let palette = self.palettes[theme].clone();
        let frame = egui::Frame::new().fill(ui.visuals().panel_fill);
        let shown = egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            let all = ui.available_rect_before_wrap();
            let foot = self.foot_height(ui);
            let read = self.asking.line();
            let Some(capture) = &mut self.capture else {
                let (at, _) = self.size.room(ui.ctx(), all, foot, false, 0.0);
                side::Tabs::default().strip(ui, &palette, at.strip, Some(NOTHING_OPEN));
                let inside = egui::UiBuilder::new().max_rect(at.capture.shrink(16.0));
                let chosen = ui.scope_builder(inside, |ui| {
                    (self.opening.is_none())
                        .then(|| self.recent.empty(ui, self.error.as_deref(), idle))
                        .flatten()
                });
                self.foot(ui, &palette, (at.foot, None), pressed, now);
                return (chosen.inner, Listed::default());
            };
            capture.enable_export(can_export);
            capture.take_registry(&self.registry);
            let body = capture.body(ui, &palette, &mut self.size, foot, (&read, converting));
            capture.home(ui.ctx());
            capture.end(ui.ctx());
            let split = self.size.split.height as u32;
            let set = split != self.settings.panel_split && !ui.input(|i| i.pointer.any_down());
            if body.resized || set {
                self.settings.panel_width = self.size.width as u32;
                self.settings.panel_split = split;
                self.keep_settings();
            }
            self.foot(ui, &palette, (body.foot, body.plot.as_ref()), pressed, now);
            (None, body.listed)
        });
        shown.inner
    }
}

/// The program started again, with nothing open.
#[cfg(not(test))]
fn new_window() -> io::Result<()> {
    let mut window = std::process::Command::new(std::env::current_exe()?).spawn()?;
    // Waited for, as Unix keeps a process that ended until its parent asks.
    std::thread::Builder::new()
        .name("tickwave window".into())
        .spawn(move || window.wait())?;
    Ok(())
}

/// tickwave's app icon, the design tokens' 128 px rendering.
fn icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../icons/tickwave-128.png"))
        .expect("the icon is a PNG; tests::the_icon_decodes checks it")
}

fn main() -> eframe::Result {
    let args = Args::parse();
    if handed::request(&args).is_some_and(|request| hand_over(&request)) {
        return Ok(());
    }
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
mod tests;
