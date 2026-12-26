//! A digital channel as every rule reads it: in pieces, each a stretch of one level.
//!
//! Where the level isn't known there is no piece. So a pulse, which an edge begins and an edge ends,
//! never goes over lost samples, nor counts the time before a channel's first edge or after its last.

use std::ops::{ControlFlow, Range};
use std::sync::atomic::AtomicBool;

use escapement_tickwave_view::cursor::{Budget, DigitalCursor, Seen};
use escapement_tickwave_view::spans::Tick;
use escapement_tickwave_view::{Error, Recording};

/// How many observations a cursor gives at a time. Its blocks are left out of the recording's cache:
/// a pass reads each of them once.
pub(crate) const BATCH: Budget = Budget {
    items: 4096,
    block_bytes: u32::MAX,
    keep: false,
};

/// A stretch of one level. An edge begins it, or the level becomes known there; an edge ends it, or
/// the level is no longer known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    pub level: bool,
    pub from: Tick,
    pub to: Tick,
    pub edge_begins: bool,
    pub edge_ends: bool,
}

impl Piece {
    /// How long it is, in its source's ticks.
    pub fn length(&self) -> i64 {
        self.to.source.saturating_sub(self.from.source)
    }

    /// Whether its whole length was seen.
    pub fn is_pulse(&self) -> bool {
        self.edge_begins && self.edge_ends
    }
}

/// Digital channel `channel`'s pieces over axis ticks `span`, in order, each given to `each`.
pub fn pieces(
    rec: &Recording,
    channel: usize,
    span: &Range<i64>,
    cancel: &AtomicBool,
    mut each: impl FnMut(&Piece),
) -> Result<(), Error> {
    walk(rec, channel, span, cancel, |p| {
        each(p);
        ControlFlow::Continue(())
    })
}

/// Digital channel `channel`'s pulses that begin in axis ticks `span`, in order, each whole though it
/// ends after.
pub fn pulses(
    rec: &Recording,
    channel: usize,
    span: &Range<i64>,
    cancel: &AtomicBool,
    mut each: impl FnMut(&Piece),
) -> Result<(), Error> {
    let on = span.start..rec.length();
    walk(rec, channel, &on, cancel, |p| {
        if p.from.axis >= span.end {
            return ControlFlow::Break(());
        }
        if p.is_pulse() {
            each(p);
        }
        ControlFlow::Continue(())
    })
}

/// `pieces`, until `each` breaks it off.
fn walk(
    rec: &Recording,
    channel: usize,
    span: &Range<i64>,
    cancel: &AtomicBool,
    mut each: impl FnMut(&Piece) -> ControlFlow<()>,
) -> Result<(), Error> {
    let mut cursor = DigitalCursor::seek(rec, channel, span.start, &BATCH, cancel)?;
    let map = cursor.map();
    let tick = |axis| Tick {
        axis,
        source: map.first_at(axis),
    };
    // The piece under way: its level, where it began, and whether an edge began it.
    let mut open = cursor.level().map(|l| (l, tick(span.start), false));
    let mut batch = Vec::new();
    loop {
        batch.clear();
        let read = cursor.next(rec, span.end, &BATCH, cancel, &mut batch)?;
        for seen in &batch {
            let to = Tick {
                axis: seen.axis(),
                source: seen.source_tick(),
            };
            let (level, edge_ends) = match *seen {
                Seen::Edge(e) => (Some(e.level), true),
                Seen::Known { level, .. } => (Some(level), false),
                _ => (None, false),
            };
            if let Some((level, from, edge_begins)) = open {
                let piece = Piece {
                    level,
                    from,
                    to,
                    edge_begins,
                    edge_ends,
                };
                if each(&piece).is_break() {
                    return Ok(());
                }
            }
            open = level.map(|l| (l, to, edge_ends));
        }
        if read.taken == 0 || read.reached >= span.end {
            if let Some((level, from, edge_begins)) = open {
                let _ = each(&Piece {
                    level,
                    from,
                    to: tick(read.reached.min(span.end)),
                    edge_begins,
                    edge_ends: false,
                });
            }
            return Ok(());
        }
    }
}
