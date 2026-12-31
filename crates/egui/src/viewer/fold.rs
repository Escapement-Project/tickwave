//! A persistence view's fold on its viewer's query thread (ANNOTATIONS.md, "Persistence"): the
//! table a graph asks for, read from the recording's sidecar once one asks; its analog traces'
//! whole ranges; and its occurrences folded a slice at a time, the thread's other jobs going
//! first between slices. Each trace's counts are shaded and uploaded to a texture of its own, at
//! most every `UPLOAD_EVERY` while the fold grows, the rows that changed alone.

use std::num::NonZeroU32;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, MutexGuard};
use std::time::{Duration, Instant};

use egui::{Color32, ColorImage, TextureHandle, TextureOptions};
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::persistence::{
    Anchor, Budget, Fold, Given, Grid, NO_DECODE, Persistence, Progress, SHAPED, STEP_PIXELS,
    SpanOf, annotation_given, named_span, shades, waiting_words,
};
use escapement_tickwave_view::scale::ValueRange;
use escapement_tickwave_view::{ChannelKind, Drawn, Error, Oversample, Recording};
use escapement_tickwave_words::of;

use super::{RETRY, Shared, Slot, Viewer, finite_range, passes};
use crate::sync::cancel;

/// Occurrences a slice folds at most, between the query thread's other jobs; it draws at most
/// about `STEP_PIXELS` too. `Fold::step` bounds the blocks it reads and the occurrences it passes
/// over as well.
const SLICE: u64 = 4096;
/// How often the textures take the counts while a fold grows. In this crate's tests, every slice.
#[cfg(not(test))]
const UPLOAD_EVERY: Duration = Duration::from_millis(100);
#[cfg(test)]
const UPLOAD_EVERY: Duration = Duration::ZERO;

/// The table a fold is of.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Of {
    /// The sidecar's of this id.
    Sidecar(String),
    /// One the host gives, over the recording as it stood: its length, and how often
    /// `Viewer::annotate_from` had given it notes. Either moving on folds it again.
    #[cfg_attr(
        not(any(feature = "decode", test)),
        expect(dead_code, reason = "only a view the reader sets up gives one")
    )]
    Given(Arc<Persistence>, (i64, u64)),
}

impl Of {
    fn id(&self) -> &str {
        match self {
            Self::Sidecar(id) => id,
            Self::Given(table, _) => table.id(),
        }
    }

    /// The table itself, `tables` the sidecar's.
    fn table(&self, tables: &[Persistence]) -> Option<Persistence> {
        match self {
            Self::Sidecar(id) => tables.iter().find(|t| t.id() == id).cloned(),
            Self::Given(table, _) => Some(Persistence::clone(table)),
        }
    }

    /// Whether what a decode fed the fold of `self` is what it would feed the fold of `next`.
    fn feeds(&self, next: &Self) -> bool {
        match (self, next) {
            (Self::Given(a, was), Self::Given(b, now)) => was == now && same_occurrences(a, b),
            _ => self == next,
        }
    }
}

/// Whether `a` and `b` are one view that takes the same occurrences.
fn same_occurrences(a: &Persistence, b: &Persistence) -> bool {
    a.id() == b.id() && (a.anchors(), a.span(), a.paint()) == (b.anchors(), b.span(), b.paint())
}

/// Whether `a` and `b` count the same occurrences of the same traces, whatever the window around
/// each.
fn alike(a: &Persistence, b: &Persistence) -> bool {
    a.traces() == b.traces()
        && (a.anchors(), a.span(), a.paint()) == (b.anchors(), b.span(), b.paint())
}

/// What a graph asks of its viewer's fold: the table; the grid to fold it into, or None to
/// read the table and its analog traces' whole ranges alone, which a grid's value ranges start
/// from; each trace's dash in the grid's pixels, empty for a solid one; and whether a decode
/// feeds it (`DecodedGraph`), without which a table that needs the decode refuses.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FoldAsk {
    pub table: Of,
    pub grid: Option<Grid>,
    pub dashes: Vec<Vec<f64>>,
    pub fed: bool,
}

/// Where a fold stands: each anchor's occurrences folded and its total where known, whether it is
/// complete, and why it waits, refuses or failed; and each analog trace's values over the window
/// so far (`Fold::values`).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct FoldState {
    pub folded: Vec<u64>,
    pub total: Vec<Option<u64>>,
    pub complete: bool,
    pub waiting: Option<String>,
    pub refused: Option<String>,
    pub error: Option<String>,
    /// Why the decode's walk failed, where it did: the fold goes on with what it found before.
    pub failed: Option<String>,
    pub values: Vec<Option<ValueRange>>,
}

/// A fold a decode is to feed: the feed it takes (`FoldSlot::feed`), and its span where the
/// sidecar gives it; None where `@<id>` names an alias of a decoded item, which the feed resolves.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FeedWant {
    pub feed: u64,
    pub span: Option<std::ops::Range<i64>>,
}

/// What a decode's feed says beside what it gives (present's `Feed`): why it refuses, why its walk
/// failed, and the decode's own words for what the fold waits for.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Fed {
    pub refused: Option<String>,
    pub failed: Option<String>,
    pub said: Option<String>,
    /// The first occurrences of the table's own anchor (`Feed::spans`).
    pub spans: Spans,
}

/// Where each lies, by its start and how long it lasts.
type Spans = Arc<[(i64, i64)]>;

#[cfg(feature = "decode")]
/// Where a decode posts what it feeds the folds of one feed, from its worker.
pub(crate) struct FoldPost {
    shared: Arc<Shared>,
    pub feed: u64,
}

#[cfg(feature = "decode")]
impl FoldPost {
    /// Hands the fold `given` and what the feed says, waking the query thread where either is
    /// new. False once the graph has asked for a fold this feed is no longer for.
    pub fn post(&self, given: Option<Given>, fed: &Fed) -> bool {
        let mut slot = self.shared.slot();
        let f = &mut slot.fold;
        if f.asked.is_none() || f.feed != self.feed {
            return false;
        }
        if given.is_none() && f.fed == *fed {
            return true;
        }
        f.fed = fed.clone();
        f.log.push((given.clone(), fed.clone()));
        f.inbox.push((given, fed.clone()));
        drop(slot);
        self.shared.wake.notify_all();
        true
    }
}

/// The counts on screen: a texture a trace of `table`, white at each pixel's shade, of the fold of
/// ask `generation` over `grid`; `folded` its anchors' occurrences together as it was uploaded.
#[derive(Clone)]
pub(crate) struct Image {
    pub generation: u64,
    pub table: Persistence,
    pub grid: Grid,
    pub textures: Vec<Option<TextureHandle>>,
    pub folded: u64,
    /// Each trace's shades as uploaded.
    #[cfg(test)]
    pub alphas: Vec<Vec<u8>>,
}

/// What a frame reads of the fold: the ask it is of, the table that ask names, its analog traces'
/// whole ranges once measured, by trace, and the finest of the recording's sources' ticks then,
/// which a reading's time is given to; the image shown and where the fold it is of stands.
/// The image stays the last fold's until the newest has folded as many occurrences or ends, or
/// folded any where it counts others.
#[derive(Clone, Default)]
pub(crate) struct Folding {
    pub generation: u64,
    pub table: Option<Persistence>,
    pub wholes: Option<Vec<Option<ValueRange>>>,
    pub step: Option<Ratio>,
    pub state: FoldState,
    pub image: Option<Image>,
    /// The ask whose fold `state` and `image` were last taken from.
    pub stood: u64,
    /// Where a decode feeds the fold, the fold the ask's table needs fed.
    pub feeds: Option<FeedWant>,
}

impl Folding {
    /// What `job` read as it started: the table its ask names, its traces' whole ranges and their
    /// step where they were read, and the feed it needs.
    fn starts(&mut self, job: &mut Job) {
        self.table = job.table.clone();
        self.feeds = job.feeds.clone();
        if let Some(wholes) = job.wholes.take() {
            self.wholes = Some(wholes);
            self.step = job.step;
        }
    }
}

/// The counts at the pixels asked, one after the other: at each, every trace's whose row holds it
/// (`Fold::at`), of the fold of ask `generation`, with each anchor's occurrences folded.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct At {
    pub generation: u64,
    pub counts: Vec<(usize, u32)>,
    pub folded: Vec<u64>,
}

