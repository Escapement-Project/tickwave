//! The figure beside each row of a list, where the channel beside them is an analog one: what that
//! reads as the row starts, which the small trace has, or a figure of it over the row; and of a
//! charge, an energy or an integral, what all the rows come to together.
//!
//! Each frame says which rows it draws and what it adds up, and only that is read, on threads of
//! their own (`Viewer::alone`): the rows in sight first, then the sum.

mod sum;

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use egui::Ui;
use escapement_tickwave_present::figures::{self, Figure, SAMPLES_AT_MOST, STARTS, Totals};
use escapement_tickwave_view::shape::ChannelShape;
use escapement_tickwave_view::{Error, Recording, statistics_names};

pub(super) use self::sum::Of;
use self::sum::Sum;
use super::pairs::EVERY;
use super::table::{NONE, WAITS, is_wire, shown, shown_total, with_column};
use super::whole::To;
use super::{Export, Scene};
use crate::viewer::{Alone, Facts, Viewer, insist};

/// With more rows read than this, those out of sight go before others are asked for.
const KEPT: usize = 512;
/// How many seconds the sum takes that says how far it is.
const SLOW: f64 = 1.0;
/// Of a recording still written, what was read is read again after this many seconds, or this many
/// times as long as that took.
const AGAIN: f64 = 1.0;
const AGAIN_TIMES: f64 = 4.0;

/// How long the recording was when something was read of it.
type Grown = i64;
/// The recording and the moves figures were read with (`Viewer::read_as`).
type ReadAs = (u64, u64, Vec<(usize, i64)>);
/// How the host moves and trims the channels.
type Shape = Arc<[ChannelShape]>;

/// The next time to read again what took from `since` to `now`.
fn again(since: f64, now: f64) -> f64 {
    now + (AGAIN_TIMES * (now - since)).max(AGAIN)
}

/// The figures of the rows in sight, by where those lie.
#[derive(Default)]
struct Rows {
    /// None where there is no figure, each with how far the recording had come.
    read: HashMap<Range<i64>, (Grown, Option<f64>)>,
    sight: Vec<Range<i64>>,
    reads: Option<Reads>,
    /// When those of a recording that grows are read again.
    again: f64,
}

/// Rows being read.
struct Reads {
    rows: Vec<Range<i64>>,
    grown: Grown,
    since: f64,
    parts: Alone<(Range<i64>, Option<f64>)>,
}

/// The figure as the last column of a file of the rows, being read.
struct Column {
    to: To,
    file: Export,
    rows: Vec<Range<i64>>,
    figures: Vec<Option<f64>>,
    parts: Option<Alone<Vec<Option<f64>>>>,
}

impl Rows {
    fn take(&mut self, now: f64) {
        self.sight.clear();
        let Some(reads) = &self.reads else { return };
        let (read, ended) = reads.parts.take();
        let read = read.into_iter().map(|(at, v)| (at, (reads.grown, v)));
        self.read.extend(read);
        if ended {
            for at in &reads.rows {
                // One that ended early can't read those left.
                (self.read.entry(at.clone())).or_insert((reads.grown, None));
            }
            self.again = again(reads.since, now);
            self.reads = None;
        }
    }

    /// Has those in sight read that aren't, or not since the recording grew: in as many seconds as
    /// this says, where that is later.
    fn ask(
        &mut self,
        (viewer, shape): (&Viewer, &Shape),
        (figure, channel): (Figure, usize),
        (grown, now): (Grown, f64),
    ) -> Option<f64> {
        let read = |at: &Range<i64>, by: Grown| self.read.get(at).map(|(read, _)| *read == by);
        if let Some(reads) = &self.reads {
            let left = |at: &&Range<i64>| read(at, reads.grown) != Some(true);
            if reads
                .rows
                .iter()
                .filter(left)
                .any(|at| self.sight.contains(at))
            {
                return None;
            }
        }
        self.reads = None;
        let due = now >= self.again;
        let rows: Vec<_> = (self.sight.iter())
            .filter(|at| read(at, grown).is_none_or(|new| !new && due))
            .cloned()
            .collect();
        if rows.is_empty() {
            let old = self.sight.iter().any(|at| read(at, grown) == Some(false));
            return old.then_some(self.again - now);
        }
        if self.read.len() > KEPT {
            self.read.retain(|at, _| self.sight.contains(at));
        }
        let (all, shape) = (rows.clone(), Arc::clone(shape));
        let parts = viewer.alone(move |recording, cancel, give| {
            let Ok(kept) = kept(recording, (&shape, channel), cancel, &|_| {}) else {
                return;
            };
            for at in all {
                match over(figure, (recording, channel), within(&at, &kept), cancel) {
                    Some(v) => give((at, v)),
                    None => return,
                }
            }
        });
        self.reads = Some(Reads {
            rows,
            grown,
            since: now,
            parts,
        });
        None
    }
}

