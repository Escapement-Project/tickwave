//! The list A to B: what each channel shown does between the cursors, with its trace over that
//! stretch, or what it reads at the one there is. Analog channels come first, wires after them.
//!
//! The figures are read off the frame, as the cursors move. The last ones stand while others are
//! read, so that none of them flickers, and give way to an ellipsis once that takes long. While a
//! cursor is dragged the frame belongs to the plot: what was read is taken in every other frame at
//! most, and what may take every sample of the stretch, the statistics and the times of rises and
//! falls, waits until it is let go.

mod ask;
mod cells;
mod columns;
mod copy;
mod cycles;
mod draw;
mod go;
mod read;
mod slopes;

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use egui::{Rect, Ui};
use escapement_tickwave_present::levels::Value;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::readouts::{format_interval, format_rate};
use escapement_tickwave_view::shape::ChannelShape;
use escapement_tickwave_view::{ChannelInfo, ChannelKind};
use escapement_tickwave_words::in_english;

use self::ask::{Ask, Given, Of, Part, Whole};
use self::cells::{
    Cell, PULSE_HEADS, Read, Totals, Unsaid, analog_heads, cells, counted, digital_heads, note,
    widest_analog, widest_wire,
};
pub(super) use self::cells::{NONE, WAITS, is_wire, shown, shown_total, widest_total};
use self::columns::{Columns, Holds};
use self::copy::{Ends, Row};
pub(super) use self::copy::{plain_ms, with_column};
pub(super) use self::go::{around, light};
use self::read::{Cursors, stretch};
use super::act::Act;
use super::{Did, Export, Scene};
use crate::graph::Shown;
use crate::palette::Palette;
use crate::small::{self, Look};
use crate::viewer::{Alone, STOPPED, Viewer, again};

/// How much of A to B a trace shows on either side of it.
const AROUND: f64 = 0.12;
/// Seconds the last figures stand for after the cursors moved: most of the new ones are in by then.
const LATE: f64 = 0.12;

/// What was read of something, and which of a growing recording's lengths it was read at: None where
/// that failed and is to be read again.
struct Got<K, T> {
    of: K,
    at: Option<u64>,
    is: T,
}

impl<K: PartialEq, T> Got<K, T> {
    fn is_of(got: &Option<Self>, of: &K, at: u64) -> bool {
        got.as_ref()
            .is_some_and(|got| got.of == *of && got.at == Some(at))
    }

    /// Whether a reading at `at` gave it, though it may have failed.
    fn came(got: &Option<Self>, of: &K, at: u64) -> bool {
        Self::is_of(got, of, at) || Self::unread(got) && got.as_ref().is_some_and(|g| g.of == *of)
    }

    fn unread(got: &Option<Self>) -> bool {
        got.as_ref().is_some_and(|got| got.at.is_none())
    }
}

/// A channel's row.
struct Line {
    channel: usize,
    wire: bool,
    /// Its rises and falls can be timed: one worked out from others has no samples of its own.
    timed: bool,
    whole: Option<Whole>,
    read: Option<Got<Of, Read>>,
    totals: Option<Got<Cursors, Result<Totals, String>>>,
    /// The levels its rises and falls are timed between, once asked for and known, or why there
    /// are none.
    levels: Option<Result<[Value; 2], String>>,
    swings: Option<Got<slopes::Between, Result<slopes::Swings, String>>>,
    trace: Option<Got<(Range<i64>, u32), small::Read>>,
    look: Option<Look>,
    cells: Vec<Cell>,
    note: String,
    /// What it says is to be worked out again.
    stale: bool,
}

impl Line {
    /// Some of it failed, and is to be read again.
    fn unread(&self) -> bool {
        self.whole.is_some_and(|whole| whole.unread)
            || Got::unread(&self.read)
            || Got::unread(&self.totals)
            || Got::unread(&self.swings)
            || Got::unread(&self.trace)
    }

    /// What its figures are of, where a table's are of `of`: which way periods are counted says
    /// something of a wire's from A to B alone.
    fn of(&self, (cursors, falls): Of) -> Of {
        (cursors, falls && self.wire && cursors.1.is_some())
    }

