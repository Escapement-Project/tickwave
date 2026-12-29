//! `tickwave bundle`: a recording's sidecar put inside a copy of it, or a copy compared with the
//! one that would write.

use std::collections::HashSet;
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use anyhow::{Context, Result, bail};
use escapement_tickwave_files::{Original, same_file};
use escapement_tickwave_format::annotations::{
    Annotation, Checked, Pending, generator_source, resolve_lenient,
};
use escapement_tickwave_format::bundle::Tail;
use escapement_tickwave_format::decode::{DecodeError, FIRST_READ, Footer};
use escapement_tickwave_format::header::TRAILER_LEN;
use escapement_tickwave_format::recut::Recutter;
use escapement_tickwave_format::writer::WriteOptions;
use escapement_tickwave_import::convert::Settings;
use escapement_tickwave_import::repair::listed;
use tracing::{info, warn};

use crate::output::{copy_then, write_atomically};
use crate::recording::{footer_of, read_footer};
use crate::sidecar::{
    SidecarFiles, included, is_agents, load_sidecar, read_sidecar, reported, resolve_bundled,
    say_later,
};
use crate::words::{annotations, complain};
use crate::{Exit, TARGET, record};

/// Bundles `sidecar` into `recording` at `output`, or, for `--check`, compares `recording` with the
/// copy that would write. The notes of agents are left out unless `agents`.
pub fn run(
    recording: &Path,
    sidecar: &Path,
    output: Option<&Path>,
    agents: bool,
    check: bool,
) -> Result<()> {
    match output {
        Some(output) if !check => bundle_file(recording, sidecar, output, agents),
        _ => bundle_check(recording, sidecar, agents),
    }
}

/// Each file of an agent's that had notes, by its name, and how many.
type Taken = Vec<(String, usize)>;

/// Takes the notes of agents out of a sidecar's `files`, but for each file's first line, as the
/// hand-written file includes it all the same.
fn take_agents(files: &mut SidecarFiles) -> Taken {
    let mut taken = Vec::new();
    for (name, text) in &mut files[1..] {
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

/// The lines of a generator's file: a blank one is none.
fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().filter(|line| !line.trim().is_empty())
}

/// Whether `bundle`, what a recording bundles, is the sidecar `files` as a bundle has it, with the
/// notes of agents or without.
pub fn alike(bundle: &SidecarFiles, files: &SidecarFiles) -> bool {
    let same = |files: &SidecarFiles| {
        let of = |name| files[1..].iter().find(|(n, _)| n == name);
        bundle.len() == files.len()
            && bundle[0].1 == files[0].1
            && (bundle[1..].iter())
                .all(|(name, text)| of(name).is_some_and(|(_, t)| lines(t).eq(lines(text))))
    };
    let mut without = files.clone();
    take_agents(&mut without);
    same(files) || same(&without)
}

/// The sidecar at `sidecar`, whose `files` check as `checked`, as it's to be bundled, and what was taken
/// out of it.
fn to_bundle(
    head: &Footer,
    sidecar: &Path,
    (checked, mut files): (Checked, SidecarFiles),
    agents: bool,
) -> Result<(Checked, SidecarFiles, Taken)> {
    let taken = match agents {
        true => Vec::new(),
        false => take_agents(&mut files),
    };
    if taken.is_empty() {
        return Ok((checked, files, taken));
    }
    let checked = reported(sidecar, resolve_bundled(&head.header, &files)).context(LEANS)?;
    Ok((checked, files, taken))
}

/// Why a sidecar that checks doesn't without the notes of agents.
const LEANS: &str = "without the notes of agents, which bundle leaves out, the sidecar doesn't check. \
                     --agent-notes takes them in";

/// The copy bundling a sidecar's files into a recording writes, to compare: the recording's first
/// `keep` bytes, then `tail`; or, where the recording is written again, a file of its own and its
/// length.
enum Bundled {
    Append { keep: u64, tail: Vec<u8> },
    Whole(fs::File, u64),
}

impl Bundled {
    /// What bundling `files` into `recording`, open as `file`, with footer `head`, writes. A copy written
    /// again goes to a file of its own, as a recorder's file runs to gigabytes.
    fn of(
        recording: &Path,
        file: &mut fs::File,
        head: &Footer,
        files: SidecarFiles,
    ) -> Result<Self> {
        Ok(match bundled_tail(file, head, files)? {
            Tail::Append { keep, tail } => Self::Append { keep, tail },
            Tail::Recut(files) => {
                let mut out = tempfile::tempfile().context("a temporary file for the copy")?;
                let mut writer = std::io::BufWriter::new(&mut out);
                recut_with_sidecar(recording, file, files, &mut writer)?;
                writer.flush()?;
                drop(writer);
                let len = out.seek(SeekFrom::End(0))?;
                Self::Whole(out, len)
            }
        })
    }

    fn len(&self) -> u64 {
        match self {
            Bundled::Append { keep, tail } => keep + tail.len() as u64,
            Bundled::Whole(_, len) => *len,
        }
    }

    /// Reads `len` bytes of the copy from `at`, the recording's bytes from `file`.
    fn fetch<'a>(
        &'a mut self,
        file: &'a mut fs::File,
    ) -> impl FnMut(u64, u32) -> Result<Vec<u8>> + 'a {
        let total = self.len();
        move |at, len| {
            let end = at
                .checked_add(u64::from(len))
                .filter(|&e| e <= total)
                .with_context(|| format!("bytes {at} to {at} + {len} past the copy's end"))?;
            match &mut *self {
                Bundled::Whole(copy, _) => record::fetch(copy)(at, len),
                Bundled::Append { keep, tail } => {
                    let mut out = Vec::with_capacity(len as usize);
                    if at < *keep {
                        let upto = end.min(*keep);
                        out.extend(record::fetch(file)(at, (upto - at) as u32)?);
                    }
                    if end > *keep {
                        let from = (at.max(*keep) - *keep) as usize;
                        out.extend_from_slice(&tail[from..(end - *keep) as usize]);
                    }
                    Ok(out)
                }
            }
        }
    }

    /// The copy's footer, the recording's bytes read from `file`.
    fn footer(&mut self, file: &mut fs::File) -> Result<Footer> {
        let len = self.len();
        let mut fetch = self.fetch(file);
        let mut from = len.saturating_sub(FIRST_READ as u64);
        loop {
            let tail = fetch(from, (len - from) as u32)?;
            match Footer::parse(&tail, len) {
                Ok(footer) => return Ok(footer),
                Err(DecodeError::NeedFrom(at)) if at < from => from = at,
                Err(e) => return Err(e).context("parsing the copy's footer"),
            }
        }
    }
}

