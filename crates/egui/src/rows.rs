//! A graph's rows: their order, analog and digital interleaved as the host gives them, and their
//! heights, which the reader sets with the handle on each row's lower edge.

use std::ops::RangeInclusive;

/// A row by its position among the traces, the digital lanes, or the rows a decode draws
/// (`column::Listing`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Row {
    Trace(usize),
    Lane(usize),
    Held(usize),
    /// How long each pulse of a lane lasts, under it (`Graph::lengths`).
    #[cfg_attr(
        not(feature = "decode"),
        expect(dead_code, reason = "`Graph::lengths` makes it")
    )]
    Under(usize),
    /// The digital channel being made from an analog one (`Graph::two_levels`): under that one's
    /// row, or in place of the lane it changes.
    #[cfg_attr(
        not(any(feature = "decode", test)),
        expect(dead_code, reason = "`Graph::two_levels` makes it")
    )]
    Made(Option<usize>),
}

/// The heights a reader can give a row, in points, as the web view's `ROW_LIMITS`: a digital or
/// unavailable channel's lane, and an analog or derived channel's trace.
pub(crate) const LANE_LIMITS: RangeInclusive<f32> = 24.0..=400.0;
pub(crate) const TRACE_LIMITS: RangeInclusive<f32> = 40.0..=600.0;
/// How far an arrow key moves a focused handle, in points, or the second with Shift.
pub(crate) const ROW_STEP: [f32; 2] = [4.0, 16.0];
/// A lane's height until the reader sets one.
pub(crate) const LANE_HEIGHT: f32 = 24.0;
/// A row of pulse lengths' height until the reader sets one, and what it gives way to.
const LENGTHS_HEIGHT: f32 = 76.0;
const LEAST_LENGTHS: f32 = 48.0;
/// The tallest `grow` makes a lane, as the web view's `GROWS_TO`.
pub(crate) const GROWN_LANE: f32 = 84.0;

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
    /// The height the reader set: a lane's held to its limits, a trace's to its least limit
    /// alone, since traces share what they fill in proportion to theirs.
    pub set: Option<f32>,
    /// What a lane gives way to in a graph of a fixed height, and grows from while it's unset:
    /// `LANE_HEIGHT`, or what an unset one's key needs (`Sized::keyed`).
    pub base: f32,
    /// What an unset lane takes: its `base`, or more after `grow`.
    pub own: f32,
    /// The least an unset trace takes.
    pub least: f32,
    /// The least the row takes once its height is set: its kind's least limit, or what an overlaid
    /// row's names column needs.
    pub low: f32,
    /// A row a decode draws, whose height nothing here changes.
    pub held: bool,
}

impl Sized {
    pub(crate) fn new(trace: bool, set: Option<f32>, least: f32) -> Self {
        let limits = limits(trace);
        let held = |h: f32| match trace {
            true => h.max(*limits.start()),
            false => h.clamp(*limits.start(), *limits.end()),
        };
        Self {
            trace,
            set: set.map(held),
            base: LANE_HEIGHT,
            own: LANE_HEIGHT,
            least,
            low: *limits.start(),
            held: false,
        }
    }

    /// This lane with a key under its name, as tall as `need` until the reader sets its height.
    pub(crate) fn keyed(mut self, need: f32) -> Self {
        if self.set.is_none() {
            (self.base, self.own) = (need.max(self.base), need.max(self.own));
        }
        self
    }

    /// A row a decode draws, `height` tall.
    pub(crate) fn held(height: f32) -> Self {
        Self {
            trace: false,
            set: Some(height),
            base: height,
            own: height,
            least: height,
            low: height,
            held: true,
        }
    }

    /// A row of pulse lengths, which grows no taller by itself.
    pub(crate) fn lengths(set: Option<f32>) -> Self {
        let row = Self::new(false, set.or(Some(LENGTHS_HEIGHT)), 0.0);
        Self {
            base: LEAST_LENGTHS.min(row.floor()),
            ..row
        }
    }

