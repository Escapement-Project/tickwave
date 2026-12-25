//! What each pixel column of a row shows. Column c covers ticks [x0 + c × per, x0 + (c + 1) × per).
//! A port of web/src/render/columns.ts: the same f64 arithmetic, so a column takes the same
//! samples and edges as the web's does.

use std::ops::Range;

use crate::js;
use crate::runs::{Runs, index_at_or_after};

/// What a digital column shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum State {
    /// Outside the data drawn.
    #[default]
    None = 0,
    Low = 1,
    High = 2,
    /// More than one edge in the column, or the overview says it changes: both levels joined.
    Busy = 3,
    Rise = 4,
    Fall = 5,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DigitalColumns {
    pub state: Vec<State>,
    /// For `Rise` and `Fall`, where in the column the edge sits, from 0 to 1.
    pub at: Vec<f64>,
    /// The edges in each column: counted from edges, and from overview buckets each bucket's
    /// `shade::count` times the share of the bucket the column covers.
    pub edges: Vec<f64>,
    /// The ticks of each column at the high level, of those in `known`: from edges exactly, from
    /// overview buckets each bucket's ticks in the column at its duty's share.
    pub high: Vec<f64>,
    /// The ticks of each column whose level is drawn: in the channel's data, and from overview
    /// buckets, in its kept span.
    pub known: Vec<f64>,
}

impl DigitalColumns {
    pub(crate) fn empty(count: usize) -> Self {
        Self {
            state: vec![State::None; count],
            at: vec![0.0; count],
            edges: vec![0.0; count],
            high: vec![0.0; count],
            known: vec![0.0; count],
        }
    }

    /// Whether each list holds `count` columns.
    pub(crate) fn holds(&self, count: usize) -> bool {
        [
            self.state.len(),
            self.at.len(),
            self.edges.len(),
            self.high.len(),
            self.known.len(),
        ]
        .iter()
        .all(|&n| n == count)
    }

    /// Column `k`'s share of its known time high, NaN where none is known.
    pub fn share(&self, k: usize) -> f64 {
        match self.known[k] > 0.0 {
            true => self.high[k] / self.known[k],
            false => f64::NAN,
        }
    }
}

/// The ticks a column grid covers; columns outside what is drawn get `State::None`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    pub x0: f64,
    pub per: f64,
    pub count: usize,
}

impl Grid {
    /// The column tick `t` falls in, placed as the columns place a tick: at or past column `k`'s
    /// edge `x0 + k × per`, in f64, and before the next one's. 0 before the grid, `count` past it.
    /// The quotient `(t - x0) / per` can put a tick at an edge a column short or past.
    ///
    /// ```
    /// # use escapement_tickwave_view::columns::Grid;
    /// let g = Grid { x0: 100.0, per: 2.5, count: 4 };
    /// assert_eq!([99, 100, 102, 103, 109, 110].map(|t| g.column(t)), [0, 0, 0, 1, 3, 4]);
    /// // 15 × (7 / 3) is 35.0 in f64, but 35 / (7 / 3) is 14.999999999999998.
    /// let g = Grid { x0: 0.0, per: 7.0 / 3.0, count: 30 };
    /// assert_eq!(g.column(35), 15);
    /// ```
    // A fold places every sample with it.
    #[inline]
    pub fn column(&self, t: i64) -> usize {
        let (t, edge) = (t as f64, |k: usize| self.x0 + k as f64 * self.per);
        // At or above 0 once clamped, so the cast rounds down: `floor` would be a call on x86-64.
        let mut k = ((t - self.x0) / self.per).clamp(0.0, self.count as f64) as usize;
        while k > 0 && edge(k) > t {
            k -= 1;
        }
        while k < self.count && edge(k + 1) <= t {
            k += 1;
        }
        k
    }

