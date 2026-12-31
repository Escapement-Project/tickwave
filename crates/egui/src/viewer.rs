//! A recording opened for a graph, and the thread that answers the graph's queries.

use std::fs::File;
use std::io;
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};

use escapement_tickwave_look::names;
use escapement_tickwave_view::format::annotations::{Colour, Included, Role};
use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::format::model::Ratio;
#[cfg(feature = "live")]
use escapement_tickwave_view::format::snapshot::Snapshot;
use escapement_tickwave_view::overlay::Overlay;
use escapement_tickwave_view::probe::{self, Known, Pulse};
use escapement_tickwave_view::readouts::finest_step;
use escapement_tickwave_view::scale::ValueRange;
use escapement_tickwave_view::spans::{ChannelPlace, known_spans};
use escapement_tickwave_view::{
    AnalogColumns, Answer, Bytes, Cache, ChannelInfo, Drawn, Error, MarkerAnswer, MarkerQuery,
    Query, Recording, StripAnswer, notes,
};

use crate::note_moves::NoteMoves;
use crate::state::Window;
use crate::sync::{cancel, unpoisoned};

#[cfg(feature = "decode")]
mod alone;
#[cfg(feature = "decode")]
mod around;
#[cfg(feature = "decode")]
mod aside;
mod edge;
#[cfg(feature = "article")]
mod figures;
mod fold;
#[cfg(feature = "decode")]
mod picture;
#[cfg(feature = "decode")]
mod small;

#[cfg(feature = "decode")]
pub(crate) use alone::{Alone, STOPPED, Stage, again, insist};
#[cfg(feature = "decode")]
pub(crate) use around::{Ask as AroundAsk, Did as ChannelDid, Read as AroundRead};
#[cfg(feature = "decode")]
pub(crate) use aside::Pending;
pub(crate) use edge::{Found, PendingSeek, Seek};
use edge::{SeekJob, Seeks, seek_job};
#[cfg(feature = "article")]
pub(crate) use figures::{
    Ask as FigureAsk, Channels as FigureChannels, Failed as FigureFailed, Of as FigureOf,
    Read as FigureRead, shown as shown_of, stretch_of,
};
#[cfg(feature = "decode")]
pub(crate) use fold::whole;
pub(crate) use fold::{At, FoldAsk, FoldState, Folding, Image, Of};
#[cfg(feature = "decode")]
pub(crate) use fold::{Fed, FoldPost};
#[cfg(feature = "decode")]
pub(crate) use picture::{Ask as PictureAsk, Of as PictureOf, Read as PictureRead};
#[cfg(feature = "decode")]
pub(crate) use small::{Ask as SmallAsk, Small, Smalls, Value, valued};

/// Decoded data a viewer keeps by default: one step in on a synthetic hour at 100k pairs a second,
/// `around` decodes about 80 MB.
const CACHE_BYTES: usize = 256 << 20;
/// Seconds of egui's input time after a frame first draws a failed query before the graph asks
/// it again, as the web's tracks wait `RETRY_MS`; a decode makes a failed read again as long after
/// it, and a persistence view's fold starts again.
pub(crate) const RETRY: f64 = 3.0;

/// What a recording was read as (`Viewer::read_as`): the viewer, which of its recordings, and the
/// moves of that one's channels.
#[cfg(feature = "decode")]
pub(crate) type ReadAs = (u64, u64, Vec<(usize, i64)>);

/// How a viewer reads its recording. A host builds one with `default` and sets its fields:
///
/// ```
/// # use escapement_tickwave_egui::ViewerOptions;
/// let mut options = ViewerOptions::default();
/// options.cache_bytes = 64 << 20;
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ViewerOptions {
    /// About the most decoded data the viewer keeps, in bytes: index pages, blocks and overview
    /// blocks, least recently used out. 256 MiB unless set.
    pub cache_bytes: usize,
}

impl Default for ViewerOptions {
    fn default() -> Self {
        Self {
            cache_bytes: CACHE_BYTES,
        }
    }
}

/// What a graph asks: a query whose window is resolved against the extent when it runs, so a
/// followed window ends where the recording does then, or at the host's now where that is later.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Request {
    pub window: Window,
    pub now: Option<i64>,
    pub columns: u32,
    pub channels: Vec<usize>,
    pub flags: Vec<(usize, usize)>,
    pub strip: Option<(usize, u32)>,
    /// The lanes' columns over the extent, which a lane draws past `around`.
    pub fallbacks: Vec<(usize, u32)>,
    /// The answer holds the window's statistics, before those of `stretch`.
    pub measures_window: bool,
    /// Between the cursors, where the host asks for its statistics.
    pub stretch: Option<Range<i64>>,
    pub markers: MarkerQuery,
}

impl Request {
    fn follows(&self) -> bool {
        matches!(self.window, Window::Follow { .. })
    }

    /// The query, its window resolved against `extent`. A recording being written, followed,
    /// has its columns at fixed ticks, and a window of its own stays where it is, so the next
    /// snapshot's answer extends this one's.
    pub(crate) fn query(&self, extent: Option<&Range<i64>>, live: bool) -> Query {
        let window = self.window.resolve(extent, self.now);
        let mut q = Query::new(window.clone(), self.columns);
        q.statistics = (self.measures_window.then_some(window).into_iter())
            .chain(self.stretch.clone())
            .collect();
        q.channels = self.channels.clone();
        q.flags = self.flags.clone();
        q.strip = self.strip;
        q.fallbacks = self.fallbacks.clone();
        q.markers = self.markers.clone();
        q.aligned = live && self.follows();
        q
    }
}

/// Channels moved along the axis, each by index with its ticks (`Recording::moved`), and where the
/// notes then lie; those go with their channels where nothing says.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Moves {
    channels: Arc<[(usize, i64)]>,
    pub notes: Arc<NoteMoves>,
}

impl Moves {
    pub(crate) fn new(channels: Vec<(usize, i64)>, notes: NoteMoves) -> Self {
        Self {
            channels: channels.into(),
            notes: Arc::new(notes),
        }
    }

    /// `recording` read with them.
    fn of(&self, recording: &Recording) -> Result<Recording, Error> {
        let moved = recording.moved(self)?;
        if self.notes.is_empty() {
            return Ok(moved);
        }
        moved.with_annotations_moved(|a| {
            let measured = a.measure.as_ref().map(|m| m.channel.as_str());
            self.notes.of(&a.channels, measured)
        })
    }
}

impl From<Vec<(usize, i64)>> for Moves {
    fn from(channels: Vec<(usize, i64)>) -> Self {
        Self::new(channels, NoteMoves::default())
    }
}

impl std::ops::Deref for Moves {
    type Target = [(usize, i64)];

    fn deref(&self) -> &Self::Target {
        &self.channels
    }
}

/// The latest answer, the request it answers, and the query it was made for.
#[derive(Clone, Debug)]
pub(crate) struct Held {
    pub request: Arc<Request>,
    /// The moves the recording had when it answered: a graph that shapes draws each row moved by
    /// its channel's move since.
    pub moves: Moves,
    /// The request's generation, which an extend after a snapshot keeps to.
    #[cfg(feature = "live")]
    pub generation: u64,
    pub query: Arc<Query>,
    pub answer: Arc<Answer>,
    /// Each of the request's channels' mapping: a reading counts its source's ticks, and its digits
    /// keep to one. The identity in a sketch, which reads nothing past the footer.
    pub maps: Arc<[Mapping]>,
    /// The values over the extent of each channel the request asks a strip or a fallback of
    /// (`wholes`), worked out once rather than at every frame.
    pub wholes: Arc<[(usize, Option<ValueRange>)]>,
}

impl Held {
    /// Where the answer has channel `channel`, if it was asked for.
    fn place(&self, channel: usize) -> Option<usize> {
        self.request.channels.iter().position(|&c| c == channel)
    }

    /// Channel `channel` as the answer has it.
    pub(crate) fn drawn(&self, channel: usize) -> Option<&Drawn> {
        self.answer.channels.get(self.place(channel)?)
    }

    pub(crate) fn mapping(&self, channel: usize) -> Option<Mapping> {
        self.maps.get(self.place(channel)?).copied()
    }
}

/// The values over the extent of each channel `request` asks a strip or a fallback of, from its
/// columns in `answer`: their least and greatest, as the web view's `Track.wholeRange` gives them
/// before zero and rounding; None until they hold a value. The strip's channel first, then each
/// fallback's: a channel takes its first. `Held` keeps them for `raw_whole`.
pub(crate) fn wholes(request: &Request, answer: &Answer) -> Arc<[(usize, Option<ValueRange>)]> {
    let strip = (request.strip).map(|(c, _)| (c, answer.strip.as_ref()));
    let fallbacks =
        (request.fallbacks.iter().enumerate()).map(|(i, &(c, _))| (c, answer.fallbacks.get(i)));
    (strip.into_iter().chain(fallbacks))
        .map(|(c, over)| (c, over.and_then(extremes)))
        .collect()
}

/// An analog strip's least and greatest finite value, None where it holds none.
fn extremes(over: &StripAnswer) -> Option<ValueRange> {
    let Drawn::Analog { columns, .. } = &over.channel else {
        return None;
    };
    finite_range(columns)
}

