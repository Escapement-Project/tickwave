//! What a thread of its own reads of a viewer's recording, however long that takes. It reads a
//! copy, so neither the plot's queries nor a snapshot or a move waits for it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::task::Poll;
use std::time::{Duration, Instant};

use escapement_tickwave_view::{Error, Recording};

use super::{RETRY, Viewer, passes};

/// How often a thread that waits to read again looks at whether it is still to.
const LOOKS: Duration = Duration::from_millis(50);
/// What is said of a reading that ended without anything.
pub(crate) const STOPPED: &str = "The reader stopped.";

/// When what was read from `since` to `now` of a recording still written is read again: in as long
/// as four such readings take, and a second at least, or `RETRY` where some of it is `unread`.
pub(crate) fn again(since: f64, now: f64, unread: bool) -> f64 {
    let least = if unread { RETRY } else { 1.0 };
    now + (4.0 * (now - since)).max(least)
}

/// What is read in parts: dropped, it is read no further.
pub(crate) struct Alone<T> {
    parts: Receiver<T>,
    cancel: Arc<AtomicBool>,
}

impl<T> Alone<T> {
    /// The parts read since the last look, and whether there are no more to come.
    pub(crate) fn take(&self) -> (Vec<T>, bool) {
        let mut parts = Vec::new();
        loop {
            match self.parts.try_recv() {
                Ok(part) => parts.push(part),
                Err(ended) => return (parts, ended == TryRecvError::Disconnected),
            }
        }
    }

    /// The answer of one that gives a single part: it's there before the thread has ended, and is given
    /// once. None from a thread that ended without.
    pub(crate) fn answer(&self) -> Poll<Option<T>> {
        match self.take() {
            (mut parts, _) if !parts.is_empty() => Poll::Ready(parts.pop()),
            (_, true) => Poll::Ready(None),
            (_, false) => Poll::Pending,
        }
    }
}

impl<T> Drop for Alone<T> {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// What is read in parts, and can be stopped to go on later from where it stands.
pub(crate) enum Stage<T, W> {
    Runs(Alone<T>, Arc<AtomicBool>),
    /// It stands here.
    Stands(W),
    Ended,
}

impl<T: Send + 'static, W: Send + 'static> Stage<T, W> {
    /// Has it go on, or stop soon and give where it stands. `read` goes on from there, told whether to
    /// stop, and whether to drop it all.
    pub(crate) fn goes(
        &mut self,
        viewer: &Viewer,
        on: bool,
        read: impl FnOnce(W, &Recording, (&AtomicBool, &AtomicBool), &dyn Fn(T)) + Send + 'static,
    ) {
        *self = match std::mem::replace(self, Self::Ended) {
            Self::Runs(parts, stop) => {
                stop.store(!on, Ordering::Relaxed);
                Self::Runs(parts, stop)
            }
            Self::Stands(from) if on => {
                let stop = Arc::new(AtomicBool::new(false));
                let stops = Arc::clone(&stop);
                let parts = viewer.alone(move |recording, cancel, give| {
                    read(from, recording, (&stops, cancel), give);
                });
                Self::Runs(parts, stop)
            }
            stands => stands,
        };
    }

    /// The parts read since the last look, and whether there are no more to come.
    pub(crate) fn take(&self) -> (Vec<T>, bool) {
        match self {
            Self::Runs(parts, _) => parts.take(),
            _ => (Vec::new(), false),
        }
    }
}

/// Has a frame drawn as it goes, by a panic too.
struct Repaints(egui::Context);

impl Drop for Repaints {
    fn drop(&mut self) {
        self.0.request_repaint();
    }
}

/// What `read` gives, made again `RETRY` after each time it fails in a way that `passes`, of which
/// `failed` is told. `Cancelled` where `cancel` is set in between.
pub(crate) fn insist<T>(
    cancel: &AtomicBool,
    failed: &dyn Fn(&Error),
    mut read: impl FnMut() -> Result<T, Error>,
) -> Result<T, Error> {
    loop {
        match read() {
            Err(why) if passes(&why) => failed(&why),
            read => return read,
        }
        let due = Instant::now() + Duration::from_secs_f64(RETRY);
        while Instant::now() < due {
            if cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            std::thread::sleep(LOOKS);
        }
    }
}

impl Viewer {
    /// Has a thread `read` the recording as `read_as` says it is read now, and give what it reads
    /// a part at a time. A frame is drawn after each, and once it ends.
    pub(crate) fn alone<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Recording, &AtomicBool, &dyn Fn(T)) + Send + 'static,
    ) -> Alone<T> {
        let (send, parts) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let alone = Alone {
            parts,
            cancel: Arc::clone(&cancel),
        };
        let shared = Arc::clone(&self.shared);
        let (_, _, moves) = self.read_as();
        let read = move || {
            // It goes last, so that the frame it asks for finds how this ended.
            let repaints = Repaints(shared.ctx.clone());
            let send = send;
            let copy = shared.read().moved(&moves);
            drop(shared);
            let Ok(recording) = copy else { return };
            read(&recording, &cancel, &|part| {
                if send.send(part).is_ok() {
                    repaints.0.request_repaint();
                }
            });
        };
        // One that can't start has ended, with nothing read.
        let thread = std::thread::Builder::new().name("tickwave table".into());
        _ = thread.spawn(read);
        alone
    }

    /// Has a thread give what `read` does, or why there is nothing, once: read again as `insist` has it.
    #[cfg(feature = "decode")]
    pub(crate) fn answered<T: Send + 'static>(
        &self,
        read: impl Fn(&Recording, &AtomicBool) -> Result<T, Error> + Send + 'static,
    ) -> Alone<Result<T, String>> {
        self.alone(move |recording, cancel, give| {
            match insist(cancel, &|_| {}, || read(recording, cancel)) {
                Err(Error::Cancelled) => {}
                read => give(read.map_err(|why| why.to_string())),
            }
        })
    }
}
