//! Reading the pairs of a recording, a stretch at a time on a thread of its own. It can be stopped
//! and go on from where it stood.

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use escapement_tickwave_view::pairs::{EdgeKind, LISTED, Pair, PairEnd, PairReader, Pairs};
use escapement_tickwave_view::shape::ChannelShape;
use escapement_tickwave_view::{Error, Recording};

use super::Order;
use crate::viewer::{Alone, Viewer, insist};

/// About how many edges are read between two looks at whether to go on.
const STRETCH: u64 = 1 << 20;
/// How often pairs still being read are shown.
const EVERY: Duration = Duration::from_millis(80);
/// A channel moved earlier may reach before the recording's start.
const EVERY_TICK: Range<i64> = i64::MIN..i64::MAX;
/// The most pairs listed in order of time.
pub(super) const IN_TIME: usize = 10_000;

/// Which pairs are read: of these edges, of the channels as the host shapes them.
#[derive(Clone, PartialEq)]
pub(super) struct Ask {
    pub ends: [PairEnd; 2],
    pub shape: Option<Arc<[ChannelShape]>>,
    /// How the graph moves them, for where there is no shape, which has the moves in it.
    pub moves: Vec<(usize, i64)>,
}

/// What a reading gives, a part at a time.
pub(super) enum Part {
    /// The pairs as far as they are read, those of the first `IN_TIME` that no part had yet, and
    /// what share of the recording that is.
    Read(Box<Pairs>, Vec<Pair>, f32),
    /// It was stopped here.
    Stands(Box<Walk>),
    /// A read failed as this says, and is made again.
    Unread(String),
    Failed(String),
}

/// A reading that stands somewhere in the recording.
pub(super) struct Walk {
    /// What `reader` was made from, which is the only one it reads.
    recording: Recording,
    reader: PairReader,
    cuts: Vec<i64>,
    /// How many of the stretches between those are read, and how many of the first pairs given.
    read: usize,
    given: usize,
}

/// One that goes on, until it is dropped or has ended.
pub(super) struct Run {
    pub parts: Alone<Part>,
    stop: Arc<AtomicBool>,
}

impl Run {
    /// Reads what `ask` says, on from `walk` where it stood there.
    pub fn start(viewer: &Viewer, ask: Ask, walk: Option<Box<Walk>>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stops = Arc::clone(&stop);
        let parts = viewer.alone(move |recording, cancel, give| {
            match ask.read(walk, recording, (&stops, cancel), give) {
                Ok(()) | Err(Error::Cancelled) => {}
                Err(why) => give(Part::Failed(why.to_string())),
            }
        });
        Self { parts, stop }
    }

    /// Has it stop soon, and give where it stands; or go on, where it hasn't yet.
    pub fn stops(&self, on: bool) {
        self.stop.store(on, Ordering::Relaxed);
    }
}

impl Ask {
    /// The recording it reads.
    fn of(&self, recording: &Recording) -> Result<Recording, Error> {
        match &self.shape {
            Some(shape) => recording.shaped(shape),
            None => recording.moved(&self.moves),
        }
    }

    /// One that stands at the recording's start, where `failed` is told of each read made again.
    fn walk(
        &self,
        recording: &Recording,
        cancel: &AtomicBool,
        failed: &dyn Fn(&Error),
    ) -> Result<Walk, Error> {
        let recording = self.of(recording)?;
        let (reader, cuts) = insist(cancel, failed, || {
            let reader = PairReader::new(&recording, self.ends, EVERY_TICK, cancel)?;
            let cuts = reader.stretches(&recording, STRETCH)?;
            Ok((reader, cuts))
        })?;
        Ok(Walk {
            recording,
            reader,
            cuts,
            read: 0,
            given: 0,
        })
    }

    fn read(
        &self,
        walk: Option<Box<Walk>>,
        recording: &Recording,
        (stop, cancel): (&AtomicBool, &AtomicBool),
        give: &dyn Fn(Part),
    ) -> Result<(), Error> {
        let failed = |why: &Error| give(Part::Unread(why.to_string()));
        let mut walk = match walk {
            Some(walk) => walk,
            None => Box::new(self.walk(recording, cancel, &failed)?),
        };
        let (mut said, mut first) = (Instant::now(), Vec::new());
        loop {
            let ended = walk.on(cancel, &failed, &mut |pair, n| {
                if n < IN_TIME {
                    first.push(pair);
                }
            })?;
            let stops = stop.load(Ordering::Relaxed);
            if ended || stops || said.elapsed() >= EVERY {
                let pairs = Box::new(walk.reader.pairs());
                give(Part::Read(pairs, std::mem::take(&mut first), walk.share()));
                said = Instant::now();
            }
            if ended {
                return Ok(());
            }
            if stops {
                give(Part::Stands(walk));
                return Ok(());
            }
        }
    }

