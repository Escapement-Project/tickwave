//! A capture converted to a recording, by the code `tickwave convert` runs.

use std::fmt::Display;
use std::fs::File;
use std::io;
use std::panic::resume_unwind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use escapement_tickwave_files::Staged;
use escapement_tickwave_import::capture::{Capture, Described, NotCapture};
use escapement_tickwave_import::convert::{Error, Pass, Progress, Settings, Step};
use escapement_tickwave_import::input::Input;
use escapement_tickwave_import::saleae::{self, SampleRate};
use escapement_tickwave_view::Bytes;
use escapement_tickwave_view::format::encode::EncodeError;
use escapement_tickwave_view::format::header::{Header, MAGIC};
use escapement_tickwave_view::format::model::RateOrigin;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyMapping;

use crate::error::{Failed, no_memory, raise, tell, warn};
use crate::held::{look, look_now, released};
use crate::recording::Recording;

/// How much of a capture is read between two looks for a Ctrl-C.
const PIECE: usize = 1 << 20;

/// A capture's file. It is read and not mapped, since one cut short while it is mapped ends the
/// interpreter.
struct Reading {
    file: File,
    path: PathBuf,
    size: u64,
}

impl Reading {
    fn open(path: &Path) -> io::Result<Arc<dyn Input>> {
        let file = File::open(path)?;
        Ok(Arc::new(Self {
            size: Bytes::size(&file)?,
            file,
            path: path.to_owned(),
        }))
    }
}

impl Input for Reading {
    fn size(&self) -> u64 {
        self.size
    }

    /// Ends the conversion by unwinding where the read fails or a signal stops it: `released` gives
    /// back why.
    fn read_at(&self, mut offset: u64, buf: &mut [u8]) {
        for piece in buf.chunks_mut(PIECE) {
            let read = look().and_then(|()| Bytes::read_at(&self.file, offset, piece));
            if let Err(e) = read {
                resume_unwind(Box::new(Failed::File(self.path.clone(), e)));
            }
            offset += piece.len() as u64;
        }
    }
}

/// Stops a conversion at a signal. What it reads of a file may be in memory long before it is
/// done.
struct Stop(Arc<AtomicBool>);

impl Progress for Stop {
    fn start(&self, _: Pass<'_>, _: u64) -> Step {
        let stop = Arc::clone(&self.0);
        Arc::new(move |_| {
            if look().is_err() {
                stop.store(true, Ordering::Relaxed);
            }
        })
    }

    fn stop(&self) -> Option<Arc<AtomicBool>> {
        Some(Arc::clone(&self.0))
    }
}

/// The capture at `path`.
fn capture(path: &Path) -> Result<Capture, Failed> {
    let said = |why: String| Failed::Said(format!("{}: {why}", path.display()));
    let capture = Capture::at_by(path, &Reading::open).map_err(|e| match e {
        NotCapture::Io(e) => Failed::File(path.to_owned(), e),
        NotCapture::Unknown if is_recording(path) => {
            said("this is a recording already: open it".into())
        }
        e => said(e.to_string()),
    })?;
    if let Capture::Sigrok { input, .. } = &capture {
        // Its reader takes the whole of it, and ends the process where there's no room.
        let size = usize::try_from(input.size()).map_err(no_memory)?;
        Vec::<u8>::new()
            .try_reserve_exact(size)
            .map_err(no_memory)?;
    }
    Ok(capture)
}

fn is_recording(path: &Path) -> bool {
    let mut magic = [0; MAGIC.len()];
    let read = File::open(path).and_then(|f| Bytes::read_at(&f, 0, &mut magic));
    read.is_ok() && magic == MAGIC
}

/// Why the capture at `from` didn't convert to a recording at `to`.
fn refused(e: Error, from: &Path, to: &Path) -> Failed {
    let named = |why: &dyn Display| format!("{}: {why}", from.display());
    match e {
        Error::Saleae(saleae::Error::Io { path, source }) => Failed::File(path, source),
        Error::Encode(EncodeError::Io(e)) => Failed::File(to.to_owned(), e),
        Error::NoChannel { .. } => Failed::NotFound(named(&e)),
        Error::Saleae(saleae::Error::NoRate(_)) => Failed::Said(named(&format!(
            "{e}, with `tickwave convert saleae --rate`"
        ))),
        // The rest of an export's errors name the file.
        Error::Saleae(e) => Failed::Said(e.to_string()),
        e => Failed::Said(named(&e)),
    }
}

/// The channels to convert, each with the name it gets: one, as the command line wants it. The
/// converter's own refusal of two under one name can't say which two they were.
fn named(channels: Vec<(String, String)>) -> PyResult<Vec<(String, String)>> {
    if channels.is_empty() {
        return Err(PyValueError::new_err("channels names none to convert"));
    }
    for (k, (from, name)) in channels.iter().enumerate() {
        if name.is_empty() {
            return Err(PyValueError::new_err(format!(
                "{from}'s name is empty: give it one"
            )));
        }
        if let Some((other, _)) = channels[..k].iter().find(|(_, n)| n == name) {
            return Err(PyValueError::new_err(format!(
                "{other} and {from} would both be named {name:?}: name each its own way"
            )));
        }
    }
    Ok(channels)
}

