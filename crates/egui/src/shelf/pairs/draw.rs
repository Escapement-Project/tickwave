//! The list as it is drawn: the question as a sentence, how the times spread, the three that say
//! most of them, the edges in no pair, and the rows.

use egui::text::LayoutJob;
use egui::{
    Align, Button, Label, Layout, Popup, Rect, Response, RichText, Role, TextFormat, Ui,
    WidgetInfo, pos2, vec2,
};
use escapement_tickwave_present::pairs::{arrow, edges};
use escapement_tickwave_present::stretch::Stretch;
use escapement_tickwave_view::pairs::{EdgeKind, Pair, PairEnd, Pairs as Counted};
use escapement_tickwave_view::readouts::format_count;

use super::go::{By, Does};
use super::rows::{Alone, Order, Side, most, tally};
use super::spread::{self, Asked, TALL, WIDE};
use super::{Pairs, Source, on_axis};
use crate::controls::menu_item;
use crate::modal::button_height;
use crate::palette::Palette;
use crate::pick::{self, Choice, Pick};
use crate::shelf::act::Act;
use crate::shelf::icons::{self, Mark};
use crate::shelf::list::{Boxed, Columns, ROW, TRACED, View};
use crate::shelf::rows::Rows;
use crate::shelf::trace::Traces;
use crate::shelf::{BOTH, Did, Export, LIST, List, SIDE, Scene, foot, placed, within};

/// The room over and under the sentence.
const PAD: f32 = 4.0;
/// How tall a chip is, and the line it stands in.
const CHIP: f32 = 24.0;
const LINE: f32 = 28.0;
/// The line of what the figures beside the traces are.
const FIGURED: f32 = 18.0;
/// How wide the bar is that says how much of the recording is read.
const BAR: f32 = 100.0;
const KINDS: [EdgeKind; 3] = [EdgeKind::Rise, EdgeKind::Fall, EdgeKind::Edge];
const ORDERS: [(Order, &str); 3] = [
    (Order::Time, "In order of time"),
    (Order::Longest, "Longest first"),
    (Order::Shortest, "Shortest first"),
];
/// How many seconds a reading takes that says how far it is.
const SLOW: f64 = 0.3;
const BOTH_WIRES: &str = "both wires";
/// The name a file of them is offered under.
const FILE: &str = "pairs.tsv";

/// The most room that what stands over the rows has taken, so that nothing after it moves as the
/// figures come.
#[derive(Clone, Copy, Default)]
pub(super) struct Room {
    figure: f32,
    tally: f32,
    chips: f32,
    meter: bool,
}

/// What a frame of the list is drawn from.
pub(in crate::shelf) struct On<'t> {
    pub scene: &'t Scene<'t>,
    pub from: &'t Source<'t>,
    /// How wide the shelf is, of which a card may take a part.
    pub wide: f32,
}

