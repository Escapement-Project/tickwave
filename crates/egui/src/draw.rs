//! The shapes a graph draws each frame, from the latest answer mapped to the window on screen.

use std::ops::Range;

use egui::epaint::{CircleShape, PathShape, Tessellator};
use egui::{Align2, Color32, Mesh, Pos2, Rangef, Rect, Shape, Stroke, Ui, pos2};
use escapement_tickwave_view::axis::time_axis;
use escapement_tickwave_view::columns::{
    DigitalColumns, Grid, State, line_fit, line_runs, line_values,
};
use escapement_tickwave_view::format::annotations::Role;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::overlay::{self, Overlay};
use escapement_tickwave_view::readouts::format_marks;
use escapement_tickwave_view::roles::{self, Dash, Driven, LookColour, Stretch};
use escapement_tickwave_view::scale::{Marks, ValueRange, mark_places};
use escapement_tickwave_view::shade::{self, Look};
use escapement_tickwave_view::{AnalogColumns, ChannelKind, Cut, Drawn, Paint, Point, StripAnswer};

use crate::layout::{KEY_GAP, Layout, Overlaid, Shifts, View, row_label, shown_name};
use crate::notes::{CitedMarker, Drawing};
use crate::palette::{PROVISIONAL_DASH, Palette};
use crate::rows::Row;
use crate::viewer::{Facts, Held};

/// A lane's high level sits this far under its top, and its low level this far over its foot.
const LANE_PAD: f32 = 3.0;
const LANE_FOOT: f32 = 7.0;

/// The heights of a lane's high and low levels in `rect`: what its lines are drawn at, and what a
/// pulse's marks sit inside.
pub(crate) fn lane_levels(rect: Rect) -> (f32, f32) {
    (rect.top() + LANE_PAD, rect.bottom() - LANE_FOOT)
}
const DOT_RADIUS: f32 = 2.5;
/// Single samples get a dot each once they stand this many points apart.
const DOT_SPACING: f32 = 6.0;
pub(crate) const AXIS_GAP: f64 = 16.0;
/// What the row of a channel this version can't read says, as the web view's `UNAVAILABLE`.
pub(crate) const UNAVAILABLE: &str = "unavailable to this version";
/// A key's entry: its line this long, then this far to its label, and entries this far apart.
const SWATCH: f32 = 18.0;
const SWATCH_GAP: f32 = 5.0;
const ROLE_GAP: f32 = 12.0;
/// The opacity of the surface over the part of a channel a trim leaves out, as the web view's.
const FADE: f32 = 0.7;
/// A pulse's span marks: how far inside the lane's levels, as the web's sit, and their heads'
/// length.
const MARK_OFF: f32 = 3.0;
const ARROW: f32 = 5.0;
/// The probe's spot's radius, a bar's width and its least half height.
pub(crate) const SPOT: f32 = 3.0;

/// One column of a trace, or the part of one, in ticks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Piece {
    pub from: f64,
    pub to: f64,
    pub min: f64,
    pub max: f64,
    /// The trace comes into it from the piece before.
    pub joined: bool,
    pub pale: bool,
}

struct Columns<'a> {
    grid: &'a Grid,
    columns: &'a AnalogColumns,
    lost: &'a [Range<i64>],
    /// The strip's: the parts outside `around` of the columns it cuts, read again.
    cut: &'a [Cut],
}

/// The trace as the latest answer holds it: columns or single samples over `around`, and past
/// `around` the strip's columns over the extent.
pub(crate) struct Trace<'a> {
    around: Range<i64>,
    held: Columns<'a>,
    samples: Option<&'a [Point]>,
    strip: Option<Columns<'a>>,
}

impl<'a> Trace<'a> {
    /// Channel `channel` in `held`, where it was asked for as an analog trace.
    pub fn of(held: &'a Held, channel: usize) -> Option<Self> {
        let answer = &held.answer;
        let at = held.request.channels.iter().position(|&c| c == channel)?;
        let Drawn::Analog {
            columns,
            samples,
            lost,
            ..
        } = answer.channels.get(at)?
        else {
            return None;
        };
        let strip = match (held.request.strip, &answer.strip) {
            (Some((c, _)), Some(s)) if c == channel => match &s.channel {
                Drawn::Analog { columns, lost, .. } => Some(Columns {
                    grid: &s.grid,
                    columns,
                    lost,
                    cut: &s.cut,
                }),
                _ => None,
            },
            _ => None,
        };
        Some(Self {
            around: answer.around.clone(),
            held: Columns {
                grid: &answer.grid,
                columns,
                lost,
                cut: &[],
            },
            samples: samples.as_deref(),
            strip,
        })
    }

    /// The trace's columns over `w`, in order: the strip's before `around`, the answer's in it
    /// (none where it holds single samples), the strip's after it.
    pub fn pieces(&self, w: &Range<i64>) -> Vec<Piece> {
        let mut out = Vec::new();
        let a = &self.around;
        if let Some(s) = &self.strip {
            part(s, w.start, w.end.min(a.start), true, &mut out);
        }
        if self.samples.is_none() {
            part(
                &self.held,
                w.start.max(a.start),
                w.end.min(a.end),
                false,
                &mut out,
            );
        }
        if let Some(s) = &self.strip {
            part(s, w.start.max(a.end), w.end, true, &mut out);
        }
        out
    }

    /// The least and greatest value the trace shows over the window: what its line through its
    /// samples draws there (`columns::line_fit`), or the columns any of its ticks fall in.
    pub fn fit(&self, view: &View) -> Option<(f64, f64)> {
        let w = &view.window;
        let mut fit: Option<(f64, f64)> = None;
        let mut widen = |lo: f64, hi: f64| {
            fit = Some(fit.map_or((lo, hi), |(a, b)| (a.min(lo), b.max(hi))));
        };
        let points =
            (self.samples.unwrap_or_default().iter()).map(|p| (p.tick as f64, p.value, p.joined));
        if let Some((lo, hi)) = line_fit(points, w.start as f64, w.end as f64) {
            widen(lo, hi);
        }
        for p in self.pieces(w) {
            widen(p.min, p.max);
        }
        fit
    }

    /// The value ranges the trace draws over `w`: its line's through its samples
    /// (`columns::line_values`), or each column, with its join to the one before.
    pub fn ranges(&self, w: &Range<i64>) -> Vec<(f64, f64)> {
        let points: Vec<(f64, f64, bool)> = (self.samples.unwrap_or_default().iter())
            .map(|p| (p.tick as f64, p.value, p.joined))
            .collect();
        let mut out = line_values(&points, w.start as f64, w.end as f64);
        let mut before: Option<Piece> = None;
        for p in self.pieces(w) {
            let (mut lo, mut hi) = (p.min, p.max);
            if let Some(b) = before.filter(|_| p.joined) {
                (lo, hi) = (lo.min(b.max), hi.max(b.min));
            }
            out.push((lo, hi));
            before = Some(p);
        }
        out
    }

    /// The lost spans over `w`: the answer's in `around`, the strip's past it.
    fn lost(&self, w: &Range<i64>) -> Vec<Range<i64>> {
        let a = &self.around;
        let clip = |r: &Range<i64>, from: i64, to: i64| r.start.max(from)..r.end.min(to);
        let mut out = Vec::new();
        let mut take = |spans: &[Range<i64>], from: i64, to: i64| {
            out.extend(
                spans
                    .iter()
                    .map(|r| clip(r, from, to))
                    .filter(|r| r.end > r.start),
            );
        };
        if let Some(s) = &self.strip {
            take(s.lost, w.start, w.end.min(a.start));
        }
        take(self.held.lost, w.start.max(a.start), w.end.min(a.end));
        if let Some(s) = &self.strip {
            take(s.lost, w.start.max(a.end), w.end);
        }
        out
    }
}

/// The columns of `c` over [from, to) with something in them, as pieces after those in `out`:
/// clipped to it where `clip`, else whole. A column clipped where `c` holds a part of it read
/// again takes that part's levels.
fn part(c: &Columns, from: i64, to: i64, clip: bool, out: &mut Vec<Piece>) {
    if to <= from {
        return;
    }
    let (g, cols) = (c.grid, c.columns);
    let ks = g.columns_over(from, to);
    let first = ks.start;
    for k in ks {
        let (mut s, mut e) = (g.x0 + k as f64 * g.per, g.x0 + (k + 1) as f64 * g.per);
        let (mut min, mut max, mut pale) = (cols.min[k], cols.max[k], cols.pale[k]);
        if clip {
            let whole = (s, e);
            (s, e) = (s.max(from as f64), e.min(to as f64));
            if e <= s {
                continue;
            }
            let cut = (c.cut.iter()).find(|x| (x.span.start as f64) < e && (x.span.end as f64) > s);
            if (s, e) != whole
                && let Some(Cut {
                    channel: Drawn::Analog { columns: one, .. },
                    ..
                }) = cut
            {
                (min, max, pale) = (one.min[0], one.max[0], one.pale[0]);
            }
        }
        if min > max {
            continue;
        }
        // Into the first column from the piece before, where it ends where this one starts.
        let joined = if k == first {
            out.last().is_some_and(|p: &Piece| (p.to - s).abs() <= 0.5)
        } else {
            cols.joined[k]
        };
        out.push(Piece {
            from: s,
            to: e,
            min,
            max,
            joined,
            pale,
        });
    }
}

/// One analysis's paint from decoded output: its stretches, the channels they paint (empty: every
/// one), and the roles their indices name, the analysis's own.
#[derive(Clone, Copy, Debug, Default)]
pub struct DecodedPaint<'a> {
    pub paints: &'a [Driven],
    pub channels: &'a [String],
    pub roles: &'a [Role],
    /// The paints come from a window decoded ahead of the forward pass, as a track's
    /// `provisional` says of its items: they draw at the palette's `pale`, dashed where their
    /// role's look has no dash of its own.
    pub provisional: bool,
}

/// Paint from decoded output, an analysis's at a time; and the aliases a decode resolves from a
/// sidecar's aliases of decoded items.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Decoded<'a> {
    pub paints: &'a [DecodedPaint<'a>],
    pub cited: &'a [CitedMarker],
}

pub(crate) struct TraceRow<'a> {
    pub channel: usize,
    pub rect: Rect,
    /// The channel's move since the answer held was read, which the row draws it moved by.
    pub shift: i64,
    pub y: (f64, f64),
    /// What its scale labels over `y`: marks at their values, or under an overlaid row's own
    /// scale the range's ends; none where no round value falls inside.
    pub marks: Option<Marks>,
    pub data: Option<Trace<'a>>,
}

impl TraceRow<'_> {
    pub fn y_at(&self, value: f64) -> f32 {
        let (lo, hi) = self.y;
        self.rect.bottom() - ((value - lo) / (hi - lo)) as f32 * self.rect.height()
    }
}

/// The point an analog reading reads, marked on the trace at the pointer's x: one value, a dot;
/// a column's least and greatest, a bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Spot {
    Value(f64),
    Range(f64, f64),
}

/// A pulse the reading measures, marked on its lane: a span along its level between its edges,
/// and one along the other level over its period.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Mark {
    pub level: bool,
    pub start: i64,
    pub end: i64,
    pub next: Option<i64>,
}

/// What a frame draws from.
pub(crate) struct Frame<'a> {
    /// The graph's part of what the host shows; the painter reaches the rows alone.
    pub visible: Rect,
    pub layout: &'a Layout,
    pub view: &'a View,
    pub traces: &'a [TraceRow<'a>],
    pub named_traces: bool,
    pub palette: &'a Palette,
    pub facts: &'a Facts,
    pub held: Option<&'a Held>,
    pub lanes: &'a [usize],
    pub selection: Option<&'a Range<i64>>,
    /// A span pointed at elsewhere, washed and edged.
    pub lit: Option<&'a Range<i64>>,
    /// The trace's colour: the palette's, else the recording's stored one, else ink.
    pub ink: Color32,
    /// The paint roles the sidecar declares, in order, then the decoders' it does not, and the
    /// sidecar's paints over the answer's span.
    pub roles: &'a [Role],
    pub paints: &'a [Paint],
    pub decoded: Decoded<'a>,
    pub pixels_per_point: f32,
    /// Where the Live toggle sits, which the axis's labels keep clear of.
    pub live: Option<Rect>,
    /// The row the probe reads, a lane's name drawn in ink, washed across the plot where `wash`.
    pub probed: Option<(Row, Rect)>,
    /// Whether the row read is washed: not where the reading sits inside it.
    pub wash: bool,
    /// The spots an analog reading reads, at its x, each on its trace by its index.
    pub spots: Option<(f32, &'a [(usize, Spot)])>,
    /// The pulse the probe measures, marked in the lane it is in.
    pub mark: Option<(Rect, Mark)>,
    /// The lane of notes as the frame draws it, the rules for its notes under the rows.
    pub notes: Option<Drawing<'a>>,
    /// The overlays the layout's overlaid rows draw.
    pub overlays: &'a [Overlay],
    /// Each channel's move since the answer held was read: a lane draws it moved by it, and a
    /// paint on that channel alone with it.
    pub shifts: &'a Shifts,
    /// Each channel's kept span on the axis: its row fades outside it.
    pub fades: &'a [(usize, Range<i64>)],
    /// The names the rows show channels under (`Graph::names`).
    pub names: &'a [(usize, &'a str)],
}

