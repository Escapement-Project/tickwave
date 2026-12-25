//! The fold: each occurrence of a table's anchors drawn over a grid's window into one count a
//! pixel a trace. An occurrence works in ticks from itself, so every occurrence places a given
//! tick from the anchor in the same column. In each column a trace marks one run of pixel rows
//! an occurrence, so an occurrence counts once in a pixel however often its trace crosses it.

use std::collections::{BinaryHeap, VecDeque};
use std::ops::Range;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_format::mapping::Mapping;

use super::{
    Anchor, Edge, Given, Grid, Needs, PIXELS_AT_MOST, PaintFrom, PaintSpan, Persistence, Progress,
    Row, RowGrid, SpanOf, rows,
};
use crate::cache::Reading;
use crate::columns::{
    self, AnalogColumns, AnalogOverview, DigitalColumns, DigitalOverview, Edges, Samples, State,
};
use crate::query::put;
use crate::read::{check, index_in};
use crate::readouts::grouped;
use crate::recording::{ChannelKind, Error, Place, Recording};
use crate::runs::{Runs, index_at_or_after};
use crate::scale::ValueRange;
use crate::spans::known_spans;

/// Edges or samples a column past which an occurrence's trace reads its overview: a bucket
/// doesn't move with the occurrence, so a count there is of occurrences whose overview reaches
/// the pixel.
const ITEMS_A_COLUMN: u64 = 64;
/// Edges or samples of a trace a batch reads at most, unless one occurrence alone holds more.
const BATCH_ITEMS: u64 = 1 << 16;
/// Occurrences a batch holds at most.
const BATCH_OCCURRENCES: usize = 1 << 12;
/// An edge anchor's channel's known spans in the span past which its total is left until the
/// fold ends.
const TOTAL_SPANS: usize = 1024;
/// Blocks of its edge anchors' channels a step reads at most.
const READS_A_STEP: usize = 8;
/// Of those, the blocks a step reads at most counting totals, so the fold has the rest.
const COUNT_READS: usize = READS_A_STEP / 2;
/// Blocks counting a known span's edges reads at most: the one holding its start and the one
/// holding its end.
const SPAN_READS: usize = 2;
/// Occurrences a step examines at most, those its span or paint filter leaves out included.
const EXAMINED_A_STEP: usize = 1 << 16;
/// Markers `annotation_given` reads a page.
const MARKERS_A_PAGE: usize = 1 << 12;

/// How much a step of a fold (`Fold::step`) does at most: occurrences, and about how many pixels
/// they draw. A pixel is a cell a step writes into a trace's counts, a column an analog trace's
/// occurrence is placed over, or one of a digital level run's two ends, which the step sums into
/// its rows once. Either bound at 0 still folds one occurrence a step where any can fold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    occurrences: u64,
    pixels: u64,
}

impl Budget {
    /// At most `n` occurrences a step, its pixels unbounded.
    pub fn occurrences(n: u64) -> Self {
        Self {
            occurrences: n,
            pixels: u64::MAX,
        }
    }

    /// And at most about `n` pixels drawn a step: the step stops after the batch that reaches
    /// them, its batches sized from the pixels an occurrence of the same anchor drew before.
    pub fn pixels(self, n: u64) -> Self {
        Self { pixels: n, ..self }
    }
}

/// A table's occurrences, each drawn over a grid's window into one count a pixel a trace.
pub struct Fold {
    window: Range<i64>,
    grid: columns::Grid,
    rows: Vec<RowGrid>,
    traces: Vec<Traced>,
    anchors: Vec<Anchored>,
    /// Where occurrences are taken from, once known.
    span: Option<Range<i64>>,
    /// The id the table's `@<id>` span names; None for a span in ticks or the whole recording.
    named: Option<String>,
    paint: Option<Painted>,
    through: i64,
    done: bool,
    /// The span's end within the recording, set by the first step that knows the span.
    end: Option<i64>,
    /// Occurrences an anchor folds at most, so a count can't saturate.
    at_most: u64,
    /// Pixels drawn since the step began (`Budget`).
    drawn: u64,
    scratch: Scratch,
}

struct Traced {
    channel: usize,
    anchor: usize,
    digital: bool,
    /// None for a trace on a channel this version can't read, which takes no row.
    row: Option<usize>,
    /// The value range its row gives it; None for a digital trace.
    given: Option<ValueRange>,
    /// Row-major over its row's pixel rows.
    counts: Vec<u32>,
    /// A digital trace's level runs not yet in `counts` (`columns::digital_runs_into`), which
    /// `step` sums in before it returns; empty for an analog one.
    runs: Vec<i64>,
    /// The least and greatest value it took over the window, in its row's range or not.
    seen: Option<ValueRange>,
}

struct Anchored {
    /// An edge anchor's channel and edge; None for one its host gives.
    edge: Option<(usize, Edge)>,
    decoded: bool,
    /// Known and not yet taken, in ascending ticks.
    pending: VecDeque<i64>,
    /// Taken, in the span and past the paint filter, not yet folded.
    ready: VecDeque<i64>,
    /// An edge anchor's: the span's ticks before this are read into `pending`.
    read_to: i64,
    /// A host-given anchor's latest tick given.
    last: Option<i64>,
    folded: u64,
    /// The pixels its occurrences drew, all traces of it together.
    drawn: u64,
    total: Option<u64>,
    /// An edge anchor's total being counted.
    count: Option<Count>,
    sweep: Sweep,
}

/// An edge anchor's total as its steps count it, a known span of its channel at a time.
struct Count {
    /// The span's ticks before this are counted.
    to: i64,
    sum: u64,
    spans: usize,
}

/// One occurrence's columns of a trace, reused.
struct Scratch {
    cols: DigitalColumns,
    piece: DigitalColumns,
    part: AnalogColumns,
    range: AnalogColumns,
    ticks: Vec<i64>,
}

/// The paint filter's role and the paint given, not yet taken by every anchor's sweep, by start.
struct Painted {
    role: String,
    spans: Vec<Ranked>,
    given: u64,
}

/// A paint span as a sweep ranks it: by whom it comes from, then the later given.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Ranked {
    from: PaintFrom,
    order: u64,
    start: i64,
    end: i64,
    /// Whether it paints the filter's role.
    role: bool,
}

/// An anchor's walk through the paint, its occurrences in ascending ticks: the spans started by
/// its latest occurrence, the one ranking highest on top. A span that has ended is dropped once
/// it comes to the top, since a later occurrence lies past its end too.
#[derive(Default)]
struct Sweep {
    heap: BinaryHeap<Ranked>,
    /// Every span starting at or before this is in `heap`.
    pushed: Option<i64>,
}

/// What a step has done besides folding, which bounds it.
#[derive(Default)]
struct Work {
    reads: usize,
    examined: usize,
}

impl Work {
    fn spent(&self) -> bool {
        self.reads >= READS_A_STEP || self.examined >= EXAMINED_A_STEP
    }
}

impl Painted {
    /// Whether the role painting `t` is the filter's, `t` no earlier than `sweep`'s last.
    fn paints(&self, sweep: &mut Sweep, t: i64) -> bool {
        let from = sweep
            .pushed
            .map_or(0, |p| self.spans.partition_point(|s| s.start <= p));
        let to = self.spans.partition_point(|s| s.start <= t);
        if to > from {
            sweep.heap.extend(self.spans[from..to].iter().copied());
        }
        sweep.pushed = Some(sweep.pushed.map_or(t, |p| p.max(t)));
        while sweep.heap.peek().is_some_and(|s| s.end <= t) {
            sweep.heap.pop();
        }
        sweep.heap.peek().is_some_and(|s| s.role)
    }
}

