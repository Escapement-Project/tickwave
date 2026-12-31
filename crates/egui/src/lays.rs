//! The persistence views a reader sets up over a recording (`Lays`): which there are and which one
//! shows, what the recording has for them to be taken at, and what each frame of the one that shows
//! goes on from. The graph draws it (`Graph::lays`), and the shelf's foot opens it.

mod marks;
mod offer;
mod pictures;

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::TextureHandle;
use escapement_tickwave_present::persistence::{
    Anchor, By, Channel, Decoder, Holds, Noted, USUAL_OF, Usual, View, Views,
};
use escapement_tickwave_view::format::annotations::persistence::{
    Edge, Persistence as Table, SpanOf,
};
use escapement_tickwave_view::pairs::{EdgeKind, PairEnd, PairReader};
use escapement_tickwave_view::persistence::Persistence;
use escapement_tickwave_view::{ChannelInfo, ChannelKind, Recording};
use escapement_tickwave_words::tr;

use crate::layout::Name;
use crate::viewer::{Alone, Facts, Folding, Viewer, insist};
use crate::{Cursors, ViewState, Window};
use marks::Marks;
use offer::Offer;
use pictures::{Pictured, Pictures, Taken};

/// How soon a view of a recording still being written is folded again as that grows, at least, and
/// how many times what the last fold took.
const GROWS: Duration = Duration::from_secs(1);
const SPARES: u32 = 4;
/// About how many edges are read between two looks at whether to go on.
const STRETCH: u64 = 1 << 13;

/// The persistence views of a recording as a reader sets them up, which a host owns, one for each
/// recording it shows, and gives to its `Graph` and its `Shelf`. Those the recording's file declares
/// come with `read`; what Save is to write is `written`.
#[derive(Default)]
pub struct Lays {
    views: Views,
    holds: Holds,
    /// The channels `holds` was filled from, and the names given for them.
    seen: Option<Seen>,
    /// Each kind of note's starts and lengths.
    spans: BTreeMap<String, Vec<(i64, i64)>>,
    /// How often `noted` was given them.
    noted: u64,
    /// The table that shows.
    now: Option<Resolved>,
    /// How long the recording is, as `recorded` took it.
    length: i64,
    measuring: Option<Measuring>,
    /// The channels of a recording still being written, with nothing on them.
    #[cfg(feature = "live")]
    over: Option<Recording>,
    /// How many each view took as it was last folded, by its id.
    counted: BTreeMap<String, Counted>,
    said: Option<LaySaid>,
    grown: Grown,
    pictures: Pictures,
    marks: Marks,
    offer: Offer,
    /// The view that `plot`, `strip` and `cursors` are of.
    of: Option<String>,
    /// The window around each occurrence, and the part of the recording they come from.
    pub(crate) plot: ViewState,
    pub(crate) strip: ViewState,
    pub(crate) cursors: Cursors,
}

/// How many a view took, what `Lays::held` was then, and what it was taken at, over which part.
struct Counted {
    n: u64,
    held: u64,
    of: (Anchor, Option<SpanOf>),
}

/// What a host is to tell the reader (`Lays::take_said`).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LaySaid {
    /// A recording's file holds no more views.
    Full,
}

type Seen = (Arc<[ChannelInfo]>, Vec<(usize, String)>);

/// The edges of a channel as a thread reads them, and those it has.
type Measuring = (String, Edge, Alone<(i64, i64)>, Vec<(i64, i64)>);

/// A table with its channels by their place in the recording, or why it has none.
struct Resolved {
    of: Table,
    table: Result<Arc<Persistence>, String>,
}

/// What a frame of the view that shows goes by.
pub(crate) struct Laying {
    /// Its table; Err, in words, where the recording can't have it.
    pub table: Result<Arc<Persistence>, String>,
    /// Its window is still to come.
    pub waits: bool,
    /// The window it goes back to, and how far that may go.
    pub home: Range<i64>,
    pub reach: Range<i64>,
}

/// The recording as the fold last took it: its length and the notes given for it.
#[derive(Default)]
struct Grown {
    stood: (i64, u64),
    since: Option<Instant>,
    took: Option<Duration>,
}

/// Whether `a` and `b` differ in no more than the window around each occurrence.
fn alike(a: &Table, b: &Table) -> bool {
    let mut b = b.clone();
    b.around = a.around;
    *a == b
}

