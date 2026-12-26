//! A recording's sidecar as the commands read one: its hand-written file with the files it
//! includes, checked against the recording's header.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result, bail};
use escapement_tickwave_format::annotations::{self, Included};
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::header::Header;
use escapement_tickwave_import::capture::Capture;
use tracing::warn;

use crate::input::{Data, needs_recording};
use crate::words::there_are;
use crate::{Exit, NOT_THERE, NOT_TOLD, TARGET, record};

/// A sidecar's files: the hand-written TOML file's name and text, then each file it includes.
pub type SidecarFiles = Vec<(String, String)>;

/// The sidecar beside the recording at `path` by the usual name, `<stem>.annotations.toml`.
pub fn sidecar_beside(path: &Path) -> PathBuf {
    let mut name = path.file_stem().unwrap_or_default().to_owned();
    name.push(".annotations.toml");
    path.with_file_name(name)
}

/// The sidecar `given` for the recording at `path`, else the one beside it, which has to be there.
pub fn given_or_beside(path: &Path, given: Option<PathBuf>) -> Result<PathBuf> {
    needs_recording(path, "a sidecar goes with a recording")?;
    if let Some(given) = given {
        return Ok(given);
    }
    let beside = sidecar_beside(path);
    if !beside.is_file() {
        bail!(
            "{}: it has no sidecar beside it, {}. Name one with --sidecar <FILE>",
            path.display(),
            beside.display()
        );
    }
    Ok(beside)
}

/// The files a sidecar includes, after its hand-written file, as the readers take them.
pub fn included(files: &[(String, String)]) -> Vec<Included<'_>> {
    (files[1..].iter())
        .map(|(name, text)| Included { name, text })
        .collect()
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
        true => record::bundled_name(recording, hand),
        false => recording.with_file_name(hand),
    };
    say_later(&name, &[(hand.to_owned(), files[hand].clone())]);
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
        None => match record::bundled(path, file, footer)? {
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
    eprintln!(
        "Error: {}: no note {id:?}; the recording bundles no sidecar and has none beside it. Name one \
         with --sidecar <FILE>",
        path.display()
    );
    Err(Exit(NOT_THERE).into())
}

fn note_in(sidecar: &Path, notes: &annotations::Checked, id: &str) -> Result<Note> {
    if let Some(note) = Note::of(notes, id) {
        return Ok(note);
    }
    let sidecar = sidecar.display();
    if let Some((_, item)) = notes.pending.iter().find(|(_, p)| p.id == id) {
        eprintln!(
            "Error: {sidecar}: {id:?} names a decoded item, {}, and only a decode finds where that \
             is. Give its times instead",
            item.citation
        );
        return Err(Exit(NOT_TOLD).into());
    }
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
    eprintln!("Error: {sidecar}: no note {id:?}; {has}");
    Err(Exit(NOT_THERE).into())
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

/// A sidecar's hand-written file and the included files that can be read.
pub fn read_sidecar(sidecar: &Path) -> Result<SidecarFiles> {
    let hand =
        fs::read_to_string(sidecar).with_context(|| format!("reading {}", sidecar.display()))?;
    Ok(with_includes(sidecar, hand))
}

/// The files a hand-written file's text includes, or None when its TOML doesn't parse.
pub fn include_names(hand: &str) -> Option<Vec<String>> {
    #[derive(serde::Deserialize)]
    struct Includes {
        #[serde(default)]
        include: Vec<String>,
    }
    toml::from_str::<Includes>(hand).ok().map(|i| i.include)
}

/// `hand` as the text of the sidecar at `sidecar`, with the included files that can be read from
/// beside it.
pub fn with_includes(sidecar: &Path, hand: String) -> SidecarFiles {
    // A TOML error here is reported by resolve, with the rest.
    let names = include_names(&hand).unwrap_or_default();
    let dir = sidecar.parent().unwrap_or(Path::new("."));
    let mut files = vec![(
        sidecar
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
        hand,
    )];
    // What cannot be read is left out, and resolve reports it with every other problem; a name
    // with a path is never read, so a bundle carries nothing from outside the sidecar's directory.
    for name in names {
        if name.contains(['/', '\\']) || name == ".." || name == "." {
            continue;
        }
        match fs::read_to_string(dir.join(&name)) {
            Ok(text) => files.push((name, text)),
            Err(e) => eprintln!("{}: reading the included {name}: {e}", sidecar.display()),
        }
    }
    files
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
                eprintln!("{}: {problem}", sidecar.display());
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
