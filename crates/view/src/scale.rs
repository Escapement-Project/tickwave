//! An analog row's value range, whole and as the reader zooms and moves it: the arithmetic, apart
//! from the pointer and the canvas. A port of web/src/render/scale.ts.

use crate::js;
use crate::readouts::{nice_step, place_of, rational};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ValueRange {
    pub lo: f64,
    pub hi: f64,
}

/// How far a channel's range may zoom and where it may sit. `whole` is its range unzoomed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScaleLimits {
    pub whole: ValueRange,
    pub min_span: f64,
    pub max_span: f64,
}

/// In to four steps of the instrument's resolution, where it has one, and out to four times the
/// whole.
pub fn scale_limits(whole: ValueRange, resolution: Option<f64>) -> ScaleLimits {
    let span = whole.hi - whole.lo;
    let min_span = match resolution {
        Some(r) if r > 0.0 => js::max(4.0 * r, span * 1e-6),
        _ => span * 1e-4,
    };
    ScaleLimits {
        whole,
        min_span: js::min(min_span, span),
        max_span: 4.0 * span,
    }
}

/// `r` with its span within the limits, about its middle, and its middle within the whole range.
pub fn clamp_range(r: ValueRange, lim: &ScaleLimits) -> ValueRange {
    let span = js::min(lim.max_span, js::max(lim.min_span, r.hi - r.lo));
    let mid = js::min(lim.whole.hi, js::max(lim.whole.lo, (r.lo + r.hi) / 2.0));
    ValueRange {
        lo: mid - span / 2.0,
        hi: mid + span / 2.0,
    }
}

/// `r` zoomed by `factor` (above 1 zooms out) about the value `at`, which keeps its place.
pub fn zoom_range(r: ValueRange, at: f64, factor: f64, lim: &ScaleLimits) -> ValueRange {
    let span = js::min(lim.max_span, js::max(lim.min_span, (r.hi - r.lo) * factor));
    let f = (at - r.lo) / (r.hi - r.lo);
    clamp_range(
        ValueRange {
            lo: at - f * span,
            hi: at - f * span + span,
        },
        lim,
    )
}

/// `r` moved by `by` in value.
pub fn move_range(r: ValueRange, by: f64, lim: &ScaleLimits) -> ValueRange {
    clamp_range(
        ValueRange {
            lo: r.lo + by,
            hi: r.hi + by,
        },
        lim,
    )
}

/// The range that just holds the values from `min` to `max`, or None for none.
pub fn fit_range(min: f64, max: f64, lim: &ScaleLimits) -> Option<ValueRange> {
    // Not `min > max`: a NaN fits nothing.
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    if !(min <= max) {
        return None;
    }
    Some(clamp_range(ValueRange { lo: min, hi: max }, lim))
}

/// An analog row's whole range, its marks at its edges, and the decimal place they carry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rounded {
    pub lo: f64,
    pub hi: f64,
    pub place: i32,
}

/// Values `r`, from its least to its greatest, out to round steps of a quarter of their spread: an
/// analog row's whole range. A step is never finer than `resolution`, so a mark carries no digit
/// the channel doesn't. A range holding no value reads as 0, and one of no width takes its spread
/// from `resolution`, a thousandth of its value or 1e-12, whichever is largest. None where the
/// spread isn't a finite number.
pub fn rounded(r: ValueRange, resolution: Option<f64>) -> Option<Rounded> {
    let lo = if r.lo.is_finite() { r.lo } else { 0.0 };
    let hi = if r.hi.is_finite() {
        js::max(r.hi, lo)
    } else {
        lo
    };
    let spread = match hi > lo {
        true => hi - lo,
        false => js::max(js::max(resolution.unwrap_or(0.0), hi.abs() * 1e-3), 1e-12),
    };
    let step = nice_step(match resolution {
        Some(r) if r > 0.0 => js::max(spread / 4.0, r),
        _ => spread / 4.0,
    })?;
    let low = (lo / step.step).floor() * step.step;
    Some(Rounded {
        lo: low,
        hi: js::max((hi / step.step).ceil() * step.step, low + step.step),
        place: step.place,
    })
}

/// Where an analog row's two scale labels go, and the decimal place they carry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Marks {
    pub top: f64,
    pub bottom: f64,
    pub place: i32,
}

/// The highest and lowest multiples of a round step inside `r`, and the decimal place they
/// carry. The step is at most a tenth of the range, so the labels stay near its edges, clear of
/// the channel's name between them, and never finer than `resolution`, so a mark carries no digit
/// the channel doesn't. On so coarse a step the two can meet, one value inside, or none can fall
/// inside: None then, as for a range with no width, which has no height to put a mark at.
pub fn range_marks(r: ValueRange, resolution: Option<f64>) -> Option<Marks> {
    #[expect(
        clippy::neg_cmp_op_on_partial_ord,
        reason = "not `r.hi <= r.lo`: a NaN marks nothing"
    )]
    if !(r.hi > r.lo) {
        return None;
    }
    let tenth = (r.hi - r.lo) / 10.0;
    let step = nice_step(match resolution {
        Some(res) if res > 0.0 => js::max(tenth, res),
        _ => tenth,
    })?;
    // 3.6 / 0.2 is 17.999999999999996 in binary: a value on a step counts as on it.
    let top = (r.hi / step.step + 1e-9).floor();
    let bottom = (r.lo / step.step - 1e-9).ceil();
    (top >= bottom).then_some(Marks {
        top: top * step.step,
        bottom: bottom * step.step,
        place: step.place,
    })
}

/// The decimal place an overlaid trace's own scale labels the ends of its range `r` at, where the
/// reader set or fitted it: a place finer than its marks' (`range_marks`), never finer than the
/// leading digit of `resolution`, the channel's own digits. None for a range with no width.
pub fn edge_place(r: ValueRange, resolution: Option<f64>) -> Option<i32> {
    // Unfloored: where the floor would bind, the resolution's own place is coarser than either.
    let marks = nice_step((r.hi - r.lo) / 10.0)?;
    let own = (resolution.filter(|&res| res > 0.0))
        .and_then(rational)
        .map(|(n, d)| place_of(n.unsigned_abs(), d.unsigned_abs()));
    Some(match own {
        Some(own) => (marks.place - 1).max(own),
        None => marks.place - 1,
    })
}

/// Where each of `m`'s marks sits on range `r`: its value, and whether its label goes under its
/// rule, as the top mark's does, or over it, as the bottom mark's. Two distinct marks place two.
/// One where they meet, its label on the side that keeps it inside the range: under its rule in
/// the range's upper half, over it in the lower.
pub fn mark_places(r: ValueRange, m: &Marks) -> Vec<(f64, bool)> {
    match m.top == m.bottom {
        true => vec![(m.top, m.top >= (r.lo + r.hi) / 2.0)],
        false => vec![(m.top, true), (m.bottom, false)],
    }
}
