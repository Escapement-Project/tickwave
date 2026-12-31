//! An open list: its head, what narrows it, and its rows under them. The head has the mark and the
//! name, what a decoder's list is of, `all | this window`, a decoder's settings, copy and what shuts
//! it. Under it are the groups the rows come in, how many show, and what the small traces are of.

use std::ops::Range;

use egui::{
    Align, Button, CornerRadius, Key, Label, Layout, Rect, Response, RichText, Role, ScrollArea,
    Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};
use escapement_tickwave_decode::{KindId, grouped};
use escapement_tickwave_present::decoding::{Common, Group};
use escapement_tickwave_present::text_file;
use escapement_tickwave_view::readouts::format_marks;
use escapement_tickwave_view::scale::Rounded;
use escapement_tickwave_words::{Marked, in_english, of, tr, tr_mark, tr_n};

use super::act::Act;
use super::figured::{Figures, Of};
use super::icons::{self, Mark};
use super::list::{self, Beside, Boxed, Columns, ROW, View};
use super::rows::{Key as RowKey, Rows};
use super::source::{self, Body, kind};
use super::trace::{self, Traces};
use super::whole::{To, Whole, buttons, puts};
use super::{
    BOTH, Did, Export, Finding, List, Marks, MarksOf, Narrow, Over, SIDE, Scene, ShelfState,
    Stands, Writes, foot, placed, text, within,
};
use crate::controls::{end, joined, menu_item, signed, signed_width};
use crate::keyboard::keyboard_last;
use crate::keys::{self, KEYS, Press};
use crate::modal::button_height;
use crate::palette::{Palette, in_line};
use crate::pick::{self, Choice, Pick};

/// The room over and under the head's controls.
const PAD: f32 = 4.0;
/// How tall the line under them is.
const UNDER: f32 = 32.0;
/// How wide the find's field is at most, and the bar that says how far a list has come.
const FIELD: f32 = 420.0;
const BAR: f32 = 120.0;
/// The least width at which the head's controls stand in one row.
const ROOMY: f32 = 600.0;

/// How tall a chip is, its corners at its ends, and how wide the mark at its end is.
const CHIP: f32 = 24.0;
const LEFT: CornerRadius = CornerRadius {
    nw: 12,
    sw: 12,
    ne: 0,
    se: 0,
};
const RIGHT: CornerRadius = CornerRadius {
    nw: 0,
    sw: 0,
    ne: 12,
    se: 12,
};
const MARKED: f32 = 27.0;

/// What the find takes, as its field and its tip say.
/// In how many columns of the recording the counts say whether a long list has a row.
const COUNTED: i64 = 1 << 10;
const FIND_HINT: Marked = tr_mark!("Find anything, or a time: 260.3 ms");
const FIND_TAKES: Marked = tr_mark!(
    "Words of an item, a note or a channel. Values side by side, such as \
     0x1A 0x20. \"Text\" in quotes is its bytes. A time with its unit."
);

/// Draws the list `open` in `at` where it `draws`, and goes to the row `step` says, after the
/// selected one or before it. How tall what it holds is.
pub(super) fn list(
    ui: &mut Ui,
    (at, draws): (Rect, bool),
    state: &mut ShelfState,
    scene: &Scene<'_>,
    (open, step): (&List, Option<bool>),
    did: &mut Did,
) -> f32 {
    let mut view = std::mem::take(&mut state.view);
    state.away = view.reel.away();
    state.writes_whole(ui.ctx(), scene);
    let mut traces = std::mem::take(&mut state.traces);
    let mut figures = std::mem::take(&mut state.figures);
    let mut find = std::mem::take(&mut state.find);
    let focus = std::mem::take(&mut find.focus);
    // The find's Enter goes into its list; N and P go on from what is selected.
    let step =
        (step.map(|next| (next, false))).or_else(|| Some((asked(ui, &mut find, &mut view)?, true)));
    let body = source::body(state, &find, scene, (open, true));
    let marks = marks(state, &find, scene, open, &body);
    let lane = analysis(open, scene);
    let channel = state.channel.or_else(|| trace::first(scene, lane));
    traces.begin(channel, (body.rows.as_ref(), body.stretch), scene);
    figures.begin(channel, scene.facts);
    let head = Head {
        state,
        scene,
        open,
        lane,
        body: &body,
        kinds: kinds(state, scene, open, lane),
    };
    let on = selected(state, scene);
    let named = (head.kinds && at.width() >= BOTH).then(|| names(scene, lane));
    let boxed = body.rows.as_ref().map(|rows| Boxed {
        name: head.name(),
        rows,
        columns: Columns::of(ui, at.width(), scene, &traces, named.as_deref()),
        kinds: head.kinds,
        on,
        more: body.done.is_some(),
        long: body.long.clone(),
    });
    let step = step.or_else(|| Some((view.waiting(on)?, false)));
    if let (Some(step), Some(boxed)) = (step, &boxed) {
        boxed.step(&mut view, scene, step, did);
    }
    let place = (boxed.as_ref()).map(|b| b.place(&mut view, scene));
    let mut needs = 0.0;
    let mut typed = find.typed.clone();
    let mut focused = find.focused;
    if draws {
        let ui = &mut within(ui, at, "list");
        view.waits(ui);
        head.controls(ui, (&mut typed, &mut focused, focus), &figures, did);
        let beside = (&mut traces, &mut figures);
        needs = head.rows(ui, boxed.as_ref(), &mut view, beside, did);
    }
    if *open == List::Find {
        // At once as tall as it gets, or its field would move as the first rows come.
        needs = f32::MAX;
    }
    if typed != find.typed {
        find.cited = None;
        // Looked for in this frame yet, which else says what became of the words before.
        ui.ctx().request_discard("another find was typed");
    }
    (find.typed, find.focused) = (typed, focused);
    (state.view, state.traces, state.find) = (view, traces, find);
    state.figures = figures;
    (state.listed, state.left) = place.unwrap_or_default();
    state.marks = marks.unwrap_or_else(|| std::mem::take(&mut state.marks));
    needs
}

