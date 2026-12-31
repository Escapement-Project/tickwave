//! The time between two wires: each edge of one kind with the next of another, how long apart they
//! are, and how those times spread.
//!
//! The question is a sentence, which the list keeps while it is shut. All of the recording is read
//! for it on a thread of its own (`read`), and what is drawn of the pairs is counted from that
//! answer: a limit dragged over them, their order and what they are narrowed to read nothing again,
//! but for rows that the answer doesn't hold.

mod draw;
mod go;
mod read;
mod rows;
mod spread;

use std::ops::Range;
use std::sync::Arc;

use egui::Ui;
use escapement_tickwave_present::pairs::Limit;
use escapement_tickwave_present::stretch::Stretch;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::pairs::{
    EdgeKind, Limit as Cut, Pair, PairEnd, PairUnit, Pairs as Answer,
};
use escapement_tickwave_view::shape::ChannelShape;

pub(super) use self::draw::On;
pub(super) use self::go::Does;
use self::go::Going;
use self::read::Part;
pub(super) use self::read::{Ask, EVERY, Walk};
pub(super) use self::rows::{Alone, Listing, One};
use self::rows::{Order, Side};
use super::figured::{Figures, Of};
use super::rows::Key;
use super::table::is_wire;
use super::trace::Traces;
use crate::graph::Shown;
use crate::viewer::{Alone as Thread, Facts, Stage, Viewer};

/// Of a recording still written, the pairs are read again after this many seconds, or this many
/// times as long as the last reading took.
const AGAIN: f64 = 1.0;
const AGAIN_TIMES: f64 = 4.0;

/// What the pairs are read of.
pub(super) struct Source<'s> {
    pub viewer: &'s Viewer,
    pub shown: &'s Shown,
    pub facts: &'s Facts,
    /// How the host moves and trims the channels.
    pub shape: Option<&'s [ChannelShape]>,
}

impl Source<'_> {
    /// The wires that can be read, those the graph shows first and in its order.
    pub fn wires(&self) -> Vec<usize> {
        let wire = |c: &usize| {
            let channel = self.facts.channels.get(*c);
            channel.is_some_and(|c| is_wire(c) && c.unavailable.is_none())
        };
        let shown = self.shown.channels.iter().map(|(c, _)| *c);
        let mut wires: Vec<usize> = Vec::new();
        for c in shown.chain(0..self.facts.channels.len()).filter(wire) {
            if !wires.contains(&c) {
                wires.push(c);
            }
        }
        wires
    }

    fn ask(&self, ends: [PairEnd; 2]) -> Ask {
        let own = |shape: &[ChannelShape]| -> Arc<[ChannelShape]> {
            let of = |s: &&ChannelShape| ends.iter().any(|end| end.channel == s.channel);
            shape.iter().filter(of).cloned().collect()
        };
        let mut moves = self.viewer.read_as().2;
        moves.retain(|(c, _)| ends.iter().any(|end| end.channel == *c));
        Ask {
            ends,
            shape: self.shape.map(own),
            moves,
        }
    }

    /// How far the recording has come.
    fn grown(&self) -> (u64, i64) {
        (self.viewer.read_as().1, self.facts.length)
    }
}

/// A reading of the pairs, as far as it has come.
struct Reading {
    ask: Ask,
    grown: (u64, i64),
    since: f64,
    /// Where it stands has no walk before the first one is made.
    stage: Stage<Part, Option<Box<Walk>>>,
    pairs: Option<Box<Answer>>,
    /// The first of them in time.
    first: Vec<Pair>,
    share: f32,
    failed: Option<String>,
    /// Why it stands at a read, which is made again.
    unread: Option<String>,
}

impl Reading {
    fn start(from: &Source<'_>, ask: Ask, since: f64) -> Self {
        Self {
            grown: from.grown(),
            since,
            stage: Stage::Stands(None),
            ask,
            pairs: None,
            first: Vec::new(),
            share: 0.0,
            failed: None,
            unread: None,
        }
    }

    fn done(&self) -> bool {
        self.failed.is_some() || self.pairs.as_ref().is_some_and(|p| p.done)
    }

