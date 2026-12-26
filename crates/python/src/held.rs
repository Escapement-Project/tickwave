//! An open recording, and the one way the package reads it.
//!
//! [`Held::read`] releases the interpreter's lock for the time of a read, so other threads run on.
//! While it reads, the bytes themselves look for a Ctrl-C ([`look`]): every read asks for a block
//! at a time, so that is the one place all of them pass.

use std::cell::{Cell, RefCell};
use std::fs::File;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use escapement_tickwave_import::sidecar;
use escapement_tickwave_view::{Bytes, Cache, Error, Recording};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::pybacked::PyBackedBytes;

use crate::error::{Failed, NotFound, raise};

/// The decoded blocks a recording keeps, so that small reads near each other decode each once.
const CACHE: usize = 64 << 20;

/// How long a read goes on before it looks for a Ctrl-C.
const LOOK: Duration = Duration::from_millis(50);

/// For the core's calls that take a flag to cancel by: a read here is stopped by its bytes.
pub static NEVER: AtomicBool = AtomicBool::new(false);

thread_local! {
    static LOOKED: Cell<Option<Instant>> = const { Cell::new(None) };
    /// What a signal's handler raised in the read under way.
    static RAISED: RefCell<Option<PyErr>> = const { RefCell::new(None) };
}

/// Runs the signal handlers Python has waiting, where this thread last did so some time ago. Once
/// one has raised, as a Ctrl-C does, it fails until the read has ended, and [`released`] gives back
/// what was raised. A decode reads on past a failure where another of its analyses can, so to fail
/// once wouldn't end it.
pub fn look() -> io::Result<()> {
    let stop = || Err(io::Error::other("stopped by a signal"));
    if RAISED.with_borrow(Option::is_some) {
        return stop();
    }
    let now = Instant::now();
    if LOOKED.get().is_some_and(|at| now - at < LOOK) {
        return Ok(());
    }
    LOOKED.set(Some(now));
    match Python::try_attach(|py| py.check_signals()) {
        Some(Err(raised)) => {
            RAISED.set(Some(raised));
            stop()
        }
        _ => Ok(()),
    }
}

/// `look`, however short a time ago the last was: before what can't be undone.
pub fn look_now() -> io::Result<()> {
    LOOKED.set(None);
    look()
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
/// a panic too, which is a fault of tickwave's own unless it holds the error of a read that can't
/// return one.
///
/// Whatever can read the file, or wait for a thread that reads it, goes through here. [`look`]
/// takes the lock for a moment, so a thread that held it and waited for that one would never wake.
pub fn released<T: Send>(
    py: Python<'_>,
    path: Option<&Path>,
    work: impl FnOnce() -> Result<T, Failed> + Send,
) -> PyResult<T> {
    let done = py.detach(|| catch_unwind(AssertUnwindSafe(work)));
    if let Some(raised) = RAISED.take() {
        return Err(raised);
    }
    let failed = match done {
        Ok(Ok(read)) => return Ok(read),
        Ok(Err(failed)) => failed,
        Err(panic) => match panic.downcast::<Failed>() {
            Ok(failed) => *failed,
            Err(panic) => {
                let said = (panic.downcast_ref::<String>().map(String::as_str))
                    .or_else(|| panic.downcast_ref::<&str>().copied());
                Failed::Fault(said.unwrap_or("no reason given").to_owned())
            }
        },
    };
    Err(raise(failed, path))
}

pub struct Held {
    view: Arc<Recording>,
    path: Option<PathBuf>,
    /// What of the sidecar beside the recording doesn't show, and why.
    beside: Vec<String>,
}

impl Held {
    pub fn open_file(py: Python<'_>, path: PathBuf) -> PyResult<Self> {
        let (view, beside) = released(py, Some(&path), || Ok(open_beside(&path)?))?;
        Ok(Self {
            view: Arc::new(view),
            path: Some(path),
            beside,
        })
    }

    pub fn open_bytes(py: Python<'_>, bytes: PyBackedBytes) -> PyResult<Self> {
        let view = released(py, None, || Ok(open(Arc::new(Source::Bytes(bytes)))?))?;
        Ok(Self {
            view: Arc::new(view),
            path: None,
            beside: vec![],
        })
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// What of the sidecar beside the recording doesn't show, and why.
    pub fn beside(&self) -> &[String] {
        &self.beside
    }

    /// The recording, for what it knows without a read. Anything else goes through [`Held::read`].
    pub fn view(&self) -> &Recording {
        &self.view
    }

    /// What `work` reads of the recording, with the interpreter's lock released.
    pub fn read<T: Send>(
        &self,
        py: Python<'_>,
        work: impl FnOnce(&Arc<Recording>) -> Result<T, Failed> + Send,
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

fn open(source: Arc<Source>) -> Result<Recording, Error> {
    Recording::open(source, Cache::new(CACHE))
}

/// The recording at `path` with the annotations of the sidecar beside it, where there is one, and
/// what of that doesn't show. Refused whole or unreadable, it leaves the recording those inside it,
/// as `tickwave render` draws it.
fn open_beside(path: &Path) -> Result<(Recording, Vec<String>), Error> {
    let source = Arc::new(Source::File(File::open(path)?));
    let view = open(Arc::clone(&source))?;
    let Some(beside) = sidecar::found(path) else {
        return Ok((view, vec![]));
    };
    let name = beside.display();
    let without = |why: &dyn std::fmt::Display| {
        vec![format!(
            "{name}: {why}. Its annotations are left out, and those inside the recording read"
        )]
    };
    let read = match sidecar::read(&beside) {
        Ok(read) => read,
        Err(e) => return Ok((view, without(&e))),
    };
    let unread =
        (read.unread.iter()).map(|(include, e)| format!("{name}: the included {include}: {e}"));
    let unread = unread.collect();
    match view.with_sidecar(&read.files[0].1, &sidecar::included(&read.files)) {
        Ok(view) => Ok((view, unread)),
        Err(e) => Ok((open(source)?, without(&e))),
    }
}
