use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use escapement_tickwave_egui::view::format::{
    annotations::{self, Included},
    record::MAX_BUNDLE,
};

#[derive(Clone, Debug)]
pub struct Sidecar {
    pub path: PathBuf,
    pub hand: String,
    pub files: Vec<(String, String)>,
}

impl Sidecar {
    pub fn from_bundle(path: PathBuf, mut files: BTreeMap<String, String>) -> Result<Self, String> {
        let name = annotations::hand_written(files.keys().map(String::as_str))
            .map_err(|count| format!("The bundle has {count} TOML sidecars."))?
            .to_owned();
        let hand = files.remove(&name).unwrap();
        for name in files.keys() {
            check_name(name)?;
        }
        Ok(Self {
            path,
            hand,
            files: files.into_iter().collect(),
        })
    }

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
            check_name(&name).map_err(|problem| format!("{}: {problem}", path.display()))?;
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

    pub fn check_size(&self, hand: &str) -> Result<(), String> {
        let size = hand.len() + self.files.iter().map(|(_, text)| text.len()).sum::<usize>();
        if size > MAX_BUNDLE {
            return Err(format!(
                "Sidecar and includes exceed {} MiB.",
                MAX_BUNDLE >> 20
            ));
        }
        Ok(())
    }

    pub fn bundle_files(&self, hand: String) -> BTreeMap<String, String> {
        let mut files: BTreeMap<_, _> = self.files.iter().cloned().collect();
        files.insert("annotations.toml".into(), hand);
        files
    }

    pub fn replace(&self, hand: &str) -> Result<(), String> {
        let write = || -> io::Result<()> {
            let metadata = fs::symlink_metadata(&self.path)?;
            if !metadata.is_file() {
                return Err(io::Error::other("expected a regular sidecar file"));
            }
            let out = crate::stage(&self.path, hand)?;
            out.as_file().set_permissions(metadata.permissions())?;
            let current = Self::load(self.path.clone(), true).map_err(io::Error::other)?;
            if !current
                .is_some_and(|current| current.hand == self.hand && current.files == self.files)
            {
                return Err(io::Error::other(
                    "the sidecar or its includes changed on disk; reopen it before saving",
                ));
            }
            out.persist(&self.path)?;
            Ok(())
        };
        write().map_err(|error| format!("Could not save {}: {error}", self.path.display()))
    }

    /// Writes the sidecar `hand` new at `path`, with its includes beside it. A file at `path`
    /// refuses it unless `over`, where the reader said to replace it; an include there with other
    /// text refuses it either way.
    pub fn copy_to(&self, path: &Path, hand: &str, over: bool) -> Result<(), String> {
        let write = || -> io::Result<()> {
            match fs::symlink_metadata(path) {
                Ok(_) if over => {}
                Ok(_) => {
                    return Err(io::Error::new(
                        io::ErrorKind::AlreadyExists,
                        "the sidecar already exists",
                    ));
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            let mut includes = Vec::new();
            for (name, text) in &self.files {
                let include = path.with_file_name(name);
                if include == path {
                    return Err(io::Error::other(
                        "the sidecar and an include have the same name",
                    ));
                }
                if !same_or_missing(&include, text)? {
                    includes.push((crate::stage(&include, text)?, include, text));
                }
            }
            let out = crate::stage(path, hand)?;
            for (temp, include, text) in includes {
                if let Err(error) = temp.persist_noclobber(&include)
                    && (error.error.kind() != io::ErrorKind::AlreadyExists
                        || !same_or_missing(&include, text)?)
                {
                    return Err(error.error);
                }
            }
            match over {
                true => out.persist(path)?,
                false => out.persist_noclobber(path)?,
            };
            Ok(())
        };
        write().map_err(|error| format!("Could not save {}: {error}", path.display()))
    }
}

pub fn check_name(name: &str) -> Result<(), String> {
    if name.contains(['/', '\\']) || Path::new(name).file_name() != Some(OsStr::new(name)) {
        return Err(format!(
            "include {name:?} must name a file beside the sidecar"
        ));
    }
    Ok(())
}

fn same_or_missing(path: &Path, text: &str) -> io::Result<bool> {
    match read(path, text.len()) {
        Ok(current) if current == text => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        _ => Err(io::Error::other(format!(
            "{} already exists with different contents",
            path.display()
        ))),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidecar_save_and_copy_guard_the_toml_and_includes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.toml");
        let include = dir.path().join("events.jsonl");
        let text = "include = [\"events.jsonl\"]\n";
        fs::write(&path, text).unwrap();
        fs::write(&include, "original\n").unwrap();
        let baseline = Sidecar::load(path.clone(), true).unwrap().unwrap();
        let updated = format!("{text}# Edited\n");

        fs::write(&include, "changed\n").unwrap();
        assert!(baseline.replace(&updated).unwrap_err().contains("changed"));
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        fs::write(&include, "original\n").unwrap();

        fs::write(&path, format!("{text}# Concurrent\n")).unwrap();
        assert!(baseline.replace(&updated).unwrap_err().contains("changed"));
        fs::write(&path, text).unwrap();
        baseline.replace(&updated).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), updated);
        assert!(baseline.copy_to(&path, text, false).is_err());

        let copy = dir.path().join("export");
        fs::create_dir(&copy).unwrap();
        let destination = copy.join("copy.toml");
        let included_copy = copy.join("events.jsonl");
        fs::write(&included_copy, "collision\n").unwrap();
        assert!(baseline.copy_to(&destination, &updated, false).is_err());
        assert!(!destination.exists());
        assert_eq!(fs::read_to_string(&included_copy).unwrap(), "collision\n");

        fs::write(&included_copy, "original\n").unwrap();
        baseline.copy_to(&destination, &updated, false).unwrap();
        let loaded = Sidecar::load(destination.clone(), true).unwrap().unwrap();
        assert_eq!(loaded.hand, updated);
        assert_eq!(loaded.files, baseline.files);

        // Over a file there only where the reader said to replace it, and never over an include
        // with other text.
        assert!(baseline.copy_to(&destination, text, false).is_err());
        baseline.copy_to(&destination, text, true).unwrap();
        assert_eq!(fs::read_to_string(&destination).unwrap(), text);
        fs::write(&included_copy, "collision\n").unwrap();
        assert!(baseline.copy_to(&destination, &updated, true).is_err());
        assert_eq!(fs::read_to_string(&destination).unwrap(), text);
        fs::write(&included_copy, "original\n").unwrap();

        let new_copy = dir.path().join("new");
        fs::create_dir(&new_copy).unwrap();
        baseline
            .copy_to(&new_copy.join("notes.toml"), &updated, false)
            .unwrap();
        assert_eq!(
            fs::read_to_string(new_copy.join("events.jsonl")).unwrap(),
            "original\n"
        );
    }
}
