//! Drawing the table: its head, with what is done with it, and its rows under theirs, the names
//! staying at the left where it is wider than its room.

use std::sync::Arc;

use egui::{
    Align, Align2, Color32, EventFilter, FontId, Galley, Id, Key, Label, Layout, Painter, Pos2,
    Rect, Response, RichText, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
    WidgetInfo, pos2, vec2,
};
use escapement_tickwave_present::levels::Level;
use escapement_tickwave_view::scale::rounded;
use escapement_tickwave_words::{of, tr};

use super::cells::{COLUMNS, Cell, Goes, Read, Unsaid, said};
use super::columns::{AFTER, ARROW, Fonts, PAD, width};
use super::go::Place;
use super::read::stretch;
use super::{AROUND, Got, Line, Look, On, Table, Wants, slopes};
use crate::cells::{cut, cut_name};
use crate::controls::region;
use crate::draw::small_height;
use crate::icons::{self, Mark};
use crate::keyboard::keyboard_last;
use crate::keys::{self, KEYS};
use crate::layout::Name;
use crate::modal::button_height;
use crate::palette::Palette;
use crate::shelf::act::Act;
use crate::shelf::trace::step;
use crate::shelf::{Did, List, SIDE, within};

/// How tall a row is, and what a line under its name adds.
pub(super) const ROW: f32 = 26.0;
const NOTE: f32 = 14.0;
/// How tall a figure to press is.
const PRESSED: f32 = 22.0;
/// The side of the slope that stands left of an analog channel's name.
const SLOPE: f32 = 10.0;
/// The room over and under the head's controls.
const OVER: f32 = 4.0;
/// The least width at which the head stands in one row.
const ROOMY: f32 = 400.0;

/// How it was last drawn.
#[derive(Default)]
pub(super) struct View {
    /// The room for the table, scroll bar apart.
    pub room: f32,
    offset: Vec2,
    height: f32,
    /// It takes the focus as it is next drawn.
    pub focus: bool,
    /// How wide the length of A to B has been: the rate after it stays where it is.
    length: f32,
}

impl View {
    pub fn opening() -> Self {
        Self {
            focus: true,
            ..Self::default()
        }
    }
}

pub(super) fn fonts(p: &Palette) -> Fonts {
    Fonts {
        names: p.labels.clone(),
        heads: p.labels.clone(),
        figures: p.figures.clone(),
    }
}

/// What the reader pressed in the table, by the row it is in.
pub(super) enum Pressed {
    Figure(usize, Goes),
    Turn,
    /// Opens the times of an analog channel's rises and falls, or shuts them.
    Open(usize),
    /// Set one of the two levels they are timed between.
    Level((usize, usize), Level),
}

impl Table {
    /// Draws it in `at`. How tall all of it is.
    pub(super) fn draw(&mut self, ui: &mut Ui, at: Rect, on: &On<'_>, did: &mut Did) -> f32 {
        let ui = &mut within(ui, at, "list");
        self.controls(ui, on, did);
        let from = ui.cursor().top() - at.top();
        let tall = self.tall();
        let focus = std::mem::take(&mut self.view.focus);
        let name = tr!("What each channel does");
        let pressed = region(ui, "the table", (Role::Region, name), |ui, id, focused| {
            if focused {
                let filter = EventFilter {
                    vertical_arrows: true,
                    horizontal_arrows: true,
                    ..EventFilter::default()
                };
                ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
            }
            let mut scroll = ScrollArea::both().auto_shrink(false).id_salt("rows");
            if let Some(to) = focused.then(|| self.scrolled(ui, tall)).flatten() {
                scroll = scroll.scroll_offset(to);
            }
            let out = scroll.show_viewport(ui, |ui, sight| self.rows(ui, sight, on));
            self.view.offset = out.state.clamped_offset();
            self.view.height = out.inner_rect.height();
            self.view.room = out.inner_rect.width();
            (focus, out.inner)
        });
        match pressed {
            Some(Pressed::Figure(k, goes)) => {
                let (channel, place) = (self.lines[k].channel, self.place(k, goes));
                self.going.press((channel, goes), place, on, did);
                ui.ctx().request_repaint();
            }
            Some(Pressed::Turn) => {
                (self.falls, self.stopped) = (!self.falls, false);
                self.going.let_go();
                self.stale();
                ui.ctx().request_repaint();
            }
            Some(Pressed::Open(k)) => {
                self.open(k);
                ui.ctx().request_repaint();
            }
            Some(Pressed::Level(which, level)) => {
                self.level(which, level);
                ui.ctx().request_repaint();
            }
            None => {}
        }
        from + tall + 2.0
    }

