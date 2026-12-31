//! Where a graph's parts sit, and the window across its plot: what laying out decides, and drawing,
//! the probe, the cursors and the notes read.

use std::ops::Range;

use egui::{Pos2, Rect};
use escapement_tickwave_view::format::annotations::Annotation;
use escapement_tickwave_view::overlay::Overlay;
use escapement_tickwave_view::{alike, moved_with};

use crate::column::Placed;
use crate::rows::Row;
use crate::state::{Kept, ShapeState};
use crate::viewer::{Facts, Viewer};

pub(crate) const AXIS_HEIGHT: f32 = 24.0;
/// Room above and below the key's labels.
pub(crate) const KEY_PAD: f32 = 3.0;
/// In an overlaid row's names column, from a swatch of its key to its trace's name, and from the
/// label and the key to the marks, as the web view's.
pub(crate) const KEY_GAP: f32 = 4.0;
pub(crate) const MARKS_GAP: f32 = 10.0;
/// A group's head band (`ShapeState::set_groups`): its name at the labels' size, with room above
/// and below, as the web view's `HEAD_PX`.
pub(crate) const HEAD: f32 = 22.0;

/// Where the graph's parts sit, in points.
#[derive(Clone, Debug)]
pub(crate) struct Layout {
    pub rect: Rect,
    /// The names column left of the plot, beside every row: the value scales beside the traces,
    /// the lanes' names, and the rows' handles.
    pub gutter: Rect,
    /// Right of the names column, from the graph's top or the cursors' strip to the time axis:
    /// what shows of the rows, and above them of the lane of notes where that is drawn. With
    /// `column`, from the lane of notes or the time axis to the graph's foot.
    pub plot: Rect,
    /// The rows, which run on under the strip and the time axis where those are held in sight
    /// (`Graph::layout`): `on_rows` says whether a point is on what shows of them.
    pub traces: Vec<Rect>,
    pub lanes: Vec<Rect>,
    /// The rows a decode draws, across the plot as the others are.
    pub held: Vec<Rect>,
    /// What each lane has under it, `Rect::NOTHING` where that is nothing.
    pub under: Vec<Rect>,
    /// The row of a digital channel being made, `Rect::NOTHING` where none is.
    pub made: Rect,
    /// The rows from the top: an overlaid row's is its first trace's.
    pub order: Vec<Row>,
    /// The overlaid rows, whose traces share the first's rect in `traces`.
    pub overlaid: Vec<Overlaid>,
    /// The head bands of a graph that shapes grouped channels, from the top.
    pub heads: Vec<Head>,
    /// The whole recording small over the rest (`Graph::overview`), as wide as the plot.
    pub overview: Option<Rect>,
    /// The strip across the graph's top that the cursors' flags lie in, in a graph with cursors.
    /// With `overview`, the lane under that its curves run down.
    pub strip: Option<Rect>,
    pub axis: Rect,
    /// The height the rows share, in a graph of a fixed height.
    pub room: Option<f32>,
    /// A label's row, a sub-lane's label among them.
    pub label_row: f32,
    /// A value scale's figure's row, which an overlaid row's marks stack in.
    pub figure_row: f32,
    /// The lane of notes, across the plot right over the first row, where it shows.
    pub notes: Option<Rect>,
    /// The key of the recording's paint roles, under the time axis: kept whenever the recording
    /// declares a role, so its height never changes as the reader moves.
    pub key: Option<Rect>,
    /// The names' column of `Graph::names_column`, where the graph has one.
    pub column: Option<Placed>,
    /// The keys under the names there.
    pub keys: Vec<Keyed>,
    /// The rows that stay in sight at the plot's top (`Graph::kept`), where any do.
    pub stays: Option<Stays>,
}

/// The key of who drives `channel` under its name: its roles' places among the frame's, and how many
/// lines it takes.
#[derive(Clone, Debug)]
pub(crate) struct Keyed {
    pub channel: usize,
    pub roles: Vec<usize>,
    pub lines: usize,
}

