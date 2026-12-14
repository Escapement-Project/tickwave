//! A repaired copy of a recording cut off before its footer, as `tickwave repair` writes one: the
//! format's Repairer keeps the records before the cut and writes a footer for them, or, where a
//! record before the cut can't stay in a copy, its Recutter writes the recording again. Each
//! annotation generator's file goes beside the copy. The file repaired is only read.

use std::fs;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use escapement_tickwave_format::decode::{DecodeError, FIRST_READ, Footer};
use escapement_tickwave_format::header::Header;
use escapement_tickwave_format::recut::{RecutError, Recutter};
use escapement_tickwave_format::repair::{RepairError, Repairer};
use escapement_tickwave_format::writer::{
    Bundle, Compression, WriteOptions, generator_file, generator_file_name,
};

/// What `repair_file` wrote.
#[derive(Debug)]
#[non_exhaustive]
pub struct Repaired {
    /// The copy's header.
    pub header: Header,
    pub made: Made,
    /// Each annotation line left out, as it would not resolve, and why.
    pub left_out: Vec<String>,
    /// By generator, what was carried that this version doesn't know.
    pub carried: Vec<String>,
    /// Each generator's file written beside the copy.
    pub generated: Vec<Generated>,
}

/// What `recut_file` wrote.
#[derive(Debug)]
#[non_exhaustive]
pub struct Recut {
    /// The copy's header.
    pub header: Header,
    /// Each annotation line left out, as it would not resolve, and why.
    pub left_out: Vec<String>,
    /// By generator, what was carried that this version doesn't know.
    pub carried: Vec<String>,
}

/// How the copy was made.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Made {
    /// The file's first `bytes` bytes, as they were, then a footer for them.
    Kept { bytes: u64 },
    /// Written again, since a record before the cut can't stay in a copy: why.
    Recut { why: String },
}

/// A generator's file beside the copy, `<stem>.<source>.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Generated {
    pub path: PathBuf,
    /// The annotation lines it holds.
    pub lines: u64,
}

/// Why a file wasn't repaired. Its words name no file: the caller puts the file's name first.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    #[error(
        "states the spans its channels keep, as a moved, trimmed or merged recording does, so it \
         isn't repaired: make it again from its sources"
    )]
    Shaped,
    #[error(
        "is finished, its footer and trailer whole, but its records stop at byte {at}: it is \
         damaged, not cut off, so it isn't repaired. {}",
        if *reads_at_random {
            "It reads at random, as `tickwave info` and the viewer read it"
        } else {
            "It doesn't read at random either"
        }
    )]
    Damaged { at: u64, reads_at_random: bool },
    /// `progress` asked to stop; nothing is left at the output.
    #[error("was stopped before it was repaired")]
    Stopped,
    #[error("couldn't be repaired: {0}")]
    Repair(RepairError),
    #[error("couldn't be re-cut: {0}")]
    Recut(RecutError),
    #[error("{0}")]
    Io(#[from] io::Error),
}

/// Bytes read at a time, and between two calls of `progress`.
const CHUNK: usize = 1 << 20;

/// Writes a repaired copy of the cut-off recording `file` to `output`, as `tickwave repair` does:
/// the records before the cut and a footer for them, each annotation generator's file beside the
/// copy as `<stem>.<source>.jsonl`, or a re-cut where a record before the cut can't stay. `level`
/// is the zstd level for what it writes. `progress` gets the bytes of `file` read so far in the
/// pass under way, a re-cut reading it again from its start, and stops the run with `Break`.
/// `file` is only read. Nothing is left at `output` on an error, and no generator file but one
/// renamed before a failed rename.
pub fn repair_file(
    file: &Path,
    output: &Path,
    level: i32,
    progress: &mut dyn FnMut(u64) -> ControlFlow<()>,
) -> Result<Repaired, Error> {
    let mut opened = fs::File::open(file).map_err(|e| about(e, "reading", file))?;
    let mut repairer = Repairer::new(level);
    repairer.bundle(Bundle::generated(stem_of(output)));
    let mut chunk = vec![0; CHUNK];
    let mut read = 0u64;
    loop {
        let n = opened.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        repairer.feed(&chunk[..n]).map_err(Error::Repair)?;
        read += n as u64;
        if progress(read).is_break() {
            return Err(Error::Stopped);
        }
    }
    let repaired = match repairer.finish() {
        Ok(repaired) => repaired,
        Err(RepairError::Shaped(_)) => return Err(Error::Shaped),
        Err(RepairError::Damaged { at }) => {
            let reads_at_random = read_footer(file).is_ok();
            return Err(Error::Damaged {
                at,
                reads_at_random,
            });
        }
        Err(e) => {
            let Some(why) = recut_instead(&e) else {
                return Err(Error::Repair(e));
            };
            // Repair keeps the bytes before the cut; a re-cut writes them again without the
            // record.
            let options = WriteOptions::default()
                .with_level(level)
                .with_compression(Compression::Offload);
            let recut = recut_file(file, output, options, progress)?;
            let generated = generated_beside(output)?;
            return Ok(Repaired {
                header: recut.header,
                made: Made::Recut { why },
                left_out: recut.left_out,
                carried: recut.carried,
                generated,
            });
        }
    };
    write_atomically(output, |out| {
        copy_then(&mut opened, repaired.keep, &repaired.tail, out)
    })?;
    let generated = generated_beside(output)?;
    Ok(Repaired {
        header: repaired.header,
        made: Made::Kept {
            bytes: repaired.keep,
        },
        left_out: repaired.left_out,
        carried: repaired.carried,
        generated,
    })
}

