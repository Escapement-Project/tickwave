//! A recording's sidecar as the viewer holds it, the hand-written file and those it includes, and
//! how it is read and written on disk.

mod agents;

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use escapement_tickwave_egui::view::format::{
    annotations::{self, Colour, Included, Role},
    edit::{self, Op},
    header::Header,
    record::MAX_BUNDLE,
};
use escapement_tickwave_files::{Staged, Update, check as check_place, held};
use escapement_tickwave_import::sidecar;
use escapement_tickwave_words::{tr, tr_n};
use serde_json::{Map, Value, json};

use crate::folders::filename;

pub use self::agents::Agents;

/// How long a save starts over for where a program writes to its own notes meanwhile.
const WITHIN: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sidecar {
    pub path: PathBuf,
    pub hand: String,
    pub files: Vec<(String, String)>,
}

/// A sidecar with nothing in it yet, of the recording `header` describes, named `recording`.
pub fn new_sidecar(header: &Header, recording: &str) -> Result<String, String> {
    let start = Op::Start {
        recording: recording.to_owned(),
        recording_id: header.content_id.to_string(),
    };
    edit::edit("", &start).map_err(|e| e.to_string())
}

impl Sidecar {
    pub fn from_bundle(path: PathBuf, mut files: BTreeMap<String, String>) -> Result<Self, String> {
        let name = annotations::hand_written(files.keys().map(String::as_str))
            .map_err(|count| {
                tr_n!(
                    count,
                    "The bundle has {n} TOML sidecar.",
                    "The bundle has {n} TOML sidecars.",
                    n = count
                )
            })?
            .to_owned();
        let hand = files.remove(&name).unwrap();
        for name in files.keys() {
            if !sidecar::is_beside(name) {
                return Err(tr!(
                    "include {name} must name a file beside the sidecar",
                    name = format!("{name:?}")
                ));
            }
        }
        Ok(Self {
            path,
            hand,
            files: files.into_iter().collect(),
        })
    }

    /// The one beside `recording`, which `header` describes: of the files bundled in it, or else with
    /// nothing in it yet.
    pub fn bundled_or_new(
        files: Option<BTreeMap<String, String>>,
        recording: &Path,
        header: &Header,
    ) -> Result<Self, String> {
        let path = sidecar::beside(recording);
        match files {
            Some(files) => Self::from_bundle(path, files),
            None => Ok(Self {
                hand: new_sidecar(header, &filename(recording))?,
                path,
                files: Vec::new(),
            }),
        }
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
            .map(|(name, e)| tr!("Could not read the included {name}: {why}", name, why = e))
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
            return Err(tr!(
                "Sidecar and includes exceed {n} MiB.",
                n = MAX_BUNDLE >> 20
            ));
        }
        Ok(())
    }

    /// This one with the reader's changes to the notes of `agents` in the files it includes.
    pub fn with(mut self, agents: &Agents) -> Self {
        agents.in_files(&mut self.files);
        self
    }

    pub fn bundle_files(&self, hand: String) -> BTreeMap<String, String> {
        let mut files: BTreeMap<_, _> = self.files.iter().cloned().collect();
        files.insert(filename(&self.path), hand);
        files
    }

    /// Writes `hand` over the hand-written file this was read from, if that is still as it was read
    /// and `check` takes the sidecar that comes of it, then the changes to the notes of `agents` into its
    /// includes. Those are the ones on disk by then: a program may have written to them since.
    pub fn replace(
        &self,
        hand: &str,
        agents: &Agents,
        check: impl Fn(&Self) -> Result<(), String>,
    ) -> Result<(), String> {
        let now = Self::including(self.path.clone(), hand.to_owned());
        let with = now.clone().with(agents);
        let changed: Vec<PathBuf> = (now.files.iter().zip(&with.files))
            .filter(|(was, is)| was != is)
            .map(|((name, _), _)| self.path.with_file_name(name))
            .collect();
        let could_not = |path: &Path, e: io::Error| {
            tr!(
                "Could not save {file}: {why}",
                file = path.display(),
                why = e
            )
        };
        // Before the hand-written file is, which may have named one of the notes.
        for path in &changed {
            check_place(path).map_err(|e| could_not(path, e))?;
        }
        let write = || -> io::Result<()> {
            let mut out = Staged::replacing(&self.path)?;
            out.write_all(hand.as_bytes())?;
            let placed = out.place_if(|| {
                // As it was read, or as a save left it that stopped before the includes.
                let there = fs::read(&self.path)?;
                if ![&self.hand, hand].iter().any(|h| there == h.as_bytes()) {
                    return Ok(false);
                }
                let new = Self::including(self.path.clone(), hand.to_owned()).with(agents);
                check(&new).map_err(io::Error::other).map(|()| true)
            })?;
            match placed {
                true => Ok(()),
                false => Err(io::Error::other(tr!(
                    "it changed on disk since it was opened. Save yours as a sidecar on its own, then \
                     reopen the recording"
                ))),
            }
        };
        write().map_err(|e| could_not(&self.path, e))?;
        for path in &changed {
            change_notes(path, agents).map_err(|e| could_not(path, e))?;
        }
        Ok(())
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
                        tr!("the sidecar already exists"),
                    ));
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            let mut includes = Vec::new();
            for (name, text) in &self.files {
                let include = path.with_file_name(name);
                if include == path {
                    return Err(io::Error::other(tr!(
                        "the sidecar and an include have the same name"
                    )));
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
        write().map_err(|error| {
            tr!(
                "Could not save {file}: {why}",
                file = path.display(),
                why = error
            )
        })
    }
}