/// The least and greatest finite value of `columns`; None where they hold none.
pub(crate) fn finite_range(columns: &AnalogColumns) -> Option<ValueRange> {
    let finite = |v: &&f64| v.is_finite();
    let lo = (columns.min.iter())
        .filter(finite)
        .fold(f64::INFINITY, |a, &b| a.min(b));
    let hi = (columns.max.iter())
        .filter(finite)
        .fold(f64::NEG_INFINITY, |a, &b| a.max(b));
    (lo <= hi).then_some(ValueRange { lo, hi })
}

/// Channel `channel`'s values over the extent in the answer held (`wholes`), reaching zero with
/// `include_zero`. None until they hold a value.
pub(crate) fn raw_whole(held: &Held, channel: usize, include_zero: bool) -> Option<ValueRange> {
    let (_, whole) = held.wholes.iter().find(|(c, _)| *c == channel)?;
    let ValueRange { lo, hi } = (*whole)?;
    Some(match include_zero {
        true => ValueRange {
            lo: lo.min(0.0),
            hi: hi.max(0.0),
        },
        false => ValueRange { lo, hi },
    })
}

/// A pulse a graph asks to have the edges it lacks found, once the pointer has rested in it. Its
/// edges are searched for either side of `after`: the pointer's tick, or for a pulse measured
/// before to the end of what was known then, the last tick known, its start already found.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Measure {
    pub channel: usize,
    pub pulse: Pulse,
    pub tick: i64,
    pub after: i64,
}

/// A pulse measured: its edges, the span its channel is known over around it, whether a gap of
/// lost edges bounds that span before it and after it, and the recording's length then.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Measured {
    pub channel: usize,
    pub pulse: Pulse,
    pub known: Known,
    pub lost: (bool, bool),
    pub length: i64,
}

/// What a measurement asked came to.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Landed {
    Measured(Measured),
    /// The channel isn't known at the tick asked, so no pulse holds it.
    Outside,
    /// It failed: the row's own query reports why.
    Failed,
}

/// What a frame reads of the recording without taking its lock.
#[derive(Clone, Debug)]
pub(crate) struct Facts {
    pub timebase: Ratio,
    /// The finest source's tick, in the recording's: what a time tied to no channel reads to.
    pub step: Ratio,
    /// Each channel's source's: what a time of that channel alone reads to.
    #[cfg_attr(
        not(feature = "decode"),
        expect(dead_code, reason = "the shelf's lists read it")
    )]
    pub steps: Arc<[Ratio]>,
    pub channels: Arc<[ChannelInfo]>,
    /// The name each channel shows under where the host gives it none (`layout::shown_name`).
    pub shown: Arc<[String]>,
    /// The recording has annotations, read or not, its aliases of decoded items among them: the
    /// graph shows its lane of notes where `Notes::Annotated` asks.
    pub markers: bool,
    /// Made from a writer's snapshot, and not reopened since.
    pub live: bool,
    /// The recording's length: a measured pulse that runs to the end of what is known is
    /// measured again once it grows.
    pub length: i64,
    /// What the recording covers by its footer, the annotations aside, which costs no read
    /// (`covers`). None while it has nothing in it.
    pub extent: Option<Range<i64>>,
    /// The paint roles the sidecar declares, in order: the graph keeps room for their key
    /// whenever there are any.
    pub roles: Arc<[Role]>,
    /// The trace's colour the sidecar stores (ANNOTATIONS.md, "The stored view").
    pub stored: Option<Colour>,
    /// The overlays the sidecar declares (`Recording::overlays`), which a graph draws unless its
    /// host chooses others.
    pub overlays: Arc<[Overlay]>,
    /// Where each channel's data lies, from the first tick it can hold data at to its end, in
    /// its own ticks before any move; None for a channel this version can't read. Read once a
    /// graph shapes the recording: a trim keeps a part of it.
    pub spans: Option<Arc<[Option<Range<i64>>]>>,
}

impl Facts {
    /// Channel `c`'s unit, empty where it has none or there is no such channel.
    pub(crate) fn unit(&self, c: usize) -> &str {
        self.channels.get(c).map_or("", |c| c.unit.as_str())
    }

    /// What the recording covers: as `held` has it, or before the first answer by the footer.
    pub(crate) fn covers(&self, held: Option<&Held>) -> Option<Range<i64>> {
        (held.and_then(|h| h.answer.extent.clone())).or_else(|| self.extent.clone())
    }

    /// What a frame reads of `r`, and of `notes` whose annotations show beside those of a live one
    /// (`Viewer::annotate_from`), which declares nothing itself. Its roles, stored view and overlays
    /// come from its bundle alone, read the first time, no annotation part with them; a bundle that
    /// doesn't read declares none. Where a graph shapes it, `moves` the moves `r` is read with, each
    /// channel's span too, which may read a channel's list in pages.
    fn of(
        r: &Recording,
        notes: Option<&Recording>,
        live: bool,
        moves: Option<&[(usize, i64)]>,
    ) -> Self {
        let annotated = r.annotated() || notes.is_some_and(Recording::annotated);
        let notes = notes.unwrap_or(r);
        let spans = moves.map(|moves| {
            let d = |c: usize| moves.iter().find(|m| m.0 == c).map_or(0, |m| m.1);
            (0..r.channels().len())
                .map(|c| {
                    let place = r.known(c).ok()?;
                    Some(place.start().saturating_sub(d(c))..place.end().saturating_sub(d(c)))
                })
                .collect()
        });
        Self {
            timebase: r.timebase(),
            step: finest_step(r.timebase(), r.sources()),
            steps: (0..r.channels().len())
                .map(|c| r.mapping(c).map_or(Ratio::ONE, |map| map.m()))
                .collect(),
            channels: r.channels().into(),
            shown: names::of(r).into(),
            markers: annotated,
            live,
            length: r.length(),
            extent: (r.sketch(&Query::default(), &AtomicBool::new(false)).ok())
                .and_then(|a| a.extent),
            roles: notes.roles().unwrap_or_default().into(),
            stored: notes.stored_view().ok().flatten().and_then(|v| v.colour),
            overlays: notes.overlays().unwrap_or_default().into(),
            spans,
        }
    }
}

struct Job {
    generation: u64,
    request: Arc<Request>,
    cancel: Arc<AtomicBool>,
    /// The answer held for the same request, which the job extends where it can.
    held: Option<Held>,
}

pub(crate) struct Slot {
    /// The generation of the newest request: an answer to an older one is never held.
    issued: u64,
    /// The newest request not yet started; a newer one replaces it.
    pending: Option<Job>,
    running: Option<Arc<AtomicBool>>,
    /// The job running is a snapshot's follow-up, which a request cancels.
    following: bool,
    /// A snapshot is being taken.
    #[cfg(feature = "live")]
    applying: bool,
    sent: Option<Arc<Request>>,
    /// The graph's latest now, which a snapshot's follow-up ends a followed window at.
    #[cfg(feature = "live")]
    now: Option<i64>,
    held: Option<Held>,
    /// What a frame draws while no answer is held: the first request's sketch, from the
    /// recording's coarsest levels.
    sketch: Option<Held>,
    query_failure: Option<String>,
    /// The query failed for good: the file it read has been replaced (`replaced_under`).
    gone: bool,
    /// The input time of the first frame to see the query failed, since it was last sent.
    failure_seen: Option<f64>,
    update_failure: Option<String>,
    #[cfg(feature = "live")]
    snapshot: Option<Snapshot>,
    /// The recording whose annotations show beside those of the one being written
    /// (`Viewer::annotate_from`), and whether it was given since the facts were last read.
    #[cfg(feature = "live")]
    notes: (Option<Arc<Recording>>, bool),
    /// A recording to put in place of the one the viewer reads, with its number: `reopen`'s or
    /// `annotate`'s, the latest asked.
    replace: Option<(u64, Recording)>,
    /// The moves a graph last asked the recording read with (`Viewer::shape`); None until a graph
    /// shapes it.
    asked: Option<Moves>,
    /// Those moves, until the query thread puts the recording moved by them in place.
    moving: Option<Moves>,
    /// The moves the recording the viewer reads has. Only the query thread sets them, so an answer
    /// it lands was read with these.
    moves: Moves,
    /// Replacements asked for so far, and the number of the last one put in place.
    replaces: u64,
    replaced: u64,
    facts: Facts,
    /// Snapshots taken, for the tests.
    #[cfg(test)]
    snapshots: u64,
    /// Queries run to the end or cancelled, for the tests.
    #[cfg(test)]
    runs: u64,
    /// Each answer held: its request's generation, and the newest then. For the tests.
    #[cfg(test)]
    landed: Vec<(u64, u64)>,
    /// Answers extended from the one held, for the tests.
    #[cfg(test)]
    extends: u64,
    /// Sketches held, for the tests.
    #[cfg(test)]
    sketches: u64,
    /// `annotate` calls that have asked for their recording and wait for it, for the tests.
    #[cfg(test)]
    annotating: u64,
    /// The query thread waits with nothing to run or with the file let go of, for the tests.
    #[cfg(test)]
    idle: bool,
    /// No sketch is made: for the tests of what a viewer holding nothing draws.
    no_sketch: bool,
    /// The file is let go of until `reopen`: the query thread runs nothing.
    released: bool,
    seeks: Seeks,
    #[cfg(feature = "decode")]
    smalls: aside::Aside<small::Ask>,
    /// What a card shows of the channels around its item.
    #[cfg(feature = "decode")]
    arounds: aside::Aside<around::Ask>,
    #[cfg(feature = "decode")]
    pictures: aside::Aside<picture::Ask>,
    #[cfg(feature = "article")]
    figures: aside::Aside<figures::Ask>,
    /// The newest pulse a graph asked to have measured, not yet started, by its ask's number.
    measure: Option<(u64, Measure)>,
    /// The measurement running, which a newer ask or `cancel_measure` cancels.
    measuring: Option<(u64, Arc<AtomicBool>)>,
    /// The last measurement to end, cancelled ones aside, by its ask's number.
    measured: Option<(u64, Landed)>,
    /// Asks so far.
    measures: u64,
    /// Measurements run to their end or cancelled, for the tests.
    #[cfg(test)]
    measure_runs: u64,
    /// Made from a writer's snapshot and opened finished since: a snapshot given now is one the
    /// host took before the finish, and is dropped.
    #[cfg(feature = "live")]
    finished_live: bool,
    stopped: bool,
    /// A persistence view's fold, which runs after every other job.
    fold: fold::FoldSlot,
}

