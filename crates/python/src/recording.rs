//! What a script calls: `tickwave.open` and the recording it gives.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use escapement_tickwave_look::thresholds::Thresholds;
use escapement_tickwave_look::{Lengths, pieces};
use escapement_tickwave_view::cursor::{AnalogCursor, DigitalCursor};
use escapement_tickwave_view::{ChannelInfo, ChannelKind, Error, Recording as View, time};
use numpy::{IntoPyArray, PyArrayMethods, PyUntypedArrayMethods};
use pyo3::exceptions::{PyOverflowError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::pybacked::PyBackedBytes;
use pyo3::sync::PyOnceLock;
use pyo3::types::{PyBytes, PyString, PyTuple};

use crate::annotations::Annotations;
use crate::arrays::{array_of, exact, fraction, is_whole, packed};
use crate::edges::{self, Edges};
use crate::error::warn;
use crate::held::{Held, NEVER};
use crate::items::{self, Items};
use crate::remade;
use crate::samples::{self, Samples};
use crate::thresholds;

/// Opens a recording, from a path or from its `bytes`, which are held and not copied. A capture of
/// another kind is converted first, with `convert`.
///
/// Its annotations are those of the sidecar beside it, `fault.annotations.toml` for
/// `fault.tickwave`, else the ones inside it.
#[pyfunction]
pub fn open(py: Python<'_>, source: &Bound<'_, PyAny>) -> PyResult<Recording> {
    match source.cast::<PyBytes>() {
        Ok(bytes) => Held::open_bytes(py, PyBackedBytes::from(bytes.clone())).map(Recording::of),
        Err(_) => Recording::at(py, source.extract()?),
    }
}

/// Puts recordings on one time axis in a new recording at `path`, and opens it: what `tickwave
/// merge` writes. Each brings its channels, and its annotations and decoders as it was opened with
/// them. A channel whose name an earlier recording has gets its file's name before its own.
///
/// `align` has the same moment as each recording has it, in order: `[a.edges("TRIG").rises[0],
/// b.edges("TRIG").rises[0]]`, or times as `"8.6 ms"`. The first stays, and the others move so that
/// theirs falls together with it. Without it, all of them start together.
///
/// A warning says what doesn't come along. A file already at `path` is a `FileExistsError`, and a
/// merge that fails or is stopped leaves nothing there.
#[pyfunction]
#[pyo3(signature = (recordings, path, align=None))]
pub fn merge(
    py: Python<'_>,
    recordings: Vec<Bound<'_, Recording>>,
    path: PathBuf,
    align: Option<Vec<Bound<'_, PyAny>>>,
) -> PyResult<Recording> {
    if let Some(given) = align
        .as_ref()
        .map(Vec::len)
        .filter(|&n| n != recordings.len())
    {
        return Err(PyValueError::new_err(format!(
            "align has {given} moments for {} recordings: give each its own",
            recordings.len()
        )));
    }
    let held: Vec<_> = recordings
        .iter()
        .map(|r| Arc::clone(&r.get().held))
        .collect();
    let align = align.unwrap_or_default();
    let align = align
        .iter()
        .zip(&held)
        .map(|(at, held)| tick(held.view(), "align", Some(at), 0));
    remade::joined(py, &held, &align.collect::<PyResult<Vec<_>>>()?, &path)?;
    Recording::at(py, path)
}

/// A channel worked out from others reads as any analog one.
fn kind(info: &ChannelInfo) -> &'static str {
    match info.kind {
        ChannelKind::Digital => "digital",
        ChannelKind::Analog | ChannelKind::Derived { .. } => "analog",
        ChannelKind::Unavailable => "unavailable",
    }
}

/// A channel of a recording.
#[pyclass(frozen, module = "tickwave")]
pub struct Channel {
    held: Arc<Held>,
    index: usize,
}

impl Channel {
    fn info(&self) -> &ChannelInfo {
        &self.held.view().channels()[self.index]
    }
}

#[pymethods]
impl Channel {
    #[getter]
    fn name(&self) -> &str {
        &self.info().name
    }

