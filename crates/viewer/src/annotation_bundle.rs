//! The sidecar bundled in a recording's own file: read out of it, and written into a copy of it.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use escapement_tickwave_egui::view::{Bytes, Error};
use escapement_tickwave_files::{Original, Staged, same_file};
use escapement_tickwave_format::bundle::{Tail, bundled_tail};
use escapement_tickwave_format::decode::{DecodeError, FIRST_READ, Footer};
use escapement_tickwave_format::header::ContentId;
use escapement_tickwave_format::record::MAX_BUNDLE;
use escapement_tickwave_format::recut::Recutter;
use escapement_tickwave_format::writer::WriteOptions;
use escapement_tickwave_import::sidecar::beside;

use crate::sidecar::Sidecar;
use crate::source::Source;

/// Bytes read at a time from the recording copied.
const CHUNK: usize = 1 << 20;

/// Writes the recording `capture` holds, with `files` bundled in it, at `path`; over a file there
/// where `over`. The notes, as the new recording has them.
pub fn write(
    capture: &Source,
    path: &Path,
    expected: ContentId,
    files: BTreeMap<String, String>,
    over: bool,
) -> Result<Sidecar, Error> {
    let (out, notes) = bundled(capture, staged(capture, path, over)?, expected, files)?;
    out.place()?;
    Ok(notes)
}

/// Writes the recording `capture` holds at `path` as it is; over a file there where `over`.
pub fn copy(capture: &Source, path: &Path, expected: ContentId, over: bool) -> Result<(), Error> {
    let mut out = staged(capture, path, over)?;
    let source = capture.bytes()?;
    chunks(&*source, source.size()?, &mut |chunk| {
        Ok(out.write_all(chunk)?)
    })?;
    if footer(out.file())?.header.content_id != expected {
        return Err(io::Error::other("The capture changed while it was copied.").into());
    }
    Ok(out.place()?)
}

/// What becomes a copy of the recording `capture` holds, at `path`, over a file there where `over`.
fn staged(capture: &Source, path: &Path, over: bool) -> Result<Staged, Error> {
    if over && same_file(&capture.path(), path) {
        let why = "The copy can't take the place of the recording it copies.";
        return Err(io::Error::other(why).into());
    }
    match fs::symlink_metadata(path) {
        Ok(_) if over => {}
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "The destination already exists.",
            )
            .into());
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    Ok(match over {
        true => Staged::replacing(path)?,
        false => Staged::creating(path)?,
    })
}

/// Puts `files` in the recording at `path`, in the place of the notes `held` it had, None for none:
/// its data stays as it was, and so does the file until the new one is whole. Refused where it holds
/// other notes, as another program may have saved some there, or is written to meanwhile, and where
/// there is a sidecar beside it now, which is read instead of them. The notes, as the recording has
/// them now.
pub fn put_in(
    path: &Path,
    expected: ContentId,
    held: Option<&Sidecar>,
    files: BTreeMap<String, String>,
) -> Result<Sidecar, Error> {
    let changed = "The recording's notes changed on disk. Reopen it before saving.";
    let file = fs::File::open(path)?;
    let was = Original::of(&file)?;
    let there = notes(&footer(&file)?, &file)?;
    let texts = |notes: &Sidecar| (notes.hand.clone(), notes.files.clone());
    if there.as_ref().map(texts) != held.map(texts) {
        return Err(io::Error::other(changed).into());
    }
    let capture = Source::File(path.to_owned());
    let (out, notes) = bundled(&capture, Staged::replacing(path)?, expected, files)?;
    let placed = out.place_if(|| {
        if beside(path).is_file() {
            return Err(io::Error::other(
                "Another program has put a sidecar beside the recording, which is read instead of \
                 the notes in it. Save yours in a copy of the recording, then reopen this one.",
            ));
        }
        was.still_at(path)
    });
    match placed? {
        true => Ok(notes),
        false => Err(io::Error::other(changed).into()),
    }
}

