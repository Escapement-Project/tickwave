//! An analog row as the web view draws it (web/src/render/plot.ts, `#drawRow`, `#drawTrace` and
//! `#analogShapes`): its value range, its two marks in the names column with their rules across
//! the plot, and its trace. The trace is the columns' envelope, or a line through the samples
//! where they are fewer than the columns, with a dot on each once they stand apart; the spans the
//! instrument lost are washed.

use std::ops::Range;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_view::readouts::{format_marks, nice_step};
use escapement_tickwave_view::scale::Marks;
use escapement_tickwave_view::spans::{ChannelPlace, known_spans};
use escapement_tickwave_view::{AnalogColumns, Drawn, Oversample, Point, Recording};

use crate::Error;
use crate::plot::{AXIS_PX, LINE_WEIGHT, Layout, View, WASH};
use crate::scene::{Item, Paint};
use crate::text::{Face, Text};

/// An analog row's height in a view (`analogHeight`), and the room above one that isn't the
/// first, which keeps its top mark off the row above.
pub(crate) const ROW: f64 = 72.0;
pub(crate) const ABOVE: f64 = 8.0;
/// A value range spans its row less this at either end (`valueY`).
const INSET: f64 = 6.0;
/// The samples stand this far apart, in CSS px, before each takes a dot.
const DOTS_APART: f64 = 8.0;

/// A row's value range: the values at its bottom and top, and the values its two marks label with
/// the decimal place they carry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Values {
    pub lo: f64,
    pub hi: f64,
    pub marks: Marks,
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

/// A whole range, `lo` to `hi`, out to round steps of a quarter of its spread, its marks at its
/// edges: plot.ts's `rounded`. A range with no spread takes the channel's `resolution`, a
/// thousandth of its value or 1e-12, whichever is largest.
pub(crate) fn rounded(lo: f64, hi: f64, resolution: Option<f64>) -> Option<Values> {
    let lo0 = if lo.is_finite() { lo } else { 0.0 };
    let hi0 = if hi.is_finite() { hi.max(lo0) } else { lo0 };
    let spread = match hi0 > lo0 {
        true => hi0 - lo0,
        false => resolution.unwrap_or(0.0).max(hi0.abs() * 1e-3).max(1e-12),
    };
    let step = nice_step(spread / 4.0)?;
    let low = (lo0 / step.step).floor() * step.step;
    let high = ((hi0 / step.step).ceil() * step.step).max(low + step.step);
    Some(Values {
        lo: low,
        hi: high,
        marks: Marks {
            top: high,
            bottom: low,
            place: step.place,
        },
    })
}

/// Where value `v` sits in a row at `top`, `height` tall, over `r`, in CSS px (`valueY`).
pub(crate) fn value_y((top, height): (f64, f64), r: &Values, v: f64) -> f64 {
    let bottom = top + height - INSET;
    bottom - (v - r.lo) / (r.hi - r.lo) * (height - 2.0 * INSET)
}

/// `r`'s two labels, top and bottom, in `unit`; None where its marks aren't finite.
pub(crate) fn labels(r: &Values, unit: &str) -> Option<(String, String)> {
    format_marks(r.marks.top, r.marks.bottom, r.marks.place, unit)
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
    });
}

/// A channel's row's two marks, as `#drawRow` writes them: each label at its value in the names
/// column, right-aligned to it, the top one under its rule and the bottom one over it, and a
/// hairline across the plot at each.
pub(crate) fn marks(
    text: &Text,
    l: &Layout,
    row: (f64, f64),
    r: &Values,
    unit: &str,
    s: f64,
    out: &mut Vec<Item>,
) {
    let Some((top_label, bottom_label)) = labels(r, unit) else {
        return;
    };
    let (top, bottom) = (
        value_y(row, r, r.marks.top),
        value_y(row, r, r.marks.bottom),
    );
    right_aligned(text, l.left - 6.0, top + 7.0, &top_label, s, out);
    right_aligned(text, l.left - 6.0, bottom + 2.0, &bottom_label, s, out);
    let ys = [(top + 0.5).round() + 0.5, (bottom - 0.5).round() + 0.5];
    rules(l, &ys, s, out);
}

