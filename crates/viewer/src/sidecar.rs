//! A recording's sidecar as the viewer holds it, the hand-written file and those it includes, and
//! how it is read and written on disk.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use escapement_tickwave_egui::view::format::{
    annotations::{self, Included},
    record::MAX_BUNDLE,
};
use escapement_tickwave_files::Staged;
use escapement_tickwave_import::sidecar;

use crate::folders::filename;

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
            if !sidecar::is_beside(name) {
                return Err(format!(
                    "include {name:?} must name a file beside the sidecar"
                ));
            }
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

    /// The sidecar at `path`, and a line for each of its includes that's there and doesn't read.
    /// One that isn't there is the check's to name.
    pub fn load(path: PathBuf) -> Result<(Self, Vec<String>), String> {
        let read = sidecar::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let unread = (read.unread.iter())
            .filter(|(_, e)| e.kind() != io::ErrorKind::NotFound)
            .map(|(name, e)| format!("Could not read the included {name}: {e}"))
            .collect();
        Ok((Self::of(path, read), unread))
    }

    /// The sidecar at `path` with `hand` as its hand-written file, and the includes beside it.
    pub fn including(path: PathBuf, hand: String) -> Self {
        let read = sidecar::with_includes(&path, hand);
        Self::of(path, read)
    }

    fn of(path: PathBuf, read: sidecar::Read) -> Self {
        let mut files = read.files;
        let (_, hand) = files.remove(0);
        Self { path, hand, files }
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
        files.insert(filename(&self.path), hand);
        files
    }

    /// Writes `hand` over the hand-written file this was read from, if that is still as it was read
    /// and `check` takes the sidecar that comes of it. Its includes are those on disk by then: a
    /// program may have written to them since.
    pub fn replace(
        &self,
        hand: &str,
        check: impl Fn(&Self) -> Result<(), String>,
    ) -> Result<(), String> {
        let write = || -> io::Result<()> {
            let mut out = Staged::replacing(&self.path)?;
            out.write_all(hand.as_bytes())?;
            let placed = out.place_if(|| {
                if fs::read(&self.path)? != self.hand.as_bytes() {
                    return Ok(false);
                }
                let new = Self::including(self.path.clone(), hand.to_owned());
                check(&new).map_err(io::Error::other).map(|()| true)
            })?;
            match placed {
                true => Ok(()),
                false => Err(io::Error::other(
                    "it changed on disk since it was opened. Save yours as a sidecar on its own, then \
                     reopen the recording",
                )),
            }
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
                    let mut out = Staged::creating(&include)?;
                    out.write_all(text.as_bytes())?;
                    includes.push((out, include, text));
                }
            }
            let mut out = match over {
                true => Staged::replacing(path)?,
                false => Staged::creating(path)?,
            };
            out.write_all(hand.as_bytes())?;
            for (staged, include, text) in includes {
                if let Err(error) = staged.place()
                    && (error.kind() != io::ErrorKind::AlreadyExists
                        || !same_or_missing(&include, text)?)
                {
                    return Err(error);
                }
            }
            out.place()
        };
        write().map_err(|error| format!("Could not save {}: {error}", path.display()))
    }
}

/// Whether the file at `path` holds `text`, or false where there's none. Anything else there is an
/// error.
fn same_or_missing(path: &Path, text: &str) -> io::Result<bool> {
    let same = || -> io::Result<bool> {
        if !fs::metadata(path)?.is_file() {
            return Ok(false);
        }
        let mut bytes = Vec::new();
        File::open(path)?
            .take(text.len() as u64 + 1)
            .read_to_end(&mut bytes)?;
        Ok(bytes == text.as_bytes())
    };
    match same() {
        Ok(true) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        _ => Err(io::Error::other(format!(
            "{} already exists with different contents",
            path.display()
        ))),
    }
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
        let baseline = Sidecar::load(path.clone()).unwrap().0;
        let updated = format!("{text}# Edited\n");

        // An include is a program's to write to: what's saved is checked with it as it is now.
        fs::write(&include, "changed\n").unwrap();
        let check = |new: &Sidecar| {
            assert_eq!((&new.hand, &*new.files[0].1), (&updated, "changed\n"));
            Err("no such note".to_owned())
        };
        let why = baseline.replace(&updated, check).unwrap_err();
        assert!(why.contains("no such note"), "{why}");
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        let any = |_: &Sidecar| Ok(());
        baseline.replace(&updated, any).unwrap();
        assert_eq!(fs::read_to_string(&include).unwrap(), "changed\n");
        fs::write(&include, "original\n").unwrap();

        fs::write(&path, format!("{text}# Concurrent\n")).unwrap();
        assert!(
            baseline
                .replace(&updated, any)
                .unwrap_err()
                .contains("changed")
        );
        fs::write(&path, text).unwrap();
        baseline.replace(&updated, any).unwrap();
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
        let loaded = Sidecar::load(destination.clone()).unwrap().0;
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

        // A sidecar that can't go there leaves no include there either.
        let none = dir.path().join("none");
        fs::create_dir_all(none.join("folder.toml")).unwrap();
        let folder = none.join("folder.toml");
        assert!(baseline.copy_to(&folder, &updated, true).is_err());
        assert_eq!(fs::read_dir(&none).unwrap().count(), 1);
    }

    /// Save writes the file a link leads to, which keeps its permissions, and the link stays.
    #[cfg(unix)]
    #[test]
    fn a_save_through_a_link_keeps_the_link_and_the_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real.toml");
        let link = dir.path().join("link.toml");
        fs::write(&real, "# Old\n").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).unwrap();
        std::os::unix::fs::symlink("real.toml", &link).unwrap();
        let sidecar = Sidecar::load(link.clone()).unwrap().0;
        sidecar.replace("# New\n", |_| Ok(())).unwrap();
        assert!(link.is_symlink());
        assert_eq!(fs::read_to_string(&real).unwrap(), "# New\n");
        let mode = fs::metadata(&real).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode, 0o640);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }
}
