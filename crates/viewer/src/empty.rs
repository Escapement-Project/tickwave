//! A tab with nothing open: one place to drop a capture on or choose one from, an address, what was
//! opened before and examples; and at its foot what a recording's name drops down of the program
//! itself.

mod ones;
mod place;
mod refused;
mod several;
mod steps;
mod ways;
mod words;

use eframe::egui::{
    Align, Button, CollapsingHeader, Id, Layout, Rect, Response, RichText, ScrollArea, TextStyle,
    Ui, UiBuilder, vec2,
};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_words::{Marked, of, tr, tr_mark};

use self::ones::One;
use self::place::Place;
pub use self::several::Several;
use crate::address::{Addresses, SIDECARS};
use crate::command::{Command, Next};
use crate::examples::EXAMPLES;
use crate::help::Page;
use crate::keys;
use crate::lines::{self, text_width};
use crate::links::{self, ABOUT, DOCUMENTS, link, links};
use crate::recent::Recent;
use crate::said::{Said, Way};
use crate::sketch::Sketch;

/// The most it takes across, and the least room round it.
pub const WIDTH: f32 = 640.0;
const MARGIN: f32 = 16.0;
/// Between its parts.
const PARTS: f32 = 22.0;
/// About how tall it is without a list, for the room over it, of which there is `ROOM` at most.
const TALL: f32 = 610.0;
const ROOM: f32 = 48.0;
/// The least width that two of the list, or two examples, stand side by side in.
const TWO: f32 = 540.0;
/// Between the examples, and between those of the list.
const CARDS: f32 = 16.0;
const ROWS: f32 = 4.0;
/// How wide the pictures of the list are.
const PICTURE: f32 = 104.0;
const FIELD: f32 = 38.0;
/// How wide the button beside it is, for a word that takes no more.
const OPEN: f32 = 68.0;
/// The room a fold's triangle has before its words.
const FOLD: f32 = 15.0;
/// How tall its foot is, and what stands there before the links.
const FOOT: f32 = 32.0;
const SETTINGS: Marked = tr_mark!("Settings…");
const KEYS: Marked = tr_mark!("Keys");
const CLEAR: Marked = tr_mark!("Clear the list");
const CLEARS: Marked = tr_mark!("Also forgets where you left off in each recording");

/// What one of them keeps from frame to frame.
#[derive(Default)]
pub struct Start {
    pub given: Addresses,
    /// The address's field takes the focus.
    pub focus: bool,
    /// What it can go back to: the recording that its tab was made from or still has open, or the
    /// list.
    pub back: Option<String>,
    /// The reader has seen what can be opened.
    seen: bool,
}

/// What didn't open.
pub struct Unopened {
    pub name: String,
    /// It is Logic 2's own capture.
    pub logic2: bool,
}

pub struct On<'a> {
    pub start: &'a mut Start,
    /// The recordings to choose from, where the tab has a set of them.
    pub several: Option<Several<'a>>,
    /// What there is to say, and what the reader can do about it.
    pub said: Option<(Said, Option<Way>)>,
    /// What that is of, where something didn't open.
    pub unopened: Option<Unopened>,
    /// Where to say what is wrong with an address.
    pub problem: &'a mut Option<String>,
    pub recent: &'a mut Recent,
    /// What the examples look like, once that is known.
    pub examples: &'a mut [Option<Sketch>],
    /// Nothing waits on the reader, so it takes a press, which stops what is opening.
    pub idle: bool,
    pub opening: bool,
}

/// Lays it out, and gives what the settings drop down from there, and what they stand beside.
pub fn show(ui: &mut Ui, p: &Palette, on: On<'_>, pressed: &mut Vec<Command>) -> (Response, Rect) {
    let all = ui.max_rect();
    let inside = all.shrink(MARGIN);
    let top_of_foot = (inside.bottom() - FOOT).max(inside.top());
    // Its scroll bar stands at the window's edge, off what it scrolls.
    let above = all.with_max_y(top_of_foot);
    let foot = inside.with_min_y(top_of_foot);
    on.recent.follow(ui.ctx());
    // A window that begins with a recording has nothing else to show while that opens.
    on.start.seen |= !on.opening;
    let build = UiBuilder::new().id_salt("what opens").max_rect(above);
    if on.start.seen || on.said.is_some() {
        ui.scope_builder(build, |ui| {
            ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| what_opens(ui, p, on, pressed))
        });
    }
    let column = vec2(WIDTH.min(inside.width()), inside.height());
    let column = Rect::from_center_size(inside.center(), column);
    (the_foot(ui, p, foot, pressed), column)
}