    /// The columns over [from, to) as the columns' widening finds a span's: from the quotient
    /// alone, so at an edge it can take a column more than `columns_meeting` does. A span's reach
    /// is these, so it holds every column the span's values land in.
    ///
    /// ```
    /// # use escapement_tickwave_view::columns::Grid;
    /// let g = Grid { x0: 100.0, per: 2.5, count: 4 };
    /// assert_eq!(g.columns_over(101, 103), 0..2);
    /// assert_eq!(g.columns_over(100, 105), 0..2, "to the end, not past it");
    /// assert_eq!(g.columns_over(105, 1000), 2..4, "no further than the grid");
    /// assert_eq!(g.columns_over(0, 100), 0..0, "before the grid");
    /// ```
    #[inline]
    pub fn columns_over(&self, from: i64, to: i64) -> Range<usize> {
        let c0 = ((from as f64 - self.x0) / self.per).floor().max(0.0);
        let c1 = ((to as f64 - self.x0) / self.per)
            .ceil()
            .min(self.count as f64);
        if c1 <= c0 || c1.is_nan() || c0.is_nan() {
            return 0..0;
        }
        c0 as usize..c1 as usize
    }

    /// The columns whose time meets [from, to), against the same edges as `column`: those a loss
    /// over [from, to) shades.
    ///
    /// ```
    /// # use escapement_tickwave_view::columns::Grid;
    /// let g = Grid { x0: 100.0, per: 2.5, count: 4 };
    /// assert_eq!(g.columns_meeting(101, 103), 0..2);
    /// assert_eq!(g.columns_meeting(100, 105), 0..2, "to the end, not past it");
    /// assert_eq!(g.columns_meeting(105, 1000), 2..4, "no further than the grid");
    /// assert_eq!(g.columns_meeting(0, 100), 0..0, "before the grid");
    /// // Tick 35 is column 15's edge, though 35 / (7 / 3) is 14.999999999999998.
    /// let g = Grid { x0: 0.0, per: 7.0 / 3.0, count: 30 };
    /// assert_eq!(g.columns_over(35, 42), 14..18);
    /// assert_eq!(g.columns_meeting(35, 42), 15..18);
    /// ```
    pub fn columns_meeting(&self, from: i64, to: i64) -> Range<usize> {
        let (from, to) = (from as f64, to as f64);
        let edge = |k: usize| self.x0 + k as f64 * self.per;
        let near = |t: f64| ((t - self.x0) / self.per).clamp(0.0, self.count as f64);
        if near(from).is_nan() || near(to).is_nan() {
            return 0..0;
        }
        // The first column whose end is past `from`.
        let mut c0 = near(from).floor() as usize;
        while c0 > 0 && edge(c0) > from {
            c0 -= 1;
        }
        while c0 < self.count && edge(c0 + 1) <= from {
            c0 += 1;
        }
        // One past the last column that starts before `to`.
        let mut c1 = near(to).ceil() as usize;
        while c1 > 0 && edge(c1 - 1) >= to {
            c1 -= 1;
        }
        while c1 < self.count && edge(c1) < to {
            c1 += 1;
        }
        if c1 <= c0 { 0..0 } else { c0..c1 }
    }
}

/// A digital channel's edges over a span: the level at its start, before any edge there, and
/// every edge in it, in order. Two can share a tick.
#[derive(Clone, Copy, Debug)]
pub struct Edges<'a> {
    pub level: bool,
    pub ticks: &'a [i64],
}

/// Buckets of `bucket` ticks, the first starting at `start`, a multiple of `bucket`, as a level
/// stores them (FORMAT.md, "Overview").
#[derive(Clone, Copy, Debug)]
pub struct DigitalOverview<'a> {
    pub bucket: i64,
    pub start: i64,
    /// Each bucket's density: 0 for no edge, one step up a quarter of a doubling of its edges.
    pub density: &'a [u8],
    /// Each bucket's duty: 0 wholly low to 14 wholly high, 15 wholly outside the kept span.
    pub duty: &'a [u8],
}

#[derive(Clone, Copy, Debug)]
pub struct AnalogOverview<'a, T> {
    pub bucket: i64,
    pub start: i64,
    /// The smallest and largest value in each bucket; +∞ and −∞ in one with no sample.
    pub min: &'a [T],
    pub max: &'a [T],
}

/// A tile of an analog channel's samples.
#[derive(Clone, Copy, Debug)]
pub struct Samples<'a, T> {
    /// The channel's index of `values[0]`.
    pub first: u64,
    pub values: &'a [T],
    /// Each whole run of `SAMPLES_PER_RUN` samples' smallest and largest value, NaN left out,
    /// where the tile comes with them; a column reads them in place of the samples they cover.
    pub runs: Option<SampleRuns<'a>>,
}

#[derive(Clone, Copy, Debug)]
pub struct SampleRuns<'a> {
    pub min: &'a [f64],
    pub max: &'a [f64],
}