    /// How many of the recording's ticks one of its source's lasts.
    fn m(&self) -> Ratio {
        self.whole.map_or(Ratio::ONE, |whole| whole.m)
    }
}

/// What is being read, and since when.
struct Job {
    ask: Ask,
    at: u64,
    since: f64,
    alone: Alone<Given>,
}

/// What the reader asked for before every figure was in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Wants {
    Copy,
    Save,
}

#[derive(Default)]
pub(super) struct Table {
    /// The recording read, and how its channels are moved: nothing read of another stands.
    of: Option<(u64, Vec<(usize, i64)>)>,
    /// How the host moves and trims them: no figure read with another shape stands.
    shape: Arc<[ChannelShape]>,
    /// How far it had come, and how many times it has grown.
    grown: ((u64, i64), u64),
    at: Option<Cursors>,
    /// When the cursors last moved or were let go of, in egui's time.
    moved: f64,
    moving: bool,
    late: bool,
    /// The periods of wires are from fall to fall.
    falls: bool,
    /// What is open under the rows, by the channel, and what is typed there.
    asked: BTreeMap<usize, slopes::Asked>,
    typing: Option<slopes::Typing>,
    places: slopes::Places,
    lines: Vec<Line>,
    columns: Columns,
    /// What the columns were last widened for.
    widened: Option<Widened>,
    /// How wide the traces are, in pixels.
    traced: u32,
    quick: Option<Job>,
    totals: Option<Job>,
    slopes: Option<Job>,
    /// When the recording may be read again for what it has grown by, or for what failed.
    again: f64,
    /// The last frame took in what was read.
    took: bool,
    /// The reader stopped the reading.
    stopped: bool,
    wants: Option<Wants>,
    going: go::Going,
    view: draw::View,
}

#[derive(PartialEq)]
struct Widened {
    names: Vec<String>,
    /// How many channels are read over all of the recording.
    whole: usize,
    both: bool,
    room: f32,
    digits: usize,
    per_point: f32,
}

/// What a frame of the table is drawn from.
pub(super) struct On<'t> {
    pub scene: &'t Scene<'t>,
    pub shown: &'t Shown,
    pub viewer: &'t Viewer,
    pub shape: &'t [ChannelShape],
}

impl On<'_> {
    fn info(&self, line: &Line) -> &ChannelInfo {
        &self.scene.facts.channels[line.channel]
    }
}

impl Table {
    /// One that is opened now: it takes the focus as it is first drawn, counts periods as the last
    /// did, and has its levels, though it times nothing yet.
    pub fn opening(was: &Self) -> Self {
        let mut asked = was.asked.clone();
        asked.values_mut().for_each(|asked| asked.open = false);
        Self {
            of: was.of.clone(),
            asked,
            falls: was.falls,
            view: draw::View::opening(),
            ..Self::default()
        }
    }

    /// Lights the place on the plot that the reader went to.
    pub fn light(&self, painter: &egui::Painter, shown: &Shown, p: &Palette) {
        self.going.light(painter, shown, p);
    }

    /// Whether the graph shows something to list: a cursor on its rows.
    pub fn has(shown: &Shown) -> bool {
        shown.marks[0].is_some() && shown.persistence.is_none()
    }

    /// Draws it in `at`, or keeps it as it is where something else has its place. How tall all of
    /// it is.
    pub fn show(&mut self, ui: &mut Ui, at: Option<Rect>, on: &On<'_>, did: &mut Did) -> f32 {
        self.follow(ui, on);
        self.take(ui.ctx());
        self.say(ui, on);
        let needs = at.map_or(0.0, |at| self.draw(ui, at, on, did));
        self.going.follow(on, did);
        self.ask(ui.ctx(), on);
        self.give(ui, on, did);
        needs
    }

    fn both(&self) -> bool {
        self.at.is_some_and(|(_, b)| b.is_some())
    }

