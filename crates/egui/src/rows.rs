//! A graph's rows: their order, analog and digital interleaved as the host gives them, and their
//! heights, which the reader sets with the handle on each row's lower edge.

use std::ops::RangeInclusive;

use crate::probe::Row;

/// The heights a reader can give a row, in points, as the web view's `ROW_LIMITS`: a digital or
/// unavailable channel's lane, and an analog or derived channel's trace.
pub(crate) const LANE_LIMITS: RangeInclusive<f32> = 24.0..=400.0;
pub(crate) const TRACE_LIMITS: RangeInclusive<f32> = 40.0..=600.0;
/// How far an arrow key moves a focused handle, in points, or the second with Shift.
pub(crate) const ROW_STEP: [f32; 2] = [4.0, 16.0];
/// A lane's height until the reader sets one.
pub(crate) const LANE_HEIGHT: f32 = 24.0;

/// The rows from the top: each channel `order` names among the traces or the lanes where it
/// names it, then the traces and the lanes it leaves out, in their own order.
pub(crate) fn ordered(traces: &[usize], lanes: &[usize], order: &[usize]) -> Vec<Row> {
    let mut rows = Vec::with_capacity(traces.len() + lanes.len());
    let mut taken = (vec![false; traces.len()], vec![false; lanes.len()]);
    for &c in order {
        if let Some(i) = (0..traces.len()).find(|&i| traces[i] == c && !taken.0[i]) {
            taken.0[i] = true;
            rows.push(Row::Trace(i));
        } else if let Some(k) = (0..lanes.len()).find(|&k| lanes[k] == c && !taken.1[k]) {
            taken.1[k] = true;
            rows.push(Row::Lane(k));
        }
    }
    rows.extend((0..traces.len()).filter(|&i| !taken.0[i]).map(Row::Trace));
    rows.extend((0..lanes.len()).filter(|&k| !taken.1[k]).map(Row::Lane));
    rows
}

/// A row as the graph shares its height out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sized {
    pub trace: bool,
    /// The height the reader set, held to the row's limits.
    pub set: Option<f32>,
    /// The least an unset trace takes.
    pub least: f32,
}

impl Sized {
    pub(crate) fn new(trace: bool, set: Option<f32>, least: f32) -> Self {
        let limits = limits(trace);
        Self {
            trace,
            set: set.map(|h| h.clamp(*limits.start(), *limits.end())),
            least,
        }
    }

    /// The least height the row takes: a lane's own, a set trace's limit, an unset trace's least.
    pub(crate) fn floor(&self) -> f32 {
        match (self.trace, self.set) {
            (false, set) => set.unwrap_or(LANE_HEIGHT),
            (true, Some(_)) => *TRACE_LIMITS.start(),
            (true, None) => self.least,
        }
    }
}

pub(crate) fn limits(trace: bool) -> RangeInclusive<f32> {
    match trace {
        true => TRACE_LIMITS,
        false => LANE_LIMITS,
    }
}

/// Each row's height. A lane takes the height set, or `LANE_HEIGHT`. Within `room`, the traces
/// share what the lanes leave, in proportion to the heights set, an unset trace as much as the
/// unset ones share equally, and each at least its floor. With no room, a trace takes the height
/// set or its least.
pub(crate) fn heights(rows: &[Sized], room: Option<f32>) -> Vec<f32> {
    let mut out: Vec<f32> = rows.iter().map(Sized::floor).collect();
    let Some(room) = room else {
        for (h, r) in out.iter_mut().zip(rows) {
            if let (true, Some(set)) = (r.trace, r.set) {
                *h = set;
            }
        }
        return out;
    };
    let traces: Vec<usize> = (0..rows.len()).filter(|&i| rows[i].trace).collect();
    let lanes: f32 = (rows.iter().filter(|r| !r.trace)).map(Sized::floor).sum();
    let space = room - lanes;
    let set: f32 = traces.iter().filter_map(|&i| rows[i].set).sum();
    let unset = traces.iter().filter(|&&i| rows[i].set.is_none()).count();
    let share = (space - set) / unset.max(1) as f32;
    let weight = |i: usize| rows[i].set.unwrap_or(share.max(rows[i].least));
    // Shared in proportion; a trace its share leaves under its floor takes the floor, and the
    // others share the rest again.
    let mut floored = vec![false; rows.len()];
    loop {
        let free: Vec<usize> = traces.iter().copied().filter(|&i| !floored[i]).collect();
        let held: f32 = (traces.iter().filter(|&&i| floored[i]))
            .map(|&i| rows[i].floor())
            .sum();
        let total: f32 = free.iter().map(|&i| weight(i)).sum();
        let left = (space - held).max(0.0);
        let mut under = false;
        for &i in &free {
            out[i] = match total > 0.0 {
                true => left * weight(i) / total,
                false => left / free.len() as f32,
            };
            if out[i] < rows[i].floor() {
                (floored[i], out[i], under) = (true, rows[i].floor(), true);
            }
        }
        if !under {
            break;
        }
    }
    out
}