/// Samples a run of `SampleRuns` covers.
pub const SAMPLES_PER_RUN: usize = 64;

/// The least and greatest of `values`, a NaN left out, and of a -0 and a +0 that tie the one that
/// comes first: what widening by each in turn gives. +∞ and −∞ for none.
#[inline]
fn extremes<T: Copy + Into<f64>>(values: &[T]) -> (f64, f64) {
    const LANES: usize = 4;
    // Fewer than these are as fast one by one, and so are any in WebAssembly, whose lanes the
    // compiler leaves apart.
    const FEW: usize = if cfg!(target_arch = "wasm32") {
        usize::MAX
    } else {
        16
    };
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    if values.len() < FEW {
        for &v in values {
            widen(&mut lo, &mut hi, v.into(), v.into());
        }
        return (lo, hi);
    }
    let (chunks, rest) = values.as_chunks::<LANES>();
    // The lanes' own extremes, which the compiler finds side by side.
    let (mut least, mut most) = ([lo; LANES], [hi; LANES]);
    for chunk in chunks {
        for i in 0..LANES {
            let v: f64 = chunk[i].into();
            least[i] = if v < least[i] { v } else { least[i] };
            most[i] = if v > most[i] { v } else { most[i] };
        }
    }
    for i in 0..LANES {
        widen(&mut lo, &mut hi, least[i], most[i]);
    }
    for &v in rest {
        widen(&mut lo, &mut hi, v.into(), v.into());
    }
    // The lanes lose which zero came first.
    let zero = || values.iter().map(|&v| v.into()).find(|&v| v == 0.0);
    if lo == 0.0 {
        lo = zero().unwrap_or(lo);
    }
    if hi == 0.0 {
        hi = zero().unwrap_or(hi);
    }
    (lo, hi)
}

/// Sets runs `r0..r1` of `min` and `max` from `values`.
pub fn fill_runs<T: Copy + Into<f64>>(
    values: &[T],
    min: &mut [f64],
    max: &mut [f64],
    r0: usize,
    r1: usize,
) {
    for r in r0..r1 {
        (min[r], max[r]) = extremes(&values[r * SAMPLES_PER_RUN..(r + 1) * SAMPLES_PER_RUN]);
    }
}

fn column_range(g: &Grid, from: f64, to: f64) -> (usize, usize) {
    let c0 = js::max(0.0, ((from - g.x0) / g.per).floor());
    let c1 = js::min(g.count as f64, ((to - g.x0) / g.per).ceil());
    // A NaN bound draws nothing.
    if c0.is_nan() || c1.is_nan() {
        return (0, 0);
    }
    (c0 as usize, js::max(c0, c1) as usize)
}

/// The first index in `lo..` of `a` whose value is not less than `x`.
fn lower_bound(a: &[i64], x: f64, lo: usize) -> usize {
    lo + a[lo..].partition_point(|&t| (t as f64) < x)
}

/// A persistence fold's marks for the columns `digital_from_edges_into` sets from `edges` over
/// [from, to), on a row `height` pixels high: a column holding an edge marks each of its rows in
/// `counts`, `g.count` a row, at once. Each run of level columns adds one at its first column and
/// takes one past its last in `runs`, `g.count + 1` long: the top row's from 0 for a high level,
/// the foot's from `g.count + 1` for a low one, or the top's where the row is one pixel high. The
/// fold sums `runs` into the two rows once a step, so a level line costs the same however many
/// columns it crosses. The pixels it drew: each row of a column holding an edge, and two a run.
pub(crate) fn digital_runs_into(
    g: &Grid,
    edges: &Edges,
    from: f64,
    to: f64,
    height: usize,
    counts: &mut [u32],
    runs: &mut [i64],
) -> u64 {
    if height == 0 {
        return 0;
    }
    let mut drawn = 0;
    let t = edges.ticks;
    let (c0, c1) = column_range(g, from, to);
    let edge = |k: usize| g.x0 + k as f64 * g.per;
    let foot = if height > 1 { g.count + 1 } else { 0 };
    let mut i = lower_bound(t, js::max(from, edge(c0)), 0);
    let mut level = edges.level ^ (i % 2 == 1);
    let mut c = c0;
    while c < c1 {
        let j = lower_bound(t, js::min(to, edge(c + 1)), i);
        if j == i {
            // Level up to the next edge's column, which `Grid::column` places by the same edges.
            let next = t.get(i).map_or(c1, |&e| g.column(e).clamp(c + 1, c1));
            let base = if level { 0 } else { foot };
            runs[base + c] += 1;
            runs[base + next] -= 1;
            drawn += 2;
            c = next;
            continue;
        }
        for y in 0..height {
            if let Some(n) = counts.get_mut(y * g.count + c) {
                *n = n.saturating_add(1);
            }
        }
        drawn += height as u64;
        level ^= (j - i) % 2 == 1;
        i = j;
        c += 1;
    }
    drawn
}

