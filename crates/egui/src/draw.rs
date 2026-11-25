//! The shapes a graph draws each frame, from the latest answer mapped to the window on screen.

use std::ops::Range;

use egui::epaint::{CircleShape, PathShape, Tessellator};
use egui::{Align2, Color32, Mesh, Pos2, Rect, Shape, Stroke, Ui, pos2};
use escapement_tickwave_view::axis::time_axis;
use escapement_tickwave_view::columns::{DigitalColumns, Grid, State};
use escapement_tickwave_view::format::annotations::Role;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::readouts::format_marks;
use escapement_tickwave_view::roles::{self, Dash, LookColour, Stretch};
use escapement_tickwave_view::scale::{ValueRange, range_marks};
use escapement_tickwave_view::shade::{self, Look};
use escapement_tickwave_view::{AnalogColumns, Cut, Drawn, Marker, Paint, Point, StripAnswer};

use crate::graph::{CitedLook, Decoded, LABEL_TOP, Layout, View, fitted};
use crate::palette::Palette;
use crate::viewer::{Facts, Held};

/// A lane's high level sits this far under its top, its low level `LANE_SWING` under that.
const LANE_PAD: f32 = 3.0;
const LANE_SWING: f32 = 14.0;
const DOT_RADIUS: f32 = 2.5;
/// Single samples get a dot each once they stand this many points apart.
const DOT_SPACING: f32 = 6.0;
const AXIS_GAP: f64 = 16.0;
const NOTE: &str = "More markers: zoom in or use the list";
/// A key's entry: its line this long, then this far to its label, and entries this far apart.
const SWATCH: f32 = 18.0;
const SWATCH_GAP: f32 = 5.0;
const KEY_GAP: f32 = 12.0;

/// The columns of `g` that any tick of [from, to) falls in, as the view core picks a window's.
pub(crate) fn columns_over(g: &Grid, from: i64, to: i64) -> Range<usize> {
    let c0 = ((from as f64 - g.x0) / g.per).floor().max(0.0);
    let c1 = ((to as f64 - g.x0) / g.per).ceil().min(g.count as f64);
    if c1 <= c0 || c1.is_nan() || c0.is_nan() {
        return 0..0;
    }
    c0 as usize..c1 as usize
}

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
                Drawn::Digital { .. } | Drawn::Unavailable => None,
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

    /// The least and greatest value the trace shows over the window: the samples whose time
    /// reaches into it, or the columns any of its ticks fall in.
    pub fn fit(&self, view: &View) -> Option<(f64, f64)> {
        let w = &view.window;
        let mut fit: Option<(f64, f64)> = None;
        let mut widen = |lo: f64, hi: f64| {
            fit = Some(fit.map_or((lo, hi), |(a, b)| (a.min(lo), b.max(hi))));
        };
        for p in self.samples.unwrap_or_default() {
            if p.end > w.start && p.tick < w.end && !p.value.is_nan() {
                widen(p.value, p.value);
            }
        }
        for p in self.pieces(w) {
            widen(p.min, p.max);
        }
        fit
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
    let ks = columns_over(g, from, to);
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

/// What a frame draws from.
pub(crate) struct Frame<'a> {
    pub layout: &'a Layout,
    pub view: &'a View,
    pub y: (f64, f64),
    pub palette: &'a Palette,
    pub facts: &'a Facts,
    pub held: Option<&'a Held>,
    /// The trace's channel; None for a graph of lanes alone.
    pub channel: Option<usize>,
    pub trace: Option<&'a Trace<'a>>,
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
}

impl Frame<'_> {
    fn y_at(&self, v: f64) -> f32 {
        let plot = self.layout.plot;
        let (lo, hi) = self.y;
        plot.bottom() - ((v - lo) / (hi - lo)) as f32 * plot.height()
    }

    /// The part of the plot and the lanes the graph draws over.
    fn field(&self) -> Rect {
        let l = self.layout;
        let bottom = l.lanes.last().map_or(l.plot.bottom(), |r| r.bottom());
        Rect::from_min_max(l.plot.left_top(), pos2(l.plot.right(), bottom))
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
    /// there, flat: where a dash's phase is (`roles::length_at`).
    fn lengths(&self) -> Vec<(f64, Vec<f64>)> {
        let mut along: std::collections::HashMap<u32, f64> = std::collections::HashMap::new();
        self.lines
            .iter()
            .map(|(points, _, chain)| {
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
                (at, flat)
            })
            .collect()
    }
}

