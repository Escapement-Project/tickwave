//! A view's question of a recording and its answer: each channel's columns over the window and a
//! width either side, single samples once there are few enough, the overview strip, the
//! statistics and the markers.

use std::collections::VecDeque;
use std::ops::Range;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use escapement_tickwave_format::mapping::Mapping;

use crate::cache::Reading;
use crate::columns::{
    self, AnalogOverview, DigitalColumns, DigitalOverview, Edges, Grid, Samples, State,
};
use crate::markers::{Marker, MarkerCursor, Page, Paint};
use crate::probe::{Bounds, Dense, Known, SourceTicks, dense_from_edges, known_span};
use crate::read::{Sourced, index_in};
use crate::recording::{Error, Place, Recording, Revision};
use crate::render::Oversample;
use crate::runs::lost_spans_in;
use crate::spans::{ChannelPlace, Tick, known_spans};
use crate::statistics::Statistics;

/// What a view shows and asks for. A host builds one with `new` and sets the rest of its fields:
///
/// ```
/// # use escapement_tickwave_view::Query;
/// let mut q = Query::new(0..1_000, 1920);
/// q.channels = vec![0, 1];
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Query {
    /// On screen, in ticks.
    pub window: Range<i64>,
    /// Device pixels across the plot.
    pub columns: u32,
    /// Drawn: analog traces and digital lanes, by channel index.
    pub channels: Vec<usize>,
    /// (analog, digital): an analog channel's single samples are flagged where the digital one
    /// is high at their tick.
    pub flags: Vec<(usize, usize)>,
    /// The overview strip: a channel, and its columns over the extent.
    pub strip: Option<(usize, u32)>,
    /// Channels whose columns over the extent the answer carries too, each with its columns, as
    /// the strip's: what a host draws past `around` while a newer answer is on the way, as a
    /// trace past `around` draws the strip's. An extend may keep the held answer's
    /// (`Recording::extend`).
    pub fallbacks: Vec<(usize, u32)>,
    /// Intervals to measure: the window's, the selection's.
    pub statistics: Vec<Range<i64>>,
    pub markers: MarkerQuery,
    /// Columns at fixed ticks, for a window that follows a recording as it is written: each
    /// ⌈width / columns⌉ ticks from tick 0, the window's end moved on to the first column end at
    /// or after it, and `around` from two windows of columns before the last multiple of
    /// `columns` columns at or before that end, to a window after it. A later window as wide
    /// keeps the columns, which `Recording::extend` reuses. Without it, `around` is the window
    /// and a width either side, in `3 × columns` columns.
    pub aligned: bool,
}

impl Query {
    /// `window` over `columns` device pixels, and nothing else asked for.
    pub fn new(window: Range<i64>, columns: u32) -> Self {
        Self {
            window,
            columns,
            ..Self::default()
        }
    }
}

/// Which markers a query reads. A host builds one with `default` and sets its fields.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct MarkerQuery {
    /// At most this many of the window's markers; at 0, none is read and the window's page is
    /// empty.
    pub limit: usize,
    /// A page of the list of every marker: from after a cursor, at most so many.
    pub list: Option<(Option<MarkerCursor>, usize)>,
    /// The marker after this one.
    pub successor_of: Option<MarkerCursor>,
    /// Every annotation that paints over the answer's `around` with a declared role, however
    /// many (`Recording::paints`).
    pub paints: bool,
    /// The window's page as an annotation lane lays it out (`NoteLane`). None: the markers that
    /// start in the window.
    pub notes: Option<NoteLane>,
}

/// The lane a query's page of notes is for (`MarkerQuery::notes`). The lane takes the markers
/// that meet the window, starting before its end and ending at or after its start (a point ends
/// where it starts), a span reaching in from before it included; each on one of `channels`, by
/// name, or on every channel, with a label or no paint, and not a generated one a hand-written
/// alias names (`notes::takes`). The page is those `notes::layout` places in a lane `width` units
/// wide with `sub_lanes`, in the lane's order (`notes::by_time`), the window across the whole
/// width. Within a sub-lane, of the notes whose place starts in one whole unit, only the last is
/// kept: only a run of spans each narrower than a unit loses any, and a page holds at most
/// `sub_lanes` × (`width` + 3). Its `total` counts every note the lane takes in the window, and its
/// `next` is None: no query pages a lane. `notes::lane_x` gives the scale the page is placed at.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct NoteLane {
    pub channels: Vec<String>,
    pub width: u32,
    pub sub_lanes: usize,
}

impl NoteLane {
    pub fn new(channels: Vec<String>, width: u32, sub_lanes: usize) -> Self {
        Self {
            channels,
            width,
            sub_lanes,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct MarkerAnswer {
    /// The markers that start in the window, in order, or with `MarkerQuery::notes` those its
    /// lane lays out there, in the lane's order; at most the query's `limit` of them. `total`
    /// counts every marker that starts in the window, or every one the lane takes there.
    pub window: Page,
    pub list: Option<Page>,
    /// The cursor asked about, and the marker after it.
    pub successor: Option<(MarkerCursor, Option<Marker>)>,
    /// What `MarkerQuery::paints` asks for: the paints over `around`, in sidecar order.
    pub paints: Vec<Paint>,
    /// With `MarkerQuery::notes`: whether any annotation, painting or not, lies on one of its
    /// channels or on every channel anywhere in the recording. None without `notes`, and until
    /// every marker is read (`Recording::load_markers`).
    pub notes_anywhere: Option<bool>,
}

/// Each column's range of an analog channel, and how it draws.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct AnalogColumns {
    /// The smallest and largest value the trace passes through in each column; +∞ and −∞ where
    /// it passes through none.
    pub min: Vec<f64>,
    pub max: Vec<f64>,
    /// Whether the trace comes into the column from the one before it: false across a break,
    /// and where either holds nothing.
    pub joined: Vec<bool>,
    /// Whether the column touches a span the instrument lost.
    pub pale: Vec<bool>,
}

/// One sample, drawn on its own once a view holds few enough.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Point {
    pub tick: i64,
    /// Where its time ends: the next sample's tick inside a run.
    pub end: i64,
    pub value: f64,
    /// The query's flag channel is high at its tick.
    pub flagged: bool,
    /// A line joins it to the sample before: false for a run's first sample and the first
    /// point.
    pub joined: bool,
}

/// A known span of a lane and its edges, as `Drawn::Digital`'s `edges` lists them. A host reads
/// them and builds none.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct SpanEdges {
    pub span: Range<i64>,
    /// The level at its start, before any edge there.
    pub level: bool,
    /// Every edge in it, in order. Two can share a tick.
    pub ticks: Vec<i64>,
    /// `span` and `ticks` in the channel's source's ticks, where two of those can share an axis
    /// tick; None where the channel's mapping works them back.
    source: Option<(Range<i64>, Vec<i64>)>,
}

impl SpanEdges {
    /// The span as the channel's level is known over it, `map` the channel's mapping
    /// (`Recording::mapping`): what a probe takes with `source_ticks`.
    pub fn known(&self, map: &Mapping) -> Known {
        let stated = self.source.as_ref().map(|s| &s.0);
        Known {
            start: Tick::of(map, self.span.start, stated.map(|s| s.start)),
            end: Tick::of(map, self.span.end, stated.map(|s| s.end)),
        }
    }