/// Adds `runs`, as `digital_runs_into` wrote them, into the top and foot rows of `counts`, `height`
/// rows of `count` columns, and clears them.
pub(crate) fn sum_runs(counts: &mut [u32], count: usize, height: usize, runs: &mut [i64]) {
    if height == 0 {
        return;
    }
    let rows: &[(usize, usize)] = if height > 1 {
        &[(0, 0), (count + 1, height - 1)]
    } else {
        &[(0, 0)]
    };
    for &(base, y) in rows {
        let mut sum = 0;
        for x in 0..count {
            sum += std::mem::take(&mut runs[base + x]);
            if sum != 0
                && let Some(n) = counts.get_mut(y * count + x)
            {
                *n = n.saturating_add(sum as u32);
            }
        }
        runs[base + count] = 0;
    }
}

/// Columns from exact edges fetched over [from, to). A column with no edge is flat, one with one
/// edge rises or falls where the edge is, one with more is busy.
pub fn digital_from_edges(g: &Grid, edges: &Edges, from: f64, to: f64) -> DigitalColumns {
    let mut cols = DigitalColumns::empty(g.count);
    digital_from_edges_into(g, edges, from, to, &mut cols);
    cols
}

/// `digital_from_edges` into `cols`, sized to `g`: it sets the columns [from, to) reaches, and
/// returns them, leaving the rest as they were.
pub(crate) fn digital_from_edges_into(
    g: &Grid,
    edges: &Edges,
    from: f64,
    to: f64,
    cols: &mut DigitalColumns,
) -> Range<usize> {
    let DigitalColumns {
        state,
        at,
        edges: count,
        high,
        known,
    } = cols;
    let t = edges.ticks;
    let (c0, c1) = column_range(g, from, to);
    let col_start = |c: usize| js::max(from, g.x0 + c as f64 * g.per);
    let mut i = lower_bound(t, col_start(c0), 0);
    let mut level = edges.level ^ (i % 2 == 1);
    for c in c0..c1 {
        let start = col_start(c);
        let end = js::min(to, g.x0 + (c + 1) as f64 * g.per);
        let j = lower_bound(t, end, i);
        let n = j - i;
        at[c] = 0.0;
        state[c] = match n {
            0 if level => State::High,
            0 => State::Low,
            1 => {
                at[c] = (t[i] as f64 - (g.x0 + c as f64 * g.per)) / g.per;
                if level { State::Fall } else { State::Rise }
            }
            _ => State::Busy,
        };
        // The time high: the falls' ticks less the rises', and the column's end where it ends
        // high less its start where it starts high. The edges alternate, the first falling where
        // the column starts high; whole ticks below 2^53 sum exactly.
        let (pairs, last) = t[i..j].as_chunks::<2>();
        let alternate =
            pairs.iter().map(|[a, b]| a - b).sum::<i64>() + last.first().map_or(0, |x| *x);
        let mut h = (if level { alternate } else { -alternate }) as f64;
        if level {
            h -= start;
        }
        if level ^ (n % 2 == 1) {
            h += end;
        }
        (count[c], high[c], known[c]) = (n as f64, h, js::max(0.0, end - start));
        level ^= n % 2 == 1;
        i = j;
    }
    c0..c1
}

/// Columns from an overview's buckets, whatever their width against a column's. A column any
/// bucket with an edge, or a level between low and high, overlaps is busy, and so is one whose
/// buckets lie at different levels: the overview cannot say where the change was. A bucket counts toward a column's edges and time by
/// the share of it the column covers. A column whose buckets all lie outside the kept span draws
/// nothing.
pub fn digital_from_overview(g: &Grid, ov: &DigitalOverview, from: f64, to: f64) -> DigitalColumns {
    let mut cols = DigitalColumns::empty(g.count);
    digital_from_overview_into(g, ov, from, to, &mut cols);
    cols
}

