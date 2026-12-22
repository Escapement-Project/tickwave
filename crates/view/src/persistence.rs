//! Persistence views (ANNOTATIONS.md, "Persistence"): a sidecar's `[[persistence]]` tables with
//! their channels by index, the rows a view lays a table out in, the fold that counts the
//! occurrences passing through each pixel, the role painting a paint filter's channel at an
//! occurrence's tick, a pixel's shade by the share of occurrences that passed through it, the
//! pixel ratio a fold's grid takes, and the words of the key, the pointer readout and the readout
//! under the plot. `paint_at`, `shade`, the pixel ratio, the words and small folds are held to
//! `testdata/view/persistence.json`, whose words and pixel ratio the web's
//! `web/src/persistence.ts` reads too.
//!
//! A table comes from the recording's sidecar, through `Recording::persistences`, and has no
//! public constructor: a host chooses among the tables the recording declares. A host folds one
//! with `Fold`, giving it what the recording doesn't hold (`Given`) as `Fold::needs` asks.

use std::ops::Range;

pub use escapement_tickwave_format::annotations::persistence::{Edge, SpanOf};
use escapement_tickwave_format::annotations::{self, Colour, OverlayScale};
use escapement_tickwave_format::model::Ratio;

use crate::ChannelInfo;
use crate::probe::percent;
use crate::readouts::{format_interval, grouped};
use crate::recording::{Error, Recording};
use crate::scale::ValueRange;

mod fold;

pub use fold::{Budget, Fold, annotation_given, named_span};

/// The opacity of a pixel one occurrence of many passed through, so it still shows.
const FLOOR: f64 = 0.2;

/// What an occurrence is, its channel by index.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Anchor {
    /// Each edge of a digital channel that `edge` takes.
    Edge { channel: usize, edge: Edge },
    /// The start of each decoded item of `kind` from the analysis whose `[[decode]]` table has the
    /// id `analysis`.
    Decoded { analysis: String, kind: String },
    /// The start of each annotation of this kind.
    Kind(String),
}

impl Anchor {
    /// The anchor as the sidecar writes it, its channel by its name among `channels`: "?" for a
    /// channel `channels` doesn't have.
    pub fn text(&self, channels: &[ChannelInfo]) -> String {
        use annotations::persistence::Anchor as Given;
        let given = match self {
            Anchor::Edge { channel, edge } => Given::Edge {
                channel: channels
                    .get(*channel)
                    .map_or("?", |c| c.name.as_str())
                    .into(),
                edge: *edge,
            },
            Anchor::Decoded { analysis, kind } => Given::Decoded {
                analysis: analysis.clone(),
                kind: kind.clone(),
            },
            Anchor::Kind(kind) => Given::Kind { kind: kind.clone() },
        };
        given.to_string()
    }

    /// `a` with its channel by index; None where `index` knows it by none.
    fn declared(
        a: &annotations::persistence::Anchor,
        index: &impl Fn(&str) -> Option<usize>,
    ) -> Option<Self> {
        use annotations::persistence::Anchor as Given;
        Some(match a {
            Given::Edge { channel, edge } => Anchor::Edge {
                channel: index(channel)?,
                edge: *edge,
            },
            Given::Decoded { analysis, kind } => Anchor::Decoded {
                analysis: analysis.clone(),
                kind: kind.clone(),
            },
            Given::Kind { kind } => Anchor::Kind(kind.clone()),
            _ => return None,
        })
    }
}

/// One channel a table folds, and how it looks.
#[derive(Clone, Debug, PartialEq)]
pub struct Trace {
    channel: usize,
    series: Option<String>,
    colour: Option<Colour>,
    dash: Option<Vec<f64>>,
    anchor: usize,
    /// Whether its channel is digital, which places it in a row of its own.
    digital: bool,
    /// Whether this version can't read its channel, which gives it no row.
    unavailable: bool,
}

impl Trace {
    /// The channel, by its index in `Recording::channels`.
    pub fn channel(&self) -> usize {
        self.channel
    }

    /// The page's series it takes its colour from, `--series-<name>`.
    pub fn series(&self) -> Option<&str> {
        self.series.as_deref()
    }

    /// Its own colour, under the series'.
    pub fn colour(&self) -> Option<&Colour> {
        self.colour.as_ref()
    }

    /// (dash, gap) pairs in line widths, as the sidecar gives them.
    pub fn dash(&self) -> Option<&[f64]> {
        self.dash.as_deref()
    }