impl Fold {
    /// A fold of `p` over `grid`, nothing folded. Err where its traces' rows hold more than
    /// `PIXELS_AT_MOST` pixels, where `grid` has no column or an empty window, or where its rows
    /// aren't `rows`'s for `p`, an analog row giving a value range for each of its traces.
    pub fn new(p: &Persistence, grid: Grid) -> Result<Self, Error> {
        let refuse = |why: String| Err(Error::Grid(why));
        let Grid {
            window,
            columns,
            rows: given,
        } = grid;
        if columns == 0 {
            return refuse("it has no column".into());
        }
        if window.start >= window.end {
            return refuse(format!(
                "its window {}..{} holds no tick",
                window.start, window.end
            ));
        }
        let laid = rows(
            p,
            |c| p.traces.iter().any(|t| t.channel == c && t.digital),
            |c| p.traces.iter().any(|t| t.channel == c && t.unavailable),
        );
        if laid.len() != given.len() {
            return refuse(format!(
                "the table's rows are {}, the grid's {}",
                laid.len(),
                given.len()
            ));
        }
        let mut placed = vec![(None, None); p.traces.len()];
        for (i, (row, g)) in laid.iter().zip(&given).enumerate() {
            match row {
                Row::Digital { trace } => placed[*trace] = (Some(i), None),
                Row::Analog { traces } => {
                    if g.values.len() != traces.len() {
                        return refuse(format!(
                            "row {i}'s traces are {}, its value ranges {}",
                            traces.len(),
                            g.values.len()
                        ));
                    }
                    for (&k, v) in traces.iter().zip(&g.values) {
                        placed[k] = (Some(i), *v);
                    }
                }
            }
        }
        let pixels: u64 = (placed.iter())
            .filter_map(|&(i, _)| Some(u64::from(columns) * u64::from(given[i?].height)))
            .sum();
        if pixels > PIXELS_AT_MOST {
            return refuse(format!(
                "{} pixels over its traces, past {}",
                grouped(pixels),
                grouped(PIXELS_AT_MOST)
            ));
        }
        let count = columns as usize;
        let traces = (p.traces.iter().zip(placed))
            .map(|(t, (row, range))| Traced {
                channel: t.channel,
                anchor: t.anchor,
                digital: t.digital,
                row,
                given: range,
                counts: vec![0; row.map_or(0, |r| count * given[r].height as usize)],
                runs: match (t.digital, row) {
                    (true, Some(_)) => vec![0; 2 * (count + 1)],
                    _ => vec![],
                },
                seen: None,
            })
            .collect();
        let anchors = (p.anchors.iter())
            .map(|a| Anchored {
                edge: match a {
                    Anchor::Edge { channel, edge } => Some((*channel, *edge)),
                    _ => None,
                },
                decoded: matches!(a, Anchor::Decoded { .. }),
                pending: VecDeque::new(),
                ready: VecDeque::new(),
                read_to: 0,
                last: None,
                folded: 0,
                drawn: 0,
                total: None,
                count: None,
                sweep: Sweep::default(),
            })
            .collect();
        let (span, named) = match &p.span {
            Some(SpanOf::Ticks { start, end }) => (Some(*start..*end), None),
            Some(SpanOf::Annotation { id }) => (None, Some(id.clone())),
            _ => (None, None),
        };
        let grid = columns::Grid {
            x0: window.start as f64,
            per: window.end.abs_diff(window.start) as f64 / f64::from(columns),
            count,
        };
        Ok(Self {
            window,
            grid,
            rows: given,
            traces,
            anchors,
            span,
            named,
            paint: (p.paint.as_ref()).map(|(_, role)| Painted {
                role: role.clone(),
                spans: Vec::new(),
                given: 0,
            }),
            through: i64::MIN,
            done: false,
            end: None,
            at_most: u64::from(u32::MAX),
            drawn: 0,
            scratch: Scratch {
                cols: DigitalColumns::empty(count),
                piece: DigitalColumns::empty(count),
                part: AnalogColumns::empty(count),
                range: AnalogColumns::empty(count),
                ticks: Vec::new(),
            },
        })
    }

    /// What its host still owes it: nothing once the host has given `done`, but an unresolved
    /// span.
    pub fn needs(&self) -> Needs {
        let mut needs = Needs::default();
        if self.span.is_none() {
            needs.span = self.named.clone();
        }
        if !self.done {
            let given = |a: &Anchored| a.edge.is_none();
            needs.anchors = (0..self.anchors.len())
                .filter(|&a| given(&self.anchors[a]))
                .collect();
            needs.paint = self.paint.is_some();
            needs.decoded = self.anchors.iter().any(|a| given(a) && a.decoded);
        }
        needs
    }

    /// Takes what its host gives: the span where it waits for one, each host-given anchor's
    /// occurrences from the latest given on (an earlier one is dropped), and the paint, ranked as
    /// `paint_at` ranks it, across gives as within one.
    pub fn give(&mut self, given: Given) {
        if self.span.is_none()
            && self.named.is_some()
            && let Some(span) = given.span
        {
            self.span = Some(span);
        }
        for (a, ticks) in given.occurrences {
            let Some(an) = self.anchors.get_mut(a).filter(|x| x.edge.is_none()) else {
                continue;
            };
            for t in ticks {
                if an.last.is_none_or(|last| t >= last) {
                    an.pending.push_back(t);
                    an.last = Some(t);
                }
            }
        }
        if let Some(p) = &mut self.paint {
            for PaintSpan { span, role, from } in given.paint {
                if span.start >= span.end {
                    continue;
                }
                let ranked = Ranked {
                    from,
                    order: p.given,
                    start: span.start,
                    end: span.end,
                    role: role == p.role,
                };
                p.given += 1;
                // A sweep past its start already took the spans before it.
                for an in &mut self.anchors {
                    if an.sweep.pushed.is_some_and(|q| span.start <= q) {
                        an.sweep.heap.push(ranked);
                    }
                }
                p.spans.push(ranked);
            }
            p.spans.sort_by_key(|s| s.start);
        }
        self.through = self.through.max(given.through);
        self.done |= given.done;
    }

    /// Folds whole batches until `budget`'s occurrences are in or its pixels drawn, at least one
    /// occurrence where any can be: edge anchors' read from `rec`, the rest from what was given,
    /// the anchor furthest behind first. The same occurrences fold into the same counts whatever
    /// the budget; it sets how many steps they take. Its other work is bounded too: it reads at
    /// most `READS_A_STEP` blocks of its edge anchors' channels, counting their totals included,
    /// and examines at most `EXAMINED_A_STEP` occurrences, so where a span or a paint filter
    /// leaves most out it can return `Progress::Folded(0)`: step again. Err on a read that fails,
    /// `Error::Cancelled` once `cancel` is raised.
    pub fn step(
        &mut self,
        rec: &Recording,
        budget: Budget,
        cancel: &AtomicBool,
    ) -> Result<Progress, Error> {
        self.drawn = 0;
        let stepped = self.fold_some(rec, budget, cancel);
        for t in &mut self.traces {
            if let (false, Some(row)) = (t.runs.is_empty(), t.row) {
                let height = self.rows[row].height as usize;
                columns::sum_runs(&mut t.counts, self.grid.count, height, &mut t.runs);
            }
        }
        stepped
    }

