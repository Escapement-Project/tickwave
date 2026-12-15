//! A persistence view's fold in the decode worker (ANNOTATIONS.md, "Persistence"): the view crate's
//! `persistence::Fold` over the recording's bytes as the worker holds them. The page gives what it
//! resolved from its annotations; where the table needs decoded items, the view's decode session
//! walks them and the fold takes each piece (`feed`). The counts are shaded into one image in each
//! trace's colour on the page's face, its dash cut along x, for the worker to send the page as the
//! fold grows.

use crate::bytes::Held;
use crate::session::Session;
use escapement_tickwave_decode::KindId;
use escapement_tickwave_present::decoding::Walked;
use escapement_tickwave_present::decoding::cite::Cited;
use escapement_tickwave_view::format::annotations;
use escapement_tickwave_view::overlay;
use escapement_tickwave_view::persistence::{
    Anchor, Fold, Given, Grid, PIXELS_AT_MOST, PaintFrom, PaintSpan, Persistence, Progress, Row,
    RowGrid, SpanOf, rows, shade, waiting_words,
};
use escapement_tickwave_view::scale::ValueRange;
use escapement_tickwave_view::{Bytes, Cache, ChannelKind, Recording};
use serde::Deserialize;
use serde_json::{Value as Json, json};
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// Occurrences a call of the fold's step takes at most, between looks at the clock.
const BATCH: u64 = 256;
/// About the bytes a plan fetches ahead: it takes the stretch of the region whose blocks come to
/// between half and twice this.
const PLAN_BYTES: u64 = 4 << 20;

/// A grid as the page lays it out (`persistence::Grid`): the window in ticks from the
/// occurrence, its columns, and each row's top and height in device px with each trace's value
/// range, in `persistence::rows`' order.
#[derive(Deserialize)]
struct GridIn {
    window: [i64; 2],
    columns: u32,
    rows: Vec<RowIn>,
}

#[derive(Deserialize)]
struct RowIn {
    top: u32,
    height: u32,
    #[serde(default)]
    values: Vec<Option<[f64; 2]>>,
}

/// A trace's look on the page's face: its colour, and its dash in device px, dash and gap
/// lengths, where it has one.
#[derive(Clone, Deserialize)]
pub struct Look {
    pub rgb: [u8; 3],
    #[serde(default)]
    pub dash: Option<Vec<f64>>,
}

/// What the page gives: the span `@<id>` names where it is the page's annotation, each `#<kind>`
/// anchor's starts by its place in the table's anchors, the annotation paint on the paint
/// filter's channel, the roles the sidecar declares, and whether the view's decode session feeds
/// the fold.
#[derive(Deserialize)]
struct GivenIn {
    #[serde(default)]
    span: Option<[i64; 2]>,
    #[serde(default)]
    occurrences: Vec<(usize, Vec<i64>)>,
    #[serde(default)]
    paint: Vec<PaintIn>,
    #[serde(default)]
    roles: Vec<String>,
    #[serde(default)]
    decode: bool,
}

/// A stretch of annotation paint, `arrival` its annotation's place in sidecar order.
#[derive(Deserialize)]
struct PaintIn {
    span: [i64; 2],
    role: String,
    arrival: u64,
}

/// A decoded anchor's place among the table's anchors, and the lane and kind the walk looks for.
type Looked = (usize, (usize, KindId));

/// Where the walk of the decoded items stands.
enum Walk {
    /// The table needs none.
    Unneeded,
    /// Waiting for the decode session's first feed, or for the span it resolves.
    Waiting,
    Walking(Vec<Looked>),
    Done,
}

pub struct Persist {
    held: Arc<Held>,
    rec: Recording,
    table: Persistence,
    fold: Fold,
    grid: Grid,
    /// Each trace's row in the grid, and its place among the row's traces, by its place in the
    /// table.
    row_of: Vec<(usize, usize)>,
    looks: Vec<Look>,
    cancel: AtomicBool,
    walk: Walk,
    /// The span, where known: the table's ticks, what `@<id>` names once resolved, or the whole
    /// recording.
    span: Option<Range<i64>>,
    roles: Vec<String>,
    /// Why the fold can't go on, in the words `annotations check --decode` gives.
    refused: Option<String>,
    /// Why the walk failed, where it did: the fold goes on with what it found before.
    failed: Option<String>,
    /// The decode session's line on its record, which the waiting words take.
    decode_said: Option<String>,
    /// The tick the plan has fetched through, and the synchronous reads counted when it last
    /// planned: it plans the next stretch once a step had to read past it.
    planned: i64,
    sync_seen: u64,
}

