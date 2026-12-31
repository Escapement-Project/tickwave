//! The form that makes a digital channel from an analog one (`Graph::two_levels`): where its two levels
//! are and how they read, and what they give, which threads of their own read.

use std::ops::Range;
use std::sync::Arc;
use std::task::Poll;

use egui::Context;
use escapement_tickwave_look::thresholds::Thresholds;
use escapement_tickwave_look::{Crossings, Edge, Tails, Trace, rests};
use escapement_tickwave_present::levels::{self, Value};
use escapement_tickwave_present::worked::{End, dragged};
use escapement_tickwave_view::columns::Grid;
use escapement_tickwave_view::readouts::{
    NiceStep, Unit, format_scaled, nice_step, prefixed_units, rational, round_at, unit_for,
};

use crate::viewer::{Alone, Viewer};

/// For how long the levels hold still before their edges are counted, in seconds.
const HOLDS: f64 = 0.25;
/// What the row says whose reading ended without anything.
const STOPPED: &str = "The reader stopped.";

/// The form that makes a digital channel from an analog one, which the host keeps for as long as it's
/// open (`Graph::two_levels`).
pub struct TwoLevels {
    of: usize,
    /// The channel it changes, and that one's levels.
    changes: Option<(usize, [f64; 2])>,
    /// What it's called while nothing is typed.
    named: String,
    pub(crate) name: String,
    /// The low one, then the high one: None until it's known where they start.
    at: Option<[Level; 2]>,
    starts: Option<Alone<Result<Option<[f64; 2]>, String>>>,
    pub(crate) typing: Option<Typing>,
    pub(crate) grab: Option<Grab>,
    /// The high level's flag takes the focus as it's next drawn.
    pub(crate) fresh: bool,
    /// The pointer is on a level, or drags one.
    pub(crate) held: bool,
    /// The edge that the pointer is near, for the frame.
    pub(crate) edge: Option<Edge>,
    /// Escape is the form's: nothing had the focus as the last frame ended, or what did is the graph's.
    pub(crate) escapes: bool,
    works: bool,
    failed: Option<String>,
    asked: Option<LevelsAsked>,
    /// What was decoded for one pair of levels, for the next.
    tails: Arc<Tails>,
    drawn: Option<Drawn>,
    drawing: Option<(Of, Grid, Reading<Trace>)>,
    undrawn: Option<(Of, Grid, String)>,
    /// What the levels were as they last changed, and when that was.
    since: Option<(Of, f64)>,
    count: Option<(Of, Result<u64, String>)>,
    counting: Option<(Of, Reading<u64>)>,
    near: Near,
}

/// What the reader asked of the form (`TwoLevels::asked`).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum LevelsAsked {
    /// To put it away, which a change that changes nothing asks too.
    Shut,
    /// To make the channel: high from the first sample at or over `high` until one at or under `low`,
    /// both in the unit of the channel it's from.
    Make { name: String, low: f64, high: f64 },
}

type Reading<T> = Alone<Result<T, String>>;

/// What was read, and as what: the viewer, its recording, its channels' moves, and the two levels.
#[derive(Clone, Debug, PartialEq)]
struct Of {
    read_as: (u64, u64, Vec<(usize, i64)>),
    levels: [f64; 2],
}

/// The digital trace over the columns of a grid.
pub(crate) struct Drawn {
    of: Of,
    pub grid: Grid,
    pub trace: Trace,
}

impl Drawn {
    /// The channels' moves it was read with.
    pub fn moves(&self) -> &[(usize, i64)] {
        &self.of.read_as.2
    }
}

/// The edge that the pointer is near.
#[derive(Default)]
struct Near {
    /// The tick last asked about, and how far from it an edge can be.
    asked: Option<(Of, i64, i64)>,
    reading: Option<(Of, Reading<Option<Edge>>)>,
    found: Option<(Of, Edge)>,
}

#[derive(Clone, Debug, PartialEq)]
struct Level {
    value: f64,
    /// As it was typed, where a step of the scale can't say it.
    typed: Option<String>,
}

impl From<f64> for Level {
    fn from(value: f64) -> Self {
        Self { value, typed: None }
    }
}

/// What is typed in a level's field.
pub(crate) struct Typing {
    pub end: End,
    pub text: String,
    was: [Level; 2],
    pub wrong: bool,
}

/// A level held by the pointer, `off` points under it.
pub(crate) struct Grab {
    pub end: End,
    pub off: f32,
    was: [Level; 2],
}