/// The part of `whole` that `within` has, None where that is all of it or nothing.
pub(crate) fn part_of(whole: &Range<i64>, within: &Range<i64>) -> Option<(i64, i64)> {
    let (from, to) = (within.start.max(whole.start), within.end.min(whole.end));
    (from < to && (from, to) != (whole.start, whole.end)).then_some((from, to))
}

/// `w` as a table's window, which holds the occurrence.
fn around(w: &Range<i64>) -> (i64, i64) {
    (w.start.min(0), w.end.max(1))
}

impl Lays {
    /// Takes in the views the recording's file has now, as `format::annotations::persistences`
    /// reads them. What the reader has changed stays.
    pub fn read(&mut self, filed: Vec<Table>) {
        self.views.read(filed);
    }

    /// Goes on from the views `of` has, over the file's own as `read` gave them.
    pub fn carry(&mut self, of: &Self) {
        let mut views = of.views.clone();
        views.read(self.views.filed().to_vec());
        self.views = views;
    }

    /// The recording's file has been written, and `filed` are the views it has now.
    pub fn saved(&mut self, filed: Vec<Table>) {
        self.views.saved(filed);
    }

    /// The views the recording's file has.
    pub fn filed(&self) -> &[Table] {
        self.views.filed()
    }

    /// Goes on from the views `mine` that `written` gave where the file had `then`, over those it has
    /// now: with the file's own as both, all is as saved.
    pub fn resume(&mut self, then: Vec<Table>, mine: Vec<Table>) {
        self.views.resume(then, mine);
    }

    /// The views the reader has only opened, which `written` leaves out.
    pub fn opened(&self) -> Vec<Table> {
        self.views.opened()
    }

    /// Takes in what `opened` gave of another, as the same recording is read anew.
    pub fn open(&mut self, tables: Vec<Table>) {
        self.views.open(tables);
    }