/// The fold's part of the slot.
#[derive(Default)]
pub(crate) struct FoldSlot {
    /// The newest ask, by its generation; None while no graph asks.
    asked: Option<(u64, FoldAsk)>,
    generations: u64,
    /// The fold of an ask the query thread has started, out of the slot while a slice runs.
    job: Option<Job>,
    /// The feed the newest ask's fold takes: a new one for a new table, or a decode bound anew,
    /// and the same while only the grid changes, the walk's `Given`s being the grid's to fold.
    feed: u64,
    /// What the feed posted since its walk started, which a new fold of the same feed takes first.
    log: Vec<(Option<Given>, Fed)>,
    /// What a decode fed the newest ask's fold since its last slice, and what its feed said last.
    inbox: Vec<(Option<Given>, Fed)>,
    fed: Fed,
    /// A slice is running, and its fold's cancel.
    running: Option<Arc<AtomicBool>>,
    /// The graph shows a channel trimmed (`Viewer::trims`).
    pub(super) trimmed: bool,
    /// The recording's tables, read once a graph asks for one; None again once the recording is
    /// replaced. A shape job keeps them: a recording read moved keeps its sidecar.
    tables: Option<Arc<[Persistence]>>,
    shown: Arc<Folding>,
    /// The pixels of a column a frame asks the counts at, by its ask's number, and the answer to the
    /// last.
    at: Option<(u64, u32, Vec<u32>)>,
    ats: u64,
    answered: Option<(u64, At)>,
    #[cfg(test)]
    pub(super) counts: Counts,
    /// Every slice panics, for the tests.
    #[cfg(test)]
    panics: bool,
}

/// What a fold that panicked says, as a query that does says "the query stopped on a fault".
const FAULT: &str = "the fold stopped on a fault";

/// What the fold job did, for the tests.
#[cfg(test)]
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Counts {
    pub slices: u64,
    pub tables_read: u64,
    pub starts: u64,
    /// Folds let go for a newer ask, and slices of them cut short by their cancel.
    pub cancelled: u64,
    pub aborted: u64,
    pub uploads: u64,
    /// The slices run as each query's answer landed.
    pub landed_at: Vec<u64>,
}

/// A fold under way, or one that has ended, kept for its counts.
struct Job {
    generation: u64,
    ask: FoldAsk,
    /// Whether a channel was moved or trimmed when it started: it refused then.
    shaped: bool,
    table: Option<Persistence>,
    /// Its analog traces' whole ranges, by trace, and the finest source tick, until the slot
    /// takes them.
    wholes: Option<Vec<Option<ValueRange>>>,
    step: Option<Ratio>,
    fold: Option<Fold>,
    cancel: Arc<AtomicBool>,
    run: Run,
    /// A decode feeds it: waiting, it waits for the feed rather than ending.
    feeds: Option<FeedWant>,
    /// The decode's own words, as its feed last said them.
    said: Option<String>,
    state: FoldState,
    textures: Vec<Option<TextureHandle>>,
    uploaded: Vec<Vec<u8>>,
    last: Option<Instant>,
}

/// Whether a job's slices run.
#[derive(Clone, Copy, PartialEq)]
enum Run {
    /// A slice runs each time the query thread has no other job.
    Slicing,
    /// Waiting on the feed: no slice runs until it posts.
    Fed,
    /// A read failed: the fold starts again then.
    Unread(Instant),
    /// Complete, refused, failed for good, or waiting on what nothing gives: no slice runs.
    Ended,
}

impl FoldSlot {
    /// Cancels the slice running, if one is.
    pub(super) fn cancel(&self) {
        cancel(self.running.as_ref());
    }

    /// Whether the query thread has fold work: a new ask to start, or a slice of the one under way.
    pub(super) fn due(&self) -> bool {
        let Some((generation, _)) = &self.asked else {
            return false;
        };
        match &self.job {
            None => self.running.is_none(),
            Some(job) => {
                job.generation != *generation
                    || match job.run {
                        Run::Slicing => true,
                        Run::Fed => !self.inbox.is_empty(),
                        Run::Unread(due) => due <= Instant::now(),
                        Run::Ended => false,
                    }
            }
        }
    }

    /// How long until a fold whose read failed is due to start again; None where none is.
    pub(super) fn due_in(&self) -> Option<Duration> {
        match self.job.as_ref()?.run {
            Run::Unread(due) => Some(due.saturating_duration_since(Instant::now())),
            _ => None,
        }
    }

    /// The recording was put in place of the one the fold read: the tables go, and the fold starts
    /// again over the new one. The image goes with it, so no count of the old one shows.
    pub(super) fn replaced(&mut self) {
        self.tables = None;
        self.job = None;
        self.new_feed();
        self.shown = Arc::new(Folding {
            generation: self.shown.generation,
            ..Folding::default()
        });
    }

    /// The recording is read with moves now where `moved`, or `trimmed` changed: a fold that started
    /// otherwise starts again, refusing while either is, from a new feed. One whose slice is running
    /// is out of the slot, so its slice is cancelled, which lets it go.
    pub(super) fn shaped(&mut self, moved: bool) {
        let shaped = moved || self.trimmed;
        if self.running.is_some() || self.job.as_ref().is_some_and(|j| j.shaped != shaped) {
            self.cancel();
            self.job = None;
            self.new_feed();
        }
    }

    /// Asks `ask` under a new generation in place of the ask before, whose slice under way is
    /// cancelled. Where `carry`, the new fold takes the same feed, and all it has posted first;
    /// else the feed's posts go and a new feed starts. What a frame reads of the fold before stays
    /// where `keep`, until the new fold catches up. The new generation.
    fn ask(&mut self, ask: FoldAsk, keep: bool, carry: bool) -> u64 {
        self.cancel();
        match carry {
            true => self.inbox = self.log.clone(),
            false => self.new_feed(),
        }
        self.generations += 1;
        let generation = self.generations;
        let kept = match keep {
            true => Arc::unwrap_or_clone(std::mem::take(&mut self.shown)),
            false => Folding::default(),
        };
        self.shown = Arc::new(Folding { generation, ..kept });
        self.asked = Some((generation, ask));
        generation
    }

    /// Whether the fold asked for takes the occurrences that one of `table` does.
    #[cfg(feature = "decode")]
    fn is_of(&self, table: &Persistence) -> bool {
        let asked = self.asked.as_ref().map(|(_, ask)| &ask.table);
        matches!(asked, Some(Of::Given(asked, _)) if same_occurrences(asked, table))
    }

    /// Starts a new feed: what the one before posted goes, and so do its posts from now on.
    fn new_feed(&mut self) {
        self.feed += 1;
        (self.log, self.inbox, self.fed) = (Vec::new(), Vec::new(), Fed::default());
    }
}

impl Viewer {
    /// Asks for `ask`'s fold in place of the one asked before, or with None for none, which drops
    /// the fold and its image. The same ask again changes nothing. A new grid keeps the table,
    /// the whole ranges and the image until the new fold catches up, and the decode's feed with
    /// what it has fed; so does a given table that changed, but for a feed of other occurrences; a
    /// table of another id drops them. The ask's generation, which `Folding::generation` takes at
    /// once.
    pub(crate) fn fold(&self, ask: Option<FoldAsk>) -> u64 {
        let mut slot = self.shared.slot();
        let f = &mut slot.fold;
        if f.asked.as_ref().map(|(_, a)| a) == ask.as_ref() {
            return f.asked.as_ref().map_or(0, |(g, _)| *g);
        }
        let Some(ask) = ask else {
            f.cancel();
            f.new_feed();
            (f.asked, f.job) = (None, None);
            f.shown = Arc::default();
            return 0;
        };
        let before = f.asked.as_ref().map(|(_, a)| a);
        let same = before.is_some_and(|a| a.table.id() == ask.table.id());
        let carry = before.is_some_and(|a| a.table.feeds(&ask.table) && a.fed == ask.fed);
        let generation = f.ask(ask, same, carry);
        drop(slot);
        self.shared.wake.notify_all();
        generation
    }

    #[cfg(feature = "decode")]
    /// Asks the fold of feed `feed` again from its start under a new generation and a new feed,
    /// keeping its image until the new one catches up: for a decode bound anew, whose walk the old
    /// one fed from (Q6). Nothing where the graph has asked for a fold of another feed since.
    pub(crate) fn refold(&self, feed: u64) {
        let mut slot = self.shared.slot();
        let f = &mut slot.fold;
        let Some((_, ask)) = f.asked.clone().filter(|_| f.feed == feed) else {
            return;
        };
        f.ask(ask, true, false);
        Arc::make_mut(&mut f.shown).feeds = None;
        drop(slot);
        self.shared.wake.notify_all();
    }