impl Frame<'_> {
    /// The part of the plot and the lanes the graph draws over.
    fn field(&self) -> Rect {
        self.layout.plot
    }

    fn name(&self, c: usize) -> &str {
        shown_name(self.names, self.facts, c)
    }

    fn across(&self, from: f64, to: f64, px: f32) -> Option<(f32, f32)> {
        across(self.view, self.layout.plot, from, to, px)
    }
}

/// From tick `from` to tick `to` across `rect` as `view` maps them, at least `px` wide; None
/// where it lies outside.
fn across(view: &View, rect: Rect, from: f64, to: f64, px: f32) -> Option<(f32, f32)> {
    let a = view.x(from).max(rect.left());
    let b = view.x(to).min(rect.right());
    (b >= a && a < rect.right()).then_some((a, b.max(a + px)))
}

/// Shades each of `lost` over `rect`, at least `px` wide so none vanishes at any zoom; spans
/// less than `px` apart share one band.
fn shade_lost(
    painter: &egui::Painter,
    view: &View,
    rect: Rect,
    lost: impl IntoIterator<Item = Range<i64>>,
    px: f32,
    p: &Palette,
) {
    let mut bands: Vec<(f32, f32)> = Vec::new();
    for r in lost {
        if let Some((a, b)) = across(view, rect, r.start as f64, r.end as f64, px) {
            match bands.last_mut() {
                Some(last) if a - last.1 < px => last.1 = last.1.max(b),
                _ => bands.push((a, b)),
            }
        }
    }
    for (a, b) in bands {
        painter.rect_filled(
            Rect::from_min_max(pos2(a, rect.top()), pos2(b, rect.bottom())),
            0.0,
            p.attention_fill.gamma_multiply(p.shade),
        );
    }
}

/// The parts of `rect` outside channel `c`'s kept span, faded under the surface.
fn fade(ui: &Ui, f: &Frame, c: usize, rect: Rect) {
    let Some((_, kept)) = f.fades.iter().find(|k| k.0 == c) else {
        return;
    };
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let veil = f.palette.surface.gamma_multiply(FADE);
    let (a, b) = (f.view.x(kept.start as f64), f.view.x(kept.end as f64));
    for (x0, x1) in [
        (rect.left(), a.min(rect.right())),
        (b.max(rect.left()), rect.right()),
    ] {
        if x1 > x0 {
            painter.rect_filled(Rect::from_x_y_ranges(x0..=x1, rect.y_range()), 0.0, veil);
        }
    }
}

/// A colour as a share of the one a row's stretch draws in: that colour `gamma_multiply`'d by
/// `.0`, then by `.1`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tint(f32, f32);

impl Tint {
    const FULL: Self = Self(1.0, 1.0);

    /// A trace's: pale where it touches a loss or is flagged.
    fn trace(p: &Palette, pale: bool) -> Self {
        Self(if pale { p.pale } else { 1.0 }, 1.0)
    }

    fn of(self, c: Color32) -> Color32 {
        c.gamma_multiply(self.0).gamma_multiply(self.1)
    }
}

/// What a row draws, each part a tint of the colour its stretch draws in: rectangles filled,
/// polylines, and dots. Each polyline is on a chain: a band's top edge, its bottom edge, a line
/// through samples, a lane's levels, each from one run of data to the next gap. A dash runs on
/// along a chain.
#[derive(Default)]
struct Ink {
    fills: Vec<(Rect, Tint)>,
    lines: Vec<(Vec<Pos2>, Tint, u32)>,
    dots: Vec<(Pos2, Tint)>,
    /// An analog trace's bands, which a dash cuts along x: they have no line to dash along.
    bands: Vec<Band>,
}

/// A run of an analog trace's band pieces, joined one to the next: its fills' places in
/// `Ink::fills`, the chain of its top edge (its bottom edge's is the next), and each piece's span
/// along x with how tall it is, its join to the piece before included.
struct Band {
    fills: Range<usize>,
    chain: u32,
    pieces: Vec<(f32, f32, f32)>,
}

impl Band {
    /// Where a dash cuts it, `pattern` the dash and gap lengths in points of a line `width` wide,
    /// clipped to `clip`: each dash from where the band starts or the clip does, as a dashed line's
    /// phase runs; and each piece taller than the line whole, its line's edges with it, so an edge
    /// or a spike in a gap of the dash still draws (`overlay::dash_runs`).
    fn runs(&self, pattern: &[f32], width: f32, clip: (f32, f32)) -> Vec<(f32, f32)> {
        let (Some(first), Some(last)) = (self.pieces.first(), self.pieces.last()) else {
            return Vec::new();
        };
        let (a, b) = (first.0.max(clip.0), last.1.min(clip.1));
        let steep = (self.pieces.iter()).filter(|p| p.2 > width).map(|p| {
            let (from, to) = (p.0 - width / 2.0 - 1.0, p.1 + width / 2.0 + 1.0);
            (f64::from(from), f64::from(to))
        });
        let pattern: Vec<f64> = pattern.iter().map(|&x| f64::from(x)).collect();
        (overlay::dash_runs(f64::from(a), f64::from(b), &pattern, steep).into_iter())
            .map(|(x0, x1)| (x0 as f32, x1 as f32))
            .collect()
    }
}

impl Ink {
    /// Takes `line`, whose x never falls back, as every line a row draws runs: `paint` cuts a
    /// line to what a stretch shows by x.
    fn line(&mut self, line: &mut Vec<Pos2>, tint: Tint, chain: u32) {
        debug_assert!(line.is_sorted_by(|a, b| a.x <= b.x), "{line:?}");
        if line.len() >= 2 {
            self.lines.push((std::mem::take(line), tint, chain));
        } else {
            line.clear();
        }
    }

    /// Each line's length before it along its chain, and its points' x and the chain's length
    /// there, flat: where a dash's phase is (`roles::length_at`). None for a band's edge, which a
    /// dash cuts along x instead: the top and bottom chains of `bands`.
    fn lengths(&self) -> Vec<Option<(f64, Vec<f64>)>> {
        let edges: std::collections::HashSet<u32> = (self.bands.iter())
            .flat_map(|b| [b.chain, b.chain + 1])
            .collect();
        let mut along: std::collections::HashMap<u32, f64> = std::collections::HashMap::new();
        (self.lines.iter())
            .map(|(points, _, chain)| {
                if edges.contains(chain) {
                    return None;
                }
                let at = *along.get(chain).unwrap_or(&0.0);
                let mut length = at;
                let mut flat = Vec::with_capacity(points.len() * 2);
                for (i, q) in points.iter().enumerate() {
                    if i > 0 {
                        length += f64::from(points[i - 1].distance(*q));
                    }
                    flat.extend([f64::from(q.x), length]);
                }
                along.insert(*chain, length);
                Some((at, flat))
            })
            .collect()
    }
}

/// What each stretch of a row reads of its ink, worked out once for the row: where its lines,
/// fills and dots lie along x, and, where a stretch dashes, each line's lengths along its chain
/// (`Ink::lengths`, None for a band's edge) and each chain's lines.
struct Measured {
    lines: Spans,
    fills: Spans,
    dots: Spans,
    /// Whether a stretch the ink is drawn for dashes: `lengths` and `chains` are measured then.
    dashed: bool,
    lengths: Vec<Option<(f64, Vec<f64>)>>,
    chains: std::collections::HashMap<u32, Vec<usize>>,
}

impl Measured {
    /// `ink`'s, for a row's stretches `cut`, of which `draws` says those the ink is drawn for: a
    /// row in one stretch draws whole and takes no spans.
    fn of(ink: &Ink, cut: &[(Rect, &Pen)], draws: impl Fn(&Pen) -> bool) -> Self {
        let dashed = (cut.iter()).any(|(_, pen)| draws(pen) && pen.dash.is_some());
        let cut = cut.len() > 1;
        let spans = |spans: &mut dyn Iterator<Item = (f32, f32)>| match cut {
            true => Spans::of(spans.collect()),
            false => Spans::default(),
        };
        let lines = spans(
            &mut (ink.lines.iter()).map(|(points, _, _)| (points[0].x, points[points.len() - 1].x)),
        );
        let fills = spans(&mut ink.fills.iter().map(|(r, _)| (r.left(), r.right())));
        let dots = spans(&mut (ink.dots.iter()).map(|(q, _)| (q.x - DOT_RADIUS, q.x + DOT_RADIUS)));
        let mut chains: std::collections::HashMap<u32, Vec<usize>> =
            std::collections::HashMap::new();
        if dashed {
            for (i, (_, _, chain)) in ink.lines.iter().enumerate() {
                chains.entry(*chain).or_default().push(i);
            }
        }
        let lengths = match dashed {
            true => ink.lengths(),
            false => Vec::new(),
        };
        Self {
            lines,
            fills,
            dots,
            dashed,
            lengths,
            chains,
        }
    }

    /// Whether line `i` is a band's edge, which a dash cuts along x with its band.
    fn edge(&self, i: usize) -> bool {
        matches!(self.lengths.get(i), Some(None))
    }
}

/// Where a row's lines, fills or dots lie along x, to find those meeting a stretch by halving:
/// each one's first and last x, their places by first x, and at each of those the furthest any up
/// to it reaches.
#[derive(Default)]
struct Spans {
    spans: Vec<(f32, f32)>,
    order: Vec<u32>,
    reached: Vec<f32>,
}

impl Spans {
    fn of(spans: Vec<(f32, f32)>) -> Self {
        let mut order: Vec<u32> = (0..spans.len() as u32).collect();
        order.sort_by(|&a, &b| spans[a as usize].0.total_cmp(&spans[b as usize].0));
        let mut far = f32::NEG_INFINITY;
        let reached = (order.iter())
            .map(|&i| {
                far = far.max(spans[i as usize].1);
                far
            })
            .collect();
        Self {
            spans,
            order,
            reached,
        }
    }

    /// The places of those reaching into `lo` to `hi`, in order, into `out`.
    fn meeting(&self, lo: f32, hi: f32, out: &mut Vec<u32>) {
        out.clear();
        let from = self.reached.partition_point(|&x| x < lo);
        let to = (self.order).partition_point(|&i| self.spans[i as usize].0 <= hi);
        let some = self.order.get(from..to).unwrap_or_default();
        out.extend(some.iter().filter(|&&i| self.spans[i as usize].1 >= lo));
        if !out.is_sorted() {
            out.sort_unstable();
        }
    }
}

/// How a stretch of a row draws: its colour, its line's width in points, and its dash's (dash,
/// gap) lengths in points, or None for a solid line.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pen {
    colour: Color32,
    width: f32,
    dash: Option<Vec<f32>>,
}

/// Each dash of `line` whose pattern, (dash, gap) lengths, is `phase` along at its first point,
/// handed to `draw` as a polyline in `dash`, which it may keep for the next.
fn dashes(
    line: &[Pos2],
    pattern: &[f32],
    phase: f32,
    dash: &mut Vec<Pos2>,
    mut draw: impl FnMut(&mut Vec<Pos2>),
) {
    let period: f32 = pattern.iter().sum();
    let lengths = pattern.iter().all(|x| x.is_finite() && *x >= 0.0);
    dash.clear();
    if line.len() < 2 || !lengths || period <= 0.0 {
        dash.extend_from_slice(line);
        draw(dash);
        return;
    }
    let mut k = 0;
    let mut into = phase.rem_euclid(period);
    while into >= pattern[k] {
        into -= pattern[k];
        k = (k + 1) % pattern.len();
    }
    // What is left of element `k`; an even one is a dash.
    let mut left = pattern[k] - into;
    if k % 2 == 0 {
        dash.push(line[0]);
    }
    for w in line.windows(2) {
        let (a, b) = (w[0], w[1]);
        let length = a.distance(b);
        let mut done = 0.0;
        while length - done > left {
            done += left;
            let q = a + (b - a) * (done / length);
            dash.push(q);
            if k % 2 == 0 {
                draw(dash);
                dash.clear();
            } else {
                dash.clear();
                dash.push(q);
            }
            k = (k + 1) % pattern.len();
            left = pattern[k];
        }
        left -= length - done;
        if k % 2 == 0 {
            dash.push(b);
        }
    }
    if dash.len() >= 2 {
        draw(dash);
    }
}

/// How far from a point a line `width` points wide draws, its joins and feathering included: within
/// its width and a pixel, as epaint cuts a corner sharper than a right angle.
fn reach(width: f32) -> f32 {
    2.0 * width + 2.0
}

/// The part of `line`, whose x never falls back, between x `lo` and `hi`, into `out`: its points
/// there, and where it runs past either, the point on its segment there. With where the part
/// starts: the line's first point at or past `lo`, and how far before it, along the segment from
/// the point before; None where none of it lies between. The joins between are the line's.
fn within(line: &[Pos2], lo: f32, hi: f32, out: &mut Vec<Pos2>) -> Option<(usize, f32)> {
    out.clear();
    let (first, last) = (
        line.partition_point(|q| q.x < lo),
        line.partition_point(|q| q.x <= hi),
    );
    let at = |a: Pos2, b: Pos2, x: f32| a + (b - a) * ((x - a.x) / (b.x - a.x));
    let mut cut = 0.0;
    if first > 0 {
        if first == line.len() {
            return None;
        }
        let (a, b) = (line[first - 1], line[first]);
        let p = at(a, b, lo);
        cut = a.distance(p);
        out.push(p);
    }
    out.extend_from_slice(&line[first..last]);
    if last < line.len() {
        if last == 0 {
            return None;
        }
        let (a, b) = (line[last - 1], line[last]);
        out.push(at(a, b, hi));
    }
    (out.len() >= 2).then_some((first, cut))
}