/// What bundling `files` into the recording open as `file`, with footer `head`, changes, at the
/// converter's level.
fn bundled_tail(file: &mut fs::File, head: &Footer, files: SidecarFiles) -> Result<Tail> {
    let footer_record = record::fetch(file)(head.trailer.footer_offset, head.trailer.footer_len)?;
    escapement_tickwave_format::bundle::bundled_tail(
        &footer_record,
        head,
        files.into_iter().collect(),
        bundle_level(),
        record::fetch(file),
    )
}

/// A sidecar is small, and read once: bundled at the converter's level.
fn bundle_level() -> i32 {
    Settings::default().level
}

/// Writes the recording at `recording`, open as `file`, again into `out` through a `Recutter`
/// with `files` as its sidecar, a megabyte at a time.
fn recut_with_sidecar(
    recording: &Path,
    file: &mut fs::File,
    files: std::collections::BTreeMap<String, String>,
    out: &mut dyn Write,
) -> Result<()> {
    let mut recutter = Recutter::new(WriteOptions::default().with_level(bundle_level()));
    recutter.sidecar(files);
    file.seek(SeekFrom::Start(0))?;
    let mut chunk = vec![0; 1 << 20];
    loop {
        let n = file.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        recutter
            .feed(&chunk[..n])
            .with_context(|| format!("reading {}", recording.display()))?;
        out.write_all(recutter.output())?;
        let written = recutter.output().len();
        recutter.consume(written);
    }
    out.write_all(&recutter.finish()?.tail)?;
    Ok(())
}

/// The ids of the annotations the recording at `path` bundles that aren't among `kept`, the sidecar
/// to go in their place.
fn replaced_ids(
    path: &Path,
    file: &mut fs::File,
    head: &Footer,
    kept: &Checked,
) -> Result<Vec<String>> {
    let Some((_, files)) = record::bundled(path, file, head)? else {
        return Ok(Vec::new());
    };
    let held = resolve_lenient(&files[0].1, &included(&files), &head.header, None);
    let kept: HashSet<&str> = ids(&kept.annotations, &kept.pending).collect();
    Ok(ids(&held.annotations, &held.pending)
        .filter(|id| !kept.contains(id))
        .map(str::to_owned)
        .collect())
}

/// The ids of a sidecar's annotations, then of its aliases of decoded items.
fn ids<'a>(
    annotations: &'a [Annotation],
    pending: &'a [(usize, Pending)],
) -> impl Iterator<Item = &'a str> {
    (annotations.iter().map(|a| &*a.id)).chain(pending.iter().map(|(_, a)| &*a.id))
}