    /// `step`'s folding, its digital traces' level runs left in `Traced::runs`.
    fn fold_some(
        &mut self,
        rec: &Recording,
        budget: Budget,
        cancel: &AtomicBool,
    ) -> Result<Progress, Error> {
        check(cancel)?;
        if self.span.is_none() && self.named.is_none() {
            self.span = Some(0..rec.length());
        }
        let Some(span) = self.span.clone() else {
            return Ok(Progress::Waiting);
        };
        let end = match self.end {
            Some(end) => end,
            None => {
                // A paint filter leaves out occurrences the edges don't say, and a live
                // recording's edges grow.
                let counted = self.paint.is_none() && rec.finished().is_some();
                for an in &mut self.anchors {
                    an.read_to = span.start.max(0);
                    if counted && an.edge.is_some() {
                        an.count = Some(Count {
                            to: an.read_to,
                            sum: 0,
                            spans: 0,
                        });
                    }
                }
                let end = span.end.min(rec.length());
                self.end = Some(end);
                end
            }
        };
        let want = budget.occurrences.max(1);
        let (mut folded, mut work) = (0, Work::default());
        self.count(rec, end, &mut work, cancel)?;
        while folded < want && (folded == 0 || self.drawn < budget.pixels) && !work.spent() {
            check(cancel)?;
            let Some(a) = self.next(end) else {
                break;
            };
            let room = self.room(a, budget.pixels);
            let n = (want - folded).min(room);
            folded += self.advance(rec, a, &span, end, n, &mut work, cancel)?;
        }
        self.prune(end);
        Ok(match folded {
            0 if (0..self.anchors.len()).all(|a| self.ended(a, end)) => Progress::Complete,
            0 if work.spent() => Progress::Folded(0),
            0 => Progress::Waiting,
            n => Progress::Folded(n),
        })
    }

    /// Trace `trace`'s counts, row-major over its row's pixel rows; none for no such trace.
    pub fn counts(&self, trace: usize) -> &[u32] {
        self.traces.get(trace).map_or(&[], |t| &t.counts)
    }

    /// Analog trace `trace`'s least and greatest value over the window, from every occurrence
    /// folded so far, values outside its row's range included, as an overlaid row's fit takes
    /// them: where a window holds no more samples than the grid has columns, what the line
    /// through them draws over it (`columns::line_fit`); where it holds more, its columns'
    /// extremes, an overview's where the fold read one. None for a digital trace, no such trace,
    /// or before any value.
    pub fn values(&self, trace: usize) -> Option<ValueRange> {
        self.traces.get(trace)?.seen
    }

    /// The occurrences of anchor `anchor` folded so far.
    pub fn folded(&self, anchor: usize) -> u64 {
        self.anchors.get(anchor).map_or(0, |a| a.folded)
    }

    /// How many occurrences anchor `anchor` folds in all, where that is known: for an edge anchor
    /// of a finished recording with no paint filter, once its steps have counted its channel's
    /// edges a known span at a time, where the span holds 1,024 known spans of it at most; and
    /// once it completes for any.
    pub fn total(&self, anchor: usize) -> Option<u64> {
        let a = self.anchors.get(anchor)?;
        match self.end {
            Some(end) if a.total.is_none() && self.complete_one(anchor, end) => Some(a.folded),
            _ => a.total,
        }
    }

    /// Whether every occurrence of every anchor is in.
    pub fn complete(&self) -> bool {
        self.end
            .is_some_and(|end| (0..self.anchors.len()).all(|a| self.complete_one(a, end)))
    }

    /// Each trace's count at device pixel (`x`, `y`) of the grid, for the traces whose row holds
    /// it, in the table's order.
    pub fn at(&self, x: u32, y: u32) -> Vec<(usize, u32)> {
        let columns = self.grid.count;
        if x as usize >= columns {
            return Vec::new();
        }
        (self.traces.iter().enumerate())
            .filter_map(|(k, t)| {
                let row = &self.rows[t.row?];
                let dy = y.checked_sub(row.top).filter(|&dy| dy < row.height)?;
                Some((k, *t.counts.get(dy as usize * columns + x as usize)?))
            })
            .collect()
    }

    /// Whether anchor `a` has every occurrence in.
    fn complete_one(&self, a: usize, end: i64) -> bool {
        let an = &self.anchors[a];
        let arrived = match an.edge {
            Some(_) => an.read_to >= end,
            None => self.done,
        };
        arrived && an.pending.is_empty() && an.ready.is_empty()
    }

    /// Whether anchor `a` folds no more: complete, or stopped at `at_most`.
    fn ended(&self, a: usize, end: i64) -> bool {
        self.anchors[a].folded >= self.at_most || self.complete_one(a, end)
    }

    /// The anchor furthest behind of those that can go on.
    fn next(&self, end: i64) -> Option<usize> {
        let from = |a: usize| {
            let an = &self.anchors[a];
            if an.folded >= self.at_most {
                return None;
            }
            if let Some(&t) = an.ready.front() {
                return Some(t);
            }
            if let Some(&t) = an.pending.front() {
                return decides(self.paint.is_some(), self.done, self.through, t).then_some(t);
            }
            (an.edge.is_some() && an.read_to < end).then_some(an.read_to)
        };
        (0..self.anchors.len())
            .filter_map(|a| Some((from(a)?, a)))
            .min()
            .map(|(_, a)| a)
    }

    /// Occurrences of anchor `a` the step has room for under `pixels`, at those its occurrences
    /// drew before, rounded up; one where none has folded yet. At least one.
    fn room(&self, a: usize, pixels: u64) -> u64 {
        if pixels == u64::MAX {
            return u64::MAX;
        }
        let an = &self.anchors[a];
        if an.folded == 0 {
            return 1;
        }
        let each = an.drawn.div_ceil(an.folded).max(1);
        (pixels.saturating_sub(self.drawn) / each).max(1)
    }

