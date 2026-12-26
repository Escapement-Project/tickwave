//! What a script sees of a failure: `OSError` for a file, `ValueError` for what a file or an
//! argument says, `NotFound` for a name the recording doesn't have. What a call leaves out, and goes
//! on without, is a warning.

use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use escapement_tickwave_view::Error;
use pyo3::exceptions::{
    PyException, PyFileExistsError, PyFileNotFoundError, PyKeyError, PyMemoryError, PyOSError,
    PyPermissionError, PyRuntimeError, PyValueError,
};
use pyo3::prelude::*;

pyo3::create_exception!(
    tickwave,
    NotFound,
    PyKeyError,
    "The recording has no channel or annotation by that name, or its decoders no such kind of item. \
     Its text names those there are."
);

/// Has `NotFound` print its text as other exceptions do: a `KeyError` prints it in quotes.
pub fn plain(py: Python<'_>) -> PyResult<()> {
    let str = py.get_type::<PyException>().getattr("__str__")?;
    py.get_type::<NotFound>().setattr("__str__", str)
}

/// Why a call failed, before it has the interpreter's lock to say so.
#[derive(Debug)]
pub enum Failed {
    /// Reading the recording failed.
    Read(Error),
    /// Reading or writing another file did.
    File(PathBuf, io::Error),
    /// An argument, or a file it names, says what can't be done.
    Said(String),
    NotFound(String),
    /// tickwave broke a rule of its own.
    Fault(String),
}

impl From<Error> for Failed {
    fn from(e: Error) -> Self {
        Self::Read(e)
    }
}

/// Tells a script that listens, on `tickwave`'s logger, what a call chose for it.
pub fn tell(py: Python<'_>, text: &str) -> PyResult<()> {
    let log = (py.import("logging")?).call_method1("getLogger", ("tickwave",))?;
    log.call_method1("info", ("%s", text))?;
    Ok(())
}

/// Warns the script of what a call leaves out.
pub fn warn(py: Python<'_>, text: &str) -> PyResult<()> {
    py.import("warnings")?.call_method1("warn", (text,))?;
    Ok(())
}

/// For memory there isn't, which Python calls a `MemoryError`.
pub fn no_memory<E>(_: E) -> Error {
    io::Error::from(ErrorKind::OutOfMemory).into()
}

/// `failed`, met in the recording at `path`, as the exception a script gets.
pub fn raise(failed: Failed, path: Option<&Path>) -> PyErr {
    match failed {
        Failed::Read(Error::Io(e)) => raise_io(e, path),
        Failed::Read(e) => PyValueError::new_err(named(&e, path)),
        Failed::File(path, e) => raise_io(e, Some(&path)),
        Failed::Said(why) => PyValueError::new_err(why),
        Failed::NotFound(why) => NotFound::new_err(why),
        Failed::Fault(why) => PyRuntimeError::new_err(format!(
            "a fault in tickwave itself, not in the script: {why}"
        )),
    }
}

fn named(e: &dyn std::fmt::Display, path: Option<&Path>) -> String {
    match path {
        Some(path) => format!("{}: {e}", path.display()),
        None => e.to_string(),
    }
}

fn raise_io(e: io::Error, path: Option<&Path>) -> PyErr {
    let Some(code) = e.raw_os_error() else {
        return match e.kind() {
            ErrorKind::OutOfMemory => PyMemoryError::new_err(()),
            ErrorKind::AlreadyExists => {
                // EEXIST is 17 on every system.
                PyFileExistsError::new_err((
                    17,
                    "File exists",
                    path.map(|p| p.as_os_str().to_owned()),
                ))
            }
            ErrorKind::NotFound => PyFileNotFoundError::new_err(named(&e, path)),
            ErrorKind::PermissionDenied => PyPermissionError::new_err(named(&e, path)),
            _ => PyValueError::new_err(named(&e, path)),
        };
    };
    // Python picks the subclass by the code, which Windows gives as the fourth argument.
    let text = e.to_string();
    let text = (text.strip_suffix(&format!(" (os error {code})"))).unwrap_or(&text);
    PyOSError::new_err((
        code,
        text.to_owned(),
        path.map(|p| p.as_os_str().to_owned()),
        code,
    ))
}
