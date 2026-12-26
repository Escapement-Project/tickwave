//! What a script sees of a failure: `OSError` for the file, `ValueError` for what a file or an
//! argument says, `NotFound` for a name the recording doesn't have.

use std::io::ErrorKind;
use std::path::Path;

use escapement_tickwave_view::Error;
use pyo3::exceptions::{PyKeyError, PyMemoryError, PyOSError, PyValueError};
use pyo3::prelude::*;

pyo3::create_exception!(
    tickwave,
    NotFound,
    PyKeyError,
    "The recording has no channel or annotation by that name. Its text names those it has."
);

/// For memory there isn't, which Python calls a `MemoryError`.
pub fn no_memory<E>(_: E) -> Error {
    std::io::Error::from(ErrorKind::OutOfMemory).into()
}

/// `e`, met in the recording at `path`, as the exception a script gets.
pub fn raise(e: Error, path: Option<&Path>) -> PyErr {
    let named = |e: &dyn std::fmt::Display| match path {
        Some(path) => format!("{}: {e}", path.display()),
        None => e.to_string(),
    };
    let e = match e {
        Error::Io(e) => e,
        e => return PyValueError::new_err(named(&e)),
    };
    if let Some(code) = e.raw_os_error() {
        // Python picks the subclass by the code, which Windows gives as the fourth argument.
        let text = e.to_string();
        let text = (text.strip_suffix(&format!(" (os error {code})"))).unwrap_or(&text);
        return PyOSError::new_err((
            code,
            text.to_owned(),
            path.map(|p| p.as_os_str().to_owned()),
            code,
        ));
    }
    match (e.kind(), e.downcast::<PyErr>()) {
        // A Ctrl-C met while reading, or whatever the script's own handler raised.
        (_, Ok(raised)) => raised,
        (ErrorKind::OutOfMemory, Err(_)) => PyMemoryError::new_err(()),
        (_, Err(e)) => PyValueError::new_err(named(&e)),
    }
}
