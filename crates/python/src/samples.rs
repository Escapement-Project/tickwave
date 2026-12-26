//! An analog channel's samples as arrays, a stretch of them at a time.

use std::io::ErrorKind;
use std::ops::Range;
use std::sync::Arc;

use escapement_tickwave_view::format::samples::Values;
use escapement_tickwave_view::runs::Runs;
use escapement_tickwave_view::spans::known_spans;
use escapement_tickwave_view::{Error, Recording};
use numpy::{IntoPyArray, PyArray1, PyArray2};
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;

use crate::arrays::{exact, spans_array};
use crate::error::no_memory;
use crate::held::{Held, NEVER, look};

/// The samples one step of a read takes.
const STEP: u64 = 1 << 20;

/// Reads samples `of` of analog channel `c`, whose places are `runs`, a step at a time: `each`
/// gets the number of the first in a step, then their values. It stops where `each` gives false.
pub fn walk(
    view: &Recording,
    c: usize,
    runs: &Runs,
    of: Range<u64>,
    mut each: impl FnMut(u64, &Values, Range<usize>) -> Result<bool, Error>,
) -> Result<(), Error> {
    let mut at = of.start;
    while at < of.end {
        let last = at.saturating_add(STEP).min(of.end) - 1;
        let span = runs.tick(at)..runs.tick(last).saturating_add(1);
        let (first, values) = view.samples(c, span, &NEVER)?;
        // A tick can hold several samples, where a merge gave the axis longer ticks than theirs.
        let skip = usize::try_from(at.saturating_sub(first)).unwrap_or(usize::MAX);
        let upto = usize::try_from(last + 1 - first.min(last)).unwrap_or(usize::MAX);
        let some = skip..upto.min(values.len());
        if some.is_empty() {
            return Err(std::io::Error::from(ErrorKind::UnexpectedEof).into());
        }
        let n = some.len() as u64;
        if !each(at, &values, some)? {
            break;
        }
        at += n;
    }
    Ok(())
}

/// The value of sample `i` of `values` in the channel's unit.
pub fn value(values: &Values, i: usize) -> f64 {
    match values {
        Values::F32(v) => v[i].into(),
        Values::F64(v) => v[i],
        // `Recording::samples` gives neither: it works an `int` channel's values out.
        Values::U64(v) => v[i] as f64,
        Values::I64(v) => v[i] as f64,
    }
}

/// An analog channel's values over a span, and which of its samples they are.
pub struct Read {
    values: Values,
    of: Range<u64>,
    /// The first sample's tick and the ticks from each to the next, both exact, over one
    /// denominator: `(first, step, denominator)`. None where they aren't evenly spaced.
    grid: Option<(i128, i128, i128)>,
    unknown: Vec<Range<i64>>,
}

/// Reads analog channel `c`'s samples over `span`.
pub fn read(view: &Recording, c: usize, span: Range<i64>) -> Result<Read, Error> {
    let runs = view.runs(c)?;
    let from = view.index_at(c, span.start)?;
    let of = from..view.index_at(c, span.end)?.max(from);
    // The empty one says which type the channel's samples come in.
    let (_, mut values) = view.samples(c, span.start..span.start, &NEVER)?;
    walk(view, c, &runs, of.clone(), |_, some, at| {
        match (&mut values, some) {
            (Values::F32(all), Values::F32(some)) => {
                all.try_reserve(at.len()).map_err(no_memory)?;
                all.extend_from_slice(&some[at]);
            }
            (Values::F64(all), some) => {
                all.try_reserve(at.len()).map_err(no_memory)?;
                all.extend(at.map(|i| value(some, i)));
            }
            _ => return Err(std::io::Error::from(ErrorKind::InvalidData).into()),
        }
        Ok(true)
    })?;
    let known = known_spans(&view.known(c)?, span.start, span.end);
    Ok(Read {
        values,
        grid: grid(&runs, &of),
        of,
        unknown: between(&known, span),
    })
}

/// The grid samples `of` lie on, where one run holds them all.
fn grid(runs: &Runs, of: &Range<u64>) -> Option<(i128, i128, i128)> {
    let starts = runs.breaks.partition_point(|b| b.index <= of.start);
    if of.is_empty() || runs.breaks.get(starts).is_some_and(|b| b.index < of.end) {
        return None;
    }
    let (d, m) = (runs.grid.d(), runs.map.m());
    let place = runs.grid.sample_place(runs.first, runs.breaks, of.start);
    Some((
        runs.map.axis_time(place, d)?,
        i128::try_from(runs.grid.step())
            .ok()?
            .checked_mul(m.num().into())?,
        i128::from(d) * i128::from(m.den()),
    ))
}

