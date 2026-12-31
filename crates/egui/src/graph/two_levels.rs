//! The form that makes a digital channel from an analog one, drawn among the rows: its two levels on
//! that one's trace, and under it the row they give.

use std::ops::Range;

use egui::accesskit::{Action, ActionData, Invalid};
use egui::{Align2, FontSelection, Frame as Around, Id, Margin, Popup, Shape, TextEdit};
use escapement_tickwave_look::Edge;
use escapement_tickwave_present::worked::End;
use escapement_tickwave_view::readouts::{format_count, format_value};
use escapement_tickwave_words::{Marked, of, tr, tr_mark, tr_n};

use super::flags::put_over;
use super::*;
use crate::icons::{self, Mark};
use crate::layout::Shift;
use crate::modal;
use crate::two_levels::{ENDS, Steps};
use crate::{TwoLevels, cells};

const ADD: Marked = tr_mark!("Add the row");
const CHANGE: Marked = tr_mark!("Change the row");
const SHUT: Marked = tr_mark!("Shut");
/// Why what is typed is no level: a share isn't one here.
const NO_LEVEL: Marked = tr_mark!("Not a level, such as 0.8 V");
const WAITS: &str = "\u{2026}";

/// The line's distance from the row's top, how tall its controls are, and how far apart its parts are.
const DOWN: f32 = 3.0;
const TALL: f32 = 28.0;
const APART: f32 = 7.0;
/// The least width of a level's field, and the name's.
const FIELD: f32 = 74.0;
const NAME: f32 = 150.0;
const ROUND: f32 = 6.0;
/// Where the trace's part of the row is, from the row's top.
const TRACE: Range<f32> = 37.0..117.0;

const FLAG: f32 = 21.0;
/// How far apart the middles of two flags stay.
const FLAGS_APART: f32 = 22.0;
const PAD: f32 = 7.0;
/// A field's text in its rect.
const WITHIN: Margin = Margin::symmetric(8, 0);
const POINT: f32 = 5.0;
/// How far the ground shows around a level's line and an edge's dot, over a trace of their own ink.
const HALO: f32 = 1.0;
/// How far either side of a level's line the pointer takes it.
const GRABS: f32 = 6.5;
/// How far across from an edge the pointer reads it.
const NEAR: f32 = 26.0;

impl<'a> Graph<'a> {
    /// Shows the form that makes a digital channel from an analog one: two levels on that one's trace,
    /// which the reader drags, and under it a row with the channel's name, the levels to type, how many
    /// edges they give in the whole channel, and the digital trace over the window. The pointer on an
    /// edge shows the sample that made it.
    ///
    /// The host keeps `form` between frames, reads what the reader asked with `TwoLevels::asked` after
    /// each, and drops it to put the form away:
    ///
    /// ```no_run
    /// # use escapement_tickwave_egui::{Graph, LevelsAsked, Palette, TwoLevels, ViewState, Viewer};
    /// # fn shows(ui: &mut egui::Ui, viewer: &Viewer, state: &mut ViewState, palette: &Palette,
    /// #     channel: usize, open: &mut Option<TwoLevels>) {
    /// let mut graph = Graph::new(viewer, state, palette, channel);
    /// if let Some(form) = open {
    ///     graph = graph.two_levels(form);
    /// }
    /// ui.add(graph);
    /// match open.as_mut().and_then(TwoLevels::asked) {
    ///     Some(LevelsAsked::Make { name, low, high }) => { /* make it, then */ *open = None }
    ///     Some(_) => *open = None,
    ///     None => {}
    /// }
    /// # }
    /// ```
    ///
    /// Nothing of it shows where the analog channel has no row, or in a graph that is only read.
    pub fn two_levels(mut self, form: &'a mut TwoLevels) -> Self {
        self.two_levels = Some(form);
        self
    }

