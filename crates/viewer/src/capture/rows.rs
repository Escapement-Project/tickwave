//! The plot's rows: every channel's place among them, and which show.

use escapement_tickwave_egui::TraceState;
use escapement_tickwave_egui::view::ChannelInfo;

use super::analog;

pub(super) struct Rows {
    /// Every channel, in the stored view's order and then the recording's: the graph's rows keep
    /// it, analog and digital interleaved, and the Channels menu lists each kind in it.
    pub order: Vec<usize>,
    pub traces: Vec<TraceState>,
    /// The channels drawn as lanes: the digital ones, and those this version can't read, whose rows
    /// hold their places and say so.
    pub lanes: Vec<usize>,
    /// Which channels are drawn as traces.
    analog: Vec<bool>,
}

impl Rows {
    /// The rows of `channels` in `order`, those of `shown` showing, each trace fitted.
    pub fn new(channels: &[ChannelInfo], order: Vec<usize>, shown: &[usize]) -> Self {
        let analog: Vec<bool> = channels.iter().map(|c| analog(c.kind)).collect();
        let (traces, lanes): (Vec<usize>, Vec<usize>) = (order.iter().copied())
            .filter(|c| shown.contains(c))
            .partition(|&c| analog[c]);
        Self {
            order,
            traces: traces.into_iter().map(TraceState::new).collect(),
            lanes,
            analog,
        }
    }

    pub fn shows(&self, channel: usize) -> bool {
        self.lanes.contains(&channel) || self.traces.iter().any(|t| t.channel == channel)
    }

    /// The channels that show, from the top.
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
            self.traces.extend(new.then(|| TraceState::new(channel)));
            self.traces.sort_by_key(|t| place(t.channel));
        } else {
            self.lanes.retain(|&c| shown || c != channel);
            self.lanes.extend(new.then_some(channel));
            self.lanes.sort_by_key(|&c| place(c));
        }
    }

    /// Puts the rows of `first` first, in that order, the rest after them as they were.
    pub fn put_first(&mut self, first: Vec<usize>) {
        let rest: Vec<usize> = (self.order.iter().copied())
            .filter(|c| !first.contains(c))
            .collect();
        self.order = [first, rest].concat();
    }

    /// Moves `channel`'s row before that of `before`, or to the end.
    pub fn move_to(&mut self, channel: usize, before: Option<usize>) {
        self.order.retain(|&c| c != channel);
        let at = before.and_then(|b| self.order.iter().position(|&c| c == b));
        self.order.insert(at.unwrap_or(self.order.len()), channel);
    }
}
