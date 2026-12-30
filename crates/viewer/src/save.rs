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
use escapement_tickwave_import::capture::Described;
use escapement_tickwave_import::convert::{Error, Keep, Settings};
use escapement_tickwave_import::derive::Derive;
use escapement_tickwave_import::merge;
use escapement_tickwave_import::saleae::SampleRate;
use escapement_tickwave_import::sidecar;

use crate::annotation_bundle;
use crate::capture_words::{failed, merge_report, stored, took};
use crate::carry::{self, Axis, Carried, Kept, Merge, OnFirst, Opens, Saved};
use crate::convert::{Origin, Progress};
use crate::folders::filename;
use crate::merge::Input;
use crate::sidecar::Sidecar;
use crate::source::{Item, Source};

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
    /// The channels to work out from the others, each by its name as typed.
    pub derived: Vec<Derive>,
}

impl Chosen {
    /// The capture `described` offered as it is: every channel under its own name, the converter's
    /// defaults.
    pub fn plain(described: &Described) -> Self {
        let defaults = Settings::default();
        Self {
            channels: described.as_named(),
            rate: None,
            title: None,
            meta: Vec::new(),
            level: defaults.level,
            block_kib: defaults.block_kib,
            units: Vec::new(),
            offsets: Vec::new(),
            keeps: Vec::new(),
            keeps_begin_s: None,
            derived: Vec::new(),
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
            keep_all: Default::default(),
            keeps_begin_s: self.keeps_begin_s,
            derived: self.derived.clone(),
        }
    }
}

/// What a Save found as it wrote the recording: how the analog channels are stored, or what a merge
/// left out or renamed.
pub struct Written {
    pub took: String,
    pub stored: String,
    /// What Save says of the notes and decoders it carried, where it carried any, and of how the
    /// recording opens, where it stored that.
    pub carried: Option<String>,
}

/// The notes and decoders on a capture, which Save carries into the recording it writes: the
/// capture's sidecar text, and the capture's header it's held to. It includes no files: no sidecar
/// is read over a capture.
pub struct Carrying {
    pub hand: String,
    pub header: Arc<Header>,
}

/// What Save carries: the notes and decoders on the capture, where there are any, with the channels
/// it keeps, by their names in the capture; and how the view stands.
#[derive(Default)]
pub struct Carry {
    pub carrying: Option<Carrying>,
    pub kept: Vec<(String, Kept)>,
    pub opens: Opens,
}

/// What a Save writes.
pub enum Plan {
    Capture(CapturePlan),
    Merge(MergePlan),
}

impl Plan {
    pub fn destination(&self) -> &Path {
        match self {
            Self::Capture(plan) => &plan.destination,
            Self::Merge(plan) => &plan.destination,
        }
    }

    /// It copies the first conversion's recording, which has no passes to count.
    pub fn copies(&self) -> bool {
        matches!(self, Self::Capture(CapturePlan { first: Some(_), .. }))
    }

    /// Writes it, or says why not in the Open page's words. `progress` counts the passes;
    /// `cancelled` is the job's own flag, which Cancel sets with `progress`'s.
    pub fn write(self, progress: &Progress, cancelled: &AtomicBool) -> Result<Written, String> {
        match self {
            Self::Capture(plan) => save(plan, progress, cancelled),
            Self::Merge(plan) => save_merge(plan, progress, cancelled),
        }
    }
}

/// What a capture's Save writes: `chosen` from `origin`, or, where `first` holds the first
/// conversion's recording, the seconds that took and how it's stored, that recording as it is; with
/// what `carry` carries, where there is any, in a sidecar bundled in it.
pub struct CapturePlan {
    pub origin: Arc<Origin>,
    pub chosen: Chosen,
    pub first: Option<(File, f64, String)>,
    pub carry: Carry,
    pub destination: PathBuf,
}

