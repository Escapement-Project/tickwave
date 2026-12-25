//! A repaired copy of a recording cut off before its footer, as `tickwave repair` writes one: the
//! format's Repairer keeps the records before the cut and writes a footer for them, or, where
//! those can't be finished as they lie, its Recutter writes the recording again. Each
//! annotation generator's file goes beside the copy. The file repaired is only read.

use std::fs;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use escapement_tickwave_files::Staged;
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
    /// Whether the copy replaced a file.
    pub replaced: bool,
    /// Each annotation line left out, as it would not resolve, and why.
    pub left_out: Vec<String>,
    /// By generator, what was carried that this version doesn't know.
    pub carried: Vec<String>,
    /// Each derived channel's operand that lost samples, as its partner holds none beside them,
    /// and how many.
    pub trimmed: Vec<String>,
    /// What the hand-written file the recording bundled holds, which the copy of one cut off
    /// doesn't carry: each annotation's id, then its tables, as `[view]`.
    pub hand_written: Vec<String>,
    /// Each generator's file written beside the copy.
    pub generated: Vec<Generated>,
}

/// What `recut_file` wrote.
#[derive(Debug)]
#[non_exhaustive]
pub struct Recut {
    /// The copy's header.
    pub header: Header,
    /// Whether the copy replaced a file.
    pub replaced: bool,
    /// Each annotation line left out, as it would not resolve, and why.
    pub left_out: Vec<String>,
    /// By generator, what was carried that this version doesn't know.
    pub carried: Vec<String>,
    /// Each derived channel's operand that lost samples, as its partner holds none beside them,
    /// and how many.
    pub trimmed: Vec<String>,
    /// What the hand-written file the recording bundled holds, which the copy of one cut off
    /// doesn't carry: each annotation's id, then its tables, as `[view]`.
    pub hand_written: Vec<String>,
}

/// How the copy was made.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Made {
    /// The file's first `bytes` bytes, as they were, then a footer for them.
    Kept { bytes: u64 },
    /// Written again, since the file's first bytes can't be finished as they lie: why.
    Recut { why: String },
}