/// The rows that stay in sight at the plot's top while the others scroll: how many, from the first,
/// where the last of them ends, and whether others lie under them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Stays {
    pub rows: usize,
    pub foot: f32,
    pub over: bool,
}

/// The rows that are drawn, and take the pointer, in one part of the plot: all of them, or while
/// some lie under those that stay in sight, the others and those.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Whole,
    Others,
    Kept,
}

impl Layout {
    /// The parts to draw its rows in, one after the other.
    pub(crate) fn parts(&self) -> &'static [Part] {
        match self.stays {
            Some(Stays { over: true, .. }) => &[Part::Others, Part::Kept],
            _ => &[Part::Whole],
        }
    }

    /// Whether row `r` stays in sight, an overlaid one by its first trace.
    pub(crate) fn keeps(&self, r: Row) -> bool {
        (self.stays).is_some_and(|s| self.order[..s.rows].contains(&r))
    }

    /// The part row `r` is in, an overlaid one by its first trace.
    pub(crate) fn part_of(&self, r: Row) -> Part {
        match self.parts() {
            [Part::Whole] => Part::Whole,
            _ if self.keeps(r) => Part::Kept,
            _ => Part::Others,
        }
    }

    /// Where `part` of the rows shows, with their names.
    pub(crate) fn seen(&self, part: Part) -> Rect {
        let rows = self.rows();
        let foot = self.stays.map_or(rows.top(), |s| s.foot.min(rows.bottom()));
        match part {
            Part::Whole => rows,
            Part::Others => rows.with_min_y(foot),
            Part::Kept => rows.with_max_y(foot),
        }
    }

    /// Where row `r` shows.
    pub(crate) fn seen_of(&self, r: Row) -> Rect {
        self.seen(self.part_of(r))
    }

    /// The row that shows at `y`.
    pub(crate) fn row_at(&self, y: f32) -> Option<Row> {
        (self.order.iter().copied())
            .find(|&r| self.row(r).y_range().contains(y) && self.seen_of(r).y_range().contains(y))
    }

    /// The lane that shows at `y`.
    pub(crate) fn lane_at(&self, y: f32) -> Option<usize> {
        match self.row_at(y)? {
            Row::Lane(k) => Some(k),
            _ => None,
        }
    }

    /// The trace whose row shows at `y`, the first of an overlaid one's.
    pub(crate) fn trace_at(&self, y: f32) -> Option<usize> {
        match self.row_at(y)? {
            Row::Trace(i) => Some(i),
            _ => None,
        }
    }

    /// What shows of the rows and of their names, between the strip and the time axis.
    pub(crate) fn rows(&self) -> Rect {
        Rect::from_x_y_ranges(self.rect.x_range(), self.plot.y_range())
    }

    /// The plot's part of the graph between its strip and the end of its rows and their axis.
    pub(crate) fn ground(&self) -> Rect {
        let top = self.strip.map_or(self.rect.top(), |s| s.bottom());
        let bottom = self.axis.bottom().max(self.plot.bottom());
        Rect::from_x_y_ranges(self.plot.x_range(), top..=bottom)
    }

    /// Whether `p` is on the whole recording small over the rest.
    pub(crate) fn on_overview(&self, p: Pos2) -> bool {
        self.overview.is_some_and(|o| o.contains(p))
    }

    /// Whether `p` is beside what shows of the rows.
    pub(crate) fn on_rows(&self, p: Pos2) -> bool {
        self.plot.y_range().contains(p.y)
    }

    /// Whether `p` is on the lane of notes: beside the rows, or over them where the column has it.
    pub(crate) fn on_notes(&self, p: Pos2) -> bool {
        match self.column {
            Some(_) => self.notes.is_some_and(|n| n.contains(p)),
            None => self.on_rows(p),
        }
    }

    /// Whether `p` is on the plot, the lane of notes over it included.
    pub(crate) fn plotted(&self, p: Pos2) -> bool {
        self.plot.contains(p)
            || self
                .notes
                .is_some_and(|n| n.contains(p) && self.on_notes(p))
    }

    /// Whether `y` is past the rows on the time axis's side, where nothing under it is a lane's.
    pub(crate) fn past_rows(&self, y: f32) -> bool {
        match self.column {
            Some(_) => y < self.plot.top(),
            None => y >= self.axis.top(),
        }
    }

    /// Where a line down the rows ends.
    pub(crate) fn foot(&self) -> f32 {
        match self.column {
            Some(_) => self.plot.bottom(),
            None => self.axis.top(),
        }
    }

    /// Moves row `r` down by `by`.
    pub(crate) fn move_row(&mut self, r: Row, by: f32) {
        let by = egui::vec2(0.0, by);
        match r {
            Row::Lane(k) => self.lanes[k] = self.lanes[k].translate(by),
            Row::Held(k) => self.held[k] = self.held[k].translate(by),
            Row::Under(k) => self.under[k] = self.under[k].translate(by),
            Row::Made(_) => self.made = self.made.translate(by),
            Row::Trace(i) => {
                let row = self.traces[i].translate(by);
                for t in self.row_traces(i).collect::<Vec<_>>() {
                    self.traces[t] = row;
                }
            }
        }
    }

    pub(crate) fn row(&self, r: Row) -> Rect {
        match r {
            Row::Trace(i) => self.traces[i],
            Row::Lane(k) => self.lanes[k],
            Row::Held(k) => self.held[k],
            Row::Under(k) => self.under[k],
            Row::Made(_) => self.made,
        }
    }

    /// The overlaid row trace `i` is drawn in, if it is.
    pub(crate) fn overlaid_of(&self, i: usize) -> Option<&Overlaid> {
        (self.overlaid.iter()).find(|o| o.traces.iter().any(|&(t, _)| t == i))
    }

    /// The overlaid row trace `i` is drawn in where its traces share one scale.
    pub(crate) fn shared(&self, i: usize) -> Option<&Overlaid> {
        self.overlaid_of(i).filter(|o| o.shared)
    }

    /// The traces drawn in trace `i`'s row: itself, or its overlaid row's in its list's order.
    pub(crate) fn row_traces(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        let overlaid = self.overlaid_of(i);
        let alone = overlaid.is_none().then_some(i);
        alone.into_iter().chain(
            overlaid
                .into_iter()
                .flat_map(|o| o.traces.iter().map(|t| t.0)),
        )
    }

    /// Whether trace `i` is a later trace of an overlaid row, which has no row of its own: its
    /// first trace's stands for the row.
    pub(crate) fn later(&self, i: usize) -> bool {
        self.overlaid_of(i).is_some_and(|o| o.traces[0].0 != i)
    }
}

