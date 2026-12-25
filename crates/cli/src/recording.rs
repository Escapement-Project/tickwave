//! A recording as the commands open one: its footer, and whether a file is one at all.

use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use anyhow::{Context, Result, bail};
use escapement_tickwave_format::decode::{DecodeError, FIRST_READ, Footer};
use escapement_tickwave_format::header::MAGIC;

use crate::input::{READS_RECORDINGS, needs_recording};

/// The recording at `path`, open, its length, and its footer, read from its end. A capture there is
/// refused with the command that converts it.
pub fn read_footer(path: &Path) -> Result<(fs::File, u64, Footer)> {
    needs_recording(path, READS_RECORDINGS)?;
    let mut file = fs::File::open(path).with_context(|| format!("reading {}", path.display()))?;
    let (len, footer) = footer_of(&mut file, path)?;
    Ok((file, len, footer))
}

/// The length of the recording open as `file`, and its footer. A failure names it `path`.
pub fn footer_of(file: &mut fs::File, path: &Path) -> Result<(u64, Footer)> {
    let len = file.metadata()?.len();
    let mut from = len.saturating_sub(FIRST_READ as u64);
    loop {
        file.seek(SeekFrom::Start(from))?;
        let mut tail = Vec::new();
        file.read_to_end(&mut tail)?;
        match Footer::parse(&tail, len) {
            Ok(footer) => return Ok((len, footer)),
            Err(DecodeError::NeedFrom(at)) if at < from => from = at,
            Err(DecodeError::Unfinished) => bail!(
                "{}: {}; `tickwave repair` finishes a recording cut off before its end",
                path.display(),
                DecodeError::Unfinished
            ),
            Err(e) => return Err(e).with_context(|| format!("parsing {}", path.display())),
        }
    }
}

/// Whether `path` is a tickwave recording: a file that starts with the magic.
pub fn is_recording(path: &Path) -> bool {
    let mut magic = [0; 8];
    fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut magic))
        .is_ok_and(|()| magic == MAGIC)
}