    /// How its edges work back to the channel's source's ticks, by the channel's mapping `map`.
    pub fn source_ticks(&self, map: Mapping) -> SourceTicks<'_> {
        SourceTicks {
            map,
            ticks: self.source.as_ref().map(|s| s.1.as_slice()),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Drawn {
    #[non_exhaustive]
    Analog {
        columns: AnalogColumns,
        /// Every sample `around` holds, when it holds no more than there are columns, and the one
        /// either side whose line to them, or whose time, reaches into it.
        samples: Option<Vec<Point>>,
        /// The spans the instrument lost, shaded: before the first sample, at each break and
        /// after the last. A pause is a break with no span.
        lost: Vec<Range<i64>>,
        /// The smallest and largest value over the window's columns, or where there are samples,
        /// what the line through them draws over the window (`columns::line_fit`).
        fit: Option<(f64, f64)>,
    },
    #[non_exhaustive]
    Digital {
        columns: DigitalColumns,
        /// Where the level wasn't known, shaded.
        gaps: Vec<Range<i64>>,
        /// Each known span `around` meets and its edges, where the columns were read from the
        /// edges themselves and they number no more than the columns: a probe measures a pulse
        /// from them. None for a strip, a fallback, a cut and a sketch.
        edges: Option<Vec<SpanEdges>>,
        /// Each busy column read from an overview alone, and the bounds its buckets give: a
        /// probe reads a crowded pixel's edges and share high from them. Empty for a strip, a
        /// fallback, a cut and a sketch.
        crowded: Crowded,
    },
    /// A channel this version can't read (FORMAT.md, "Unavailable channels"), shown as such in its
    /// place: `ChannelInfo::unavailable` says why.
    Unavailable,
}

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct StripAnswer {
    pub extent: Range<i64>,
    /// Over the extent, the strip's columns of it.
    pub grid: Grid,
    pub channel: Drawn,
    /// The parts outside `around` of the columns `around` cuts, at most one at either end, each
    /// read again as one column of its own: a host that draws a cut column only past `around`
    /// draws these, not the whole column's levels, which may come from inside it.
    pub cut: Vec<Cut>,
}

/// A part of a strip's column, and its own column.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Cut {
    pub span: Range<i64>,
    pub channel: Drawn,
}

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Answer {
    pub window: Range<i64>,
    /// The window and at least a width either side: what the columns cover, so a pan has
    /// columns to draw while its own answer is on the way.
    pub around: Range<i64>,
    /// Over `around`: three times the query's columns, or up to four for `Query::aligned`.
    pub grid: Grid,
    /// In the query's order.
    pub channels: Vec<Drawn>,
    pub strip: Option<StripAnswer>,
    /// Each of the query's `fallbacks`, in its order.
    pub fallbacks: Vec<StripAnswer>,
    pub statistics: Vec<Statistics>,
    pub markers: MarkerAnswer,
    pub extent: Option<Range<i64>>,
    pub revision: Revision,
}

/// The parts outside `around` of the columns of `grid` over `extent` that `around`'s ends fall
/// inside: the ticks of a column `k` are those from `x0 + k × per`, rounded up, to the next
/// column's.
fn cut_parts(grid: &Grid, extent: &Range<i64>, around: &Range<i64>) -> Vec<Range<i64>> {
    let first = |k: f64| (grid.x0 + k * grid.per).ceil() as i64;
    let mut out = Vec::new();
    for (end, before) in [(around.start, true), (around.end, false)] {
        if end <= extent.start || end >= extent.end {
            continue;
        }
        let k = ((end as f64 - grid.x0) / grid.per).floor();
        let (from, to) = (first(k).max(extent.start), first(k + 1.0).min(extent.end));
        let part = if before { from..end } else { end..to };
        if part.end > part.start {
            out.push(part);
        }
    }
    out
}

/// How many columns over the extent a finished recording keeps from its queries, and the most
/// columns each may hold.
const WHOLES: usize = 8;
const WHOLE_COLUMNS: usize = 8192;

/// A finished recording's columns over the extent that queries asked for last, a strip's or a
/// lane fallback's, each by its channel, column count and extent: nothing a finished file holds
/// changes, so a query asking the same takes them again. A live recording's extent grows with
/// each snapshot, so it keeps none; an extend keeps its lanes' instead.
#[derive(Default)]
pub(crate) struct Wholes(Mutex<VecDeque<Whole>>);

/// A channel's columns over the extent, and what they were read for.
pub(crate) struct Whole {
    channel: usize,
    columns: usize,
    extent: Range<i64>,
    drawn: Drawn,
}

/// Whether an answer is exact, or a sketch from each channel's coarsest level; or a render's
/// columns, its window holding `items` edges or samples, read as `over` asks
/// (`Recording::render_columns`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum How {
    Exact,
    Sketch,
    Render { over: Oversample, items: u64 },
}

/// A query's window, `around`, and the grid over it.
struct Layout {
    window: Range<i64>,
    around: Range<i64>,
    grid: Grid,
    aligned: bool,
}

/// Ticks this far from 0 and the sums of a few of them are whole in an f64, so an aligned grid's
/// column edges come out in f64 as they do in integers.
const EXACT: i128 = 1 << 52;

/// The most edges a digital channel's columns read past its finest overview level, the browser's
/// rule too (web/src/render/track.ts `EDGES_AT_MOST`). Past it, counted from the index where the
/// strip's buckets can't rule it out, the columns take the finest level, each bucket across the
/// columns it spans, until the window narrows enough: a burst far denser than the channel's
/// average density, whose finest level is coarse, never makes a zoom decode it whole.
pub(crate) const EDGES_AT_MOST: u64 = 1 << 21;

fn layout(q: &Query) -> Layout {
    let width = q.window.end.saturating_sub(q.window.start).max(1);
    let columns = q.columns.max(1) as usize;
    let end = q.window.start.saturating_add(width);
    if q.aligned
        && let Some(l) = aligned(end, width, columns)
    {
        return l;
    }
    let window = q.window.start..end;
    let around = window.start.saturating_sub(width)..window.end.saturating_add(width);
    Layout {
        grid: Grid {
            x0: around.start as f64,
            per: width as f64 / columns as f64,
            count: 3 * columns,
        },
        window,
        around,
        aligned: false,
    }
}

/// `Query::aligned`'s layout for a window `width` ticks wide ending at `end`, worked in
/// integers; None where it reaches past `EXACT`.
fn aligned(end: i64, width: i64, columns: usize) -> Option<Layout> {
    let (w, c) = (i128::from(width), columns as i128);
    let per = (w + c - 1) / c;
    // The column the window ends at, ⌈end / per⌉, and the first of `around`'s.
    let last = -(-i128::from(end)).div_euclid(per);
    let first = (last.div_euclid(c) - 2) * c;
    let (from, to) = (first * per, (last + c) * per);
    if from < -EXACT || to > EXACT {
        return None;
    }
    let end = last * per;
    Some(Layout {
        window: (end - w) as i64..end as i64,
        around: from as i64..to as i64,
        grid: Grid {
            x0: from as f64,
            per: per as f64,
            count: (last + c - first) as usize,
        },
        aligned: true,
    })
}

/// What an extend keeps of one channel: the held answer's columns before `from`, on the same
/// grid.
#[derive(Clone, Copy)]
struct Keep<'a> {
    held: &'a Drawn,
    from: usize,
}

/// The edges read of digital place `place` over known span `span`, as an answer lists them.
fn spanned(place: &Place, span: Range<i64>, (level, ticks, source): Sourced) -> SpanEdges {
    let source = source.and_then(|ticks| {
        let place = place.known();
        let known = known_span(&place, Some(span.start))?;
        // An end the query cuts isn't the channel's: a probe reads past it.
        let own = |at: i64, end: Tick| (at == end.axis).then_some(end.source);
        let ChannelPlace::Digital { map, .. } = place else {
            return None;
        };
        let from = Tick::of(&map, span.start, own(span.start, known.start)).source;
        let to = Tick::of(&map, span.end, own(span.end, known.end)).source;
        Some((from..to, ticks))
    });
    SpanEdges {
        span,
        level,
        ticks,
        source,
    }
}

