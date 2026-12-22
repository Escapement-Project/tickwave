//! The shaping editor's rules (web/src/shape-rules.ts): where a drag snaps, what a trim keeps, how
//! far a key moves a grip or a trim bar, and where a channel's own move lands.
//! testdata/view/shape.json holds both to the same cases.

use std::ops::Range;

use escapement_tickwave_format::model::Ratio;

/// What a shaped capture does to one channel, as `Recording::shaped` reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelShape {
    /// Its index among `Recording::channels`.
    pub channel: usize,
    /// Its move along the axis, in ticks, later where positive.
    pub by: i64,
    /// The span of its own data it keeps, in axis ticks before the move; None keeps all of it.
    pub keep: Option<Range<i64>>,
}

/// The least further move, in ticks, that lands an edge of the rows `moving` on an edge of the
/// rows `others` within `reach` ticks; None where none is that near. Each row's edges are
/// ascending, and the rows come in the order they are drawn. An edge of `moving` counts moved `by`
/// ticks more than now, and only where that lands it in `window`; another row's edge counts
/// wherever it lies. Of moves as near, the first found wins: by moving row, by other row, by the
/// moving row's edge, then the other row's edge before the landing place before the one at or
/// after it.
pub fn snap(
    moving: &[&[i64]],
    others: &[&[i64]],
    by: i64,
    window: Range<i64>,
    reach: f64,
) -> Option<i64> {
    let mut best: Option<i64> = None;
    for mine in moving {
        for theirs in others {
            for &edge in *mine {
                let at = edge.saturating_add(by);
                if !window.contains(&at) {
                    continue;
                }
                let k = theirs.partition_point(|&t| t < at);
                for j in [k.checked_sub(1), Some(k)].into_iter().flatten() {
                    let Some(d) = theirs.get(j).and_then(|t| t.checked_sub(at)) else {
                        continue;
                    };
                    let nearer = best.is_none_or(|b| d.unsigned_abs() < b.unsigned_abs());
                    if d.unsigned_abs() as f64 <= reach && nearer {
                        best = Some(d);
                    }
                }
            }
        }
    }
    best
}

/// `keep` held inside a channel's data `data` and a tick long at least; None where that keeps all
/// of it.
pub fn held_keep(keep: Range<i64>, data: Range<i64>) -> Option<Range<i64>> {
    let from = keep.start.max(data.start).min(data.end.saturating_sub(1));
    let to = keep.end.min(data.end).max(from.saturating_add(1));
    (from > data.start || to < data.end).then_some(from..to)
}

/// Where a channel's own move of `ticks` lands, its source's tick spanning `step` of the axis's:
/// on the nearest move that is a whole number of the source's ticks and of the axis's, a multiple
/// of `step`'s numerator, a half going later, as Save rounds a move to its source's ticks and
/// JavaScript's `Math.round` rounds. A source that ticks with the axis takes every move.
pub fn on_source_ticks(ticks: i64, step: Ratio) -> i64 {
    let u = i128::from(step.num());
    let n = (2 * i128::from(ticks) + u).div_euclid(2 * u);
    (n * u).clamp(i64::MIN.into(), i64::MAX.into()) as i64
}

/// How far a key moves a grip or a trim bar at `per_px` ticks a pixel: about a pixel, a tick at
/// least, or ten times that with Shift. A channel's grip moves by whole ticks of its source, whose
/// tick spans `step` of the axis's: a pixel's worth landed as `on_source_ticks` lands a move, and
/// `step`'s numerator at least, the least move whole in both. A trim bar's and a group's step is 1.
pub fn key_step(per_px: f64, shift: bool, step: Ratio) -> i64 {
    let px = (per_px.round() as i64).max(1);
    let unit = i64::try_from(step.num()).unwrap_or(i64::MAX);
    let step = on_source_ticks(px, step).max(unit);
    if shift { step.saturating_mul(10) } else { step }
}
