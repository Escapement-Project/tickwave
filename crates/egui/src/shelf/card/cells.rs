//! An item's cells on its card: what it holds, in time's order, each as wide as its time but never
//! narrower than what it says. Cells that overlay others stand on a line under them, at the same
//! places. What doesn't fit scrolls sideways, the first and the last cell staying at the edges.

use std::ops::Range;

use egui::{
    Align2, Color32, EventFilter, FontId, Id as UiId, Key, Pos2, Rangef, Rect, Response, Role,
    ScrollArea, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};
use escapement_tickwave_decode::{Id, grouped};
use escapement_tickwave_words::{tr, tr_n};

use super::{Did, Inks};
use crate::controls::region;
use crate::decode::about::{About, Cell};
use crate::draw::swatch;
use crate::graph::overview::curves;
use crate::keys::{self, KEYS};
use crate::palette::mix;
use crate::shelf::act::Act;
use crate::shelf::icons;
use crate::shelf::rows::Key as RowKey;

/// Room in a cell beside what it says, and what the mark of an error takes.
const PAD: f32 = 22.0;
const MARK: f32 = 21.0;
/// The room of one whose line says no names.
const PLAIN: f32 = 8.0;
/// Between the name of a line and what its first cell says.
const BESIDE: f32 = 8.0;
/// The least a cell takes, however short it is, and an element of a sequence.
const LEAST: f32 = 23.0;
const ELEMENT: f32 = 30.0;
/// The room over and under what a cell says, and between its two lines.
const OVER: f32 = 7.0;
const BETWEEN: f32 = 1.0;
/// How tall the shape is that a cell opens into its elements by.
const JOINT: f32 = 14.0;

/// A cell to be laid out: its line, its stretch, and the width each of its texts takes, fullest
/// first.
struct Need {
    line: usize,
    at: Range<i64>,
    needs: Vec<f32>,
}

/// Where a cell stands from the line's left edge, and which of its texts it says.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Place {
    x: f32,
    width: f32,
    text: usize,
}

/// `room` shared among stretches by their `times`, none getting less than its `least`: where those
/// alone take more, each has its least. Stretches that all last no time share alike.
fn shared(times: &[f64], least: &[f32], room: f32) -> Vec<f32> {
    let mut out = least.to_vec();
    let timed = times.iter().any(|&t| t > 0.0);
    let weight = |i: usize| if timed { times[i] } else { 1.0 };
    let mut free: Vec<usize> = (0..times.len()).collect();
    let mut left = f64::from(room);
    loop {
        let total: f64 = free.iter().map(|&i| weight(i)).sum();
        let share = |i: usize| {
            if total > 0.0 {
                left * weight(i) / total
            } else {
                0.0
            }
        };
        // One that its time gives too little is held at its least, and the rest share what is
        // left.
        let (short, rest): (Vec<_>, Vec<_>) = (free.iter())
            .copied()
            .partition(|&i| share(i) < f64::from(least[i]));
        if short.is_empty() {
            for i in rest {
                out[i] = share(i) as f32;
            }
            return out;
        }
        left -= short.iter().map(|&i| f64::from(least[i])).sum::<f64>();
        free = rest;
        if free.is_empty() || left <= 0.0 {
            return out;
        }
    }
}

/// The least a cell takes to say its text `level`, or its shortest.
fn need(cell: &Need, level: usize) -> f32 {
    cell.needs[level.min(cell.needs.len() - 1)]
}

/// The first of a cell's texts that fits in `width`, else its shortest.
fn says(cell: &Need, width: f32) -> usize {
    let fits = cell.needs.iter().position(|&n| n <= width + 0.5);
    fits.unwrap_or(cell.needs.len() - 1)
}