/// The values that a row's scale tells apart: the multiples of the value of one point of it, out to the
/// next round one, all in the unit that its ends read in.
pub(crate) struct Steps {
    ends: (f64, f64),
    step: NiceStep,
    /// The step's 1, 2 or 5.
    digit: i128,
    units: Vec<Unit>,
    unit: Unit,
}

impl Steps {
    /// Those of a scale from `lo` to `hi` over `tall` points, of a channel in `unit`.
    pub fn new((lo, hi): (f64, f64), tall: f32, unit: &str) -> Option<Self> {
        let step = nice_step((hi - lo) / f64::from(tall.max(1.0)))?;
        let units = prefixed_units(unit);
        let [low, high, digit] = [lo, hi, step.step].map(|v| at_place(v, step.place));
        let (low, high) = (low?, high?);
        let larger = if low.unsigned_abs() > high.unsigned_abs() {
            low
        } else {
            high
        };
        let unit = unit_for(larger, step.place, &units).clone();
        Some(Self {
            ends: (lo, hi),
            step,
            digit: digit?,
            units,
            unit,
        })
    }

    /// `n` steps from 0, as the nearest double its decimals have.
    fn times(&self, n: f64) -> f64 {
        let scaled = n as i128 * self.digit;
        let exact = format!("{scaled}e{}", self.step.place).parse();
        exact.unwrap_or(n * self.step.step)
    }

    /// The step nearest `value` that the scale shows.
    pub fn on(&self, value: f64) -> f64 {
        let [lo, hi, at] = [self.ends.0, self.ends.1, value].map(|v| v / self.step.step);
        // A value on a step can be a hair past it in binary.
        let (least, most) = ((lo - 1e-9).ceil(), (hi + 1e-9).floor());
        self.times(at.round().min(most).max(least))
    }

    pub fn says(&self, value: f64) -> String {
        self.says_at(value, self.step.place)
    }

    fn says_at(&self, value: f64, place: i32) -> String {
        let scaled = at_place(value, place).unwrap_or_default();
        format_scaled(scaled, place, &self.units, Some(&self.unit))
    }

    /// The place of `value`'s own last digit.
    fn own_place(value: f64) -> i32 {
        rational(value).map_or(0, |(_, d)| -(d.ilog10() as i32))
    }

    fn reads(&self, level: &Level) -> String {
        let own = Self::own_place(level.value);
        match &level.typed {
            Some(typed) if own < self.step.place => typed.clone(),
            _ => self.says_at(level.value, own.min(self.step.place)),
        }
    }

    /// The ends of the scale, as wide as what it says of a value on it can be.
    pub fn ends(&self) -> [String; 2] {
        [self.says(self.ends.0), self.says(self.ends.1)]
    }
}

/// `value` as a whole number of 10^`place`.
fn at_place(value: f64, place: i32) -> Option<i128> {
    rational(value).and_then(|(n, d)| round_at(n, d, place))
}

pub(crate) const ENDS: [End; 2] = [End::High, End::Low];

fn index(end: End) -> usize {
    match end {
        End::Low => 0,
        End::High => 1,
    }
}

impl TwoLevels {
    /// For a digital channel from the analog one `of`, `named` so until the reader types a name. Its
    /// levels start at a third and two thirds of the way between the two values that `of` rests at.
    pub fn new(of: usize, named: impl Into<String>) -> Self {
        let named = named.into();
        Self {
            of,
            changes: None,
            name: named.clone(),
            named,
            at: None,
            starts: None,
            typing: None,
            grab: None,
            fresh: true,
            held: false,
            edge: None,
            escapes: true,
            works: false,
            failed: None,
            asked: None,
            tails: Arc::default(),
            drawn: None,
            drawing: None,
            undrawn: None,
            since: None,
            count: None,
            counting: None,
            near: Near::default(),
        }
    }

    /// For other levels of the digital channel `made`, whose are `low` and `high` now, in the unit of the
    /// channel it's from. Its row gives way to the form's.
    pub fn changes(mut self, made: usize, levels: [f64; 2]) -> Self {
        self.changes = Some((made, levels));
        self.at = Some(levels.map(Level::from));
        self
    }

    /// The same form in another recording, where the channel it is on has the number `of`, and the one
    /// it changes `changes`.
    pub fn onto(self, of: usize, changes: Option<usize>) -> Self {
        Self {
            changes: changes.zip(self.changes).map(|(c, was)| (c, was.1)),
            name: self.name,
            at: self.at,
            typing: self.typing,
            fresh: self.fresh,
            ..Self::new(of, self.named)
        }
    }