/// What `known`, spans in order, leaves of `span`.
fn between(known: &[Range<i64>], span: Range<i64>) -> Vec<Range<i64>> {
    let ends = (known.iter().map(|k| k.start)).chain([span.end]);
    let starts = [span.start].into_iter().chain(known.iter().map(|k| k.end));
    let gaps = starts.zip(ends).map(|(from, to)| from..to);
    gaps.filter(|gap| !gap.is_empty()).collect()
}

/// An analog channel's samples over a span.
#[pyclass(frozen, module = "tickwave")]
pub struct Samples {
    held: Arc<Held>,
    channel: usize,
    values: Py<PyAny>,
    of: Range<u64>,
    grid: Option<(i128, i128, i128)>,
    unknown: Py<PyArray2<i64>>,
    ticks: PyOnceLock<Py<PyArray1<i64>>>,
}

impl Samples {
    pub fn new(py: Python<'_>, held: Arc<Held>, channel: usize, read: Read) -> Self {
        let values = match read.values {
            Values::F32(mut v) => {
                v.shrink_to_fit();
                v.into_pyarray(py).into_any()
            }
            values => {
                let v: Vec<f64> = match values {
                    Values::F64(mut v) => {
                        v.shrink_to_fit();
                        v
                    }
                    other => (0..other.len()).map(|i| value(&other, i)).collect(),
                };
                v.into_pyarray(py).into_any()
            }
        };
        Self {
            held,
            channel,
            values: values.unbind(),
            of: read.of,
            grid: read.grid,
            unknown: spans_array(py, &read.unknown),
            ticks: PyOnceLock::new(),
        }
    }
}

/// Each of samples `of`'s ticks.
fn ticks(runs: &Runs, of: Range<u64>) -> Result<Vec<i64>, Error> {
    let mut out = Vec::new();
    let n = usize::try_from(of.end - of.start).map_err(no_memory)?;
    out.try_reserve_exact(n).map_err(no_memory)?;
    let mut at = of.start;
    while at < of.end {
        look()?;
        let run = runs.grid.run_of(runs.first, runs.breaks, at);
        let k = runs.breaks.partition_point(|b| b.index <= at);
        let next = runs.breaks.get(k).map_or(of.end, |b| b.index);
        let to = next.min(of.end).min(at + STEP);
        out.extend((at..to).map(|i| runs.at(runs.grid.place(run, i))));
        at = to;
    }
    Ok(out)
}

#[pymethods]
impl Samples {
    /// Each sample in the channel's unit: float32 where the capture stores no more, else float64.
    #[getter]
    fn values(&self, py: Python<'_>) -> Py<PyAny> {
        self.values.clone_ref(py)
    }

    /// The first sample's tick, where the samples are evenly spaced: sample `i` is at
    /// `first + i * step`, rounded down. None where samples were lost or the capture paused among
    /// them, or there are none.
    #[getter]
    fn first(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.grid
            .map(|(first, _, den)| exact(py, first, den))
            .transpose()
    }

    /// The ticks from one sample to the next, where they are evenly spaced, else None. A
    /// `Fraction` where that isn't a whole number, as after a merge: multiply by `ticks` then, not
    /// by this, since numpy makes a slow array of objects of a `Fraction`.
    #[getter]
    fn step(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.grid
            .map(|(_, step, den)| exact(py, step, den))
            .transpose()
    }

    /// Each sample's tick, worked out the first time it is asked for.
    #[getter]
    fn ticks(&self, py: Python<'_>) -> PyResult<Py<PyArray1<i64>>> {
        let made = self.ticks.get_or_try_init(py, || {
            let made = (self.held).read(py, |view| {
                Ok(ticks(&view.runs(self.channel)?, self.of.clone())?)
            })?;
            Ok::<_, PyErr>(made.into_pyarray(py).unbind())
        })?;
        Ok(made.clone_ref(py))
    }

    /// The spans no sample covers, one to a row, each from its first tick to the one after its
    /// last: samples lost, a pause of the capture's, and before it began or after it ended.
    #[getter]
    fn unknown(&self, py: Python<'_>) -> Py<PyArray2<i64>> {
        self.unknown.clone_ref(py)
    }
}