    #[cfg(feature = "decode")]
    /// Where a decode posts what it feeds the folds of feed `feed`.
    pub(crate) fn fold_post(&self, feed: u64) -> FoldPost {
        FoldPost {
            shared: Arc::clone(&self.shared),
            feed,
        }
    }

    /// What a frame draws of the fold.
    pub(crate) fn fold_shown(&self) -> Arc<Folding> {
        Arc::clone(&self.shared.slot().fold.shown)
    }

    /// The first occurrences a decode fed the fold asked for, where that is of `table`, and whether
    /// it has fed them all.
    #[cfg(feature = "decode")]
    pub(crate) fn fold_spans(&self, table: &Persistence) -> Option<(Spans, bool)> {
        let slot = self.shared.slot();
        let f = &slot.fold;
        let done = |(given, _): &(Option<Given>, Fed)| given.as_ref().is_some_and(|g| g.done);
        f.is_of(table)
            .then(|| (Arc::clone(&f.fed.spans), f.log.iter().any(done)))
    }

    /// Gives `take` the start of each occurrence of the table's own anchor that a decode has fed the
    /// fold asked for, where that is of `table`: those it hasn't given before, by `read`, the feed
    /// and how many of its posts were read.
    #[cfg(feature = "decode")]
    pub(crate) fn fold_fed(
        &self,
        table: &Persistence,
        read: &mut (u64, usize),
        take: &mut dyn FnMut(i64),
    ) {
        let slot = self.shared.slot();
        let f = &slot.fold;
        if !f.is_of(table) {
            return;
        }
        let from = if read.0 == f.feed { read.1 } else { 0 };
        *read = (f.feed, f.log.len());
        let given = f.log[from..].iter().filter_map(|(given, _)| given.as_ref());
        for (_, starts) in given.flat_map(|g| &g.occurrences).filter(|(a, _)| *a == 0) {
            starts.iter().copied().for_each(&mut *take);
        }
    }

    /// What a frame draws of the fold, as a value of its own.
    #[cfg(test)]
    pub(crate) fn folding(&self) -> Folding {
        Folding::clone(&self.fold_shown())
    }

    /// Asks the counts at the device pixels `ys` of column `x` of the fold's grid: `folded_since`
    /// gives them from the number this returns, at once where no slice runs, else once it ends.
    pub(crate) fn fold_at(&self, x: u32, ys: &[u32]) -> u64 {
        let mut slot = self.shared.slot();
        let f = &mut slot.fold;
        f.ats += 1;
        let ask = f.ats;
        match &f.job {
            Some(job) => f.answered = Some((ask, job.at(x, ys))),
            None => f.at = Some((ask, x, ys.to_vec())),
        }
        ask
    }

    /// The counts `fold_at`'s ask `ask` asked, once answered.
    #[cfg(test)]
    pub(crate) fn folded_at(&self, ask: u64) -> Option<At> {
        let slot = self.shared.slot();
        (slot.fold.answered.as_ref()).and_then(|(a, at)| (*a == ask).then(|| at.clone()))
    }

    /// The counts the latest of `fold_at`'s asks from `ask` on asked, once one is answered.
    pub(crate) fn folded_since(&self, ask: u64) -> Option<At> {
        let slot = self.shared.slot();
        (slot.fold.answered.as_ref()).and_then(|(a, at)| (*a >= ask).then(|| at.clone()))
    }

    /// What the fold job did so far.
    #[cfg(test)]
    pub(crate) fn fold_counts(&self) -> Counts {
        self.shared.slot().fold.counts.clone()
    }

    /// Has every slice of the fold panic from now on.
    #[cfg(test)]
    pub(crate) fn panic_fold_slices(&self) {
        self.shared.slot().fold.panics = true;
    }
}

impl Job {
    fn new(generation: u64, ask: FoldAsk, shaped: bool, cancel: Arc<AtomicBool>) -> Self {
        Self {
            generation,
            ask,
            shaped,
            table: None,
            wholes: None,
            step: None,
            fold: None,
            cancel,
            run: Run::Ended,
            feeds: None,
            said: None,
            state: FoldState::default(),
            textures: Vec::new(),
            uploaded: Vec::new(),
            last: None,
        }
    }

    /// Ends it as `why` says, or where a read failed, until it starts again as long after as the
    /// plot asks a failed query again.
    fn fail(&mut self, why: &Error) {
        self.state.error = Some(why.to_string());
        self.run = match why {
            why if passes(why) => Run::Unread(Instant::now() + Duration::from_secs_f64(RETRY)),
            _ => Run::Ended,
        };
    }

    fn at(&self, x: u32, ys: &[u32]) -> At {
        let fold = self.fold.iter();
        At {
            generation: self.generation,
            counts: fold
                .flat_map(|f| ys.iter().flat_map(|&y| f.at(x, y)))
                .collect(),
            folded: self.state.folded.clone(),
        }
    }

    /// Takes where its fold stands into its state.
    fn stand(&mut self) {
        let (Some(fold), Some(table)) = (&self.fold, &self.table) else {
            return;
        };
        let anchors = 0..table.anchors().len();
        self.state.folded = anchors.clone().map(|a| fold.folded(a)).collect();
        self.state.total = anchors.map(|a| fold.total(a)).collect();
        self.state.complete = fold.complete();
        self.state.values = (0..table.traces().len()).map(|k| fold.values(k)).collect();
    }
}

/// Starts the fold of the newest ask where none of it has started or a read of it failed, else runs
/// a slice of the one under way: the job out of the slot and its work done with the slot let go,
/// then put back unless a newer ask came meanwhile. A shown image takes a new fold's counts once
/// that fold has folded as many occurrences as it shows, or has ended.
pub(super) fn fold_job<'s>(
    shared: &'s Shared,
    mut slot: MutexGuard<'s, Slot>,
) -> MutexGuard<'s, Slot> {
    let Some((mut generation, ask)) = slot.fold.asked.clone() else {
        return slot;
    };
    let mut job = slot.fold.job.take();
    if let Some(j) = job.take_if(|j| j.generation == generation && matches!(j.run, Run::Unread(_)))
    {
        // The step that failed may have counted part of an occurrence, so none of it is kept. One
        // that failed before it asked for its feed has let that go: it takes a new one.
        generation = slot.fold.ask(ask.clone(), true, j.feeds.is_some());
    }
    // A job of an ask before the newest is let go.
    let stale = job.as_ref().is_some_and(|j| j.generation != generation);
    let job = job.filter(|_| !stale);
    let started = job.is_none();
    let gives = match started {
        true => Vec::new(),
        false => std::mem::take(&mut slot.fold.inbox),
    };
    let shaped = !slot.moves.is_empty() || slot.fold.trimmed;
    let (tables, feed) = (slot.fold.tables.clone(), slot.fold.feed);
    let notes = slot.noted();
    let cancel = job.as_ref().map_or_else(
        || Arc::new(AtomicBool::new(false)),
        |j| Arc::clone(&j.cancel),
    );
    slot.fold.running = Some(Arc::clone(&cancel));
    #[cfg(test)]
    let panics = slot.fold.panics;
    #[cfg(not(test))]
    let panics = false;
    let faulted = Job::new(generation, ask.clone(), shaped, Arc::clone(&cancel));
    drop(slot);
    let worked = {
        let _span = tracing::debug_span!("fold job", generation).entered();
        let recording = shared.read();
        catch_unwind(AssertUnwindSafe(|| match job {
            Some(mut job) => {
                assert!(!panics, "a test's slice panics");
                let aborted = slice(&recording, &mut job, gives);
                (job, None, aborted)
            }
            None => {
                let recording = (&*recording, notes.as_deref());
                let (job, read) = start(recording, tables, shaped, (generation, feed), ask, cancel);
                (job, read, false)
            }
        }))
    };
    slot = shared.slot();
    slot.fold.running = None;
    // A fold that panicked ends, saying so, and starts again only for a new ask.
    let (mut job, read, aborted) = worked.unwrap_or_else(|_| {
        let mut job = faulted;
        job.state.error = Some(FAULT.into());
        (job, None, false)
    });
    #[cfg(test)]
    {
        let c = &mut slot.fold.counts;
        (c.starts, c.slices) = (
            c.starts + u64::from(started),
            c.slices + u64::from(!started),
        );
        c.tables_read += u64::from(read.is_some());
        c.aborted += u64::from(aborted);
        c.cancelled += u64::from(stale);
    }
    #[cfg(not(test))]
    let _ = (stale, aborted);
    if let Some(tables) = read {
        slot.fold.tables = Some(tables);
    }
    let newest = slot.fold.asked.as_ref().map(|(g, _)| *g);
    if job.cancel.load(Ordering::Relaxed) || newest != Some(job.generation) {
        #[cfg(test)]
        {
            slot.fold.counts.cancelled += 1;
        }
        return slot;
    }
    let f = &mut slot.fold;
    if started {
        Arc::make_mut(&mut f.shown).starts(&mut job);
    }
    publish(&shared.ctx, f, &mut job);
    if let Some((ask, x, ys)) = f.at.take() {
        f.answered = Some((ask, job.at(x, &ys)));
    }
    f.job = Some(job);
    drop(slot);
    shared.ctx.request_repaint();
    shared.slot()
}

