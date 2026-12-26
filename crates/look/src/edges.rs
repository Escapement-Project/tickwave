//! A channel's edges by themselves, and where it wasn't seen.

use std::ops::Range;

use escapement_tickwave_view::spans::{ChannelPlace, known_spans};

use crate::pieces::Piece;

/// How many edges are kept one by one, and how many stretches that weren't seen.
const KEPT: usize = 12;

/// A digital channel's edges. Places are in the recording's ticks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edges {
    /// The level at the start, or None where it isn't known there.
    pub starts: Option<bool>,
    pub count: u64,
    /// The first twelve, each with the level it begins.
    pub first: Vec<(i64, bool)>,
    pub last: Option<i64>,
    /// How long the channel is low, and how long high, in its source's ticks.
    pub time: [i64; 2],
}

/// Where a channel wasn't seen: a digital one's level isn't known, an analog one has no samples.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Unseen {
    pub count: u64,
    /// The first twelve, in the recording's ticks.
    pub first: Vec<Range<i64>>,
    /// How long they are together, in the recording's ticks.
    pub ticks: i64,
    /// How many samples the instrument says it lost there. It may not say.
    pub samples: u64,
}

impl Unseen {
    /// For a digital channel over axis ticks `span`.
    pub fn of(place: &ChannelPlace, span: &Range<i64>) -> Self {
        let mut unseen = Self::default();
        let mut to = span.start;
        for known in known_spans(place, span.start, span.end) {
            unseen.add(to..known.start, 0);
            to = known.end;
        }
        unseen.add(to..span.end, 0);
        unseen
    }

    pub(crate) fn add(&mut self, at: Range<i64>, samples: u64) {
        if at.is_empty() && samples == 0 {
            return;
        }
        self.count += 1;
        self.samples = self.samples.saturating_add(samples);
        self.ticks = self
            .ticks
            .saturating_add(at.end.saturating_sub(at.start).max(0));
        if self.first.len() < KEPT {
            self.first.push(at);
        }
    }
}

/// Takes a digital channel's pieces in order.
pub(crate) struct Tally {
    edges: Edges,
    start: i64,
}

impl Tally {
    /// For pieces from axis tick `start` on.
    pub fn new(start: i64) -> Self {
        Self {
            edges: Edges::default(),
            start,
        }
    }

    #[inline]
    pub fn add(&mut self, p: &Piece) {
        if p.from.axis == self.start && !p.edge_begins && self.edges.starts.is_none() {
            self.edges.starts = Some(p.level);
        }
        let time = &mut self.edges.time[usize::from(p.level)];
        *time = time.saturating_add(p.length());
        if p.edge_ends {
            self.edges.count += 1;
            self.edges.last = Some(p.to.axis);
            if self.edges.first.len() < KEPT {
                self.edges.first.push((p.to.axis, !p.level));
            }
        }
    }

    pub fn finish(self) -> Edges {
        self.edges
    }
}
