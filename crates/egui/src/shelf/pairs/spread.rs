//! How the times of the pairs spread: a bar for the pairs of about as long, on a scale as long for
//! each doubling, and the limit over them, which is dragged, typed, or moved by the arrow keys.

use std::ops::Range;

use egui::{
    Align2, Button, CursorIcon, Id, Key, Margin, Painter, Rect, Response, Role, Sense, Stroke,
    StrokeKind, TextEdit, Ui, WidgetInfo, pos2, vec2,
};
use escapement_tickwave_present::pairs::{self as present, Limit, NO_TIME};
use escapement_tickwave_present::spread::{Spread, height};
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::pairs::{Limit as Cut, Pairs};
use escapement_tickwave_view::readouts::format_count;
use escapement_tickwave_words::{Marked, tr, tr_mark};

use crate::graph::{says_wrong, select_all};
use crate::keys::{self, KEYS};
use crate::palette::Palette;

use super::rows::Side;

/// How wide it is at most, and how tall: as wide with a card beside its list as without, so that
/// what is pressed on it stays there.
pub(super) const WIDE: f32 = 560.0;
pub(super) const TALL: f32 = 66.0;
/// The room of a bar, and of a time along the axis.
const BAR: f32 = 5.0;
const MARKS: f32 = 76.0;
/// The room under the bars for those times, and over the highest.
const UNDER: f32 = 17.0;
const OVER: f32 = 3.0;
/// How far from a bar a press still finds it.
const REACH: f32 = 4.0;
/// Where the limit's line stands from the right end while there is none.
const END: f32 = 8.0;
/// The limit's field, and the room between that and how many are on either side of the limit.
const FIELD: f32 = 84.0;
const CONTROL: f32 = 22.0;
const GAP: f32 = 8.0;
const LEAST: f32 = 2.0;
const HINT: Marked = tr_mark!("a limit");
const TIP: Marked = tr_mark!("Drag it over the bars, or type a time");
const MANY: Marked = tr_mark!("Too many different times to draw");

/// What it is drawn of.
pub(super) struct Of<'s> {
    pub p: &'s Palette,
    pub pairs: &'s Pairs,
    pub timebase: Ratio,
    /// Another number for each answer.
    pub stamp: u64,
    pub limit: Option<&'s Limit>,
    /// The side of it that is wrong, and the one whose pairs alone are listed.
    pub side: Side,
    pub alone: Option<Side>,
    /// How long the pair is that is selected.
    pub selected: Option<i64>,
}

impl Of<'_> {
    fn cut(&self) -> Option<Cut> {
        let unit = self.pairs.unit;
        self.limit.map(|l| unit.limit(&l.time, self.timebase))
    }
}

/// What the reader did with it.
#[derive(Debug)]
pub(super) enum Asked {
    /// Pressed the bar of the pairs that last so many ticks.
    Bar(Range<i64>),
    /// Set the limit, or took it away; it may be in their hand still.
    Limit(Option<Limit>, bool),
    /// Pressed how many are on this side of it.
    Side(Side),
}

#[derive(Default)]
pub(super) struct View {
    bars: Option<Bars>,
    /// How far right of where the pointer took hold of it the line stood.
    held: Option<f32>,
    /// What is typed and not taken, and why it can't be.
    typed: Option<String>,
    wrong: bool,
    /// The field takes the focus as it is next drawn, all of it selected.
    takes: bool,
}

struct Bars {
    of: (u64, Option<i64>, usize),
    scale: Spread,
    /// The scale is of what it was counted for before, kept while the limit is in hand.
    kept: bool,
    /// The times each stands for, and how many pairs have one of them: none where the answer
    /// doesn't tell them all apart.
    each: Vec<(Range<i64>, u64)>,
    told: bool,
    marks: Vec<(f64, String)>,
}

impl Bars {
    fn new(
        of: &Of<'_>,
        key: (u64, Option<i64>, usize),
        (wide, kept): (f32, Option<Spread>),
    ) -> Option<Self> {
        let (shortest, longest) = (of.pairs.shortest.first()?, of.pairs.longest.first()?);
        let scale = kept.unwrap_or_else(|| Spread::of(shortest.ticks, longest.ticks, key.1));
        let under = |t: i64| of.pairs.past(Cut { floor: t, ceil: t }).map(|p| p.under);
        let told = under(0).is_some();
        let counted = |bar: Range<i64>| {
            let n = under(bar.end).unwrap_or(0) - under(bar.start).unwrap_or(0);
            (bar, n)
        };
        let rate = present::rate(of.pairs.unit, of.timebase);
        Some(Self {
            of: key,
            scale,
            kept: kept.is_some(),
            each: scale.bars(key.2).into_iter().map(counted).collect(),
            told,
            marks: scale.marks(rate, (wide / MARKS) as usize),
        })
    }

