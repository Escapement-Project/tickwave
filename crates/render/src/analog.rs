//! An analog row as the web view draws it (web/src/render/plot.ts, `#drawRow`, `#drawTrace` and
//! `#analogShapes`): its value range, its two marks in the names column with their rules across
//! the plot, and its trace. The trace is the columns' envelope, or a line through the samples
//! where they are fewer than the columns, with a dot on each once they stand apart; the spans the
//! instrument lost are washed.

use std::ops::Range;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_view::readouts::{MINUS, NBSP, format_marks};
use escapement_tickwave_view::roles::length_at;
use escapement_tickwave_view::scale::{
    Marks, ScaleLimits, ValueRange, edge_place, fit_range, mark_places, range_marks, rounded,
};
use escapement_tickwave_view::spans::{ChannelPlace, known_spans};
use escapement_tickwave_view::{AnalogColumns, Drawn, Oversample, Point, Recording};

use crate::Error;
use crate::plot::{AXIS_PX, LINE_WEIGHT, Layout, View, WASH};
use crate::scene::{Dash, Item, Paint};
use crate::text::{Face, Text};

/// An analog row's height in a view (`analogHeight`), and the room above one that isn't the
/// first, which keeps its top mark off the row above.
pub(crate) const ROW: f64 = 72.0;
pub(crate) const ABOVE: f64 = 8.0;
/// A value range spans its row less this at either end (`valueY`).
const INSET: f64 = 6.0;
/// The samples stand this far apart, in CSS px, before each takes a dot.
const DOTS_APART: f64 = 8.0;

/// A row's value range: the values at its bottom and top, and the values its marks label with the
/// decimal place they carry; none where no round value falls inside (`range_marks`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Values {
    pub lo: f64,
    pub hi: f64,
    pub marks: Option<Marks>,
}

/// The least and greatest value channel `c` holds over the whole recording, as a view's base reads
/// them: every level's buckets hold the same, so the coarsest is read. Infinity and −infinity
/// where it holds none.
pub(crate) fn extremes(
    rec: &Recording,
    c: usize,
    cancel: &AtomicBool,
) -> Result<(f64, f64), Error> {
    let over = Oversample::By(std::num::NonZeroU32::MIN);
    let drawn = rec.render_columns(c, 0..rec.length(), 1, over, cancel, &|_, _| {})?;
    let Drawn::Analog { columns, .. } = drawn else {
        return Ok((f64::INFINITY, f64::NEG_INFINITY));
    };
    let finite = |v: &&f64| v.is_finite();
    let lo = (columns.min.iter())
        .filter(finite)
        .fold(f64::INFINITY, |a, &b| a.min(b));
    let hi = (columns.max.iter())
        .filter(finite)
        .fold(f64::NEG_INFINITY, |a, &b| a.max(b));
    Ok((lo, hi))
}

/// A whole range, `lo` to `hi`, out to round steps (`scale::rounded`), its marks at its edges.
pub(crate) fn whole(lo: f64, hi: f64, resolution: Option<f64>) -> Option<Values> {
    let r = rounded(ValueRange { lo, hi }, resolution)?;
    Some(Values {
        lo: r.lo,
        hi: r.hi,
        marks: Some(Marks {
            top: r.hi,
            bottom: r.lo,
            place: r.place,
        }),
    })
}

/// `whole` fitted to the values `shown`, within `limits`, its marks a set range's (`range_marks`)
/// by `resolution`; `whole` where none were shown. With `edges`, as an overlaid trace on its own
/// scale has them: the marks at the range's edges, at `edge_place`.
pub(crate) fn fitted(
    whole: &Values,
    shown: Option<ValueRange>,
    limits: &ScaleLimits,
    resolution: Option<f64>,
    edges: bool,
) -> Values {
    let Some(r) = shown.and_then(|v| fit_range(v.lo, v.hi, limits)) else {
        return *whole;
    };
    let marks = match edges {
        true => edge_place(r, resolution).map(|place| Marks {
            top: r.hi,
            bottom: r.lo,
            place,
        }),
        false => range_marks(r, resolution),
    };
    Values {
        lo: r.lo,
        hi: r.hi,
        marks,
    }
}

/// The widest label a mark in `unit` takes, which the names column holds room for while the
/// values are fitted and their marks follow them (plot.ts's `widestLabels`).
pub(crate) fn widest(text: &Text, unit: &str) -> f64 {
    let label = format!("{MINUS}888.888{NBSP}M{unit}");
    f64::from(text.width(Face::Text400, AXIS_PX as f32, &label))
}

