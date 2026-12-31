//! A capture converted as it opens, as the Open page converts one at once: described, then every
//! channel it offers taken under its own name with the converter's defaults, and written into a
//! spool file on a worker with each pass's progress. Cancel stops the pass at its next run of
//! items, and the spool goes with the worker's end. A capture added to a merge is converted the
//! same way.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use eframe::egui;
use escapement_tickwave_egui::view::readouts::format_bytes;
use escapement_tickwave_format::header::Header;
use escapement_tickwave_import::capture::{Capture as Captured, Described};
use escapement_tickwave_import::convert::{self, Found, Pass, Settings, Step};
use escapement_tickwave_import::derive::Derive;
use escapement_tickwave_import::sigrok::Skipped;
use escapement_tickwave_words::tr;
use tempfile::NamedTempFile;

use crate::capture_words::{capture_name, failed, left_out, no_channels, pass_count, pass_label};
use crate::files::{CaptureFiles, Kind};
use crate::http::{Http, HttpError};
use crate::source::{self, Item, Source};
use crate::spool;

/// How far a conversion has got, and the flag Cancel sets.
pub struct Progress {
    ctx: egui::Context,
    stop: Arc<AtomicBool>,
    /// What it reads is being fetched, before its first pass.
    download: Mutex<Option<Download>>,
    /// The pass under way, in words, once one has started.
    pass: Mutex<Option<String>>,
    /// The passes are a merge's, whose Encode says "Merging".
    merging: AtomicBool,
    taken: Arc<AtomicU64>,
    total: AtomicU64,
}

/// How much of a recording at an address is on this computer, in bytes.
#[derive(Clone)]
pub struct Download {
    pub name: String,
    pub got: u64,
    pub size: u64,
}

impl Download {
    pub fn count(&self) -> String {
        tr!(
            "{n} of {all}",
            n = format_bytes(self.got),
            all = format_bytes(self.size)
        )
    }
}

impl Progress {
    pub fn new(ctx: &egui::Context) -> Arc<Self> {
        Arc::new(Self {
            ctx: ctx.clone(),
            stop: Arc::new(AtomicBool::new(false)),
            download: Mutex::new(None),
            pass: Mutex::new(None),
            merging: AtomicBool::new(false),
            taken: Arc::new(AtomicU64::new(0)),
            total: AtomicU64::new(0),
        })
    }

    /// The passes from here on are a merge's.
    pub fn merging(&self) {
        self.merging.store(true, Ordering::Relaxed);
    }

    /// Has all of the recording that `http` reads on this computer.
    pub fn download(&self, http: &Http) -> Result<(), HttpError> {
        let mut hears = |got, size| {
            let name = http.name().to_owned();
            let now = Download { name, got, size };
            *self.download.lock().unwrap_or_else(|e| e.into_inner()) = Some(now);
            self.ctx.request_repaint();
        };
        http.fetch_whole(&self.stop, &mut hears)?;
        *self.download.lock().unwrap_or_else(|e| e.into_inner()) = None;
        Ok(())
    }

    pub fn downloads(&self) -> Option<Download> {
        (self.download.lock().unwrap_or_else(|e| e.into_inner())).clone()
    }

    /// Stops the conversion at the pass's next run of items.
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn cancelled(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// What is said of it: the pass under way and, once it has taken items, how many of
    /// how many; "Starting" before the first pass.
    pub fn line(&self) -> String {
        if let Some(download) = self.downloads() {
            return tr!(
                "Downloading {name}: {count}",
                name = download.name,
                count = download.count()
            );
        }
        let pass = self.pass.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let taken = self.taken.load(Ordering::Relaxed);
        match pass {
            None => tr!("Starting").into(),
            Some(pass) if taken == 0 => pass,
            Some(pass) => {
                let total = self.total.load(Ordering::Relaxed);
                format!("{pass} {}", pass_count(taken, total))
            }
        }
    }
}

impl convert::Progress for Progress {
    fn start(&self, pass: Pass<'_>, total: u64) -> Step {
        let merging = self.merging.load(Ordering::Relaxed);
        *self.pass.lock().unwrap_or_else(|e| e.into_inner()) = Some(pass_label(pass, merging));
        self.total.store(total, Ordering::Relaxed);
        self.taken.store(0, Ordering::Relaxed);
        self.ctx.request_repaint();
        #[cfg(test)]
        crate::testing::pass_gate(&self.ctx);
        let (taken, ctx) = (Arc::clone(&self.taken), self.ctx.clone());
        Arc::new(move |n| {
            taken.fetch_add(n, Ordering::Relaxed);
            ctx.request_repaint();
        })
    }