/// What it says in place of rows.
fn in_place(ui: &mut Ui, scene: &Scene<'_>, says: &str) {
    ui.add_space(PAD);
    ui.horizontal(|ui| {
        ui.add_space(SIDE);
        ui.label(RichText::new(says).color(scene.p.ink_2));
    });
}

/// The place of the analysis whose list is `open`.
fn analysis(open: &List, scene: &Scene<'_>) -> Option<usize> {
    match open {
        List::Decoder(id) => scene.lane(id),
        _ => None,
    }
}

/// The row of what is selected.
fn selected(state: &ShelfState, scene: &Scene<'_>) -> Option<RowKey> {
    match state.stands {
        Some(Stands::Note) => scene.notes.chosen.map(RowKey::Note),
        _ => (scene.chosen.selected).map(|(k, id)| RowKey::Item(k, id)),
    }
}

/// Whether the rows of the list `open` say what kind each is.
fn kinds(state: &ShelfState, scene: &Scene<'_>, open: &List, lane: Option<usize>) -> bool {
    match open {
        List::Find => true,
        List::Errors => scene.analyses.len() > 1,
        List::Notes | List::Cursors | List::Pairs => false,
        List::Decoder(id) => {
            let all = lane.map_or(0, |k| scene.analyses[k].schema.kinds.len());
            let hidden = state.narrow.get(id).map_or(0, |n| n.hidden.len());
            all.saturating_sub(hidden) > 1
        }
    }
}

/// What the rows of a list say they are, of analysis `lane` or of all there is.
fn names<'s>(scene: &'s Scene<'_>, lane: Option<usize>) -> Vec<&'s str> {
    match lane {
        Some(k) => (scene.analyses[k].schema.kinds.iter())
            .map(|k| &*k.name)
            .collect(),
        None => (scene.analyses.iter().map(|a| a.name))
            .chain(["note", "channel", "time"])
            .collect(),
    }
}

/// The find's keys but Escape, while its field has the focus: Enter gives the row to go to, the
/// next or the one before, and ↓ gives the list the focus.
fn asked(ui: &Ui, find: &mut Finding, view: &mut View) -> Option<bool> {
    if !find.focused {
        return None;
    }
    if KEYS.take(ui.ctx(), keys::FIND, Key::ArrowDown) {
        ui.memory_mut(|m| m.stop_text_input());
        (view.focus, find.focused) = (true, false);
    }
    [
        (Press::Shift(Key::Enter), false),
        (Press::Key(Key::Enter), true),
    ]
    .into_iter()
    .find_map(|(press, next)| KEYS.take(ui.ctx(), keys::FIND, press).then_some(next))
}

/// Where the rows of the list `open` start on the axis, whatever span the reader keeps it to, where
/// that is another list than the marks there are.
fn marks(
    state: &ShelfState,
    find: &Finding,
    scene: &Scene<'_>,
    open: &List,
    body: &Body<'_>,
) -> Option<Marks> {
    let narrow = match open {
        List::Decoder(id) => state.narrow.get(id),
        _ => None,
    };
    let of = MarksOf {
        list: open.clone(),
        narrow: narrow.map(|n| (n.lines, n.hidden.clone(), n.marked)),
        group: source::group(state, scene).cloned(),
        expected: scene.r.map_or_else(Vec::new, |r| r.expected().to_vec()),
        sought: find.sought.clone().filter(|_| *open == List::Find),
        notes: scene.notes.generation,
        of: body.of,
        read: body.rows.is_some(),
    };
    if state.marks.of.as_ref() == Some(&of) {
        return None;
    }
    let all = match state.over {
        Over::All => None,
        _ => Some(source::body(state, find, scene, (open, false))),
    };
    let rows = all.as_ref().unwrap_or(body).rows.as_ref();
    let counted = || {
        let (r, lane) = scene.r.zip(analysis(open, scene))?;
        // Else what there is of it is its rows.
        let more = r.chain_items(lane) > r.list_at_most();
        let rows = narrow?.rows(lane, scene.analyses[lane].schema);
        more.then(|| r.rows_marked(&rows, COUNTED))
    };
    let mut at = (counted())
        .or_else(|| rows.map(|rows| rows.starts(0..rows.len(), scene)))
        .unwrap_or_default();
    // No strip is wide enough to tell more of them apart.
    let per = (scene.length / 8192).max(1);
    at.dedup_by_key(|t| *t / per);
    Some(Marks { of: Some(of), at })
}

/// The head of an open list.
struct Head<'s> {
    state: &'s ShelfState,
    scene: &'s Scene<'s>,
    open: &'s List,
    /// The place of the analysis it is of.
    lane: Option<usize>,
    body: &'s Body<'s>,
    kinds: bool,
}