    /// "digital" or "analog", which a channel worked out from others is too. "unavailable" for one
    /// written in a way this version can't read.
    #[getter]
    fn kind(&self) -> &'static str {
        kind(self.info())
    }

    /// The unit of its samples, empty for a digital channel.
    #[getter]
    fn unit(&self) -> &str {
        &self.info().unit
    }

    /// The span it was recorded over: its first tick, and the one after its last. Samples can
    /// still be lost inside it, as `unknown` says of each read. `(0, 0)` for one that's
    /// unavailable.
    #[getter]
    fn known(&self, py: Python<'_>) -> PyResult<(i64, i64)> {
        if self.info().unavailable.is_some() {
            return Ok((0, 0));
        }
        self.held.read(py, |view| {
            let place = view.known(self.index)?;
            Ok((place.start(), place.end()))
        })
    }

    fn __repr__(&self) -> String {
        format!("<Channel {:?}, {}>", self.name(), self.kind())
    }
}

/// The figures a viewer shows of a digital channel's periods, each from one rise to the next.
#[pyclass(frozen, get_all, module = "tickwave")]
pub struct Periods {
    /// How many whole periods there are.
    count: u64,
    /// The running clock's period in ticks, which leaves out the pauses and stretched cycles that
    /// are few. None with no period.
    mean: Option<f64>,
    /// The shortest period in ticks, a `Fraction` where it isn't a whole number of them.
    least: Option<Py<PyAny>>,
    /// The longest period in ticks, a pause among them.
    most: Option<Py<PyAny>>,
    /// How long it's high in a period, in ticks: the median of its high pulses. None with no whole
    /// pulse.
    high: Option<Py<PyAny>>,
    /// Whether no one figure stands for the periods, as where the clock changes speed: the middle nine
    /// tenths of them lie over an eighth apart, and more than a tick of the instrument's.
    mixed: bool,
}

#[pymethods]
impl Periods {
    fn __repr__(&self) -> String {
        match self.mean {
            Some(mean) => format!("<Periods: {}, {mean} ticks each>", self.count),
            None => "<Periods: 0>".into(),
        }
    }
}

/// An open recording. Its times are ticks, whole numbers from 0; `seconds` turns them into time.
/// Threads can read one at once.
#[pyclass(frozen, module = "tickwave")]
pub struct Recording {
    held: Arc<Held>,
    annotations: PyOnceLock<Py<Annotations>>,
}

/// One end of a span as a script gives it, `name` the argument's: a tick, or a time as the commands
/// read one.
fn tick(
    view: &View,
    name: &str,
    asked: Option<&Bound<'_, PyAny>>,
    otherwise: i64,
) -> PyResult<i64> {
    let Some(asked) = asked else {
        return Ok(otherwise);
    };
    let Ok(text) = asked.cast::<PyString>() else {
        return asked.extract().map_err(|e: PyErr| {
            let py = asked.py();
            if e.is_instance_of::<PyOverflowError>(py) {
                PyValueError::new_err(format!("{name}: {asked}: out of range"))
            } else if e.is_instance_of::<PyTypeError>(py) {
                PyTypeError::new_err(format!(
                    "{name}: a tick is a whole number, and a time is text with a unit, as \"8.6 ms\""
                ))
            } else {
                e
            }
        });
    };
    let text = text.to_str()?;
    let bad = |why| PyValueError::new_err(format!("{name}: {text:?}: {why}"));
    let at = time::parse_time(text).ok_or_else(|| bad("neither ticks nor a time with a unit"))?;
    time::to_ticks(&at, view.timebase()).ok_or_else(|| bad("out of range"))
}

/// Which of the recording's sources channel `c` came from. A channel worked out from others has
/// theirs.
fn source_of(view: &View, c: usize) -> Result<usize, Error> {
    let c = match view.channels()[c].kind {
        ChannelKind::Derived { operands } => operands.0,
        _ => c,
    };
    let source = match view.channels()[c].kind {
        ChannelKind::Digital => DigitalCursor::bounds(view, c)?.0,
        _ => AnalogCursor::seek(view, c, 0, &NEVER)?.source(),
    };
    Ok(source as usize)
}

impl Recording {
    fn of(held: Held) -> Self {
        Self {
            held: Arc::new(held),
            annotations: PyOnceLock::new(),
        }
    }

    pub fn at(py: Python<'_>, path: PathBuf) -> PyResult<Self> {
        Held::open_file(py, path).map(Self::of)
    }