/// A generator's file beside the copy, `<stem>.<source>.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Generated {
    pub path: PathBuf,
    /// Whether it replaced a file.
    pub replaced: bool,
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
/// copy as `<stem>.<source>.jsonl`, or a re-cut where those records can't be finished. `level`
/// is the zstd level for what it writes. `progress` gets the bytes of `file` read so far in the
/// pass under way, a re-cut reading it again from its start, and stops the run with `Break`.
/// `file` is only read. On an error `output` is as it was, and so is each generator's file but one
/// put in place before another couldn't be.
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
            let reads_at_random = footer_of(&mut opened, file).is_ok();
            return Err(Error::Damaged {
                at,
                reads_at_random,
            });
        }
        Err(e) => {
            let Some(why) = recut_instead(&e) else {
                return Err(Error::Repair(e));
            };
            let options = WriteOptions::default()
                .with_level(level)
                .with_compression(Compression::Offload);
            let mut copy = staged(output)?;
            let recut = recut_into(file, copy.file(), output, options, progress)?;
            let (generated, replaced) = place_with_generated(copy, output)?;
            return Ok(Repaired {
                header: recut.header,
                made: Made::Recut { why },
                replaced,
                left_out: recut.left_out,
                carried: recut.carried,
                trimmed: recut.trimmed,
                hand_written: recut.hand_written,
                generated,
            });
        }
    };
    let mut copy = staged(output)?;
    copy_then(&mut opened, repaired.keep, &repaired.tail, copy.file())?;
    let (generated, replaced) = place_with_generated(copy, output)?;
    Ok(Repaired {
        header: repaired.header,
        made: Made::Kept {
            bytes: repaired.keep,
        },
        replaced,
        left_out: repaired.left_out,
        carried: repaired.carried,
        trimmed: repaired.trimmed,
        hand_written: repaired.hand_written,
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

/// Why repair can't finish the bytes before the cut as they lie, where a re-cut can write what they
/// hold again. None for any other refusal.
fn recut_instead(e: &RepairError) -> Option<String> {
    Some(match e {
        RepairError::GapRecordKept {
            channel, from, to, ..
        } => format!(
            "the record of channel {channel}'s gap from {from} to {to} lies before the cut and \
             the header can't leave the gap out"
        ),
        RepairError::AuxiliaryKept { kind, .. } => {
            format!(
                "an auxiliary record, of kind {kind}, lies before the cut, and a copy holds none"
            )
        }
        RepairError::Overview => {
            "an overview block in the file isn't the one its content gives there".into()
        }
        RepairError::OperandsApart { at } => format!(
            "blocks to keep lie past byte {at}, the last where every derived channel's operands \
             hold as many samples"
        ),
        RepairError::Uncovered { generator } => format!(
            "generator {generator:?} has more annotation records since its last part than a part \
             can cover"
        ),
        RepairError::HeldBack(_) => {
            "its derived channels' operands lie too far apart to find a cut".into()
        }
        _ => return None,
    })
}

/// The footer of the recording open as `file`, read from its end. A failure names it `path`.
fn footer_of(file: &mut fs::File, path: &Path) -> io::Result<Footer> {
    let len = file.metadata()?.len();
    let mut from = len.saturating_sub(FIRST_READ as u64);
    loop {
        file.seek(SeekFrom::Start(from))?;
        let mut tail = Vec::new();
        file.read_to_end(&mut tail)?;
        match Footer::parse(&tail, len) {
            Ok(footer) => return Ok(footer),
            Err(DecodeError::NeedFrom(at)) if at < from => from = at,
            Err(e) => return Err(unreadable(e, path)),
        }
    }
}

fn staged(path: &Path) -> io::Result<Staged> {
    Staged::replacing(path).map_err(|e| about(e, "writing", path))
}

/// Puts `staged` at `path`. Whether it replaced a file there.
fn place(staged: Staged, path: &Path) -> io::Result<bool> {
    let replaces = staged.replaces();
    staged.place().map_err(|e| about(e, "writing", path))?;
    Ok(replaces)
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
/// so far, and stops the run with `Break`. `input` is only read, and on an error `output` is as it
/// was. Its `Error::Shaped` says "isn't repaired": a caller re-cutting has words of its own.
pub fn recut_file(
    input: &Path,
    output: &Path,
    options: WriteOptions,
    progress: &mut dyn FnMut(u64) -> ControlFlow<()>,
) -> Result<Recut, Error> {
    let mut copy = staged(output)?;
    let mut recut = recut_into(input, copy.file(), output, options, progress)?;
    recut.replaced = place(copy, output)?;
    Ok(recut)
}

/// `recut_file`'s copy written into `out`, for `output`, and read back; `replaced` is left false,
/// for the caller to set once it's in place.
fn recut_into(
    input: &Path,
    out: &mut fs::File,
    output: &Path,
    options: WriteOptions,
    progress: &mut dyn FnMut(u64) -> ControlFlow<()>,
) -> Result<Recut, Error> {
    let mut opened = fs::File::open(input).map_err(|e| about(e, "reading", input))?;
    let mut recutter = Recutter::new(options);
    recutter.bundle(Bundle::generated(stem_of(output)));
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
    let trimmed = recutter.trimmed();
    let hand_written = recutter.hand_written();
    let finished = match recutter.finish() {
        Ok(finished) => finished,
        Err(RecutError::Shaped(_)) => return Err(Error::Shaped),
        Err(e) => return Err(Error::Recut(e)),
    };
    out.write_all(&finished.tail)?;
    let check = footer_of(out, output)
        .map_err(|e| io::Error::new(e.kind(), format!("the copy does not read back: {e}")))?;
    if check.header.content_id != finished.header.content_id {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the copy does not read back with its content id",
        )
        .into());
    }
    Ok(Recut {
        header: finished.header,
        replaced: false,
        left_out,
        carried,
        trimmed,
        hand_written,
    })
}

/// Puts `copy` at `output`, after the generator files beside it, so that where one of those fails
/// `output` is as it was. Those files, and whether `copy` replaced one.
fn place_with_generated(mut copy: Staged, output: &Path) -> Result<(Vec<Generated>, bool), Error> {
    // Synced before any file is in place, as a full disk may only show then.
    copy.file().sync_all()?;
    let generated = write_generated(copy.file(), output)?;
    let replaced = place(copy, output)?;
    Ok((generated, replaced))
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
    out: io::BufWriter<Staged>,
    lines: u64,
}

/// Each annotation generator's file beside `output`, as `<stem>.<source>.jsonl`, from the parts
/// of `copy`, the recording to go there, a part at a time. They are put in place once every file
/// has every line, so an error before that leaves none.
fn write_generated(copy: &mut fs::File, output: &Path) -> Result<Vec<Generated>, Error> {
    let footer = footer_of(copy, output)?;
    let stem = stem_of(output);
    let dir = output.parent().unwrap_or(Path::new(""));
    let mut files: Vec<Writing> = Vec::new();
    footer
        .each_generated_line(
            |offset, len| -> Result<Vec<u8>, Failed> {
                let mut bytes = vec![0; len as usize];
                copy.seek(SeekFrom::Start(offset))?;
                copy.read_exact(&mut bytes)?;
                Ok(bytes)
            },
            |source, line| {
                let g = match files.iter().position(|g| g.source == source) {
                    Some(g) => g,
                    None => {
                        let path = dir.join(generator_file_name(&stem, source));
                        files.push(Writing {
                            source: source.to_owned(),
                            out: io::BufWriter::new(staged(&path)?),
                            path,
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
                g.out.get_mut().file().sync_all()?;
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
        })?;
    let mut generated = Vec::with_capacity(files.len());
    for g in files {
        let staged = g.out.into_inner().map_err(io::Error::from)?;
        let replaced = place(staged, &g.path)?;
        generated.push(Generated {
            replaced,
            path: g.path,
            lines: g.lines,
        });
    }
    Ok(generated)
}