    /// Its anchor, by its place in `Persistence::anchors`.
    pub fn anchor(&self) -> usize {
        self.anchor
    }
}

/// A `[[persistence]]` table, its channels by index.
#[derive(Clone, Debug, PartialEq)]
pub struct Persistence {
    id: String,
    label: Option<String>,
    around: Range<i64>,
    span: Option<SpanOf>,
    paint: Option<(usize, String)>,
    scale: Option<OverlayScale>,
    traces: Vec<Trace>,
    anchors: Vec<Anchor>,
}

impl Persistence {
    /// What a page names it by.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The view's name; its traces' channel names, joined by " / ", where None.
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    /// The window around each occurrence, in ticks from it: it holds 0.
    pub fn around(&self) -> Range<i64> {
        self.around.clone()
    }

    /// Where the occurrences are taken from; None: the whole recording.
    pub fn span(&self) -> Option<&SpanOf> {
        self.span.as_ref()
    }

    /// The paint filter: the channel, by index, and the role an occurrence's tick is painted.
    pub fn paint(&self) -> Option<(usize, &str)> {
        self.paint.as_ref().map(|(c, role)| (*c, role.as_str()))
    }

    /// Whether its analog and derived traces share one value scale or each take their own; None
    /// where fewer than two are analog or derived.
    pub fn scale(&self) -> Option<OverlayScale> {
        self.scale
    }

    /// In the table's order, the order they draw in.
    pub fn traces(&self) -> &[Trace] {
        &self.traces
    }

    /// The table's anchor first, then each trace's own that differs from it, each once: what a
    /// fold's counts and the key count by.
    pub fn anchors(&self) -> &[Anchor] {
        &self.anchors
    }

    /// Whether a host folds it only with the decoders bound: an anchor of decoded items, a paint
    /// filter where `rec`'s sidecar has analyses that may drive it, or a span `@<id>` that names an
    /// alias of a decoded item, as an id no annotation of the sidecar has does (`named_span`).
    pub fn decodes(&self, rec: &Recording) -> Result<bool, Error> {
        let decoded = (self.anchors.iter()).any(|a| matches!(a, Anchor::Decoded { .. }));
        let analyses = rec.analyses().is_ok_and(|(a, _)| !a.is_empty());
        let alias = match &self.span {
            Some(SpanOf::Annotation { id }) => named_span(rec, id)?.is_none(),
            _ => false,
        };
        Ok(decoded || (analyses && self.paint.is_some()) || alias)
    }

    /// `p` with its channels by index, `digital` saying which are digital and `unavailable` which
    /// this version can't read; None where `index` knows one of them by no index, which for a
    /// table the sidecar's check passed is none.
    pub(crate) fn declared(
        p: &annotations::Persistence,
        index: impl Fn(&str) -> Option<usize>,
        digital: impl Fn(usize) -> bool,
        unavailable: impl Fn(usize) -> bool,
    ) -> Option<Self> {
        let mut anchors = vec![Anchor::declared(&p.anchor, &index)?];
        let mut traces = Vec::with_capacity(p.traces.len());
        for t in &p.traces {
            let anchor = match &t.anchor {
                None => 0,
                Some(a) => {
                    let a = Anchor::declared(a, &index)?;
                    match anchors.iter().position(|b| *b == a) {
                        Some(k) => k,
                        None => {
                            anchors.push(a);
                            anchors.len() - 1
                        }
                    }
                }
            };
            let channel = index(&t.channel)?;
            traces.push(Trace {
                channel,
                series: t.series.clone(),
                colour: t.colour.clone(),
                dash: t.dash.clone(),
                anchor,
                digital: digital(channel),
                unavailable: unavailable(channel),
            });
        }
        let paint = match &p.paint {
            None => None,
            Some(f) => Some((index(&f.channel)?, f.role.clone())),
        };
        Some(Self {
            id: p.id.clone(),
            label: p.label.clone(),
            around: p.around.0..p.around.1,
            span: p.span.clone(),
            paint,
            scale: p.scale,
            traces,
            anchors,
        })
    }
}

/// A row a persistence view lays out.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Row {
    /// A digital trace in a row of its own, by its place in `Persistence::traces`.
    Digital { trace: usize },
    /// The analog and derived traces, in one row, by their places.
    Analog { traces: Vec<usize> },
}