    /// Anchor `a` a step on: its next batch folded, or, with none ready, its occurrences taken,
    /// or read on where none are known, each counted in `work`. How many it folded.
    #[expect(
        clippy::too_many_arguments,
        reason = "an anchor, the span, how many the step wants, and its work so far"
    )]
    fn advance(
        &mut self,
        rec: &Recording,
        a: usize,
        span: &Range<i64>,
        end: i64,
        want: u64,
        work: &mut Work,
        cancel: &AtomicBool,
    ) -> Result<u64, Error> {
        self.take(a, span, want, work);
        let an = &self.anchors[a];
        if an.ready.is_empty() {
            if an.pending.is_empty() && an.edge.is_some() && an.read_to < end {
                self.read(rec, a, end, cancel)?;
                work.reads += 1;
            }
            return Ok(0);
        }
        let n = self.batch(rec, a, cancel)?;
        let batch: Vec<i64> = self.anchors[a].ready.drain(..n).collect();
        let before = self.drawn;
        for k in 0..self.traces.len() {
            if self.traces[k].anchor == a && !self.traces[k].counts.is_empty() {
                self.fold(rec, k, &batch, cancel)?;
            }
        }
        self.anchors[a].drawn += self.drawn - before;
        self.anchors[a].folded += n as u64;
        Ok(n as u64)
    }

    /// Moves anchor `a`'s occurrences the paint filter can decide into its ready ones, those in
    /// the span that it keeps, up to a batch's, each it examines counted in `work`.
    fn take(&mut self, a: usize, span: &Range<i64>, want: u64, work: &mut Work) {
        let room = (self.at_most - self.anchors[a].folded)
            .min(want)
            .min(BATCH_OCCURRENCES as u64) as usize;
        let Self {
            anchors,
            paint,
            done,
            through,
            ..
        } = self;
        let an = &mut anchors[a];
        while an.ready.len() < room
            && work.examined < EXAMINED_A_STEP
            && let Some(&t) = an.pending.front()
            && decides(paint.is_some(), *done, *through, t)
        {
            an.pending.pop_front();
            work.examined += 1;
            if !span.contains(&t) {
                continue;
            }
            if let Some(p) = paint
                && !p.paints(&mut an.sweep, t)
            {
                continue;
            }
            an.ready.push_back(t);
        }
    }

    /// Reads edge anchor `a`'s occurrences on from where it stopped, to the end of the block
    /// holding that tick: none, and to the end, on a channel this version can't read, or any
    /// channel but a digital one.
    fn read(
        &mut self,
        rec: &Recording,
        a: usize,
        end: i64,
        cancel: &AtomicBool,
    ) -> Result<(), Error> {
        let an = &mut self.anchors[a];
        let Some((c, edge)) = an.edge else {
            return Ok(());
        };
        // Reading the index of a channel this version can't read errs, as no view reads it.
        if !matches!(
            rec.channels().get(c).map(|ch| &ch.kind),
            Some(ChannelKind::Digital)
        ) {
            an.read_to = end;
            return Ok(());
        }
        let from = an.read_to;
        let r = Reading::new(cancel);
        let to = (rec.first_block_covering(&r, c, from, end)?)
            .map_or(end, |b| b.end)
            .min(end)
            .max(from + 1);
        let place = rec.place_over(&r, c, from..to)?;
        for s in known_spans(&place.known(), from, to) {
            let (level, ticks) = rec.edges_in(&r, c, &place, s.start, s.end)?;
            for (i, &t) in ticks.iter().enumerate() {
                // The edges in a known span alternate from its level.
                let rise = !(level ^ (i % 2 == 1));
                if takes(edge, rise) {
                    an.pending.push_back(t);
                }
            }
        }
        an.read_to = to;
        Ok(())
    }

    /// How many of anchor `a`'s ready occurrences its next batch folds: those whose windows lie
    /// within a window's width of the one before, halved while a trace of the anchor holds more
    /// than `BATCH_ITEMS` edges or samples over them.
    fn batch(&self, rec: &Recording, a: usize, cancel: &AtomicBool) -> Result<usize, Error> {
        let (w, ready) = (&self.window, &self.anchors[a].ready);
        let width = w.end.saturating_sub(w.start);
        let mut n = 1;
        while n < ready.len()
            && ready[n].saturating_add(w.start)
                <= (ready[n - 1].saturating_add(w.end)).saturating_add(width)
        {
            n += 1;
        }
        while n > 1 {
            let union = self.union(ready[0], ready[n - 1]);
            let r = Reading::new(cancel);
            let mut over = false;
            for t in self.traces.iter().filter(|t| t.anchor == a) {
                if items(rec, &r, t.channel, &union)? > BATCH_ITEMS {
                    over = true;
                    break;
                }
            }
            if !over {
                break;
            }
            n /= 2;
        }
        Ok(n)
    }

    /// The ticks the windows of occurrences from `first` to `last` cover.
    fn union(&self, first: i64, last: i64) -> Range<i64> {
        first.saturating_add(self.window.start)..last.saturating_add(self.window.end)
    }

    /// Trace `k`'s data over each occurrence of `batch` into its counts; none on a channel this
    /// version can't read, whose place is unavailable.
    fn fold(
        &mut self,
        rec: &Recording,
        k: usize,
        batch: &[i64],
        cancel: &AtomicBool,
    ) -> Result<(), Error> {
        let (Some(&first), Some(&last)) = (batch.first(), batch.last()) else {
            return Ok(());
        };
        let union = self.union(first, last);
        let r = Reading::new(cancel);
        let c = self.traces[k].channel;
        if self.traces[k].row.is_none() {
            return Ok(());
        }
        let place = rec.place_over(&r, c, union.clone())?;
        match (&*place, self.traces[k].digital) {
            (Place::Digital { .. }, true) => self.digital(rec, &r, k, &place, batch, &union),
            (Place::Analog { .. }, false) => self.analog(rec, &r, k, &place, batch, &union),
            _ => Ok(()),
        }
    }

    /// A digital trace's columns for each occurrence of `batch`: from its edges, or, for one
    /// holding more than `ITEMS_A_COLUMN` a column, its overview.
    fn digital(
        &mut self,
        rec: &Recording,
        r: &Reading,
        k: usize,
        place: &Place,
        batch: &[i64],
        union: &Range<i64>,
    ) -> Result<(), Error> {
        let c = self.traces[k].channel;
        let g = self.grid;
        let w = self.window.clone();
        let spans = known_spans(&place.known(), union.start, union.end);
        let limit = ITEMS_A_COLUMN.saturating_mul(g.count as u64);
        let level = match rec.finished() {
            Some(_) => overview_level(rec, c, g.per),
            None => None,
        };
        let exact = match level {
            Some(_) if batch.len() == 1 => {
                rec.edges_between(r, c, union.start, union.end)? <= limit
            }
            _ => true,
        };
        let read: Vec<(bool, Vec<i64>)> = match exact {
            true => (spans.iter())
                .map(|s| rec.edges_in(r, c, place, s.start, s.end))
                .collect::<Result<_, _>>()?,
            false => Vec::new(),
        };
        let Some(row) = self.traces[k].row else {
            return Ok(());
        };
        let height = self.rows[row].height as usize;
        let Scratch {
            cols, piece, ticks, ..
        } = &mut self.scratch;
        for &t in batch {
            let win = t.saturating_add(w.start)..t.saturating_add(w.end);
            let sub = |s: &Range<i64>| s.start.max(win.start)..s.end.min(win.end);
            let slice = |j: usize, s: &Range<i64>| {
                let edges = &read[j].1;
                let lo = edges.partition_point(|&e| e < s.start);
                (lo, lo + edges[lo..].partition_point(|&e| e < s.end))
            };
            let dense = !exact
                || (level.is_some()
                    && (spans.iter().enumerate())
                        .map(|(j, s)| {
                            let (lo, hi) = slice(j, &sub(s));
                            (hi - lo) as u64
                        })
                        .sum::<u64>()
                        > limit);
            // One known span read edge by edge, as a channel's whole data is: its level runs.
            if !dense && let [span] = spans.as_slice() {
                let s = sub(span);
                if s.start < s.end {
                    let (at_start, edges) = &read[0];
                    let (lo, hi) = slice(0, &s);
                    ticks.clear();
                    ticks.extend(edges[lo..hi].iter().map(|e| e - t));
                    let e = Edges {
                        level: at_start ^ (lo % 2 == 1),
                        ticks,
                    };
                    let (from, to) = ((s.start - t) as f64, (s.end - t) as f64);
                    let traced = &mut self.traces[k];
                    let (counts, runs) = (&mut traced.counts, &mut traced.runs);
                    self.drawn +=
                        columns::digital_runs_into(&g, &e, from, to, height, counts, runs);
                }
                continue;
            }
            cols.state.fill(State::None);
            for (j, s) in spans.iter().enumerate() {
                let s = sub(s);
                let reached = match (dense, level) {
                    (true, Some(l)) => {
                        let s = s.start..s.end.min(rec.levels[c][l].end());
                        if s.start >= s.end {
                            continue;
                        }
                        digital_overview(rec, r, (c, l), &s, t, &g, piece)?
                    }
                    _ => {
                        if s.start >= s.end {
                            continue;
                        }
                        let (at_start, edges) = &read[j];
                        let (lo, hi) = slice(j, &s);
                        ticks.clear();
                        ticks.extend(edges[lo..hi].iter().map(|e| e - t));
                        let e = Edges {
                            level: at_start ^ (lo % 2 == 1),
                            ticks,
                        };
                        let (from, to) = ((s.start - t) as f64, (s.end - t) as f64);
                        columns::digital_from_edges_into(&g, &e, from, to, piece)
                    }
                };
                put(reached, piece, cols);
            }
            let counts = &mut self.traces[k].counts;
            let mut drawn = 0;
            for (x, state) in cols.state.iter().enumerate() {
                let rows = match state {
                    State::None => continue,
                    State::High => 0..1,
                    State::Low => height.saturating_sub(1)..height,
                    State::Rise | State::Fall | State::Busy => 0..height,
                };
                drawn += mark(counts, g.count, x, rows);
            }
            self.drawn += drawn;
        }
        Ok(())
    }

    /// An analog or derived trace's columns for each occurrence of `batch`: a line through its
    /// samples where the window holds no more than it has columns, each column's least to
    /// greatest value where it holds more, or, past `ITEMS_A_COLUMN` a column, its overview's.
    fn analog(
        &mut self,
        rec: &Recording,
        r: &Reading,
        k: usize,
        place: &Place,
        batch: &[i64],
        union: &Range<i64>,
    ) -> Result<(), Error> {
        let (c, Some(row)) = (self.traces[k].channel, self.traces[k].row) else {
            return Ok(());
        };
        // A range the trace can't be drawn on still has its values taken, so it can be fitted.
        let range =
            (self.traces[k].given).filter(|v| v.lo.is_finite() && v.hi.is_finite() && v.hi > v.lo);
        let Some(runs) = place.runs() else {
            return Ok(());
        };
        let g = self.grid;
        let w = self.window.clone();
        let spans = known_spans(&place.known(), union.start, union.end);
        let limit = ITEMS_A_COLUMN.saturating_mul(g.count as u64);
        let level = match rec.finished() {
            Some(_) => overview_level(rec, c, g.per),
            None => None,
        };
        let (k0, k1) = (
            index_in(c, place, union.start)?,
            index_in(c, place, union.end)?,
        );
        // One sample either side, which a line from the window's first or last reaches.
        let i0 = k0.saturating_sub(1);
        let i1 = (k1.saturating_add(1)).min(runs.count);
        // A batch of one's union is its window, so `k1 - k0` is its `kb - ka` below: it reads the
        // overview alone where an occurrence in a larger batch would be dense.
        let exact = !(batch.len() == 1 && level.is_some() && k1.saturating_sub(k0) > limit);
        let values = match exact {
            true => rec.values(r, c, place, i0, i1)?,
            false => Vec::new(),
        };
        let tile = Samples {
            first: i0,
            values: &values,
            runs: None,
        };
        let height = self.rows[row].height as usize;
        let Scratch {
            part, range: cols, ..
        } = &mut self.scratch;
        for &t in batch {
            let Some(at) = shifted(&runs, t) else {
                continue;
            };
            let win = t.saturating_add(w.start)..t.saturating_add(w.end);
            let (ka, kb) = (
                index_at_or_after(&at, w.start as f64),
                index_at_or_after(&at, w.end as f64),
            );
            let n = kb.saturating_sub(ka);
            let dense = level.is_some() && (!exact || n > limit);
            cols.min.fill(f64::INFINITY);
            cols.max.fill(f64::NEG_INFINITY);
            let lined = !dense && n <= g.count as u64;
            if lined {
                line(&g, &at, &tile, ka, kb, i1, cols);
            } else {
                for s in &spans {
                    let s = s.start.max(win.start)..s.end.min(win.end);
                    let s = match (dense, level) {
                        (true, Some(l)) => s.start..s.end.min(rec.levels[c][l].end()),
                        _ => s,
                    };
                    if s.start >= s.end {
                        continue;
                    }
                    let reach = g.columns_over(s.start - t, s.end - t);
                    part.min[reach.clone()].fill(f64::INFINITY);
                    part.max[reach.clone()].fill(f64::NEG_INFINITY);
                    match (dense, level) {
                        (true, Some(l)) => analog_overview(rec, r, (c, l), &s, t, &g, part)?,
                        _ => {
                            let (from, to) = ((s.start - t) as f64, (s.end - t) as f64);
                            columns::widen_from_samples(&g, &tile, &at, from, to, part);
                        }
                    }
                    columns::connect_over(part, reach.clone());
                    for x in reach {
                        cols.min[x] = cols.min[x].min(part.min[x]);
                        cols.max[x] = cols.max[x].max(part.max[x]);
                    }
                }
            }
            let seen = match lined {
                true => sampled(&at, &tile, ka, kb, i1, &w),
                false => extremes(cols.min.iter().zip(&cols.max).map(|(&a, &b)| (a, b))),
            };
            let traced = &mut self.traces[k];
            traced.seen = widened(traced.seen, seen);
            // Each column the occurrence is placed over, marked or not.
            self.drawn += g.count as u64;
            if let Some(range) = range {
                self.drawn += mark_columns(&mut traced.counts, cols, range, height);
            }
        }
        Ok(())
    }

    /// Counts edge anchors' totals on, a known span of the anchor's channel at a time, while
    /// `work` has read no more than `COUNT_READS` blocks. An anchor that has ended stops
    /// counting, as does one whose channel holds more than `TOTAL_SPANS` known spans before
    /// `end`; one counted to `end` has its total.
    fn count(
        &mut self,
        rec: &Recording,
        end: i64,
        work: &mut Work,
        cancel: &AtomicBool,
    ) -> Result<(), Error> {
        let r = Reading::new(cancel);
        for a in 0..self.anchors.len() {
            let ended = self.ended(a, end);
            let an = &mut self.anchors[a];
            let Some((c, edge)) = an.edge else {
                continue;
            };
            if ended {
                an.count = None;
            }
            while let Some(n) = &mut an.count {
                check(cancel)?;
                if n.to >= end {
                    an.total = Some(n.sum);
                    an.count = None;
                    break;
                }
                if work.reads + SPAN_READS > COUNT_READS {
                    break;
                }
                let place = rec.place_at_pulse(&r, c, n.to..n.to.saturating_add(1))?;
                let Some(s) = first_known(&place, n.to, end) else {
                    an.total = Some(n.sum);
                    an.count = None;
                    break;
                };
                if n.spans == TOTAL_SPANS {
                    an.count = None;
                    break;
                }
                n.sum += span_edges(rec, &r, c, &place, edge, &s)?;
                n.spans += 1;
                n.to = s.end;
                work.reads += SPAN_READS;
            }
        }
        Ok(())
    }

    /// Drops the paint every anchor still folding has swept past, and a finished anchor's sweep.
    fn prune(&mut self, end: i64) {
        let done: Vec<bool> = (0..self.anchors.len())
            .map(|a| self.ended(a, end))
            .collect();
        let Some(p) = &mut self.paint else {
            return;
        };
        let mut floor = Some(i64::MAX);
        for (an, done) in self.anchors.iter_mut().zip(done) {
            if done {
                an.sweep = Sweep::default();
            } else {
                floor = floor.zip(an.sweep.pushed).map(|(f, q)| f.min(q));
            }
        }
        if let Some(floor) = floor {
            let n = p.spans.partition_point(|s| s.start <= floor);
            p.spans.drain(..n);
        }
    }
}