/// `digital_from_overview` into `cols`, as `digital_from_edges_into`.
pub(crate) fn digital_from_overview_into(
    g: &Grid,
    ov: &DigitalOverview,
    from: f64,
    to: f64,
    cols: &mut DigitalColumns,
) -> Range<usize> {
    let n = ov.density.len();
    let (start, bucket) = (ov.start as f64, ov.bucket as f64);
    let lo = js::max(from, start);
    let hi = js::min(to, start + n as f64 * bucket);
    let (c0, c1) = column_range(g, lo, hi);
    cols.at[c0..c1].fill(0.0);
    for c in c0..c1 {
        let s = js::max(lo, g.x0 + c as f64 * g.per);
        let e = js::min(hi, g.x0 + (c + 1) as f64 * g.per);
        let k0 = js::max(0.0, ((s - start) / bucket).floor()) as usize;
        let k1 = js::min(n as f64, ((e - start) / bucket).ceil()) as usize;
        let (mut edges, mut high, mut known) = (0.0, 0.0, 0.0);
        let (mut busy, mut level) = (false, None);
        for k in k0..k1 {
            let b0 = start + k as f64 * bucket;
            let ticks = js::max(0.0, js::min(e, b0 + bucket) - js::max(s, b0));
            // A bucket past the duties reads as outside the kept span.
            let density = ov.density[k];
            let duty = ov.duty.get(k).copied().unwrap_or(15);
            edges += ticks / bucket * crate::shade::count(density);
            busy |= density > 0 || (1..=13).contains(&duty);
            if duty <= 14 {
                known += ticks;
                high += ticks * f64::from(duty) / 14.0;
                // Wholly high, or wholly low: a level differing from the one before is a change
                // with no edge, a gap's end on the buckets' boundary.
                busy |= *level.get_or_insert(duty == 14) != (duty == 14);
            }
        }
        cols.state[c] = match (busy, level) {
            (true, _) => State::Busy,
            (false, Some(true)) => State::High,
            (false, Some(false)) => State::Low,
            (false, None) => State::None,
        };
        (cols.edges[c], cols.high[c], cols.known[c]) = (edges, high, known);
    }
    c0..c1
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnalogColumns {
    /// The smallest and largest value a column's trace passes through. A column with none holds
    /// +∞ and −∞, as an empty overview bucket does.
    pub min: Vec<f64>,
    pub max: Vec<f64>,
}

impl AnalogColumns {
    pub(crate) fn empty(count: usize) -> Self {
        Self {
            min: vec![f64::INFINITY; count],
            max: vec![f64::NEG_INFINITY; count],
        }
    }
}

/// Joins neighbouring columns: the trace passes through the gap between their ranges.
pub fn connect(cols: &mut AnalogColumns) {
    let n = cols.min.len();
    connect_over(cols, 0..n);
}

/// `connect` over the columns `range` alone.
pub(crate) fn connect_over(cols: &mut AnalogColumns, range: Range<usize>) {
    let AnalogColumns { min, max } = cols;
    for c in range.start + 1..range.end {
        if min[c] > max[c] || min[c - 1] > max[c - 1] {
            continue;
        }
        if max[c - 1] < min[c] {
            min[c] = max[c - 1];
        } else if min[c - 1] > max[c] {
            max[c] = min[c - 1];
        }
    }
}

/// `lo` down to `a` and `hi` up to `b`, where they are past them; a NaN moves neither.
fn widen(lo: &mut f64, hi: &mut f64, a: f64, b: f64) {
    if a < *lo {
        *lo = a;
    }
    if b > *hi {
        *hi = b;
    }
}

/// The tile's own index of its first sample at or after `tick`.
fn tile_index<T>(s: &Samples<T>, runs: &Runs, tick: f64) -> usize {
    let end = s.first + s.values.len() as u64;
    index_at_or_after(runs, tick)
        .min(end)
        .saturating_sub(s.first) as usize
}

/// Each column's range from the samples in it. For several samples a column.
pub fn analog_from_samples<T: Copy + Into<f64>>(
    g: &Grid,
    s: &Samples<T>,
    channel: &Runs,
    from: f64,
    to: f64,
) -> AnalogColumns {
    let mut cols = AnalogColumns::empty(g.count);
    widen_from_samples(g, s, channel, from, to, &mut cols);
    connect(&mut cols);
    cols
}

/// `analog_from_samples`'s ranges, widening `cols`' rather than replacing them, and not joined.
pub(crate) fn widen_from_samples<T: Copy + Into<f64>>(
    g: &Grid,
    s: &Samples<T>,
    channel: &Runs,
    from: f64,
    to: f64,
    cols: &mut AnalogColumns,
) {
    let v = s.values;
    let (c0, c1) = column_range(g, from, to);
    let at = |tick: f64| tile_index(s, channel, tick);
    let mut i = at(js::max(from, g.x0 + c0 as f64 * g.per));
    for c in c0..c1 {
        let j = i.max(at(js::min(to, g.x0 + (c + 1) as f64 * g.per)));
        // NaN samples are left out, as the overview leaves them out: a comparison with NaN is
        // false.
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        let mut k = i;
        let (r0, r1) = (i.div_ceil(SAMPLES_PER_RUN), j / SAMPLES_PER_RUN);
        // Without runs a column reads every sample: they give the same range.
        if let Some(runs) = s.runs
            && r0 < r1
        {
            (lo, hi) = extremes(&v[k..r0 * SAMPLES_PER_RUN]);
            for r in r0..r1 {
                // A run the tile's runs don't hold counts for nothing, as the web's read of one
                // past the end does.
                if let (Some(&a), Some(&b)) = (runs.min.get(r), runs.max.get(r)) {
                    widen(&mut lo, &mut hi, a, b);
                }
            }
            k = r1 * SAMPLES_PER_RUN;
        }
        let (least, most) = extremes(&v[k..j]);
        widen(&mut lo, &mut hi, least, most);
        widen(&mut cols.min[c], &mut cols.max[c], lo, hi);
        i = j;
    }
}

/// The samples a line through a tile's samples draws over a grid, `k0..k1` in the tile's own
/// indices: those in [from, to) that lie within `pad` ticks of the grid, and out to one that is
/// not NaN past each side, so the line leaves the grid on both.
pub fn line_samples<T: Copy + Into<f64>>(
    g: &Grid,
    s: &Samples<T>,
    channel: &Runs,
    from: f64,
    to: f64,
    pad: f64,
) -> (usize, usize) {
    let v = s.values;
    let nan = |k: usize| v[k].into().is_nan();
    let at = |tick: f64| tile_index(s, channel, tick);
    let (lo, hi) = (at(from), at(to));
    if hi <= lo {
        return (lo, lo);
    }
    let mut k0 = lo.max(at(g.x0 - pad).saturating_sub(1)).min(hi - 1);
    while k0 > lo && nan(k0) {
        k0 -= 1;
    }
    let mut k1 = hi
        .min(at(g.x0 + g.count as f64 * g.per + pad) + 1)
        .max(lo + 1);
    while k1 < hi && nan(k1 - 1) {
        k1 += 1;
    }
    (k0, k1)
}

/// The runs of samples a line through them draws, by their places among `samples`, each its value
/// and whether it follows the one before it in its run (`Point::joined`): a segment joins a sample
/// to the one before where it follows it and neither is NaN. A run of one is a sample joined to
/// neither neighbour, which draws alone, as a dot. A NaN sample is in no run.
pub fn line_runs(samples: impl IntoIterator<Item = (f64, bool)>) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for (k, (value, joined)) in samples.into_iter().enumerate() {
        if value.is_nan() {
            continue;
        }
        match out.last_mut() {
            // The last run ends at this sample only where the one before is in it, not NaN.
            Some(run) if joined && run.end == k => run.end = k + 1,
            _ => out.push(k..k + 1),
        }
    }
    out
}