/// `e`, its words naming what was being done to `path`.
fn about(e: io::Error, doing: &str, path: &Path) -> io::Error {
    io::Error::new(e.kind(), format!("{doing} {}: {e}", path.display()))
}

/// A refusal of a file whose data doesn't read back as the format has it.
fn unreadable(e: impl std::fmt::Display, path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("{}: {e}", path.display()),
    )
}

fn stem_of(path: &Path) -> String {
    path.file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned())
}

/// Why repair can't keep the bytes before the cut, which a re-cut writes again: a record there
/// that a copy can't hold. None for any other refusal.
fn recut_instead(e: &RepairError) -> Option<String> {
    match e {
        RepairError::GapRecordKept {
            channel, from, to, ..
        } => Some(format!(
            "the record of channel {channel}'s gap from {from} to {to} lies before the cut and \
             the header can't leave the gap out"
        )),
        RepairError::AuxiliaryKept { kind, .. } => Some(format!(
            "an auxiliary record, of kind {kind}, lies before the cut, and a copy holds none"
        )),
        _ => None,
    }
}

/// The recording at `path`, open, and its footer, read from its end.
fn read_footer(path: &Path) -> io::Result<(fs::File, Footer)> {
    let mut file = fs::File::open(path).map_err(|e| about(e, "reading", path))?;
    let len = file.metadata()?.len();
    let mut from = len.saturating_sub(FIRST_READ as u64);
    loop {
        file.seek(SeekFrom::Start(from))?;
        let mut tail = Vec::new();
        file.read_to_end(&mut tail)?;
        match Footer::parse(&tail, len) {
            Ok(footer) => return Ok((file, footer)),
            Err(DecodeError::NeedFrom(at)) if at < from => from = at,
            Err(e) => return Err(unreadable(e, path)),
        }
    }
}

/// Writes `path` through `write` into `<path>.partial`, synced, then renamed over it; the partial
/// file is removed on an error.
fn write_atomically<T>(
    path: &Path,
    write: impl FnOnce(&mut fs::File) -> Result<T, Error>,
) -> Result<T, Error> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".partial");
    let tmp = PathBuf::from(tmp);
    let mut file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(&tmp)
        .map_err(|e| about(e, "creating", &tmp))?;
    let written = write(&mut file).and_then(|t| {
        file.sync_all().map_err(|e| about(e, "writing", &tmp))?;
        Ok(t)
    });
    match written {
        Ok(t) => {
            fs::rename(&tmp, path).map_err(|e| about(e, "renaming to", path))?;
            Ok(t)
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// Copies the first `keep` bytes of `from` into `to`, then `tail`.
fn copy_then(from: &mut fs::File, keep: u64, tail: &[u8], to: &mut fs::File) -> Result<(), Error> {
    from.seek(SeekFrom::Start(0))?;
    let copied = io::copy(&mut from.take(keep), to)?;
    if copied != keep {
        return Err(io::Error::other("the file changed while it was read").into());
    }
    to.write_all(tail)?;
    Ok(())
}

/// Writes the recording `input` again into `output` with blocks of the usual size, as `tickwave
/// recut` does, cut off or finished, then reads the copy back and checks its content id. Each
/// channel keeps the overview shift `input` declares. `progress` gets the bytes of `input` read
/// so far, and stops the run with `Break`. `input` is only read, and nothing is left at `output`
/// on an error. Its `Error::Shaped` says "isn't repaired": a caller re-cutting has words of its
/// own.
pub fn recut_file(
    input: &Path,
    output: &Path,
    options: WriteOptions,
    progress: &mut dyn FnMut(u64) -> ControlFlow<()>,
) -> Result<Recut, Error> {
    let mut opened = fs::File::open(input).map_err(|e| about(e, "reading", input))?;
    let mut recutter = Recutter::new(options);
    recutter.bundle(Bundle::generated(stem_of(output)));
    let recut = write_atomically(output, |out| {
        let mut chunk = vec![0; CHUNK];
        let mut read = 0u64;
        loop {
            let n = opened.read(&mut chunk)?;
            if n == 0 {
                break;
            }
            recutter.feed(&chunk[..n]).map_err(Error::Recut)?;
            out.write_all(recutter.output())?;
            let written = recutter.output().len();
            recutter.consume(written);
            read += n as u64;
            if progress(read).is_break() {
                return Err(Error::Stopped);
            }
        }
        // What the last `consume` compressed waits in the output, and the finish's tail holds it.
        let left_out = recutter.left_out().to_vec();
        let carried = recutter.carried();
        let finished = match recutter.finish() {
            Ok(finished) => finished,
            Err(RecutError::Shaped(_)) => return Err(Error::Shaped),
            Err(e) => return Err(Error::Recut(e)),
        };
        out.write_all(&finished.tail)?;
        Ok(Recut {
            header: finished.header,
            left_out,
            carried,
        })
    })?;
    let check = match read_footer(output) {
        Ok((_, check)) => check,
        Err(e) => {
            let _ = fs::remove_file(output);
            return Err(
                io::Error::new(e.kind(), format!("the copy does not read back: {e}")).into(),
            );
        }
    };
    if check.header.content_id != recut.header.content_id {
        let _ = fs::remove_file(output);
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the copy does not read back with its content id",
        )
        .into());
    }
    Ok(recut)
}