/// Bundles `sidecar` into `recording` at `output`, which can be `recording` itself. Then it is an
/// error, and stays, where another recording took its place meanwhile.
pub fn bundle_file(recording: &Path, sidecar: &Path, output: &Path, agents: bool) -> Result<()> {
    crate::output::check(output, [sidecar])?;
    let in_place = same_file(output, recording);
    let mut id = None;
    let mut tries = 0..crate::output::TRIES;
    let (resolved, replaced, taken) = loop {
        if tries.next().is_none() {
            return Err(crate::output::changing(recording));
        }
        let (mut file, _, head) = read_footer(recording)?;
        let original = Original::of(&file)?;
        if *id.get_or_insert(head.header.content_id) != head.header.content_id {
            return Err(crate::output::replaced(recording));
        }
        let loaded = load_sidecar(&head.header, recording, sidecar)?;
        let (resolved, files, taken) = to_bundle(&head, sidecar, loaded, agents)?;
        let replaced = replaced_ids(recording, &mut file, &head, &resolved)?;
        let tail = bundled_tail(&mut file, &head, files)?;
        let bundle = |out: &mut fs::File| {
            match tail {
                Tail::Append { keep, tail } => copy_then(&mut file, keep, &tail, out)?,
                // A recorder's file: its annotations are written again in parts with the copy.
                Tail::Recut(files) => recut_with_sidecar(recording, &mut file, files, out)?,
            }
            let (_, check) = footer_of(out, output)?;
            if check.header.content_id != head.header.content_id {
                bail!("bundling changed the content id");
            }
            Ok(())
        };
        if !in_place {
            write_atomically(output, bundle)?;
            break (resolved, replaced, taken);
        }
        if crate::output::update(output, &original, bundle)? {
            break (resolved, replaced, taken);
        }
    };
    info!(
        target: TARGET,
        "{}: {} with {}",
        output.display(),
        recording.display(),
        annotations((resolved.annotations.len() + resolved.pending.len()) as u64)
    );
    for (name, notes) in taken {
        info!(
            target: TARGET,
            "{}: without {} of an agent's, in {name}. --agent-notes takes them in",
            output.display(),
            annotations(notes as u64)
        );
    }
    if !replaced.is_empty() {
        warn!(
            target: TARGET,
            "{}: left out what {} held and {} doesn't: {}",
            output.display(),
            recording.display(),
            sidecar.display(),
            listed(&replaced)
        );
    }
    Ok(())
}

/// `bundle --check`: whether the recording is alike, but for both files' auxiliary records, to
/// the copy bundling the sidecar into it would write (FORMAT.md, "Files alike but for their
/// auxiliary records"). Fails with `record::STALE_EXIT` where they differ, saying where. The
/// recording is a bundle of the one the sidecar names, so its name isn't held against it.
fn bundle_check(recording: &Path, sidecar: &Path, agents: bool) -> Result<()> {
    use escapement_tickwave_format::auxiliary::{Segment, auxiliary_free};
    let (mut file, _, head) = read_footer(recording)?;
    let files = read_sidecar(sidecar)?;
    say_later(sidecar, &files);
    let checked = reported(sidecar, resolve_bundled(&head.header, &files))?;
    let (_, files, _) = to_bundle(&head, sidecar, (checked, files), agents)?;
    let mut copy = Bundled::of(recording, &mut file, &head, files)?;
    let footer_record =
        record::fetch(&mut file)(head.trailer.footer_offset, head.trailer.footer_len)?;
    let ours = auxiliary_free(&footer_record, &head, record::fetch(&mut file))?;
    let mut copy_file = file.try_clone()?;
    let copy_head = copy.footer(&mut copy_file)?;
    let copy_record = copy.fetch(&mut copy_file)(
        copy_head.trailer.footer_offset,
        copy_head.trailer.footer_len,
    )?;
    let theirs = auxiliary_free(&copy_record, &copy_head, copy.fetch(&mut copy_file))?;
    let differ = |why: String| -> Result<()> {
        complain(format_args!(
            "{}: differs from the copy bundling {} would write: {why}",
            recording.display(),
            sidecar.display()
        ));
        Err(Exit(record::STALE_EXIT).into())
    };
    let (ours, theirs) = match (ours, theirs) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(why), _) => return differ(format!("the recording is alike to no file: {why}")),
        (_, Err(why)) => return differ(format!("the copy is alike to no file: {why}")),
    };
    let total: u64 = (ours.iter())
        .map(|s| match s {
            Segment::File { len, .. } => *len,
            Segment::Bytes(b) => b.len() as u64,
        })
        .sum();
    let tail_len = match ours.last() {
        Some(Segment::Bytes(b)) => b.len() as u64,
        _ => 0,
    };
    let at = first_difference(
        &ours,
        &mut record::fetch(&mut file),
        &theirs,
        &mut copy.fetch(&mut copy_file),
    )?;
    if let Some(at) = at {
        let part = if at >= total {
            "past the recording's end".to_owned()
        } else if at < total - tail_len {
            "in its records".to_owned()
        } else if at < total - TRAILER_LEN as u64 {
            "in its footer".to_owned()
        } else {
            "in its trailer".to_owned()
        };
        return differ(format!(
            "at byte {at} of their auxiliary-free forms, {part}"
        ));
    }
    info!(
        target: TARGET,
        "{}: carries {} as it is, but for its auxiliary records",
        recording.display(),
        sidecar.display()
    );
    Ok(())
}