    /// The analog channel it is on.
    pub fn channel(&self) -> usize {
        self.of
    }

    /// The digital channel it changes.
    pub fn changed(&self) -> Option<usize> {
        self.changes.map(|(made, _)| made)
    }

    /// What the reader asked of it since this was last called.
    pub fn asked(&mut self) -> Option<LevelsAsked> {
        self.asked.take()
    }

    /// Whether what was asked is being made: until then the levels hold still.
    pub fn works(&mut self, on: bool) {
        self.works = on;
    }

    /// Says why the channel can't be made, until something of it changes.
    pub fn refused(&mut self, why: impl Into<String>) {
        self.failed = Some(why.into());
    }

    pub(crate) fn is_working(&self) -> bool {
        self.works
    }

    pub(crate) fn shut(&mut self) {
        self.asked = Some(LevelsAsked::Shut);
    }

    pub(crate) fn named(&self) -> &str {
        &self.named
    }

    /// Asks for the channel.
    pub(crate) fn make(&mut self) {
        let Some([low, high]) = self.values() else {
            return;
        };
        let name = match self.name.trim() {
            "" => self.named.clone(),
            name => name.to_owned(),
        };
        self.failed = None;
        let is = self.changes.is_some_and(|(_, was)| was == [low, high]);
        self.asked = Some(match is && name == self.named {
            true => LevelsAsked::Shut,
            false => LevelsAsked::Make { name, low, high },
        });
    }

    /// The low level and the high one, once it's known where they start.
    pub(crate) fn values(&self) -> Option<[f64; 2]> {
        self.at.as_ref().map(|at| at.each_ref().map(|l| l.value))
    }

    pub(crate) fn is_one(&self) -> bool {
        self.values().is_some_and(|[low, high]| low == high)
    }

    pub(crate) fn value(&self, end: End) -> f64 {
        self.values().map_or(f64::NAN, |at| at[index(end)])
    }

    /// How level `end` reads on the scale of `steps`.
    pub(crate) fn reads(&self, end: End, steps: &Steps) -> String {
        let at = self.at.as_ref().map(|at| &at[index(end)]);
        at.map(|level| steps.reads(level)).unwrap_or_default()
    }

    /// Takes level `end` to the step of `steps` nearest `to`: the one that goes.
    pub(crate) fn take(&mut self, end: End, to: f64, steps: &Steps) -> End {
        let now = self.at.clone();
        now.map_or(end, |now| self.goes(now, (end, to), steps))
    }

    /// Takes level `end` of `from` towards `to`: the one that goes. It stops at the other, and where
    /// they are one in `from`, the way it goes says which.
    fn goes(&mut self, mut from: [Level; 2], (end, to): (End, f64), steps: &Steps) -> End {
        let values = from.each_ref().map(|l| l.value);
        let (end, at) = dragged(values, end, steps.on(to));
        from[index(end)] = at[index(end)].into();
        self.set(from);
        end
    }

    /// Takes level `end` so many steps up.
    pub(crate) fn step(&mut self, end: End, by: f64, steps: &Steps) -> End {
        self.take(end, self.value(end) + by * steps.step.step, steps)
    }

    /// The pointer takes hold of level `end`, which is `off` points from it.
    pub(crate) fn hold(&mut self, end: End, off: f32) {
        self.grab = self.at.clone().map(|was| Grab { end, off, was });
    }

    /// Takes the level held to where `to` says for how far it is from the pointer: the one that goes.
    pub(crate) fn drag(&mut self, to: impl FnOnce(f32) -> f64, steps: &Steps) -> Option<End> {
        let grab = self.grab.as_ref()?;
        // From where they were as it was taken: so one that meets the other stays there.
        let end = self.goes(grab.was.clone(), (grab.end, to(grab.off)), steps);
        if let Some(grab) = &mut self.grab {
            grab.end = end;
        }
        Some(end)
    }

    /// Puts the levels back to where they were as the pointer took one: whether it had.
    pub(crate) fn put_back(&mut self) -> bool {
        let Some(grab) = self.grab.take() else {
            return false;
        };
        self.set(grab.was);
        true
    }

