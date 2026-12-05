use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use escapement_tickwave_egui::view::format::{
    annotations::{self, Included},
    record::MAX_BUNDLE,
};

pub struct Sidecar {
    pub path: PathBuf,
    pub hand: String,
    pub files: Vec<(String, String)>,
}

impl Sidecar {
    pub fn included(&self) -> Vec<Included<'_>> {
        self.files
            .iter()
            .map(|(name, text)| Included { name, text })
            .collect()
    }

    pub fn adjacent(capture: &Path) -> PathBuf {
        let mut name = capture.file_stem().unwrap_or_default().to_owned();
        name.push(".annotations.toml");
        capture.with_file_name(name)
    }

    pub fn load(path: PathBuf, required: bool) -> Result<Option<Self>, String> {
        let result = read(&path, MAX_BUNDLE);
        let hand = match result {
            Ok(hand) => hand,
            Err(error) if !required && error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("{}: {error}", path.display())),
        };
        let mut remaining = MAX_BUNDLE - hand.len();
        let mut files = Vec::new();
        let mut seen = BTreeSet::new();
        for name in annotations::include_order(&hand).unwrap_or_default() {
            if name.contains(['/', '\\']) || Path::new(&name).file_name() != Some(OsStr::new(&name))
            {
                return Err(format!(
                    "{}: include {name:?} must name a file beside the sidecar",
                    path.display()
                ));
            }
            if !seen.insert(name.clone()) {
                continue;
            }
            let file = path.with_file_name(&name);
            let text = read(&file, remaining).map_err(|error| {
                format!("{}: reading {}: {error}", path.display(), file.display())
            })?;
            remaining -= text.len();
            files.push((name, text));
        }
        Ok(Some(Self { path, hand, files }))
    }
}

fn read(path: &Path, remaining: usize) -> io::Result<String> {
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::other("expected a regular file"));
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(remaining as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > remaining {
        return Err(io::Error::other(format!(
            "sidecar and includes exceed {} MiB",
            MAX_BUNDLE >> 20
        )));
    }
    String::from_utf8(bytes).map_err(|_| io::Error::other("expected UTF-8 text"))
}