impl Head<'_> {
    fn name(&self) -> &str {
        match self.open {
            List::Find => tr!("found"),
            List::Errors => tr!("errors"),
            List::Notes => tr!("notes"),
            List::Cursors => tr!("A to B"),
            List::Pairs => tr!("pairs"),
            List::Decoder(_) => self.lane.map_or("", |k| self.scene.analyses[k].name),
        }
    }

    fn mark(&self) -> Mark {
        match self.open {
            List::Find => Mark::Find,
            List::Errors => Mark::Error,
            List::Notes => Mark::Note,
            List::Cursors => Mark::Ruler,
            List::Pairs => Mark::Stopwatch,
            List::Decoder(_) if self.narrow().is_some_and(|n| n.lines.is_some()) => Mark::Text,
            List::Decoder(_) => Mark::Decoder,
        }
    }

    fn narrow(&self) -> Option<&Narrow> {
        match self.open {
            List::Decoder(id) => self.state.narrow.get(id),
            _ => None,
        }
    }

    fn controls(
        &self,
        ui: &mut Ui,
        field: (&mut String, &mut bool, bool),
        figures: &Figures,
        did: &mut Did,
    ) {
        let tall = button_height(ui);
        ui.add_space(PAD);
        let room = ui.available_rect_before_wrap().shrink2(vec2(SIDE, 0.0));
        if room.width() < ROOMY && *self.open != List::Find {
            let row = UiBuilder::new().max_rect(room);
            ui.scope_builder(row, |ui| {
                ui.horizontal_wrapped(|ui| {
                    self.what(ui, field, did);
                    self.ends(ui, false, figures, did);
                });
            });
        } else {
            let row = room.with_max_y(room.top() + tall);
            let left = UiBuilder::new()
                .max_rect(row)
                .layout(Layout::right_to_left(Align::Center));
            ui.scope_builder(left, |ui| {
                self.ends(ui, true, figures, did);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    self.what(ui, field, did);
                });
            });
        }
        ui.add_space(PAD);
    }

    /// What the list is of, from the left.
    fn what(
        &self,
        ui: &mut Ui,
        (typed, focused, focus): (&mut String, &mut bool, bool),
        did: &mut Did,
    ) {
        let p = self.scene.p;
        let (_, at) = ui.allocate_space(vec2(icons::ROOM, button_height(ui)));
        let fault = *self.open == List::Errors && self.body.of > 0;
        let ink = if fault { p.fault_ink } else { p.ink_2 };
        icons::draw(ui.painter(), self.mark(), at.center(), ink);
        if *self.open == List::Find {
            field(ui, typed, focused, focus);
            return;
        }
        ui.add(Label::new(RichText::new(self.name()).color(p.ink).strong()));
        if let (Some(narrow), Some(lane)) = (self.narrow(), self.lane) {
            self.narrowed(ui, narrow, lane, did);
            if narrow.lines.is_some() {
                let on =
                    Button::selectable(narrow.as_text, tr!("As text")).frame_when_inactive(true);
                if ui.add(on).clicked() {
                    did.acts.push(Act::Narrow(Narrow {
                        as_text: !narrow.as_text,
                        ..narrow.clone()
                    }));
                }
            }
        }
        if let (List::Notes, Some(may)) = (self.open, self.scene.notes.may_write) {
            let new = ui.add_enabled(may.is_ok(), Button::new(tr!("New…")));
            if new.clicked() {
                did.acts.push(Act::Write(Writes::New));
            }
            if let Err(why) = may {
                new.on_disabled_hover_text(why);
            }
        }
        if let (List::Notes, Some(more)) = (self.open, self.scene.notes.more) {
            let button = ui.add(Button::new(signed(ui, format!("{more} ▾"))));
            if button.clicked() {
                did.acts.push(Act::NotesMenu(list::below(&button)));
            }
        }
    }

    /// What there is to do with the list, laid out from the right where `from_right`.
    fn ends(&self, ui: &mut Ui, from_right: bool, figures: &Figures, did: &mut Did) {
        let p = self.scene.p;
        let shut = |ui: &mut Ui, did: &mut Did| {
            if icons::button(ui, p, Mark::Shut, tr!("Shut the list")).clicked() {
                did.acts.push(Act::Toggle(self.open.clone()));
            }
        };
        let rest = |ui: &mut Ui, did: &mut Did| {
            self.output(ui, figures, did);
            if let (List::Decoder(id), Some(_)) = (self.open, self.lane) {
                let set = ui.add(Button::new(tr!("Set up")));
                if set.clicked() {
                    did.acts.push(Act::SetUp(id.clone(), set));
                }
            }
        };
        if from_right {
            shut(ui, did);
            rest(ui, did);
            // Its two parts read from the left.
            let row = Layout::left_to_right(Align::Center);
            let wide = ui.available_width().min(self.over_wide(ui));
            ui.allocate_ui_with_layout(vec2(wide, button_height(ui)), row, |ui| {
                self.over(ui, did);
            });
        } else {
            self.over(ui, did);
            rest(ui, did);
            shut(ui, did);
        }
    }

    /// The spans besides the window that there are to keep the list to, each with its words.
    fn spans(&self) -> Vec<(Over, String)> {
        let s = self.scene;
        let mut spans = Vec::new();
        if s.cursors.is_some() {
            spans.push((Over::Cursors, tr!("from A to B").to_owned()));
        }
        if let Some((kind, span)) = &s.session {
            let over = Over::Item(kind.clone(), span.clone());
            spans.push((over, tr!("in the {kind}", kind)));
        }
        match &self.state.over {
            Over::Item(kind, span) if s.session.as_ref().is_none_or(|(_, at)| at != span) => {
                let over = Over::Item(kind.clone(), span.clone());
                spans.push((over, tr!("in the {kind}", kind)));
            }
            _ => {}
        }
        spans
    }

    fn over_wide(&self, ui: &Ui) -> f32 {
        let wide = |words: &str| signed_width(ui, words);
        let spans = self.spans();
        let on = spans.iter().find(|(over, _)| *over == self.state.over);
        let third = match on {
            Some((_, words)) => wide(&format!("{words} ▾")),
            None if spans.is_empty() => 0.0,
            None => wide("▾"),
        };
        wide(tr!("all")) + wide(tr!("this window")) + third + 4.0
    }

    /// `all | this window`, and where there are others to keep it to, a menu of them.
    fn over(&self, ui: &mut Ui, did: &mut Did) {
        let now = &self.state.over;
        let spans = self.spans();
        let corner = |ui: &Ui, first: bool, last: bool| match (first, last) {
            (true, _) => end(ui, true),
            (_, true) => end(ui, false),
            _ => egui::CornerRadius::ZERO,
        };
        joined(ui, |ui| {
            for (over, words) in [(Over::All, tr!("all")), (Over::Window, tr!("this window"))] {
                let (first, on) = (over == Over::All, over == *now);
                let last = !first && spans.is_empty();
                let button = Button::selectable(on, words)
                    .frame_when_inactive(true)
                    .corner_radius(corner(ui, first, last));
                if ui.add(button).clicked() {
                    let to = if on { Over::All } else { over };
                    did.acts.push(Act::Over(to));
                }
            }
            if spans.is_empty() {
                return;
            }
            let on = spans.iter().find(|(over, _)| over == now);
            let words = on.map_or("▾".to_owned(), |(_, words)| format!("{words} ▾"));
            let words = signed(ui, words);
            let button = Button::selectable(on.is_some(), words)
                .frame_when_inactive(true)
                .corner_radius(corner(ui, false, true));
            let menu = egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
                for (over, words) in &spans {
                    if menu_item(ui, true, Button::new(words)) {
                        did.acts.push(Act::Over(over.clone()));
                    }
                }
            });
            let named = on.map_or(tr!("Other spans").to_owned(), |(_, words)| {
                tr!("Other spans: {span}", span = words)
            });
            icons::named(&menu.0, &named);
        });
    }

    /// The name of a file of its rows.
    fn filename(&self) -> String {
        match (self.open, self.narrow().and_then(|n| n.lines), self.lane) {
            (_, Some(kind), Some(lane)) => {
                let an = &self.scene.analyses[lane];
                text_file(an.id, an.schema, kind) + ".txt"
            }
            (List::Decoder(id), ..) => format!("{id}.tsv"),
            _ => in_english(|| format!("{}.tsv", self.name())),
        }
    }

    /// Copies the rows, and where the host can, saves them: it reads what the list hasn't of them
    /// first, until pressed again.
    fn output(&self, ui: &mut Ui, figures: &Figures, did: &mut Did) {
        let order = match self.scene.exports {
            true => &[To::Save, To::Copy][..],
            false => &[To::Copy],
        };
        let whole = self.state.whole.as_ref().map(|w| w.to);
        let now = whole.or(figures.writes().map(|(to, _)| to));
        let some = self.body.long.is_some() || self.body.len() > 0;
        let pressed = ui.add_enabled_ui(some, |ui| buttons(ui, self.scene.p, order, now));
        let Some(to) = pressed.inner else { return };
        if now == Some(to) {
            did.acts.push(Act::WriteNoMore);
        } else if let Some((long, _)) = &self.body.long {
            let Some(narrow) = self.narrow() else { return };
            let of = (*long, narrow, self.kinds);
            let whole = Whole::new(to, of, (self.filename(), figures.on()), self.scene);
            did.acts.push(Act::Whole(Box::new(whole)));
        } else if let Some((file, spans)) = in_english(|| self.written(figures)) {
            puts(ui, (to, file), spans, did);
        }
    }

    /// The rows as text, to be a file, and where they lie, where each is to have its figure beside it.
    fn written(&self, figures: &Figures) -> Option<(Export, Option<Vec<Range<i64>>>)> {
        let rows = self.body.rows.as_ref()?;
        let filename = self.filename();
        if let (Some(_), Some(lane)) = (self.narrow().and_then(|n| n.lines), self.lane) {
            let text = text::written(rows, self.scene, lane);
            return Some((Export { filename, text }, None));
        }
        let text = list::text(rows, 0..rows.len(), self.scene, (self.kinds, true));
        let spans = figures.on().then(|| rows.spans(self.scene));
        Some((Export { filename, text }, spans))
    }

    /// The line over the rows, and those. How far down the list they need, of their number.
    fn rows(
        &self,
        ui: &mut Ui,
        boxed: Option<&Boxed<'_>>,
        view: &mut View,
        (traces, figures): (&mut Traces, &mut Figures),
        did: &mut Did,
    ) -> f32 {
        let (scene, body) = (self.scene, self.body);
        let text = self.narrow().filter(|n| n.as_text).and_then(|n| n.lines);
        let text = self.lane.filter(|_| text.is_some());
        let columns = boxed.filter(|_| text.is_none()).map(|b| b.columns);
        if columns.is_some_and(|c| c.trace.is_some()) {
            self.adds(figures);
        }
        self.under(ui, columns, (traces, figures), did);
        let from = ui.cursor().top() - ui.max_rect().top();
        let rows = match (boxed, text) {
            (Some(b), Some(lane)) => text::show(ui, b, lane, view, scene, did),
            (Some(b), None) => {
                let traces = std::slice::from_mut(traces);
                b.show(ui, view, scene, &mut Beside { traces, figures }, did)
            }
            _ => 0.0,
        };
        if let Some(says) = body.says.as_ref().filter(|_| body.shows() == 0) {
            in_place(ui, scene, says);
        }
        from + rows.max(body.coming as f32 * ROW).max(2.0 * ROW) + 2.0
    }

    /// Has the rows added up, once all of them are there.
    fn adds(&self, figures: &mut Figures) {
        let scene = self.scene;
        let Some(rows) = self.body.rows.as_ref().filter(|rows| rows.len() > 0) else {
            return;
        };
        if self.body.long.is_some() || figures.total(scene.facts).is_none() {
            return;
        }
        let of = || match (rows, self.narrow()) {
            (Rows::Items { lane, store, .. } | Rows::Lines { lane, store, .. }, Some(narrow)) => {
                Of::Items {
                    lane: *lane,
                    store: store.revision(),
                    map: scene.analyses[*lane].map,
                    narrow: narrow.clone(),
                    over: self.state.over.span(scene),
                    len: rows.len(),
                }
            }
            _ => Of::Spans(rows.spans(scene)),
        };
        figures.adds(self.body.done.is_none().then(of), || rows.spans(scene));
    }

    /// What a decoder's list is of: its lines where it reads as text, and its kinds, those of the
    /// row that stands for it first.
    fn narrowed(&self, ui: &mut Ui, narrow: &Narrow, lane: usize, did: &mut Did) {
        let an = &self.scene.analyses[lane];
        let schema = an.schema;
        let texts = source::texts(an);
        let count = schema.kinds.len();
        if count < 2 && texts.is_empty() {
            return;
        }
        let mut order: Vec<usize> = (0..count).collect();
        order.sort_by_key(|&k| schema.kinds[k].row != schema.lead);
        let mut choices: Vec<(String, bool, Pressed)> = (texts.iter())
            .map(|(k, name)| (name.clone(), narrow.lines == Some(*k), Pressed::Lines(*k)))
            .collect();
        let shows = |k: usize| narrow.lines.is_none() && !narrow.hidden.contains(&kind(k));
        choices.extend((order.iter()).map(|&k| {
            let name = schema.kinds[k].name.to_string();
            (name, shows(k), Pressed::Kind(kind(k)))
        }));
        let all = narrow.lines.is_none() && narrow.hidden.is_empty();
        choices.push((tr!("all kinds").to_owned(), all, Pressed::All));
        choices.push((
            tr!("marked only").to_owned(),
            narrow.marked,
            Pressed::Marked,
        ));
        let said = said(narrow, &choices, (0..count).filter(|&k| shows(k)).count());
        let listed: Vec<Choice<'_>> = (choices.iter())
            .map(|(name, on, _)| Choice::new(name).ticked(*on))
            .collect();
        let widest: Vec<String> = (choices.iter())
            .map(|(name, ..)| name.clone())
            .chain([tr_n!(
                count,
                "{shows} of {kinds} kinds",
                shows = count,
                kinds = count
            )])
            .collect();
        let choose = Pick::new(ui.scope_id().with("kinds"), &*said, tr!("Kinds"), &listed)
            .width(pick::width(ui, &widest))
            .multi(true);
        let (button, taken) = pick::pick(ui, self.scene.p, &choose);
        icons::named(&button, &tr!("Kinds: {kinds}", kinds = said));
        button.on_hover_text(tr!("What the list shows"));
        if let Some((_, _, pressed)) = taken.map(|k| &choices[k]) {
            did.acts.push(Act::Narrow(pressed.on(narrow, count)));
        }
    }

    /// The groups the rows come in, how many show and how far they have come; and over the traces,
    /// what those are of and what the figure beside each is, where a list has the `columns` for them.
    fn under(
        &self,
        ui: &mut Ui,
        columns: Option<Columns>,
        (traces, figures): (&Traces, &Figures),
        did: &mut Did,
    ) {
        let p = self.scene.p;
        let (_, row) = ui.allocate_space(vec2(ui.available_width(), UNDER));
        let hair = Stroke::new(1.0, p.hair);
        ui.painter().hline(row.x_range(), row.bottom() - 0.5, hair);
        let mut left = row.shrink2(vec2(SIDE, 2.0));
        if let Some(columns) = columns
            && let Some((from, to)) = columns.trace
        {
            let at = Rect::from_x_y_ranges(row.left() + from..=row.left() + to, left.y_range());
            traced(&mut row_in(ui, at, "traced"), self.scene, traces, did);
            let line = Rect::from_x_y_ranges(row.x_range(), left.y_range());
            let of = (self.scene, line);
            left.max.x = columns.heads(ui, of, (traces, figures), did) - SIDE;
        }
        let groups = !self.body.groups.is_empty();
        if groups {
            // At the right, the chips running on under none of it.
            let layout = Layout::right_to_left(Align::Center);
            let ui = &mut laid_in(ui, left, "counts", layout);
            self.counts(ui, (traces, figures), did);
            left.max.x = ui.min_rect().left().min(left.right()) - PAD;
        }
        let ui = &mut row_in(ui, left, "groups");
        let spacing = ui.spacing_mut();
        (spacing.interact_size.y, spacing.button_padding.y) = (CHIP, 2.0);
        if groups {
            // The way back is there however many groups come and however far they scroll.
            let all = (tr!("all"), self.body.of);
            self.chip(ui, all, (None, 12.0.into()), did);
        }
        ScrollArea::horizontal()
            .auto_shrink(false)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    self.groups(ui, did);
                    if !groups {
                        self.counts(ui, (traces, figures), did);
                    }
                });
            });
    }

    /// The button that narrows the list to the group `to`, or with None to none, with how many are of
    /// it.
    fn chip(
        &self,
        ui: &mut Ui,
        (words, count): (&str, usize),
        (to, corners): (Option<&Common>, CornerRadius),
        did: &mut Did,
    ) -> Response {
        let p = self.scene.p;
        let on = source::group(self.state, self.scene) == to;
        let mut job = egui::text::LayoutJob::default();
        let ink = if on { ui.visuals().panel_fill } else { p.ink };
        let quiet = if on { ink } else { p.ink_2 };
        let named = if to.is_some() { ink } else { quiet };
        job.append(words, 0.0, in_line(&p.labels, named));
        job.append(&grouped(count as u64), 6.0, in_line(&p.figures, quiet));
        let mut button = Button::selectable(on, job)
            .corner_radius(corners)
            .min_size(vec2(0.0, CHIP));
        if on {
            button = button.fill(p.ink);
        } else if to.is_some() {
            button = button.frame_when_inactive(true);
        }
        let response = ui.add(button);
        in_sight(ui, &response);
        if response.clicked() {
            // The one chosen pressed again goes back to all.
            let to = if on { None } else { to.cloned() };
            did.acts.push(Act::Group(to));
        }
        response
    }

    fn groups(&self, ui: &mut Ui, did: &mut Did) {
        let (last, from) = (ui.scope_id().with("chosen"), ui.min_rect().left());
        let chosen = source::group(self.state, self.scene);
        if chosen.is_none() {
            ui.data_mut(|d| d.remove_temp::<Option<(Common, f32)>>(last));
        }
        let chip = |ui: &mut Ui, says: &str, group: &Group, corners, did: &mut Did| -> f32 {
            let to = (Some(&group.of), corners);
            let response = self.chip(ui, (says, group.count), to, did);
            // Brought in as it's chosen elsewhere than here, and as others put it somewhere else.
            let is = Some((group.of.clone(), response.rect.left() - from));
            if chosen == Some(&group.of) && ui.data(|d| d.get_temp(last)) != Some(is.clone()) {
                response.scroll_to_me(None);
                ui.data_mut(|d| d.insert_temp(last, is));
            }
            response.rect.height()
        };
        for group in self.body.groups {
            let says = self.scene.common(&group.of);
            if *self.open != List::Errors {
                chip(ui, &says, group, 12.0.into(), did);
                continue;
            }
            // Its place among the others changes as it is pressed, and the focus goes with it.
            let id = ui.scope_id().with(format!("{:?}", group.of));
            ui.scope_builder(UiBuilder::new().scope_id(id), |ui| {
                joined(ui, |ui| {
                    let tall = match group.expected {
                        true => self.quiet(ui, &says, group.count),
                        false => chip(ui, &says, group, LEFT, did),
                    };
                    self.expects(ui, (&says, tall), group, did);
                });
            });
        }
    }

    /// The words of a group that the reader expects, and how tall they are: it has no rows to
    /// narrow the list to.
    fn quiet(&self, ui: &mut Ui, says: &str, count: usize) -> f32 {
        let p = self.scene.p;
        let mut job = egui::text::LayoutJob::default();
        job.append(says, 0.0, in_line(&p.labels, p.ink_2));
        job.append(&grouped(count as u64), 6.0, in_line(&p.figures, p.ink_2));
        let said = job.text.clone();
        let galley = ui.painter().layout_job(job);
        let pad = ui.spacing().button_padding;
        let size = galley.size() + 2.0 * pad;
        let (rect, r) = ui.allocate_exact_size(size.max(vec2(0.0, CHIP)), Sense::hover());
        let hair = Stroke::new(1.0, p.hair);
        (ui.painter()).rect_stroke(rect, LEFT, hair, StrokeKind::Inside);
        let at = pos2(rect.left() + pad.x, rect.center().y - galley.size().y / 2.0);
        ui.painter().galley(at, galley, p.ink_2);
        r.widget_info(|| WidgetInfo::labeled(Role::Label, true, &said));
        rect.height()
    }

    /// The mark at the end of a group of errors, which has the reader expect them, or no longer.
    fn expects(&self, ui: &mut Ui, (says, tall): (&str, f32), group: &Group, did: &mut Did) {
        let (p, on) = (self.scene.p, group.expected);
        let mut button = Button::selectable(on, ())
            .frame_when_inactive(true)
            .corner_radius(RIGHT)
            .min_size(vec2(MARKED, tall));
        if on {
            button = button.fill(p.ink);
        }
        let r = ui.add(button);
        let ink = match (on, r.hovered()) {
            (true, _) => ui.visuals().panel_fill,
            (_, true) => p.ink,
            _ => p.ink_2,
        };
        icons::sized(ui.painter(), (Mark::Expected, 14.0), r.rect.center(), ink);
        let name = tr!("Expect these: {what}", what = says);
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &name));
        in_sight(ui, &r);
        let tip = match on {
            true => {
                tr!(
                    "You expect these: {what}. Press to count them as errors again.",
                    what = says
                )
            }
            false => tr!(
                "Expect these: {what}. They are no errors then.",
                what = says
            ),
        };
        if r.on_hover_text(tip).clicked() {
            did.acts.push(Act::Expect(group.of.clone(), !on));
        }
    }

    /// How many show of how many there are and what they come to together, how far that has come, and
    /// why some may be missing.
    fn counts(&self, ui: &mut Ui, (traces, figures): (&Traces, &Figures), did: &mut Did) {
        let p = self.scene.p;
        if let Some(rows) = self
            .body
            .rows
            .as_ref()
            .filter(|_| self.narrow().is_some_and(|n| n.as_text))
            && let Some(counts) = text::counts(rows, &self.state.bytes)
        {
            text::legend(ui, self.scene, counts);
        }
        let (n, of) = (self.body.shows(), self.body.of);
        let long = self.body.long.as_ref().map(|(long, _)| *long);
        let bytes = long.is_some_and(|long| long.text);
        let figure = |n: usize| match bytes {
            true => tr_n!(n, "{n} bytes", n = grouped(n as u64)),
            false => grouped(n as u64),
        };
        let known = long.is_none_or(|long| long.text || long.apart);
        let chosen = source::group(self.state, self.scene);
        let chosen = (self.body.groups.iter()).find(|g| Some(&g.of) == chosen);
        // A group that shows whole says how many are of it, and what's there for all, of how many.
        let said = chosen.is_some_and(|g| g.count == n);
        let says = match self.body.rows.is_some() && known && !said {
            false => String::new(),
            true if n < of => tr!("{n} of {all}", n = figure(n), all = figure(of)),
            true if self.body.groups.is_empty() && of > 0 => figure(of),
            true => String::new(),
        };
        let quiet = |says: String| RichText::new(says).font(p.figures.clone()).color(p.ink_2);
        if let Some(sum) = figures.sum(self.scene) {
            let room = traces.widest_total(self.scene);
            summed(ui, p, &says, (sum, room));
        } else if !says.is_empty() {
            ui.add(Label::new(p.counted(&says, p.ink_2)).extend());
        }
        if let Some(share) = figures.part()
            && foot::meter(ui, p, (share, figures.stopped()))
        {
            did.acts.push(Act::Turn);
        }
        let whole = self.state.whole.as_ref().map(|w| w.share);
        let reads = whole.or(figures.writes().map(|(_, share)| share));
        if let Some(done) = self.body.done.or(reads) {
            let (_, at) = ui.allocate_space(vec2(BAR, 6.0));
            foot::growing(ui.painter(), at, done, p, p.ink);
            let says = quiet(format!("{:.0} %", (done * 100.0).floor()));
            ui.add(Label::new(says).extend());
        }
        if let Some(short) = &self.body.short {
            let (_, at) = ui.allocate_space(vec2(icons::ROOM, icons::ROOM));
            icons::draw(ui.painter(), Mark::Stop, at.center(), p.attention_ink);
            ui.add(Label::new(RichText::new(short).color(p.ink_2)).extend());
        }
    }
}

