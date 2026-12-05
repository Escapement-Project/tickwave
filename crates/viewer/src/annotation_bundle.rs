use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

use escapement_tickwave_egui::view::Error;
use escapement_tickwave_format::bundle::{Tail, bundled_tail};
use escapement_tickwave_format::decode::{DecodeError, FIRST_READ, Footer};
use escapement_tickwave_format::header::ContentId;
use escapement_tickwave_format::recut::Recutter;
use escapement_tickwave_format::writer::WriteOptions;

use crate::temporary_at;

pub fn write(
    capture: &Path,
    path: &Path,
    expected: ContentId,
    files: BTreeMap<String, String>,
) -> Result<(), Error> {
    match fs::symlink_metadata(path) {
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
    let mut source = File::open(capture)?;
    let head = footer(&mut source)?;
    if head.header.content_id != expected {
        return Err(
            io::Error::other("The capture changed on disk. Reopen it before bundling.").into(),
        );
    }
    let footer_record = read(
        &mut source,
        head.trailer.footer_offset,
        head.trailer.footer_len,
    )?;
    let options = WriteOptions::default();
    let tail = bundled_tail(&footer_record, &head, files, options.level, |at, len| {
        read(&mut source, at, len)
    })?;
    let mut out = temporary_at(path)?;
    source.rewind()?;
    match tail {
        Tail::Append { keep, tail } => {
            if io::copy(&mut source.take(keep), &mut out)? != keep {
                return Err(io::Error::other("The capture changed while it was read.").into());
            }
            out.write_all(&tail)?;
        }
        Tail::Recut(files) => {
            let mut cut = Recutter::new(options);
            cut.sidecar(files);
            let mut chunk = vec![0; 1 << 20];
            loop {
                let read = source.read(&mut chunk)?;
                if read == 0 {
                    break;
                }
                cut.feed(&chunk[..read]).map_err(io::Error::other)?;
                out.write_all(cut.output())?;
                cut.consume(cut.output().len());
            }
            out.write_all(&cut.finish().map_err(io::Error::other)?.tail)?;
        }
    }
    let check = footer(out.as_file_mut())?;
    if check.header.content_id != expected {
        return Err(io::Error::other("Bundling changed the capture's content ID.").into());
    }
    if check
        .read_bundle(|offset, len| read(out.as_file_mut(), offset, len))?
        .is_none()
    {
        return Err(io::Error::other("The saved capture has no annotation bundle.").into());
    }
    out.as_file().sync_all()?;
    out.persist_noclobber(path).map_err(|error| error.error)?;
    Ok(())
}

pub fn footer(file: &mut File) -> Result<Footer, Error> {
    let size = file.metadata()?.len();
    let mut from = size.saturating_sub(FIRST_READ as u64);
    loop {
        let count = u32::try_from(size - from).map_err(io::Error::other)?;
        match Footer::parse(&read(file, from, count)?, size) {
            Ok(footer) => return Ok(footer),
            Err(DecodeError::NeedFrom(at)) if at < from => from = at,
            Err(error) => return Err(error.into()),
        }
    }
}

fn read(file: &mut File, offset: u64, length: u32) -> Result<Vec<u8>, Error> {
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = vec![0; length as usize];
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}