    /// Takes in the notes there are, in order of time: each one's kind, the channels it names, and
    /// where it is.
    pub fn noted<'n>(
        &mut self,
        notes: impl IntoIterator<Item = (&'n str, &'n [String], Range<i64>)>,
    ) {
        (self.holds.noted, self.spans) = (Vec::new(), BTreeMap::new());
        self.noted += 1;
        for (kind, channels, at) in notes {
            let spans = self.spans.entry(kind.to_owned()).or_default();
            spans.push((at.start, at.end - at.start));
            let noted = &mut self.holds.noted;
            let place = noted.iter().position(|n| n.kind == kind);
            let place = place.unwrap_or_else(|| {
                noted.push(Noted {
                    kind: kind.to_owned(),
                    ..Noted::default()
                });
                noted.len() - 1
            });
            let of = &mut noted[place];
            of.count += 1;
            for c in channels {
                if !of.channels.contains(c) {
                    of.channels.push(c.clone());
                }
            }
        }
    }

    /// Takes in the channels of `viewer`'s recording, shown under `names`.
    pub(crate) fn recorded(&mut self, viewer: &Viewer, names: &[(usize, &str)]) {
        let facts = viewer.facts();
        self.length = facts.length;
        let same = |(channels, under): &Seen| {
            let under = under.iter().map(|(c, name)| (*c, name.as_str()));
            Arc::ptr_eq(channels, &facts.channels) && under.eq(names.iter().copied())
        };
        if !self.seen.as_ref().is_some_and(same) {
            self.holds.channels = channels(viewer, &facts, names);
            let names = names.iter().map(|(c, name)| (*c, (*name).to_owned()));
            self.seen = Some((Arc::clone(&facts.channels), names.collect()));
        }
    }

    /// Takes in what each decoder has found so far.
    pub(crate) fn decoded(&mut self, decoders: Vec<Decoder>) {
        self.holds.decoders = decoders;
    }

    /// Whether there is anything to lay over itself: a view, a digital channel, or an item or a note
    /// with a kind.
    pub fn any(&self, viewer: &Viewer) -> bool {
        let digital = |f: &Facts| {
            let mut all = f.channels.iter();
            all.any(|c| matches!(c.kind, ChannelKind::Digital))
        };
        !self.views.list().is_empty()
            || !self.holds.noted.is_empty()
            || digital(&viewer.facts())
            || (self.holds.decoders.iter()).any(|d| d.kinds.iter().any(|(_, n)| *n > 0))
    }

    /// Whether a view may be taken at `at`, as far as the graph has drawn what there is: an edge of a
    /// digital channel, or a kind of what was decoded or noted that there are several of.
    pub fn offers(&self, at: &Anchor) -> bool {
        match at {
            Anchor::Edge { channel, .. } => self.holds.wires().any(|w| w.name == *channel),
            _ => self.holds.kinds().contains(at),
        }
    }

    /// What a view taken at `at` is at: "every rise of SCL".
    pub fn every(&self, at: &Anchor, by: By) -> String {
        self.holds.every(at, by)
    }

    /// What a picture of the view that shows says it is: "At every rise of SCL".
    pub fn said(&self, by: By) -> Option<String> {
        Some(self.holds.said(self.table()?, by))
    }

    /// The id of the view that shows, None for the timeline.
    pub fn shown(&self) -> Option<&str> {
        self.views.shown().map(|v| v.table.id.as_str())
    }

    /// The view that shows, as the reader has it now.
    pub fn table(&self) -> Option<&Table> {
        self.views.shown().map(|v| &v.table)
    }

    /// How much a recording `length` ticks long holds of what a view at `at` may take: where it's
    /// another, so may the view's count be.
    fn held(&self, at: &Anchor, length: i64) -> u64 {
        let n = match at {
            Anchor::Edge { .. } => Some(length.cast_unsigned()),
            Anchor::Decoded { analysis, kind } => {
                let decoder = (self.holds.decoders.iter()).find(|d| d.id == *analysis);
                decoder.and_then(|d| Some(d.kinds.iter().find(|(k, _)| k == kind)?.1))
            }
            Anchor::Kind { kind } => {
                let noted = self.holds.noted.iter().find(|n| n.kind == *kind);
                noted.map(|n| n.count)
            }
            _ => None,
        };
        n.unwrap_or(0)
    }

    /// What the view that shows, or that a press goes to, is called, and how many it took, None where
    /// the recording has come to hold others since.
    pub fn named(&self, by: By) -> Option<(String, Option<u64>)> {
        let table = &self.views.latest()?.table;
        let counted = self.counted.get(&table.id);
        let stands = |c: &&Counted| {
            let held = self.shown().is_some() || c.held == self.held(&table.anchor, self.length);
            held && c.of.0 == table.anchor && c.of.1 == table.span
        };
        let count = counted.filter(stands).map(|c| c.n);
        let name = match (&table.label, count) {
            (None, Some(n)) => self.holds.many(&table.anchor, n, by),
            _ => self.holds.named(table, by),
        };
        Some((name, count))
    }

    /// Shows the view `id`, or the timeline with None. Whether there is one of that id.
    pub fn show(&mut self, id: Option<&str>) -> bool {
        self.views.show(id)
    }

    /// Goes to the view that showed last, or back from it to the timeline. The first there is opens
    /// on a clock, over `within` where that is given.
    pub fn toggle(&mut self, within: Option<Range<i64>>) {
        if self.shown().is_some() {
            self.views.show(None);
        } else if let Some(id) = self.views.latest().map(|v| v.table.id.clone()) {
            self.views.show(Some(&id));
        } else if let Some(at) = self.holds.first() {
            self.lay(&at, within);
        }
    }

    /// Shows the view taken at `at`: the one there is, else a new one; or with `within` one of that
    /// stretch of the recording.
    pub fn lay(&mut self, at: &Anchor, within: Option<Range<i64>>) {
        let within = within.and_then(|w| part_of(&(0..self.length), &w));
        if !self.views.lay(&self.holds, at, within) {
            self.said = Some(LaySaid::Full);
        }
    }

    /// Takes the view that shows away, for the timeline.
    pub fn take_away(&mut self) {
        self.views.take_away();
    }

    /// Every view as the reader has it now, for `put_back`; None while the window of the one that shows
    /// is to come.
    pub fn kept(&self) -> Option<&[View]> {
        let waits = self.views.shown().is_some_and(View::waits);
        (!waits).then(|| self.views.list())
    }

    /// Has the views that a change left as `left` be as they were before it, `then`; any opened since
    /// stay. One that comes back, or is as it was again, is shown.
    pub fn put_back(&mut self, then: &[View], left: &[View]) {
        let left: Vec<String> = left.iter().map(|v| v.table.id.clone()).collect();
        self.views.put_back(then.to_vec(), &left);
    }

    /// What `view` is called, for a sentence that says what became of it.
    pub fn called(&self, view: &View) -> String {
        self.holds.named(&view.table, By::Shown)
    }

    /// Whether `view` isn't as the file has it, or as it opened where the file has none.
    pub fn changed(&self, view: &View) -> bool {
        self.views.changed(view)
    }

    /// What the host is to say of what the reader did last. Given once.
    pub fn take_said(&mut self) -> Option<LaySaid> {
        self.said.take()
    }

    /// Whether Save would write other views than the file has.
    pub fn unsaved(&self) -> bool {
        self.views.unsaved()
    }

    /// The views as Save is to write them: those of the file, and those the reader has changed.
    pub fn written(&self) -> Vec<Table> {
        self.views.written()
    }

    pub(crate) fn views(&self) -> &Views {
        &self.views
    }

    pub(crate) fn holds(&self) -> &Holds {
        &self.holds
    }

    /// Takes the view that shows at `at` instead.
    pub(crate) fn take_at(&mut self, at: &Anchor) {
        self.views.take_at(&self.holds, at);
        if self.views.shown().is_some_and(View::waits) {
            self.cursors = Cursors::default();
        }
    }

    /// Has `change` make another of the table that shows; None leaves it.
    pub(crate) fn change(&mut self, change: impl FnOnce(&Holds, &Table) -> Option<Table>) {
        let holds = &self.holds;
        self.views.change(|table| change(holds, table));
    }

    /// Small pictures, `size` pixels each, of `channels` laid over themselves as the view that shows
    /// is, by their names: those there are so far.
    pub(crate) fn pictures(
        &mut self,
        (ctx, viewer): (&egui::Context, &Viewer),
        channels: Vec<String>,
        size: [u32; 2],
    ) -> &BTreeMap<String, TextureHandle> {
        if let Some(view) = self.views.shown() {
            let table = view.table.clone();
            let now = self.now.as_ref().and_then(|r| r.table.as_ref().ok());
            let fed = now.and_then(|table| Some(viewer.fold_spans(table)?.0));
            let mut pictures = std::mem::take(&mut self.pictures);
            let of = (&table, fed.as_deref().unwrap_or(&[]));
            self.picture(&mut pictures, viewer, of, channels, size);
            self.pictures = pictures;
        }
        self.pictures.drawn(ctx)
    }

    /// Where along the recording what the view that shows is taken at lies, in order: one of those
    /// in each part of it that a strip can tell apart, wherever the view looks.
    pub(crate) fn marks(&self) -> &[i64] {
        self.marks.at()
    }

    #[cfg(test)]
    pub(crate) fn look_at(&mut self, within: Option<(i64, i64)>) {
        self.views.look_at(within);
    }

    /// How many small pictures there are, to add a row by and in a menu's entry.
    #[cfg(test)]
    pub(crate) fn pictured(&self) -> [usize; 2] {
        [self.pictures.len(), self.offer.pictured()]
    }

    /// Has `pictures` made of `table`, where there is something of it to make them of: `items` where
    /// it's taken at a decoded kind, each a start and a length.
    fn picture(
        &mut self,
        pictures: &mut Pictures,
        viewer: &Viewer,
        (table, items): (&Table, &[(i64, i64)]),
        channels: Vec<String>,
        size: [u32; 2],
    ) {
        let within = match table.span {
            Some(SpanOf::Ticks { start, end }) => start..end,
            _ => 0..i64::MAX,
        };
        let of = Pictured {
            at: table.anchor.to_string(),
            around: table.around,
            within,
            channels,
            size,
        };
        if pictures.is_of(&of) {
            return;
        }
        let Some(taken) = self.taken(viewer, &table.anchor, items) else {
            return;
        };
        let alone = |channel: &String| {
            let mut table = table.clone();
            table.anchor = Anchor::Kind {
                kind: "laid".into(),
            };
            (table.span, table.paint, table.scale) = (None, None, None);
            table.traces.truncate(1);
            for t in &mut table.traces {
                (t.series, t.colour, t.dash, t.anchor) = (None, None, None, None);
                t.channel.clone_from(channel);
            }
            table
        };
        let tables = of.channels.iter().map(alone);
        let tables: Result<Vec<_>, _> = tables
            .map(|t| self.resolved(viewer, &t).table.map(Arc::unwrap_or_clone))
            .collect();
        if let Ok(tables) = tables {
            pictures.make(viewer, of, tables, taken);
        }
    }

    /// Where what a view is taken at is, a decoded kind's `items`; None where none of it is known yet.
    fn taken(&self, viewer: &Viewer, at: &Anchor, items: &[(i64, i64)]) -> Option<Taken> {
        let starts = |spans: &[(i64, i64)]| {
            let starts: Arc<[i64]> = spans.iter().map(|(start, _)| *start).collect();
            (!starts.is_empty()).then_some(Taken::At(starts))
        };
        match at {
            Anchor::Edge { channel, edge } => {
                let facts = viewer.facts();
                let place = facts.channels.iter().position(|c| c.name == *channel);
                place.map(|c| Taken::Edge(c, *edge))
            }
            Anchor::Kind { kind } => starts(self.spans.get(kind)?),
            Anchor::Decoded { .. } => starts(items),
            _ => None,
        }
    }

    /// The frame's start: what the view that shows is of, resolved and measured, and the plot's
    /// window and the strip's as its table has them.
    pub(crate) fn follow(&mut self, viewer: &Viewer) {
        let Some(view) = self.views.shown() else {
            (self.now, self.measuring, self.of) = (None, None, None);
            return;
        };
        let table = view.table.clone();
        if self.of.as_deref() != Some(&*table.id) {
            self.of = Some(table.id.clone());
            self.cursors = Cursors::default();
            self.now = None;
        }
        if !(self.now.as_ref()).is_some_and(|r| alike(&r.of, &table)) {
            let resolved = self.resolved(viewer, &table);
            self.now = Some(resolved);
        }
        self.measure(viewer);
        let resolved = (self.now.as_ref()).and_then(|r| r.table.as_deref().ok());
        (self.marks).follow(viewer, &table.anchor, resolved, &self.spans);
        let Some(view) = self.views.shown() else {
            return;
        };
        if !view.waits() {
            let shown = match &self.plot.window {
                Window::At(w) => Some(around(w)),
                Window::Follow { .. } => None,
            };
            if shown != Some(view.table.around) {
                let (from, to) = view.table.around;
                self.plot.window = Window::At(from..to);
            }
        }
        self.strip.window = match &view.table.span {
            Some(SpanOf::Ticks { start, end }) => Window::At(*start..*end),
            _ => Window::Follow { span: i64::MAX },
        };
    }

    /// The view that shows, as `follow` left it.
    pub(crate) fn laying(&self) -> Option<Laying> {
        let (view, now) = (self.views.shown()?, self.now.as_ref()?);
        let ((from, to), (start, end)) = (view.home(), view.reach());
        Some(Laying {
            table: now.table.clone(),
            waits: view.waits(),
            home: from..to,
            reach: start..end,
        })
    }

    fn resolved(&mut self, viewer: &Viewer, table: &Table) -> Resolved {
        let over = match viewer.facts().live {
            true => self.channels_of(viewer),
            false => (viewer.recording(|r| r.moved(&[]))).map_err(|why| why.to_string()),
        };
        let resolve = |r: Recording| {
            let r = r.with_persistences(vec![table.clone()])?;
            r.persistences()
        };
        let tables = over.and_then(|r| resolve(r).map_err(|why| why.to_string()));
        Resolved {
            of: table.clone(),
            table: tables.and_then(|t| match t.into_iter().next() {
                Some(t) => Ok(Arc::new(t)),
                None => Err(tr!("the recording takes no such view").into()),
            }),
        }
    }

    /// A finished recording of the channels `viewer`'s has, as one being written resolves no table.
    #[cfg(feature = "live")]
    fn channels_of(&mut self, viewer: &Viewer) -> Result<Recording, String> {
        let over = match self.over.take() {
            Some(over) => over,
            None => empty_of(&viewer.facts())?,
        };
        let of = over.moved(&[]).map_err(|why| why.to_string());
        self.over = Some(over);
        of
    }

    #[cfg(not(feature = "live"))]
    fn channels_of(&mut self, _: &Viewer) -> Result<Recording, String> {
        Err("no recording".into())
    }

    /// Learns what is usual of what the view that shows is taken at, for its window and how far
    /// that may go: of a wire's edges read on a thread of their own, of the notes there are, or of
    /// what the decode feeds the fold.
    fn measure(&mut self, viewer: &Viewer) {
        let Some(view) = self.views.shown().filter(|v| v.unmeasured()) else {
            self.measuring = None;
            return;
        };
        let length = viewer.facts().length;
        let at = view.table.anchor.clone();
        let usual = match &at {
            Anchor::Kind { kind } => {
                let spans = self.spans.get(kind).map_or(&[][..], Vec::as_slice);
                Some(Usual::of(&spans[..spans.len().min(USUAL_OF)], length))
            }
            Anchor::Decoded { .. } => (self.now.as_ref())
                .and_then(|r| viewer.fold_spans(r.table.as_ref().ok()?))
                .filter(|(spans, all)| *all || spans.len() > 1 || spans.iter().any(|s| s.1 > 0))
                .map(|(spans, _)| Usual::of(&spans, length)),
            Anchor::Edge { channel, edge } => {
                measured(&mut self.measuring, viewer, (channel, *edge), length)
            }
            _ => Some(Usual::of(&[], length)),
        };
        if let Some(usual) = usual {
            self.views.measured(usual);
            self.measuring = None;
        }
    }

    /// The frame's gestures have left the plot's window where it is now, and the strip's at
    /// `within`, None for the whole recording, where they `moved` that.
    pub(crate) fn looked(&mut self, moved: Option<Option<(i64, i64)>>) {
        match self.plot.window.clone() {
            Window::At(w) => self.views.look(around(&w)),
            // As Home sets it.
            Window::Follow { .. } => {
                if let Some((from, to)) = self.views.shown().map(|v| v.home()) {
                    self.plot.window = Window::At(from..to);
                    self.views.look((from, to));
                }
            }
        }
        if let Some(within) = moved {
            self.views.look_at(within);
        }
    }

    /// The recording as the next fold takes it. One still being written is taken anew now and then,
    /// once the last fold, `folding`, is done.
    pub(crate) fn stands(
        &mut self,
        ctx: &egui::Context,
        viewer: &Viewer,
        folding: &Folding,
    ) -> (i64, u64) {
        let facts = viewer.facts();
        let now = (facts.length, self.noted);
        let g = &mut self.grown;
        let Some(since) = g.since.filter(|_| facts.live) else {
            (g.stood, g.since, g.took) = (now, Some(Instant::now()), None);
            return now;
        };
        if folding.state.complete && g.took.is_none() {
            g.took = Some(since.elapsed());
        }
        if now == g.stood {
            return now;
        }
        let ended = folding.state.error.is_some() || folding.state.refused.is_some();
        let Some(took) = g.took.or(ended.then_some(Duration::ZERO)) else {
            return g.stood;
        };
        let due = GROWS.max(took * SPARES);
        match due.checked_sub(since.elapsed()) {
            Some(left) if !left.is_zero() => ctx.request_repaint_after(left),
            _ => (g.stood, g.since, g.took) = (now, Some(Instant::now()), None),
        }
        g.stood
    }

    /// Takes in how many the view that shows took, as `folding` has them.
    pub(crate) fn count(&mut self, n: Option<u64>) {
        if let (Some(id), Some(n)) = (&self.of, n) {
            let Some(view) = self.views.list().iter().find(|v| v.table.id == *id) else {
                return;
            };
            let table = &view.table;
            // One still being written has grown since the fold took it.
            let held = self.held(&table.anchor, self.grown.stood.0);
            let of = (table.anchor.clone(), table.span.clone());
            self.counted.insert(id.clone(), Counted { n, held, of });
        }
    }
}

