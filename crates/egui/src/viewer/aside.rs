//! What the query thread reads beside a frame's queries, for what a shelf draws: once nothing the
//! graph asked for waits, one kind of ask at a time in the place of those of its kind before.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, MutexGuard};

use escapement_tickwave_view::{Error, Recording};

use super::{Shared, Slot, Viewer};
use crate::sync::cancel;

pub(crate) trait Ask: Sized + Send {
    type Read: Send;

    /// None once `cancel` is set.
    fn read(&self, recording: &Recording, cancel: &AtomicBool) -> Option<Self::Read>;

    /// Where the asks of its kind wait.
    fn aside(slot: &mut Slot) -> &mut Aside<Self>;
}

/// What `read` gives, None once it is cancelled. One that fails or panics gives nothing, which
/// who asked keeps as any other: left out, it would be asked for again every frame.
pub(super) fn part<T>(read: impl FnOnce() -> Result<T, Error>) -> Option<Option<T>> {
    match catch_unwind(AssertUnwindSafe(read)) {
        Ok(Err(Error::Cancelled)) => None,
        Ok(read) => Some(read.ok()),
        Err(_) => Some(None),
    }
}

/// What was asked for: dropped, it is read no further.
pub(crate) struct Pending<R> {
    answer: Receiver<Option<R>>,
    cancel: Arc<AtomicBool>,
}

impl<R> Pending<R> {
    /// What was read; None while it is still to finish, and None in it where it was let go of.
    pub(crate) fn poll(&self) -> Option<Option<R>> {
        match self.answer.try_recv() {
            Ok(read) => Some(read),
            Err(TryRecvError::Disconnected) => Some(None),
            Err(TryRecvError::Empty) => None,
        }
    }
}

impl<R> Drop for Pending<R> {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

struct Job<A: Ask> {
    ask: A,
    cancel: Arc<AtomicBool>,
    answer: Sender<Option<A::Read>>,
}

/// The asks of one kind: the one that waits, and the one that is read.
pub(crate) struct Aside<A: Ask> {
    pending: Option<Job<A>>,
    running: Option<Arc<AtomicBool>>,
}

impl<A: Ask> Default for Aside<A> {
    fn default() -> Self {
        Self {
            pending: None,
            running: None,
        }
    }
}

impl<A: Ask> Aside<A> {
    pub(super) fn cancel(&mut self) {
        self.pending = None;
        cancel(self.running.as_ref());
    }

    pub(super) fn waits(&self) -> bool {
        self.pending.is_some()
    }
}

impl Viewer {
    /// Has the query thread read `ask`, in the place of the last of its kind.
    pub(crate) fn aside<A: Ask>(&self, ask: A) -> Pending<A::Read> {
        let (send, answer) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let mut slot = self.shared.slot();
        if !slot.released && slot.replace.is_none() {
            A::aside(&mut slot).pending = Some(Job {
                ask,
                cancel: Arc::clone(&cancel),
                answer: send,
            });
        }
        drop(slot);
        self.shared.wake.notify_all();
        Pending { answer, cancel }
    }
}

/// Reads the ask of kind `A` that waits, unless it is cancelled, and sends it to who asked.
pub(super) fn aside_job<'s, A: Ask>(
    shared: &'s Shared,
    mut slot: MutexGuard<'s, Slot>,
) -> MutexGuard<'s, Slot> {
    let Some(job) = A::aside(&mut slot).pending.take() else {
        return slot;
    };
    if job.cancel.load(Ordering::Relaxed) {
        return slot;
    }
    A::aside(&mut slot).running = Some(Arc::clone(&job.cancel));
    drop(slot);
    let read = {
        let _span = tracing::debug_span!("beside the graph").entered();
        job.ask.read(&shared.read(), &job.cancel)
    };
    slot = shared.slot();
    A::aside(&mut slot).running = None;
    if job.answer.send(read).is_ok() {
        shared.ctx.request_repaint();
    }
    slot
}