    /// Its pairs that `past` is of, once they are read: they are `held` from then on.
    fn within(
        &self,
        viewer: &Viewer,
        past: Past,
        held: &mut Option<Held<Past, Vec<Pair>>>,
    ) -> Option<Vec<Pair>> {
        let ((_, ticks, order), ask) = (past.clone(), self.ask.clone());
        let start = || {
            viewer.alone(move |recording, cancel, give| {
                let by = (order, rows::most(order));
                give(ask.within(&ticks, by, recording, cancel).ok());
            })
        };
        Held::of(held, past, start).cloned()
    }

    /// The first of them in time that last as many `ticks`, in `order`.
    fn so_far(&self, ticks: Option<&Range<i64>>, order: Order) -> Vec<Pair> {
        let there = |p: &&Pair| ticks.is_none_or(|t| t.contains(&p.ticks));
        let mut of: Vec<Pair> = self.first.iter().filter(there).copied().collect();
        order.sort(&mut of);
        of
    }

    /// Goes on, or stops where it is.
    fn goes(&mut self, viewer: &Viewer, on: bool) {
        let ask = self.ask.clone();
        self.stage
            .goes(viewer, on, move |walk, recording, until, give| {
                ask.read(walk, recording, until, give);
            });
    }

    /// Takes in what was read since the last frame; whether that was something.
    fn take(&mut self) -> bool {
        let (parts, ended) = self.stage.take();
        let mut read = false;
        let mut stands = None;
        for part in parts {
            match part {
                Part::Read(pairs, first, share) => {
                    self.first.extend(first);
                    (self.pairs, self.share, read) = (Some(pairs), share, true);
                    self.unread = None;
                }
                Part::Stands(walk) => stands = Some(walk),
                Part::Failed(why) => (self.failed, read) = (Some(why), true),
                Part::Unread(why) => self.unread = Some(why),
            }
        }
        match stands {
            Some(walk) => self.stage = Stage::Stands(Some(walk)),
            None if ended => {
                self.stage = Stage::Ended;
                if !self.done() {
                    // A thread that couldn't start isn't asked for in every frame.
                    (self.failed, read) = (Some("The reader stopped.".into()), true);
                }
            }
            None => {}
        }
        read
    }
}

/// The question before Every pair asked its own.
struct Before {
    ends: [PairEnd; 2],
    limit: Option<Limit>,
    side: Side,
}

/// What a thread reads for rows that the answer doesn't hold, and once it has, that.
struct Held<K, T> {
    of: K,
    read: Result<T, Thread<Option<T>>>,
}

impl<K: PartialEq, T: Send + 'static> Held<K, T> {
    /// What was read of `of`, and has it read where it is another.
    fn of(held: &mut Option<Self>, of: K, start: impl FnOnce() -> Thread<Option<T>>) -> Option<&T> {
        if held.as_ref().is_none_or(|held| held.of != of) {
            let read = Err(start());
            *held = Some(Self { of, read });
        }
        held.as_ref()?.read.as_ref().ok()
    }

    /// Takes in what was read; whether that was something.
    fn take(held: &mut Option<Self>) -> bool {
        let Some(Self { read, .. }) = held else {
            return false;
        };
        let Err(thread) = read else { return false };
        let Some(is) = thread.take().0.pop().flatten() else {
            return false;
        };
        *read = Ok(is);
        true
    }
}

/// A thread that looks for the edges at two cursors.
type Finds = Thread<Option<[PairEnd; 2]>>;

/// What a listing is of: the answer's number, the ticks its pairs last where it has only those on one side
/// of the limit, their order with the number of the totals it goes by, what it is narrowed to, and
/// whether the limit is being dragged.
type Listed = (u64, Option<Range<i64>>, (Order, u64), Option<Alone>, bool);

/// Which pairs are read that the answer doesn't hold: the answer's number, the ticks they last and their
/// order.
type Past = (u64, Range<i64>, Order);