    /// Takes in what the graph shows: which recording, which channels, and where the cursors are.
    fn follow(&mut self, ui: &Ui, on: &On<'_>) {
        let now = ui.input(|i| i.time);
        let (id, replaced, moves) = on.viewer.read_as();
        let of = Some((id, moves));
        if self.of != of {
            let view = std::mem::take(&mut self.view);
            let asked = std::mem::take(&mut self.asked);
            // A channel moved in time still has its levels, and another recording has others.
            let same = self.of.as_ref().is_some_and(|(was, _)| *was == id);
            let falls = self.falls;
            *self = Self {
                of,
                falls,
                asked: if same { asked } else { BTreeMap::new() },
                view,
                ..Self::default()
            };
        }
        if *self.shape != *on.shape {
            self.shape = on.shape.into();
            for line in &mut self.lines {
                (line.read, line.totals, line.swings) = (None, None, None);
            }
            (self.quick, self.totals, self.slopes) = (None, None, None);
            self.stopped = false;
            self.going.let_go();
            self.stale();
        }
        let grown = (replaced, on.scene.facts.length);
        if self.grown.0 != grown {
            self.grown = (grown, self.grown.1 + 1);
        }
        let ([a, b], _, moving) = on.shown.cursors;
        if self.moving && !moving {
            self.moved = now;
        }
        self.moving = moving;
        let placed = on.shown.marks;
        // A cursor whose edge is still searched for, or one passing over the other, is on its way.
        let waits = placed[0].is_some() != a.is_some() || placed[1].is_some() != b.is_some();
        let passes = moving && (b.is_none() || a == b) && self.both();
        if let Some(a) = a.filter(|_| !(waits || passes) || self.at.is_none()) {
            let at = (a, b.filter(|b| *b != a));
            if self.at != Some(at) {
                if self.both() != at.1.is_some() {
                    (self.columns, self.widened) = (Columns::default(), None);
                }
                (self.at, self.moved, self.stopped) = (Some(at), now, false);
                self.going.let_go();
                self.stale();
            }
        }
        let late = !moving && now - self.moved > LATE;
        if self.late != late {
            self.late = late;
            self.stale();
        }
        self.stand(on);
    }

    fn stale(&mut self) {
        self.lines.iter_mut().for_each(|line| line.stale = true);
    }

    /// Has a row for each channel shown that can be read.
    fn stand(&mut self, on: &On<'_>) {
        let info = &on.scene.facts.channels;
        let of = |wires: bool| {
            let channels = on.shown.channels.iter().map(|(c, _)| *c);
            channels.filter(move |c| {
                let read = info.get(*c).filter(|c| c.unavailable.is_none());
                read.is_some_and(|c| is_wire(c) == wires)
            })
        };
        let channels = || of(false).chain(of(true));
        if self.lines.iter().map(|l| l.channel).eq(channels()) {
            return;
        }
        let had = std::mem::take(&mut self.lines);
        let mut had: BTreeMap<usize, Line> = had.into_iter().map(|l| (l.channel, l)).collect();
        for c in channels() {
            // A channel can have a place in more than one row.
            if self.lines.iter().any(|line| line.channel == c) {
                continue;
            }
            self.lines.push(had.remove(&c).unwrap_or_else(|| Line {
                channel: c,
                wire: is_wire(&info[c]),
                timed: info[c].kind == ChannelKind::Analog,
                whole: None,
                read: None,
                totals: None,
                levels: None,
                swings: None,
                trace: None,
                look: None,
                cells: Vec::new(),
                note: String::new(),
                stale: true,
            }));
        }
        self.widened = None;
    }

    /// What the figures of `line` are to be of.
    fn wanted(&self, line: &Line) -> Option<Of> {
        Some(line.of((self.at?, self.falls)))
    }

    /// Takes in what was read since the last frame.
    fn take(&mut self, ctx: &egui::Context) {
        // The frame after one that took something in is the plot's alone.
        if self.moving && std::mem::take(&mut self.took) {
            if self.reads() {
                ctx.request_repaint();
            }
            return;
        }
        let jobs = [self.quick.take(), self.totals.take(), self.slopes.take()];
        let [quick, totals, slopes] = jobs.map(|job| {
            let job = job?;
            let (parts, ended) = job.alone.take();
            self.took |= !parts.is_empty();
            for given in parts {
                self.put(&job, given);
            }
            if ended {
                self.ended(&job, ctx.input(|i| i.time));
            }
            (!ended).then_some(job)
        });
        (self.quick, self.totals, self.slopes) = (quick, totals, slopes);
    }