/// Where two auxiliary-free forms first differ, each read through its fetch; None where they are
/// equal, byte for byte.
fn first_difference(
    a: &[escapement_tickwave_format::auxiliary::Segment],
    fa: &mut dyn FnMut(u64, u32) -> Result<Vec<u8>>,
    b: &[escapement_tickwave_format::auxiliary::Segment],
    fb: &mut dyn FnMut(u64, u32) -> Result<Vec<u8>>,
) -> Result<Option<u64>> {
    let mut ra = Form::new(a);
    let mut rb = Form::new(b);
    let mut at = 0u64;
    loop {
        let x = ra.read(1 << 20, fa)?;
        let y = rb.read(1 << 20, fb)?;
        if let Some(k) = x.iter().zip(&y).position(|(p, q)| p != q) {
            return Ok(Some(at + k as u64));
        }
        if x.len() != y.len() {
            return Ok(Some(at + x.len().min(y.len()) as u64));
        }
        if x.is_empty() {
            return Ok(None);
        }
        at += x.len() as u64;
    }
}

/// A reader of an auxiliary-free form, from its start.
struct Form<'a> {
    segments: &'a [escapement_tickwave_format::auxiliary::Segment],
    /// The segment under way, and how far into it.
    k: usize,
    into: u64,
}

impl<'a> Form<'a> {
    fn new(segments: &'a [escapement_tickwave_format::auxiliary::Segment]) -> Self {
        Self {
            segments,
            k: 0,
            into: 0,
        }
    }

    /// The form's next `n` bytes, fewer only at its end.
    fn read(
        &mut self,
        n: usize,
        fetch: &mut dyn FnMut(u64, u32) -> Result<Vec<u8>>,
    ) -> Result<Vec<u8>> {
        use escapement_tickwave_format::auxiliary::Segment;
        let mut out = Vec::with_capacity(n);
        while out.len() < n && self.k < self.segments.len() {
            let want = (n - out.len()) as u64;
            let (left, got) = match &self.segments[self.k] {
                Segment::File { at, len } => {
                    let take = want.min(len - self.into);
                    (len - self.into, fetch(at + self.into, take as u32)?)
                }
                Segment::Bytes(bytes) => {
                    let from = self.into as usize;
                    let take = (want as usize).min(bytes.len() - from);
                    (
                        (bytes.len() - from) as u64,
                        bytes[from..from + take].to_vec(),
                    )
                }
            };
            self.into += got.len() as u64;
            out.extend_from_slice(&got);
            if got.len() as u64 == left {
                self.k += 1;
                self.into = 0;
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use escapement_tickwave_format::writer::generator_file;

    use super::*;

    /// A recorder's file, its markers in records and in parts before its last pages, bundled
    /// with another sidecar: the copy is written again with that sidecar's annotations alone.
    #[test]
    fn bundling_a_recorders_file_writes_it_again_with_the_sidecar_given() {
        use escapement_tickwave_format::reader::{Event, Reader};
        let dir = tempfile::tempdir().unwrap();
        let fixture =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures/energy.tickwave");
        let recording = dir.path().join("energy.tickwave");
        fs::copy(&fixture, &recording).unwrap();
        let (_, _, head) = read_footer(&recording).unwrap();
        let id = head.header.content_id;
        let hand = format!(
            "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\ninclude = \
             [\"energy.notes.jsonl\"]\n"
        );
        let notes = generator_file("notes", None, id, &[r#"{"id":"n/1","start":100}"#.into()]);
        let sidecar = dir.path().join("energy.annotations.toml");
        fs::write(&sidecar, &hand).unwrap();
        fs::write(dir.path().join("energy.notes.jsonl"), &notes).unwrap();
        let output = dir.path().join("shared.tickwave");
        bundle_file(&recording, &sidecar, &output, false).unwrap();
        let bytes = fs::read(&output).unwrap();
        let footer = Footer::parse_file(&bytes).unwrap();
        assert_eq!(footer.header.content_id, id);
        let files = footer
            .read_sidecar(escapement_tickwave_format::decode::from_memory(&bytes))
            .unwrap()
            .unwrap()
            .files;
        assert_eq!(
            files,
            [
                ("energy.annotations.toml".to_owned(), hand),
                ("energy.notes.jsonl".to_owned(), notes)
            ]
            .into()
        );
        let mut r = Reader::default();
        r.feed(&bytes);
        while let Some(e) = r.next_event().unwrap() {
            assert!(!matches!(e, Event::Annotation(_)), "a record left in");
        }
    }
}