/// The rows a view lays out for `p`, `digital` saying which channels are digital and
/// `unavailable` which this version can't read: each digital trace a row of its own, in the
/// table's order, and every other trace in one row at the place of the first of them, as an
/// overlay's row takes its place. A trace on a channel this version can't read draws nothing and
/// takes no row, nor a place in the analog row, which isn't laid out where it would hold none.
pub fn rows(
    p: &Persistence,
    digital: impl Fn(usize) -> bool,
    unavailable: impl Fn(usize) -> bool,
) -> Vec<Row> {
    let mut out = Vec::new();
    let mut analog: Option<usize> = None;
    for (k, t) in p.traces.iter().enumerate() {
        if unavailable(t.channel) {
            continue;
        }
        if digital(t.channel) {
            out.push(Row::Digital { trace: k });
            continue;
        }
        match analog {
            Some(at) => {
                if let Row::Analog { traces } = &mut out[at] {
                    traces.push(k);
                }
            }
            None => {
                analog = Some(out.len());
                out.push(Row::Analog { traces: vec![k] });
            }
        }
    }
    out
}

/// Each trace's place among the looks of its row, by its place in `p`'s traces, which its dash and
/// colour fall back on as an overlaid trace's do: 0 for a digital trace, alone in its row, and for
/// any other its place among the traces that aren't digital, those on channels this version can't
/// read included, so a trace keeps its look whether or not one before it can be read.
pub fn places(p: &Persistence, digital: impl Fn(usize) -> bool) -> Vec<usize> {
    let mut next = 0;
    (p.traces.iter())
        .map(|t| match digital(t.channel) {
            true => 0,
            false => {
                next += 1;
                next - 1
            }
        })
        .collect()
}

/// A stretch of paint on a paint filter's channel, and whom it comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaintSpan {
    /// Ticks, half-open.
    pub span: Range<i64>,
    pub role: String,
    pub from: PaintFrom,
}

/// Whom a paint span comes from, in the order they rank: an annotation's paint over a decoded
/// item's, and within each the later over the earlier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub enum PaintFrom {
    /// A decoded item's, `analysis` its analysis's place in the order the decode holds them
    /// (present's `Running::painted`): its `[[decode]]` table's, each after those it reads.
    Decoded { analysis: usize },
    /// An annotation's, `arrival` its place in sidecar order (`Paint::arrival`).
    Sidecar { arrival: u64 },
}

/// The role painting a paint filter's channel at `tick`, of `paint` the spans on it: the latest
/// annotation in sidecar order that paints the tick, else the later analysis's paint that does,
/// as both viewers draw a row's paint. Of two spans that rank alike, the later in `paint` wins.
pub fn paint_at(paint: &[PaintSpan], tick: i64) -> Option<&str> {
    (paint.iter())
        .filter(|p| p.span.contains(&tick))
        .max_by_key(|p| p.from)
        .map(|p| p.role.as_str())
}

/// Where a plot from `left` to `right`, in CSS px, showing ticks `start` to `end` from the anchor,
/// draws the anchor's rule across its rows: the middle of the pixel tick 0 falls in, so a line one
/// pixel wide is crisp, rounding as a page's `Math.round` does. None where that pixel is off the
/// plot, or the window holds no time. The web's plot draws it there too
/// (`web/src/persistence.ts`, held to the same rows of `testdata/view/persistence.json`).
pub fn anchor_rule(start: f64, end: f64, left: f64, right: f64) -> Option<f64> {
    if end.partial_cmp(&start) != Some(std::cmp::Ordering::Greater) {
        return None;
    }
    let at = left + ((0.0 - start) / (end - start)) * (right - left);
    // Ties go up, as `Math.round`'s do: `at - floor` is exact.
    let floor = at.floor();
    let x = if at - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    } + 0.5;
    (left <= x && x <= right).then_some(x)
}

/// The opacity of a pixel that `count` of `folded` occurrences passed through, 0 to 255: none
/// where none did, and otherwise on the log of its share from 1/`folded` to all of them, `FLOOR`
/// to 1. As `folded` grows the picture settles rather than darkening. A count past `folded`
/// shades as all of them.
pub fn shade(count: u32, folded: u64) -> u8 {
    if count == 0 || folded == 0 {
        return 0;
    }
    let level = match folded {
        1 => 1.0,
        n => f64::from(count).ln() / (n as f64).ln(),
    };
    ((FLOOR + (1.0 - FLOOR) * level) * 255.0)
        .round()
        .clamp(0.0, 255.0) as u8
}