/// How `Bytes` says that another file has taken the place of the one it was opened on.
pub(crate) const REPLACED: io::ErrorKind = io::ErrorKind::StaleNetworkFileHandle;

/// Whether a read failed because the file was replaced: asking the same again brings nothing.
pub(crate) fn replaced_under(e: &Error) -> bool {
    matches!(e, Error::Io(e) if e.kind() == REPLACED)
}

/// Whether another try may answer a read that failed with `why`: what holds the recording gave
/// nothing, and no other has taken its place.
pub(crate) fn passes(why: &Error) -> bool {
    matches!(why, Error::Io(_)) && !replaced_under(why)
}

type Answered = std::thread::Result<Result<(Answer, Query, Arc<[Mapping]>), Error>>;

impl Slot {
    /// How long until something is due to be read again; None where nothing is.
    fn due_in(&self) -> Option<std::time::Duration> {
        let due = [
            self.fold.due_in(),
            #[cfg(feature = "decode")]
            self.smalls.due_in(),
            #[cfg(feature = "decode")]
            self.arounds.due_in(),
            #[cfg(feature = "decode")]
            self.pictures.due_in(),
            #[cfg(feature = "article")]
            self.figures.due_in(),
        ];
        due.into_iter().flatten().min()
    }

    /// Asks the query thread to put `recording`, a finished file's, in place of the one the viewer
    /// reads; it supersedes a replacement asked for before and not yet put in. Cancels what runs
    /// and has the graph ask again. Returns its number, which `replaced` reaches once it is in
    /// place.
    fn put(&mut self, recording: Recording) -> u64 {
        self.replaces += 1;
        self.replace = Some((self.replaces, recording));
        #[cfg(feature = "live")]
        {
            self.finished_live |= self.facts.live;
            self.snapshot = None;
            self.notes = (None, false);
        }
        self.cancel_reads();
        self.sent = None;
        self.replaces
    }

    /// Cancels what reads the file for a graph: the edge searches, the query and the fold.
    fn cancel_reads(&mut self) {
        self.seeks.cancel();
        cancel(self.running.as_ref());
        self.fold.cancel();
        #[cfg(feature = "decode")]
        {
            self.smalls.cancel();
            self.arounds.cancel();
            self.pictures.cancel();
        }
        #[cfg(feature = "article")]
        self.figures.cancel();
    }

    /// Drops the measurement not yet started and cancels the one under way.
    fn cancel_measure(&mut self) {
        self.measure = None;
        cancel(self.measuring.as_ref().map(|(_, running)| running));
    }

    /// The recording given for its annotations, where one was.
    fn noted(&self) -> Option<Arc<Recording>> {
        #[cfg(feature = "live")]
        return self.notes.0.clone();
        #[cfg(not(feature = "live"))]
        None
    }

    /// After a snapshot, the newest request again, whatever its window, from the answer to it
    /// where that is the one held: a snapshot can change any answer, through its channels, its
    /// gaps, its markers, or the extent its strip spans. One that follows the recording ends at
    /// the graph's latest now.
    #[cfg(feature = "live")]
    fn again(&self) -> Option<Job> {
        let request = self.sent.as_ref()?;
        let request = match self.now {
            now if now == request.now => Arc::clone(request),
            now => Arc::new(Request {
                now,
                ..Request::clone(request)
            }),
        };
        Some(Job {
            generation: self.issued,
            request,
            cancel: Arc::new(AtomicBool::new(false)),
            held: self.held.clone().filter(|h| h.generation == self.issued),
        })
    }

    /// Holds what `job` answered, unless it was cancelled or a newer request was issued while it
    /// ran: an answer to an older request, an extend's included, is never held. Whether there
    /// is anything new to draw.
    fn land(&mut self, job: Job, answered: Answered) -> bool {
        if job.cancel.load(Ordering::Relaxed) || job.generation != self.issued {
            return false;
        }
        match answered {
            Ok(Ok((answer, query, maps))) => {
                #[cfg(test)]
                {
                    self.landed.push((job.generation, self.issued));
                    self.fold.counts.landed_at.push(self.fold.counts.slices);
                }
                self.held = Some(Held {
                    wholes: wholes(&job.request, &answer),
                    request: job.request,
                    moves: self.moves.clone(),
                    #[cfg(feature = "live")]
                    generation: job.generation,
                    query: Arc::new(query),
                    answer: Arc::new(answer),
                    maps,
                });
                self.sketch = None;
                self.query_failure = None;
            }
            Ok(Err(e)) => {
                self.gone = replaced_under(&e);
                self.query_failure = Some(e.to_string());
            }
            Err(_) => self.query_failure = Some("the query stopped on a fault".into()),
        }
        true
    }
}

type Opener = Box<dyn Fn() -> io::Result<Arc<dyn Bytes>> + Send + Sync>;

/// The bytes the opener gave, until `Viewer::release` lets go of them: a read after that fails.
struct Releasable(RwLock<Option<Arc<dyn Bytes>>>);

impl Releasable {
    fn new(bytes: Arc<dyn Bytes>) -> Arc<Self> {
        Arc::new(Self(RwLock::new(Some(bytes))))
    }

    /// Drops the bytes once no read holds them.
    fn release(&self) {
        *unpoisoned(self.0.write()) = None;
    }

    /// Reads through `bytes` again, after `release`.
    fn take_back(&self, bytes: Arc<dyn Bytes>) {
        *unpoisoned(self.0.write()) = Some(bytes);
    }

    fn with<R>(&self, read: impl FnOnce(&dyn Bytes) -> io::Result<R>) -> io::Result<R> {
        match &*unpoisoned(self.0.read()) {
            Some(bytes) => read(bytes.as_ref()),
            None => Err(io::Error::other("the viewer let go of the file")),
        }
    }
}

impl Bytes for Releasable {
    fn size(&self) -> io::Result<u64> {
        self.with(|b| b.size())
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.with(|b| b.read_at(offset, buf))
    }
}

struct Shared {
    ctx: egui::Context,
    /// What the recording reads through, the latest opened. Set and taken only under `slot`'s
    /// lock, so a `release` and a `reopen` on two threads agree on which file is let go of.
    bytes: Mutex<Arc<Releasable>>,
    /// What a cache opened from now on holds: changed under `cache`'s lock.
    cache_bytes: AtomicUsize,
    /// The cache of the latest recording, which `annotate` opens the recording again over.
    cache: Mutex<Cache>,
    recording: RwLock<Recording>,
    slot: Mutex<Slot>,
    wake: Condvar,
    /// Held by `reopen` and `annotate` from opening a recording until it is in the slot, and by
    /// `annotate` until the query thread has put it in place: of two calls on two threads, the
    /// last to return is the one whose recording the viewer reads.
    turn: Mutex<()>,
    /// The query thread has put a replacement in place.
    replaced: Condvar,
}

impl Shared {
    fn slot(&self) -> MutexGuard<'_, Slot> {
        // Nothing that can panic runs under the lock: a query runs outside it, its panic caught.
        unpoisoned(self.slot.lock())
    }

    fn read(&self) -> RwLockReadGuard<'_, Recording> {
        unpoisoned(self.recording.read())
    }

    fn write(&self) -> RwLockWriteGuard<'_, Recording> {
        unpoisoned(self.recording.write())
    }
}

/// A recording a graph shows, and the one thread that answers its queries off the UI thread. A
/// newer query replaces one not yet started and cancels one running; only the newest one's answer
/// is kept, and its arrival asks egui for a frame. It is `Send`, so a host may open it off the UI
/// thread and hand it over. Dropping it waits for nothing: the file closes once a read under way
/// returns. `release` waits.
pub struct Viewer {
    shared: Arc<Shared>,
    /// Not `shared`'s, which the query thread may hold a while longer: what the opener keeps goes
    /// with the viewer.
    open: Opener,
    /// Told apart from every other viewer in the process: a graph's id may be handed another.
    id: u64,
}

