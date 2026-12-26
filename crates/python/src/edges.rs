//! A channel's edges as arrays, and its level at any tick between them.

use std::ops::Range;

use escapement_tickwave_view::cursor::{Budget, DigitalCursor, Seen, Until};
use escapement_tickwave_view::{Error, Recording};
use numpy::{
    IntoPyArray, PyArray1, PyArray2, PyArrayMethods, PyReadonlyArray1, PyUntypedArrayMethods,
};
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;

use crate::arrays::{spans_array, ticks_of};
use crate::error::{no_memory, raise};
use crate::held::{NEVER, look};

/// From `tick` on, the level is `level` until the edges from number `edge` on change it: where a
/// read starts, and where the level becomes known or stops being known.
struct Turn {
    tick: i64,
    level: Option<bool>,
    edge: usize,
}

/// A channel's edges over a span as they are read, and its level between them.
pub struct Levels {
    span: Range<i64>,
    /// The level just before the span.
    before: Option<bool>,
    /// In order, the first at the span's start.
    turns: Vec<Turn>,
    ticks: Vec<i64>,
}

impl Levels {
    /// Nothing known over `span` yet, and `before` the level just before it.
    pub fn new(span: Range<i64>, before: Option<bool>) -> Self {
        let first = Turn {
            tick: span.start,
            level: before,
            edge: 0,
        };
        Self {
            span,
            before,
            turns: vec![first],
            ticks: Vec::new(),
        }
    }

    pub fn edge(&mut self, tick: i64) -> Result<(), Error> {
        if self.ticks.len() == self.ticks.capacity() {
            // As a `Vec` grows, but saying so where there's no memory left for it.
            let more = self.ticks.len().max(1 << 10);
            (self.ticks.try_reserve_exact(more)).map_err(no_memory)?;
        }
        self.ticks.push(tick);
        Ok(())
    }

    /// The level from `tick` on, None where it isn't known.
    pub fn turn(&mut self, tick: i64, level: Option<bool>) {
        let edge = self.ticks.len();
        if let Some(last) = self.turns.last_mut()
            && (last.tick, last.edge) == (tick, edge)
        {
            last.level = level;
        } else {
            self.turns.push(Turn { tick, level, edge });
        }
    }

    /// The level the span starts at, before an edge at its very start.
    fn first(&self) -> Option<bool> {
        self.turns[0].level
    }

    /// The spans its level isn't known over.
    fn unknown(&self) -> Vec<Range<i64>> {
        let ends = (self.turns[1..].iter().map(|t| t.tick)).chain([self.span.end]);
        let mut out: Vec<Range<i64>> = Vec::new();
        for (turn, end) in self.turns.iter().zip(ends) {
            if turn.level.is_some() || turn.tick >= end {
                continue;
            }
            match out.last_mut() {
                Some(last) if last.end == turn.tick => last.end = end,
                _ => out.push(turn.tick..end),
            }
        }
        out
    }
}

/// Reads digital channel `c`'s edges over `span`.
pub fn read(view: &Recording, c: usize, span: Range<i64>) -> Result<Levels, Error> {
    // It passes each block once, so it leaves the recording's cache to reads that come back.
    const BATCH: Budget = Budget {
        items: 1 << 16,
        block_bytes: u32::MAX,
        keep: false,
    };
    let held = span.start.max(0)..span.end.min(view.length());
    if held.is_empty() {
        return Ok(Levels::new(span, None));
    }
    let mut cursor = DigitalCursor::seek(view, c, held.start, &BATCH, &NEVER)?;
    let mut levels = Levels::new(span, cursor.level());
    let mut seen = Vec::new();
    loop {
        seen.clear();
        let batch = cursor.next_in(view, Until::Axis(held.end), &BATCH, &NEVER, &mut seen)?;
        for s in &seen {
            match *s {
                Seen::Edge(e) => levels.edge(e.axis)?,
                Seen::Known { axis, level, .. } => levels.turn(axis, Some(level)),
                Seen::Unknown { axis, .. } => levels.turn(axis, None),
                Seen::Sample(_) | Seen::Break { .. } | Seen::Lost { .. } => {}
            }
        }
        if batch.reached >= held.end || batch.taken == 0 {
            break;
        }
    }
    if held.end < levels.span.end {
        levels.turn(held.end, None);
    }
    Ok(levels)
}

/// A channel's edges over a span, and its level at any tick of it.
#[pyclass(frozen, module = "tickwave")]
pub struct Edges {
    /// Its ticks, in the array below.
    levels: Levels,
    ticks: Py<PyArray1<i64>>,
    unknown: Py<PyArray2<i64>>,
    rises: PyOnceLock<Py<PyArray1<i64>>>,
    falls: PyOnceLock<Py<PyArray1<i64>>>,
}

fn number(level: Option<bool>) -> i8 {
    level.map_or(-1, i8::from)
}

/// How many of `sorted`, from the first on, are `within`, looked for outwards from `near`: where
/// the ticks asked for are in order, the last answer is close to the next.
fn count(sorted: &[i64], near: usize, within: impl Fn(i64) -> bool) -> usize {
    let mut from = match near.checked_sub(1).and_then(|k| sorted.get(k)) {
        Some(&t) if within(t) => near,
        _ => 0,
    };
    let mut step = 1;
    while sorted.get(from + step - 1).is_some_and(|&t| within(t)) {
        from += step;
        step *= 2;
    }
    let to = (from + step - 1).min(sorted.len());
    from + sorted[from..to].partition_point(|&t| within(t))
}

