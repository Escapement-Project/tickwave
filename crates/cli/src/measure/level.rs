//! Lengths told apart by a digital channel's level where each begins, which is followed along the recording
//! as they come.

use std::sync::atomic::AtomicBool;

use escapement_tickwave_look::Lengths;
use escapement_tickwave_view::cursor::{DigitalCursor, Seen};
use escapement_tickwave_view::pairs::Pair;
use escapement_tickwave_view::{Error, Recording};

use crate::edges::{BATCH, level, starts};

struct Level {
    cursor: DigitalCursor,
    /// What the cursor has read, of which `at` are passed.
    batch: Vec<Seen>,
    at: usize,
    /// The tick that all before it is in `batch` or passed.
    reached: i64,
    /// After those passed.
    now: Option<bool>,
    /// At the start.
    starts: Option<bool>,
}

impl Level {
    /// Channel `c`'s from tick `start` on.
    fn from(rec: &Recording, c: usize, start: i64, cancel: &AtomicBool) -> Result<Self, Error> {
        let cursor = DigitalCursor::seek(rec, c, start, &BATCH, cancel)?;
        Ok(Self {
            starts: starts(rec, c, &cursor, start, cancel)?,
            now: cursor.level(),
            batch: vec![],
            at: 0,
            reached: start,
            cursor,
        })
    }

    /// The level just before `tick`, which is never before the one asked for last. None where it isn't
    /// known.
    fn before(
        &mut self,
        rec: &Recording,
        tick: i64,
        cancel: &AtomicBool,
    ) -> Result<Option<bool>, Error> {
        loop {
            while let Some(seen) = self.batch.get(self.at).filter(|seen| seen.axis() < tick) {
                self.now = level(seen);
                self.at += 1;
            }
            if self.at < self.batch.len() || self.reached >= tick {
                return Ok(self.now);
            }
            self.batch.clear();
            self.at = 0;
            let read = (self.cursor).next(rec, i64::MAX, &BATCH, cancel, &mut self.batch)?;
            self.reached = read.reached;
            if read.taken == 0 {
                self.reached = i64::MAX;
            }
        }
    }
}

/// Lengths, and the level where they begin; None where nothing tells them apart.
pub type At<'a> = (Option<Option<bool>>, &'a Lengths);

/// The lengths of pairs, by the level where each begins, or all together.
pub struct Apart {
    by: Option<Level>,
    /// Those at low, at high and where it isn't known; all in the first where nothing tells them apart.
    lengths: [Lengths; 3],
    failed: Option<Error>,
}

impl Apart {
    /// By the level of channel `c`, where there is one, for pairs that begin at `start` or after it.
    pub fn by(
        rec: &Recording,
        c: Option<usize>,
        start: i64,
        cancel: &AtomicBool,
    ) -> Result<Self, Error> {
        let level = |c| Level::from(rec, c, start, cancel);
        Ok(Self {
            by: c.map(level).transpose()?,
            lengths: Default::default(),
            failed: None,
        })
    }

    /// Takes `pair`, which begins no earlier than the one before.
    pub fn add(&mut self, rec: &Recording, pair: &Pair, cancel: &AtomicBool) {
        let level = match &mut self.by {
            Some(level) if self.failed.is_none() => level.before(rec, pair.from, cancel),
            _ => Ok(Some(false)),
        };
        match level {
            Ok(level) => self.lengths[level.map_or(2, usize::from)].add(pair.ticks, pair.from),
            Err(e) => self.failed = Some(e),
        }
    }

    /// The level at the start, where they are told apart.
    pub fn starts(&self) -> Option<Option<bool>> {
        self.by.as_ref().map(|level| level.starts)
    }

    /// Each level with its lengths, that which isn't known only where it has any; or all of them.
    pub fn lengths(&mut self) -> Result<Vec<At<'_>>, Error> {
        if let Some(e) = self.failed.take() {
            return Err(e);
        }
        let [low, high, unknown] = &self.lengths;
        if self.by.is_none() {
            return Ok(vec![(None, low)]);
        }
        let mut each = vec![(Some(Some(false)), low), (Some(Some(true)), high)];
        if unknown.figures().is_some() {
            each.push((Some(None), unknown));
        }
        Ok(each)
    }
}
