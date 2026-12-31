//! The plot's rows: every channel's place among them, and which show.

use escapement_tickwave_egui::view::ChannelInfo;
use escapement_tickwave_egui::{TraceState, Y};

use super::analog;
use crate::undo::RowsStand;

pub(super) struct Rows {
    /// Every channel, in the stored view's order and then the recording's: the graph's rows keep
    /// it, analog and digital interleaved, and the panel of channels lists each kind in it.
    pub order: Vec<usize>,
    /// The channels whose rows stay in sight at the top.
    pub kept: Vec<usize>,
    pub traces: Vec<TraceState>,
    /// The channels drawn as lanes: the digital ones, and those this version can't read, whose rows
    /// hold their places and say so.
    pub lanes: Vec<usize>,
    /// The scale a trace starts with.
    pub scale: Y,
    /// Which channels are drawn as traces.
    analog: Vec<bool>,
}

/// Rows that a frame draws none of, as they were.
#[derive(Default)]
pub(super) struct Away {
    traces: Vec<TraceState>,
    lanes: Vec<usize>,
}

impl Rows {
    /// The rows of `channels` in `order`, those of `shown` showing, each trace at `scale`.
    pub fn new(channels: &[ChannelInfo], order: Vec<usize>, shown: &[usize], scale: Y) -> Self {
        let analog: Vec<bool> = channels.iter().map(|c| analog(c.kind)).collect();
        let (traces, lanes): (Vec<usize>, Vec<usize>) = (order.iter().copied())
            .filter(|c| shown.contains(c))
            .partition(|&c| analog[c]);
        Self {
            order,
            kept: Vec::new(),
            traces: (traces.into_iter())
                .map(|c| TraceState {
                    y: scale,
                    ..TraceState::new(c)
                })
                .collect(),
            lanes,
            scale,
            analog,
        }
    }

    pub fn shows(&self, channel: usize) -> bool {
        self.lanes.contains(&channel) || self.traces.iter().any(|t| t.channel == channel)
    }

    /// Every channel in the order the graph draws them, those kept first, and how many of them those
    /// are: let go, a row goes back to its place in `order`.
    pub fn drawn(&self) -> (Vec<usize>, usize) {
        let (mut drawn, rest): (Vec<usize>, Vec<usize>) =
            (self.order.iter()).partition(|c| self.kept.contains(c));
        let kept = drawn.len();
        drawn.extend(rest);
        (drawn, kept)
    }

    /// Keeps the rows of `channels` at the top, or lets them go.
    pub fn keep(&mut self, channels: &[usize], on: bool) {
        self.kept.retain(|c| !channels.contains(c));
        self.kept.extend(channels.iter().copied().filter(|_| on));
    }

    /// The channels that show, in their own order.
    pub fn shown(&self) -> impl Iterator<Item = usize> {
        (self.order.iter().copied()).filter(|&c| self.shows(c))
    }

    /// No channel has a row.
    pub fn none(&self) -> bool {
        self.traces.is_empty() && self.lanes.is_empty()
    }

    /// Shows or hides `channel`'s row, the rest as they are.
    pub fn set(&mut self, channel: usize, shown: bool) {
        let new = shown && !self.shows(channel);
        let place = |c: usize| self.order.iter().position(|&o| o == c);
        if self.analog[channel] {
            self.traces.retain(|t| shown || t.channel != channel);
            let y = self.scale;
            self.traces.extend(new.then(|| TraceState {
                y,
                ..TraceState::new(channel)
            }));
            self.traces.sort_by_key(|t| place(t.channel));
        } else {
            self.lanes.retain(|&c| shown || c != channel);
            self.lanes.extend(new.then_some(channel));
            self.lanes.sort_by_key(|&c| place(c));
        }
    }

    /// Takes the rows of `channels` out, for a frame that draws none of them.
    pub fn take_out(&mut self, channels: &[usize]) -> Away {
        let of = |c: usize| channels.contains(&c);
        Away {
            traces: self.traces.extract_if(.., |t| of(t.channel)).collect(),
            lanes: self.lanes.extract_if(.., |c| of(*c)).collect(),
        }
    }

    /// Puts back what `take_out` took.
    pub fn put_back(&mut self, away: Away) {
        if away.traces.is_empty() && away.lanes.is_empty() {
            return;
        }
        let place = |c: usize| self.order.iter().position(|&o| o == c);
        self.traces.extend(away.traces);
        self.traces.sort_by_key(|t| place(t.channel));
        self.lanes.extend(away.lanes);
        self.lanes.sort_by_key(|&c| place(c));
    }

    /// Has the rows be as `stand` has them.
    pub fn arrange(&mut self, stand: &RowsStand) {
        self.order.clone_from(&stand.order);
        self.kept.clone_from(&stand.kept);
        for &channel in &stand.order {
            self.set(channel, !stand.hidden.contains(&channel));
        }
        let place = |c: usize| self.order.iter().position(|&o| o == c);
        self.traces.sort_by_key(|t| place(t.channel));
        self.lanes.sort_by_key(|&c| place(c));
    }

    /// Puts the rows of `first` first, in that order, the rest after them as they were.
    pub fn put_first(&mut self, first: Vec<usize>) {
        let rest: Vec<usize> = (self.order.iter().copied())
            .filter(|c| !first.contains(c))
            .collect();
        self.order = [first, rest].concat();
    }

    /// Moves the rows of `channels` before that of `before`, or to the end, from the order they are
    /// drawn in, which is theirs from then on.
    pub fn move_to(&mut self, channels: &[usize], before: Option<usize>) {
        self.order = self.drawn().0;
        self.order.retain(|c| !channels.contains(c));
        let at = before.and_then(|b| self.order.iter().position(|&c| c == b));
        let at = at.unwrap_or(self.order.len());
        self.order.splice(at..at, channels.iter().copied());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A decoder's channels move together, in their own order, before the channel named or to the
    /// end, whichever of them show.
    #[test]
    fn channels_move_together() {
        let mut rows = Rows::new(&[], vec![4, 0, 1, 2, 3], &[], Y::Whole);
        rows.move_to(&[2, 1], Some(4));
        assert_eq!(rows.order, [2, 1, 4, 0, 3]);
        rows.move_to(&[2, 1], None);
        assert_eq!(rows.order, [4, 0, 3, 2, 1]);
    }

    /// Kept, rows are drawn first in their own order, and let go they are back in their places, but
    /// for one that moved since: the order is then as it was drawn.
    #[test]
    fn a_row_let_go_is_back_in_its_place() {
        let mut rows = Rows::new(&[], vec![0, 1, 2, 3, 4], &[], Y::Whole);
        rows.keep(&[3, 1], true);
        assert_eq!(rows.drawn(), (vec![1, 3, 0, 2, 4], 2));
        rows.keep(&[1], false);
        assert_eq!(rows.drawn(), (vec![3, 0, 1, 2, 4], 1));
        rows.move_to(&[4], Some(0));
        rows.keep(&[3], false);
        assert_eq!(rows.drawn(), (vec![3, 4, 0, 1, 2], 0));
    }
}
