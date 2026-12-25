//! Digital channels of one finished source, merged by its own ticks straight from their decoded
//! blocks. `Merge` orders observations of any sources by exact axis time, and holds each on its way;
//! a decoder's channels share a timeline, so whole ticks order them and nothing has to be held.

use std::sync::atomic::AtomicBool;

use super::digital::{At, DigitalCursor};
use super::{Budget, Error, corrupt};
use crate::Recording;

/// What a channel does at a tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Told {
    /// It changes to this level.
    Change(bool),
    /// Its level is known from here.
    Found(bool),
    /// Its level isn't known from here.
    Lost,
}

/// Cursors on channels of one source's timeline, none of them moved, trimmed or still written.
pub struct Lanes {
    lanes: Vec<Lane>,
}

struct Lane {
    cursor: DigitalCursor,
    /// Whether it has no edge left.
    done: bool,
}

/// What a lane holds decoded: its next edges, all before its next bound.
struct Held<'a> {
    channel: usize,
    ticks: &'a [i64],
    /// How many of them are given.
    given: usize,
    offset: i64,
    level: Option<bool>,
    /// The bound after them, on the timeline as `next` gives it, and whether it is given.
    bound: Option<At>,
    bound_given: bool,
}

impl Held<'_> {
    #[inline]
    fn next(&self) -> Option<i64> {
        match self.ticks.get(self.given) {
            Some(&s) => Some(s.saturating_add(self.offset)),
            None => self.bound.map(|b| b.0),
        }
    }
}

impl Lanes {
    /// None where a cursor's channel is moved, trimmed or still written: `Merge` reads those.
    pub fn of_plain(rec: &Recording, cursors: &[DigitalCursor]) -> Option<Self> {
        let plain = cursors.iter().all(|c| c.is_plain(rec));
        let lane = |cursor| Lane {
            cursor,
            done: false,
        };
        plain.then(|| Self {
            lanes: cursors.iter().cloned().map(lane).collect(),
        })
    }

    /// Channel `k`'s level after all that was told; None where it isn't known.
    pub fn level(&self, k: usize) -> Option<bool> {
        self.lanes.get(k)?.cursor.level()
    }

    /// Tells what the channels do before `until`, at most `most` ticks of it, in the order of
    /// time: each as its place among the cursors. Gives the tick it told everything before. After an
    /// error, some of it was told and the lanes are to be made again.
    pub fn next(
        &mut self,
        rec: &Recording,
        until: i64,
        most: usize,
        budget: &Budget,
        cancel: &AtomicBool,
        mut tell: impl FnMut(i64, usize, Told),
    ) -> Result<i64, Error> {
        // A tick's changes can lie in two blocks, or after a bound: it's one tick all the same.
        let (mut ticks, mut last) = (0, None);
        loop {
            for l in &mut self.lanes {
                if !l.done {
                    l.done = !l.cursor.hold_next(rec, budget, cancel)?;
                }
            }
            let mut held = Vec::with_capacity(self.lanes.len());
            for l in &mut self.lanes {
                let (channel, offset) = (l.cursor.channel(), l.cursor.map().offset());
                let level = l.cursor.level();
                let (ticks, bound) = l.cursor.held_edges(rec, l.done, cancel)?;
                held.push(Held {
                    channel,
                    ticks,
                    given: 0,
                    offset,
                    level,
                    bound,
                    bound_given: false,
                });
            }
            let stop = loop {
                let Some(t) = held.iter().filter_map(Held::next).min() else {
                    break Some(until);
                };
                if t >= until {
                    break Some(until);
                }
                if last != Some(t) {
                    if ticks == most {
                        break Some(t);
                    }
                    ticks += 1;
                    last = Some(t);
                }
                let mut out = false;
                for (k, h) in held.iter_mut().enumerate() {
                    while let Some(&s) = h.ticks.get(h.given)
                        && s.saturating_add(h.offset) == t
                    {
                        let Some(level) = h.level.map(|l| !l) else {
                            let c = h.channel;
                            return Err(corrupt(format!(
                                "channel {c}: an edge at source tick {s} where the level is not known"
                            )));
                        };
                        h.level = Some(level);
                        h.given += 1;
                        tell(t, k, Told::Change(level));
                    }
                    if h.given < h.ticks.len() {
                        continue;
                    }
                    if let Some((_, level)) = h.bound.filter(|b| b.0 == t) {
                        h.level = level;
                        h.bound_given = true;
                        tell(t, k, level.map_or(Told::Lost, Told::Found));
                        out = true;
                    }
                    // Its next block may go on at this very tick.
                    out |= h.given > 0 && h.bound.is_none();
                }
                if out {
                    break None;
                }
            };
            let given: Vec<_> = (held.iter())
                .map(|h| (h.given, h.level, h.bound_given))
                .collect();
            for (l, (edges, level, bound)) in self.lanes.iter_mut().zip(given) {
                l.cursor.pass(edges, level, bound);
            }
            if let Some(reached) = stop {
                return Ok(reached);
            }
        }
    }
}