#[derive(Default)]
pub(super) struct Pairs {
    /// The recording they are of.
    of: Option<u64>,
    /// Between which edges, once the reader has had the list open or it was opened for them.
    ends: Option<[PairEnd; 2]>,
    /// The wires to go on to while those before have no pair.
    next: Vec<usize>,
    /// The cursors the edges are of, as Every pair took them, and what was asked before.
    cursors: Option<[i64; 2]>,
    before: Option<Before>,
    /// The end that takes both its wire's edges at a press, and the kind it was of.
    widened: Option<(usize, EdgeKind)>,
    limit: Option<Limit>,
    /// The side of it that pairs aren't to be on: the one whose count the reader pressed last.
    side: Side,
    /// The reader drags the limit.
    dragged: bool,
    order: Order,
    alone: Option<Alone>,
    /// The channel of the small traces: both wires', where it is none.
    wire: Option<usize>,
    /// What shows, and what takes its place once it has something to show.
    now: Option<Reading>,
    coming: Option<Reading>,
    stopped: bool,
    /// When a recording that grows is read again.
    again: f64,
    /// Another number for each answer.
    stamp: u64,
    /// The reader asked for the edges at the cursors, which are to come to rest first.
    wants: bool,
    /// Those edges, while they are looked for.
    finds: Option<([i64; 2], Finds)>,
    /// The pairs on one side of the limit, where the answer doesn't hold all of them, by the ticks they
    /// last and the order; and which end each of the edges that may have a partner is of.
    past: Option<Held<Past, Vec<Pair>>>,
    sides: Option<Held<u64, Vec<usize>>>,
    listing: Option<Listing>,
    listed: Option<Listed>,
    /// Which pairs lie in order of their totals, where those listed do.
    ranked: Option<(Ask, Option<Range<i64>>)>,
    /// How many rows it has, of how many there are, and of how many pairs in all.
    held: (usize, u64, u64),
    marks: Vec<i64>,
    pub selected: Option<One>,
    going: Going,
    /// The wire whose row was last pressed on the plot.
    pointed: Option<usize>,
    spread: spread::View,
    traces: [Traces; 2],
    stretch: Option<Stretch>,
    /// How wide the figures over the rows have been, for these edges.
    room: draw::Room,
}

impl Pairs {
    /// Goes on as `was` was left, for a recording that takes another's place and has its channels by
    /// the numbers that `now` gives. Without one of its two wires, only its order stays.
    pub fn carry(was: &Self, now: impl Fn(usize) -> Option<usize>) -> Self {
        let end = |of: PairEnd| now(of.channel).map(|channel| PairEnd { channel, ..of });
        let ends = was.ends.and_then(|[a, b]| Some([end(a)?, end(b)?]));
        let (limit, side) = match ends {
            Some(_) => (was.limit.clone(), was.side),
            None => (None, Side::default()),
        };
        Self {
            ends,
            limit,
            side,
            order: was.order,
            wire: was.wire.and_then(now),
            ..Self::default()
        }
    }

    /// Whether they are of the edges that the cursors stand on.
    pub fn every(&self) -> bool {
        self.cursors.is_some()
    }

    /// The edges at the cursors aren't asked for any more: another list was opened since.
    pub fn looks_no_more(&mut self) {
        (self.wants, self.finds) = (false, None);
    }

    /// Nothing is selected, and nowhere to go back to.
    pub fn lets_go(&mut self) {
        (self.selected, self.going) = (None, Going::default());
    }

    /// The channels that `one` is of.
    pub fn channels(&self, one: &One) -> Vec<usize> {
        let Some((ends, _)) = self.read() else {
            return Vec::new();
        };
        let mut channels = match one {
            One::Pair(_) => ends.map(|end| end.channel).to_vec(),
            One::Edge { end, .. } => vec![ends[*end].channel],
        };
        channels.dedup();
        channels
    }

    /// Whether more of them is being read.
    pub fn reads(&self) -> bool {
        !self.stopped && self.reading().is_some()
    }

    /// Where the pairs listed start, in order.
    pub fn marks(&self) -> &[i64] {
        &self.marks
    }

    /// The place of the pair selected among those listed, and how many those are.
    pub fn place(&self) -> Option<(usize, usize)> {
        let of = self.listing.as_ref()?;
        Some((of.place(self.selected?.key())?, of.rows.len()))
    }

    /// The one listed after the pair selected, or before it.
    pub fn beside(&self, next: bool) -> Option<One> {
        let of = self.listing.as_ref()?;
        Some(of.rows[of.beside(self.selected?.key(), next)?])
    }

    /// The one that `key` is of.
    pub fn one(&self, key: Key) -> Option<One> {
        let of = self.listing.as_ref()?;
        Some(of.rows[of.place(key)?])
    }

