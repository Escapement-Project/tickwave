//! The shaping editor's rules (web/src/shape-rules.ts): where a drag snaps, what a trim keeps, and
//! how far a key moves a grip or a trim bar. testdata/view/shape.json holds both to the same cases.

use std::ops::Range;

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

/// How far a key moves a grip or a trim bar at `per_px` ticks a pixel: about a pixel, a tick at
/// least, or ten times that with Shift.
pub fn key_step(per_px: f64, shift: bool) -> i64 {
    let step = (per_px.round() as i64).max(1);
    if shift { step.saturating_mul(10) } else { step }
}
