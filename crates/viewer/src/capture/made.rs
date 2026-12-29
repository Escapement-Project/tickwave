//! The captures the viewer makes itself, opened: one converted as it opens, one converted again to
//! add a channel, a merge's preview, and the one a merge's Remove leaves alone. Each reads where
//! its channels' data lies, so it belongs off the frame.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use eframe::egui;
use escapement_tickwave_egui::view::format::model::Ratio;
use escapement_tickwave_format::header::Header;

use super::Capture;
use crate::capture_list::TableFields;
use crate::capture_words::{capture_name, failed, unread};
use crate::convert::{self, First, Progress};
use crate::explain::Failure;
use crate::files::{CaptureFiles, beside_capture};
use crate::merge::{self, Input};
use crate::save::Carrying;
use crate::sidecar::Sidecar;
use crate::source::{Hand, Item, Source};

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