/// The fields of the `[[role]]` table that declares `role`.
pub fn declares(role: &Role) -> Map<String, Value> {
    let mut fields = Map::new();
    let mut set = |key: &str, to: Value| fields.insert(key.to_owned(), to);
    set("name", json!(role.name));
    if role.label != role.name {
        set("label", json!(role.label));
    }
    if let Some(Colour { day, night }) = &role.colour {
        set("colour", json!([day, night]));
    }
    if role.weight > 0.0 {
        set("weight", json!(role.weight));
    }
    if let Some(dash) = &role.dash {
        // As the page writes them.
        let plain = |&d: &f64| match d.fract() == 0.0 {
            true => json!(d as i64),
            false => json!(d),
        };
        set("dash", dash.iter().map(plain).collect());
    }
    fields
}

/// Makes the changes to the notes of `agents` in the generator's file at `path`, as its program has it by
/// then.
fn change_notes(path: &Path, agents: &Agents) -> io::Result<()> {
    let until = Instant::now() + WITHIN;
    while let Some(was) = held(path)? {
        let text = String::from_utf8(was.clone()).map_err(io::Error::other)?;
        let mut files = [(filename(path), text)];
        agents.in_files(&mut files);
        let now = files[0].1.as_bytes();
        let still = || Ok(held(path)?.as_ref() == Some(&was));
        if now == was || Update::new(path, true, now)?.place_if(still)? {
            break;
        }
        if Instant::now() > until {
            return Err(io::Error::other(tr!(
                "a program kept writing to it. Save again"
            )));
        }
    }
    Ok(())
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
        _ => Err(io::Error::other(tr!(
            "{file} already exists with different contents",
            file = path.display()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use escapement_tickwave_format::writer::generator_file;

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
        let why = baseline
            .replace(&updated, &Agents::default(), check)
            .unwrap_err();
        assert!(why.contains("no such note"), "{why}");
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        let any = |_: &Sidecar| Ok(());
        baseline.replace(&updated, &Agents::default(), any).unwrap();
        assert_eq!(fs::read_to_string(&include).unwrap(), "changed\n");
        fs::write(&include, "original\n").unwrap();

        fs::write(&path, format!("{text}# Concurrent\n")).unwrap();
        assert!(
            baseline
                .replace(&updated, &Agents::default(), any)
                .unwrap_err()
                .contains("changed")
        );
        fs::write(&path, text).unwrap();
        baseline.replace(&updated, &Agents::default(), any).unwrap();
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

    /// A note goes out of its program's file as that is by then. Where that can't be written, nothing is;
    /// and a save that wrote the sidecar's own file alone goes on from there.
    #[test]
    fn a_save_takes_notes_out_of_their_programs_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.toml");
        let include = dir.path().join("agent.jsonl");
        let old = "include = [\"agent.jsonl\"]\n";
        let new = format!("{old}# New\n");
        let id = format!("blake3:{}", "0".repeat(64)).parse().unwrap();
        let of = |ids: &[&str]| {
            let line = |id: &&str| format!("{{\"id\":\"{id}\",\"start\":1}}");
            generator_file("agent", None, id, &ids.iter().map(line).collect::<Vec<_>>())
        };
        fs::write(&path, old).unwrap();
        fs::write(&include, of(&["a", "b"])).unwrap();
        let sidecar = Sidecar::load(path.clone()).unwrap().0;
        fs::write(&include, of(&["a", "b", "c"])).unwrap();
        let gone = Agents::taken(&mut sidecar.files.clone(), "agent/a").unwrap();
        let checked = |new: &Sidecar| match new.files[0].1 == of(&["b", "c"]) {
            true => Ok(()),
            false => Err(new.files[0].1.clone()),
        };

        let may = |write: bool| {
            let mut of = fs::metadata(&include).unwrap().permissions();
            of.set_readonly(!write);
            fs::set_permissions(&include, of).unwrap();
        };
        may(false);
        let why = sidecar.replace(&new, &gone, checked).unwrap_err();
        assert!(why.contains("agent.jsonl"), "{why}");
        assert_eq!(fs::read_to_string(&path).unwrap(), old);
        may(true);

        fs::write(&path, &new).unwrap();
        sidecar.replace(&new, &gone, checked).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), new);
        assert_eq!(fs::read_to_string(&include).unwrap(), of(&["b", "c"]));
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
        (sidecar.replace("# New\n", &Agents::default(), |_| Ok(()))).unwrap();
        assert!(link.is_symlink());
        assert_eq!(fs::read_to_string(&real).unwrap(), "# New\n");
        let mode = fs::metadata(&real).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode, 0o640);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }
}
