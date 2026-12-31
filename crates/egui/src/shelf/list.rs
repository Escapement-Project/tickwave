//! The one list, whatever its rows are: a row for each, its small trace beside it, and its keys.

use std::ops::Range;

use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align, Align2, Color32, Id, Key, Label, Layout, Painter, Pos2, Rect, Response, RichText, Role,
    ScrollArea, Sense, Stroke, Ui, WidgetInfo, pos2, vec2,
};
use escapement_tickwave_decode::Span;
use escapement_tickwave_present::figures::{Figure, STARTS};
use escapement_tickwave_view::readouts::format_interval;
use escapement_tickwave_words::tr;

use super::act::Act;
use super::figured::{Figures, words};
use super::icons;
use super::long::{self, Goal, Long, Part, Reel, Rolled, Units};
use super::pairs::Listing;
use super::rows::{Key as RowKey, Rows, Written};
use super::trace::{self, STEP, Traces, WIDE, WIDEST};
use super::{Did, SIDE, Scene, placed};
use crate::controls::region;
use crate::keys::{self, KEYS, Press};
use crate::pick::{self, Choice, Pick};

/// How tall a row is.
pub(super) const ROW: f32 = 27.0;
/// The room between two columns, and between a mark and what follows it.
const GAP: f32 = 12.0;
const AFTER: f32 = 7.0;
/// The least width a list has small traces at, and how wide its words get before a trace is wider
/// than it has to be.
pub(super) const TRACED: f32 = 460.0;
const WORDS: f32 = 360.0;

/// How a list was last drawn.
#[derive(Clone, Default)]
pub(super) struct View {
    /// Its scroll's offset and its view's height.
    pub offset: f32,
    pub height: f32,
    /// The selected row, and its place.
    scrolled: Option<(RowKey, usize)>,
    /// The active row, which its keys move; none until they do.
    active: Option<RowKey>,
    /// It is to stand at the time the plot shows, once it has rows.
    pub places: bool,
    /// At this row instead.
    at: Option<RowKey>,
    /// It takes the focus as its rows are next drawn.
    pub focus: bool,
    /// The selected item as it last had a row here, and where that started on the axis.
    pub listed: Option<(RowKey, i64)>,
    /// What had the focus as it was first drawn, its rows maybe not there yet.
    waited: Option<Option<Id>>,
    /// How it scrolls where it is too long to have all its rows.
    pub reel: Reel,
    /// The step from this row that waits there for the next one, or the one before.
    steps: Option<(RowKey, bool)>,
    /// Its last row there is to be the active one, or its first.
    ends: Option<bool>,
    /// The place of this row among those of such a list, and how many there were.
    placed: Option<(RowKey, (usize, usize))>,
    /// It is to scroll here.
    pub back: Option<f32>,
}

impl View {
    /// A list just opened, which takes the focus where `focus`.
    pub fn opening(focus: bool) -> Self {
        Self {
            places: true,
            focus,
            ..Self::default()
        }
    }

    /// Its rows may come long after it opened: it leaves the focus to what the reader gave it to
    /// meanwhile.
    pub fn waits(&mut self, ui: &Ui) {
        let now = ui.memory(|m| m.focused());
        self.focus &= *self.waited.get_or_insert(now) == now;
    }

    /// The step that waits for the row beside `on`, once that is selected still.
    pub fn waiting(&mut self, on: Option<RowKey>) -> Option<bool> {
        let (key, next) = self.steps.take()?;
        (on == Some(key)).then_some(next)
    }

    /// Its rows are others than it had: it stands at the time the plot shows again.
    pub fn again(&mut self) {
        self.places = true;
    }

    /// It stands at the row of `key`, once it has rows.
    pub fn opens_at(&mut self, key: RowKey) {
        (self.places, self.at, self.active) = (true, Some(key), Some(key));
    }

    /// The notes it goes by, by their places: the selected row's and the active one's.
    pub fn notes(&self) -> [Option<usize>; 2] {
        [self.scrolled.map(|(key, _)| key), self.active].map(|key| match key {
            Some(RowKey::Note(n)) => Some(n),
            _ => None,
        })
    }

