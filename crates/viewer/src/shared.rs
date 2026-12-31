//! What the recordings of one window share.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::Context;
use escapement_tickwave_decode::recipe::{Entry, Registry};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_desktop::{self as desktop, Pending, Stopped};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_words::tr;

use crate::address::AddressForm;
use crate::browser::Served;
use crate::examples::Examples;
use crate::folders::filename;
use crate::handed::Given;
use crate::http;
use crate::left::{self, Memory, Wrote};
use crate::recent::Recent;
use crate::settings::{Settings, unkept_settings};
use crate::source::Files;
use crate::tabs::TabId;

/// A module that is loading, and whether it came with a recording, not from the reader's list.
struct Loading {
    file: PathBuf,
    given: bool,
    result: Pending<Result<Vec<Entry>, String>>,
}

/// What came of a module: its file's name, and its decoders' or why it gave none.
pub struct Loaded {
    pub file: String,
    pub given: bool,
    pub gave: Result<Vec<String>, String>,
}

pub struct Shared {
    /// The day's palette and the night's.
    pub palettes: [Palette; 2],
    /// The viewer's own settings, kept beside the face, and as they were last kept.
    pub settings: Settings,
    kept: Settings,
    /// The file they are kept in; without one they last until the window closes.
    file: Option<PathBuf>,
    /// How tall the shelf is, where the reader set it: one for every tab.
    pub shelf: Option<f32>,
    /// The decoders any recording's tables may name: those built in, and those of the modules
    /// loaded since the window opened.
    pub registry: Arc<Registry>,
    /// The modules loaded, the last build of each file's, the latest last.
    modules: Vec<(PathBuf, Vec<Entry>)>,
    /// Those loading, in the order they join the registry in.
    loading: VecDeque<Loading>,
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
    pub examples: Examples,
    /// Where the reader left off in the recordings opened last.
    pub left: Memory,
    /// What a tab wrote there that another waited for, for it to hear.
    pub written: Vec<Wrote>,
}

/// What a tab was asked to open.
pub struct Asked {
    pub by: TabId,
    pub what: What,
}

pub enum What {
    /// A file, a folder or an address, as the command line gives one.
    Given(Box<Given>),
    Files(Files),
    /// What this names, which didn't open, and why: only to be said.
    Unopened(String, String),
}

