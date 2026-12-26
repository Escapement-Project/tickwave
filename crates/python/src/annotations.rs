//! A recording's annotations, in order, each also found by its id.

use escapement_tickwave_view::format::annotations::Annotation as Written;
use pyo3::prelude::*;
use pyo3::types::{PyIterator, PyString, PyTuple};

use crate::error::NotFound;

/// A note on a span of a recording, or on one tick.
#[pyclass(frozen, get_all, module = "tickwave")]
pub struct Annotation {
    /// Its id: a hand-written one's own, or the generator's name, `/` and the id it gave.
    id: String,
    /// What a viewer shows of it. None where it has none.
    label: Option<String>,
    /// Its first tick.
    start: i64,
    /// The tick after its last. None for a note on one tick.
    end: Option<i64>,
    /// The channels it's on. Empty for one on every channel.
    channels: Py<PyTuple>,
}

impl Annotation {
    fn new(py: Python<'_>, written: Written) -> PyResult<Self> {
        Ok(Self {
            channels: PyTuple::new(py, written.channels)?.unbind(),
            id: written.id,
            label: written.label,
            start: written.start,
            end: written.end,
        })
    }
}

#[pymethods]
impl Annotation {
    fn __repr__(&self) -> String {
        let end = self.end.map_or(String::new(), |end| format!("..{end}"));
        format!("<Annotation {:?} at {}{end}>", self.id, self.start)
    }
}

/// A recording's annotations by their start: `annotations[0]`, or `annotations["reset"]` by id.
#[pyclass(frozen, sequence, module = "tickwave")]
pub struct Annotations(Py<PyTuple>);

impl Annotations {
    pub fn new(py: Python<'_>, written: Vec<Written>) -> PyResult<Self> {
        let all = (written.into_iter())
            .map(|a| Py::new(py, Annotation::new(py, a)?))
            .collect::<PyResult<Vec<_>>>()?;
        Ok(Self(PyTuple::new(py, all)?.unbind()))
    }

    fn by_id<'py>(&self, py: Python<'py>, id: &str) -> PyResult<Option<Bound<'py, PyAny>>> {
        for a in self.0.bind(py) {
            if a.cast::<Annotation>()?.get().id == id {
                return Ok(Some(a));
            }
        }
        Ok(None)
    }
}

#[pymethods]
impl Annotations {
    fn __len__(&self, py: Python<'_>) -> usize {
        self.0.bind(py).len()
    }

    fn __iter__<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyIterator>> {
        self.0.bind(py).try_iter()
    }

    fn __contains__(&self, value: &Bound<'_, PyAny>) -> PyResult<bool> {
        match value.cast::<PyString>() {
            Ok(id) => Ok(self.by_id(value.py(), id.to_str()?)?.is_some()),
            Err(_) => self.0.bind(value.py()).contains(value),
        }
    }

    fn __getitem__<'py>(&self, key: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        let py = key.py();
        let Ok(id) = key.cast::<PyString>() else {
            return self.0.bind(py).as_any().get_item(key);
        };
        let id = id.to_str()?;
        self.by_id(py, id)?.ok_or_else(|| {
            let has = (self.0.bind(py).iter())
                .filter_map(|a| Some(a.cast::<Annotation>().ok()?.get().id.clone()));
            let has: Vec<String> = has.collect();
            NotFound::new_err(format!("no annotation {id:?}; the recording has {has:?}"))
        })
    }
}