/// What `paint` keeps from one stretch to the next: a tessellator, a path and its parts, the places
/// of the parts meeting a stretch, and the meshes a stretch is drawn into before each is handed to
/// the painter at its own size.
struct Scratch {
    t: Tessellator,
    path: PathShape,
    part: Vec<Pos2>,
    at: Vec<u32>,
    origins: std::collections::HashMap<u32, f64>,
    fills: Mesh,
    mesh: Mesh,
}

impl Scratch {
    fn new(ui: &Ui) -> Self {
        Self {
            t: tessellator(ui),
            path: PathShape::line(Vec::new(), Stroke::NONE),
            part: Vec::new(),
            at: Vec::new(),
            origins: std::collections::HashMap::new(),
            fills: Mesh::default(),
            mesh: Mesh::default(),
        }
    }

    /// `ink`'s bands in `pen`, dashed by `pattern`, clipped to `clip`: each band's fills and its
    /// two edges cut along x to the band's runs (`Band::runs`).
    fn cut_bands(
        &mut self,
        ink: &Ink,
        measured: &Measured,
        pen: &Pen,
        pattern: &[f32],
        clip: Rect,
    ) {
        for band in &ink.bands {
            let runs = band.runs(pattern, pen.width, (clip.left(), clip.right()));
            // The fills and the runs both run left to right.
            let mut k = 0;
            for (r, tint) in &ink.fills[band.fills.clone()] {
                while runs.get(k).is_some_and(|run| run.1 <= r.left()) {
                    k += 1;
                }
                for &(a, b) in runs[k..].iter().take_while(|run| run.0 < r.right()) {
                    let (x0, x1) = (r.left().max(a), r.right().min(b));
                    if x0 < x1 {
                        let cut = Rect::from_x_y_ranges(x0..=x1, r.y_range());
                        self.fills.add_colored_rect(cut, tint.of(pen.colour));
                    }
                }
            }
            for chain in [band.chain, band.chain + 1] {
                for &i in measured.chains.get(&chain).into_iter().flatten() {
                    let (points, tint, _) = &ink.lines[i];
                    self.path.stroke = Stroke::new(pen.width, tint.of(pen.colour)).into();
                    for &(a, b) in &runs {
                        if within(points, a, b, &mut self.path.points).is_some() {
                            self.t.tessellate_path(&self.path, &mut self.mesh);
                        }
                    }
                }
            }
        }
    }
}

/// What `paint` draws of an ink in its clip.
#[derive(Clone, Copy, PartialEq)]
enum Draw {
    /// The clip is the row's own: every part.
    Whole,
    /// The parts that reach into the clip, and of a line only its part in reach of it, so a row's
    /// stretches together tessellate it about once.
    Reaching,
    /// As `Reaching`, but no fills: they are drawn cut to the stretches (`fills_cut`).
    Lines,
}

/// Draws `ink` in `pen`, clipped to `clip`, as `draw` says: its fills, then its lines and dots. A
/// dashed pen cuts an analog trace's bands along x (`Band::runs`), fills and edges alike, and
/// dashes any other line along its length.
fn paint(
    ui: &Ui,
    s: &mut Scratch,
    ink: &Ink,
    measured: &Measured,
    pen: &Pen,
    clip: Rect,
    draw: Draw,
) {
    let whole = draw == Draw::Whole;
    // The places of the parts meeting the clip, of `spans` of `count`.
    let meeting = |spans: &Spans, count: usize, at: &mut Vec<u32>| match whole {
        true => {
            at.clear();
            at.extend(0..count as u32);
        }
        false => spans.meeting(clip.left(), clip.right(), at),
    };
    let (lo, hi) = (
        clip.left() - reach(pen.width),
        clip.right() + reach(pen.width),
    );
    debug_assert!(
        pen.dash.is_none() || measured.dashed,
        "a dashed pen on an ink measured for none"
    );
    s.fills.clear();
    s.mesh.clear();
    s.origins.clear();
    let banded = pen.dash.is_some() && !ink.bands.is_empty();
    if draw != Draw::Lines && !banded {
        meeting(&measured.fills, ink.fills.len(), &mut s.at);
        for &i in s.at.iter() {
            let (r, tint) = &ink.fills[i as usize];
            s.fills.add_colored_rect(*r, tint.of(pen.colour));
        }
    }
    s.t.set_clip_rect(clip);
    if let (Some(pattern), true) = (&pen.dash, banded) {
        s.cut_bands(ink, measured, pen, pattern, clip);
    }
    let Scratch {
        t,
        path,
        part,
        at,
        origins,
        fills,
        mesh,
    } = s;
    meeting(&measured.lines, ink.lines.len(), at);
    for &i in at.iter() {
        let i = i as usize;
        if banded && measured.edge(i) {
            continue;
        }
        let (points, tint, chain) = &ink.lines[i];
        // The line, or the part of it in reach of the clip and where that starts (`within`).
        let (shown, start): (&[Pos2], (usize, f32)) = if whole {
            (points, (0, 0.0))
        } else {
            match within(points, lo, hi, part) {
                Some(start) => (part, start),
                None => continue,
            }
        };
        path.stroke = Stroke::new(pen.width, tint.of(pen.colour)).into();
        match &pen.dash {
            None => {
                path.points.clear();
                path.points.extend_from_slice(shown);
                t.tessellate_path(path, mesh);
            }
            Some(pattern) => {
                // One phase along each chain from where the stretch starts, or the chain does.
                let lengths = &measured.lengths;
                let origin = *origins.entry(*chain).or_insert_with(|| {
                    let paths: Vec<&[f64]> = (measured.chains.get(chain).into_iter().flatten())
                        .filter_map(|&j| lengths[j].as_ref().map(|(_, flat)| flat.as_slice()))
                        .collect();
                    roles::length_at(&paths, f64::from(clip.left()))
                });
                // The chain's length where the part starts. A band's edge went with its band.
                let (_, flat) = lengths[i].as_ref().expect("a line dashed along its length");
                let along = match start {
                    (0, _) => flat[1],
                    (first, cut) => flat[2 * first - 1] + f64::from(cut),
                };
                let phase = (along - origin) as f32;
                let mut dash = std::mem::take(&mut path.points);
                dashes(shown, pattern, phase, &mut dash, |d| {
                    std::mem::swap(&mut path.points, d);
                    t.tessellate_path(path, mesh);
                    std::mem::swap(&mut path.points, d);
                });
                path.points = dash;
            }
        }
    }
    meeting(&measured.dots, ink.dots.len(), at);
    for &i in at.iter() {
        let (q, tint) = ink.dots[i as usize];
        t.tessellate_shape(
            Shape::Circle(CircleShape::filled(q, DOT_RADIUS, tint.of(pen.colour))),
            mesh,
        );
    }
    let painter = ui.painter().with_clip_rect(clip);
    for m in [fills, mesh] {
        if !m.is_empty() {
            painter.add(Shape::mesh(std::mem::take(m)));
        }
    }
}

/// A tessellator for `ui`'s frame, as its painter's shapes are tessellated.
fn tessellator(ui: &Ui) -> Tessellator {
    let options = ui.ctx().tessellation_options(|o| *o);
    let size = ui.ctx().fonts(|f| f.font_image_size());
    Tessellator::new(ui.ctx().pixels_per_point(), options, size, Vec::new())
}

/// Draws a row's stretches `cut`, each from the ink of `inks` that `ink` picks for its pen: a row
/// in one stretch whole, a dashed stretch alone (`paint`), and each solid pen's stretches with
/// their fills in one mesh cut to them (`fills_cut`) and their lines and dots each alone,
/// neighbours in one pen as one, so no part's edge shows where nothing changes.
fn paint_row(
    ui: &Ui,
    rect: Rect,
    cut: &[(Rect, &Pen)],
    inks: &[(Ink, Measured)],
    ink: impl Fn(&Pen) -> usize,
) {
    let mut s = Scratch::new(ui);
    if let [(clip, pen)] = cut {
        let (i, m) = &inks[ink(pen)];
        paint(ui, &mut s, i, m, pen, *clip, Draw::Whole);
        return;
    }
    let mut looks: Vec<(&Pen, Vec<(f32, f32)>)> = Vec::new();
    for &(clip, pen) in cut {
        if pen.dash.is_some() {
            let (i, m) = &inks[ink(pen)];
            paint(ui, &mut s, i, m, pen, clip, Draw::Reaching);
            continue;
        }
        let band = (clip.left(), clip.right());
        match looks.iter_mut().find(|(p, _)| *p == pen) {
            Some((_, bands)) => match bands.last_mut() {
                Some(last) if last.1 == band.0 => last.1 = band.1,
                _ => bands.push(band),
            },
            None => looks.push((pen, vec![band])),
        }
    }
    for (pen, bands) in &looks {
        let (i, m) = &inks[ink(pen)];
        // A pen in one band draws in its clip, fills and all.
        if let [(a, b)] = bands[..] {
            let clip = Rect::from_x_y_ranges(a..=b, rect.y_range());
            paint(ui, &mut s, i, m, pen, clip, Draw::Reaching);
            continue;
        }
        fills_cut(ui, i, m, pen, bands, rect);
        for &(a, b) in bands {
            let clip = Rect::from_x_y_ranges(a..=b, rect.y_range());
            paint(ui, &mut s, i, m, pen, clip, Draw::Lines);
        }
    }
}

/// Solid `pen`'s fills of a row, `row` its rect, in one mesh: those meeting each of `bands`, x
/// spans left to right, cut to it at the device pixel a clip rect's edge would round to.
fn fills_cut(ui: &Ui, ink: &Ink, measured: &Measured, pen: &Pen, bands: &[(f32, f32)], row: Rect) {
    let ppp = ui.ctx().pixels_per_point();
    let pixel = |x: f32| (x * ppp).round() / ppp;
    let mut at = Vec::new();
    let mut fills = Mesh::default();
    for &(a, b) in bands {
        let (lo, hi) = (pixel(a), pixel(b));
        measured.fills.meeting(a, b, &mut at);
        for &i in &at {
            let (r, t) = &ink.fills[i as usize];
            let (x0, x1) = (r.left().max(lo), r.right().min(hi));
            if x0 < x1 {
                fills.add_colored_rect(
                    Rect::from_x_y_ranges(x0..=x1, r.y_range()),
                    t.of(pen.colour),
                );
            }
        }
    }
    if !fills.is_empty() {
        ui.painter().with_clip_rect(row).add(Shape::mesh(fills));
    }
}

/// Role `name`'s pen: its look (`roles::look`), the host's over the declaration's, in the trace's
/// line weight with the role's added.
fn role_pen(f: &Frame, name: &str) -> Option<Pen> {
    let p = f.palette;
    let host = p.roles.get(name).cloned().unwrap_or_default();
    let look = roles::look(f.roles, name, host, p.dark)?;
    let colour = match look.colour {
        LookColour::Host(c) => c,
        LookColour::Stored([r, g, b]) => Color32::from_rgb(r, g, b),
        LookColour::Trace => f.ink,
        LookColour::Ink => p.ink,
    };
    let width = p.line_weight + look.weight as f32;
    let dash = match look.dash {
        Dash::Solid => None,
        Dash::Pattern(d) => Some(d.iter().map(|&x| x as f32 * width).collect::<Vec<f32>>()),
    };
    // A dash is at least a line width a period, but a host's line weight may be tiny: a period
    // under a device pixel would cut a row into more pieces than it has pixels, and shows as
    // solid anyway.
    let dash = dash.filter(|d| d.iter().sum::<f32>() * f.pixels_per_point >= 1.0);
    Some(Pen {
        colour,
        width,
        dash,
    })
}

/// `top` over `under`, two cuts of the same columns: each column takes `top`'s role where it has
/// one, else `under`'s, marked true where `under`'s role draws it. Neighbours alike are one
/// stretch.
fn over(top: &[Stretch], under: &[Stretch]) -> Vec<(Stretch, bool)> {
    let mut out: Vec<(Stretch, bool)> = Vec::new();
    let (mut i, mut j) = (0, 0);
    while let (Some(t), Some(u)) = (top.get(i), under.get(j)) {
        let (px0, px1) = (t.px0.max(u.px0), t.px1.min(u.px1));
        let (role, from_under) = match t.role {
            Some(r) => (Some(r), false),
            None => (u.role, u.role.is_some()),
        };
        if px1 > px0 {
            match out.last_mut() {
                Some((last, was)) if last.role == role && *was == from_under && last.px1 == px0 => {
                    last.px1 = px1;
                }
                _ => out.push((Stretch { px0, px1, role }, from_under)),
            }
        }
        if t.px1 <= px1 {
            i += 1;
        }
        if u.px1 <= px1 {
            j += 1;
        }
    }
    out
}

/// The pens a frame's rows draw in, worked out once a frame: the trace's own, and each role's as
/// itself and as it paints from a provisional window, pale and dashed where its look has no dash.
struct Pens {
    plain: Pen,
    roles: Vec<(Pen, Pen)>,
}

impl Pens {
    fn of(f: &Frame) -> Self {
        let p = f.palette;
        let plain = Pen {
            colour: f.ink,
            width: p.line_weight,
            dash: None,
        };
        let roles = (f.roles.iter())
            .map(|r| {
                let pen = role_pen(f, &r.name).unwrap_or_else(|| plain.clone());
                let mut pale = pen.clone();
                pale.colour = pale.colour.gamma_multiply(p.pale);
                pale.dash.get_or_insert_with(|| PROVISIONAL_DASH.to_vec());
                (pen, pale)
            })
            .collect();
        Self { plain, roles }
    }
}