    /// A trace's row, or an overlaid one, set or not no shorter than `need`: what stands beside it
    /// in the names' column.
    pub(crate) fn needing(set: Option<f32>, least: f32, need: f32) -> Self {
        let low = need.max(*TRACE_LIMITS.start());
        Self {
            trace: true,
            set: set.map(|h| h.max(low)),
            base: LANE_HEIGHT,
            own: LANE_HEIGHT,
            least: least.max(need),
            low,
            held: false,
        }
    }

    /// The least height the row takes: a lane's own, a set trace's `low`, an unset trace's least.
    pub(crate) fn floor(&self) -> f32 {
        match (self.trace, self.set) {
            (false, set) => set.unwrap_or(self.own),
            (true, Some(_)) => self.low,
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

/// Has the lanes the reader hasn't set share what the rows leave of `room`, as much each as an unset
/// trace, up to `GROWN_LANE`.
pub(crate) fn grow(rows: &mut [Sized], room: f32) {
    for r in rows.iter_mut() {
        r.own = r.base;
    }
    let taken: f32 = rows.iter().map(|r| r.set.unwrap_or(r.floor())).sum();
    let unset = rows.iter().filter(|r| r.set.is_none()).count();
    let share = ((room - taken) / unset.max(1) as f32).clamp(0.0, GROWN_LANE - LANE_HEIGHT);
    for r in rows.iter_mut() {
        r.own += share;
    }
}

/// Each row's height. A lane takes the height set, or its own. Within `room`, the traces
/// share what the lanes leave, in proportion to the heights set, an unset trace as much as the
/// unset ones share equally, and each at least its floor. Where the traces at their floors leave
/// the lanes too little, the lanes give way, each in proportion to what it holds above its `base`,
/// down to it. With no room, a trace takes the height set or its least.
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
    let lanes = || (0..rows.len()).filter(|&i| !rows[i].trace);
    let floors: f32 = traces.iter().map(|&i| rows[i].floor()).sum();
    let over = lanes().map(|i| out[i]).sum::<f32>() + floors - room;
    if over > 0.0 {
        let above: f32 = lanes().map(|i| out[i] - rows[i].base).sum();
        let k = (over / above).min(1.0);
        for i in lanes() {
            out[i] -= (out[i] - rows[i].base) * k;
        }
    }
    let space = room - lanes().map(|i| out[i]).sum::<f32>();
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

/// The least the rows take: each row's floor, but a lane's `base` where they share a fixed room,
/// since the lanes give way to the traces' floors there.
pub(crate) fn least(rows: &[Sized], fixed: bool) -> f32 {
    (rows.iter())
        .map(|r| match (fixed, r.trace) {
            (true, false) => r.base,
            _ => r.floor(),
        })
        .sum()
}

/// The row a trace `i` trades its height with: the next under it but a decode's.
pub(crate) fn below(rows: &[Sized], i: usize) -> Option<usize> {
    (i + 1..rows.len()).find(|&j| !rows[j].held)
}

/// The heights row `i`, now `heights[i]`, can take. With no room, its kind's limits, an overlaid
/// row's least its `low`. In a graph whose rows share `room`, a trace trades with the row below:
/// from its `low`, or its height now where that is less, to as much as the row below can give
/// within its own limits, a trace's with no upper one there. A lane there takes from 24 to what the traces can give down to their floors,
/// with the room no row takes, up to 400.
pub(crate) fn reach(heights: &[f32], rows: &[Sized], i: usize, room: Option<f32>) -> (f32, f32) {
    let now = heights[i];
    let kind = limits(rows[i].trace);
    // A row's limits in a graph of a fixed height: a trace's take in its height now, and it has
    // no upper one, since the traces fill what the lanes leave.
    let held = |j: usize| match rows[j].trace {
        true => (rows[j].low.min(heights[j]), f32::INFINITY),
        false => (*LANE_LIMITS.start(), *LANE_LIMITS.end()),
    };
    match (room, rows[i].trace) {
        (None, _) => (rows[i].low, *kind.end()),
        (Some(_), true) => {
            let Some(b) = below(rows, i) else {
                return (now, now);
            };
            let below = heights[b];
            let ((lo, hi), (b_lo, b_hi)) = (held(i), held(b));
            (lo.max(now - (b_hi - below)), hi.min(now + (below - b_lo)))
        }
        (Some(room), false) => {
            let traces: f32 = (0..rows.len())
                .filter(|&j| rows[j].trace)
                .map(|j| (heights[j] - rows[j].floor()).max(0.0))
                .sum();
            let free = (room - heights.iter().sum::<f32>()).max(0.0);
            let top = (now + traces + free).min(*LANE_LIMITS.end()).max(now);
            (*LANE_LIMITS.start(), top)
        }
    }
}

/// The heights after row `i` is given `to`, held to its `reach`. In a graph whose rows share
/// `room`, a trace trades with the row below, so the total holds, and a lane takes its height
/// from the traces, which share what the lanes leave as `heights` shares it, the other lanes held
/// at `heights` where they give way; with no room, row `i` alone changes.
pub(crate) fn resized(
    heights: &[f32],
    rows: &[Sized],
    i: usize,
    to: f32,
    room: Option<f32>,
) -> Vec<f32> {
    let (lo, hi) = reach(heights, rows, i, room);
    let a = to.clamp(lo, hi);
    let mut out = heights.to_vec();
    match (room, rows[i].trace) {
        (Some(_), true) => {
            if let Some(b) = below(rows, i) {
                out[b] = heights[b] - (a - heights[i]);
                out[i] = a;
            }
        }
        (Some(room), false) => {
            let mut set = rows.to_vec();
            for j in (0..rows.len()).filter(|&j| !rows[j].trace && !rows[j].held) {
                set[j].set = Some(heights[j]);
            }
            set[i].set = Some(a);
            out = self::heights(&set, Some(room));
        }
        (None, _) => out[i] = a,
    }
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
    fn unset_lanes_share_spare_room_with_traces_up_to_a_limit() {
        let own = |rows: &[Sized], room| {
            let mut rows = rows.to_vec();
            grow(&mut rows, room);
            rows.iter().map(Sized::floor).collect::<Vec<_>>()
        };
        assert_eq!(own(&[lane(None), lane(None)], 68.0), [34.0, 34.0]);
        assert_eq!(own(&[lane(None), lane(None)], 900.0), [84.0, 84.0]);
        assert_eq!(own(&[lane(None), lane(None)], 30.0), [24.0, 24.0]);
        // One set stays, and leaves the others less.
        assert_eq!(own(&[lane(Some(100.0)), lane(None)], 144.0), [100.0, 44.0]);
        // Of the 60 spare, half goes to the trace.
        let both = [trace(None), lane(None)];
        let mut grown = both.to_vec();
        grow(&mut grown, 196.0);
        assert_eq!(heights(&grown, Some(196.0)), [142.0, 54.0]);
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
        // A trace's is a share of what the traces fill, so it has no upper limit there.
        assert_eq!(trace(Some(900.0)).set, Some(900.0));
    }

    /// Verge's layout: one trace, as `Graph::new` draws it, over three lanes.
    fn verge() -> [Sized; 4] {
        [
            Sized::new(true, None, 40.0),
            lane(None),
            lane(None),
            lane(None),
        ]
    }

    #[test]
    fn a_tall_traces_handle_trades_with_the_lane_below_and_has_no_upper_limit() {
        let rows = verge();
        let now = heights(&rows, Some(900.0));
        assert_eq!(now, [828.0, 24.0, 24.0, 24.0]);
        // The lane below can give nothing, so the trace can't grow; nor does it snap to 600.
        assert_eq!(reach(&now, &rows, 0, Some(900.0)), (452.0, 828.0));
        assert_eq!(resized(&now, &rows, 0, 829.0, Some(900.0)), now);
        let shorter = resized(&now, &rows, 0, 798.0, Some(900.0));
        assert_eq!(shorter, [798.0, 54.0, 24.0, 24.0]);
        // And back, past where it went down to.
        assert_eq!(reach(&shorter, &rows, 0, Some(900.0)), (452.0, 828.0));
        assert_eq!(resized(&shorter, &rows, 0, 900.0, Some(900.0)), now);
    }

    #[test]
    fn a_lanes_handle_sets_its_height_and_the_traces_take_up_the_difference() {
        let rows = verge();
        let now = heights(&rows, Some(900.0));
        assert_eq!(
            resized(&now, &rows, 1, 44.0, Some(900.0)),
            [808.0, 44.0, 24.0, 24.0]
        );
        // The last row, a lane.
        assert_eq!(
            resized(&now, &rows, 3, 44.0, Some(900.0)),
            [808.0, 24.0, 24.0, 44.0]
        );
        // Up to 400, and in a short graph no further than the trace's floor allows.
        assert_eq!(
            resized(&now, &rows, 1, 900.0, Some(900.0)),
            [452.0, 400.0, 24.0, 24.0]
        );
        let short = heights(&rows, Some(200.0));
        assert_eq!(reach(&short, &rows, 1, Some(200.0)), (24.0, 112.0));
        assert_eq!(
            resized(&short, &rows, 1, 300.0, Some(200.0)),
            [40.0, 112.0, 24.0, 24.0]
        );
    }

    #[test]
    fn a_traces_handle_trades_with_the_row_below_within_both_bounds() {
        let rows = [lane(None), trace(None), lane(None)];
        let now = [24.0, 200.0, 24.0];
        // The lane below can take no less than its 24, nor more than 400.
        assert_eq!(resized(&now, &rows, 1, 300.0, Some(248.0)), now);
        assert_eq!(
            resized(&now, &rows, 1, 150.0, Some(248.0)),
            [24.0, 150.0, 74.0]
        );
        assert_eq!(
            resized(&now, &rows, 1, 0.0, Some(248.0)),
            [24.0, 40.0, 184.0]
        );
        // Alone, a row takes the height, held to its limits.
        assert_eq!(resized(&now, &rows, 0, 500.0, None), [400.0, 200.0, 24.0]);
    }

    #[test]
    fn lanes_give_way_to_the_traces_floors_in_proportion_to_what_they_hold_above_24() {
        let [t, ..] = verge();
        let rows = [t, lane(Some(400.0)), lane(Some(200.0)), lane(None)];
        assert_eq!(heights(&rows, Some(1400.0)), [776.0, 400.0, 200.0, 24.0]);
        // At 600 the trace's 40 leaves the lanes 560 of their 624: the 376 and 176 they hold
        // above 24 give the 64 between them, in proportion.
        let squeezed = heights(&rows, Some(600.0));
        let given = [400.0 - squeezed[1], 200.0 - squeezed[2]];
        assert_eq!((squeezed[0], squeezed[3]), (40.0, 24.0), "{squeezed:?}");
        assert!((given[0] + given[1] - 64.0).abs() < 1e-3, "{squeezed:?}");
        assert!(
            (given[0] / given[1] - 376.0 / 176.0).abs() < 1e-3,
            "{squeezed:?}"
        );
        // With no room even for every lane at 24, the lanes take 24 and the trace its floor.
        assert_eq!(heights(&rows, Some(100.0)), [40.0, 24.0, 24.0, 24.0]);
    }

    #[test]
    fn the_least_of_rows_sharing_a_fixed_room_counts_each_lane_at_24() {
        let rows = [trace(None), lane(Some(400.0)), lane(None)];
        assert_eq!(least(&rows, true), 112.0 + 24.0 + 24.0);
        assert_eq!(least(&rows, false), 112.0 + 400.0 + 24.0);
    }

    #[test]
    fn a_lane_giving_way_moves_by_what_its_handle_gives_it_and_the_others_hold() {
        let [t, ..] = verge();
        let rows = [t, lane(Some(400.0)), lane(Some(400.0)), lane(Some(400.0))];
        let now = heights(&rows, Some(900.0));
        assert!((now[1] - 860.0 / 3.0).abs() < 1e-3, "{now:?}");
        // It can't grow: the trace is at its floor, and the others take the rest.
        let (lo, hi) = reach(&now, &rows, 1, Some(900.0));
        assert!(lo == 24.0 && (hi - now[1]).abs() < 1e-3, "{hi}");
        let new = resized(&now, &rows, 1, now[1] - 30.0, Some(900.0));
        let moved: Vec<f32> = new.iter().zip(&now).map(|(a, b)| a - b).collect();
        assert!(
            (moved[0] - 30.0).abs() < 1e-3
                && (moved[1] + 30.0).abs() < 1e-3
                && moved[2].abs() < 1e-3
                && moved[3].abs() < 1e-3,
            "{now:?} to {new:?}"
        );
    }
}