/// Where value `v` sits in a row at `top`, `height` tall, over `r`, in CSS px (`valueY`).
pub(crate) fn value_y((top, height): (f64, f64), r: &Values, v: f64) -> f64 {
    let bottom = top + height - INSET;
    bottom - (v - r.lo) / (r.hi - r.lo) * (height - 2.0 * INSET)
}

/// `r`'s two labels, top and bottom, in `unit`; None where it has no marks or they aren't finite.
pub(crate) fn labels(r: &Values, unit: &str) -> Option<(String, String)> {
    let m = r.marks?;
    format_marks(m.top, m.bottom, m.place, unit)
}

/// The width the names column needs for `r`'s labels.
pub(crate) fn labels_width(text: &Text, r: &Values, unit: &str) -> f64 {
    labels(r, unit).map_or(0.0, |(t, b)| {
        let w = |s: &str| f64::from(text.width(Face::Text400, AXIS_PX as f32, s));
        w(&t).max(w(&b))
    })
}

/// Text in the axis's face, its end at `right`, as a canvas draws it right-aligned.
pub(crate) fn right_aligned(
    text: &Text,
    right: f64,
    y: f64,
    label: &str,
    s: f64,
    out: &mut Vec<Item>,
) {
    let w = f64::from(text.width(Face::Text400, AXIS_PX as f32, label));
    text.draw(Face::Text400, label);
    out.push(Item::Text {
        x: (right - w) * s,
        y: y * s,
        face: Face::Text400,
        size: AXIS_PX * s,
        paint: Paint::Role("ink-2"),
        text: label.to_owned(),
        squeeze: None,
    });
}

/// Hairlines across the plot at each of `ys`, in CSS px.
pub(crate) fn rules(l: &Layout, ys: &[f64], s: f64, out: &mut Vec<Item>) {
    out.push(Item::Path {
        runs: (ys.iter())
            .map(|&y| vec![(l.left * s, y * s), (l.right * s, y * s)])
            .collect(),
        width: s,
        paint: Paint::Role("hair"),
        dash: None,
    });
}

/// A channel's row's marks, as `#drawScaleMarks` writes them: each label at its value in the names
/// column, right-aligned to it, the top one under its rule and the bottom one over it, and a
/// hairline across the plot at each; one where the two meet, on the side that keeps it in the row
/// (`mark_places`).
pub(crate) fn marks(
    text: &Text,
    l: &Layout,
    row: (f64, f64),
    r: &Values,
    unit: &str,
    s: f64,
    out: &mut Vec<Item>,
) {
    let (Some(m), Some((top_label, bottom_label))) = (r.marks, labels(r, unit)) else {
        return;
    };
    let mut ys = Vec::new();
    for (value, under) in mark_places(ValueRange { lo: r.lo, hi: r.hi }, &m) {
        let y = value_y(row, r, value);
        match under {
            true => {
                right_aligned(text, l.left - 6.0, y + 7.0, &top_label, s, out);
                ys.push((y + 0.5).round() + 0.5);
            }
            false => {
                right_aligned(text, l.left - 6.0, y + 2.0, &bottom_label, s, out);
                ys.push((y - 0.5).round() + 0.5);
            }
        }
    }
    rules(l, &ys, s, out);
}

/// What an analog read gives a row's trace: its columns, and its samples where they are fewer.
pub(crate) struct Read<'a> {
    pub columns: &'a AnalogColumns,
    pub samples: Option<&'a [Point]>,
}

/// The least and greatest value `read` draws over `window`: its samples there where it draws a
/// line, else its columns'. None where it draws none. plot.ts's `shown`, which a fit follows.
pub(crate) fn shown(read: &Read, window: &Range<i64>) -> Option<ValueRange> {
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    match read.samples {
        Some(points) => {
            for p in points
                .iter()
                .filter(|p| window.contains(&p.tick) || p.tick == window.end)
            {
                if !p.value.is_nan() {
                    lo = lo.min(p.value);
                    hi = hi.max(p.value);
                }
            }
        }
        None => {
            let c = read.columns;
            for (&min, &max) in c.min.iter().zip(&c.max) {
                if min <= max {
                    lo = lo.min(min);
                    hi = hi.max(max);
                }
            }
        }
    }
    (lo <= hi).then_some(ValueRange { lo, hi })
}