/// Lays out the `cells` of an item that lies at `item` in `room`. The first line shares it by
/// time, its pauses too; cells of the other lines stand where the first line has their time. Every
/// cell says the first of its texts that fits.
fn lay(cells: &[Need], item: &Range<i64>, room: f32) -> Vec<Place> {
    let mut out = vec![Place::default(); cells.len()];
    let on = |line: usize| {
        let mut on: Vec<usize> = (0..cells.len())
            .filter(|&i| cells[i].line == line)
            .collect();
        on.sort_by_key(|&i| cells[i].at.start);
        on
    };
    let first = on(0);
    let levels = first.iter().map(|&i| cells[i].needs.len()).max();
    let fits = |level: &usize| first.iter().map(|&i| need(&cells[i], *level)).sum::<f32>() <= room;
    let last = levels.unwrap_or(1) - 1;
    let level = (0..last).find(fits).unwrap_or(last);
    // The first line's stretches in time's order: its cells, and the pauses between them.
    let mut stretches: Vec<(Range<i64>, Option<usize>)> = Vec::new();
    let mut at = item.start;
    for &i in &first {
        let Range { start, end } = cells[i].at;
        if start > at {
            stretches.push((at..start, None));
        }
        stretches.push((start..end.max(start), Some(i)));
        at = at.max(end);
    }
    if item.end > at {
        stretches.push((at..item.end, None));
    }
    let times: Vec<f64> = (stretches.iter())
        .map(|(s, _)| (s.end - s.start) as f64)
        .collect();
    let least: Vec<f32> = (stretches.iter())
        .map(|(_, cell)| cell.map_or(0.0, |i| need(&cells[i], level)))
        .collect();
    let widths = shared(&times, &least, room);
    let mut edges: Vec<(i64, f32)> = Vec::new();
    let mut x = 0.0;
    for ((s, cell), &width) in stretches.iter().zip(&widths) {
        if let Some(i) = *cell {
            let text = says(&cells[i], width);
            out[i] = Place { x, width, text };
        }
        edges.extend([(s.start, x), (s.end, x + width)]);
        x += width;
    }
    let placed = |tick: i64| match edges.iter().position(|&(t, _)| t >= tick) {
        None => x,
        Some(k) => {
            let ((t0, x0), (t1, x1)) = (edges[k.saturating_sub(1)], edges[k]);
            if t1 > t0 {
                x0 + ((tick - t0) as f64 / (t1 - t0) as f64) as f32 * (x1 - x0)
            } else {
                x1
            }
        }
    };
    for line in 1..=cells.iter().map(|c| c.line).max().unwrap_or(0) {
        let mut before = 0.0_f32;
        for i in on(line) {
            let from = before.max(placed(cells[i].at.start));
            let its = (placed(cells[i].at.end) - from).max(0.0);
            // Too narrow for its shortest words, it takes their room to its right, or, at the end,
            // left.
            let width = its.max(need(&cells[i], usize::MAX));
            let x = before.max(from.min(room.max(x) - width));
            let text = says(&cells[i], its);
            out[i] = Place { x, width, text };
            before = x + width;
        }
    }
    out
}

/// How a card's cells were last drawn.
#[derive(Default)]
pub(in crate::shelf) struct View {
    of: Option<RowKey>,
    laid: Option<Laid>,
    /// How far they are scrolled, and how wide what shows of them is.
    offset: f32,
    /// The one the keys go from.
    active: Option<usize>,
    /// The one whose sequence is open.
    opened: Option<usize>,
}

impl View {
    /// Goes on to another item: the keys stay at their place.
    fn turns_to(&mut self, of: RowKey) -> bool {
        let new = self.of != Some(of);
        if new {
            (self.of, self.opened, self.offset) = (Some(of), None, 0.0);
        }
        new
    }
}

/// What it was laid out of: what was read, the room, and the fonts.
type LaidOf = (Option<u64>, f32, f32, [FontId; 2]);

struct Laid {
    of: LaidOf,
    places: Vec<Place>,
    /// Where each cell has its name.
    called: Vec<Called>,
    /// How wide the cells are, and the one that counts the rest.
    wide: f32,
    rest: f32,
    lines: usize,
}

/// Where a cell says its name.
#[derive(Clone, Copy, PartialEq)]
enum Called {
    /// Under its value.
    Under,
    /// Before it, for all of a line of cells that are called alike.
    Before,
    /// Nowhere: the cell is one of such a line, or the line the only one.
    Not,
    /// Nowhere, as what went wrong is said by its words.
    Wrong,
}

/// A cell of the first line as it stands on screen, for the lines that join it to the plot.
pub(in crate::shelf) struct Edge {
    pub x: Rangef,
    pub at: Range<i64>,
    pub cell: usize,
}

/// What was drawn: how tall it is, and how much of that is what a cell opened to; the cells of its
/// first line that show, and the one the pointer or the focus is on.
pub(super) struct Drawn {
    pub tall: f32,
    pub opened: f32,
    pub edges: Vec<Edge>,
    pub lit: Option<usize>,
    /// Where across the card the open cell stands, where that is in sight.
    open: Option<Rangef>,
}