/// How many rows there are, in words, and what they come to together: that keeps `room` for the widest.
fn summed(
    ui: &mut Ui,
    p: &Palette,
    count: &str,
    ((sum, tip), room): ((String, String), Option<String>),
) {
    let count = (!count.is_empty()).then(|| p.counted(&format!("{count},"), p.ink_2));
    let count = count.map(|count| ui.painter().layout_job(count));
    let wide = |says: String| {
        let says = (ui.painter()).layout_no_wrap(says, p.figures.clone(), p.ink);
        says.size().x.ceil()
    };
    let gap = ui.spacing().item_spacing.x;
    let first = (count.as_ref()).map_or(0.0, |count| count.size().x.ceil() + gap);
    let size = vec2(first + room.map_or(0.0, wide), CHIP);
    // Its two parts read from the left.
    let row = Layout::left_to_right(Align::Center);
    ui.allocate_ui_with_layout(size, row, |ui| {
        ui.set_min_width(size.x);
        if let Some(count) = count {
            ui.add(Label::new(count).extend());
        }
        let sum = RichText::new(sum).font(p.figures.clone()).color(p.ink);
        ui.add(Label::new(sum).extend()).on_hover_text(tip);
    });
}

/// Keeps a chip that the keyboard is on in sight, also as it goes to another place.
fn in_sight(ui: &Ui, r: &Response) {
    let hidden = !ui.clip_rect().x_range().contains(r.rect.left())
        || !ui.clip_rect().x_range().contains(r.rect.right());
    if r.gained_focus() || r.has_focus() && keyboard_last(ui.ctx()) && hidden {
        r.scroll_to_me(None);
    }
}