    fn stop(&self) -> Option<Arc<AtomicBool>> {
        Some(Arc::clone(&self.stop))
    }
}

/// Stops the conversion it holds when it is dropped: with the open it belongs to, put away by
/// Cancel or by another open.
pub struct Converting(pub Arc<Progress>);

impl Drop for Converting {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

/// The capture a recording was converted from, kept for Save to convert again: its reader, and
/// the files it reads.
pub struct Origin {
    pub captured: Captured,
    /// Its files. A zip's deflated file is the spool file `captured` maps, which goes with the last
    /// item holding it.
    pub files: Vec<Item>,
}

/// What a capture is converted again with for its list to have a channel worked out from its own:
/// every such channel, and the units typed, by the channels' names in the capture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Adding {
    pub units: Vec<(String, String)>,
    pub derived: Vec<Derive>,
}

/// What a capture's first conversion gives its list.
#[derive(Clone)]
pub struct First {
    pub kind: Kind,
    /// The capture as the list's heading names it.
    pub name: String,
    /// The recording's name, `<stem>.tickwave`.
    pub recording: String,
    pub described: Described,
    /// Each analog channel's codes, the recording's size and the seconds the conversion took.
    pub found: (Found, u64, f64),
    pub origin: Arc<Origin>,
    /// The recording's header.
    pub header: Arc<Header>,
    /// The channels it worked out from the capture's, with the units typed for those.
    pub added: Adding,
}

/// Why a capture wasn't converted, which the Open page and Add each say in their words.
pub enum Unconverted {
    /// Its reader refused it, saying why.
    Unread(String),
    /// It offers no channel tickwave can take: what its reader left out, and why.
    Empty(Vec<(String, String)>),
    /// The conversion failed or was stopped, saying why.
    Failed(String),
}

impl Unconverted {
    /// Why, of the capture `name`; `unread` words what its reader said.
    pub fn words(self, name: &str, unread: impl FnOnce(&str) -> String) -> String {
        match self {
            Self::Unread(why) => unread(&why),
            Self::Empty(skipped) => {
                let words = [no_channels(name), left_out(&skipped)];
                words.join(" ").trim_end().to_owned()
            }
            Self::Failed(why) => failed(&why, false),
        }
    }
}

/// The capture `chosen` names among `items`, converted into a spool file in `spools`: the
/// recording's source, and what the capture offered and its conversion found. `cancelled` is the
/// open's own flag, which Cancel sets too.
pub fn convert(
    chosen: &CaptureFiles,
    items: &[Item],
    beside: Vec<(String, String)>,
    spools: &Path,
    progress: &Progress,
    cancelled: &AtomicBool,
) -> Result<(Source, First), Unconverted> {
    let files: Vec<&Item> = chosen.files.iter().map(|&i| &items[i]).collect();
    let first = files.first().map_or("", |f| f.name.as_str());
    let Some(lead) = files.first() else {
        return Err(Unconverted::Empty(Vec::new()));
    };
    let unread = |why: &dyn std::fmt::Display| Unconverted::Unread(why.to_string());
    let mut inputs = Vec::with_capacity(files.len());
    for file in &files {
        inputs.push(file.input().map_err(|e| unread(&e))?);
    }
    let captured = match chosen.kind {
        Kind::Saleae => Captured::Saleae(inputs),
        Kind::Sigrok | Kind::Vcd | Kind::Csv => {
            let (_, input) = inputs.swap_remove(0);
            let name = first.to_owned();
            match chosen.kind {
                Kind::Sigrok => Captured::Sigrok { name, input },
                Kind::Vcd => Captured::Vcd { name, input },
                _ => Captured::Csv { name, input },
            }
        }
    };
    let mut described = captured.describe().map_err(|e| unread(&e))?;
    let beside = beside.into_iter();
    (described.skipped).extend(beside.map(|(name, reason)| Skipped { name, reason }));
    if described.channels.is_empty() {
        let skipped = (described.skipped.iter())
            .map(|s| (s.name.clone(), s.reason.clone()))
            .collect();
        return Err(Unconverted::Empty(skipped));
    }
    if cancelled.load(Ordering::Relaxed) {
        return Err(Unconverted::Failed("the conversion was stopped".into()));
    }
    let channels = described.as_named();
    let recording = format!("{}.tickwave", chosen.stem);
    let (spool, found, header) =
        write(&captured, &channels, &Settings::default(), spools, progress)
            .map_err(Unconverted::Failed)?;
    let converted_source = source::Converted {
        spool,
        name: recording.clone(),
        beside: lead.beside(chosen.kind == Kind::Saleae),
    };
    let first = First {
        kind: chosen.kind,
        name: capture_name(chosen.kind, &chosen.stem, first),
        recording,
        described,
        found,
        origin: Arc::new(Origin {
            captured,
            files: items.to_vec(),
        }),
        header: Arc::new(header),
        added: Adding::default(),
    };
    Ok((Source::Converted(Arc::new(converted_source)), first))
}

/// The capture `first` was converted from, converted again into a spool file in `spools` with the
/// channels `first.added` works out: the recording's source, whose name stands in the folder
/// `beside`, and what this conversion found.
pub fn again(
    mut first: First,
    beside: PathBuf,
    spools: &Path,
    progress: &Progress,
) -> Result<(Source, First), String> {
    let channels = first.described.as_named();
    let settings = Settings {
        units: first.added.units.clone(),
        derived: first.added.derived.clone(),
        ..Settings::default()
    };
    let captured = &first.origin.captured;
    let (spool, found, header) = write(captured, &channels, &settings, spools, progress)?;
    (first.found, first.header) = (found, Arc::new(header));
    let source = Source::Converted(Arc::new(source::Converted {
        spool,
        name: first.recording.clone(),
        beside,
    }));
    Ok((source, first))
}

/// `captured`'s `channels` converted with `settings` into a spool file in `spools`: the file; each
/// analog channel's codes, the recording's size and the seconds it took; and the recording's
/// header. Or why not.
#[expect(clippy::type_complexity)]
fn write(
    captured: &Captured,
    channels: &[(String, String)],
    settings: &Settings,
    spools: &Path,
    progress: &Progress,
) -> Result<(NamedTempFile, (Found, u64, f64), Header), String> {
    let mut spool = spool::create(spools).map_err(|e| e.to_string())?;
    let started = Instant::now();
    let converted = captured
        .convert(channels, None, settings, progress, spool.as_file_mut())
        .map_err(|e| e.to_string())?;
    let seconds = started.elapsed().as_secs_f64();
    let size = (spool.as_file().metadata()).map_or(0, |m| m.len());
    Ok((spool, (converted.codes, size, seconds), converted.header))
}

#[cfg(test)]
mod tests {
    use escapement_tickwave_import::convert::{Pass, Progress as _};

    use super::Progress;

    /// "Starting", then each pass in the Open page's words, with how far it
    /// has got once it has taken items, counted afresh for each pass.
    #[test]
    fn the_line_says_each_pass_and_how_far_it_has_got() {
        let progress = Progress::new(&eframe::egui::Context::default());
        assert_eq!(progress.line(), "Starting");
        let step = progress.start(Pass::Codes("VTREF"), 50_000);
        assert_eq!(progress.line(), "Looking for exact codes in VTREF");
        step(12_000);
        step(345);
        assert_eq!(
            progress.line(),
            "Looking for exact codes in VTREF 12,345 of 50,000"
        );
        let step = progress.start(Pass::Encode, 3);
        assert_eq!(progress.line(), "Encoding");
        step(1);
        assert_eq!(progress.line(), "Encoding 1 of 3");
        assert!(
            progress
                .stop()
                .is_some_and(|s| !s.load(std::sync::atomic::Ordering::Relaxed))
        );
        progress.cancel();
        assert!(
            progress
                .stop()
                .is_some_and(|s| s.load(std::sync::atomic::Ordering::Relaxed))
        );
    }
}