/// The cells of what is selected, `of` its row.
pub(super) struct Cells<'s> {
    pub inks: &'s Inks<'s>,
    pub held: Held<'s>,
    pub of: RowKey,
}

/// What was read from `at` and holds `cells`, and of an item so many `more` parts, from `after` on.
pub(super) struct Held<'s> {
    pub at: Range<i64>,
    pub cells: &'s [Cell],
    pub more: usize,
    pub after: Option<Id>,
    /// Another where the cells are: with none, they are laid out in every frame.
    pub stamp: Option<u64>,
}

impl<'s> Held<'s> {
    pub fn of(about: &'s About) -> Self {
        Self {
            at: about.read_from(),
            cells: &about.cells,
            more: about.more,
            after: about.after,
            stamp: Some(about.stamp),
        }
    }
}

/// What the keys do in the cells.
enum Keyed {
    Move(usize),
    Press(usize),
}

/// What a key does to the `n` cells, which have the focus as `id`: the one it goes to is `view`'s
/// active one then.
fn keyed(ui: &Ui, id: egui::Id, view: &mut View, n: usize) -> Option<Keyed> {
    let filter = EventFilter {
        horizontal_arrows: true,
        ..EventFilter::default()
    };
    ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
    let at = view.active.unwrap_or(0).min(n - 1);
    view.active = Some(at);
    let (key, _) = KEYS.taken(ui.ctx(), keys::CELLS).first().copied()?;
    let to = match key {
        Key::ArrowRight => (at + 1).min(n - 1),
        Key::ArrowLeft => at.saturating_sub(1),
        Key::Home => 0,
        Key::End => n - 1,
        _ => return Some(Keyed::Press(at)),
    };
    view.active = Some(to);
    Some(Keyed::Move(to))
}

/// Whether every cell of a line says one short thing and is called alike, as a word's characters
/// or bits are: their names say nothing then.
fn alike(cells: &[Cell], line: usize) -> bool {
    let mut on = cells.iter().filter(|c| c.cell.line == line);
    let Some(first) = on.next() else { return false };
    !first.wrong()
        && on.clone().count() >= 3
        && on.all(|c| c.cell.name == first.cell.name && !c.wrong())
}