    /// Those notes are now at `places`, where they still are.
    pub fn renumber(&mut self, places: [Option<usize>; 2]) {
        let [selected, active] = places.map(|n| n.map(RowKey::Note));
        if let Some((RowKey::Note(_), was)) = self.scrolled {
            self.scrolled = selected.map(|key| (key, was));
        }
        if matches!(self.active, Some(RowKey::Note(_))) {
            self.active = active;
        }
    }

    /// Its rows are of another find: none of them is where the reader was.
    pub fn anew(&mut self) {
        self.active = None;
        self.again();
    }
}

/// Where a row's columns start from its left, and where its last ones end.
#[derive(Clone, Copy, Default)]
pub(super) struct Columns {
    kind: Option<f32>,
    words: f32,
    /// Where the words end, and the value beside the trace.
    ends: f32,
    value: f32,
    pub trace: Option<(f32, f32)>,
}

impl Columns {
    /// Of a list `wide`, whose rows say which of `kinds` they are where it has any.
    pub fn of(
        ui: &Ui,
        wide: f32,
        scene: &Scene<'_>,
        traces: &Traces,
        kinds: Option<&[&str]>,
    ) -> Self {
        let p = scene.p;
        let width = |text: &str, font: &egui::FontId| {
            let text = text.to_owned();
            (ui.painter())
                .layout_no_wrap(text, font.clone(), p.ink)
                .size()
                .x
        };
        let longest = format_interval(scene.length, scene.timebase, scene.facts.step);
        let time = SIDE + icons::ROOM + AFTER;
        let after = time + width(&longest, &p.figures) + GAP;
        let widest =
            |kinds: &[&str]| (kinds.iter().map(|k| width(k, &p.labels))).fold(0.0, f32::max);
        let words = kinds.map_or(after, |kinds| after + widest(kinds) + GAP);
        let right = wide - SIDE;
        let room = (traces.widest(scene).iter())
            .map(|v| width(v, &p.figures))
            .fold(0.0, f32::max);
        let trace = (wide >= TRACED && traces.scaled(scene)).then(|| {
            let left = right - words - WORDS - room - 2.0 * GAP;
            let long = left.clamp(WIDE.min(wide * 0.35), WIDEST);
            let right = right.round();
            (right - (long / STEP).floor() * STEP, right)
        });
        let value = trace.map_or(right, |(from, _)| from - GAP);
        Self {
            kind: kinds.map(|_| after),
            words,
            ends: if trace.is_some() {
                value - room - GAP
            } else {
                right
            },
            value,
            trace,
        }
    }

    /// Of a list `wide` of pairs, whose traces take what the figures leave: a value comes before those
    /// of one channel, its column no narrower than what `heads` it.
    pub fn of_pairs(
        ui: &Ui,
        wide: f32,
        scene: &Scene<'_>,
        (traces, listing): (&[Traces], &Listing),
    ) -> Self {
        let p = scene.p;
        let width = |text: String, font: &egui::FontId| {
            let galley = (ui.painter()).layout_no_wrap(text, font.clone(), p.ink);
            galley.size().x.ceil()
        };
        let longest = format_interval(scene.length, scene.timebase, scene.facts.step);
        let words = SIDE + icons::ROOM + AFTER + width(longest, &p.figures) + GAP;
        let font = match listing.of_edges() {
            true => &p.labels,
            false => &p.figures,
        };
        let long = (listing.widest(scene).into_iter()).map(|says| width(says, font));
        let ends = words + long.fold(0.0, f32::max);
        let room = match traces {
            [one] => {
                let widest = one.widest(scene).into_iter().map(|v| width(v, &p.figures));
                let heads = heads_wide(ui, scene, one).ceil();
                widest.reduce(f32::max).map_or(0.0, |w| w.max(heads) + GAP)
            }
            _ => 0.0,
        };
        let value = ends + room;
        let right = (wide - SIDE).round();
        let drawn = wide >= TRACED && traces.iter().all(|t| t.scaled(scene));
        let long = ((right - value - GAP) / STEP).floor() * STEP;
        Self {
            kind: None,
            words,
            ends,
            value,
            trace: (drawn && long > 0.0).then_some((right - long, right)),
        }
    }