impl Shared {
    /// `settings` are kept in the file at `file`.
    pub fn new(
        (settings, file): (Settings, Option<PathBuf>),
        recent: Recent,
        left: Memory,
        spools: PathBuf,
    ) -> Self {
        Self {
            palettes: [Palette::from(&desktop::DAY), Palette::from(&desktop::NIGHT)],
            shelf: settings.shelf_height.map(|h| h as f32),
            kept: settings.clone(),
            file,
            settings,
            registry: Arc::new(registry()),
            modules: Vec::new(),
            loading: VecDeque::new(),
            spools,
            address: None,
            over_all: None,
            closing: false,
            asked: Vec::new(),
            served: Vec::new(),
            recent,
            examples: Examples::default(),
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
        Some(unkept_settings(path, &error))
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
        !self.loading.is_empty()
    }

    /// Loads the module `file` holds on a worker, for `poll_module`, unless that build of it is loaded
    /// already; or says why it can't. `given` with a recording, or else asked for from the list.
    pub fn load_module(&mut self, ctx: &Context, file: PathBuf, given: bool) -> Option<String> {
        let (path, loaded) = (file.clone(), self.modules.clone());
        let started = Pending::spawn(ctx, "tickwave module", move || {
            let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
            let build = escapement_tickwave_external::build(&bytes);
            let same = |e: &Entry| e.definition().build.as_deref() == Some(&build);
            let mut loaded = loaded.into_iter().map(|(_, decoders)| decoders);
            if let Some(decoders) = loaded.find(|decoders| decoders.iter().any(same)) {
                return Ok(decoders);
            }
            let hear = |decoder: &str, words: &str| {
                eprintln!("tickwave-viewer: {decoder} failed: {words}");
            };
            escapement_tickwave_external::load(&bytes, Arc::new(hear)).map_err(|e| e.to_string())
        });
        match started {
            Ok(result) => {
                self.loading.push_back(Loading {
                    file,
                    given,
                    result,
                });
                None
            }
            Err(why) => Some(tr!(
                "Could not load {file}: {why}",
                file = filename(&file),
                why
            )),
        }
    }

    /// The decoders of a module that has loaded join the others, for each capture open and each
    /// opened after it.
    pub fn poll_module(&mut self) -> Option<Loaded> {
        let done = self.loading.front()?.result.poll()?;
        let Loading { file, given, .. } = self.loading.pop_front()?;
        let done = done.unwrap_or_else(|Stopped| Err("its loader stopped".into()));
        let name = filename(&file);
        let gave = done.map(|decoders| {
            let names = names(&decoders);
            self.modules.retain(|(had, _)| *had != file);
            self.modules.push((file, decoders.clone()));
            escapement_tickwave_external::put(Arc::make_mut(&mut self.registry), decoders);
            names
        });
        Some(Loaded {
            file: name,
            given,
            gave,
        })
    }

    /// The modules loaded, each by its file's name, with its decoders' names.
    pub fn modules(&self) -> impl Iterator<Item = (String, Vec<String>)> {
        (self.modules.iter()).map(|(file, decoders)| (filename(file), names(decoders)))
    }

    pub fn module_files(&self) -> impl Iterator<Item = &Path> {
        self.modules.iter().map(|(file, _)| &**file)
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

fn names(decoders: &[Entry]) -> Vec<String> {
    let name = |e: &Entry| e.definition().name.to_string();
    decoders.iter().map(name).collect()
}

pub fn unserved(why: &dyn std::fmt::Display) -> String {
    tr!("Could not open the recording in the browser: {why}", why)
}

#[cfg(test)]
mod tests {
    use escapement_tickwave_decode::Definition;

    use super::*;
    use crate::testing::modules::module;

    /// The definitions of `file`'s decoders, once it has loaded.
    fn loaded(shared: &mut Shared, file: &Path) -> Arc<Definition> {
        let ctx = Context::default();
        assert_eq!(shared.load_module(&ctx, file.into(), true), None);
        let began = std::time::Instant::now();
        while shared.loading() {
            if let Some(loaded) = shared.poll_module() {
                assert_eq!(loaded.gave, Ok(vec!["example/one-wire".into()]));
            }
            assert!(began.elapsed() < crate::testing::HANGS);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let find = shared.registry.find("example/one-wire", 1);
        Arc::clone(find.unwrap().definition())
    }

    /// A module is loaded once however often it's given, by whichever path; one built again takes its
    /// place, and it that one's as it's given again.
    #[test]
    fn a_module_loaded_already_is_not_loaded_again() {
        let dir = tempfile::tempdir().unwrap();
        let mut shared = Shared::new(
            Default::default(),
            Recent::default(),
            Memory::default(),
            dir.path().into(),
        );
        let write = |name: &str, bytes: &[u8]| {
            let file = dir.path().join(name);
            std::fs::write(&file, bytes).unwrap();
            file
        };
        let mut bytes = module("one-wire", "one_wire.wasm");
        let file = write("one_wire.wasm", &bytes);
        let first = loaded(&mut shared, &file);
        let copy = write("copy.wasm", &bytes);
        for again in [&file, &copy] {
            loaded(&mut shared, again);
            for (_, decoders) in &shared.modules {
                assert!(Arc::ptr_eq(decoders[0].definition(), &first), "{again:?}");
            }
        }
        // An empty custom section, which changes nothing it does.
        bytes.extend([0, 2, 1, b'x']);
        write("one_wire.wasm", &bytes);
        assert_ne!(loaded(&mut shared, &file).build, first.build);
        assert!(Arc::ptr_eq(&loaded(&mut shared, &copy), &first));
    }
}
