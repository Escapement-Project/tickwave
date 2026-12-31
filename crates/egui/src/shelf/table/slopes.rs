//! How long an analog channel's rises and falls take between two levels, under its row once the
//! reader asks for them there: they take every sample from A to B.

use std::ops::Range;
use std::sync::atomic::AtomicBool;

use egui::{
    Align2, FontSelection, Id, Key, Margin, Rect, Response, Role, Sense, Stroke, StrokeKind,
    TextEdit, Ui, WidgetInfo, pos2, vec2,
};
use escapement_tickwave_look::{Back, Lengths, swings};
use escapement_tickwave_present::levels::{Level, Levels, NO_LEVEL, Value};
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::readouts::{
    NBSP, format_count, format_source_interval, format_value,
};
use escapement_tickwave_view::{ChannelInfo, Error, Recording};
use escapement_tickwave_words::{Marked, either_side, of, tr, tr_mark, tr_n, tr_parts};

use super::cells::{Cell, Goes, NONE, WAITS, cell, widest_wire};
use super::columns::{AFTER, ARROW, PAD, width};
use super::draw::{Paint, Pressed, ROW};
use super::read::Cursors;
use super::{Line, On, Table};
use crate::graph::select_all;
use crate::icons::{self, Mark};
use crate::keys::{self, KEYS};
use crate::shelf::trace::step;

/// How tall what is under a row is: the heads, the rises and the falls.
pub(super) const TALL: f32 = 3.0 * ROW;
/// A level's field, and the room after it.
const FIELD: f32 = 62.0;
const CONTROL: f32 = 22.0;
const GAP: f32 = 6.0;
const FIGURES: [(Marked, Which); 3] = [
    (tr_mark!("shortest"), Which::Shortest),
    (tr_mark!("median"), Which::Median),
    (tr_mark!("longest"), Which::Longest),
];

/// Between which cursors and which two values.
pub(super) type Between = (Cursors, [f64; 2]);

/// What the reader asked for under a row.
#[derive(Clone, Default)]
pub(super) struct Asked {
    pub open: bool,
    pub levels: Levels,
}

/// Which of a channel's rises, or of its falls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Which {
    Shortest,
    Median,
    Longest,
    /// The one of those that turned back that got farthest.
    Turned,
}

