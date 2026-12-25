use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use escapement_tickwave_egui::view::format::{
    annotations::{self, Included},
    record::MAX_BUNDLE,
};
use escapement_tickwave_files::Staged;

use crate::source::filename;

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
        Self::including(path, hand).map(Some)
    }

    /// The sidecar at `path` whose hand-written file is `hand`, with the files that includes, read
    /// from beside it. One that isn't there, or isn't named on its own, is left out, for the check
    /// to name.
    pub fn including(path: PathBuf, hand: String) -> Result<Self, String> {
        let mut remaining = MAX_BUNDLE.saturating_sub(hand.len());
        let mut files = Vec::new();
        let mut seen = BTreeSet::new();
        for name in annotations::include_order(&hand).unwrap_or_default() {
            if check_name(&name).is_err() || !seen.insert(name.clone()) {
                continue;
            }
            let file = path.with_file_name(&name);
            let text = match read(&file, remaining) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                read => read.map_err(|error| {
                    format!("{}: reading {}: {error}", path.display(), file.display())
                })?,
            };
            remaining -= text.len();
            files.push((name, text));
        }
        Ok(Self { path, hand, files })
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

    pub fn replace(&self, hand: &str) -> Result<(), String> {
        let write = || -> io::Result<()> {
            let mut out = Staged::replacing(&self.path)?;
            out.write_all(hand.as_bytes())?;
            let placed = out.place_if(|| {
                let current = Self::load(self.path.clone(), true).map_err(io::Error::other)?;
                Ok(current.is_some_and(|c| c.hand == self.hand && c.files == self.files))
            })?;
            match placed {
                true => Ok(()),
                false => Err(io::Error::other(
                    "the sidecar or its includes changed on disk; reopen it before saving",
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

    /// An include that isn't there, or names another folder, is left out, for the check to name;
    /// one that is there and doesn't read is an error.
    #[test]
    fn an_include_that_isnt_there_costs_its_own_lines_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.toml");
        fs::write(dir.path().join("here.jsonl"), "{}\n").unwrap();
        fs::write(dir.path().join("odd.jsonl"), [0xff, 0xfe]).unwrap();
        let load = |include: &str| {
            fs::write(&path, format!("include = [{include}]\n")).unwrap();
            Sidecar::load(path.clone(), true)
        };
        let some = load("\"gone.jsonl\", \"../here.jsonl\", \"here.jsonl\"").unwrap();
        let read: Vec<String> = some.unwrap().files.into_iter().map(|(n, _)| n).collect();
        assert_eq!(read, ["here.jsonl"]);
        assert!(load("\"odd.jsonl\"").unwrap_err().contains("UTF-8"));
    }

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
        let sidecar = Sidecar::load(link.clone(), true).unwrap().unwrap();
        sidecar.replace("# New\n").unwrap();
        assert!(link.is_symlink());
        assert_eq!(fs::read_to_string(&real).unwrap(), "# New\n");
        let mode = fs::metadata(&real).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode, 0o640);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }
}