impl Column {
    fn take(&mut self) {
        let Some(parts) = &self.parts else { return };
        let (read, ended) = parts.take();
        self.figures.extend(read.into_iter().flatten());
        if ended {
            // One that ended early can't read those left.
            self.figures.resize(self.rows.len(), None);
        }
    }

    fn ask(&mut self, (viewer, shape): (&Viewer, &Shape), (figure, channel): (Figure, usize)) {
        if self.parts.is_some() {
            return;
        }
        let (rows, shape) = (self.rows.clone(), Arc::clone(shape));
        self.parts = Some(viewer.alone(move |recording, cancel, give| {
            let Ok(kept) = kept(recording, (&shape, channel), cancel, &|_| {}) else {
                return;
            };
            let (mut read, mut said) = (Vec::new(), Instant::now());
            for at in rows {
                match over(figure, (recording, channel), within(&at, &kept), cancel) {
                    Some(v) => read.push(v),
                    None => return,
                }
                if said.elapsed() >= EVERY {
                    give(std::mem::take(&mut read));
                    said = Instant::now();
                }
            }
            give(read);
        }));
    }
}

/// `figures::kept`, where `failed` is told of each read made again.
fn kept(
    recording: &Recording,
    (shape, channel): (&Shape, usize),
    cancel: &AtomicBool,
    failed: &dyn Fn(&Error),
) -> Result<Range<i64>, Error> {
    insist(cancel, failed, || figures::kept(recording, shape, channel))
}

/// What of the stretch `at` is kept.
pub(super) fn within(at: &Range<i64>, kept: &Range<i64>) -> Range<i64> {
    at.start.max(kept.start)..at.end.min(kept.end)
}

/// `figure` of a channel over `span`, none where there is none or it can't be read: outer None once
/// it is cancelled.
fn over(
    figure: Figure,
    (recording, channel): (&Recording, usize),
    span: Range<i64>,
    cancel: &AtomicBool,
) -> Option<Option<f64>> {
    let read = || figure.over(recording, channel, span.clone(), SAMPLES_AT_MOST, cancel);
    match insist(cancel, &|_| {}, read) {
        Err(Error::Cancelled) => None,
        read => Some(read.ok().flatten()),
    }
}

/// Whether channel `c` has figures over a stretch.
fn figured(facts: &Facts, c: usize) -> bool {
    let channel = facts.channels.get(c);
    channel.is_some_and(|c| !is_wire(c) && c.unavailable.is_none())
}

/// What the figure of `channel` can be, as it starts first; none where that is all it can be.
pub(super) fn words(facts: &Facts, channel: Option<usize>) -> Option<[&'static str; 5]> {
    let unit = facts.unit(channel.filter(|&c| figured(facts, c))?);
    let [a, b, c, d] = Figure::ALL.map(|figure| figure.word(unit));
    Some([STARTS, a, b, c, d])
}

#[derive(Default)]
pub(super) struct Figures {
    /// The one the reader chose, of whichever channel, in every list: none as it starts.
    chosen: Option<Figure>,
    /// That of the open list's channel, where it has figures. All below is of it.
    on: Option<(Figure, usize)>,
    read_as: Option<ReadAs>,
    shape: Shape,
    grown: Grown,
    now: f64,
    rows: Rows,
    /// What the last frame added up, and whether this one adds anything.
    of: Option<Of>,
    adds: bool,
    sum: Option<Sum>,
    stopped: bool,
    column: Option<Column>,
}