/// The times high and known of `piece`'s columns `reached`, just set from `edges` over `span`, made
/// exact where the channel's source's ticks are not whole on the axis: a probe reads a busy
/// column's where the answer lists no edges. As set, they count from the ticks its edges map to.
fn exact_times(
    piece: &mut DigitalColumns,
    reached: Range<usize>,
    g: &Grid,
    edges: &Edges,
    place: &Place,
    ticks: Option<&[i64]>,
    span: Range<i64>,
) {
    let Place::Digital { map, .. } = place else {
        return;
    };
    if map.m().den() == 1 {
        return;
    }
    let Some(known) = known_span(&place.known(), Some(span.start)) else {
        return;
    };
    let source = SourceTicks { map: *map, ticks };
    let end = if span.end == known.end.axis {
        i64::MAX
    } else {
        span.end
    };
    for k in reached {
        let t0 = (g.x0 + k as f64 * g.per).max(span.start as f64);
        let t1 = (g.x0 + (k + 1) as f64 * g.per).min(end as f64);
        if let Some((high, all)) = dense_from_edges(edges, source, t0, t1, known).exact {
            (piece.high[k], piece.known[k]) = (high, all);
        }
    }
}

/// What a query's own lane gathers beside its columns, for a probe: the overview pieces it read,
/// whether a piece read each column's edges, and the edges themselves while every piece reads
/// them and they number no more than the columns.
struct Crowding {
    pieces: Vec<OverviewPiece>,
    read: Vec<bool>,
    edges: Option<Vec<SpanEdges>>,
    count: usize,
}

/// An overview piece a lane's columns took: its buckets, the ticks it covers and the columns it
/// reached.
struct OverviewPiece {
    shift: u8,
    first: i64,
    density: Vec<u8>,
    duty: Vec<u8>,
    ticks: (f64, f64),
    reached: Range<usize>,
}

/// An overview piece as a column's bounds read it: on the grid of the query that read it.
#[derive(Debug)]
struct Read {
    piece: OverviewPiece,
    grid: Grid,
}

impl std::fmt::Debug for OverviewPiece {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (shift, first, reached) = (self.shift, self.first, &self.reached);
        write!(
            f,
            "a piece at shift {shift} from bucket {first}, reaching {reached:?}"
        )
    }
}

/// A lane's busy columns read from an overview alone, and the overview pieces they were read
/// from: a column's bounds (`Dense`) are worked out where a probe reads them, not for every column
/// a query reads.
#[derive(Clone, Debug, Default)]
pub struct Crowded {
    /// The columns, ascending.
    columns: Vec<usize>,
    /// The pieces, each with the columns here it serves. An extend keeps the held answer's for
    /// the columns it keeps, and its own serve the columns from there on.
    pieces: Vec<(Range<usize>, Arc<Read>)>,
    /// The channel's known spans over the columns and the pieces' buckets, as the newest query
    /// places them: a gap can be reported after the buckets it lies in were read.
    known: Vec<Range<i64>>,
    /// Whether the channel's edges can lie past the axis ticks they map to.
    parts: bool,
    /// The recording's length, which the buckets are held to. The newest serves a held piece as
    /// well: a live recording's pieces hold only settled buckets, which end within the length
    /// they were read at, and a finished recording's length doesn't change.
    length: i64,
}

impl Crowded {
    /// Column `k`'s bounds, where it is one of these columns.
    pub fn get(&self, k: usize) -> Option<Dense> {
        self.columns.binary_search(&k).ok()?;
        Some(self.dense(k))
    }

    /// The columns, ascending.
    pub fn columns(&self) -> &[usize] {
        &self.columns
    }

    pub fn is_empty(&self) -> bool {
        self.columns.is_empty()
    }

    /// Each column with its bounds, ascending, each worked out as `get` works it out.
    pub fn iter(&self) -> impl Iterator<Item = (usize, Dense)> + '_ {
        self.columns.iter().map(|&k| (k, self.dense(k)))
    }

    /// Column `k`'s bounds from the pieces that serve it, each over the part of the column it
    /// covers.
    fn dense(&self, k: usize) -> Dense {
        let mut bounds = Bounds::new(self.parts);
        let (mut t0, mut t1) = (0.0, 0.0);
        for (_, r) in self.pieces.iter().filter(|(serves, _)| serves.contains(&k)) {
            let (p, g) = (&r.piece, &r.grid);
            (t0, t1) = (g.x0 + k as f64 * g.per, g.x0 + (k + 1) as f64 * g.per);
            let ov = DigitalOverview {
                bucket: 1 << p.shift,
                start: p.first << p.shift,
                density: &p.density,
                duty: &p.duty,
            };
            bounds.add(&ov, t0.max(p.ticks.0), t1.min(p.ticks.1), self.length);
        }
        let i = self.known.partition_point(|s| s.end as f64 <= t0);
        let known = self.known.get(i).cloned().unwrap_or_default();
        bounds.dense(t0, t1, known, self.length)
    }

    /// Its columns before `from`, with the pieces that serve them, as an extend keeps them.
    fn before(&self, from: usize) -> Self {
        let columns: Vec<usize> = self.columns.iter().copied().filter(|&k| k < from).collect();
        let pieces = (self.pieces.iter())
            .map(|(serves, r)| (serves.start..serves.end.min(from), r))
            .filter(|(serves, _)| {
                let at = columns.partition_point(|&k| k < serves.start);
                columns.get(at).is_some_and(|&k| k < serves.end)
            })
            .map(|(serves, r)| (serves, Arc::clone(r)))
            .collect();
        Self {
            columns,
            pieces,
            known: Vec::new(),
            parts: self.parts,
            length: self.length,
        }
    }

    /// Adds `columns`, all at or past `from`, read from `pieces` on `grid`, each piece serving the
    /// columns it reached from `from` on, and holds every bucket to `length` and to the known
    /// spans of `place`, the channel's.
    fn extend(
        &mut self,
        from: usize,
        columns: impl Iterator<Item = usize>,
        pieces: Vec<OverviewPiece>,
        grid: Grid,
        place: &ChannelPlace,
        length: i64,
    ) {
        self.columns.extend(columns);
        self.length = length;
        self.parts = matches!(place, ChannelPlace::Digital { map, .. } if map.m().den() != 1);
        for piece in pieces {
            let serves = piece.reached.start.max(from)..piece.reached.end;
            let read = Read { piece, grid };
            self.pieces.push((serves, Arc::new(read)));
        }
        if let (Some((_, a)), Some((_, b))) = (self.pieces.first(), self.pieces.last())
            && !self.columns.is_empty()
        {
            let start = a.piece.first << a.piece.shift;
            let end = (b.piece.first + b.piece.density.len() as i64) << b.piece.shift;
            let (x0, x1) = (grid.x0, grid.x0 + grid.count as f64 * grid.per);
            self.known = known_spans(place, start.min(x0 as i64), end.max(x1.ceil() as i64));
        }
    }
}

/// Two are alike where they hold the same columns, with the same bounds.
impl PartialEq for Crowded {
    fn eq(&self, other: &Self) -> bool {
        self.columns == other.columns && self.iter().eq(other.iter())
    }
}

impl Drawn {
    /// Its ticks moved `d` later: a moved channel's, read unmoved. Its columns, and a digital
    /// channel's crowded columns, are counted on the grid it was read on, and stay.
    pub(crate) fn moved(mut self, d: i64) -> Self {
        if d == 0 {
            return self;
        }
        let by = |t: &mut i64| *t = t.saturating_add(d);
        let span = |r: &mut Range<i64>| {
            by(&mut r.start);
            by(&mut r.end);
        };
        match &mut self {
            Self::Digital { gaps, edges, .. } => {
                gaps.iter_mut().for_each(span);
                for s in edges.iter_mut().flatten() {
                    span(&mut s.span);
                    s.ticks.iter_mut().for_each(by);
                }
            }
            Self::Analog { samples, lost, .. } => {
                for p in samples.iter_mut().flatten() {
                    by(&mut p.tick);
                    by(&mut p.end);
                }
                lost.iter_mut().for_each(span);
            }
            Self::Unavailable => {}
        }
        self
    }