    /// The pairs that last as many as `ticks`: the first `most` of them by the order `by`.
    pub fn within(
        &self,
        ticks: &Range<i64>,
        (by, most): (Order, usize),
        recording: &Recording,
        cancel: &AtomicBool,
    ) -> Result<Vec<Pair>, Error> {
        let mut walk = self.walk(recording, cancel, &|_| {})?;
        let mut found: Vec<Pair> = Vec::new();
        loop {
            let ended = walk.on(cancel, &|_| {}, &mut |pair, _| {
                if ticks.contains(&pair.ticks) && (by != Order::Time || found.len() < most) {
                    found.push(pair);
                    // Those there is no room for go now and then, not one at a time.
                    if found.len() > most + LISTED {
                        by.sort(&mut found);
                        found.truncate(most);
                    }
                }
            })?;
            if ended || by == Order::Time && found.len() >= most {
                by.sort(&mut found);
                found.truncate(most);
                return Ok(found);
            }
        }
    }

    /// Which end each of the edges `at` is of; the first where that can't be read.
    pub fn sides(
        &self,
        at: &[i64],
        recording: &Recording,
        cancel: &AtomicBool,
    ) -> Result<Vec<usize>, Error> {
        let recording = &self.of(recording)?;
        let side = |&at: &i64| {
            for (k, end) in self.ends.iter().enumerate() {
                let kind = insist(cancel, &|_| {}, || edge(recording, end.channel, at, cancel))?;
                if kind.is_some_and(|kind| end.kind == EdgeKind::Edge || end.kind == kind) {
                    return Ok(k);
                }
            }
            Ok(0)
        };
        at.iter().map(side).collect()
    }

    /// The edge that each of `cursors` stands on, the earlier first: of the channel it was put on,
    /// else of the first of `wires` that has one there. One on no edge stands for the rises of its
    /// channel, or of the first wire.
    pub fn at(
        &self,
        mut cursors: [(i64, Option<usize>); 2],
        wires: &[usize],
        recording: &Recording,
        cancel: &AtomicBool,
    ) -> Option<[PairEnd; 2]> {
        cursors.sort_by_key(|(at, _)| *at);
        let recording = &self.of(recording).ok()?;
        let end = |(at, on): (i64, Option<usize>)| {
            let own = on.filter(|c| wires.contains(c));
            let own = own.or(wires.first().copied())?;
            let others = wires.iter().copied().filter(|c| *c != own);
            let stands = std::iter::once(own).chain(others).find_map(|channel| {
                let kind = insist(cancel, &|_| {}, || edge(recording, channel, at, cancel));
                let kind = kind.ok().flatten()?;
                Some(PairEnd { channel, kind })
            });
            let kind = EdgeKind::Rise;
            Some(stands.unwrap_or(PairEnd { channel: own, kind }))
        };
        let [a, b] = cursors;
        Some([end(a)?, end(b)?])
    }
}

impl Walk {
    /// Reads the next stretch, and gives `each` its pairs, with how many came before each. Whether
    /// that was the last.
    fn on(
        &mut self,
        cancel: &AtomicBool,
        failed: &dyn Fn(&Error),
        each: &mut dyn FnMut(Pair, usize),
    ) -> Result<bool, Error> {
        let Self {
            recording,
            reader,
            cuts,
            read,
            given,
        } = self;
        let until = cuts.get(*read + 1).copied().unwrap_or(EVERY_TICK.end);
        // One made again goes on from where it stood.
        let ended = insist(cancel, failed, || {
            reader.read_each(recording, until, cancel, &mut |pair| {
                each(pair, *given);
                *given += 1;
            })
        })?;
        *read += 1;
        Ok(ended)
    }

    fn share(&self) -> f32 {
        let all = self.cuts.len().saturating_sub(1).max(1);
        (self.read as f32 / all as f32).min(1.0)
    }
}

/// Which way `channel` goes at `at`, where it has an edge there.
fn edge(
    recording: &Recording,
    channel: usize,
    at: i64,
    cancel: &AtomicBool,
) -> Result<Option<EdgeKind>, Error> {
    let (level, ticks) = recording.edges(channel, at, at.saturating_add(1), cancel)?;
    Ok((!ticks.is_empty()).then_some(if level {
        EdgeKind::Fall
    } else {
        EdgeKind::Rise
    }))
}