/// The values a line through `points` draws over `from` to `to`, both included, each as its least
/// and greatest: for each segment `line_runs` draws that meets them, its values over the part of it
/// inside, and for each sample that draws alone there, its value. A point is its place along the
/// time axis, in any unit that rises with time, its value and whether it follows the one before.
pub fn line_values(points: &[(f64, f64, bool)], from: f64, to: f64) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let runs = line_runs(points.iter().map(|&(_, v, joined)| (v, joined)));
    for run in runs {
        let run = &points[run];
        if let [(x, v, _)] = run {
            if from <= *x && *x <= to {
                out.push((*v, *v));
            }
            continue;
        }
        for pair in run.windows(2) {
            let [(x0, v0, _), (x1, v1, _)] = [pair[0], pair[1]];
            if x0 > to || x1 < from {
                continue;
            }
            // Two points at one place: the segment is upright, its values all drawn there.
            let (a, b) = match x1 > x0 {
                true => {
                    let at = |x: f64| v0 + (v1 - v0) * (x - x0) / (x1 - x0);
                    (at(from.max(x0)), at(to.min(x1)))
                }
                false => (v0, v1),
            };
            out.push((a.min(b), a.max(b)));
        }
    }
    out
}

/// The least and greatest value a line through `points`, as `line_values` takes them, draws over
/// `from` to `to`, both included: the samples there, and where a segment crosses either end, its
/// value there. None where it draws nothing there. What a fit to a window takes of its samples.
pub fn line_fit(
    points: impl IntoIterator<Item = (f64, f64, bool)>,
    from: f64,
    to: f64,
) -> Option<(f64, f64)> {
    let mut fit: Option<(f64, f64)> = None;
    let widen = |fit: &mut Option<(f64, f64)>, v: f64| {
        *fit = Some(fit.map_or((v, v), |(lo, hi)| (lo.min(v), hi.max(v))));
    };
    let mut before: Option<(f64, f64)> = None;
    for (x, v, joined) in points {
        if v.is_nan() {
            before = None;
            continue;
        }
        if from <= x && x <= to {
            widen(&mut fit, v);
        }
        if let (true, Some((x0, v0))) = (joined, before) {
            for end in [from, to] {
                if x0 < end && end < x {
                    widen(&mut fit, v0 + (v - v0) * (end - x0) / (x - x0));
                }
            }
        }
        before = Some((x, v));
    }
    fit
}