/// The channels of `viewer`'s recording that this version reads, shown under `names`.
fn channels(viewer: &Viewer, facts: &Facts, names: &[(usize, &str)]) -> Vec<Channel> {
    let edges = |c: usize| match facts.live {
        true => 0,
        false => viewer.recording(|r| r.edge_total(c)).unwrap_or(0),
    };
    let readable = |i: &ChannelInfo| !matches!(i.kind, ChannelKind::Unavailable);
    let all = facts.channels.iter().enumerate();
    let channel = |(c, info): (usize, &ChannelInfo)| {
        let digital = matches!(info.kind, ChannelKind::Digital);
        let name = Name::of(names, facts, c);
        Channel {
            name: info.name.clone(),
            shown: name.shown.to_owned(),
            whole: name.is_short().then(|| name.whole.to_owned()),
            digital,
            unit: (!digital).then(|| info.unit.clone()),
            edges: edges(c),
        }
    };
    all.filter(|(_, i)| readable(i)).map(channel).collect()
}

/// A recording of the channels in `facts` with nothing on them.
#[cfg(feature = "live")]
fn empty_of(facts: &Facts) -> Result<Recording, String> {
    use escapement_tickwave_view::Cache;
    use escapement_tickwave_view::format::header::{
        AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
    };
    use escapement_tickwave_view::format::writer::{Finish, WriteError, WriteOptions, Writer};
    let digital = |c: usize| matches!(facts.channels[c].kind, ChannelKind::Digital);
    let channel = |c: usize| {
        let analog = DeclaredKind::analog(facts.unit(c).into(), facts.timebase, AnalogCoding::F32);
        let kind = if digital(c) {
            DeclaredKind::digital(false)
        } else {
            analog
        };
        DeclaredChannel::new(facts.channels[c].name.clone(), kind)
    };
    let all = 0..facts.channels.len();
    let source = SourceHeader::new(SourceFormat::Other("stand-in".into()), facts.timebase);
    let channels = all.clone().map(channel).collect();
    let declared = Declaration::new(facts.timebase, channels, vec![source]);
    let write = || {
        let mut w = Writer::new(declared, WriteOptions::default())?;
        let mut file = w.take_output();
        let ends = vec![1; all.filter(|&c| digital(c)).count()];
        file.extend(w.finish(1, &ends, Finish::default())?.tail);
        Ok(file)
    };
    let file = write().map_err(|why: WriteError| why.to_string())?;
    let opened = Recording::open(Arc::new(file), Cache::new(1 << 16));
    opened.map_err(|why| why.to_string())
}