    /// Says what the figures beside `traces` are, in a `line` over them as wide as the rows: a choice
    /// where their channel has others. Where its room starts, which it keeps while there are none.
    pub fn heads(
        &self,
        ui: &mut Ui,
        (scene, line): (&Scene<'_>, Rect),
        (traces, figures): (&Traces, &Figures),
        did: &mut Did,
    ) -> f32 {
        let right = line.left() + self.value;
        let wide = heads_wide(ui, scene, traces);
        let at = line.with_max_x(right).with_min_x(right - wide);
        if self.trace.is_none() || self.value - self.ends <= GAP {
            return at.left();
        }
        let layout = Layout::right_to_left(Align::Center);
        let ui = &mut ui.new_child(placed(ui, at, "figure").layout(layout));
        let Some(words) = words(scene.facts, traces.of()) else {
            let says =
                RichText::new(escapement_tickwave_words::of(STARTS)).font(scene.p.labels.clone());
            ui.add(Label::new(says.color(scene.p.ink_2)).extend());
            return at.left();
        };
        let choices = words.map(Choice::new);
        let now = figures.place();
        let id = ui.scope_id().with("choice");
        let choose = Pick::new(id, words[now], tr!("Figure"), &choices);
        let (button, taken) = pick::pick(ui, scene.p, &choose.width(wide).current(now));
        icons::named(&button, &tr!("Figure: {figure}", figure = words[now]));
        button.on_hover_text(tr!("What the figure beside each trace is"));
        if let Some(k) = taken {
            let figure = k.checked_sub(1).map(|k| Figure::ALL[k]);
            did.acts.push(Act::Figure(figure));
        }
        at.left()
    }
}

/// How wide it is that says what the figures beside `traces` are, whichever is chosen.
fn heads_wide(ui: &Ui, scene: &Scene<'_>, traces: &Traces) -> f32 {
    if let Some(words) = words(scene.facts, traces.of()) {
        return pick::width(ui, &words.map(str::to_owned));
    }
    let (font, ink) = (scene.p.labels.clone(), scene.p.ink_2);
    let says =
        (ui.painter()).layout_no_wrap(escapement_tickwave_words::of(STARTS).to_owned(), font, ink);
    says.size().x
}

/// What stands beside a list's rows: the small traces of a channel or of two, and what it was there.
pub(super) struct Beside<'b> {
    pub traces: &'b mut [Traces],
    pub figures: &'b mut Figures,
}

/// The colours of a row.
struct Inks {
    words: Color32,
    quiet: Color32,
    mark: Color32,
    fault: Color32,
}

impl Inks {
    /// Draws the ground of the row at `rect`, one that is `on` or washed, and gives its colours.
    fn of(scene: &Scene<'_>, ui: &Ui, painter: &Painter, rect: Rect, on: (bool, bool)) -> Self {
        let p = scene.p;
        if on.0 {
            painter.rect_filled(rect, 0.0, p.ink);
            let ground = ui.visuals().panel_fill;
            return Self {
                words: ground,
                quiet: ground,
                mark: ground,
                fault: ground,
            };
        }
        if on.1 {
            painter.rect_filled(rect, 0.0, p.wash);
        }
        let hair = Stroke::new(1.0, p.hair.gamma_multiply(0.6));
        painter.hline(rect.x_range(), rect.bottom() - 0.5, hair);
        Self {
            words: p.ink,
            quiet: p.ink_2,
            mark: p.attention_ink,
            fault: p.fault_ink,
        }
    }
}

/// What a key in a list asked: the active row moved to this row, this row gone to, or its menu.
enum Keyed {
    Move(usize),
    Pick(usize),
    Menu(usize),
    /// To the last row or the first, of a list that hasn't all of them.
    End(bool),
}