    /// Where figure `goes` of row `k` is, where that is of the cursors as they are.
    fn place(&self, k: usize, goes: Goes) -> Option<Place> {
        let (line, at) = (&self.lines[k], self.at?);
        match goes {
            Goes::Least | Goes::Greatest => {
                let got = line.totals.as_ref().filter(|got| got.of == at)?;
                let value = got.is.as_ref().ok()?.end(goes)?;
                Some(Place::First(stretch(at)?, value))
            }
            Goes::Shortest | Goes::Longest => {
                let of = self.wanted(line)?;
                let got = line.read.as_ref().filter(|got| got.of == of)?;
                let Read::Between(Some(between)) = &got.is else {
                    return None;
                };
                let place = match goes {
                    Goes::Shortest => &between.shortest,
                    _ => &between.longest,
                };
                place.clone().map(Place::At)
            }
            Goes::Swing { falls, which } => {
                let swings = line.swings(self.at)?.ok()?;
                let place = swings.ways[usize::from(falls)].place(which);
                place.map(Place::At)
            }
        }
    }

    /// Where the keys pressed this frame scroll a table `tall` points tall.
    fn scrolled(&self, ui: &Ui, tall: f32) -> Option<Vec2> {
        let (key, _) = KEYS.taken(ui.ctx(), keys::TABLE).first().copied()?;
        let page = (self.view.height - ROW).max(ROW);
        let by = match key {
            Key::ArrowDown => vec2(0.0, ROW),
            Key::ArrowUp => vec2(0.0, -ROW),
            Key::ArrowRight => vec2(3.0 * ROW, 0.0),
            Key::ArrowLeft => vec2(-3.0 * ROW, 0.0),
            Key::PageDown => vec2(0.0, page),
            Key::PageUp => vec2(0.0, -page),
            Key::Home => vec2(0.0, f32::NEG_INFINITY),
            _ => vec2(0.0, f32::INFINITY),
        };
        let most = vec2(
            self.columns.least() - self.view.room,
            tall - self.view.height,
        );
        Some((self.view.offset + by).clamp(Vec2::ZERO, most.max(Vec2::ZERO)))
    }