    /// What they are between, and in what unit they are timed, once that is read.
    pub fn read(&self) -> Option<([PairEnd; 2], PairUnit)> {
        let now = self.now.as_ref()?;
        Some((now.ask.ends, now.pairs.as_ref()?.unit))
    }

    /// How long the pairs last, by the median of them, in the axis's ticks.
    pub fn usual(&self) -> Option<i64> {
        let pairs = self.now.as_ref()?.pairs.as_ref()?;
        Some(on_axis(pairs.unit, pairs.median?))
    }

    /// What `pair` is past, where it is on the wrong side of the limit: "over 10 µs".
    pub fn past(&self, pair: &Pair, timebase: Ratio) -> Option<String> {
        let (_, unit) = self.read()?;
        let limit = self.limit.as_ref()?;
        let ticks = self.side.ticks(unit.limit(&limit.time, timebase));
        (ticks.contains(&pair.ticks)).then(|| format!("{} {}", self.side.word(), limit.says))
    }

    /// Takes in what was read, and what the graph shows: before any of a frame is drawn. Whether
    /// the edges at the cursors were found, for the list to open on them.
    pub fn follow(&mut self, ui: &Ui, from: &Source<'_>, open: bool) -> bool {
        let (id, ..) = from.viewer.read_as();
        if self.of != Some(id) {
            *self = Self {
                of: Some(id),
                ..Self::carry(self, Some)
            };
        }
        self.points(ui, from.shown);
        if std::mem::take(&mut self.wants) {
            match from.shown.cursors.2 {
                true => self.wants = true,
                false => self.finds(from),
            }
        }
        let idle = self.now.is_none() && self.coming.is_none() && self.finds.is_none();
        if idle && !open {
            return false;
        }
        let wires = from.wires();
        let there = |c: usize| wires.contains(&c);
        if self
            .ends
            .is_some_and(|ends| !ends.iter().all(|e| there(e.channel)))
        {
            self.ends = None;
        }
        self.wire = self.wire.filter(|c| {
            let channel = from.facts.channels.get(*c);
            channel.is_some_and(|c| c.unavailable.is_none())
        });
        let cursors = at_cursors(from.shown);
        if self.cursors.is_some() && self.cursors != cursors {
            (self.cursors, self.before) = (None, None);
        }
        let found = self.found(cursors, open);
        if open || found {
            self.starts(&wires);
            self.refresh(ui, from);
        }
        self.take(ui, from, open || found);
        found
    }

    fn points(&mut self, ui: &Ui, shown: &Shown) {
        let pressed =
            |i: &egui::InputState| i.pointer.latest_pos().filter(|_| i.pointer.any_click());
        let on = (ui.input(pressed)).filter(|at| at.x <= shown.plot.end);
        let row = on.and_then(|at| shown.channel_at(at.y));
        self.pointed = row.or(self.pointed);
    }

    /// Asks for the first wire's periods where nothing was asked yet.
    fn starts(&mut self, wires: &[usize]) {
        if self.ends.is_some() {
            return;
        }
        let own = self.pointed.filter(|c| wires.contains(c));
        self.next = match own {
            Some(c) => vec![c],
            // With no pair on any of them it stands on the first.
            None => wires.iter().chain(wires.first()).copied().collect(),
        };
        self.on_to_next();
    }

    fn on_to_next(&mut self) {
        if !self.next.is_empty() {
            let end = PairEnd {
                channel: self.next.remove(0),
                kind: EdgeKind::Rise,
            };
            self.asks([end; 2]);
        }
    }

    /// The pairs are between `ends` from now on. A limit stays where only the kind of an edge is
    /// another.
    fn asks(&mut self, ends: [PairEnd; 2]) {
        let wires = |ends: [PairEnd; 2]| ends.map(|end| end.channel);
        if self.ends.is_some_and(|was| wires(was) != wires(ends)) {
            (self.limit, self.side) = (None, Side::default());
        }
        self.ends = Some(ends);
    }

    /// The reader asks for `ends`.
    fn changes(&mut self, ends: [PairEnd; 2]) {
        (self.cursors, self.before, self.widened) = (None, None, None);
        self.next.clear();
        self.asks(ends);
    }