    fn put(&mut self, job: &Job, given: Given) {
        let Given {
            channel,
            part,
            unread,
        } = given;
        let Some(line) = self.lines.iter_mut().find(|l| l.channel == channel) else {
            return;
        };
        let at = (!unread).then_some(job.at);
        line.stale = true;
        match part {
            Part::Whole(whole) => line.whole = Some(whole),
            Part::Read(is) => {
                let of = line.of(job.ask.of);
                line.read = Some(Got { of, at, is });
            }
            Part::Totals(is) => {
                let of = job.ask.of.0;
                line.totals = Some(Got { of, at, is });
            }
            Part::Swings(is) => {
                let values = job.ask.swings.iter().find(|(c, _)| *c == channel);
                let of = values.map(|(_, values)| (job.ask.of.0, *values));
                line.swings = of.map(|of| Got { of, at, is });
            }
            Part::Trace(answer) => {
                let (over, columns, _) = &job.ask.traces;
                let is = small::Read::of(answer.map(|answer| *answer));
                let of = (over.clone(), *columns);
                line.trace = Some(Got { of, at, is });
            }
        }
    }

    /// `job` has ended: what it was to read and didn't, a thread that couldn't start say, isn't
    /// asked again in every frame.
    fn ended(&mut self, job: &Job, now: f64) {
        let of = job.ask.of;
        let (over, columns, traced) = &job.ask.traces;
        let over = (over.clone(), *columns);
        for k in 0..self.lines.len() {
            let line = &self.lines[k];
            let channel = line.channel;
            let missing = |asked: &[usize], has: bool| asked.contains(&channel) && !has;
            let whole = missing(&job.ask.wholes, line.whole.is_some());
            let read = Got::came(&line.read, &line.of(of), job.at);
            let read = missing(&job.ask.reads, read);
            let totals = Got::came(&line.totals, &of.0, job.at);
            let totals = missing(&job.ask.totals, totals);
            let trace = missing(traced, Got::came(&line.trace, &over, job.at));
            let swings = job.ask.swings.iter().find(|(c, _)| *c == channel);
            let swings =
                swings.is_some_and(|(_, of_)| !Got::came(&line.swings, &(of.0, *of_), job.at));
            let stopped = [
                (whole, Part::Whole(Whole::default())),
                (read, Part::Read(Read::Failed(STOPPED.into()))),
                (totals, Part::Totals(Err(STOPPED.into()))),
                (swings, Part::Swings(Err(STOPPED.into()))),
                (trace, Part::Trace(None)),
            ];
            for (_, part) in stopped.into_iter().filter(|(missing, _)| *missing) {
                self.put(
                    job,
                    Given {
                        channel,
                        part,
                        unread: false,
                    },
                );
            }
        }
        self.again = again(job.since, now, self.lines.iter().any(Line::unread));
    }

    /// Works out what each row says where that changed, and how wide the columns are.
    fn say(&mut self, ui: &Ui, on: &On<'_>) {
        let (both, late) = (self.both(), self.late);
        let hides = late || self.moving;
        for k in 0..self.lines.len() {
            if !self.lines[k].stale {
                continue;
            }
            let Some(wanted) = self.wanted(&self.lines[k]) else {
                continue;
            };
            let line = &mut self.lines[k];
            let c = on.info(line);
            // One cursor's figures never stand for A to B's, nor ones from rises for falls'.
            let alike = |of: &Cursors| of.1.is_some() == both;
            let read = (line.read.as_ref())
                .filter(|got| got.of == wanted || !late && alike(&got.of.0) && got.of.1 == wanted.1)
                .map(|got| &got.is);
            // Statistics aren't read while a cursor is dragged, so those of other cursors would
            // stand all through it.
            let totals = (line.totals.as_ref())
                .filter(|got| got.of == wanted.0 || !hides && alike(&got.of))
                .map(|got| &got.is);
            line.cells = cells(c, (read, totals), (both, wanted.1), on.scene.timebase);
            line.note = note(c, read);
            line.stale = false;
            self.lines[k].levels = self.leveled(&self.lines[k], c);
        }
        self.widen(ui, on);
    }