/// What is usual of `channel`'s edges, once the thread of `measuring` has read the first of them.
fn measured(
    measuring: &mut Option<Measuring>,
    viewer: &Viewer,
    (channel, edge): (&str, Edge),
    length: i64,
) -> Option<Usual> {
    let of = (channel, edge);
    if (measuring.as_ref()).is_none_or(|(c, e, ..)| (c.as_str(), *e) != of) {
        let facts = viewer.facts();
        let place = facts.channels.iter().position(|c| c.name == channel);
        let read = place.map(|c| starts(viewer, c, edge));
        *measuring = read.map(|read| (channel.to_owned(), edge, read, Vec::new()));
    }
    let Some((_, _, read, spans)) = measuring else {
        return Some(Usual::of(&[], length));
    };
    let (more, ended) = read.take();
    spans.extend(more);
    ended.then(|| Usual::of(spans, length))
}

/// Reads the first `USUAL_OF` of channel `c`'s edges of `edge`, each with no length.
fn starts(viewer: &Viewer, c: usize, edge: Edge) -> Alone<(i64, i64)> {
    let kind = match edge {
        Edge::Rise => EdgeKind::Rise,
        Edge::Fall => EdgeKind::Fall,
        _ => EdgeKind::Edge,
    };
    let end = PairEnd { channel: c, kind };
    viewer.alone(move |recording, cancel, give| {
        let every = i64::MIN..i64::MAX;
        let reader = insist(cancel, &|_| {}, || {
            let reader = PairReader::new(recording, [end; 2], every.clone(), cancel)?;
            let cuts = reader.stretches(recording, STRETCH)?;
            Ok((reader, cuts))
        });
        let Ok((mut reader, cuts)) = reader else {
            return;
        };
        let mut found = 0;
        for to in cuts {
            let read = insist(cancel, &|_| {}, || {
                reader.read_each(recording, to, cancel, &mut |pair| {
                    if found == 0 {
                        give((pair.from, 0));
                    }
                    if found < USUAL_OF {
                        give((pair.to, 0));
                    }
                    found += 1;
                })
            });
            if read.is_err() || found >= USUAL_OF {
                return;
            }
        }
    })
}