impl Persist {
    /// The fold of `table`, a sidecar's table as `annotations::persistences_json` gives it, over
    /// the recording `held` holds, read through `cache`, into `grid`, shaded in `looks`, each a
    /// JSON.
    pub fn new(
        held: Arc<Held>,
        cache: Cache,
        table: &str,
        grid: &str,
        looks: &str,
    ) -> Result<Self, String> {
        let table: annotations::Persistence =
            serde_json::from_str(table).map_err(|e| format!("the table: {e}"))?;
        let grid: GridIn = serde_json::from_str(grid).map_err(|e| format!("the grid: {e}"))?;
        let looks: Vec<Look> =
            serde_json::from_str(looks).map_err(|e| format!("the colours: {e}"))?;
        let bytes: Arc<dyn Bytes> = Arc::clone(&held) as Arc<dyn Bytes>;
        let rec = Recording::open(bytes, cache)
            .and_then(|r| r.with_persistences(vec![table]))
            .map_err(|e| e.to_string())?;
        let table = (rec.persistences().map_err(|e| e.to_string())?.into_iter())
            .next()
            .ok_or("the table names a channel this recording doesn't have")?;
        let grid = Grid::new(
            grid.window[0]..grid.window[1],
            grid.columns,
            (grid.rows.into_iter())
                .map(|r| {
                    let values = (r.values.into_iter())
                        .map(|v| v.map(|[lo, hi]| ValueRange { lo, hi }))
                        .collect();
                    RowGrid::new(r.top, r.height, values)
                })
                .collect(),
        );
        let fold = Fold::new(&table, grid.clone()).map_err(|e| e.to_string())?;
        // The image spans the rows' gaps and the room above the first, which the fold's own bound
        // leaves out.
        let height = (grid.rows.iter())
            .map(|r| u64::from(r.top) + u64::from(r.height))
            .max()
            .unwrap_or(0);
        if u64::from(grid.columns) * height > PIXELS_AT_MOST {
            return Err(format!(
                "the grid: an image of {} by {height} pixels is past the most a fold draws",
                grid.columns
            ));
        }
        let digital = |c: usize| {
            matches!(
                rec.channels().get(c).map(|i| &i.kind),
                Some(ChannelKind::Digital)
            )
        };
        let mut row_of = vec![(0, 0); table.traces().len()];
        for (r, row) in rows(&table, digital).into_iter().enumerate() {
            match row {
                Row::Digital { trace } => row_of[trace] = (r, 0),
                Row::Analog { traces } => {
                    (traces.into_iter().enumerate()).for_each(|(i, k)| row_of[k] = (r, i))
                }
                _ => {}
            }
        }
        let walk = match table
            .anchors()
            .iter()
            .any(|a| matches!(a, Anchor::Decoded { .. }))
        {
            true => Walk::Waiting,
            false => Walk::Unneeded,
        };
        let span = match table.span() {
            Some(SpanOf::Ticks { start, end }) => Some(*start..*end),
            Some(SpanOf::Annotation { .. }) => None,
            _ => Some(0..rec.length()),
        };
        let planned = span.as_ref().map_or(0, |s| s.start + table.around().start);
        Ok(Self {
            held,
            rec,
            table,
            fold,
            grid,
            row_of,
            looks,
            cancel: AtomicBool::new(false),
            walk,
            span,
            roles: vec![],
            refused: None,
            failed: None,
            decode_said: None,
            planned: planned.max(0),
            sync_seen: 0,
        })
    }