fn what_opens(ui: &mut Ui, p: &Palette, on: On<'_>, pressed: &mut Vec<Command>) {
    let width = WIDTH.min(ui.available_width() - 2.0 * MARGIN);
    let left = ((ui.available_width() - width) / 2.0).floor();
    let spare = ui.available_height() - MARGIN - TALL;
    ui.add_space(MARGIN + (spare / 2.0).clamp(0.0, ROOM));
    let build = UiBuilder::new()
        .max_rect(Rect::from_min_size(
            ui.cursor().min + vec2(left, 0.0),
            vec2(width, ui.available_height()),
        ))
        .layout(Layout::top_down(Align::Min));
    ui.scope_builder(build, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let place = Place {
            said: on.said.as_ref(),
            unopened: on.unopened.as_ref(),
            idle: on.idle,
            several: on.several,
        };
        place::show(ui, p, place, pressed);
        if !on.start.seen {
            return;
        }
        if !on.idle {
            ui.disable();
        }
        ui.add_space(PARTS);
        if let Some(to) = &on.start.back {
            ways::back(ui, p, to, pressed);
            ui.add_space(PARTS);
        }
        if let Err(why) = address(ui, p, on.start, pressed) {
            *on.problem = Some(of(why).into());
        }
        if !on.recent.is_empty() {
            ui.add_space(PARTS);
            before(ui, p, on.recent, pressed);
        }
        ui.add_space(PARTS);
        examples(ui, p, on.examples, pressed);
    });
}

/// A recording by its address, or why what was typed is none.
fn address(
    ui: &mut Ui,
    p: &Palette,
    start: &mut Start,
    pressed: &mut Vec<Command>,
) -> Result<(), Marked> {
    let quiet = |words: &str| RichText::new(words).color(p.ink_2);
    let said = ui.label(quiet(tr!("From an address")));
    ui.add_space(6.0);
    let mut opens = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let words = text_width(ui, tr!("Open"), &TextStyle::Button.resolve(ui.style()));
        let button = OPEN.max(words.ceil() + 2.0 * ui.spacing().button_padding.x);
        let size = vec2(ui.available_width() - button - 8.0, FIELD);
        let (field, entered) = start.given.recording_field(ui, size);
        if std::mem::take(&mut start.focus) {
            field.request_focus();
        }
        lines::in_sight(field.labelled_by(said.id));
        let open = ui.add_sized(vec2(button, FIELD), Button::new(tr!("Open")));
        opens = entered || lines::in_sight(open).clicked();
    });
    ui.add_space(8.0);
    ui.scope(|ui| {
        ui.spacing_mut().indent = FOLD;
        let words = quiet(of(SIDECARS)).text_style(TextStyle::Body);
        let fold = CollapsingHeader::new(words).show_unindented(ui, |ui| {
            ui.add_space(6.0);
            let size = vec2(ui.available_width(), FIELD);
            let (field, entered) = start.given.sidecar_field(ui, size);
            lines::named(ui, &lines::in_sight(field), of(SIDECARS));
            opens |= entered;
        });
        lines::in_sight(fold.header_response);
    });
    if opens {
        let next = start.given.next().inspect_err(|_| start.focus = true)?;
        pressed.push(Command::Open(next));
    }
    Ok(())
}