/// What an analog read gives a row's trace: its columns, and its samples where they are fewer.
pub(crate) struct Read<'a> {
    pub columns: &'a AnalogColumns,
    pub samples: Option<&'a [Point]>,
}

/// The trace a row draws in: its paint.
#[derive(Clone, Debug)]
pub(crate) struct Look {
    pub paint: Paint,
}

/// An analog trace in a row, over `r`, from its read, in `look`: clipped to the channel's data and
/// the plot, each span of its data on its own, as `#drawTrace` draws it. Columns `per` ticks wide,
/// a device px each from the plot's left.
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
    let (top, height) = row;
    let (y_top, y_bottom) = ((top + INSET) * s, (top + height - INSET) * s);
    let y = |value: f64| y_bottom - (value - r.lo) / (r.hi - r.lo) * (y_bottom - y_top);
    // Each span of the channel's data, in device px across the plot: nothing joins across a
    // break. A sample just past the window belongs to the span it starts in.
    let (from, to) = match read.samples {
        Some(p) if !p.is_empty() => (w.start.min(p[0].tick), w.end.max(p[p.len() - 1].end)),
        _ => (w.start, w.end),
    };
    let spans = known_spans(place, from, to);
    let piece = |span: &Range<i64>| {
        let a = (x0.max(v.x(span.start as f64)) * s).round();
        let b = (x1.min(v.x(span.end as f64)) * s).round();
        (b > a).then_some((a, b))
    };
    let pieces: Vec<(f64, f64)> = spans.iter().filter_map(piece).collect();
    if pieces.is_empty() {
        return;
    }
    let rects = (pieces.iter())
        .map(|&(a, b)| (a, top * s, b - a, height * s))
        .collect();
    let left = l.left * s;
    let mut drawn = Vec::new();
    match read.samples {
        Some(points) => {
            // Fewer samples than columns: a line through them, a span of the data a line.
            let period = (points.iter())
                .map(|p| p.end - p.tick)
                .filter(|&d| d > 0)
                .min()
                .unwrap_or(i64::MAX);
            let dots = period as f64 / per >= DOTS_APART * s;
            let mut lines: Vec<Vec<(f64, f64)>> = Vec::new();
            let mut at = Vec::new();
            for p in points {
                if !p.joined {
                    lines.push(Vec::new());
                }
                if p.value.is_nan() {
                    continue;
                }
                let q = (left + (p.tick - w.start) as f64 / per, y(p.value));
                if let Some(line) = lines.last_mut() {
                    line.push(q);
                }
                if dots {
                    at.push(q);
                }
            }
            drawn.push(Item::Path {
                runs: lines,
                width: lw,
                paint: look.paint,
            });
            if !at.is_empty() {
                drawn.push(Item::Dots {
                    at,
                    radius: lw,
                    paint: look.paint,
                });
            }
        }
        None => {
            let c = read.columns;
            drawn.push(Item::Area {
                runs: bands(&c.min, &c.max, &c.joined, left.round(), lw, &y),
                paint: look.paint,
                alpha: 1.0,
            });
        }
    }
    out.push(Item::Clip {
        rects,
        items: drawn,
    });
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
    fn a_whole_range_is_out_to_round_steps_of_a_quarter_of_its_spread() {
        // 3.285 V to 3.302 V: a step of 5 mV, the third decimal place.
        let r = rounded(3.285, 3.302, Some(0.001)).unwrap();
        assert!(
            (r.lo - 3.285).abs() < 1e-12 && (r.hi - 3.305).abs() < 1e-12,
            "{r:?}"
        );
        assert_eq!(r.marks.place, -3);
        assert_eq!((r.marks.top, r.marks.bottom), (r.hi, r.lo));
        // No spread: the resolution's, a step of 0.5 mV about 1 V.
        let flat = rounded(1.0, 1.0, Some(0.002)).unwrap();
        assert!(
            (flat.lo - 1.0).abs() < 1e-12 && (flat.hi - 1.0005).abs() < 1e-12,
            "{flat:?}"
        );
        // None held: from 0.
        let none = rounded(f64::INFINITY, f64::NEG_INFINITY, None).unwrap();
        assert_eq!(none.lo, 0.0);
        assert!(none.hi > 0.0);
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