    /// Where bar `i` stands across `at`.
    fn across(&self, i: usize, at: Rect) -> Range<f32> {
        let x = |t: i64| at.left() + self.scale.at(t as f64) as f32 * at.width();
        let bar = &self.each[i].0;
        let from = x(bar.start);
        from..(x(bar.end) - 1.0).max(from + 1.0)
    }

    /// The bar at `x`, or the nearest that it reaches.
    fn under(&self, x: f32, at: Rect) -> Option<usize> {
        let off = |i: usize| {
            let bar = self.across(i, at);
            (bar.start - x).max(x - bar.end).max(0.0)
        };
        (0..self.each.len())
            .filter(|&i| self.each[i].1 > 0 && off(i) < REACH)
            .min_by(|&a, &b| off(a).total_cmp(&off(b)))
    }
}

impl View {
    /// Draws it in `at`, and takes what the reader does with it.
    pub fn show(&mut self, ui: &mut Ui, at: Rect, of: &Of<'_>) -> Option<Asked> {
        self.count(at, of);
        let Some(bars) = &self.bars else { return None };
        let painter = ui.painter().clone();
        draw(&painter, at, bars, of);
        let id = ui.scope_id().with("spread");
        let pressed = press(ui, id, at, (bars, of));
        let scale = bars.scale;
        self.limit(ui, id, at, (scale, of)).or(pressed)
    }

    /// Counts the bars where what they are of is another. While the limit is dragged the scale
    /// stands, or it would move under the pointer.
    fn count(&mut self, at: Rect, of: &Of<'_>) {
        let most = ((at.width() / BAR) as usize).max(8);
        let held = self.bars.as_ref().filter(|_| self.held.is_some());
        let cut = held.map_or_else(|| of.cut().map(|cut| cut.ceil), |bars| bars.of.1);
        let key = (of.stamp, cut, most);
        let is = |b: &Bars| b.of == key && (!b.kept || held.is_some());
        if self.bars.as_ref().is_some_and(is) {
            return;
        }
        let now = Bars::new(of, key, (at.width(), held.map(|bars| bars.scale)));
        // Of too many times to tell apart the last ones told stand, while more are read.
        let stands = now.as_ref().is_some_and(|b| !b.told) && !of.pairs.done;
        if !stands || self.bars.is_none() {
            self.bars = now;
        }
    }