    fn span(
        &self,
        start: Option<&Bound<'_, PyAny>>,
        stop: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Range<i64>> {
        let view = self.held.view();
        let from = tick(view, "start", start, 0)?;
        let to = tick(view, "stop", stop, view.length().max(from))?;
        if from > to {
            return Err(PyValueError::new_err(format!(
                "the span ends before it starts: start is tick {from}, stop tick {to}"
            )));
        }
        Ok(from..to)
    }

    /// Channel `name`, for a call that reads only channels of kind `wanted`.
    fn channel(&self, name: &str, wanted: &str) -> PyResult<usize> {
        let c = self.held.channel(name)?;
        let is = kind(&self.held.view().channels()[c]);
        if is != wanted {
            return Err(PyValueError::new_err(format!(
                "{name} is {is}, and this reads {wanted} channels"
            )));
        }
        Ok(c)
    }
}

#[pymethods]
impl Recording {
    /// The path it was opened by. None where it was opened from bytes.
    #[getter]
    fn path(&self) -> Option<&Path> {
        self.held.path()
    }

    #[getter]
    fn title(&self) -> Option<&str> {
        self.held.view().title()
    }

    /// What its samples and edges hash to. A copy that only compresses them otherwise, or that has
    /// other annotations, has the same.
    #[getter]
    fn content_id(&self) -> Option<String> {
        self.held.view().content_id().map(|id| id.to_string())
    }

    /// The tick after its last.
    #[getter]
    fn length(&self) -> i64 {
        self.held.view().length()
    }

    /// How many ticks a second has, exactly. For a time in seconds use `seconds`: numpy divides an
    /// array by a `Fraction` into a slow array of objects.
    #[getter]
    fn ticks_per_second(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let timebase = self.held.view().timebase();
        fraction(py, timebase.num().into(), timebase.den().into())
    }

    /// Its channels in order, with those worked out from others.
    #[getter]
    fn channels<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let all = (0..self.held.view().channels().len()).map(|index| Channel {
            held: Arc::clone(&self.held),
            index,
        });
        PyTuple::new(py, all.collect::<Vec<_>>())
    }

    /// Its annotations, as they were when the recording was opened: open it again to see a sidecar
    /// written since. One that breaks a rule is left out, and a warning says which. So is one that
    /// names a decoded item, which has no place until the item is decoded.
    #[getter]
    fn annotations(&self, py: Python<'_>) -> PyResult<Py<Annotations>> {
        let read = self.annotations.get_or_try_init(py, || {
            let (written, left_out) =
                self.held.read(py, |view| {
                    view.load_markers()?;
                    let all = view.try_markers(i64::MIN..i64::MAX, None, usize::MAX)?;
                    let written: Vec<_> = all.entries.into_iter().map(|m| m.annotation).collect();
                    let mut left_out = view.markers_left_out().to_vec();
                    left_out.extend(view.decoded_aliases()?.iter().map(|(_, a)| {
                        format!("{}: it names a decoded item, {}", a.id, a.citation)
                    }));
                    Ok((written, left_out))
                })?;
            for why in self.held.beside() {
                warn(py, why)?;
            }
            for why in left_out {
                warn(py, &format!("left out of the annotations: {why}"))?;
            }
            Py::new(py, Annotations::new(py, written)?)
        })?;
        Ok(read.clone_ref(py))
    }