/// The trace a row draws in: its paint, and where it is dashed its dash and gap lengths in line
/// widths.
#[derive(Clone, Debug)]
pub(crate) struct Look {
    pub paint: Paint,
    pub dash: Option<Vec<f64>>,
}

/// An analog trace in a row, over `r`, from its read, in `look`: clipped to the channel's data and
/// the plot, each span of its data on its own, as `#drawTrace` draws it. Columns `per` ticks wide,
/// a device px each from the plot's left.
///
/// A dashed line's phase runs from where its span of data starts on the plot. A band has no line to
/// dash: it is cut along x to the dash instead, from the same place, but for each column whose band
/// is taller than two line widths, which draws whole so a step or a spike never falls in a gap.
#[expect(
    clippy::too_many_arguments,
    reason = "a row's place and range, its read and data, and the list it adds to"
)]
pub(crate) fn trace(
    v: &View,
    row: (f64, f64),
    r: &Values,
    read: &Read,
    place: &ChannelPlace,
    per: f64,
    look: &Look,
    s: f64,
    out: &mut Vec<Item>,
) {
    let l = v.layout;
    let w = v.window;
    let (x0, x1) = (
        l.left.max(v.x(place.start() as f64)),
        l.right.min(v.x(place.end() as f64)),
    );
    if x1 <= x0 {
        return;
    }
    let lw = (LINE_WEIGHT * s).round().max(1.0);
    let pattern: Option<Vec<f64>> =
        (look.dash.as_ref()).map(|d| d.iter().map(|x| x * lw).collect());
    let (top, height) = row;
    let (y_top, y_bottom) = ((top + INSET) * s, (top + height - INSET) * s);
    let y = |value: f64| y_bottom - (value - r.lo) / (r.hi - r.lo) * (y_bottom - y_top);
    // Each span of the channel's data, in device px across the plot: nothing joins across a
    // break. A sample just past the window belongs to the span it starts in.
    let (from, to) = match read.samples {
        Some(p) if !p.is_empty() => (w.start.min(p[0].tick), w.end.max(p[p.len() - 1].end)),
        _ => (w.start, w.end),
    };
    let pieces: Vec<(Range<i64>, f64, f64)> = (known_spans(place, from, to).into_iter())
        .filter_map(|span| {
            let a = (x0.max(v.x(span.start as f64)) * s).round();
            let b = (x1.min(v.x(span.end as f64)) * s).round();
            (b > a).then_some((span, a, b))
        })
        .collect();
    if pieces.is_empty() {
        return;
    }
    let across = |runs: &[(f64, f64)]| {
        (runs.iter())
            .map(|&(a, b)| (a, top * s, b - a, height * s))
            .collect::<Vec<_>>()
    };
    let spans: Vec<(f64, f64)> = pieces.iter().map(|&(_, a, b)| (a, b)).collect();
    let left = l.left * s;
    match read.samples {
        Some(points) => {
            // Fewer samples than columns: a line through them, a span of the data a line.
            let period = (points.iter())
                .map(|p| p.end - p.tick)
                .filter(|&d| d > 0)
                .min()
                .unwrap_or(i64::MAX);
            let dots = period as f64 / per >= DOTS_APART * s;
            let mut lines: Vec<(i64, Vec<(f64, f64)>)> = Vec::new();
            let mut at = Vec::new();
            for p in points {
                if !p.joined {
                    lines.push((p.tick, Vec::new()));
                }
                if p.value.is_nan() {
                    continue;
                }
                let q = (left + (p.tick - w.start) as f64 / per, y(p.value));
                if let Some((_, line)) = lines.last_mut() {
                    line.push(q);
                }
                if dots {
                    at.push(q);
                }
            }
            let mut drawn = Vec::new();
            match &pattern {
                None => drawn.push(Item::Path {
                    runs: lines.into_iter().map(|(_, line)| line).collect(),
                    width: lw,
                    paint: look.paint,
                    dash: None,
                }),
                Some(pattern) => {
                    for (tick, line) in lines {
                        // Its phase from where its span starts on the plot.
                        let Some(&(_, a, _)) =
                            (pieces.iter()).find(|(span, ..)| span.contains(&tick))
                        else {
                            continue;
                        };
                        let origin = length_at(&[along(&line)], a);
                        drawn.push(Item::Path {
                            runs: vec![line],
                            width: lw,
                            paint: look.paint,
                            dash: Some(Dash {
                                pattern: pattern.clone(),
                                offset: -origin,
                            }),
                        });
                    }
                }
            }
            if !at.is_empty() {
                drawn.push(Item::Dots {
                    at,
                    radius: lw,
                    paint: look.paint,
                });
            }
            out.push(Item::Clip {
                rects: across(&spans),
                items: drawn,
            });
        }
        None => {
            let c = read.columns;
            let x0 = left.round();
            let area = Item::Area {
                runs: bands(&c.min, &c.max, &c.joined, x0, lw, &y),
                paint: look.paint,
                alpha: 1.0,
            };
            let rects = match &pattern {
                None => across(&spans),
                Some(pattern) => {
                    let steep = steep(&c.min, &c.max, x0, lw, &y);
                    let runs: Vec<(f64, f64)> = (spans.iter())
                        .flat_map(|&(a, b)| dash_runs(a, b, pattern, &steep))
                        .collect();
                    across(&runs)
                }
            };
            out.push(Item::Clip {
                rects,
                items: vec![area],
            });
        }
    }
}