/// The next viewer's `id`.
static VIEWERS: AtomicU64 = AtomicU64::new(1);

const _: fn() = || {
    fn send<T: Send>() {}
    send::<Viewer>();
};

fn file(path: &Path) -> Opener {
    let path: PathBuf = path.to_owned();
    Box::new(move || Ok(Arc::new(File::open(&path)?) as Arc<dyn Bytes>))
}

impl Viewer {
    /// The finished recording at `path`. `Error::Unfinished` for one with no footer, which the
    /// format crate's Recutter repairs.
    pub fn open(ctx: &egui::Context, path: &Path) -> Result<Self, Error> {
        Self::open_with(ctx, path, ViewerOptions::default())
    }

    /// `open`, reading as `options` says.
    pub fn open_with(
        ctx: &egui::Context,
        path: &Path,
        options: ViewerOptions,
    ) -> Result<Self, Error> {
        Self::opened(ctx, file(path), options.cache_bytes, None)
    }

    /// The finished recording the bytes `open` gives hold, read as `options` says, with an
    /// external sidecar in place of the bundled annotations where `sidecar` is given. `reopen`
    /// calls `open` again. `Error::Unfinished` for one with no footer.
    pub fn open_bytes(
        ctx: &egui::Context,
        open: impl Fn() -> io::Result<Arc<dyn Bytes>> + Send + Sync + 'static,
        options: ViewerOptions,
        sidecar: Option<(&str, &[Included<'_>])>,
    ) -> Result<Self, Error> {
        Self::opened(ctx, Box::new(open), options.cache_bytes, sidecar)
    }

    fn opened(
        ctx: &egui::Context,
        open: Opener,
        cache_bytes: usize,
        sidecar: Option<(&str, &[Included<'_>])>,
    ) -> Result<Self, Error> {
        let bytes = Releasable::new(open()?);
        let cache = Cache::new(cache_bytes);
        let recording = Recording::open(bytes.clone(), cache.clone())?;
        let recording = match sidecar {
            Some((hand, included)) => recording.with_sidecar(hand, included)?,
            None => recording,
        };
        Ok(Self::start(
            ctx,
            open,
            bytes,
            cache,
            cache_bytes,
            recording,
            false,
        ))
    }

    /// The recording at `path` that a writer in this process is writing. `snapshot` is the
    /// writer's, taken after the bytes it covers are in the file; give each newer one to `update`.
    #[cfg(feature = "live")]
    pub fn live(ctx: &egui::Context, path: &Path, snapshot: Snapshot) -> Result<Self, Error> {
        Self::live_with(ctx, path, snapshot, ViewerOptions::default())
    }

    /// `live`, reading as `options` says.
    #[cfg(feature = "live")]
    pub fn live_with(
        ctx: &egui::Context,
        path: &Path,
        snapshot: Snapshot,
        options: ViewerOptions,
    ) -> Result<Self, Error> {
        Self::live_with_opener(ctx, file(path), snapshot, options.cache_bytes)
    }

    #[cfg(feature = "live")]
    pub(crate) fn live_with_opener(
        ctx: &egui::Context,
        open: Opener,
        snapshot: Snapshot,
        cache_bytes: usize,
    ) -> Result<Self, Error> {
        let bytes = Releasable::new(open()?);
        let cache = Cache::new(cache_bytes);
        let recording = Recording::live(snapshot, bytes.clone(), cache.clone())?;
        Ok(Self::start(
            ctx,
            open,
            bytes,
            cache,
            cache_bytes,
            recording,
            true,
        ))
    }

    fn start(
        ctx: &egui::Context,
        open: Opener,
        bytes: Arc<Releasable>,
        cache: Cache,
        cache_bytes: usize,
        recording: Recording,
        live: bool,
    ) -> Self {
        let shared = Arc::new(Shared {
            ctx: ctx.clone(),
            bytes: Mutex::new(bytes),
            cache_bytes: AtomicUsize::new(cache_bytes),
            cache: Mutex::new(cache),
            slot: Mutex::new(Slot {
                issued: 0,
                pending: None,
                running: None,
                following: false,
                #[cfg(feature = "live")]
                applying: false,
                sent: None,
                #[cfg(feature = "live")]
                now: None,
                held: None,
                sketch: None,
                query_failure: None,
                gone: false,
                failure_seen: None,
                update_failure: None,
                #[cfg(feature = "live")]
                snapshot: None,
                #[cfg(feature = "live")]
                notes: (None, false),
                replace: None,
                asked: None,
                moving: None,
                moves: Moves::default(),
                replaces: 0,
                replaced: 0,
                facts: Facts::of(&recording, None, live, None),
                #[cfg(test)]
                snapshots: 0,
                #[cfg(test)]
                runs: 0,
                #[cfg(test)]
                landed: Vec::new(),
                #[cfg(test)]
                extends: 0,
                #[cfg(test)]
                sketches: 0,
                #[cfg(test)]
                annotating: 0,
                #[cfg(test)]
                idle: false,
                no_sketch: false,
                released: false,
                measure: None,
                seeks: Seeks::default(),
                #[cfg(feature = "decode")]
                smalls: Default::default(),
                #[cfg(feature = "decode")]
                arounds: Default::default(),
                #[cfg(feature = "decode")]
                pictures: Default::default(),
                #[cfg(feature = "article")]
                figures: Default::default(),
                measuring: None,
                measured: None,
                measures: 0,
                #[cfg(test)]
                measure_runs: 0,
                #[cfg(feature = "live")]
                finished_live: false,
                stopped: false,
                fold: fold::FoldSlot::default(),
            }),
            recording: RwLock::new(recording),
            wake: Condvar::new(),
            turn: Mutex::new(()),
            replaced: Condvar::new(),
        });
        let work = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("tickwave-query".into())
            .spawn(move || answer(&work))
            .expect("a thread for the queries");
        Self {
            shared,
            open,
            id: VIEWERS.fetch_add(1, Ordering::Relaxed),
        }
    }

    /// A newer snapshot of the same writer. The query thread takes it before its next query; a
    /// newer one given before then replaces it. Its error, if any, is the `failure`. Once a
    /// `reopen` has opened the finished file, a snapshot is one taken before the finish, and is
    /// dropped.
    #[cfg(feature = "live")]
    pub fn update(&self, snapshot: Snapshot) {
        let mut slot = self.shared.slot();
        if slot.finished_live {
            return;
        }
        slot.snapshot = Some(snapshot);
        drop(slot);
        self.shared.wake.notify_all();
    }

    /// Shows the annotations of `notes` beside those of the recording being written, with their
    /// roles, trace colour and overlays; with None, its own alone again. `annotate` takes them from
    /// a sidecar, which a recording isn't read with before it is finished: this takes them from
    /// a finished one of the same timebase and channels, such as one the host writes in memory
    /// with no data in it, read with the sidecar the reader edits. It asks nothing of `notes` but
    /// its annotations, which the lane and the rows show; a list of markers (`MarkerQuery::list`)
    /// has the recording's own alone. The graph asks again for the same view. They hold until this
    /// is called again, or a `reopen` opens the finished file; a viewer of a finished one takes none.
    #[cfg(feature = "live")]
    pub fn annotate_from(&self, notes: Option<Recording>) {
        let mut slot = self.shared.slot();
        if slot.finished_live || !slot.facts.live {
            return;
        }
        slot.notes = (notes.map(Arc::new), true);
        drop(slot);
        self.shared.wake.notify_all();
    }

    /// Keeps about `bytes` of decoded data at the most from now on, in place of the options'
    /// `cache_bytes`: less for a recording that is out of sight, say. What is over goes at once, the
    /// least recently used first, and is read again where it's asked for.
    pub fn resize_cache(&self, bytes: usize) {
        let cache = unpoisoned(self.shared.cache.lock());
        self.shared.cache_bytes.store(bytes, Ordering::Relaxed);
        cache.resize(bytes);
    }

    /// Opens the file at the path again, finished: once its writer finished it, or after it was
    /// replaced by a compacted copy. The recording and its cache are new; the query under way is
    /// cancelled, and the graph asks again for the same view. A live viewer's file that its writer
    /// hasn't finished is `Error::Unfinished`: the viewer reads it again where `release` let go of
    /// it, and carries on live. On another error the viewer keeps the recording it had, let go of
    /// where `release` let go of it.
    pub fn reopen(&self) -> Result<(), Error> {
        let _turn = unpoisoned(self.shared.turn.lock());
        let opened = (self.open)()?;
        let bytes = Releasable::new(Arc::clone(&opened));
        let cache = Cache::new(self.shared.cache_bytes.load(Ordering::Relaxed));
        let recording = match Recording::open(bytes.clone(), cache.clone()) {
            Ok(recording) => recording,
            Err(Error::Unfinished) => {
                let mut slot = self.shared.slot();
                if slot.facts.live && slot.released {
                    let live = unpoisoned(self.shared.bytes.lock());
                    live.take_back(opened);
                    slot.released = false;
                    drop(live);
                    drop(slot);
                    self.shared.wake.notify_all();
                    self.shared.ctx.request_repaint();
                }
                return Err(Error::Unfinished);
            }
            Err(e) => return Err(e),
        };
        let mut slot = self.shared.slot();
        *unpoisoned(self.shared.bytes.lock()) = bytes;
        let mut held = unpoisoned(self.shared.cache.lock());
        // `resize_cache` may have come meanwhile.
        cache.resize(self.shared.cache_bytes.load(Ordering::Relaxed));
        *held = cache;
        drop(held);
        slot.released = false;
        slot.put(recording);
        drop(slot);
        self.shared.wake.notify_all();
        self.shared.ctx.request_repaint();
        Ok(())
    }

    /// Reads the recording's annotations from `hand` and the files it includes in place of those
    /// it reads now; with None, the ones its file bundles. The recording is opened again over the
    /// same file and cache: its footer is read again, its blocks come from the cache. The query
    /// under way is cancelled and the graph asks again for the same view. It returns once the
    /// query thread has let go of the old recording, so a `recording` read and a query asked after
    /// it read the new annotations: call it off the UI thread. On an error the viewer keeps what
    /// it had: the sidecar's error, `Error::Unfinished` for a file its writer hasn't finished, or
    /// a read's for a viewer `release` let go of. Of two calls on two threads, or one and a
    /// `reopen`, the last to return is the one whose recording the viewer reads. `reopen` reads
    /// the bundled annotations again.
    pub fn annotate(&self, sidecar: Option<(&str, &[Included<'_>])>) -> Result<(), Error> {
        let _turn = unpoisoned(self.shared.turn.lock());
        let bytes = Arc::clone(&*unpoisoned(self.shared.bytes.lock()));
        let cache = unpoisoned(self.shared.cache.lock()).clone();
        let recording = Recording::open(bytes, cache)?;
        let recording = match sidecar {
            Some((hand, included)) => recording.with_sidecar(hand, included)?,
            None => recording,
        };
        let mut slot = self.shared.slot();
        let number = slot.put(recording);
        self.shared.wake.notify_all();
        self.shared.ctx.request_repaint();
        #[cfg(test)]
        {
            slot.annotating += 1;
        }
        // The wait lets go of the slot: frames read it meanwhile.
        while slot.replaced < number && !slot.stopped {
            slot = unpoisoned(self.shared.replaced.wait(slot));
        }
        Ok(())
    }

    /// Lets go of the file, as a compaction needs before it renames a copy over it: Windows
    /// refuses to rename over a file held open. The query under way is cancelled and none runs
    /// until `reopen`, which opens the file again; meanwhile the graph draws the answer it holds,
    /// moved to the window on screen, and a snapshot given to `update` waits too. What `recording`
    /// reads of the file fails until then.
    pub fn release(&self) {
        let bytes = {
            let mut slot = self.shared.slot();
            slot.released = true;
            slot.cancel_reads();
            Arc::clone(&*unpoisoned(self.shared.bytes.lock()))
        };
        // Waits for a read under way, then drops the opener's bytes: the file closes once
        // nothing else holds it.
        bytes.release();
    }

    /// The latest answer: the window's statistics, where the graph asks for them
    /// (`Graph::window_statistics`), then those of the stretch between the cursors
    /// (`Graph::cursor_statistics`), and the marker pages its `Extras` asked for.
    pub fn answer(&self) -> Option<Arc<Answer>> {
        self.shared
            .slot()
            .held
            .as_ref()
            .map(|h| Arc::clone(&h.answer))
    }

    /// Draws what `other` answered last until an answer of its own lands, for a host that puts this
    /// viewer in `other`'s place: the finished file of the recording that one followed, opened
    /// beside it, takes over with no empty frame between. Once this one has an answer, it does
    /// nothing.
    pub fn take_place_of(&self, other: &Self) {
        let held = other.shared.slot().held.clone();
        let mut slot = self.shared.slot();
        if slot.held.is_none() {
            slot.held = held.map(|held| Held {
                // Of no request of this one's.
                #[cfg(feature = "live")]
                generation: 0,
                ..held
            });
        }
    }

    /// Why the last snapshot could not be taken, or else why the last query failed, until one
    /// succeeds.
    pub fn failure(&self) -> Option<String> {
        let slot = self.shared.slot();
        slot.update_failure
            .clone()
            .or_else(|| slot.query_failure.clone())
    }

    /// Reads the recording, for what it says of the whole capture: `lost`, `gaps`, `sources`,
    /// `marker_count`. It waits while the query thread takes a snapshot, never for a query. Where
    /// a graph shapes it (`Graph::shaping`), it reads the recording moved as the graph last asked,
    /// from when the query thread has put that in place.
    pub fn recording<R>(&self, read: impl FnOnce(&Recording) -> R) -> R {
        read(&self.shared.read())
    }

    /// Value `v` of the analog `channel` with its unit, to the digits that the channel carries. None
    /// where there is no such channel or `v` isn't finite.
    #[cfg(feature = "decode")]
    pub fn valued(&self, channel: usize, v: f64) -> Option<String> {
        self.recording(|r| valued(r.channels().get(channel)?, v))
    }

    /// Asks `request`, replacing the one not yet started and cancelling the one running, a
    /// snapshot's follow-up or a request.
    pub(crate) fn request(&self, request: Request) -> u64 {
        let mut slot = self.shared.slot();
        slot.issued += 1;
        cancel(slot.running.as_ref());
        let request = Arc::new(request);
        slot.sent = Some(Arc::clone(&request));
        // The failure stays until an answer lands: only its clock starts again.
        slot.failure_seen = None;
        slot.gone = false;
        slot.pending = Some(Job {
            generation: slot.issued,
            request,
            cancel: Arc::new(AtomicBool::new(false)),
            held: None,
        });
        let generation = slot.issued;
        drop(slot);
        self.shared.wake.notify_all();
        generation
    }

    /// Has the query thread read the recording with each of `moves`' channels moved, in place of
    /// the moves it had (`Recording::moved`), before the next query. Cancels what runs, an edge
    /// search and a measurement too, and has the graph ask again. It doesn't wait.
    pub(crate) fn shape(&self, moves: impl Into<Moves>) {
        let mut slot = self.shared.slot();
        let moves = moves.into();
        slot.asked = Some(moves.clone());
        slot.moving = Some(moves);
        slot.seeks.cancel();
        #[cfg(feature = "decode")]
        {
            slot.smalls.cancel();
            slot.arounds.cancel();
            slot.pictures.cancel();
        }
        #[cfg(feature = "article")]
        slot.figures.cancel();
        slot.cancel_measure();
        cancel(slot.running.as_ref());
        slot.sent = None;
        drop(slot);
        self.shared.wake.notify_all();
    }

    /// Whether a graph shows any channel trimmed, which refuses its persistence view's fold, as a
    /// move does. The rows draw a trim themselves, so nothing else reads it.
    pub(crate) fn trims(&self, any: bool) {
        let mut slot = self.shared.slot();
        if slot.fold.trimmed == any {
            return;
        }
        slot.fold.trimmed = any;
        let moved = !slot.moves.is_empty();
        slot.fold.shaped(moved);
        drop(slot);
        self.shared.wake.notify_all();
    }

    /// The moves a graph last asked the recording read with; None until a graph shapes it.
    pub(crate) fn asked(&self) -> Option<Moves> {
        self.shared.slot().asked.clone()
    }

    /// How long, in seconds of egui's input time `now`, until the failed query is due to be
    /// asked again: `RETRY` after the first frame that saw it failed, which this notes. None
    /// while no query has failed, or one is waiting or runs, and where it failed for good.
    pub(crate) fn retry_in(&self, now: f64) -> Option<f64> {
        let mut slot = self.shared.slot();
        if slot.query_failure.is_none()
            || slot.gone
            || slot.pending.is_some()
            || slot.running.is_some()
        {
            return None;
        }
        let seen = *slot.failure_seen.get_or_insert(now);
        Some(seen + RETRY - now)
    }

    /// `annotate` calls that have asked for their recording, which then wait for it to be put in.
    #[cfg(test)]
    pub(crate) fn annotating(&self) -> u64 {
        self.shared.slot().annotating
    }

    /// Snapshots taken so far.
    #[cfg(test)]
    pub(crate) fn snapshots(&self) -> u64 {
        self.shared.slot().snapshots
    }

    /// Each answer held: its request's generation, and the newest then.
    #[cfg(test)]
    pub(crate) fn landed(&self) -> Vec<(u64, u64)> {
        self.shared.slot().landed.clone()
    }

    /// Answers the query thread extended.
    #[cfg(test)]
    pub(crate) fn extends(&self) -> u64 {
        self.shared.slot().extends
    }

    /// A request or a snapshot is waiting, a snapshot is being taken, or a query runs, a
    /// snapshot's follow-up included: the answer drawn may be older than what the graph asks.
    /// Once it is false, the answer is of the last snapshot given, unless `failure` says why
    /// not.
    pub fn busy(&self) -> bool {
        let slot = self.shared.slot();
        #[cfg(feature = "live")]
        if slot.snapshot.is_some() || slot.applying {
            return true;
        }
        slot.pending.is_some() || slot.running.is_some()
    }

    /// What `held` gives, and whether a request is waiting or runs, not a snapshot's follow-up:
    /// what the graph waits on before it asks again, so a pan doesn't cancel its own queries.
    /// Read under one lock: read apart, an answer landing between them leaves a frame with the
    /// answer before it and nothing under way, and it asks again for what has just landed.
    pub(crate) fn held_asking(&self) -> (Option<Held>, bool) {
        let slot = self.shared.slot();
        let asking = slot.pending.is_some() || (slot.running.is_some() && !slot.following);
        (slot.held.clone().or_else(|| slot.sketch.clone()), asking)
    }

    /// The graph's now, each frame, which a snapshot's follow-up ends a followed window at. It
    /// asks nothing.
    #[cfg(feature = "live")]
    pub(crate) fn set_now(&self, now: Option<i64>) {
        self.shared.slot().now = now;
    }

    /// The last request asked; None after a reopen, so the graph asks again.
    pub(crate) fn sent(&self) -> Option<Arc<Request>> {
        self.shared.slot().sent.clone()
    }

    /// The answer held, or before the first lands, the sketch drawn meanwhile.
    pub(crate) fn held(&self) -> Option<Held> {
        self.held_asking().0
    }

    /// Asks the query thread to find the edges `m`'s pulse lacks, replacing an ask not yet
    /// started and cancelling one under way. It runs before the next snapshot is taken and
    /// cancels nothing else. The ask's number, which `measured` gives the answer under.
    pub(crate) fn measure(&self, m: Measure) -> u64 {
        let mut slot = self.shared.slot();
        slot.measures += 1;
        slot.cancel_measure();
        let ask = slot.measures;
        slot.measure = Some((ask, m));
        drop(slot);
        self.shared.wake.notify_all();
        ask
    }

    /// Drops the ask not yet started and cancels the one under way.
    pub(crate) fn cancel_measure(&self) {
        self.shared.slot().cancel_measure();
    }

    /// Looks for an edge before any query, in the place of the last search `index` where that
    /// hasn't started.
    pub(crate) fn seek(&self, index: usize, seek: Seek) -> PendingSeek {
        let (send, answer) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let mut slot = self.shared.slot();
        if !slot.released && slot.replace.is_none() {
            slot.seeks.pending[index] = Some(SeekJob {
                seek,
                cancel: Arc::clone(&cancel),
                answer: send,
            });
        }
        drop(slot);
        self.shared.wake.notify_all();
        PendingSeek { answer, cancel }
    }

    /// What tells the recording read now from one with its channels moved otherwise, or another in
    /// its place: what was read of one says nothing of the other.
    #[cfg(feature = "decode")]
    pub(crate) fn read_as(&self) -> ReadAs {
        let slot = self.shared.slot();
        (self.id, slot.replaced, slot.moves.to_vec())
    }

    /// Told apart from every other viewer in the process.
    pub(crate) fn id(&self) -> u64 {
        self.id
    }

    /// What ask `ask` came to, once its measurement has ended.
    pub(crate) fn measured(&self, ask: u64) -> Option<Landed> {
        let slot = self.shared.slot();
        (slot.measured.as_ref()).and_then(|(a, m)| (*a == ask).then(|| m.clone()))
    }

    /// Measurements run so far, cancelled ones too.
    #[cfg(test)]
    pub(crate) fn measure_runs(&self) -> u64 {
        self.shared.slot().measure_runs
    }

    /// Measurements asked so far: the last one's ask.
    #[cfg(test)]
    pub(crate) fn measure_asks(&self) -> u64 {
        self.shared.slot().measures
    }

    /// The ask whose measurement landed last, and whether it measured.
    #[cfg(test)]
    pub(crate) fn measure_landed(&self) -> Option<(u64, bool)> {
        let slot = self.shared.slot();
        (slot.measured.as_ref()).map(|(a, l)| (*a, matches!(l, Landed::Measured(_))))
    }

    /// Sketches held so far.
    #[cfg(test)]
    pub(crate) fn sketches(&self) -> u64 {
        self.shared.slot().sketches
    }

    /// Makes no sketch from now on, so the viewer holds nothing until an answer lands.
    #[cfg(test)]
    pub(crate) fn no_sketch(&self) {
        self.shared.slot().no_sketch = true;
    }

    pub(crate) fn facts(&self) -> Facts {
        self.shared.slot().facts.clone()
    }

    #[cfg(test)]
    pub(crate) fn with_opener(
        ctx: &egui::Context,
        open: Opener,
        cache_bytes: usize,
    ) -> Result<Self, Error> {
        Self::opened(ctx, open, cache_bytes, None)
    }

    /// `with_opener`, the annotations read from the hand-written file `hand`.
    #[cfg(test)]
    pub(crate) fn annotated_with_opener(
        ctx: &egui::Context,
        open: Opener,
        cache_bytes: usize,
        hand: &str,
    ) -> Result<Self, Error> {
        Self::opened(ctx, open, cache_bytes, Some((hand, &[])))
    }

    /// About the bytes the recording's cache holds.
    #[cfg(test)]
    pub(crate) fn cached(&self) -> usize {
        unpoisoned(self.shared.cache.lock()).bytes()
    }

    #[cfg(test)]
    pub(crate) fn runs(&self) -> u64 {
        self.shared.slot().runs
    }

    /// A query is running.
    #[cfg(test)]
    pub(crate) fn started(&self) -> bool {
        self.shared.slot().running.is_some()
    }

    /// The query running has been cancelled.
    #[cfg(test)]
    pub(crate) fn cancelled(&self) -> bool {
        let slot = self.shared.slot();
        (slot.running.as_ref()).is_some_and(|c| c.load(Ordering::Relaxed))
    }

    /// The query thread waits with nothing to run, or with the file let go of, and no recording
    /// waiting to be put in place: it runs nothing more until a request, a snapshot, a reopen, an
    /// annotate or a release, and while the file is let go of, until a reopen or an annotate.
    #[cfg(test)]
    pub(crate) fn idle(&self) -> bool {
        let slot = self.shared.slot();
        // Still set while the thread wakes for what was asked since.
        let asked = slot.moving.is_some() || slot.pending.is_some() || slot.fold.due();
        slot.idle && slot.replace.is_none() && (slot.released || !asked)
    }

    /// The query thread has taken a snapshot and puts it in place, once no read of the recording
    /// holds it.
    #[cfg(all(test, feature = "live"))]
    pub(crate) fn applying(&self) -> bool {
        self.shared.slot().applying
    }

    /// `release` has let go of the file, its query under way cancelled.
    #[cfg(test)]
    pub(crate) fn released(&self) -> bool {
        self.shared.slot().released
    }

    /// Requests asked so far.
    #[cfg(test)]
    pub(crate) fn issued(&self) -> u64 {
        self.shared.slot().issued
    }
}

impl Drop for Viewer {
    fn drop(&mut self) {
        let mut slot = self.shared.slot();
        slot.stopped = true;
        slot.cancel_reads();
        drop(slot);
        self.shared.wake.notify_all();
    }
}

/// The query thread: a new recording or snapshot first, then the newest request. After each
/// snapshot it answers the newest request again at once, whatever its window, with no frame's
/// asking, extending the answer held for it. Each job but the query is handed the slot's guard,
/// its work taken out of the slot, and hands it back held. It lets go of the guard while it holds
/// the recording's lock, so a frame taking the slot never waits on a job's work.
fn answer(shared: &Shared) {
    loop {
        let (job, live) = {
            let mut slot = shared.slot();
            loop {
                if slot.stopped {
                    return;
                }
                if slot.released && slot.replace.is_none() {
                    #[cfg(test)]
                    {
                        slot.idle = true;
                    }
                    slot = unpoisoned(shared.wake.wait(slot));
                    #[cfg(test)]
                    {
                        slot.idle = false;
                    }
                    continue;
                }
                if let Some((number, recording)) = slot.replace.take() {
                    slot = replace_job(shared, slot, number, recording);
                    continue;
                }
                if let Some(moves) = slot.moving.take() {
                    slot = shape_job(shared, slot, moves);
                    continue;
                }
                if let Some(seek) = slot.seeks.pending.iter_mut().find_map(Option::take) {
                    slot = seek_job(shared, slot, seek);
                    continue;
                }
                if let Some((ask, m)) = slot.measure.take() {
                    slot = measure_job(shared, slot, ask, m);
                    continue;
                }
                #[cfg(feature = "live")]
                if slot.snapshot.is_some() || slot.notes.1 {
                    let snapshot = slot.snapshot.take();
                    let follow_up;
                    (slot, follow_up) = snapshot_job(shared, slot, snapshot);
                    if let Some(job) = follow_up {
                        break (job, true);
                    }
                    continue;
                }
                if let Some(job) = slot.pending.take() {
                    slot.running = Some(Arc::clone(&job.cancel));
                    break (job, slot.facts.live);
                }
                #[cfg(feature = "decode")]
                if slot.arounds.waits() {
                    slot = aside::aside_job::<around::Ask>(shared, slot);
                    continue;
                }
                #[cfg(feature = "decode")]
                if slot.smalls.waits() {
                    slot = aside::aside_job::<small::Ask>(shared, slot);
                    continue;
                }
                #[cfg(feature = "decode")]
                if slot.pictures.waits() {
                    slot = aside::aside_job::<picture::Ask>(shared, slot);
                    continue;
                }
                #[cfg(feature = "article")]
                if slot.figures.waits() {
                    slot = aside::aside_job::<figures::Ask>(shared, slot);
                    continue;
                }
                if slot.fold.due() {
                    slot = fold::fold_job(shared, slot);
                    continue;
                }
                #[cfg(test)]
                {
                    slot.idle = true;
                }
                slot = match slot.due_in() {
                    None => unpoisoned(shared.wake.wait(slot)),
                    Some(wait) => {
                        let woken = shared.wake.wait_timeout(slot, wait);
                        unpoisoned(woken).0
                    }
                };
                #[cfg(test)]
                {
                    slot.idle = false;
                }
            }
        };
        query_job(shared, job, live);
    }
}

/// Puts `recording`, the slot's `replace` numbered `number`, in place of the recording the viewer
/// reads, with its facts, moved as the one it replaces was. Where it can't be, it goes in unmoved
/// and the graph asks for its moves again.
fn replace_job<'s>(
    shared: &'s Shared,
    mut slot: MutexGuard<'s, Slot>,
    number: u64,
    recording: Recording,
) -> MutexGuard<'s, Slot> {
    let moves = slot.moves.clone();
    let shaped = slot.asked.is_some();
    drop(slot);
    let (recording, moved) = match moves.is_empty() {
        true => (recording, true),
        false => match moves.of(&recording) {
            Ok(r) => (r, true),
            Err(_) => (recording, false),
        },
    };
    let read = match moved {
        true => &moves[..],
        false => &[],
    };
    let facts = Facts::of(&recording, None, false, shaped.then_some(read));
    *shared.write() = recording;
    slot = shared.slot();
    if !moved {
        (slot.moves, slot.asked) = (Moves::default(), Some(Moves::default()));
    }
    slot.facts = facts;
    slot.update_failure = None;
    slot.fold.replaced();
    slot.replaced = number;
    shared.replaced.notify_all();
    slot
}

/// Puts the recording the viewer reads in place moved by `moves`, with its facts.
fn shape_job<'s>(
    shared: &'s Shared,
    mut slot: MutexGuard<'s, Slot>,
    moves: Moves,
) -> MutexGuard<'s, Slot> {
    let live = slot.facts.live;
    let notes = slot.noted();
    drop(slot);
    let moved = {
        let _span = tracing::debug_span!("shape job").entered();
        let recording = moves.of(&shared.read());
        recording.map(|r| {
            let facts = Facts::of(&r, notes.as_deref(), live, Some(&moves[..]));
            *shared.write() = r;
            facts
        })
    };
    slot = shared.slot();
    match moved {
        Ok(facts) => {
            slot.facts = facts;
            slot.fold.shaped(!moves.is_empty());
            slot.moves = moves;
        }
        Err(e) => slot.update_failure = Some(e.to_string()),
    }
    shared.ctx.request_repaint();
    slot
}

/// Measures the pulse `m` that ask `ask` wants measured, and lands it unless it is cancelled.
fn measure_job<'s>(
    shared: &'s Shared,
    mut slot: MutexGuard<'s, Slot>,
    ask: u64,
    m: Measure,
) -> MutexGuard<'s, Slot> {
    let cancel = Arc::new(AtomicBool::new(false));
    slot.measuring = Some((ask, Arc::clone(&cancel)));
    drop(slot);
    let done = {
        let _span = tracing::debug_span!("measure", channel = m.channel).entered();
        let recording = shared.read();
        catch_unwind(AssertUnwindSafe(|| measure(&recording, &m, &cancel)))
    };
    slot = shared.slot();
    slot.measuring = None;
    #[cfg(test)]
    {
        slot.measure_runs += 1;
    }
    // A cancelled measurement lands nothing; one that fails lands as failed, so the graph stops
    // waiting on it, and the row's own query reports why.
    if !cancel.load(Ordering::Relaxed) {
        let landed = match done {
            Ok(Ok(Some(found))) => Landed::Measured(found),
            Ok(Ok(None)) => Landed::Outside,
            _ => Landed::Failed,
        };
        slot.measured = Some((ask, landed));
        shared.ctx.request_repaint();
    }
    slot
}

