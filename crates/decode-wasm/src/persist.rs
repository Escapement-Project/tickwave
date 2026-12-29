//! A persistence view's fold in the decode worker (ANNOTATIONS.md, "Persistence"): the view crate's
//! `persistence::Fold` over the recording's bytes as the worker holds them. The page gives what it
//! resolved from its annotations; where the table needs decoded items, the view's decode session
//! walks them and the fold takes each piece (`feed`). The counts are shaded into one image in each
//! trace's colour on the page's face, its dash cut along x, for the worker to send the page as the
//! fold grows.

use crate::bytes::Held;
use crate::session::Session;
use escapement_tickwave_present::decoding::persist::Feed;
use escapement_tickwave_present::persistence::Usual;
use escapement_tickwave_view::format::annotations;
use escapement_tickwave_view::persistence::{
    Anchor, Budget, Fold, Given, Grid, NO_DECODE, PIXELS_AT_MOST, PaintFrom, PaintSpan,
    Persistence, Progress, Row, RowGrid, SHAPED, STEP_PIXELS, SpanOf, rows, shades, waiting_words,
};
use escapement_tickwave_view::scale::ValueRange;
use escapement_tickwave_view::{Bytes, Cache, ChannelKind, Recording};
use serde::Deserialize;
use serde_json::{Value as Json, json};
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// Occurrences a call of the fold's step takes at most, between looks at the clock; it draws at
/// most about `STEP_PIXELS` too.
const BATCH: u64 = 256;
/// About the bytes a plan fetches ahead: it takes the stretch of the region whose blocks come to
/// between half and twice this.
const PLAN_BYTES: u64 = 4 << 20;
/// How many equal parts of the recording `starts` tells apart: more than a view's strip has columns.
const PARTS: i64 = 2048;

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
/// filter's channel, the roles the sidecar declares, whether the view's decode session feeds
/// the fold, and whether the view shows any channel moved or trimmed, which the fold doesn't
/// follow.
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
    #[serde(default)]
    shaped: bool,
}

/// A stretch of annotation paint, `arrival` its annotation's place in sidecar order.
#[derive(Deserialize)]
struct PaintIn {
    span: [i64; 2],
    role: String,
    arrival: u64,
}