/// The heights after row `i` is given `to`. Where `fixed`, the row below gives or takes what row
/// `i` gains or loses, so the total holds, each held to its limits; else row `i` alone changes,
/// held to its limits. Row `i` must have a row below where `fixed`.
pub(crate) fn resized(heights: &[f32], rows: &[Sized], i: usize, to: f32, fixed: bool) -> Vec<f32> {
    let mut out = heights.to_vec();
    let mine = limits(rows[i].trace);
    let mut a = to.clamp(*mine.start(), *mine.end());
    if fixed && let Some(below) = rows.get(i + 1) {
        let theirs = limits(below.trace);
        let b = (heights[i + 1] - (a - heights[i])).clamp(*theirs.start(), *theirs.end());
        a = heights[i] + (heights[i + 1] - b);
        out[i + 1] = b;
    }
    out[i] = a;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lane(set: Option<f32>) -> Sized {
        Sized::new(false, set, 0.0)
    }

    fn trace(set: Option<f32>) -> Sized {
        Sized::new(true, set, 112.0)
    }

    #[test]
    fn the_order_names_rows_among_the_traces_and_lanes_and_the_rest_follow() {
        // Traces of channels 1 and 7, lanes of 3, 4 and 5.
        let rows = ordered(&[1, 7], &[3, 4, 5], &[4, 9, 1, 3]);
        assert_eq!(
            rows,
            [
                Row::Lane(1),
                Row::Trace(0),
                Row::Lane(0),
                Row::Trace(1),
                Row::Lane(2)
            ]
        );
        assert_eq!(
            ordered(&[1, 7], &[3], &[]),
            [Row::Trace(0), Row::Trace(1), Row::Lane(0)]
        );
    }

    #[test]
    fn unset_traces_share_what_the_lanes_leave_equally() {
        let rows = [trace(None), lane(None), trace(None), lane(Some(100.0))];
        assert_eq!(heights(&rows, Some(524.0)), [200.0, 24.0, 200.0, 100.0]);
    }

    #[test]
    fn a_set_trace_keeps_its_height_and_the_unset_share_the_rest() {
        let rows = [trace(Some(150.0)), trace(None), trace(None)];
        assert_eq!(heights(&rows, Some(550.0)), [150.0, 200.0, 200.0]);
    }

    #[test]
    fn traces_all_set_scale_together_to_fill_the_room() {
        let rows = [trace(Some(100.0)), trace(Some(300.0))];
        assert_eq!(heights(&rows, Some(800.0)), [200.0, 600.0]);
        assert_eq!(heights(&rows, Some(200.0)), [50.0, 150.0]);
    }

    #[test]
    fn a_trace_its_share_leaves_under_its_floor_takes_the_floor() {
        let rows = [trace(Some(40.0)), trace(Some(560.0))];
        // In proportion the first would take 20.
        assert_eq!(heights(&rows, Some(300.0)), [40.0, 260.0]);
    }

    #[test]
    fn with_no_room_each_row_takes_its_own_height() {
        let rows = [lane(None), lane(Some(60.0)), trace(None), trace(Some(90.0))];
        assert_eq!(heights(&rows, None), [24.0, 60.0, 112.0, 90.0]);
    }

    #[test]
    fn a_set_height_is_held_to_its_kinds_limits() {
        assert_eq!(lane(Some(10.0)).set, Some(24.0));
        assert_eq!(lane(Some(900.0)).set, Some(400.0));
        assert_eq!(trace(Some(10.0)).set, Some(40.0));
        assert_eq!(trace(Some(900.0)).set, Some(600.0));
    }

    #[test]
    fn a_fixed_total_trades_with_the_row_below_within_both_limits() {
        let rows = [lane(None), trace(None), lane(None)];
        let now = [24.0, 200.0, 24.0];
        assert_eq!(resized(&now, &rows, 0, 74.0, true), [74.0, 150.0, 24.0]);
        // The trace can give no more than down to its limit.
        assert_eq!(resized(&now, &rows, 0, 300.0, true), [184.0, 40.0, 24.0]);
        // The lane below can take no less than its limit.
        assert_eq!(resized(&now, &rows, 1, 300.0, true), [24.0, 200.0, 24.0]);
        assert_eq!(resized(&now, &rows, 1, 150.0, true), [24.0, 150.0, 74.0]);
        // Alone, a row takes the height, held to its limits.
        assert_eq!(resized(&now, &rows, 0, 500.0, false), [400.0, 200.0, 24.0]);
    }
}