    /// Takes what the page resolved (`GivenIn`). Where the decode session feeds the fold, the
    /// walk gives the rest and says when everything is in.
    pub fn give(&mut self, given: &str) -> Result<(), String> {
        let g: GivenIn = serde_json::from_str(given).map_err(|e| format!("the given: {e}"))?;
        self.roles = g.roles;
        if g.decode && self.table.paint().is_some() && matches!(self.walk, Walk::Unneeded) {
            self.walk = Walk::Waiting;
        }
        if let (Some([a, b]), None) = (g.span, &self.span) {
            self.span = Some(a..b);
            self.planned = a.saturating_add(self.table.around().start).max(0);
        }
        let mut given = Given::default();
        given.span = g.span.map(|[a, b]| a..b);
        given.occurrences = g.occurrences;
        given.paint = (g.paint.into_iter())
            .map(|p| PaintSpan {
                span: p.span[0]..p.span[1],
                role: p.role,
                from: PaintFrom::Sidecar { arrival: p.arrival },
            })
            .collect();
        let waits = matches!(self.walk, Walk::Waiting | Walk::Walking(_));
        if !g.decode && waits {
            self.refused = Some("it needs the decoders, and the view's decode didn't bind".into());
        }
        if !g.decode
            && let Some(SpanOf::Annotation { id }) = self.table.span()
            && self.span.is_none()
        {
            self.refused = Some(format!("span names no annotation {id:?}"));
        }
        (given.through, given.done) = match waits && g.decode {
            true => (i64::MIN, false),
            false => (i64::MAX, true),
        };
        self.fold.give(given);
        Ok(())
    }

    /// Takes what the view's decode session `s` has walked since the last call, starting its walk
    /// on the first, once the span is known: an alias's from the session's aliases.
    pub fn feed(&mut self, s: &mut Session) {
        if self.refused.is_some() || matches!(self.walk, Walk::Done) {
            return;
        }
        self.decode_said = s.record_line_said()["said"].as_str().map(str::to_owned);
        let r = s.running_mut();
        if self.span.is_none()
            && let Some(SpanOf::Annotation { id }) = self.table.span()
        {
            match r.cites.iter().find(|c| c.alias.id == *id).map(|c| &c.state) {
                Some(Cited::Current { marker, .. }) => {
                    let (a, end) = (marker.start, marker.end);
                    let span = a..end.unwrap_or(a).max(a + 1);
                    self.planned = (a + self.table.around().start).max(0);
                    self.span = Some(span.clone());
                    let mut given = Given::default();
                    given.span = Some(span);
                    given.through = i64::MIN;
                    self.fold.give(given);
                }
                Some(Cited::Pending(_)) => return,
                Some(Cited::Missing(why)) => {
                    self.refused = Some(format!("span names {id:?}: {why}"));
                    return;
                }
                None => {
                    self.refused = Some(format!("span names no annotation {id:?}"));
                    return;
                }
            }
        }
        let Some(span) = self.span.clone() else {
            return;
        };
        match std::mem::replace(&mut self.walk, Walk::Done) {
            Walk::Unneeded => self.walk = Walk::Unneeded,
            Walk::Done => {}
            Walk::Waiting => match self.kinds(r) {
                Err(why) => self.refused = Some(why),
                Ok(looked) => {
                    let channel = (self.table.paint())
                        .and_then(|(c, _)| self.rec.channels().get(c))
                        .map(|c| c.name.clone());
                    let kinds: Vec<(usize, KindId)> = looked.iter().map(|&(_, k)| k).collect();
                    match r.walk_span(span, &kinds, channel.as_deref()) {
                        Ok(()) => self.walk = Walk::Walking(looked),
                        Err(why) => {
                            self.failed = Some(why);
                            self.end_walk();
                        }
                    }
                }
            },
            Walk::Walking(looked) => match r.walked() {
                None => {
                    self.failed = Some("a chain it walked was decoded again".into());
                    self.end_walk();
                }
                Some(w) => {
                    let done = w.done;
                    self.failed = self.failed.take().or_else(|| w.failed.clone());
                    self.fold.give(given_of(w, &looked));
                    if !done {
                        self.walk = Walk::Walking(looked);
                    }
                }
            },
        }
    }