    /// Whether each of its column lists holds `count` columns.
    fn holds(&self, count: usize) -> bool {
        match self {
            Self::Analog { columns: c, .. } => {
                [c.min.len(), c.max.len(), c.joined.len(), c.pale.len()]
                    .iter()
                    .all(|&n| n == count)
            }
            Self::Digital { columns: c, .. } => c.holds(count),
            Self::Unavailable => true,
        }
    }
}

/// `g` moved `d` ticks earlier: a moved channel's columns on its unmoved ticks.
fn moved_back(g: &Grid, d: i64) -> Grid {
    Grid {
        x0: g.x0 - d as f64,
        ..*g
    }
}

/// Combines `piece`'s columns `reached` into `cols`: only the columns the piece reaches, as the
/// others hold another piece's, or nothing. A column's edges and time are its pieces' summed.
pub(crate) fn put(reached: Range<usize>, piece: &DigitalColumns, cols: &mut DigitalColumns) {
    for k in reached {
        let (s, a) = merge((cols.state[k], cols.at[k]), (piece.state[k], piece.at[k]));
        cols.state[k] = s;
        cols.at[k] = a;
        cols.edges[k] += piece.edges[k];
        cols.high[k] += piece.high[k];
        cols.known[k] += piece.known[k];
    }
}

/// The tick column `k` of `g` starts in: the whole tick at or before its edge, which on an
/// aligned grid is a tick.
fn start_of(g: &Grid, k: usize) -> i64 {
    (g.x0 + k as f64 * g.per).floor() as i64
}

/// The level a digital column starts at and ends at, and the edges it holds: what two pieces of
/// one column, side by side, combine by.
fn ends(s: State) -> Option<(bool, bool, u8)> {
    Some(match s {
        State::Low => (false, false, 0),
        State::High => (true, true, 0),
        State::Rise => (false, true, 1),
        State::Fall => (true, false, 1),
        State::Busy | State::None => return None,
    })
}

/// A column's state from its left part, `a`, and its right part, `b`, each with where its one
/// edge sits. Where the right part doesn't start at the level the left ends at, or either is
/// busy, the column is busy.
fn merge(a: (State, f64), b: (State, f64)) -> (State, f64) {
    match (a.0, b.0) {
        (State::None, _) => b,
        (_, State::None) => a,
        _ => match (ends(a.0), ends(b.0)) {
            (Some((start, mid, n)), Some((mid2, _, m))) if mid == mid2 => match n + m {
                0 => (if start { State::High } else { State::Low }, 0.0),
                1 => (
                    if start { State::Fall } else { State::Rise },
                    if n == 1 { a.1 } else { b.1 },
                ),
                _ => (State::Busy, 0.0),
            },
            _ => (State::Busy, 0.0),
        },
    }
}

impl Recording {
    /// The view `q` asks for. Cancel is checked between blocks; a cancelled query returns
    /// `Error::Cancelled`.
    #[tracing::instrument(level = "debug", name = "query", skip_all, fields(columns = q.columns, ticks = q.window.end - q.window.start))]
    pub fn query(&self, q: &Query, cancel: &AtomicBool) -> Result<Answer, Error> {
        self.answer(q, layout(q), &[], &[], &Reading::new(cancel), How::Exact)
    }

    /// What `query` would draw of `q`, each channel from its coarsest level alone: a finished
    /// file's strips, which its footer holds, so it reads nothing past the footer. A first draw
    /// draws it while the exact answer is on the way. A column takes the buckets it touches,
    /// however wide they are. It holds no single samples, no statistics and no markers, and its
    /// extent, the strip's included, is the data's, the markers aside.
    #[tracing::instrument(level = "debug", name = "sketch", skip_all, fields(columns = q.columns, ticks = q.window.end - q.window.start))]
    pub fn sketch(&self, q: &Query, cancel: &AtomicBool) -> Result<Answer, Error> {
        self.answer(q, layout(q), &[], &[], &Reading::new(cancel), How::Sketch)
    }

    /// What `query` answers, worked out from `held`, this recording's answer to `asked`: the
    /// columns before the first tick any snapshot since changed are kept, and the rest is worked
    /// out as `query` would, statistics whole. `query` asks what `asked` did, their statistics
    /// aside, with its window moved later by at most its width where both are aligned, and not
    /// moved where neither is. None where it can't, for a whole query instead: `query` asks
    /// anything else, `held` is another recording's or older than the changes it keeps, or
    /// `around`'s start moved, since a column's range is joined to the one before it back to
    /// there.
    ///
    /// A digital channel's fallback is the held one, over the extent it had, where what a host
    /// draws of it is as it was: the extent starts where it did and ends inside `around`, the
    /// held one reaches `around`, and nothing before `around` changed. Of its cut parts, the one
    /// before `around` is left. Every other fallback, and the strip, is worked out as `query`
    /// would: a break's lost span can reach back past the first tick a snapshot records as
    /// changed, to its run's last sample.
    #[tracing::instrument(level = "debug", name = "extend", skip_all, fields(columns = query.columns, ticks = query.window.end - query.window.start))]
    pub fn extend(
        &self,
        held: &Answer,
        asked: &Query,
        query: &Query,
        cancel: &AtomicBool,
    ) -> Result<Option<Answer>, Error> {
        let same = Query {
            window: query.window.clone(),
            statistics: query.statistics.clone(),
            ..asked.clone()
        } == *query;
        let (before, now) = (layout(asked), layout(query));
        let width = before.window.end - before.window.start;
        let moved = now.window.start - before.window.start;
        if !same
            || before.aligned != now.aligned
            || (held.window.clone(), held.around.clone(), held.grid)
                != (before.window.clone(), before.around.clone(), before.grid)
            || now.window.end - now.window.start != width
            || !(0..=width).contains(&moved)
            || now.around.start != before.around.start
            || held.channels.len() != query.channels.len()
        {
            return Ok(None);
        }
        let Some(changed) = self.changed_since(held.revision) else {
            return Ok(None);
        };
        let extent = self.extent();
        let around = &now.around;
        let kept: Vec<Option<&StripAnswer>> = (query.fallbacks.iter().enumerate())
            .map(|(i, &(c, _))| {
                held.fallbacks.get(i).filter(|h| {
                    matches!(h.channel, Drawn::Digital { .. })
                        && (extent.as_ref())
                            .is_some_and(|e| e.start == h.extent.start && e.end <= around.end)
                        && h.extent.end >= around.start
                        && changed.from(c, h.grid.per).saturating_add(self.shift(c)) >= around.start
                })
            })
            .collect();
        let mut keep = Vec::with_capacity(query.channels.len());
        for (&c, drawn) in query.channels.iter().zip(&held.channels) {
            let kind = matches!(
                (self.places.get(c).ok_or(Error::NoChannel(c))?, drawn),
                (Place::Digital { .. }, Drawn::Digital { .. })
                    | (Place::Analog { .. }, Drawn::Analog { .. })
                    | (Place::Unavailable(_), Drawn::Unavailable)
            );
            if !kind || !drawn.holds(before.grid.count) {
                return Ok(None);
            }
            // The column holding the first tick that changed is worked out again, and those after.
            let from = changed.from(c, now.grid.per).saturating_add(self.shift(c));
            let column = now.grid.column(from);
            keep.push(Keep {
                held: drawn,
                from: column.min(before.grid.count),
            });
        }
        self.answer(query, now, &keep, &kept, &Reading::new(cancel), How::Exact)
            .map(Some)
    }

