//! Recordings merged as the reader adds them, as the Open page's Add merges them: the recording
//! shown, or the merge shown, then each recording added in the set's order with its sidecar, then
//! a capture added, converted whole first. Each is named in the merge as the page names it, and
//! they are merged on one time axis into a spool file on a worker with each pass's progress, at
//! zstd level 1 with no annotations, copying blocks where they can be copied; then opened from
//! there, shaped, with the list's fields as they were. Cancel stops the merge at its next channel
//! or run of items, and the spool goes with the worker's end. Remove merges what is left the same
//! way, or opens the one left alone. Save merges them again with their sidecars and the list's
//! settings (crate::save::save_merge).

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use eframe::egui;
use escapement_tickwave_egui::view::format::header::Header;
use escapement_tickwave_egui::view::format::{mapping::axis_ratio, model::Ratio};
use escapement_tickwave_import::merge;

use crate::capture::Capture;
use crate::capture_list::{Fields, First};
use crate::capture_words::{
    added_unopened, capture_name, failed, input_name, merged_name, no_channels, not_added,
    not_merged, unread_to_add,
};
use crate::convert::{self, Progress, Unconverted};
use crate::explain::Failure;
use crate::files::CaptureFiles;
use crate::source::{self, Hand, Item, Source};
use crate::spool;

/// The preview's zstd level: its encoding barely moves a merge's cost, and Save writes at the
/// level the list gives.
const PREVIEW_LEVEL: i32 = 1;

/// A recording a merge takes.
#[derive(Clone)]
pub struct Input {
    /// Its name in the merge: its file's, or `name (2)` where another has that.
    pub name: String,
    /// Its file's name without .tickwave, which names a clashing channel apart.
    pub stem: String,
    pub source: Source,
    /// Its sidecar's hand-written file, chosen with it; without one, the one beside it.
    pub hand: Option<Hand>,
    /// A capture's first conversion, which shapes the capture alone again where a Remove leaves
    /// it the only one.
    pub capture: Option<First>,
    /// Its ticks a second, and the ticks of it one tick of its finest source spans, once read.
    pub timebase: Ratio,
    pub step: Ratio,
}

impl Input {
    /// The recording `source` holds, with its sidecar `hand`, named `name` and, where another of
    /// `inputs` has that, `name (2)` and on.
    pub fn named(
        name: &str,
        stem: String,
        source: Source,
        hand: Option<Hand>,
        inputs: &[Input],
    ) -> Self {
        let names: Vec<&str> = inputs.iter().map(|i| i.name.as_str()).collect();
        Self {
            name: input_name(name, &names),
            stem,
            source,
            hand,
            capture: None,
            timebase: Ratio::ONE,
            step: Ratio::ONE,
        }
    }

    /// The recording, as the merge reads it, with no annotations.
    fn read(&self) -> Result<merge::Input, merge::Error> {
        let mut input = self.carrying(None)?;
        input.bundled = None;
        Ok(input)
    }

    /// The recording, as the merge reads it, with the sidecar it bundles, else `sidecar`.
    pub fn carrying(
        &self,
        sidecar: Option<BTreeMap<String, String>>,
    ) -> Result<merge::Input, merge::Error> {
        let bytes = (self.source.input()).map_err(|e| merge::Error::Io(self.name.clone(), e))?;
        let mut input = merge::Input::read(bytes, self.stem.clone())?;
        if input.bundled.is_none() {
            input.bundled = sidecar;
        }
        Ok(input)
    }

    /// Its sidecar's files by name, as the viewer would open it with the recording: the one
    /// chosen with it, else the one beside it; None where it has none.
    pub fn sidecar(&self) -> Result<Option<BTreeMap<String, String>>, String> {
        let loaded = Hand::load(self.hand.clone(), &self.source).sidecar?;
        Ok(loaded.map(|s| {
            let mut files: BTreeMap<String, String> = s.files.into_iter().collect();
            files.insert(source::filename(&s.path), s.hand);
            files
        }))
    }

