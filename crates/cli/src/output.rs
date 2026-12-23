//! How the commands write a file: whole, or not at all.

use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

/// Writes through `write` beside the destination, then syncs and renames, so a failed run never
/// leaves half a file.
pub fn write_atomically<T>(
    path: &Path,
    write: impl FnOnce(&mut fs::File) -> Result<T>,
) -> Result<T> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".partial");
    let tmp = PathBuf::from(tmp);
    let mut file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(&tmp)
        .with_context(|| format!("creating {}", tmp.display()))?;
    let written = write(&mut file).and_then(|t| {
        file.sync_all()
            .with_context(|| format!("writing {}", tmp.display()))?;
        Ok(t)
    });
    match written {
        Ok(t) => {
            fs::rename(&tmp, path).with_context(|| format!("renaming to {}", path.display()))?;
            Ok(t)
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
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
