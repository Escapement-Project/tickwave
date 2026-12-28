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
mod dialog;
mod explain;
mod export_form;
mod facts;
mod figure;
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
#[cfg(test)]
mod testing;
mod toolbar;
mod unzipping;

use std::borrow::Cow;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use address::{AddressForm, Answer};
use annotation_edit::{Elsewhere, NOTHING_TO_SAVE};
use asked::Asking;
use browser::Served;
use capture::{Capture, Offer, STALL, Saved, Saves, Stage, made};
use capture_list::TableFields;
use clap::Parser;
use command::{Command, Next};
use convert::{Converting, Progress};
use dialog::{Contents, Dialog, OPENS, Picked, Wants};
use eframe::egui::{self, Context, Ui};
use escapement_tickwave_decode::recipe::{Entry, Registry};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_desktop::rfd::AsyncFileDialog;
use escapement_tickwave_desktop::{self as desktop, KeptFace, Pending, Stopped};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_viewing::Places;
use escapement_tickwave_viewing::open::hand_over;
use explain::Failure;
use files::{Added, SIDECAR_ALONE, Taken};
use folders::{dropped_set, filename, folder_name, own_files};
use handed::Handed;
use help::{Help, Page};
use http::{Http, is_address};
use leaving::{Leave, Unsaved};
use left::{LEFT_OFF, Memory};
use menus::{Menus, NOTHING_OPEN};
use navigation::{OpenAt, parse_window};
use opening::{Opening, Opens, Received, open_at, sidecar_at, takes_place};
use pick_list::Set;
use recent::Recent;
use repairing::Repairing;
use settings::{Settings, settings_path, settings_problem};
use source::{Hand, Item, Source};
use unzipping::Unzipping;

#[cfg(not(test))]
use escapement_tickwave_desktop::picker;
#[cfg(test)]
use testing::{new_window, picker};