/// `job`'s state and its counts to the slot's `shown`, where the image shown is its own or none,
/// or it has caught that image up, or it has ended; the counts uploaded at most every
/// `UPLOAD_EVERY`, and whenever it ends. A job with no fold, refused or failed, takes the image
/// away, so no fold's counts draw under its words. One whose read failed takes away nothing that
/// folded more, and why the last failed is said until a fold gets past where it did. One asked
/// without a grid leaves the image there is.
fn publish(ctx: &egui::Context, f: &mut FoldSlot, job: &mut Job) {
    let alone = job.ask.grid.is_none() && job.state == FoldState::default();
    if alone && f.shown.image.is_some() {
        return;
    }
    let folded: u64 = job.state.folded.iter().sum();
    let other = |i: &Image| job.table.as_ref().is_some_and(|t| !alike(&i.table, t));
    let other = f.shown.image.as_ref().is_some_and(other);
    let catches = match &f.shown.image {
        None => true,
        Some(_) if other => folded > 0,
        Some(image) => image.generation == job.generation || folded >= image.folded,
    };
    let before = match other {
        true => 0,
        false => f.shown.state.folded.iter().sum(),
    };
    match job.run {
        Run::Unread(_) if folded < before => {
            Arc::make_mut(&mut f.shown).state.error = job.state.error.clone();
            return;
        }
        Run::Slicing if folded <= before && f.shown.state.error.is_some() => return,
        _ => {}
    }
    let ended = matches!(job.run, Run::Unread(_) | Run::Ended);
    if !(catches || ended) {
        return;
    }
    let due = ended || job.last.is_none_or(|t| t.elapsed() >= UPLOAD_EVERY);
    if !due {
        return;
    }
    let shown = Arc::make_mut(&mut f.shown);
    (shown.state, shown.stood) = (job.state.clone(), job.generation);
    shown.image = upload(ctx, job);
    #[cfg(test)]
    {
        let image = f.shown.image.as_ref();
        f.counts.uploads += image.map_or(0, |i| i.textures.iter().flatten().count() as u64);
    }
}

/// Each trace's counts shaded (`persistence::shades`) into its texture, the rows that changed
/// since the last upload alone; None without a fold.
fn upload(ctx: &egui::Context, job: &mut Job) -> Option<Image> {
    let (fold, table, grid) = (
        job.fold.as_ref()?,
        job.table.as_ref()?,
        job.ask.grid.as_ref()?,
    );
    let columns = grid.columns as usize;
    let traces = table.traces();
    job.textures.resize(traces.len(), None);
    job.uploaded.resize(traces.len(), Vec::new());
    let mut alpha = Vec::new();
    for (k, t) in traces.iter().enumerate() {
        // A trace's counts cover its row of the grid.
        let counts = fold.counts(k);
        let height = counts.len().checked_div(columns).unwrap_or(0);
        if height == 0 {
            continue;
        }
        let dash = job.ask.dashes.get(k).map_or(&[][..], Vec::as_slice);
        shades(counts, fold.folded(t.anchor()), columns, dash, &mut alpha);
        let old = &job.uploaded[k];
        let image = |from: usize, to: usize| {
            let pixels = alpha[from * columns..to * columns]
                .iter()
                .map(|&a| Color32::from_white_alpha(a))
                .collect();
            ColorImage::new([columns, to - from], pixels)
        };
        match &mut job.textures[k] {
            Some(tex) if old.len() == alpha.len() => {
                let row = |y: usize| y * columns..(y + 1) * columns;
                let mut changed = (0..height).filter(|&y| alpha[row(y)] != old[row(y)]);
                let first = changed.next();
                if let (Some(a), Some(b)) = (first, changed.next_back().or(first)) {
                    tex.set_partial([0, a], image(a, b + 1), TextureOptions::NEAREST);
                }
            }
            texture => {
                let name = format!("tickwave fold {} trace {k}", job.generation);
                *texture = Some(ctx.load_texture(name, image(0, height), TextureOptions::NEAREST));
            }
        }
        std::mem::swap(&mut job.uploaded[k], &mut alpha);
    }
    job.last = Some(Instant::now());
    Some(Image {
        generation: job.generation,
        table: table.clone(),
        grid: grid.clone(),
        textures: job.textures.clone(),
        folded: job.state.folded.iter().sum(),
        #[cfg(test)]
        alphas: job.uploaded.clone(),
    })
}

/// A slice of `job`'s fold: what its decode fed it since the last, `gives`, given, then one step
/// of at most `SLICE` occurrences and about `STEP_PIXELS` pixels. Whether its cancel cut it short.
fn slice(rec: &Recording, job: &mut Job, gives: Vec<(Option<Given>, Fed)>) -> bool {
    let Some(fold) = job.fold.as_mut() else {
        job.run = Run::Ended;
        return false;
    };
    for (given, fed) in gives {
        if let Some(given) = given {
            fold.give(given);
        }
        if let Some(why) = fed.refused {
            // As a refusal at the start: no fold's counts draw under its words.
            (job.state.refused, job.fold, job.run) = (Some(why), None, Run::Ended);
            return false;
        }
        (job.state.failed, job.said) = (fed.failed, fed.said);
    }
    job.run = Run::Slicing;
    job.state.waiting = None;
    let budget = Budget::occurrences(SLICE).pixels(STEP_PIXELS);
    match fold.step(rec, budget, &job.cancel) {
        Ok(Progress::Complete) => job.run = Run::Ended,
        Ok(Progress::Waiting) => {
            job.state.waiting = waiting_words(&fold.needs(), job.said.as_deref());
            // A fed fold waits for its feed; nothing else gives one anything, so it stops.
            job.run = match job.feeds.is_some() {
                true => Run::Fed,
                false => Run::Ended,
            };
        }
        Ok(_) => {}
        Err(Error::Cancelled) => return true,
        Err(e) => job.fail(&e),
    }
    job.stand();
    false
}