    /// Tells the fold that nothing more comes from the walk.
    fn end_walk(&mut self) {
        let mut given = Given::default();
        given.done = true;
        self.fold.give(given);
    }

    /// The decoded anchors' kinds as the walk looks for them; Err, in `annotations check
    /// --decode`'s words, for a kind its decoder doesn't declare or a paint role neither the
    /// sidecar nor a decoder declares.
    fn kinds(
        &self,
        r: &escapement_tickwave_present::decoding::Running,
    ) -> Result<Vec<Looked>, String> {
        let mut out = Vec::new();
        for (a, anchor) in self.table.anchors().iter().enumerate() {
            let Anchor::Decoded { analysis, kind } = anchor else {
                continue;
            };
            let lanes = &r.lanes;
            let Some(k) = (0..lanes.len()).find(|&k| r.host.name(lanes[k].id) == analysis) else {
                return Err(format!(
                    "anchor \"{analysis}/{kind}\": no analysis {analysis:?} binds"
                ));
            };
            let Some(id) = lanes[k].schema.kind_id(kind) else {
                let decoder = &r.host.definition(lanes[k].id).name;
                let anchor = format!("{analysis}/{kind}");
                return Err(format!(
                    "anchor {anchor:?}: decoder {decoder} declares no kind {kind:?}"
                ));
            };
            out.push((a, (k, id)));
        }
        if let Some((_, role)) = self.table.paint() {
            let declared = self.roles.iter().any(|r| r == role);
            let decoded = (r.lanes.iter()).any(|l| l.schema.roles.iter().any(|n| n == role));
            if !declared && !decoded {
                return Err(format!(
                    "paint: no role {role:?}: neither the sidecar nor a decoder of its analyses \
                     declares it"
                ));
            }
        }
        Ok(out)
    }

    /// Folds while `more` says to and the fold can go on; then where it stands, as JSON:
    /// `{folded, total, complete, waiting, failed, refused, shown}`, `folded` and `total` by
    /// anchor, `shown` by trace (`shown`).
    pub fn step(&mut self, more: &mut dyn FnMut() -> bool) -> Result<Json, String> {
        if self.refused.is_none() {
            loop {
                let at = (self.fold)
                    .step(&self.rec, BATCH, &self.cancel)
                    .map_err(|e| e.to_string())?;
                if !matches!(at, Progress::Folded(_)) || !more() {
                    break;
                }
            }
        }
        Ok(self.state())
    }

    /// Where the fold stands (`step`'s answer).
    pub fn state(&self) -> Json {
        let anchors = 0..self.table.anchors().len();
        let waiting = match &self.refused {
            Some(_) => None,
            None => waiting_words(&self.fold.needs(), self.decode_said.as_deref()),
        };
        json!({
            "folded": anchors.clone().map(|a| self.fold.folded(a)).collect::<Vec<_>>(),
            "total": anchors.map(|a| self.fold.total(a)).collect::<Vec<_>>(),
            "complete": self.fold.complete(),
            "waiting": waiting,
            "failed": self.failed,
            "refused": self.refused,
            "shown": (0..self.table.traces().len()).map(|k| self.shown(k)).collect::<Vec<_>>(),
        })
    }

    /// The values analog trace `k` passed through in the fold so far, as [low, high]: from the
    /// bottom edge of its lowest pixel row with a count to the top edge of its highest, on the
    /// range its row gives it. None for a digital trace, or one through no pixel yet.
    fn shown(&self, k: usize) -> Option<[f64; 2]> {
        let &(r, i) = self.row_of.get(k)?;
        let row = self.grid.rows.get(r)?;
        let range = (*row.values.get(i)?)?;
        let (w, h) = (self.grid.columns as usize, row.height as usize);
        let counts = self.fold.counts(k);
        let lit = |y: usize| {
            counts
                .get(y * w..(y + 1) * w)
                .is_some_and(|c| c.iter().any(|&n| n > 0))
        };
        let top = (0..h).find(|&y| lit(y))?;
        let bottom = (0..h).rev().find(|&y| lit(y))?;
        let at = |edge: usize| range.hi - edge as f64 / h as f64 * (range.hi - range.lo);
        Some([at(bottom + 1), at(top)])
    }

