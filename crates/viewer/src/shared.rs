//! What the recordings of one window share.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::Context;
use escapement_tickwave_decode::recipe::{Entry, Registry};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_desktop::{self as desktop, Pending, Stopped};
use escapement_tickwave_egui::Palette;

use crate::address::AddressForm;
use crate::browser::Served;
use crate::folders::filename;
use crate::handed::Given;
use crate::http;
use crate::jobs::{landed, start};
use crate::left::{self, Left, Memory};
use crate::recent::Recent;
use crate::settings::{Settings, settings_problem};
use crate::side;
use crate::source::Item;
use crate::tabs::TabId;

/// A module's decoders, or why it gives none.
type Loaded = Result<Vec<Entry>, String>;

pub struct Shared {
    /// The day's palette and the night's.
    pub palettes: [Palette; 2],
    /// The viewer's own settings, kept beside the face, and as they were last kept.
    pub settings: Settings,
    kept: Settings,
    /// The file they are kept in; without one they last until the window closes.
    file: Option<PathBuf>,
    /// The size of the panel beside the capture.
    pub size: side::Size,
    /// The decoders any recording's tables may name: those built in, and those of the modules
    /// loaded since the window opened.
    pub registry: Arc<Registry>,
    /// A module loading: for the tab that asked, by its file's name.
    loading: Option<(TabId, String, Pending<Loaded>)>,
    /// Where a zip's deflated files are unzipped to: the user's cache folder's `tickwave`.
    pub spools: PathBuf,
    /// Open an address…'s form, while it shows.
    pub address: Option<AddressForm>,
    /// What the window asks before it closes over several tabs that would lose something.
    pub over_all: Option<String>,
    /// The reader chose to close without saving: the next close goes through.
    pub closing: bool,
    /// What tabs were asked to open, which `App::open_asked` gives a tab.
    pub asked: Vec<Asked>,
    /// The files the window has open in the browser, which stop being served as it closes.
    pub served: Vec<Served>,
    pub recent: Recent,
    /// Where the reader left off in the recordings opened last.
    pub left: Memory,
    /// What the file it's in has of a recording since a write that another's tab waited for.
    pub written: Vec<(String, Left)>,
}

/// What a tab was asked to open.
pub struct Asked {
    pub by: TabId,
    pub what: What,
}

pub enum What {
    /// A file, a folder or an address, as the command line gives one.
    Given(Given),
    /// Files, and the name of the folder or the zip they came from.
    Items(Vec<Item>, Option<String>),
}

impl Shared {
    /// `settings` are kept in the file at `file`.
    pub fn new(
        (settings, file): (Settings, Option<PathBuf>),
        recent: Recent,
        left: Memory,
        spools: PathBuf,
    ) -> Self {
        let shelf = settings.shelf_height.map(|h| h as f32);
        Self {
            palettes: [Palette::from(&desktop::DAY), Palette::from(&desktop::NIGHT)],
            size: side::Size::new(settings.panel_width as f32, shelf),
            kept: settings.clone(),
            file,
            settings,
            registry: Arc::new(registry()),
            loading: None,
            spools,
            address: None,
            over_all: None,
            closing: false,
            asked: Vec::new(),
            served: Vec::new(),
            recent,
            left,
            written: Vec::new(),
        }
    }

    /// Keeps the settings that have changed in their file; where it can't, they last until the window
    /// closes, and this says so.
    pub fn keep_settings(&mut self) -> Option<String> {
        let changed = self.settings.changed(&self.kept);
        if changed.is_empty() {
            return None;
        }
        self.kept = self.settings.clone();
        let path = self.file.as_deref()?;
        let error = desktop::keep(path, &changed).err()?;
        Some(settings_problem("keep", path, &error))
    }

    /// How the viewer reads an address: a file sent whole goes where a zip's deflated files do.
    pub fn reading(&self) -> http::Options {
        let options = http::Options {
            // The tests' servers are on this machine, whatever proxy the environment names.
            proxies: !cfg!(test),
            ..http::Options::new(self.spools.clone())
        };
        #[cfg(test)]
        let options = crate::tests::READING.with(|tuned| (tuned.borrow())(options));
        options
    }

    /// What a recording that opens takes from where the reader left off in it.
    pub fn left_off(&self) -> Option<left::From> {
        Some(left::From {
            file: self.left.file()?.to_path_buf(),
            whole: self.settings.open_as_left,
        })
    }

    /// Whether a module is loading.
    pub fn loading(&self) -> bool {
        self.loading.is_some()
    }

    /// Loads the module at `path` on a worker, for `poll_module`; or says why it can't.
    pub fn load_module(&mut self, ctx: &Context, by: TabId, path: PathBuf) -> Option<String> {
        let name = filename(&path);
        let started = Pending::spawn(ctx, "tickwave module", move || {
            let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
            let hear = |decoder: &str, words: &str| {
                eprintln!("tickwave-viewer: {decoder} failed: {words}");
            };
            escapement_tickwave_external::load(&bytes, Arc::new(hear)).map_err(|e| e.to_string())
        });
        let started = started.map_err(|why| format!("Could not load {name}: {why}"));
        start(&mut self.loading, started.map(|result| (by, name, result)))
    }

    /// The decoders of a module that has loaded join the others, for each capture open and each
    /// opened after it: the tab that asked, the module's name, and theirs, or why it gave none.
    pub fn poll_module(&mut self) -> Option<(TabId, String, Result<Vec<String>, String>)> {
        let ((by, name, _), loaded) = landed(&mut self.loading, |(_, _, loading)| loading)?;
        let loaded = loaded.unwrap_or_else(|Stopped| Err("its loader stopped".into()));
        let gave = loaded.map(|decoders| {
            let names = (decoders.iter())
                .map(|e| e.definition().name.to_string())
                .collect();
            escapement_tickwave_external::put(Arc::make_mut(&mut self.registry), decoders);
            names
        });
        Some((by, name, gave))
    }

    /// Lets go of what stopped being served; why, where the command failed.
    pub fn poll_served(&mut self) -> Option<String> {
        let mut problem = None;
        self.served.retain_mut(|served| {
            let ended = served.ended();
            if let Some(Some(why)) = &ended {
                problem = Some(unserved(why));
            }
            ended.is_none()
        });
        problem
    }
}

pub fn unserved(why: &dyn std::fmt::Display) -> String {
    format!("Could not open the recording in the browser: {why}")
}