impl Edges {
    pub fn new(py: Python<'_>, mut levels: Levels) -> Self {
        let mut ticks = std::mem::take(&mut levels.ticks);
        ticks.shrink_to_fit();
        Self {
            unknown: spans_array(py, &levels.unknown()),
            levels,
            ticks: ticks.into_pyarray(py).unbind(),
            rises: PyOnceLock::new(),
            falls: PyOnceLock::new(),
        }
    }

    /// The ticks as the script's array holds them now, whatever it has done to it.
    fn held<'py>(&self, py: Python<'py>) -> PyResult<PyReadonlyArray1<'py, i64>> {
        self.ticks.bind(py).as_any().extract()
    }

    /// The edges that take the level to `to`.
    fn towards(&self, py: Python<'_>, to: bool) -> PyResult<Py<PyArray1<i64>>> {
        let held = self.held(py)?;
        let ticks = held.as_slice()?;
        let turns = &self.levels.turns;
        let ends = (turns[1..].iter().map(|t| t.edge)).chain([ticks.len()]);
        let mut out = Vec::new();
        (out.try_reserve_exact(ticks.len() / 2 + turns.len()))
            .map_err(|e| raise(no_memory(e), None))?;
        for (turn, end) in turns.iter().zip(ends) {
            let between = ticks.get(turn.edge..end).unwrap_or_default();
            // The first edge leaves the level the turn sets, the one after it comes back to it.
            let skip = usize::from(turn.level == Some(to));
            out.extend(between.iter().skip(skip).step_by(2));
        }
        out.shrink_to_fit();
        Ok(out.into_pyarray(py).unbind())
    }

    /// The level after the turns and the edges that are `within`, both counted from `near`, which
    /// it leaves at this answer's.
    fn level(
        &self,
        ticks: &[i64],
        near: &mut (usize, usize),
        within: impl Fn(i64) -> bool,
    ) -> Option<bool> {
        let turns = &self.levels.turns;
        near.0 = turns.partition_point(|t| within(t.tick));
        near.1 = count(ticks, near.1, within);
        let turn = turns.get(near.0.checked_sub(1)?)?;
        let edges = near.1.saturating_sub(turn.edge);
        Some(turn.level? ^ (edges % 2 == 1))
    }

    /// `level` of one tick or of each of an array's.
    fn levels_of<'py>(
        &self,
        asked: &Bound<'py, PyAny>,
        level: impl Fn(&[i64], &mut (usize, usize), i64) -> Option<bool>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let py = asked.py();
        let held = self.held(py)?;
        let ticks = held.as_slice()?;
        let asked = ticks_of(asked)?;
        let mut near = (0, 0);
        let mut out = Vec::with_capacity(asked.len());
        for some in asked.as_slice()?.chunks(1 << 20) {
            look().map_err(|e| raise(e.into(), None))?;
            out.extend(some.iter().map(|&t| number(level(ticks, &mut near, t))));
        }
        match asked.shape() {
            [] => Ok(out[0].into_pyobject(py)?.into_any()),
            shape => Ok(out.into_pyarray(py).reshape(shape)?.into_any()),
        }
    }
}

#[pymethods]
impl Edges {
    /// Each edge's tick, in order. The levels are read from this array: change a copy of it.
    #[getter]
    fn ticks(&self, py: Python<'_>) -> Py<PyArray1<i64>> {
        self.ticks.clone_ref(py)
    }

    /// The ticks of the edges that go up.
    #[getter]
    fn rises(&self, py: Python<'_>) -> PyResult<Py<PyArray1<i64>>> {
        let rises = self.rises.get_or_try_init(py, || self.towards(py, true))?;
        Ok(rises.clone_ref(py))
    }

    /// The ticks of the edges that go down.
    #[getter]
    fn falls(&self, py: Python<'_>) -> PyResult<Py<PyArray1<i64>>> {
        let falls = self.falls.get_or_try_init(py, || self.towards(py, false))?;
        Ok(falls.clone_ref(py))
    }

    /// The level at `start`, before an edge at `start` itself: 0, 1, or -1 where it isn't known.
    #[getter]
    fn first(&self) -> i8 {
        number(self.levels.first())
    }

    /// The spans in which the level isn't known, one to a row, each from its first tick to the one
    /// after its last.
    #[getter]
    fn unknown(&self, py: Python<'_>) -> Py<PyArray2<i64>> {
        self.unknown.clone_ref(py)
    }

    /// The level just before each tick, as a clock's edge there samples it: an edge on the tick
    /// itself doesn't count. -1 where it isn't known, and outside the span that was read.
    fn level_before<'py>(&self, ticks: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        let span = &self.levels.span;
        self.levels_of(ticks, |all, near, t| {
            if t == span.start && !span.is_empty() {
                return self.levels.before;
            }
            let inside = t > span.start && t <= span.end;
            inside.then(|| self.level(all, near, |at| at < t))?
        })
    }

    /// The level from each tick on, with every edge on the tick itself counted. -1 where it isn't
    /// known, and outside the span that was read.
    fn level_at<'py>(&self, ticks: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        let span = &self.levels.span;
        self.levels_of(ticks, |all, near, t| {
            (span.contains(&t)).then(|| self.level(all, near, |at| at <= t))?
        })
    }
}