/// Applies `snapshot`, where there is one, to the recording the viewer reads, and reads its facts
/// again, the annotations given for it with them. Where it applies and no request waits, the newest
/// request again, of the new snapshot, to run next (`Slot::again`).
#[cfg(feature = "live")]
fn snapshot_job<'s>(
    shared: &'s Shared,
    mut slot: MutexGuard<'s, Slot>,
    snapshot: Option<Snapshot>,
) -> (MutexGuard<'s, Slot>, Option<Job>) {
    slot.applying = true;
    slot.notes.1 = false;
    let notes = slot.noted();
    let newer = snapshot.is_some();
    let moves = slot.asked.is_some().then(|| slot.moves.clone());
    drop(slot);
    let updated = {
        let _span = tracing::debug_span!("snapshot").entered();
        let mut recording = shared.write();
        snapshot
            .map_or(Ok(()), |s| recording.update(s))
            .map(|()| Facts::of(&recording, notes.as_deref(), true, moves.as_deref()))
    };
    slot = shared.slot();
    slot.applying = false;
    match updated {
        Ok(facts) => {
            slot.facts = facts;
            #[cfg(test)]
            {
                slot.snapshots += u64::from(newer);
            }
            if newer {
                slot.update_failure = None;
            }
            // A request waiting runs next, of the new snapshot.
            if slot.pending.is_none()
                && let Some(job) = slot.again()
            {
                slot.running = Some(Arc::clone(&job.cancel));
                slot.following = true;
                return (slot, Some(job));
            }
        }
        Err(e) => slot.update_failure = Some(e.to_string()),
    }
    (slot, None)
}

