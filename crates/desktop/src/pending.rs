//! Work on a thread of its own, which the window polls once a frame.

use std::fmt;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use egui::Context;

/// A job on a named thread of its own. The window repaints when the job ends, with an answer or
/// without one, so the next frame's [`poll`](Self::poll) sees how it ended. Dropping it cancels
/// the job, as [`cancel`](Self::cancel) does.
pub struct Pending<T> {
    answer: Receiver<T>,
    cancel: Arc<AtomicBool>,
}

/// A job ended without an answer: it panicked, or its answer was taken already.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stopped;

impl fmt::Display for Stopped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the job stopped without an answer")
    }
}

impl std::error::Error for Stopped {}

impl<T: Send + 'static> Pending<T> {
    /// Runs `job` on a thread called `name`.
    pub fn spawn(
        ctx: &Context,
        name: &str,
        job: impl FnOnce() -> T + Send + 'static,
    ) -> io::Result<Self> {
        Self::cancellable(ctx, name, move |_| job())
    }

    /// Runs `job` on a thread called `name`, handing it the flag that cancelling sets, to stop at
    /// a point of its choosing.
    pub fn cancellable(
        ctx: &Context,
        name: &str,
        job: impl FnOnce(&AtomicBool) -> T + Send + 'static,
    ) -> io::Result<Self> {
        let (send, answer) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let cancelled = Arc::clone(&cancel);
        let repaint = Repaint(ctx.clone());
        std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                // Locals drop in reverse: the sender goes before the repaint, also when `job`
                // panics, so the frame the repaint asks for finds the answer or the disconnect.
                let _repaint = repaint;
                let send = send;
                let _ = send.send(job(&cancelled));
            })?;
        Ok(Self { answer, cancel })
    }
}

impl<T> Pending<T> {
    /// The job's answer once it has one, `None` while it runs. Drop it once this gives `Some`:
    /// it has nothing more to give, and a later poll gives `None` or [`Stopped`].
    pub fn poll(&self) -> Option<Result<T, Stopped>> {
        match self.answer.try_recv() {
            Ok(answer) => Some(Ok(answer)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(Stopped)),
        }
    }

    /// Asks the job to stop. It ends when it next looks at its flag, and still answers, so
    /// [`poll`](Self::poll) says when it has.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Cancels the job and waits for it, a few seconds at most, so that what it undoes as it stops
    /// is undone before the process ends.
    pub fn stop(&self) {
        self.cancel();
        let waited = Instant::now();
        while self.poll().is_none() && waited.elapsed() < STOP_WAIT {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

const STOP_WAIT: Duration = Duration::from_secs(5);

impl<T> Drop for Pending<T> {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl<T> fmt::Debug for Pending<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pending")
            .field("cancelled", &self.cancel.load(Ordering::Relaxed))
            .finish_non_exhaustive()
    }
}

struct Repaint(Context);

impl Drop for Repaint {
    fn drop(&mut self) {
        self.0.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// What a poll from inside the repaint `job` asks for sees: the frame that repaint draws polls
    /// no sooner. egui calls the observer on the job's thread, at the request.
    fn seen_at_the_repaint<T: Send + 'static>(
        job: impl FnOnce() -> T + Send + 'static,
    ) -> Option<Result<T, Stopped>> {
        let ctx = Context::default();
        let slot: Arc<Mutex<Option<Pending<T>>>> = Arc::default();
        let (seen, polled) = mpsc::channel();
        let shared = Arc::clone(&slot);
        ctx.set_repaint_observer(move |_| {
            let polled = shared.lock().unwrap().as_ref().and_then(Pending::poll);
            let _ = seen.send(polled);
        });
        // Held while spawning, so the observer cannot poll before the job is in the slot.
        let mut held = slot.lock().unwrap();
        *held = Some(Pending::spawn(&ctx, "seen job", job).unwrap());
        drop(held);
        polled
            .recv_timeout(Duration::from_secs(5))
            .expect("the job asked for a frame")
    }

    /// How `pending` ended, polled as often as it takes; a job that never ends fails the test
    /// rather than hanging it.
    fn ended<T>(pending: &Pending<T>) -> Result<T, Stopped> {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(ended) = pending.poll() {
                return ended;
            }
            assert!(std::time::Instant::now() < deadline, "the job never ended");
            std::thread::yield_now();
        }
    }

    #[test]
    fn a_job_answers_on_its_named_thread_before_it_asks_for_a_frame() {
        let seen = seen_at_the_repaint(|| std::thread::current().name().map(str::to_owned));
        assert_eq!(seen, Some(Ok(Some("seen job".to_owned()))));
    }

    #[test]
    fn a_job_that_panics_stops_before_it_asks_for_a_frame() {
        let seen = seen_at_the_repaint(|| -> u8 { panic!("on purpose") });
        assert_eq!(seen, Some(Err(Stopped)));
    }

    #[test]
    fn cancelling_sets_the_flag_the_job_reads_and_the_job_still_answers() {
        let ctx = Context::default();
        let (started, start) = mpsc::channel();
        let pending = Pending::cancellable(&ctx, "cancelled job", move |cancel| {
            started.send(()).unwrap();
            while !cancel.load(Ordering::Relaxed) {
                std::thread::yield_now();
            }
            "cancelled"
        })
        .unwrap();
        start.recv().unwrap();
        assert_eq!(pending.poll(), None, "the job runs until it is cancelled");
        pending.cancel();
        assert_eq!(ended(&pending), Ok("cancelled"));
    }

    #[test]
    fn stopping_waits_for_what_the_job_does_last() {
        let undone = Arc::new(AtomicBool::new(false));
        let last = Arc::clone(&undone);
        let pending = Pending::cancellable(&Context::default(), "stopped job", move |cancel| {
            while !cancel.load(Ordering::Relaxed) {
                std::thread::yield_now();
            }
            std::thread::sleep(Duration::from_millis(50));
            last.store(true, Ordering::Relaxed);
        })
        .unwrap();
        pending.stop();
        assert!(undone.load(Ordering::Relaxed));
    }

    #[test]
    fn dropping_cancels_the_job() {
        let ctx = Context::default();
        let (done, finished) = mpsc::channel();
        let pending = Pending::cancellable(&ctx, "dropped job", move |cancel| {
            while !cancel.load(Ordering::Relaxed) {
                std::thread::yield_now();
            }
            done.send(()).unwrap();
        })
        .unwrap();
        drop(pending);
        finished
            .recv_timeout(Duration::from_secs(5))
            .expect("the dropped job saw its flag");
    }
}