/// Row `rect` of channel `c` cut where the role painting it changes (`roles::stretches`), each
/// stretch the part of `rect` it covers and its pen of `pens`: the latest paint with a declared
/// role draws a column, the sidecar's over decoded paint, and the trace's own pen, `plain`, the
/// rest. Decoded paint from an analysis's provisional window draws pale and dashed, another
/// analysis's as it is. `rect` alone, in `plain`, where nothing paints it.
fn stretches<'p>(
    f: &Frame,
    pens: &'p Pens,
    plain: &'p Pen,
    c: usize,
    rect: Rect,
) -> Vec<(Rect, &'p Pen)> {
    let name = f.facts.channels.get(c).map(|i| i.name.as_str());
    let (Some(name), false) = (name, f.roles.is_empty()) else {
        return vec![(rect, plain)];
    };
    let ppp = f.pixels_per_point;
    let column = |t: i64| ((f.view.x(t as f64) - rect.left()) * ppp).round() as i64;
    // Each role by its place, and as it paints from a provisional window by its place after them
    // all, so the cut keeps which analysis's paint draws each column and whether its window is
    // provisional.
    let n = f.roles.len();
    let mut decoded: Vec<(i64, i64, usize)> = Vec::new();
    for set in (f.decoded.paints.iter())
        .filter(|set| set.channels.is_empty() || set.channels.iter().any(|n| n == name))
    {
        let twin = if set.provisional { n } else { 0 };
        let places: Vec<Option<usize>> = (set.roles.iter())
            .map(|role| f.roles.iter().position(|r| r.name == role.name))
            .collect();
        decoded.extend((set.paints.iter()).filter_map(|q| {
            let at = (*places.get(usize::from(q.role))?)?;
            Some((column(q.span.start), column(q.span.end), at + twin))
        }));
    }
    // A paint on one channel moves with it, as `Recording::moved` moves it.
    let sidecar: Vec<(i64, i64, &str)> = (f.paints.iter())
        .filter(|q| q.channels.is_empty() || q.channels.iter().any(|n| n == name))
        .map(|q| {
            let d = f.shifts.of_named(&q.channels, f.facts);
            let at = |t: i64| column(t.saturating_add(d));
            (at(q.span.start), at(q.span.end), q.role.as_str())
        })
        .collect();
    let w = (rect.width() * ppp).round() as i64;
    let cut = over(
        &roles::stretches(&sidecar, f.roles, 0, w),
        &roles::stretches_by_place(&decoded, 0, w),
    );
    if cut.iter().all(|(s, _)| s.role.is_none()) {
        return vec![(rect, plain)];
    }
    cut.into_iter()
        .map(|(s, under)| {
            let x = |px: i64| rect.left() + px as f32 / ppp;
            let clip = Rect::from_x_y_ranges(x(s.px0)..=x(s.px1), rect.y_range());
            let pen = match s.role.and_then(|r| Some((r, pens.roles.get(r % n)?))) {
                Some((r, (_, pale))) if under && r >= n => pale,
                Some((_, (pen, _))) => pen,
                None => plain,
            };
            (clip, pen)
        })
        .collect()
}

/// Each piece's band from its least to its greatest value, filled, with lines along both
/// edges that step from one piece to the next where they join. A piece that doesn't join the
/// one before starts the edges' chains again, from `chain` on. Where `dashed`, the runs of
/// joined pieces are kept too (`Ink::bands`), which a dash cuts along x.
fn bands(
    pieces: &[Piece],
    view: &View,
    y_at: impl Fn(f64) -> f32,
    p: &Palette,
    ink: &mut Ink,
    chain: &mut u32,
    dashed: bool,
) {
    let (mut top, mut bottom) = (Vec::new(), Vec::new());
    let mut drawing: Option<(Tint, f32, f32)> = None;
    for piece in pieces {
        let (x0, x1) = (view.x(piece.from), view.x(piece.to));
        let (yt, yb) = (y_at(piece.max), y_at(piece.min));
        let t = Tint::trace(p, piece.pale);
        if dashed {
            // A piece that doesn't join the one before starts a band, as it starts the edges'
            // chains.
            let joined = drawing.filter(|_| piece.joined);
            let (top, bottom) = joined.map_or((yt, yb), |(_, pt, pb)| (yt.min(pt), yb.max(pb)));
            let at = ink.fills.len();
            match ink.bands.last_mut() {
                Some(band) if joined.is_some() => {
                    band.fills.end = at + 1;
                    band.pieces.push((x0, x1, bottom - top));
                }
                _ => ink.bands.push(Band {
                    fills: at..at + 1,
                    chain: if piece.joined { *chain } else { *chain + 2 },
                    pieces: vec![(x0, x1, bottom - top)],
                }),
            }
        }
        ink.fills.push((
            Rect::from_min_max(pos2(x0, yt), pos2(x1, yb)),
            Tint(t.0, p.fill),
        ));
        match drawing {
            Some((same, _, _)) if piece.joined && same == t => {
                step(&mut top, pos2(x0, yt));
                step(&mut top, pos2(x1, yt));
                step(&mut bottom, pos2(x0, yb));
                step(&mut bottom, pos2(x1, yb));
            }
            _ => {
                if let Some((was, pt, pb)) = drawing {
                    ink.line(&mut top, was, *chain);
                    ink.line(&mut bottom, was, *chain + 1);
                    if piece.joined {
                        top.push(pos2(x0, pt));
                        bottom.push(pos2(x0, pb));
                    }
                }
                if !piece.joined {
                    *chain += 2;
                }
                top.extend([pos2(x0, yt), pos2(x1, yt)]);
                bottom.extend([pos2(x0, yb), pos2(x1, yb)]);
            }
        }
        drawing = Some((t, yt, yb));
    }
    if let Some((t, _, _)) = drawing {
        ink.line(&mut top, t, *chain);
        ink.line(&mut bottom, t, *chain + 1);
    }
}

/// The fitted range from the values shown: zero where the graph includes it, and a twentieth
/// either side.
pub(crate) fn fitted((lo, hi): (f64, f64), include_zero: bool) -> (f64, f64) {
    let (lo, hi) = if include_zero {
        (lo.min(0.0), hi.max(0.0))
    } else {
        (lo, hi)
    };
    let margin = if hi > lo { (hi - lo) * 0.05 } else { 1.0 };
    (lo - margin, hi + margin)
}

/// `p` onto `line`, along a level stretch where the two points before it are already on one.
fn step(line: &mut Vec<Pos2>, p: Pos2) {
    let n = line.len();
    if n >= 2 && line[n - 1].y == p.y && line[n - 2].y == p.y {
        line[n - 1].x = p.x;
    } else {
        line.push(p);
    }
}

pub(crate) fn graph(ui: &Ui, f: &Frame) {
    let l = f.layout;
    let p = f.palette;
    let px = 1.0 / ui.ctx().pixels_per_point();
    let field = f.field();
    let painter = ui.painter();
    // The time axis and the key, which lie past the rows.
    let mut under = painter.clone();
    under.set_clip_rect(f.visible);
    painter.rect_filled(field, 0.0, p.surface);
    let (times, names) = {
        let _span = tracing::debug_span!("axes").entered();
        (time_labels(f, field, &under), axes(ui, f, painter))
    };
    if let Some(notes) = &f.notes {
        let foot = (l.traces.iter().chain(&l.lanes)).map(|r| r.bottom());
        notes.under_rows(ui, p, foot.fold(f32::MIN, f32::max));
    }
    let pens = Pens::of(f);
    for (i, row) in (f.traces.iter().enumerate())
        .filter(|(i, row)| row.rect.intersects(ui.clip_rect()) && !l.later(*i))
    {
        match l.overlaid_of(i) {
            Some(o) => overlaid(ui, f, &pens, o, px),
            None => trace_row(ui, f, &pens, &pens.plain, row, px, true),
        }
    }
    for (&c, rect) in f.lanes.iter().zip(&l.lanes) {
        let _span = tracing::debug_span!("lane", channel = c).entered();
        match f.facts.channels.get(c).map(|c| &c.kind) {
            Some(ChannelKind::Unavailable) => unavailable(ui, f, *rect),
            _ => lane(ui, f, &pens, c, *rect, px),
        }
    }
    if let Some(s) = f.selection
        && let Some((a, b)) = f.across(s.start as f64, s.end as f64, px)
    {
        painter.rect_filled(
            Rect::from_min_max(pos2(a, field.top()), pos2(b, field.bottom())),
            0.0,
            p.wash,
        );
    }
    if let Some(s) = f.lit
        && let Some((a, b)) = f.across(s.start as f64, s.end as f64, px)
    {
        let b = b.max(a + 1.0);
        painter.rect_filled(
            Rect::from_min_max(pos2(a, field.top()), pos2(b, field.bottom())),
            0.0,
            p.wash,
        );
        for x in [a, b] {
            painter.line_segment(
                [pos2(x, field.top()), pos2(x, field.bottom())],
                Stroke::new(1.0, p.ink_2),
            );
        }
    }
    if let Some((_, rect)) = f.probed.filter(|_| f.wash) {
        painter.rect_filled(rect, 0.0, p.wash);
    }
    if let Some((lane, mark)) = &f.mark {
        paint_mark(ui, mark, *lane, f.view, p);
    }
    if let Some((x, spots)) = &f.spots {
        for &(i, spot) in *spots {
            let row = &f.traces[i];
            paint_spot(ui, spot, *x, |v| row.y_at(v), row.rect, p);
        }
    }
    if let Some(notes) = &f.notes {
        let _span = tracing::debug_span!("notes").entered();
        notes.lane(ui, p);
    }
    let write = |painter: &egui::Painter, (text, pos, align, font, ink): Label| {
        let galley = painter.layout_no_wrap(text, font, ink);
        let at = align.anchor_size(pos, galley.size());
        if !f.live.is_some_and(|r| r.intersects(at)) {
            painter.galley(at.min, galley, ink);
        }
    };
    names.into_iter().for_each(|label| write(painter, label));
    times.into_iter().for_each(|label| write(&under, label));
    if let Some(rect) = l.key {
        key(&under, f, rect);
    }
}

/// Trace `row`, its stretches each in its pen, `plain` where no role paints it; with its lost time
/// shaded under it where `shade`.
fn trace_row(
    ui: &Ui,
    f: &Frame,
    pens: &Pens,
    plain: &Pen,
    row: &TraceRow<'_>,
    px: f32,
    shade: bool,
) {
    let _span = tracing::debug_span!("trace", channel = row.channel).entered();
    let view = f.view.shifted(row.shift);
    let plot = ui.painter().with_clip_rect(row.rect);
    if shade && let Some(t) = &row.data {
        shade_lost(&plot, &view, row.rect, t.lost(&view.window), px, f.palette);
    }
    let cut = stretches(f, pens, plain, row.channel, row.rect);
    let dashed = cut.iter().any(|(_, pen)| pen.dash.is_some());
    let ink = trace(f, &view, row, dashed);
    let measured = Measured::of(&ink, &cut, |_| true);
    {
        let _span = tracing::debug_span!("tessellate").entered();
        paint_row(ui, row.rect, &cut, &[(ink, measured)], |_| 0);
    }
    fade(ui, f, row.channel, row.rect);
}

/// Overlaid row `o`: where any of its traces lost data shaded once, then its traces, the later
/// over the earlier, each in its own pen (`overlay_pen`) where no role paints it.
fn overlaid(ui: &Ui, f: &Frame, pens: &Pens, o: &Overlaid, px: f32) {
    let rect = f.traces[o.traces[0].0].rect;
    // On the axis: each trace's moved by its shift.
    let mut lost: Vec<Range<i64>> = (o.traces.iter())
        .map(|&(t, _)| &f.traces[t])
        .filter_map(|row| row.data.as_ref().map(|t| (row.shift, t)))
        .flat_map(|(d, t)| {
            let lost = t.lost(&f.view.shifted(d).window);
            lost.into_iter()
                .map(move |r| r.start.saturating_add(d)..r.end.saturating_add(d))
        })
        .collect();
    lost.sort_by_key(|r| r.start);
    shade_lost(
        &ui.painter().with_clip_rect(rect),
        f.view,
        rect,
        lost,
        px,
        f.palette,
    );
    for &(t, place) in &o.traces {
        let pen = overlay_pen(
            f.palette,
            &f.overlays[o.overlay],
            place,
            f.ink,
            f.pixels_per_point,
        );
        trace_row(ui, f, pens, &pen, &f.traces[t], px, false);
    }
}

/// The pen trace `place` of overlay `o` draws in where no role paints it: its colour and dash
/// (`Palette::overlay_look`), `trace` the colour a channel's row draws in, at `p`'s line weight;
/// solid where the dash's period is under a device pixel, `ppp` of them a point, as a role's.
pub(crate) fn overlay_pen(p: &Palette, o: &Overlay, place: usize, trace: Color32, ppp: f32) -> Pen {
    let (colour, dash) = p.overlay_look(o, place, trace);
    pen(p, colour, dash, ppp)
}

/// The pen a trace of `colour` and `dash`, in line widths, draws in at `p`'s line weight: solid
/// where the dash's period is under a device pixel, `ppp` of them a point, as a role's.
pub(crate) fn pen(p: &Palette, colour: Color32, dash: Dash, ppp: f32) -> Pen {
    let width = p.line_weight;
    let dash = match dash {
        Dash::Solid => None,
        Dash::Pattern(d) => Some(d.iter().map(|&x| x as f32 * width).collect::<Vec<f32>>()),
    };
    let dash = dash.filter(|d| d.iter().sum::<f32>() * ppp >= 1.0);
    Pen {
        colour,
        width,
        dash,
    }
}

