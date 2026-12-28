//! A list too long to have all of its rows: it has those around the ones in sight, and the counts
//! of the rest, which say how many there are, where the scroll stands among them, and where in the
//! recording a row lies that isn't decoded. As the sight nears the end of what there is, the rows
//! around it are asked for (`source::ask`), and the first in sight stays where it is as they come.
//!
//! What it scrolls by is a unit: a row, or of text a line of it that fits.

use std::ops::Range;

use egui::{
    Align2, Color32, CursorIcon, Id, Rect, Sense, Stroke, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};
use escapement_tickwave_present::decoding::Running;
use escapement_tickwave_present::find::RowsOf;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::readouts::format_interval;

use super::Scene;
use super::rows::Key as RowKey;

/// How many rows are asked for on either side of the first in sight, and how many bytes of text,
/// of which a line takes many.
const ROWS: u64 = 1 << 11;
const BYTES: u64 = 1 << 15;
/// How wide the scroll's bar is, under the pointer and not, and the least it is tall.
const BAR: f32 = 8.0;
const THIN: f32 = 3.0;
const LEAST: f32 = 24.0;

/// What a long list is of, by the counts.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Long {
    pub rows: RowsOf,
    /// All that the list is kept to, on the axis.
    pub of: Range<i64>,
    /// How many rows that has.
    pub total: u64,
    /// `total` is what it has: it is of the whole recording, and all its kinds are counted apart.
    pub exact: bool,
    /// It is of text, whose lines aren't counted.
    pub text: bool,
}

/// The rows there are of a long list: those that start in `at`, after `first` others.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Part {
    pub at: Range<i64>,
    pub first: u64,
}

/// Where a list is to stand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Goal {
    /// At the first row from this time on.
    Time(i64),
    /// With this one in the middle, which lies about there.
    Row(RowKey, i64),
    First,
    Last,
}

/// The first unit in sight, and how much of it is past.
#[derive(Clone, Copy, Debug)]
enum Top {
    /// Among those there are: before them where it is less than 0, and after them past the last.
    At(f64),
    /// By the counts, where none are there.
    Away(f64),
}

/// How a long list stands.
#[derive(Clone, Debug)]
pub(super) struct Reel {
    top: Top,
    pub goal: Option<Goal>,
    /// The part whose units `top` is among, and the unit it stays with as another takes its place.
    part: Option<Range<i64>>,
    stays: Option<(Unit, f64)>,
    /// How many are in sight, how many rows the counts have for each of them, and which of those
    /// the first is.
    pub shown: f64,
    per: f64,
    now: f64,
    /// The sight nears an end of the part that isn't the list's.
    nears: bool,
    /// The row that was selected as it was last drawn.
    pub on: Option<RowKey>,
    /// Where the pointer took hold of the bar, and where the sight was then.
    held: Option<(f32, f64)>,
}

impl Default for Reel {
    fn default() -> Self {
        Self {
            top: Top::Away(0.0),
            goal: None,
            part: None,
            stays: None,
            shown: 0.0,
            per: 1.0,
            now: 0.0,
            nears: false,
            on: None,
            held: None,
        }
    }
}

/// What a unit is, in whatever part it comes: a row, and which of its lines.
pub(super) type Unit = (RowKey, usize);

/// The units of the part there is.
pub(super) struct Units<'a> {
    pub len: usize,
    pub tall: f32,
    /// Where one starts on the axis.
    pub start: &'a dyn Fn(usize) -> i64,
    pub unit: &'a dyn Fn(usize) -> Option<Unit>,
    pub place: &'a dyn Fn(Unit) -> Option<usize>,
}

/// A unit as it is drawn.
pub(super) enum Rolled {
    There(usize),
    /// One that isn't there, and about when it is.
    Counted(String),
}

impl Long {
    pub fn is_of(&self, other: &Self) -> bool {
        (&self.rows, &self.of, self.text) == (&other.rows, &other.of, other.text)
    }