    /// The answer to `q` over `layout`, each channel's columns from `keep`'s where it has one,
    /// and each fallback `kept`'s where it has one.
    fn answer(
        &self,
        q: &Query,
        layout: Layout,
        keep: &[Keep<'_>],
        kept: &[Option<&StripAnswer>],
        r: &Reading,
        how: How,
    ) -> Result<Answer, Error> {
        let Layout {
            window,
            around,
            grid,
            ..
        } = layout;
        let mut channels = Vec::with_capacity(q.channels.len());
        for (i, &c) in q.channels.iter().enumerate() {
            let flag = q.flags.iter().find(|f| f.0 == c).map(|f| f.1);
            let keep = keep.get(i).copied();
            let drawn = self.moved_drawn(c, &grid, &around, Some(&window), flag, keep, r, how)?;
            channels.push(drawn);
        }
        let extent = match how {
            How::Exact | How::Render { .. } => self.extent(),
            How::Sketch => self.sketch_extent(),
        };
        let whole = |c: usize, n: u32, extent: &Range<i64>| -> Result<StripAnswer, Error> {
            let n = n.max(1) as usize;
            let grid = Grid {
                x0: extent.start as f64,
                per: (extent.end - extent.start) as f64 / n as f64,
                count: n,
            };
            // Over the channel's ticks unmoved, as its lane is read, then moved on: a cut part
            // rounds a column's edge in f64, and on the moved ticks it can land a tick apart.
            let (back, d) = self.back(c, extent.clone());
            let (around, _) = self.back(c, around.clone());
            let unmoved = moved_back(&grid, d);
            let channel = self.over_extent(c, &unmoved, &back, r, how)?.moved(d);
            let mut cut = Vec::new();
            for span in cut_parts(&unmoved, &back, &around) {
                let one = Grid {
                    x0: span.start as f64,
                    per: (span.end - span.start) as f64,
                    count: 1,
                };
                let channel = self.drawn(c, &one, &span, None, None, None, r, how)?;
                let span = span.start.saturating_add(d)..span.end.saturating_add(d);
                cut.push(Cut {
                    span,
                    channel: channel.moved(d),
                });
            }
            Ok(StripAnswer {
                extent: extent.clone(),
                grid,
                channel,
                cut,
            })
        };
        let (strip, fallbacks) = match extent {
            Some(extent) => {
                let _span = tracing::debug_span!("strip").entered();
                let strip = q.strip.map(|(c, n)| whole(c, n, &extent)).transpose()?;
                let fallbacks = (q.fallbacks.iter().enumerate())
                    .map(|(i, &(c, n))| match kept.get(i).copied().flatten() {
                        // `around` starts where it did and reaches past the kept one's extent,
                        // so of its cut parts only the one before `around` is left.
                        Some(h) => Ok(StripAnswer {
                            extent: h.extent.clone(),
                            grid: h.grid,
                            channel: h.channel.clone(),
                            cut: (h.cut.iter())
                                .filter(|x| x.span.end <= around.start)
                                .cloned()
                                .collect(),
                        }),
                        None => whole(c, n, &extent),
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                (strip, fallbacks)
            }
            None => (None, Vec::new()),
        };
        if how == How::Sketch {
            return Ok(Answer {
                window,
                around,
                grid,
                channels,
                strip,
                fallbacks,
                statistics: Vec::new(),
                markers: MarkerAnswer::default(),
                extent: self.sketch_extent(),
                revision: self.revision,
            });
        }
        let m = &q.markers;
        // The window's markers are read by range; a list or a successor reads them all.
        let window_markers = match (m.limit, &m.notes) {
            (0, _) => Page::default(),
            (limit, None) => self.try_markers(window.clone(), None, limit)?,
            (limit, Some(lane)) => self.try_notes(window.clone(), lane, limit)?,
        };
        if m.list.is_some() || m.successor_of.is_some() {
            self.read_markers()?;
        }
        let paints = if m.paints {
            self.paints(around.clone())?
        } else {
            Vec::new()
        };
        let statistics = q
            .statistics
            .iter()
            .map(|i| self.statistics_in(r, i.clone()))
            .collect::<Result<Vec<_>, _>>()?;
        let markers = MarkerAnswer {
            window: window_markers,
            list: q
                .markers
                .list
                .map(|(after, limit)| self.markers(i64::MIN..i64::MAX, after, limit)),
            successor: q.markers.successor_of.map(|c| (c, self.marker_after(c))),
            paints,
            notes_anywhere: (m.notes.as_ref()).and_then(|l| self.notes_anywhere(&l.channels)),
        };
        Ok(Answer {
            window,
            around,
            grid,
            channels,
            strip,
            fallbacks,
            statistics,
            markers,
            extent: self.extent(),
            revision: self.revision,
        })
    }

    /// Channel `c`'s columns on `grid` over `extent`, a strip's or a lane fallback's: a finished
    /// recording's from those the last queries read where one asked the same.
    fn over_extent(
        &self,
        c: usize,
        grid: &Grid,
        extent: &Range<i64>,
        r: &Reading,
        how: How,
    ) -> Result<Drawn, Error> {
        let kept = how == How::Exact && self.finished().is_some() && grid.count <= WHOLE_COLUMNS;
        let same = |w: &&Whole| (w.channel, w.columns, &w.extent) == (c, grid.count, extent);
        let wholes = || self.wholes.0.lock().unwrap_or_else(|e| e.into_inner());
        if kept && let Some(w) = wholes().iter().find(same) {
            return Ok(w.drawn.clone());
        }
        let drawn = self.drawn(c, grid, extent, None, None, None, r, how)?;
        if kept {
            let mut wholes = wholes();
            if wholes.len() == WHOLES {
                wholes.pop_front();
            }
            wholes.push_back(Whole {
                channel: c,
                columns: grid.count,
                extent: extent.clone(),
                drawn: drawn.clone(),
            });
        }
        Ok(drawn)
    }

    /// `drawn` of channel `c` where its move puts it: read over `range`, `window` and `g` moved
    /// back by the move, and its ticks moved on.
    #[expect(
        clippy::too_many_arguments,
        reason = "a channel, its grid and range, what it draws with, and what it keeps"
    )]
    fn moved_drawn(
        &self,
        c: usize,
        g: &Grid,
        range: &Range<i64>,
        window: Option<&Range<i64>>,
        flag: Option<usize>,
        keep: Option<Keep<'_>>,
        r: &Reading,
        how: How,
    ) -> Result<Drawn, Error> {
        let d = self.shift(c);
        if d == 0 {
            return self.drawn(c, g, range, window, flag, keep, r, how);
        }
        let (range, _) = self.back(c, range.clone());
        let window = window.map(|w| self.back(c, w.clone()).0);
        let g = moved_back(g, d);
        let drawn = self.drawn(c, &g, &range, window.as_ref(), flag, keep, r, how)?;
        Ok(drawn.moved(d))
    }

    /// Channel `c` over `range` on `g`. With a `window`, an analog channel's single samples
    /// where there are few enough, and its fit over the window. With `keep`, the columns before
    /// its `from` are the held ones, and only data from there on is read for the columns. A
    /// sketch takes the channel's coarsest level and no single samples.
    #[expect(
        clippy::too_many_arguments,
        reason = "a channel, its grid and range, what it draws with, and what it keeps"
    )]
    #[tracing::instrument(level = "debug", name = "channel", skip_all, fields(channel = c))]
    fn drawn(
        &self,
        c: usize,
        g: &Grid,
        range: &Range<i64>,
        window: Option<&Range<i64>>,
        flag: Option<usize>,
        keep: Option<Keep<'_>>,
        r: &Reading,
        how: How,
    ) -> Result<Drawn, Error> {
        let place = match how {
            How::Exact | How::Render { .. } => self.place_over(r, c, range.clone())?,
            How::Sketch => self.sketch_place(c)?,
        };
        let place = &*place;
        let spans = known_spans(&place.known(), range.start, range.end);
        let level = match how {
            How::Exact => self.level_for(c, g.per),
            How::Sketch => self.level_for(c, f64::INFINITY),
            How::Render { over, items } => self.render_level(c, g, over, items),
        };
        match place {
            Place::Unavailable(_) => Ok(Drawn::Unavailable),
            Place::Digital { gaps, .. } => {
                let mut cols = DigitalColumns::empty(g.count);
                let mut piece = DigitalColumns::empty(g.count);
                let held = match keep {
                    Some(Keep {
                        held:
                            Drawn::Digital {
                                columns: h,
                                crowded,
                                ..
                            },
                        from,
                    }) => Some((h, crowded, from)),
                    _ => None,
                };
                let from = held.map_or(0, |h| h.2);
                // A query's own lane, not a strip's, a fallback's or a cut's, gathers what a probe
                // reads beside its columns.
                let mut crowding = (window.is_some() && how == How::Exact).then(|| Crowding {
                    pieces: Vec::new(),
                    read: vec![false; g.count],
                    edges: Some(Vec::new()),
                    count: 0,
                });
                for span in &spans {
                    let span = match from {
                        0 => span.clone(),
                        k => span.start.max(start_of(g, k))..span.end,
                    };
                    if span.end > span.start {
                        let crowding = crowding.as_mut();
                        let (cols, piece) = (&mut cols, &mut piece);
                        match (how, level) {
                            (How::Render { .. }, None) => {
                                self.render_edges(c, place, g, span, cols, piece, r)?;
                            }
                            _ => {
                                self.digital_span(
                                    c, place, g, span, level, cols, piece, crowding, r,
                                )?;
                            }
                        }
                    }
                }
                // A column's state is its own ticks' alone. Copied after the spans: one that
                // starts at a tick before a kept column's end on a grid that isn't aligned
                // reaches into that column.
                if let Some((h, _, from)) = held {
                    cols.state[..from].copy_from_slice(&h.state[..from]);
                    cols.at[..from].copy_from_slice(&h.at[..from]);
                    cols.edges[..from].copy_from_slice(&h.edges[..from]);
                    cols.high[..from].copy_from_slice(&h.high[..from]);
                    cols.known[..from].copy_from_slice(&h.known[..from]);
                }
                let (edges, crowded) = match crowding {
                    Some(mut cr) => {
                        // An extend reads the edges from its first changed column on. Where the
                        // columns it keeps were read from edges too, as they were where no level
                        // reaches past the first known span's start, the edges are read again
                        // whole, from the blocks the columns read.
                        if held.is_some() {
                            let levels = self.levels.get(c).map_or(&[][..], Vec::as_slice);
                            let first = spans.first().map_or(i64::MAX, |s| s.start);
                            let kept =
                                level.is_none_or(|l| levels[..=l].iter().all(|x| x.end() <= first));
                            cr.edges = match kept && cr.edges.is_some() {
                                true => self.span_edges(r, c, place, &spans, &cols, g.count)?,
                                false => None,
                            };
                        }
                        let mut crowded = held.map_or_else(Crowded::default, |h| h.1.before(from));
                        // A busy column no piece read the edges of was read from overviews alone.
                        let busy = (from..g.count)
                            .filter(|&k| cols.state[k] == State::Busy && !cr.read[k]);
                        crowded.extend(from, busy, cr.pieces, *g, &place.known(), self.length);
                        (cr.edges, crowded)
                    }
                    None => (None, Crowded::default()),
                };
                // The gaps `range` reaches: they lie in order and apart.
                let first = gaps.partition_point(|x| x.to <= range.start);
                let gaps = gaps[first..]
                    .iter()
                    .take_while(|x| x.from < range.end)
                    .map(|x| x.from..x.to)
                    .collect();
                Ok(Drawn::Digital {
                    columns: cols,
                    gaps,
                    edges,
                    crowded,
                })
            }
            Place::Analog { .. } => {
                let runs = place.runs().expect("analog");
                let mut cols = AnalogColumns {
                    min: vec![f64::INFINITY; g.count],
                    max: vec![f64::NEG_INFINITY; g.count],
                    joined: vec![false; g.count],
                    pale: vec![false; g.count],
                };
                let mut part = columns::AnalogColumns::empty(g.count);
                // The columns each span reaches: its trace joins nothing outside them.
                let reach: Vec<Range<usize>> = spans
                    .iter()
                    .map(|s| g.columns_over(s.start, s.end))
                    .collect();
                // A span crossing into `from` joins its range there to its own in the column
                // before, which the held one is where no other span reaches that column: back
                // off while the crossing span starts in it.
                let mut from = match keep {
                    Some(Keep {
                        held: Drawn::Analog { .. },
                        from,
                    }) => from,
                    _ => 0,
                };
                while let Some(ks) = reach.iter().find(|ks| ks.start < from && ks.end > from)
                    && ks.start + 1 == from
                {
                    from -= 1;
                }
                if let Some(Keep {
                    held: Drawn::Analog { columns: h, .. },
                    ..
                }) = keep
                {
                    cols.min[..from].copy_from_slice(&h.min[..from]);
                    cols.max[..from].copy_from_slice(&h.max[..from]);
                    cols.joined[..from].copy_from_slice(&h.joined[..from]);
                }
                for (span, ks) in spans.iter().zip(&reach) {
                    if ks.end <= from {
                        continue;
                    }
                    let crossing = ks.start < from;
                    let (span, ks_new, joins) = if crossing {
                        part.min[from - 1] = cols.min[from - 1];
                        part.max[from - 1] = cols.max[from - 1];
                        (start_of(g, from)..span.end, from..ks.end, from - 1..ks.end)
                    } else {
                        (span.clone(), ks.clone(), ks.clone())
                    };
                    part.min[ks_new.clone()].fill(f64::INFINITY);
                    part.max[ks_new.clone()].fill(f64::NEG_INFINITY);
                    match (how, level) {
                        (How::Render { .. }, None) => {
                            self.render_samples(c, place, g, span, &mut part, r)?;
                        }
                        _ => self.analog_span(c, place, g, span, level, &mut part, r)?,
                    }
                    columns::connect_over(&mut part, joins);
                    let full = |k: usize| part.min[k] <= part.max[k];
                    for k in ks_new {
                        if full(k) {
                            cols.min[k] = cols.min[k].min(part.min[k]);
                            cols.max[k] = cols.max[k].max(part.max[k]);
                            if k > ks.start && full(k - 1) {
                                cols.joined[k] = true;
                            }
                        }
                    }
                }
                // Shaded whole, kept columns too: a break's lost span can reach back before the
                // first tick a snapshot records as changed, to its run's last sample. The samples
                // lost before the first come before every break's, and those after the last
                // after them.
                let [before, after] = place.end_losses();
                let breaks = lost_spans_in(&runs, range.clone())
                    .into_iter()
                    .map(|l| l.from..l.to);
                let lost: Vec<Range<i64>> = before
                    .into_iter()
                    .chain(breaks)
                    .chain(after)
                    .filter(|l| l.end > l.start && l.end > range.start && l.start < range.end)
                    .collect();
                for l in &lost {
                    for k in g.columns_meeting(l.start, l.end) {
                        cols.pale[k] = true;
                    }
                }
                let samples = match (window, how) {
                    (Some(_), How::Exact | How::Render { .. }) => {
                        self.points(c, place, g, range, flag, r)?
                    }
                    _ => None,
                };
                let fit = window.and_then(|w| match &samples {
                    Some(points) => {
                        let line = points.iter().map(|p| (p.tick as f64, p.value, p.joined));
                        columns::line_fit(line, w.start as f64, w.end as f64)
                    }
                    None => g
                        .columns_over(w.start, w.end)
                        .filter(|&k| cols.min[k] <= cols.max[k])
                        .fold(None, |f, k| {
                            Some(
                                f.map_or((cols.min[k], cols.max[k]), |(lo, hi): (f64, f64)| {
                                    (lo.min(cols.min[k]), hi.max(cols.max[k]))
                                }),
                            )
                        }),
                });
                Ok(Drawn::Analog {
                    columns: cols,
                    samples,
                    lost,
                    fit,
                })
            }
        }
    }

    /// Channel `c` over `window` on `g`, for a render: `how` is a `How::Render`.
    pub(crate) fn rendered(
        &self,
        c: usize,
        g: &Grid,
        window: &Range<i64>,
        r: &Reading,
        how: How,
    ) -> Result<Drawn, Error> {
        self.drawn(c, g, window, Some(window), None, None, r, how)
    }

    /// Widens `part` with analog channel `c`'s ranges over [from, to): from level `level` where
    /// it holds the span, each finer level for what it doesn't, and the samples past the finest.
    /// `place` is the channel's, exact over the span.
    #[expect(
        clippy::too_many_arguments,
        reason = "a channel's span, its place and grid, and the buffer it widens"
    )]
    pub(crate) fn analog_span(
        &self,
        c: usize,
        place: &Place,
        g: &Grid,
        span: Range<i64>,
        level: Option<usize>,
        part: &mut columns::AnalogColumns,
        r: &Reading,
    ) -> Result<(), Error> {
        let mut at = span.start;
        let mut level = level;
        while at < span.end {
            match level {
                Some(l) => {
                    let shift = self.levels[c][l].shift;
                    let covered = self.levels[c][l].end();
                    let to = span.end.min(covered);
                    if to > at {
                        let (k0, k1) = (at >> shift, ((to - 1) >> shift) + 1);
                        let b = self.analog_buckets(r, c, l, k0 as u64, k1 as u64)?;
                        let ov = AnalogOverview {
                            bucket: 1 << shift,
                            start: k0 << shift,
                            min: &b.min,
                            max: &b.max,
                        };
                        columns::widen_from_overview(g, &ov, at as f64, to as f64, part);
                        at = to;
                    }
                    level = l.checked_sub(1);
                }
                None => {
                    let runs = place.runs().expect("analog");
                    let (i0, i1) = (index_in(c, place, at)?, index_in(c, place, span.end)?);
                    let values = self.values(r, c, place, i0, i1)?;
                    let s = Samples {
                        first: i0,
                        values: &values,
                        runs: None,
                    };
                    columns::widen_from_samples(g, &s, &runs, at as f64, span.end as f64, part);
                    at = span.end;
                }
            }
        }
        Ok(())
    }

    /// Sets digital channel `c`'s columns over [from, to), as `analog_span` does: each piece's
    /// columns combined with what the pieces before it left. `piece` is room for one piece's
    /// columns, as wide as `cols`.
    #[expect(
        clippy::too_many_arguments,
        reason = "a recording's span, its grid, two buffers and what a probe reads"
    )]
    fn digital_span(
        &self,
        c: usize,
        place: &Place,
        g: &Grid,
        span: Range<i64>,
        level: Option<usize>,
        cols: &mut DigitalColumns,
        piece: &mut DigitalColumns,
        mut crowding: Option<&mut Crowding>,
        r: &Reading,
    ) -> Result<(), Error> {
        let mut at = span.start;
        let mut level = level;
        let mut counted = false;
        while at < span.end {
            match level {
                Some(l) => {
                    let shift = self.levels[c][l].shift;
                    let covered = self.levels[c][l].end();
                    let to = span.end.min(covered);
                    if to > at {
                        let (k0, k1) = (at >> shift, ((to - 1) >> shift) + 1);
                        let (density, duty) =
                            self.digital_buckets(r, c, l, k0 as u64, k1 as u64)?;
                        let ov = DigitalOverview {
                            bucket: 1 << shift,
                            start: k0 << shift,
                            density: &density,
                            duty: &duty,
                        };
                        let reached = columns::digital_from_overview_into(
                            g, &ov, at as f64, to as f64, piece,
                        );
                        put(reached.clone(), piece, cols);
                        if let Some(cr) = crowding.as_deref_mut() {
                            cr.edges = None;
                            cr.pieces.push(OverviewPiece {
                                shift,
                                first: k0,
                                density,
                                duty,
                                ticks: (at as f64, to as f64),
                                reached,
                            });
                        }
                        at = to;
                    }
                    level = l.checked_sub(1);
                }
                None if !counted && self.too_many_edges(r, c, at, span.end)? => {
                    counted = true;
                    level = Some(0);
                }
                None => {
                    let (initial, ticks, source) = self.edges_sourced(r, c, place, at, span.end)?;
                    let edges = Edges {
                        level: initial,
                        ticks: &ticks,
                    };
                    let reached = columns::digital_from_edges_into(
                        g,
                        &edges,
                        at as f64,
                        span.end as f64,
                        piece,
                    );
                    if let Some(cr) = crowding.as_deref_mut() {
                        exact_times(
                            piece,
                            reached.clone(),
                            g,
                            &edges,
                            place,
                            source.as_deref(),
                            at..span.end,
                        );
                        cr.read[reached.clone()].fill(true);
                        cr.count += ticks.len();
                        if cr.count > g.count {
                            cr.edges = None;
                        }
                        if let Some(list) = &mut cr.edges {
                            list.push(spanned(place, at..span.end, (initial, ticks, source)));
                        }
                    }
                    put(reached, piece, cols);
                    at = span.end;
                }
            }
        }
        Ok(())
    }

    /// Digital channel `c`'s edges over each of `spans`, with the level at its start, where its
    /// columns `cols` count no more than `most`, nor do the edges read: None past that.
    fn span_edges(
        &self,
        r: &Reading,
        c: usize,
        place: &Place,
        spans: &[Range<i64>],
        cols: &DigitalColumns,
        most: usize,
    ) -> Result<Option<Vec<SpanEdges>>, Error> {
        if cols.edges.iter().sum::<f64>() > most as f64 {
            return Ok(None);
        }
        let (mut out, mut count) = (Vec::with_capacity(spans.len()), 0);
        for s in spans {
            let read = self.edges_sourced(r, c, place, s.start, s.end)?;
            count += read.1.len();
            if count > most {
                return Ok(None);
            }
            out.push(spanned(place, s.clone(), read));
        }
        Ok(Some(out))
    }

    /// Whether digital channel `c`'s edges in [from, to) are more than `EDGES_AT_MOST`: at most
    /// what its strip's buckets' densities stand for, the strip being in the footer `open` read,
    /// else from a finished file's index. A live recording's count reads its edges, so it reads
    /// them as ever.
    fn too_many_edges(&self, r: &Reading, c: usize, from: i64, to: i64) -> Result<bool, Error> {
        let levels = self.levels.get(c).map_or(&[][..], Vec::as_slice);
        let Some(strip) = levels.last() else {
            return Ok(false);
        };
        if strip.covered == 0 || strip.end() < to || self.finished().is_none() {
            return Ok(false);
        }
        let shift = strip.shift;
        let (k0, k1) = (from >> shift, ((to - 1) >> shift) + 1);
        let (density, _) = self.digital_buckets(r, c, levels.len() - 1, k0 as u64, k1 as u64)?;
        let mut most = 0u64;
        for d in density {
            most = most.saturating_add(match d {
                0 => 0,
                d => crate::shade::counts(d).map_or(u64::MAX, |(_, hi)| hi),
            });
            if most > EDGES_AT_MOST {
                let (from, to) = (from.max(0), to.min(self.length));
                return Ok(
                    self.edges_before(r, c, to)? - self.edges_before(r, c, from)? > EDGES_AT_MOST,
                );
            }
        }
        Ok(false)
    }

    /// Channel `c`'s samples over `range` and the one either side that reaches into it, when
    /// `range` holds no more than `g` has columns; `place` the channel's, exact over them.
    fn points(
        &self,
        c: usize,
        place: &Place,
        g: &Grid,
        range: &Range<i64>,
        flag: Option<usize>,
        r: &Reading,
    ) -> Result<Option<Vec<Point>>, Error> {
        let (Some(runs), Place::Analog { count, end, .. }) = (place.runs(), place) else {
            return Ok(None);
        };
        let (i0, i1) = (
            index_in(c, place, range.start)?,
            index_in(c, place, range.end)?,
        );
        if i1 - i0 > g.count as u64 {
            return Ok(None);
        }
        // A sample outside `range` draws there only by its line to one inside, or its time: so
        // a range past the last sample, or before a break, reads none of the block before it.
        let joined = |i: u64| {
            i > 0 && i < *count && runs.breaks.binary_search_by_key(&i, |b| b.index).is_err()
        };
        let reaches = |i: u64| runs.support(i, *end).is_some_and(|s| s.end > range.start);
        let lo = if i0 > 0 && (joined(i0) || reaches(i0 - 1)) {
            i0 - 1
        } else {
            i0
        };
        let hi = if joined(i1) { i1 + 1 } else { i1 };
        let values = self.values(r, c, place, lo, hi)?;
        let ticks: Vec<i64> = (lo..hi).map(|i| runs.tick(i)).collect();
        let flagged = match (flag, ticks.first(), ticks.last()) {
            // The flag channel's ticks under these samples, where the two moved apart.
            (Some(f), Some(_), Some(_)) if self.shift(f) != self.shift(c) => {
                let d = self.shift(c).saturating_sub(self.shift(f));
                let at: Vec<i64> = ticks.iter().map(|t| t.saturating_add(d)).collect();
                let (a, b) = (at[0], at[at.len() - 1].saturating_add(1));
                let flag_place = self.place_over(r, f, a..b)?;
                self.levels_at(r, f, &flag_place, &at, a, b)?
            }
            (Some(f), Some(&a), Some(&b)) => {
                let flag_place = self.place_over(r, f, a..b + 1)?;
                self.levels_at(r, f, &flag_place, &ticks, a, b + 1)?
            }
            _ => vec![false; ticks.len()],
        };
        Ok(Some(
            (lo..hi)
                .enumerate()
                .map(|(k, i)| Point {
                    tick: ticks[k],
                    end: runs.support(i, *end).expect("a sample").end,
                    value: values.get(k).copied().unwrap_or(f64::NAN),
                    flagged: flagged[k],
                    joined: i > lo && runs.breaks.binary_search_by_key(&i, |b| b.index).is_err(),
                })
                .collect(),
        ))
    }

    /// Whether digital channel `c` is high at each of `ticks`, all in [from, to) and in order;
    /// false where its level isn't known.
    fn levels_at(
        &self,
        r: &Reading,
        c: usize,
        place: &Place,
        ticks: &[i64],
        from: i64,
        to: i64,
    ) -> Result<Vec<bool>, Error> {
        let Place::Digital {
            start, end, gaps, ..
        } = place
        else {
            return Err(Error::NoChannel(c));
        };
        let (level, edges) = self.edges_in(r, c, place, from, to)?;
        // The level from `from`, flipped at each edge, and set by each gap's end it passes.
        let mut out = Vec::with_capacity(ticks.len());
        let (mut l, mut e) = (level, 0);
        let mut g = gaps.partition_point(|x| x.to <= from);
        for &t in ticks {
            while e < edges.len() || g < gaps.len() {
                let edge = edges.get(e).copied().filter(|&x| x <= t);
                let gap_end = gaps.get(g).map(|x| x.to).filter(|&x| x <= t);
                match (edge, gap_end) {
                    (Some(x), Some(y)) if y < x => {
                        l = gaps[g].level;
                        g += 1;
                    }
                    (Some(_), _) => {
                        l = !l;
                        e += 1;
                    }
                    (None, Some(_)) => {
                        l = gaps[g].level;
                        g += 1;
                    }
                    (None, None) => break,
                }
            }
            // Gaps lie in order and apart: the one that could hold `t` is the last starting at
            // or before it.
            let holding = gaps
                .partition_point(|x| x.from <= t)
                .checked_sub(1)
                .is_some_and(|i| t < gaps[i].to);
            let known = t >= *start && t < *end && !holding;
            out.push(known && l);
        }
        Ok(out)
    }
}