/// A list's key this frame, from row `at` (the active row, else the selected one), of `total`,
/// `shown` of them in view: ↑ ↓ a row, PageUp PageDown a page (the rows shown less one, at least
/// one), Home End the first and last, all held to the list's ends; ↑ and ↓ from none go to the
/// first. Enter goes to `at`, or from none the first, and the keys for its menu open that. In a list
/// with a `first` in sight, which hasn't all its rows, that stands for the first.
fn keyed(
    ui: &Ui,
    at: Option<usize>,
    (total, first): (usize, Option<usize>),
    shown: usize,
) -> Option<Keyed> {
    let last = total.checked_sub(1)?;
    let page = shown.saturating_sub(1).max(1);
    let (key, _) = KEYS.taken(ui.ctx(), keys::LIST).first().copied()?;
    let none = first.unwrap_or(0);
    let to = match key {
        Key::ArrowDown => at.map_or(none, |k| k + 1),
        Key::ArrowUp => at.map_or(none, |k| k.saturating_sub(1)),
        Key::PageDown => at.map_or(none + page - 1, |k| k + page),
        Key::PageUp => at.map_or(none, |k| k.saturating_sub(page)),
        Key::Home | Key::End if first.is_some() => return Some(Keyed::End(key == Key::End)),
        Key::Home => 0,
        Key::End => last,
        Key::Menu | Key::F10 => return Some(Keyed::Menu(at.unwrap_or(none))),
        _ => return Some(Keyed::Pick(at.unwrap_or(none))),
    };
    Some(Keyed::Move(to.min(last)))
}

/// A list as a frame draws it: its rows, and which of them is selected.
pub(super) struct Boxed<'s> {
    pub name: &'s str,
    pub rows: &'s Rows<'s>,
    pub columns: Columns,
    pub kinds: bool,
    /// The row that is selected.
    pub on: Option<RowKey>,
    /// More rows are to come, after those there are.
    pub more: bool,
    /// What it is of where that is too much to have all its rows, and which `rows` are.
    pub long: Option<(&'s Long, Option<Part>)>,
}

/// What a frame's rows come to: the active one, whether one was pressed, the widget of the active
/// one, and the one a key asked the menu of.
struct Stand {
    active: Option<usize>,
    pressed: bool,
    node: Option<Id>,
    menu: Option<usize>,
}