/// For a host whose recording holds its sidecar: the occurrences of each `#<kind>` anchor of `p`
/// that start in `span`, and the annotation paint over `span` on the paint filter's channel, with
/// `span` as the table's where `@<id>` names it, given through `span`'s end and done. Every marker
/// is read first, as an alias is none until its target is. A host that also gives decoded
/// occurrences or paint sets `done` false and `through` to its decode's progress.
pub fn annotation_given(
    rec: &Recording,
    p: &Persistence,
    span: Range<i64>,
) -> Result<Given, Error> {
    let mut given = Given::default();
    if let Some(SpanOf::Annotation { .. }) = p.span() {
        given.span = Some(span.clone());
    }
    if p.paint().is_some() || p.anchors().iter().any(|a| matches!(a, Anchor::Kind(_))) {
        rec.load_markers()?;
    }
    for (a, anchor) in p.anchors().iter().enumerate() {
        let Anchor::Kind(kind) = anchor else {
            continue;
        };
        let (mut ticks, mut after) = (Vec::new(), None);
        loop {
            let page = rec.try_markers(span.clone(), after, MARKERS_A_PAGE)?;
            ticks.extend(
                (page.entries.iter())
                    .filter(|m| m.annotation.kind.as_deref() == Some(kind.as_str()))
                    .map(|m| m.cursor.tick),
            );
            match page.next {
                Some(next) => after = Some(next),
                None => break,
            }
        }
        given.occurrences.push((a, ticks));
    }
    if let Some((c, _)) = p.paint()
        && let Some(name) = rec.channels().get(c).map(|ch| &ch.name)
    {
        given.paint = (rec.paints(span.clone())?.into_iter())
            .filter(|x| x.channels.is_empty() || x.channels.contains(name))
            .map(|x| PaintSpan {
                span: x.span,
                role: x.role,
                from: PaintFrom::Sidecar { arrival: x.arrival },
            })
            .collect();
    }
    given.through = span.end;
    given.done = true;
    Ok(given)
}