/// The notes the recording in `bytes`, whose footer is `footer`, has bundled.
fn notes(footer: &Footer, bytes: &dyn Bytes) -> Result<Option<Sidecar>, Error> {
    let bundle = footer.read_sidecar_limited(|at, len| read(bytes, at, len), MAX_BUNDLE)?;
    let notes = bundle.map(|bundle| Sidecar::from_bundle(PathBuf::new(), bundle.files));
    Ok(notes.transpose().map_err(io::Error::other)?)
}

/// `out` with the recording `capture` holds and `files` bundled in it, checked, for the caller to
/// place, and those notes as it has them.
pub fn bundled(
    capture: &Source,
    mut out: Staged,
    expected: ContentId,
    files: BTreeMap<String, String>,
) -> Result<(Staged, Sidecar), Error> {
    let source = capture.bytes()?;
    let source = &*source;
    let head = footer(source)?;
    if head.header.content_id != expected {
        return Err(
            io::Error::other("The capture changed on disk. Reopen it before bundling.").into(),
        );
    }
    let footer_record = read(source, head.trailer.footer_offset, head.trailer.footer_len)?;
    let options = WriteOptions::default();
    let tail = bundled_tail(&footer_record, &head, files, options.level, |at, len| {
        read(source, at, len)
    })?;
    match tail {
        Tail::Append { keep, tail } => {
            chunks(source, keep, &mut |chunk| Ok(out.write_all(chunk)?))?;
            out.write_all(&tail)?;
        }
        Tail::Recut(files) => {
            let mut cut = Recutter::new(options);
            cut.sidecar(files);
            chunks(source, source.size()?, &mut |chunk| {
                cut.feed(chunk).map_err(io::Error::other)?;
                out.write_all(cut.output())?;
                cut.consume(cut.output().len());
                Ok(())
            })?;
            out.write_all(&cut.finish().map_err(io::Error::other)?.tail)?;
        }
    }
    let check = footer(out.file())?;
    if check.header.content_id != expected {
        return Err(io::Error::other("Bundling changed the capture's content ID.").into());
    }
    let notes = notes(&check, out.file())?
        .ok_or_else(|| io::Error::other("The saved capture has no annotation bundle."))?;
    Ok((out, notes))
}

/// The first `end` bytes of `source`, through `take` a chunk at a time.
fn chunks(
    source: &dyn Bytes,
    end: u64,
    take: &mut dyn FnMut(&[u8]) -> Result<(), Error>,
) -> Result<(), Error> {
    let mut chunk = vec![0; CHUNK];
    let mut at = 0;
    while at < end {
        let n = (end - at).min(CHUNK as u64) as usize;
        source
            .read_at(at, &mut chunk[..n])
            .map_err(|e| match e.kind() {
                io::ErrorKind::UnexpectedEof => {
                    io::Error::other("The capture changed while it was read.")
                }
                _ => e,
            })?;
        take(&chunk[..n])?;
        at += n as u64;
    }
    Ok(())
}

/// The files bundled in the recording `bytes` hold, of `footer`, by name.
pub fn files(
    bytes: &dyn Bytes,
    footer: &Footer,
) -> Result<Option<BTreeMap<String, String>>, Error> {
    footer.read_bundle(|offset, len| read(bytes, offset, len))
}

/// The footer of the recording `bytes` hold, read from its end.
pub fn footer(bytes: &dyn Bytes) -> Result<Footer, Error> {
    let size = bytes.size()?;
    let mut from = size.saturating_sub(FIRST_READ as u64);
    loop {
        let count = u32::try_from(size - from).map_err(io::Error::other)?;
        match Footer::parse(&read(bytes, from, count)?, size) {
            Ok(footer) => return Ok(footer),
            Err(DecodeError::NeedFrom(at)) if at < from => from = at,
            Err(error) => return Err(error.into()),
        }
    }
}

fn read(from: &dyn Bytes, offset: u64, length: u32) -> Result<Vec<u8>, Error> {
    let mut bytes = vec![0; length as usize];
    from.read_at(offset, &mut bytes)?;
    Ok(bytes)
}
