//! Which sidecar goes with a recording on disk, and the files it's made of: its hand-written TOML
//! file, then each file that includes. Whether they hold to the rules is `format::annotations`' to say.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use escapement_tickwave_format::annotations::{Included, generator_source, include_order, line_id};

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

/// What an agent's notes go by as a generator's, alone or with a name after a dash.
pub const AGENT: &str = "agent";

/// Whether generator `source`'s notes are an agent's, which writes each once: any other generator writes
/// its own again each time it runs.
pub fn is_agents(source: &str) -> bool {
    (source.strip_prefix(AGENT)).is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
}

/// Takes the notes of agents out of the files `included`, but for each file's first line, as the
/// hand-written file includes it all the same. Each file that had any, by its name, and how many.
pub fn take_agents(included: &mut [(String, String)]) -> Vec<(String, usize)> {
    let mut taken = Vec::new();
    for (name, text) in included {
        if !generator_source(text).is_some_and(|source| is_agents(&source)) {
            continue;
        }
        let head = lines(text).next().map(|line| format!("{line}\n"));
        let notes = lines(text).count().saturating_sub(1);
        if notes > 0 {
            *text = head.unwrap_or_default();
            taken.push((name.clone(), notes));
        }
    }
    taken
}

/// A note taken out of a generator's file (`take_note`), which `put_note` puts back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TakenNote {
    /// As `<source>/<id>`.
    pub id: String,
    file: String,
    /// Its line, and the place that had.
    at: usize,
    line: String,
}

/// Takes the note `id`, as `<source>/<id>`, out of the files `included`; None where none has it.
pub fn take_note(included: &mut [(String, String)], id: &str) -> Option<TakenNote> {
    let (source, own) = id.split_once('/')?;
    let of = |(_, text): &&mut (String, String)| generator_source(text).as_deref() == Some(source);
    let (file, text) = included.iter_mut().find(of)?;
    let (at, line) = line_of(text, own)?;
    let taken = TakenNote {
        id: id.to_owned(),
        file: file.clone(),
        at,
        line: line.to_owned(),
    };
    *text = with_line(text, at, "");
    Some(taken)
}

/// Puts `note` back in its file and its place, where that is among those `included` and has no note of
/// its id by now.
pub fn put_note(included: &mut [(String, String)], note: &TakenNote) {
    let Some((_, text)) = included.iter_mut().find(|(name, _)| *name == note.file) else {
        return;
    };
    let own = note.id.split_once('/').map_or("", |(_, own)| own);
    if line_of(text, own).is_some() {
        return;
    }
    let mut lines: Vec<String> = (text.split_inclusive('\n').map(str::to_owned)).collect();
    lines.insert(note.at.min(lines.len()), note.line.clone());
    // The last line may end without a line break, and be the last no more.
    let last = lines.len() - 1;
    for line in lines[..last]
        .iter_mut()
        .filter(|line| !line.ends_with('\n'))
    {
        line.push('\n');
    }
    *text = lines.concat();
}

/// The lines of a generator's file: a blank one is none.
pub fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().filter(|line| !line.trim().is_empty())
}

/// The line of a generator's file `text` that has the note `id`, its first line not among them, by its
/// place and as it reads.
pub fn line_of<'t>(text: &'t str, id: &str) -> Option<(usize, &'t str)> {
    (text.split_inclusive('\n').enumerate())
        .filter(|(_, line)| !line.trim().is_empty())
        .skip(1)
        .find(|(_, line)| line_id(line).as_deref() == Some(id))
}

/// `text` with its line `at`, counted from 0, in the place of the one there: "" takes that out.
pub fn with_line(text: &str, at: usize, line: &str) -> String {
    (text.split_inclusive('\n').enumerate())
        .map(|(k, old)| if k == at { line } else { old })
        .collect()
}

#[cfg(test)]
mod tests {
    use escapement_tickwave_format::writer::generator_file;

    use super::*;

    /// A generator's file of `source`, with a line for each of `ids`.
    fn generated(source: &str, ids: &[&str]) -> (String, String) {
        let id = format!("blake3:{}", "0".repeat(64)).parse().unwrap();
        let note = |id: &&str| format!("{{\"id\":\"{id}\",\"start\":1}}");
        let notes: Vec<String> = ids.iter().map(note).collect();
        let text = generator_file(source, None, id, &notes);
        (format!("{source}.jsonl"), text)
    }

    /// Those of a program that isn't an agent stay, and so does each file.
    #[test]
    fn agents_notes_are_taken_out_and_their_files_stay() {
        let mut files = [
            generated("agent", &["a", "b"]),
            generated("agents", &["a"]),
            generated("agent-uart", &["c"]),
            generated("agent-idle", &[]),
        ];
        let was = files.clone();
        let taken = take_agents(&mut files);
        let named = |name: &str, n| (name.to_owned(), n);
        assert_eq!(
            taken,
            [named("agent.jsonl", 2), named("agent-uart.jsonl", 1)]
        );
        assert_eq!(files[0], generated("agent", &[]));
        assert_eq!(files[1], was[1]);
        assert_eq!(files[2], generated("agent-uart", &[]));
        assert_eq!(files[3], was[3]);
    }

    /// The rest of its file stays byte for byte, blank lines too.
    #[test]
    fn one_note_is_taken_out_of_its_generators_file_alone() {
        let (name, text) = generated("agent", &["a", "b"]);
        let text = text.replacen("\n", "\n\n", 1);
        let mut files = [generated("swd", &["b"]), (name, text.clone())];
        assert!(take_note(&mut files, "agent/b").is_some());
        assert_eq!(files[0], generated("swd", &["b"]));
        assert_eq!(files[1].1, text.replace("{\"id\":\"b\",\"start\":1}\n", ""));
        let was = files.clone();
        for none in ["agent/b", "agent-uart/a", "a", "agent"] {
            assert!(take_note(&mut files, none).is_none(), "{none}");
        }
        assert_eq!(files, was);
    }

    /// A note put back is where it was, byte for byte, the last one too; and once its program has written
    /// the file anew, by then without it or with it, in the file as that is.
    #[test]
    fn a_note_taken_out_is_put_back_in_its_place() {
        let (name, text) = generated("agent", &["a", "b", "c"]);
        for text in [text.replacen("\n", "\n\n", 1), text.trim_end().to_owned()] {
            for id in ["agent/a", "agent/b", "agent/c"] {
                let was = [generated("swd", &["a"]), (name.clone(), text.clone())];
                let mut files = was.clone();
                let taken = take_note(&mut files, id).unwrap();
                assert_ne!(files, was);
                put_note(&mut files, &taken);
                assert_eq!(files, was, "{id}");
                put_note(&mut files, &taken);
                assert_eq!(files, was, "{id} is there already");
            }
        }
        let taken = take_note(&mut [(name.clone(), text.clone())], "agent/c").unwrap();
        let mut files = [(
            name.clone(),
            generated("agent", &["d"]).1.trim_end().to_owned(),
        )];
        put_note(&mut files, &taken);
        assert_eq!(files[0].1, generated("agent", &["d", "c"]).1);
        let mut other = [generated("swd", &["a"])];
        put_note(&mut other, &taken);
        assert_eq!(other[0], generated("swd", &["a"]), "its file is gone");
    }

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