    /// The recording read, its timebase and step taken from it.
    fn check(&mut self) -> Result<merge::Input, merge::Error> {
        let read = self.read()?;
        let r = &read.recording;
        self.timebase = r.timebase;
        self.step = (r.sources.iter())
            .filter_map(|s| axis_ratio(s.stretch.unwrap_or(Ratio::ONE), r.timebase, s.timebase))
            .reduce(|a, b| if b.less_than(a) { b } else { a })
            .unwrap_or(Ratio::ONE);
        Ok(read)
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

/// A channel of a merged recording: its name in the merge, the recording it came from, its name
/// there, and whether it is derived from others; and its source's ticks a second and the merged
/// ticks one of them spans, None for a derived one or a merge that states no sources.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Channel {
    pub name: String,
    pub input: usize,
    pub own: String,
    pub derived: bool,
    pub source: Option<(Ratio, Ratio)>,
}

/// The recordings a merge shown merged, in order, and where each of its channels came from.
pub struct Merging {
    pub inputs: Vec<Input>,
    pub channels: Vec<Channel>,
}

/// Each channel of the merge `header` describes, as it came from the recordings `read`: a stored
/// channel's recording is the one whose run of sources holds its source, and each takes the next
/// of that recording's channels, as the merge takes every channel of each in order; a derived
/// one's is its first operand's.
fn channels(read: &[merge::Input], header: &Header) -> Vec<Channel> {
    let firsts: Vec<usize> = (read.iter())
        .scan(0, |at, r| {
            let first = *at;
            *at += r.recording.sources.len();
            Some(first)
        })
        .collect();
    let input_of = |s: u32| firsts.iter().rposition(|&f| f <= s as usize).unwrap_or(0);
    let (mut stored, mut derived) = (vec![0; read.len()], vec![0; read.len()]);
    let mut out: Vec<Channel> = Vec::new();
    for c in &header.channels {
        let input = input_of(c.source);
        let own = read[input].recording.channels.get(stored[input]);
        stored[input] += 1;
        let s = c.source as usize;
        out.push(Channel {
            name: c.name.clone(),
            input,
            own: own.map_or_else(|| c.name.clone(), |o| o.name.clone()),
            derived: false,
            source: (header.sources.get(s))
                .and_then(|source| Some((source.timebase, header.m(s)?))),
        });
    }
    for d in &header.derived {
        let first = d.operands.first();
        let input = (out.iter())
            .find(|c| Some(&c.name) == first)
            .map_or(0, |c| c.input);
        let own = read[input].recording.derived.get(derived[input]);
        derived[input] += 1;
        out.push(Channel {
            name: d.name.clone(),
            input,
            own: own.map_or_else(|| d.name.clone(), |o| o.name.clone()),
            derived: true,
            source: None,
        });
    }
    out
}

/// What an Add merges: the recordings merged so far, or the one shown; then the recordings added,
/// by their places in `items`, in the set's order, each with its sidecar's files there; then the
/// capture added, where there is one. The list's fields go on the merge's list as they were.
pub struct Adding {
    pub inputs: Vec<Input>,
    pub recordings: Vec<(usize, Vec<usize>)>,
    pub capture: Option<CaptureFiles>,
    pub items: Vec<Item>,
    pub fields: Option<Fields>,
}

impl Adding {
    /// The merged recording's name, without .tickwave.
    pub fn name(&self) -> String {
        let added = (self.recordings.iter()).map(|(r, _)| stem_of(&self.items[*r].name));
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
        let converted = convert::convert(&chosen, &items, spools, progress, cancelled);
        let (source, first) = converted.map_err(|why| {
            say(match why {
                Unconverted::Unread(why) => unread_to_add(&captured, &why),
                Unconverted::Empty(_) => no_channels(&captured),
                Unconverted::Failed(why) => failed(&why, false),
            })
        })?;
        let mut input = Input::named(&captured, chosen.stem, source, None, &inputs);
        input.capture = Some(first);
        let checked = input.check();
        read.push(checked.map_err(|e| say(added_unopened(&captured, &e.to_string())))?);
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
    let merged = merge::merge(&open, &settings, progress, spool.as_file_mut())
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
    fields: Option<Fields>,
) -> Result<Capture, Failure> {
    let Some(first) = input.capture else {
        return Capture::open_source(ctx, input.source, input.hand);
    };
    let mut capture = Capture::open_source(ctx, input.source, None)?;
    capture.start_shaping(first);
    if let Some(fields) = fields {
        capture.restore(fields);
    }
    Ok(capture)
}