fn save(plan: CapturePlan, progress: &Progress, cancelled: &AtomicBool) -> Result<Written, String> {
    let CapturePlan {
        origin,
        chosen,
        first,
        carry,
        destination,
    } = plan;
    let name = filename(&destination);
    let could_not = |why: &dyn std::fmt::Display| format!("Could not save {name}: {why}");
    refuse_read(&destination, origin.files.iter().map(Item::read_from))?;
    let mut out = Staged::replacing(&destination).map_err(|e| could_not(&e))?;
    let (seconds, stored_words) = match first {
        Some((mut from, seconds, stored_words)) => {
            std::io::copy(&mut from, out.file()).map_err(|e| could_not(&e))?;
            (seconds, stored_words)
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
            (started.elapsed().as_secs_f64(), stored(&converted.codes))
        }
    };
    if cancelled.load(Ordering::Relaxed) {
        return Err(Error::Stopped.to_string());
    }
    let written = Source::File(out.path().to_owned());
    let header = {
        let bytes = written.bytes().map_err(|e| could_not(&e))?;
        (annotation_bundle::footer(&*bytes).map_err(|e| could_not(&e))?).header
    };
    let (sidecar, said) = carried_or_said(carry, &header, &name);
    if let Some(text) = sidecar {
        let sidecar = filename(&sidecar::beside(&destination));
        out = with_files(
            &written,
            &destination,
            &header,
            BTreeMap::from([(sidecar, text)]),
        )?;
        if cancelled.load(Ordering::Relaxed) {
            return Err(Error::Stopped.to_string());
        }
    }
    let size = placed(out).map_err(|e| could_not(&e))?;
    Ok(Written {
        took: took(size, seconds, false),
        stored: stored_words,
        carried: said,
    })
}

/// Puts `out` in its place: how large it is with all that's in it.
fn placed(mut out: Staged) -> std::io::Result<u64> {
    let size = out.file().metadata()?.len();
    out.place()?;
    Ok(size)
}

/// The recording `written`, of `header`, with the sidecar `files` bundled in it, to be placed at
/// `destination`.
fn with_files(
    written: &Source,
    destination: &Path,
    header: &Header,
    files: BTreeMap<String, String>,
) -> Result<Staged, String> {
    Staged::replacing(destination)
        .map_err(Into::into)
        .and_then(|out| annotation_bundle::bundled(written, out, header.content_id, files))
        .map(|(out, _)| out)
        .map_err(|e| {
            let name = filename(destination);
            format!("{name} couldn't be saved with what's on it: {e}")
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
            filename(read)
        )),
        None => Ok(()),
    }
}

/// What a merge's Save writes: `inputs` merged with `settings` at `destination`, with what is on the
/// `first` of them and the decoders on the merge, to open as `opens` says.
pub struct MergePlan {
    pub inputs: Vec<Input>,
    pub settings: merge::Settings,
    /// None where nothing was kept of the first of `inputs`, whose sidecar is then as any other's.
    pub first: Option<OnFirst>,
    /// The decoders on the merge, by the names Save gives its channels, and what they're said to be on.
    pub decoders: (Carried, String),
    pub opens: Opens,
    pub destination: PathBuf,
}

/// Merges `plan`'s recordings, each with the sidecar it bundles or else its own.
fn save_merge(
    plan: MergePlan,
    progress: &Progress,
    cancelled: &AtomicBool,
) -> Result<Written, String> {
    let destination = plan.destination.clone();
    let name = filename(&destination);
    let could_not = |why: &dyn std::fmt::Display| format!("Could not save {name}: {why}");
    let inputs = plan.inputs.clone();
    let sidecars = plan.sidecars().map_err(|why| failed(&why, true))?;
    let captures = inputs.iter().filter_map(|i| i.capture.as_ref());
    let files = captures.flat_map(|c| c.origin.files.iter().map(Item::read_from));
    let recordings = inputs.iter().map(|i| i.source.read_from());
    refuse_read(&destination, recordings.chain(files))?;
    let mut out = Staged::replacing(&destination).map_err(|e| could_not(&e))?;
    let started = Instant::now();
    progress.merging();
    let open = || {
        let read =
            |(input, sidecar): (&Input, &Option<BTreeMap<_, _>>)| input.carrying(sidecar.clone());
        let mut read = (inputs.iter().zip(&sidecars))
            .map(read)
            .collect::<Result<Vec<_>, _>>()?;
        if let (Some(input), Some(first)) = (read.first_mut(), &plan.first) {
            first.lay_over(input);
        }
        Ok(read)
    };
    let merged =
        merge::merge(&open, &plan.settings, progress, out.file()).map_err(|why| match why {
            merge::Error::Stopped => why.to_string(),
            why => failed(&why.to_string(), true),
        })?;
    if cancelled.load(Ordering::Relaxed) {
        return Err(merge::Error::Stopped.to_string());
    }
    let written = Source::File(out.path().to_owned());
    let along = plan
        .first
        .as_ref()
        .is_some_and(|first| first.sidecar.is_some());
    let places = merged.places.first().and_then(Option::as_ref);
    let (sidecar, said) = plan.along(&written, places).map_err(|e| could_not(&e))?;
    if let Some((header, files)) = sidecar {
        out = with_files(&written, &destination, &header, files)?;
    }
    let size = placed(out).map_err(|e| could_not(&e))?;
    let report: Vec<String> = (merged.notes.iter())
        .filter(|note| !(along && of_first(note)))
        .map(ToString::to_string)
        .collect();
    Ok(Written {
        took: took(size, started.elapsed().as_secs_f64(), true),
        stored: merge_report(&report),
        carried: (!said.is_empty()).then(|| said.join(" ")),
    })
}

