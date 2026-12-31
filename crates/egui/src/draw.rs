//! The shapes a graph draws each frame, from the latest answer mapped to the window on screen.

use std::ops::Range;

use egui::epaint::{CircleShape, PathShape, Tessellator};
use egui::{Align2, Color32, FontId, Mesh, Pos2, Rangef, Rect, Shape, Stroke, Ui, pos2};
#[cfg(feature = "decode")]
use escapement_tickwave_view::Answer;
use escapement_tickwave_view::axis::{AxisTick, time_axis};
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

use crate::layout::{
    KEY_GAP, Layout, Name, Overlaid, Part, Shift, Shifts, View, row_label, shown_name,
};
use crate::notes::{CitedMarker, Drawing, WrittenNote};
use crate::palette::{PROVISIONAL_DASH, Palette, SMALLER};
use crate::rows::Row;
use crate::viewer::{Facts, Held};

mod right_scale;

/// A lane's high level sits this far under its top, and its low level this far over its foot.
const LANE_PAD: f32 = 3.0;
const LANE_FOOT: f32 = 7.0;

/// The heights of a lane's high and low levels in `rect`: what its lines are drawn at, and what a
/// pulse's marks sit inside.
pub(crate) fn lane_levels(rect: Rect) -> (f32, f32) {
    (rect.top() + LANE_PAD, rect.bottom() - LANE_FOOT)
}
const DOT_RADIUS: f32 = 2.5;
/// How wide the line of a digital channel being made is.
#[cfg(feature = "decode")]
const MADE_WEIGHT: f32 = 2.0;
/// Single samples get a dot each once they stand this many points apart.
const DOT_SPACING: f32 = 6.0;
pub(crate) const AXIS_GAP: f64 = 16.0;
/// What the row of a channel this version can't read says, as the web view's `UNAVAILABLE`.
pub(crate) const UNAVAILABLE: &str = "unavailable to this version";
/// A key's entry: its line this long, then this far to its label, and entries this far apart.
const SWATCH: f32 = 18.0;
pub(crate) const SWATCH_GAP: f32 = 5.0;
const ROLE_GAP: f32 = 12.0;
/// How far a scale's figures end left of the plot.
const FIGURES_OFF: f32 = 6.0;
/// How far a handle's focus ring reaches into a row.
const HANDLE_CLEAR: f32 = 4.0;
/// The opacity of the surface over the part of a channel a trim leaves out, as the web view's.
const FADE: f32 = 0.7;
/// The same of a row whose channel isn't taken.
const PALE: f32 = 0.6;
/// A pulse's span marks: how far inside the lane's levels, as the web's sit, and their heads'
/// length.
const MARK_OFF: f32 = 3.0;
const ARROW: f32 = 5.0;
/// How far apart the hatch of what isn't decoded yet is.
const HATCH: f32 = 6.0;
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
        let Drawn::Analog {
            columns,
            samples,
            lost,
            ..
        } = held.drawn(channel)?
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
    /// The analysis only counts its items over the window: what none of `paints` covers of its
    /// channels, it doesn't say who drives, and draws in grey rather than in the trace's colour,
    /// which is a role's too.
    pub counted: bool,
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
    pub shift: Shift,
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

/// The row the probe reads, its name in ink, and what the reading marks in it.
pub(crate) struct Read<'a> {
    pub row: Row,
    pub rect: Rect,
    /// Whether the row is washed across the plot: not where the reading sits inside it.
    pub wash: bool,
    /// The spots an analog reading reads, at `x`, each on its trace by its index.
    pub x: f32,
    pub spots: &'a [(usize, Spot)],
    /// The pulse a lane's reading measures.
    pub mark: Option<Mark>,
}

/// What a frame draws from.
pub(crate) struct Frame<'a> {
    /// The graph's part of what the host shows; the painter reaches the rows alone.
    pub visible: Rect,
    pub layout: &'a Layout,
    /// The rows it draws this time.
    pub part: Part,
    pub view: &'a View,
    pub traces: &'a [TraceRow<'a>],
    pub named_traces: bool,
    pub palette: &'a Palette,
    pub facts: &'a Facts,
    pub held: Option<&'a Held>,
    pub lanes: &'a [usize],
    /// Between the cursors, washed.
    pub stretch: Option<&'a Range<i64>>,
    /// A span pointed at elsewhere, washed and edged.
    pub lit: Option<&'a Range<i64>>,
    /// The trace's colour: the palette's, else the recording's stored one, else ink.
    pub ink: Color32,
    /// The paint roles the sidecar declares, in order, then the written note's and the decoders' it
    /// does not, and the sidecar's paints over the answer's span.
    pub roles: &'a [Role],
    pub paints: &'a [Paint],
    /// The note being written, which paints as the sidecar's do.
    pub written: Option<&'a WrittenNote>,
    pub decoded: Decoded<'a>,
    pub pixels_per_point: f32,
    /// Where the Live toggle sits, which the axis's labels keep clear of.
    pub live: Option<Rect>,
    pub read: Option<Read<'a>>,
    /// The lane of notes as the frame draws it, the rules for its notes under the rows.
    pub notes: Option<Drawing<'a>>,
    /// The overlays the layout's overlaid rows draw.
    pub overlays: &'a [Overlay],
    /// Each channel's move since the answer held was read: a lane draws it moved by it, and a
    /// paint on that channel alone with it.
    pub shifts: &'a Shifts,
    /// Each channel's kept span on the axis: its row fades outside it.
    pub fades: &'a [(usize, Range<i64>)],
    /// The channels whose rows are drawn pale (`Graph::taking`).
    pub pale: &'a [usize],
    /// The names the rows show channels under (`Graph::names`).
    pub names: &'a [(usize, &'a str)],
    /// The span of the item selected, which the column reads at, washed as the stretch between the
    /// cursors is.
    pub item: Option<&'a Range<i64>>,
    /// The row, by the first of its traces, that has the flags of a digital channel's levels at its
    /// scale, and where those begin: its readings keep clear of them.
    pub flags: Option<(usize, f32)>,
}

impl Frame<'_> {
    /// The name drawn for channel `c`.
    pub(crate) fn name(&self, c: usize) -> &str {
        shown_name(self.names, self.facts, c)
    }

    /// That, and the whole one.
    pub(crate) fn named(&self, c: usize) -> Name<'_> {
        Name::of(self.names, self.facts, c)
    }

    /// Whether row `r`, an overlaid one by its first trace, is one it draws this time.
    pub(crate) fn draws(&self, r: Row) -> bool {
        self.part == Part::Whole || self.layout.part_of(r) == self.part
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
    painter.extend(lost_bands(view, rect, lost, px, p));
}

/// `shade_lost`'s bands.
fn lost_bands(
    view: &View,
    rect: Rect,
    lost: impl IntoIterator<Item = Range<i64>>,
    px: f32,
    p: &Palette,
) -> Vec<Shape> {
    let mut bands: Vec<(f32, f32)> = Vec::new();
    for r in lost {
        if let Some((a, b)) = across(view, rect, r.start as f64, r.end as f64, px) {
            match bands.last_mut() {
                Some(last) if a - last.1 < px => last.1 = last.1.max(b),
                _ => bands.push((a, b)),
            }
        }
    }
    let shade = p.attention_fill.gamma_multiply(p.shade);
    (bands.into_iter())
        .map(|(a, b)| Shape::rect_filled(Rect::from_x_y_ranges(a..=b, rect.y_range()), 0.0, shade))
        .collect()
}