const APP_ID: &str = "io.github.escapement_project.Tickwave";
const TITLE: &str = "tickwave";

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
            size: side::Size::new(
                settings.panel_width as f32,
                settings.shelf_height.map(|h| h as f32),
            ),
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
                if let Some((paths, name)) = self.read_folder(&capture) {
                    self.take(ctx, paths, name);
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
                let what = Opens {
                    address: true,
                    ..Opens::of(&source)
                };
                let left = self.left.file().map(Path::to_path_buf);
                let spools = self.spools.clone();
                self.begin(ctx, what, move |ctx, _, _| {
                    let hand = sidecar_at(&sidecar, &options);
                    open_at(ctx, source, Some(hand), left, target, &spools)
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
        let what = Opens {
            over: self.capture.is_some() && hand.is_some(),
            ..Opens::of(&source)
        };
        let left = self.left.file().map(Path::to_path_buf);
        let spools = self.spools.clone();
        self.begin(ctx, what, move |ctx, _, _| {
            open_at(ctx, source, hand, left, target, &spools)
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
        let options = self.reading();
        let what = Opens {
            name: http::name_of_address(&url),
            place: recent::address(&url),
            address: true,
            over: self.capture.is_some() && sidecar.is_some(),
            ..Opens::default()
        };
        let left = self.left.file().map(Path::to_path_buf);
        self.begin(ctx, what, move |ctx, stop, received| {
            let mut heard = |got, of| {
                received.hear(got, of);
                ctx.request_repaint();
            };
            let http = Http::open(&url, options.clone(), stop, &mut heard)
                .map_err(|e| Failure::of_http(&e))?;
            let hand = (sidecar.as_ref()).map(|sidecar| sidecar_at(sidecar, &options));
            let source = Source::Url(Arc::new(http));
            let mut capture = open_at(ctx, source, hand, left, target, &options.spools)?;
            capture.sidecar_from(sidecar.filter(|sidecar| is_address(sidecar)));
            Ok(capture)
        });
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

    /// Runs `job`, which opens `what`, on a worker as the open under way, in place of any other:
    /// the one it replaces is dropped, which stops it, and what it was reading goes with it, a
    /// spool file included.
    fn begin(
        &mut self,
        ctx: &Context,
        what: Opens,
        job: impl FnOnce(&Context, &AtomicBool, &Received) -> Result<Capture, Failure> + Send + 'static,
    ) {
        // The recording open may be the one that opens.
        let kept = self.keep_left();
        self.opening = None;
        self.repairable = None;
        let unsaved = Unsaved::of(self.capture.as_ref(), kept);
        self.error = start(&mut self.opening, Opening::start(ctx, what, unsaved, job));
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

    /// The files the folder at `folder` holds itself, and its name; says why where it can't be
    /// read.
    fn read_folder(&mut self, folder: &Path) -> Option<(Vec<PathBuf>, Option<String>)> {
        match own_files(folder) {
            Ok(files) => Some((files, folder_name(folder))),
            Err(why) => {
                self.error = Some(format!("Could not read {}: {why}", folder.display()));
                None
            }
        }
    }

    /// A file dialog over the window, which starts in the open capture's folder, where it is a
    /// file's or a zip's.
    fn file_dialog(&self, frame: &eframe::Frame, title: &str) -> AsyncFileDialog {
        let dialog = AsyncFileDialog::new().set_parent(frame).set_title(title);
        let path = self.capture.as_ref().map(Capture::path);
        let folder = path.as_deref().and_then(Path::parent);
        match folder.filter(|folder| folder.is_absolute()) {
            Some(folder) => dialog.set_directory(folder),
            None => dialog,
        }
    }

    /// Waits for the answer of a file dialog that shows; or says why it doesn't.
    fn ask(&mut self, wants: Wants, picked: io::Result<Picked>) {
        match picked {
            Ok(picked) => self.dialog = Some(Dialog { wants, picked }),
            Err(why) => self.error = Some(format!("Could not show the file dialog: {why}")),
        }
    }

    /// Files to open: a recording with its sidecar's files, or several recordings to choose from;
    /// or where `add`, to merge with the recording shown.
    fn pick_files(&mut self, ctx: &Context, frame: &eframe::Frame, add: bool) {
        let title = match add {
            true => "Add a capture or recording to merge with this one",
            false => "Open tickwave recordings or a capture",
        };
        let dialog = (self.file_dialog(frame, title))
            .add_filter("tickwave recording, sidecar, capture or zip", &OPENS);
        let picked = picker::pick_files(ctx, dialog);
        self.ask(Wants::Files { add }, picked.map(Picked::Several));
    }

    /// A folder whose own files to open, or where `add`, to merge with the recording shown.
    fn pick_folder(&mut self, ctx: &Context, frame: &eframe::Frame, add: bool) {
        let title = match add {
            true => "Add a Saleae export's folder to merge with this one",
            false => "Open a folder of tickwave recordings, or a Saleae export",
        };
        let picked = picker::pick_folder(ctx, self.file_dialog(frame, title));
        self.ask(Wants::Folder { add }, picked.map(Picked::One));
    }

    fn pick_annotations(&mut self, ctx: &Context, frame: &eframe::Frame) {
        let Some(capture) = self.capture.as_ref().map(|capture| capture.source.clone()) else {
            return;
        };
        let dialog = (self.file_dialog(frame, "Open annotations for this capture"))
            .add_filter("Annotation sidecar", &["toml"]);
        let picked = picker::pick_file(ctx, dialog);
        self.ask(Wants::Annotations(capture), picked.map(Picked::One));
    }

    /// A recording whose channels' names and order and decoders the capture shaped takes.
    fn pick_setup(&mut self, ctx: &Context, frame: &eframe::Frame) {
        let dialog = (self.file_dialog(frame, "Take names and decoders from a recording"))
            .add_filter("tickwave recording", &["tickwave"]);
        let picked = picker::pick_file(ctx, dialog);
        self.ask(Wants::Setup, picked.map(Picked::One));
    }

    /// A WASM module, whose decoders the decoder dialog then offers.
    fn pick_module(&mut self, ctx: &Context, frame: &eframe::Frame) {
        let dialog = (self.file_dialog(frame, "Load a module of decoders"))
            .add_filter("WASM module", &["wasm"]);
        let picked = picker::pick_file(ctx, dialog);
        self.ask(Wants::Module, picked.map(Picked::One));
    }

    /// Asks where to write a repaired copy of the recording at `from`: beside it by default, as
    /// `<stem>-repaired.tickwave`.
    fn pick_repair(&mut self, ctx: &Context, frame: &eframe::Frame, from: PathBuf) {
        let stem = from.file_stem().unwrap_or_default().to_string_lossy();
        let mut dialog = (self.file_dialog(frame, "Save a repaired copy"))
            .set_file_name(format!("{stem}-repaired.tickwave"))
            .add_filter("tickwave recording", &["tickwave"]);
        if let Some(folder) = from.parent() {
            dialog = dialog.set_directory(folder);
        }
        let picked = picker::save_file(ctx, dialog);
        self.ask(Wants::Repair(from), picked.map(Picked::One));
    }

    /// Goes on with what the reader picked, once the dialog has closed.
    fn poll_dialog(&mut self, ctx: &Context) {
        let Some(answer) = self.dialog.as_ref().and_then(|d| d.picked.poll()) else {
            return;
        };
        let Some(Dialog { wants, .. }) = self.dialog.take() else {
            return;
        };
        match answer {
            Ok(Some(paths)) => self.picked(ctx, wants, paths),
            Ok(None) => {}
            Err(Stopped) => self.error = Some("The file dialog stopped.".into()),
        }
    }

    fn picked(&mut self, ctx: &Context, wants: Wants, mut paths: Vec<PathBuf>) {
        let mut path = || paths.pop().unwrap_or_default();
        match wants {
            Wants::Files { add: true } => self.add(ctx, paths, None),
            Wants::Files { add: false } => self.take(ctx, paths, None),
            Wants::Folder { add } => match (self.read_folder(&path()), add) {
                (Some((paths, name)), true) => self.add(ctx, paths, name),
                (Some((paths, name)), false) => self.take(ctx, paths, name),
                (None, _) => {}
            },
            Wants::Annotations(capture) => {
                self.open_source(ctx, capture, Some(Hand::Path(path())), OpenAt::default())
            }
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
            Wants::Module => self.load_module(ctx, path()),
        }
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
            Taken::Unzip { zips, rest } => self.unzip(ctx, &items, (&zips, &rest), folder, false),
            Taken::Refuse(say) => self.error = Some(say.into()),
        }
    }

    /// Unzips the zips among `items`; their files are then taken, or added to the merge where
    /// `adding`, with the `rest`.
    fn unzip(
        &mut self,
        ctx: &Context,
        items: &[Item],
        zips_and_rest: (&[usize], &[usize]),
        folder: Option<String>,
        adding: bool,
    ) {
        let started = Unzipping::start(ctx, items, zips_and_rest, folder, adding, &self.spools);
        self.error = start(&mut self.unzipping, started);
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
        let (spools, progress) = (self.spools.clone(), Progress::new(ctx));
        let what = Opens {
            name: capture_words::capture_name(chosen.kind, &chosen.stem, first),
            place: recent::capture(&chosen, &items),
            converting: Some(Converting(Arc::clone(&progress))),
            ..Opens::default()
        };
        self.begin(ctx, what, move |ctx, cancelled, _| {
            made::converted(ctx, &chosen, &items, &spools, &progress, cancelled)
        });
    }

    /// Converts the shown capture again with `adding`'s channels, worked out from its own, as the
    /// open under way; Cancel leaves what is shown.
    fn add_channel(&mut self, ctx: &Context, adding: convert::Adding) {
        let Some(again) = self.capture.as_ref().and_then(|c| c.again(adding)) else {
            return;
        };
        let (spools, progress) = (self.spools.clone(), Progress::new(ctx));
        let what = Opens {
            name: again.first.name.clone(),
            converting: Some(Converting(Arc::clone(&progress))),
            again: Some(again.carrying.as_ref().map(|c| c.hand.clone())),
            ..Opens::default()
        };
        self.begin(ctx, what, move |ctx, _, _| {
            made::again(ctx, again, &spools, &progress)
        });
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
            let what = Opens {
                name: first.name.clone(),
                again: Some(now),
                ..Opens::default()
            };
            let source = opened.source.clone();
            drop(opened);
            return self.begin(ctx, what, move |ctx, _, _| {
                made::reopened(ctx, source, first, carrying)
            });
        }
        opened.take_over(ctx, shown);
        self.place(ctx, opened, false);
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
                return self.unzip(ctx, &items, (&zips, &rest), folder, true);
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
        let what = Opens {
            name: last.name.clone(),
            file: last.source.file().map(Path::to_path_buf),
            ..Opens::default()
        };
        self.begin(ctx, what, move |ctx, _, _| made::alone(ctx, last, fields));
    }

    /// Merges what `adding` merges on a worker as the open under way, the toolbar saying how far
    /// each pass has got; Cancel puts it away and leaves what is shown. The merge's list has
    /// `fields`.
    fn merge(&mut self, ctx: &Context, adding: merge::Adding, fields: Option<TableFields>) {
        let (spools, progress) = (self.spools.clone(), Progress::new(ctx));
        let what = Opens {
            name: format!("{}.tickwave", adding.name()),
            converting: Some(Converting(Arc::clone(&progress))),
            ..Opens::default()
        };
        self.begin(ctx, what, move |ctx, cancelled, _| {
            made::merged(ctx, adding, fields, &spools, &progress, cancelled)
        });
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
    fn save(&mut self, ctx: &Context, frame: &eframe::Frame, to: Option<Elsewhere>) {
        let asked = self.asked();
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
        saved.keep_fitted(self.settings.keep_values_fitted);
        saved.carry_view(&shaped);
        saved.stage = Stage::Saved(Saved {
            again: Box::new(shaped),
            written,
        });
        if let Some(place) = saved.source.file().and_then(recent::file) {
            self.kept(|recent| recent.add(&place));
        }
        self.show(ctx, saved);
    }

    /// Shape again: the recording Save wrote put away for the capture or merge it came from, with
    /// its list and its view's shape as they were.
    fn shape_again(&mut self, ctx: &Context) {
        let Some(saved) = self.capture.as_mut().and_then(|c| c.stage.take_saved()) else {
            return;
        };
        self.keep_left();
        let mut again = *saved.again;
        if let Some(shown) = &self.capture {
            again.carry_view(shown);
        }
        self.show(ctx, again);
    }

    /// Shows `capture`, by whose name the window goes.
    fn show(&mut self, ctx: &Context, capture: Capture) {
        name_window(ctx, &capture);
        self.capture = Some(capture);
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

    /// The export's form is open.
    fn exporting(&self) -> bool {
        (self.capture.as_ref()).is_some_and(|c| c.exporting.is_some())
    }

    fn export(&mut self, ctx: &Context, path: PathBuf, contents: Contents) {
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

    /// Asks before what loses the annotations' unsaved changes: the window's close, cancelled
    /// meanwhile, or another capture. Close without saving or Open without saving goes on;
    /// Keep editing, Escape or a click off the ask stays. Of a note being written it asks first.
    fn ask_to_leave(&mut self, ctx: &Context, frame: &eframe::Frame, theme: usize) {
        let Some(leave) = &self.leaving else {
            return;
        };
        if let Some(capture) = self.capture.as_mut().filter(|c| c.unfinished()) {
            match capture.ask_to_leave(ctx, &self.palettes[theme]) {
                Some(true) => self.leave_again(ctx, frame),
                Some(false) => self.leaving = None,
                None => {}
            }
            return;
        }
        let (words, go) = leave.asks(self.capture.as_ref());
        let answer = question::ask(ctx, &self.palettes[theme], words, &[go, "Keep editing"], 1);
        let Some(answer) = answer else {
            return;
        };
        match self.leaving.take().filter(|_| answer == 0) {
            Some(Leave::Close) => {
                self.closing = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Some(Leave::Open(next)) => self.go(ctx, frame, next),
            Some(Leave::Place { opened, over, .. }) => self.place(ctx, *opened, over),
            None => {}
        }
    }

    /// What the reader asked for, asked for again now that no note is being written: that may lose
    /// other changes.
    fn leave_again(&mut self, ctx: &Context, frame: &eframe::Frame) {
        match self.leaving.take() {
            Some(Leave::Close) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Some(Leave::Open(next)) => self.open_next(ctx, frame, next),
            Some(Leave::Place {
                opened,
                over,
                unsaved,
            }) => self.place_or_ask(ctx, opened, over, unsaved),
            None => {}
        }
    }

    /// Shows `opened`, or asks first where the capture shown has changes that it didn't have as that
    /// began to open, `unsaved`.
    fn place_or_ask(&mut self, ctx: &Context, opened: Box<Capture>, over: bool, unsaved: Unsaved) {
        let kept = self.keep_left();
        match Unsaved::of(self.capture.as_ref(), kept).more_than(unsaved) {
            true => {
                self.leaving = Some(Leave::Place {
                    opened,
                    over,
                    unsaved,
                });
            }
            false => self.place(ctx, *opened, over),
        }
    }

    /// Shows `opened` in the shown capture's place: `over` where it is the same one, with another
    /// sidecar.
    fn place(&mut self, ctx: &Context, mut opened: Capture, over: bool) {
        opened.keep_fitted(self.settings.keep_values_fitted);
        // Another capture starts at the rows, as it opens; the same with another sidecar keeps the
        // table where it still has it, and what is open.
        if let Some(shown) = self.capture.as_ref().filter(|_| over) {
            opened.carry_table(shown);
            opened.carry_view(shown);
        }
        self.keep_left();
        self.show(ctx, opened);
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

    /// Does what the reader asked for.
    fn act(&mut self, ctx: &Context, frame: &eframe::Frame, command: Command) {
        match command {
            Command::Open(next) => self.open_next(ctx, frame, next),
            Command::Address => {
                if self.busy().is_none() {
                    self.address = Some(AddressForm::default());
                }
            }
            Command::Setup => self.pick_setup(ctx, frame),
            Command::Save(to) => self.save(ctx, frame, to),
            Command::CancelSave => {
                if let Some(capture) = &mut self.capture {
                    capture.cancel_save();
                }
            }
            Command::Discard => {
                if let Some(capture) = &mut self.capture {
                    capture.ask_discard();
                }
            }
            Command::Stop => self.opening = None,
            Command::ClosePicks => self.set = None,
            Command::Remove(place) => self.remove(ctx, place),
            Command::Derive(adding) => self.add_channel(ctx, adding),
            Command::Forget => self.forget(),
            Command::NewWindow => {
                if let Err(why) = new_window() {
                    self.error = Some(format!("Could not open a new window: {why}"));
                }
            }
            Command::Close => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Command::Help(page) => {
                if ctx.memory(|m| m.top_modal_layer().is_none()) {
                    self.help.toggle(ctx, page);
                }
            }
        }
    }

    /// Opens what the reader asked for, or asks first where that would lose changes. Another
    /// capture, or annotations in place of these, loses what isn't saved; an Add, the annotations'
    /// changes; each a note being written; and files that can't open lose nothing: they say why at once.
    fn open_next(&mut self, ctx: &Context, frame: &eframe::Frame, next: Next) {
        if self.busy().is_some() && !matches!(next, Next::ShapeAgain) {
            return;
        }
        if let Next::Dropped(paths, _) = &next
            && let Some(say) = self.refused(paths)
        {
            self.error = Some(say.into());
            return;
        }
        let shown = |of: fn(&Capture) -> bool| self.capture.as_ref().is_some_and(of);
        let loses = match next {
            _ if shown(Capture::unfinished) => true,
            Next::Add { .. } => shown(Capture::editing_changed),
            Next::ShapeAgain => shown(Capture::unsaved) || shown(Capture::sidecar_since),
            _ => shown(Capture::unsaved) && self.loses(),
        };
        match loses {
            true => self.leaving = Some(Leave::Open(next)),
            false => self.go(ctx, frame, next),
        }
    }

    fn go(&mut self, ctx: &Context, frame: &eframe::Frame, next: Next) {
        match next {
            Next::Pick => self.pick_files(ctx, frame, false),
            Next::Folder => self.pick_folder(ctx, frame, false),
            Next::Add { folder: false } => self.pick_files(ctx, frame, true),
            Next::Add { folder: true } => self.pick_folder(ctx, frame, true),
            Next::Annotations => self.pick_annotations(ctx, frame),
            Next::Dropped(paths, folder) => self.take(ctx, paths, folder),
            Next::Member(place) => self.open_member(ctx, place),
            Next::Recent(place) => self.open_recent(ctx, place),
            Next::Address { recording, sidecar } => {
                self.open_address(ctx, recording, sidecar, OpenAt::default())
            }
            Next::ShapeAgain => self.shape_again(ctx),
            Next::Repair => {
                if let Some(from) = self.to_repair() {
                    self.pick_repair(ctx, frame, from);
                }
            }
        }
    }

    /// The file a repaired copy is offered of: one that didn't open for being cut off, or the one
    /// followed once nothing more comes, while the row says that rather than something of another.
    pub(crate) fn to_repair(&self) -> Option<PathBuf> {
        let says = self.opening.is_none() && self.unzipping.is_none() && self.error.is_none();
        let followed = self.capture.as_ref().filter(|_| says);
        (self.repairable.clone()).or_else(|| followed?.repairable())
    }

    /// Writes a repaired copy of the recording at `from` to `to`, then opens the copy; of one
    /// followed, as its finished recording.
    fn repair(&mut self, ctx: &Context, from: PathBuf, to: PathBuf) {
        self.error = start(&mut self.repairing, Repairing::start(ctx, from, to));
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

/// Puts a job that has `started` in `slot`, or gives why it hasn't.
fn start<J>(slot: &mut Option<J>, started: Result<J, String>) -> Option<String> {
    match started {
        Ok(job) => {
            *slot = Some(job);
            None
        }
        Err(why) => Some(why),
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

fn name_window(ctx: &Context, shown: &Capture) {
    let title = format!("{} · {TITLE}", shown.title());
    ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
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
    Some((format!("{stem}.png"), Contents::Picture(Box::new(picture))))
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
                name_window(ctx, capture);
            }
        }
        // One that opens while an ask waits keeps until it is answered, and while the export form is
        // open until it closes: they are about the capture shown.
        if self.leaving.is_none()
            && !self.exporting()
            && let Some((opening, done)) = landed(&mut self.opening, |o| &o.result)
        {
            self.land(ctx, opening, done);
        } else if let Some(opening) = &self.opening {
            // The frame that says it is still loading.
            let waited = ctx.input(|i| i.time) - opening.began;
            if waited < STALL {
                ctx.request_repaint_after_secs((STALL - waited) as f32);
            }
        }
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        #[cfg(feature = "figures")]
        let began = figures::now();
        if let Some(capture) = &mut self.capture {
            capture.poll_navigation();
        }
        let ctx = ui.ctx().clone();
        let mut pressed = self.dropped_or_keyed(&ctx);
        // The window's close asks first where it would lose the annotations' changes.
        let closing = ctx.input(|i| i.viewport().close_requested()) && !self.closing;
        let shown = |of: fn(&Capture) -> bool| self.capture.as_ref().is_some_and(of);
        let writes = shown(Capture::unfinished);
        if closing && (writes || shown(Capture::unsaved) && self.loses()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.leaving = Some(Leave::Close);
        }
        let theme = usize::from(ctx.theme() == egui::Theme::Dark);
        self.toolbar(ui, &mut pressed);
        if let Some(capture) = &mut self.capture {
            capture.sidecar_problems(ui);
        }
        if let Some(set) = &self.set {
            set.show(ui, self.busy().is_none(), &mut pressed);
        }
        self.under_the_bar(ui, &mut pressed, theme);
        for command in pressed {
            self.act(&ctx, frame, command);
        }
        let form = self.address.as_mut();
        if let Some(answer) = form.and_then(|form| form.show(&ctx, &self.palettes[theme])) {
            self.address = None;
            if let Answer::Open(next) = answer {
                self.open_next(&ctx, frame, next);
            }
        }
        self.ask_to_leave(&ctx, frame, theme);
        self.export_form(&ctx, frame, theme);
        self.help.show(&ctx);
        desktop::focus_ring(&ctx);
        self.hand_on(&ctx, frame);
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
    /// Shows what `opening` opened, or says why it didn't open.
    fn land(
        &mut self,
        ctx: &Context,
        opening: Opening,
        done: Result<Result<Capture, Failure>, Stopped>,
    ) {
        let Opening { what, unsaved, .. } = opening;
        let result = done.unwrap_or_else(|Stopped| {
            Err(Failure::Other {
                message: format!("Could not open {}: The file reader stopped", what.name),
            })
        });
        let mut opened = match (result, what.again) {
            (Ok(opened), Some(hand)) => return self.place_again(ctx, opened, hand),
            (Ok(opened), None) => opened,
            (Err(failure), _) => {
                if matches!(failure, Failure::Unfinished { .. }) {
                    self.repairable = what.file;
                }
                match &what.place {
                    Some(place) if failure.gone() => self.gone(place, failure.words()),
                    _ => self.error = Some(failure.words()),
                }
                return;
            }
        };
        if !takes_place(self.capture.as_mut(), &mut opened, what.over) {
            return;
        }
        if let Some(place) = &what.place {
            self.kept(|recent| recent.add(place));
        }
        self.place_or_ask(ctx, Box::new(opened), what.over, unsaved);
    }

    /// What files dropped on the window ask for, and the window's own keys.
    fn dropped_or_keyed(&mut self, ctx: &Context) -> Vec<Command> {
        let mut asked = Vec::new();
        let dropped: Vec<PathBuf> = ctx.input(|input| {
            (input.raw.dropped_files.iter())
                .map(|file| file.path().to_owned())
                .collect()
        });
        if !dropped.is_empty() {
            match dropped_set(dropped) {
                Ok((paths, folder)) => {
                    asked.push(Command::Open(Next::Dropped(paths, folder)));
                }
                Err(why) => self.error = Some(format!("Could not read the folder dropped: {why}")),
            }
        }
        let keyed = [
            (keys::OPEN, Command::Open(Next::Pick)),
            (keys::ADDRESS, Command::Address),
            (keys::SAVE, Command::Save(None)),
            (keys::NEW, Command::NewWindow),
            (keys::CLOSE, Command::Close),
            (keys::EVERY, Command::Help(Page::Keys)),
        ];
        asked.extend(
            (keyed.into_iter())
                .filter(|&(key, _)| keys::APP.take_once(ctx, keys::ANYWHERE, key))
                .map(|(_, command)| command),
        );
        asked
    }

    /// The window under the toolbar: the capture with its panel and the strip of tabs, or where
    /// none is open, the recordings opened last; and the row at the foot.
    fn under_the_bar(&mut self, ui: &mut Ui, pressed: &mut Vec<Command>, theme: usize) {
        let now = ui.input(|i| i.time);
        let idle = self.busy().is_none();
        let can_export = self.saving.is_none() && self.opening.is_none() && self.dialog.is_none();
        let converting = (self.opening.as_ref()).is_some_and(|o| o.what.again.is_some());
        let palette = self.palettes[theme].clone();
        let frame = egui::Frame::new().fill(ui.visuals().panel_fill);
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            let all = ui.available_rect_before_wrap();
            let foot = self.foot_height();
            let read = self.asking.line();
            let Some(capture) = &mut self.capture else {
                let (at, _) = self.size.room(ui.ctx(), all, foot, false, 0.0);
                side::Tabs::default().strip(ui, &palette, at.strip, Some(NOTHING_OPEN));
                let inside = egui::UiBuilder::new().max_rect(at.capture.shrink(16.0));
                ui.scope_builder(inside, |ui| {
                    if self.opening.is_none() {
                        self.recent.empty(ui, self.error.as_deref(), idle, pressed);
                    }
                });
                return self.foot(ui, &palette, at.foot, pressed, now);
            };
            capture.enable_export(can_export);
            capture.take_registry(&self.registry);
            let body = capture.body(ui, &palette, &mut self.size, foot, (&read, converting));
            capture.home(ui.ctx());
            capture.end(ui.ctx());
            capture.back(ui.ctx());
            pressed.extend(body.listed.removed.map(Command::Remove));
            pressed.extend(body.listed.add.map(Command::Derive));
            if body.resized {
                self.settings.panel_width = self.size.width as u32;
                self.settings.shelf_height = self.size.shelf.map(|h| h as u32);
                self.keep_settings();
            }
            self.foot(ui, &palette, body.foot, pressed, now);
        });
    }

    /// What the capture asks of the window: a file to write, a page to serve, or a module of
    /// decoders.
    fn hand_on(&mut self, ctx: &Context, frame: &eframe::Frame) {
        if self.saving.is_none()
            && self.dialog.is_none()
            && let Some((name, contents)) = self.capture.as_mut().and_then(exported)
        {
            self.save_export(ctx, frame, name, contents);
        }
        if let Some(to) = self.capture.as_mut().and_then(Capture::take_stretch) {
            self.save(ctx, frame, Some(to));
        }
        if let Some(serve) = self.capture.as_mut().and_then(Capture::take_serve) {
            match serve.start(ctx) {
                Ok(served) => self.served.push(served),
                Err(why) => self.error = Some(unserved(&why)),
            }
        }
        if self.dialog.is_none()
            && self.loading.is_none()
            && (self.capture.as_mut()).is_some_and(Capture::take_module_asked)
        {
            self.pick_module(ctx, frame);
        }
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
