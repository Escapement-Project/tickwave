//! The sidecar bundled in a recording's own file: read out of it, and written into a copy of it.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use escapement_tickwave_egui::view::{Bytes, Error};
use escapement_tickwave_files::{Original, Staged, same_file};
use escapement_tickwave_format::auxiliary::place_decode_record;
use escapement_tickwave_format::bundle::{Tail, bundled_tail};
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::header::ContentId;
use escapement_tickwave_format::record::MAX_BUNDLE;
use escapement_tickwave_format::recut::Recutter;
use escapement_tickwave_format::writer::WriteOptions;
use escapement_tickwave_import::sidecar::beside;
use escapement_tickwave_words::tr;

use crate::folders::filename;
use crate::sidecar::Sidecar;
use crate::source::Source;

/// Bytes read at a time from the recording copied.
const CHUNK: usize = 1 << 20;

/// What a recording is written with: the files of its sidecar, and its decode record, framing included.
pub struct Within {
    pub files: BTreeMap<String, String>,
    pub record: Option<Vec<u8>>,
}

impl From<BTreeMap<String, String>> for Within {
    fn from(files: BTreeMap<String, String>) -> Self {
        Self {
            files,
            record: None,
        }
    }
}

/// Writes the recording `capture` holds, with what is to be `within` it, or as it is where nothing is,
/// at `path`; over a file there where `over`. The notes, as the new recording has them.
pub fn write(
    capture: &Source,
    path: &Path,
    expected: ContentId,
    within: Option<Within>,
    over: bool,
) -> Result<Option<Sidecar>, Error> {
    let (out, notes) = written(capture, staged(capture, path, over)?, expected, within)?;
    out.place()?;
    Ok(notes)
}

/// `out` with the recording `capture` holds as `write` writes it, for the caller to place, and its
/// notes.
fn written(
    capture: &Source,
    mut out: Staged,
    expected: ContentId,
    within: Option<Within>,
) -> Result<(Staged, Option<Sidecar>), Error> {
    if let Some(Within { files, record }) = within {
        let (mut out, notes) = bundled(capture, out, expected, files)?;
        if let Some(record) = record {
            put_record(out.file(), &record)?;
        }
        return Ok((out, Some(notes)));
    }
    let source = capture.bytes()?;
    chunks(&*source, source.size()?, &mut |chunk| {
        Ok(out.write_all(chunk)?)
    })?;
    if footer(out.file())?.header.content_id != expected {
        return Err(io::Error::other(tr!("The capture changed while it was copied.")).into());
    }
    Ok((out, None))
}

/// What becomes a copy of the recording `capture` holds, at `path`, over a file there where `over`.
fn staged(capture: &Source, path: &Path, over: bool) -> Result<Staged, Error> {
    if over && same_file(&capture.path(), path) {
        let why = tr!("The copy can't take the place of the recording it copies.");
        return Err(io::Error::other(why).into());
    }
    match fs::symlink_metadata(path) {
        Ok(_) if over => {}
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                tr!("The destination already exists."),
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

/// A recording's file as a Save left it, or as it was opened.
#[derive(Clone, Debug)]
pub struct Filed {
    pub at: PathBuf,
    pub id: ContentId,
    /// The notes it has, None for none.
    pub held: Option<Arc<Sidecar>>,
}

/// Puts what is to be `within` it in the recording's file `of`, in the place of what it had, or has the
/// file be the recording `now` holds, of its content id, with that in it, or as it is with None. The
/// file stays as it was until the new one is whole. Refused where it isn't as `of` says, as another
/// program may have saved notes there, or is written to meanwhile, and where there is a sidecar beside
/// it now, which is read instead of them. The notes, as the recording has them now.
pub fn put_in(
    of: &Filed,
    now: Option<(&Source, ContentId)>,
    within: Option<Within>,
) -> Result<Option<Sidecar>, Error> {
    let path = &*of.at;
    let changed = match now {
        // Reopened, it would be without what is to go into it.
        Some(_) => tr!(
            "{file} changed on disk since you saved it. Save yours in a copy of the recording.",
            file = filename(path)
        ),
        None => tr!("The recording's notes changed on disk. Reopen it before saving.").to_owned(),
    };
    let file = fs::File::open(path)?;
    let was = Original::of(&file)?;
    let head = footer(&file)?;
    let there = notes(&head, &file)?;
    let texts = |notes: &Sidecar| (notes.hand.clone(), notes.files.clone());
    // Where its notes alone change, `bundled` holds it to its content id.
    if there.as_ref().map(texts) != of.held.as_deref().map(texts)
        || now.is_some() && head.header.content_id != of.id
    {
        return Err(io::Error::other(changed).into());
    }
    let itself = Source::File(path.to_owned());
    let (capture, expected) = now.unwrap_or((&itself, of.id));
    let (out, notes) = written(capture, Staged::replacing(path)?, expected, within)?;
    let placed = out.place_if(|| {
        if beside(path).is_file() {
            return Err(io::Error::other(tr!(
                "Another program has put a sidecar beside the recording, which is read instead of \
                 the notes in it. Save yours in a copy of the recording, then reopen this one."
            )));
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
        return Err(io::Error::other(tr!(
            "The capture changed on disk. Reopen it before bundling."
        ))
        .into());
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
        return Err(io::Error::other(tr!("Bundling changed the capture's content ID.")).into());
    }
    let notes = notes(&check, out.file())?
        .ok_or_else(|| io::Error::other(tr!("The saved capture has no annotation bundle.")))?;
    Ok((out, notes))
}

/// Puts the decode record `record` in the recording that `out` holds.
fn put_record(out: &mut fs::File, record: &[u8]) -> Result<(), Error> {
    let head = footer(&*out)?;
    let own = read(&*out, head.trailer.footer_offset, head.trailer.footer_len)?;
    let placed = place_decode_record(&own, &head, Some(record), |at, len| read(&*out, at, len))?;
    out.set_len(placed.keep)?;
    out.seek(SeekFrom::Start(placed.keep))?;
    out.write_all(&placed.tail)?;
    footer(&*out).map(drop)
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
                    io::Error::other(tr!("The capture changed while it was read."))
                }
                _ => e,
            })?;
        take(&chunk[..n])?;
        at += n as u64;
    }
    Ok(())
}

/// The files of the sidecar in the recording `bytes` hold, of `footer`, by name, with every note that
/// programs wrote. To bundle others in their place takes out of it what those lack.
pub fn whole(
    bytes: &dyn Bytes,
    footer: &Footer,
) -> Result<Option<BTreeMap<String, String>>, Error> {
    let sidecar = footer.read_sidecar(|offset, len| read(bytes, offset, len))?;
    Ok(sidecar.map(|sidecar| sidecar.files))
}

/// The files bundled in the recording `bytes` hold, of `footer`, by name: the hand-written one, and of
/// the others no more than how they begin.
pub fn files(
    bytes: &dyn Bytes,
    footer: &Footer,
) -> Result<Option<BTreeMap<String, String>>, Error> {
    footer.read_bundle(|offset, len| read(bytes, offset, len))
}

/// The footer of the recording `bytes` hold, read from its end.
pub fn footer(bytes: &dyn Bytes) -> Result<Footer, Error> {
    Footer::read(bytes.size()?, |offset, len| read(bytes, offset, len))
}

pub fn read(from: &dyn Bytes, offset: u64, length: u32) -> Result<Vec<u8>, Error> {
    let mut bytes = vec![0; length as usize];
    from.read_at(offset, &mut bytes)?;
    Ok(bytes)
}