    /// `order` with the form's row: in place of the lane it changes, or under the row its channel is
    /// in, by the overlaid ones among `traces`.
    pub(super) fn with_made(
        &self,
        mut order: Vec<Row>,
        traces: &[usize],
        overlaid: &[Overlaid],
    ) -> Vec<Row> {
        let Some(form) = self.two_levels.as_deref().filter(|_| !self.bare) else {
            return order;
        };
        let Some(of) = traces.iter().position(|&c| c == form.channel()) else {
            return order;
        };
        let lane = (form.changed()).and_then(|c| self.lanes.iter().position(|&l| l == c));
        let place = |r: Row| order.iter().position(|&o| o == r);
        if let Some((k, at)) = lane.and_then(|k| Some((k, place(Row::Lane(k))?))) {
            order[at] = Row::Made(Some(k));
            order.retain(|&r| r != Row::Under(k));
            return order;
        }
        let shares = |o: &&Overlaid| o.traces.iter().any(|t| t.0 == of);
        let first = (overlaid.iter().find(shares)).map_or(of, |o| o.traces[0].0);
        if let Some(at) = place(Row::Trace(first)) {
            order.insert(at + 1, Row::Made(None));
        }
        order
    }

    /// Has Escape put the form away, or first put back what is dragged or typed in it, unless something
    /// nearer takes the key.
    pub(super) fn leave_two_levels(&mut self, ui: &Ui, plot: &Response) {
        let Some(form) = self.two_levels.as_deref_mut() else {
            return;
        };
        let cursor = (self.cursors.as_ref()).is_some_and(|c| c.dragged().is_some());
        // Only where the last frame drew it.
        let escapes = std::mem::take(&mut form.escapes);
        let nearer = cursor || !escapes || Popup::is_any_open(ui.ctx());
        if nearer || !KEYS.take(ui.ctx(), keys::MADE, Key::Escape) {
            return;
        }
        let back = match (&form.grab, &form.typing) {
            (Some(grab), _) => flag_id(plot.id, grab.end),
            (_, Some(typing)) => field_id(plot.id, typing.end),
            _ => {
                form.shut();
                plot.id
            }
        };
        if !form.put_back() {
            form.typed(false);
        }
        ui.memory_mut(|m| m.request_focus(back));
        ui.ctx().request_repaint();
    }
}

fn flag_id(id: Id, end: End) -> Id {
    id.with(("two levels", end))
}

fn field_id(id: Id, end: End) -> Id {
    id.with(("two levels, typed", end))
}

/// Finds the edge of the form's trace that the pointer, at `hover`, is near, on the row the levels are
/// of or on the trace itself, and where the flags stand in `f`. Where the rows are still to be read: not
/// by an edge, whose sample `show` says in place of that.
pub(super) fn point(
    ui: &Ui,
    id: Id,
    form: &mut TwoLevels,
    viewer: &Viewer,
    f: &mut draw::Frame<'_>,
    hover: Option<Pos2>,
) -> Option<Pos2> {
    let of = f.traces.iter().find(|t| t.channel == form.channel());
    let made = f.layout.made;
    let near = of.zip(hover).and_then(|(of, p)| {
        let on = of.rect.contains(p) || trace_of(made).expand(DOWN).contains(p);
        if !on || form.held || !f.layout.plot.contains(p) {
            return None;
        }
        let view = f.view.shifted(moved(form, f));
        let within = (view.tick(p.x + NEAR) - view.tick(p.x)).ceil() as i64;
        form.near(viewer, view.tick(p.x).round() as i64, within)
    });
    form.edge = near;
    f.flags = flags(ui, id, form, f);
    hover.filter(|_| near.is_none())
}

/// How the channel has moved since the form's trace was read.
fn moved(form: &TwoLevels, f: &draw::Frame<'_>) -> Shift {
    let held = f.held.map(|h| &h.moves[..]);
    match form.drawn().is_some_and(|d| Some(d.moves()) == held) {
        true => f.shifts.of(form.channel()),
        false => Shift::default(),
    }
}

/// Where the trace of the row `made` is, beside which stands its name.
pub(super) fn trace_of(made: Rect) -> Rect {
    let (top, foot) = (made.top() + TRACE.start, made.top() + TRACE.end);
    Rect::from_x_y_ranges(made.x_range(), top..=foot)
}

/// What the form's parts are drawn with: on which trace, at which steps.
struct On<'a> {
    f: &'a draw::Frame<'a>,
    of: &'a draw::TraceRow<'a>,
    /// The first trace of the row it's in.
    first: usize,
    steps: Steps,
    unit: &'a str,
    id: Id,
}