pub struct Persist {
    held: Arc<Held>,
    rec: Recording,
    table: Persistence,
    fold: Fold,
    grid: Grid,
    /// Each trace's row in the grid, by its place in the table; None for one that takes none.
    row_of: Vec<Option<usize>>,
    looks: Vec<Look>,
    cancel: AtomicBool,
    /// What the view's decode session feeds the fold, where it has one.
    feed: Option<Feed>,
    /// Where it fed the table's own anchor, a decoded kind: a tick of each of the `PARTS`.
    starts: Vec<i64>,
    /// The span, where known: the table's ticks, what `@<id>` names once resolved, or the whole
    /// recording.
    span: Option<Range<i64>>,
    /// Why the fold can't go on, where the page's side of it says: the view's decode didn't bind,
    /// the span names nothing, or a channel shows moved or trimmed. The feed says its own (`refused`).
    refused: Option<String>,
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
        let kind = |c: usize| rec.channels().get(c).map(|i| &i.kind);
        let digital = |c| matches!(kind(c), Some(ChannelKind::Digital));
        let unavailable = |c| matches!(kind(c), Some(ChannelKind::Unavailable));
        let mut row_of = vec![None; table.traces().len()];
        for (r, row) in rows(&table, digital, unavailable).into_iter().enumerate() {
            match row {
                Row::Digital { trace } => row_of[trace] = Some(r),
                Row::Analog { traces } => traces.into_iter().for_each(|k| row_of[k] = Some(r)),
                _ => {}
            }
        }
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
            feed: None,
            starts: vec![],
            span,
            refused: None,
            planned: planned.max(0),
            sync_seen: 0,
        })
    }

    /// Takes what the page resolved (`GivenIn`). Where the decode session feeds the fold, the
    /// feed gives the rest and says when everything is in.
    pub fn give(&mut self, given: &str) -> Result<(), String> {
        let g: GivenIn = serde_json::from_str(given).map_err(|e| format!("the given: {e}"))?;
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
        let decoded = (self.table.anchors().iter()).any(|a| matches!(a, Anchor::Decoded { .. }));
        let waits = decoded || (g.decode && self.table.paint().is_some());
        if g.decode && self.feed.is_none() {
            self.feed = Some(Feed::new(&self.table, self.span.clone(), g.roles));
        }
        if !g.decode && waits {
            self.refused = Some(NO_DECODE.into());
        }
        if !g.decode
            && let Some(SpanOf::Annotation { id }) = self.table.span()
            && self.span.is_none()
        {
            self.refused = Some(format!("span names no annotation {id:?}"));
        }
        if g.shaped {
            self.refused = Some(SHAPED.into());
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
        let Some(feed) = self.feed.as_mut().filter(|_| self.refused.is_none()) else {
            return;
        };
        if let Some(given) = feed.feed(s.running_mut()) {
            let part = |t: i64| t / (self.rec.length() / PARTS).max(1);
            for &t in given
                .occurrences
                .iter()
                .filter(|o| o.0 == 0)
                .flat_map(|o| &o.1)
            {
                if self.starts.last().is_none_or(|&last| part(last) != part(t)) {
                    self.starts.push(t);
                }
            }
            self.fold.give(given);
        }
        if self.span.is_none()
            && let Some(span) = feed.span()
        {
            self.planned = (span.start + self.table.around().start).max(0);
            self.span = Some(span);
        }
    }

    /// Why the fold can't go on: the page's side's reason, else the feed's.
    fn refusal(&self) -> Option<&str> {
        (self.refused.as_deref()).or_else(|| self.feed.as_ref().and_then(Feed::refused))
    }

    /// Folds while `more` says to and the fold can go on; then where it stands, as JSON:
    /// `{folded, total, complete, waiting, failed, refused, shown, usual, starts}`, `folded` and
    /// `total` by anchor; `shown` by trace, each analog trace's least and greatest value over the
    /// window so far as [low, high] (`Fold::values`), null for a digital one or one with none yet;
    /// and of the table's own anchor where that is a decoded kind, what is usual of it, null until
    /// that is known, and where along the recording it was found.
    pub fn step(&mut self, more: &mut dyn FnMut() -> bool) -> Result<Json, String> {
        if self.refusal().is_none() {
            loop {
                let at = (self.fold)
                    .step(
                        &self.rec,
                        Budget::occurrences(BATCH).pixels(STEP_PIXELS),
                        &self.cancel,
                    )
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
        let feed = self.feed.as_ref();
        let waiting = match self.refusal() {
            Some(_) => None,
            None => waiting_words(&self.fold.needs(), feed.and_then(Feed::said)),
        };
        let complete = self.fold.complete();
        let spans = feed.map_or(&[][..], |f| f.spans());
        let decoded = matches!(self.table.anchors()[0], Anchor::Decoded { .. });
        let known = complete || spans.len() > 1 || spans.iter().any(|&(_, lasts)| lasts > 0);
        let usual = (decoded && known).then(|| Usual::of(spans, self.rec.length()));
        json!({
            "usual": usual,
            "starts": self.starts,
            "folded": anchors.clone().map(|a| self.fold.folded(a)).collect::<Vec<_>>(),
            "total": anchors.map(|a| self.fold.total(a)).collect::<Vec<_>>(),
            "complete": complete,
            "waiting": waiting,
            "failed": feed.and_then(Feed::failed),
            "refused": self.refusal(),
            "shown": (0..self.table.traces().len())
                .map(|k| self.fold.values(k).map(|v| [v.lo, v.hi]))
                .collect::<Vec<_>>(),
        })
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
    /// share's shade, cut by its dash (`persistence::shades`), each over the traces before it.
    pub fn image(&self) -> Vec<u8> {
        let (w, h) = self.size();
        let (w, h) = (w as usize, h as usize);
        let mut out = vec![0u8; w * h * 4];
        let mut alpha = Vec::new();
        for (k, t) in self.table.traces().iter().enumerate() {
            let row = self.row_of[k].and_then(|r| self.grid.rows.get(r));
            let (Some(row), Some(look)) = (row, self.looks.get(k)) else {
                continue;
            };
            let folded = self.fold.folded(t.anchor());
            let dash = look.dash.as_deref().unwrap_or_default();
            shades(self.fold.counts(k), folded, w, dash, &mut alpha);
            for (j, line) in alpha.chunks(w.max(1)).enumerate() {
                let y = row.top as usize + j;
                if y >= h {
                    break;
                }
                for (x, &a) in line.iter().enumerate() {
                    if a > 0 {
                        over(&mut out[(y * w + x) * 4..][..4], look.rgb, a);
                    }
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