/// `note` counts what the hand-written file of a merge's first recording holds as left out.
fn of_first(note: &merge::Note) -> bool {
    matches!(
        note,
        merge::Note::HandWrittenLeftOut { input: 1, .. }
            | merge::Note::TablesLeftOut { input: 1, .. }
    )
}

/// The header of a recording just written, and the sidecar's files to go into it.
type Files = (Header, BTreeMap<String, String>);

impl MergePlan {
    /// Each recording's sidecar, but that of the first where what is on it was kept.
    fn sidecars(&self) -> Result<Vec<Option<BTreeMap<String, String>>>, String> {
        let skip = usize::from(self.first.is_some());
        let own = self.inputs.iter().skip(skip).map(Input::sidecar);
        (0..skip).map(|_| Ok(None)).chain(own).collect()
    }

    /// What goes into the merge `written`, whose first recording lies where `places` says, where
    /// anything does, and what Save says of that.
    fn along(
        self,
        written: &Source,
        places: Option<&merge::Places>,
    ) -> Result<(Option<Files>, Vec<String>), String> {
        let (header, files) = {
            let bytes = written.bytes().map_err(|e| e.to_string())?;
            let footer = annotation_bundle::footer(&*bytes).map_err(|e| e.to_string())?;
            let files = annotation_bundle::whole(&*bytes, &footer).map_err(|e| e.to_string())?;
            (footer.header, files)
        };
        let mut sidecar = bundled_or_new(files, &self.destination, &header)?;
        let was = sidecar.hand.clone();
        let ((mut decoders, of), mut opens) = (self.decoders, self.opens);
        let edit = |hand: &str, op: &Op| edit::edit(hand, op).map_err(|e| e.to_string());
        if !decoders.decode.is_empty() {
            let op = Op::Decode {
                recipe: Some(annotations::recipe_text(&decoders.decode)?),
                tables: None,
            };
            sidecar.hand = edit(&sidecar.hand, &op)?;
        }
        let mut said = Vec::new();
        if let Some(first) = &self.first {
            let merge = places.map(|places| Merge {
                source: written,
                header: &header,
                sidecar: &sidecar,
                places,
                decode: &decoders.decode,
            });
            let merge = merge.ok_or("its clock can't be placed in the merge".to_owned());
            match merge.and_then(|merge| first.land(&merge)) {
                Ok(landed) => {
                    sidecar.hand = landed.hand;
                    let axis = Axis::of(header.timebase, &header.sources);
                    opens.lay_before(landed.laid, (axis, header.length));
                    decoders = Carried {
                        decode: decoders.decode,
                        decoders: decoders.decoders,
                        ..landed.notes
                    };
                }
                Err(why) => {
                    let on = &first.name;
                    said.push(format!("The notes on {on} couldn't be carried: {why}"));
                }
            }
        }
        said.extend(carry::carried_text(&decoders, &of));
        if let Some((op, words)) = opens.stored(&header) {
            sidecar.hand = edit(&sidecar.hand, &op)?;
            said.push(words);
        }
        if sidecar.hand == was && opens.laid.is_none() {
            return Ok((None, said));
        }
        let (hand, words) = opens.laid_or_said(sidecar.hand.clone(), &sidecar.included(), &header);
        said.extend(words);
        let files = sidecar.bundle_files(hand);
        Ok((Some((header, files)), said))
    }
}