/// A key's swatch: `length` points of `pen`'s line from `at`, its dash from its start.
pub(crate) fn swatch(painter: &egui::Painter, at: Pos2, length: f32, pen: &Pen) {
    let line = vec![at, pos2(at.x + length, at.y)];
    let stroke = Stroke::new(pen.width, pen.colour);
    match &pen.dash {
        None => {
            painter.add(PathShape::line(line, stroke));
        }
        Some(pattern) => {
            dashes(&line, pattern, 0.0, &mut Vec::new(), |d| {
                painter.add(PathShape::line(d.clone(), stroke));
            });
        }
    }
}

/// Paints a pulse's marks in `lane`, clipped to the plot's width: the width's span just inside
/// its level, the period's just inside the other, each with heads that point at the edges where
/// it is wide enough to show them.
pub(crate) fn paint_mark(ui: &Ui, mark: &Mark, lane: Rect, view: &View, palette: &Palette) {
    let clip = Rect::from_min_max(
        pos2(view.left, lane.top()),
        pos2(view.left + view.width, lane.bottom()),
    );
    let painter = ui.painter().with_clip_rect(clip);
    let (high, low) = lane_levels(lane);
    let (high, low) = (high + MARK_OFF, low - MARK_OFF);
    let (near, far) = if mark.level { (high, low) } else { (low, high) };
    let x = |t: i64| view.x(t as f64);
    let stroke = Stroke::new(1.0, palette.ink);
    let span = |a: f32, b: f32, y: f32| {
        let off = ARROW + 2.0;
        let (lo, hi) = (
            (a + 1.0).max(clip.left() - off),
            (b - 1.0).min(clip.right() + off),
        );
        if hi <= lo {
            return;
        }
        painter.line_segment([pos2(lo, y), pos2(hi, y)], stroke);
        if b - a >= 2.0 * ARROW + 6.0 {
            for (tip, back) in [(lo, lo + ARROW), (hi, hi - ARROW)] {
                painter.add(Shape::convex_polygon(
                    vec![pos2(tip, y), pos2(back, y - 3.0), pos2(back, y + 3.0)],
                    palette.ink,
                    Stroke::NONE,
                ));
            }
        }
    };
    span(x(mark.start), x(mark.end), near);
    if let Some(next) = mark.next {
        span(x(mark.start), x(next), far);
    }
}

/// Paints the spot an analog reading reads at `x`, in ink, clipped to `plot`: a dot on one value,
/// a bar over a column's least to greatest.
pub(crate) fn paint_spot(
    ui: &Ui,
    spot: Spot,
    x: f32,
    y_at: impl Fn(f64) -> f32,
    plot: Rect,
    palette: &Palette,
) {
    let painter = ui.painter().with_clip_rect(plot);
    match spot {
        Spot::Value(v) => {
            painter.circle_filled(pos2(x, y_at(v)), SPOT, palette.ink);
        }
        Spot::Range(lo, hi) => {
            let (top, bottom) = (y_at(hi), y_at(lo));
            let (mid, half) = ((top + bottom) / 2.0, ((bottom - top) / 2.0).max(SPOT));
            painter.rect_filled(
                Rect::from_min_max(
                    pos2(x - SPOT / 2.0, mid - half),
                    pos2(x + SPOT / 2.0, mid + half),
                ),
                0.0,
                palette.ink,
            );
        }
    }
}

/// The key: every role the sidecar declares, in its order, right-aligned along `rect`, each a
/// short line drawn as the role's lines are, then its label.
fn key(painter: &egui::Painter, f: &Frame, rect: Rect) {
    let p = f.palette;
    let painter = painter.with_clip_rect(rect);
    let middle = rect.center().y;
    let mut right = rect.right();
    for role in f.roles.iter().rev() {
        let Some(pen) = role_pen(f, &role.name) else {
            continue;
        };
        let galley = painter.layout_no_wrap(role.label.clone(), p.labels.clone(), p.ink_2);
        let left = right - galley.size().x;
        let size = galley.size();
        painter.galley(pos2(left, middle - size.y / 2.0), galley, p.ink_2);
        swatch(
            &painter,
            pos2(left - SWATCH_GAP - SWATCH, middle),
            SWATCH,
            &pen,
        );
        right = left - SWATCH_GAP - SWATCH - ROLE_GAP;
    }
}

/// The time axis's line, a rule across the field at each of its ticks, and the ticks' labels for
/// drawing last. `painter` reaches the axis, under the rows.
fn time_labels(f: &Frame, field: Rect, painter: &egui::Painter) -> Vec<Label> {
    let l = f.layout;
    let p = f.palette;
    let hair = Stroke::new(1.0, p.hair);
    let w = &f.view.window;
    let axis = time_axis(
        w.start as f64,
        w.end as f64,
        f64::from(l.plot.width()),
        f.facts.timebase,
        |s| {
            painter
                .layout_no_wrap(s.to_owned(), p.figures.clone(), p.ink_2)
                .size()
                .x
        },
        AXIS_GAP,
    );
    painter.line_segment([l.gutter.left_bottom(), l.axis.right_top()], hair);
    (axis.ticks.iter())
        .map(|t| {
            let x = l.plot.left() + t.x as f32;
            painter.line_segment([pos2(x, field.top()), pos2(x, field.bottom())], hair);
            painter.line_segment(
                [pos2(x, l.axis.top()), pos2(x, l.axis.top() + 4.0)],
                Stroke::new(1.0, p.ink_2),
            );
            (
                t.label.clone(),
                pos2(x, l.axis.top() + 5.0),
                Align2::CENTER_TOP,
                p.figures.clone(),
                p.ink_2,
            )
        })
        .collect()
}

/// The lines that part the rows, across the names column and the plot, and the names column's
/// edge; the value scales' rules; and the labels of the scales and the lanes for drawing last:
/// each in `ink_2`, but the name of the lane the probe reads, in `ink`.
fn axes(ui: &Ui, f: &Frame, painter: &egui::Painter) -> Vec<Label> {
    let l = f.layout;
    let p = f.palette;
    let hair = Stroke::new(1.0, p.hair);
    let mut labels = Vec::new();
    painter.line_segment([l.gutter.right_top(), l.gutter.right_bottom()], hair);
    for (place, &r) in l.order.iter().enumerate() {
        let head = l.heads.iter().find(|h| h.place == place);
        let top = head.map_or_else(|| l.row(r).top(), |h| h.rect.top());
        if top > l.plot.top() {
            painter.line_segment([pos2(l.rect.left(), top), pos2(l.plot.right(), top)], hair);
        }
    }
    for (i, row) in f.traces.iter().enumerate() {
        let rect = row.rect;
        if l.later(i)
            || rect.bottom() < ui.clip_rect().top()
            || rect.top() > ui.clip_rect().bottom()
        {
            continue;
        }
        let info = f.facts.channels.get(row.channel);
        let right = l.gutter.right() - 6.0;
        let read = matches!(f.probed, Some((Row::Trace(j), _)) if j == i);
        let mut name = None;
        if let Some(o) = l.overlaid_of(i) {
            overlay_key(f, o, rect, read, painter, &mut labels);
            if !o.shared {
                stacked_marks(f, o, rect, painter, &mut labels);
                continue;
            }
        } else if f.named_traces && info.is_some() {
            let half = painter.fonts_mut(|f| f.row_height(&p.labels)) / 2.0;
            name = Some(Rangef::new(rect.center().y - half, rect.center().y + half));
            labels.push((
                f.name(row.channel).to_owned(),
                pos2(right, rect.center().y),
                Align2::RIGHT_CENTER,
                p.labels.clone(),
                if read { p.ink } else { p.ink_2 },
            ));
        }
        let Some(m) = row.marks else {
            continue;
        };
        let unit = info.map_or("", |info| info.unit.as_str());
        let texts = format_marks(m.top, m.bottom, m.place, unit);
        let range = ValueRange {
            lo: row.y.0,
            hi: row.y.1,
        };
        // The top one's label under its rule, the bottom one's over it; one where they meet, on
        // the side that keeps it in the row.
        for (value, under) in mark_places(range, &m) {
            let y = row.y_at(value);
            painter.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], hair);
            let text = texts.as_ref().map(|t| if under { &t.0 } else { &t.1 });
            let height = painter.fonts_mut(|f| f.row_height(&p.figures));
            let top = if under { y + 1.0 } else { y - 1.0 - height };
            if let (Some(text), Some(top)) = (text, clear_of(name, top, height, rect.y_range())) {
                labels.push((
                    text.clone(),
                    pos2(right, top),
                    Align2::RIGHT_TOP,
                    p.figures.clone(),
                    p.ink_2,
                ));
            }
        }
    }
    for (i, (&c, rect)) in f.lanes.iter().zip(&l.lanes).enumerate() {
        if c < f.facts.channels.len() {
            let read = matches!(f.probed, Some((Row::Lane(k), _)) if k == i);
            labels.push((
                f.name(c).to_owned(),
                pos2(l.gutter.right() - 6.0, {
                    let (high, low) = lane_levels(*rect);
                    (high + low) / 2.0
                }),
                Align2::RIGHT_CENTER,
                p.labels.clone(),
                if read { p.ink } else { p.ink_2 },
            ));
        }
    }
    labels
}

/// The top of a label `height` tall, wanted at `top`, moved to the nearer side of the `name` it
/// would cover in `row`; None where the row has no room for it there.
fn clear_of(name: Option<Rangef>, top: f32, height: f32, row: Rangef) -> Option<f32> {
    let Some(name) = name.filter(|n| top < n.max && top + height > n.min) else {
        return Some(top);
    };
    let moved = if top + height / 2.0 < name.center() {
        name.min - height
    } else {
        name.max
    };
    (row.min <= moved && moved + height <= row.max).then_some(moved)
}

/// A label for drawing last: its words, where and how it is anchored, its font and its colour.
type Label = (String, Pos2, Align2, egui::FontId, Color32);

/// Overlaid row `o`'s label and key, in `rect`'s middle at the left of the names column: the label,
/// in ink where the probe reads the row, then a line a trace, its swatch and its channel's name.
fn overlay_key(
    f: &Frame,
    o: &Overlaid,
    rect: Rect,
    read: bool,
    painter: &egui::Painter,
    labels: &mut Vec<Label>,
) {
    let p = f.palette;
    let overlay = &f.overlays[o.overlay];
    let name = |t: usize| f.name(f.traces[t].channel);
    let line = f.layout.label_row;
    let top = rect.center().y - (o.traces.len() + 1) as f32 * line / 2.0;
    let x = f.layout.gutter.left() + 6.0;
    let label = row_label(overlay, o.traces.iter().map(|&(t, _)| name(t)));
    let ink = if read { p.ink } else { p.ink_2 };
    labels.push((
        label,
        pos2(x, top + line / 2.0),
        Align2::LEFT_CENTER,
        p.labels.clone(),
        ink,
    ));
    for (k, &(t, place)) in o.traces.iter().enumerate() {
        let y = top + (k as f32 + 1.5) * line;
        let length = p.swatch(overlay, place);
        swatch(
            painter,
            pos2(x, y),
            length,
            &overlay_pen(f.palette, overlay, place, f.ink, f.pixels_per_point),
        );
        let at = pos2(x + length + KEY_GAP, y);
        labels.push((
            name(t).to_owned(),
            at,
            Align2::LEFT_CENTER,
            p.labels.clone(),
            p.ink_2,
        ));
    }
}

/// Overlaid row `o`'s marks where its traces each take their own scale, at the right of the names
/// column: each trace's top and bottom stacked in the traces' order from the row's top and its
/// foot, the first trace's outermost, its swatch before each.
fn stacked_marks(
    f: &Frame,
    o: &Overlaid,
    rect: Rect,
    painter: &egui::Painter,
    labels: &mut Vec<Label>,
) {
    let p = f.palette;
    let overlay = &f.overlays[o.overlay];
    let right = f.layout.gutter.right() - 6.0;
    let line = f.layout.figure_row;
    let marked: Vec<(usize, (String, String))> = (o.traces.iter())
        .filter_map(|&(t, place)| {
            let row = &f.traces[t];
            let unit = f
                .facts
                .channels
                .get(row.channel)
                .map_or("", |c| c.unit.as_str());
            let m = row.marks?;
            Some((place, format_marks(m.top, m.bottom, m.place, unit)?))
        })
        .collect();
    let width = |text: &str| {
        (painter.layout_no_wrap(text.to_owned(), p.figures.clone(), p.ink_2))
            .size()
            .x
    };
    let widest = (marked.iter())
        .flat_map(|(_, (top, bottom))| [width(top), width(bottom)])
        .fold(0.0, f32::max);
    for (k, (place, (top, bottom))) in marked.into_iter().enumerate() {
        let (a, b) = (
            rect.top() + 1.0 + k as f32 * line,
            rect.bottom() - 1.0 - k as f32 * line,
        );
        let length = p.swatch(overlay, place);
        let pen = overlay_pen(f.palette, overlay, place, f.ink, f.pixels_per_point);
        let x = right - widest - KEY_GAP - length;
        swatch(painter, pos2(x, a + line / 2.0), length, &pen);
        swatch(painter, pos2(x, b - line / 2.0), length, &pen);
        labels.push((
            top,
            pos2(right, a),
            Align2::RIGHT_TOP,
            p.figures.clone(),
            p.ink_2,
        ));
        labels.push((
            bottom,
            pos2(right, b),
            Align2::RIGHT_BOTTOM,
            p.figures.clone(),
            p.ink_2,
        ));
    }
}