/// Answers `job`: a sketch first where nothing is held yet, then its query, extended from the
/// answer held where it can be; landed unless it was cancelled or a newer request issued meanwhile.
fn query_job(shared: &Shared, job: Job, live: bool) {
    // Nothing held yet for this recording: a sketch from its coarsest levels first, which a
    // finished file's footer holds, so a frame draws while the query reads what it needs.
    let (unsketched, notes) = {
        let slot = shared.slot();
        (slot.held.is_none() && !slot.no_sketch, slot.noted())
    };
    if unsketched {
        sketch(shared, &job, live);
    }
    let answered = {
        let _span = tracing::debug_span!("query job", generation = job.generation).entered();
        let recording = shared.read();
        let query = job.request.query(recording.extent().as_ref(), live);
        catch_unwind(AssertUnwindSafe(|| {
            let extended = match &job.held {
                Some(h) => recording.extend(&h.answer, &h.query, &query, &job.cancel)?,
                None => None,
            };
            let from_held = extended.is_some();
            let maps = (job.request.channels.iter())
                .map(|&c| recording.mapping(c).unwrap_or(Mapping::IDENTITY))
                .collect();
            match extended {
                Some(answer) => Ok(answer),
                None => recording.query(&query, &job.cancel),
            }
            .and_then(|mut answer| {
                if let Some(notes) = notes.filter(|notes| notes.annotated()) {
                    // The annotations alone: over the same window and columns, no channel's data.
                    let mut of_them = Query::new(query.window.clone(), query.columns);
                    (of_them.markers, of_them.aligned) = (query.markers.clone(), query.aligned);
                    (of_them.markers.list, of_them.markers.successor_of) = (None, None);
                    let theirs = notes.query(&of_them, &job.cancel)?.markers;
                    put_beside(&mut answer.markers, theirs);
                }
                Ok((answer, query, maps, from_held))
            })
        }))
    };
    let mut slot = shared.slot();
    slot.running = None;
    slot.following = false;
    #[cfg(test)]
    {
        slot.runs += 1;
        slot.extends += u64::from(matches!(answered, Ok(Ok((_, _, _, true)))));
    }
    let answered = answered.map(|a| a.map(|(answer, query, maps, _)| (answer, query, maps)));
    if slot.land(job, answered) {
        drop(slot);
        shared.ctx.request_repaint();
    }
}

