//! Save: a shaped capture written as a recording where the reader chose, as the Open page's Save
//! gives one. With the list and the view as the first conversion left them, the recording that
//! conversion wrote; otherwise the capture converted again with the list's settings and the view's
//! moves and trims. A merge's Save merges its recordings again with their sidecars and the list's
//! settings. It takes the destination's place once whole, so a Save that fails or is cancelled
//! leaves nothing.

use std::collections::BTreeMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use escapement_tickwave_files::{Staged, same_file};
use escapement_tickwave_format::annotations;
use escapement_tickwave_format::edit::{self, Op};
use escapement_tickwave_format::header::Header;
use escapement_tickwave_import::capture::{Capture as Captured, Described};
use escapement_tickwave_import::convert::{Error, Keep, Settings};
use escapement_tickwave_import::merge;
use escapement_tickwave_import::saleae::SampleRate;

use crate::annotation_bundle;
use crate::capture::Capture;
use crate::capture_words::{failed, merge_report, stored, took};
use crate::carry::{self, Axis, Kept, Note, Saved};
use crate::convert::Progress;
use crate::merge::Input;
use crate::sidecar::Sidecar;
use crate::source::{Hand, Item, Source};

/// The capture a recording was converted from, kept for Save to convert again: its reader, and
/// the files it reads.
pub struct Origin {
    pub captured: Captured,
    /// Its files. A zip's deflated file is the spool file `captured` maps, which goes with the last
    /// item holding it.
    pub files: Vec<Item>,
}

/// What Save converts the capture with: the list's settings and the view's moves and trims, as the
/// Open page's Save sends them.
#[derive(Clone, Debug, PartialEq)]
pub struct Chosen {
    /// Each channel taken, its name in the capture and its name as typed, in the list's order.
    pub channels: Vec<(String, String)>,
    /// A Saleae export's sample rate as typed, where it records none.
    pub rate: Option<String>,
    pub title: Option<String>,
    pub meta: Vec<(String, String)>,
    pub level: i32,
    pub block_kib: u32,
    /// A unit typed for an analog channel, by its name as typed, where it isn't the capture's.
    pub units: Vec<(String, String)>,
    /// Each channel moved, by its name as typed, by a time as Save's settings write one.
    pub offsets: Vec<(String, String)>,
    pub keeps: Vec<Keep>,
    /// Where there are keeps, the `begin_s` of the first conversion, whose axis the view shows and
    /// their times are on.
    pub keeps_begin_s: Option<f64>,
}

impl Chosen {
    /// As the first conversion took the capture `described` offered: every channel under its own
    /// name, the converter's defaults.
    pub fn first(described: &Described) -> Self {
        let defaults = Settings::default();
        Self {
            channels: (described.channels.iter())
                .map(|c| (c.name.clone(), c.name.clone()))
                .collect(),
            rate: None,
            title: None,
            meta: Vec::new(),
            level: defaults.level,
            block_kib: defaults.block_kib,
            units: Vec::new(),
            offsets: Vec::new(),
            keeps: Vec::new(),
            keeps_begin_s: None,
        }
    }

    pub fn settings(&self) -> Settings {
        Settings {
            title: self.title.clone(),
            meta: self.meta.iter().cloned().collect(),
            level: self.level,
            block_kib: self.block_kib,
            units: self.units.clone(),
            offsets: self.offsets.clone(),
            keeps: self.keeps.clone(),
            keeps_begin_s: self.keeps_begin_s,
        }
    }
}

/// The recording Save wrote, opened, and what its conversion found: how the analog channels are
/// stored, or what a merge left out or renamed.
pub struct Written {
    pub capture: Capture,
    pub took: String,
    pub stored: String,
    /// What Save says of the notes and decoders it carried, where it carried any.
    pub carried: Option<String>,
}

/// The notes and decoders on a capture, which Save carries into the recording it writes: the
/// capture's sidecar text, and the capture's header it's held to. It includes no files: no sidecar
/// is read over a capture.
pub struct Carrying {
    pub hand: String,
    pub header: Arc<Header>,
}

/// What Save carries, the channels it keeps, by their names in the capture, and whether the
/// recording it writes bundles the sidecar (Save with its sidecar).
pub struct Carry {
    pub carrying: Carrying,
    pub kept: Vec<(String, Kept)>,
    pub bundle: bool,
}

/// What Save writes: `chosen` from `origin`, or, where `first` holds the first conversion's
/// recording and what it found, that recording as it is; with the notes and decoders `carry`
/// carries, where there are any, in a new sidecar beside it or bundled in it.
pub struct Plan {
    pub origin: Arc<Origin>,
    pub chosen: Chosen,
    pub first: Option<(File, String, String)>,
    pub carry: Option<Carry>,
    pub destination: PathBuf,
}

