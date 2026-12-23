//! How the commands write a file: whole, or not at all.

use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use anyhow::{Context, Result, bail};
use escapement_tickwave_files::Staged;

/// Writes `path` through `write`, which may read back what it wrote. On an error, `write`'s or its
/// own, `path` is as it was.
pub fn write_atomically<T>(
    path: &Path,
    write: impl FnOnce(&mut fs::File) -> Result<T>,
) -> Result<T> {
    let writing = || format!("writing {}", path.display());
    let mut staged = Staged::replacing(path).with_context(writing)?;
    let written = write(staged.file())?;
    staged.place().with_context(writing)?;
    Ok(written)
}

/// Copies the first `keep` bytes of `from` into `to`, then `tail`.
pub fn copy_then(from: &mut fs::File, keep: u64, tail: &[u8], to: &mut fs::File) -> Result<()> {
    from.seek(SeekFrom::Start(0))?;
    let copied = std::io::copy(&mut from.take(keep), to)?;
    if copied != keep {
        bail!("the file changed while it was read");
    }
    to.write_all(tail)?;
    Ok(())
}
