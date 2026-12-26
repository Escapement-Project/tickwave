//! How the commands write a file: whole, or not at all.

use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use escapement_tickwave_files::{Original, Staged, same_file};
use tracing::info;

use crate::TARGET;

/// Whether `output` is the `-` that many programs take for standard output.
pub fn is_standard(output: &Path) -> bool {
    output.as_os_str() == "-"
}

/// Refuses `output` before a command's work: where it can't be written, is one of `inputs`, the
/// files the command reads, by whatever name, or is `-`, which would make a file of that name.
pub fn check<'a>(output: &Path, inputs: impl IntoIterator<Item = &'a Path>) -> Result<()> {
    if is_standard(output) {
        bail!(
            "-o -: this command doesn't write to standard output. Give a file's name, or ./- for \
             a file named -"
        );
    }
    if let Some(input) = inputs.into_iter().find(|input| same_file(input, output)) {
        bail!(
            "{}: this command reads that file, given as {}. Write to another file",
            output.display(),
            input.display()
        );
    }
    escapement_tickwave_files::check(output).with_context(|| writing(output))
}

/// `check` for a command that writes to standard output without -o, which it says of a stream.
pub fn check_or_standard<'a>(
    output: &Path,
    inputs: impl IntoIterator<Item = &'a Path>,
) -> Result<()> {
    check(output, inputs).map_err(|e| match e.downcast_ref::<std::io::Error>() {
        Some(io) if io.kind() == std::io::ErrorKind::InvalidInput => {
            anyhow!("{e:#}. Leave out -o to write to standard output")
        }
        _ => e,
    })
}

fn writing(path: &Path) -> String {
    format!("writing {}", path.display())
}

/// Says that a command replaced the file it found at `path`.
pub fn say_replaced(path: &Path) {
    info!(target: TARGET, "{}: replaced the file that was there", path.display());
}

/// Writes `path` through `write`, which may read back what it wrote, and says so where that replaces
/// a file. On an error, `write`'s or its own, `path` is as it was.
pub fn write_atomically<T>(
    path: &Path,
    write: impl FnOnce(&mut fs::File) -> Result<T>,
) -> Result<T> {
    let mut staged = Staged::replacing(path).with_context(|| writing(path))?;
    let written = write(staged.file())?;
    let replaces = staged.replaces();
    staged.place().with_context(|| writing(path))?;
    if replaces {
        say_replaced(path);
    }
    Ok(written)
}

/// `write_atomically` over the recording at `path` itself, made from `original`, the one opened
/// there. False, and `path` as it is, where that isn't what is there by the end.
pub fn update(
    path: &Path,
    original: &Original,
    write: impl FnOnce(&mut fs::File) -> Result<()>,
) -> Result<bool> {
    let mut staged = Staged::replacing(path).with_context(|| writing(path))?;
    write(staged.file())?;
    (staged.place_if(|| original.still_at(path))).with_context(|| writing(path))
}

/// The times a command starts an `update` over where another run has just updated the same
/// recording. Each of those ends, so one waits on as many as run at once, and on a mount where a
/// file never seems the same twice it ends too.
pub const TRIES: usize = 20;

/// Why a command that updates the recording at `path` leaves it as it is.
pub fn replaced(path: &Path) -> anyhow::Error {
    anyhow!(
        "{}: another recording took its place meanwhile, so nothing was written",
        path.display()
    )
}

/// The same after `TRIES`.
pub fn changing(path: &Path) -> anyhow::Error {
    anyhow!(
        "{}: it keeps changing, so nothing was written",
        path.display()
    )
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A file that came while its update was written stays, and nothing else does.
    #[test]
    fn an_update_leaves_what_came_meanwhile() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a");
        fs::write(&path, "old").unwrap();
        let original = Original::of(&fs::File::open(&path).unwrap()).unwrap();
        let updated = update(&path, &original, |out| {
            out.write_all(b"old, updated")?;
            escapement_tickwave_files::write(&path, b"came")?;
            Ok(())
        });
        assert!(!updated.unwrap());
        assert_eq!(fs::read(&path).unwrap(), b"came");
        let original = Original::of(&fs::File::open(&path).unwrap()).unwrap();
        assert!(update(&path, &original, |out| Ok(out.write_all(b"updated")?)).unwrap());
        assert_eq!(fs::read(&path).unwrap(), b"updated");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
