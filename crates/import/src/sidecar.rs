//! Which sidecar goes with a recording on disk, and the files it's made of: its hand-written TOML
//! file, then each file that includes. Whether they hold to the rules is `format::annotations`' to say.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use escapement_tickwave_format::annotations::{Included, include_order};

/// A sidecar's files by name: the hand-written file and its text, then each file it includes.
pub type Files = Vec<(String, String)>;

/// A sidecar read from disk.
#[derive(Debug)]
pub struct Read {
    pub files: Files,
    /// The included files that couldn't be read, by name, and why. `files` is without them, so a
    /// check of it names each as one that isn't provided.
    pub unread: Vec<(String, io::Error)>,
}

/// Where the sidecar of the recording at `recording` stands: beside it, as
/// `<stem>.annotations.toml`.
pub fn beside(recording: &Path) -> PathBuf {
    let mut name = recording.file_stem().unwrap_or_default().to_owned();
    name.push(".annotations.toml");
    recording.with_file_name(name)
}

/// The sidecar beside the recording at `recording`, where there is one.
pub fn found(recording: &Path) -> Option<PathBuf> {
    Some(beside(recording)).filter(|b| b.is_file())
}

/// Whether an include named `name` is a file beside the sidecar. No other is ever read, so a bundle
/// carries nothing from outside the sidecar's folder.
pub fn is_beside(name: &str) -> bool {
    // `C:name` is on Windows a file of another folder with no separator in its name.
    !name.contains(['/', '\\']) && Path::new(name).file_name() == Some(OsStr::new(name))
}

/// The sidecar whose hand-written file is at `sidecar`.
pub fn read(sidecar: &Path) -> io::Result<Read> {
    Ok(with_includes(sidecar, fs::read_to_string(sidecar)?))
}

/// The sidecar at `sidecar` with `hand` as its hand-written file's text, and the files that includes
/// read from beside it.
pub fn with_includes(sidecar: &Path, hand: String) -> Read {
    // A TOML error here is reported by a check, with the rest.
    let names = include_order(&hand).unwrap_or_default();
    let name = sidecar.file_name().unwrap_or_default();
    let mut files = vec![(name.to_string_lossy().into_owned(), hand)];
    let mut unread = Vec::new();
    for name in names.into_iter().filter(|n| is_beside(n)) {
        match fs::read_to_string(sidecar.with_file_name(&name)) {
            Ok(text) => files.push((name, text)),
            Err(e) => unread.push((name, e)),
        }
    }
    Read { files, unread }
}

/// The files a sidecar includes, after its hand-written file, as the readers take them.
pub fn included(files: &[(String, String)]) -> Vec<Included<'_>> {
    (files[1..].iter())
        .map(|(name, text)| Included { name, text })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(read: &Read) -> Vec<&str> {
        read.files.iter().map(|(name, _)| &**name).collect()
    }

    #[test]
    fn a_recordings_sidecar_takes_its_stem_whatever_the_end_is() {
        for (recording, sidecar) in [
            ("a/swd.tickwave", "a/swd.annotations.toml"),
            ("a/swd.2.tickwave", "a/swd.2.annotations.toml"),
            ("swd.sr", "swd.annotations.toml"),
            ("a/swd", "a/swd.annotations.toml"),
        ] {
            assert_eq!(beside(Path::new(recording)), Path::new(sidecar));
        }
    }

    #[test]
    fn only_a_file_is_a_sidecar_found() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("swd.tickwave");
        assert_eq!(found(&recording), None);
        fs::create_dir(beside(&recording)).unwrap();
        assert_eq!(found(&recording), None);
        fs::remove_dir(beside(&recording)).unwrap();
        fs::write(beside(&recording), "").unwrap();
        assert_eq!(found(&recording), Some(beside(&recording)));
    }

    /// An include that isn't there or doesn't read costs its own lines alone, and one that names
    /// another folder isn't tried.
    #[test]
    fn an_include_that_doesnt_read_is_left_out_and_said() {
        let dir = tempfile::tempdir().unwrap();
        let inner = dir.path().join("inner");
        fs::create_dir(&inner).unwrap();
        fs::write(dir.path().join("out.jsonl"), "{}\n").unwrap();
        fs::write(inner.join("here.jsonl"), "{}\n").unwrap();
        fs::write(inner.join("odd.jsonl"), [0xff, 0xfe]).unwrap();
        let sidecar = inner.join("notes.toml");
        fs::write(
            &sidecar,
            r#"include = ["gone.jsonl", "../out.jsonl", "..", "", "odd.jsonl", "here.jsonl"]"#,
        )
        .unwrap();
        let read = read(&sidecar).unwrap();
        assert_eq!(names(&read), ["notes.toml", "here.jsonl"]);
        let unread: Vec<_> = (read.unread.iter())
            .map(|(name, e)| (&**name, e.kind()))
            .collect();
        assert_eq!(
            unread,
            [
                ("gone.jsonl", io::ErrorKind::NotFound),
                ("odd.jsonl", io::ErrorKind::InvalidData)
            ]
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_drives_name_isnt_beside() {
        assert!(!is_beside("C:secret.jsonl"));
    }

    #[test]
    fn a_hand_written_file_that_isnt_toml_still_reads() {
        let read = with_includes(Path::new("notes.toml"), "include = [".into());
        assert_eq!(names(&read), ["notes.toml"]);
    }
}