impl Figures {
    /// Those of a list that is opened now, which has the figure the last one had.
    pub fn opening(&self) -> Self {
        Self {
            chosen: self.chosen,
            ..Self::default()
        }
    }

    /// The reader chose `figure`, or with none, what the channel reads as the row starts.
    pub fn choose(&mut self, figure: Option<Figure>) {
        self.chosen = figure;
    }

    /// Reads no more.
    pub fn let_go(&mut self) {
        *self = self.opening();
    }

    /// Takes in what was read since the last frame, before any of this one is drawn.
    pub fn follow(&mut self, viewer: &Viewer, shape: &[ChannelShape], now: f64) {
        let read_as = viewer.read_as();
        if self.read_as.as_ref() != Some(&read_as) || *self.shape != *shape {
            self.let_go();
            (self.read_as, self.shape) = (Some(read_as), shape.into());
        }
        (self.grown, self.now, self.adds) = (viewer.facts().length, now, false);
        self.rows.take(now);
        if let Some(sum) = &mut self.sum {
            sum.take(now);
        }
        if let Some(column) = &mut self.column {
            column.take();
        }
    }

    /// The figures are of `channel` from here on, where that has any.
    pub fn begin(&mut self, channel: Option<usize>, facts: &Facts) {
        let on = self.chosen.zip(channel.filter(|&c| figured(facts, c)));
        if self.on != on {
            *self = Self {
                on,
                read_as: self.read_as.take(),
                shape: std::mem::take(&mut self.shape),
                grown: self.grown,
                now: self.now,
                ..self.opening()
            };
        }
    }

    /// The place of the one chosen among `words`.
    pub fn place(&self) -> usize {
        let place = |figure| Figure::ALL.iter().position(|f| *f == figure);
        self.chosen.and_then(place).map_or(0, |k| k + 1)
    }

    /// Whether one is chosen that the open list's channel has.
    pub fn on(&self) -> bool {
        self.on.is_some()
    }

