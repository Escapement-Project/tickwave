//! The captures the viewer makes itself, opened: one converted as it opens, one converted again to
//! add a channel, a merge's preview, and the one a merge's Remove leaves alone.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use eframe::egui;
use escapement_tickwave_format::header::Header;
use escapement_tickwave_import::convert::Settings;
use escapement_tickwave_import::merge as merger;

use super::Capture;
use crate::capture_list::TableFields;
use crate::capture_words::{
    added_unopened, capture_name, failed, left_out, no_channels, not_added, not_merged, unread,
    unread_to_add,
};
use crate::convert::{First, Progress, Unconverted, convert, write};
use crate::explain::Failure;
use crate::files::{CaptureFiles, beside_capture, sidecar};
use crate::merge::{Adding, Input, Merging, PREVIEW_LEVEL, channels, stem_of};
use crate::save::Carrying;
use crate::sidecar::Sidecar;
use crate::source::{self, Hand, Item, Source};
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
    let name = capture_name(chosen.kind, &chosen.stem, first);
    let names: Vec<String> = items.iter().map(|i| i.name.clone()).collect();
    let beside = beside_capture(&names);
    let message = match convert(chosen, items, beside, spools, progress, cancelled) {
        Ok((source, first)) => {
            let mut capture = Capture::open_source(ctx, source, None)?;
            capture.start_shaping(first);
            return Ok(capture);
        }
        Err(Unconverted::Unread(why)) => unread(chosen.kind, first, &why),
        Err(Unconverted::Empty(skipped)) => {
            let words = [no_channels(&name), left_out(&skipped)];
            words.join(" ").trim_end().to_owned()
        }
        Err(Unconverted::Failed(why)) => failed(&why, false),
    };
    Err(Failure::Other { message })
}

/// A capture converted again to add a channel worked out from its own.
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
    let Again {
        mut first,
        beside,
        carrying,
    } = again;
    let channels = first.described.as_named();
    let settings = Settings {
        units: first.added.units.clone(),
        derived: first.added.derived.clone(),
        ..Settings::default()
    };
    let (spool, found, header) = write(
        &first.origin.captured,
        &channels,
        &settings,
        spools,
        progress,
    )
    .map_err(|why| Failure::Other {
        message: failed(&why, false),
    })?;
    (first.found, first.header) = (found, Arc::new(header));
    let source = Source::Converted(Arc::new(source::Converted {
        spool,
        name: first.recording.clone(),
        beside,
    }));
    reopened(ctx, source, first, carrying)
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

/// What `adding` merges, merged into a spool file in `spools` and opened, with the recordings it
/// merged; or why not, in the Open page's words. `cancelled` is the open's own flag, which Cancel
/// sets too.
pub fn merged(
    ctx: &egui::Context,
    adding: Adding,
    spools: &Path,
    progress: &Progress,
    cancelled: &AtomicBool,
) -> Result<Capture, Failure> {
    let say = |message: String| Failure::Other { message };
    let name = adding.name();
    let Adding {
        mut inputs,
        recordings,
        capture,
        items,
        fields,
    } = adding;
    for (r, sidecar) in &recordings {
        let item = &items[*r];
        let Some(source) = item.source() else {
            continue;
        };
        let jsonl: Vec<&Item> = sidecar.iter().skip(1).map(|&j| &items[j]).collect();
        let hand = (sidecar.first()).and_then(|&h| source::hand(&items[h], &jsonl, &source.path()));
        let input = Input::named(&item.name, stem_of(&item.name), source, hand, &inputs);
        inputs.push(input);
    }
    // A recording that won't read isn't added, nor is the capture converted.
    let mut read = Vec::with_capacity(inputs.len() + 1);
    for input in &mut inputs {
        read.push((input.check()).map_err(|e| say(not_added(&e.to_string())))?);
    }
    if let Some(chosen) = capture {
        let first = chosen.files.first().map_or("", |&i| items[i].name.as_str());
        let captured = capture_name(chosen.kind, &chosen.stem, first);
        // A sidecar among the files goes with a recording there, not with the capture.
        let names = items.iter().map(|i| &i.name).filter(|n| !sidecar(n));
        let beside = beside_capture(&names.cloned().collect::<Vec<_>>());
        let converted = convert(&chosen, &items, beside, spools, progress, cancelled);
        let (source, first) = converted.map_err(|why| {
            say(match why {
                Unconverted::Unread(why) => unread_to_add(&captured, &why),
                Unconverted::Empty(skipped) => {
                    let words = [no_channels(&captured), left_out(&skipped)];
                    words.join(" ").trim_end().to_owned()
                }
                Unconverted::Failed(why) => failed(&why, false),
            })
        })?;
        let mut input = Input::named(&captured, chosen.stem, source, None, &inputs);
        input.capture = Some(first);
        let checked = input.check();
        read.push(checked.map_err(|e| say(added_unopened(&captured, &e.to_string())))?);
        inputs.push(input);
    }
    let settings = merger::Settings {
        level: PREVIEW_LEVEL,
        stem: name.clone(),
        ..merger::Settings::default()
    };
    let open = || inputs.iter().map(Input::read).collect();
    let mut spool = spool::create(spools).map_err(|e| say(failed(&e.to_string(), true)))?;
    progress.merging();
    let merged = merger::merge(&open, &settings, progress, spool.as_file_mut())
        .map_err(|e| say(not_merged(&e.to_string())))?;
    let beside = (inputs.first())
        .and_then(|i| i.source.path().parent().map(Path::to_path_buf))
        .unwrap_or_default();
    let spooled = source::Converted {
        spool,
        name: format!("{name}.tickwave"),
        beside,
    };
    let mut capture = Capture::open_source(ctx, Source::Converted(Arc::new(spooled)), None)?;
    let channels = channels(&read, &merged.header);
    capture.start_merging(Merging { inputs, channels }, fields);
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
    let mut capture = Capture::open_source(ctx, input.source, None)?;
    capture.start_shaping(first);
    if let Some(mut fields) = fields {
        fields.add(&input.added);
        capture.restore_fields(fields);
    }
    Ok(capture)
}