/// The trace's band fills, its lines and its dots, as tints of the colour each stretch draws in;
/// its bands' runs where a stretch is `dashed`.
fn trace(f: &Frame, view: &View, row: &TraceRow<'_>, dashed: bool) -> Ink {
    let p = f.palette;
    let mut ink = Ink::default();
    let Some(t) = &row.data else {
        return ink;
    };
    let w = &view.window;
    let mut chain = 0;
    bands(
        &t.pieces(w),
        view,
        |v| row.y_at(v),
        p,
        &mut ink,
        &mut chain,
        dashed,
    );
    if let Some(points) = t.samples {
        let mut line = Vec::new();
        chain += 2;
        let shown = points
            .iter()
            .filter(|s| s.tick >= w.start && s.tick < w.end)
            .count();
        let spaced = shown > 0 && view.width / shown as f32 >= DOT_SPACING;
        let at = |s: &Point| pos2(view.x(s.tick as f64), row.y_at(s.value));
        for run in line_runs(points.iter().map(|s| (s.value, s.joined))) {
            let run = &points[run];
            if let [s] = run {
                // Joined to neither neighbour: it draws alone, as a dot.
                if !spaced {
                    ink.dots.push((at(s), Tint::trace(p, s.flagged)));
                }
                continue;
            }
            // Each segment in the tint of the sample it leaves, whose time it spans.
            let mut tint = Tint::trace(p, run[0].flagged);
            for s in run {
                let q = at(s);
                line.push(q);
                let c = Tint::trace(p, s.flagged);
                if c != tint {
                    ink.line(&mut line, tint, chain);
                    line.push(q);
                    tint = c;
                }
            }
            ink.line(&mut line, tint, chain);
            chain += 1;
        }
        if spaced {
            for s in points.iter().filter(|s| !s.value.is_nan()) {
                ink.dots.push((at(s), Tint::trace(p, s.flagged)));
            }
        }
    }
    ink
}

/// The row of a channel this version can't read holds its place, draws nothing of the channel,
/// and says so (FORMAT.md, "Unavailable channels").
fn unavailable(ui: &Ui, f: &Frame, rect: Rect) {
    let p = f.palette;
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let galley = painter.layout_no_wrap(UNAVAILABLE.into(), p.labels.clone(), p.ink_2);
    let at = pos2(rect.left() + 6.0, rect.center().y - galley.size().y / 2.0);
    painter.galley(at, galley, p.ink_2);
}

/// Digital channel `c`'s lane: its gaps shaded, its levels as lines, and where edges crowd, the
/// band between the levels and each level's rail at the opacities `shade` gives them, each
/// stretch in its pen. Inside the answer's `around`, the answer's columns; past it, the channel's
/// columns over the extent, so a window the answer doesn't yet cover draws its levels too.
fn lane(ui: &Ui, f: &Frame, pens: &Pens, c: usize, rect: Rect, px: f32) {
    let p = f.palette;
    let Some(held) = f.held else { return };
    let Some(at) = held.request.channels.iter().position(|&x| x == c) else {
        return;
    };
    let Some(Drawn::Digital { columns, gaps, .. }) = held.answer.channels.get(at) else {
        return;
    };
    let strip = (held.request.fallbacks.iter())
        .position(|&(x, _)| x == c)
        .and_then(|i| held.answer.fallbacks.get(i));
    let fallback = strip.and_then(|s| match &s.channel {
        Drawn::Digital { columns, gaps, .. } => Some((&s.grid, columns, gaps)),
        _ => None,
    });
    // The parts outside `around` of the fallback's columns it cuts, read again, each a column of
    // its own: before `around`, and after it.
    let cuts: Vec<(Grid, &DigitalColumns, bool)> = (strip.iter())
        .flat_map(|s| &s.cut)
        .filter_map(|x| match &x.channel {
            Drawn::Digital { columns, .. } => Some((
                Grid {
                    x0: x.span.start as f64,
                    per: (x.span.end - x.span.start) as f64,
                    count: 1,
                },
                columns,
                x.span.end <= held.answer.around.start,
            )),
            _ => None,
        })
        .collect();
    let painter = ui.painter().with_clip_rect(rect);
    let (high, low) = lane_levels(rect);
    let view = f.view.shifted(f.shifts.of(c));
    let w = &view.window;
    let a = &held.answer.around;
    // The answer's gaps inside `around`, the fallback's past it, so none is shaded twice.
    let mut shaded: Vec<(i64, i64)> = (gaps.iter())
        .map(|g| (g.start.max(a.start), g.end.min(a.end)))
        .collect();
    if let Some((_, _, outside)) = fallback {
        for g in outside {
            shaded.push((g.start, g.end.min(a.start)));
            shaded.push((g.start.max(a.end), g.end));
        }
    }
    for (from, to) in shaded {
        let (from, to) = (from.max(w.start), to.min(w.end));
        if to <= from {
            continue;
        }
        if let Some((x0, x1)) = across(&view, f.layout.plot, from as f64, to as f64, px) {
            painter.rect_filled(
                Rect::from_min_max(pos2(x0, high), pos2(x1, low)),
                0.0,
                p.attention_fill.gamma_multiply(p.shade),
            );
        }
    }
    let g = &held.answer.grid;
    let mut runs = Vec::with_capacity(5);
    // The fallback's column holding `end`, where a part of it read again stands in for it.
    let cut_at = |fg: &Grid, end: i64, before: bool| {
        let k = ((end as f64 - fg.x0) / fg.per).floor();
        (k >= 0.0)
            .then_some(k as usize)
            .zip(cuts.iter().find(|x| x.2 == before))
    };
    if let Some((fg, fc, _)) = fallback {
        let mut ks = fg.columns_over(w.start, w.end.min(a.start));
        let cut = cut_at(fg, a.start, true).filter(|(k, _)| ks.contains(k));
        if let Some((k, _)) = cut {
            ks.end = k;
        }
        runs.push(Run {
            grid: fg,
            columns: fc,
            ks,
            from: f64::NEG_INFINITY,
            to: a.start as f64,
        });
        if let Some((_, (cg, cc, _))) = cut {
            runs.push(Run::whole(cg, cc));
        }
    }
    runs.push(Run {
        grid: g,
        columns,
        ks: g.columns_over(w.start.max(a.start), w.end.min(a.end)),
        from: f64::NEG_INFINITY,
        to: f64::INFINITY,
    });
    if let Some((fg, fc, _)) = fallback {
        let mut ks = fg.columns_over(w.start.max(a.end), w.end);
        let cut = cut_at(fg, a.end, false).filter(|(k, _)| ks.contains(k));
        if let Some((k, (cg, cc, _))) = cut {
            ks.start = k + 1;
            runs.push(Run::whole(cg, cc));
        }
        runs.push(Run {
            grid: fg,
            columns: fc,
            ks,
            from: a.end as f64,
            to: f64::INFINITY,
        });
    }
    let cut = stretches(f, pens, &pens.plain, c, rect);
    // A lane's geometry follows its line's width: one ink a width its stretches draw at.
    let mut widths: Vec<f32> = Vec::new();
    for (_, pen) in &cut {
        if !widths.contains(&pen.width) {
            widths.push(pen.width);
        }
    }
    let inks: Vec<(Ink, Measured)> = (widths.iter())
        .map(|&width| {
            let ink = lane_ink(f, &view, &runs, rect, px, width);
            let measured = Measured::of(&ink, &cut, |p| p.width == width);
            (ink, measured)
        })
        .collect();
    {
        let _span = tracing::debug_span!("tessellate").entered();
        paint_row(ui, rect, &cut, &inks, |pen| {
            widths.iter().position(|&w| w == pen.width).unwrap_or(0)
        });
    }
    fade(ui, f, c, rect);
}

/// A run of a lane's columns: `ks` of `columns` on `grid`, each across no more of the ticks than
/// `from` to `to`.
struct Run<'a> {
    grid: &'a Grid,
    columns: &'a DigitalColumns,
    ks: Range<usize>,
    from: f64,
    to: f64,
}

impl<'a> Run<'a> {
    /// Every column of `columns` on `grid`, whole.
    fn whole(grid: &'a Grid, columns: &'a DigitalColumns) -> Self {
        Self {
            grid,
            columns,
            ks: 0..grid.count,
            from: f64::NEG_INFINITY,
            to: f64::INFINITY,
        }
    }
}

/// A column as a lane draws it: across `x0` to `x1`, its state, where its edge sits from 0 to 1
/// across it, its look, where a pulse's stroke is, and the run it is in.
struct Col {
    x0: f32,
    x1: f32,
    state: State,
    at: f64,
    look: Look,
    pulse: f32,
    run: usize,
}

/// A lane's levels as lines and its crowded columns as fills, for a line `weight` points wide,
/// from its `runs` in order, across `view`.
fn lane_ink(f: &Frame, view: &View, runs: &[Run], rect: Rect, px: f32, weight: f32) -> Ink {
    let (high, low) = lane_levels(rect);
    let width = f64::from(weight / px);
    let mut cols: Vec<Col> = Vec::with_capacity(runs.iter().map(|r| r.ks.len()).sum());
    for (i, r) in runs.iter().enumerate() {
        let g = r.grid;
        let looks = shade::looks(r.columns, r.ks.clone(), width, g.per, f.facts.timebase);
        for k in r.ks.clone() {
            let start = g.x0 + k as f64 * g.per;
            let pulse = match looks[k] {
                Look::Pulse { at, .. } => view.x(g.x0 + at * g.per),
                _ => 0.0,
            };
            cols.push(Col {
                x0: view.x(start.max(r.from)),
                x1: view.x((g.x0 + (k + 1) as f64 * g.per).min(r.to)),
                state: r.columns.state[k],
                at: r.columns.at[k],
                look: looks[k],
                pulse,
                run: i,
            });
        }
    }
    let mut ink = Ink::default();
    let mut chain = 0;
    let half = weight / 2.0;
    let mut line = Vec::new();
    let mut pen: Option<f32> = None;
    let mut k = 0;
    while k < cols.len() {
        let Col {
            x0, x1, state, at, ..
        } = cols[k];
        match (state, cols[k].look) {
            (State::None, _) => {
                // A gap: the line's dash starts again after it.
                ink.line(&mut line, Tint::FULL, chain);
                chain += 1;
                pen = None;
            }
            (_, Look::Pulse { alpha, .. }) => {
                // As a lone edge: the line in at the level before its first column to its centre,
                // a stroke across the band, and out at the level after its last column.
                let last = (k..cols.len())
                    .take_while(|&j| cols[j].run == cols[k].run && cols[j].look == cols[k].look)
                    .last()
                    .unwrap_or(k);
                let x = cols[k].pulse;
                let before = match state {
                    State::Rise => Some(low),
                    State::Fall => Some(high),
                    _ => pen,
                };
                if let Some(y) = before {
                    if pen != Some(y) {
                        ink.line(&mut line, Tint::FULL, chain);
                        line.push(pos2(x0, y));
                    }
                    step(&mut line, pos2(x, y));
                }
                ink.line(&mut line, Tint::FULL, chain);
                ink.fills.push((
                    Rect::from_min_max(pos2(x - half, high - half), pos2(x + half, low + half)),
                    Tint(alpha as f32, 1.0),
                ));
                let after = match (cols[last].state, cols.get(last + 1).map(|c| c.state)) {
                    (State::Rise, _) => Some(high),
                    (State::Fall, _) => Some(low),
                    (_, Some(State::High | State::Fall)) => Some(high),
                    (_, Some(State::Low | State::Rise)) => Some(low),
                    _ => before,
                };
                pen = after;
                if let Some(y) = after {
                    line.extend([pos2(x, y), pos2(cols[last].x1, y)]);
                }
                k = last + 1;
                continue;
            }
            (
                _,
                Look::Shade {
                    band,
                    high: h,
                    low: l,
                },
            ) => {
                let (band, h, l) = (band as f32, h as f32, l as f32);
                ink.line(&mut line, Tint::FULL, chain);
                pen = None;
                let x1 = x1.max(x0 + px);
                let mut rect = |top: f32, bottom: f32, alpha: f32| {
                    if alpha > 0.0 {
                        ink.fills.push((
                            Rect::from_min_max(pos2(x0, top), pos2(x1, bottom)),
                            Tint(alpha, 1.0),
                        ));
                    }
                };
                rect(high + half, low - half, band);
                rect(high - half, high + half, h);
                rect(low - half, low + half, l);
            }
            (State::Low | State::High, Look::Held(alpha)) => {
                ink.line(&mut line, Tint::FULL, chain);
                pen = None;
                let y = if state == State::High { high } else { low };
                ink.fills.push((
                    Rect::from_min_max(pos2(x0, y - half), pos2(x1.max(x0 + px), y + half)),
                    Tint(alpha as f32, 1.0),
                ));
            }
            (State::Low | State::High, _) => {
                let y = if state == State::High { high } else { low };
                if pen != Some(y) {
                    ink.line(&mut line, Tint::FULL, chain);
                    line.push(pos2(x0, y));
                }
                step(&mut line, pos2(x1, y));
                pen = Some(y);
            }
            (State::Rise | State::Fall, Look::Stroke(alpha)) => {
                let alpha = alpha as f32;
                let (ya, yb) = if state == State::Rise {
                    (low, high)
                } else {
                    (high, low)
                };
                let x = x0 + at as f32 * (x1 - x0);
                if pen != Some(ya) {
                    ink.line(&mut line, Tint::FULL, chain);
                    line.push(pos2(x0, ya));
                }
                step(&mut line, pos2(x, ya));
                if alpha >= 1.0 {
                    line.push(pos2(x, yb));
                } else {
                    // Its levels at full ink, the edge itself at the opacity the model gives it.
                    ink.line(&mut line, Tint::FULL, chain);
                    ink.fills.push((
                        Rect::from_min_max(pos2(x - half, high - half), pos2(x + half, low + half)),
                        Tint(alpha, 1.0),
                    ));
                    line.push(pos2(x, yb));
                }
                line.push(pos2(x1, yb));
                pen = Some(yb);
            }
            (State::Rise | State::Fall | State::Busy, _) => {
                debug_assert!(false, "a changing column is a stroke, a pulse or a shade");
            }
        }
        k += 1;
    }
    ink.line(&mut line, Tint::FULL, chain);
    ink
}