    /// The grid's width and height in device px: its columns, and to the bottom of its lowest row.
    pub fn size(&self) -> (u32, u32) {
        let height = (self.grid.rows.iter())
            .map(|r| r.top.saturating_add(r.height))
            .max()
            .unwrap_or(0);
        (self.grid.columns, height)
    }

    /// The counts shaded, RGBA a pixel row by row, `size` big: each trace in its colour at the
    /// share's shade (`persistence::shade`), cut by its dash, each over the traces before it.
    pub fn image(&self) -> Vec<u8> {
        let (w, h) = self.size();
        let (w, h) = (w as usize, h as usize);
        let mut out = vec![0u8; w * h * 4];
        for (k, t) in self.table.traces().iter().enumerate() {
            let (Some(row), Some(look)) = (self.grid.rows.get(self.row_of[k].0), self.looks.get(k))
            else {
                continue;
            };
            let counts = self.fold.counts(k);
            let folded = self.fold.folded(t.anchor());
            let kept = kept_columns(w, look.dash.as_deref());
            for (j, line) in counts.chunks(w.max(1)).enumerate() {
                let y = row.top as usize + j;
                if y >= h {
                    break;
                }
                for (x, &count) in line.iter().enumerate() {
                    let a = shade(count, folded);
                    if a == 0 || !kept[x] {
                        continue;
                    }
                    over(&mut out[(y * w + x) * 4..][..4], look.rgb, a);
                }
            }
        }
        out
    }

    /// Takes the traces' looks on another face, with no refold.
    pub fn set_looks(&mut self, looks: &str) -> Result<(), String> {
        self.looks = serde_json::from_str(looks).map_err(|e| format!("the colours: {e}"))?;
        Ok(())
    }

    /// Each trace's count at device pixel (`x`, `y`) of the grid, and its anchor's occurrences
    /// folded, as JSON: `[{trace, count, folded}]`.
    pub fn count_at(&self, x: u32, y: u32) -> Json {
        let at = self.fold.at(x, y);
        Json::from(
            (at.into_iter())
                .map(|(k, count)| {
                    let a = self.table.traces()[k].anchor();
                    json!({"trace": k, "count": count, "folded": self.fold.folded(a)})
                })
                .collect::<Vec<_>>(),
        )
    }

    /// The byte ranges the fold's next stretch reads that the file doesn't hold, for the worker to
    /// fetch ahead, as `Session::plan` gives a window's: `ready` false while it needs index pages
    /// first. It plans the stretch of the region whose blocks come to about `PLAN_BYTES`, at the
    /// first call and again once a step has had to read synchronously past it.
    pub fn plan(&mut self) -> Result<Json, String> {
        let ready = |ranges: Vec<[u64; 2]>| json!({"ready": true, "ranges": ranges});
        let Some(span) = self.span.clone() else {
            return Ok(ready(vec![]));
        };
        let around = self.table.around();
        let end = span.end.saturating_add(around.end).min(self.rec.length());
        let (sync, _) = self.held.fetched();
        let start = span.start.saturating_add(around.start).max(0);
        let first = self.planned <= start;
        if self.planned >= end || (!first && sync == self.sync_seen) {
            return Ok(ready(vec![]));
        }
        self.held.planning();
        let stretch = self.stretch(self.planned, end);
        let missed = self.held.planned();
        match stretch {
            Ok((to, ranges)) => {
                self.planned = to;
                self.sync_seen = sync;
                Ok(ready(self.joined(ranges)))
            }
            Err(_) if !missed.is_empty() => {
                Ok(json!({"ready": false, "ranges": self.joined(missed)}))
            }
            Err(why) => Err(why),
        }
    }