/// A trace's pixels shaded, into `out`: `shade` of each of its `counts` of `folded` occurrences,
/// rows of `columns`, and 0 in each column its `dash` leaves out (`overlay::dash_columns`, dash
/// and gap lengths in the grid's pixels; none, or one that isn't a dash, leaves out none). Render,
/// the decode worker and egui shade a fold's counts with it.
pub fn shades(counts: &[u32], folded: u64, columns: usize, dash: &[f64], out: &mut Vec<u8>) {
    out.clear();
    out.extend(counts.iter().map(|&c| shade(c, folded)));
    if dash.is_empty() {
        return;
    }
    let kept = crate::overlay::dash_columns(columns, dash);
    for row in out.chunks_mut(columns.max(1)) {
        for (a, &keep) in row.iter_mut().zip(&kept) {
            if !keep {
                *a = 0;
            }
        }
    }
}

/// The key's words: `folded` occurrences folded of `total` where it is known, whether the fold is
/// `complete`, and whether the table gives a span, which the words for none name.
pub fn key_words(folded: u64, total: Option<u64>, complete: bool, spanned: bool) -> String {
    if folded == 0 && (complete || total == Some(0)) {
        return match spanned {
            true => "no occurrence in its span".into(),
            false => "no occurrence in the recording".into(),
        };
    }
    match (complete, total) {
        (true, _) => format!("share of {}", occurrences(folded)),
        (false, Some(total)) => {
            format!("share of {} so far, of {}", grouped(folded), grouped(total))
        }
        (false, None) => format!("share of {} so far", grouped(folded)),
    }
}

/// The key's words for an anchor on a channel this version can't read, `name` as the view shows
/// it: it can have no occurrence.
pub fn unreadable_words(name: &str) -> String {
    format!("no occurrence: {name} is unavailable to this version")
}

/// The key's line for a trace on a channel this version can't read, `name` as the view shows it,
/// which draws nothing.
pub fn unavailable_words(name: &str) -> String {
    format!("{name} unavailable to this version")
}

/// `n` occurrences, grouped in threes, one in the singular.
fn occurrences(n: u64) -> String {
    match n {
        1 => "1 occurrence".into(),
        n => format!("{} occurrences", grouped(n)),
    }
}

/// The pointer readout's words for one trace: `from_anchor` ticks from the anchor at the source's
/// resolution, `step` the recording's ticks one of the source's spans (as
/// `readouts::format_interval` takes it), and `count` of `folded` occurrences passing through the
/// pixel.
pub fn reading_words(
    from_anchor: i64,
    timebase: Ratio,
    step: Ratio,
    count: u32,
    folded: u64,
) -> String {
    let at = from_the_anchor(from_anchor, timebase, step);
    let of = format!("{} of {}", grouped(count.into()), occurrences(folded));
    match folded {
        0 => format!("{at} \u{b7} {of}"),
        n => format!("{at} \u{b7} {of}, {}", percent(f64::from(count) / n as f64)),
    }
}

/// `ticks` from the anchor at the source's resolution, as `reading_words` takes them: a plus sign
/// after the anchor, and the minus sign `format_interval` gives a time before it.
fn from_the_anchor(ticks: i64, timebase: Ratio, step: Ratio) -> String {
    let sign = if ticks > 0 { "+" } else { "" };
    format!(
        "{sign}{} from the anchor",
        format_interval(ticks, timebase, step)
    )
}

/// The readout under a persistence view's plot, a line each: cursors `a` and `b` from the anchor,
/// and B − A where both are placed; and the selection's start and end from the anchor, either
/// way round, and its duration. Each line names its figures, each with its words. Ticks, at the
/// source's resolution as `reading_words` takes them.
pub fn readout_words(
    a: Option<i64>,
    b: Option<i64>,
    selection: Option<(i64, i64)>,
    timebase: Ratio,
    step: Ratio,
) -> Vec<Vec<(&'static str, String)>> {
    let mut out = Vec::new();
    if let Some(a) = a {
        let mut line = vec![("A", from_the_anchor(a, timebase, step))];
        if let Some(b) = b {
            line.push(("B", from_the_anchor(b, timebase, step)));
            let apart = format_interval(b.saturating_sub(a), timebase, step);
            line.push(("B \u{2212} A", apart));
        }
        out.push(line);
    }
    if let Some((x, y)) = selection {
        let (start, end) = (x.min(y), x.max(y));
        out.push(vec![
            ("start", from_the_anchor(start, timebase, step)),
            ("end", from_the_anchor(end, timebase, step)),
            (
                "duration",
                format_interval(end.saturating_sub(start), timebase, step),
            ),
        ]);
    }
    out
}