#[cfg(test)]
impl Layout {
    /// From the plot's top to the last trace's bottom, or with no trace to the first row's top:
    /// the traces and the band over them where the traces come first.
    pub(crate) fn traced(&self) -> Rect {
        let bottom = match self.traces.iter().map(|r| r.bottom()).reduce(f32::max) {
            Some(b) => b,
            None => self
                .order
                .first()
                .map_or(self.plot.bottom(), |&r| self.row(r).top()),
        };
        Rect::from_min_max(self.plot.min, Pos2::new(self.plot.right(), bottom))
    }
}

/// A group's head band, above a row whose group differs from the row's above: the group, by its
/// place in the host's `ShapeState`, the row it heads, by its place in the order, and the band,
/// across the names column and the plot.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Head {
    pub group: usize,
    pub place: usize,
    pub rect: Rect,
}

/// An overlay's row: the overlay, by its index in those the graph draws, whether its traces share
/// one scale, and its traces shown, in its list's order, each by its index among the graph's traces
/// and its place in the list. The first stands for the row: the rows' order names it. With
/// `Graph::names_column` and a scale each, which of `traces` has its own at the row's right.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Overlaid {
    pub overlay: usize,
    pub shared: bool,
    pub traces: Vec<(usize, usize)>,
    pub right: Option<usize>,
}