/// The strip: the trace's columns over the extent, stretched across `rect`, with its lost spans
/// shaded under them and the window washed over them.
pub(crate) fn strip(
    ui: &Ui,
    rect: Rect,
    answer: &StripAnswer,
    window: &Range<i64>,
    include_zero: bool,
    p: &Palette,
    trace: Color32,
) {
    let px = 1.0 / ui.ctx().pixels_per_point();
    let painter = ui.painter().with_clip_rect(rect);
    let view = View::new(answer.extent.clone(), rect);
    if let Drawn::Analog { columns, lost, .. } = &answer.channel {
        let c = Columns {
            grid: &answer.grid,
            columns,
            lost,
            cut: &[],
        };
        let mut pieces = Vec::new();
        part(
            &c,
            answer.extent.start,
            answer.extent.end,
            false,
            &mut pieces,
        );
        shade_lost(&painter, &view, rect, lost.iter().cloned(), px, p);
        let raw = pieces
            .iter()
            .map(|piece| (piece.min, piece.max))
            .reduce(|(a, b), (c, d)| (a.min(c), b.max(d)));
        if let Some(raw) = raw {
            let (lo, hi) = fitted(raw, include_zero);
            let y_at = |v: f64| rect.bottom() - ((v - lo) / (hi - lo)) as f32 * rect.height();
            let mut ink = Ink::default();
            bands(&pieces, &view, y_at, p, &mut ink, &mut 0, false);
            let pen = Pen {
                colour: trace,
                width: p.line_weight,
                dash: None,
            };
            let _span = tracing::debug_span!("tessellate").entered();
            paint(
                ui,
                &mut Scratch::new(ui),
                &ink,
                &Measured::of(&ink, &[(rect, &pen)], |_| true),
                &pen,
                rect,
                Draw::Whole,
            );
        }
    }
    if let Some((a, b)) = across(&view, rect, window.start as f64, window.end as f64, px) {
        painter.rect_filled(
            Rect::from_min_max(pos2(a, rect.top()), pos2(b, rect.bottom())),
            0.0,
            p.wash,
        );
    }
}

/// The strip's time axis along `rect`: ticks at its top and their labels under them, over the
/// extent the strip spans.
pub(crate) fn strip_axis(ui: &Ui, rect: Rect, extent: &Range<i64>, timebase: Ratio, p: &Palette) {
    let painter = ui.painter().with_clip_rect(rect);
    let axis = time_axis(
        extent.start as f64,
        extent.end as f64,
        f64::from(rect.width()),
        timebase,
        |s| {
            painter
                .layout_no_wrap(s.to_owned(), p.figures.clone(), p.ink_2)
                .size()
                .x
        },
        AXIS_GAP,
    );
    let tick = Stroke::new(1.0, p.ink_2);
    for t in &axis.ticks {
        let x = rect.left() + t.x as f32;
        painter.line_segment([pos2(x, rect.top()), pos2(x, rect.top() + 3.0)], tick);
        painter.text(
            pos2(x, rect.top() + 3.0),
            Align2::CENTER_TOP,
            &t.label,
            p.figures.clone(),
            p.ink_2,
        );
    }
}

#[cfg(test)]
mod tests {
    use egui::epaint::{ClippedShape, PathShape, TessellationOptions, Tessellator};
    use egui::{Color32, Mesh, Pos2, Rect, Shape, Stroke, Ui, pos2, vec2};
    use escapement_tickwave_view::format::annotations::Role;
    use escapement_tickwave_view::roles::{self, Stretch};

    use super::{
        Draw, Ink, Measured, PROVISIONAL_DASH, Pen, Scratch, Tint, over, paint, paint_row, reach,
        within,
    };

