//! A read of the recording off the frame, begun again as what it's asked changes or as the
//! recording grows.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use eframe::egui;
use escapement_tickwave_desktop::{Pending, Stopped};
use escapement_tickwave_egui::Viewer;
use escapement_tickwave_egui::view::Recording;
use escapement_tickwave_words::tr;

/// The least between two reads of the same of a recording that grows, and how many times as long as
/// the last took.
const AGAIN: Duration = Duration::from_secs(1);
const REST: u32 = 4;

/// How long to rest after what `began` then, before it's done again as the recording grows.
pub fn rest(began: Instant) -> Instant {
    Instant::now() + (began.elapsed() * REST).max(AGAIN)
}

/// Whether that rest still lasts, until `at`; the window is drawn again as it ends.
pub fn resting(ctx: &egui::Context, at: Option<Instant>) -> bool {
    let left = at.and_then(|at| at.checked_duration_since(Instant::now()));
    if let Some(left) = left {
        ctx.request_repaint_after(left);
    }
    left.is_some()
}

/// A read of the recording off the frame: the ask it answers or is under way for, its job, and
/// its answer. A newer ask overtakes it.
pub struct Read<Q, A> {
    pub asked: Option<Q>,
    pub job: Option<Pending<A>>,
    pub answer: Option<A>,
    pub problem: Option<String>,
    /// The recording has grown since the last job started.
    grown: bool,
    /// When that was, and when the same may be read again.
    began: Option<Instant>,
    rested: Option<Instant>,
}

impl<Q, A> Default for Read<Q, A> {
    fn default() -> Self {
        Self {
            asked: None,
            job: None,
            answer: None,
            problem: None,
            grown: false,
            began: None,
            rested: None,
        }
    }
}

impl<Q: Clone + PartialEq + Send + 'static, A: Send + 'static> Read<Q, A> {
    /// The recording has grown: the same ask is read again, and its answer stays until the next is
    /// in.
    pub fn grew(&mut self) {
        self.grown = true;
    }

    /// Asks `ask`. The same ask keeps its job or its answer; another drops them, cancels the job
    /// under way and starts its own once that has stopped, so one reader at a time reads the file
    /// however fast the asks change. Where `follows`, another keeps the last answer until its own is
    /// in, and lets the job under way finish first, so figures come however long the asks go on
    /// changing.
    pub fn ask(
        &mut self,
        ctx: &egui::Context,
        viewer: &Arc<Viewer>,
        (ask, follows): (Option<Q>, bool),
        name: &str,
        read: impl FnOnce(&Recording, &Q, &AtomicBool) -> A + Send + 'static,
    ) {
        if self.asked.is_some() && self.asked != ask && !follows {
            (self.asked, self.answer, self.problem) = (None, None, None);
            if let Some(job) = &self.job {
                job.cancel();
            }
        }
        if let Some(job) = &self.job {
            match job.poll() {
                Some(Ok(answer)) if self.asked.is_some() => self.answer = Some(answer),
                Some(Err(Stopped)) if self.asked.is_some() => {
                    self.problem = Some(tr!("The measurement reader stopped.").into());
                }
                None => return,
                _ => {}
            }
            self.job = None;
            self.rested = self.began.map(rest);
        }
        let Some(ask) = ask else {
            return;
        };
        let same = self.asked.as_ref() == Some(&ask);
        if same && (!self.grown || resting(ctx, self.rested)) {
            return;
        }
        self.problem = None;
        let (viewer, asked) = (Arc::clone(viewer), ask.clone());
        let job = Pending::cancellable(ctx, name, move |cancel| {
            // One that grows waits for its readers, and the plot with it: a copy is read.
            let copy = viewer.recording(|r| r.content_id().is_none().then(|| r.moved(&[])));
            match copy {
                Some(Ok(copy)) => read(&copy, &asked, cancel),
                _ => viewer.recording(|recording| read(recording, &asked, cancel)),
            }
        });
        (self.grown, self.began) = (false, Some(Instant::now()));
        match job {
            Ok(job) => self.job = Some(job),
            Err(error) => self.problem = Some(error.to_string()),
        }
        self.asked = Some(ask);
    }
}