impl<'a> On<'a> {
    /// `form`'s trace in `f`; none where it has none, or its scale can't be stepped along.
    fn new(id: Id, f: &'a draw::Frame<'a>, form: &TwoLevels) -> Option<Self> {
        let i = (f.traces.iter()).position(|t| t.channel == form.channel())?;
        let of = &f.traces[i];
        let unit = f.facts.unit(of.channel);
        let steps = Steps::new(of.y, of.rect.height(), unit)?;
        Some(Self {
            f,
            of,
            first: f.layout.overlaid_of(i).map_or(i, |o| o.traces[0].0),
            steps,
            unit,
            id,
        })
    }
}

/// The row the levels' flags stand at the scale of, and the left of the wider one.
fn flags(ui: &Ui, id: Id, form: &TwoLevels, f: &draw::Frame<'_>) -> Option<(usize, f32)> {
    form.values()?;
    let on = On::new(id, f, form)?;
    let left = ENDS.map(|end| on.grabs(ui, form, end)[0].left());
    Some((on.first, left[0].min(left[1])))
}

/// Draws the form and takes what is done to it, in the graph whose plot is `plot`.
pub(super) fn show(
    ui: &mut Ui,
    (id, plot): (Id, &Response),
    form: &mut TwoLevels,
    viewer: &Viewer,
    f: &draw::Frame<'_>,
) {
    if !f.layout.made.is_positive() {
        return;
    }
    let Some(on) = On::new(id, f, form) else {
        return;
    };
    form.read(ui.ctx(), viewer, f.held.map(|h| h.answer.grid), &on.steps);
    let whole = ui.clip_rect();
    let seen = |row| f.layout.seen_of(row).intersect(whole);
    let (over, under) = (seen(Row::Trace(on.first)), seen(made_row(f.layout)));
    if form.values().is_some() {
        clipped(ui, over, |ui| on.levels(ui, form));
    }
    // The line down to an edge goes behind the row's fields, and what it says of the edge over all.
    let edge = form.edge.map(|edge| (edge, moved(form, f)));
    let both = over.union(under);
    let dot = edge.and_then(|(edge, shift)| clipped(ui, both, |ui| on.edge(ui, edge, shift)));
    clipped(ui, under, |ui| on.row(ui, form));
    if let Some(((edge, shift), dot)) = edge.zip(dot) {
        clipped(ui, both, |ui| on.tip(ui, edge, shift, dot));
    }
    let row = Rect::from_x_y_ranges(f.layout.rect.x_range(), f.layout.made.y_range());
    let ours = |focus| {
        let on_row = |r: Response| row.contains_rect(r.rect);
        focus == plot.id
            || ENDS.iter().any(|&end| focus == flag_id(id, end))
            || ui.ctx().read_response(focus).is_some_and(on_row)
    };
    let focus = ui.memory(|m| m.focused());
    form.escapes = focus.is_none_or(ours) && !Popup::is_any_open(ui.ctx());
}

fn made_row(layout: &Layout) -> Row {
    let made = |r: &&Row| matches!(r, Row::Made(_));
    layout
        .order
        .iter()
        .find(made)
        .copied()
        .unwrap_or(Row::Made(None))
}

/// The parts of the row's line, from left to right.
struct Line {
    words: Option<[Pos2; 2]>,
    /// The high level's field, and the low one's.
    fields: [Rect; 2],
    /// What says how many edges there are, or why there's no channel.
    says: Rect,
    make: Rect,
    shut: Rect,
}

const WORDS: [Marked; 2] = [tr_mark!("High from"), tr_mark!("and low from")];