/// An overlaid row's name: the overlay's label, else its traces' channel names, `names`, joined.
pub(crate) fn row_label<'n>(o: &Overlay, names: impl IntoIterator<Item = &'n str>) -> String {
    match o.label() {
        Some(label) => label.to_owned(),
        None => names.into_iter().collect::<Vec<_>>().join(" / "),
    }
}

/// Channel `c`'s whole name, as a screen reader has it and as it is copied: the one `names` gives it,
/// else the recording's.
pub(crate) fn whole_name<'n>(names: &[(usize, &'n str)], facts: &'n Facts, c: usize) -> &'n str {
    match names.iter().find(|n| n.0 == c) {
        Some(&(_, name)) => name,
        None => facts.channels.get(c).map_or("", |i| i.name.as_str()),
    }
}

/// Channel `c`'s name as a view draws it: its whole one, but without the scopes that the recording's
/// channels share where `names` gives it none, nor another the same.
pub(crate) fn shown_name<'n>(names: &[(usize, &'n str)], facts: &'n Facts, c: usize) -> &'n str {
    match facts.shown.get(c) {
        Some(short) if !names.iter().any(|(of, name)| *of == c || name == short) => short,
        _ => whole_name(names, facts, c),
    }
}

/// `shown_name` or `whole_name`.
pub(crate) type NameBy = for<'n> fn(&[(usize, &'n str)], &'n Facts, usize) -> &'n str;

/// A channel's name both ways: `shown` as the viewer draws it, without the scopes that the recording's
/// channels share, and the `whole` one, for what is copied, saved or read out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Name<'n> {
    pub shown: &'n str,
    pub whole: &'n str,
}

impl<'n> Name<'n> {
    pub(crate) fn of(names: &[(usize, &'n str)], facts: &'n Facts, c: usize) -> Self {
        Self {
            shown: shown_name(names, facts, c),
            whole: whole_name(names, facts, c),
        }
    }

    /// Whether the one shown leaves something out.
    pub fn is_short(&self) -> bool {
        self.shown != self.whole
    }
}

/// The name of each channel of a recording (`Viewer::names`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Names(Vec<[String; 2]>);

impl Names {
    pub(crate) fn new(names: &[(usize, &str)], facts: &Facts) -> Self {
        let of = |c| Name::of(names, facts, c);
        let both = |n: Name<'_>| [n.shown, n.whole].map(str::to_owned);
        Self((0..facts.channels.len()).map(of).map(both).collect())
    }

    /// Channel `c`'s, empty where there is none.
    pub fn of(&self, c: usize) -> Name<'_> {
        let [shown, whole] = self
            .0
            .get(c)
            .map_or(["", ""], |n| n.each_ref().map(|n| &**n));
        Name { shown, whole }
    }
}

impl Viewer {
    /// What each channel is called, for words of a host's own beside a graph that has the same `given`
    /// ones (`Graph::names`).
    pub fn names(&self, given: &[(usize, &str)]) -> Names {
        Names::new(given, &self.facts())
    }
}

impl Kept {
    /// Where overlaid row `o`'s height is kept, `overlays` those the graph draws.
    pub(crate) fn of(overlays: &[Overlay], o: &Overlaid) -> Self {
        Self::Overlay(overlays[o.overlay].traces()[0].channel())
    }
}

/// The window on screen, along the plot.
#[derive(Clone, Debug)]
pub(crate) struct View {
    pub window: Range<i64>,
    pub left: f32,
    pub width: f32,
    /// Ticks a point.
    pub per: f64,
}

impl View {
    pub(crate) fn new(window: Range<i64>, plot: Rect) -> Self {
        let width = plot.width().max(1.0);
        Self {
            per: (window.end - window.start) as f64 / f64::from(width),
            window,
            left: plot.left(),
            width,
        }
    }

