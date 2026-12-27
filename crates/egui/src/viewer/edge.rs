//! The edges the cursors have the query thread look for.

use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::sync::{Arc, MutexGuard};

use escapement_tickwave_view::probe::find_edge;
use escapement_tickwave_view::{Error, Recording};

use super::{Shared, Slot};

/// The searches the query thread keeps one of each of: cursor A's and B's, by their index, the
/// steps', and those of a dragged span's two ends.
const SEEKS: usize = 5;

/// An edge the query thread looks for.
pub(crate) enum Seek {
    /// The nearest in `range` to `at` ticks after `origin` that any of `channels` has: the first of
    /// them where two are as near.
    Near {
        channels: Vec<usize>,
        range: Range<i64>,
        origin: i64,
        at: f64,
    },
    /// `channel`'s first after `from`, or where not `forward`, its last before it.
    Next {
        channel: usize,
        from: i64,
        forward: bool,
    },
}

impl Seek {
    /// The edge's tick and its channel.
    pub(crate) fn find(
        &self,
        recording: &Recording,
        cancel: &AtomicBool,
    ) -> Result<Option<(i64, usize)>, Error> {
        match self {
            Self::Near {
                channels,
                range,
                origin,
                at,
            } => {
                let split = origin
                    .saturating_add(at.ceil() as i64)
                    .clamp(range.start, range.end);
                let away = |edge: i64| ((edge - origin) as f64 - at).abs();
                let mut nearest: Option<(i64, usize)> = None;
                for &c in channels {
                    let before = find_edge(recording, c, range.start, split, false, cancel)?;
                    let after = find_edge(recording, c, split, range.end, true, cancel)?;
                    for edge in before.into_iter().chain(after) {
                        if nearest.is_none_or(|(n, _)| away(edge) < away(n)) {
                            nearest = Some((edge, c));
                        }
                    }
                }
                Ok(nearest)
            }
            &Self::Next {
                channel,
                from,
                forward,
            } => {
                let (lo, hi) = match forward {
                    true => (from.saturating_add(1), i64::MAX),
                    false => (i64::MIN, from),
                };
                let edge = find_edge(recording, channel, lo, hi, forward, cancel)?;
                Ok(edge.map(|tick| (tick, channel)))
            }
        }
    }
}

/// What a search came to.
#[derive(Debug)]
pub(crate) enum Found {
    Edge(i64, usize),
    None,
    Failed(String),
    /// It was cancelled, or never started.
    Dropped,
}

/// A search asked for, cancelled as it is dropped.
#[derive(Debug)]
pub(crate) struct PendingSeek {
    pub answer: Receiver<Found>,
    pub cancel: Arc<AtomicBool>,
}

impl PendingSeek {
    /// What it came to; None while it is still to finish.
    pub(crate) fn poll(&self) -> Option<Found> {
        match self.answer.try_recv() {
            Ok(found) => Some(found),
            Err(TryRecvError::Disconnected) => Some(Found::Dropped),
            Err(TryRecvError::Empty) => None,
        }
    }
}

impl Drop for PendingSeek {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

pub(super) struct SeekJob {
    pub seek: Seek,
    pub cancel: Arc<AtomicBool>,
    pub answer: Sender<Found>,
}

/// The edges the cursors look for.
#[derive(Default)]
pub(super) struct Seeks {
    pub pending: [Option<SeekJob>; SEEKS],
    running: Option<Arc<AtomicBool>>,
}

impl Seeks {
    pub(super) fn cancel(&mut self) {
        self.pending = Default::default();
        if let Some(cancel) = &self.running {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

/// Finds the edge `job` looks for, unless it is cancelled, and sends it to the graph that asked.
pub(super) fn seek_job<'s>(
    shared: &'s Shared,
    mut slot: MutexGuard<'s, Slot>,
    job: SeekJob,
) -> MutexGuard<'s, Slot> {
    if job.cancel.load(Ordering::Relaxed) {
        return slot;
    }
    slot.seeks.running = Some(Arc::clone(&job.cancel));
    drop(slot);
    let found = catch_unwind(AssertUnwindSafe(|| {
        job.seek.find(&shared.read(), &job.cancel)
    }));
    slot = shared.slot();
    slot.seeks.running = None;
    let found = match found {
        _ if job.cancel.load(Ordering::Relaxed) => Found::Dropped,
        Ok(Ok(Some((tick, channel)))) => Found::Edge(tick, channel),
        Ok(Ok(None)) => Found::None,
        Ok(Err(e)) => Found::Failed(e.to_string()),
        Err(_) => Found::Failed("the search stopped on a fault".into()),
    };
    if job.answer.send(found).is_ok() {
        shared.ctx.request_repaint();
    }
    slot
}
