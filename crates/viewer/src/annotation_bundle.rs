use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

use escapement_tickwave_egui::view::{Bytes, Error};
use escapement_tickwave_files::{Staged, same_file};
use escapement_tickwave_format::bundle::{Tail, bundled_tail};
use escapement_tickwave_format::decode::{DecodeError, FIRST_READ, Footer};
use escapement_tickwave_format::header::ContentId;
use escapement_tickwave_format::recut::Recutter;
use escapement_tickwave_format::writer::WriteOptions;

use crate::source::Source;

/// Bytes read at a time from the recording copied.
const CHUNK: usize = 1 << 20;

pub fn write(
    capture: &Source,
    path: &Path,
    expected: ContentId,
    files: BTreeMap<String, String>,
    over: bool,
) -> Result<(), Error> {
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
    let out = match over {
        true => Staged::replacing(path)?,
        false => Staged::creating(path)?,
    };
    bundled(capture, out, expected, files)?.place()?;
    Ok(())
}

/// `out` with the recording `capture` holds and `files` bundled in it, checked, for the caller to
/// place.
pub fn bundled(
    capture: &Source,
    mut out: Staged,
    expected: ContentId,
    files: BTreeMap<String, String>,
) -> Result<Staged, Error> {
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
    if self::files(out.file(), &check)?.is_none() {
        return Err(io::Error::other("The saved capture has no annotation bundle.").into());
    }
    Ok(out)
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
