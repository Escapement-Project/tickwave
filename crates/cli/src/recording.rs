//! A recording as the commands open one: its footer, and whether a file is one at all.

use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use anyhow::{Result, bail};
use escapement_tickwave_format::decode::{DecodeError, Footer};
use escapement_tickwave_format::header::MAGIC;

/// The length of the recording open as `file`, and its footer. A failure names it `path`.
pub fn footer_of(file: &mut fs::File, path: &Path) -> Result<(u64, Footer)> {
    let len = file.metadata()?.len();
    match Footer::read(len, fetch(file)) {
        Ok(footer) => Ok((len, footer)),
        Err(e) if matches!(e.downcast_ref(), Some(DecodeError::Unfinished)) => bail!(
            "{}: {e}; `tickwave repair` finishes a recording cut off before its end",
            path.display()
        ),
        Err(e) => Err(e.context(format!("parsing {}", path.display()))),
    }
}

/// Reads `len` bytes of `file` from `at`.
pub fn fetch(file: &mut (impl Read + Seek)) -> impl FnMut(u64, u32) -> Result<Vec<u8>> + '_ {
    |at, len| {
        let mut bytes = vec![0; len as usize];
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(&mut bytes)?;
        Ok(bytes)
    }
}

/// Whether `path` is a tickwave recording: a file that starts with the magic.
pub fn is_recording(path: &Path) -> bool {
    let mut magic = [0; 8];
    fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut magic))
        .is_ok_and(|()| magic == MAGIC)
}
