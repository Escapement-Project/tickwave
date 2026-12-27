//! What is opening: a recording or a capture read on a worker, which is shown once it has landed.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use eframe::egui::Context;
use escapement_tickwave_desktop::Pending;

use crate::capture::Capture;
use crate::convert;
use crate::explain::Failure;
use crate::http::{self, is_address};
use crate::leaving::Unsaved;
use crate::left;
use crate::navigation::OpenAt;
use crate::source::{Hand, Source};

pub struct Opening {
    /// As the toolbar names it.
    pub name: String,
    /// The local file it is, which Repair a copy… repairs where it is cut off.
    pub file: Option<PathBuf>,
    /// Read by its address: it can take a while, and Stop stops it.
    pub address: bool,
    pub replace_annotations: bool,
    /// What wasn't saved as it began, which the reader was asked about then.
    pub unsaved: Unsaved,
    /// When it began, in input time.
    pub began: f64,
    pub received: Arc<Received>,
    /// A capture converting as it opens: how far it has got, stopped when the open is put away.
    pub converting: Option<convert::Converting>,
    /// The shown capture converted again to add a channel, with the notes and decoders on it as
    /// that began.
    pub again: Option<Option<String>>,
    /// What the list of recent ones has it by, where it has it.
    pub place: Option<String>,
    pub result: Pending<Result<Capture, Failure>>,
}

/// What has come of a file a server sends whole, and the size it states (`u64::MAX` where it
/// states none).
pub struct Received {
    pub got: AtomicU64,
    pub of: AtomicU64,
}

/// The recording `source` holds, with the sidecar `hand`, opened as the file `left` has it, where it
/// does, and at `target`; one still being written, followed, its copy in `spools`.
pub fn open_at(
    ctx: &Context,
    source: Source,
    hand: Option<Hand>,
    left: Option<PathBuf>,
    target: OpenAt,
    spools: &Path,
) -> Result<Capture, Failure> {
    Capture::open_or_follow(ctx, source, hand, spools).map(|mut capture| {
        let left = left.zip(capture.leaving());
        if let Some(left) = left.and_then(|(file, open)| left::open(&file, &open.id)) {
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