    /// The unit of the channel's values, where the figure is its total.
    pub fn total<'f>(&self, facts: &'f Facts) -> Option<&'f str> {
        let (figure, channel) = self.on?;
        (figure == Figure::Total).then(|| facts.unit(channel))
    }

    /// How the figure of a row that lies at `at` reads, once it is read; outer None where it is what the
    /// channel reads as the row starts.
    pub fn value(&mut self, at: &Range<i64>, facts: &Facts) -> Option<Option<String>> {
        self.on?;
        if at.is_empty() {
            return Some(Some(NONE.to_owned()));
        }
        self.rows.sight.push(at.clone());
        let read = self.rows.read.get(at);
        Some(read.map(|(_, v)| self.says(*v, facts)))
    }

    fn says(&self, v: Option<f64>, facts: &Facts) -> String {
        match self.on.and_then(|(f, c)| Some((f, facts.channels.get(c)?))) {
            Some((Figure::Total, c)) => shown_total(c, v),
            Some((_, c)) => shown(c, v),
            None => String::new(),
        }
    }

    /// Has the rows added up that `of` says, which lie at `rows` where those aren't pairs: once it
    /// is what the last frame had too, and with none, once the list has them all.
    pub fn adds(&mut self, of: Option<Of>, rows: impl FnOnce() -> Vec<Range<i64>>) {
        let Some((Figure::Total, channel)) = self.on else {
            return;
        };
        self.adds = true;
        if self.sum.as_ref().map(|sum| &sum.of) != of.as_ref() {
            (self.sum, self.stopped) = (None, false);
        }
        if self.sum.is_none() && self.of == of {
            let now = (self.grown, self.now);
            self.sum = of.clone().map(|of| Sum::new(channel, of, rows(), now));
        }
        self.of = of;
    }

    /// What the rows come to together as that reads, and what that is or why there is none; none
    /// where nothing is added up.
    pub fn sum(&self, scene: &Scene<'_>) -> Option<(String, String)> {
        let (figure, channel) = self.on.filter(|_| self.adds)?;
        let word = figure.word(scene.facts.unit(channel));
        let of = || {
            format!(
                "The {word} of {} over each, added up",
                scene.named(channel).whole
            )
        };
        let Some(sum) = &self.sum else {
            return Some((WAITS.to_owned(), of()));
        };
        Some(match &sum.totals {
            None => (WAITS.to_owned(), sum.unread.clone().unwrap_or_else(of)),
            Some(None) => (NONE.to_owned(), "It can't be read".to_owned()),
            Some(Some(totals)) => {
                let is = totals.sum();
                let why = match is {
                    None => "None of them holds a sample".to_owned(),
                    Some(is) if is.is_finite() => of(),
                    Some(_) => "One of them holds too many samples to read".to_owned(),
                };
                (self.says(is, scene.facts), why)
            }
        })
    }

    /// The rows by what they come to, once all of them are added up, with a number that is another as
    /// they are others.
    pub fn totals(&mut self) -> Option<(&mut Totals, u64)> {
        let sum = self.sum.as_mut()?;
        Some((sum.totals.as_mut()?.as_mut()?, sum.stamp))
    }

    /// How much of the sum is read, where that takes long or was stopped.
    pub fn part(&self) -> Option<f32> {
        let sum = self.sum.as_ref().filter(|sum| sum.waits())?;
        (self.stopped || self.now - sum.since > SLOW).then_some(sum.share)
    }

    pub fn stopped(&self) -> bool {
        self.stopped
    }

    /// Whether it says how far a sum is that goes on.
    pub fn reads(&self) -> bool {
        !self.stopped && self.part().is_some()
    }

    /// Adds up no more until the reader has it go on. Whether it did.
    pub fn stop(&mut self) -> bool {
        let reads = self.reads();
        self.stopped |= reads;
        reads
    }

    /// Stops, or goes on.
    pub fn turn(&mut self) {
        self.stopped = !self.stopped;
    }

    /// Reads the figure of each of `rows` as the last column of `file`, which then goes `to` where the
    /// reader wants it.
    pub fn write(&mut self, to: To, file: Export, rows: Vec<Range<i64>>) {
        self.column = Some(Column {
            to,
            file,
            figures: Vec::with_capacity(rows.len()),
            rows,
            parts: None,
        });
    }

    pub fn writes_no_more(&mut self) {
        self.column = None;
    }

    /// Where the file goes that is being written, and how much of its column is read.
    pub fn writes(&self) -> Option<(To, f32)> {
        let column = self.column.as_ref()?;
        let share = column.figures.len() as f32 / column.rows.len().max(1) as f32;
        Some((column.to, share))
    }

    /// The file that was asked for, once all of its column is read.
    pub fn written(&mut self, scene: &Scene<'_>) -> Option<(To, Export)> {
        let all = |c: &mut Column| c.figures.len() == c.rows.len();
        let Column {
            to,
            mut file,
            figures,
            ..
        } = self.column.take_if(all)?;
        let (figure, channel) = self.on?;
        let unit = scene.facts.unit(channel);
        let head = format!("{} {}", scene.named(channel).whole, figure.word(unit));
        let of = match figure {
            Figure::Total => statistics_names(unit).1,
            _ => unit.to_owned(),
        };
        let says: Vec<String> = figures.iter().map(|v| self.says(*v, scene.facts)).collect();
        file.text = with_column(&file.text, (&head, &of), &says);
        Some((to, file))
    }

    /// Reads on, as far as this frame has use for it.
    pub fn ask(&mut self, ui: &Ui, viewer: &Viewer) {
        if !self.adds {
            (self.of, self.sum) = (None, None);
        }
        let Some(on) = self.on else { return };
        let (from, now) = ((viewer, &self.shape), (self.grown, self.now));
        let mut next = self.rows.ask(from, on, now);
        if let Some(sum) = &mut self.sum {
            let turn = self.rows.reads.is_none();
            let again = sum.goes(from, (self.stopped, turn), now);
            let slow = (sum.waits() && !self.stopped).then_some(sum.since + SLOW - self.now);
            next = next
                .into_iter()
                .chain(again)
                .chain(slow.filter(|s| *s > 0.0))
                .reduce(f64::min);
        } else if self.of.is_some() {
            next = Some(0.0);
        }
        if let Some(column) = &mut self.column {
            column.ask(from, on);
        }
        if let Some(next) = next {
            ui.ctx().request_repaint_after_secs(next as f32);
        }
    }
}