/// A line's points' x and its length along it to each, flat, as `roles::length_at` takes a path.
fn along(line: &[(f64, f64)]) -> Vec<f64> {
    let mut flat = Vec::with_capacity(2 * line.len());
    let mut length = 0.0;
    for (k, &(x, y)) in line.iter().enumerate() {
        if k > 0 {
            let (px, py) = line[k - 1];
            length += (x - px).hypot(y - py);
        }
        flat.extend([x, length]);
    }
    flat
}

/// The columns, a device px each from `x0`, whose band is taller than two lines `lw` wide: its
/// values' span more than a line's width, at `y`. Neighbours are joined.
fn steep(min: &[f64], max: &[f64], x0: f64, lw: f64, y: &dyn Fn(f64) -> f64) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = Vec::new();
    for k in 0..min.len() {
        if min[k] <= max[k] && y(min[k]) - y(max[k]) > lw {
            let x = x0 + k as f64;
            match out.last_mut() {
                Some(last) if last.1 == x => last.1 = x + 1.0,
                _ => out.push((x, x + 1.0)),
            }
        }
    }
    out
}

/// Where a dashed band draws from `a` to `b` along x: each dash of `pattern`, dash and gap
/// lengths, from `a`, and each of `steep` whole, within `a` to `b`; in order, those that meet
/// joined. plot.ts's `dashClip`.
fn dash_runs(a: f64, b: f64, pattern: &[f64], steep: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut runs = Vec::new();
    let period: f64 = pattern.iter().sum();
    if period > 0.0 && pattern.iter().all(|x| x.is_finite() && *x >= 0.0) {
        let (mut x, mut k) = (a, 0);
        while x < b {
            if k % 2 == 0 && pattern[k] > 0.0 {
                runs.push((x, (x + pattern[k]).min(b)));
            }
            x += pattern[k];
            k = (k + 1) % pattern.len();
        }
    } else {
        runs.push((a, b));
    }
    runs.extend(
        (steep.iter())
            .filter(|&&(from, to)| to > a && from < b)
            .map(|&(from, to)| (from.max(a), to.min(b))),
    );
    runs.sort_by(|p, q| p.0.total_cmp(&q.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for r in runs {
        match out.last_mut() {
            Some(last) if r.0 <= last.1 => last.1 = last.1.max(r.1),
            _ => out.push(r),
        }
    }
    out
}

/// Each run of joined columns with a band as one outline, along the bands' tops and back along
/// their bottoms, a line's width beyond the values either side, with a corner only where a band's
/// end moves: the columns' `min`, `max` and `joined`, column 0 at `x0`, values at `y`.
fn bands(
    min: &[f64],
    max: &[f64],
    joined: &[bool],
    x0: f64,
    lw: f64,
    y: &dyn Fn(f64) -> f64,
) -> Vec<Vec<(f64, f64)>> {
    let count = min.len();
    let full = |k: usize| min[k] <= max[k];
    let mut out = Vec::new();
    let mut k = 0;
    while k < count {
        if !full(k) {
            k += 1;
            continue;
        }
        let mut outline = Vec::new();
        let mut top = y(max[k]) - lw / 2.0;
        outline.push((x0 + k as f64, top));
        let mut j = k;
        while j < count && full(j) && (j == k || joined[j]) {
            let t = y(max[j]) - lw / 2.0;
            if t != top {
                outline.push((x0 + j as f64, top));
                outline.push((x0 + j as f64, t));
                top = t;
            }
            j += 1;
        }
        let mut bottom = y(min[j - 1]) + lw / 2.0;
        outline.push((x0 + j as f64, top));
        outline.push((x0 + j as f64, bottom));
        for m in (k..j.saturating_sub(1)).rev() {
            let b = y(min[m]) + lw / 2.0;
            if b != bottom {
                outline.push((x0 + m as f64 + 1.0, bottom));
                outline.push((x0 + m as f64 + 1.0, b));
                bottom = b;
            }
        }
        outline.push((x0 + k as f64, bottom));
        out.push(outline);
        k = j;
    }
    out
}

/// Where a row's channels lost data, `lost`, each washed once across the row: the spans meet, so
/// no wash lies over another, and each is at least a CSS px wide. Clipped to the plot.
pub(crate) fn washes(
    v: &View,
    (top, height): (f64, f64),
    lost: &[Range<i64>],
    s: f64,
    out: &mut Vec<Item>,
) {
    let l = v.layout;
    let mut spans: Vec<(f64, f64)> = (lost.iter())
        .filter_map(|g| {
            let a = l.left.max(v.x(g.start as f64));
            let b = l.right.min(v.x(g.end as f64));
            (b > a).then_some((a, b.max(a + 1.0)))
        })
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut at: Option<(f64, f64)> = None;
    for span in spans.into_iter().map(Some).chain([None]) {
        if let (Some(a), Some(sp)) = (at.as_mut(), span)
            && sp.0 <= a.1
        {
            a.1 = a.1.max(sp.1);
            continue;
        }
        if let Some((a, b)) = at {
            out.push(Item::Rect {
                x: a * s,
                y: top * s,
                w: (b - a) * s,
                h: height * s,
                paint: Paint::Role("ink"),
                alpha: WASH,
            });
        }
        at = span;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dashed_band_draws_each_dash_from_its_start_and_each_steep_column_whole() {
        // Three on, one off, from 10; a steep column fills the second gap, and the runs it meets
        // join it.
        let runs = dash_runs(10.0, 30.0, &[3.0, 1.0], &[(17.0, 18.0)]);
        assert_eq!(
            runs,
            vec![(10.0, 13.0), (14.0, 21.0), (22.0, 25.0), (26.0, 29.0)]
        );
        // A steep column past the band is left out; one across its end is cut there.
        assert_eq!(
            dash_runs(0.0, 2.0, &[1.0, 1.0], &[(1.5, 4.0), (5.0, 6.0)]),
            vec![(0.0, 1.0), (1.5, 2.0)]
        );
    }

    #[test]
    fn a_column_is_steep_where_its_values_span_more_than_a_line() {
        // A line 2 px wide; ten px a value.
        let y = |v: f64| 100.0 - 10.0 * v;
        let min = [1.0, 1.0, 1.0, 1.0, f64::INFINITY];
        let max = [1.1, 1.2, 1.3, 2.0, f64::NEG_INFINITY];
        assert_eq!(steep(&min, &max, 5.0, 2.0, &y), vec![(7.0, 9.0)]);
    }

    #[test]
    fn a_line_is_measured_along_it() {
        assert_eq!(
            along(&[(0.0, 0.0), (3.0, 4.0), (6.0, 4.0)]),
            vec![0.0, 0.0, 3.0, 5.0, 6.0, 8.0]
        );
    }

    #[test]
    fn a_band_is_one_outline_a_run_of_joined_columns() {
        // Two joined, an empty column, then two a break parts.
        let min = [1.0, 1.0, f64::INFINITY, 2.0, 2.0];
        let max = [1.0, 2.0, f64::NEG_INFINITY, 2.0, 3.0];
        let joined = [false, true, false, false, false];
        // Ten device px a value, from 0 at 100; a line 2 px wide.
        let y = |v: f64| 100.0 - 10.0 * v;
        let out = bands(&min, &max, &joined, 0.0, 2.0, &y);
        assert_eq!(out.len(), 3, "{out:?}");
        assert_eq!(
            out[0],
            vec![
                (0.0, 89.0),
                (1.0, 89.0),
                (1.0, 79.0),
                (2.0, 79.0),
                (2.0, 91.0),
                (0.0, 91.0)
            ]
        );
        assert_eq!(
            out[1],
            vec![(3.0, 79.0), (4.0, 79.0), (4.0, 81.0), (3.0, 81.0)]
        );
        assert_eq!(out[2][0], (4.0, 69.0));
    }
}