/// The most pixels a fold counts, over all its traces' rows: 64 MiB of counts.
pub const PIXELS_AT_MOST: u64 = 1 << 24;

/// The pixels a host's step of a fold draws at most (`Budget::pixels`), so a step stays within a
/// frame's work wherever the host steps it.
pub const STEP_PIXELS: u64 = 1 << 15;

/// The pixel ratio a fold's grid takes: `dpr`, the device's, where the grid holds no more than
/// `most` pixels at it, `pixels` counting them at a ratio; else the largest ratio under that, down
/// to 1. At 1 a grid past it is `Fold::new`'s to refuse. The web's `foldRatio` takes it the same
/// way, to the same rows of `testdata/view/persistence.json`.
pub fn fold_ratio(dpr: f64, pixels: impl Fn(f64) -> u64, most: u64) -> f64 {
    if dpr <= 1.0 || pixels(dpr) <= most {
        return dpr;
    }
    if pixels(1.0) > most {
        return 1.0;
    }
    let (mut under, mut over) = (1.0, dpr);
    for _ in 0..32 {
        let mid = (under + over) / 2.0;
        if pixels(mid) <= most {
            under = mid;
        } else {
            over = mid;
        }
    }
    under
}

/// What a fold counts into: the window shown, in ticks from the occurrence, its columns, and
/// each row's place, `rows`'s rows for the table in their order.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Grid {
    pub window: Range<i64>,
    pub columns: u32,
    pub rows: Vec<RowGrid>,
}

impl Grid {
    pub fn new(window: Range<i64>, columns: u32, rows: Vec<RowGrid>) -> Self {
        Self {
            window,
            columns,
            rows,
        }
    }
}

/// A row's place in a grid, in pixel rows from its top. A digital row's high rail is its top
/// pixel row and its low rail its bottom one. An analog row gives each of its traces' value
/// range, in the row's order: the range's high at the top pixel row's top edge, its low at the
/// bottom one's bottom edge.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct RowGrid {
    pub top: u32,
    pub height: u32,
    pub values: Vec<Option<ValueRange>>,
}

impl RowGrid {
    pub fn new(top: u32, height: u32, values: Vec<Option<ValueRange>>) -> Self {
        Self {
            top,
            height,
            values,
        }
    }
}

/// What a host gives a fold beyond the recording. A host builds one with `default` and sets its
/// fields.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Given {
    /// The span, where the table's `@<id>` names it, once resolved.
    pub span: Option<Range<i64>>,
    /// For each host-given anchor, by its place in `Persistence::anchors`, occurrences in
    /// ascending ticks, after any given before.
    pub occurrences: Vec<(usize, Vec<i64>)>,
    /// The paint on the paint filter's channel.
    pub paint: Vec<PaintSpan>,
    /// Every tick before this is given whole: occurrences and paint alike.
    pub through: i64,
    /// Nothing more is coming.
    pub done: bool,
}

/// What a host still owes a fold.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Needs {
    /// The id a table's `@<id>` span names, until the span is given.
    pub span: Option<String>,
    /// The host-given anchors, by place, whose occurrences aren't all given.
    pub anchors: Vec<usize>,
    /// The paint on the paint filter's channel, until it is all given.
    pub paint: bool,
    /// Whether an anchor it owes is a decoded item's.
    pub decoded: bool,
}

/// What a step of a fold did, and whether to step again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Progress {
    /// It went on and folded this many occurrences: step again. `Folded(0)` too is going on: the
    /// step spent its work on occurrences its span or paint filter leaves out, or on reading
    /// towards the next. It is never the end, which is `Complete`.
    Folded(u64),
    /// It folded none and can't go on until its host gives what it owes (`Fold::needs`): step
    /// again after a give.
    Waiting,
    /// Nothing more will fold: every occurrence is in, or an anchor with more stopped at the most
    /// it folds (`Fold::complete` tells them apart). Step no more.
    Complete,
}