/// Those opened before, the last first, and what clears the list.
fn before(ui: &mut Ui, p: &Palette, recent: &mut Recent, pressed: &mut Vec<Command>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr!("Opened before")).color(p.ink_2));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let clear = lines::in_sight(link(ui, p, of(CLEAR)));
            if clear.on_hover_text(of(CLEARS)).clicked() {
                pressed.push(Command::Forget);
            }
        });
    });
    ui.add_space(6.0);
    // Their pictures stand at the edge of what is over them, and what a press covers reaches past.
    let size = vec2(ui.available_width() + 2.0 * ones::INSIDE, ones::ROW);
    let corner = ui.cursor().min - vec2(ones::INSIDE, 0.0);
    let grid = Grid::of(Rect::from_min_size(corner, size), ROWS);
    let mut laid = 0;
    recent.list(|name, place, sketch| {
        let id = Id::unique(("opened before", place));
        let at = (grid.at(laid), id, PICTURE);
        laid += 1;
        let open = false;
        let row = ones::row(ui, p, at, One { name, sketch, open });
        if row.on_hover_text(place).clicked() {
            pressed.push(Command::Open(Next::Recent(place.to_owned())));
        }
    });
    grid.take(ui, laid);
}

fn examples(ui: &mut Ui, p: &Palette, sketches: &mut [Option<Sketch>], pressed: &mut Vec<Command>) {
    let first = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 0.0));
    let mut grid = Grid::of(first, CARDS);
    let names = EXAMPLES.each_ref().map(|example| of(example.says));
    let tall = ones::card_height(ui, &names, grid.first.width());
    grid.first.set_height(tall);
    for (k, (name, sketch)) in names.into_iter().zip(sketches).enumerate() {
        let one = One {
            name,
            sketch: sketch.as_mut(),
            open: false,
        };
        let at = (grid.at(k), Id::unique(("example", k)));
        if ones::card(ui, p, at, one).clicked() {
            pressed.push(Command::Open(Next::Example(k)));
        }
    }
    grid.take(ui, names.len());
}

/// As many in a row as there is room for, one or two, and as many rows as that takes.
struct Grid {
    first: Rect,
    columns: usize,
    apart: f32,
}

impl Grid {
    /// In the width of `row`, and each as tall.
    fn of(row: Rect, apart: f32) -> Self {
        let columns = if row.width() < TWO { 1 } else { 2 };
        let wide = (row.width() - apart * (columns - 1) as f32) / columns as f32;
        Self {
            first: Rect::from_min_size(row.min, vec2(wide, row.height())),
            columns,
            apart,
        }
    }

    fn at(&self, k: usize) -> Rect {
        let across = vec2((k % self.columns) as f32, (k / self.columns) as f32);
        self.first
            .translate(across * (self.first.size() + vec2(self.apart, self.apart)))
    }

    /// Takes the room of `count` of them in `ui`.
    fn take(&self, ui: &mut Ui, count: usize) {
        let rows = count.div_ceil(self.columns);
        let last = self.at(rows.saturating_sub(1) * self.columns);
        let tall = last.bottom() - self.first.top();
        ui.allocate_space(vec2(ui.available_width(), tall));
    }
}

/// The settings, every key, the documentation and About, which stand still whatever is over them.
/// Gives the first.
fn the_foot(ui: &mut Ui, p: &Palette, at: Rect, pressed: &mut Vec<Command>) -> Response {
    let font = TextStyle::Body.resolve(ui.style());
    let words = [SETTINGS, KEYS, DOCUMENTS, ABOUT].map(of);
    let wide: f32 = words.map(|words| text_width(ui, words, &font)).iter().sum();
    let wide = wide + (words.len() - 1) as f32 * links::APART;
    let left = (at.center().x - wide / 2.0).max(at.left());
    let build = UiBuilder::new()
        .id_salt("the foot")
        .max_rect(at.with_min_x(left))
        .layout(Layout::left_to_right(Align::Center));
    let laid = ui.scope_builder(build, |ui| {
        ui.spacing_mut().item_spacing.x = links::APART;
        let settings = link(ui, p, of(SETTINGS)).on_hover_text(keys::SETTINGS.text(ui.ctx()));
        if settings.clicked() {
            pressed.push(Command::Settings);
        }
        let every = link(ui, p, of(KEYS)).on_hover_text(keys::EVERY.text(ui.ctx()));
        if every.clicked() {
            pressed.push(Command::Help(Page::Keys));
        }
        links(ui, p, pressed);
        settings
    });
    laid.inner
}
