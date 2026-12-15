//! Recordings merged as the reader adds them, as the Open page's Add merges them: the recording
//! shown, or the merge shown, then each recording added in the set's order, then a capture added,
//! converted whole first. Each is named in the merge as the page names it, and they are merged on
//! one time axis into a spool file on a worker with each pass's progress, at zstd level 1 with no
//! annotations, copying blocks where they can be copied; then opened from there. Cancel stops the
//! merge at its next channel or run of items, and the spool goes with the worker's end.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use eframe::egui;
use escapement_tickwave_import::merge;

use crate::capture::Capture;
use crate::capture_words::{
    added_unopened, capture_name, failed, input_name, merged_name, no_channels, not_added,
    not_merged, unread_to_add,
};
use crate::convert::{self, Progress, Unconverted};
use crate::explain::Failure;
use crate::files::CaptureFiles;
use crate::source::{self, Item, Source};
use crate::spool;

/// The preview's zstd level: its encoding barely moves a merge's cost, and Save writes at the
/// level the list gives.
const PREVIEW_LEVEL: i32 = 1;

/// A recording a merge takes.
#[derive(Clone, Debug)]
pub struct Input {
    /// Its name in the merge: its file's, or `name (2)` where another has that.
    pub name: String,
    /// Its file's name without .tickwave, which names a clashing channel apart.
    pub stem: String,
    pub source: Source,
}

impl Input {
    /// The recording `source` holds, named `name` and, where another of `inputs` has that,
    /// `name (2)` and on.
    pub fn named(name: &str, stem: String, source: Source, inputs: &[Input]) -> Self {
        let names: Vec<&str> = inputs.iter().map(|i| i.name.as_str()).collect();
        Self {
            name: input_name(name, &names),
            stem,
            source,
        }
    }

    /// The recording, as the merge reads it, with no annotations.
    fn read(&self) -> Result<merge::Input, merge::Error> {
        let bytes = (self.source.input()).map_err(|e| merge::Error::Io(self.name.clone(), e))?;
        let mut input = merge::Input::read(bytes, self.stem.clone())?;
        input.bundled = None;
        Ok(input)
    }
}

/// A recording's file name without .tickwave, in any case.
pub fn stem_of(name: &str) -> String {
    let end = ".tickwave";
    match name.to_ascii_lowercase().ends_with(end) {
        // The end is ASCII, so it is as many bytes in `name` as in its lower case.
        true => name[..name.len() - end.len()].to_owned(),
        false => name.to_owned(),
    }
}

/// The recordings a merge shown merged, in order.
pub struct Merging {
    pub inputs: Vec<Input>,
}

/// What an Add merges: the recordings merged so far, or the one shown; then the recordings added,
/// by their places in `items`, in the set's order; then the capture added, where there is one.
pub struct Adding {
    pub inputs: Vec<Input>,
    pub recordings: Vec<usize>,
    pub capture: Option<CaptureFiles>,
    pub items: Vec<Item>,
}

impl Adding {
    /// The merged recording's name, without .tickwave.
    pub fn name(&self) -> String {
        let added = (self.recordings.iter()).map(|&r| stem_of(&self.items[r].name));
        let capture = self.capture.iter().map(|c| c.stem.clone());
        let stems: Vec<String> = (self.inputs.iter().map(|i| i.stem.clone()))
            .chain(added)
            .chain(capture)
            .collect();
        merged_name(&stems)
    }
}

/// What `adding` merges, merged into a spool file in `spools` and opened, with the recordings it
/// merged; or why not, in the Open page's words. `cancelled` is the open's own flag, which Cancel
/// sets too.
pub fn add(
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
    } = adding;
    for &r in &recordings {
        let item = &items[r];
        if let Some(source) = item.source() {
            let input = Input::named(&item.name, stem_of(&item.name), source, &inputs);
            inputs.push(input);
        }
    }
    // A recording that won't read isn't added, nor is the capture converted.
    for input in &inputs {
        input.read().map_err(|e| say(not_added(&e.to_string())))?;
    }
    if let Some(chosen) = capture {
        let first = chosen.files.first().map_or("", |&i| items[i].name.as_str());
        let captured = capture_name(chosen.kind, &chosen.stem, first);
        let converted = convert::convert(&chosen, &items, spools, progress, cancelled);
        let (source, _) = converted.map_err(|why| {
            say(match why {
                Unconverted::Unread(why) => unread_to_add(&captured, &why),
                Unconverted::Empty(_) => no_channels(&captured),
                Unconverted::Failed(why) => failed(&why, false),
            })
        })?;
        let input = Input::named(&captured, chosen.stem, source, &inputs);
        input
            .read()
            .map_err(|e| say(added_unopened(&captured, &e.to_string())))?;
        inputs.push(input);
    }
    let settings = merge::Settings {
        level: PREVIEW_LEVEL,
        stem: name.clone(),
        ..merge::Settings::default()
    };
    let open = || inputs.iter().map(Input::read).collect();
    let mut spool = spool::create(spools).map_err(|e| say(failed(&e.to_string(), true)))?;
    progress.merging();
    merge::merge(&open, &settings, progress, spool.as_file_mut())
        .map_err(|e| say(not_merged(&e.to_string())))?;
    let beside = (inputs.first())
        .and_then(|i| i.source.path().parent().map(Path::to_path_buf))
        .unwrap_or_default();
    let merged = source::Converted {
        spool,
        name: format!("{name}.tickwave"),
        beside,
    };
    let mut capture = Capture::open_source(ctx, Source::Converted(Arc::new(merged)), None)?;
    capture.merging = Some(Merging { inputs });
    Ok(capture)
}