/// The extent of the annotation `id` names in `rec`'s sidecar, a point's its tick alone, as a
/// table's `span = "@<id>"` takes it; None where no annotation has that id, as for an alias of a
/// decoded item, which only a decode resolves. Every marker is read first, an alias of a generated
/// annotation among them.
pub fn named_span(rec: &Recording, id: &str) -> Result<Option<Range<i64>>, Error> {
    rec.load_markers()?;
    let mut after = None;
    loop {
        let page = rec.try_markers(0..rec.length(), after, MARKERS_A_PAGE)?;
        if let Some(m) = page.entries.iter().find(|m| m.annotation.id == id) {
            let (start, end) = (m.annotation.start, m.annotation.end);
            return Ok(Some(start..end.unwrap_or(start).max(start + 1)));
        }
        match page.next {
            Some(next) => after = Some(next),
            None => return Ok(None),
        }
    }
}

/// Whether a fold can say whether an occurrence at `t` is kept: with no paint filter, or with the
/// paint given whole past `t`, all of it or before `through`.
fn decides(painted: bool, done: bool, through: i64, t: i64) -> bool {
    !painted || done || t < through
}

/// Digital channel `c`'s level `l` over `span`, ticks from `t`, into `piece`, as
/// `columns::digital_from_overview_into` sets it; the columns it reached.
fn digital_overview(
    rec: &Recording,
    r: &Reading,
    (c, l): (usize, usize),
    span: &Range<i64>,
    t: i64,
    g: &columns::Grid,
    piece: &mut DigitalColumns,
) -> Result<Range<usize>, Error> {
    let shift = rec.levels[c][l].shift;
    let (k0, k1) = (span.start >> shift, ((span.end - 1) >> shift) + 1);
    let (density, duty) = rec.digital_buckets(r, c, l, k0 as u64, k1 as u64)?;
    let ov = DigitalOverview {
        bucket: 1 << shift,
        start: (k0 << shift) - t,
        density: &density,
        duty: &duty,
    };
    let (from, to) = ((span.start - t) as f64, (span.end - t) as f64);
    Ok(columns::digital_from_overview_into(g, &ov, from, to, piece))
}

/// Widens `part` by analog or derived channel `c`'s level `l` over `span`, ticks from `t`, as
/// `columns::widen_from_overview` widens it.
fn analog_overview(
    rec: &Recording,
    r: &Reading,
    (c, l): (usize, usize),
    span: &Range<i64>,
    t: i64,
    g: &columns::Grid,
    part: &mut AnalogColumns,
) -> Result<(), Error> {
    let shift = rec.levels[c][l].shift;
    let (k0, k1) = (span.start >> shift, ((span.end - 1) >> shift) + 1);
    let b = rec.analog_buckets(r, c, l, k0 as u64, k1 as u64)?;
    let ov = AnalogOverview {
        bucket: 1 << shift,
        start: (k0 << shift) - t,
        min: &b.min,
        max: &b.max,
    };
    let (from, to) = ((span.start - t) as f64, (span.end - t) as f64);
    columns::widen_from_overview(g, &ov, from, to, part);
    Ok(())
}

/// Whether an anchor on `edge` takes an edge that rises, or else falls.
fn takes(edge: Edge, rise: bool) -> bool {
    match edge {
        Edge::Rise => rise,
        Edge::Fall => !rise,
        _ => true,
    }
}

/// The first known span of digital channel place `place` in [from, end): none past its last, and
/// none for a place of another kind, such as an unavailable channel's. `place` holds the gap
/// `from` lies in, if any, and the one after.
fn first_known(place: &Place, from: i64, end: i64) -> Option<Range<i64>> {
    let Place::Digital {
        start,
        end: last,
        gaps,
        ..
    } = place
    else {
        return None;
    };
    let mut at = from.max(*start);
    let mut k = gaps.partition_point(|g| g.to <= at);
    while let Some(g) = gaps.get(k).filter(|g| g.from <= at) {
        at = at.max(g.to);
        k += 1;
    }
    let stop = end.min(*last);
    let to = gaps.get(k).map_or(stop, |g| g.from.min(stop));
    (at < to).then_some(at..to)
}

/// Edge anchor `edge`'s occurrences in known span `s` of digital channel `c`, whose edges
/// alternate from its level at the span's start; `place` exact there.
fn span_edges(
    rec: &Recording,
    r: &Reading,
    c: usize,
    place: &Place,
    edge: Edge,
    s: &Range<i64>,
) -> Result<u64, Error> {
    let edges = rec.edges_between(r, c, s.start, s.end)?;
    let rises = match rec.edges_in(r, c, place, s.start, s.start + 1)?.0 {
        true => edges / 2,
        false => edges.div_ceil(2),
    };
    Ok(match edge {
        Edge::Rise => rises,
        Edge::Fall => edges - rises,
        _ => edges,
    })
}

/// The edges or samples channel `c` holds in `span`: a finished file's edges counted from its
/// index; none counted for a live one's, which a batch reads whatever their number, or for one
/// this version can't read.
fn items(rec: &Recording, r: &Reading, c: usize, span: &Range<i64>) -> Result<u64, Error> {
    let place = rec.place_over(r, c, span.clone())?;
    Ok(match &*place {
        Place::Digital { .. } if rec.finished().is_some() => {
            rec.edges_between(r, c, span.start, span.end)?
        }
        Place::Analog { .. } => {
            index_in(c, &place, span.end)?.saturating_sub(index_in(c, &place, span.start)?)
        }
        _ => 0,
    })
}

/// The level an occurrence too dense to read exactly reads: a view's for a column `per` ticks
/// wide, else the finest.
fn overview_level(rec: &Recording, c: usize, per: f64) -> Option<usize> {
    (rec.level_for(c, per)).or_else(|| rec.levels.get(c)?.iter().position(|l| l.covered > 0))
}

/// `runs` with its ticks taken from `t`, exactly; None where `t` puts its origin past an i64.
fn shifted<'a>(runs: &Runs<'a>, t: i64) -> Option<Runs<'a>> {
    let m = runs.map;
    Some(Runs {
        map: Mapping::new(m.origin().checked_sub(t)?, m.offset(), m.m()),
        ..*runs
    })
}

