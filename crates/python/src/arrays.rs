//! Between Rust's numbers and numpy's.

use std::ops::Range;

use numpy::ndarray::Array2;
use numpy::{IntoPyArray, PyArray2, PyReadonlyArrayDyn};
use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::IntoPyDict;

/// Spans as an (n, 2) array.
pub fn spans_array(py: Python<'_>, spans: &[Range<i64>]) -> Py<PyArray2<i64>> {
    let of = |(row, end): (usize, usize)| match end {
        0 => spans[row].start,
        _ => spans[row].end,
    };
    (Array2::from_shape_fn((spans.len(), 2), of))
        .into_pyarray(py)
        .unbind()
}

pub fn fraction(py: Python<'_>, num: i128, den: i128) -> PyResult<Py<PyAny>> {
    let class = py.import("fractions")?.getattr("Fraction")?;
    Ok(class.call1((num, den))?.unbind())
}

/// `num / den`, exactly: an `int` where that is whole, else a `Fraction`.
pub fn exact(py: Python<'_>, num: i128, den: i128) -> PyResult<Py<PyAny>> {
    match num % den {
        0 => Ok((num / den).into_pyobject(py)?.into_any().unbind()),
        _ => fraction(py, num, den),
    }
}

/// `value` as a numpy array, whatever it holds.
pub fn array_of<'py>(value: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
    value
        .py()
        .import("numpy")?
        .call_method1("asarray", (value,))
}

/// Whether numpy takes every value that `array`'s type has as a `dtype` with nothing lost.
fn casts(array: &Bound<'_, PyAny>, dtype: &str) -> PyResult<bool> {
    let numpy = array.py().import("numpy")?;
    (numpy.call_method1("can_cast", (array.getattr("dtype")?, dtype))?).extract()
}

/// Whether numpy takes every value of `array` as an int64 with nothing lost.
pub fn is_whole(array: &Bound<'_, PyAny>) -> PyResult<bool> {
    // A list with nothing in it is an array of float64.
    Ok(array.getattr("size")?.extract::<usize>()? == 0 || casts(array, "int64")?)
}

/// `array` as `dtype`, its values side by side in memory, copied where they aren't yet.
pub fn packed<'py, T: numpy::Element>(
    array: &Bound<'py, PyAny>,
    dtype: &str,
) -> PyResult<PyReadonlyArrayDyn<'py, T>> {
    let py = array.py();
    let kwargs = [("requirements", ["C_CONTIGUOUS", "ALIGNED"])].into_py_dict(py)?;
    let packed = (py.import("numpy")?).call_method("require", (array, dtype), Some(&kwargs))?;
    packed.extract()
}

/// `value`, an array or a list of ticks, as int64. Anything but whole numbers is a `TypeError`: a
/// time in seconds taken for a tick would read as tick 0.
pub fn ticks_of<'py>(value: &Bound<'py, PyAny>) -> PyResult<PyReadonlyArrayDyn<'py, i64>> {
    let array = array_of(value)?;
    if !is_whole(&array)? {
        if !casts(&array, "uint64")? {
            let dtype = array.getattr("dtype")?;
            return Err(PyTypeError::new_err(format!(
                "ticks are whole numbers that fit an int64: this is an array of {dtype}"
            )));
        }
        let last: u64 = array.call_method0("max")?.extract()?;
        if i64::try_from(last).is_err() {
            return Err(PyValueError::new_err(format!(
                "tick {last} is past {}, the last an int64 holds",
                i64::MAX
            )));
        }
    }
    packed(&array, "int64")
}