/// Writes `plan` and opens what it wrote, saying why not in the Open page's words where the
/// conversion fails. `progress` counts the conversion's passes; `cancelled` is the job's own flag,
/// which Cancel sets with `progress`'s.
pub fn save(
    ctx: &eframe::egui::Context,
    plan: Plan,
    progress: &Progress,
    cancelled: &AtomicBool,
) -> Result<Written, String> {
    let Plan {
        origin,
        chosen,
        first,
        carry,
        destination,
    } = plan;
    let name = crate::source::filename(&destination);
    let could_not = |why: &dyn std::fmt::Display| format!("Could not save {name}: {why}");
    refuse_read(&destination, origin.files.iter().map(Item::read_from))?;
    let mut out = Staged::replacing(&destination).map_err(|e| could_not(&e))?;
    let (took_words, stored_words) = match first {
        Some((mut from, took_words, stored_words)) => {
            std::io::copy(&mut from, out.file()).map_err(|e| could_not(&e))?;
            (took_words, stored_words)
        }
        None => {
            let rate = (chosen.rate.as_deref())
                .map(str::parse::<SampleRate>)
                .transpose()
                .map_err(|why| failed(&why, false))?;
            let started = Instant::now();
            let settings = chosen.settings();
            let converted = (origin.captured)
                .convert(&chosen.channels, rate, &settings, progress, out.file())
                .map_err(|why| match why {
                    Error::Stopped => why.to_string(),
                    why => failed(&why.to_string(), false),
                })?;
            let size = out.file().metadata().map_or(0, |m| m.len());
            (
                took(size, started.elapsed().as_secs_f64(), false),
                stored(&converted.codes),
            )
        }
    };
    if cancelled.load(Ordering::Relaxed) {
        return Err(Error::Stopped.to_string());
    }
    let written = Source::File(out.path().to_owned());
    let bundle = carry.as_ref().is_some_and(|c| c.bundle);
    // Notes that can't be carried leave the recording saved, and the bar says why.
    let (text, said) = match carry {
        Some(carry) => {
            let bytes = written.bytes().map_err(|e| could_not(&e))?;
            let header = (annotation_bundle::footer(&*bytes).map_err(|e| could_not(&e))?).header;
            carried_or_said(carry, &header, &name)
        }
        None => (None, None),
    };
    let sidecar = Sidecar::adjacent(&destination);
    match (&text, bundle) {
        (Some(text), true) => {
            let bytes = written.bytes().map_err(|e| could_not(&e))?;
            let id = (annotation_bundle::footer(&*bytes).map_err(|e| could_not(&e))?)
                .header
                .content_id;
            let files = BTreeMap::from([(crate::source::filename(&sidecar), text.clone())]);
            let bundled = Staged::replacing(&destination)
                .map_err(Into::into)
                .and_then(|out| annotation_bundle::bundled(&written, out, id, files))
                .map_err(|e| format!("{name} couldn't be saved with its sidecar: {e}"))?;
            if cancelled.load(Ordering::Relaxed) {
                return Err(Error::Stopped.to_string());
            }
            bundled.place().map_err(|e| could_not(&e))?;
        }
        _ => out.place().map_err(|e| could_not(&e))?,
    }
    // A sidecar carried and not bundled opens with the recording, saved nowhere yet; a bundled
    // one is the recording's own.
    let open = |hand| Capture::open_source(ctx, Source::File(destination.clone()), hand);
    let capture = match text.filter(|_| !bundle) {
        Some(text) => {
            let hand = Hand::Read(Arc::new(Sidecar {
                path: sidecar,
                hand: text.clone(),
                files: Vec::new(),
            }));
            let mut capture = open(Some(hand)).map_err(|f| f.words())?;
            capture.carry_in(text);
            capture
        }
        None => open(None).map_err(|f| f.words())?,
    };
    Ok(Written {
        capture,
        took: took_words,
        stored: stored_words,
        carried: said,
    })
}

/// Refuses `destination` where it's one of `reads`, the files a Save reads: the reader's only copy
/// of a capture would go.
fn refuse_read<'a>(
    destination: &Path,
    reads: impl IntoIterator<Item = Option<&'a Path>>,
) -> Result<(), String> {
    match (reads.into_iter().flatten()).find(|read| same_file(read, destination)) {
        Some(read) => Err(format!(
            "Choose another file to save to: {} stays as it is.",
            crate::source::filename(read)
        )),
        None => Ok(()),
    }
}

/// What a merge's Save writes: `inputs` merged with `settings` at `destination`.
pub struct MergePlan {
    pub inputs: Vec<Input>,
    pub settings: merge::Settings,
    pub destination: PathBuf,
}