/// What a choice of what a list is of does.
enum Pressed {
    Lines(KindId),
    Kind(KindId),
    All,
    Marked,
}

impl Pressed {
    /// How a list narrowed as `now` is narrowed once it is pressed, of a schema of `count` kinds.
    fn on(&self, now: &Narrow, count: usize) -> Narrow {
        let mut to = now.clone();
        let every = || (0..count).map(kind);
        match self {
            Self::Lines(k) => {
                (to.lines, to.marked) = (Some(*k), false);
            }
            Self::Kind(k) => {
                if to.lines.take().is_some() {
                    to.hidden = every().filter(|other| other != k).collect();
                } else if let Some(at) = to.hidden.iter().position(|h| h == k) {
                    to.hidden.remove(at);
                } else {
                    to.hidden.push(*k);
                }
                to.as_text = false;
            }
            Self::All => {
                (to.lines, to.as_text) = (None, false);
                to.hidden.clear();
            }
            Self::Marked => {
                (to.lines, to.as_text) = (None, false);
                to.marked = !to.marked;
            }
        }
        to.hidden.sort_unstable();
        to
    }
}

/// What the control says that a list is of: the one choice taken of `choices`, else how many kinds
/// of them it `shows`.
fn said(narrow: &Narrow, choices: &[(String, bool, Pressed)], shows: usize) -> String {
    let kinds = choices
        .iter()
        .filter(|(_, _, p)| matches!(p, Pressed::Kind(_)))
        .count();
    let one = (choices.iter()).find(|(_, on, p)| *on && !matches!(p, Pressed::Marked));
    let says = match one {
        _ if shows == kinds => tr!("all kinds").to_owned(),
        Some((name, ..)) if shows <= 1 => name.clone(),
        _ => tr_n!(kinds, "{shows} of {kinds} kinds", shows, kinds),
    };
    match narrow.marked {
        true => tr!("marked, {kinds}", kinds = says),
        false => says,
    }
}