    /// A provisional window's look is the web's: its opacity and its dash, as
    /// `testdata/present/provisional.json` holds them for both views' tests.
    #[test]
    fn a_provisional_window_draws_as_the_shared_file_says() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/present/provisional.json"
        );
        let shared: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let dash: Vec<f32> = (shared["dash"].as_array().unwrap().iter())
            .map(|d| d.as_f64().unwrap() as f32)
            .collect();
        assert_eq!(dash, PROVISIONAL_DASH);
        for visuals in [egui::Visuals::light(), egui::Visuals::dark()] {
            let pale = crate::Palette::from_visuals(&visuals).pale;
            assert_eq!(pale, shared["pale"].as_f64().unwrap() as f32);
        }
    }

    /// The sidecar's paint cut over decoded paint cut apart is the one cut of both in sidecar
    /// order, as the lanes drew them before decoded paint could be provisional; and a stretch is
    /// marked decoded exactly where no sidecar paint draws it.
    #[test]
    fn the_sidecars_paint_over_decoded_paint_cuts_as_both_in_sidecar_order() {
        let role = |name: &str| Role {
            name: name.into(),
            label: name.into(),
            colour: None,
            weight: 0.0,
            dash: None,
        };
        let declared = [role("a"), role("b"), role("c")];
        let mut rng = 0x5eed_u64;
        let mut next = |n: u64| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng % n
        };
        let at = |cut: &[Stretch], px: i64| {
            cut.iter()
                .find(|s| s.px0 <= px && px < s.px1)
                .and_then(|s| s.role)
        };
        for _ in 0..2000 {
            let mut spans = |n: u64| -> Vec<(i64, i64, &str)> {
                (0..next(n))
                    .map(|_| {
                        let a = next(110) as i64 - 5;
                        let b = a + next(40) as i64;
                        (a, b, ["a", "b", "c", "z"][next(4) as usize])
                    })
                    .collect()
            };
            let (decoded, sidecar) = (spans(6), spans(4));
            let both: Vec<_> = decoded.iter().chain(&sidecar).copied().collect();
            let want = roles::stretches(&both, &declared, 0, 100);
            let top = roles::stretches(&sidecar, &declared, 0, 100);
            let got = over(&top, &roles::stretches(&decoded, &declared, 0, 100));
            let mut joined: Vec<Stretch> = Vec::new();
            for &(s, under) in &got {
                assert_eq!(
                    under,
                    s.role.is_some() && at(&top, s.px0).is_none(),
                    "{got:?}"
                );
                match joined.last_mut() {
                    Some(last) if last.role == s.role && last.px1 == s.px0 => last.px1 = s.px1,
                    _ => joined.push(s),
                }
            }
            assert_eq!(joined, want, "{decoded:?} under {sidecar:?}");
            // Neighbours meet, and differ in role or in whose paint it is.
            let alike = |w: &[(Stretch, bool)]| (w[0].0.role, w[0].1) == (w[1].0.role, w[1].1);
            assert!(
                got.windows(2)
                    .all(|w| w[0].0.px1 == w[1].0.px0 && !alike(w))
            );
        }
    }

    /// The alpha `mesh` covers `p` with, where its triangles that hold `p` overlap the most.
    fn cover(mesh: &Mesh, p: Pos2) -> f32 {
        let mut most: f32 = 0.0;
        for t in mesh.indices.as_chunks::<3>().0 {
            let [a, b, c] = t.map(|i| mesh.vertices[i as usize]);
            let d = (b.pos - a.pos).x * (c.pos - a.pos).y - (b.pos - a.pos).y * (c.pos - a.pos).x;
            if d.abs() < 1e-9 {
                continue;
            }
            let u = ((b.pos - p).x * (c.pos - p).y - (b.pos - p).y * (c.pos - p).x) / d;
            let v = ((c.pos - p).x * (a.pos - p).y - (c.pos - p).y * (a.pos - p).x) / d;
            let w = 1.0 - u - v;
            if u >= -1e-6 && v >= -1e-6 && w >= -1e-6 {
                let alpha = |v: egui::epaint::Vertex| f32::from(v.color.a());
                most = most.max(u * alpha(a) + v * alpha(b) + w * alpha(c));
            }
        }
        most
    }

    fn stroke(points: Vec<Pos2>, width: f32) -> Mesh {
        let mut t = Tessellator::new(1.0, TessellationOptions::default(), [1, 1], Vec::new());
        let mut mesh = Mesh::default();
        t.tessellate_path(
            &PathShape::line(points, Stroke::new(width, Color32::RED)),
            &mut mesh,
        );
        mesh
    }

    /// A row's line cut to its points in reach of a clip draws inside it as the whole line does:
    /// a zigzag with corners sharper than a right angle, one just outside either edge.
    #[test]
    fn a_line_cut_to_its_reach_shows_in_the_clip_as_the_whole_line_does() {
        let width = 3.0;
        let line: Vec<Pos2> = (0..100)
            .map(|k| pos2(k as f32 * 2.5, if k % 2 == 0 { 10.0 } else { 40.0 }))
            .collect();
        let clip = Rect::from_min_max(pos2(31.0, 0.0), pos2(61.0, 50.0));
        let reach = reach(width);
        let mut part = Vec::new();
        let (first, cut) = within(&line, clip.left() - reach, clip.right() + reach, &mut part)
            .expect("a part in reach");
        assert!(
            part.len() < line.len() / 2,
            "{} of {} points",
            part.len(),
            line.len()
        );
        // The part starts on the segment into its first point, at the reach's edge.
        assert!(
            (part[0].x - (clip.left() - reach)).abs() < 1e-4,
            "{:?}",
            part[0]
        );
        assert!((line[first - 1].distance(part[0]) - cut).abs() < 1e-4);
        let (whole, cut) = (stroke(line, width), stroke(part, width));
        let mut worst: f32 = 0.0;
        for i in 0..=60 {
            for j in 0..=100 {
                let p = pos2(clip.left() + i as f32 * 0.5, clip.top() + j as f32 * 0.5);
                worst = worst.max((cover(&whole, p) - cover(&cut, p)).abs());
            }
        }
        assert!(worst < 1.0, "an alpha differs by {worst} in the clip");
    }

    #[test]
    fn a_line_wholly_outside_the_reach_has_no_part() {
        let line = [pos2(0.0, 0.0), pos2(5.0, 1.0), pos2(9.0, 0.0)];
        let mut part = Vec::new();
        assert_eq!(within(&line, 10.0, 20.0, &mut part), None);
        assert_eq!(within(&line, -20.0, -10.0, &mut part), None);
        // Wholly inside: the line as it is.
        assert_eq!(within(&line, -1.0, 10.0, &mut part), Some((0, 0.0)));
        assert_eq!(part, line);
    }

    /// What `shapes` show over `size` device pixels at `ppp` a point, premultiplied, at two
    /// samples a pixel each way, nudged off the edges a cut makes, as a renderer with four a pixel
    /// takes them: under each triangle holding a sample inside its shape's clip, rounded to
    /// pixels, one over the last.
    fn raster(shapes: &[ClippedShape], ppp: f32, size: [usize; 2]) -> Vec<[f32; 4]> {
        let (w, h) = (size[0] * 2, size[1] * 2);
        let mut samples = vec![[0.0f32; 4]; w * h];
        for s in shapes {
            let Shape::Mesh(mesh) = &s.shape else {
                continue;
            };
            let c = s.clip_rect;
            let clip = Rect::from_min_max(
                pos2((c.left() * ppp).round(), (c.top() * ppp).round()),
                pos2((c.right() * ppp).round(), (c.bottom() * ppp).round()),
            );
            for t in mesh.indices.as_chunks::<3>().0 {
                let v = t.map(|i| mesh.vertices[i as usize]);
                let p = v.map(|v| pos2(v.pos.x * ppp, v.pos.y * ppp));
                let d = (p[1] - p[0]).x * (p[2] - p[0]).y - (p[1] - p[0]).y * (p[2] - p[0]).x;
                if d.abs() < 1e-12 {
                    continue;
                }
                let lo = |k: usize| p.iter().map(|q| q[k]).fold(f32::INFINITY, f32::min);
                let hi = |k: usize| p.iter().map(|q| q[k]).fold(f32::NEG_INFINITY, f32::max);
                let first = |v: f32| ((v * 2.0).floor().max(0.0)) as usize;
                let last =
                    |v: f32, most: usize| (((v * 2.0).ceil().max(0.0)) as usize + 1).min(most);
                for sy in first(lo(1))..last(hi(1), h) {
                    for sx in first(lo(0))..last(hi(0), w) {
                        let q = pos2((sx as f32 + 0.5123) / 2.0, (sy as f32 + 0.5371) / 2.0);
                        if q.x < clip.left()
                            || q.x >= clip.right()
                            || q.y < clip.top()
                            || q.y >= clip.bottom()
                        {
                            continue;
                        }
                        let area = |a: Pos2, b: Pos2| (a - q).x * (b - q).y - (a - q).y * (b - q).x;
                        let w3 = [
                            area(p[1], p[2]) / d,
                            area(p[2], p[0]) / d,
                            area(p[0], p[1]) / d,
                        ];
                        if w3.iter().any(|&w| w < 0.0) {
                            continue;
                        }
                        let at = &mut samples[sy * w + sx];
                        let colour: [f32; 4] = std::array::from_fn(|ch| {
                            (0..3)
                                .map(|k| f32::from(v[k].color[ch]) * w3[k])
                                .sum::<f32>()
                                / 255.0
                        });
                        for ch in 0..4 {
                            at[ch] = colour[ch] + at[ch] * (1.0 - colour[3]);
                        }
                    }
                }
            }
        }
        let pixel = |x: usize, y: usize| {
            let at = |dx: usize, dy: usize| samples[(2 * y + dy) * w + 2 * x + dx];
            let four = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
            std::array::from_fn(|ch| four.iter().map(|s| s[ch]).sum::<f32>() / 4.0)
        };
        (0..size[1])
            .flat_map(|y| (0..size[0]).map(move |x| (x, y)))
            .map(|(x, y)| pixel(x, y))
            .collect()
    }

    /// The shapes `draw` paints in a frame `size` points wide at `ppp` pixels a point.
    fn frame(ppp: f32, size: [f32; 2], draw: impl Fn(&Ui)) -> Vec<ClippedShape> {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(ppp);
        let raw = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(size[0], size[1]))),
            ..Default::default()
        };
        ctx.run_ui(raw(), |_| {}).textures_delta.clear();
        let mut out = ctx.run_ui(raw(), |ui| draw(ui));
        out.textures_delta.clear();
        out.shapes
    }

    /// A row's solid stretches drawn a pen at a time, a mesh of fills a pen cut to its stretches
    /// and each stretch's lines and dots alone, show as each stretch drawn alone in its clip,
    /// neighbours in one solid pen as one: a digital level crowded past a pixel an edge, a zigzag
    /// sharper than a right angle, a slope, fills and dots, in three pens, a fourth alike the
    /// first, and a dashed one drawn alone.
    #[test]
    fn a_rows_solid_stretches_drawn_a_pen_at_a_time_show_as_each_alone_in_its_clip() {
        let mut rng = 0x5eed_u64;
        let mut next = |n: u64| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng % n
        };
        let size = [300.0f32, 60.0];
        let rect = Rect::from_min_max(pos2(4.3, 2.0), pos2(290.7, 58.0));
        let solid = |colour, width| Pen {
            colour,
            width,
            dash: None,
        };
        let pens = [
            solid(Color32::from_rgb(0, 200, 0), 1.0),
            solid(Color32::from_rgb(0, 0, 230), 2.0),
            solid(Color32::from_rgb(230, 40, 0), 1.5),
            solid(Color32::from_rgb(0, 200, 0), 1.0),
            Pen {
                colour: Color32::from_rgb(230, 0, 230).gamma_multiply(0.35),
                width: 1.0,
                dash: Some(PROVISIONAL_DASH.to_vec()),
            },
        ];
        let mut ink = Ink::default();
        // A level stepping between two rails, edges from a third of a point to eight apart, in
        // three lines along one chain.
        let mut x = rect.left() - 6.0;
        let mut high = false;
        let mut level = Vec::new();
        while x < rect.right() + 6.0 {
            let y = if high { 12.0 } else { 26.0 };
            level.push(pos2(x, y));
            x += 0.3 + next(80) as f32 / 10.0;
            level.push(pos2(x, y));
            high = !high;
            if next(40) == 0 {
                ink.line(&mut level, Tint::FULL, 0);
                x += 4.0;
            }
        }
        ink.line(&mut level, Tint::FULL, 0);
        let mut zigzag: Vec<Pos2> = (0..60)
            .map(|k| pos2(60.0 + k as f32 * 2.5, if k % 2 == 0 { 30.0 } else { 54.0 }))
            .collect();
        ink.line(&mut zigzag, Tint(0.35, 1.0), 1);
        let mut slope: Vec<Pos2> = (0..400)
            .map(|k| pos2(k as f32 * 0.75, 40.0 + 10.0 * (k as f32 / 9.0).sin()))
            .collect();
        ink.line(&mut slope, Tint::FULL, 2);
        // Short lines, each ending near a stretch's edge somewhere.
        let mut x = rect.left();
        while x < rect.right() {
            let length = 1.0 + next(50) as f32 / 10.0;
            let mut short = vec![pos2(x, 44.0), pos2(x + length, 44.0)];
            ink.line(&mut short, Tint::FULL, 3);
            x += length + 0.5 + next(25) as f32 / 10.0;
        }
        for _ in 0..30 {
            let a = next(290) as f32 + next(10) as f32 / 10.0;
            let r = Rect::from_x_y_ranges(a..=a + 0.4 + next(300) as f32 / 10.0, 14.0..=24.0);
            ink.fills.push((r, Tint(1.0, 0.3)));
        }
        for _ in 0..40 {
            let q = pos2(next(2900) as f32 / 10.0, 30.0 + next(200) as f32 / 10.0);
            ink.dots.push((q, Tint::FULL));
        }
        for ppp in [1.0f32, 1.5] {
            // Stretches of a column to a dozen, in pens picked at random.
            let w = (rect.width() * ppp).round() as i64;
            let x = |px: i64| rect.left() + px as f32 / ppp;
            let mut cut: Vec<(Rect, &Pen)> = Vec::new();
            let mut k = 0;
            while k < w {
                let end = (k + 1 + next(12) as i64).min(w);
                let clip = Rect::from_x_y_ranges(x(k)..=x(end), rect.y_range());
                cut.push((clip, &pens[next(pens.len() as u64) as usize]));
                k = end;
            }
            let measured = Measured::of(&ink, &cut, |_| true);
            let inks = [(ink, measured)];
            let mut stretches: Vec<(Rect, &Pen)> = Vec::new();
            for &(clip, pen) in &cut {
                match stretches.last_mut() {
                    Some((last, p)) if pen.dash.is_none() && *p == pen => *last = last.union(clip),
                    _ => stretches.push((clip, pen)),
                }
            }
            let alone = frame(ppp, size, |ui| {
                let mut s = Scratch::new(ui);
                for &(clip, pen) in &stretches {
                    paint(
                        ui,
                        &mut s,
                        &inks[0].0,
                        &inks[0].1,
                        pen,
                        clip,
                        Draw::Reaching,
                    );
                }
            });
            let together = frame(ppp, size, |ui| paint_row(ui, rect, &cut, &inks, |_| 0));
            [ink] = inks.map(|(i, _)| i);
            // A mesh of fills a solid look, clipped to the row.
            let looks = 3;
            let row = together.iter().filter(|s| s.clip_rect == rect).count();
            assert_eq!(row, looks, "at {ppp} a point");
            let pixels = [(size[0] * ppp) as usize, (size[1] * ppp) as usize];
            let (a, b) = (raster(&alone, ppp, pixels), raster(&together, ppp, pixels));
            assert!(
                a.iter().filter(|p| p[3] > 0.2).count() > pixels[0] * 10,
                "little drawn at {ppp} a point"
            );
            let (mut worst, mut at) = (0.0f32, 0);
            for (i, (p, q)) in a.iter().zip(&b).enumerate() {
                let most = (0..4).map(|ch| (p[ch] - q[ch]).abs()).fold(0.0, f32::max);
                if most > worst {
                    (worst, at) = (most, i);
                }
            }
            // A unit of a channel: a cut corner's colour is rounded to one.
            assert!(
                worst <= 1.0 / 255.0,
                "{worst} apart at pixel {:?} at {ppp} a point: {:?} alone, {:?} together",
                (at % pixels[0], at / pixels[0]),
                a[at],
                b[at]
            );
        }
    }

    /// Each stretch of a row, drawn alone, draws the lines, fills and dots that reach into it, in
    /// the row's order, and no other, as each one's span held to the stretch says: over many
    /// stretches, with parts that end or start exactly on a stretch's edge, and over two.
    #[test]
    fn a_stretch_drawn_alone_draws_each_part_reaching_into_it_in_the_rows_order() {
        let mut rng = 0x5eed_u64;
        let mut next = |n: u64| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng % n
        };
        // Edges on whole points, so a part can end exactly on one.
        let rect = Rect::from_min_max(pos2(4.5, 2.0), pos2(290.5, 58.0));
        let pen = Pen {
            colour: Color32::from_rgb(0, 200, 0),
            width: 2.0,
            dash: None,
        };
        let x = |px: i64| rect.left() + px as f32;
        let mut many = vec![0];
        while *many.last().unwrap() < 286 {
            many.push((many.last().unwrap() + 1 + next(12) as i64).min(286));
        }
        for columns in [many, vec![0, 143, 286]] {
            let cut: Vec<Rect> = (columns.windows(2))
                .map(|w| Rect::from_x_y_ranges(x(w[0])..=x(w[1]), rect.y_range()))
                .collect();
            // Each part's span, by kind: a line, a fill or a dot, at its place in the ink.
            let (mut lines, mut fills, mut dots) = (Vec::new(), Vec::new(), Vec::new());
            for k in 0..40 {
                let a = next(3000) as f32 / 10.0 - 5.0;
                let length = match k % 4 {
                    0 => 30.0 + next(600) as f32 / 10.0,
                    _ => 0.5 + next(80) as f32 / 10.0,
                };
                lines.push((a, a + length));
            }
            for _ in 0..16 {
                let a = next(2900) as f32 / 10.0;
                fills.push((a, a + 0.4 + next(300) as f32 / 10.0));
                dots.push(next(2900) as f32 / 10.0);
            }
            // Ending and starting exactly on some of the edges inside the row.
            for &c in columns[1..columns.len() - 1].iter().step_by(4) {
                let e = x(c);
                lines.extend([(e - 3.0, e), (e, e + 3.0)]);
                fills.extend([(e - 2.0, e), (e, e + 2.0)]);
                dots.extend([e - super::DOT_RADIUS, e + super::DOT_RADIUS]);
            }
            let (nl, nf) = (lines.len(), fills.len());
            let n = nl + nf + dots.len();
            let colour = |k: usize| Tint((k + 1) as f32 / (n + 1) as f32, 1.0).of(pen.colour);
            let mut ink = Ink::default();
            for (k, &(a, b)) in lines.iter().enumerate() {
                let mut line = vec![pos2(a, 20.0), pos2((a + b) / 2.0, 30.0), pos2(b, 20.0)];
                ink.line(
                    &mut line,
                    Tint((k + 1) as f32 / (n + 1) as f32, 1.0),
                    k as u32,
                );
            }
            for (k, &(a, b)) in fills.iter().enumerate() {
                let r = Rect::from_x_y_ranges(a..=b, 14.0..=24.0);
                ink.fills
                    .push((r, Tint((nl + k + 1) as f32 / (n + 1) as f32, 1.0)));
            }
            for (k, &q) in dots.iter().enumerate() {
                let t = Tint((nl + nf + k + 1) as f32 / (n + 1) as f32, 1.0);
                ink.dots.push((pos2(q, 40.0), t));
            }
            let spans: Vec<(f32, f32)> = (lines.iter().copied())
                .chain(fills.iter().copied())
                .chain(
                    dots.iter()
                        .map(|&q| (q - super::DOT_RADIUS, q + super::DOT_RADIUS)),
                )
                .collect();
            let of: std::collections::HashMap<Color32, usize> =
                (0..n).map(|k| (colour(k), k)).collect();
            assert_eq!(of.len(), n, "a tint a part");
            let stretches: Vec<(Rect, &Pen)> = cut.iter().map(|&clip| (clip, &pen)).collect();
            let measured = Measured::of(&ink, &stretches, |_| true);
            let shapes = frame(1.0, [300.0, 60.0], |ui| {
                let mut s = Scratch::new(ui);
                for clip in &cut {
                    paint(ui, &mut s, &ink, &measured, &pen, *clip, Draw::Reaching);
                }
            });
            let (mut drawn, mut across) = (0, 0);
            for clip in &cut {
                let want: Vec<usize> = (0..n)
                    .filter(|&k| spans[k].1 >= clip.left() && spans[k].0 <= clip.right())
                    .collect();
                let mut got = Vec::new();
                for s in shapes.iter().filter(|s| s.clip_rect == *clip) {
                    let Shape::Mesh(mesh) = &s.shape else {
                        continue;
                    };
                    // Each part as it first shows in the mesh: in the row's order.
                    let mut firsts: Vec<usize> = Vec::new();
                    for v in &mesh.vertices {
                        if let Some(&k) = of.get(&v.color)
                            && !firsts.contains(&k)
                        {
                            firsts.push(k);
                        }
                    }
                    assert!(firsts.is_sorted(), "{firsts:?} in {:?}", clip.x_range());
                    got.extend(firsts);
                }
                got.sort_unstable();
                assert_eq!(got, want, "in {:?}", clip.x_range());
                drawn += want.len();
                across += want.iter().filter(|&&k| spans[k].0 < clip.left()).count();
            }
            // Enough parts, and enough from before a stretch's left edge, that one missed shows.
            assert!(
                drawn > 2 * cut.len() && across >= cut.len(),
                "{drawn} and {across} over {}",
                cut.len()
            );
        }
    }
}
