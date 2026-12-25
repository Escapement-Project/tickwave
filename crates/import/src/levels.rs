//! A digital channel's levels as a text source gives them, a time at a time: what each time leaves
//! them at, so changes at one time collapse to their net change, with a gap wherever a level isn't
//! known. Edges and gaps are held in memory, for every pass of a conversion.

use std::sync::Arc;

use escapement_tickwave_format::model::{Digital, Gap};

/// A level, or None where it is not known.
pub(crate) type Level = Option<bool>;

/// A channel's changes so far. Its times are ticks from the source's start, the first of them 0.
#[derive(Default)]
pub(crate) struct Bit {
    /// After the last committed time.
    pub(crate) level: Level,
    /// The level set at the current time, not yet committed.
    pub(crate) pending: Level,
    /// Whether `pending` was set at the current time, for the source to keep.
    pub(crate) touched: bool,
    initial: bool,
    /// Where the level stopped being known, where it isn't.
    since: i64,
    count: u64,
    /// Empty where only the count is kept.
    edges: Vec<i64>,
    gaps: Vec<Gap>,
}

impl Bit {
    /// Applies the net change at `now`.
    pub(crate) fn commit(&mut self, now: i64, keep: bool) {
        self.touched = false;
        match (self.level, self.pending) {
            (Some(was), Some(is)) if was != is => {
                self.count += 1;
                if keep {
                    self.edges.push(now);
                }
            }
            (Some(_), None) => self.since = now,
            (None, Some(is)) if now == 0 => self.initial = is,
            (None, Some(is)) if keep => self.gaps.push(Gap {
                from: self.since,
                to: now,
                level: is,
            }),
            _ => {}
        }
        self.level = self.pending;
    }

    /// What the source says of it, `length` ticks long; None where its level is never known.
    pub(crate) fn finish(self, length: i64) -> Option<Known> {
        let end = match self.level {
            Some(_) => length,
            None => self.since,
        };
        (end > 0).then(|| Known {
            initial: self.initial,
            end,
            count: self.count,
            edges: self.edges.into(),
            gaps: self.gaps.into(),
        })
    }
}

/// What a source says of a channel whose level it gives anywhere.
pub(crate) struct Known {
    initial: bool,
    end: i64,
    pub(crate) count: u64,
    edges: Arc<[i64]>,
    gaps: Arc<[Gap]>,
}

impl Known {
    /// Its edges and gaps afresh, for one pass.
    pub(crate) fn digital(&self) -> Digital {
        Digital {
            initial: self.initial,
            end: self.end,
            count: self.count,
            edges: Box::new(Shared {
                edges: Arc::clone(&self.edges),
                at: 0,
            }),
            gaps: self.gaps.to_vec(),
        }
    }
}

/// Edges held for every pass over them.
struct Shared {
    edges: Arc<[i64]>,
    at: usize,
}

impl Iterator for Shared {
    type Item = i64;

    fn next(&mut self) -> Option<i64> {
        let edge = *self.edges.get(self.at)?;
        self.at += 1;
        Some(edge)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let left = self.edges.len() - self.at;
        (left, Some(left))
    }
}