    fn widen(&mut self, ui: &Ui, on: &On<'_>) {
        let Some(at) = self.at else { return };
        let long = stretch(at).map_or(0, |s| s.end - s.start);
        let (both, room) = (self.both(), self.view.room);
        let names = self.lines.iter().map(|l| on.scene.channel(l.channel));
        let widened = Widened {
            names: names.map(str::to_owned).collect(),
            whole: self.lines.iter().filter(|l| l.whole.is_some()).count(),
            both,
            room,
            digits: long.to_string().len(),
            per_point: ui.ctx().pixels_per_point(),
        };
        let (painter, fonts) = (ui.painter(), draw::fonts(on.scene.p));
        if self.widened.as_ref() != Some(&widened) {
            let (length, timebase) = (on.scene.facts.length, on.scene.timebase);
            let rows = |long: i64| -> Vec<Vec<String>> {
                let row = |line: &Line| {
                    let c = on.info(line);
                    match line.wire {
                        true => widest_wire(long, timebase, line.m(), both),
                        false => widest_analog(c, line.whole.and_then(|w| w.range), both),
                    }
                };
                self.lines.iter().map(row).collect()
            };
            let most = 10_i64.saturating_pow(widened.digits as u32) - 1;
            let near = || rows(length.min(most));
            let holds = Holds {
                names: widened.names.iter().map(String::as_str).collect(),
                heads: self.heads(on),
                whole: rows(length),
                near: &near,
            };
            let mut columns = std::mem::take(&mut self.columns);
            columns.widen(painter, &fonts, (&holds, room, both));
            self.columns = columns;
            self.widened = Some(widened);
        }
        for line in &self.lines {
            let says: Vec<&str> = line.cells.iter().map(|c| c.says.said()).collect();
            self.columns.stretch(painter, &fonts, &says);
        }
    }

    /// The heads over the analog channels, and over the wires; none where there is no such row.
    fn heads(&self, on: &On<'_>) -> [Vec<Unsaid>; 2] {
        let both = self.both();
        let analog = || self.lines.iter().filter(|line| !line.wire);
        let analog = match analog().next() {
            Some(_) => analog_heads(analog().map(|line| on.info(line)), both),
            None => Vec::new(),
        };
        let wires = match (self.lines.iter().any(|line| line.wire), both) {
            (false, _) => Vec::new(),
            (true, true) => digital_heads(self.falls).map(Into::into).into(),
            (true, false) => PULSE_HEADS.map(Into::into).into(),
        };
        [analog, wires]
    }

    /// The stretch the traces show: A to B, with a little on either side.
    fn over(&self) -> Option<Range<i64>> {
        let span = stretch(self.at?)?;
        let around = ((span.end - span.start) as f64 * AROUND).round() as i64;
        Some(span.start.saturating_sub(around)..span.end.saturating_add(around))
    }

