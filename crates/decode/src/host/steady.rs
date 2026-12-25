//! What keeps pulses too short to be signals from a decoder: a line changes level only where it
//! then holds the new one long enough.
//!
//! The change is given at the tick the line made it, not once it has held, so nothing a decoder
//! says moves in time. In return the input is known only as far as the first change still to be
//! judged. All it goes on from is the levels it last gave, which a checkpoint of the feed holds
//! already: a change is judged by what comes after it alone.

use crate::{
    contract::{Edge, Levels, run::Feed},
    output::{CutBy, Tick},
};
use std::collections::VecDeque;

/// In front of a [`Feed`], and told what a feed is: where a stretch begins, its edges, how far it's
/// known and why it ends.
pub(super) struct Steady {
    /// A line gives up a level it held for fewer ticks than this. At least 2: no shorter pulse has
    /// a length on the timeline.
    least: Tick,
    /// The levels given.
    levels: Levels,
    /// The changes still to be judged, in the order of time: where, and which lines'. Each line is
    /// in one of them at most, away from the level it was given at.
    waits: VecDeque<(Tick, Levels)>,
    known: Tick,
    /// Those that held, on their way to the feed.
    held: Vec<Edge>,
}

impl Steady {
    /// None where nothing is as short as that.
    pub fn new(least: Tick) -> Option<Self> {
        (least > 1).then(|| Self {
            least,
            levels: 0,
            waits: VecDeque::new(),
            known: Tick::MIN,
            held: vec![],
        })
    }

    /// Goes on in a stretch from `at`, the lines given at `levels` just before it.
    pub fn stand(&mut self, at: Tick, levels: Levels) {
        self.waits.clear();
        (self.levels, self.known) = (levels, at);
    }

    /// How far it was told its input is known, which may be further than it told the feed.
    pub fn known(&self) -> Tick {
        self.known
    }

    /// The stretch's next edges.
    pub fn edges(&mut self, mut edges: &[Edge], feed: &mut Feed) {
        while let Some(first) = edges.first() {
            self.judge(first.at);
            // From a checkpoint inside a pulse that wasn't given, a line is away from its level with
            // nothing to judge.
            if self.waits.is_empty() && first.levels ^ first.changed == self.levels {
                // The lines are as given, so edges far enough apart are given as they are.
                let far = |w: &&[Edge]| w[1].at.saturating_sub(w[0].at) >= self.least;
                let (hold, rest) = edges.split_at(edges.windows(2).take_while(far).count());
                self.held.extend_from_slice(hold);
                self.levels = hold.last().map_or(self.levels, |e| e.levels);
                edges = rest;
            }
            if let Some((e, rest)) = edges.split_first() {
                self.edge(e);
                edges = rest;
            }
        }
        feed.take(&mut self.held);
    }

    /// An edge, with all judged that had held by then.
    fn edge(&mut self, e: &Edge) {
        let back = e.changed & self.waits.iter().fold(0, |all, w| all | w.1);
        if back != 0 {
            self.waits.retain_mut(|w| {
                w.1 &= !back;
                w.1 != 0
            });
        }
        // A line that was away from its level is back at it.
        let away = e.changed & !back & (e.levels ^ self.levels);
        match self.waits.back_mut() {
            _ if away == 0 => {}
            Some((at, lines)) if *at == e.at => *lines |= away,
            _ => self.waits.push_back((e.at, away)),
        }
    }

    /// Every edge before `to` has been given.
    pub fn knows(&mut self, to: Tick, feed: &mut Feed) {
        self.known = self.known.max(to);
        self.judge(to);
        feed.take(&mut self.held);
        feed.known(self.waits.front().map_or(to, |w| w.0));
    }

    /// The stretch ends at `to`. How long a line would have held there isn't known, and only a
    /// pulse seen to be short is dropped.
    pub fn end(&mut self, to: Tick, by: CutBy, feed: &mut Feed) {
        self.judge(Tick::MAX);
        self.known = to;
        feed.take(&mut self.held);
        feed.known(to);
        feed.end(by);
    }

    /// Gives the changes that no line went back on by `to`, where they had held long enough.
    #[inline]
    fn judge(&mut self, to: Tick) {
        while let Some(&(at, lines)) = self.waits.front()
            && at.saturating_add(self.least) <= to
        {
            self.waits.pop_front();
            self.levels ^= lines;
            self.held.push(Edge {
                at,
                levels: self.levels,
                changed: lines,
            });
        }
    }
}