    /// The field of level `end` has `text` now, for a channel in `unit`: the level goes there at once
    /// where it is one, as far as the other lets it.
    pub(crate) fn types(&mut self, end: End, text: String, (steps, unit): (&Steps, &str)) {
        let Some(at) = self.at.clone() else { return };
        let was = (self.typing.take()).filter(|t| t.end == end);
        let was = was.map_or_else(|| at.clone(), |t| t.was);
        let shown = levels::Level::Value(Value {
            value: self.value(end),
            says: steps.reads(&was[index(end)]),
        });
        let to = match levels::Level::typed(&text, unit, &shown) {
            Some(levels::Level::Value(to)) => Some(to),
            _ => None,
        };
        let wrong = to.is_none();
        if let Some(Value { value, says }) = to {
            let other = &at[1 - index(end)];
            let past = match end {
                End::Low => value > other.value,
                End::High => value < other.value,
            };
            let to = match past {
                true => other.clone(),
                false => Level {
                    value,
                    typed: Some(says),
                },
            };
            let mut at = at;
            at[index(end)] = to;
            self.set(at);
        }
        self.typing = Some(Typing {
            end,
            text,
            was,
            wrong,
        });
    }

    /// What is typed goes: the level is as it was before, or as it was typed where that `stays`.
    pub(crate) fn typed(&mut self, stays: bool) {
        if let Some(typing) = self.typing.take()
            && !stays
        {
            self.set(typing.was);
        }
    }

    /// Its name was typed over.
    pub(crate) fn renamed(&mut self) {
        self.failed = None;
    }

    fn set(&mut self, at: [Level; 2]) {
        if self.at.as_ref() != Some(&at) {
            self.failed = None;
            self.at = Some(at);
        }
    }

    /// Has the levels start where they should, once that is read: at the middle of the scale of `steps`
    /// for a channel that rests at one value alone.
    fn start(&mut self, viewer: &Viewer, steps: &Steps) {
        if self.at.is_some() {
            return;
        }
        let of = self.of;
        let read = || viewer.answered(move |recording, cancel| rests(recording, of, cancel));
        let Poll::Ready(starts) = self.starts.get_or_insert_with(read).answer() else {
            return;
        };
        self.starts = None;
        let between = |rests| Thresholds::between(rests, steps.step.step);
        let at = starts.and_then(Result::ok).flatten().map(between);
        let at = at.map(|at| [at.low, at.high]);
        let at = at.filter(|at| at.iter().all(|v| v.is_finite()));
        let middle = steps.on(f64::midpoint(steps.ends.0, steps.ends.1));
        self.at = Some(at.unwrap_or([middle; 2]).map(Level::from));
    }

    fn of(&self, viewer: &Viewer) -> Option<Of> {
        Some(Of {
            read_as: viewer.read_as(),
            levels: self.values()?,
        })
    }

    /// Takes in what was read, and asks for what the levels need next: the trace over `grid` as soon as
    /// the one under way is there, and how many edges there are once the levels have held still.
    pub(crate) fn read(
        &mut self,
        ctx: &Context,
        viewer: &Viewer,
        grid: Option<Grid>,
        steps: &Steps,
    ) {
        self.start(viewer, steps);
        let Some(of) = self.of(viewer) else { return };
        if let Some(grid) = grid {
            self.draw(viewer, &of, grid);
        }
        self.counts(ctx, viewer, of);
    }

    /// What `give` makes of the edges that `of` has.
    fn ask<T: Send + 'static>(
        &self,
        viewer: &Viewer,
        of: &Of,
        give: impl Fn(&Crossings<'_>) -> Result<T, escapement_tickwave_view::Error> + Send + 'static,
    ) -> Reading<T> {
        let (channel, tails) = (self.of, Arc::clone(&self.tails));
        let [low, high] = of.levels;
        viewer.answered(move |recording, cancel| {
            let at = Thresholds { low, high };
            give(&Crossings::new(recording, channel, at, &tails, cancel)?)
        })
    }

    fn draw(&mut self, viewer: &Viewer, of: &Of, grid: Grid) {
        if let Some((read, over, reading)) = self.drawing.take_if(|d| d.0.read_as == of.read_as) {
            match reading.answer() {
                Poll::Pending => {
                    self.drawing = Some((read, over, reading));
                    return;
                }
                Poll::Ready(Some(Ok(trace))) => {
                    self.drawn = Some(Drawn {
                        of: read,
                        grid: over,
                        trace,
                    });
                }
                Poll::Ready(why) => {
                    let why = why.and_then(Result::err);
                    let why = why.unwrap_or_else(|| STOPPED.to_owned());
                    self.undrawn = Some((read, over, why));
                }
            }
        }
        let drawn = (self.drawn.as_ref()).is_some_and(|d| d.of == *of && d.grid == grid);
        let tried = (self.undrawn.as_ref()).is_some_and(|u| u.0 == *of && u.1 == grid);
        if !drawn && !tried {
            let trace = self.ask(viewer, of, move |crossings| crossings.trace(&grid));
            self.drawing = Some((of.clone(), grid, trace));
        }
    }

