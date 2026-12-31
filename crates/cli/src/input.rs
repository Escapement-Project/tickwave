//! What `info`, `decode`, `render` and `export` read: a recording, or a capture converted in memory
//! for the one command.

use std::collections::HashSet;
use std::fs;
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::model::Channel;
use escapement_tickwave_import::capture::{Capture, Described};
use escapement_tickwave_import::convert::{self, Settings};
use escapement_tickwave_import::input::{Input, map};
use escapement_tickwave_import::saleae;
use escapement_tickwave_view::Bytes;
use tracing::info;

use crate::TARGET;
use crate::convert::{report_notes, report_rate, report_skipped};
use crate::progress::Bars;
use crate::recording::{footer_of, is_recording};
use crate::words::quoted;

/// A recording's bytes: its file, or those a capture was converted to.
pub enum Data {
    File(fs::File),
    Memory(Cursor<Arc<[u8]>>),
}

impl Data {
    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(match self {
            Self::File(f) => Self::File(f.try_clone()?),
            Self::Memory(m) => Self::Memory(m.clone()),
        })
    }

    /// The bytes as the importers read them, `path` the file's.
    pub fn input(&self, path: &Path) -> io::Result<Arc<dyn Input>> {
        match self {
            Self::File(_) => map(path),
            Self::Memory(m) => Ok(Arc::new(Arc::clone(m.get_ref()))),
        }
    }
}

impl Read for Data {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::File(f) => f.read(buf),
            Self::Memory(m) => m.read(buf),
        }
    }
}

impl Seek for Data {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        match self {
            Self::File(f) => f.seek(to),
            Self::Memory(m) => m.seek(to),
        }
    }
}

impl Bytes for Data {
    fn size(&self) -> io::Result<u64> {
        match self {
            Self::File(f) => f.size(),
            Self::Memory(m) => Bytes::size(m.get_ref()),
        }
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        match self {
            Self::File(f) => Bytes::read_at(f, offset, buf),
            Self::Memory(m) => Bytes::read_at(m.get_ref(), offset, buf),
        }
    }
}

/// How hard zstd tries on a capture that is thrown away after its one command.
const LEVEL: i32 = 1;

/// The recording at `path`, its length and its footer. A capture there is converted in memory, to
/// what `tickwave convert` makes of it unasked but for its size, and a line says so.
pub fn open(path: &Path) -> Result<(Data, u64, Footer)> {
    open_at(path, LEVEL)
}

/// `open`, a capture converted at zstd's level `level`.
pub fn open_at(path: &Path, level: i32) -> Result<(Data, u64, Footer)> {
    let (data, len, footer, _) = read(path, level, &mut |_| Ok(None))?;
    Ok((data, len, footer))
}

/// Told every channel of a capture, says which a command needs, by name: None for all of them.
pub type Needs<'a> = dyn FnMut(&[Channel]) -> Result<Option<HashSet<String>>> + 'a;

/// `open`, a capture converted without the channels that `needs` leaves out. The others are as they
/// are among all of them. Last, whether it's partial: its content id is then no other recording's.
pub fn open_some(path: &Path, needs: &mut Needs) -> Result<(Data, u64, Footer, bool)> {
    read(path, LEVEL, needs)
}