/// What the small traces are of, a channel the reader chooses, and their scale.
fn traced(ui: &mut Ui, scene: &Scene<'_>, traces: &Traces, did: &mut Did) {
    let p = scene.p;
    let Some(now) = traces.of() else { return };
    let channels = &scene.facts.channels;
    let read: Vec<usize> = (0..channels.len())
        .filter(|&c| channels[c].unavailable.is_none())
        .collect();
    let choices: Vec<Choice<'_>> = read.iter().map(|&c| scene.choice(c)).collect();
    let id = ui.scope_id().with("trace");
    let choose = Pick::new(id, scene.channel(now), tr!("Channel"), &choices)
        .current(read.iter().position(|&c| c == now));
    let (button, taken) = pick::pick(ui, p, &choose);
    icons::named(
        &button,
        &tr!("Channel: {channel}", channel = scene.whole(now)),
    );
    button.on_hover_text(tr!("The channel of the small traces"));
    if let Some(k) = taken {
        did.acts.push(Act::Trace(read[k]));
    }
    if let Some(says) = traces.scale().and_then(|s| ranged(&channels[now].unit, s)) {
        let says = RichText::new(says).font(p.figures.clone()).color(p.ink_2);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(Label::new(says).truncate());
        });
    }
}

/// From the least to the greatest value of `scale`, as its channel's row marks them, their `unit`
/// once: "2.4–3.4 V".
fn ranged(unit: &str, scale: Rounded) -> Option<String> {
    let (hi, lo) = format_marks(scale.hi, scale.lo, scale.place, unit)?;
    let least = match lo.rsplit_once(char::is_whitespace) {
        Some((least, _)) => least,
        None => &lo,
    };
    Some(format!("{least}–{hi}"))
}