    fn counts(&mut self, ctx: &Context, viewer: &Viewer, of: Of) {
        let now = ctx.input(|i| i.time);
        if self.since.as_ref().is_none_or(|since| since.0 != of) {
            self.since = Some((of.clone(), now));
        }
        // One of other levels is no longer wanted, and stops as it's dropped.
        self.counting.take_if(|counting| counting.0 != of);
        if let Some((_, counting)) = &self.counting {
            let Poll::Ready(count) = counting.answer() else {
                return;
            };
            let count = count.unwrap_or_else(|| Err(STOPPED.to_owned()));
            self.counting = None;
            self.count = Some((of, count));
            return;
        }
        if self.count.as_ref().is_some_and(|count| count.0 == of) {
            return;
        }
        let held = self.since.as_ref().map_or(0.0, |since| now - since.1);
        if held < HOLDS {
            ctx.request_repaint_after_secs((HOLDS - held) as f32);
            return;
        }
        // A channel at one value alone has the levels on one another where it never goes.
        let counting = self.ask(viewer, &of, |crossings| crossings.count(0..u64::MAX));
        self.counting = Some((of, counting));
    }

    /// The last trace read, which stands until the next is there.
    pub(crate) fn drawn(&self) -> Option<&Drawn> {
        self.drawn.as_ref()
    }

    /// How many edges the levels as they are give in the whole channel, once it's known.
    pub(crate) fn count(&self) -> Option<u64> {
        let (of, count) = self.count.as_ref()?;
        let now = Some(of.levels) == self.values();
        count.as_ref().ok().copied().filter(|_| now)
    }

    /// Why there's no channel to make, or none to show.
    pub(crate) fn problem(&self) -> Option<&str> {
        let count = self.count.as_ref().and_then(|c| c.1.as_ref().err());
        let undrawn = self.undrawn.as_ref().map(|u| &u.2);
        let now = |of: &Of| Some(of.levels) == self.values();
        let count = count.filter(|_| self.count.as_ref().is_some_and(|c| now(&c.0)));
        let undrawn = undrawn.filter(|_| self.undrawn.as_ref().is_some_and(|u| now(&u.0)));
        let why = self.failed.as_ref().or(undrawn).or(count);
        why.map(String::as_str)
    }

    /// The edge of the trace drawn nearest `tick`, no more than `within` ticks from it: until that is
    /// read, the last one found, where it's as near.
    pub(crate) fn near(&mut self, viewer: &Viewer, tick: i64, within: i64) -> Option<Edge> {
        let of = self.drawn.as_ref()?.of.clone();
        let near = &mut self.near;
        // One of other levels is no longer wanted, and stops as it's dropped.
        if let Some((read, reading)) = near.reading.take().filter(|r| r.0 == of) {
            match reading.answer() {
                Poll::Pending => near.reading = Some((read, reading)),
                Poll::Ready(edge) => {
                    let edge = edge.and_then(Result::ok).flatten();
                    near.found = edge.map(|edge| (read, edge));
                }
            }
        }
        let asks = (of, tick, within);
        if self.near.reading.is_none() && self.near.asked.as_ref() != Some(&asks) {
            let give = move |crossings: &Crossings<'_>| crossings.nearest(tick, within);
            let reading = self.ask(viewer, &asks.0, give);
            self.near.reading = Some((asks.0.clone(), reading));
            self.near.asked = Some(asks.clone());
        }
        let (read, edge) = self.near.found.as_ref()?;
        let reach: Range<i64> = tick.saturating_sub(within)..tick.saturating_add(within);
        (*read == asks.0 && reach.contains(&edge.tick)).then_some(*edge)
    }

    /// Whether anything is still being read.
    #[cfg(test)]
    pub(crate) fn waits(&self) -> bool {
        self.at.is_none() || self.drawing.is_some() || self.counting.is_some() || {
            let counted = self.count.as_ref().map(|c| c.0.levels);
            counted != self.values()
        }
    }
}
