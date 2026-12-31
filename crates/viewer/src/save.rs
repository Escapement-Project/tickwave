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
use escapement_tickwave_format::annotations::{self, View};
use escapement_tickwave_format::edit::{self, Op};
use escapement_tickwave_format::header::Header;
use escapement_tickwave_import::capture::Described;
use escapement_tickwave_import::convert::{Error, Keep, Settings};
use escapement_tickwave_import::derive::Derive;
use escapement_tickwave_import::merge::{self, Files};
use escapement_tickwave_import::saleae::SampleRate;
use escapement_tickwave_import::sidecar;
use escapement_tickwave_words::tr;

use crate::annotation_bundle;
use crate::capture_words::{failed, merge_report, stored, took};
use crate::carry::{self, Axis, Carried, CarriedFrom, Decoders, Kept, Opens, Redone, Saved};
use crate::convert::{Origin, Progress};
use crate::folders::filename;
use crate::merge::Input;
use crate::sidecar::{Sidecar, new_sidecar};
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
    let could_not =
        |why: &dyn std::fmt::Display| tr!("Could not save {file}: {why}", file = name, why);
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
            tr!(
                "{file} couldn't be saved with what's on it: {why}",
                file = name,
                why = e
            )
        })
}

/// Refuses `destination` where it's one of `reads`, the files a Save reads: the reader's only copy
/// of a capture would go.
fn refuse_read<'a>(
    destination: &Path,
    reads: impl IntoIterator<Item = Option<&'a Path>>,
) -> Result<(), String> {
    match (reads.into_iter().flatten()).find(|read| same_file(read, destination)) {
        Some(read) => Err(tr!(
            "Choose another file to save to: {name} stays as it is.",
            name = filename(read)
        )),
        None => Ok(()),
    }
}

/// What a merge's Save writes: `inputs` merged with `settings` at `destination`, to open as `opens`
/// says.
pub struct MergePlan {
    pub inputs: Vec<Input>,
    pub settings: merge::Settings,
    /// None where the reader changed no decoder on the merge.
    pub decoders: Option<Redone>,
    pub opens: Opens,
    pub destination: PathBuf,
}

/// Merges `plan`'s recordings, each with what is on it.
fn save_merge(
    plan: MergePlan,
    progress: &Progress,
    cancelled: &AtomicBool,
) -> Result<Written, String> {
    let destination = &plan.destination;
    let name = filename(destination);
    let could_not =
        |why: &dyn std::fmt::Display| tr!("Could not save {file}: {why}", file = name, why);
    let inputs = &plan.inputs;
    let sidecars: Vec<Option<Files>> = (inputs.iter().map(Input::sidecar))
        .collect::<Result<_, _>>()
        .map_err(|why| failed(&why, true))?;
    let captures = inputs.iter().filter_map(|i| i.capture.as_ref());
    let files = captures.flat_map(|c| c.origin.files.iter().map(Item::read_from));
    let recordings = inputs.iter().map(|i| i.source.read_from());
    refuse_read(destination, recordings.chain(files))?;
    let mut out = Staged::replacing(destination).map_err(|e| could_not(&e))?;
    let started = Instant::now();
    progress.merging();
    let open = || {
        let each = inputs.iter().zip(&sidecars);
        each.map(|(input, on)| input.with(on.clone())).collect()
    };
    let mut said = Vec::new();
    let edit = |header: &Header, files: Option<Files>| {
        let (files, words) =
            (plan.over(files.clone(), header)).unwrap_or_else(|why| (files, vec![why]));
        said = words;
        files
    };
    let merged = merge::merge_with(&open, &plan.settings, progress, out.file(), edit);
    let mut merged = merged.map_err(|why| match why {
        merge::Error::Stopped => why.to_string(),
        why => failed(&why.to_string(), true),
    })?;
    if cancelled.load(Ordering::Relaxed) {
        return Err(merge::Error::Stopped.to_string());
    }
    let size = placed(out).map_err(|e| could_not(&e))?;
    merged.notes.retain_mut(|note| plan.says(note));
    let names: Vec<&str> = inputs.iter().map(|i| i.name.as_str()).collect();
    Ok(Written {
        took: took(size, started.elapsed().as_secs_f64(), true),
        stored: merge_report(&merge::came_along(&merged.notes, &names)),
        carried: (!said.is_empty()).then(|| said.join(" ")),
    })
}

impl MergePlan {
    /// `files`, the sidecar of the merge that `header` describes, with what the reader changed on the
    /// merge, and what Save says of that. What can't go in leaves the rest, and Save says why.
    fn over(
        &self,
        files: Option<Files>,
        header: &Header,
    ) -> Result<(Option<Files>, Vec<String>), String> {
        let none = files.is_none();
        let sidecar = Sidecar::bundled_or_new(files, &self.destination, header)?;
        let included = sidecar.included();
        let edited = |hand: &str, op: &Op| {
            let hand = edit::edit(hand, op).map_err(|e| e.to_string())?;
            match annotations::resolve(&hand, &included, header, None) {
                Ok(_) => Ok(hand),
                Err(why) => Err(why.join("; ")),
            }
        };
        let (mut hand, mut opens) = (sidecar.hand.clone(), self.opens.clone());
        let mut said = Vec::new();
        if let Some(Redone {
            was,
            mine,
            left_out,
        }) = &self.decoders
        {
            let (now, _) = annotations::analyses(&hand, &included, header);
            let decoders = Decoders::over(mine, was, &now);
            opens.go_by(&decoders);
            let op = |recipe| Op::Decode {
                recipe: Some(recipe),
                tables: None,
            };
            let recipe = annotations::recipe_text(&decoders.tables);
            match recipe.and_then(|recipe| edited(&hand, &op(recipe))) {
                Ok(with) => hand = with,
                Err(why) => said.push(tr!("The decoders couldn't be kept: {why}", why)),
            }
            let carried = Carried {
                decode: decoders.tables,
                decoders: *left_out,
                ..Carried::default()
            };
            said.extend(carry::carried_text(&carried, CarriedFrom::Merge));
        }
        let was = annotations::view(&hand, header).ok().flatten();
        if let Some((op, words)) = opens.stored(header, &was.unwrap_or_default()) {
            hand = edited(&hand, &op)?;
            said.push(words);
        }
        let (hand, words) = opens.laid_or_said(hand, &included, header);
        said.extend(words);
        let stands = none && self.decoders.is_none() && said.is_empty();
        Ok(((!stands).then(|| sidecar.bundle_files(hand)), said))
    }

    /// Leaves out of `note` the count of what the reader changed on the merge, which says how many
    /// there are itself. Whether it says anything still.
    fn says(&self, note: &mut merge::Note) -> bool {
        let merge::Note::Carried { counts, .. } = note else {
            return true;
        };
        let (decoders, views) = (self.decoders.is_some(), self.opens.laid.is_some());
        counts.retain(|(_, what)| match what {
            merge::Held::Decoder => !decoders,
            merge::Held::View => !views,
            _ => true,
        });
        !counts.is_empty()
    }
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
            let said = tr!(
                "The notes on the capture couldn't be carried: {why}",
                why = e
            );
            (None, Some(said))
        }
        None => (None, None),
    };
    if let Some((op, words)) = opens.stored(header, &View::default()) {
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
    };
    let c = carry::carry(&notes, &tables, &saved);
    let said = carry::carried_text(&c, CarriedFrom::Capture);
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