    pub fn x(&self, tick: f64) -> f32 {
        self.left + ((tick - self.window.start as f64) / self.per) as f32
    }

    pub fn tick(&self, x: f32) -> f64 {
        self.window.start as f64 + f64::from(x - self.left) * self.per
    }

    /// The view a row draws an answer through that has moved by `shift` since that was read.
    pub(crate) fn shifted(&self, shift: Shift) -> Self {
        let w = &self.window;
        Self {
            window: shift.back(w.start)..shift.back(w.end),
            left: self.left,
            width: self.width,
            per: self.per / (1.0 + shift.longer),
        }
    }
}

/// How a row that draws an answer read before its channel moved, or before its clock was stretched, puts
/// that on the axis.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Shift {
    /// A tick of the answer, and the one it lies at.
    from: i64,
    to: i64,
    /// By how much longer each tick is than the answer has it.
    longer: f64,
}

impl Shift {
    /// Whether the answer lies where it was read.
    pub(crate) fn is_none(self) -> bool {
        self.from == self.to && self.longer == 0.0
    }

    /// Where the answer's tick `t` lies.
    pub(crate) fn on(self, t: i64) -> i64 {
        let past = t.saturating_sub(self.from);
        let longer = (past as f64 * self.longer).round() as i64;
        self.to.saturating_add(past).saturating_add(longer)
    }

    /// The answer's tick that lies at `t`.
    pub(crate) fn back(self, t: i64) -> i64 {
        let past = t.saturating_sub(self.to);
        let longer = (past as f64 * (self.longer / (1.0 + self.longer))).round() as i64;
        self.from.saturating_add(past).saturating_sub(longer)
    }
}

/// How each channel's row draws the answer held moved since that answer was read, by index; empty
/// where none does.
#[derive(Clone, Debug, Default)]
pub(crate) struct Shifts(Vec<Shift>);

impl Shifts {
    /// Each of `channels` as `shape` has it, against `held`'s moves of those moved then.
    pub(crate) fn since(shape: &ShapeState, channels: usize, held: &[(usize, i64)]) -> Self {
        let moved = |c: usize| held.iter().find(|m| m.0 == c).map_or(0, |m| m.1);
        let shifts = (0..channels).map(|c| Shift {
            from: moved(c),
            to: shape.moved(c),
            longer: shape.longer(c),
        });
        let mut shifts: Vec<Shift> = shifts.collect();
        if shifts.iter().all(|shift| shift.is_none()) {
            shifts.clear();
        }
        Self(shifts)
    }

    /// Channel `c`'s.
    pub(crate) fn of(&self, c: usize) -> Shift {
        self.0.get(c).copied().unwrap_or_default()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The ticks note `a` is drawn from where the answer held has it.
    pub(crate) fn of_note(&self, a: &Annotation, facts: &Facts) -> i64 {
        let measured = a.measure.as_ref().map(|m| m.channel.as_str());
        let shift = self.of_named(&a.channels, measured, facts);
        shift.on(a.start).saturating_sub(a.start)
    }

    /// An annotation's on `channels` that measures `measure`, by name, as `Recording::moved` moves it:
    /// where its channels moved alike as the answer was read, and where they do now.
    pub(crate) fn of_named(
        &self,
        channels: &[String],
        measure: Option<&str>,
        facts: &Facts,
    ) -> Shift {
        if self.is_empty() {
            return Shift::default();
        }
        let by = |of: fn(Shift) -> (i64, f64)| {
            let named = |name: &str| {
                let c = facts.channels.iter().position(|c| c.name == name)?;
                Some(of(self.of(c)))
            };
            let every = alike(self.0.iter().map(|&shift| of(shift)));
            moved_with(channels, measure, named, every).unwrap_or_default()
        };
        let (from, _) = by(|shift| (shift.from, 0.0));
        let (to, longer) = by(|shift| (shift.to, shift.longer));
        Shift { from, to, longer }
    }
}
