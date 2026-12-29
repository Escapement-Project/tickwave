//! What the recordings of one window share.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::Context;
use escapement_tickwave_decode::recipe::{Entry, Registry};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_desktop::{self as desktop, Pending, Stopped};
use escapement_tickwave_egui::Palette;

use crate::address::AddressForm;
use crate::folders::filename;
use crate::http;
use crate::jobs::{landed, start};
use crate::left::Memory;
use crate::recent::Recent;
use crate::settings::{Settings, settings_path, settings_problem};
use crate::side;

/// A module's decoders, or why it gives none.
type Loaded = Result<Vec<Entry>, String>;

pub struct Shared {
    /// The day's palette and the night's.
    pub palettes: [Palette; 2],
    /// The viewer's own settings, kept beside the face.
    pub settings: Settings,
    /// The size of the panel beside the capture.
    pub size: side::Size,
    /// The decoders any recording's tables may name: those built in, and those of the modules
    /// loaded since the window opened.
    pub registry: Arc<Registry>,
    /// A module loading, by its file's name.
    loading: Option<(String, Pending<Loaded>)>,
    /// Where a zip's deflated files are unzipped to: the user's cache folder's `tickwave`.
    pub spools: PathBuf,
    /// Open an address…'s form, while it shows.
    pub address: Option<AddressForm>,
    /// The reader chose to close without saving: the next close goes through.
    pub closing: bool,
    pub recent: Recent,
    /// Where the reader left off in the recordings opened last.
    pub left: Memory,
}

impl Shared {
    pub fn new(settings: Settings, recent: Recent, left: Memory, spools: PathBuf) -> Self {
        let shelf = settings.shelf_height.map(|h| h as f32);
        Self {
            palettes: [Palette::from(&desktop::DAY), Palette::from(&desktop::NIGHT)],
            size: side::Size::new(settings.panel_width as f32, shelf),
            settings,
            registry: Arc::new(registry()),
            loading: None,
            spools,
            address: None,
            closing: false,
            recent,
            left,
        }
    }

    /// Keeps the settings in their file; where it can't, they last until the window closes, and this
    /// says so.
    pub fn keep_settings(&self) -> Option<String> {
        let path = settings_path()?;
        let error = desktop::keep(&path, &self.settings).err()?;
        Some(settings_problem("keep", &path, &error))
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

    /// Whether a module is loading.
    pub fn loading(&self) -> bool {
        self.loading.is_some()
    }

    /// Loads the module at `path` on a worker, for `poll_module`; or says why it can't.
    pub fn load_module(&mut self, ctx: &Context, path: PathBuf) -> Option<String> {
        let name = filename(&path);
        let started = Pending::spawn(ctx, "tickwave module", move || {
            let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
            let hear = |decoder: &str, words: &str| {
                eprintln!("tickwave-viewer: {decoder} failed: {words}");
            };
            escapement_tickwave_external::load(&bytes, Arc::new(hear)).map_err(|e| e.to_string())
        });
        let started = started.map_err(|why| format!("Could not load {name}: {why}"));
        start(&mut self.loading, started.map(|result| (name, result)))
    }

    /// The decoders of a module that has loaded join the others, for each capture open and each
    /// opened after it: the module's name, and theirs, or why it gave none.
    pub fn poll_module(&mut self) -> Option<(String, Result<Vec<String>, String>)> {
        let ((name, _), loaded) = landed(&mut self.loading, |(_, loading)| loading)?;
        let loaded = loaded.unwrap_or_else(|Stopped| Err("its loader stopped".into()));
        let gave = loaded.map(|decoders| {
            let names = (decoders.iter())
                .map(|e| e.definition().name.to_string())
                .collect();
            escapement_tickwave_external::put(Arc::make_mut(&mut self.registry), decoders);
            names
        });
        Some((name, gave))
    }
}