/// The job of ask `generation`, of feed `feed`: its table read, from `tables` where they were read
/// before, else from `rec`, which it returns; its analog traces' whole ranges measured; and, with
/// a grid, its fold made and given the sidecar's part and that of `notes`, or why it refuses.
fn start(
    (rec, notes): (&Recording, Option<&Recording>),
    tables: Option<Arc<[Persistence]>>,
    shaped: bool,
    (generation, feed): (u64, u64),
    ask: FoldAsk,
    cancel: Arc<AtomicBool>,
) -> (Job, Option<Arc<[Persistence]>>) {
    let mut job = Job::new(generation, ask, shaped, cancel);
    let (tables, read) = match tables {
        Some(t) => (t, None),
        None => match rec.persistences() {
            Ok(t) => {
                let t: Arc<[Persistence]> = t.into();
                (Arc::clone(&t), Some(t))
            }
            Err(e) => {
                job.fail(&e);
                return (job, None);
            }
        },
    };
    let Some(table) = job.ask.table.table(&tables) else {
        let id = job.ask.table.id();
        job.state.refused = Some(format!("the sidecar has no [[persistence]] table {id:?}"));
        return (job, read);
    };
    let wholes = (table.traces().iter()).map(|t| whole(rec, t.channel(), &job.cancel));
    match wholes.collect() {
        Ok(wholes) => job.wholes = Some(wholes),
        Err(e) => {
            job.table = Some(table);
            job.fail(&e);
            return (job, read);
        }
    }
    // As the web's `readingStep` over no channels: the finest of the sources' ticks.
    job.step = (0..rec.channels().len())
        .map(|c| rec.mapping(c).map_or(Ratio::ONE, |m| m.m()))
        .reduce(|a, b| if b.less_than(a) { b } else { a });
    job.table = Some(table.clone());
    if shaped {
        job.state.refused = Some(of(SHAPED).into());
        return (job, read);
    }
    let decodes = match table.decodes(rec) {
        Ok(decodes) => decodes,
        Err(e) => {
            job.fail(&e);
            return (job, read);
        }
    };
    if decodes && !job.ask.fed {
        job.state.refused = Some(of(NO_DECODE).into());
        return (job, read);
    }
    let span = match span_of(rec, &table) {
        Ok(span) => span,
        Err(e) => {
            job.fail(&e);
            return (job, read);
        }
    };
    let feeds = decodes.then(|| FeedWant {
        feed,
        span: span.clone(),
    });
    let Some(grid) = job.ask.grid.clone() else {
        // What the feed finds says what window to open on.
        job.feeds = feeds;
        return (job, read);
    };
    let mut fold = match Fold::new(&table, grid) {
        Ok(fold) => fold,
        Err(e) => {
            job.state.refused = Some(e.to_string());
            return (job, read);
        }
    };
    match given_of(rec, notes, &table, span.clone().unwrap_or(0..rec.length())) {
        Ok(mut given) => {
            if span.is_none() {
                given.span = None;
            }
            // Where the feed walks the decode, it gives the rest and says when it's done, as
            // render's and decode-wasm's do.
            let decoded = (table.anchors().iter()).any(|a| matches!(a, Anchor::Decoded { .. }));
            if decodes && (decoded || table.paint().is_some()) {
                (given.done, given.through) = (false, i64::MIN);
            }
            fold.give(given);
        }
        Err(e) => {
            job.fail(&e);
            return (job, read);
        }
    }
    job.feeds = feeds;
    job.fold = Some(fold);
    job.run = Run::Slicing;
    job.stand();
    (job, read)
}

/// What `table` takes its occurrences from: None for an id that names no annotation, an alias's,
/// which only the feed resolves.
fn span_of(rec: &Recording, table: &Persistence) -> Result<Option<std::ops::Range<i64>>, Error> {
    match table.span() {
        Some(SpanOf::Ticks { start, end }) => Ok(Some(*start..*end)),
        Some(SpanOf::Annotation { id }) => named_span(rec, id),
        _ => Ok(Some(0..rec.length())),
    }
}

/// What the annotations of `rec`, and of `notes` where it was given any, give the fold of `table`
/// over `span`.
fn given_of(
    rec: &Recording,
    notes: Option<&Recording>,
    table: &Persistence,
    span: std::ops::Range<i64>,
) -> Result<Given, Error> {
    let mut given = annotation_given(rec, table, span.clone())?;
    if let Some(notes) = notes {
        for (anchor, theirs) in annotation_given(notes, table, span)?.occurrences {
            match given.occurrences.iter_mut().find(|(a, _)| *a == anchor) {
                Some((_, own)) => {
                    own.extend(theirs);
                    own.sort_unstable();
                }
                None => given.occurrences.push((anchor, theirs)),
            }
        }
    }
    Ok(given)
}