    /// The head: what the list is and how long A to B is, and what is done with it.
    fn controls(&mut self, ui: &mut Ui, on: &On<'_>, did: &mut Did) {
        let tall = button_height(ui);
        ui.add_space(OVER);
        let room = ui.available_rect_before_wrap().shrink2(vec2(SIDE, 0.0));
        if room.width() < ROOMY {
            ui.scope_builder(UiBuilder::new().max_rect(room), |ui| {
                ui.horizontal_wrapped(|ui| {
                    self.what(ui, on);
                    self.output(ui, on);
                    shut(ui, on, did);
                });
            });
        } else {
            let row = room.with_max_y(room.top() + tall);
            let row = UiBuilder::new().max_rect(row);
            let from_right = Layout::right_to_left(Align::Center);
            ui.scope_builder(row.layout(from_right), |ui| {
                shut(ui, on, did);
                self.output(ui, on);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| self.what(ui, on));
            });
        }
        ui.add_space(OVER);
    }

    fn what(&mut self, ui: &mut Ui, on: &On<'_>) {
        let p = on.scene.p;
        let (_, at) = ui.allocate_space(vec2(icons::ROOM, button_height(ui)));
        icons::draw(ui.painter(), Mark::Ruler, at.center(), p.ink_2);
        let name = if self.both() {
            tr!("A to B")
        } else {
            tr!("At A")
        };
        ui.add(Label::new(RichText::new(name).color(p.ink).strong()));
        let Some(ends) = self.ends(on) else { return };
        let (length, rate) = match (ends.length, ends.rate) {
            (Some(length), Some(rate)) => (length + ",", Some(rate)),
            (length, _) => (length.unwrap_or(ends.a), None),
        };
        let wide = width(ui.painter(), &length, &p.figures).ceil();
        self.view.length = self.view.length.max(wide);
        let says = |ui: &mut Ui, says: String| {
            let says = RichText::new(says).font(p.figures.clone()).color(p.ink_2);
            ui.add(Label::new(says).extend()).rect.width()
        };
        let short = self.view.length - says(ui, length);
        if let Some(rate) = rate {
            ui.add_space(short.max(0.0));
            says(ui, rate);
        }
        if self.stopped && ui.button(tr!("Read on")).clicked() {
            self.stopped = false;
            ui.ctx().request_repaint();
        }
    }

    /// Copies the table, and where the host can, saves it.
    fn output(&mut self, ui: &mut Ui, on: &On<'_>) {
        let p = on.scene.p;
        ui.add_enabled_ui(!self.lines.is_empty() && !self.stopped, |ui| {
            if on.scene.exports
                && icons::button(ui, p, Mark::Save, tr!("Save what it shows…")).clicked()
            {
                self.wants = Some(Wants::Save);
            }
            if icons::button(ui, p, Mark::Copy, tr!("Copy what it shows")).clicked() {
                self.wants = Some(Wants::Copy);
            }
        });
    }

    fn tall(&self) -> f32 {
        let heads = [false, true].map(|wire| self.lines.iter().any(|line| line.wire == wire));
        let heads = heads.into_iter().filter(|has| *has).count() as f32;
        heads * ROW
            + self
                .lines
                .iter()
                .map(|line| self.row_tall(line))
                .sum::<f32>()
    }

    /// Draws the rows, of which `sight` shows, from the top left of what they lie in. What was
    /// pressed.
    fn rows(&mut self, ui: &mut Ui, sight: Rect, on: &On<'_>) -> Option<Pressed> {
        let whole = vec2(self.columns.least().max(sight.width()), self.tall());
        let (_, all) = ui.allocate_space(whole);
        let p = on.scene.p;
        let names = all.left() + sight.left();
        let clip = ui.clip_rect();
        let rest = clip.with_min_x(names + self.columns.names - PAD);
        let paint = Paint {
            p,
            fonts: fonts(p),
            all,
            names: names..names + self.columns.names - AFTER,
            rest: ui.painter().with_clip_rect(rest),
        };
        let heads = self.heads(on);
        let mut pressed = None;
        let mut top = all.top();
        let mut before = None;
        for k in 0..self.lines.len() {
            let wire = self.lines[k].wire;
            if before.replace(wire) != Some(wire) {
                let row = Rect::from_x_y_ranges(all.x_range(), top..=top + ROW);
                if self.head(ui, &paint, row, &heads[usize::from(wire)]) {
                    pressed = Some(Pressed::Turn);
                }
                top += ROW;
            }
            let tall = self.row_tall(&self.lines[k]);
            let row = Rect::from_x_y_ranges(all.x_range(), top..=top + tall);
            top = row.bottom();
            pressed = self.row(ui, &paint, (row, k), on).or(pressed);
        }
        pressed
    }

    /// Draws a row of `heads`. Whether the reader pressed the one that turns the wires' periods.
    fn head(&self, ui: &Ui, paint: &Paint<'_>, row: Rect, heads: &[Unsaid]) -> bool {
        let (p, font) = (paint.p, &paint.fonts.heads);
        paint.line(ui, row);
        let mut turned = false;
        for (k, head) in heads.iter().enumerate() {
            let right = paint.all.left() + self.columns.start(k + 1) - AFTER;
            let at = pos2(right, row.center().y);
            let turns = matches!(head.english(), "rises" | "falls") && self.both();
            if !turns {
                let text = Align2::RIGHT_CENTER;
                (paint.rest).text(at, text, head.said(), font.clone(), p.ink_2);
                continue;
            }
            let wide = width(ui.painter(), head.said(), font) + ARROW + 4.0;
            let (says, press) = if self.falls {
                (
                    tr!("falls, the periods from fall to fall"),
                    tr!("Periods from fall to fall. Press to count them from rise to rise"),
                )
            } else {
                (
                    tr!("rises, the periods from rise to rise"),
                    tr!("Periods from rise to rise. Press to count them from fall to fall"),
                )
            };
            let r = paint.button(ui, (at, wide), "turn", false);
            let arrow = pos2(right - wide + ARROW / 2.0, row.center().y);
            let mark = if self.falls { Mark::Fall } else { Mark::Up };
            icons::sized(&paint.rest, (mark, ARROW), arrow, p.ink_2);
            (paint.rest).text(at, Align2::RIGHT_CENTER, head.said(), font.clone(), p.ink_2);
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, says));
            turned = r.clicked();
            r.on_hover_text(press);
        }
        turned
    }

    fn row_tall(&self, line: &Line) -> f32 {
        let under = if self.opened(line) { slopes::TALL } else { 0.0 };
        line.tall(self.both()) + under
    }

    /// Draws row `k` in `row`, with what is open under it. What was pressed in it.
    fn row(
        &mut self,
        ui: &mut Ui,
        paint: &Paint<'_>,
        (row, k): (Rect, usize),
        on: &On<'_>,
    ) -> Option<Pressed> {
        let line = &self.lines[k];
        let name = on.scene.named(line.channel);
        let y = row.top() + ROW / 2.0;
        let id = ui.unique_id().with(("row", line.channel));
        let whole = ui.interact(row, id, Sense::hover());
        whole.widget_info(|| {
            let of = (self.both(), self.falls);
            let says = said((name.whole, on.info(line)), (&line.cells, &line.note), of);
            WidgetInfo::labeled(Role::Row, true, says)
        });
        let mut pressed = None;
        let mut column = 0;
        for cell in &line.cells {
            let from = paint.all.left() + self.columns.start(column);
            column = (column + cell.wide).min(COLUMNS);
            let to = paint.all.left() + self.columns.start(column);
            let at = Rect::from_x_y_ranges(from + PAD - AFTER..=to - AFTER, y..=y);
            let id = (id, column);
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
        if !ui.is_rect_visible(row) {
            return pressed;
        }
        paint.line(ui, row);
        let own = row.with_max_y(row.top() + line.tall(self.both()));
        let opened = self.opened(line);
        let opens = (self.both() && line.timed).then_some(opened);
        if paint.name(ui, (own, id), (name, &line.note, opens)) {
            pressed = Some(Pressed::Open(k));
        }
        if opened {
            pressed = self.slopes(ui, paint, (own.bottom(), k), on).or(pressed);
        }
        if self.both() {
            let from = paint.all.left() + self.columns.start(COLUMNS) + PAD - AFTER;
            let rect = row.with_min_x(from).with_max_y(row.bottom() - 1.0);
            self.trace(ui, paint, (rect, k), on);
        }
        pressed
    }

    /// Draws the trace of row `k` in `rect`, over the wash of A to B.
    fn trace(&mut self, ui: &Ui, paint: &Paint<'_>, (rect, k): (Rect, usize), on: &On<'_>) {
        let pixels = rect.width() * ui.ctx().pixels_per_point();
        self.traced = pixels.round().max(1.0) as u32;
        let painter = paint
            .rest
            .with_clip_rect(paint.rest.clip_rect().intersect(rect));
        painter.rect_filled(rect, 0.0, paint.p.surface);
        let share = |part: f64| rect.left() + rect.width() * (part / (1.0 + 2.0 * AROUND)) as f32;
        let between = Rect::from_x_y_ranges(share(AROUND)..=share(1.0 + AROUND), rect.y_range());
        painter.rect_filled(between, 0.0, paint.p.wash);
        let (late, over) = (self.late, self.over());
        let line = &mut self.lines[k];
        let range = line.whole.and_then(|whole| whole.range);
        let info = &on.scene.facts.channels[line.channel];
        let scale = range.and_then(|range| rounded(range, step(info)));
        let ends = scale.map(|s| (s.lo, s.hi));
        let changed = Look::takes(&mut line.look, ui, rect, (ends, paint.p));
        let (Some(Got { of, is, .. }), Some(look)) = (&mut line.trace, &line.look) else {
            return;
        };
        if changed {
            is.drawn = None;
        }
        if !late || over.as_ref() == Some(&of.0) {
            painter.extend(is.shapes(ui, rect, look, on.scene.timebase));
        }
        if let (Some(Ok(levels)), Some(scale)) = (&line.levels, scale) {
            for level in levels {
                let y = small_height(rect, (scale.lo, scale.hi), level.value, paint.p);
                let across = [pos2(rect.left(), y), pos2(rect.right(), y)];
                let ink = Stroke::new(1.0, paint.p.ink_2);
                painter.extend(egui::Shape::dashed_line(&across, ink, 4.0, 3.0));
            }
        }
    }
}

