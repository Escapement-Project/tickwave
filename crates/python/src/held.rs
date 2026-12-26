//! An open recording, and the one way the package reads it.
//!
//! [`Held::read`] releases the interpreter's lock for the time of a read, so other threads run on.
//! While it reads, the bytes themselves look for a Ctrl-C ([`look`]): every read asks for a block
//! at a time, so that is the one place all of them pass.

use std::cell::Cell;
use std::fs::File;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use escapement_tickwave_view::{Bytes, Cache, Error, Recording};
use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::pybacked::PyBackedBytes;

use crate::error::{NotFound, raise};

/// The decoded blocks a recording keeps, so that small reads near each other decode each once.
const CACHE: usize = 64 << 20;

/// How long a read goes on before it looks for a Ctrl-C.
const LOOK: Duration = Duration::from_millis(50);

/// For the core's calls that take a flag to cancel by: a read here is stopped by its bytes.
pub static NEVER: AtomicBool = AtomicBool::new(false);

/// Runs the signal handlers Python has waiting, where this thread last did so some time ago. The
/// error holds what they raised, for [`raise`] to give back.
pub fn look() -> io::Result<()> {
    thread_local!(static LOOKED: Cell<Option<Instant>> = const { Cell::new(None) });
    let now = Instant::now();
    if LOOKED.get().is_some_and(|at| now - at < LOOK) {
        return Ok(());
    }
    LOOKED.set(Some(now));
    match Python::try_attach(|py| py.check_signals()) {
        Some(Err(raised)) => Err(io::Error::other(raised)),
        _ => Ok(()),
    }
}

/// A recording's bytes, which look for a Ctrl-C before each read of them.
enum Source {
    File(File),
    /// The script's own `bytes`: held, not copied, since Python never changes one.
    Bytes(PyBackedBytes),
}

impl Bytes for Source {
    fn size(&self) -> io::Result<u64> {
        match self {
            Self::File(file) => file.size(),
            Self::Bytes(bytes) => Ok(bytes.len() as u64),
        }
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        look()?;
        match self {
            Self::File(file) => file.read_at(offset, buf),
            Self::Bytes(bytes) => {
                let from = usize::try_from(offset).ok();
                let of = from.and_then(|from| bytes.get(from..from.checked_add(buf.len())?));
                buf.copy_from_slice(of.ok_or(io::ErrorKind::UnexpectedEof)?);
                Ok(())
            }
        }
    }
}

/// Runs `work` with the interpreter's lock released, and gives what it fails with as an exception:
/// a panic too, which would be a fault of tickwave's own.
///
/// Whatever can read the file, or wait for a thread that reads it, goes through here. [`look`]
/// takes the lock for a moment, so a thread that held it and waited for that one would never wake.
fn released<T: Send>(
    py: Python<'_>,
    path: Option<&Path>,
    work: impl FnOnce() -> Result<T, Error> + Send,
) -> PyResult<T> {
    match py.detach(|| catch_unwind(AssertUnwindSafe(work))) {
        Ok(read) => read.map_err(|e| raise(e, path)),
        Err(panic) => {
            let said = (panic.downcast_ref::<String>().map(String::as_str))
                .or_else(|| panic.downcast_ref::<&str>().copied())
                .unwrap_or("no reason given");
            Err(PyRuntimeError::new_err(format!(
                "a fault in tickwave itself, not in the script: {said}"
            )))
        }
    }
}

pub struct Held {
    view: Recording,
    path: Option<PathBuf>,
}

impl Held {
    pub fn open_file(py: Python<'_>, path: PathBuf) -> PyResult<Self> {
        let view = released(py, Some(&path), || open(Source::File(File::open(&path)?)))?;
        Ok(Self {
            view,
            path: Some(path),
        })
    }

    pub fn open_bytes(py: Python<'_>, bytes: PyBackedBytes) -> PyResult<Self> {
        let view = released(py, None, || open(Source::Bytes(bytes)))?;
        Ok(Self { view, path: None })
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// The recording, for what it knows without a read. Anything else goes through [`Held::read`].
    pub fn view(&self) -> &Recording {
        &self.view
    }

    /// What `work` reads of the recording, with the interpreter's lock released.
    pub fn read<T: Send>(
        &self,
        py: Python<'_>,
        work: impl FnOnce(&Recording) -> Result<T, Error> + Send,
    ) -> PyResult<T> {
        released(py, self.path(), || work(&self.view))
    }

    /// The channel by that name, for a call that reads it.
    pub fn channel(&self, name: &str) -> PyResult<usize> {
        let c = self.view.channel(name).ok_or_else(|| {
            let has: Vec<&str> = (self.view.channels().iter().map(|c| c.name.as_str())).collect();
            NotFound::new_err(format!("no channel {name:?}; the recording has {has:?}"))
        })?;
        match &self.view.channels()[c].unavailable {
            None => Ok(c),
            Some(why) => Err(PyValueError::new_err(why.clone())),
        }
    }
}

fn open(source: Source) -> Result<Recording, Error> {
    Recording::open(Arc::new(source), Cache::new(CACHE))
}