/// Analog or derived channel `c`'s least and greatest value over the recording; None for one of
/// another kind, or one with no value or none that decodes. Err where a read failed.
pub(crate) fn whole(
    rec: &Recording,
    c: usize,
    cancel: &AtomicBool,
) -> Result<Option<ValueRange>, Error> {
    let kind = rec.channels().get(c).map(|ch| &ch.kind);
    if !matches!(
        kind,
        Some(ChannelKind::Analog | ChannelKind::Derived { .. })
    ) {
        return Ok(None);
    }
    let over = Oversample::By(NonZeroU32::MIN);
    let columns = match rec.render_columns(c, 0..rec.length(), 1, over, cancel, &|_, _| {}) {
        Ok(Drawn::Analog { columns, .. }) => columns,
        Err(e @ Error::Io(_)) => return Err(e),
        _ => return Ok(None),
    };
    Ok(finite_range(&columns))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use escapement_tickwave_format::decode::Footer;
    use escapement_tickwave_format::header::{
        AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
    };
    use escapement_tickwave_format::model::Ratio;
    use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
    use escapement_tickwave_view::persistence::{Grid, NO_DECODE, RowGrid, SHAPED};
    use escapement_tickwave_view::scale::ValueRange;
    use escapement_tickwave_view::{MarkerQuery, Recording};

    #[cfg(feature = "decode")]
    use super::Fed;
    use super::{FoldAsk, Of, Viewer};
    use crate::Window;
    use crate::tests::{Gate, Opens, gated};
    use crate::viewer::{RETRY, Request};

    /// C, D, digital; A, analog. 1 ns a tick.
    const C: usize = 0;

    /// C rising every 10 ns from 10 ns, `rises` times, and falling 5 ns after each; D rising at
    /// 1 ns and high from then on; A's three samples, -1.5, 2 and 0.5, every 10 ns from 0. The
    /// recording ends 10 ns after the last rise.
    fn written(rises: i64) -> Vec<u8> {
        let timebase = Ratio::integer(1_000_000_000).unwrap();
        let digital = |n: &str| DeclaredChannel::new(n.into(), DeclaredKind::digital(false));
        let analog =
            DeclaredKind::analog("V".into(), Ratio::integer(10).unwrap(), AnalogCoding::F32);
        let channels = vec![
            digital("C"),
            digital("D"),
            DeclaredChannel::new("A".into(), analog),
        ];
        let source = SourceHeader::new(SourceFormat::Other("test".into()), timebase);
        let d = Declaration::new(timebase, channels, vec![source]);
        let mut w = Writer::new(d, WriteOptions::default()).unwrap();
        w.run(2, 0, 0).unwrap();
        for v in [-1.5f32, 2.0, 0.5] {
            w.sample(2, v).unwrap();
        }
        w.edge(1, 1).unwrap();
        for k in 1..=rises {
            w.edge(C, 10 * k).unwrap();
            w.edge(C, 10 * k + 5).unwrap();
        }
        let length = 10 * rises + 10;
        let mut file = w.take_output();
        file.extend(
            w.finish(length, &[length, length], Finish::default())
                .unwrap()
                .tail,
        );
        file
    }

    /// The sidecar of `file` with `d`, D folded around C's rises over `around`, and `a`, A alone.
    fn sidecar(file: &[u8], around: &str) -> String {
        let id = Footer::parse_file(file).unwrap().header.content_id;
        format!(
            "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n\
             [[persistence]]\nid = \"d\"\nanchor = \"C:rise\"\naround = \"{around}\"\n\
             traces = [{{ channel = \"D\" }}]\n\n\
             [[persistence]]\nid = \"a\"\nanchor = \"C:rise\"\naround = \"-2ns..6ns\"\n\
             traces = [{{ channel = \"A\" }}]\n"
        )
    }

    /// A viewer of `rises` of C with the sidecar, its reads through `gate`, keeping none where
    /// `keep` is false.
    fn opened(ctx: &egui::Context, rises: i64, gate: &Arc<Gate>, keep: bool) -> Viewer {
        let file = written(rises);
        let hand = sidecar(&file, "-2ns..6ns");
        let viewer = gated(ctx, file, gate, keep);
        viewer.annotate(Some((&hand, &[]))).unwrap();
        viewer
    }

    /// `d` over its window in `columns` columns, its row 3 pixels high.
    fn ask(columns: u32) -> FoldAsk {
        let grid = Grid::new(-2..6, columns, vec![RowGrid::new(0, 3, vec![])]);
        FoldAsk {
            table: Of::Sidecar("d".into()),
            grid: Some(grid),
            dashes: vec![vec![]],
            fed: false,
        }
    }

    /// Waits until the query thread has nothing to run, the fold's work among it.
    fn settle(viewer: &Viewer) {
        for _ in 0..100_000 {
            if viewer.idle() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_micros(200));
        }
        panic!("the query thread never went idle");
    }

    /// Waits until `done` holds of the viewer.
    fn until(viewer: &Viewer, done: impl Fn(&Viewer) -> bool) {
        for _ in 0..100_000 {
            if done(viewer) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_micros(200));
        }
        panic!("it never happened");
    }

    /// Asks `ask(8)` of a viewer that keeps no reads, and holds the fold at the first read of the
    /// slice after its first `slices`. That slice has more to read: a cancel raised during a
    /// slice's last read comes too late to cut it short. The ask's generation.
    fn held_after(viewer: &Viewer, gate: &Gate, slices: u64) -> u64 {
        gate.close();
        let generation = viewer.fold(Some(ask(8)));
        let held = |_: &Viewer| gate.left() == Some(0) && gate.holding() == 1;
        until(viewer, held);
        while viewer.fold_counts().slices < slices {
            gate.pass(1);
            until(viewer, held);
        }
        generation
    }

    /// D is high over every window, so each of the 40 occurrences marks the high rail, the top
    /// pixel row, in all 8 columns: 40 of 40 is the darkest shade, 255, and the rows under it are
    /// empty. The counts at a pixel say the same.
    #[test]
    fn a_fold_runs_to_its_end_and_its_texture_takes_its_counts() {
        let ctx = egui::Context::default();
        let gate = Arc::new(Gate::default());
        let viewer = opened(&ctx, 40, &gate, true);
        let generation = viewer.fold(Some(ask(8)));
        settle(&viewer);
        let f = viewer.folding();
        assert_eq!(f.generation, generation);
        assert_eq!(f.table.as_ref().map(|t| t.id()), Some("d"));
        let s = &f.state;
        assert_eq!(
            (s.folded.as_slice(), s.total.as_slice()),
            (&[40][..], &[Some(40)][..])
        );
        assert!(s.complete && s.refused.is_none() && s.error.is_none());
        let image = f.image.expect("an image");
        assert_eq!((image.generation, image.folded), (generation, 40));
        assert_eq!(image.grid.columns, 8);
        let texture = image.textures[0].as_ref().expect("a texture");
        assert_eq!(texture.size(), [8, 3]);
        let mut rails = vec![255; 8];
        rails.extend([0; 16]);
        assert_eq!(image.alphas[0], rails);
        let top = viewer.fold_at(3, &[0]);
        let at = viewer.folded_at(top).expect("answered at once");
        assert_eq!((at.counts, at.folded), (vec![(0, 40)], vec![40]));
        let low = viewer.fold_at(3, &[2]);
        assert_eq!(viewer.folded_at(low).unwrap().counts, [(0, 0)]);
        // Asking none drops the fold and what it showed.
        assert_eq!(viewer.fold(None), 0);
        let f = viewer.folding();
        assert!(f.image.is_none() && f.table.is_none() && f.state.folded.is_empty());
    }

    /// Asked with no grid, a table's analog trace's whole range is measured, and nothing folds.
    #[test]
    fn a_table_asked_with_no_grid_gives_its_whole_ranges_alone() {
        let ctx = egui::Context::default();
        let gate = Arc::new(Gate::default());
        let viewer = opened(&ctx, 40, &gate, true);
        viewer.fold(Some(FoldAsk {
            table: Of::Sidecar("a".into()),
            grid: None,
            dashes: vec![vec![]],
            fed: false,
        }));
        settle(&viewer);
        let f = viewer.folding();
        assert_eq!(f.wholes, Some(vec![Some(ValueRange { lo: -1.5, hi: 2.0 })]));
        assert!(f.image.is_none() && f.state.folded.is_empty());
        assert_eq!(viewer.fold_counts().slices, 0);
    }

    /// A table the sidecar lacks refuses in the web's words; one that needs the decoders, which
    /// the job has none of, refuses as the web's view does where its decode didn't bind.
    #[test]
    fn a_table_missing_or_needing_the_decoders_refuses() {
        let ctx = egui::Context::default();
        let gate = Arc::new(Gate::default());
        let file = written(40);
        let viewer = gated(&ctx, file.clone(), &gate, true);
        let decoded = sidecar(&file, "-2ns..6ns")
            + "\n[[decode]]\nid = \"wire\"\ndecoder = \"swd\"\nversion = 1\n\
               inputs = { SWCLK = \"C\", SWDIO = \"D\" }\n\n\
               [[persistence]]\nid = \"t\"\nanchor = \"wire/transfer\"\naround = \"-2ns..6ns\"\n\
               traces = [{ channel = \"D\" }]\n";
        viewer.annotate(Some((&decoded, &[]))).unwrap();
        let refused = |table: &str| {
            let mut a = ask(8);
            a.table = Of::Sidecar(table.into());
            viewer.fold(Some(a));
            settle(&viewer);
            viewer.folding().state.refused
        };
        let missing = "the sidecar has no [[persistence]] table \"nothing\"";
        assert_eq!(refused("nothing").as_deref(), Some(missing));
        assert_eq!(refused("t").as_deref(), Some(NO_DECODE.english()));
        assert_eq!(refused("d"), None);
    }

    /// The alpha of texture `id` as the deltas egui hands its painter build it, from its first
    /// whole image on; and how many of those deltas were partial.
    fn painted(ctx: &egui::Context, id: egui::TextureId) -> (Vec<u8>, usize) {
        let mut delta = ctx.tex_manager().write().take_delta();
        let (mut out, mut width, mut partials) = (Vec::new(), 0, 0);
        for d in delta.set.get(&id).into_iter().flatten() {
            let egui::ImageData::Color(image) = &d.image;
            let [w, h] = image.size;
            match d.pos {
                None => {
                    width = w;
                    out = image.pixels.iter().map(|p| p.a()).collect();
                }
                Some([x, y]) => {
                    partials += 1;
                    for j in 0..h {
                        for i in 0..w {
                            out[(y + j) * width + x + i] = image.pixels[j * w + i].a();
                        }
                    }
                }
            }
        }
        delta.clear();
        (out, partials)
    }

    /// A request for C over the whole recording.
    fn request(rises: i64) -> Request {
        Request {
            window: Window::At(0..10 * rises + 10),
            now: None,
            columns: 16,
            channels: vec![C],
            flags: Vec::new(),
            strip: None,
            fallbacks: Vec::new(),
            measures_window: true,
            stretch: None,
            markers: MarkerQuery::default(),
        }
    }

    /// A fold of 100,000 occurrences, no read kept, runs a slice at a time:
    /// a query asked while a slice runs lands as that slice ends, before the next, and long
    /// before the fold ends. Its texture is uploaded once whole and then by the rows that
    /// changed, and what egui hands its painter ends as the counts' shades: the high rail, D
    /// being high over every window, at 255, the rows under it empty.
    #[test]
    fn a_query_asked_while_a_fold_runs_lands_after_the_slice_under_way() {
        let ctx = egui::Context::default();
        let gate = Arc::new(Gate::default());
        let _opens = Opens(Arc::clone(&gate));
        let viewer = opened(&ctx, 100_000, &gate, false);
        held_after(&viewer, &gate, 2);
        let asked = viewer.fold_counts().slices;
        viewer.request(request(100_000));
        gate.open();
        let texture =
            |v: &Viewer| (v.folding().image).and_then(|i| i.textures[0].as_ref().map(|t| t.id()));
        let first = texture(&viewer).expect("a texture after two slices");
        settle(&viewer);
        assert_eq!(texture(&viewer), Some(first), "the same texture, updated");
        let (shown, partials) = painted(&ctx, first);
        let mut rails = vec![255; 8];
        rails.extend([0; 16]);
        assert_eq!(shown, rails);
        assert!(partials >= 1, "{partials}");
        let counts = viewer.fold_counts();
        assert_eq!(counts.landed_at.len(), 1, "{counts:?}");
        assert_eq!(
            counts.landed_at[0],
            asked + 1,
            "{counts:?} asked at {asked}"
        );
        assert!(counts.slices > counts.landed_at[0] + 1, "{counts:?}");
        assert!(viewer.folding().state.complete);
    }

    /// A new ask while a slice of the fold before it waits on a read: the slice is cut short
    /// once the read returns, that fold is let go, and the new one runs to its end in its place.
    #[test]
    fn a_new_ask_cancels_the_fold_under_way() {
        let ctx = egui::Context::default();
        let gate = Arc::new(Gate::default());
        let _opens = Opens(Arc::clone(&gate));
        let viewer = opened(&ctx, 100_000, &gate, false);
        let first = held_after(&viewer, &gate, 1);
        let second = viewer.fold(Some(ask(4)));
        assert!(second > first);
        gate.open();
        settle(&viewer);
        let counts = viewer.fold_counts();
        assert_eq!((counts.aborted, counts.cancelled), (1, 1), "{counts:?}");
        let f = viewer.folding();
        let image = f.image.expect("the new fold's image");
        assert_eq!((image.generation, image.grid.columns), (second, 4));
        assert!(f.state.complete);
        assert_eq!(f.state.folded, [100_000]);
    }

    /// The tables are read once, as the first ask comes; a shape job keeps them, and a fold that
    /// started unmoved starts again and refuses, in the web's words, while a channel is moved, and
    /// folds once none is. A new sidecar puts a new recording in place: its tables are read
    /// again, and the fold starts over with them.
    #[test]
    fn the_tables_go_with_a_replaced_recording_and_stay_with_a_moved_one() {
        let ctx = egui::Context::default();
        let gate = Arc::new(Gate::default());
        let file = written(40);
        let viewer = gated(&ctx, file.clone(), &gate, true);
        viewer
            .annotate(Some((&sidecar(&file, "-2ns..6ns"), &[])))
            .unwrap();
        viewer.fold(Some(ask(8)));
        settle(&viewer);
        assert_eq!(viewer.fold_counts().tables_read, 1);
        assert!(viewer.folding().state.complete);

        assert!(viewer.folding().image.is_some());
        viewer.shape(vec![(1, 3)]);
        until(&viewer, |v| v.folding().state.refused.is_some());
        settle(&viewer);
        let f = viewer.folding();
        assert_eq!(f.state.refused.as_deref(), Some(SHAPED.english()));
        assert!(f.image.is_none(), "no fold's counts under the refusal");
        assert_eq!(
            viewer.fold_counts().tables_read,
            1,
            "a shape job keeps the tables"
        );
        viewer.shape(vec![]);
        until(&viewer, |v| v.folding().state.refused.is_none());
        settle(&viewer);
        let f = viewer.folding();
        assert_eq!((f.state.refused, f.state.complete), (None, true));
        assert_eq!(f.state.folded, [40]);
        assert!(f.image.is_some(), "the counts back once it folds");

        viewer
            .annotate(Some((&sidecar(&file, "-4ns..4ns"), &[])))
            .unwrap();
        settle(&viewer);
        assert_eq!(viewer.fold_counts().tables_read, 2);
        let f = viewer.folding();
        assert_eq!(f.table.map(|t| t.around()), Some(-4..4));
        assert!(f.state.complete);
    }

    /// A channel trimmed while a fold's slices run lets the fold go and refuses, whenever between
    /// slices or in one it comes; the trim undone, it folds from its start.
    #[test]
    fn a_trim_refuses_a_fold_whose_slices_run() {
        let ctx = egui::Context::default();
        let gate = Arc::new(Gate::default());
        let file = written(100_000);
        let viewer = gated(&ctx, file.clone(), &gate, true);
        viewer
            .annotate(Some((&sidecar(&file, "-2ns..6ns"), &[])))
            .unwrap();
        viewer.fold(Some(ask(8)));
        for round in 0..20 {
            until(&viewer, |v| v.folding().state.refused.is_none());
            std::thread::sleep(std::time::Duration::from_micros(300 * round));
            viewer.trims(true);
            settle(&viewer);
            let f = viewer.folding();
            assert_eq!(
                f.state.refused.as_deref(),
                Some(SHAPED.english()),
                "round {round}"
            );
            assert!(f.image.is_none(), "round {round}");
            viewer.trims(false);
        }
        settle(&viewer);
        let f = viewer.folding();
        assert_eq!((f.state.refused, f.state.complete), (None, true));
        assert_eq!(f.state.folded, [100_000]);
    }

    /// A slice that panics ends its fold, which says so and takes its image away, and nothing
    /// runs again until a new ask: the slices stop at the one that panicked.
    #[test]
    fn a_fold_whose_slice_panics_ends_and_says_so() {
        let ctx = egui::Context::default();
        let gate = Arc::new(Gate::default());
        let _opens = Opens(Arc::clone(&gate));
        let viewer = opened(&ctx, 100_000, &gate, false);
        held_after(&viewer, &gate, 1);
        viewer.panic_fold_slices();
        gate.open();
        until(&viewer, |v| v.folding().state.error.is_some());
        settle(&viewer);
        let f = viewer.folding();
        assert_eq!(f.state.error.as_deref(), Some(super::FAULT));
        assert!(f.image.is_none() && !f.state.complete);
        let slices = viewer.fold_counts().slices;
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(viewer.idle());
        assert_eq!(viewer.fold_counts().slices, slices, "no slice since");
    }

    /// A new fold's counts take the place of the image shown only once it has folded as many
    /// occurrences as that image shows, or has ended: until then the key goes on saying where the
    /// image's fold stood, as the web's does.
    #[test]
    fn a_new_fold_takes_the_image_shown_only_once_it_catches_it_up() {
        use super::{FoldSlot, FoldState, Image, Job, Run, publish};
        let ctx = egui::Context::default();
        let grid = Grid::new(-2..6, 8, vec![RowGrid::new(0, 3, vec![])]);
        let mut f = FoldSlot::default();
        let viewer = opened(&ctx, 40, &Arc::default(), true);
        let Of::Given(table, _) = given(&viewer, "d", |_| {}) else {
            unreachable!()
        };
        Arc::make_mut(&mut f.shown).image = Some(Image {
            generation: 1,
            table: Arc::unwrap_or_clone(table),
            grid,
            textures: vec![],
            folded: 100,
            alphas: vec![],
        });
        Arc::make_mut(&mut f.shown).state.folded = vec![100];
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut job = Job::new(2, ask(8), false, cancel);
        job.run = Run::Slicing;
        // The job's state says it is the job's.
        let at = |n: u64| FoldState {
            folded: vec![n],
            waiting: Some("the new fold".into()),
            ..FoldState::default()
        };
        job.state = at(99);
        publish(&ctx, &mut f, &mut job);
        assert_eq!(f.shown.state.waiting, None, "99 of the 100 shown");
        job.state = at(100);
        publish(&ctx, &mut f, &mut job);
        assert_eq!(f.shown.state, at(100));
        Arc::make_mut(&mut f.shown).state = FoldState::default();
        job.state = at(3);
        job.run = Run::Ended;
        publish(&ctx, &mut f, &mut job);
        assert_eq!(
            f.shown.state,
            at(3),
            "an ended fold takes it whatever it folded"
        );
    }

    /// Waits for the viewer to have made another read that failed, holding meanwhile that the fold
    /// says `why` and shows as much as it did. How long that took.
    fn fails_again(viewer: &Viewer, gate: &Gate, why: &str) -> Duration {
        let (since, failed) = (Instant::now(), gate.failed());
        let had = viewer.folding();
        until(viewer, |v| {
            let f = v.folding();
            assert_eq!(f.state.error.as_deref(), Some(why));
            assert_eq!(f.state.folded, had.state.folded);
            assert_eq!(f.image.is_some(), had.image.is_some());
            gate.failed() > failed
        });
        since.elapsed()
    }

    /// A fold one of whose reads failed says so and starts again after the plot's wait, again and
    /// again while it fails. Meanwhile what it had folded shows. Once it reads, it folds the whole,
    /// each occurrence once.
    #[test]
    fn a_fold_whose_read_failed_starts_again_after_the_plots_wait() {
        let ctx = egui::Context::default();
        let gate = Arc::new(Gate::default());
        let _opens = Opens(Arc::clone(&gate));
        let viewer = opened(&ctx, 100_000, &gate, false);
        held_after(&viewer, &gate, 2);
        gate.fail(true);
        gate.open();
        until(&viewer, |v| v.folding().state.error.is_some());
        let had = viewer.folding();
        assert!(had.state.folded[0] > 0 && had.image.is_some());
        for _ in 0..2 {
            let took = fails_again(&viewer, &gate, "unreadable");
            assert!(took.as_secs_f64() > RETRY - 0.5, "{took:?}");
        }
        gate.fail(false);
        until(&viewer, |v| {
            let s = v.folding().state;
            assert!(s.error.is_some() || s.folded > had.state.folded);
            s.complete
        });
        let f = viewer.folding();
        assert_eq!((f.state.error, f.state.folded), (None, vec![100_000]));
        assert_eq!(f.image.expect("an image").folded, 100_000);
    }

    /// The table `id` of `viewer`'s sidecar, its anchor and its rows as `change` leaves them, as a
    /// host gives it.
    fn given(viewer: &Viewer, id: &str, change: impl FnOnce(&mut serde_json::Value)) -> Of {
        let table = viewer.recording(|r| {
            let r = r.moved(&[]).unwrap();
            let hand = r.persistences().unwrap();
            let hand = hand.iter().find(|t| t.id() == id).unwrap();
            let rows: Vec<_> = (hand.traces().iter())
                .map(|t| serde_json::json!({ "channel": r.channels()[t.channel()].name }))
                .collect();
            let around = hand.around();
            let mut table = serde_json::json!({
                "id": id, "traces": rows, "around": [around.start, around.end],
                "anchor": { "by": "edge", "channel": "C", "edge": "rise" },
            });
            change(&mut table);
            let table = serde_json::from_value(table).unwrap();
            r.with_persistences(vec![table])
                .unwrap()
                .persistences()
                .unwrap()
                .remove(0)
        });
        Of::Given(Arc::new(table), (0, 0))
    }

    /// A table a host gives folds without the sidecar's; where its rows change, the picture there is
    /// stays until the new fold has folded some, not as many.
    #[test]
    fn a_given_tables_picture_stays_until_the_changed_one_has_something_to_show() {
        let ctx = egui::Context::default();
        let gate = Arc::new(Gate::default());
        let _opens = Opens(Arc::clone(&gate));
        let viewer = opened(&ctx, 100_000, &gate, false);
        let two = |rows: &[&str]| {
            let rows: Vec<_> = (rows.iter())
                .map(|c| serde_json::json!({ "channel": c }))
                .collect();
            FoldAsk {
                table: given(&viewer, "d", |t| t["traces"] = rows.into()),
                ..ask(8)
            }
        };
        let traces = |v: &Viewer| {
            let f = v.folding();
            let of = |i: &super::Image| (i.table.traces().len(), i.folded);
            (f.image.as_ref().map(of), f.state.folded)
        };
        let one = two(&["D"]);
        let mut both = two(&["D", "C"]);
        let rows = vec![RowGrid::new(0, 3, vec![]), RowGrid::new(4, 3, vec![])];
        both.grid = Some(Grid::new(-2..6, 8, rows));
        viewer.fold(Some(one));
        settle(&viewer);
        assert_eq!(traces(&viewer), (Some((1, 100_000)), vec![100_000]));
        gate.close();
        viewer.fold(Some(both));
        until(&viewer, |_| gate.holding() == 1);
        assert_eq!(traces(&viewer), (Some((1, 100_000)), vec![100_000]));
        while traces(&viewer).0.is_some_and(|(rows, _)| rows == 1) {
            gate.pass(1);
            std::thread::sleep(Duration::from_micros(200));
        }
        let (image, _) = traces(&viewer);
        assert!(
            image.is_some_and(|(rows, n)| rows == 2 && n < 100_000),
            "{image:?}"
        );
        gate.open();
        settle(&viewer);
        assert_eq!(traces(&viewer), (Some((2, 100_000)), vec![100_000]));
    }

    /// What a decode fed a given table's fold is folded again under another window, and let go for
    /// another anchor, or once the recording has grown.
    #[cfg(feature = "decode")]
    #[test]
    fn a_given_table_keeps_its_feed_for_the_same_occurrences_alone() {
        let ctx = egui::Context::default();
        let gate = Arc::new(Gate::default());
        let viewer = opened(&ctx, 40, &gate, true);
        let table = |around: [i64; 2], edge: &str| {
            given(&viewer, "d", |t| {
                (t["around"], t["anchor"]["edge"]) = (around.into(), edge.into());
            })
        };
        let feed_of = |table: Of| {
            viewer.fold(Some(FoldAsk { table, ..ask(8) }));
            viewer.shared.slot().fold.feed
        };
        let first = feed_of(table([-2, 6], "rise"));
        assert_eq!(feed_of(table([-3, 6], "rise")), first);
        let other = feed_of(table([-3, 6], "fall"));
        assert!(other > first);
        let Of::Given(same, _) = table([-3, 6], "fall") else {
            unreachable!()
        };
        assert!(feed_of(Of::Given(same, (500, 0))) > other);
    }

    /// Nor does a failed read leave an analog trace without its range: it is measured again.
    #[test]
    fn a_trace_whose_read_failed_is_measured_again() {
        let ctx = egui::Context::default();
        let gate = Arc::new(Gate::default());
        let viewer = opened(&ctx, 40, &gate, false);
        gate.fail(true);
        viewer.fold(Some(FoldAsk {
            table: Of::Sidecar("a".into()),
            grid: None,
            dashes: vec![vec![]],
            fed: false,
        }));
        until(&viewer, |v| v.folding().state.error.is_some());
        assert_eq!(viewer.folding().wholes, None);
        gate.fail(false);
        until(&viewer, |v| v.folding().wholes.is_some());
        let f = viewer.folding();
        assert_eq!(f.wholes, Some(vec![Some(ValueRange { lo: -1.5, hi: 2.0 })]));
        assert_eq!(f.state.error, None);
    }

    /// A fold that a decode feeds starts again with what its feed gave. Where it fails before it
    /// asks for its feed, the decode lets the feed go and feeds it from the start: each occurrence
    /// is folded once all the same.
    #[cfg(feature = "decode")]
    #[test]
    fn a_fed_fold_that_starts_again_folds_each_occurrence_once() {
        use escapement_tickwave_view::persistence::Given;
        let ctx = egui::Context::default();
        let gate = Arc::new(Gate::default());
        let file = written(40);
        let viewer = gated(&ctx, file.clone(), &gate, false);
        let tables = sidecar(&file, "-2ns..6ns")
            + "\n[[decode]]\nid = \"wire\"\ndecoder = \"swd\"\nversion = 1\n\
               inputs = { SWCLK = \"C\", SWDIO = \"D\" }\n\n\
               [[persistence]]\nid = \"t\"\nanchor = \"wire/transfer\"\naround = \"-2ns..6ns\"\n\
               traces = [{ channel = \"A\" }]\n";
        viewer.annotate(Some((&tables, &[]))).unwrap();
        let value = ValueRange { lo: -2.0, hi: 2.0 };
        viewer.fold(Some(FoldAsk {
            table: Of::Sidecar("t".into()),
            grid: Some(Grid::new(
                -2..6,
                8,
                vec![RowGrid::new(0, 3, vec![Some(value)])],
            )),
            fed: true,
            ..ask(8)
        }));
        let post = |feed: u64, tick: i64, done: bool| {
            let mut given = Given::default();
            given.occurrences = vec![(0, vec![tick])];
            (given.through, given.done) = (tick + 1, done);
            viewer.fold_post(feed).post(Some(given), &Fed::default());
        };
        let feed = |v: &Viewer| v.folding().feeds.map(|f| f.feed);
        until(&viewer, |v| feed(v).is_some());
        let first = feed(&viewer).unwrap();
        post(first, 5, false);
        until(&viewer, |v| v.folding().state.folded == [1]);
        gate.fail(true);
        post(first, 15, true);
        until(&viewer, |v| v.folding().state.error.is_some());
        assert_eq!(feed(&viewer), Some(first), "its feed stays");
        until(&viewer, |v| feed(v).is_none());
        gate.fail(false);
        until(&viewer, |v| feed(v).is_some());
        // As the decode does for a feed it had let go.
        let again = feed(&viewer).unwrap();
        post(again, 5, false);
        post(again, 15, true);
        until(&viewer, |v| v.folding().state.error.is_none());
        settle(&viewer);
        let s = viewer.folding().state;
        assert_eq!((s.error, s.folded, s.complete), (None, vec![2], true));
    }

    /// A file replaced under the fold says so for good: reading it again brings nothing.
    #[test]
    fn a_fold_whose_file_was_replaced_ends() {
        let ctx = egui::Context::default();
        let gate = Arc::new(Gate::default());
        let viewer = opened(&ctx, 40, &gate, false);
        gate.fail(true);
        gate.replaced(true);
        viewer.fold(Some(ask(8)));
        until(&viewer, |v| v.folding().state.error.is_some());
        let (since, failed) = (Instant::now(), gate.failed());
        until(&viewer, |_| since.elapsed().as_secs_f64() > 1.25 * RETRY);
        assert_eq!(gate.failed(), failed);
        assert_eq!(viewer.folding().state.error.as_deref(), Some("replaced"));
    }

    /// The recording these tests write reads back with its three channels and its sidecar.
    #[test]
    fn the_written_recording_holds_its_tables() {
        let file = written(3);
        let rec = Recording::open(
            Arc::new(file.clone()),
            escapement_tickwave_view::Cache::new(1 << 20),
        )
        .unwrap()
        .with_sidecar(&sidecar(&file, "-2ns..6ns"), &[])
        .unwrap();
        let ids: Vec<String> = rec
            .persistences()
            .unwrap()
            .iter()
            .map(|t| t.id().into())
            .collect();
        assert_eq!(ids, ["d", "a"]);
        assert_eq!(rec.length(), 40);
    }
}