    /// Looks for the edges that the cursors stand on.
    fn finds(&mut self, from: &Source<'_>) {
        let Some(at) = at_cursors(from.shown) else {
            return;
        };
        let wires = from.wires();
        let on = from.shown.cursors.1;
        let cursors = [0, 1].map(|k| (at[k], on[k]));
        let first = wires.first().copied().unwrap_or(0);
        let kind = EdgeKind::Rise;
        // The shape and the moves are every wire's here.
        let ask = Ask {
            ends: [PairEnd {
                channel: first,
                kind,
            }; 2],
            shape: from.shape.map(Into::into),
            moves: from.viewer.read_as().2,
        };
        let thread = from.viewer.alone(move |recording, cancel, give| {
            give(ask.at(cursors, &wires, recording, cancel));
        });
        self.finds = Some((at, thread));
    }

    /// Takes in the edges found at the cursors, where those stand there still.
    fn found(&mut self, cursors: Option<[i64; 2]>, open: bool) -> bool {
        let Some((at, thread)) = &self.finds else {
            return false;
        };
        let at = *at;
        let (found, ended) = thread.take();
        if ended || !found.is_empty() {
            self.finds = None;
        }
        let Some(ends) = found.into_iter().next().flatten() else {
            return false;
        };
        if cursors != Some(at) {
            return false;
        }
        let before = self.ends.filter(|_| open).map(|ends| Before {
            ends,
            limit: self.limit.clone(),
            side: self.side,
        });
        self.changes(ends);
        (self.before, self.cursors) = (before, Some(at));
        true
    }

    /// Asks again what was asked before the cursors' edges. Whether there was anything.
    pub fn back(&mut self) -> bool {
        self.cursors = None;
        let Some(before) = self.before.take() else {
            return false;
        };
        self.changes(before.ends);
        (self.limit, self.side) = (before.limit, before.side);
        true
    }

    /// Starts to read where what is asked is another than what is read, or the recording has grown.
    fn refresh(&mut self, ui: &Ui, from: &Source<'_>) {
        let Some(ends) = self.ends else { return };
        let (now, down) = ui.input(|i| (i.time, i.pointer.any_down()));
        let ask = from.ask(ends);
        let last = self.coming.as_ref().or(self.now.as_ref());
        let Some(last) = last.filter(|r| r.ask.ends == ends) else {
            self.anew();
            self.coming = Some(Reading::start(from, ask, now));
            return;
        };
        if last.ask != ask {
            // A channel being dragged is read where it is let go.
            if !down {
                self.anew();
                self.coming = Some(Reading::start(from, ask, now));
            }
        } else if last.grown != from.grown() && last.done() {
            match now >= self.again {
                true => self.coming = Some(Reading::start(from, ask, now)),
                false => ui
                    .ctx()
                    .request_repaint_after_secs((self.again - now) as f32),
            }
        }
    }

    /// Nothing of the last pairs is of the next: what is read of them stands only until those have
    /// something to show.
    fn anew(&mut self) {
        if let Some(now) = &mut self.now {
            now.stage = Stage::Ended;
        }
        (self.selected, self.alone, self.stretch) = (None, None, None);
        (self.stopped, self.going) = (false, Going::default());
        self.room = draw::Room::default();
        (self.traces.iter_mut()).for_each(Traces::settle_again);
    }

    /// Takes in what the readings gave, which go on while the list is `open`.
    fn take(&mut self, ui: &Ui, from: &Source<'_>, open: bool) {
        let goes = open && !self.stopped;
        let mut read = false;
        if let Some(now) = &mut self.now {
            read |= now.take();
            now.goes(from.viewer, goes);
        }
        if let Some(coming) = &mut self.coming {
            coming.take();
            coming.goes(from.viewer, goes);
            let none = |r: &Reading| r.done() && r.pairs.as_ref().is_some_and(|p| p.count == 0);
            if none(coming) && !self.next.is_empty() {
                self.on_to_next();
                self.refresh(ui, from);
                if let Some(coming) = &mut self.coming {
                    coming.goes(from.viewer, goes);
                }
                return;
            }
            // Of a recording that grew all is read before it takes the place of what was.
            let grown = |now: &Reading| now.ask == coming.ask && now.done();
            let grown = self.now.as_ref().is_some_and(grown);
            // While its first read fails, nothing of the last stands for it.
            let fails = coming.unread.is_some() && self.next.is_empty();
            if coming.done() || (coming.pairs.is_some() || fails) && !grown {
                let time = ui.input(|i| i.time);
                self.again = time + (AGAIN_TIMES * (time - coming.since)).max(AGAIN);
                self.now = self.coming.take();
                read = true;
            }
        }
        if read {
            self.stamp += 1;
        }
        let past = Held::take(&mut self.past);
        if Held::take(&mut self.sides) || past {
            self.listed = None;
        }
        if self
            .now
            .as_ref()
            .is_some_and(|now| now.pairs.as_ref().is_some_and(|p| p.count > 0))
        {
            self.next.clear();
        }
    }