impl Cells<'_> {
    /// How wide `text` is in `font`.
    fn wide(&self, ui: &Ui, text: &str, font: &FontId) -> f32 {
        let galley =
            ui.painter()
                .layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER);
        galley.size().x.ceil()
    }

    fn rest(&self) -> Option<String> {
        let more = self.held.more;
        (more > 0).then(|| tr_n!(more, "and {n} more", n = grouped(more as u64)))
    }

    fn laid(&self, ui: &Ui, room: f32) -> Laid {
        let cells = self.held.cells;
        let fonts = [&self.inks.value, &self.inks.name];
        let lines = cells.iter().map(|c| c.cell.line + 1).max().unwrap_or(1);
        let lines_alike: Vec<bool> = (0..lines).map(|line| alike(cells, line)).collect();
        let called: Vec<Called> = (cells.iter())
            .map(|c| {
                let line = c.cell.line;
                let first = (cells.iter().filter(|o| o.cell.line == line)).map(|o| o.at.start);
                match lines_alike[line] {
                    false if c.wrong() && !c.cell.texts.is_empty() => Called::Wrong,
                    false => Called::Under,
                    true if lines > 1 && first.min() == Some(c.at.start) => Called::Before,
                    true => Called::Not,
                }
            })
            .collect();
        let needs: Vec<Need> = (cells.iter().zip(&called))
            .map(|(c, called)| {
                let name = self.wide(ui, &c.cell.name, fonts[1]);
                let (name, pad) = match called {
                    Called::Under => (name, PAD),
                    Called::Before => (0.0, PLAIN + name + BESIDE),
                    Called::Not => (0.0, PLAIN),
                    Called::Wrong => (0.0, PAD),
                };
                let pad = pad + if c.wrong() { MARK } else { 0.0 };
                let need = |text: &str| {
                    let wide = self.wide(ui, text, fonts[0]).max(name);
                    (wide + pad).max(LEAST)
                };
                let mut needs: Vec<f32> = c.cell.texts.iter().map(|t| need(t)).collect();
                if needs.is_empty() {
                    needs.push(need(""));
                }
                Need {
                    line: c.cell.line,
                    at: c.at.clone(),
                    needs,
                }
            })
            .collect();
        let rest = (self.rest()).map_or(0.0, |says| self.wide(ui, &says, fonts[1]) + PAD + 10.0);
        let places = lay(&needs, &self.held.at, room - rest);
        let wide = places.iter().map(|p| p.x + p.width).fold(0.0, f32::max);
        Laid {
            of: self.laid_of(ui, room),
            places,
            called,
            wide,
            rest,
            lines,
        }
    }

    fn laid_of(&self, ui: &Ui, room: f32) -> LaidOf {
        let fonts = [self.inks.value.clone(), self.inks.name.clone()];
        (self.held.stamp, room, ui.ctx().pixels_per_point(), fonts)
    }

    /// Where each of `lines` lines starts and the last ends, down from the first: one of cells
    /// that are alike has no names under them.
    fn tops(&self, lines: usize, [value, name]: [f32; 2]) -> Vec<f32> {
        let mut tops = vec![0.0];
        for line in 0..lines {
            let named = if alike(self.held.cells, line) {
                0.0
            } else {
                BETWEEN + name
            };
            tops.push(tops[line] + (value + named + 2.0 * OVER).round());
        }
        tops
    }

    /// Draws them from `at`, `room` wide.
    pub fn show(
        &self,
        ui: &mut Ui,
        (at, room): (Pos2, f32),
        view: &mut View,
        did: &mut Did,
    ) -> Drawn {
        let new = view.turns_to(self.of);
        let of = self.laid_of(ui, room);
        let laid = match view.laid.take().filter(|l| l.of.0.is_some() && l.of == of) {
            Some(laid) => laid,
            None => self.laid(ui, room),
        };
        let heights = [&self.inks.value, &self.inks.name]
            .map(|font| ui.fonts_mut(|f| f.row_height(font)).ceil());
        let tops = self.tops(laid.lines, heights);
        let over = laid.wide + laid.rest > room + 1.0;
        let bar = f32::from(u8::from(over)) * (ui.spacing().scroll.bar_width + 2.0);
        let rect = Rect::from_min_size(at, vec2(room, tops[laid.lines] + bar));
        ui.painter().rect_filled(rect, 0.0, self.inks.p.raised);
        let mut drawn = Drawn {
            tall: rect.height(),
            opened: 0.0,
            edges: Vec::new(),
            lit: None,
            open: None,
        };
        let count = self.held.cells.len() + usize::from(laid.rest > 0.0);
        let mut to = new.then_some(0.0);
        let inner = &mut crate::shelf::within(ui, rect, "cells");
        region(
            inner,
            "what it holds",
            (Role::Group, tr!("What it holds")),
            |ui, id, focused| {
                let mut pressed = None;
                if focused {
                    match keyed(ui, id, view, count) {
                        Some(Keyed::Move(k)) => to = laid.shows(k, view.offset, room).or(to),
                        Some(Keyed::Press(k)) => pressed = Some(k),
                        None => {}
                    }
                }
                let mut scroll = ScrollArea::horizontal().auto_shrink(false).id_salt("cells");
                if let Some(to) = to {
                    scroll = scroll.horizontal_scroll_offset(to);
                }
                let out = scroll.show(ui, |ui| {
                    let size = vec2(laid.wide + laid.rest, tops[laid.lines]);
                    let (content, _) = ui.allocate_exact_size(size, Sense::hover());
                    let place = On {
                        ui,
                        id,
                        content,
                        clip: rect,
                        over,
                        tops: &tops,
                        active: view.active.filter(|_| focused),
                        opened: view.opened,
                    };
                    self.draw(place, &laid, (&mut drawn, &mut pressed));
                });
                view.offset = out.state.clamped_offset().x;
                if let Some(k) = pressed {
                    view.active = Some(k);
                    self.press(k, view, did);
                }
                (pressed.is_some(), ())
            },
        );
        let edge = Stroke::new(1.0, self.inks.p.rule);
        (ui.painter()).rect_stroke(rect, self.inks.corners, edge, StrokeKind::Inside);
        if let Some(cell) = view.opened.and_then(|k| self.held.cells.get(k)) {
            let from = self.joint(ui, rect, drawn.open);
            drawn.opened = JOINT + self.elements(ui, (from, room), cell, heights);
            drawn.tall += drawn.opened;
        }
        view.laid = Some(laid);
        drawn
    }

    /// Draws each cell where it stands, each line's first and last over the others.
    fn draw(&self, mut on: On<'_>, laid: &Laid, did: (&mut Drawn, &mut Option<usize>)) {
        let (drawn, pressed) = did;
        let cells = self.held.cells;
        let over = on.over;
        let ends = |i: usize| over && laid.at_an_end(cells, i);
        let mut order: Vec<usize> = (0..cells.len()).collect();
        order.sort_by_key(|&i| ends(i));
        for i in order {
            let (cell, place) = (&cells[i], laid.places[i]);
            let left = on.content.left() + place.x;
            let left = match ends(i) {
                true => left.clamp(on.clip.left(), on.clip.right() - laid.rest - place.width),
                false => left,
            };
            let line = cell.cell.line;
            let y = on.clip.top() + on.tops[line]..=on.clip.top() + on.tops[line + 1];
            let rect = Rect::from_x_y_ranges(left..=left + place.width, y);
            if !on.clip.x_range().intersects(rect.x_range()) {
                continue;
            }
            let r = self.cell(&mut on, rect, (i, place.text), laid.called[i]);
            // What scrolls under the first is cut at its edge.
            if ends(i) && place.x == 0.0 {
                let hair = Stroke::new(1.0, self.inks.p.hair);
                (on.ui.painter()).vline(rect.right() + 0.5, rect.y_range(), hair);
            }
            if r.hovered() || on.active == Some(i) {
                drawn.lit = Some(i);
            }
            if r.clicked() {
                *pressed = Some(i);
            }
            let x = rect.x_range().intersection(on.clip.x_range());
            if on.opened == Some(i) && x.span() > 0.0 {
                drawn.open = Some(x);
            }
            if line == 0 && x.span() > 0.0 {
                let at = cell.at.clone();
                drawn.edges.push(Edge { x, at, cell: i });
            }
        }
        if let Some(says) = self.rest() {
            let right = (on.content.left() + laid.wide + laid.rest).min(on.clip.right());
            let y = on.clip.top()..=on.clip.top() + on.tops[laid.lines];
            let rect = Rect::from_x_y_ranges(right - laid.rest..=right, y);
            if self.more(&mut on, rect, &says).clicked() {
                *pressed = Some(cells.len());
            }
        }
    }

    /// Draws cell `i` in `rect`, which says its text `text`, and its name where it is `called`.
    fn cell(
        &self,
        on: &mut On<'_>,
        rect: Rect,
        (i, text): (usize, usize),
        called: Called,
    ) -> Response {
        let (p, c) = (self.inks.p, &self.held.cells[i]);
        let r = on.pressable(rect, i);
        let whole = (c.whole.as_ref().or(c.cell.texts.first())).map_or("", String::as_str);
        let text = c.cell.texts.get(text).map_or("", String::as_str);
        let wrong = if c.wrong() { tr!("an error") } else { "" };
        let said: Vec<&str> = ([&*c.cell.name, whole, wrong].into_iter())
            .filter(|s| !s.is_empty())
            .collect();
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, said.join(", ")));
        let painter = on.ui.painter().with_clip_rect(rect.intersect(on.clip));
        let ground = match c.wrong() || c.past {
            true => mix(p.fault_fill, p.raised, 0.12),
            false => p.raised,
        };
        painter.rect_filled(rect, 0.0, ground);
        if r.hovered() || on.active == Some(i) || on.opened == Some(i) {
            painter.rect_filled(rect, 0.0, p.wash);
        }
        let hair = Stroke::new(1.0, p.hair);
        if rect.left() > on.clip.left() + 0.5 {
            painter.vline(rect.left() + 0.5, rect.y_range(), hair);
        }
        if c.cell.line > 0 {
            painter.hline(rect.x_range(), rect.top() + 0.5, hair);
        }
        if let Some(pen) = c.driver.as_ref().and_then(|d| self.inks.pen(d)) {
            let at = rect.left_top() + vec2(0.0, pen.width() / 2.0 + 1.0);
            swatch(&painter, at, rect.width(), &pen);
        }
        let (ink, quiet) = match c.wrong() || c.past {
            true => (p.fault_ink, p.fault_ink),
            false => (p.ink, p.ink_2),
        };
        let (value, name) = (self.inks.value.clone(), self.inks.name.clone());
        if matches!(called, Called::Before | Called::Not) {
            let mut within = rect;
            if called == Called::Before {
                let at = rect.left_center() + vec2(PLAIN, 0.0);
                let line = painter.text(at, Align2::LEFT_CENTER, &c.cell.name, name, quiet);
                within.min.x = line.right() + BESIDE - PLAIN / 2.0;
            }
            painter.text(within.center(), Align2::CENTER_CENTER, text, value, ink);
        } else {
            let mut left = rect.left() + PAD / 2.0;
            if c.wrong() {
                let at = pos2(left + icons::ROOM / 2.0, rect.center().y);
                icons::draw(&painter, icons::Mark::Error, at, ink);
                left += MARK;
            }
            if called == Called::Wrong {
                let at = pos2(left, rect.center().y);
                painter.text(at, Align2::LEFT_CENTER, text, value, ink);
            } else {
                let top = pos2(left, rect.top() + OVER);
                let said = painter.text(top, Align2::LEFT_TOP, text, value, ink);
                let under = pos2(left, said.bottom() + BETWEEN);
                painter.text(under, Align2::LEFT_TOP, &c.cell.name, name, quiet);
            }
        }
        on.ring(&painter, rect, i, p.ink);
        let driven = c
            .driver
            .as_ref()
            .map(|d| tr!("driven by {driver}", driver = d));
        let cut = (whole != text).then(|| whole.to_owned());
        let tip: Vec<String> = cut.into_iter().chain(driven).collect();
        match tip.is_empty() {
            true => r,
            false => r.on_hover_text(tip.join("\n")),
        }
    }

    /// The last cell, which counts those that have none.
    fn more(&self, on: &mut On<'_>, rect: Rect, says: &str) -> Response {
        let p = self.inks.p;
        let i = self.held.cells.len();
        let r = on.pressable(rect, i);
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, says));
        let painter = on.ui.painter().with_clip_rect(rect.intersect(on.clip));
        painter.rect_filled(rect, 0.0, p.raised);
        if r.hovered() || on.active == Some(i) {
            painter.rect_filled(rect, 0.0, p.wash);
        }
        let hair = Stroke::new(1.0, p.hair);
        painter.vline(rect.left() + 0.5, rect.y_range(), hair);
        super::link(&painter, rect.center(), says, (&self.inks.name, p.ink_2));
        on.ring(&painter, rect, i, p.ink);
        r.on_hover_text(tr!("List them"))
    }

    /// Goes to the part a cell stands for, or brings its stretch into view and opens what it
    /// holds.
    fn press(&self, k: usize, view: &mut View, did: &mut Did) {
        let cell = self.held.cells.get(k);
        if let RowKey::Item(a, _) = self.of {
            let Some(cell) = cell else {
                did.acts.push(Act::Rest(a, self.held.after));
                return;
            };
            if let Some(part) = cell.cell.part {
                let to = RowKey::Item(a, part);
                did.acts.push(Act::Go(to, cell.at.clone()));
                return;
            }
        }
        let Some(cell) = cell else { return };
        if !cell.elements.is_empty() {
            view.opened = (view.opened != Some(k)).then_some(k);
        }
        did.acts.push(Act::Bring(cell.at.clone()));
    }

    /// Draws what joins the cell at `open`, in the box `cells`, to its elements under that; where
    /// they are to stand.
    fn joint(&self, ui: &Ui, cells: Rect, open: Option<Rangef>) -> Pos2 {
        let p = self.inks.p;
        let joint = Rect::from_min_size(cells.left_bottom(), vec2(cells.width(), JOINT));
        ui.painter().rect_filled(joint, 0.0, p.raised);
        if let Some(open) = open {
            let shape = curves(open, joint, joint.x_range(), (p.wash, p.ink_2));
            ui.painter().extend(shape);
        }
        joint.left_bottom()
    }

    /// The elements of `cell`'s sequence as a line, each over its name or its number, on the ground of
    /// the cell they are of; how tall that is.
    fn elements(
        &self,
        ui: &mut Ui,
        (at, room): (Pos2, f32),
        cell: &Cell,
        heights: [f32; 2],
    ) -> f32 {
        let (p, inks) = (self.inks.p, self.inks);
        let more = (cell.rest > 0)
            .then(|| tr_n!(cell.rest, "and {n} more", n = grouped(cell.rest as u64)));
        let widest = |font: &FontId, of: &dyn Fn(&(String, String, String)) -> String| {
            let all = cell.elements.iter().map(of);
            all.map(|t| self.wide(ui, &t, font)).fold(0.0, f32::max)
        };
        let one = widest(&inks.value, &|e| e.1.clone()).max(widest(&inks.name, &|e| e.0.clone()));
        let last = (more.as_ref()).map_or(0.0, |m| self.wide(ui, m, &inks.name) + PAD);
        let n = cell.elements.len() as f32;
        let one = ((room - last) / n).max((one + PLAIN).max(ELEMENT));
        let tall = (heights[0] + heights[1] + BETWEEN + OVER).round();
        let over = one * n + last > room + 1.0;
        let bar = if over {
            ui.spacing().scroll.bar_width + 2.0
        } else {
            0.0
        };
        let rect = Rect::from_min_size(at, vec2(room, tall + bar));
        let name = tr!("{name}, one by one", name = cell.cell.name);
        let inner = &mut crate::shelf::within(ui, rect, "elements");
        inner.painter().rect_filled(rect, 0.0, p.raised);
        inner.painter().rect_filled(rect, 0.0, p.wash);
        let hair = Stroke::new(1.0, p.hair);
        let scroll = ScrollArea::horizontal()
            .auto_shrink(false)
            .id_salt("elements");
        scroll.show_viewport(inner, |ui, seen| {
            let (all, r) = ui.allocate_exact_size(vec2(one * n + last, tall), Sense::hover());
            let spelt: Vec<&str> = cell.elements.iter().map(|e| &*e.1).collect();
            let says = format!("{name}: {}", spelt.join(" "));
            r.widget_info(|| WidgetInfo::labeled(Role::Label, true, says.clone()));
            let from = (seen.left() / one) as usize;
            let to = (seen.right() / one).ceil() as usize;
            let shown = cell.elements.iter().enumerate().take(to).skip(from);
            for (k, (name, value, when)) in shown {
                let left = all.left() + k as f32 * one;
                let rect = Rect::from_x_y_ranges(left..=left + one, all.y_range());
                let painter = ui.painter();
                if k > 0 {
                    painter.vline(left + 0.5, rect.y_range(), hair);
                }
                let top = pos2(rect.center().x, rect.top() + OVER / 2.0);
                let value = painter.text(top, Align2::CENTER_TOP, value, inks.value.clone(), p.ink);
                let under = pos2(rect.center().x, value.bottom() + BETWEEN);
                painter.text(under, Align2::CENTER_TOP, name, inks.name.clone(), p.ink_2);
                ui.interact(rect, r.id.with(k), Sense::hover())
                    .on_hover_text(when);
            }
            if let Some(more) = more {
                let at = pos2(all.right() - last / 2.0, all.center().y);
                ui.painter()
                    .text(at, Align2::CENTER_CENTER, more, inks.name.clone(), p.ink_2);
            }
        });
        let edge = Stroke::new(1.0, p.rule);
        ui.painter()
            .rect_stroke(rect, 0.0, edge, StrokeKind::Inside);
        rect.height()
    }
}