/// What each stretch of a row reads of its ink, worked out once for the row: each line's first
/// and last x, and, where a stretch dashes, each line's lengths along its chain (`Ink::lengths`)
/// and each chain's lines.
struct Measured {
    spans: Vec<(f32, f32)>,
    lengths: Vec<(f64, Vec<f64>)>,
    chains: std::collections::HashMap<u32, Vec<usize>>,
}

impl Measured {
    /// `ink`'s, for `stretches` stretches, one of them at least dashed where `dashed`: a row in one
    /// stretch draws whole and takes no spans.
    fn of(ink: &Ink, stretches: usize, dashed: bool) -> Self {
        let spans = (ink.lines.iter())
            .take(if stretches > 1 { usize::MAX } else { 0 })
            .map(|(points, _, _)| (points[0].x, points[points.len() - 1].x))
            .collect();
        let mut chains: std::collections::HashMap<u32, Vec<usize>> =
            std::collections::HashMap::new();
        if dashed {
            for (i, (_, _, chain)) in ink.lines.iter().enumerate() {
                chains.entry(*chain).or_default().push(i);
            }
        }
        Self {
            spans,
            lengths: if dashed { ink.lengths() } else { Vec::new() },
            chains,
        }
    }
}

/// How a stretch of a row draws: its colour, its line's width in points, and its dash's (dash,
/// gap) lengths in points, or None for a solid line.
#[derive(Clone, Debug, PartialEq)]
struct Pen {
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

/// Draws `ink` in `pen`, clipped to `clip`: its fills, then its lines and dots. Where `whole`,
/// `clip` is the row's own and every part is drawn; else only the parts that reach into it, and of
/// a line only its part in reach of the clip, so a row's stretches together tessellate it about
/// once.
fn paint(ui: &Ui, ink: &Ink, measured: &Measured, pen: &Pen, clip: Rect, whole: bool) {
    let reaches = |a: f32, b: f32| whole || (b >= clip.left() && a <= clip.right());
    let (lo, hi) = (
        clip.left() - reach(pen.width),
        clip.right() + reach(pen.width),
    );
    let mut fills = Mesh::default();
    for (r, t) in &ink.fills {
        if reaches(r.left(), r.right()) {
            fills.add_colored_rect(*r, t.of(pen.colour));
        }
    }
    let options = ui.ctx().tessellation_options(|o| *o);
    let size = ui.ctx().fonts(|f| f.font_image_size());
    let mut t = Tessellator::new(ui.ctx().pixels_per_point(), options, size, Vec::new());
    t.set_clip_rect(clip);
    let mut mesh = Mesh::default();
    // One path's points, kept from line to line and dash to dash.
    let mut path = PathShape::line(Vec::new(), Stroke::new(pen.width, pen.colour));
    let mut part = Vec::new();
    let mut origins: std::collections::HashMap<u32, f64> = std::collections::HashMap::new();
    for (i, (points, tint, chain)) in ink.lines.iter().enumerate() {
        // The line, or the part of it in reach of the clip and where that starts (`within`).
        let (shown, start): (&[Pos2], (usize, f32)) = if whole {
            (points, (0, 0.0))
        } else {
            let (a, b) = measured.spans[i];
            if !reaches(a, b) {
                continue;
            }
            match within(points, lo, hi, &mut part) {
                Some(start) => (&part, start),
                None => continue,
            }
        };
        path.stroke = Stroke::new(pen.width, tint.of(pen.colour)).into();
        match &pen.dash {
            None => {
                path.points.clear();
                path.points.extend_from_slice(shown);
                t.tessellate_path(&path, &mut mesh);
            }
            Some(pattern) => {
                // One phase along each chain from where the stretch starts, or the chain does.
                let lengths = &measured.lengths;
                let origin = *origins.entry(*chain).or_insert_with(|| {
                    let paths: Vec<&[f64]> = (measured.chains.get(chain).into_iter().flatten())
                        .map(|&j| lengths[j].1.as_slice())
                        .collect();
                    roles::length_at(&paths, f64::from(clip.left()))
                });
                // The chain's length where the part starts.
                let flat = &lengths[i].1;
                let along = match start {
                    (0, _) => flat[1],
                    (first, cut) => flat[2 * first - 1] + f64::from(cut),
                };
                let phase = (along - origin) as f32;
                let mut dash = std::mem::take(&mut path.points);
                dashes(shown, pattern, phase, &mut dash, |d| {
                    std::mem::swap(&mut path.points, d);
                    t.tessellate_path(&path, &mut mesh);
                    std::mem::swap(&mut path.points, d);
                });
                path.points = dash;
            }
        }
    }
    for (q, tint) in &ink.dots {
        if !reaches(q.x - DOT_RADIUS, q.x + DOT_RADIUS) {
            continue;
        }
        t.tessellate_shape(
            Shape::Circle(CircleShape::filled(*q, DOT_RADIUS, tint.of(pen.colour))),
            &mut mesh,
        );
    }
    let painter = ui.painter().with_clip_rect(clip);
    painter.add(Shape::mesh(fills));
    painter.add(Shape::mesh(mesh));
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

/// A provisional window's dash and the gap after it, in points: a track's outlines of its items,
/// and the decoded paint from them.
pub(crate) const PROVISIONAL_DASH: [f32; 2] = [3.0, 2.0];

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

/// Row `rect` of channel `c` cut where the role painting it changes (`roles::stretches`), each
/// stretch the part of `rect` it covers and its pen: the latest paint with a declared role draws a
/// column, the sidecar's over decoded paint, and the trace's own pen the rest. Decoded paint from
/// an analysis's provisional window draws pale and dashed, another analysis's as it is. `rect`
/// alone, in the trace's pen, where nothing paints it.
fn stretches(f: &Frame, c: usize, rect: Rect) -> Vec<(Rect, Pen)> {
    let p = f.palette;
    let plain = Pen {
        colour: f.ink,
        width: p.line_weight,
        dash: None,
    };
    let name = f.facts.channels.get(c).map(|i| i.name.as_str());
    let (Some(name), false) = (name, f.roles.is_empty()) else {
        return vec![(rect, plain)];
    };
    let ppp = f.pixels_per_point;
    let column = |t: i64| ((f.view.x(t as f64) - rect.left()) * ppp).round() as i64;
    let d = f.decoded;
    // Each role twice: as itself, then as it paints from a provisional window, so the cut keeps
    // which analysis's paint draws each column and whether its window is provisional.
    let n = f.roles.len();
    let twins: Vec<Role> = (f.roles.iter())
        .chain(f.roles.iter())
        .enumerate()
        .map(|(k, r)| match k < n {
            true => r.clone(),
            false => Role {
                name: format!("{}\u{1}provisional", r.name),
                ..r.clone()
            },
        })
        .collect();
    let decoded: Vec<(i64, i64, &str)> = (d.paints.iter())
        .filter(|set| set.channels.is_empty() || set.channels.iter().any(|n| n == name))
        .flat_map(|set| {
            (set.paints.iter()).filter_map(|q| {
                let role = set.roles.get(usize::from(q.role))?;
                let at = f.roles.iter().position(|r| r.name == role.name)?;
                let twin = &twins[at + if set.provisional { n } else { 0 }];
                Some((column(q.span.start), column(q.span.end), twin.name.as_str()))
            })
        })
        .collect();
    let sidecar: Vec<(i64, i64, &str)> = (f.paints.iter())
        .filter(|q| q.channels.is_empty() || q.channels.iter().any(|n| n == name))
        .map(|q| (column(q.span.start), column(q.span.end), q.role.as_str()))
        .collect();
    let w = (rect.width() * ppp).round() as i64;
    let cut = over(
        &roles::stretches(&sidecar, f.roles, 0, w),
        &roles::stretches(&decoded, &twins, 0, w),
    );
    if cut.iter().all(|(s, _)| s.role.is_none()) {
        return vec![(rect, plain)];
    }
    cut.into_iter()
        .map(|(s, under)| {
            let x = |px: i64| rect.left() + px as f32 / ppp;
            let clip = Rect::from_x_y_ranges(x(s.px0)..=x(s.px1), rect.y_range());
            let provisional = under && s.role.is_some_and(|r| r >= n);
            let mut pen = (s.role)
                .and_then(|r| role_pen(f, &f.roles[r % n.max(1)].name))
                .unwrap_or_else(|| plain.clone());
            if provisional {
                pen.colour = pen.colour.gamma_multiply(p.pale);
                pen.dash.get_or_insert_with(|| PROVISIONAL_DASH.to_vec());
            }
            (clip, pen)
        })
        .collect()
}

/// Each piece's band from its least to its greatest value, filled, with lines along both
/// edges that step from one piece to the next where they join. A piece that doesn't join the
/// one before starts the edges' chains again, from `chain` on.
fn bands(
    pieces: &[Piece],
    view: &View,
    y_at: impl Fn(f64) -> f32,
    p: &Palette,
    ink: &mut Ink,
    chain: &mut u32,
) {
    let (mut top, mut bottom) = (Vec::new(), Vec::new());
    let mut drawing: Option<(Tint, f32, f32)> = None;
    for piece in pieces {
        let (x0, x1) = (view.x(piece.from), view.x(piece.to));
        let (yt, yb) = (y_at(piece.max), y_at(piece.min));
        let t = Tint::trace(p, piece.pale);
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

/// `p` onto `line`, along a level stretch where the two points before it are already on one.
fn step(line: &mut Vec<Pos2>, p: Pos2) {
    let n = line.len();
    if n >= 2 && line[n - 1].y == p.y && line[n - 2].y == p.y {
        line[n - 1].x = p.x;
    } else {
        line.push(p);
    }
}

/// The text of a marker's label: its number, then its label.
pub(crate) fn marker_text(m: &Marker) -> String {
    let a = &m.annotation;
    let number = a.values.as_ref().and_then(|v| v.get("number"));
    [number.map(String::as_str), a.label.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn graph(ui: &Ui, f: &Frame) {
    let l = f.layout;
    let p = f.palette;
    let px = 1.0 / ui.ctx().pixels_per_point();
    let field = f.field();
    let painter = ui.painter().with_clip_rect(l.rect);
    painter.rect_filled(field, 0.0, p.surface);
    let axis = {
        let _span = tracing::debug_span!("axes").entered();
        axes(ui, f, field)
    };
    let plot = ui.painter().with_clip_rect(l.plot);
    if let Some(c) = f.channel {
        let _span = tracing::debug_span!("trace").entered();
        let ink = trace(f, px, &plot);
        let cut = stretches(f, c, l.plot);
        let whole = cut.len() == 1;
        let measured = Measured::of(
            &ink,
            cut.len(),
            cut.iter().any(|(_, pen)| pen.dash.is_some()),
        );
        let _span = tracing::debug_span!("tessellate").entered();
        for (clip, pen) in &cut {
            paint(ui, &ink, &measured, pen, *clip, whole);
        }
    }
    for (&c, rect) in f.lanes.iter().zip(&l.lanes) {
        let _span = tracing::debug_span!("lane", channel = c).entered();
        lane(ui, f, c, *rect, px);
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
    {
        let _span = tracing::debug_span!("markers").entered();
        markers(f, &plot);
    }
    for (text, pos, align, font) in axis {
        let galley = painter.layout_no_wrap(text, font, p.ink_2);
        let at = align.anchor_size(pos, galley.size());
        if f.live.is_some_and(|r| r.intersects(at)) {
            continue;
        }
        painter.galley(at.min, galley, p.ink_2);
    }
    if let Some(rect) = l.key {
        key(ui, f, rect);
    }
}

/// The key: every role the sidecar declares, in its order, right-aligned along `rect`, each a
/// short line drawn as the role's lines are, then its label.
fn key(ui: &Ui, f: &Frame, rect: Rect) {
    let p = f.palette;
    let painter = ui.painter().with_clip_rect(rect);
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
        let line = vec![
            pos2(left - SWATCH_GAP - SWATCH, middle),
            pos2(left - SWATCH_GAP, middle),
        ];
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
        right = left - SWATCH_GAP - SWATCH - KEY_GAP;
    }
}

/// The rules across the field, and the labels of both axes and the lanes for drawing last.
fn axes(ui: &Ui, f: &Frame, field: Rect) -> Vec<(String, Pos2, Align2, egui::FontId)> {
    let l = f.layout;
    let p = f.palette;
    let painter = ui.painter().with_clip_rect(l.rect);
    let hair = Stroke::new(1.0, p.hair);
    let mut labels = Vec::new();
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
    painter.line_segment([l.axis.left_top(), l.axis.right_top()], hair);
    for t in &axis.ticks {
        let x = l.plot.left() + t.x as f32;
        painter.line_segment([pos2(x, field.top()), pos2(x, field.bottom())], hair);
        painter.line_segment(
            [pos2(x, l.axis.top()), pos2(x, l.axis.top() + 4.0)],
            Stroke::new(1.0, p.ink_2),
        );
        labels.push((
            t.label.clone(),
            pos2(x, l.axis.top() + 5.0),
            Align2::CENTER_TOP,
            p.figures.clone(),
        ));
    }
    let unit = (f.channel)
        .and_then(|c| f.facts.channels.get(c))
        .map_or("", |c| c.unit.as_str());
    // A graph of lanes alone has no value axis.
    let marks = f.channel.and_then(|_| {
        range_marks(ValueRange {
            lo: f.y.0,
            hi: f.y.1,
        })
    });
    if let Some(m) = marks {
        let right = l.gutter.right() - 6.0;
        let texts = format_marks(m.top, m.bottom, m.place, unit);
        for (value, text, align, nudge) in [
            (m.top, texts.as_ref().map(|t| &t.0), Align2::RIGHT_TOP, 1.0),
            (
                m.bottom,
                texts.as_ref().map(|t| &t.1),
                Align2::RIGHT_BOTTOM,
                -1.0,
            ),
        ] {
            let y = f.y_at(value);
            painter.line_segment([pos2(l.plot.left(), y), pos2(l.plot.right(), y)], hair);
            if let Some(text) = text {
                labels.push((
                    text.clone(),
                    pos2(right, y + nudge),
                    align,
                    p.figures.clone(),
                ));
            }
        }
    }
    for (&c, rect) in f.lanes.iter().zip(&l.lanes) {
        if let Some(info) = f.facts.channels.get(c) {
            labels.push((
                info.name.clone(),
                pos2(
                    l.gutter.right() - 6.0,
                    rect.top() + LANE_PAD + LANE_SWING / 2.0,
                ),
                Align2::RIGHT_CENTER,
                p.labels.clone(),
            ));
        }
    }
    labels
}

/// The trace's band fills, its lines and its dots, as tints of the colour each stretch draws in,
/// with the lost time shaded under them.
fn trace(f: &Frame, px: f32, plot: &egui::Painter) -> Ink {
    let p = f.palette;
    let mut ink = Ink::default();
    let Some(t) = f.trace else {
        return ink;
    };
    let w = &f.view.window;
    shade_lost(plot, f.view, f.layout.plot, t.lost(w), px, p);
    let mut chain = 0;
    bands(&t.pieces(w), f.view, |v| f.y_at(v), p, &mut ink, &mut chain);
    if let Some(points) = t.samples {
        let mut line = Vec::new();
        let mut drawing: Option<(Tint, i64, f32)> = None;
        chain += 2;
        for s in points {
            if s.value.is_nan() {
                if let Some((was, _, _)) = drawing.take() {
                    ink.line(&mut line, was, chain);
                    chain += 1;
                }
                continue;
            }
            let c = Tint::trace(p, s.flagged);
            let (x0, x1, y) = (
                f.view.x(s.tick as f64),
                f.view.x(s.end as f64),
                f.y_at(s.value),
            );
            let joined = s.joined && drawing.is_some_and(|(_, end, _)| end == s.tick);
            match drawing {
                Some((same, _, _)) if joined && same == c => {
                    step(&mut line, pos2(x0, y));
                    step(&mut line, pos2(x1, y));
                }
                _ => {
                    if let Some((was, _, before)) = drawing {
                        ink.line(&mut line, was, chain);
                        if joined {
                            line.push(pos2(x0, before));
                        } else {
                            chain += 1;
                        }
                    }
                    line.extend([pos2(x0, y), pos2(x1, y)]);
                }
            }
            drawing = Some((c, s.end, y));
        }
        if let Some((c, _, _)) = drawing {
            ink.line(&mut line, c, chain);
        }
        let shown = points
            .iter()
            .filter(|s| s.tick >= w.start && s.tick < w.end)
            .count();
        if shown > 0 && f.view.width / shown as f32 >= DOT_SPACING {
            for s in points.iter().filter(|s| !s.value.is_nan()) {
                ink.dots.push((
                    pos2(f.view.x(s.tick as f64), f.y_at(s.value)),
                    Tint::trace(p, s.flagged),
                ));
            }
        }
    }
    ink
}

/// Digital channel `c`'s lane: its gaps shaded, its levels as lines, and where edges crowd, the
/// band between the levels and each level's rail at the opacities `shade` gives them, each
/// stretch in its pen. Inside the answer's `around`, the answer's columns; past it, the channel's
/// columns over the extent, so a window the answer doesn't yet cover draws its levels too.
fn lane(ui: &Ui, f: &Frame, c: usize, rect: Rect, px: f32) {
    let p = f.palette;
    let Some(held) = f.held else { return };
    let Some(at) = held.request.channels.iter().position(|&x| x == c) else {
        return;
    };
    let Some(Drawn::Digital { columns, gaps }) = held.answer.channels.get(at) else {
        return;
    };
    let strip = (held.request.fallbacks.iter())
        .position(|&(x, _)| x == c)
        .and_then(|i| held.answer.fallbacks.get(i));
    let fallback = strip.and_then(|s| match &s.channel {
        Drawn::Digital { columns, gaps } => Some((&s.grid, columns, gaps)),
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
    let high = rect.top() + LANE_PAD;
    let low = high + LANE_SWING;
    let w = &f.view.window;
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
        if let Some((x0, x1)) = f.across(from as f64, to as f64, px) {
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
        let mut ks = columns_over(fg, w.start, w.end.min(a.start));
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
        ks: columns_over(g, w.start.max(a.start), w.end.min(a.end)),
        from: f64::NEG_INFINITY,
        to: f64::INFINITY,
    });
    if let Some((fg, fc, _)) = fallback {
        let mut ks = columns_over(fg, w.start.max(a.end), w.end);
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
    let cut = stretches(f, c, rect);
    let whole = cut.len() == 1;
    // A lane's geometry follows its line's width: one ink a width its stretches draw at.
    let mut inks: Vec<(f32, Ink, Measured)> = Vec::new();
    for (clip, pen) in &cut {
        let at = match inks.iter().position(|(width, ..)| *width == pen.width) {
            Some(at) => at,
            None => {
                let ink = lane_ink(f, &runs, rect, px, pen.width);
                // Dashed if any stretch at this width is.
                let dashed = (cut.iter()).any(|(_, p)| p.width == pen.width && p.dash.is_some());
                let measured = Measured::of(&ink, cut.len(), dashed);
                inks.push((pen.width, ink, measured));
                inks.len() - 1
            }
        };
        let _span = tracing::debug_span!("tessellate").entered();
        let (_, ink, measured) = &inks[at];
        paint(ui, ink, measured, pen, *clip, whole);
    }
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
/// from its `runs` in order.
fn lane_ink(f: &Frame, runs: &[Run], rect: Rect, px: f32, weight: f32) -> Ink {
    let high = rect.top() + LANE_PAD;
    let low = high + LANE_SWING;
    let width = f64::from(weight / px);
    let mut cols: Vec<Col> = Vec::with_capacity(runs.iter().map(|r| r.ks.len()).sum());
    for (i, r) in runs.iter().enumerate() {
        let g = r.grid;
        let looks = shade::looks(r.columns, r.ks.clone(), width, g.per, f.facts.timebase);
        for k in r.ks.clone() {
            let start = g.x0 + k as f64 * g.per;
            let pulse = match looks[k] {
                Look::Pulse { at, .. } => f.view.x(g.x0 + at * g.per),
                _ => 0.0,
            };
            cols.push(Col {
                x0: f.view.x(start.max(r.from)),
                x1: f.view.x((g.x0 + (k + 1) as f64 * g.per).min(r.to)),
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

/// The window's markers, the recording's and those a decode resolves, in order of tick and then
/// of sidecar order: a line each with a halo, and labels in up to three rows across the plot's
/// top, each in the first row with room for it, drawn once every line is. A cited marker pending
/// draws pale and dashed, and one missing dashed in the attention ink, each keeping its label.
fn markers(f: &Frame, plot: &egui::Painter) {
    let p = f.palette;
    let rect = f.layout.plot;
    let page = f.held.map(|h| &h.answer.markers.window);
    let own = page.into_iter().flat_map(|page| &page.entries);
    let mut all: Vec<(i64, u64, String, CitedLook)> = own
        .map(|m| {
            (
                m.cursor.tick,
                m.cursor.arrival,
                marker_text(m),
                CitedLook::Current,
            )
        })
        .chain(
            f.decoded
                .cited
                .iter()
                .map(|m| (m.tick, m.arrival, m.text.clone(), m.look)),
        )
        .collect();
    all.sort_by_key(|&(tick, arrival, _, _)| (tick, arrival));
    let mut occupied = [rect.left() - 1.0; 3];
    let mut labels = Vec::new();
    for (tick, _, text, look) in all {
        let x = f.view.x(tick as f64);
        if x < rect.left() || x > rect.right() {
            continue;
        }
        let ink = match look {
            CitedLook::Current => p.ink,
            CitedLook::Pending => p.ink_2.gamma_multiply(p.pale),
            CitedLook::Missing => p.attention_ink,
        };
        let line = [pos2(x, rect.top()), pos2(x, rect.bottom())];
        plot.line_segment(line, Stroke::new(3.0, p.surface));
        match look {
            CitedLook::Current => {
                plot.line_segment(line, Stroke::new(1.0, ink));
            }
            _ => {
                let [dash, gap] = PROVISIONAL_DASH;
                plot.extend(Shape::dashed_line(&line, Stroke::new(1.0, ink), dash, gap));
            }
        }
        if text.is_empty() {
            continue;
        }
        let galley = plot.layout_no_wrap(text, p.labels.clone(), ink);
        let left = (x + 3.0)
            .min(rect.right() - galley.size().x)
            .max(rect.left());
        if let Some((row, right)) = occupied
            .iter_mut()
            .enumerate()
            .find(|(_, right)| **right < left)
        {
            *right = left + galley.size().x + 8.0;
            let top = rect.top() + LABEL_TOP + row as f32 * f.layout.label_row;
            labels.push((pos2(left, top), galley, ink));
        }
    }
    for (pos, galley, ink) in labels {
        plot.rect_filled(Rect::from_min_size(pos, galley.size()), 0.0, p.surface);
        plot.galley(pos, galley, ink);
    }
    if page.is_some_and(|page| page.next.is_some()) {
        let galley = plot.layout_no_wrap(NOTE.into(), p.labels.clone(), p.ink_2);
        let pos = pos2(rect.left() + 6.0, rect.bottom() - 6.0 - galley.size().y);
        plot.rect_filled(Rect::from_min_size(pos, galley.size()), 0.0, p.surface);
        plot.galley(pos, galley, p.ink_2);
    }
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
            let (lo, hi) = fitted(raw, include_zero, 0, 0.0, rect.height());
            let y_at = |v: f64| rect.bottom() - ((v - lo) / (hi - lo)) as f32 * rect.height();
            let mut ink = Ink::default();
            bands(&pieces, &view, y_at, p, &mut ink, &mut 0);
            let pen = Pen {
                colour: trace,
                width: p.line_weight,
                dash: None,
            };
            let _span = tracing::debug_span!("tessellate").entered();
            paint(ui, &ink, &Measured::of(&ink, 1, false), &pen, rect, true);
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
    use egui::epaint::{PathShape, TessellationOptions, Tessellator};
    use egui::{Color32, Mesh, Pos2, Rect, Stroke, pos2};
    use escapement_tickwave_view::format::annotations::Role;
    use escapement_tickwave_view::roles::{self, Stretch};

    use super::{PROVISIONAL_DASH, over, reach, within};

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
}