/// The generator files beside the copy at `output`, as `write_generated` writes them; where that
/// fails, the copy goes too, so nothing is left at `output`.
fn generated_beside(output: &Path) -> Result<Vec<Generated>, Error> {
    write_generated(output).inspect_err(|_| {
        let _ = fs::remove_file(output);
    })
}

/// A failure while the generator files are written: the copy's parts not reading, or a write.
struct Failed(io::Error);

impl From<io::Error> for Failed {
    fn from(e: io::Error) -> Self {
        Self(e)
    }
}

impl From<DecodeError> for Failed {
    fn from(e: DecodeError) -> Self {
        Self(io::Error::new(io::ErrorKind::InvalidData, e.to_string()))
    }
}

/// A generator's file beside a repaired copy, while its lines go in.
struct Writing {
    source: String,
    path: PathBuf,
    partial: PathBuf,
    out: io::BufWriter<fs::File>,
    lines: u64,
}

/// Each annotation generator's file beside `output`, as `<stem>.<source>.jsonl`, from the parts
/// of the recording there, a part at a time. Each is written as `<name>.partial` and renamed once
/// every file has every line. An error leaves no `.partial` file; a failed rename leaves the files
/// renamed before it.
fn write_generated(output: &Path) -> Result<Vec<Generated>, Error> {
    let (mut file, footer) = read_footer(output)?;
    let stem = stem_of(output);
    let dir = output.parent().unwrap_or(Path::new(""));
    let mut files: Vec<Writing> = Vec::new();
    let written = footer
        .each_generated_line(
            |offset, len| -> Result<Vec<u8>, Failed> {
                let mut bytes = vec![0; len as usize];
                file.seek(SeekFrom::Start(offset))?;
                file.read_exact(&mut bytes)?;
                Ok(bytes)
            },
            |source, line| {
                let g = match files.iter().position(|g| g.source == source) {
                    Some(g) => g,
                    None => {
                        let path = dir.join(generator_file_name(&stem, source));
                        let mut partial = path.as_os_str().to_owned();
                        partial.push(".partial");
                        let partial = PathBuf::from(partial);
                        let out = fs::File::create(&partial)
                            .map_err(|e| about(e, "creating", &partial))?;
                        files.push(Writing {
                            source: source.to_owned(),
                            path,
                            partial,
                            out: io::BufWriter::new(out),
                            lines: 0,
                        });
                        let g = files.len() - 1;
                        let head = generator_file(source, None, footer.header.content_id, &[]);
                        files[g].out.write_all(head.as_bytes())?;
                        g
                    }
                };
                writeln!(files[g].out, "{line}")?;
                files[g].lines += 1;
                Ok(())
            },
        )
        .and_then(|()| {
            for g in &mut files {
                g.out.flush()?;
                g.out.get_ref().sync_all()?;
            }
            Ok(())
        })
        .map_err(|Failed(e)| {
            io::Error::new(
                e.kind(),
                format!(
                    "writing the generator files beside {}: {e}",
                    output.display()
                ),
            )
        });
    if let Err(e) = written {
        for g in &files {
            let _ = fs::remove_file(&g.partial);
        }
        return Err(e.into());
    }
    let mut generated = Vec::with_capacity(files.len());
    for (i, g) in files.iter().enumerate() {
        if let Err(e) = fs::rename(&g.partial, &g.path) {
            for g in &files[i..] {
                let _ = fs::remove_file(&g.partial);
            }
            return Err(about(e, "renaming to", &g.path).into());
        }
        generated.push(Generated {
            path: g.path.clone(),
            lines: g.lines,
        });
    }
    Ok(generated)
}