/// The parts of `rect` outside channel `c`'s kept span, or all of it where the channel isn't taken,
/// faded under the surface.
fn fade(ui: &Ui, f: &Frame, c: usize, rect: Rect) {
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    if f.pale.contains(&c) {
        painter.rect_filled(rect, 0.0, f.palette.surface.gamma_multiply(PALE));
        return;
    }
    let Some((_, kept)) = f.fades.iter().find(|k| k.0 == c) else {
        return;
    };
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

/// One column of an analog trace as it draws: its box, from its greatest value down to its least,
/// and whether it draws on from the column before.
#[derive(Clone, Copy)]
struct Column {
    rect: Rect,
    tint: Tint,
    joined: bool,
}

/// What a row draws, each part a tint of the colour its stretch draws in: rectangles filled, an
/// analog trace's columns, polylines, and dots. Each polyline is on a chain: a line through
/// samples, or a lane's levels, from one run of data to the next gap. A dash runs on along a chain.
#[derive(Default)]
struct Ink {
    fills: Vec<(Rect, Tint)>,
    /// In order along x, which a dash cuts them along: they have no line to dash along.
    columns: Vec<Column>,
    /// The opacity of `columns` between their ends, which draw as lines where it is under 1.
    fill: f32,
    lines: Vec<(Vec<Pos2>, Tint, u32)>,
    dots: Vec<(Pos2, Tint)>,
}

impl Ink {
    /// `pieces`, a column each, their values at `y_at`. Where the trace runs on in another tint, the
    /// new one starts with a column of no width as tall as the last: the wall between them.
    fn of(pieces: &[Piece], view: &View, y_at: impl Fn(f64) -> f32, p: &Palette) -> Self {
        let mut columns: Vec<Column> = Vec::with_capacity(pieces.len());
        for c in pieces {
            let tint = Tint::trace(p, c.pale);
            let x = Rangef::new(view.x(c.from), view.x(c.to));
            if let Some(last) = columns.last().filter(|l| c.joined && l.tint != tint) {
                columns.push(Column {
                    rect: Rect::from_x_y_ranges(Rangef::point(x.min), last.rect.y_range()),
                    tint,
                    joined: false,
                });
            }
            columns.push(Column {
                rect: Rect::from_x_y_ranges(x, y_at(c.max)..=y_at(c.min)),
                tint,
                joined: c.joined,
            });
        }
        Self {
            columns,
            fill: p.fill,
            ..Self::default()
        }
    }

    /// Takes the line through `points`, their values at `y_at`, with a dot on each where they stand
    /// far enough apart.
    fn samples(&mut self, points: &[Point], view: &View, y_at: impl Fn(f64) -> f32, p: &Palette) {
        let w = &view.window;
        let mut line = Vec::new();
        let mut chain = 0;
        let shown = points
            .iter()
            .filter(|s| s.tick >= w.start && s.tick < w.end)
            .count();
        let spaced = shown > 0 && view.width / shown as f32 >= DOT_SPACING;
        let at = |s: &Point| pos2(view.x(s.tick as f64), y_at(s.value));
        for run in line_runs(points.iter().map(|s| (s.value, s.joined))) {
            let run = &points[run];
            if let [s] = run {
                // Joined to neither neighbour: it draws alone, as a dot.
                if !spaced {
                    self.dots.push((at(s), Tint::trace(p, s.flagged)));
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
                    self.line(&mut line, tint, chain);
                    line.push(q);
                    tint = c;
                }
            }
            self.line(&mut line, tint, chain);
            chain += 1;
        }
        if spaced {
            for s in points.iter().filter(|s| !s.value.is_nan()) {
                self.dots.push((at(s), Tint::trace(p, s.flagged)));
            }
        }
    }

    /// Takes a line over the columns that hold nothing, from each of `pieces` to the next, where a
    /// channel has fewer samples than columns: not over what was `lost`, nor where a sample is no number
    /// and two stand further apart than the others do.
    fn between(
        &mut self,
        pieces: &[Piece],
        lost: &[Range<i64>],
        view: &View,
        y_at: impl Fn(f64) -> f32,
        p: &Palette,
    ) {
        let step = |[a, b]: &[Piece; 2]| b.from - a.from;
        let Some(most) = (pieces.array_windows().map(step)).reduce(f64::min) else {
            return;
        };
        // Samples as far apart in time are so to within a column.
        let most = most + 1.5 * (pieces[0].to - pieces[0].from);
        let over = |[a, b]: &[Piece; 2]| {
            let was = |l: &Range<i64>| (l.start as f64) < b.from && l.end as f64 > a.to;
            b.from > a.to && step(&[*a, *b]) < most && !lost.iter().any(was)
        };
        for (chain, pair) in (0..).zip(pieces.array_windows().filter(|w| over(w))) {
            let [a, b] = pair;
            let middle = |c: &Piece| view.x((c.from + c.to) / 2.0);
            let from = b.min.clamp(a.min, a.max);
            let line = [(a, from), (b, from.clamp(b.min, b.max))];
            let mut line = line.map(|(c, v)| pos2(middle(c), y_at(v))).to_vec();
            self.line(&mut line, Tint::trace(p, a.pale), chain);
        }
    }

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

    /// Each line's points' x and its chain's length there, flat: where a dash's phase is
    /// (`roles::length_at`).
    fn lengths(&self) -> Vec<Vec<f64>> {
        let mut along: std::collections::HashMap<u32, f64> = std::collections::HashMap::new();
        (self.lines.iter())
            .map(|(points, _, chain)| {
                let mut length = *along.get(chain).unwrap_or(&0.0);
                let mut flat = Vec::with_capacity(points.len() * 2);
                for (i, q) in points.iter().enumerate() {
                    if i > 0 {
                        length += f64::from(points[i - 1].distance(*q));
                    }
                    flat.extend([f64::from(q.x), length]);
                }
                along.insert(*chain, length);
                flat
            })
            .collect()
    }
}

/// What each stretch of a row reads of its ink, worked out once for the row: where its lines,
/// fills and dots lie along x, and, where a stretch dashes, each line's lengths along its chain
/// (`Ink::lengths`) and each chain's lines.
struct Measured {
    lines: Spans,
    fills: Spans,
    dots: Spans,
    /// Whether a stretch the ink is drawn for dashes: `lengths` and `chains` are measured then.
    dashed: bool,
    lengths: Vec<Vec<f64>>,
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

    /// How long `chain` is up to `x` across.
    fn length_at(&self, chain: &u32, x: f32) -> f64 {
        let paths: Vec<&[f64]> = (self.chains.get(chain).into_iter().flatten())
            .map(|&j| self.lengths[j].as_slice())
            .collect();
        roles::length_at(&paths, f64::from(x))
    }

    /// The chain's length where a part of line `i` starts, at `start` of it (`within`).
    fn along(&self, i: usize, start: (usize, f32)) -> f64 {
        let flat = &self.lengths[i];
        match start {
            (0, _) => flat[1],
            (first, cut) => flat[2 * first - 1] + f64::from(cut),
        }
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

impl Pen {
    /// A solid line.
    pub(crate) fn plain(colour: Color32, width: f32) -> Self {
        Self {
            colour,
            width,
            dash: None,
        }
    }

    #[cfg(feature = "decode")]
    pub(crate) fn width(&self) -> f32 {
        self.width
    }

    /// `dash` is in line widths. A host's line weight may be tiny: a dash whose period is under a
    /// device pixel, `ppp` of them a point, would cut a row into more pieces than it has pixels, and
    /// shows as solid anyway, so it is.
    pub(crate) fn new(colour: Color32, width: f32, dash: Dash, ppp: f32) -> Self {
        let dash = match dash {
            Dash::Solid => None,
            Dash::Pattern(d) => Some(d.iter().map(|&x| x as f32 * width).collect::<Vec<f32>>()),
        };
        Self {
            colour,
            width,
            dash: dash.filter(|d| d.iter().sum::<f32>() * ppp >= 1.0),
        }
    }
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
    /// How wide the tessellator makes a line's soft edge, in points.
    soft: f32,
    path: PathShape,
    part: Vec<Pos2>,
    at: Vec<u32>,
    origins: std::collections::HashMap<u32, f64>,
    fills: Mesh,
    mesh: Mesh,
}

impl Scratch {
    fn new(ui: &Ui) -> Self {
        let options = ui.ctx().tessellation_options(|o| *o);
        let soft = match options.feathering {
            true => options.feathering_size_in_pixels / ui.ctx().pixels_per_point(),
            false => 0.0,
        };
        Self {
            t: tessellator(ui),
            soft,
            path: PathShape::line(Vec::new(), Stroke::NONE),
            part: Vec::new(),
            at: Vec::new(),
            origins: std::collections::HashMap::new(),
            fills: Mesh::default(),
            mesh: Mesh::default(),
        }
    }

    /// `ink`'s columns in reach of `clip` in `pen`, a run of joined ones at a time. A dash cuts them
    /// along x (`dash_cuts`).
    fn columns(&mut self, ink: &Ink, pen: &Pen, clip: Rect) {
        let reach = reach(pen.width);
        let near = meeting(&ink.columns, clip.left() - reach, clip.right() + reach);
        for run in near.chunk_by(|_, next| next.joined) {
            let Some(pattern) = &pen.dash else {
                self.run(run, ink.fill, pen);
                continue;
            };
            for (a, b) in dash_cuts(run, pattern, pen.width, clip) {
                let mut cut = meeting(run, a, b).to_vec();
                for c in &mut cut {
                    c.rect = c.rect.intersect(Rect::everything_right_of(a).with_max_x(b));
                }
                self.run(&cut, ink.fill, pen);
            }
        }
    }

    /// `run`, columns joined each to the one before in one tint: a band in full ink, or at `fill`
    /// under a line along its tops and one along its feet.
    fn run(&mut self, run: &[Column], fill: f32, pen: &Pen) {
        let Some(&Column { tint, .. }) = run.first() else {
            return;
        };
        let ink = tint.of(pen.colour);
        if fill >= 1.0 {
            band(run, ink, pen.width, self.soft, &mut self.mesh);
            return;
        }
        for c in run {
            (self.fills).add_colored_rect(c.rect, Tint(tint.0, fill).of(pen.colour));
        }
        for end in [Rect::top, Rect::bottom] {
            let mut line = run.to_vec();
            for c in &mut line {
                c.rect = Rect::from_x_y_ranges(c.rect.x_range(), Rangef::point(end(&c.rect)));
            }
            band(&line, ink, pen.width, self.soft, &mut self.mesh);
        }
    }
}

/// Those of `columns` that reach into `lo` to `hi`.
fn meeting(columns: &[Column], lo: f32, hi: f32) -> &[Column] {
    let from = columns.partition_point(|c| c.rect.right() <= lo);
    let to = columns.partition_point(|c| c.rect.left() < hi);
    &columns[from..to.max(from)]
}

/// Where a dash cuts `run`, `pattern` the dash and gap lengths in points of a line `width` wide,
/// clipped to `clip`: each dash from where the run starts or the clip does, as a dashed line's
/// phase runs; and each column taller than the line whole, its line's edges with it, so an edge
/// or a spike in a gap of the dash still draws (`overlay::dash_runs`). A column's height takes in
/// its join to the one before.
fn dash_cuts(run: &[Column], pattern: &[f32], width: f32, clip: Rect) -> Vec<(f32, f32)> {
    let (first, last) = (run[0].rect, run[run.len() - 1].rect);
    let a = f64::from(first.left().max(clip.left()));
    let b = f64::from(last.right().min(clip.right()));
    let steep = (0..run.len()).filter_map(|k| {
        let r = run[k].rect;
        let tall = run[k.saturating_sub(1)].rect.union(r).height();
        let (from, to) = (r.left() - width / 2.0 - 1.0, r.right() + width / 2.0 + 1.0);
        (tall > width).then_some((f64::from(from), f64::from(to)))
    });
    let pattern: Vec<f64> = pattern.iter().map(|&x| f64::from(x)).collect();
    (overlay::dash_runs(a, b, &pattern, steep).into_iter())
        .map(|(a, b)| (a as f32, b as f32))
        .collect()
}

/// Draws `run`, columns joined each to the one before, into `mesh` in `ink`, as a line `width` wide
/// along their tops and one along their feet would show with all between filled: solid to near half
/// a line's width above and below them and off each step, and from there fading to nothing over
/// `soft`, a pixel. It ends sharp where its first and last columns do, so a gap beside it, data
/// lost, shows as wide as it is.
///
/// The mesh is a ladder laid along x, each rung crossing the band at four points: nothing, ink,
/// ink, nothing. Where the band's top or foot moves, two rungs stand in one place, one as tall as
/// it was and one as it gets. The rungs are upright, and none is left of the one before, so the
/// band's inside is covered once, whatever `ink` lets through; only in a dip narrower than `soft`
/// does the fade off one side reach the other.
fn band(run: &[Column], ink: Color32, width: f32, soft: f32, mesh: &mut Mesh) {
    let (Some(first), Some(last)) = (run.first(), run.last()) else {
        return;
    };
    let start = first.rect.left();
    // A run narrower than a pixel could miss every pixel's middle.
    let end = last.rect.right().max(start + soft);
    let solid = ((width - soft) / 2.0).max(0.0);
    // The columns whose line's solid part reaches `x`, in column `k` or at its side; and how tall
    // they make the band there.
    let near = |k: usize, x: f32| {
        let before = (run[..k].iter().rev()).take_while(|c| c.rect.right() + solid >= x);
        let after = (run[k..].iter()).take_while(|c| c.rect.left() - solid <= x);
        &run[k - before.count()..k + after.count()]
    };
    let tall =
        |near: &[Column]| (near.iter()).fold(Rangef::NOTHING, |y, c| y.union(c.rect.y_range()));
    let from = mesh.vertices.len() as u32;
    // A rung at `x` over `y`, and which way the fade leans off its top and its foot, as it does
    // round a corner: left (-1) or right (1), but never past the band's ends.
    let mut rung = |x: f32, y: Rangef, lean: [f32; 2]| {
        let (min, max) = (y.min - solid, y.max + solid);
        let [top, foot] = lean.map(|l| (x + l * soft).max(start).min(end));
        mesh.colored_vertex(pos2(top, min - soft), Color32::TRANSPARENT);
        mesh.colored_vertex(pos2(x, min), ink);
        mesh.colored_vertex(pos2(x, max), ink);
        mesh.colored_vertex(pos2(foot, max + soft), Color32::TRANSPARENT);
    };
    let mut was = near(0, start);
    let mut y = tall(was);
    rung(start, y, [0.0; 2]);
    // The band's height is taken at each column's middle, and at its two ends.
    let middles = run.iter().map(|c| c.rect.center().x).enumerate();
    for (k, x) in middles.chain([(run.len() - 1, end)]) {
        let now = near(k, x);
        let to = tall(now);
        if to != y {
            // Where an end moves: where the first column past the old height starts, or the last
            // past the new one ends.
            let corner = |past: fn(&Rect, Rangef) -> bool| {
                let starts = now.iter().find(|c| past(&c.rect, y));
                let ends = was.iter().rfind(|c| past(&c.rect, to));
                match (starts, ends) {
                    (Some(c), _) => (c.rect.left() - solid, -1.0),
                    (_, Some(c)) => (c.rect.right() + solid, 1.0),
                    _ => (run[k].rect.left(), 0.0),
                }
            };
            let top = corner(|r, y| r.top() < y.min);
            let foot = corner(|r, y| r.bottom() > y.max);
            for x in [top.0.min(foot.0), top.0.max(foot.0)] {
                let min = if top.0 <= x { to.min } else { y.min };
                let max = if foot.0 <= x { to.max } else { y.max };
                let next = Rangef::new(min, max);
                if next != y {
                    let lean = [top, foot].map(|(at, lean)| if at == x { lean } else { 0.0 });
                    rung(x, y, lean);
                    rung(x, next, lean);
                    y = next;
                }
            }
        }
        was = now;
    }
    rung(end, y, [0.0; 2]);
    for rung in (from + 4..mesh.vertices.len() as u32).step_by(4) {
        for k in rung..rung + 3 {
            mesh.add_triangle(k - 4, k - 3, k);
            mesh.add_triangle(k - 3, k, k + 1);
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

/// Draws `ink` in `pen`, clipped to `clip`, as `draw` says: its fills, then its columns, lines and
/// dots. A dashed pen dashes a line along its length.
fn paint(
    ui: &Ui,
    s: &mut Scratch,
    ink: &Ink,
    measured: &Measured,
    pen: &Pen,
    clip: Rect,
    draw: Draw,
) {
    meshed(s, ink, measured, pen, clip, draw);
    let painter = ui.painter().with_clip_rect(clip);
    for m in [&mut s.fills, &mut s.mesh] {
        if !m.is_empty() {
            painter.add(Shape::mesh(std::mem::take(m)));
        }
    }
}

/// `paint`, into `s`: its fills and its mesh.
fn meshed(s: &mut Scratch, ink: &Ink, measured: &Measured, pen: &Pen, clip: Rect, draw: Draw) {
    let whole = draw == Draw::Whole;
    // The places of the parts meeting the clip, of `spans` of `count`.
    let meeting = |spans: &Spans, count: usize, at: &mut Vec<u32>| match whole {
        true => {
            at.clear();
            at.extend(0..count as u32);
        }
        false => spans.meeting(clip.left(), clip.right(), at),
    };
    let by = reach(pen.width);
    let (lo, hi) = (clip.left() - by, clip.right() + by);
    debug_assert!(
        pen.dash.is_none() || measured.dashed,
        "a dashed pen on an ink measured for none"
    );
    s.fills.clear();
    s.mesh.clear();
    s.origins.clear();
    if draw != Draw::Lines {
        meeting(&measured.fills, ink.fills.len(), &mut s.at);
        for &i in s.at.iter() {
            let (r, tint) = &ink.fills[i as usize];
            s.fills.add_colored_rect(*r, tint.of(pen.colour));
        }
    }
    s.t.set_clip_rect(clip);
    s.columns(ink, pen, clip);
    let Scratch {
        t,
        soft: _,
        path,
        part,
        at,
        origins,
        fills: _,
        mesh,
    } = s;
    meeting(&measured.lines, ink.lines.len(), at);
    for &i in at.iter() {
        let i = i as usize;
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
                let origin = *(origins.entry(*chain))
                    .or_insert_with(|| measured.length_at(chain, clip.left()));
                let phase = (measured.along(i, start) - origin) as f32;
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
}

/// A tessellator for `ui`'s frame, as its painter's shapes are tessellated.
fn tessellator(ui: &Ui) -> Tessellator {
    let options = ui.ctx().tessellation_options(|o| *o);
    let size = ui.ctx().fonts(|f| f.font_image_size());
    Tessellator::new(ui.ctx().pixels_per_point(), options, size, Vec::new())
}

/// Adds `shapes` to `mesh` as `ui`'s frame would draw them, for a drawing kept from frame to frame.
pub(crate) fn tessellated(ui: &Ui, shapes: Vec<Shape>, mesh: &mut Mesh) {
    let mut t = tessellator(ui);
    for shape in shapes {
        t.tessellate_shape(shape, mesh);
    }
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
pub(crate) fn role_pen(f: &Frame, name: &str) -> Option<Pen> {
    role_pen_of(f.roles, name, f.palette, (f.ink, f.pixels_per_point))
}

/// `role_pen`, of a role among `roles`, `trace` the trace's colour.
pub(crate) fn role_pen_of(
    roles: &[Role],
    name: &str,
    p: &Palette,
    (trace, ppp): (Color32, f32),
) -> Option<Pen> {
    let host = p.roles.get(name).cloned().unwrap_or_default();
    let look = roles::look(roles, name, host, p.dark)?;
    let colour = match look.colour {
        LookColour::Host(c) => c,
        LookColour::Stored([r, g, b]) => Color32::from_rgb(r, g, b),
        LookColour::Trace => trace,
        LookColour::Ink => p.ink,
    };
    let width = p.line_weight + look.weight as f32;
    Some(Pen::new(colour, width, look.dash, ppp))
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
    /// Where a decode only counts who drives a wire.
    counted: Pen,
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
        let counted = Pen {
            colour: p.ink_2,
            ..plain.clone()
        };
        Self {
            plain,
            counted,
            roles,
        }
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
    let paints =
        |set: &&DecodedPaint<'_>| set.channels.is_empty() || set.channels.iter().any(|n| n == name);
    let counted = |set: &DecodedPaint<'_>| set.counted;
    let plain = match f.decoded.paints.iter().filter(paints).any(counted) {
        true => &pens.counted,
        false => plain,
    };
    // Each role by its place, and as it paints from a provisional window by its place after them
    // all, so the cut keeps which analysis's paint draws each column and whether its window is
    // provisional.
    let n = f.roles.len();
    let mut decoded: Vec<(i64, i64, usize)> = Vec::new();
    for set in f.decoded.paints.iter().filter(paints) {
        let twin = if set.provisional { n } else { 0 };
        let places: Vec<Option<usize>> = (set.roles.iter())
            .map(|role| f.roles.iter().position(|r| r.name == role.name))
            .collect();
        decoded.extend((set.paints.iter()).filter_map(|q| {
            let at = (*places.get(usize::from(q.role))?)?;
            Some((column(q.span.start), column(q.span.end), at + twin))
        }));
    }
    let on = |channels: &[String]| channels.is_empty() || channels.iter().any(|n| n == name);
    // The one being written lies where it is drawn already.
    let written = f.written.and_then(|w| {
        let note = w.annotation.as_ref()?;
        let (end, role) = (note.end?, note.paint.as_deref()?);
        on(&note.channels).then(|| (column(note.start), column(end), role))
    });
    let changes = f.written.and_then(|w| w.changes);
    // A paint on one channel moves with it, as `Recording::moved` moves it.
    let sidecar: Vec<(i64, i64, &str)> = (f.paints.iter())
        .filter(|q| on(&q.channels) && changes != Some(q.arrival))
        .map(|q| {
            let d = f.shifts.of_named(&q.channels, f.facts);
            let at = |t: i64| column(d.on(t));
            (at(q.span.start), at(q.span.end), q.role.as_str())
        })
        .chain(written)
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
    let field = l.plot;
    let painter = ui.painter();
    // The time axis and the key, which lie past the rows, and are drawn with the first part of them.
    let first = f.part != Part::Kept;
    let mut under = painter.clone();
    if first {
        under.set_clip_rect(f.visible);
    }
    painter.rect_filled(field, 0.0, p.surface);
    let (times, names) = {
        let _span = tracing::debug_span!("axes").entered();
        (time_labels(f, field, &under), axes(ui, f, painter))
    };
    if let Some(notes) = &f.notes {
        let own = l.traces.iter().chain(&l.lanes).chain(&l.held);
        let own = own.chain(&l.under).chain([&l.made]);
        let foot = own.map(|r| r.bottom());
        notes.under_rows(ui, p, foot.fold(f32::MIN, f32::max));
    }
    let pens = Pens::of(f);
    for (i, row) in (f.traces.iter().enumerate())
        .filter(|(i, row)| row.rect.intersects(ui.clip_rect()) && !l.later(*i))
        .filter(|(i, _)| f.draws(Row::Trace(*i)))
    {
        match l.overlaid_of(i) {
            Some(o) => overlaid(ui, f, &pens, o, px),
            None => trace_row(ui, f, &pens, &pens.plain, row, px, true),
        }
    }
    let lanes = f.lanes.iter().zip(&l.lanes).enumerate();
    for (_, (&c, rect)) in lanes.filter(|(k, _)| f.draws(Row::Lane(*k))) {
        let _span = tracing::debug_span!("lane", channel = c).entered();
        match f.facts.channels.get(c).map(|c| &c.kind) {
            Some(ChannelKind::Unavailable) => unavailable(ui, f, *rect),
            _ => lane(ui, f, &pens, c, *rect, px),
        }
    }
    washes(f, painter, &under, px);
    if let Some(read) = f.read.as_ref().filter(|read| f.draws(read.row)) {
        if read.wash {
            painter.rect_filled(read.rect, 0.0, p.wash);
        }
        if let Some(mark) = &read.mark {
            paint_mark(ui, mark, read.rect, f.view, p);
        }
        for &(i, spot) in read.spots {
            let row = &f.traces[i];
            paint_spot(ui, spot, read.x, |v| row.y_at(v), row.rect, p);
        }
    }
    // Over the rows, where the layout has a column: the graph draws it past their clip.
    if let Some(notes) = f.notes.as_ref().filter(|_| l.column.is_none()) {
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
    let times = times.into_iter().filter(|_| first);
    times.for_each(|label| write(&under, label));
    if let Some(rect) = l.key.filter(|_| first) {
        key(&under, f, rect);
    }
}

/// The stretches marked, washed over the rows with `painter`, and with `under` over the time axis.
fn washes(f: &Frame, painter: &egui::Painter, under: &egui::Painter, px: f32) {
    let (l, p) = (f.layout, f.palette);
    let field = l.plot;
    // From A to B the time axis is washed too, where the drag that sets them is; and an item that
    // is A to B is washed the once.
    let stretch = f.stretch.map(|s| (s, field.union(l.axis), under));
    let item = f.item.filter(|&s| f.stretch != Some(s));
    for (s, over, painter) in stretch.into_iter().chain(item.map(|s| (s, field, painter))) {
        if let Some((a, b)) = f.across(s.start as f64, s.end as f64, px) {
            painter.rect_filled(Rect::from_x_y_ranges(a..=b, over.y_range()), 0.0, p.wash);
        }
    }
    if let Some(s) = f.lit
        && let Some((a, b)) = f.across(s.start as f64, s.end as f64, px)
    {
        let b = b.max(a + 1.0);
        painter.rect_filled(Rect::from_x_y_ranges(a..=b, field.y_range()), 0.0, p.wash);
        for x in [a, b] {
            painter.vline(x, field.y_range(), Stroke::new(1.0, p.ink_2));
        }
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
    let ink = trace(f, &view, row);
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
            lost.into_iter().map(move |r| d.on(r.start)..d.on(r.end))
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
    right_scale::paint(f, ui.painter(), o);
}

/// The pen trace `place` of overlay `o` draws in where no role paints it: its colour and dash
/// (`Palette::overlay_look`), `trace` the colour a channel's row draws in, at `p`'s line weight.
pub(crate) fn overlay_pen(p: &Palette, o: &Overlay, place: usize, trace: Color32, ppp: f32) -> Pen {
    let (colour, dash) = p.overlay_look(o, place, trace);
    Pen::new(colour, p.line_weight, dash, ppp)
}

/// A trace's sample in a key or a reading: the pen it draws in, and how long the sample is.
pub(crate) type Swatch = (Pen, f32);

/// A key's swatch: `length` points of `pen`'s line from `at`, its dash from its start.
pub(crate) fn swatch(painter: &egui::Painter, at: Pos2, length: f32, pen: &Pen) {
    along(painter, &[at, pos2(at.x + length, at.y)], pen);
}

/// `line` as `pen` draws it, its dash from its start.
pub(crate) fn along(painter: &egui::Painter, line: &[Pos2], pen: &Pen) {
    let stroke = Stroke::new(pen.width, pen.colour);
    match &pen.dash {
        None => {
            painter.add(PathShape::line(line.to_vec(), stroke));
        }
        Some(pattern) => {
            dashes(line, pattern, 0.0, &mut Vec::new(), |d| {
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

/// How wide `text` is in `font`. Laid out in the ink most of it draws in, so egui keeps one layout
/// for the measure and the drawing.
pub(crate) fn text_width(painter: &egui::Painter, p: &Palette, text: &str, font: &FontId) -> f32 {
    let galley = painter.layout_no_wrap(text.to_owned(), font.clone(), p.ink_2);
    galley.size().x
}

/// The ticks of a time axis `width` points long over `window`.
pub(crate) fn time_ticks(
    painter: &egui::Painter,
    p: &Palette,
    window: &Range<i64>,
    width: f32,
    timebase: Ratio,
) -> Vec<AxisTick> {
    let (start, end) = (window.start as f64, window.end as f64);
    let measure = |s: &str| text_width(painter, p, s, &p.figures);
    time_axis(start, end, f64::from(width), timebase, measure, AXIS_GAP).ticks
}

/// The time axis's line, a rule across the field at each of its ticks, and the ticks' labels for
/// drawing last. `painter` reaches the axis, under the rows.
fn time_labels(f: &Frame, field: Rect, painter: &egui::Painter) -> Vec<Label> {
    let l = f.layout;
    let p = f.palette;
    let hair = Stroke::new(1.0, p.hair);
    let ticks = time_ticks(painter, p, &f.view.window, l.plot.width(), f.facts.timebase);
    let line = match l.column {
        Some(_) => [l.gutter.left_top(), l.plot.right_top()],
        None => [l.gutter.left_bottom(), l.axis.right_top()],
    };
    painter.line_segment(line, hair);
    (ticks.into_iter())
        .map(|t| {
            let x = l.plot.left() + t.x as f32;
            painter.line_segment([pos2(x, field.top()), pos2(x, field.bottom())], hair);
            painter.line_segment(
                [pos2(x, l.axis.top()), pos2(x, l.axis.top() + 4.0)],
                Stroke::new(1.0, p.ink_2),
            );
            (
                t.label,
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
    for (place, &r) in l.order.iter().enumerate().filter(|(_, r)| f.draws(**r)) {
        let head = l.heads.iter().find(|h| h.place == place);
        let top = head.map_or_else(|| l.row(r).top(), |h| h.rect.top());
        if top > l.plot.top() {
            painter.line_segment([pos2(l.rect.left(), top), pos2(l.plot.right(), top)], hair);
        }
    }
    for (i, row) in f.traces.iter().enumerate() {
        let rect = row.rect;
        if l.later(i)
            || !f.draws(Row::Trace(i))
            || rect.bottom() < ui.clip_rect().top()
            || rect.top() > ui.clip_rect().bottom()
        {
            continue;
        }
        scale_labels(f, painter, i, &mut labels);
    }
    // A column has each name beside what its row reads (`cells::rows`).
    let lanes = f.lanes.iter().zip(&l.lanes).enumerate();
    for (i, (&c, rect)) in lanes.filter(|_| l.column.is_none()) {
        if c < f.facts.channels.len() {
            let read = (f.read.as_ref()).is_some_and(|r| r.row == Row::Lane(i));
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

/// The label of overlaid row `o`.
pub(crate) fn overlaid_label(f: &Frame, o: &Overlaid) -> String {
    let names = o.traces.iter().map(|&(t, _)| f.name(f.traces[t].channel));
    row_label(&f.overlays[o.overlay], names)
}

/// The swatch of overlaid row `o`'s trace `place`.
pub(crate) fn overlay_swatch(f: &Frame, o: &Overlaid, place: usize) -> Swatch {
    let overlay = &f.overlays[o.overlay];
    let pen = overlay_pen(f.palette, overlay, place, f.ink, f.pixels_per_point);
    (pen, f.palette.swatch(overlay, place))
}

/// The value rules of trace `i`'s row, and in `labels` its scale's figures, with the names it shows
/// beside them.
fn scale_labels(f: &Frame, painter: &egui::Painter, i: usize, labels: &mut Vec<Label>) {
    let (l, p, row) = (f.layout, f.palette, &f.traces[i]);
    let hair = Stroke::new(1.0, p.hair);
    let rect = row.rect;
    let right = l.gutter.right() - FIGURES_OFF;
    let read = (f.read.as_ref()).is_some_and(|r| r.row == Row::Trace(i));
    let ink = if read { p.ink } else { p.ink_2 };
    let mut name = None;
    let figure_font = scale_font(f);
    if let Some(o) = l.overlaid_of(i) {
        if l.column.is_none() {
            overlay_key(
                painter,
                p,
                pos2(l.gutter.left() + 6.0, rect.center().y),
                l.label_row,
                (overlaid_label(f, o), ink),
                (o.traces.iter())
                    .map(|&(t, place)| (overlay_swatch(f, o, place), f.name(f.traces[t].channel))),
                labels,
            );
        }
        if !o.shared && l.column.is_none() {
            let marked = (o.traces.iter()).filter_map(|&(t, place)| {
                let (row, unit) = (&f.traces[t], f.facts.unit(f.traces[t].channel));
                let m = row.marks?;
                let texts = format_marks(m.top, m.bottom, m.place, unit)?;
                Some((Some(overlay_swatch(f, o, place)), texts))
            });
            let marked: Vec<_> = marked.collect();
            let across = (right, rect.y_range().shrink(1.0));
            return stacked_marks(painter, p, across, l.figure_row, &marked, labels);
        }
    } else if l.column.is_none() && f.named_traces && f.facts.channels.get(row.channel).is_some() {
        let half = painter.fonts_mut(|f| f.row_height(&p.labels)) / 2.0;
        name = Some(Rangef::new(rect.center().y - half, rect.center().y + half));
        labels.push((
            f.name(row.channel).to_owned(),
            pos2(right, rect.center().y),
            Align2::RIGHT_CENTER,
            p.labels.clone(),
            ink,
        ));
    }
    let texts = words_of(f, row);
    let height = painter.fonts_mut(|f| f.row_height(&figure_font));
    for figure in figures(l, row, height) {
        painter.line_segment(
            [pos2(rect.left(), figure.y), pos2(rect.right(), figure.y)],
            hair,
        );
        let text = texts.as_ref().map(|t| figure.of(t));
        let top = clear_of(name, figure.top, height, rect.y_range());
        if let (Some(text), Some(top)) = (text, top) {
            labels.push((
                text.clone(),
                pos2(right, top),
                Align2::RIGHT_TOP,
                figure_font.clone(),
                p.ink_2,
            ));
        }
    }
}

/// One of the figures of a trace's scale: how far down its value's rule is, whether it is the top one,
/// and its own top.
struct Figure {
    y: f32,
    upper: bool,
    top: f32,
}

impl Figure {
    /// Its words, of the upper and the lower one's.
    fn of<'t>(&self, (upper, lower): &'t (String, String)) -> &'t String {
        if self.upper { upper } else { lower }
    }
}

/// The figures of `row`'s scale, each `height` tall: the upper one under its rule, the lower one over
/// it; one where they meet, on the side that keeps it in the row.
fn figures(l: &Layout, row: &TraceRow<'_>, height: f32) -> impl Iterator<Item = Figure> {
    let range = ValueRange {
        lo: row.y.0,
        hi: row.y.1,
    };
    let marks = row.marks.into_iter();
    marks
        .flat_map(move |m| mark_places(range, &m))
        .map(move |(value, upper)| {
            let y = row.y_at(value);
            let mut top = if upper { y + 1.0 } else { y - 1.0 - height };
            if l.column.is_some() {
                // Clear of the focus ring round the handle on either edge.
                let edges = row.rect.y_range().shrink(HANDLE_CLEAR);
                top = top.min(edges.max - height).max(edges.min);
            }
            Figure { y, upper, top }
        })
}

/// What the figures of `row`'s scale say, the upper one first.
fn words_of(f: &Frame, row: &TraceRow<'_>) -> Option<(String, String)> {
    let m = row.marks?;
    format_marks(m.top, m.bottom, m.place, f.facts.unit(row.channel))
}

/// What the figures of trace `i`'s scale take beside its row, in a names' column.
pub(crate) fn figures_beside(painter: &egui::Painter, f: &Frame, i: usize) -> Vec<Rect> {
    let (row, font) = (&f.traces[i], scale_font(f));
    let Some(words) = words_of(f, row) else {
        return Vec::new();
    };
    let height = painter.fonts_mut(|f| f.row_height(&font));
    let right = f.layout.gutter.right() - FIGURES_OFF;
    let at = |figure: Figure| {
        let wide = text_width(painter, f.palette, figure.of(&words), &font);
        Rect::from_min_size(pos2(right - wide, figure.top), egui::vec2(wide, height))
    };
    figures(f.layout, row, height).map(at).collect()
}

/// The font of a scale's figures.
fn scale_font(f: &Frame) -> FontId {
    let mut font = f.palette.figures.clone();
    if f.layout.column.is_some() {
        font.size -= SMALLER;
    }
    font
}

/// Where the lower figure of trace `i`'s scale starts, whose row has no other trace.
pub(crate) fn lower_figure(painter: &egui::Painter, f: &Frame, i: usize) -> Option<f32> {
    let (_, lower) = words_of(f, &f.traces[i])?;
    let wide = text_width(painter, f.palette, &lower, &scale_font(f));
    Some(f.layout.gutter.right() - FIGURES_OFF - wide)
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
pub(crate) type Label = (String, Pos2, Align2, FontId, Color32);

/// An overlaid row's label and key at the left of the names column, their middle at `at`: the
/// `label` in its colour, then a line `line` tall for each of `traces`, its swatch and its name.
pub(crate) fn overlay_key<'n>(
    painter: &egui::Painter,
    p: &Palette,
    at: Pos2,
    line: f32,
    label: (String, Color32),
    traces: impl ExactSizeIterator<Item = (Swatch, &'n str)>,
    labels: &mut Vec<Label>,
) {
    let mut add = |text, at, ink| {
        labels.push((text, at, Align2::LEFT_CENTER, p.labels.clone(), ink));
    };
    let top = at.y - (traces.len() + 1) as f32 * line / 2.0;
    add(label.0, pos2(at.x, top + line / 2.0), label.1);
    for (k, ((pen, length), name)) in traces.enumerate() {
        let y = top + (k as f32 + 1.5) * line;
        swatch(painter, pos2(at.x, y), length, &pen);
        add(name.to_owned(), pos2(at.x + length + KEY_GAP, y), p.ink_2);
    }
}

/// The marks of an overlaid row whose traces each take their own scale, their right at `right`:
/// each trace's top and bottom in lines `line` tall, stacked in the traces' order from `row`'s top
/// and its foot, the first trace's outermost, its swatch before each.
pub(crate) fn stacked_marks(
    painter: &egui::Painter,
    p: &Palette,
    (right, row): (f32, Rangef),
    line: f32,
    marked: &[(Option<Swatch>, (String, String))],
    labels: &mut Vec<Label>,
) {
    let width = |text: &str| text_width(painter, p, text, &p.figures);
    let widest = (marked.iter())
        .flat_map(|(_, (top, bottom))| [width(top), width(bottom)])
        .fold(0.0, f32::max);
    for (k, (own, (top, bottom))) in marked.iter().enumerate() {
        let (a, b) = (row.min + k as f32 * line, row.max - k as f32 * line);
        if let Some((pen, length)) = own {
            let x = right - widest - KEY_GAP - length;
            swatch(painter, pos2(x, a + line / 2.0), *length, pen);
            swatch(painter, pos2(x, b - line / 2.0), *length, pen);
        }
        for (text, y, align) in [
            (top, a, Align2::RIGHT_TOP),
            (bottom, b, Align2::RIGHT_BOTTOM),
        ] {
            let at = pos2(right, y);
            labels.push((text.clone(), at, align, p.figures.clone(), p.ink_2));
        }
    }
}

/// The trace's columns, its lines and its dots, as tints of the colour each stretch draws in.
fn trace(f: &Frame, view: &View, row: &TraceRow<'_>) -> Ink {
    let p = f.palette;
    let Some(t) = &row.data else {
        return Ink::default();
    };
    let mut ink = Ink::of(&t.pieces(&view.window), view, |v| row.y_at(v), p);
    if let Some(points) = t.samples {
        ink.samples(points, view, |v| row.y_at(v), p);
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
    let Some(Drawn::Digital { columns, gaps, .. }) = held.drawn(c) else {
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
            let ink = lane_ink(f.facts.timebase, &view, &runs, rect, px, width);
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
fn lane_ink(timebase: Ratio, view: &View, runs: &[Run], rect: Rect, px: f32, weight: f32) -> Ink {
    let (high, low) = lane_levels(rect);
    let width = f64::from(weight / px);
    let mut cols: Vec<Col> = Vec::with_capacity(runs.iter().map(|r| r.ks.len()).sum());
    for (i, r) in runs.iter().enumerate() {
        let g = r.grid;
        let looks = shade::looks(r.columns, r.ks.clone(), width, g.per, timebase);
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

/// What isn't decoded yet of `plot`, from `x0` to `x1` across: washed and hatched up to the right,
/// never over what is decoded.
pub(crate) fn hatched(plot: Rect, x0: f32, x1: f32, p: &Palette, shapes: &mut Vec<Shape>) {
    let wash = p.ink_2.gamma_multiply(p.pale * 0.25);
    shapes.push(Shape::rect_filled(
        Rect::from_min_max(pos2(x0, plot.top()), pos2(x1, plot.bottom())),
        0.0,
        wash,
    ));
    let stroke = Stroke::new(1.0, p.hair);
    let mut x = x0 - plot.height();
    while x < x1 {
        let at = |to: f32| pos2(to, plot.bottom() - (to - x));
        let ends = [at(x.max(x0)), at((x + plot.height()).min(x1))];
        shapes.push(Shape::line_segment(ends, stroke));
        x += HATCH;
    }
}

/// The trace of `answer`, a channel's columns over the extent, as `view` has its ticks and `rect`
/// its values: its lost spans shaded, then its line in `pen`.
pub(crate) fn strip_trace(
    ui: &Ui,
    rect: Rect,
    answer: &StripAnswer,
    view: &View,
    include_zero: bool,
    pen: &Pen,
    p: &Palette,
) -> Vec<Shape> {
    let Drawn::Analog { columns, lost, .. } = &answer.channel else {
        return Vec::new();
    };
    let c = Columns {
        grid: &answer.grid,
        columns,
        lost,
        cut: &[],
    };
    let fit = |raw| fitted(raw, include_zero);
    analog_trace(ui, rect, (&c, None), view, fit, pen, p)
}

/// The trace of analog columns `c`, or in their place of the single `samples`, across `view`, on the
/// values `fit` gives of the least and the greatest it draws.
fn analog_trace(
    ui: &Ui,
    rect: Rect,
    (c, samples): (&Columns, Option<&[Point]>),
    view: &View,
    fit: impl Fn((f64, f64)) -> (f64, f64),
    pen: &Pen,
    p: &Palette,
) -> Vec<Shape> {
    let px = 1.0 / ui.ctx().pixels_per_point();
    let mut shapes = lost_bands(view, rect, c.lost.iter().cloned(), px, p);
    let mut pieces = Vec::new();
    if samples.is_none() {
        part(c, view.window.start, view.window.end, false, &mut pieces);
    }
    let points = samples.unwrap_or_default();
    let raw = (pieces.iter().map(|piece| (piece.min, piece.max)))
        .chain((points.iter().filter(|s| !s.value.is_nan())).map(|s| (s.value, s.value)))
        .reduce(|(a, b), (c, d)| (a.min(c), b.max(d)));
    if let Some(raw) = raw {
        let (lo, hi) = fit(raw);
        let y_at = |v: f64| rect.bottom() - ((v - lo) / (hi - lo)) as f32 * rect.height();
        let mut ink = Ink::of(&pieces, view, y_at, p);
        ink.between(&pieces, c.lost, view, y_at, p);
        ink.samples(points, view, y_at, p);
        shapes.extend(whole(ui, &ink, pen, rect));
    }
    shapes
}

/// All of `ink`, in the one `pen`.
fn whole(ui: &Ui, ink: &Ink, pen: &Pen, rect: Rect) -> impl Iterator<Item = Shape> {
    let _span = tracing::debug_span!("tessellate").entered();
    let mut s = Scratch::new(ui);
    let measured = Measured::of(ink, &[(rect, pen)], |_| true);
    meshed(&mut s, ink, &measured, pen, rect, Draw::Whole);
    [s.fills, s.mesh]
        .into_iter()
        .filter(|m| !m.is_empty())
        .map(Shape::mesh)
}

/// A channel's line along `columns`, each from its top to its foot and with its share of ink; what
/// doesn't touch the one before it starts a line of its own.
pub(crate) fn small_columns(ui: &Ui, columns: &[(Rect, f32)], p: &Palette) -> Option<Shape> {
    let pen = Pen::plain(p.ink, p.line_weight);
    let mut s = Scratch::new(ui);
    for run in columns.chunk_by(|a, b| a.0.right() == b.0.left() && a.1 == b.1) {
        let tint = Tint(run[0].1, 1.0);
        let run = run.iter().map(|&(rect, _)| Column {
            rect,
            tint,
            joined: true,
        });
        s.run(&run.collect::<Vec<_>>(), 1.0, &pen);
    }
    (!s.mesh.is_empty()).then(|| Shape::mesh(s.mesh))
}

/// The trace beside a row of a list, or of what else happened on a card: channel `c` of `answer`
/// over its window in `pen`, stretched across `rect`, an analog one's from the least to the greatest
/// value of `scale`, or with none of its own.
#[cfg(feature = "decode")]
pub(crate) fn small_trace(
    ui: &Ui,
    rect: Rect,
    (answer, c): (&Answer, usize),
    (scale, timebase): (Option<(f64, f64)>, Ratio),
    (pen, p): (&Pen, &Palette),
) -> Vec<Shape> {
    let view = View::new(answer.window.clone(), rect);
    match answer.channels.get(c) {
        Some(Drawn::Analog {
            columns,
            samples,
            lost,
            ..
        }) => {
            let c = Columns {
                grid: &answer.grid,
                columns,
                lost,
                cut: &[],
            };
            let fit = |raw| {
                let scale = scale.unwrap_or_else(|| fitted(raw, false));
                cleared(rect, scale, pen.width)
            };
            analog_trace(ui, rect, (&c, samples.as_deref()), &view, fit, pen, p)
        }
        Some(Drawn::Digital { .. }) => {
            driven_trace(ui, rect, (answer, c), timebase, &[(rect, pen.clone())])
                .into_iter()
                .map(|(_, shape)| shape)
                .collect()
        }
        _ => Vec::new(),
    }
}

/// `scale` with the room over and under it for a line as `wide`: the frame of a small trace is over
/// the line at either end.
#[cfg(feature = "decode")]
fn cleared(rect: Rect, (lo, hi): (f64, f64), wide: f32) -> (f64, f64) {
    let clear = 1.0 + wide / 2.0;
    let by = (hi - lo) * f64::from(clear / (rect.height() - 2.0 * clear).max(1.0));
    (lo - by, hi + by)
}

/// Where `small_trace` draws `value` on a channel's `scale`.
#[cfg(feature = "decode")]
pub(crate) fn small_height(rect: Rect, scale: (f64, f64), value: f64, p: &Palette) -> f32 {
    let (lo, hi) = cleared(rect, scale, Pen::plain(p.ink, p.line_weight).width);
    let up = ((value - lo) / (hi - lo).max(f64::MIN_POSITIVE)) as f32;
    rect.bottom() - up * rect.height()
}

/// The wire that is channel `c` of `answer`, as `small_trace`, each of its stretches `cut` in its
/// pen: with each shape, what it is clipped to.
#[cfg(feature = "decode")]
pub(crate) fn driven_trace(
    ui: &Ui,
    rect: Rect,
    (answer, c): (&Answer, usize),
    timebase: Ratio,
    cut: &[(Rect, Pen)],
) -> Vec<(Rect, Shape)> {
    let Some(Drawn::Digital { columns, .. }) = answer.channels.get(c) else {
        return Vec::new();
    };
    let view = View::new(answer.window.clone(), rect);
    let px = 1.0 / ui.ctx().pixels_per_point();
    let run = Run {
        ks: answer
            .grid
            .columns_over(answer.window.start, answer.window.end),
        ..Run::whole(&answer.grid, columns)
    };
    let stretches: Vec<(Rect, &Pen)> = cut.iter().map(|(clip, pen)| (*clip, pen)).collect();
    let mut inks: Vec<(f32, Ink, Measured)> = Vec::new();
    let mut s = Scratch::new(ui);
    let mut out = Vec::new();
    let draw = if cut.len() > 1 {
        Draw::Reaching
    } else {
        Draw::Whole
    };
    for (clip, pen) in cut {
        // A lane's geometry follows its line's width.
        let at = inks.iter().position(|(width, ..)| *width == pen.width);
        let at = at.unwrap_or_else(|| {
            let ink = lane_ink(
                timebase,
                &view,
                std::slice::from_ref(&run),
                rect,
                px,
                pen.width,
            );
            let measured = Measured::of(&ink, &stretches, |p| p.width == pen.width);
            inks.push((pen.width, ink, measured));
            inks.len() - 1
        });
        let (_, ink, measured) = &inks[at];
        meshed(&mut s, ink, measured, pen, *clip, draw);
        for m in [&mut s.fills, &mut s.mesh] {
            if !m.is_empty() {
                out.push((*clip, Shape::mesh(std::mem::take(m))));
            }
        }
    }
    out
}

/// The digital `trace` over the columns of `grid` that two levels give, across `rect` as `view` maps it,
/// in the colour `ink`: shaded where its level isn't known.
#[cfg(feature = "decode")]
pub(crate) fn made_trace(
    ui: &Ui,
    (view, rect): (&View, Rect),
    (grid, trace): (&Grid, &escapement_tickwave_look::Trace),
    timebase: Ratio,
    (ink, p): (Color32, &Palette),
) -> Vec<Shape> {
    let px = 1.0 / ui.ctx().pixels_per_point();
    let mut shapes = lost_bands(view, rect, trace.unknown.iter().cloned(), px, p);
    let pen = Pen::plain(ink, MADE_WEIGHT);
    let run = Run::whole(grid, &trace.columns);
    let ink = lane_ink(timebase, view, &[run], rect, px, pen.width);
    shapes.extend(whole(ui, &ink, &pen, rect));
    shapes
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
    let pen = Pen::plain(trace, p.line_weight);
    painter.extend(strip_trace(ui, rect, answer, &view, include_zero, &pen, p));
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
    let tick = Stroke::new(1.0, p.ink_2);
    for t in time_ticks(&painter, p, extent, rect.width(), timebase) {
        let x = rect.left() + t.x as f32;
        painter.line_segment([pos2(x, rect.top()), pos2(x, rect.top() + 3.0)], tick);
        painter.text(
            pos2(x, rect.top() + 3.0),
            Align2::CENTER_TOP,
            t.label,
            p.figures.clone(),
            p.ink_2,
        );
    }
}

#[cfg(test)]
mod tests {
    use egui::epaint::{ClippedShape, PathShape, TessellationOptions, Tessellator};
    use egui::{Color32, Mesh, Pos2, Rangef, Rect, Shape, Stroke, Ui, pos2, vec2};
    use escapement_tickwave_view::format::annotations::Role;
    use escapement_tickwave_view::roles::{self, Stretch};

    use super::{
        Draw, Ink, Measured, PROVISIONAL_DASH, Palette, Pen, Piece, Scratch, Tint, View, over,
        paint, paint_row, reach, within,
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

    /// A line runs from each sample to the next over the columns that hold none, but not over what was
    /// lost, nor where a sample between them is no number.
    #[test]
    fn a_channel_with_fewer_samples_than_columns_is_a_line() {
        let p = Palette::from_visuals(&egui::Visuals::light());
        let view = View::new(0..100, Rect::from_x_y_ranges(0.0..=100.0, 0.0..=10.0));
        let lines = |at: &[(f64, f64)], lost: &[std::ops::Range<i64>]| -> Vec<[Pos2; 2]> {
            let piece = |&(from, v): &(f64, f64)| Piece {
                from,
                to: from + 1.0,
                min: v,
                max: v,
                joined: false,
                pale: false,
            };
            let pieces: Vec<Piece> = at.iter().map(piece).collect();
            let y_at = |v: f64| 10.0 - v as f32;
            let mut ink = Ink::of(&pieces, &view, y_at, &p);
            ink.between(&pieces, lost, &view, y_at, &p);
            (ink.lines.iter())
                .map(|(line, ..)| line[..].try_into().unwrap())
                .collect()
        };
        // Every 10.4 columns: 10 or 11 from one to the next.
        let at = [(0.0, 1.0), (10.0, 3.0), (20.0, 3.0), (31.0, 7.0)];
        let (a, b) = (pos2(0.5, 9.0), pos2(10.5, 7.0));
        let (c, d) = (pos2(20.5, 7.0), pos2(31.5, 3.0));
        assert_eq!(lines(&at, &[]), [[a, b], [b, c], [c, d]]);
        let gone = 12..18;
        assert_eq!(lines(&at, std::slice::from_ref(&gone)), [[a, b], [c, d]]);
        // The one at 20 is missing.
        assert_eq!(lines(&[at[0], at[1], at[3]], &[]), [[a, b]]);
        // Every column has some.
        let full: Vec<(f64, f64)> = (0..5).map(|k| (f64::from(k), 1.0)).collect();
        assert!(lines(&full, &[]).is_empty());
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

    /// The alpha of each of `mesh`'s triangles that hold `p`, there.
    fn coats(mesh: &Mesh, p: Pos2) -> Vec<f32> {
        let mut coats = Vec::new();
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
                coats.push(u * alpha(a) + v * alpha(b) + w * alpha(c));
            }
        }
        coats
    }

    /// The alpha `mesh` covers `p` with, where its triangles that hold `p` overlap the most.
    fn cover(mesh: &Mesh, p: Pos2) -> f32 {
        coats(mesh, p).into_iter().fold(0.0, f32::max)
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

    /// A trace's columns, in a pen that lets through what is under it, show their values' whole range
    /// and half a line's width past it, less half the soft edge, in one coat; nothing above or below
    /// past the soft edge; and nothing in a gap. What is looked for is worked out from the values.
    #[test]
    fn a_traces_columns_show_their_whole_height_once_and_nothing_past_it() {
        let mut rng = 0x5eed_u64;
        let mut next = |n: u64| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng % n
        };
        let rect = Rect::from_min_max(pos2(4.3, 0.0), pos2(254.3, 60.0));
        let view = View::new(0..2_500_000, rect);
        let palette = Palette::from_visuals(&egui::Visuals::light());
        let pen = Pen {
            colour: Color32::from_rgba_unmultiplied(0, 120, 90, 128),
            width: 1.5,
            dash: None,
        };
        for ppp in [1.0f32, 1.5, 2.0] {
            let soft = 1.0 / ppp;
            let solid = (pen.width - soft) / 2.0;
            // Runs of columns a third of a pixel, one or nearly three wide, flat, jumping and with a
            // spike now and then, some of the wider pale, a gap between runs; and by run, the box of
            // each column and of the wall it joins the last by.
            let mut pieces: Vec<Piece> = Vec::new();
            let mut runs: Vec<Vec<(Rect, bool)>> = Vec::new();
            let mut tick = 700.0;
            // The widest run is 54 points.
            while view.x(tick) + 55.0 < rect.right() {
                let wide = f64::from([0.31, 1.0, 2.7][runs.len() % 3] / ppp) * view.per;
                let mut run: Vec<(Rect, bool)> = Vec::new();
                let mut level = 10.0 + next(40) as f64;
                for k in 0..20 {
                    let (min, max) = match next(6) {
                        0 => (level - 1.0, level + 4.0 + next(8) as f64),
                        1 => {
                            level = 10.0 + next(40) as f64;
                            (level, level + 3.0)
                        }
                        _ => (level, level),
                    };
                    let pale = runs.len() % 3 == 1 && k / 5 == 1;
                    pieces.push(Piece {
                        from: tick,
                        to: tick + wide,
                        min,
                        max,
                        joined: k > 0,
                        pale,
                    });
                    let column = Rect::from_min_max(
                        pos2(view.x(tick), 60.0 - max as f32),
                        pos2(view.x(tick + wide), 60.0 - min as f32),
                    );
                    if let Some((last, _)) = run.last() {
                        let y = last.y_range().union(column.y_range());
                        let x = column.left();
                        run.push((Rect::from_x_y_ranges(x..=x, y), pale));
                    }
                    run.push((column, pale));
                    tick += wide;
                }
                runs.push(run);
                tick += f64::from(5.0 / ppp) * view.per;
            }
            let ink = Ink::of(&pieces, &view, |v| 60.0 - v as f32, &palette);
            let measured = Measured::of(&ink, &[(rect, &pen)], |_| true);
            let shapes = frame(ppp, [260.0, 60.0], |ui| {
                let s = &mut Scratch::new(ui);
                paint(ui, s, &ink, &measured, &pen, rect, Draw::Whole);
            });
            let shown = |x: f32, y: f32| -> Vec<f32> {
                (shapes.iter())
                    .filter_map(|s| match &s.shape {
                        Shape::Mesh(mesh) => Some(coats(mesh, pos2(x, y))),
                        _ => None,
                    })
                    .flatten()
                    .filter(|&alpha| alpha > 0.5)
                    .collect()
            };
            for run in &runs {
                let fine = run[0].0.width() < soft / 2.0;
                let ends = [run[0].0.left() - 0.01, run[run.len() - 1].0.right() + 0.01];
                for x in ends {
                    let inked = (0..600).any(|y| !shown(x, y as f32 / 10.0 + 0.03).is_empty());
                    assert!(!inked, "ink past a run's end at {x}, {ppp} a point");
                }
                // A stretch in one tint ends as sharp as a run does.
                for stretch in run.chunk_by(|a, b| a.1 == b.1) {
                    let alpha = 128.0 * if stretch[0].1 { palette.pale } else { 1.0 };
                    let boxes: Vec<Rect> = stretch.iter().map(|b| b.0).collect();
                    let whole = Rangef::new(boxes[0].left(), boxes[boxes.len() - 1].right());
                    for (k, shape) in boxes.iter().enumerate() {
                        let wall = shape.width() == 0.0;
                        let across = (shape.x_range()).expand(if wall { solid } else { 0.0 });
                        let across = across.intersection(whole);
                        let middle = across.center() + 0.003;
                        for x in [across.min + 0.004, middle, across.max - 0.004] {
                            let near =
                                |b: &Rect, by: f32| b.x_range().expand(solid + by).contains(x);
                            let y = shape.y_range().expand(solid);
                            for y in [y.min + 0.01, y.center() + 0.004, y.max - 0.01] {
                                let got = shown(x, y);
                                let most = got.iter().copied().fold(0.0, f32::max);
                                assert!(
                                    most > alpha - 2.0,
                                    "{shape} at {ppp} a point shows {got:?} at {x} {y}, not {alpha}"
                                );
                                // Whether the trace, going away from here, leaves this height and
                                // comes back near enough for a soft edge to reach here.
                                let at =
                                    |b: &Rect, by: f32| b.y_range().expand(solid + by).contains(y);
                                let back = |side: &mut dyn Iterator<Item = &Rect>| {
                                    side.take_while(|b| near(b, 2.0 * soft))
                                        .skip_while(|b| at(b, 0.0))
                                        .any(|b| at(b, soft))
                                };
                                if !back(&mut boxes[..k].iter().rev())
                                    && !back(&mut boxes[k..].iter())
                                {
                                    assert!(
                                        got.len() == 1 && most < alpha + 2.0,
                                        "{shape} at {ppp} a point shows {got:?} at {x} {y}, \
                                         not one coat of {alpha}"
                                    );
                                }
                            }
                            // Finer columns than a pixel share their ends' places with the next few.
                            if fine && (wall || x != middle) {
                                continue;
                            }
                            let y = (boxes.iter())
                                .filter(|b| near(b, soft))
                                .fold(Rangef::NOTHING, |y, b| y.union(b.y_range()))
                                .expand(solid + soft);
                            for y in [y.min - 0.05, y.max + 0.05, y.min - 5.0, y.max + 5.0] {
                                let got = shown(x, y);
                                assert!(
                                    got.is_empty(),
                                    "{shape} at {ppp} a point shows {got:?} at {x} {y}, past its edge"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    /// A run of columns narrower than a pixel, as a window zoomed out shows until its answer is in,
    /// covers a pixel's middle wherever it falls, and no more than two.
    #[test]
    fn a_run_narrower_than_a_pixel_shows() {
        let palette = Palette::from_visuals(&egui::Visuals::light());
        let pen = Pen {
            colour: Color32::BLACK,
            width: 1.5,
            dash: None,
        };
        for ppp in [1.0f32, 1.5, 2.0] {
            let rect = Rect::from_min_size(Pos2::ZERO, vec2(60.0, 60.0));
            let view = View::new(0..6_000, rect);
            for tenth in 0..10 {
                let from = view.per * f64::from((20.0 + tenth as f32 / 10.0) / ppp);
                let piece = Piece {
                    from,
                    to: from + view.per * f64::from(0.2 / ppp),
                    min: 20.0,
                    max: 40.0,
                    joined: false,
                    pale: false,
                };
                let ink = Ink::of(&[piece], &view, |v| v as f32, &palette);
                let measured = Measured::of(&ink, &[(rect, &pen)], |_| true);
                let shapes = frame(ppp, [60.0, 60.0], |ui| {
                    let s = &mut Scratch::new(ui);
                    paint(ui, s, &ink, &measured, &pen, rect, Draw::Whole);
                });
                let inked = (0..(60.0 * ppp) as u32).filter(|&x| {
                    let middle = pos2((x as f32 + 0.5) / ppp, 30.0 + 0.01);
                    (shapes.iter()).any(|s| match &s.shape {
                        Shape::Mesh(mesh) => cover(mesh, middle) > 250.0,
                        _ => false,
                    })
                });
                let inked = inked.count();
                assert!(
                    (1..=2).contains(&inked),
                    "{inked} at {tenth}, {ppp} a point"
                );
            }
        }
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
