//! What a source gives of a wire analysis's lines: their edges, and where each is lost and found.

use crate::{
    contract::{Edge, LINES_AT_MOST, Levels},
    output::Tick,
};

/// What a wire analysis's lines do from one tick up to another, as its [`Source`](super::Source)
/// tells it.
///
/// A source tells it of its ports in the order of time. At one tick the ports may come in any
/// order, but each port's finds and losses come before its changes there, and those in the order it
/// made them. The window makes the [`Edge`]s, so two sources that tell of the same input give equal
/// windows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Window {
    /// It tells of everything before here, and of nothing from here on.
    pub upto: Tick,
    /// Where the recording ends, if that's before `upto`. The host takes nothing from there on. It
    /// makes an end before the window its first tick, since that is where the input of a run that
    /// starts there ends.
    pub end: Option<Tick>,
    /// Just before it.
    pub(super) starts: Known,
    /// After all it was told so far.
    now: Known,
    pub(super) edges: Vec<Edge>,
    pub(super) seams: Vec<Seam>,
}

/// The ports known at some point, and their levels. One that isn't known is low.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Known {
    pub ports: Levels,
    pub levels: Levels,
}

/// A tick at which ports are lost or found. Its edges come after that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Seam {
    pub at: Tick,
    /// Those lost, even if found again at the same tick.
    pub lost: Levels,
    pub found: Known,
}

/// `port`'s bit, or none for a port past the last.
#[inline]
fn bit(port: u8) -> Levels {
    Levels::from(true).unbounded_shl(port.into())
}

impl Known {
    fn set(&mut self, bit: Levels, level: Option<bool>) {
        let on = |yes| if yes { bit } else { 0 };
        self.ports = self.ports & !bit | on(level.is_some());
        self.levels = self.levels & !bit | on(level == Some(true));
    }
}

impl Window {
    /// Makes it one up to `upto` in which nothing happens. `ports` gives each port's level just
    /// before it, None where that isn't known.
    pub fn begin(&mut self, upto: Tick, ports: impl IntoIterator<Item = Option<bool>>) {
        let mut starts = Known::default();
        for (port, level) in (0..LINES_AT_MOST as u8).zip(ports) {
            starts.set(bit(port), level);
        }
        (self.upto, self.end) = (upto, None);
        (self.starts, self.now) = (starts, starts);
        self.edges.clear();
        self.seams.clear();
    }

    /// `port` changes to `level` at `at`. One that's there already, or isn't known, doesn't change.
    #[inline]
    pub fn change(&mut self, at: Tick, port: u8, level: bool) {
        let others = self.now.levels ^ if level { Levels::MAX } else { 0 };
        let bit = bit(port) & self.now.ports & others;
        if bit != 0 {
            self.turn(at, bit);
        }
    }

    /// Turns a port's level at `at`, by the rule that `Edge` states.
    #[inline]
    fn turn(&mut self, at: Tick, bit: Levels) {
        let levels = self.now.levels ^ bit;
        // The tick's changes so far reach up to its last edge's highest port.
        match self.edges.last_mut().filter(|e| e.at == at) {
            Some(e) if bit > e.changed => (e.levels, e.changed) = (levels, e.changed | bit),
            Some(e) if bit <= e.changed >> 1 => return self.turn_before(at, bit),
            _ => self.edges.push(Edge {
                at,
                levels,
                changed: bit,
            }),
        }
        self.now.levels = levels;
    }

    /// `turn`, after a higher port's at the same tick: makes that tick's edges again.
    #[cold]
    fn turn_before(&mut self, at: Tick, bit: Levels) {
        let earlier = self.edges.iter().rposition(|e| e.at != at);
        let made = self.edges.split_off(earlier.map_or(0, |k| k + 1));
        if let Some(e) = made.first() {
            self.now.levels = e.levels ^ e.changed;
        }
        let mut turns: Vec<Levels> = vec![];
        for e in &made {
            let bits = (0..Levels::BITS).map(|port| 1 << port);
            turns.extend(bits.filter(|bit| e.changed & bit != 0));
        }
        turns.insert(turns.partition_point(|&t| t <= bit), bit);
        for bit in turns {
            self.turn(at, bit);
        }
    }

    /// `port`'s level is known from `at`: its channel starts, or a gap ends there.
    pub fn found(&mut self, at: Tick, port: u8, level: bool) {
        self.seam(at, bit(port), Some(level));
    }

    /// `port`'s level isn't known from `at`: a gap starts, or its channel ends there.
    pub fn lost(&mut self, at: Tick, port: u8) {
        self.seam(at, bit(port), None);
    }

    fn seam(&mut self, at: Tick, bit: Levels, level: Option<bool>) {
        self.now.set(bit, level);
        // The other ports' changes at this tick may have come first.
        let there = self.edges.iter_mut().rev().take_while(|e| e.at == at);
        for e in there {
            e.levels = e.levels & !bit | self.now.levels & bit;
        }
        let mut s = match self.seams.pop_if(|s| s.at == at) {
            Some(s) => s,
            None => Seam {
                at,
                lost: 0,
                found: Known::default(),
            },
        };
        s.found.set(bit, level);
        if level.is_none() {
            s.lost |= bit;
        }
        self.seams.push(s);
    }

    pub fn edges(&self) -> &[Edge] {
        &self.edges
    }

    /// Leaves in it only what it tells of the ports in `read`.
    pub(super) fn only(&mut self, read: Levels) {
        let told = |all, s: &Seam| all | s.lost | s.found.ports;
        // No other port has changed: it's known first.
        if self.seams.iter().fold(self.starts.ports, told) & !read != 0 {
            self.tell_again(read);
        }
    }

    /// Makes it again of what it tells of the ports in `read`: with another's changes gone, a
    /// tick's edges may be fewer, or join.
    #[cold]
    fn tell_again(&mut self, read: Levels) {
        let Self {
            upto,
            end,
            starts: Known { ports, levels },
            edges,
            seams,
            ..
        } = std::mem::take(self);
        let starts = Known {
            ports: ports & read,
            levels: levels & read,
        };
        (self.upto, self.end, self.starts, self.now) = (upto, end, starts, starts);
        let bits = |of: Levels| {
            let bits = (0..Levels::BITS).map(|port| 1 << port);
            bits.filter(move |bit| of & read & bit != 0)
        };
        let mut edges = edges.into_iter().peekable();
        for s in seams {
            while let Some(e) = edges.next_if(|e| e.at < s.at) {
                bits(e.changed).for_each(|bit| self.turn(e.at, bit));
            }
            bits(s.lost).for_each(|bit| self.seam(s.at, bit, None));
            for bit in bits(s.found.ports) {
                self.seam(s.at, bit, Some(s.found.levels & bit != 0));
            }
        }
        for e in edges {
            bits(e.changed).for_each(|bit| self.turn(e.at, bit));
        }
    }

    /// Clips it to where the recording ends, which is no earlier than `from`, its first tick.
    pub(super) fn clip(&mut self, from: Tick) {
        let Some(end) = self.end.map(|e| e.max(from)) else {
            return;
        };
        self.end = Some(end);
        self.edges
            .truncate(self.edges.partition_point(|e| e.at < end));
        self.seams
            .truncate(self.seams.partition_point(|s| s.at < end));
    }
}
