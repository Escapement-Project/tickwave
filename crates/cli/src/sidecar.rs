//! A recording's sidecar as the commands read one: its hand-written file with the files it
//! includes, checked against the recording's header.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result, bail};
use escapement_tickwave_format::annotations::{self, Citation};
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::header::Header;
use escapement_tickwave_import::capture::Capture;
use escapement_tickwave_import::sidecar;
pub use escapement_tickwave_import::sidecar::{
    Files as SidecarFiles, beside as sidecar_beside, found, included, with_includes,
};
use tracing::warn;

use crate::input::{Data, needs_recording};
use crate::recording::fetch;
use crate::words::{complain, there_are};
use crate::{Exit, NOT_THERE, NOT_TOLD, TARGET};

/// The sidecar `given` for the recording at `path`, else the one beside it, which has to be there.
pub fn given_or_beside(path: &Path, given: Option<PathBuf>) -> Result<PathBuf> {
    needs_recording(path, "a sidecar goes with a recording")?;
    if let Some(given) = given {
        return Ok(given);
    }
    found(path).with_context(|| {
        format!(
            "{}: it has no sidecar beside it, {}. Name one with --sidecar <FILE>",
            path.display(),
            sidecar_beside(path).display()
        )
    })
}

/// Says what this version leaves out of a sidecar's `files`, where they are of a later minor
/// version (ANNOTATIONS.md, "Versions"): a line for each file that holds any, after `sidecar`,
/// which names them. A command that reads the files again doesn't say it again.
pub fn say_later(sidecar: &Path, files: &[(String, String)]) {
    static SAID: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
    for note in annotations::notes(&files[0].1, &included(files)) {
        let line = format!("{}: {note}", sidecar.display());
        let new = (SAID.lock().unwrap_or_else(|e| e.into_inner())).insert(line.clone());
        if new {
            warn!(target: TARGET, "{line}");
        }
    }
}

/// As `say_later`, for a merge of the recording at `recording` with the sidecar `files`, which it
/// bundles, or else those beside it: of the hand-written file alone. The merge carries what it
/// doesn't know of a generator's file, and says so itself.
pub fn say_later_merged(recording: &Path, bundled: bool, files: &BTreeMap<String, String>) {
    let Ok(hand) = annotations::hand_written(files.keys().map(String::as_str)) else {
        return;
    };
    let name = match bundled {
        true => bundled_name(recording, hand),
        false => recording.with_file_name(hand),
    };
    say_later(&name, &[(hand.to_owned(), files[hand].clone())]);
}

/// The sidecar bundled in the recording at `path`, whose footer is `footer`, its hand-written file
/// first, and the name its problems are reported under; None where it bundles none.
pub fn bundled(
    path: &Path,
    file: &mut (impl Read + Seek),
    footer: &Footer,
) -> Result<Option<(PathBuf, SidecarFiles)>> {
    let sidecar = footer.read_sidecar(fetch(file))?;
    sidecar.map(|s| hand_first(path, s.files)).transpose()
}

/// `files`, bundled in the recording at `path`, as `bundled` gives them.
fn hand_first(path: &Path, mut files: BTreeMap<String, String>) -> Result<(PathBuf, SidecarFiles)> {
    let hand = match annotations::hand_written(files.keys().map(String::as_str)) {
        Ok(hand) => hand.to_owned(),
        Err(n) => bail!(
            "{}: its bundled sidecar holds {n} TOML files, not one",
            path.display()
        ),
    };
    let name = bundled_name(path, &hand);
    let first = files.remove_entry(&hand);
    Ok((name, first.into_iter().chain(files).collect()))
}

/// The name a sidecar bundled in the recording at `path` goes by, `hand` its hand-written file.
fn bundled_name(path: &Path, hand: &str) -> PathBuf {
    PathBuf::from(format!("{} (bundled {hand})", path.display()))
}