fn read(path: &Path, level: i32, needs: &mut Needs) -> Result<(Data, u64, Footer, bool)> {
    if is_recording(path) {
        let (file, len, footer) = read_footer(path)?;
        return Ok((Data::File(file), len, footer, false));
    }
    let capture = capture_at(path)?;
    let opened = capture.open(true).with_context(|| reading(path))?;
    let described = &opened.described;
    report_skipped(&described.skipped);
    let line = line(&capture, described, path);
    let failed = |e: convert::Error| {
        let e = match e {
            convert::Error::Saleae(saleae::Error::NoRate(_)) => {
                anyhow::anyhow!("{e}, by converting it first: {line} --rate <RATE>")
            }
            e => e.into(),
        };
        e.context(reading(path))
    };
    let bars = Bars::default();
    let every = opened.every(&bars).map_err(failed)?;
    let channels = every().map_err(failed)?.channels;
    // Where it names none that is there, what reads them says so.
    let needed = needs(&channels)?.filter(|n| channels.iter().any(|c| n.contains(&c.name)));
    let taken = |c: &Channel| needed.as_ref().is_none_or(|n| n.contains(&c.name));
    let partial = !channels.iter().all(taken);
    drop(channels);
    let part = || {
        let mut all = every()?;
        all.channels.retain(taken);
        Ok(all)
    };
    let mut out = Cursor::new(Vec::new());
    let settings = Settings {
        level,
        ..Settings::default()
    };
    let converted = convert::convert(&part, &settings, &bars, &mut out).map_err(failed)?;
    report_rate(&converted.header);
    report_notes(&described.notes);
    info!(
        target: TARGET,
        "{}: {}, converted for this command and not kept. To keep the recording: {line}",
        path.display(),
        capture.kind()
    );
    let bytes: Arc<[u8]> = out.into_inner().into();
    let len = bytes.len() as u64;
    let footer = Footer::parse(&bytes, len).with_context(|| reading(path))?;
    Ok((Data::Memory(Cursor::new(bytes)), len, footer, partial))
}

/// The recording at `path`, open, its length, and its footer, read from its end. A capture there is
/// refused with the command that converts it.
pub fn read_footer(path: &Path) -> Result<(fs::File, u64, Footer)> {
    needs_recording(path, READS_RECORDINGS)?;
    let mut file = fs::File::open(path).with_context(|| format!("reading {}", path.display()))?;
    let (len, footer) = footer_of(&mut file, path)?;
    Ok((file, len, footer))
}

/// Why a command that has no better reason needs a recording.
pub const READS_RECORDINGS: &str = "this command reads recordings";

/// Refuses a capture at `path` to a command that needs a recording there, `why` saying so of it.
pub fn needs_recording(path: &Path, why: &str) -> Result<()> {
    if is_recording(path) {
        return Ok(());
    }
    let capture = capture_at(path)?;
    let described = capture.describe().with_context(|| reading(path))?;
    bail!(
        "{}: this is {}, and {why}. Convert it first: {}",
        path.display(),
        capture.kind(),
        line(&capture, &described, path)
    )
}

fn reading(path: &Path) -> String {
    format!("reading {}", path.display())
}

fn capture_at(path: &Path) -> Result<Capture> {
    Capture::at(path).with_context(|| reading(path))
}

/// The recording `tickwave convert` is told to write the capture at `path` to: beside it, by its
/// name.
pub fn kept_as(path: &Path) -> PathBuf {
    let whole = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let name = match path.is_dir() {
        true => whole.file_name(),
        false => path.file_stem(),
    };
    let mut name = name.unwrap_or("capture".as_ref()).to_owned();
    name.push(".tickwave");
    path.with_file_name(name)
}

/// The command that converts `capture`, the one at `path`, as `open` does, to a file not there
/// yet.
fn line(capture: &Capture, described: &Described, path: &Path) -> String {
    let word = |p: &Path| quoted(&p.to_string_lossy());
    let from = match capture {
        Capture::Saleae(_) => "saleae",
        Capture::Sigrok { .. } => "sigrok",
        Capture::Csv { .. } => "csv",
        _ => "vcd",
    };
    let mut line = format!("tickwave convert {from} {}", word(path));
    if from == "saleae" {
        for (stem, name) in described.as_named() {
            line += &format!(" --channel {}", quoted(&format!("{stem}={name}")));
        }
    }
    let kept = kept_as(path);
    let mut to = kept.clone();
    for n in 2.. {
        if !to.exists() {
            break;
        }
        let stem = kept.file_stem().unwrap_or_default().to_string_lossy();
        to = kept.with_file_name(format!("{stem}-{n}.tickwave"));
    }
    line + " -o " + &word(&to)
}