/// How a channel goes between its two levels.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Swings {
    /// Its rises, then its falls.
    pub ways: [Way; 2],
    /// How many were under way at A or at B, and how many have lost samples in them.
    pub open: u64,
    pub across: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Way {
    pub count: u64,
    /// The shortest, the median and the longest.
    pub figures: Option<[Figure; 3]>,
    /// How many turned back, and the farthest that one got, and where.
    pub back: u64,
    pub farthest: Option<(f64, i64)>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Figure {
    /// In the source's ticks.
    pub lasts: i64,
    /// The first that is as long, on the axis: None where that can't be told.
    pub at: Option<Range<i64>>,
}

/// How analog `channel` goes between two values over `span`: `tickwave measure --between` counts
/// them the same.
pub(super) fn between(
    recording: &Recording,
    channel: usize,
    values: [f64; 2],
    span: &Range<i64>,
    cancel: &AtomicBool,
) -> Result<Swings, Error> {
    let found = swings(recording, channel, values, span, cancel)?;
    let m = recording.mapping(channel)?.m();
    let ways = [
        Way::of(&found.rises, &found.low_and_back, m),
        Way::of(&found.falls, &found.high_and_back, m),
    ];
    let (open, across) = (found.open, found.across);
    Ok(Swings { ways, open, across })
}

impl Way {
    fn of(lengths: &Lengths, back: &Back, m: Ratio) -> Self {
        let on_axis = |lasts: i64| {
            let ticks = i128::from(lasts) * i128::from(m.num()) / i128::from(m.den());
            i64::try_from(ticks).unwrap_or(i64::MAX)
        };
        let figure = |lasts: i64| {
            let at = lengths.first_of(lasts);
            let at = at.map(|at| at..at.saturating_add(on_axis(lasts)));
            Figure { lasts, at }
        };
        let figures = lengths.figures();
        Self {
            count: figures.as_ref().map_or(0, |f| f.count),
            figures: figures.map(|f| [f.least, f.median.round() as i64, f.most].map(figure)),
            back: back.lengths.figures().map_or(0, |f| f.count),
            farthest: back.farthest,
        }
    }

    /// Where `which` of them is.
    pub fn place(&self, which: Which) -> Option<Range<i64>> {
        match FIGURES.iter().position(|(_, of)| *of == which) {
            Some(k) => self.figures.as_ref()?[k].at.clone(),
            None => self.farthest.map(|(_, at)| at..at),
        }
    }

    /// What its three figures say, and what a press on each goes to.
    pub fn cells(&self, falls: bool, timebase: Ratio, m: Ratio) -> [Cell; 3] {
        std::array::from_fn(|k| {
            let Some(figures) = &self.figures else {
                return cell(NONE);
            };
            let (figure, which) = (&figures[k], FIGURES[k].1);
            Cell {
                goes: (figure.at.is_some()).then_some(Goes::Swing { falls, which }),
                ..cell(format_source_interval(figure.lasts, timebase, m))
            }
        })
    }
}

/// `1 rise`, `42 falls`.
pub(super) fn counted(n: u64, falls: bool) -> String {
    let count = format_count(n as i64);
    match falls {
        true => tr_n!(n, "{n} fall", "{n} falls", n = count),
        false => tr_n!(n, "{n} rise", "{n} rises", n = count),
    }
}

/// "3 rises turned back, at 1.2 V the farthest".
fn turned_said(n: u64, falls: bool, value: &str) -> String {
    let count = format_count(n as i64);
    match falls {
        true => tr_n!(
            n,
            "{n} fall turned back, at {value} the farthest",
            "{n} falls turned back, at {value} the farthest",
            n = count,
            value
        ),
        false => tr_n!(
            n,
            "{n} rise turned back, at {value} the farthest",
            "{n} rises turned back, at {value} the farthest",
            n = count,
            value
        ),
    }
}

/// `1 rise of CH0`.
fn counted_of(n: u64, falls: bool, name: &str) -> String {
    let count = format_count(n as i64);
    match falls {
        true => tr_n!(
            n,
            "{n} fall of {name}",
            "{n} falls of {name}",
            n = count,
            name
        ),
        false => tr_n!(
            n,
            "{n} rise of {name}",
            "{n} rises of {name}",
            n = count,
            name
        ),
    }
}

/// What there is to say of those that aren't timed, for one who asks.
pub(super) fn untimed(swings: &Swings) -> Vec<String> {
    let count = |n: u64| format_count(n as i64);
    let open = (swings.open > 0).then(|| {
        let n = swings.open;
        tr_n!(n, "{n} under way at A or B", n = count(n))
    });
    let across = (swings.across > 0).then(|| {
        let n = swings.across;
        tr_n!(n, "{n} with lost samples", n = count(n))
    });
    open.into_iter().chain(across).collect()
}

/// How far one that turned back got.
fn farthest(way: &Way, c: &ChannelInfo) -> Option<String> {
    let digits = c.significant.map(u32::from);
    format_value(way.farthest?.0, step(c), &c.unit, digits).map(|v| v.trim_end().to_owned())
}

/// What is typed into one of the fields and not taken.
pub(super) struct Typing {
    /// Its channel, and which of its two levels.
    of: (usize, usize),
    text: String,
    wrong: bool,
}

/// Where what is under the rows stands from the table's left: as wide as it has been.
#[derive(Default)]
pub(super) struct Places {
    values: f32,
    counts: f32,
    times: f32,
}

impl Places {
    fn widen(&mut self, ui: &Ui, paint: &Paint<'_>, (value, period, counts): (&str, &str, &str)) {
        let (figures, heads) = (&paint.fonts.figures, &paint.fonts.heads);
        let wide = |text: &str| (width(ui.painter(), text, figures) + PAD).ceil();
        self.values = self.values.max(wide(value));
        self.counts = self.counts.max(wide(counts) + ARROW + AFTER);
        let head = width(ui.painter(), tr!("shortest"), heads) + PAD;
        self.times = self.times.max(wide(period)).max(head.ceil());
    }

    /// Where the counts start.
    fn counts(&self) -> f32 {
        PAD + FIELD + GAP + self.values
    }

    /// Where figure `k` ends.
    fn figure(&self, k: usize) -> f32 {
        self.counts() + self.counts + (k + 1) as f32 * self.times
    }
}

impl Line {
    /// How it goes between the levels as they are.
    pub(super) fn swings(&self, at: Option<Cursors>) -> Option<Result<&Swings, &str>> {
        let values = match self.levels.as_ref()? {
            Ok(values) => values.each_ref().map(|v| v.value),
            Err(why) => return Some(Err(why)),
        };
        let got = self.swings.as_ref().filter(|got| Some(got.of.0) == at)?;
        let is = got.is.as_ref().map_err(String::as_str);
        (got.of.1 == values).then_some(is)
    }
}

impl Table {
    /// Whether what is under row `k` shows.
    pub(super) fn opened(&self, line: &Line) -> bool {
        let asked = self.asked.get(&line.channel);
        self.both() && line.timed && asked.is_some_and(|asked| asked.open)
    }

    /// Between which values `line` is timed, whose range is that from A to B. None where it isn't,
    /// or where that range isn't in.
    pub(super) fn leveled(
        &self,
        line: &Line,
        c: &ChannelInfo,
    ) -> Option<Result<[Value; 2], String>> {
        if !self.opened(line) {
            return None;
        }
        let totals = line.totals.as_ref().filter(|got| Some(got.of) == self.at)?;
        let levels = &self.asked.get(&line.channel)?.levels;
        Some(totals.is.clone().and_then(|totals| {
            let range = totals
                .min
                .zip(totals.max)
                .map(|(least, most)| [least, most]);
            levels.on(range, c).map_err(str::to_owned)
        }))
    }

    /// What a copy says of the rises and falls timed under the rows, as `copy::SWING_HEADS` has it.
    pub(super) fn swung(&self, line: &Line, timebase: Ratio) -> Vec<Vec<Cell>> {
        let swings = line.swings(self.at).and_then(Result::ok);
        let (Some(swings), Some(Ok(levels))) = (swings, &line.levels) else {
            return Vec::new();
        };
        let way = |(falls, way): (bool, &Way)| {
            let goes = if falls { "fall" } else { "rise" };
            let mut cells = vec![cell(goes), cell(&*levels[0].says), cell(&*levels[1].says)];
            cells.push(cell(format_count(way.count as i64)));
            cells.extend(way.cells(falls, timebase, line.m()));
            cells.push(cell(format_count(way.back as i64)));
            cells
        };
        [false, true]
            .into_iter()
            .zip(&swings.ways)
            .map(way)
            .collect()
    }

    /// Opens what is under row `k`, or shuts it.
    pub(super) fn open(&mut self, k: usize) {
        let asked = self.asked.entry(self.lines[k].channel).or_default();
        asked.open = !asked.open;
        (self.lines[k].stale, self.stopped) = (true, false);
        self.typing = None;
        self.going.let_go();
    }

    /// Has level `which` of row `k` be `level`.
    pub(super) fn level(&mut self, (k, which): (usize, usize), level: Level) {
        let asked = self.asked.entry(self.lines[k].channel).or_default();
        asked.levels.0[which] = level;
        (self.lines[k].stale, self.stopped) = (true, false);
        self.going.let_go();
    }

    /// Draws what is under row `k` from `top`. What was pressed in it.
    pub(super) fn slopes(
        &mut self,
        ui: &mut Ui,
        paint: &Paint<'_>,
        (top, k): (f32, usize),
        on: &On<'_>,
    ) -> Option<Pressed> {
        let paint = &paint.over(ui);
        let y = |row: f32| top + (row + 0.5) * ROW;
        let mut places = std::mem::take(&mut self.places);
        self.widen_slopes(ui, paint, &mut places, k, on);
        let left = paint.all.left();
        for (n, (head, _)) in FIGURES.iter().enumerate() {
            let at = pos2(left + places.figure(n), y(0.0));
            let font = paint.fonts.heads.clone();
            (paint.rest).text(at, Align2::RIGHT_CENTER, of(*head), font, paint.p.ink_2);
        }
        let mut pressed = self.turned(ui, paint, (y(0.0), k, &places), on);
        // The higher level over the lower one, as they are on the plot.
        for (row, which) in [(1.0, 1), (2.0, 0)] {
            let at = pos2(left + PAD, y(row));
            pressed = self.leveling(ui, paint, (at, k, which), on).or(pressed);
        }
        for (row, falls) in [(1.0, false), (2.0, true)] {
            let of = (y(row), k, falls);
            pressed = self.way(ui, paint, of, (&places, on)).or(pressed);
        }
        self.places = places;
        pressed
    }

    fn widen_slopes(&self, ui: &Ui, paint: &Paint<'_>, places: &mut Places, k: usize, on: &On<'_>) {
        let line = &self.lines[k];
        let long = self.at.and_then(super::read::stretch);
        let long = long.map_or(0, |s| s.end - s.start);
        let most = 10_i64.saturating_pow(long.to_string().len() as u32) - 1;
        let period = widest_wire(most, on.scene.timebase, line.m(), true).swap_remove(2);
        let levels = line.levels.as_ref().and_then(|levels| levels.as_ref().ok());
        for n in 0..2 {
            let value = levels.map_or("", |levels| &levels[n].says);
            let count = line.swings(self.at).and_then(Result::ok);
            let count = count.map_or(0, |s| s.ways[n].count);
            let count = counted(count.max(888), n == 1);
            places.widen(ui, paint, (value, &period, &count));
        }
    }

    /// How many turned back before the other level, and what else isn't timed.
    fn turned(
        &self,
        ui: &Ui,
        paint: &Paint<'_>,
        (y, k, places): (f32, usize, &Places),
        on: &On<'_>,
    ) -> Option<Pressed> {
        let line = &self.lines[k];
        let swings = line.swings(self.at)?.ok()?;
        let font = &paint.fonts.heads;
        let id = ui.unique_id().with(("turned", line.channel));
        let mut x = paint.all.left() + PAD;
        let mut pressed = None;
        // The heads have what is right of it.
        let to = paint.all.left() + places.counts() + places.counts;
        let clip = paint.rest.clip_rect();
        let words = paint
            .rest
            .with_clip_rect(clip.with_max_x(clip.right().min(to)));
        let mut say = |says: &str| {
            let at = pos2(x, y);
            let at = words.text(at, Align2::LEFT_CENTER, says, font.clone(), paint.p.ink_2);
            x = at.right();
            at
        };
        let back = [false, true].into_iter().zip(&swings.ways);
        let back: Vec<_> = back.filter(|(_, way)| way.back > 0).collect();
        let (before, after) = either_side(tr_parts!("{counts} turned back"), "counts", &[]);
        if !back.is_empty() {
            say(&before);
        }
        for (n, (falls, way)) in back.iter().enumerate() {
            if n > 0 {
                say(", ");
            }
            let says = counted(way.back, *falls);
            let at = say(&says);
            let goes = Goes::Swing {
                falls: *falls,
                which: Which::Turned,
            };
            let is_at = self.going.is_at((line.channel, goes));
            let r = paint.button(ui, (at.right_center(), at.width()), (id, falls), is_at);
            let under = if is_at { paint.p.ink } else { paint.p.rule };
            (paint.rest).hline(at.x_range(), at.bottom() - 1.0, Stroke::new(1.0, under));
            let far = farthest(way, on.info(line)).unwrap_or_default();
            let title = turned_said(way.back, *falls, &far);
            r.widget_info(|| WidgetInfo::selected(Role::Button, true, is_at, &title));
            if r.clicked() {
                pressed = Some(Pressed::Figure(k, goes));
            }
            r.on_hover_text(title);
        }
        if !back.is_empty() {
            say(&after);
        }
        let untimed = untimed(swings);
        if !untimed.is_empty() {
            let from = if back.is_empty() { "" } else { ", " };
            let n = swings.open + swings.across;
            let cut = tr_n!(n, "{n} cut off", n = format_count(n as i64));
            let at = say(&format!("{from}{cut}"));
            (ui.interact(at, id.with("untimed"), Sense::hover())).on_hover_text(untimed.join(", "));
        }
        pressed
    }

    /// The field of level `which` of row `k` with its left at `at`, and what value it is.
    fn leveling(
        &mut self,
        ui: &mut Ui,
        paint: &Paint<'_>,
        (at, k, which): (egui::Pos2, usize, usize),
        on: &On<'_>,
    ) -> Option<Pressed> {
        let line = &self.lines[k];
        let (channel, c) = (line.channel, on.info(line));
        let level = self.asked.get(&channel)?.levels.0[which].clone();
        let rect = Rect::from_min_size(at - vec2(0.0, CONTROL / 2.0), vec2(FIELD, CONTROL));
        if let (Level::Share(_), Some(Ok(levels))) = (&level, &line.levels) {
            let says = &levels[which].says;
            let at = pos2(rect.right() + GAP, at.y);
            let font = paint.fonts.figures.clone();
            (paint.rest).text(at, Align2::LEFT_CENTER, says, font, paint.p.ink_2);
        }
        let of_channel = on.scene.whole(channel);
        let name = match which {
            0 => tr!("Lower level of {name}", name = of_channel),
            _ => tr!("Higher level of {name}", name = of_channel),
        };
        let id = ui.unique_id().with(("level", channel, which));
        let r = self.field(
            ui,
            paint,
            (rect, id),
            ((channel, which), &level.says(), &name),
        );
        let ctx = ui.ctx();
        if !r.lost_focus() {
            return None;
        }
        let enters = KEYS.take(ctx, keys::LEVEL, Key::Enter);
        let typing = self.typing.as_mut().filter(|t| t.of == (channel, which))?;
        if !enters {
            KEYS.take(ctx, keys::LEVEL, Key::Escape);
            self.typing = None;
            ctx.request_repaint();
            return None;
        }
        r.request_focus();
        let Some(level) = Level::typed(&typing.text, &c.unit, &level) else {
            typing.wrong = true;
            return None;
        };
        self.typing = None;
        Some(Pressed::Level((k, which), level))
    }

    /// A field that has `says` until the reader types, called `name`.
    fn field(
        &mut self,
        ui: &mut Ui,
        paint: &Paint<'_>,
        (at, id): (Rect, Id),
        (of, says, name): ((usize, usize), &str, &str),
    ) -> Response {
        let p = paint.p;
        let typing = self.typing.as_ref().filter(|t| t.of == of);
        let wrong = typing.is_some_and(|t| t.wrong);
        let edge = match (ui.memory(|m| m.has_focus(id)), wrong) {
            (_, true) => Stroke::new(2.0, p.fault_fill),
            (true, _) => Stroke::new(2.0, p.ink),
            _ => Stroke::new(1.0, p.rule),
        };
        (paint.rest).rect(at, 2.0, p.surface, edge, StrokeKind::Inside);
        let mut text = typing.map_or(says, |t| &t.text).to_owned();
        let edit = TextEdit::singleline(&mut text)
            .id(id)
            .font(FontSelection::FontId(paint.fonts.figures.clone()))
            .text_color(p.ink)
            .frame(egui::Frame::NONE)
            .margin(Margin::ZERO)
            .align(Align2::CENTER_CENTER);
        let r = ui.put(at.shrink2(vec2(5.0, 1.0)), edit);
        if r.gained_focus() {
            select_all(ui, id, &text);
        }
        if r.changed() {
            let wrong = false;
            self.typing = Some(Typing { of, text, wrong });
        }
        ui.ctx().accesskit_node_builder(id, |n| {
            n.set_label(name);
            if wrong {
                n.set_invalid(egui::accesskit::Invalid::True);
                n.set_description(escapement_tickwave_words::of(NO_LEVEL));
            }
        });
        if wrong {
            r.show_tooltip_text(escapement_tickwave_words::of(NO_LEVEL));
        }
        r
    }

    /// The rises of row `k` at height `y`, or its falls.
    fn way(
        &self,
        ui: &Ui,
        paint: &Paint<'_>,
        (y, k, falls): (f32, usize, bool),
        (places, on): (&Places, &On<'_>),
    ) -> Option<Pressed> {
        let line = &self.lines[k];
        let (p, left) = (paint.p, paint.all.left());
        let mark = if falls { Mark::Fall } else { Mark::Up };
        let from = left + places.counts();
        let rect = Rect::from_x_y_ranges(
            from..=left + places.figure(2),
            y - ROW / 2.0..=y + ROW / 2.0,
        );
        icons::sized(
            &paint.rest,
            (mark, ARROW),
            pos2(from + ARROW / 2.0, y),
            p.ink_2,
        );
        let way = match line.swings(self.at) {
            Some(Ok(swings)) => Some(&swings.ways[usize::from(falls)]),
            Some(Err(why)) => {
                let at = pos2(from + ARROW + 4.0, y);
                let says = if falls { "" } else { why };
                (paint.rest).text(
                    at,
                    Align2::LEFT_CENTER,
                    says,
                    paint.fonts.names.clone(),
                    p.ink_2,
                );
                return None;
            }
            None => None,
        };
        let count = way.map_or(WAITS.to_owned(), |way| counted(way.count, falls));
        let at = pos2(from + ARROW + 4.0, y);
        (paint.rest).text(
            at,
            Align2::LEFT_CENTER,
            &count,
            paint.fonts.figures.clone(),
            p.ink,
        );
        let cells = way.map(|way| way.cells(falls, on.scene.timebase, line.m()));
        let cells = cells.unwrap_or_else(|| [(); 3].map(|()| cell(WAITS)));
        let id = ui.unique_id().with(("way", line.channel, falls));
        ui.interact(rect, id, Sense::hover()).widget_info(|| {
            let figures = FIGURES.iter().zip(&cells);
            let figures =
                figures.map(|((head, _), cell)| format!(", {} {}", of(*head), cell.says.said()));
            let name = on.scene.whole(line.channel);
            let says = match way {
                Some(way) => counted_of(way.count, falls, name),
                None => tr!("\u{2026} of {name}", name),
            };
            let says = figures.fold(says, |all, one| all + &one);
            WidgetInfo::labeled(Role::Row, true, says.replace(NBSP, " "))
        });
        let mut pressed = None;
        for (n, cell) in cells.iter().enumerate() {
            let to = left + places.figure(n);
            let at = Rect::from_x_y_ranges(to - places.times..=to, y..=y);
            let id = (id, n);
            match cell.goes {
                Some(goes) => {
                    let on = self.going.is_at((line.channel, goes));
                    if paint.figure(ui, (at, id), (cell, goes, on)) {
                        pressed = Some(Pressed::Figure(k, goes));
                    }
                }
                None => paint.cell(ui, (at, id), cell),
            }
        }
        pressed
    }
}