/// What the caller of [`convert_one_capture`] knows of an export: its files are of one capture, so
/// their digital channels ran at `rate`, where it's known.
struct OneCapture {
    rate: Option<SampleRate>,
}

/// Converts the capture at `from` to a new recording at `to`: its `channels` alone, renamed, where
/// there are any. Gives the header it wrote, and what of the capture is left out or needs saying.
/// The files of `one_capture` start apart without a word.
fn convert_to(
    from: &Path,
    to: &Path,
    channels: Option<Vec<(String, String)>>,
    one_capture: Option<OneCapture>,
) -> Result<(Header, Vec<String>), Failed> {
    let mut staged = Staged::creating(to).map_err(|e| Failed::File(to.to_owned(), e))?;
    let capture = capture(from)?;
    let described: Described = capture.describe().map_err(|e| refused(e, from, to))?;
    let channels = channels.unwrap_or_else(|| described.as_named());
    let stop = Stop(Arc::new(AtomicBool::new(false)));
    let settings = Settings::default();
    let mut convert = |rate| capture.convert(&channels, rate, &settings, &stop, staged.file());
    // An export that records its rate knows better.
    let rate = one_capture
        .as_ref()
        .and_then(|c| c.rate)
        .filter(|_| described.rate_missing);
    let done = match convert(rate) {
        // The edges don't fit it. The capture may be gone by now, so what they do fit will do. An
        // export is checked before any of the recording is written.
        Err(Error::Saleae(e)) if rate.is_some() && !matches!(e, saleae::Error::Io { .. }) => {
            convert(None)
        }
        done => done,
    };
    let done = done
        .map_err(|e| match e {
            // An export's reader knows its files alone.
            Error::Saleae(saleae::Error::NoFile(file)) => Error::NoChannel {
                name: file.trim_end_matches(".bin").to_owned(),
                has: described.channels.iter().map(|c| c.name.clone()).collect(),
            },
            e => e,
        })
        .map_err(|e| refused(e, from, to))?;
    let placed = staged.place_if(|| look_now().map(|()| true));
    placed.map_err(|e| Failed::File(to.to_owned(), e))?;
    let skipped = described.skipped.iter().map(ToString::to_string);
    let notes = match one_capture {
        Some(_) => Vec::new(),
        None => capture.notes(&described, &channels),
    };
    let notes = notes.iter().map(ToString::to_string);
    Ok((done.header, skipped.chain(notes).collect()))
}

/// Fails where [`convert`] would for a file at `path`, or for the names of `channels`: for a caller
/// with long work to do before it.
#[pyfunction]
pub fn ready(path: PathBuf, channels: Vec<(String, String)>) -> PyResult<()> {
    named(channels)?;
    let staged = Staged::creating(&path);
    (staged.map(drop)).map_err(|e| raise(Failed::File(path, e), None))
}

/// Converts a capture file, or the folder of a Saleae export, to a new recording at `path`, and
/// opens it: what `tickwave convert` takes. `channels` names those to convert, as
/// `{"digital_0": "SWCLK"}`, and leaves the others out. Without it, each keeps its own name.
///
/// What it can't read of the capture is left out, and a warning says which. Another says so where
/// an export's files start at different times, as files of two captures do, and one where a CSV
/// file's channel ends before its table does. A file already at `path` is a `FileExistsError`, and a
/// conversion that fails or is stopped leaves nothing there.
#[pyfunction]
#[pyo3(signature = (source, path, channels=None))]
pub fn convert(
    py: Python<'_>,
    source: PathBuf,
    path: PathBuf,
    channels: Option<&Bound<'_, PyMapping>>,
) -> PyResult<Recording> {
    converted(py, source, path, channels, None)
}

/// [`convert`], for an export whose files the caller knows are of one capture: they may start at
/// different times. `rate` is what the capture's digital channels were set to run at, in hertz. It
/// counts where the export records none and the edges fit it. Anything but a whole number is as good
/// as None: by now the capture is over, and an error would lose it.
#[pyfunction]
pub fn convert_one_capture(
    py: Python<'_>,
    source: PathBuf,
    path: PathBuf,
    channels: &Bound<'_, PyMapping>,
    rate: &Bound<'_, PyAny>,
) -> PyResult<Recording> {
    let rate = rate.extract().ok().and_then(SampleRate::new);
    converted(py, source, path, Some(channels), Some(OneCapture { rate }))
}

fn converted(
    py: Python<'_>,
    source: PathBuf,
    path: PathBuf,
    channels: Option<&Bound<'_, PyMapping>>,
    one_capture: Option<OneCapture>,
) -> PyResult<Recording> {
    let channels = match channels {
        Some(channels) => Some(named(channels.items()?.extract()?)?),
        None => None,
    };
    let (header, said) = released(py, Some(&source), || {
        convert_to(&source, &path, channels, one_capture)
    })?;
    for why in said {
        warn(py, &format!("{}: {why}", source.display()))?;
    }
    if header.sources.first().and_then(|s| s.rate) == Some(RateOrigin::Inferred) {
        let rate = header.timebase.num();
        tell(
            py,
            &format!(
                "{}: sample rate {rate} Hz, inferred from the edges",
                source.display()
            ),
        )?;
    }
    Recording::at(py, path)
}