impl Boxed<'_> {
    /// Goes to the row after the selected or the active one, or before it: N and P. From an item
    /// that has no row here, the step is through its own row on the plot, but where it goes `into`
    /// the list, and where it had a row until the reader expected it.
    pub fn step(
        &self,
        view: &mut View,
        scene: &Scene<'_>,
        (next, into): (bool, bool),
        did: &mut Did,
    ) {
        if let (Rows::Pairs(of), Some(on)) = (self.rows, self.on) {
            let to = of.beside(on, next);
            to.into_iter().for_each(|k| self.go(k, view, scene, did));
            return;
        }
        if let Some((long, part)) = &self.long
            && let Some((r, on)) = scene.r.zip(self.on)
            && let Some(at) = long.lists(r, on)
        {
            let k = self.rows.place(on);
            let (starts, ends) = long.ends(part.as_ref());
            let to = k.and_then(|k| if next { Some(k + 1) } else { k.checked_sub(1) });
            match to.filter(|k| *k < self.rows.len()) {
                Some(k) => self.go(k, view, scene, did),
                None if k.is_some() && if next { ends } else { starts } => {}
                None => {
                    // Once its neighbour is there.
                    (view.steps, view.reel.goal) = (Some((on, next)), Some(Goal::Row(on, at)));
                }
            }
            return;
        }
        let place = |key: Option<RowKey>| self.rows.place(key?);
        let on = place(self.on);
        if on.is_none() && !into && matches!(self.on, Some(RowKey::Item(..))) {
            match self.left(view) {
                Some(at) => {
                    let to = self.rows.beside(at, next, scene);
                    to.into_iter().for_each(|k| self.go(k, view, scene, did));
                }
                None => did.acts.push(Act::Step(next)),
            }
            return;
        }
        let to = match on.or_else(|| place(view.active)) {
            Some(k) if next => k + 1,
            Some(k) => match k.checked_sub(1) {
                Some(k) => k,
                None => return,
            },
            None => match view.reel.sight().filter(|_| self.long.is_some()) {
                Some(sight) => sight.start,
                None => self.rows.from(scene.window.start, scene),
            },
        };
        if to < self.rows.len() {
            self.go(to, view, scene, did);
        }
    }

    /// The place of the selected item's row, and how many there are; and whether this list had
    /// that row and has it no longer.
    pub fn place(&self, view: &mut View, scene: &Scene<'_>) -> (Option<(usize, usize)>, bool) {
        let on = (self.on).and_then(|key| Some((key, self.rows.place(key)?)));
        if let Some((long, part)) = &self.long {
            let first = part.as_ref().map_or(0, |p| p.first as usize);
            if let Some((key, k)) = on.filter(|_| long.exact) {
                view.placed = Some((key, (first + k, long.total as usize)));
            }
            let placed = view.placed.filter(|(key, _)| self.on == Some(*key));
            return (placed.map(|(_, place)| place), false);
        }
        if let Some((key, k)) = on {
            view.listed = self.rows.start(k, scene).map(|at| (key, at));
        }
        (
            on.map(|(_, k)| (k, self.rows.len())),
            self.left(view).is_some(),
        )
    }

    /// Where the selected item's row started, which this list had and has no longer.
    fn left(&self, view: &View) -> Option<i64> {
        let (key, at) = view.listed?;
        let gone = || self.on == Some(key) && self.rows.place(key).is_none();
        (self.long.is_none() && self.rows.len() > 0 && gone()).then_some(at)
    }

    fn go(&self, k: usize, view: &mut View, scene: &Scene<'_>, did: &mut Did) {
        if let Some((_, w)) = self.rows.written(k..k + 1, scene, false).pop() {
            view.active = Some(w.key);
            did.acts.push(Act::Go(w.key, w.span));
        }
    }

    /// Where the scroll is to stand this frame, `tall` its room, where that isn't where it was: at
    /// the time the plot shows as it opens; else the selected row comes into sight, near the
    /// middle, as it is selected and as it moves while it is in sight.
    fn stands(&self, view: &mut View, scene: &Scene<'_>, tall: f32) -> Option<f32> {
        let total = self.rows.len();
        let most = (total as f32 * ROW - tall).max(0.0);
        let picked = self.on.and_then(|key| self.rows.place(key));
        if total > 0 && view.places {
            let at = view.at.and_then(|key| self.rows.place(key));
            let picked = at.or(picked);
            let k = picked.unwrap_or_else(|| self.rows.from(scene.window.start, scene));
            // The row to stand at may be yet to come: its last is in sight until then.
            view.places = self.more && (k == total || view.at.is_some() && at.is_none());
            if !view.places {
                view.at = None;
            }
            let above = if picked.is_some() {
                (tall - ROW) / 2.0
            } else {
                0.0
            };
            return Some((k as f32 * ROW - above).clamp(0.0, most));
        }
        let sight = |k: usize| {
            let top = k as f32 * ROW;
            top >= view.offset && top + ROW <= view.offset + view.height
        };
        let stays = match (view.scrolled, picked) {
            (Some((key, was)), Some(k)) if self.on == Some(key) => {
                k == was || !sight(was) || sight(k)
            }
            (_, picked) => picked.is_none_or(sight),
        };
        let k = picked.filter(|_| !stays)?;
        Some((k as f32 * ROW - (tall - ROW) / 2.0).clamp(0.0, most))
    }

    /// Draws it in what `ui` has left; how tall the rows are that there are.
    pub fn show(
        &self,
        ui: &mut Ui,
        view: &mut View,
        scene: &Scene<'_>,
        beside: &mut Beside<'_>,
        did: &mut Did,
    ) -> f32 {
        let total = self.rows.len();
        let needs = total as f32 * ROW;
        if let Some((long, part)) = &self.long {
            self.rolls(ui, view, scene, beside, did, (long, part.as_ref()));
            return needs;
        }
        if total == 0 {
            return needs;
        }
        let tall = ui.available_height();
        let wheel = ui.input(|i| i.smooth_scroll_delta().y != 0.0);
        if wheel && ui.rect_contains_pointer(ui.available_rect_before_wrap()) {
            view.places = false;
        }
        let mut scroll = ScrollArea::vertical().auto_shrink(false).id_salt("rows");
        let back = view.back.take();
        if let Some(to) = self.stands(view, scene, tall).or(back) {
            scroll = scroll.vertical_scroll_offset(to);
        }
        let place = |key: Option<RowKey>| self.rows.place(key?);
        let picked = place(self.on);
        let mut active = place(view.active);
        let focus = std::mem::take(&mut view.focus);
        let salt = ("the list", self.name);
        let viewed = region(ui, salt, (Role::ListBox, self.name), |ui, id, focused| {
            let mut menu = None;
            let shown = (view.height / ROW) as usize;
            let key = focused.then(|| keyed(ui, active.or(picked), (total, None), shown));
            match key.flatten() {
                Some(Keyed::Pick(k)) => self.go(k, view, scene, did),
                Some(to @ (Keyed::Move(k) | Keyed::Menu(k))) => {
                    menu = matches!(to, Keyed::Menu(_)).then_some(k);
                    active = Some(k);
                    let top = k as f32 * ROW;
                    let into = top.min(view.offset).max(top + ROW - view.height);
                    scroll = scroll.vertical_scroll_offset(into);
                }
                Some(Keyed::End(_)) | None => {}
            }
            if focused && let Some(RowKey::Note(n)) = active.and_then(|k| self.rows.key(k)) {
                moved(ui, n, did);
            }
            let mut stand = Stand {
                active,
                pressed: focus,
                node: None,
                menu,
            };
            let out = scroll.show_rows(ui, ROW, total, |ui, range| {
                self.drawn(ui, range, &mut stand, scene, beside, did);
            });
            stand.names(ui, id);
            active = stand.active;
            let viewed = (out.state.clamped_offset().y, out.inner_rect.height());
            (stand.pressed, viewed)
        });
        (view.offset, view.height) = viewed;
        view.active = active.and_then(|k| self.rows.key(k));
        // A row picked, in part of sight only maybe, stays where it was picked.
        let gone = did.acts.iter().rev().find_map(|act| match act {
            Act::Go(key, _) | Act::Menu(_, key, _) => Some(*key),
            _ => None,
        });
        view.scrolled = gone
            .or(self.on)
            .and_then(|key| Some((key, place(Some(key))?)));
        needs
    }

    /// Draws rows `range`, one under the other, and takes what the reader does with them.
    fn drawn(
        &self,
        ui: &mut Ui,
        range: Range<usize>,
        stand: &mut Stand,
        scene: &Scene<'_>,
        beside: &mut Beside<'_>,
        did: &mut Did,
    ) {
        for (k, w) in self.rows.written(range, scene, self.kinds) {
            let on = (self.on == Some(w.key), stand.active == Some(k));
            let r = self.row(ui, &w, on, scene, beside, &mut did.lit);
            if r.clicked() || r.secondary_clicked() {
                (stand.active, stand.pressed) = (Some(k), true);
            }
            if let Some(at) = menu_at(&r, stand.menu == Some(k)) {
                let told = self.rows.told(k, scene);
                did.acts.push(Act::Menu(at, w.key, told));
            } else if r.clicked() {
                did.acts.push(Act::Go(w.key, w.span));
            }
            if stand.active == Some(k) {
                stand.node = Some(r.id);
            }
        }
    }

    /// Draws a `long` list, which has a `part` of its rows, in what `ui` has left.
    fn rolls(
        &self,
        ui: &mut Ui,
        view: &mut View,
        scene: &Scene<'_>,
        beside: &mut Beside<'_>,
        did: &mut Did,
        (long, part): (&Long, Option<&Part>),
    ) {
        let Some(r) = scene.r else { return };
        let on = self.on.and_then(|on| Some((on, long.lists(r, on)?)));
        self.aims(view, scene, on);
        let mut reel = std::mem::take(&mut view.reel);
        let place = |key: Option<RowKey>| self.rows.place(key?);
        let mut active = place(view.active);
        if let Some(last) = view.ends
            && !reel.away()
        {
            view.ends = None;
            active = if last {
                self.rows.len().checked_sub(1)
            } else {
                Some(0)
            };
        }
        let focus = std::mem::take(&mut view.focus);
        let salt = ("the list", self.name);
        region(ui, salt, (Role::ListBox, self.name), |ui, id, focused| {
            let mut stand = Stand {
                active,
                pressed: focus,
                node: None,
                menu: None,
            };
            let at = active.or(place(self.on));
            match focused.then(|| self.turned(ui, at, &mut reel)).flatten() {
                Some(Keyed::End(last)) => view.ends = Some(last),
                Some(Keyed::Pick(k)) => self.go(k, view, scene, did),
                Some(Keyed::Move(k)) => stand.active = Some(k),
                Some(Keyed::Menu(k)) => (stand.active, stand.menu) = (Some(k), Some(k)),
                None => {}
            }
            let units = Units {
                len: self.rows.len(),
                tall: ROW,
                start: &|k| self.rows.start(k, scene).unwrap_or(long.of.start),
                unit: &|k| Some((self.rows.key(k)?, 0)),
                place: &|(key, _)| self.rows.place(key),
            };
            reel.roll(
                ui,
                scene,
                (long, part),
                &units,
                &mut |ui, rolled| match rolled {
                    Rolled::There(k) => self.drawn(ui, k..k + 1, &mut stand, scene, beside, did),
                    Rolled::Counted(time) => {
                        long::counted(ui, scene, SIDE + icons::ROOM + AFTER, time)
                    }
                },
            );
            stand.names(ui, id);
            active = stand.active;
            (stand.pressed, ())
        });
        view.active = active.and_then(|k| self.rows.key(k)).or(view.active);
        // A row picked, in part of sight only maybe, stays where it was picked.
        for act in &did.acts {
            if let Act::Go(key, _) | Act::Menu(_, key, _) = act {
                reel.on = Some(*key);
            }
        }
        view.reel = reel;
    }

    /// The key of a long list this frame, from its row `at`, and the sight moved for that.
    fn turned(&self, ui: &Ui, at: Option<usize>, reel: &mut Reel) -> Option<Keyed> {
        let first = reel.sight().map(|s| s.start);
        let rows = (self.rows.len().max(1), Some(first.unwrap_or(0)));
        let key = keyed(ui, at, rows, reel.shown as usize)?;
        match key {
            Keyed::End(last) => reel.goal = Some(if last { Goal::Last } else { Goal::First }),
            // None are there to move among.
            _ if first.is_none() || self.rows.len() == 0 => return None,
            Keyed::Move(k) | Keyed::Menu(k) => reel.shows(k),
            Keyed::Pick(_) => {}
        }
        Some(key)
    }

    /// Where a long list is to stand as it opens, or as the item selected is another: at that, where
    /// it is a row of it, `on`, which lies there; else at the time the plot shows.
    fn aims(&self, view: &mut View, scene: &Scene<'_>, on: Option<(RowKey, i64)>) {
        let row = |(key, at)| Goal::Row(key, at);
        if std::mem::take(&mut view.places) {
            let lane = |key| match key {
                RowKey::Item(k, id) => Some(scene.analyses[k].map.axis_saturating(id.anchor)),
                _ => None,
            };
            let at = view.at.take().and_then(|key| Some((key, lane(key)?)));
            let time = Goal::Time(scene.window.start);
            view.reel.goal = Some(at.or(on).map_or(time, row));
        } else if view.reel.on != self.on
            && let Some((key, at)) = on
        {
            let place = self.rows.place(key);
            let seen = (place.zip(view.reel.sight())).is_some_and(|(k, sight)| sight.contains(&k));
            if !seen {
                view.reel.goal = Some(row((key, at)));
            }
        }
        view.reel.on = self.on;
    }

    /// One row, in ink where it is selected, else washed where it is `active` or under the pointer,
    /// which lights its span on the tracks. It takes clicks, not the focus.
    fn row(
        &self,
        ui: &mut Ui,
        w: &Written,
        (selected, active): (bool, bool),
        scene: &Scene<'_>,
        Beside { traces, figures }: &mut Beside<'_>,
        lit: &mut Option<Span>,
    ) -> Response {
        let (p, at) = (scene.p, self.columns);
        let size = vec2(ui.available_width(), ROW);
        let (rect, response) = ui.allocate_exact_size(size, Sense::CLICK);
        let trace = at.trace.filter(|_| !w.row.time.is_empty());
        let value = match (trace, &**traces) {
            (Some(_), [one]) => (figures.value(&w.span, scene.facts))
                .unwrap_or_else(|| one.value(w.span.start, scene)),
            _ => None,
        };
        let named = w.said(value.as_deref());
        response.widget_info(|| WidgetInfo::labeled(Role::ListBoxOption, true, named.trim()));
        (ui.ctx()).accesskit_node_builder(response.id, |n| n.set_selected(selected));
        if response.hovered() {
            *lit = w.lights.map(|(start, end)| Span { start, end });
        }
        let painter = ui.painter_at(rect);
        let washed = active || response.hovered();
        let ink = Inks::of(scene, ui, &painter, rect, (selected, washed));
        let y = rect.center().y;
        let x = |dx: f32| pos2(rect.left() + dx, y);
        let (digits, labels) = (p.figures.clone(), p.labels.clone());
        let mark = if w.mark == icons::Mark::Error || w.past.is_some() {
            ink.fault
        } else {
            ink.quiet
        };
        icons::draw(&painter, w.mark, x(SIDE + icons::ROOM / 2.0), mark);
        let time = x(SIDE + icons::ROOM + AFTER);
        painter.text(
            time,
            Align2::LEFT_CENTER,
            &w.row.time,
            digits.clone(),
            ink.quiet,
        );
        if let (Some(k), Some(dx)) = (&w.row.kind, at.kind) {
            painter.text(x(dx), Align2::LEFT_CENTER, k, labels.clone(), ink.quiet);
        }
        let mut ends = rect.left() + at.ends;
        // An error says so by its mark.
        if w.row.marked && w.mark != icons::Mark::Error {
            let at = Align2::RIGHT_CENTER;
            let mark = painter.text(pos2(ends, y), at, "!", labels.clone(), ink.mark);
            ends = mark.left() - GAP;
        }
        let words = match (w.waits, &w.past) {
            (true, _) => ink.quiet,
            (_, Some(_)) => ink.fault,
            _ => ink.words,
        };
        let font = if w.figure { digits.clone() } else { labels };
        let says = w.short.as_ref().unwrap_or(&w.row.label);
        let mut job = LayoutJob::simple_singleline(says.clone(), font, words);
        job.wrap = TextWrapping::truncate_at_width((ends - x(at.words).x).max(0.0));
        let label = painter.layout_job(job);
        painter.galley(x(at.words) - vec2(0.0, label.size().y / 2.0), label, words);
        if let Some((from, to)) = trace {
            if let Some(value) = value {
                painter.text(x(at.value), Align2::RIGHT_CENTER, value, digits, ink.words);
            }
            let left = rect.left();
            let at = rect.with_min_x(left + from).with_max_x(left + to);
            trace::draw(ui, at, traces, (&w.span, scene));
        }
        match w.short {
            Some(_) => response.on_hover_text(&w.row.label),
            None => response,
        }
    }
}