/// The find's field: Escape empties it, and with nothing in it is left for the plot.
fn field(ui: &mut Ui, typed: &mut String, focused: &mut bool, focus: bool) {
    let id = ui.scope_id().with("the find's field");
    if *focused && !typed.is_empty() && KEYS.take(ui.ctx(), keys::FIND, Key::Escape) {
        typed.clear();
        ui.memory_mut(|m| m.request_focus(id));
    }
    if focus {
        ui.memory_mut(|m| m.request_focus(id));
    }
    let edit = TextEdit::singleline(typed)
        .id(id)
        .hint_text(of(FIND_HINT))
        .desired_width(ui.available_width().min(FIELD))
        .return_key(None);
    let field: Response = ui.add(edit).on_hover_text(of(FIND_TAKES));
    (ui.ctx()).accesskit_node_builder(field.id, |n| {
        n.set_label(tr!("Find"));
        n.set_description(of(FIND_TAKES));
    });
    *focused = field.has_focus();
}

/// `ui`'s child at `at`, a row laid out from the left.
fn row_in(ui: &mut Ui, at: Rect, salt: &str) -> Ui {
    laid_in(ui, at, salt, Layout::left_to_right(Align::Center))
}

fn laid_in(ui: &mut Ui, at: Rect, salt: &str, layout: Layout) -> Ui {
    let mut ui = ui.new_child(placed(ui, at, salt).layout(layout));
    ui.shrink_clip_rect(Rect::from_min_max(at.min, pos2(at.right(), at.bottom())));
    ui
}
