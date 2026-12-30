//! The captures the viewer makes itself, opened: one converted as it opens, one converted again to
//! add a channel, a recording with other channels worked out from its own, a merge's preview, and the
//! one a merge's Remove leaves alone. Each reads where its channels' data lies, so it belongs off the
//! frame.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use eframe::egui;
use escapement_tickwave_egui::view::format::model::Ratio;
use escapement_tickwave_format::header::{ContentId, Header};
use escapement_tickwave_import::merge::{
    self as import,
    worked::{Change, worked},
};

use super::Capture;
use crate::capture_list::TableFields;
use crate::capture_words::{capture_name, failed, unread};
use crate::convert::{self, First, Progress};
use crate::explain::Failure;
use crate::files::{CaptureFiles, beside_capture};
use crate::merge::{self, Input, stem_of};
use crate::save::Carrying;
use crate::sidecar::Sidecar;
use crate::source::{Converted, Hand, Item, Source};
use crate::spool;

/// The capture `chosen` names among `items`, converted into a spool file in `spools` and opened,
/// with what it offered and what its conversion found; or why not, in the Open page's words.
/// `cancelled` is the open's own flag, which Cancel sets too.
pub fn converted(
    ctx: &egui::Context,
    chosen: &CaptureFiles,
    items: &[Item],
    spools: &Path,
    progress: &Progress,
    cancelled: &AtomicBool,
) -> Result<Capture, Failure> {
    let first = chosen.files.first().map_or("", |&i| items[i].name.as_str());
    let names: Vec<String> = items.iter().map(|i| i.name.clone()).collect();
    let beside = beside_capture(&names);
    let (source, given) = convert::convert(chosen, items, beside, spools, progress, cancelled)
        .map_err(|why| {
            let name = capture_name(chosen.kind, &chosen.stem, first);
            let message = why.words(&name, |why| unread(chosen.kind, first, why));
            Failure::Other { message }
        })?;
    shaped(ctx, source, given)
}

/// The recording `source`, converted from the capture `first` describes, opened to be shaped.
fn shaped(ctx: &egui::Context, source: Source, first: First) -> Result<Capture, Failure> {
    let mut capture = Capture::open_source(ctx, source, None)?;
    capture.start_shaping(first);
    Ok(capture)
}

/// A capture to convert again, to add a channel worked out from its own.
pub struct Again {
    pub first: First,
    /// The folder the capture is in.
    pub beside: PathBuf,
    /// The notes and decoders on it, held to the recording they were made on.
    pub carrying: Option<Carrying>,
}

/// `again` converted into a spool file in `spools` and opened, with its notes and decoders, whose
/// recording it now is.
pub fn again(
    ctx: &egui::Context,
    again: Again,
    spools: &Path,
    progress: &Progress,
) -> Result<Capture, Failure> {
    let (source, first) =
        convert::again(again.first, again.beside, spools, progress).map_err(|why| {
            Failure::Other {
                message: failed(&why, false),
            }
        })?;
    reopened(ctx, source, first, again.carrying)
}

/// `first`'s recording `source` opened to be shaped, with the notes and decoders `carrying`.
pub fn reopened(
    ctx: &egui::Context,
    source: Source,
    first: First,
    carrying: Option<Carrying>,
) -> Result<Capture, Failure> {
    let id = |h: &Header| h.content_id.to_string();
    let hand = carrying.map(|c| {
        Hand::Read(Arc::new(Sidecar {
            path: source.path(),
            hand: c.hand.replace(&id(&c.header), &id(&first.header)),
            files: Vec::new(),
        }))
    });
    let mut capture = Capture::open_source(ctx, source, hand)?;
    capture.start_shaping(first);
    Ok(capture)
}

/// The recording `source` holds, which is still the one of content id `id`, as import reads it: one at
/// an address once all of it is here.
pub fn read(source: &Source, id: ContentId, progress: &Progress) -> Result<import::Input, String> {
    let name = source.name();
    if let Source::Url(http) = source {
        let came = progress.download(http);
        came.map_err(|e| Failure::of_http(&e).words())?;
    }
    let bytes = source.input().map_err(|e| format!("{name}: {e}"))?;
    let input = import::Input::read(bytes, stem_of(&name));
    let input = input.map_err(|e| e.to_string())?;
    match input.content_id() == id {
        true => Ok(input),
        false => Err(format!("{name} changed on disk. Open it again first.")),
    }
}

/// A recording to make anew.
pub struct Remade {
    pub source: Source,
    pub id: ContentId,
    pub change: Change,
    /// What gives the files of its sidecar, None for none.
    pub files: Box<dyn FnOnce() -> Files + Send>,
}

pub type Files = Result<Option<BTreeMap<String, String>>, String>;

/// `remade` made into a spool file in `spools` and opened, under the name of what it was made from.
pub fn reworked(
    ctx: &egui::Context,
    remade: Remade,
    spools: &Path,
    progress: &Progress,
) -> Result<Capture, Failure> {
    let other = |message: String| Failure::Other { message };
    let Remade {
        source,
        id,
        change,
        files,
    } = remade;
    let name = source.name();
    let mut input = read(&source, id, progress).map_err(other)?;
    input.bundled = files().map_err(other)?;
    let mut spool = spool::create(spools).map_err(|e| other(e.to_string()))?;
    let made = worked(input, &change, &name, progress, spool.as_file_mut());
    made.map_err(|e| other(e.to_string()))?;
    let beside = source.path().parent().map(Path::to_owned);
    let converted = Converted {
        spool,
        name,
        beside: beside.unwrap_or_default(),
    };
    Capture::open_source(ctx, Source::Converted(Arc::new(converted)), None)
}

/// What `adding` merges, merged into a spool file in `spools` and opened, its list with `fields` as
/// they were, each recording stretched as those have it held; or why not, in the Open page's words.
/// `cancelled` is the open's own flag, which Cancel sets too.
pub fn merged(
    ctx: &egui::Context,
    mut adding: merge::Adding,
    fields: Option<TableFields>,
    spools: &Path,
    progress: &Progress,
    cancelled: &AtomicBool,
) -> Result<Capture, Failure> {
    for input in &mut adding.inputs {
        let stretch = fields.as_ref().map(|f| f.stretch(&input.name));
        input.stretch = stretch.unwrap_or(Ratio::ONE);
    }
    let (source, merging) = merge::add(adding, spools, progress, cancelled)
        .map_err(|message| Failure::Other { message })?;
    let mut capture = Capture::open_source(ctx, source, None)?;
    capture.start_merging(merging, fields);
    Ok(capture)
}

/// The recording `input` alone, as Remove leaves it: a capture shaped again from its first
/// conversion with the list's `fields`, or a recording opened with its sidecar; or why not.
pub fn alone(
    ctx: &egui::Context,
    input: Input,
    fields: Option<TableFields>,
) -> Result<Capture, Failure> {
    let Some(first) = input.capture else {
        return Capture::open_source(ctx, input.source, input.hand);
    };
    let mut capture = shaped(ctx, input.source, first)?;
    if let Some(mut fields) = fields {
        fields.add(&input.added);
        capture.restore_fields(fields);
    }
    Ok(capture)
}