impl Stand {
    /// Says of the list `id` which of its rows is the active one.
    fn names(&self, ui: &Ui, id: Id) {
        if let Some(row) = self.node {
            ui.ctx().accesskit_node_builder(id, |n| {
                n.set_active_descendant(row.accesskit_id());
            });
        }
    }
}

/// Where the menu of the row that answers as `r` opens, if it does: a key asked for it, or a press.
fn menu_at(r: &Response, key: bool) -> Option<Pos2> {
    let pressed = || r.secondary_clicked().then(|| r.interact_pointer_pos());
    if key {
        Some(r.rect.left_bottom())
    } else {
        pressed().flatten()
    }
}

/// Alt+↑ and Alt+↓ move note `n` among those of its file.
fn moved(ui: &Ui, n: usize, did: &mut Did) {
    for (key, up) in [(Key::ArrowUp, true), (Key::ArrowDown, false)] {
        if KEYS.take(ui.ctx(), keys::NOTES, Press::Alt(key)) {
            did.acts.push(Act::Move(n, up));
        }
    }
}

/// The rows of `rows` that lie in `range` as text: a row a line, the columns tab-separated, with
/// what kind each is where `kinds`, and under the columns' names where `named`.
pub(super) fn text(
    rows: &Rows<'_>,
    range: Range<usize>,
    scene: &Scene<'_>,
    (kinds, named): (bool, bool),
) -> String {
    use escapement_tickwave_present::Row;
    let written = rows.written(range, scene, kinds);
    let lines = (named.then(|| Row::header(kinds).to_owned()).into_iter())
        .chain(written.iter().map(|(_, w)| w.row.tabbed()));
    lines.map(|l| l + "\n").collect()
}

/// The place in the window that a menu opens at.
pub(super) fn below(r: &Response) -> Pos2 {
    r.rect.left_bottom()
}