impl Pairs {
    /// Draws them in `at`, or where something else has its place, lists them all the same for a
    /// step to go through, which goes the way `step` says. How tall all of it is.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        at: Option<Rect>,
        on: &On<'_>,
        (view, step): (&mut View, Option<bool>),
        did: &mut Did,
    ) -> f32 {
        let scene = on.scene;
        self.list(on.from, scene.length);
        self.settle(scene);
        let mut needs = 0.0;
        if let Some(at) = at {
            let ui = &mut within(ui, at, "list");
            view.waits(ui);
            let line = self.head(ui, on, did);
            needs = ui.cursor().top() - at.top();
            needs += self.rows(Some((ui, line)), on, (view, step), did);
        } else {
            self.rows(None, on, (view, step), did);
            self.traces.iter_mut().for_each(Traces::let_go);
        }
        did.acts
            .extend(self.going.follow(&on.from.shown.target, view));
        // One waits at a time: another ask would take its place.
        let [first, second] = &mut self.traces;
        if !first.ask(on.from.viewer) {
            second.ask(on.from.viewer);
        }
        needs + 2.0
    }

    /// What the small traces are of, and how long a stretch each shows.
    fn settle(&mut self, scene: &Scene<'_>) {
        let pairs = self.now.as_ref().and_then(|now| now.pairs.as_ref());
        if let Some(pairs) = pairs.filter(|p| p.count > 0 && self.stretch.is_none()) {
            let long = pairs.median.or(pairs.shortest.first().map(|p| p.ticks));
            let long = long.map(|ticks| on_axis(pairs.unit, ticks));
            self.stretch = Some(Stretch::of([long], scene.length));
        }
        let ends = self.ends.map(|ends| ends.map(|end| end.channel));
        let [a, b] = match (self.wire, ends) {
            (Some(one), _) => [Some(one), None],
            (None, Some([a, b])) if a != b => [Some(a), Some(b)],
            (None, ends) => [ends.map(|[a, _]| a), None],
        };
        for (traces, channel) in self.traces.iter_mut().zip([a, b]) {
            traces.begin(channel, (None, self.stretch), scene);
        }
    }

    /// How many of the traces are drawn.
    fn traced(&self) -> usize {
        1 + usize::from(self.traces[1].of().is_some())
    }

    /// Draws the rows in what `ui` has left, where it draws any, and in the line over them what the
    /// figures beside their traces are. How tall they are.
    fn rows(
        &mut self,
        ui: Option<(&mut Ui, Rect)>,
        on: &On<'_>,
        (view, step): (&mut View, Option<bool>),
        did: &mut Did,
    ) -> f32 {
        let scene = on.scene;
        let empty = self.empty();
        let traced = self.traced();
        let Some(listing) = self.listing.take() else {
            return ROW;
        };
        let rows = Rows::Pairs(&listing);
        let columns = match &ui {
            Some((ui, _)) => {
                let wide = ui.available_width();
                Columns::of_pairs(ui, wide, scene, (&self.traces[..traced], &listing))
            }
            None => Columns::default(),
        };
        let boxed = Boxed {
            name: "pairs",
            rows: &rows,
            columns,
            kinds: false,
            on: self.selected.map(|one| one.key()),
            more: false,
            long: None,
        };
        if let Some(next) = step {
            boxed.step(view, scene, (next, false), did);
        }
        let mut needs = 2.0 * ROW;
        if let Some((ui, line)) = ui {
            columns.heads(ui, scene.p, line);
            let traces = &mut self.traces[..traced];
            needs = needs.max(boxed.show(ui, view, scene, traces, did));
            if let Some(says) = empty.filter(|_| listing.rows.is_empty()) {
                ui.add_space(PAD);
                ui.horizontal(|ui| {
                    ui.add_space(SIDE);
                    ui.label(RichText::new(says).color(scene.p.ink_2));
                });
            }
        }
        self.listing = Some(listing);
        needs
    }

    /// What it says in place of rows.
    fn empty(&self) -> Option<String> {
        let now = self.now.as_ref()?;
        Some(match (&self.limit, self.alone) {
            (Some(limit), Some(Alone::Past(side))) => {
                format!("None {} {}.", side.word(), limit.says)
            }
            _ if now.pairs.as_ref().is_none_or(|p| !p.done) => "None so far.".to_owned(),
            _ => "No pairs of these edges.".to_owned(),
        })
    }

    /// What stands over the rows, and where the line is that is left for them right over them.
    fn head(&mut self, ui: &mut Ui, on: &On<'_>, did: &mut Did) -> Rect {
        // As it is with a card beside it, so that a row pressed stays where it was pressed.
        let wide = ui.available_width();
        let wide = match on.wide >= BOTH {
            true => wide.min(on.wide * LIST),
            false => wide,
        } - 2.0 * SIDE;
        self.sentence(ui, (on, wide), did);
        self.spreads(ui, (on, wide), did);
        self.chips(ui, (on, wide), did);
        self.meter(ui, on.scene.p);
        let tall = if ui.available_width() >= TRACED {
            FIGURED
        } else {
            0.0
        };
        let (_, line) = ui.allocate_space(vec2(ui.available_width(), tall));
        let hair = egui::Stroke::new(1.0, on.scene.p.hair);
        (ui.painter()).hline(line.x_range(), line.bottom() - 0.5, hair);
        // Clear of the edge that the rows have with the focus.
        ui.add_space(PAD);
        line
    }

    /// The question, and what there is to do with the list at its right: in two lines where all of
    /// it has no room in one of `wide`, whichever wires and edges it names.
    fn sentence(&mut self, ui: &mut Ui, (on, wide): (&On<'_>, f32), did: &mut Did) {
        let Some(ends) = self.ends else { return };
        let (p, scene) = (on.scene.p, on.scene);
        let tall = button_height(ui);
        ui.add_space(PAD);
        let room = ui.available_rect_before_wrap().shrink2(vec2(SIDE, 0.0));
        let gap = ui.spacing().item_spacing.x;
        let marks = 3.0 + f32::from(u8::from(scene.exports));
        let marks = marks * (tall + gap);
        let wires = on.from.wires();
        let names: Vec<String> = (wires.iter())
            .map(|&c| scene.channel(c).to_owned())
            .collect();
        let (names, kinds) = (pick::width(ui, &names), KINDS.map(|kind| kinded(ui, kind)));
        let words = ["From", "to the next"];
        let [first, second] = words.map(|words| {
            let words = (ui.painter()).layout_no_wrap(words.into(), p.labels.clone(), p.ink_2);
            words.size().x + pick::width(ui, &kinds) + 4.0 * gap
        });
        let one = first + second + 2.0 * names + marks <= wide;
        // Each no wider than its line has room for.
        let from = (words[0], &wires[..], names.min(wide - marks - first));
        let next = (words[1], &wires[..], names.min(wide - second));
        let row = room.with_max_y(room.top() + tall);
        let mut to = ends;
        let left = |at: Rect, salt| {
            let layout = Layout::left_to_right(Align::Center);
            move |ui: &Ui| placed(ui, at, salt).layout(layout)
        };
        let at = row.with_max_x(row.right() - marks);
        let lay = left(at, "the first edge")(ui);
        ui.scope_builder(lay, |ui| {
            self.end(ui, on, (0, from), &mut to);
            if one {
                self.end(ui, on, (1, next), &mut to);
            }
        });
        if !one {
            let from = pos2(row.left(), row.bottom() + PAD);
            let at = Rect::from_min_size(from, vec2(row.right() - from.x, tall));
            let lay = left(at, "the second edge")(ui);
            ui.scope_builder(lay, |ui| self.end(ui, on, (1, next), &mut to));
        }
        let at = row.with_min_x(row.right() - marks + gap);
        let layout = Layout::left_to_right(Align::Center);
        let lay = placed(ui, at, "what to do with it").layout(layout);
        self.ends(&mut ui.new_child(lay), on, did);
        ui.add_space(PAD);
        if to != ends {
            self.changes(to);
            ui.ctx().request_repaint();
        }
    }

    /// The wire of end `k` and which of its edges, after `words`: one of `wires`, which holds the
    /// width beside them, so that what comes after it stays.
    fn end(
        &self,
        ui: &mut Ui,
        on: &On<'_>,
        (k, (words, wires, wide)): (usize, (&str, &[usize], f32)),
        to: &mut [PairEnd; 2],
    ) {
        let (p, scene) = (on.scene.p, on.scene);
        ui.label(RichText::new(words).color(p.ink_2));
        let names: Vec<Choice<'_>> = wires.iter().map(|&c| scene.choice(c)).collect();
        let name = ["From wire", "To wire"][k];
        let now = scene.named(to[k].channel);
        let id = ui.scope_id().with(("wire", k));
        let at = wires.iter().position(|&c| c == to[k].channel);
        let choose = Pick::new(id, now.shown, "Wire", &names);
        let choose = choose.width(wide).most(wide).current(at);
        let (button, taken) = pick::pick(ui, p, &choose);
        icons::named(&button, &format!("{name}: {}", now.whole));
        if let Some(n) = taken {
            to[k].channel = wires[n];
        }
        let kinds = KINDS.map(|kind| kinded(ui, kind));
        let choices: Vec<Choice<'_>> = kinds.iter().map(|k| Choice::new(k)).collect();
        let now = KINDS
            .iter()
            .position(|kind| *kind == to[k].kind)
            .unwrap_or(0);
        let id = ui.scope_id().with(("edge", k));
        // It holds its place whichever it says.
        let choose = Pick::new(id, &*kinds[now], "Edges", &choices)
            .width(pick::width(ui, &kinds))
            .current(now);
        let (button, taken) = pick::pick(ui, p, &choose);
        let name = ["From which of its edges", "To which of its edges"][k];
        icons::named(&button, &format!("{name}: {}", edges(KINDS[now], 2)));
        if let Some(n) = taken {
            to[k].kind = KINDS[n];
        }
    }

    /// What there is to do with the list.
    fn ends(&mut self, ui: &mut Ui, on: &On<'_>, did: &mut Did) {
        let (p, scene) = (on.scene.p, on.scene);
        let now = ORDERS.iter().find(|(order, _)| *order == self.order);
        let says = now.map_or("", |(_, says)| says);
        let button = icons::pressed(ui, p, Mark::Order, says, self.order != Order::Time);
        icons::named(&button, &format!("Order: {says}"));
        Popup::menu(&button).show(|ui| {
            for (order, says) in ORDERS {
                if menu_item(ui, true, Button::selectable(order == self.order, says)) {
                    self.order = order;
                    did.acts.push(Act::Again);
                }
            }
        });
        let listing = self.listing.as_ref().filter(|l| !l.rows.is_empty());
        ui.add_enabled_ui(listing.is_some(), |ui| {
            let written = || listing.map(|l| l.text(scene));
            if icons::button(ui, p, Mark::Copy, "Copy what it shows").clicked()
                && let Some(text) = written()
            {
                ui.ctx().copy_text(text);
            }
            if scene.exports
                && icons::button(ui, p, Mark::Save, "Save what it shows…").clicked()
                && let Some(text) = written()
            {
                let filename = FILE.to_owned();
                did.acts.push(Act::Export(Export { filename, text }));
            }
        });
        if icons::button(ui, p, Mark::Shut, "Shut the list").clicked() {
            did.acts.push(Act::Toggle(List::Pairs));
        }
    }

    fn spreads(&mut self, ui: &mut Ui, (on, wide): (&On<'_>, f32), did: &mut Did) {
        let from = ui.cursor().min + vec2(SIDE, 2.0);
        let at = Rect::from_min_size(from, vec2(wide.min(WIDE).round(), TALL));
        let lay = placed(ui, at, "spread");
        // What it holds stands where the scale has it, and leaves the cursor there.
        let child = &mut ui.new_child(lay);
        ui.advance_cursor_after_rect(at.expand2(vec2(0.0, 2.0)));
        let Some(pairs) = self.now.as_ref().and_then(|r| r.pairs.as_ref()) else {
            return;
        };
        let of = spread::Of {
            p: on.scene.p,
            pairs,
            timebase: on.scene.timebase,
            stamp: self.stamp,
            limit: self.limit.as_ref(),
            side: self.side,
            alone: self.alone.and_then(|alone| match alone {
                Alone::Past(side) => Some(side),
                _ => None,
            }),
            selected: self.selected.and_then(|one| match one {
                super::One::Pair(pair) => Some(pair.ticks),
                super::One::Edge { .. } => None,
            }),
        };
        match self.spread.show(child, at, &of) {
            Some(Asked::Bar(bar)) => {
                let by = By::Bar(bar.start, bar.end);
                did.acts.push(Act::Pairs(Does::By(by)));
            }
            Some(Asked::Limit(to, dragged)) => {
                self.limits(to, dragged);
                ui.ctx().request_repaint();
            }
            Some(Asked::Side(side)) => {
                self.side = side;
                self.narrow(Alone::Past(side), did);
            }
            None => {}
        }
    }

    /// Lists only what `alone` says, or all again.
    fn narrow(&mut self, alone: Alone, did: &mut Did) {
        self.alone = (self.alone != Some(alone)).then_some(alone);
        did.acts.push(Act::Again);
    }

    /// The three figures, how many pairs there are and what the small traces are of; and on a line
    /// of their own the edges in no pair. They hold the room they once took.
    fn chips(&mut self, ui: &mut Ui, (on, wide): (&On<'_>, f32), did: &mut Did) {
        let from = ui.cursor().min;
        let room = Rect::from_min_size(from + vec2(SIDE, 3.0), vec2(wide, f32::INFINITY));
        let r = ui.scope_builder(placed(ui, room, "chips"), |ui| {
            ui.set_max_width(wide);
            ui.horizontal_wrapped(|ui| {
                let spacing = ui.spacing_mut();
                spacing.item_spacing = vec2(6.0, 5.0);
                (spacing.interact_size.y, spacing.button_padding.y) = (CHIP, 2.0);
                let first = ui.cursor().top();
                self.figures(ui, on, did);
                self.tally(ui, on.scene.p);
                self.traces_of(ui, on);
                self.apart(ui, on, (first, did));
            });
        });
        self.room.chips = self.room.chips.max(r.response.rect.height() + 6.0);
        let took = Rect::from_min_size(from, vec2(wide, self.room.chips));
        ui.advance_cursor_after_rect(took);
    }

    /// The shortest, the median and the longest, each a press away.
    fn figures(&mut self, ui: &mut Ui, on: &On<'_>, did: &mut Did) {
        let (p, timebase) = (on.scene.p, on.scene.timebase);
        let pairs = self.now.as_ref().and_then(|r| r.pairs.as_ref());
        let says = |ticks: Option<i64>| match (pairs, ticks) {
            (Some(pairs), Some(ticks)) => pairs.unit.format(ticks, timebase),
            _ => "–".to_owned(),
        };
        let first = |pairs: Option<&Vec<Pair>>| Some(pairs?.first()?.ticks);
        let three = [
            (By::Shortest, "shortest", first(pairs.map(|p| &p.shortest))),
            (By::Median, "median", pairs.and_then(|p| p.median)),
            (By::Longest, "longest", first(pairs.map(|p| &p.longest))),
        ]
        .map(|(by, name, ticks)| (by, name, says(ticks), ticks.is_some()));
        for (_, _, figure, _) in &three {
            let figure = (ui.painter()).layout_no_wrap(figure.clone(), p.figures.clone(), p.ink);
            self.room.figure = self.room.figure.max(figure.size().x.ceil());
        }
        for (by, name, figure, can) in &three {
            let on = self.going.is_at(*by);
            let least = self.room.figure;
            let r = ui.add_enabled_ui(*can, |ui| chip(ui, p, ([name, figure], 1), on, least));
            if r.inner.clicked() {
                did.acts.push(Act::Pairs(Does::By(*by)));
            }
        }
    }

    /// How many pairs there are, or how many of them are listed: of the rows as they stand, not as
    /// the reader has just asked for them.
    fn tally(&mut self, ui: &mut Ui, p: &Palette) {
        let Some((.., order, alone, _)) = self.listed else {
            return;
        };
        let (_, _, all) = self.held;
        let read = self.now.as_ref().and_then(|now| now.pairs.as_ref());
        let done = read.is_some_and(|p| p.done);
        let laid = |of, how| {
            let says = tally(of, how);
            let mut job = LayoutJob::default();
            let quiet = TextFormat::simple(p.labels.clone(), p.ink_2);
            job.append(says.0, 0.0, quiet.clone());
            job.append(&says.1, 0.0, TextFormat::simple(p.figures.clone(), p.ink));
            job.append(&says.2, 0.0, quiet);
            ui.painter().layout_job(job)
        };
        let galley = laid(self.held, (alone, order, done));
        // As wide as what it says in another order, or of those over a limit alone.
        let orders = ORDERS.map(|(order, _)| {
            let held = most(order).min(all as usize);
            laid((held, all, all), (None, order, true))
        });
        let past = Some(Alone::Past(Side::default()));
        let past = laid((0, all, all), (past, order, true));
        for galley in orders.iter().chain([&past, &galley]) {
            self.room.tally = self.room.tally.max(galley.size().x.ceil());
        }
        let size = vec2(self.room.tally + 8.0, CHIP);
        let left = Layout::left_to_right(Align::Center);
        ui.allocate_ui_with_layout(size, left, |ui| {
            ui.set_min_size(size);
            ui.add_space(4.0);
            ui.add(Label::new(galley).extend());
        });
    }

    /// The edges in no pair, and the pairs there would be with both edges of a wire.
    fn apart(&mut self, ui: &mut Ui, on: &On<'_>, (first, did): (f32, &mut Did)) {
        let Some(now) = &self.now else { return };
        let Some(pairs) = &now.pairs else { return };
        let p = on.scene.p;
        let (chips, wider) = (self.aparts(on, (now.ask.ends, pairs)), pairs.wider.as_ref());
        let wider = wider.map(|w| w.end);
        // Beside what the first line had no room for, or on a line of their own.
        if !chips.is_empty() && ui.cursor().top() < first + CHIP {
            ui.end_row();
        }
        let mut pressed = None;
        for (alone, n, [says, whole]) in &chips {
            let on = match alone {
                Some(_) => self.alone == *alone,
                None => self.widened.is_some() && wider.is_none(),
            };
            let mut chip = chip(ui, p, ([n, says], 0), on, 0.0);
            if says != whole {
                icons::named(&chip, &format!("{n} {whole}"));
                chip = chip.on_hover_text(whole);
            }
            if chip.clicked() {
                pressed = Some(*alone);
            }
        }
        match pressed {
            Some(Some(alone)) => self.narrow(alone, did),
            Some(None) => self.widen(wider),
            None => return,
        }
        ui.ctx().request_repaint();
    }

    /// What each of those chips lists, or None for the wider question; how many, and of what, with
    /// the wire's name as shown and whole.
    fn aparts(
        &self,
        on: &On<'_>,
        (ends, pairs): ([PairEnd; 2], &Counted),
    ) -> Vec<(Option<Alone>, String, [String; 2])> {
        let scene = on.scene;
        let says = |end: usize, says: &dyn Fn(&str) -> String| {
            let name = scene.named(ends[end].channel);
            [says(name.shown), says(name.whole)]
        };
        let mut chips = Vec::new();
        for (k, left) in pairs.alone.iter().enumerate() {
            // Of one wire each edge between two pairs is of both.
            if left.count > 0 && ends[0].channel != ends[1].channel {
                let kind = edges(ends[k].kind, left.count);
                let says = says(k, &|name| format!("{name} {kind} in no pair"));
                chips.push((Some(Alone::End(k)), format_count(left.count as i64), says));
            }
        }
        if pairs.unsure.count > 0 {
            let n = pairs.unsure.count;
            let edges = edges(EdgeKind::Edge, n);
            let says = format!("{edges} whose partner may not be recorded");
            let n = format_count(n as i64);
            chips.push((Some(Alone::Unsure), n, [says.clone(), says]));
        }
        let cut = (self.limit.as_ref()).map(|l| pairs.unit.limit(&l.time, scene.timebase));
        let (n, says) = if let Some(wider) = &pairs.wider {
            let shortest = pairs.unit.format(wider.shortest.ticks, scene.timebase);
            let under = match (&self.limit, cut.and_then(|cut| pairs.wider_past(cut))) {
                (Some(limit), Some(past)) => {
                    format!(", {} under {}", format_count(past.under as i64), limit.says)
                }
                _ => String::new(),
            };
            let past = format!("the shortest {shortest}{under}");
            let says = says(wider.end, &|name| {
                format!("with both edges of {name}, {past}")
            });
            (wider.count, says)
        } else if let Some((end, _)) = self.widened {
            let says = says(end, &|name| format!("with both edges of {name}"));
            (pairs.count, says)
        } else {
            return chips;
        };
        chips.push((None, format_count(n as i64), says));
        chips
    }

    /// Has the pairs be of both edges of `end`'s wire, or with none, of the kind it was before.
    fn widen(&mut self, end: Option<usize>) {
        let Some(mut ends) = self.ends else { return };
        match (end, self.widened.take()) {
            (Some(end), _) => {
                let was = std::mem::replace(&mut ends[end].kind, EdgeKind::Edge);
                self.changes(ends);
                self.widened = Some((end, was));
            }
            (None, Some((end, was))) => {
                ends[end].kind = was;
                self.changes(ends);
            }
            (None, None) => {}
        }
    }

    /// How much of the recording is read, with what stops it, once that takes a while: from then on
    /// it has a line of its own, so that the rows stay when it is done. Where it failed, why.
    fn meter(&mut self, ui: &mut Ui, p: &Palette) {
        let reading = self.reading();
        let time = ui.input(|i| i.time);
        let slow = self.now.as_ref().is_some_and(|now| time - now.since > SLOW);
        let failed = self.failed().map(str::to_owned);
        self.room.meter |= reading.is_some() && slow || failed.is_some();
        if self.room.meter {
            line(ui, LINE, "meter", |ui| {
                if let Some(why) = failed {
                    let why = RichText::new(why).color(p.fault_ink);
                    ui.add(Label::new(why).truncate());
                    return;
                }
                let Some(share) = reading else { return };
                let (_, at) = ui.allocate_space(vec2(BAR, 6.0));
                foot::growing(ui.painter(), at, share, p, p.ink);
                let says = RichText::new(format!("{:.0} %", (share * 100.0).floor()));
                let says = says.font(p.figures.clone()).color(p.ink_2);
                ui.allocate_ui(vec2(40.0, CHIP), |ui| {
                    ui.set_min_width(40.0);
                    ui.add(Label::new(says).extend());
                });
                let words = ["Read on", "Stop"];
                let wide = words.map(|w| crate::modal::button_width(ui, w));
                let button = Button::new(words[usize::from(!self.stopped)]);
                let size = vec2(wide[0].max(wide[1]), 0.0);
                if ui.add(button.min_size(size)).clicked() {
                    self.stopped = !self.stopped;
                    ui.ctx().request_repaint();
                }
            });
        }
    }

    /// The channel of the small traces, which the reader chooses: both wires' first, or the one
    /// they are of.
    fn traces_of(&mut self, ui: &mut Ui, on: &On<'_>) {
        let (p, scene) = (on.scene.p, on.scene);
        let Some([a, b]) = self.ends else { return };
        let channels = &scene.facts.channels;
        let one = (a.channel == b.channel).then_some(a.channel);
        let other = |c: &usize| channels[*c].unavailable.is_none() && Some(*c) != one;
        let others: Vec<usize> = (0..channels.len()).filter(other).collect();
        let mut choices = vec![one.map_or(Choice::new(BOTH_WIRES), |c| scene.choice(c))];
        choices.extend(others.iter().map(|&c| scene.choice(c)));
        let now = (self.wire.or(one)).map(|c| scene.named(c));
        let now = now.map_or([BOTH_WIRES; 2], |now| [now.shown, now.whole]);
        let id = ui.scope_id().with("trace");
        // After both wires' own.
        let at = (self.wire).map_or(Some(0), |c| Some(1 + others.iter().position(|&o| o == c)?));
        let choose = Pick::new(id, now[0], "Channel", &choices).current(at);
        let (button, taken) = pick::pick(ui, p, &choose);
        icons::named(&button, &format!("Channel: {}", now[1]));
        button.on_hover_text("The channel of the small traces");
        if let Some(k) = taken {
            self.wire = k.checked_sub(1).map(|k| others[k]);
        }
    }
}

/// The edges of `kind`, as the sentence says them: with their arrow where the font draws it.
fn kinded(ui: &Ui, kind: EdgeKind) -> String {
    let (words, sign) = (edges(kind, 2), arrow(kind));
    let font = crate::modal::words_font(ui);
    match ui.fonts_mut(|f| f.has_glyphs(&font, sign)) {
        true => format!("{sign} {words}"),
        false => words.to_owned(),
    }
}

/// A line of what `ui` has left, `tall`, between the list's sides; where it is.
fn line(ui: &mut Ui, tall: f32, salt: &str, add: impl FnOnce(&mut Ui)) -> Rect {
    let (_, row) = ui.allocate_space(vec2(ui.available_width(), tall));
    let at = row.shrink2(vec2(SIDE, 0.0));
    let layout = Layout::left_to_right(Align::Center);
    ui.scope_builder(placed(ui, at, salt).layout(layout), add);
    row
}

/// A chip that says both of `says`, `figure` the place of the one that is a figure: inked where it
/// is `on`, and no narrower than with a figure as wide as `room`.
fn chip(
    ui: &mut Ui,
    p: &Palette,
    (says, figure): ([&str; 2], usize),
    on: bool,
    room: f32,
) -> Response {
    let ground = ui.visuals().panel_fill;
    let mut job = LayoutJob::default();
    let mut least = 2.0 * ui.spacing().button_padding.x + 6.0;
    for (k, words) in says.into_iter().enumerate() {
        let (font, ink) = match k == figure {
            true => (&p.figures, p.ink),
            false => (&p.labels, p.ink_2),
        };
        let ink = if on { ground } else { ink };
        let galley = (ui.painter()).layout_no_wrap(words.to_owned(), font.clone(), ink);
        least += galley.size().x.max(if k == figure { room } else { 0.0 });
        let gap = 6.0 * k as f32;
        job.append(words, gap, TextFormat::simple(font.clone(), ink));
    }
    let mut button = Button::selectable(on, job)
        .corner_radius(12.0)
        .frame_when_inactive(true)
        .min_size(vec2(least, CHIP));
    if on {
        button = button.fill(p.ink);
    }
    let r = ui.add(button);
    r.widget_info(|| WidgetInfo::selected(Role::Button, ui.is_enabled(), on, says.join(" ")));
    r
}