    /// Why they stand as they are, where a read of the recording failed: one that is made again as
    /// long as the reader doesn't stop it.
    fn failed(&self) -> Option<&str> {
        let mut both = [&self.now, &self.coming].into_iter().flatten();
        both.find_map(|r| {
            let unread = r.unread.as_deref().filter(|_| !self.stopped);
            r.failed.as_deref().or(unread)
        })
    }

    /// Whether more of them is read now, or was stopped: with how much of the recording is.
    fn reading(&self) -> Option<f32> {
        let now = self.now.as_ref()?;
        (!now.done()).then_some(now.share)
    }

    /// Reads no more until the reader has it go on. Whether it read.
    pub fn stop(&mut self) -> bool {
        let reads = self.reads();
        self.stopped |= reads;
        reads
    }

    /// The side of the limit that the list is narrowed to, and the ticks a pair on it lasts.
    fn past_limit(&self, pairs: &Answer, timebase: Ratio) -> Option<(Side, Cut)> {
        let limit = self.limit.as_ref()?;
        match self.alone {
            Some(Alone::Past(side)) => Some((side, pairs.unit.limit(&limit.time, timebase))),
            _ => None,
        }
    }

    /// Has `figures` add up the pairs that the list counts, those it has no row for too, once they are
    /// all read.
    fn adds(&self, figures: &mut Figures, timebase: Ratio) {
        let Some((now, pairs)) = (self.now.as_ref()).and_then(|r| Some((r, r.pairs.as_ref()?)))
        else {
            return;
        };
        let edges = matches!(self.alone, Some(Alone::End(_) | Alone::Unsure));
        if edges || pairs.count == 0 {
            return;
        }
        let ticks = self.past_limit(pairs, timebase);
        let ticks = ticks.map(|(side, cut)| side.ticks(cut));
        let all = pairs.done && !(self.dragged && ticks.is_some());
        let of = all.then(|| Of::Pairs {
            ask: now.ask.clone(),
            ticks,
            count: self.counted(timebase).0,
        });
        figures.adds(of, Vec::new);
    }