/// The key's words while a fold waits on what its host `needs`: the decode's, `decode` the
/// decode's own words where the host has them, else the annotations'. None where it needs
/// nothing.
pub fn waiting_words(needs: &Needs, decode: Option<&str>) -> Option<String> {
    if *needs == Needs::default() {
        return None;
    }
    Some(match (decode, needs.decoded) {
        (Some(words), _) => format!("waiting for the decode: {words}"),
        (None, true) => "waiting for the decode".into(),
        (None, false) => "reading the annotations".into(),
    })
}

/// Why a fold refuses while its view shows a channel moved or trimmed, as a shaped capture does: it
/// reads the recording as converted.
pub const SHAPED: &str =
    "it folds the capture as converted: Save the capture to fold its channels moved or trimmed";

/// Why a fold refuses a table that needs decoded items or paint where its view's decode didn't
/// bind, or it has none.
pub const NO_DECODE: &str = "it needs the decoders, and the view's decode didn't bind";

/// Why decoded anchor `analysis/kind` can't fold: no analysis of that name binds. Each host that
/// binds the decoders says it in these words.
pub fn unbound_analysis_words(analysis: &str, kind: &str) -> String {
    let anchor = format!("{analysis}/{kind}");
    format!("anchor {anchor:?}: no analysis {analysis:?} binds")
}

/// Why decoded anchor `analysis/kind` can't fold: its analysis's decoder, `decoder`, declares no
/// such kind. `annotations check --decode` says it in these words too.
pub fn undeclared_kind_words(analysis: &str, kind: &str, decoder: &str) -> String {
    let anchor = format!("{analysis}/{kind}");
    format!("anchor {anchor:?}: decoder {decoder} declares no kind {kind:?}")
}

/// Why a paint filter's `role` can't fold: neither the sidecar nor a bound decoder declares it.
/// `annotations check --decode` says it in these words too.
pub fn undeclared_role_words(role: &str) -> String {
    format!(
        "paint: no role {role:?}: neither the sidecar nor a decoder of its analyses declares it"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ChannelKind;
    use annotations::persistence::Anchor as Given;

    fn channel(name: &str) -> ChannelInfo {
        ChannelInfo {
            name: name.into(),
            kind: ChannelKind::Digital,
            unit: String::new(),
            resolution: None,
            significant: None,
            unavailable: None,
        }
    }

    #[test]
    fn an_anchors_text_parses_back_to_the_anchor_it_was_read_from() {
        let channels = [channel("D"), channel("a:b"), channel("SW DIO")];
        let index = |name: &str| channels.iter().position(|c| c.name == name);
        for text in [
            "D:rise",
            "D:fall",
            "a:b:edge",
            "SW DIO:rise",
            "wire/transfer",
            "#write",
        ] {
            let given = Given::parse(text).unwrap();
            let anchor = Anchor::declared(&given, &index).unwrap();
            assert_eq!(Given::parse(&anchor.text(&channels)), Ok(given), "{text}");
        }
        let lost = Anchor::Edge {
            channel: 9,
            edge: Edge::Rise,
        };
        assert_eq!(lost.text(&channels), "?:rise");
    }

    /// Two rows of four columns of 4 occurrences: 1 of 4 is the floor, 0.2 × 255 = 51; 2 of 4
    /// half the log scale, (0.2 + 0.8 / 2) × 255 = 153; all 4, 255. A dash of one pixel and a gap
    /// of one keeps the columns whose middles, 0.5 and 2.5, fall in a dash.
    #[test]
    fn a_traces_shades_are_its_counts_shaded_and_cut_by_its_dash() {
        let counts = [1, 2, 4, 4, 0, 1, 2, 4];
        let mut out = vec![9; 3];
        shades(&counts, 4, 4, &[], &mut out);
        assert_eq!(out, [51, 153, 255, 255, 0, 51, 153, 255]);
        shades(&counts, 4, 4, &[1.0, 1.0], &mut out);
        assert_eq!(out, [51, 0, 255, 0, 0, 0, 153, 0]);
        shades(&counts, 4, 4, &[0.0, 0.0], &mut out);
        assert_eq!(out, [51, 153, 255, 255, 0, 51, 153, 255], "not a dash");
    }

    #[test]
    fn the_bind_time_words_quote_an_anchor_alike() {
        let (analysis, kind) = ("w\"i\\re", "transfer");
        let quoted = format!("anchor {:?}: ", format!("{analysis}/{kind}"));
        assert!(unbound_analysis_words(analysis, kind).starts_with(&quoted));
        assert!(undeclared_kind_words(analysis, kind, "swd").starts_with(&quoted));
    }
}