    /// Asks for what isn't read yet. A dragged cursor has moved on before a long reading is in, so
    /// that one is let finish; at rest one for other cursors is dropped.
    fn ask(&mut self, ctx: &egui::Context, on: &On<'_>) {
        let Some(cursors) = self.at.filter(|_| !self.stopped) else {
            return;
        };
        let now = ctx.input(|i| i.time);
        let of = (cursors, self.falls);
        let old = |job: &Job| job.ask.of != of && !self.moving;
        self.quick.take_if(|job| old(job));
        self.totals.take_if(|job| old(job) || self.moving);
        let slopes = self.slopes.take();
        self.slopes = slopes.filter(|job| !(old(job) || self.moving || self.otherwise(&job.ask)));
        let (grown, over) = (self.grown.1, self.over());
        let rests = now < self.again;
        // Read before the recording grew, it is read again at a rest.
        let lacks = |has: bool, was: bool| !has && !(was && rests);
        let mut quick = Ask {
            of,
            shape: Arc::clone(&self.shape),
            ..Ask::default()
        };
        let mut totals = quick.clone();
        let mut slopes = quick.clone();
        for line in &self.lines {
            let wanted = line.of(of);
            if line.whole.is_none_or(|whole| whole.unread && !rests) {
                quick.wholes.push(line.channel);
            }
            let was = line.read.as_ref().is_some_and(|got| got.of == wanted);
            if lacks(Got::is_of(&line.read, &wanted, grown), was) {
                quick.reads.push(line.channel);
            }
            if let Some(over) = over.as_ref().filter(|_| self.traced > 0) {
                let traced = (over.clone(), self.traced);
                let was = line.trace.as_ref().is_some_and(|got| got.of == traced);
                if lacks(Got::is_of(&line.trace, &traced, grown), was) {
                    quick.traces.2.push(line.channel);
                }
                (quick.traces.0, quick.traces.1) = traced;
            }
            if !line.wire && over.is_some() && !self.moving {
                let was = line.totals.as_ref().is_some_and(|got| got.of == cursors);
                if lacks(Got::is_of(&line.totals, &cursors, grown), was) {
                    totals.totals.push(line.channel);
                }
                if let Some(Ok(levels)) = &line.levels {
                    let of = (cursors, levels.each_ref().map(|level| level.value));
                    let was = line.swings.as_ref().is_some_and(|got| got.of == of);
                    if lacks(Got::is_of(&line.swings, &of, grown), was) {
                        slopes.swings.push((line.channel, of.1));
                    }
                }
            }
        }
        for (job, ask) in [
            (&mut self.quick, quick),
            (&mut self.totals, totals),
            (&mut self.slopes, slopes),
        ] {
            if job.is_none() && !ask.is_empty() {
                let alone = ask.start(on.viewer);
                *job = Some(Job {
                    ask,
                    at: grown,
                    since: now,
                    alone,
                });
            }
        }
        if !self.late && !self.moving && self.reads() {
            ctx.request_repaint_after_secs((LATE - (now - self.moved)).max(0.0) as f32 + 0.01);
        }
        if rests && self.behind() {
            ctx.request_repaint_after_secs((self.again - now) as f32);
        }
    }

    /// Whether `ask` is to time rises and falls that are timed no more, or between other levels.
    fn otherwise(&self, ask: &Ask) -> bool {
        let stands = |(channel, values): &(usize, [f64; 2])| {
            let line = self.lines.iter().find(|line| line.channel == *channel);
            let levels = line.and_then(|line| line.levels.as_ref()?.as_ref().ok());
            levels.is_some_and(|levels| levels.each_ref().map(|level| level.value) == *values)
        };
        !ask.swings.iter().all(stands)
    }

    /// Whether something is being read.
    fn reads(&self) -> bool {
        self.quick.is_some() || self.totals.is_some() || self.slopes.is_some()
    }

    /// Whether figures or small traces are being read, and whether any rises and falls are or were.
    #[cfg(test)]
    pub fn reading(&self) -> (bool, bool) {
        let timed = self.slopes.is_some() || self.lines.iter().any(|line| line.swings.is_some());
        (self.quick.is_some() || self.totals.is_some(), timed)
    }

    /// Whether the recording has grown since a figure was read, or one is to be read again.
    fn behind(&self) -> bool {
        let grown = Some(self.grown.1);
        let grew = |line: &Line| line.read.as_ref().is_some_and(|got| got.at != grown);
        let behind = |line: &Line| line.unread() || grew(line);
        self.lines.iter().any(behind)
    }

    /// How many rows wait for a figure of the cursors as they are, and how many there are.
    pub fn waits(&self) -> (usize, usize) {
        let waits = |line: &&Line| {
            let read = line.read.as_ref().map(|got| got.of);
            let totals = line.totals.as_ref().map(|got| Some(got.of));
            read.is_none()
                || read != self.wanted(line)
                || !line.wire && self.both() && totals != Some(self.at)
                || self.opened(line) && line.swings(self.at).is_none()
        };
        (self.lines.iter().filter(waits).count(), self.lines.len())
    }

