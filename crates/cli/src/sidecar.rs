//! A recording's sidecar as the commands read one: its hand-written file with the files it
//! includes, checked against the recording's header.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result, bail};
use escapement_tickwave_format::annotations;
use escapement_tickwave_format::header::Header;
use escapement_tickwave_import::capture::Capture;
use escapement_tickwave_import::sidecar;
pub use escapement_tickwave_import::sidecar::{
    Files as SidecarFiles, beside as sidecar_beside, found, included, with_includes,
};
use tracing::warn;

use crate::input::needs_recording;
use crate::{TARGET, record};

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
        true => record::bundled_name(recording, hand),
        false => recording.with_file_name(hand),
    };
    say_later(&name, &[(hand.to_owned(), files[hand].clone())]);
}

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
        eprintln!("{}: reading the included {name}: {e}", sidecar.display());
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