    /// Lists what the answer holds, or has read what it doesn't, where that is of something else
    /// than what is listed: in the order of their totals once `figures` has them.
    fn list(&mut self, from: &Source<'_>, length: i64, figures: &mut Figures) {
        let timebase = from.facts.timebase;
        let Some((now, pairs)) = (self.now.as_ref()).and_then(|r| Some((r, r.pairs.as_ref()?)))
        else {
            (self.listing, self.listed, self.ranked) = (None, None, None);
            return;
        };
        let past = self.past_limit(pairs, timebase);
        let ticks = past.map(|(side, cut)| side.ticks(cut));
        let dragged = self.dragged && past.is_some();
        let edges = matches!(self.alone, Some(Alone::End(_) | Alone::Unsure));
        let most = self.order.most_first().filter(|_| !edges);
        let mut totals = most.and_then(|most| Some((most, figures.totals()?)));
        // Of a recording that grew, those listed stand until the totals are read again.
        let stands = |of: &(Ask, Option<Range<i64>>)| of.0 == now.ask && of.1 == ticks;
        if most.is_some() && totals.is_none() && self.ranked.as_ref().is_some_and(stands) {
            return;
        }
        let by = totals.as_ref().map_or(0, |(_, (_, stamp))| *stamp);
        let of = (
            self.stamp,
            ticks.clone(),
            (self.order, by),
            self.alone,
            dragged,
        );
        // Till they are there, in order of time.
        let order = most.map_or(self.order, |_| Order::Time);
        if self.listed.as_ref() == Some(&of) {
            // Which of them are past the limit is asked as they are drawn.
            if let Some(listing) = &mut self.listing {
                listing.side = self.side;
                if listing.limit != self.limit {
                    listing.limit.clone_from(&self.limit);
                }
            }
            return;
        }
        let rows = match self.alone {
            Some(Alone::End(k)) => rows::edges(&pairs.alone[k].first, |_| k, true),
            Some(Alone::Unsure) => {
                let (at, ask) = (pairs.unsure.first.clone(), now.ask.clone());
                let start = || {
                    from.viewer.alone(move |recording, cancel, give| {
                        give(ask.sides(&at, recording, cancel).ok());
                    })
                };
                let sides = Held::of(&mut self.sides, self.stamp, start);
                let side = |k: usize| sides.and_then(|s| s.get(k)).copied().unwrap_or(0);
                rows::edges(&pairs.unsure.first, side, false)
            }
            _ if let Some((most, (totals, _))) = &mut totals => {
                totals.listed(*most).map(One::Pair).collect()
            }
            None | Some(Alone::Past(_)) => {
                let held = rows::listed((pairs, &now.first), order, past);
                let found = held.or_else(|| {
                    let ticks = ticks.clone().filter(|_| pairs.done && !self.dragged)?;
                    let key = (self.stamp, ticks, order);
                    now.within(from.viewer, key, &mut self.past)
                });
                let read = found.is_some();
                let found = found.unwrap_or_else(|| now.so_far(ticks.as_ref(), order));
                // Those listed before stand till then.
                if found.is_empty() && !read && self.listing.is_some() {
                    return;
                }
                found.into_iter().map(One::Pair).collect()
            }
        };
        let ranked = totals.is_some().then(|| (now.ask.clone(), ticks));
        let (count, all) = self.counted(timebase);
        self.held = (rows.len(), count, all);
        self.marks = marks(&rows, length);
        self.listing = Some(Listing {
            rows,
            in_time: edges || order == Order::Time && ranked.is_none(),
            ends: now.ask.ends,
            unit: pairs.unit,
            limit: self.limit.clone(),
            side: self.side,
        });
        (self.listed, self.ranked) = (Some(of), ranked);
    }

    /// How many there are of what the list is narrowed to, and of all.
    fn counted(&self, timebase: Ratio) -> (u64, u64) {
        let Some(pairs) = self.now.as_ref().and_then(|r| r.pairs.as_ref()) else {
            return (0, 0);
        };
        let count = match self.alone {
            None => pairs.count,
            Some(Alone::End(k)) => pairs.alone[k].count,
            Some(Alone::Unsure) => pairs.unsure.count,
            Some(Alone::Past(side)) => {
                let limit = (self.limit.as_ref()).map(|l| pairs.unit.limit(&l.time, timebase));
                let past = limit.and_then(|limit| pairs.past(limit));
                past.map_or(0, |past| side.count(past))
            }
        };
        (count, pairs.count)
    }

    /// The limit is `to` now, which the reader still drags where `dragged`.
    fn limits(&mut self, to: Option<Limit>, dragged: bool) {
        (self.limit, self.dragged) = (to, dragged);
        if self.limit.is_none() {
            self.alone = self.alone.filter(|alone| !matches!(alone, Alone::Past(_)));
            if !dragged {
                self.side = Side::default();
            }
        }
    }
}

/// Where the cursors stand, the earlier first, once both do.
fn at_cursors(shown: &Shown) -> Option<[i64; 2]> {
    let [a, b] = shown.cursors.0;
    a.zip(b).map(|(a, b)| [a, b])
}

/// How many of the axis's ticks `ticks` of `unit` are, to draw them by.
fn on_axis(unit: PairUnit, ticks: i64) -> i64 {
    match unit {
        PairUnit::Source(m) => (ticks as f64 * m.num() as f64 / m.den() as f64).round() as i64,
        PairUnit::Axis(_) => ticks,
    }
}

/// Where `rows` start in a recording `length` ticks long, in order of time.
fn marks(rows: &[One], length: i64) -> Vec<i64> {
    let mut marks: Vec<i64> = rows.iter().map(|one| one.span().start).collect();
    marks.sort_unstable();
    // No strip is wide enough to tell more of them apart.
    let per = (length / 8192).max(1);
    marks.dedup_by_key(|t| *t / per);
    marks
}