    /// The line of the limit, its field, and how many are on either side of it.
    fn limit(
        &mut self,
        ui: &mut Ui,
        id: Id,
        at: Rect,
        (scale, of): (Spread, &Of<'_>),
    ) -> Option<Asked> {
        let (p, cut) = (of.p, of.cut());
        let place = |cut: Cut| scale.at((cut.floor + cut.ceil) as f64 / 2.0);
        let now = cut.map_or(1.0, place);
        let x = match cut {
            Some(_) => at.left() + now as f32 * at.width(),
            None => at.right() - END,
        };
        let foot = at.bottom() - UNDER + OVER;
        match cut {
            Some(_) => {
                let ink = Stroke::new(2.0, p.fault_fill);
                ui.painter().vline(x, at.top()..=foot, ink);
            }
            None => {
                let ends = [pos2(x, at.top()), pos2(x, foot)];
                let line = egui::Shape::dashed_line(&ends, Stroke::new(1.5, p.rule), 4.0, 3.0);
                ui.painter().extend(line);
            }
        }
        let says = of.limit.map_or("", |l| &l.says);
        let wide = |ui: &Ui, words: &str| {
            let words = words.to_owned();
            let galley = (ui.painter()).layout_no_wrap(words, p.figures.clone(), p.ink);
            galley.size().x.ceil()
        };
        let field = (wide(ui, self.typed.as_deref().unwrap_or(says)) + 16.0).max(FIELD);
        let past = cut.and_then(|cut| of.pairs.past(cut)).zip(of.limit);
        let count = |side: Side| past.map(|(past, l)| (side, side.count(past), l));
        let pad = 2.0 * ui.spacing().button_padding.x + 1.0;
        let chips = Side::BOTH.map(count);
        let worded = |side: Side, n: u64| side.counted(n);
        let alone = |_: Side, n: u64| format_count(n as i64);
        let room = |says: &dyn Fn(Side, u64) -> String| {
            let of = |c: Option<(Side, u64, &Limit)>| {
                c.map(|(side, n, _)| {
                    let words = p.counted(&says(side, n), p.ink);
                    ui.painter().layout_job(words).size().x.ceil() + pad
                })
            };
            chips.map(|c| of(c).unwrap_or(0.0))
        };
        let (says, room): (&dyn Fn(Side, u64) -> String, _) = match room(&worded) {
            wide if at.width() >= needs(field, wide) => (&worded, wide),
            _ => (&alone, room(&alone)),
        };
        let (field, stands) = places((at, x), field, room);
        let mut asked = None;
        for ((side, n, limit), at) in chips
            .into_iter()
            .zip(stands)
            .filter_map(|(c, at)| Some((c?, at)))
        {
            if past_it(ui, at, (side, n, &says(side, n)), (of, limit)) {
                asked = Some(Asked::Side(side));
            }
        }
        let line = Rect::from_x_y_ranges(x - 7.0..=x + 7.0, at.top()..=foot);
        let (lines, r) = self.field(ui, id, (field, line), of);
        let set = self.dragged(ui, (at, x), (&lines, &r), (scale, of));
        set.or_else(|| self.keyed(ui, &r, (scale, now), of))
            .or(asked)
    }

    /// The field, and over it, while it hasn't the focus, what the pointer takes hold of: that and
    /// the field.
    fn field(
        &mut self,
        ui: &mut Ui,
        id: Id,
        (at, line): (Rect, Rect),
        of: &Of<'_>,
    ) -> ([Response; 2], Response) {
        let (p, says) = (of.p, of.limit.map_or("", |l| &l.says));
        let set = of.limit.is_some();
        let own = id.with("limit");
        let focused = ui.memory(|m| m.has_focus(own));
        let edge = if set { p.fault_fill } else { p.rule };
        let edge = match focused {
            true => Stroke::new(2.0, p.ink),
            false => Stroke::new(1.0, edge),
        };
        (ui.painter()).rect(at, 2.0, p.surface, edge, StrokeKind::Inside);
        let mut text = self.typed.clone().unwrap_or_else(|| says.to_owned());
        let hint = egui::RichText::new(escapement_tickwave_words::of(HINT)).font(p.figures.clone());
        let edit = TextEdit::singleline(&mut text)
            .id(own)
            .font(egui::FontSelection::FontId(p.figures.clone()))
            .text_color(p.ink)
            .hint_text(hint.color(p.ink_2))
            .frame(egui::Frame::NONE)
            .margin(Margin::ZERO)
            .align(Align2::CENTER_CENTER);
        let r = ui.put(at.shrink2(vec2(6.0, 1.0)), edit);
        if r.changed() {
            (self.typed, self.wrong) = (Some(text.clone()), false);
        }
        if std::mem::take(&mut self.takes) {
            r.request_focus();
            select_all(ui, own, &text);
            ui.ctx().request_repaint();
        }
        let wrong = self.wrong;
        ui.ctx().accesskit_node_builder(own, |n| {
            n.set_label(tr!("Limit"));
            if wrong {
                n.set_invalid(egui::accesskit::Invalid::True);
                n.set_description(escapement_tickwave_words::of(NO_TIME));
            }
        });
        if wrong {
            let across = egui::Rangef::new(at.left() - 80.0, line.right().max(at.right()));
            says_wrong(
                ui.painter(),
                p,
                (at, across),
                escapement_tickwave_words::of(NO_TIME),
            );
        }
        let grip = Sense::CLICK | Sense::DRAG;
        let mut lines = [
            ui.interact(line, id.with("the limit's line"), grip),
            r.clone(),
        ];
        if !focused {
            lines[1] = ui.interact(at, id.with("the limit's field"), grip);
        }
        for r in &mut lines {
            if !focused && r.hovered() || r.dragged() {
                ui.set_cursor_icon(CursorIcon::ResizeHorizontal);
            }
        }
        let past = of.cut().and_then(|cut| of.pairs.past(cut));
        let says = match (of.limit, past) {
            (Some(limit), Some(past)) => {
                let under = format_count(past.under as i64);
                let over = present::counted(past.over);
                tr!(
                    "{over} over {limit}, {under} under it",
                    over,
                    limit = limit.says,
                    under
                )
            }
            _ => escapement_tickwave_words::of(TIP).to_owned(),
        };
        for line in &lines {
            line.clone().on_hover_text(&says);
        }
        (lines, r)
    }

    /// The limit as the pointer drags it, off the end to none. A press that moved nothing goes to
    /// the field.
    fn dragged(
        &mut self,
        ui: &Ui,
        (at, x): (Rect, f32),
        (lines, field): (&[Response; 2], &Response),
        (scale, of): (Spread, &Of<'_>),
    ) -> Option<Asked> {
        if field.has_focus() && lines[1].id == field.id && !lines[0].dragged() {
            self.held = None;
            self.takes |= lines[0].clicked();
            return None;
        }
        self.takes |= lines.iter().any(Response::clicked);
        let r = (lines.iter()).find(|r| r.dragged() || r.drag_stopped())?;
        let to = r.interact_pointer_pos()?;
        let from = ui.input(|i| i.pointer.press_origin()).unwrap_or(to);
        let off = *self.held.get_or_insert(x - from.x);
        let to = to.x + off - at.left();
        let rate = present::rate(of.pairs.unit, of.timebase);
        let limit = (to <= at.width() - END / 2.0)
            .then(|| Limit::dragged(&scale, f64::from(to / at.width()).max(0.0), rate));
        let still = !r.drag_stopped();
        if !still {
            self.held = None;
        }
        (self.typed, self.wrong) = (None, false);
        Some(Asked::Limit(limit.flatten(), still))
    }

    /// What the keys do in the field `r`: the arrows move the limit on a step, Enter takes what is
    /// typed, and Escape puts back what stood there.
    fn keyed(
        &mut self,
        ui: &Ui,
        r: &Response,
        (scale, now): (Spread, f64),
        of: &Of<'_>,
    ) -> Option<Asked> {
        let ctx = ui.ctx();
        if r.has_focus() {
            for (key, up) in [(Key::ArrowUp, true), (Key::ArrowDown, false)] {
                if !KEYS.take(ctx, keys::LIMIT, key) {
                    continue;
                }
                if self.typed.is_some() {
                    return self.take(of);
                }
                let rate = present::rate(of.pairs.unit, of.timebase);
                let to = Limit::stepped(&scale, (of.limit, now), up, rate)?;
                self.takes = true;
                return Some(Asked::Limit(Some(to), false));
            }
        }
        if !r.lost_focus() {
            return None;
        }
        if KEYS.take(ctx, keys::LIMIT, Key::Enter) {
            self.takes = true;
            return self.take(of);
        }
        if self.typed.is_some() {
            // It undoes what is typed, before it does anything else.
            KEYS.take(ctx, keys::LIMIT, Key::Escape);
            (self.typed, self.wrong) = (None, false);
            ctx.request_repaint();
        }
        None
    }

    /// Takes what is typed as the limit, or as none where there is nothing, or says why it can't.
    fn take(&mut self, of: &Of<'_>) -> Option<Asked> {
        let text = self.typed.as_deref()?.trim();
        if text.is_empty() {
            self.typed = None;
            return Some(Asked::Limit(None, false));
        }
        let shortest = of.pairs.shortest.first();
        let shortest = shortest.map(|p| of.pairs.unit.format(p.ticks, of.timebase));
        let shown = (of.limit.map(|l| l.says.clone())).or(shortest);
        let Some(limit) = Limit::typed(text, &shown.unwrap_or_default()) else {
            self.wrong = true;
            return None;
        };
        (self.typed, self.wrong) = (None, false);
        Some(Asked::Limit(Some(limit), false))
    }
}

/// How wide the drawing has to be for the field and both counts to stand by the line wherever that is.
fn needs(field: f32, [under, over]: [f32; 2]) -> f32 {
    field + under + over + under.max(over) + 4.0 * LEAST
}

/// Where the `field` stands beside the line at `x`, and how many are `under` the limit and `over` it, as
/// wide as they are: the ones under it left of the others, each at its own side of the line where there is
/// room for that. What parts them is `GAP`, or less where that is what there is.
fn places((at, x): (Rect, f32), field: f32, [under, over]: [f32; 2]) -> (Rect, [Rect; 2]) {
    let rect =
        |from: f32, wide: f32| Rect::from_min_size(pos2(from, at.top()), vec2(wide, CONTROL));
    let gap = |spare: f32| spare.clamp(LEAST, GAP);
    let around = |from: f32| {
        let west = gap(from - at.left() - under);
        let east = gap(at.right() - from - field - over);
        let stand = [
            rect(from - west - under, under),
            rect(from + field + east, over),
        ];
        (rect(from, field), stand)
    };
    // As far left and as far right as the field goes with one of them at each side of it.
    let ends = [at.left() + under + LEAST, at.right() - over - LEAST - field];
    let fits = |from: f32| (ends[0]..=ends[1]).contains(&from);
    if let Some(from) = [x, x - field].into_iter().find(|from| fits(*from)) {
        return around(from);
    }
    let spare = |room: f32| (room - field - under - over) / 2.0;
    let [west, east] = [spare(x - at.left()), spare(at.right() - x)];
    if east >= LEAST {
        let from = x + field + gap(east);
        let stand = [rect(from, under), rect(from + under + gap(east), over)];
        return (rect(x, field), stand);
    }
    if west >= LEAST {
        let from = x - field - gap(west) - over;
        let stand = [rect(from - gap(west) - under, under), rect(from, over)];
        return (rect(x - field, field), stand);
    }
    around(x.min(ends[1]).max(ends[0]))
}

/// How many are on this `side` of the limit `l`, `says` in `at`, a chip that lists only those where there
/// are some. Whether it was pressed.
fn past_it(
    ui: &mut Ui,
    at: Rect,
    (side, n, says): (Side, u64, &str),
    (of, l): (&Of<'_>, &Limit),
) -> bool {
    let p = of.p;
    let alone = of.alone == Some(side);
    if n == 0 && !alone {
        let ground = ui.visuals().panel_fill;
        ui.painter().rect_filled(at, 0.0, ground);
        let words = ui.painter().layout_job(p.counted(says, p.ink_2));
        let to = at.center() - words.size() / 2.0;
        ui.painter().galley(to, words, p.ink_2);
        return false;
    }
    let ink = match alone {
        true => ui.visuals().panel_fill,
        false if side == of.side => p.fault_ink,
        false => p.ink,
    };
    let mut chip = Button::selectable(alone, p.counted(says, ink))
        .corner_radius(12.0)
        .wrap_mode(egui::TextWrapMode::Extend)
        .frame_when_inactive(true);
    if alone {
        chip = chip.fill(p.ink);
    }
    // As tall as the field beside it, whatever the style has for a button.
    let own = ui.spacing().clone();
    let spacing = ui.spacing_mut();
    (spacing.interact_size.y, spacing.button_padding.y) = (at.height(), 0.0);
    let r = ui.put(at, chip);
    *ui.spacing_mut() = own;
    let (count, limit) = (format_count(n as i64), &l.says);
    let (named, lists) = match side {
        Side::Under => (
            tr!("{n} under {limit}", n = count, limit),
            tr!("List only the pairs under {limit}", limit),
        ),
        Side::Over => (
            tr!("{n} over {limit}", n = count, limit),
            tr!("List only the pairs over {limit}", limit),
        ),
    };
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, alone, &named));
    r.on_hover_text(lists).clicked()
}

/// What a press on a bar goes to.
fn press(ui: &mut Ui, id: Id, at: Rect, (bars, of): (&Bars, &Of<'_>)) -> Option<Asked> {
    let r = ui.interact(at, id.with("bars"), Sense::CLICK);
    let pairs = present::counted(of.pairs.count);
    let says = tr!("How long the pairs are: {pairs}", pairs);
    r.widget_info(|| WidgetInfo::labeled(Role::Image, true, &says));
    let to = r.interact_pointer_pos().or(r.hover_pos())?;
    let bar = bars.told.then(|| bars.under(to.x, at)).flatten()?;
    let (span, n) = &bars.each[bar];
    ui.set_cursor_icon(CursorIcon::PointingHand);
    let says = present::bar(*n, (span.start, span.end), (of.pairs.unit, of.timebase));
    let pressed = r.clicked();
    r.on_hover_text_at_pointer(says);
    pressed.then(|| Asked::Bar(span.clone()))
}

/// Draws the bars in `at`, those on the wrong side of the limit in the look of a fault and the selected
/// pair's in ink, and the times along them.
fn draw(painter: &Painter, at: Rect, bars: &Bars, of: &Of<'_>) {
    let p = of.p;
    let base = (at.bottom() - UNDER).round();
    if bars.told {
        let room = base - at.top() - OVER;
        let most = bars.each.iter().map(|b| b.1).max().unwrap_or(1);
        let cut = of.cut();
        let split = cut.map(|c| bars.scale.at((c.floor + c.ceil) as f64 / 2.0) as f32);
        let split = split.map(|at_x| at.left() + at_x * at.width());
        let lit = of.selected.and_then(|ticks| {
            let within = |(bar, n): &(Range<i64>, u64)| *n > 0 && bar.contains(&ticks);
            bars.each.iter().position(within)
        });
        let fill = |from: f32, to: f32, top: f32, ink| {
            let rect = Rect::from_min_max(pos2(from, top), pos2(to, base));
            painter.rect_filled(rect, 0.0, ink);
        };
        for (i, (bar, n)) in bars.each.iter().enumerate().filter(|(_, b)| b.1 > 0) {
            let x = bars.across(i, at);
            let top = base - height(*n, most) as f32 * room;
            let ink = if lit == Some(i) { p.ink } else { p.ink_2 };
            // Where the limit parts a bar: before it or after it, where all of it is of one side.
            let of_side = |ticks: i64| cut.is_some_and(|c| of.side.ticks(c).contains(&ticks));
            let (first, last) = (of_side(bar.start), of_side(bar.end - 1));
            let part = match split {
                Some(to) if first != last => to.clamp(x.start, x.end),
                _ => x.end,
            };
            let inks = [first, last].map(|past| if past { p.fault_fill } else { ink });
            fill(x.start, part, top, inks[0]);
            fill(part, x.end, top, inks[1]);
            if lit == Some(i) && (first || last) {
                let to = x.end.max(x.start + 3.0);
                let foot = Rect::from_min_max(pos2(x.start, base), pos2(to, base + 3.0));
                painter.rect_filled(foot, 0.0, p.ink);
            }
        }
    } else {
        let left = pos2(at.left(), at.top() + 14.0);
        painter.text(
            left,
            Align2::LEFT_TOP,
            escapement_tickwave_words::of(MANY),
            p.labels.clone(),
            p.ink_2,
        );
    }
    let rule = Stroke::new(1.0, p.rule);
    painter.hline(at.x_range(), base + 0.5, rule);
    let mut end = f32::NEG_INFINITY;
    for (along, says) in &bars.marks {
        let x = at.left() + *along as f32 * at.width();
        painter.vline(x, base..=base + 4.0, rule);
        let font = egui::FontId::new(10.5, p.figures.family.clone());
        let words = painter.layout_no_wrap(says.clone(), font, p.ink_2);
        let half = words.size().x / 2.0;
        let x = x.clamp(at.left() + half, at.right() - half);
        if x - half >= end + 6.0 {
            painter.galley(pos2(x - half, base + 4.0), words, p.ink_2);
            end = x + half;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Wherever the limit is, its field holds on to its line, and neither that nor the two counts lie over
    /// one another or outside, the count under it first.
    #[test]
    fn the_field_and_both_counts_find_their_places() {
        let counts = [64.0, 110.0];
        for wide in [needs(FIELD, counts), WIDE] {
            let at = Rect::from_min_size(pos2(40.0, 10.0), vec2(wide, TALL));
            for x in 0..=wide as i32 {
                let x = at.left() + x as f32;
                let (field, [under, over]) = places((at, x), FIELD, counts);
                let all = [field, under, over];
                assert!(field.left() <= x && x <= field.right(), "{x} {all:?}");
                assert!(
                    all.iter().all(|r| at.expand(0.1).contains_rect(*r)),
                    "{x} {all:?}"
                );
                assert!(under.right() + LEAST <= over.left(), "{x} {all:?}");
                let clear = |r: &Rect| {
                    r.right() + LEAST <= field.left() || r.left() >= field.right() + LEAST
                };
                assert!(clear(&under) && clear(&over), "{x} {all:?}");
            }
        }
    }
}