impl On<'_> {
    /// Where a level is on the trace's row: at its end, where it lies past the scale.
    fn y(&self, value: f64) -> f32 {
        self.of
            .y_at(value)
            .clamp(self.of.rect.top(), self.of.rect.bottom())
    }

    /// The value at height `y`.
    fn value(&self, y: f32) -> f64 {
        let (rect, (lo, hi)) = (self.of.rect, self.of.y);
        lo + f64::from((rect.bottom() - y) / rect.height()) * (hi - lo)
    }

    /// The levels' lines, the wash between them and their flags at the scale: moved first, and then
    /// drawn where they are.
    fn levels(&self, ui: &Ui, form: &mut TwoLevels) {
        let mut held = [false; 2];
        let mut drags = false;
        let mut moves: Option<End> = None;
        for (i, end) in ENDS.into_iter().enumerate() {
            let id = flag_id(self.id, end);
            let parts = [id, id.with("line")];
            // One that is hidden under the other goes on taking the drag that brought it there.
            let dragged = parts.iter().any(|&id| ui.ctx().is_being_dragged(id));
            drags |= dragged;
            if end == End::Low && form.is_one() && !dragged {
                continue;
            }
            let [flag, line] = self.grabs(ui, form, end);
            let works = form.is_working();
            let sense = |sense: Sense| if works { Sense::hover() } else { sense };
            let across = ui.interact(line, parts[1], sense(Sense::DRAG));
            let flag = ui.interact(flag, id, sense(Sense::click_and_drag()));
            self.says(ui, form, end, &flag);
            let both = flag.clone() | across;
            let both = match works {
                true => both,
                false => both.on_hover_and_drag_cursor(CursorIcon::ResizeVertical),
            };
            if form.fresh && end == End::High {
                form.fresh = false;
                flag.request_focus();
            }
            if both.drag_started_by(PointerButton::Primary)
                && let Some(from) = ui.input(|i| i.pointer.press_origin())
            {
                form.hold(end, from.y - self.y(form.value(end)));
                flag.request_focus();
            }
            if both.dragged_by(PointerButton::Primary)
                && let Some(p) = both.interact_pointer_pos()
            {
                moves = form.drag(|off| self.value(p.y - off), &self.steps);
            }
            if flag.has_focus() && !works {
                moves = self.keyed(ui, form, end).or(moves);
            }
            held[i] = both.hovered() || both.dragged();
        }
        if !drags {
            form.grab = None;
        }
        if let Some(end) = moves {
            // The one that goes has the focus, or the one flag there is.
            let end = if form.is_one() { End::High } else { end };
            ui.memory_mut(|m| m.request_focus(flag_id(self.id, end)));
            // Where the pointer takes a level, and what it says, are of before it moved.
            ui.ctx().request_repaint();
        }
        form.held = held.contains(&true);
        self.paint_levels(ui, form, held);
    }

    /// What the keys and assistive technology do to level `end`, whose flag has the focus or is asked:
    /// the one that goes.
    fn keyed(&self, ui: &Ui, form: &mut TwoLevels, end: End) -> Option<End> {
        let mut goes = None;
        for (key, _) in KEYS.taken(ui.ctx(), keys::MADE) {
            let by = match key {
                Key::ArrowUp => 1.0,
                Key::ArrowDown => -1.0,
                Key::PageUp => 10.0,
                Key::PageDown => -10.0,
                _ => continue,
            };
            goes = Some(form.step(goes.unwrap_or(end), by, &self.steps));
        }
        goes
    }

    /// Where the pointer takes level `end`: its flag, and a band about its line.
    fn grabs(&self, ui: &Ui, form: &TwoLevels, end: End) -> [Rect; 2] {
        let y = self.y(form.value(end));
        let [high, low] = self.middles(form);
        let middle = if end == End::High { high } else { low };
        let plot = self.f.layout.plot;
        let across = plot.x_range();
        let line = Rect::from_x_y_ranges(across, y - GRABS..=y + GRABS);
        let right = plot.left() - POINT;
        let size = vec2(self.flag_width(ui, form, end), FLAG);
        let flag = Rect::from_min_size(pos2(right - size.x, middle - FLAG / 2.0), size);
        [flag, line]
    }

    /// Where the middles of the flags are, the high level's first: at their lines, and apart in the
    /// row where those are close.
    fn middles(&self, form: &TwoLevels) -> [f32; 2] {
        let [high, low] = ENDS.map(|end| self.y(form.value(end)));
        let row = self.of.rect.shrink2(vec2(0.0, FLAG / 2.0));
        let apart = FLAGS_APART.min(row.height());
        if form.is_one() || low - high >= apart {
            return [high, low];
        }
        let first = ((high + low - apart) / 2.0).min(row.bottom() - apart);
        let first = first.max(row.top());
        [first, first + apart]
    }

    fn word(form: &TwoLevels, end: End) -> &'static str {
        match end {
            _ if form.is_one() => tr!("both"),
            End::High => tr!("high"),
            End::Low => tr!("low"),
        }
    }

    /// As wide as its level reads anywhere on the scale, so that it keeps its width in a drag.
    fn flag_width(&self, ui: &Ui, form: &TwoLevels, end: End) -> f32 {
        let p = self.f.palette;
        let word = draw::text_width(ui.painter(), p, Self::word(form, end), &p.labels);
        2.0 * PAD + word + APART - 1.0 + self.figure_width(ui, form, end)
    }

    fn figure_width(&self, ui: &Ui, form: &TwoLevels, end: End) -> f32 {
        let p = self.f.palette;
        let wide = |says: &str| draw::text_width(ui.painter(), p, says, &p.figures);
        let ends = self.steps.ends();
        let ends = ends.iter().map(|says| wide(says));
        ends.fold(wide(&form.reads(end, &self.steps)), f32::max)
    }

    fn says(&self, ui: &Ui, form: &mut TwoLevels, end: End, flag: &Response) {
        let (word, on) = (Self::word(form, end), !form.is_working());
        let value = form.value(end);
        flag.widget_info(|| WidgetInfo::slider(on, value, word));
        let reads = form.reads(end, &self.steps);
        let (lo, hi) = self.of.y;
        ui.ctx().accesskit_node_builder(flag.id, |node| {
            node.set_value(reads);
            node.set_min_numeric_value(lo);
            node.set_max_numeric_value(hi);
            node.set_orientation(egui::accesskit::Orientation::Vertical);
            if on {
                for action in [Action::Increment, Action::Decrement, Action::SetValue] {
                    node.add_action(action);
                }
            }
        });
        if !on {
            return;
        }
        let (by, to) = ui.input(|i| {
            let times = |action| i.num_accesskit_action_requests(flag.id, action) as f64;
            let set = (i.accesskit_action_requests(flag.id, Action::SetValue)).last();
            let to = set.and_then(|r| match r.data {
                Some(ActionData::NumericValue(to)) => Some(to),
                _ => None,
            });
            (times(Action::Increment) - times(Action::Decrement), to)
        });
        if let Some(to) = to {
            form.take(end, to, &self.steps);
        } else if by != 0.0 {
            form.step(end, by, &self.steps);
        }
    }

    fn paint_levels(&self, ui: &Ui, form: &TwoLevels, held: [bool; 2]) {
        let (p, plot) = (self.f.palette, self.f.layout.plot);
        let painter = ui.painter();
        let [high, low] = ENDS.map(|end| self.y(form.value(end)));
        let between = Rect::from_x_y_ranges(plot.x_range(), high..=low);
        painter.rect_filled(between, 0.0, p.ink.gamma_multiply(0.1));
        let keyboard = keyboard::keyboard_last(ui.ctx());
        let focused = ENDS.map(|end| keyboard && ui.memory(|m| m.has_focus(flag_id(self.id, end))));
        let wide = [0, 1].map(|i| if held[i] || focused[i] { 2.5 } else { 1.5 });
        // Both halos first, so that neither covers the other level's line.
        for (more, ink) in [(2.0 * HALO, p.surface), (0.0, p.ink)] {
            for (y, wide) in [(high, wide[0]), (low, wide[1])] {
                painter.hline(plot.x_range(), y, Stroke::new(wide + more, ink));
            }
        }
        for (i, end) in ENDS.into_iter().enumerate() {
            if end == End::Low && form.is_one() {
                continue;
            }
            let [flag, _] = self.grabs(ui, form, end);
            painter.rect_filled(flag, 4.0, p.ink);
            let point = [vec2(0.0, -POINT), vec2(POINT, 0.0), vec2(0.0, POINT)];
            let point = point.map(|by| flag.right_center() - vec2(0.5, 0.0) + by);
            let point = point.to_vec();
            painter.add(Shape::convex_polygon(point, p.ink, Stroke::NONE));
            if focused[i] {
                let ring = Stroke::new(2.0, p.ink);
                painter.rect_stroke(flag.expand(2.0), 6.0, ring, StrokeKind::Outside);
            }
            let y = flag.center().y;
            let (word, says) = (Self::word(form, end), form.reads(end, &self.steps));
            let ink = p.surface.gamma_multiply(0.8);
            let left = pos2(flag.left() + PAD, y);
            painter.text(left, Align2::LEFT_CENTER, word, p.labels.clone(), ink);
            let right = pos2(flag.right() - PAD, y);
            painter.text(
                right,
                Align2::RIGHT_CENTER,
                says,
                p.figures.clone(),
                p.surface,
            );
        }
    }

    /// The row of the channel that they give.
    fn row(&self, ui: &mut Ui, form: &mut TwoLevels) {
        let (l, p) = (self.f.layout, self.f.palette);
        let made = l.made;
        let foot = made.bottom() - 0.5;
        (ui.painter()).hline(l.rect.left()..=made.right(), foot, Stroke::new(1.0, p.hair));
        if let Some(drawn) = form.drawn() {
            let view = self.f.view.shifted(moved(form, self.f));
            let of = (&drawn.grid, &drawn.trace);
            let ink = (self.f.ink, p);
            let at = (&view, trace_of(made));
            let painter = ui.painter().with_clip_rect(made.intersect(ui.clip_rect()));
            painter.extend(draw::made_trace(ui, at, of, self.f.facts.timebase, ink));
        }
        if form.values().is_none() {
            return;
        }
        let line = self.line(ui, form);
        if let Some(words) = line.words {
            for (at, says) in words.into_iter().zip(WORDS.map(of)) {
                (ui.painter()).text(at, Align2::LEFT_CENTER, says, p.labels.clone(), p.ink_2);
            }
        }
        let mut asks = self.name(ui, form);
        for (rect, end) in line.fields.into_iter().zip(ENDS) {
            self.field(ui, form, (rect, end));
        }
        self.count(ui, form, line.says);
        asks |= self.makes(ui, form, line.make);
        if asks && !form.is_working() {
            form.typed(true);
            form.make();
        }
        if self.shuts(ui, line.shut) {
            form.shut();
        }
    }

    /// Where the parts of the line go. Its words give way where there's no room for all.
    fn line(&self, ui: &Ui, form: &TwoLevels) -> Line {
        let (made, p) = (self.f.layout.made, self.f.palette);
        let (from, to) = (made.left() + 8.0, made.right() - 10.0);
        let middle = made.top() + DOWN + TALL / 2.0;
        let at = |x: f32, wide: f32| {
            Rect::from_center_size(pos2(x + wide / 2.0, middle), vec2(wide, TALL))
        };
        let figures = ENDS.map(|end| self.figure_width(ui, form, end));
        let wide = FIELD.max(figures[0].max(figures[1]) + 2.0 * PAD + 2.0);
        let words = WORDS.map(|says| draw::text_width(ui.painter(), p, of(says), &p.labels));
        let make = modal::button_width(ui, Self::verb(form));
        let ends = to - TALL - APART - make;
        let least = [80.0, 2.0 * wide, words[0] + words[1], 6.0 * APART];
        let said = from + least.iter().sum::<f32>() <= ends;
        let [first, second] = if said {
            words.map(|w| w + APART)
        } else {
            [0.0; 2]
        };
        let high = at(from + first, wide);
        let low = at(high.right() + APART + second, wide);
        Line {
            words: said.then(|| [from, high.right() + APART].map(|x| pos2(x, middle))),
            fields: [high, low],
            says: Rect::from_x_y_ranges(
                low.right() + 2.0 * APART..=(ends - 2.0 * APART).max(low.right()),
                high.y_range(),
            ),
            make: at(ends, make),
            shut: at(to - TALL, TALL),
        }
    }

    fn verb(form: &TwoLevels) -> &'static str {
        match form.changed() {
            Some(_) => of(CHANGE),
            None => of(ADD),
        }
    }

    /// What it is called, to type over, in the names' column: whether Enter asks for it.
    fn name(&self, ui: &mut Ui, form: &mut TwoLevels) -> bool {
        let (l, p) = (self.f.layout, self.f.palette);
        let left = l.gutter.left() + cells::ROOM_AT + 4.0;
        let wide = NAME.min(l.gutter.right() - APART - left);
        let at = pos2(left, trace_of(l.made).center().y - TALL / 2.0);
        let rect = Rect::from_min_size(at, vec2(wide.max(0.0), TALL));
        let id = self.id.with("two levels, name");
        let hint = form.named().to_owned();
        let on = !form.is_working();
        let edge = match ui.memory(|m| m.has_focus(id)) {
            true => Stroke::new(2.0, p.ink),
            false => Stroke::new(1.0, p.rule),
        };
        (ui.painter()).rect(rect, ROUND, p.raised, edge, StrokeKind::Inside);
        let edit = TextEdit::singleline(&mut form.name)
            .id(id)
            .hint_text(hint)
            .interactive(on)
            .font(FontSelection::FontId(p.labels.clone()))
            .text_color(p.ink)
            .frame(Around::NONE.inner_margin(WITHIN))
            .align(Align2::LEFT_CENTER);
        let r = put_over(ui, rect, edit);
        if r.changed() {
            form.renamed();
        }
        ui.ctx()
            .accesskit_node_builder(id, |node| node.set_label(tr!("Name")));
        r.lost_focus() && KEYS.take(ui.ctx(), keys::FORM, Key::Enter)
    }

    /// The field of level `end` at `rect`, which the level follows as it is typed.
    fn field(&self, ui: &mut Ui, form: &mut TwoLevels, (rect, end): (Rect, End)) {
        let p = self.f.palette;
        let id = field_id(self.id, end);
        let typing = form.typing.as_ref().filter(|t| t.end == end);
        let wrong = typing.is_some_and(|t| t.wrong);
        let mut text = match typing {
            Some(typing) => typing.text.clone(),
            None => form.reads(end, &self.steps),
        };
        let edge = match (wrong, ui.memory(|m| m.has_focus(id))) {
            (true, _) => Stroke::new(2.0, p.fault_fill),
            (_, true) => Stroke::new(2.0, p.ink),
            _ => Stroke::new(1.0, p.rule),
        };
        (ui.painter()).rect(rect, ROUND, p.raised, edge, StrokeKind::Inside);
        let edit = TextEdit::singleline(&mut text)
            .id(id)
            .interactive(!form.is_working())
            .font(FontSelection::FontId(p.figures.clone()))
            .text_color(p.ink)
            .frame(Around::NONE.inner_margin(WITHIN))
            .align(Align2::LEFT_CENTER);
        let r = put_over(ui, rect, edit);
        if r.gained_focus() {
            super::select_all(ui, id, &text);
        }
        if r.changed() {
            form.types(end, text, (&self.steps, self.unit));
            ui.ctx().request_repaint();
        }
        if r.lost_focus() && form.typing.as_ref().is_some_and(|t| t.end == end) {
            form.typed(true);
            if KEYS.take(ui.ctx(), keys::MADE, Key::Enter) {
                r.request_focus();
            }
            ui.ctx().request_repaint();
        }
        let label = match end {
            End::High => tr!("High from"),
            End::Low => tr!("Low from"),
        };
        ui.ctx().accesskit_node_builder(id, |node| {
            node.set_label(label);
            if wrong {
                node.set_invalid(Invalid::True);
                node.set_description(of(NO_LEVEL));
            }
        });
        if wrong {
            r.show_tooltip_text(of(NO_LEVEL));
        }
    }

    /// How many edges it has, at the right of `rect`, or why it can't be made.
    fn count(&self, ui: &Ui, form: &TwoLevels, rect: Rect) {
        let p = self.f.palette;
        let painter = ui.painter();
        let end = rect.right_center();
        if let Some(why) = form.problem() {
            let (says, was_cut) = cells::cut(painter, why, &p.labels, p.fault_ink, rect.width());
            let at = Align2::RIGHT_CENTER.anchor_size(end, says.size());
            painter.galley(at.min, says, p.fault_ink);
            let r = ui.interact(at, self.id.with("two levels, why"), Sense::hover());
            r.widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, why));
            if was_cut {
                r.on_hover_text(why);
            }
            return;
        }
        let count = form.count();
        let says = match count {
            Some(1) => "1".to_owned(),
            Some(n) => format_count(i64::try_from(n).unwrap_or(i64::MAX)),
            None => WAITS.to_owned(),
        };
        let edges = tr_n!(count.unwrap_or(2), "edge", "edges");
        // In the room of the widest, so that neither moves as the other changes.
        let forms = [1_u64, 2, 5].map(|n| tr_n!(n, "edge", "edges"));
        let widest = forms.map(|says| draw::text_width(painter, p, says, &p.labels));
        let left = end.x - widest.into_iter().fold(0.0, f32::max);
        let word = pos2(left, end.y);
        painter.text(word, Align2::LEFT_CENTER, edges, p.labels.clone(), p.ink);
        let at = pos2(left - APART + 2.0, end.y);
        let at = painter.text(at, Align2::RIGHT_CENTER, &says, p.figures.clone(), p.ink);
        let r = ui.interact(
            at.union(rect),
            self.id.with("two levels, edges"),
            Sense::hover(),
        );
        let says = tr_n!(count.unwrap_or(2), "{n} edge", "{n} edges", n = says);
        r.widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, &says));
    }

    fn makes(&self, ui: &mut Ui, form: &TwoLevels, rect: Rect) -> bool {
        let id = self.id.with("two levels, make");
        let on = !form.is_working();
        let build = egui::UiBuilder::new().max_rect(rect).id_salt(id);
        let fills = egui::Layout::centered_and_justified(egui::Direction::TopDown);
        let mut at = ui.new_child(build.layout(fills));
        modal::primary(&mut at, self.f.palette, on, Self::verb(form)).clicked()
    }

    fn shuts(&self, ui: &mut Ui, rect: Rect) -> bool {
        let p = self.f.palette;
        let edge = Stroke::new(1.0, p.rule);
        let r = ui.interact(rect, self.id.with("two levels, shut"), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, of(SHUT)));
        let ground = if r.hovered() { p.wash } else { p.raised };
        (ui.painter()).rect(rect, ROUND, ground, edge, StrokeKind::Inside);
        if r.has_focus() {
            let ring = Stroke::new(2.0, p.ink);
            (ui.painter()).rect_stroke(rect, ROUND, ring, StrokeKind::Outside);
        }
        icons::sized(ui.painter(), (Mark::Shut, 14.0), rect.center(), p.ink);
        r.on_hover_text(of(SHUT)).clicked()
    }

    /// A dot on the trace at the sample that makes `edge`, where it says it is, and a line down to the
    /// edge.
    fn edge(&self, ui: &Ui, edge: Edge, shift: Shift) -> Option<Pos2> {
        let (f, p) = (self.f, self.f.palette);
        let plot = f.layout.plot;
        let x = f.view.shifted(shift).x(edge.tick as f64);
        if !plot.x_range().contains(x) {
            return None;
        }
        let dot = pos2(x, self.y(edge.value));
        let (high, low) = draw::lane_levels(trace_of(f.layout.made));
        let to = pos2(x, if edge.high { high } else { low });
        let painter = ui.painter().with_clip_rect(plot.intersect(ui.clip_rect()));
        painter.extend(Shape::dashed_line(
            &[dot, to],
            Stroke::new(1.0, p.ink),
            3.0,
            3.0,
        ));
        painter.circle_filled(dot, 3.5 + HALO, p.surface);
        painter.circle_filled(dot, 3.5, p.ink);
        Some(dot)
    }

    /// The time and the value of the sample of `edge`, beside its `dot`.
    fn tip(&self, ui: &Ui, edge: Edge, shift: Shift, dot: Pos2) {
        let (f, p) = (self.f, self.f.palette);
        let plot = f.layout.plot;
        let painter = ui.painter().with_clip_rect(plot.intersect(ui.clip_rect()));
        let info = f.facts.channels.get(self.of.channel);
        let significant = info.and_then(|c| c.significant).map(u32::from);
        let step = resolution(f.facts, self.of.channel);
        let value = format_value(edge.value, step, self.unit, significant).unwrap_or_default();
        let time = format_interval(shift.on(edge.tick), f.facts.timebase, f.facts.step);
        let says = format!("{time}, {}", value.trim_end());
        let says = painter.layout_no_wrap(says, p.figures.clone(), p.surface);
        let size = says.size() + vec2(16.0, 8.0);
        let left = match dot.x + 10.0 + size.x <= plot.right() {
            true => dot.x + 10.0,
            false => dot.x - 10.0 - size.x,
        };
        // Off the trace as it goes on from there, where its row has room.
        let (over, under) = (dot.y - 6.0 - size.y, dot.y + 10.0);
        let row = self.of.rect;
        let is_over = match edge.high {
            true => over >= row.top(),
            false => under + size.y > row.bottom(),
        };
        let top = if is_over { over } else { under };
        let plate = Rect::from_min_size(pos2(left, top), size);
        painter.rect_filled(plate, 4.0, p.ink);
        painter.galley(plate.min + vec2(8.0, 4.0), says, p.surface);
    }
}