impl Laid {
    /// The offset that shows cell `k` whole, where the offset `now` doesn't.
    fn shows(&self, k: usize, now: f32, room: f32) -> Option<f32> {
        let place = self.places.get(k)?;
        let most = (self.wide + self.rest - room).max(0.0);
        let (from, to) = (place.x, place.x + place.width);
        // Clear of the cells that stay at the edges.
        let clear = LEAST * 2.0;
        if from - clear < now {
            Some((from - clear).clamp(0.0, most))
        } else if to + clear > now + room {
            Some((to + clear - room).clamp(0.0, most))
        } else {
            None
        }
    }

    /// Whether cell `i` is the first or the last of its line.
    fn at_an_end(&self, cells: &[Cell], i: usize) -> bool {
        let x = |k: usize| self.places[k].x;
        let mut line = (0..cells.len()).filter(|&k| cells[k].cell.line == cells[i].cell.line);
        line.clone().all(|k| x(i) <= x(k)) || line.all(|k| x(i) >= x(k))
    }
}

/// Where the cells are drawn.
struct On<'u> {
    ui: &'u mut Ui,
    id: UiId,
    content: Rect,
    /// The box they are in.
    clip: Rect,
    /// They don't fit in it.
    over: bool,
    /// Where each line starts from the top of it, and where the last ends.
    tops: &'u [f32],
    /// The one the keys are at.
    active: Option<usize>,
    /// The one whose sequence is open.
    opened: Option<usize>,
}