/// The sidecar beside `recording`, which `header` describes: of the files bundled in it, or else
/// with nothing in it yet.
fn bundled_or_new(
    files: Option<BTreeMap<String, String>>,
    recording: &Path,
    header: &Header,
) -> Result<Sidecar, String> {
    let path = sidecar::beside(recording);
    match files {
        Some(files) => Sidecar::from_bundle(path, files),
        None => Ok(Sidecar {
            hand: new_sidecar(header, &filename(recording))?,
            path,
            files: Vec::new(),
        }),
    }
}

/// A sidecar with nothing in it yet, of the recording `header` describes, named `recording`.
fn new_sidecar(header: &Header, recording: &str) -> Result<String, String> {
    let start = Op::Start {
        recording: recording.to_owned(),
        recording_id: header.content_id.to_string(),
    };
    edit::edit("", &start).map_err(|e| e.to_string())
}

/// The sidecar of the recording `header` describes, named `recording`, with what `carry` carries,
/// and what Save says of that; no sidecar where there is nothing to carry. Notes that can't be
/// carried leave the rest, and Save says why.
fn carried_or_said(
    carry: Carry,
    header: &Header,
    recording: &str,
) -> (Option<String>, Option<String>) {
    let Carry {
        carrying,
        kept,
        opens,
    } = carry;
    let notes = carrying.map(|c| carried(c, kept, header, recording));
    let (mut text, mut said) = match notes {
        Some(Ok(carried)) => carried,
        Some(Err(e)) => {
            let said = format!("The notes on the capture couldn't be carried: {e}");
            (None, Some(said))
        }
        None => (None, None),
    };
    if let Some((op, words)) = opens.stored(header) {
        let hand = (text.clone()).map_or_else(|| new_sidecar(header, recording), Ok);
        // An edit of a file written here, which takes it.
        if let Some(opening) = hand.ok().and_then(|hand| edit::edit(&hand, &op).ok()) {
            text = Some(opening);
            said = Some(said.map_or(words.clone(), |s| format!("{s} {words}")));
        }
    }
    if opens.laid.is_some()
        && let Some(hand) = text.clone().or_else(|| new_sidecar(header, recording).ok())
    {
        let (laid, words) = opens.laid_or_said(hand, &[], header);
        text = Some(laid);
        said = said
            .into_iter()
            .chain(words)
            .reduce(|a, b| format!("{a} {b}"));
    }
    (text, said)
}

/// The sidecar of the recording `header` describes, named `recording`, holding what `carrying`
/// has of the capture's notes and decoders on the channels `kept`, and what Save says of them; no
/// sidecar where nothing was carried.
fn carried(
    carrying: Carrying,
    kept: Vec<(String, Kept)>,
    header: &Header,
    recording: &str,
) -> Result<(Option<String>, Option<String>), String> {
    let Carrying { hand, header: from } = carrying;
    let notes = carry::notes(&hand, &[], &from)?;
    let (tables, _) = annotations::analyses(&hand, &[], &from);
    let axis = |h: &Header| Axis::of(h.timebase, &h.sources);
    let saved = Saved {
        channels: kept,
        from: axis(&from),
        to: axis(header),
        length: header.length,
        there: Vec::new(),
    };
    let c = carry::carry(&notes, &tables, &saved);
    let said = carry::carried_text(&c, "the capture");
    if c.fields.is_empty() && c.decode.is_empty() {
        return Ok((None, said));
    }
    let mut text = new_sidecar(header, recording)?;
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
            carrying: Some(carrying),
            ..Carry::default()
        };
        let said = "The notes on the capture couldn't be carried: `annotation` is not an array of \
                    `[[annotation]]` tables, which is what the editor edits";
        assert_eq!(
            carried_or_said(carry, &header, "saved.tickwave"),
            (None, Some(said.into()))
        );
    }
}
