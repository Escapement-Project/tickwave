//! Spool files: what the viewer keeps on disk of a recording it reads but can't read in place, a
//! zip's deflated file or a file a server sends whole, and of one it makes, a capture converted or
//! a merge shown before Save. Each goes with the last reader holding it; one a run left behind goes
//! at a later run's start.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use tempfile::NamedTempFile;

use crate::folders;

/// The start of the names of the viewer's spool files, which the clean-up removes.
pub const PREFIX: &str = "viewer-spool-";

/// Where spool files go: the user's cache folder's `tickwave`, or the temporary folder's where
/// there is no cache folder.
pub fn folder() -> PathBuf {
    folders::cache()
        .unwrap_or_else(std::env::temp_dir)
        .join("tickwave")
}

/// A new spool file in `spools`, the folder made where it isn't, removed when it is dropped.
pub fn create(spools: &Path) -> io::Result<NamedTempFile> {
    std::fs::create_dir_all(spools)?;
    tempfile::Builder::new().prefix(PREFIX).tempfile_in(spools)
}

/// How long a spool file is kept from another run: one left by a run that stopped without
/// removing its own.
pub const AGE: Duration = Duration::from_secs(24 * 60 * 60);

/// Removes the spool files in `spools` that the viewer left there and that are older than `age`
/// at `now`: a run that stopped without removing its own. Other files stay, and so do newer
/// spools, which a viewer running beside this one may be reading. How many it removed.
pub fn clean(spools: &Path, age: Duration, now: SystemTime) -> io::Result<usize> {
    let old = |entry: &std::fs::DirEntry| {
        let modified = entry.metadata().and_then(|meta| meta.modified());
        let since = modified.ok().and_then(|t| now.duration_since(t).ok());
        since.is_some_and(|since| since > age)
    };
    let removed = (std::fs::read_dir(spools)?.flatten())
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(PREFIX))
        .filter(old)
        .filter(|entry| std::fs::remove_file(entry.path()).is_ok())
        .count();
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};

    use super::*;

    /// The names of the files in `dir`, in order.
    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = (fs::read_dir(dir).unwrap())
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// The start-up clean-up removes the viewer's own spool files older than a day, and nothing
    /// else: not a newer one, which another viewer may be reading, nor someone else's file.
    #[test]
    fn the_clean_up_removes_only_the_viewers_spools_older_than_a_day() {
        let dir = tempfile::tempdir().unwrap();
        let now = SystemTime::now();
        let day = Duration::from_secs(24 * 60 * 60);
        let hour = Duration::from_secs(60 * 60);
        for (name, age) in [
            ("viewer-spool-old", day + hour),
            ("viewer-spool-new", day - hour),
            ("other-old", day + hour),
        ] {
            let path = dir.path().join(name);
            let file = File::create(&path).unwrap();
            file.set_modified(now - age).unwrap();
        }
        let folder = dir.path().join("viewer-spool-folder");
        fs::create_dir(&folder).unwrap();
        File::open(&folder)
            .unwrap()
            .set_modified(now - day - hour)
            .unwrap();
        assert_eq!(clean(dir.path(), AGE, now).unwrap(), 1);
        assert_eq!(
            names(dir.path()),
            ["other-old", "viewer-spool-folder", "viewer-spool-new"]
        );
    }
}
