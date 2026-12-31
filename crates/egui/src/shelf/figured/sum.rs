//! What all the rows of a list come to together, read on a thread of its own. It can be stopped and
//! go on from where it stood.

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use escapement_tickwave_decode::Revision;
use escapement_tickwave_present::figures::{Figure, SAMPLES_AT_MOST, Totals};
use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::pairs::Pair;
use escapement_tickwave_view::{Error, Recording};

use super::{Grown, Shape, kept, within};
use crate::shelf::Narrow;
use crate::shelf::pairs::{Ask, EVERY, Walk};
use crate::viewer::{Stage, Viewer, again, insist};

/// Which rows are added up.
#[derive(Clone, PartialEq)]
pub(in crate::shelf) enum Of {
    /// The first `count` of the pairs that `ask` reads, or of those that last as many `ticks`.
    Pairs {
        ask: Ask,
        ticks: Option<Range<i64>>,
        count: u64,
    },
    /// A decoder's items or their lines, told from others without a look at each.
    Items {
        lane: usize,
        store: Revision,
        map: Mapping,
        narrow: Narrow,
        /// The span they are kept to, and how many that leaves.
        over: Option<Range<i64>>,
        len: usize,
    },
    /// What lies at these.
    Spans(Vec<Range<i64>>),
}

/// The pairs still to be read.
struct Pairs {
    ask: Ask,
    walk: Option<Walk>,
    ticks: Option<Range<i64>>,
}

/// The rows added up so far.
pub(super) struct Adds {
    channel: usize,
    /// Those at hand, from `next` on, and the pairs after them.
    rows: Vec<Pair>,
    next: usize,
    pairs: Option<Pairs>,
    taken: u64,
    count: u64,
    totals: Totals,
}

/// What the thread gives.
pub(super) enum Part {
    /// The share of the rows added up.
    Share(f32),
    /// It was stopped here.
    Stands(Box<Adds>),
    Done(Box<Totals>),
    /// A read failed as this says, and is made again.
    Unread(String),
}

impl Adds {
    fn of(channel: usize, of: &Of, rows: &[Pair]) -> Self {
        let (pairs, count) = match of {
            Of::Pairs { ask, ticks, count } => {
                let pairs = Pairs {
                    ask: ask.clone(),
                    walk: None,
                    ticks: ticks.clone(),
                };
                (Some(pairs), *count)
            }
            _ => (None, rows.len() as u64),
        };
        Self {
            channel,
            rows: rows.to_vec(),
            next: 0,
            pairs,
            taken: 0,
            count,
            totals: Totals::default(),
        }
    }

    /// Adds the next row up. Whether there was one.
    fn on(
        &mut self,
        (recording, kept): (&Recording, &Range<i64>),
        cancel: &AtomicBool,
        failed: &dyn Fn(&Error),
    ) -> Result<bool, Error> {
        // A recording that grew may hold more pairs than were counted.
        while self.next == self.rows.len() && self.taken < self.count {
            let Some(Pairs { ask, walk, ticks }) = &mut self.pairs else {
                return Ok(false);
            };
            let walk = match walk {
                Some(walk) => walk,
                none => none.insert(ask.walk(recording, cancel, failed)?),
            };
            self.rows.clear();
            self.next = 0;
            let rows = &mut self.rows;
            let ended = walk.on(cancel, failed, &mut |pair, _| {
                if ticks.as_ref().is_none_or(|t| t.contains(&pair.ticks)) {
                    rows.push(pair);
                }
            })?;
            if ended {
                self.pairs = None;
            }
        }
        let next = self.rows.get(self.next).filter(|_| self.taken < self.count);
        let Some(&row) = next else { return Ok(false) };
        let total = insist(cancel, failed, || {
            let span = within(&(row.from..row.to), kept);
            Figure::Total.over(recording, self.channel, span, SAMPLES_AT_MOST, cancel)
        })?;
        self.totals.take(row, total);
        self.next += 1;
        self.taken += 1;
        Ok(true)
    }

    fn share(&self) -> f32 {
        (self.taken as f64 / self.count.max(1) as f64) as f32
    }