    /// Where on the axis the item of `key` lies, where that is a row of the list; None too where
    /// only its marks have rows, for `key` doesn't say whether it holds one.
    pub fn lists(&self, r: &Running, key: RowKey) -> Option<i64> {
        let RowKey::Item(lane, id) = key else {
            return None;
        };
        let rows = &self.rows;
        if lane != rows.lane || rows.marked || !rows.kinds.contains(&id.kind) {
            return None;
        }
        let at = r.lanes[lane].map.axis_saturating(id.anchor);
        self.of.contains(&at).then_some(at)
    }

    /// Whether `part` has its first rows, and its last.
    pub fn ends(&self, part: Option<&Part>) -> (bool, bool) {
        let is =
            |has: fn(&Range<i64>, &Range<i64>) -> bool| part.is_some_and(|p| has(&p.at, &self.of));
        (
            is(|at, of| at.start <= of.start),
            is(|at, of| at.end >= of.end),
        )
    }

    /// About when row number `n` starts, to as many digits as the counts know.
    fn about(&self, r: &Running, scene: &Scene<'_>, n: u64) -> String {
        let at = self.place(r, n);
        let own = scene.analyses[self.rows.lane].map.m();
        let step = Ratio::new((at.end - at.start).unsigned_abs(), 1);
        let step = step.filter(|step| own.less_than(*step)).unwrap_or(own);
        format_interval(at.start.max(self.of.start), scene.timebase, step)
    }

    fn before(&self, r: &Running, at: i64) -> u64 {
        r.rows_before(&self.rows, &self.of, at)
    }

    /// Where row number `n` lies, as closely as the counts say.
    fn place(&self, r: &Running, n: u64) -> Range<i64> {
        r.row_place(&self.rows, &self.of, n)
    }

    /// The span to ask for, where the sight isn't in `part`, which was asked for, or nears an end of
    /// it. That says whether it is `ready` too: while it isn't, the sight may near its ends.
    pub fn wants(
        &self,
        r: &Running,
        reel: &Reel,
        part: Option<(&Range<i64>, bool)>,
    ) -> Option<Range<i64>> {
        let before = |at: i64| self.before(r, at) as f64;
        let n = match reel.goal {
            Some(Goal::First) => 0.0,
            Some(Goal::Last) => self.total as f64,
            Some(Goal::Time(at)) => before(at),
            Some(Goal::Row(_, at)) => before(at) - reel.above(),
            None => reel.now,
        };
        let first = n.min(self.total as f64 - reel.seen()).max(0.0);
        let (first, past) = (first as u64, (first + reel.seen()).ceil() as u64);
        let around = if self.text { BYTES } else { ROWS };
        let around = around.min(r.list_at_most() / 4);
        let numbers = first.saturating_sub(around)..past.saturating_add(around).min(self.total);
        let last = past.min(self.total).saturating_sub(1);
        let there = part.filter(|(at, _)| {
            let is = |n: u64| at.contains(&self.place(r, n).start.max(self.of.start));
            is(first) && is(last)
        });
        let Some((at, ready)) = there else {
            return Some(r.rows_span(&self.rows, &self.of, numbers));
        };
        if !ready || !reel.nears {
            return None;
        }
        let span = r.rows_span(&self.rows, &self.of, numbers);
        let more = [span.start..at.start, at.end..span.end];
        let more = (more.iter().filter(|at| !at.is_empty())).map(|at| r.rows_held(&self.rows, at));
        // While its analysis is still counted there is a little more after every step.
        let least = if r.done(self.rows.lane).is_some() {
            around / 2
        } else {
            0
        };
        (more.sum::<u64>() > least).then_some(span)
    }
}

impl Reel {
    /// Whether it has yet to come to where it is to stand.
    pub fn away(&self) -> bool {
        self.goal.is_some() || matches!(self.top, Top::Away(_))
    }