/// Each column's range from the overview buckets that overlap it.
pub fn analog_from_overview<T: Copy + Into<f64>>(
    g: &Grid,
    ov: &AnalogOverview<T>,
    from: f64,
    to: f64,
) -> AnalogColumns {
    let mut cols = AnalogColumns::empty(g.count);
    widen_from_overview(g, ov, from, to, &mut cols);
    connect(&mut cols);
    cols
}

/// `analog_from_overview`'s ranges, widening `cols`' rather than replacing them, and not joined.
pub(crate) fn widen_from_overview<T: Copy + Into<f64>>(
    g: &Grid,
    ov: &AnalogOverview<T>,
    from: f64,
    to: f64,
    cols: &mut AnalogColumns,
) {
    let n = ov.min.len();
    let (start, bucket) = (ov.start as f64, ov.bucket as f64);
    let lo = js::max(from, start);
    let hi = js::min(to, start + n as f64 * bucket);
    let (c0, c1) = column_range(g, lo, hi);
    for c in c0..c1 {
        let s = js::max(lo, g.x0 + c as f64 * g.per);
        let e = js::min(hi, g.x0 + (c + 1) as f64 * g.per);
        let k0 = js::max(0.0, ((s - start) / bucket).floor()) as usize;
        let k1 = js::min(n as f64, ((e - start) / bucket).ceil()) as usize;
        for k in k0..k1 {
            // A bucket past the maxima reads as no maximum, as the web's read past the end does.
            let b = ov.max.get(k).map_or(f64::NEG_INFINITY, |&b| b.into());
            widen(&mut cols.min[c], &mut cols.max[c], ov.min[k].into(), b);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One mark a row per column, as a persistence fold marks `digital_from_edges`'s states: a
    /// high column its top row, a low one its foot, one with an edge every row.
    fn marked(g: &Grid, edges: &Edges, from: f64, to: f64, height: usize) -> Vec<u32> {
        let cols = digital_from_edges(g, edges, from, to);
        let mut counts = vec![0; g.count * height];
        for (x, state) in cols.state.iter().enumerate() {
            let rows = match state {
                State::None => continue,
                State::High => 0..1,
                State::Low => height.saturating_sub(1)..height,
                State::Rise | State::Fall | State::Busy => 0..height,
            };
            for y in rows {
                if let Some(n) = counts.get_mut(y * g.count + x) {
                    *n += 1;
                }
            }
        }
        counts
    }

    /// splitmix64, for cases that repeat.
    fn next(state: &mut u64) -> u64 {
        *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = *state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// The runs and edge columns mark what the columns' states mark, over grids whose edges fall
    /// between ticks and on them, spans that start and end inside a column or before the grid, no
    /// edges, and an edge in every tick.
    #[test]
    fn level_runs_mark_what_the_columns_states_mark() {
        let mut state = 0x2026_1215;
        let pers = [1.0, 2.5, 7.0 / 3.0, 0.3, 13.7, 0.1];
        for case in 0..20_000 {
            let per = pers[case % pers.len()];
            let count = 1 + (next(&mut state) % 40) as usize;
            let x0 = (next(&mut state) % 21) as f64 - 10.0;
            let g = Grid { x0, per, count };
            let reach = per * count as f64;
            let at = |s: &mut u64| x0 - 3.0 + (next(s) % (reach as u64 + 7)) as f64;
            let (a, b) = (at(&mut state).floor(), at(&mut state).floor());
            let (from, to) = (a.min(b), a.max(b) + 1.0);
            let span = (to - from) as u64;
            let dense = next(&mut state) % 4;
            let mut ticks: Vec<i64> = (0..span)
                .map(|k| from as i64 + k as i64)
                .filter(|_| dense == 0 || next(&mut state).is_multiple_of(dense * 3))
                .collect();
            if case % 50 == 0 {
                ticks.clear();
            }
            let edges = Edges {
                level: next(&mut state).is_multiple_of(2),
                ticks: &ticks,
            };
            let height = (case / 7) % 4;
            let want = marked(&g, &edges, from, to, height);
            let mut got = vec![0; count * height];
            let mut runs = vec![0; 2 * (count + 1)];
            digital_runs_into(&g, &edges, from, to, height, &mut got, &mut runs);
            sum_runs(&mut got, count, height, &mut runs);
            assert_eq!(
                got, want,
                "{g:?} over {from}..{to}, {ticks:?}, height {height}"
            );
            assert!(runs.iter().all(|&r| r == 0));
        }
    }

    /// Of values with NaN, infinities and zeroes of both signs among them, in f32 and f64: the
    /// least and greatest that widening by each in turn finds, to the bit.
    #[test]
    fn extremes_are_those_found_one_by_one() {
        let mut x = 0x2545_f491_4f6c_dd1du64;
        let mut below = |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % n
        };
        for round in 0..30_000 {
            let len = below([12, 100, 700][round % 3]) as usize;
            // All of one sign in two rounds of three, so that a zero is often an extreme.
            let sign = round / 3 % 3;
            let mut values: Vec<f64> = (0..len)
                .map(|_| {
                    let v = match below(12) {
                        0 => f64::NAN,
                        1 => f64::INFINITY,
                        2..=4 => 0.0,
                        _ => below(1000) as f64 / 7.0,
                    };
                    let turned = [below(2) == 0, false, true][sign];
                    // A zero of either sign, whatever the rest are.
                    let turned = if v == 0.0 { below(2) == 0 } else { turned };
                    if turned { -v } else { v }
                })
                .collect();
            if below(50) == 0 {
                values.fill(f64::NAN);
            }
            let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
            for &v in &values {
                widen(&mut lo, &mut hi, v, v);
            }
            let bits = |(lo, hi): (f64, f64)| (lo.to_bits(), hi.to_bits());
            assert_eq!(bits(extremes(&values)), bits((lo, hi)), "{values:?}");
            let narrow: Vec<f32> = values.iter().map(|&v| v as f32).collect();
            let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
            for &v in &narrow {
                widen(&mut lo, &mut hi, v.into(), v.into());
            }
            assert_eq!(bits(extremes(&narrow)), bits((lo, hi)), "{narrow:?}");
        }
    }

    /// `Grid::column`'s first guess, before it is held against the columns' edges, needs no
    /// `floor`: clamped first and then cut to a whole number, it is the same.
    #[test]
    fn a_place_clamped_and_cut_is_one_floored_and_clamped() {
        for count in [0.0, 1.0, 7.0, 1920.0] {
            let near = (-40..40).map(|k| f64::from(k) / 8.0 + count);
            let far = [
                f64::NAN,
                f64::INFINITY,
                f64::NEG_INFINITY,
                -0.0,
                1e300,
                -1e300,
            ];
            for x in near.chain((-40..40).map(|k| f64::from(k) / 8.0)).chain(far) {
                assert_eq!(
                    x.clamp(0.0, count) as usize,
                    x.floor().clamp(0.0, count) as usize,
                    "{x} of {count}"
                );
            }
        }
    }
}