/// `say_later` of the sidecar bundled in the recording at `path`, for a command that reads
/// of it only what it shows. A generator's lines are read only where its first line names a later
/// version. A bundle that doesn't read is for what reads it to report.
pub fn say_later_bundled(path: &Path, file: &mut (impl Read + Seek), footer: &Footer) {
    let Ok(Some(heads)) = footer.read_bundle(fetch(file)) else {
        return;
    };
    let files = match heads.values().any(|t| annotations::later_generator(t)) {
        true => bundled(path, file, footer),
        false => hand_first(path, heads).map(Some),
    };
    if let Ok(Some((name, files))) = files {
        say_later(&name, &files);
    }
}

/// Where a note of a sidecar is: from `start` to `end`, or one place where it has no end.
#[derive(Clone, Copy, Debug)]
pub struct Note {
    pub start: i64,
    pub end: Option<i64>,
}

impl Note {
    pub fn of(notes: &annotations::Checked, id: &str) -> Option<Self> {
        let note = notes.annotations.iter().find(|a| a.id == id)?;
        Some(Self {
            start: note.start,
            end: note.end,
        })
    }
}

/// The notes of the recording at `path`, and the name of the sidecar they're from: the one `given`,
/// with its files, or else the one it bundles. None where it bundles none.
pub fn notes_of(
    path: &Path,
    file: &mut Data,
    footer: &Footer,
    given: Option<(&Path, &SidecarFiles)>,
) -> Result<Option<(PathBuf, annotations::Checked)>> {
    let (name, checked) = match given {
        Some((name, files)) => (name.to_owned(), resolve_files(&footer.header, path, files)),
        None => match bundled(path, file, footer)? {
            Some((name, files)) => (name, resolve_bundled(&footer.header, &files)),
            None => return Ok(None),
        },
    };
    let checked = reported(&name, checked)?;
    Ok(Some((name, checked)))
}

/// The note that `@id` names, one of `notes_of`'s.
pub fn note(
    path: &Path,
    file: &mut Data,
    footer: &Footer,
    given: Option<(&Path, &SidecarFiles)>,
    id: &str,
) -> Result<Note> {
    if let Some((sidecar, notes)) = notes_of(path, file, footer, given)? {
        return note_in(&sidecar, &notes, id);
    }
    if Citation::parse(id).is_ok() {
        return Err(only_a_decode(path, id));
    }
    let why = format!(
        "{}: no note {id:?}; the recording bundles no sidecar and has none beside it. Name one with \
         --sidecar <FILE>",
        path.display()
    );
    Err(Exit::saying(NOT_THERE, why))
}

/// Says that `id`, which `of` has no note by, is a decoded item's.
fn only_a_decode(of: &Path, id: &str) -> anyhow::Error {
    let why = format!(
        "{}: no note {id:?}. It reads as a decoded item's id, and only a decode finds where that is. \
         Give its times instead",
        of.display()
    );
    Exit::saying(NOT_TOLD, why)
}

/// The note `id` of `notes`, the sidecar `sidecar` resolved.
pub fn note_in(sidecar: &Path, notes: &annotations::Checked, id: &str) -> Result<Note> {
    if let Some(note) = Note::of(notes, id) {
        return Ok(note);
    }
    if let Some((_, item)) = notes.pending.iter().find(|(_, p)| p.id == id) {
        let sidecar = sidecar.display();
        let why = format!(
            "{sidecar}: {id:?} names a decoded item, {}, and only a decode finds where that is. Give \
             its times instead",
            item.citation
        );
        return Err(Exit::saying(NOT_TOLD, why));
    }
    // Notes that a program made of a decode have ids of the same shape.
    let has_others = |analysis: &str| {
        let mut ids = notes.annotations.iter().map(|a| &a.id);
        ids.any(|id| id.split('/').next() == Some(analysis))
    };
    match Citation::parse(id) {
        Ok(item) if !has_others(item.analysis) => Err(only_a_decode(sidecar, id)),
        _ => Err(no_note(sidecar, notes, id)),
    }
}

