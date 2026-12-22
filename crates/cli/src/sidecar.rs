//! A recording's sidecar as the commands read one: its hand-written file with the files it
//! includes, checked against the recording's header.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use escapement_tickwave_format::annotations::{self, Included};
use escapement_tickwave_format::header::Header;

/// A sidecar's files: the hand-written TOML file's name and text, then each file it includes.
pub type SidecarFiles = Vec<(String, String)>;

/// The sidecar beside the recording at `path` by the usual name, `<stem>.annotations.toml`.
pub fn sidecar_beside(path: &Path) -> PathBuf {
    let mut name = path.file_stem().unwrap_or_default().to_owned();
    name.push(".annotations.toml");
    path.with_file_name(name)
}

/// The files a sidecar includes, after its hand-written file, as the readers take them.
pub fn included(files: &[(String, String)]) -> Vec<Included<'_>> {
    (files[1..].iter())
        .map(|(name, text)| Included { name, text })
        .collect()
}

/// Reads a sidecar and checks it against the recording whose header is `header`. Prints every
/// problem and fails if there is any.
pub fn load_sidecar(
    header: &Header,
    recording: &Path,
    sidecar: &Path,
) -> Result<(annotations::Checked, SidecarFiles)> {
    let files = read_sidecar(sidecar)?;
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
    let file_name = recording
        .file_name()
        .map(|n| n.to_string_lossy().into_owned());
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