    /// Whether every figure is of the cursors as they are.
    fn whole(&self) -> bool {
        !self.moving && self.waits().0 == 0
    }

    /// Stops reading where that takes long, for Escape, whether it did: the table has the focus
    /// then, which egui let go of.
    pub fn stop(&mut self) -> bool {
        let stops = self.late && self.reads();
        if stops {
            (self.quick, self.totals, self.slopes) = (None, None, None);
            self.stopped = true;
            self.view.focus = true;
        }
        stops
    }

    /// Copies the table or saves it, once every figure the reader asked for is in.
    fn give(&mut self, ui: &Ui, on: &On<'_>, did: &mut Did) {
        let Some(wants) = self.wants.take() else {
            return;
        };
        if !self.whole() {
            self.wants = (!self.stopped).then_some(wants);
            return;
        }
        let Some(text) = in_english(|| self.text(on)) else {
            return;
        };
        match wants {
            Wants::Copy => ui.ctx().copy_text(text),
            Wants::Save => {
                let filename = if self.both() {
                    "a-to-b.tsv"
                } else {
                    "at-a.tsv"
                };
                let filename = filename.to_owned();
                did.acts.push(Act::Export(Export { filename, text }));
            }
        }
    }

    /// The cursors' times and what is between them, to the finest source's tick, for they are tied
    /// to no channel.
    fn ends(&self, on: &On<'_>) -> Option<Ends> {
        let (a, b) = self.at?;
        let (timebase, step) = (on.scene.timebase, on.scene.facts.step);
        let time = |ticks| format_interval(ticks, timebase, step);
        let long = b.map(|b| b.saturating_sub(a).saturating_abs());
        Some(Ends {
            a: time(a),
            b: b.map(time),
            length: long.map(time),
            rate: long.and_then(|long| format_rate(1, long, timebase, 1, step)),
        })
    }

    fn text(&self, on: &On<'_>) -> Option<String> {
        let ends = self.ends(on)?;
        let of = (self.both(), self.falls);
        // Their words are said again, in the table's language.
        let each = self.lines.iter().map(|line| {
            let read = line.read.as_ref().map(|got| &got.is);
            let totals = line.totals.as_ref().map(|got| &got.is);
            cells(on.info(line), (read, totals), of, on.scene.timebase)
        });
        let each: Vec<Vec<Cell>> = each.collect();
        let rows = self.lines.iter().zip(&each).map(|(line, cells)| {
            let (read, totals) = (&line.read, &line.totals);
            let (read, totals) = (read.as_ref()?, totals.as_ref().map(|got| &got.is));
            let (of, clock) = counted(Some(&read.is), totals);
            let notes = [Some(note(on.info(line), Some(&read.is))), clock];
            let notes = notes.into_iter().flatten().filter(|s| !s.is_empty());
            Some(Row {
                name: on.scene.whole(line.channel),
                channel: on.info(line),
                cells,
                note: notes.collect::<Vec<_>>().join("; "),
                of,
            })
        });
        let rows: Vec<Row<'_>> = rows.flatten().collect();
        let timed = self.lines.iter().flat_map(|line| {
            let swings = line.swings(self.at).and_then(Result::ok);
            let note = swings.map(slopes::untimed).unwrap_or_default().join("; ");
            let each = self.swung(line, on.scene.timebase);
            each.into_iter()
                .map(move |cells| (line, cells, note.clone()))
        });
        let timed: Vec<_> = timed.collect();
        let swings = timed.iter().map(|(line, cells, note)| Row {
            name: on.scene.whole(line.channel),
            channel: on.info(line),
            cells,
            note: note.clone(),
            of: None,
        });
        let swings: Vec<Row<'_>> = swings.collect();
        Some(copy::table(&ends, (&rows, self.falls), &swings))
    }
}

#[cfg(test)]
mod tests;