/// Puts `theirs`, the annotations given for a recording being written, beside its `own`, which
/// paint nothing.
fn put_beside(own: &mut MarkerAnswer, theirs: MarkerAnswer) {
    own.window.total += theirs.window.total;
    own.window.entries.extend(theirs.window.entries);
    (own.window.entries).sort_by(|a, b| notes::by_time(&a.annotation, &b.annotation));
    own.paints = theirs.paints;
    let anywhere = own.notes_anywhere.zip(theirs.notes_anywhere);
    own.notes_anywhere = anywhere.map(|(own, theirs)| own || theirs);
}

/// `m`'s pulse with the edges it lacks found in `r`, the span its channel is known over around
/// `m.tick` and the gaps bounding that span. None where the channel isn't known at `m.tick`: a
/// column its data starts in is drawn from there, and its first ticks lie outside it.
fn measure(r: &Recording, m: &Measure, cancel: &AtomicBool) -> Result<Option<Measured>, Error> {
    let place = r.known(m.channel)?;
    if known_spans(&place, m.tick, m.tick.saturating_add(1)).is_empty() {
        return Ok(None);
    }
    let known = probe::known_span(&place, Some(m.tick)).ok_or(Error::NoChannel(m.channel))?;
    let pulse = probe::complete_pulse(r, m.channel, &m.pulse, m.after, known, cancel)?;
    let gaps = match place {
        ChannelPlace::Digital { gaps, .. } => gaps,
        ChannelPlace::Analog { .. } => &[],
    };
    let lost = (
        gaps.iter().any(|g| g.to == known.start.axis),
        gaps.iter().any(|g| g.from == known.end.axis),
    );
    Ok(Some(Measured {
        channel: m.channel,
        pulse,
        known,
        lost,
        length: r.length(),
    }))
}