    /// The stretch from `from` towards `end` whose blocks, on the channels the fold reads, the
    /// file doesn't hold come to between half and twice `PLAN_BYTES`, or the rest where less: where
    /// it ends, and those blocks.
    fn stretch(&self, from: i64, end: i64) -> Result<(i64, Vec<(u64, u32)>), String> {
        let channels = self.channels();
        let mut width = ((end - from) / 4096).max(1);
        for _ in 0..64 {
            let to = from.saturating_add(width).min(end);
            let mut ranges = vec![];
            for &c in &channels {
                ranges.extend((self.rec.block_ranges(c, from, to)).map_err(|e| e.to_string())?);
            }
            let bytes: u64 = (ranges.iter())
                .filter(|&&(o, l)| !self.held.holds(o, u64::from(l)))
                .map(|&(_, l)| u64::from(l))
                .sum();
            if bytes > 2 * PLAN_BYTES && width > 1 {
                width /= 2;
            } else if bytes < PLAN_BYTES / 2 && to < end {
                width = width.saturating_mul(2);
            } else {
                return Ok((to, ranges));
            }
        }
        Ok((from.saturating_add(width).min(end), vec![]))
    }

    /// The stored channels the fold reads: each edge anchor's, and each trace's, a derived trace's
    /// operands in its place, a channel this version can't read left out.
    fn channels(&self) -> Vec<usize> {
        let infos = self.rec.channels();
        let mut out: Vec<usize> = vec![];
        let edges = self.table.anchors().iter().filter_map(|a| match a {
            Anchor::Edge { channel, .. } => Some(*channel),
            _ => None,
        });
        let traces = self.table.traces().iter().map(|t| t.channel());
        for c in edges.chain(traces) {
            match infos.get(c).map(|i| &i.kind) {
                Some(ChannelKind::Derived { operands: (a, b) }) => out.extend([*a, *b]),
                Some(ChannelKind::Digital | ChannelKind::Analog) => out.push(c),
                _ => {}
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// `ranges` not held yet, in file order, those that touch or overlap as one.
    fn joined(&self, mut ranges: Vec<(u64, u32)>) -> Vec<[u64; 2]> {
        ranges.sort_unstable();
        let mut out: Vec<[u64; 2]> = vec![];
        for (o, l) in ranges {
            let l = u64::from(l);
            if self.held.holds(o, l) {
                continue;
            }
            match out.last_mut() {
                Some([a, n]) if *a + *n >= o => *n = (*n).max(o + l - *a),
                _ => out.push([o, l]),
            }
        }
        out
    }
}

/// Which of `columns` a dash, dash and gap lengths in device px from the left, draws: a column
/// where its middle falls in a dash. Every column where there's none.
fn kept_columns(columns: usize, dash: Option<&[f64]>) -> Vec<bool> {
    let Some(pattern) = dash else {
        return vec![true; columns];
    };
    let runs = overlay::dash_runs(0.0, columns as f64, pattern, std::iter::empty());
    (0..columns)
        .map(|x| {
            let mid = x as f64 + 0.5;
            runs.iter().any(|&(a, b)| a <= mid && mid < b)
        })
        .collect()
}

/// `rgb` at opacity `a` of 255 over the RGBA pixel `px`, which is not premultiplied.
fn over(px: &mut [u8], rgb: [u8; 3], a: u8) {
    let sa = f32::from(a) / 255.0;
    let da = f32::from(px[3]) / 255.0;
    let oa = sa + da * (1.0 - sa);
    for c in 0..3 {
        let v = (f32::from(rgb[c]) * sa + f32::from(px[c]) * da * (1.0 - sa)) / oa;
        px[c] = v.round().clamp(0.0, 255.0) as u8;
    }
    px[3] = (oa * 255.0).round().clamp(0.0, 255.0) as u8;
}

/// What the walk found, as the fold takes it: each kind's starts under its anchor's place, and each
/// stretch driven on the channel as a decoded item's paint.
fn given_of(w: Walked, looked: &[Looked]) -> Given {
    let mut given = Given::default();
    given.occurrences = (w.starts.into_iter())
        .filter_map(|(i, starts)| Some((looked.get(i)?.0, starts)))
        .collect();
    given.paint = (w.paint.into_iter())
        .map(|(analysis, span, role)| PaintSpan {
            span,
            role,
            from: PaintFrom::Decoded { analysis },
        })
        .collect();
    (given.through, given.done) = (w.through, w.done);
    given
}