/// Merges `plan`'s recordings, each with the sidecar it bundles or else its own, and opens what it
/// wrote, with what the merge left out or renamed; or why not, in the Open page's words.
/// `progress` counts the merge's passes; `cancelled` is the job's own flag, which Cancel sets with
/// `progress`'s.
pub fn save_merge(
    ctx: &eframe::egui::Context,
    plan: MergePlan,
    progress: &Progress,
    cancelled: &AtomicBool,
) -> Result<Written, String> {
    let MergePlan {
        inputs,
        settings,
        destination,
    } = plan;
    let name = crate::source::filename(&destination);
    let could_not = |why: &dyn std::fmt::Display| format!("Could not save {name}: {why}");
    let sidecars = (inputs.iter().map(Input::sidecar))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|why| failed(&why, true))?;
    let captures = inputs.iter().filter_map(|i| i.capture.as_ref());
    let files = captures.flat_map(|c| c.origin.files.iter().map(Item::read_from));
    let recordings = inputs.iter().map(|i| i.source.read_from());
    refuse_read(&destination, recordings.chain(files))?;
    let mut out = Staged::replacing(&destination).map_err(|e| could_not(&e))?;
    let started = Instant::now();
    progress.merging();
    let open = || {
        (inputs.iter().zip(&sidecars))
            .map(|(input, sidecar)| input.carrying(sidecar.clone()))
            .collect()
    };
    let merged = merge::merge(&open, &settings, progress, out.file()).map_err(|why| match why {
        merge::Error::Stopped => why.to_string(),
        why => failed(&why.to_string(), true),
    })?;
    if cancelled.load(Ordering::Relaxed) {
        return Err(merge::Error::Stopped.to_string());
    }
    let size = out.file().metadata().map_or(0, |m| m.len());
    out.place().map_err(|e| could_not(&e))?;
    let capture =
        Capture::open_source(ctx, Source::File(destination), None).map_err(|f| f.words())?;
    let report: Vec<String> = merged.notes.iter().map(ToString::to_string).collect();
    Ok(Written {
        capture,
        took: took(size, started.elapsed().as_secs_f64(), true),
        stored: merge_report(&report),
        carried: None,
    })
}

/// `carried`, or where the notes can't be carried, no sidecar and words saying why.
fn carried_or_said(
    carry: Carry,
    header: &Header,
    recording: &str,
) -> (Option<String>, Option<String>) {
    carried(carry, header, recording).unwrap_or_else(|e| {
        let said = format!("The notes on the capture couldn't be carried: {e}");
        (None, Some(said))
    })
}

/// The new sidecar of the recording `header` describes, named `recording`, holding what `carry`
/// carries of the capture's notes and decoders, and what Save says of them; no sidecar where
/// nothing was carried.
fn carried(
    carry: Carry,
    header: &Header,
    recording: &str,
) -> Result<(Option<String>, Option<String>), String> {
    let Carry {
        carrying,
        kept,
        bundle,
    } = carry;
    let Carrying { hand, header: from } = carrying;
    let resolved = annotations::resolve_lenient(&hand, &[], &from, None);
    let own = |id: &str| (resolved.annotations.iter()).find(|a| a.source.is_none() && a.id == id);
    let notes: Vec<Note> = (edit::fields(&hand).map_err(|e| e.to_string())?.into_iter())
        .filter_map(|fields| {
            if fields.target.is_some() {
                return Some(Note {
                    fields,
                    start: 0,
                    end: None,
                    channels: None,
                });
            }
            let a = own(fields.id.as_deref()?)?;
            Some(Note {
                start: a.start,
                end: a.end,
                channels: Some(a.channels.clone()),
                fields,
            })
        })
        .collect();
    let (tables, _) = annotations::analyses(&hand, &[], &from);
    let axis = |h: &Header| {
        let source = h.sources.first();
        Axis {
            timebase: h.timebase,
            origin: source.map_or(0, |s| s.origin),
            begin_s: source.and_then(|s| s.begin_s).unwrap_or(0.0),
        }
    };
    let saved = Saved {
        channels: kept,
        from: axis(&from),
        to: axis(header),
        length: header.length,
    };
    let c = carry::carry(&notes, &tables, &saved);
    let said = carry::carried_text(&c, bundle);
    if c.fields.is_empty() && c.decode.is_empty() {
        return Ok((None, said));
    }
    let start = Op::Start {
        recording: recording.to_owned(),
        recording_id: header.content_id.to_string(),
    };
    let mut text = edit::edit("", &start).map_err(|e| e.to_string())?;
    for (index, fields) in c.fields.into_iter().enumerate() {
        text = edit::edit(&text, &Op::Insert { index, fields }).map_err(|e| e.to_string())?;
    }
    if !c.decode.is_empty() {
        let op = Op::Decode {
            recipe: Some(annotations::recipe_text(&c.decode)?),
            tables: None,
        };
        text = edit::edit(&text, &op).map_err(|e| e.to_string())?;
    }
    Ok((Some(text), said))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Notes Save can't carry, in a sidecar text the editor's fields refuse, leave the recording
    /// with no sidecar, and say why.
    #[test]
    fn notes_that_cant_be_carried_say_why() {
        let bytes = include_bytes!("../../../web/fixtures/identify-swd.tickwave").to_vec();
        let header = annotation_bundle::footer(&bytes).unwrap().header;
        let carrying = Carrying {
            hand: "format = \"tickwave-annotations/1\"\nannotation = 3\n".into(),
            header: Arc::new(header.clone()),
        };
        let carry = Carry {
            carrying,
            kept: Vec::new(),
            bundle: false,
        };
        let said = "The notes on the capture couldn't be carried: `annotation` is not an array of \
                    `[[annotation]]` tables, which is what the editor edits";
        assert_eq!(
            carried_or_said(carry, &header, "saved.tickwave"),
            (None, Some(said.into()))
        );
    }
}
