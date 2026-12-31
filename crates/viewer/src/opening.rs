//! What is opening: a recording or a capture read on a worker, which is shown once it has landed.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use eframe::egui::Context;
use escapement_tickwave_desktop::Pending;
use escapement_tickwave_egui::view::readouts::format_bytes;
use escapement_tickwave_words::{of, tr};

use crate::capture::{Capture, Reworking, STALL, STILL_LOADING};
use crate::convert::Converting;
use crate::explain::Failure;
use crate::http::{self, is_address};
use crate::leaving::Unsaved;
use crate::left;
use crate::navigation::OpenAt;
use crate::recent;
use crate::source::{Hand, Source};

/// What an open is of.
#[derive(Default)]
pub struct Opens {
    /// As the row of tabs names it.
    pub name: String,
    /// The local file it is, which Repair a copy repairs where it is cut off.
    pub file: Option<PathBuf>,
    /// What the list of recent ones has it by, where it has it.
    pub place: Option<String>,
    /// Read by its address: it can take a while, and Stop stops it.
    pub address: bool,
    /// The capture shown, with another sidecar.
    pub over: bool,
    /// The reader wasn't asked about what it takes the place of, and is once it has opened.
    pub unasked: bool,
    /// A capture converting as it opens: how far it has got, stopped when the open is put away.
    pub converting: Option<Converting>,
    /// The shown capture converted again to add a channel, with the notes and decoders on it as
    /// that began.
    pub again: Option<Option<String>>,
    /// That, or the merge made again, unasked: the reader goes on meanwhile, and what they change stays.
    pub goes_on: bool,
    /// The recording shown with other channels worked out from its own.
    pub rework: Option<Reworking>,
    /// The one left of the merge shown, whose list it goes on with: the channels that were worked out
    /// on it, as `Shaping::added_as` gave them.
    pub left: Option<Vec<(String, Option<String>)>>,
}

impl Opens {
    /// Whether it is what is shown, made anew as the reader asked: what makes it takes nothing more
    /// meanwhile.
    pub fn remakes(&self) -> bool {
        self.again.is_some() && !self.goes_on || self.rework.is_some()
    }

    /// The recording `source` holds, as it is.
    pub fn of(source: &Source) -> Self {
        Self {
            name: source.name(),
            file: source.file().map(Path::to_path_buf),
            place: source.read_from().and_then(recent::file),
            ..Self::default()
        }
    }
}

/// An open under way.
pub struct Opening {
    pub what: Opens,
    /// What wasn't saved as it began, which the reader was asked about then.
    pub unsaved: Unsaved,
    /// When it began, in input time.
    pub began: f64,
    pub received: Arc<Received>,
    pub result: Pending<Result<Capture, Failure>>,
}

impl Opening {
    /// Starts `job`, which opens `what`, on a worker; or says why it can't.
    pub fn start(
        ctx: &Context,
        what: Opens,
        unsaved: Unsaved,
        job: impl FnOnce(&Context, &AtomicBool, &Received) -> Result<Capture, Failure> + Send + 'static,
    ) -> Result<Self, String> {
        let received = Arc::new(Received {
            got: AtomicU64::new(0),
            of: AtomicU64::new(u64::MAX),
        });
        let (worker_received, worker_ctx) = (Arc::clone(&received), ctx.clone());
        let started = Pending::cancellable(ctx, "tickwave open", move |stop| {
            job(&worker_ctx, stop, &worker_received)
        });
        let result =
            started.map_err(|why| tr!("Could not open {name}: {why}", name = what.name, why))?;
        Ok(Self {
            what,
            unsaved,
            began: ctx.input(|i| i.time),
            received,
            result,
        })
    }

    /// How far it has got, at input time `now`.
    pub fn line(&self, now: f64) -> String {
        if let Some(converting) = &self.what.converting {
            return converting.0.line();
        }
        let got = self.received.got.load(Ordering::Relaxed);
        let size = self.received.of.load(Ordering::Relaxed);
        let name = &self.what.name;
        match (got, size) {
            (0, _) if now - self.began >= STALL => of(STILL_LOADING).into(),
            (0, _) => tr!("Opening {name}", name),
            (got, u64::MAX) => tr!("Opening {name}: {size}", name, size = format_bytes(got)),
            (got, size) => tr!(
                "Opening {name}: {got} of {size}",
                name,
                got = format_bytes(got),
                size = format_bytes(size)
            ),
        }
    }
}

/// What has come of a file a server sends whole, and the size it states (`u64::MAX` where it
/// states none).
pub struct Received {
    pub got: AtomicU64,
    pub of: AtomicU64,
}

impl Received {
    pub fn hear(&self, got: u64, of: Option<u64>) {
        self.got.store(got, Ordering::Relaxed);
        self.of.store(of.unwrap_or(u64::MAX), Ordering::Relaxed);
    }
}

/// The recording `source` holds, with the sidecar `hand`, opened as the file `left` has it, where it
/// does, and at `target`; one still being written, followed, its copy in `spools`.
pub fn open_at(
    ctx: &Context,
    source: Source,
    hand: Option<Hand>,
    left: Option<left::From>,
    target: OpenAt,
    spools: &Path,
) -> Result<Capture, Failure> {
    Capture::open_or_follow(ctx, source, hand, spools).map(|mut capture| {
        let left = left.zip(capture.leaving());
        if let Some(left) = left.and_then(|(from, open)| from.open(&open.id)) {
            capture.open_as(ctx, left);
        }
        capture.open_at(target);
        capture
    })
}

/// The sidecar `given` names, an address or a path, as a capture opens with it. One by its
/// address that can't be read is said why in the Open page's words, and the recording opens
/// without it.
pub fn sidecar_at(given: &str, options: &http::Options) -> Hand {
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

/// Whether a capture that finished opening takes the shown one's place. One read `over` the
/// shown capture with a sidecar Open annotations chose doesn't where the sidecar has problems:
/// the shown capture keeps its annotations and lists them (`Capture::refuse_sidecar`).
pub fn takes_place(shown: Option<&mut Capture>, opened: &mut Capture, over: bool) -> bool {
    !(over && shown.is_some_and(|shown| shown.refuse_sidecar(opened)))
}