    /// The units in sight, whole.
    pub fn sight(&self) -> Option<Range<usize>> {
        let Top::At(top) = self.top else { return None };
        let from = top.ceil().max(0.0) as usize;
        Some(from..(top + self.shown).floor().max(from as f64) as usize)
    }

    /// How many rows are in sight, by the counts.
    fn seen(&self) -> f64 {
        self.shown * self.per
    }

    /// How many units there are over one in the middle.
    fn above(&self) -> f64 {
        ((self.shown - 1.0) / 2.0).floor().max(0.0)
    }

    /// Moves the sight by the least that has unit `k` in it.
    pub fn shows(&mut self, k: usize) {
        if let Top::At(top) = &mut self.top {
            *top = top.min(k as f64).max(k as f64 + 1.0 - self.shown);
        }
    }

    /// Moves the sight by so many units.
    pub fn by(&mut self, units: f64) {
        self.goal = None;
        match &mut self.top {
            Top::At(top) | Top::Away(top) => *top += units,
        }
    }

    /// Goes on with the sight as a frame begins, whose part and units may be others than the last
    /// one's.
    fn stand(&mut self, r: &Running, long: &Long, part: Option<&Part>, units: &Units<'_>) {
        if self.part.as_ref() != part.map(|p| &p.at) {
            self.part = part.map(|p| p.at.clone());
            if let Top::At(_) = self.top {
                let stays = self
                    .stays
                    .and_then(|(unit, by)| Some(((units.place)(unit)?, by)));
                self.top = match stays {
                    Some((k, by)) => Top::At(k as f64 + by),
                    None => Top::Away(self.now),
                };
            }
        }
        let from = |at: i64| {
            let (mut lo, mut hi) = (0, units.len);
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                match (units.start)(mid) < at {
                    true => lo = mid + 1,
                    false => hi = mid,
                }
            }
            lo.min(units.len.saturating_sub(1)) as f64
        };
        let (starts, ends) = long.ends(part);
        let has =
            |at: i64| part.is_some_and(|p| (p.at.start <= at || starts) && (at < p.at.end || ends));
        let above = self.above();
        let to = match self.goal {
            Some(Goal::First) => starts.then_some(0.0),
            Some(Goal::Last) => ends.then_some(units.len as f64),
            Some(Goal::Time(at)) => has(at).then(|| from(at)),
            Some(Goal::Row(key, at)) => has(at).then(|| {
                let k = (units.place)((key, 0));
                k.map_or_else(|| from(at), |k| k as f64) - above
            }),
            None => match (self.top, part) {
                (Top::Away(n), Some(p)) if long.exact => {
                    let k = n - p.first as f64;
                    let whole = k >= 0.0 && k + self.shown <= units.len as f64;
                    (whole || k >= 0.0 && ends || k <= 0.0 && starts).then_some(k)
                }
                (Top::Away(n), Some(_)) => {
                    let at = long.place(r, n.max(0.0) as u64).start.max(long.of.start);
                    has(at).then(|| from(at))
                }
                _ => None,
            },
        };
        match (to, self.goal) {
            (Some(k), _) => (self.top, self.goal) = (Top::At(k), None),
            (None, Some(goal)) => {
                let before = |at: i64| long.before(r, at) as f64;
                self.top = Top::Away(match goal {
                    Goal::First => 0.0,
                    Goal::Last => long.total as f64,
                    Goal::Time(at) => before(at),
                    Goal::Row(_, at) => before(at) - above,
                });
            }
            (None, None) => {}
        }
    }

    /// Which row the sight begins at, by the counts.
    fn count(&self, r: &Running, long: &Long, part: Option<&Part>, units: &Units<'_>) -> f64 {
        match (self.top, part) {
            (Top::Away(n), _) => n,
            (Top::At(k), Some(p)) if long.exact => p.first as f64 + k,
            (Top::At(k), Some(p)) if units.len > 0 => {
                let on = (k.max(0.0) as usize).min(units.len - 1);
                long.before(r, (units.start)(on)).max(p.first) as f64
            }
            (Top::At(_), _) => self.now,
        }
    }

    /// Scrolls in what `ui` has left, and has `draw` draw each unit in sight.
    pub fn roll(
        &mut self,
        ui: &mut Ui,
        scene: &Scene<'_>,
        (long, part): (&Long, Option<&Part>),
        units: &Units<'_>,
        draw: &mut dyn FnMut(&mut Ui, Rolled),
    ) {
        let Some(r) = scene.r else { return };
        let room = ui.available_rect_before_wrap();
        let (was_away, was_near) = (self.away(), self.nears);
        self.shown = f64::from((room.height() / units.tall).max(1.0));
        if let Some(part) = part.filter(|_| long.text && units.len > 0) {
            let held = r.rows_held(&long.rows, &part.at) as f64;
            self.per = (held / units.len as f64).max(1.0);
        }
        self.stand(r, long, part, units);
        let id = ui.scope_id().with("reel");
        let mut by = 0.0;
        if ui.rect_contains_pointer(room) {
            by = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y));
        }
        if ui.input(|i| i.has_touch_screen()) {
            by += (ui.interact(room, id.with("drag"), Sense::drag()))
                .drag_delta()
                .y;
        }
        if by != 0.0 {
            self.by(f64::from(-by / units.tall));
        }
        let total = long.total as f64;
        let bar = room.with_min_x(room.right() - BAR);
        self.now = self.count(r, long, part, units);
        let to = self.bar(ui, id, bar, total);
        if let Some(to) = to {
            let rest = total - self.seen();
            self.goal = match to {
                n if n <= 0.0 => Some(Goal::First),
                n if n >= rest => Some(Goal::Last),
                _ => None,
            };
            self.top = Top::Away(to);
            self.stand(r, long, part, units);
        }
        self.held_to(long, part, units.len as f64);

        let shown = self.shown;
        let (top, there) = match self.top {
            Top::At(k) => (k, true),
            Top::Away(n) => (n / self.per, false),
        };
        let first = part.filter(|_| there).map_or(0, |p| p.first as i64);
        let mut inner = ui.new_child(UiBuilder::new().max_rect(room).id_salt("units"));
        inner.shrink_clip_rect(room);
        inner.spacing_mut().item_spacing.y = 0.0;
        for k in top.floor() as i64..(top + shown).ceil() as i64 {
            let y = room.top() + (k as f64 - top) as f32 * units.tall;
            let at = Rect::from_min_size(pos2(room.left(), y), vec2(room.width(), units.tall));
            let n = first + (k as f64 * self.per) as i64;
            let is = match usize::try_from(k).ok().filter(|k| there && *k < units.len) {
                Some(k) => Rolled::There(k),
                None if n < 0 || n >= long.total as i64 => continue,
                None => Rolled::Counted(long.about(r, scene, n as u64)),
            };
            let build = UiBuilder::new().max_rect(at).id_salt((there, first + k));
            draw(&mut inner.new_child(build), is);
        }
        // Over what a row draws, which the pointer finds first there.
        self.draws_bar(ui, id, bar, total);
        self.now = self.count(r, long, part, units);
        self.stays = match self.top {
            Top::At(k) if units.len > 0 => {
                let on = (k.max(0.0) as usize).min(units.len - 1);
                (units.unit)(on).map(|unit| (unit, k - on as f64))
            }
            _ => None,
        };
        if (self.away(), self.nears) != (was_away, was_near) || to.is_some() {
            // The rows are asked for as a frame begins.
            ui.ctx().request_repaint();
        }
    }

    /// Goes no further than the list does, and sees whether it nears an end of the `part`, of `len`
    /// units, that isn't the list's.
    fn held_to(&mut self, long: &Long, part: Option<&Part>, len: f64) {
        let (total, shown, seen) = (long.total as f64, self.shown, self.seen());
        let first = part.map_or(0.0, |p| p.first as f64) / self.per;
        let after = total / self.per - first;
        let (starts, ends) = long.ends(part);
        self.nears = false;
        match &mut self.top {
            Top::Away(n) => *n = n.min(total - seen).max(0.0),
            Top::At(k) => {
                let least = if starts { 0.0 } else { -first };
                let most = if ends { len } else { len.max(after) } - shown;
                *k = k.min(most).max(least);
                let margin = (len / 4.0).max(shown);
                self.nears = !starts && *k < margin || !ends && *k + shown > len - margin;
            }
        }
    }

    /// Where the bar's thumb is in `at`, of `total` rows, and how many there are before the last
    /// sight.
    fn thumb(&self, at: Rect, total: f64) -> Option<(Rect, f64)> {
        let rest = total - self.seen();
        if rest <= 0.0 {
            return None;
        }
        let tall = (at.height() * (self.seen() / total) as f32).max(LEAST.min(at.height()));
        let down = (self.now / rest).clamp(0.0, 1.0) as f32 * (at.height() - tall);
        let from = pos2(at.left(), at.top() + down);
        Some((Rect::from_min_size(from, vec2(at.width(), tall)), rest))
    }

    /// Which row the reader has the first in sight be by the bar at the right.
    fn bar(&mut self, ui: &Ui, id: Id, at: Rect, total: f64) -> Option<f64> {
        let (thumb, rest) = self.thumb(at, total)?;
        let r = ui.interact(at, id, Sense::click_and_drag());
        r.widget_info(|| WidgetInfo::slider(true, self.now, "Where in the list"));
        if !r.is_pointer_button_down_on() {
            self.held = None;
            return None;
        }
        let y = r.interact_pointer_pos()?.y;
        let room = f64::from((at.height() - thumb.height()).max(1.0));
        let (from, was) = *self.held.get_or_insert_with(|| {
            // Pressed beside the thumb, it comes there with its middle.
            match thumb.y_range().contains(y) {
                true => (y, self.now),
                false => {
                    let top = f64::from(y - thumb.height() / 2.0 - at.top());
                    (y, (top / room * rest).clamp(0.0, rest))
                }
            }
        });
        let to = (was + f64::from(y - from) / room * rest).clamp(0.0, rest);
        (to != self.now).then_some(to)
    }

    fn draws_bar(&self, ui: &mut Ui, id: Id, at: Rect, total: f64) {
        let Some((thumb, _)) = self.thumb(at, total) else {
            return;
        };
        // Taken again, so that it lies over the rows drawn since.
        let r = ui.interact(at, id, Sense::click_and_drag());
        let lit = r.hovered() || self.held.is_some();
        let widgets = &ui.visuals().widgets;
        let (wide, ink): (f32, Color32) = match lit {
            true => (BAR, widgets.hovered.fg_stroke.color),
            false => (THIN, widgets.inactive.fg_stroke.color.gamma_multiply(0.5)),
        };
        let thumb = thumb.with_min_x(at.right() - wide);
        ui.painter().rect_filled(thumb, wide / 2.0, ink);
        if lit {
            ui.set_cursor_icon(CursorIcon::Default);
        }
    }
}

/// A row that isn't there yet, `time` about when it is.
pub(super) fn counted(ui: &Ui, scene: &Scene<'_>, dx: f32, time: String) {
    let (at, p) = (ui.max_rect(), scene.p);
    let from = pos2(at.left() + dx, at.center().y);
    let quiet = p.ink_2.gamma_multiply(0.6);
    let painter = ui.painter();
    painter.text(from, Align2::LEFT_CENTER, time, p.figures.clone(), quiet);
    let hair = Stroke::new(1.0, p.hair.gamma_multiply(0.6));
    painter.hline(at.x_range(), at.bottom() - 0.5, hair);
}