#[cfg(all(test, feature = "live"))]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    use escapement_tickwave_format::header::{
        Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
    };
    use escapement_tickwave_format::model::Ratio;
    use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};

    use super::{Query, WHOLE_COLUMNS, WHOLES};
    use crate::cache::Cache;
    use crate::columns::Grid;
    use crate::recording::Recording;

    /// Ticks the quotient `(t - x0) / per` puts a column past where the edges `x0 + k × per` do,
    /// and one it puts a column short, each a column of 60 / 2,691 and 3 / 2,952 ticks.
    #[test]
    fn a_tick_falls_in_the_column_its_edges_place_it_in() {
        for (x0, width, columns, t, k) in [(-51, 60, 2691, 69, 5381), (903, 3, 2952, 905, 1968)] {
            let g = Grid {
                x0: f64::from(x0),
                per: f64::from(width) / f64::from(columns),
                count: 3 * columns as usize,
            };
            let quotient = ((t as f64 - g.x0) / g.per).floor() as usize;
            assert_ne!(
                quotient, k,
                "{x0} + {width} / {columns}: the quotient agrees"
            );
            let edge = |k: usize| g.x0 + k as f64 * g.per;
            assert!(
                edge(k) <= t as f64 && (t as f64) < edge(k + 1),
                "{x0} + {width} / {columns}: tick {t} lies outside column {k}"
            );
            assert_eq!(g.column(t), k, "{x0} + {width} / {columns}, tick {t}");
        }
        let g = Grid {
            x0: 100.0,
            per: 2.5,
            count: 4,
        };
        assert_eq!(
            [99, 100, 102, 103, 109, 110, 111].map(|t| g.column(t)),
            [0, 0, 0, 1, 3, 4, 4]
        );
    }

    #[test]
    fn a_finished_recording_keeps_the_last_few_columns_over_its_extent() {
        let timebase = Ratio::integer(1000).unwrap();
        let d = Declaration::new(
            timebase,
            vec![
                DeclaredChannel::new("D".into(), DeclaredKind::digital(false))
                    .with_source_name("d".into()),
            ],
            vec![SourceHeader::new(SourceFormat::Other("t".into()), timebase)],
        )
        .with_overview_shift(4);
        let mut w = Writer::new(d, WriteOptions::default()).unwrap();
        w.edge(0, 10).unwrap();
        let mut file = w.take_output();
        file.extend(w.finish(1000, &[1000], Finish::default()).unwrap().tail);
        let rec = Recording::open(Arc::new(file), Cache::new(1 << 20)).unwrap();
        let cancel = AtomicBool::new(false);
        let ask = |n: usize| {
            let mut q = Query::new(0..100, 10);
            q.fallbacks = vec![(0, n as u32)];
            rec.query(&q, &cancel).unwrap();
        };
        let kept = || -> Vec<usize> {
            rec.wholes
                .0
                .lock()
                .unwrap()
                .iter()
                .map(|w| w.columns)
                .collect()
        };
        for n in 1..=20 {
            ask(n);
        }
        assert_eq!(
            kept(),
            Vec::from_iter(21 - WHOLES..=20),
            "the last asked, oldest first"
        );
        // Asked again, it is taken, and kept no twice.
        ask(20);
        assert_eq!(kept(), Vec::from_iter(21 - WHOLES..=20));
        // None wider than the most one may hold.
        ask(WHOLE_COLUMNS + 1);
        assert_eq!(kept(), Vec::from_iter(21 - WHOLES..=20));
        ask(WHOLE_COLUMNS);
        assert_eq!(kept().last(), Some(&WHOLE_COLUMNS));
    }
}