/// Widens `cols` by a line through `tile`'s samples `ka..kb`, and the one either side in the
/// same run, `end` past the last the tile can hold: each column by the part of each segment
/// over it, and a sample joined to neither neighbour by itself. A NaN sample breaks the line,
/// and so does a break between runs.
fn line(
    g: &columns::Grid,
    at: &Runs,
    tile: &Samples<f64>,
    ka: u64,
    kb: u64,
    end: u64,
    cols: &mut AnalogColumns,
) {
    let value = |i: u64| {
        let k = i.checked_sub(tile.first)? as usize;
        tile.values.get(k).copied().filter(|v| !v.is_nan())
    };
    let starts_run = |i: u64| at.breaks.binary_search_by_key(&i, |b| b.index).is_ok();
    let joined = |i: u64| i > 0 && !starts_run(i) && value(i - 1).is_some() && value(i).is_some();
    let lo = match ka > tile.first && !starts_run(ka) {
        true => ka - 1,
        false => ka,
    };
    let hi = match kb < end && kb > 0 && !starts_run(kb) {
        true => kb + 1,
        false => kb,
    };
    for i in lo..hi {
        let Some(v) = value(i) else {
            continue;
        };
        let x = at.tick(i);
        if i + 1 < hi && joined(i + 1) {
            let (x1, v1) = (at.tick(i + 1), value(i + 1).unwrap_or(v));
            segment(g, (x, v), (x1, v1), cols);
        } else if !(i > lo && joined(i)) && (x as f64) >= g.x0 {
            let c = g.column(x);
            if c < g.count {
                widen(cols, c, v, v);
            }
        }
    }
}

/// The least and greatest value a line through `tile`'s samples `ka..kb`, those in an occurrence's
/// window on `at`, draws over `window`, with the one either side in the same run that `line` draws
/// it from, `end` past the last the tile can hold: as an overlaid row's fit takes a window's
/// samples (`columns::line_fit`).
fn sampled(
    at: &Runs,
    tile: &Samples<f64>,
    ka: u64,
    kb: u64,
    end: u64,
    window: &Range<i64>,
) -> Option<ValueRange> {
    let value = |i: u64| {
        let k = i.checked_sub(tile.first)? as usize;
        tile.values.get(k).copied()
    };
    let starts_run = |i: u64| at.breaks.binary_search_by_key(&i, |b| b.index).is_ok();
    let lo = match ka > tile.first && !starts_run(ka) {
        true => ka - 1,
        false => ka,
    };
    let hi = match kb < end && kb > 0 && !starts_run(kb) {
        true => kb + 1,
        false => kb,
    };
    let points = (lo..hi).map(|i| {
        let v = value(i).unwrap_or(f64::NAN);
        (at.tick(i) as f64, v, i > lo && !starts_run(i))
    });
    let (lo, hi) = columns::line_fit(points, window.start as f64, window.end as f64)?;
    Some(ValueRange { lo, hi })
}

/// The least of `spans`' lows and the greatest of their highs, an empty one (low past high) or a
/// NaN left out; None for none.
fn extremes(spans: impl Iterator<Item = (f64, f64)>) -> Option<ValueRange> {
    spans
        .filter(|&(lo, hi)| lo <= hi)
        .fold(None, |r, (lo, hi)| widened(r, Some(ValueRange { lo, hi })))
}

/// `a` widened to hold `b`.
fn widened(a: Option<ValueRange>, b: Option<ValueRange>) -> Option<ValueRange> {
    match (a, b) {
        (Some(a), Some(b)) => Some(ValueRange {
            lo: a.lo.min(b.lo),
            hi: a.hi.max(b.hi),
        }),
        (a, b) => a.or(b),
    }
}

/// Widens each column `a` to `b` meets by the least and greatest value of the segment over it.
fn segment(g: &columns::Grid, a: (i64, f64), b: (i64, f64), cols: &mut AnalogColumns) {
    let (c0, c1) = (g.column(a.0), g.column(b.0).min(g.count.saturating_sub(1)));
    let (xa, xb) = (a.0 as f64, b.0 as f64);
    let at = |x: f64| match xb > xa {
        true => a.1 + (b.1 - a.1) * (x - xa) / (xb - xa),
        false => a.1,
    };
    for c in c0..=c1 {
        if c >= g.count {
            break;
        }
        let x0 = xa.max(g.x0 + c as f64 * g.per);
        let x1 = xb.min(g.x0 + (c + 1) as f64 * g.per);
        if x0 > x1 {
            continue;
        }
        let (p, q) = (at(x0), at(x1));
        widen(cols, c, p.min(q), p.max(q));
    }
}

fn widen(cols: &mut AnalogColumns, c: usize, lo: f64, hi: f64) {
    if lo < cols.min[c] {
        cols.min[c] = lo;
    }
    if hi > cols.max[c] {
        cols.max[c] = hi;
    }
}

/// The pixel rows of a row `height` high that values `lo` to `hi` cover on `range`: the range's
/// high at the top row's top edge, its low at the bottom row's bottom edge. None where they lie
/// wholly off it, or there are none.
fn value_rows(range: ValueRange, height: usize, lo: f64, hi: f64) -> Option<Range<usize>> {
    if height == 0 || lo.is_nan() || hi.is_nan() || lo > hi {
        return None;
    }
    let h = height as f64;
    let y = |v: f64| (range.hi - v) / (range.hi - range.lo) * h;
    let (top, bottom) = (y(hi), y(lo));
    if top.is_nan() || bottom.is_nan() || bottom < 0.0 || top > h {
        return None;
    }
    // Neither is below 0 here, so the cast rounds down. `floor` would be a call on x86-64, whose
    // baseline has no instruction for it.
    let first = (top.max(0.0) as usize).min(height - 1);
    let last = (bottom.min(h) as usize).min(height - 1);
    Some(first..last + 1)
}

/// Marks each of `cols`' columns over the rows its least to greatest value takes in a row
/// `height` pixels high over `range`, in `counts`, a row of `cols`' columns at a time; the pixels
/// marked. Out of line: inlined into the fold's body, the loop compiles slower.
#[inline(never)]
fn mark_columns(counts: &mut [u32], cols: &AnalogColumns, range: ValueRange, height: usize) -> u64 {
    let columns = cols.min.len();
    let mut drawn = 0;
    for x in 0..columns {
        if let Some(rows) = value_rows(range, height, cols.min[x], cols.max[x]) {
            drawn += mark(counts, columns, x, rows);
        }
    }
    drawn
}