    /// Ticks as seconds, one or an array of them. They count from the recording's tick 0: add
    /// `source_start` for the capture's own time.
    fn seconds<'py>(&self, ticks: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        let py = ticks.py();
        let timebase = self.held.view().timebase();
        let (num, den) = (timebase.num() as f64, timebase.den());
        let whole = |t: i64| (i128::from(t) * i128::from(den)) as f64 / num;
        let part = |t: f64| t * den as f64 / num;
        if let Ok(t) = ticks.extract::<i64>() {
            return Ok(whole(t).into_pyobject(py)?.into_any());
        }
        let array = array_of(ticks)?;
        if array.getattr("ndim")?.extract::<usize>()? == 0 {
            // A mean, or a step that is a `Fraction`.
            return Ok(part(ticks.extract()?).into_pyobject(py)?.into_any());
        }
        let (shape, seconds): (Vec<usize>, Vec<f64>) = if is_whole(&array)? {
            let ticks = packed::<i64>(&array, "int64")?;
            let all = ticks.as_slice()?.iter().map(|&t| whole(t)).collect();
            (ticks.shape().to_vec(), all)
        } else {
            let ticks = packed::<f64>(&array, "float64")?;
            let all = ticks.as_slice()?.iter().map(|&t| part(t)).collect();
            (ticks.shape().to_vec(), all)
        };
        Ok(seconds.into_pyarray(py).reshape(shape)?.into_any())
    }

    /// The capture's own time, in seconds, at the recording's tick 0. It is below zero for a
    /// capture that began before its trigger, and differs between the channels of a merged
    /// recording. None where the capture didn't say.
    fn source_start(&self, py: Python<'_>, channel: &str) -> PyResult<Option<f64>> {
        let c = self.held.channel(channel)?;
        self.held.read(py, |view| {
            let Some(source) = view.sources().get(source_of(view, c)?) else {
                return Ok(None);
            };
            // Tick 0 in the source's own ticks, which `begin_s` is the time of the first of.
            let (num, den) = view.mapping(c)?.source_time(0);
            let (rate, at) = (source.timebase, num as f64 / den as f64);
            let past = at * rate.den() as f64 / rate.num() as f64;
            Ok(source.begin_s.map(|begin| begin + past))
        })
    }

    /// A channel's edges. `start` and `stop` are ticks, or times as `"8.6 ms"`; the whole recording
    /// without them.
    ///
    /// An analog channel needs `low` and `high`, in its unit. It rises on the first sample at
    /// `high` or above, and falls on the first at `low` or below. Until it has reached one of them,
    /// at its start or after samples were lost, its level isn't known, and reaching it is no edge.
    #[pyo3(signature = (channel, start=None, stop=None, low=None, high=None))]
    fn edges(
        &self,
        py: Python<'_>,
        channel: &str,
        start: Option<&Bound<'_, PyAny>>,
        stop: Option<&Bound<'_, PyAny>>,
        low: Option<f64>,
        high: Option<f64>,
    ) -> PyResult<Edges> {
        let c = self.held.channel(channel)?;
        let info = &self.held.view().channels()[c];
        let span = self.span(start, stop)?;
        let refused = |why: String| Err(PyValueError::new_err(format!("{channel} {why}")));
        let levels = match (kind(info), low, high) {
            ("analog", Some(low), Some(high)) if low <= high => self.held.read(py, |view| {
                Ok(thresholds::read(view, c, span, Thresholds { low, high })?)
            }),
            ("analog", Some(low), Some(high)) => refused(format!(
                "can't rise at {high} and fall at {low}: low is above high"
            )),
            ("analog", ..) => refused(format!(
                "is analog: its edges need low and high, in {}",
                info.unit
            )),
            (_, None, None) => self.held.read(py, |view| Ok(edges::read(view, c, span)?)),
            _ => refused("isn't analog: its edges take no low or high".into()),
        }?;
        Ok(Edges::new(py, levels))
    }

    /// An analog channel's samples whose ticks lie in the span. `start` and `stop` are ticks, or
    /// times as `"8.6 ms"`; the whole recording without them. One worked out from others is read
    /// the same way, each value worked out as a viewer does.
    #[pyo3(signature = (channel, start=None, stop=None))]
    fn samples(
        &self,
        py: Python<'_>,
        channel: &str,
        start: Option<&Bound<'_, PyAny>>,
        stop: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Samples> {
        let c = self.channel(channel, "analog")?;
        let span = self.span(start, stop)?;
        let read = self
            .held
            .read(py, |view| Ok(samples::read(view, c, span)?))?;
        Ok(Samples::new(py, Arc::clone(&self.held), c, read))
    }

    /// The figures a viewer shows of a selection: a digital channel's periods over the span, one
    /// that ends at `stop` itself among them. None is counted across a stretch that isn't known.
    #[pyo3(signature = (channel, start=None, stop=None))]
    fn periods(
        &self,
        py: Python<'_>,
        channel: &str,
        start: Option<&Bound<'_, PyAny>>,
        stop: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Periods> {
        let c = self.channel(channel, "digital")?;
        let span = self.span(start, stop)?;
        let (stats, m, high, mixed) = self.held.read(py, |view| {
            let through = span.start..span.end.saturating_add(1);
            let read = view.periods(c, through.clone(), &NEVER)?;
            let [periods, high] = lengths(view, c, &through)?;
            let (high, mixed) = (high.figures(), periods.mixed(1.0));
            Ok((read.stats, view.mapping(c)?.m(), high, mixed))
        })?;
        // The core counts in the channel's source's ticks, each `m` of the recording's.
        let ticks = |k: i64| exact(py, i128::from(k) * i128::from(m.num()), m.den().into());
        let high = high.map(|h| ticks(h.median.round() as i64)).transpose()?;
        let Some(stats) = stats else {
            return Ok(Periods {
                count: 0,
                mean: None,
                least: None,
                most: None,
                high,
                mixed,
            });
        };
        let used = stats.used as f64 * m.den() as f64;
        Ok(Periods {
            count: stats.count,
            mean: Some(stats.source_span as f64 * m.num() as f64 / used),
            least: Some(ticks(stats.source_min)?),
            most: Some(ticks(stats.source_max)?),
            high,
            mixed,
        })
    }

    /// The items of one kind that a decoder finds, in the order they start in: `"swd/transfer"`, or
    /// `"transfer"` alone. `start` and `stop` are ticks, or times as `"8.6 ms"`; the whole recording
    /// without them. An item that reaches into the span is in it whole.
    ///
    /// `recipe` says what to decode, as `tickwave decode -d` takes it: `"uart:line=TX,baud=115200"`,
    /// or a list of those where one decoder reads another. A path to a file of `[[decode]]` tables
    /// does too, or text that ends in `.toml`. Without it, the recording's annotations say.
    #[pyo3(signature = (kind, start=None, stop=None, recipe=None))]
    fn items(
        &self,
        py: Python<'_>,
        kind: &str,
        start: Option<&Bound<'_, PyAny>>,
        stop: Option<&Bound<'_, PyAny>>,
        recipe: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Items> {
        let span = self.span(start, stop)?;
        let given = items::Given::of(recipe)?;
        let asked = items::Asked {
            kind,
            from: start.map(|_| span.start),
            to: stop.map(|_| span.end),
        };
        if recipe.is_none() {
            for why in self.held.beside() {
                warn(py, why)?;
            }
        }
        let rows = self
            .held
            .read(py, |view| items::read(view, &given, &asked))?;
        Items::new(py, rows)
    }

    /// Writes a part of it to a new recording at `path`, and opens that: what `tickwave trim` writes.
    /// `start` and `stop` are ticks, or times as `"8.6 ms"`; the recording's own ends without them.
    ///
    /// The annotations in that part and the decoders come along, as this recording was opened with
    /// them, and tick 0 is at `start`. A warning says what else is left out. A file already at `path`
    /// is a `FileExistsError`, and a trim that fails or is stopped leaves nothing there.
    #[pyo3(signature = (path, start=None, stop=None))]
    fn trim(
        &self,
        py: Python<'_>,
        path: PathBuf,
        start: Option<&Bound<'_, PyAny>>,
        stop: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let span = self.span(start, stop)?;
        let stretch = span.start.max(0)..span.end.min(self.length());
        if stretch.is_empty() {
            return Err(PyValueError::new_err(format!(
                "nothing of the recording is in ticks {} to {}: it runs from 0 to {}",
                span.start,
                span.end,
                self.length()
            )));
        }
        remade::cut(py, &self.held, stretch, &path)?;
        Self::at(py, path)
    }

    fn __repr__(&self) -> String {
        let name = match (self.path(), self.title()) {
            (Some(path), _) => path.display().to_string(),
            (None, Some(title)) => title.to_owned(),
            (None, None) => "from bytes".into(),
        };
        format!("<Recording {name}>")
    }
}

/// How long channel `c`'s periods last, from a rise to the next, and how long it's high in each, in its
/// source's ticks.
fn lengths(view: &View, c: usize, span: &Range<i64>) -> Result<[Lengths; 2], Error> {
    let [mut periods, mut high] = [Lengths::default(), Lengths::default()];
    let mut rise = None;
    pieces(view, c, span, &NEVER, |p| match (p.is_pulse(), p.level) {
        (true, true) => {
            high.add(p.length(), p.from.axis);
            rise = Some(p.from);
        }
        (true, false) => {
            if let Some(from) = rise.take() {
                periods.add(p.to.source.saturating_sub(from.source), from.axis);
            }
        }
        (false, _) => rise = None,
    })?;
    Ok([periods, high])
}