    /// Adds them up, to the last or until it is to stop.
    fn read(
        mut self: Box<Self>,
        (recording, shape): (&Recording, &Shape),
        (stop, cancel): (&AtomicBool, &AtomicBool),
        give: &dyn Fn(Part),
    ) -> Result<(), Error> {
        let failed = |why: &Error| give(Part::Unread(why.to_string()));
        let kept = kept(recording, (shape, self.channel), cancel, &failed)?;
        let mut said = Instant::now();
        while self.on((recording, &kept), cancel, &failed)? {
            if said.elapsed() >= EVERY {
                give(Part::Share(self.share()));
                said = Instant::now();
            }
            if stop.load(Ordering::Relaxed) {
                give(Part::Share(self.share()));
                give(Part::Stands(self));
                return Ok(());
            }
        }
        give(Part::Done(Box::new(self.totals)));
        Ok(())
    }
}

/// All the rows together, as far as they are read.
pub(super) struct Sum {
    pub of: Of,
    channel: usize,
    rows: Arc<[Pair]>,
    grown: Grown,
    pub since: f64,
    /// When a recording that grows is read again.
    again: f64,
    stage: Stage<Part, Box<Adds>>,
    pub share: f32,
    /// What they come to, once all are read: None where they can't be. It stands while a recording
    /// that grew is read again.
    pub totals: Option<Option<Totals>>,
    /// Another number each time that is told.
    pub stamp: u64,
    /// Why it stands at a read, which is made again.
    pub unread: Option<String>,
}

impl Sum {
    /// Of channel `channel` over `rows`, which are none where `of` says which pairs.
    pub fn new(channel: usize, of: Of, rows: Vec<Range<i64>>, now: (Grown, f64)) -> Self {
        let pair = |at: Range<i64>| Pair {
            from: at.start,
            to: at.end,
            ticks: at.end - at.start,
        };
        let mut sum = Self {
            of,
            channel,
            rows: rows.into_iter().map(pair).collect(),
            grown: now.0,
            since: now.1,
            again: 0.0,
            stage: Stage::Ended,
            share: 0.0,
            totals: None,
            stamp: 0,
            unread: None,
        };
        sum.starts(now);
        sum
    }

    fn starts(&mut self, (grown, now): (Grown, f64)) {
        let adds = Adds::of(self.channel, &self.of, &self.rows);
        self.stage = Stage::Stands(Box::new(adds));
        (self.grown, self.since, self.share) = (grown, now, 0.0);
    }

    /// Whether some of them are still to be read.
    pub fn waits(&self) -> bool {
        !matches!(self.stage, Stage::Ended)
    }

    /// Goes on, or stops where it is; one not begun yet waits for its `turn`. A recording that has
    /// `grown` is read again, or in as many seconds as this says.
    pub fn goes(
        &mut self,
        (viewer, shape): (&Viewer, &Shape),
        (stopped, turn): (bool, bool),
        (grown, now): (Grown, f64),
    ) -> Option<f64> {
        if !self.waits() && self.grown != grown {
            if now < self.again {
                return Some(self.again - now);
            }
            self.starts((grown, now));
        }
        let on = !stopped && (turn || matches!(self.stage, Stage::Runs(..)));
        let shape = Arc::clone(shape);
        self.stage
            .goes(viewer, on, move |adds, recording, until, give| {
                // One that ends without all of them can't be read.
                _ = adds.read((recording, &shape), until, give);
            });
        None
    }

    /// Takes in what was read since the last frame.
    pub fn take(&mut self, now: f64) {
        let (parts, ended) = self.stage.take();
        for part in parts {
            self.unread = None;
            match part {
                Part::Share(share) => self.share = share,
                Part::Stands(adds) => {
                    self.stage = Stage::Stands(adds);
                    return;
                }
                Part::Done(totals) => return self.is(Some(*totals), now),
                Part::Unread(why) => self.unread = Some(why),
            }
        }
        if ended {
            self.is(None, now);
        }
    }

    fn is(&mut self, totals: Option<Totals>, now: f64) {
        (self.totals, self.stage) = (Some(totals), Stage::Ended);
        (self.stamp, self.unread) = (self.stamp + 1, None);
        self.again = again(self.since, now, false);
    }
}
