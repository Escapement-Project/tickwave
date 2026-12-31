//! tickwave's Python package: a recording as numpy arrays that carry names, exact times and what
//! isn't known.
//!
//! It turns a script's arguments into the view crate's and that crate's answers into arrays. The
//! rules (how a time is read, what a period is, where a channel is known) stay there, those of
//! decoding in `present` and those of converting in `import`, where the commands have them too. Start
//! from `recording`, which has every call a script makes; `held` is how each of them reads.
//! `python/tickwave/__init__.pyi` types it all for a checker, and is written by hand:
//! `tests/test_stub.py` holds the two together.

mod annotations;
mod arrays;
mod convert;
mod edges;
mod error;
mod held;
mod items;
mod recording;
mod remade;
mod samples;
mod thresholds;

/// The compiled half of `tickwave`, whose `__init__.py` gives a script its names.
#[pyo3::pymodule]
mod _tickwave {
    use numpy::{PyArray1, PyArrayMethods};
    use pyo3::prelude::*;

    #[pymodule_export]
    use crate::annotations::{Annotation, Annotations};
    #[pymodule_export]
    use crate::convert::{convert, convert_one_capture, ready};
    #[pymodule_export]
    use crate::edges::Edges;
    #[pymodule_export]
    use crate::error::NotFound;
    #[pymodule_export]
    use crate::items::Items;
    #[pymodule_export]
    use crate::recording::{Channel, Periods, Recording, merge, open};
    #[pymodule_export]
    use crate::samples::Samples;

    /// Has numpy ready before a read needs it. The numpy crate imports what it needs at the first
    /// array it makes and the first it reads: a Ctrl-C just then makes the one panic, and is lost in
    /// the other.
    #[pymodule_init]
    fn init(module: &Bound<'_, PyModule>) -> PyResult<()> {
        crate::error::plain(module.py())?;
        module.py().import("numpy")?;
        PyArray1::<i64>::zeros(module.py(), 0, false).readonly();
        Ok(())
    }
}
