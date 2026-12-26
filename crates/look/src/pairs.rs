//! From each edge of one kind to the next edge of another: every pair, given as it's read. A clock's
//! periods are the pairs from each of its rises to the next.
//!
//! The rule is that of `escapement_tickwave_view::pairs`, the viewers' "Edge to edge", which gives the
//! shortest and the longest pairs but not each. `tests/pairs.rs` holds the two to one answer.

use std::ops::Range;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_view::cursor::{DigitalCursor, Groups, Merge, Seen};
use escapement_tickwave_view::pairs::{EdgeKind, Pair, PairEnd, PairReader, PairUnit};
use escapement_tickwave_view::{Error, Recording};

use crate::pieces::BATCH;

/// What a span holds beside its pairs. Each `[u64; 2]` is of the first kind and of the second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    /// What a pair's ticks are.
    pub unit: PairUnit,
    pub pairs: u64,
    /// How many edges there are of each kind.
    pub edges: [u64; 2],
    /// The first kind's edges with another of that kind before any of the second, and the second
    /// kind's with none of the first since the last pair.
    pub alone: [u64; 2],
    /// Edges whose partner may lie where a channel's level isn't known, or outside the span.
    pub unsure: u64,
}

/// An edge waiting for its partner.
#[derive(Clone, Copy)]
struct Waiting {
    axis: i64,
    key: i64,
    /// Whether it ended a pair itself, being of both kinds: then it is left out of nothing.
    paired: bool,
}

struct Walk<F> {
    found: Found,
    waiting: Option<Waiting>,
    /// Whether each channel's level is known.
    known: Vec<bool>,
    /// Whether an edge may be missing since the last one.
    doubt: bool,
    each: F,
}

impl<F: FnMut(Pair)> Walk<F> {
    /// An edge of the first kind, of the second or of both, at `axis`; `key` places it for the time
    /// between two.
    #[inline]
    fn edge(&mut self, [first, second]: [bool; 2], axis: i64, key: i64) {
        let found = &mut self.found;
        let known = self.known.iter().all(|k| *k);
        let mut paired = false;
        if second {
            found.edges[1] += 1;
            match self.waiting.take() {
                Some(w) => {
                    found.pairs += 1;
                    paired = true;
                    (self.each)(Pair {
                        from: w.axis,
                        to: axis,
                        ticks: key - w.key,
                    });
                }
                None if first => {}
                None if self.doubt => found.unsure += 1,
                None => found.alone[1] += 1,
            }
        }
        if first {
            found.edges[0] += 1;
            if self.waiting.take().is_some_and(|w| !w.paired) {
                found.alone[0] += 1;
            }
            if known {
                self.waiting = Some(Waiting { axis, key, paired });
            } else {
                found.unsure += 1;
            }
        }
        self.doubt = !known;
    }

    /// Edges may be missing from here.
    fn unknown(&mut self) {
        if self.waiting.take().is_some_and(|w| !w.paired) {
            self.found.unsure += 1;
        }
        self.doubt = true;
    }
}

fn takes(kind: EdgeKind, rises: bool) -> bool {
    match kind {
        EdgeKind::Rise => rises,
        EdgeKind::Fall => !rises,
        EdgeKind::Edge => true,
    }
}

/// Gives `each` every pair whose edges both lie in axis ticks `span`, in order.
pub fn pairs(
    rec: &Recording,
    ends: [PairEnd; 2],
    span: &Range<i64>,
    cancel: &AtomicBool,
    each: impl FnMut(Pair),
) -> Result<Found, Error> {
    let unit = PairReader::new(rec, ends, span.clone(), cancel)?
        .pairs()
        .unit;
    let mut channels = ends.map(|e| e.channel).to_vec();
    channels.dedup();
    let seek = |&c: &usize| DigitalCursor::seek(rec, c, span.start, &BATCH, cancel);
    let cursors = channels.iter().map(seek).collect::<Result<Vec<_>, _>>()?;
    let mut walk = Walk {
        found: Found {
            unit,
            pairs: 0,
            edges: [0; 2],
            alone: [0; 2],
            unsure: 0,
        },
        waiting: None,
        known: cursors.iter().map(|c| c.level().is_some()).collect(),
        doubt: true,
        each,
    };
    // Where each channel's source tick 0 is on the timeline that the two share.
    let zero: Vec<i64> = cursors.iter().map(|c| c.timeline(0)).collect();
    let last = channels.len() - 1;
    let mut merge = Merge::new(cursors);
    let mut groups = Groups::new();
    loop {
        groups.clear();
        let read = merge.next(rec, span.end, &BATCH, cancel, &mut groups)?;
        for group in groups.iter() {
            // What is known at a time is known before the edges there.
            for (port, seen) in group.seen {
                match seen {
                    Seen::Known { .. } => walk.known[*port] = true,
                    Seen::Unknown { .. } => {
                        walk.known[*port] = false;
                        walk.unknown();
                    }
                    _ => {}
                }
            }
            for (port, seen) in group.seen {
                let Seen::Edge(edge) = seen else { continue };
                let key = match unit {
                    PairUnit::Source(_) => zero[*port].saturating_add(edge.source_tick),
                    PairUnit::Axis(_) => edge.axis,
                };
                let is = [
                    *port == 0 && takes(ends[0].kind, edge.level),
                    *port == last && takes(ends[1].kind, edge.level),
                ];
                if is != [false; 2] {
                    walk.edge(is, edge.axis, key);
                }
            }
        }
        if read.taken == 0 || read.reached >= span.end {
            break;
        }
    }
    // A partner past the end is one that isn't read.
    walk.unknown();
    Ok(walk.found)
}