/// Adds one to column `x`'s pixel rows `rows` of `counts`, `columns` a row.
fn mark(counts: &mut [u32], columns: usize, x: usize, rows: Range<usize>) -> u64 {
    let drawn = rows.end.saturating_sub(rows.start) as u64;
    for y in rows {
        if let Some(n) = counts.get_mut(y * columns + x) {
            *n = n.saturating_add(1);
        }
    }
    drawn
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    use escapement_tickwave_bench::{digital_declaration, digital_file};
    use escapement_tickwave_format::decode::Footer;

    use super::*;
    use crate::persistence::key_words;
    use crate::{Bytes, Cache};

    /// An anchor stops at the most occurrences it folds, so no count saturates: the fold folds no
    /// more, isn't complete, and its key stays at "so far".
    #[test]
    fn an_anchor_stops_at_the_most_it_folds() {
        let edges = vec![10, 20, 30, 40, 50, 60, 70, 80];
        let d = digital_declaration(&["D"], 1_000_000_000, "test", 6);
        let file = digital_file(d, &[edges], 100);
        let id = Footer::parse_file(&file).unwrap().header.content_id;
        let hand = format!(
            "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n\
             [[persistence]]\nid = \"t\"\nanchor = \"D:rise\"\naround = \"-2ns..2ns\"\n\
             traces = [{{ channel = \"D\" }}]\n"
        );
        let bytes: Arc<dyn Bytes> = Arc::new(file);
        let rec = (Recording::open(bytes, Cache::new(1 << 20)).unwrap())
            .with_sidecar(&hand, &[])
            .unwrap();
        let p = &rec.persistences().unwrap()[0];
        let grid = || Grid::new(-2..2, 2, vec![RowGrid::new(0, 1, vec![])]);
        assert_eq!(Fold::new(p, grid()).unwrap().at_most, u64::from(u32::MAX));
        let mut fold = Fold::new(p, grid()).unwrap();
        fold.at_most = 3;
        let cancel = AtomicBool::new(false);
        assert_eq!(
            fold.step(&rec, Budget::occurrences(100), &cancel).unwrap(),
            Progress::Folded(3)
        );
        assert_eq!(
            fold.step(&rec, Budget::occurrences(100), &cancel).unwrap(),
            Progress::Complete
        );
        assert!(!fold.complete());
        assert_eq!((fold.folded(0), fold.total(0)), (3, Some(4)));
        assert_eq!(fold.counts(0), [3, 3]);
        let key = key_words(fold.folded(0), fold.total(0), fold.complete(), false);
        assert_eq!(key, "share of 3 so far, of 4");
    }

    /// D rises every 10 ticks, 400 times, and A rings around it, a sample a tick, at 1 GHz; a
    /// table of `traces` around D's rises, its sidecar's.
    fn rung(traces: &str) -> (Recording, Persistence) {
        use escapement_tickwave_format::header::{
            AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
        };
        use escapement_tickwave_format::model::Ratio;
        use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
        let timebase = Ratio::integer(1_000_000_000).unwrap();
        let channels = vec![
            DeclaredChannel::new("D".into(), DeclaredKind::digital(false)),
            DeclaredChannel::new(
                "A".into(),
                DeclaredKind::analog("V".into(), Ratio::ONE, AnalogCoding::F32),
            ),
        ];
        let source = SourceHeader::new(SourceFormat::Other("test".into()), timebase);
        let d = Declaration::new(timebase, channels, vec![source]).with_overview_shift(6);
        let mut w = Writer::new(d, WriteOptions::default()).unwrap();
        w.run(1, 0, 0).unwrap();
        let length = 4020;
        for t in 0..length {
            if t >= 10 && t % 5 == 0 && t < 4010 {
                w.edge(0, t).unwrap();
            }
            let v = ((t as f32) / 3.0).sin() * (1.0 + (t % 13) as f32 / 8.0);
            w.sample(1, v).unwrap();
        }
        let mut file = w.take_output();
        file.extend(w.finish(length, &[length], Finish::default()).unwrap().tail);
        let id = Footer::parse_file(&file).unwrap().header.content_id;
        let hand = format!(
            "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n\
             [[persistence]]\nid = \"t\"\nanchor = \"D:rise\"\naround = \"-8ns..8ns\"\n\
             traces = [{traces}]\n"
        );
        let bytes: Arc<dyn Bytes> = Arc::new(file);
        let rec = (Recording::open(bytes, Cache::new(1 << 20)).unwrap())
            .with_sidecar(&hand, &[])
            .unwrap();
        let p = rec.persistences().unwrap().remove(0);
        (rec, p)
    }

    /// `rung`'s table folded to its end under `budget`: each step's occurrences and pixels.
    fn steps_under(rec: &Recording, p: &Persistence, budget: Budget) -> Vec<(u64, u64)> {
        let a = ValueRange { lo: -2.5, hi: 2.5 };
        let rows = vec![
            RowGrid::new(0, 3, vec![]),
            RowGrid::new(3, 16, vec![Some(a)]),
        ];
        let mut fold = Fold::new(p, Grid::new(-8..8, 64, rows)).unwrap();
        let cancel = AtomicBool::new(false);
        let mut steps = Vec::new();
        loop {
            let before = fold.folded(0);
            let progress = fold.step(rec, budget, &cancel).unwrap();
            steps.push((fold.folded(0) - before, fold.drawn));
            if progress == Progress::Complete {
                return steps;
            }
            assert!(steps.len() < 10_000, "the fold never completed");
        }
    }

    /// A step under a pixel budget stops once it has drawn them, past them by no more than the
    /// most one occurrence draws, and folds several occurrences a step where the budget holds
    /// several.
    #[test]
    fn a_step_stops_at_its_pixels_past_them_by_an_occurrence_at_most() {
        let (rec, p) = rung("{ channel = \"D\" }, { channel = \"A\" }");
        let one = steps_under(&rec, &p, Budget::occurrences(1));
        assert!(one.iter().all(|&(n, _)| n <= 1));
        let most = one.iter().map(|&(_, px)| px).max().unwrap();
        let pixels = 1000;
        let steps = steps_under(&rec, &p, Budget::occurrences(u64::MAX).pixels(pixels));
        let folded: u64 = steps.iter().map(|&(n, _)| n).sum();
        assert_eq!(folded, 400);
        for &(n, px) in &steps {
            assert!(
                px <= pixels + most,
                "{n} occurrences drew {px} pixels, one at most {most}"
            );
        }
        let full = steps.iter().filter(|&&(_, px)| px >= pixels).count();
        assert!(
            full * 10 >= steps.len() * 8,
            "{full} of {} steps reached it",
            steps.len()
        );
        assert!(folded >= 3 * steps.len() as u64, "{} steps", steps.len());
    }

    /// An analog occurrence draws a pixel for each column it is placed over and each cell it
    /// marks: one of A alone over 64 columns draws 64 and its counts.
    #[test]
    fn an_analog_occurrence_draws_its_columns_and_its_cells() {
        let (rec, p) = rung("{ channel = \"A\" }");
        let a = ValueRange { lo: -2.5, hi: 2.5 };
        let grid = Grid::new(-8..8, 64, vec![RowGrid::new(0, 16, vec![Some(a)])]);
        let mut fold = Fold::new(&p, grid).unwrap();
        let cancel = AtomicBool::new(false);
        let step = fold.step(&rec, Budget::occurrences(1), &cancel).unwrap();
        assert_eq!(step, Progress::Folded(1));
        let cells: u64 = fold.counts(0).iter().map(|&n| u64::from(n)).sum();
        assert!(cells > 64, "{cells}");
        assert_eq!(fold.drawn, 64 + cells);
    }

    /// A digital occurrence whose window holds a gap is drawn column by column, not in runs: it
    /// draws a pixel for each cell it marks, a level's row or each row of a column holding an
    /// edge.
    #[test]
    fn a_digital_occurrence_drawn_without_runs_draws_its_cells() {
        use escapement_tickwave_format::model::Gap;
        use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
        let d = digital_declaration(&["G"], 1_000_000_000, "test", 6);
        let mut w = Writer::new(d, WriteOptions::default()).unwrap();
        let mut file = w.take_output();
        for t in [50, 60] {
            w.edge(0, t).unwrap();
        }
        w.gap(0, Gap::from((104, 110, true))).unwrap();
        for t in [120, 140, 160] {
            w.edge(0, t).unwrap();
        }
        file.extend(w.take_output());
        file.extend(w.finish(220, &[220], Finish::default()).unwrap().tail);
        let id = Footer::parse_file(&file).unwrap().header.content_id;
        let hand = format!(
            "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n\
             [[persistence]]\nid = \"g\"\nanchor = \"G:rise\"\naround = \"-8ns..64ns\"\n\
             traces = [{{ channel = \"G\" }}]\n"
        );
        let bytes: Arc<dyn Bytes> = Arc::new(file);
        let rec = (Recording::open(bytes, Cache::new(1 << 20)).unwrap())
            .with_sidecar(&hand, &[])
            .unwrap();
        let p = &rec.persistences().unwrap()[0];
        let grid = Grid::new(-8..64, 18, vec![RowGrid::new(0, 3, vec![])]);
        let mut fold = Fold::new(p, grid).unwrap();
        let cancel = AtomicBool::new(false);
        let step = fold.step(&rec, Budget::occurrences(1), &cancel).unwrap();
        assert_eq!(step, Progress::Folded(1));
        let cells: u64 = fold.counts(0).iter().map(|&n| u64::from(n)).sum();
        assert!(cells > 18, "{cells}");
        assert_eq!(fold.drawn, cells);
    }
}
