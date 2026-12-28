//! The small traces beside a list's rows, which the query thread reads between a frame's queries.

use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::sync::{Arc, MutexGuard};

use escapement_tickwave_view::columns::State;
use escapement_tickwave_view::probe::value_at;
use escapement_tickwave_view::{Answer, Drawn, Error, Query, Recording};

use super::{Shared, Slot};
use crate::sync::cancel;

/// The columns the whole recording is read in for the values its channel takes.
const WHOLE: u32 = 256;

/// The rows whose traces are read together: what `channel` did over each span, and its value at the
/// tick beside it, each trace in `columns` columns.
pub(crate) struct Ask {
    pub channel: usize,
    /// The channel's least and greatest value are asked too.
    pub whole: bool,
    pub rows: Vec<(i64, Range<i64>)>,
    pub columns: u32,
}

/// One row's trace, and what the channel was at its tick: None where it isn't known there, or the
/// trace didn't read.
#[derive(Default)]
pub(crate) struct Small {
    pub answer: Option<Answer>,
    pub value: Option<Value>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Value {
    Level(bool),
    Of(f64),
}

/// The traces of an `Ask`, each by its row's tick.
pub(crate) struct Smalls {
    pub whole: Option<(f64, f64)>,
    pub rows: Vec<(i64, Small)>,
}

impl Ask {
    /// None once `cancel` is set.
    fn read(&self, recording: &Recording, cancel: &AtomicBool) -> Option<Smalls> {
        let whole = match self.whole {
            true => {
                let whole = self.over(0..recording.length().max(1), WHOLE);
                let answer = part(|| recording.query(&whole, cancel))?;
                match answer.as_ref().and_then(|a| a.channels.first()) {
                    Some(Drawn::Analog { fit, .. }) => *fit,
                    _ => None,
                }
            }
            false => None,
        };
        let mut rows = Vec::with_capacity(self.rows.len());
        for (at, span) in &self.rows {
            let small = part(|| self.row(recording, *at, span.clone(), cancel))?;
            rows.push((*at, small.unwrap_or_default()));
        }
        Some(Smalls { whole, rows })
    }

    fn over(&self, window: Range<i64>, columns: u32) -> Query {
        let mut query = Query::new(window, columns);
        query.channels = vec![self.channel];
        query
    }

    fn row(
        &self,
        recording: &Recording,
        at: i64,
        span: Range<i64>,
        cancel: &AtomicBool,
    ) -> Result<Small, Error> {
        let answer = recording.query(&self.over(span, self.columns), cancel)?;
        let value = match answer.channels.first() {
            Some(Drawn::Digital { .. }) => match level(&answer, at) {
                At::Level(level) => Some(Value::Level(level)),
                At::Edges => (recording.edges(self.channel, at, at.saturating_add(1), cancel))
                    .ok()
                    .map(|(before, edges)| Value::Level(before ^ (edges.len() % 2 == 1))),
                At::Nothing => None,
            },
            Some(Drawn::Analog { .. }) => (value_at(recording, self.channel, at, cancel).ok())
                .flatten()
                .map(Value::Of),
            _ => None,
        };
        let answer = Some(answer);
        Ok(Small { answer, value })
    }
}

/// What `read` gives, None once it is cancelled. One that fails or panics gives nothing, which
/// the list keeps as it keeps a trace: left out, it would be asked for again every frame.
fn part<T>(read: impl FnOnce() -> Result<T, Error>) -> Option<Option<T>> {
    match catch_unwind(AssertUnwindSafe(read)) {
        Ok(Err(Error::Cancelled)) => None,
        Ok(read) => Some(read.ok()),
        Err(_) => Some(None),
    }
}

/// What a trace's column over a tick says of the level there.
enum At {
    Level(bool),
    /// Edges in it, before the tick or after.
    Edges,
    Nothing,
}

fn level(answer: &Answer, at: i64) -> At {
    let state = match answer.channels.first() {
        Some(Drawn::Digital { columns, .. }) => columns.state.get(answer.grid.column(at)),
        _ => None,
    };
    match state {
        Some(State::High) => At::Level(true),
        Some(State::Low) => At::Level(false),
        Some(State::Busy | State::Rise | State::Fall) => At::Edges,
        Some(State::None) | None => At::Nothing,
    }
}

/// Traces asked for: dropped, they are read no further.
pub(crate) struct PendingSmalls {
    answer: Receiver<Option<Smalls>>,
    cancel: Arc<AtomicBool>,
}

impl PendingSmalls {
    pub(super) fn new(answer: Receiver<Option<Smalls>>, cancel: Arc<AtomicBool>) -> Self {
        Self { answer, cancel }
    }

    /// What was read; None while it is still to finish, and None in it where it was let go of.
    pub(crate) fn poll(&self) -> Option<Option<Smalls>> {
        match self.answer.try_recv() {
            Ok(read) => Some(read),
            Err(TryRecvError::Disconnected) => Some(None),
            Err(TryRecvError::Empty) => None,
        }
    }
}

impl Drop for PendingSmalls {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

pub(super) struct SmallJob {
    pub ask: Ask,
    pub cancel: Arc<AtomicBool>,
    pub answer: Sender<Option<Smalls>>,
}

#[derive(Default)]
pub(super) struct SmallSlot {
    pub pending: Option<SmallJob>,
    running: Option<Arc<AtomicBool>>,
}

impl SmallSlot {
    pub(super) fn cancel(&mut self) {
        self.pending = None;
        cancel(self.running.as_ref());
    }
}

/// Reads the traces `job` asks for, unless it is cancelled, and sends them to the list that asked.
pub(super) fn small_job<'s>(
    shared: &'s Shared,
    mut slot: MutexGuard<'s, Slot>,
    job: SmallJob,
) -> MutexGuard<'s, Slot> {
    if job.cancel.load(Ordering::Relaxed) {
        return slot;
    }
    slot.smalls.running = Some(Arc::clone(&job.cancel));
    drop(slot);
    let read = {
        let _span = tracing::debug_span!("small traces").entered();
        job.ask.read(&shared.read(), &job.cancel)
    };
    slot = shared.slot();
    slot.smalls.running = None;
    if job.answer.send(read).is_ok() {
        shared.ctx.request_repaint();
    }
    slot
}