/// The sketch of `job`'s request, held for frames to draw until an answer lands, unless the job
/// was cancelled or a newer request issued meanwhile. Its window is resolved against the data's
/// extent, which the sketch reads without the markers.
fn sketch(shared: &Shared, job: &Job, live: bool) {
    let sketched = {
        let _span = tracing::debug_span!("sketch job", generation = job.generation).entered();
        let recording = shared.read();
        catch_unwind(AssertUnwindSafe(|| {
            let extent = recording.sketch(&Query::default(), &job.cancel)?.extent;
            let query = job.request.query(extent.as_ref(), live);
            recording
                .sketch(&query, &job.cancel)
                .map(|answer| (answer, query))
        }))
    };
    let Ok(Ok((answer, query))) = sketched else {
        return;
    };
    let mut slot = shared.slot();
    if job.cancel.load(Ordering::Relaxed) || job.generation != slot.issued || slot.held.is_some() {
        return;
    }
    slot.sketch = Some(Held {
        maps: vec![Mapping::IDENTITY; job.request.channels.len()].into(),
        wholes: wholes(&job.request, &answer),
        request: Arc::clone(&job.request),
        moves: slot.moves.clone(),
        #[cfg(feature = "live")]
        generation: job.generation,
        query: Arc::new(query),
        answer: Arc::new(answer),
    });
    #[cfg(test)]
    {
        slot.sketches += 1;
    }
    drop(slot);
    shared.ctx.request_repaint();
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    use escapement_tickwave_view::format::mapping::Mapping;
    use escapement_tickwave_view::format::model::Ratio;
    use escapement_tickwave_view::{Cache, MarkerQuery, Recording};

    use super::{Facts, Held, Job, Moves, Request, Seeks, Slot};
    use crate::Window;

    fn slot(issued: u64, held: Option<Held>) -> Slot {
        Slot {
            issued,
            pending: None,
            running: None,
            following: false,
            #[cfg(feature = "live")]
            applying: false,
            sent: None,
            #[cfg(feature = "live")]
            now: None,
            held,
            sketch: None,
            query_failure: None,
            gone: false,
            failure_seen: None,
            update_failure: None,
            #[cfg(feature = "live")]
            snapshot: None,
            #[cfg(feature = "live")]
            notes: (None, false),
            replace: None,
            asked: None,
            moving: None,
            moves: Moves::default(),
            replaces: 0,
            replaced: 0,
            facts: Facts {
                timebase: Ratio::ONE,
                step: Ratio::ONE,
                steps: Arc::new([]),
                channels: Arc::new([]),
                shown: Arc::new([]),
                markers: false,
                live: true,
                length: 0,
                extent: None,
                roles: Arc::new([]),
                stored: None,
                overlays: Arc::new([]),
                spans: None,
            },
            snapshots: 0,
            runs: 0,
            landed: Vec::new(),
            extends: 0,
            sketches: 0,
            annotating: 0,
            idle: false,
            no_sketch: false,
            released: false,
            seeks: Seeks::default(),
            #[cfg(feature = "decode")]
            smalls: Default::default(),
            #[cfg(feature = "decode")]
            arounds: Default::default(),
            #[cfg(feature = "decode")]
            pictures: Default::default(),
            #[cfg(feature = "article")]
            figures: Default::default(),
            measure: None,
            measuring: None,
            measured: None,
            measures: 0,
            measure_runs: 0,
            #[cfg(feature = "live")]
            finished_live: false,
            stopped: false,
            fold: Default::default(),
        }
    }

    /// An extend of the answer held for generation 1 that finishes, not cancelled, once
    /// generation 2 has been asked: what it answers is not held, and the next answer for 2 is.
    #[test]
    fn an_extend_never_overwrites_the_answer_to_a_newer_request() {
        let rec = Recording::open(
            Arc::new(crate::tests::fixture().write()),
            Cache::new(1 << 20),
        )
        .unwrap();
        let request = |window| Request {
            window,
            now: None,
            columns: 16,
            channels: vec![crate::tests::I],
            flags: Vec::new(),
            strip: None,
            fallbacks: Vec::new(),
            measures_window: true,
            stretch: None,
            markers: MarkerQuery::default(),
        };
        let answer = |r: &Request| {
            let q = r.query(rec.extent().as_ref(), true);
            let a = rec.query(&q, &AtomicBool::new(false)).unwrap();
            (a, q)
        };
        let follow = Arc::new(request(Window::Follow { span: 1_000_000 }));
        let (a, q) = answer(&follow);
        let held = Held {
            request: Arc::clone(&follow),
            moves: Moves::default(),
            generation: 1,
            query: Arc::new(q.clone()),
            wholes: super::wholes(&follow, &a),
            answer: Arc::new(a.clone()),
            maps: Arc::new([Mapping::IDENTITY]),
        };
        let mut s = slot(2, Some(held.clone()));
        let extend = Job {
            generation: 1,
            request: Arc::clone(&follow),
            cancel: Arc::new(AtomicBool::new(false)),
            held: Some(held),
        };
        assert!(!s.land(extend, Ok(Ok((a, q, Arc::new([Mapping::IDENTITY]))))));
        assert_eq!(s.held.as_ref().map(|h| h.generation), Some(1));
        assert!(s.landed.is_empty());
        let pan = Arc::new(request(Window::At(0..1_000_000)));
        let (b, r) = answer(&pan);
        let job = Job {
            generation: 2,
            request: Arc::clone(&pan),
            cancel: Arc::new(AtomicBool::new(false)),
            held: None,
        };
        assert!(s.land(job, Ok(Ok((b, r, Arc::new([Mapping::IDENTITY]))))));
        assert_eq!(s.held.as_ref().map(|h| h.generation), Some(2));
        assert_eq!(s.landed, [(2, 2)]);
    }
}

#[cfg(test)]
mod wholes {
    use std::sync::atomic::AtomicBool;

    use escapement_tickwave_view::format::mapping::Mapping;
    use escapement_tickwave_view::{Cache, Recording};

    use super::*;
    use crate::tests::{EN, OVERLAID, OVERLAID_LENGTH, POWER, V3, V5};

    /// The whole range held for a channel is its strip's or fallback's columns' least and
    /// greatest finite value, as the graph folded them at each frame, and reaches zero only where
    /// the graph asks.
    #[test]
    fn the_whole_range_held_is_its_columns_least_and_greatest() {
        let rec = Recording::open(Arc::new(OVERLAID.to_vec()), Cache::new(1 << 20)).unwrap();
        let request = Request {
            window: Window::At(0..OVERLAID_LENGTH),
            now: None,
            columns: 16,
            channels: vec![V5],
            flags: Vec::new(),
            strip: Some((V5, 64)),
            fallbacks: vec![(V3, 64), (POWER, 64)],
            measures_window: true,
            stretch: None,
            markers: MarkerQuery::default(),
        };
        let query = request.query(rec.extent().as_ref(), false);
        let answer = rec.query(&query, &AtomicBool::new(false)).unwrap();
        let held = Held {
            wholes: wholes(&request, &answer),
            request: Arc::new(request),
            moves: Moves::default(),
            #[cfg(feature = "live")]
            generation: 1,
            query: Arc::new(query),
            answer: Arc::new(answer.clone()),
            maps: Arc::new([Mapping::IDENTITY; 3]),
        };
        let by_hand = |over: &StripAnswer| {
            let Drawn::Analog { columns, .. } = &over.channel else {
                panic!("not analog");
            };
            let finite = |v: &[f64]| {
                v.iter()
                    .copied()
                    .filter(|v| v.is_finite())
                    .collect::<Vec<_>>()
            };
            let lo = finite(&columns.min)
                .into_iter()
                .fold(f64::INFINITY, f64::min);
            let hi = finite(&columns.max)
                .into_iter()
                .fold(f64::NEG_INFINITY, f64::max);
            ValueRange { lo, hi }
        };
        let strips = [
            (V5, answer.strip.as_ref().unwrap()),
            (V3, &answer.fallbacks[0]),
            (POWER, &answer.fallbacks[1]),
        ];
        for (c, over) in strips {
            let want = by_hand(over);
            assert_eq!(raw_whole(&held, c, false), Some(want), "channel {c}");
            let zero = ValueRange {
                lo: want.lo.min(0.0),
                hi: want.hi.max(0.0),
            };
            assert_eq!(raw_whole(&held, c, true), Some(zero), "channel {c}");
        }
        // V5's values lie above zero: reaching zero moves its least.
        assert_ne!(raw_whole(&held, V5, true), raw_whole(&held, V5, false));
        assert_eq!(raw_whole(&held, EN, false), None, "asked of neither");
    }
}