impl On<'_> {
    /// The cells are one Tab stop: each takes clicks, not the focus.
    fn pressable(&self, rect: Rect, i: usize) -> Response {
        let r = (self.ui).interact(rect.intersect(self.clip), self.id.with(i), Sense::CLICK);
        if self.active == Some(i) {
            self.ui.ctx().accesskit_node_builder(self.id, |n| {
                n.set_active_descendant(r.id.accesskit_id());
            });
        }
        r
    }

    fn ring(&self, painter: &egui::Painter, rect: Rect, i: usize, ink: Color32) {
        if self.active == Some(i) {
            let ring = rect.intersect(self.clip).shrink(3.0);
            painter.rect_stroke(ring, 0.0, Stroke::new(2.0, ink), StrokeKind::Inside);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(line: usize, at: Range<i64>, needs: &[f32]) -> Need {
        let needs = needs.to_vec();
        Need { line, at, needs }
    }

    fn widths(places: &[Place]) -> Vec<f32> {
        places.iter().map(|p| p.width).collect()
    }

    #[test]
    fn cells_are_as_wide_as_their_time() {
        let cells = [cell(0, 0..10, &[20.0]), cell(0, 10..40, &[20.0])];
        assert_eq!(widths(&lay(&cells, &(0..40), 400.0)), [100.0, 300.0]);
    }

    #[test]
    fn a_short_cell_has_the_room_of_what_it_says_and_the_others_share_the_rest() {
        let cells = [
            cell(0, 0..1, &[80.0]),
            cell(0, 1..41, &[20.0]),
            cell(0, 41..101, &[20.0]),
        ];
        assert_eq!(widths(&lay(&cells, &(0..101), 580.0)), [80.0, 200.0, 300.0]);
    }

    #[test]
    fn a_pause_between_cells_keeps_its_time() {
        let cells = [cell(0, 0..10, &[20.0]), cell(0, 30..40, &[20.0])];
        let places = lay(&cells, &(0..40), 400.0);
        assert_eq!((places[0].width, places[1].x), (100.0, 300.0));
    }

    #[test]
    fn where_the_fullest_words_dont_fit_every_cell_says_a_shorter_one() {
        let cells = [
            cell(0, 0..10, &[150.0, 60.0]),
            cell(0, 10..20, &[150.0, 60.0]),
        ];
        let texts = |room| {
            let places = lay(&cells, &(0..20), room);
            places.iter().map(|p| p.text).collect::<Vec<_>>()
        };
        assert_eq!(texts(320.0), [0, 0]);
        assert_eq!(texts(200.0), [1, 1]);
    }

    #[test]
    fn cells_too_many_for_the_room_keep_what_they_say() {
        let cells: Vec<Need> = (0..10).map(|k| cell(0, k..k + 1, &[50.0])).collect();
        let places = lay(&cells, &(0..10), 200.0);
        assert!(places.iter().all(|p| p.width == 50.0));
        assert_eq!(places[9].x, 450.0);
    }

    #[test]
    fn what_comes_back_stands_under_the_time_it_came_at() {
        let cells = [
            cell(0, 0..20, &[20.0]),
            cell(0, 20..40, &[20.0]),
            cell(1, 20..40, &[20.0]),
        ];
        let places = lay(&cells, &(0..40), 400.0);
        assert_eq!((places[2].x, places[2].width), (200.0, 200.0));
    }

    #[test]
    fn a_narrow_cell_of_a_second_line_at_the_end_reaches_to_the_left() {
        let cells = [cell(0, 0..40, &[20.0]), cell(1, 39..40, &[60.0])];
        let places = lay(&cells, &(0..40), 400.0);
        assert_eq!((places[1].x, places[1].width), (340.0, 60.0));
    }

    #[test]
    fn cells_of_no_time_share_alike() {
        let cells = [cell(0, 5..5, &[20.0]), cell(0, 5..5, &[20.0])];
        assert_eq!(widths(&lay(&cells, &(5..5), 300.0)), [150.0, 150.0]);
    }
}