impl Line {
    /// How tall it is, from A to B or at A alone. One that may come to say something under its name
    /// has the room for it, so that no row moves as it does.
    fn tall(&self, both: bool) -> f32 {
        let gaps = both && self.whole.is_some_and(|whole| whole.gaps);
        let notes = !self.note.is_empty() || gaps;
        ROW + if notes { NOTE } else { 0.0 }
    }
}

fn shut(ui: &mut Ui, on: &On<'_>, did: &mut Did) {
    if icons::button(ui, on.scene.p, Mark::Shut, tr!("Shut the list")).clicked() {
        did.acts.push(Act::Toggle(List::Cursors));
    }
}

/// What the rows are drawn with.
pub(super) struct Paint<'p> {
    pub p: &'p Palette,
    pub fonts: Fonts,
    /// Where the whole table lies.
    pub all: Rect,
    /// Where the names stand, in sight however far it is scrolled.
    names: std::ops::Range<f32>,
    /// Draws right of them.
    pub rest: Painter,
}

impl<'p> Paint<'p> {
    /// One that draws where the names stand too.
    pub fn over(&self, ui: &Ui) -> Paint<'p> {
        Paint {
            p: self.p,
            fonts: fonts(self.p),
            all: self.all,
            names: self.names.clone(),
            rest: ui.painter().clone(),
        }
    }

    fn line(&self, ui: &Ui, row: Rect) {
        let hair = Stroke::new(1.0, self.p.hair);
        (ui.painter()).hline(row.x_range(), row.bottom() - 0.5, hair);
    }

    /// `words` cut to `wide`, and whether that cut them.
    fn cut(&self, ui: &Ui, words: &str, (font, ink): (&FontId, Color32), at: Rect) -> bool {
        self.put(cut(ui.painter(), words, font, ink, at.width()), ink, at)
    }

    /// Words laid out, and whether they were cut, in the middle of `at`.
    fn put(&self, (galley, cut): (Arc<Galley>, bool), ink: Color32, at: Rect) -> bool {
        let from = at.left_center() - vec2(0.0, galley.size().y / 2.0);
        self.rest.galley(from, galley, ink);
        cut
    }

    /// The channel's name, and under it the `note` of what else there is to say of its row. Of one
    /// that `opens`, whether it was pressed: what is under it shows, or doesn't.
    fn name(
        &self,
        ui: &Ui,
        (row, id): (Rect, Id),
        (name, note, opens): (Name<'_>, &str, Option<bool>),
    ) -> bool {
        let ground = Rect::from_x_y_ranges(self.names.start..=self.names.end, row.y_range());
        let ground = ground.with_max_y(row.bottom() - 1.0);
        ui.painter()
            .rect_filled(ground, 0.0, ui.visuals().panel_fill);
        let names = self.over(ui);
        let y = row.top() + ROW / 2.0;
        let at = Rect::from_x_y_ranges(ground.left() + PAD..=ground.right(), y..=y);
        let pressed = opens.is_some_and(|on| names.opens(ui, (ground, y, id), (name, on)));
        let ink = self.p.ink;
        let said = cut_name(ui.painter(), name.shown, &self.fonts.names, ink, at.width());
        if names.put(said, ink, at) || name.is_short() {
            let at = Rect::from_center_size(at.center(), vec2(at.width(), ROW));
            (ui.interact(at, id.with("name"), Sense::hover())).on_hover_text(name.whole);
        }
        if !note.is_empty() {
            let at = pos2(at.left(), row.bottom() - 3.0);
            let painter = ui.painter();
            painter.text(at, Align2::LEFT_BOTTOM, note, self.p.small(), self.p.ink_2);
        }
        pressed
    }

    /// What stands left of the `name` in `ground`, and answers a press on either: a slope, for the
    /// times of the channel's rises and falls. Whether it was pressed.
    fn opens(
        &self,
        ui: &Ui,
        (ground, y, id): (Rect, f32, Id),
        (name, on): (Name<'_>, bool),
    ) -> bool {
        let wide = width(ui.painter(), name.shown, &self.fonts.names).min(ground.width() - PAD);
        let from = ground.left() + 1.0;
        let rect = Rect::from_x_y_ranges(from..=ground.left() + PAD + wide + AFTER, y..=y);
        let rect = rect.expand2(vec2(0.0, PRESSED / 2.0));
        let r = self.press(ui, rect, id.with("opens"), on);
        let ink = if on || r.hovered() {
            self.p.ink
        } else {
            self.p.ink_2
        };
        icons::sized(
            &self.rest,
            (Mark::Slope, SLOPE),
            pos2(ground.left() + PAD / 2.0 - 0.5, y),
            ink,
        );
        let says = tr!("Rise and fall times of {name}", name = name.whole);
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &says));
        let pressed = r.clicked();
        r.on_hover_text(match on {
            true => tr!("Shut the rise and fall times").to_owned(),
            false => says,
        });
        pressed
    }

    /// A figure at the right of `at`, or words that stand in the place of some.
    pub fn cell(&self, ui: &Ui, (at, id): (Rect, (Id, usize)), cell: &Cell) {
        if !ui.is_rect_visible(at) {
            return;
        }
        let mut title = cell.title.as_deref();
        if cell.wide > 1 {
            let style = (&self.fonts.names, self.p.ink_2);
            if self.cut(ui, cell.says.said(), style, at) {
                title = title.or(Some(cell.says.said()));
            }
        } else {
            let font = self.fonts.figures.clone();
            let text = Align2::RIGHT_CENTER;
            (self.rest).text(at.right_center(), text, cell.says.said(), font, self.p.ink);
        }
        if let Some(title) = title {
            let at = Rect::from_center_size(at.center(), vec2(at.width(), PRESSED));
            let at = at.intersect(self.rest.clip_rect());
            (ui.interact(at, id.0.with(id.1), Sense::hover())).on_hover_text(title);
        }
    }

    /// What answers a press on what stands `wide` to the left of `at`.
    pub fn button(
        &self,
        ui: &Ui,
        (at, wide): (Pos2, f32),
        id: impl std::hash::Hash + std::fmt::Debug,
        on: bool,
    ) -> Response {
        let size = vec2(wide + 2.0 * AFTER, PRESSED);
        let rect = Rect::from_center_size(at - vec2(wide / 2.0, 0.0), size);
        self.press(ui, rect, ui.unique_id().with(id), on)
    }

    /// What answers a press in `rect`.
    fn press(&self, ui: &Ui, rect: Rect, id: Id, on: bool) -> Response {
        let r = ui.interact(rect.intersect(self.rest.clip_rect()), id, Sense::click());
        if r.hovered() || on {
            self.rest.rect_filled(rect, 4.0, self.p.wash);
        }
        if r.gained_focus() {
            ui.scroll_to_rect(rect, None);
        }
        if r.has_focus() && keyboard_last(ui.ctx()) {
            let ring = Stroke::new(2.0, self.p.ink);
            (self.rest).rect_stroke(rect, 4.0, ring, StrokeKind::Inside);
        }
        r
    }

    /// A figure that a press goes to, or where it is `on`, back from. Whether it was pressed.
    pub fn figure(
        &self,
        ui: &Ui,
        (at, id): (Rect, (Id, usize)),
        (cell, goes, on): (&Cell, Goes, bool),
    ) -> bool {
        let wide = width(ui.painter(), cell.says.said(), &self.fonts.figures);
        let r = self.button(ui, (at.right_center(), wide), id, on);
        let font = self.fonts.figures.clone();
        let text = Align2::RIGHT_CENTER;
        let says = (self.rest).text(at.right_center(), text, cell.says.said(), font, self.p.ink);
        let under = if on { self.p.ink } else { self.p.rule };
        let y = says.bottom() - 1.0;
        (self.rest).hline(says.x_range(), y, Stroke::new(1.0, under));
        let what = goes.what();
        r.widget_info(|| {
            let says = tr!(
                "{figure}, the {what}",
                figure = cell.says.said(),
                what = of(what)
            );
            WidgetInfo::selected(Role::Button, true, on, says)
        });
        let pressed = r.clicked();
        r.on_hover_text(match on {
            true => tr!("Go back to where you were"),
            false => goes.shows(),
        });
        pressed
    }
}