/// Says that `notes`, the sidecar `sidecar` resolved, has no note `id`, and which it has.
pub fn no_note(sidecar: &Path, notes: &annotations::Checked, id: &str) -> anyhow::Error {
    let ids: Vec<&str> = notes.annotations.iter().map(|a| &*a.id).collect();
    let mut near: Vec<(f64, &str)> = (ids.iter())
        .map(|has| (strsim::jaro_winkler(id, has), *has))
        .filter(|(alike, _)| *alike > ALIKE)
        .collect();
    near.sort_by(|a, b| b.0.total_cmp(&a.0));
    let near: Vec<&str> = near.iter().take(3).map(|(_, id)| *id).collect();
    let has = match (&ids[..], &near[..]) {
        ([], _) => "it has none".to_owned(),
        (_, []) => format!("it has {}", there_are(&ids)),
        (_, near) => format!("the nearest are {near:?}"),
    };
    let why = format!("{}: no note {id:?}; {has}", sidecar.display());
    Exit::saying(NOT_THERE, why)
}

/// How alike two ids are, from 0 to 1, for one to be offered for the other.
const ALIKE: f64 = 0.7;

/// Reads a sidecar and checks it against the recording whose header is `header`. Says what a later
/// version's holds that this one leaves out, prints every problem, and fails if there is any.
pub fn load_sidecar(
    header: &Header,
    recording: &Path,
    sidecar: &Path,
) -> Result<(annotations::Checked, SidecarFiles)> {
    let files = read_sidecar(sidecar)?;
    say_later(sidecar, &files);
    let resolved = resolve_sidecar(header, recording, sidecar, &files)?;
    Ok((resolved, files))
}

/// The files of the sidecar at `sidecar`. An include that can't be read is said, and left out.
pub fn read_sidecar(sidecar: &Path) -> Result<SidecarFiles> {
    let read = sidecar::read(sidecar).with_context(|| format!("reading {}", sidecar.display()))?;
    Ok(say_unread(sidecar, read))
}

/// The files `read` of the sidecar at `sidecar`, each include that wasn't read said.
pub fn say_unread(sidecar: &Path, read: sidecar::Read) -> SidecarFiles {
    for (name, e) in &read.unread {
        complain(format_args!(
            "{}: reading the included {name}: {e}",
            sidecar.display()
        ));
    }
    read.files
}

/// Checks a sidecar's `files` against the recording whose header is `header`: the annotations and
/// the aliases of decoded items, or every problem.
pub fn resolve_files(
    header: &Header,
    recording: &Path,
    files: &SidecarFiles,
) -> Result<annotations::Checked, Vec<String>> {
    let included = included(files);
    // A capture's sidecar names the recording it converts to.
    let kept = match Capture::at(recording) {
        Ok(_) => crate::input::kept_as(recording),
        Err(_) => recording.to_owned(),
    };
    let file_name = kept.file_name().map(|n| n.to_string_lossy().into_owned());
    annotations::resolve(&files[0].1, &included, header, file_name.as_deref())
}

/// Checks a sidecar's `files` against the recording whose header is `header`. Prints every
/// problem and fails if there is any.
pub fn resolve_sidecar(
    header: &Header,
    recording: &Path,
    sidecar: &Path,
    files: &SidecarFiles,
) -> Result<annotations::Checked> {
    reported(sidecar, resolve_files(header, recording, files))
}

/// `checked`, the check of the sidecar `sidecar`, or a failure with each problem printed.
pub fn reported(
    sidecar: &Path,
    checked: Result<annotations::Checked, Vec<String>>,
) -> Result<annotations::Checked> {
    match checked {
        Ok(resolved) => Ok(resolved),
        Err(problems) => {
            for problem in &problems {
                complain(format_args!("{}: {problem}", sidecar.display()));
            }
            match problems.len() {
                1 => bail!("1 problem"),
                n => bail!("{n} problems"),
            }
        }
    }
}

/// A sidecar's `files` checked against a recording whose header is `header`, as a bundle of it
/// is: its `recording` names the file it was bundled from, so it isn't held against a name.
pub fn resolve_bundled(
    header: &Header,
    files: &SidecarFiles,
) -> Result<annotations::Checked, Vec<String>> {
    let included = included(files);
    annotations::resolve(&files[0].1, &included, header, None)
}
