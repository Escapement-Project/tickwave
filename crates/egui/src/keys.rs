//! The keys the views act on, in one table: where each works, and what it does in a reader's words.
//! A view takes from the input only what the table gives its place, so a list of keys drawn from
//! the table leaves none out. A host has a table of its own for the keys it adds.

use egui::{Context, Event, Key, KeyboardShortcut, Modifiers};
use escapement_tickwave_words::tr_mark;

/// Where the context's memory has it that Escape on the graph of `plot` is the shelf's.
#[cfg(feature = "decode")]
pub(crate) fn held_escape(plot: egui::Id) -> egui::Id {
    plot.with("a list reads")
}

/// Where a key works, as a list of keys names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place(pub &'static str);

pub const PLOT: Place = Place(tr_mark!("The plot"));
/// The whole recording over the plot, with `Graph::overview`.
pub const STRIP: Place = Place(tr_mark!("The strip over the plot"));
/// Where a time is typed.
pub const TIME: Place = Place(tr_mark!("A time you're typing"));
/// Where a row's height is dragged.
pub const EDGE: Place = Place(tr_mark!("A row's lower edge"));
pub const SCALE: Place = Place(tr_mark!("An analog scale"));
/// The grip of a row, or of a decoder's rows, with `Graph::names_column`.
pub const ROW: Place = Place(tr_mark!("A row's grip"));
/// The grip of a channel being shaped or merged.
pub const GRIP: Place = Place(tr_mark!("A channel's grip"));
/// Where a channel being shaped or merged is trimmed.
pub const BAR: Place = Place(tr_mark!("The bar at an end of a channel's data"));
/// Where all that is kept of a recording that isn't saved is trimmed (`Graph::taking`).
pub const KEPT: Place = Place(tr_mark!("An end of what is kept, at the strip"));
/// The grip of a group of channels that move together.
pub const HEAD: Place = Place(tr_mark!("A recording's grip, in a merge"));
/// While a grip, a bar or a cursor is dragged.
pub const DRAG: Place = Place(tr_mark!("While you drag"));
pub const NAME: Place = Place(tr_mark!("A decoder's name"));
/// Wherever the focus is but in a field.
pub const VIEW: Place = Place(tr_mark!("Anywhere in the view"));
/// The same, while a list or what is selected shows.
pub const SHELF_ANY: Place = Place(tr_mark!("While a list or an item is open"));
pub const LIST: Place = Place(tr_mark!("A list"));
pub const TEXT: Place = Place(tr_mark!("A list as text"));
/// What each channel does from A to B.
pub const TABLE: Place = Place(tr_mark!("The list A to B"));
/// The field of the limit over how the times between two wires spread.
pub const LIMIT: Place = Place(tr_mark!("The limit on the times between two wires"));
/// The fields of the two levels an analog channel's rises and falls are timed between.
pub const LEVEL: Place = Place(tr_mark!("A level of a rise or a fall"));
/// The flags and the fields of the levels that a digital channel is made at (`Graph::two_levels`).
pub const MADE: Place = Place(tr_mark!("A level of a new digital channel"));
pub const FIND: Place = Place(tr_mark!("The find's field"));
pub const NOTES: Place = Place(tr_mark!("The list of notes"));
/// What the item selected holds, on its card.
pub const CELLS: Place = Place(tr_mark!("An item's cells"));
pub const HEADING: Place = Place(tr_mark!("An item's heading"));
/// The upper edge of the shelf.
pub const SHELF_EDGE: Place = Place(tr_mark!("The shelf's upper edge"));
/// The shelf and the foot, whatever in them has the focus.
pub const SHELF: Place = Place(tr_mark!("The shelf"));
pub const MENU: Place = Place(tr_mark!("A menu"));
/// What a field offers under it as the reader types.
pub const CHOICES: Place = Place(tr_mark!("A list to choose from"));
pub const FORM: Place = Place(tr_mark!("A form"));

/// How a key is pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// The key, held with Shift or not.
    Key(Key),
    Shift(Key),
    Alt(Key),
    /// With Ctrl, or Cmd on a Mac.
    Command(Key),
    CommandShift(Key),
    /// With Ctrl on a Mac too, as the keys that go from tab to tab are everywhere.
    Ctrl(Key),
    CtrlShift(Key),
    /// A character, whichever key types it.
    Typed(char),
}

impl From<Key> for Press {
    fn from(key: Key) -> Self {
        Press::Key(key)
    }
}

impl Press {
    /// Whether it is `key` pressed with `held`.
    fn is(self, key: Key, held: Modifiers) -> bool {
        let plain = !(held.alt || held.ctrl || held.command || held.mac_cmd);
        let ctrl = held.ctrl && !held.alt && !held.mac_cmd;
        match self {
            Press::Key(k) => k == key && plain,
            Press::Shift(k) => k == key && plain && held.shift,
            Press::Alt(k) => k == key && held.matches_exact(Modifiers::ALT),
            Press::Command(k) => k == key && held.matches_exact(Modifiers::COMMAND),
            Press::CommandShift(k) => {
                k == key && held.matches_exact(Modifiers::COMMAND | Modifiers::SHIFT)
            }
            Press::Ctrl(k) => k == key && ctrl && !held.shift,
            Press::CtrlShift(k) => k == key && ctrl && held.shift,
            Press::Typed(_) => false,
        }
    }

    /// As a list of keys or a menu writes it: "Ctrl+O", "←".
    pub fn text(self, ctx: &Context) -> String {
        let name = |key: Key| match key {
            Key::ArrowLeft => "←",
            Key::ArrowRight => "→",
            Key::ArrowUp => "↑",
            Key::ArrowDown => "↓",
            Key::PageUp => "Page Up",
            Key::PageDown => "Page Down",
            Key::Comma => ",",
            key => key.symbol_or_name(),
        };
        let held = |by, key: Key| {
            let text = ctx.format_shortcut(&KeyboardShortcut::new(by, key));
            text.replace(key.name(), name(key))
        };
        match self {
            Press::Key(key) => name(key).into(),
            Press::Shift(key) => format!("Shift+{}", name(key)),
            Press::Alt(key) => held(Modifiers::ALT, key),
            Press::Command(key) => held(Modifiers::COMMAND, key),
            Press::CommandShift(key) => held(Modifiers::COMMAND | Modifiers::SHIFT, key),
            Press::Ctrl(key) => held(Modifiers::CTRL, key),
            Press::CtrlShift(key) => held(Modifiers::CTRL | Modifiers::SHIFT, key),
            Press::Typed(c) => c.into(),
        }
    }
}

/// A line of the table: the keys that do one thing in one place.
#[derive(Clone, Copy, Debug)]
pub struct Keys {
    pub place: Place,
    pub presses: &'static [Press],
    /// What they do, each key's in order where they differ.
    pub does: &'static str,
}

impl Keys {
    /// The keys as a list of keys writes them: "← →", "Home, End". `=` goes unsaid: it is `+`
    /// without Shift, where a keyboard has the two on one key.
    pub fn text(&self, ctx: &Context) -> String {
        let said: Vec<String> = (self.presses.iter())
            .filter(|p| !matches!(p, Press::Key(Key::Equals) | Press::Command(Key::Equals)))
            .map(|p| p.text(ctx))
            .collect();
        let signs = said.iter().all(|s| s.chars().count() == 1);
        said.join(if signs { " " } else { ", " })
    }
}

/// A key taken from the input.
struct Taken {
    key: Key,
    shift: bool,
    /// It was held down since before.
    repeat: bool,
}

/// Keys and what they do. What a view asks of it gives only what it holds for the place asked.
pub struct Table(pub &'static [Keys]);

impl Table {
    /// The lines for `place`.
    pub fn of(&self, place: Place) -> impl Iterator<Item = &'static Keys> + use<> {
        self.0.iter().filter(move |k| k.place == place)
    }

    fn gives(&self, place: Place, key: Key, held: Modifiers) -> bool {
        self.of(place)
            .any(|k| k.presses.iter().any(|p| p.is(key, held)))
    }

    /// The presses of `place`'s keys this frame, in order, a key held down included as it repeats,
    /// each with whether Shift was held: taken from the input, so nothing after reads them. An
    /// arrow taken stays the focused widget's: egui moves the focus on an arrow no lock filter
    /// claimed as the frame began, and a filter set now counts from the next frame.
    pub fn taken(&self, ctx: &Context, place: Place) -> Vec<(Key, bool)> {
        (self.taken_where(ctx, place, |_, _| true).into_iter())
            .map(|t| (t.key, t.shift))
            .collect()
    }

    /// Whether `press`, one of `place`'s, came this frame: taken from the input.
    pub fn take(&self, ctx: &Context, place: Place, press: impl Into<Press>) -> bool {
        let press = press.into();
        !(self.taken_where(ctx, place, |key, held| press.is(key, held))).is_empty()
    }

    /// `take`, for what a key held down is to do once: its repeats are taken, and don't count.
    pub fn take_once(&self, ctx: &Context, place: Place, press: impl Into<Press>) -> bool {
        let press = press.into();
        (self
            .taken_where(ctx, place, |key, held| press.is(key, held))
            .iter())
        .any(|t| !t.repeat)
    }

    fn taken_where(
        &self,
        ctx: &Context,
        place: Place,
        wanted: impl Fn(Key, Modifiers) -> bool,
    ) -> Vec<Taken> {
        let taken = ctx.input_mut(|i| {
            let mut taken = Vec::new();
            // With Alt a letter comes as text as well, right after it, which a field would type.
            let mut typed = false;
            i.events.retain(|e| {
                let beside = std::mem::take(&mut typed);
                match *e {
                    Event::Key {
                        key,
                        pressed: true,
                        modifiers: held,
                        repeat,
                        ..
                    } if wanted(key, held) && self.gives(place, key, held) => {
                        typed = held.alt;
                        taken.push(Taken {
                            key,
                            shift: held.shift,
                            repeat,
                        });
                        false
                    }
                    Event::Text(_) => !beside,
                    _ => true,
                }
            });
            taken
        });
        let arrows = [
            Key::ArrowUp,
            Key::ArrowDown,
            Key::ArrowLeft,
            Key::ArrowRight,
        ];
        if taken.iter().any(|t| arrows.contains(&t.key)) {
            ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        }
        taken
    }

    /// Whether `press`, one of `place`'s, came this frame: left in the input, for the field that
    /// has the focus.
    pub fn pressed(&self, ctx: &Context, place: Place, press: impl Into<Press>) -> bool {
        let press = press.into();
        ctx.input(|i| {
            i.events.iter().any(|e| {
                matches!(*e, Event::Key { key, pressed: true, modifiers: held, .. }
                    if press.is(key, held) && self.gives(place, key, held))
            })
        })
    }

    /// `place`'s characters typed this frame, in order: taken from the input.
    pub fn typed(&self, ctx: &Context, place: Place) -> Vec<char> {
        let mut typed = Vec::new();
        ctx.input_mut(|i| {
            i.events.retain(|e| {
                let Event::Text(text) = e else { return true };
                let mut text = text.chars();
                let (Some(c), None) = (text.next(), text.next()) else {
                    return true;
                };
                let ours = (self.of(place)).any(|k| k.presses.contains(&Press::Typed(c)));
                if ours {
                    typed.push(c);
                }
                !ours
            });
        });
        typed
    }
}

const LEFT_RIGHT: &[Press] = &[Press::Key(Key::ArrowLeft), Press::Key(Key::ArrowRight)];
const UP_DOWN: &[Press] = &[Press::Key(Key::ArrowUp), Press::Key(Key::ArrowDown)];
const PAGES: &[Press] = &[Press::Key(Key::PageUp), Press::Key(Key::PageDown)];
const ENDS: &[Press] = &[Press::Key(Key::Home), Press::Key(Key::End)];
const ENTER: &[Press] = &[Press::Key(Key::Enter)];
const ESCAPE: &[Press] = &[Press::Key(Key::Escape)];
/// What opens the menu of what has the focus, as a right click does.
pub const ITS_MENU: &[Press] = &[Press::Key(Key::Menu), Press::Shift(Key::F10)];

const fn keys(place: Place, presses: &'static [Press], does: &'static str) -> Keys {
    Keys {
        place,
        presses,
        does,
    }
}

/// The views' keys, by place. A persistence view takes the plot's too, but for the edges.
pub static KEYS: Table = Table(&[
    keys(
        PLOT,
        LEFT_RIGHT,
        tr_mark!("move by an eighth of what's shown, or by half with Shift"),
    ),
    keys(
        PLOT,
        &[
            Press::Key(Key::ArrowUp),
            Press::Key(Key::Plus),
            Press::Key(Key::Equals),
        ],
        tr_mark!("zoom in"),
    ),
    keys(
        PLOT,
        &[Press::Key(Key::ArrowDown), Press::Key(Key::Minus)],
        tr_mark!("zoom out"),
    ),
    keys(
        PLOT,
        &[Press::Key(Key::Home)],
        tr_mark!("show the whole capture, and all of every scale"),
    ),
    keys(
        PLOT,
        ENTER,
        tr_mark!(
            "place cursors A and B in the middle. If there's a decoder, select the item at cursor A"
        ),
    ),
    keys(
        PLOT,
        &[Press::Shift(Key::Enter)],
        tr_mark!("place cursor B in the middle, or A if there's none"),
    ),
    keys(
        PLOT,
        &[Press::Typed('.'), Press::Typed(',')],
        tr_mark!("take cursor A to the next edge, or the one before"),
    ),
    keys(
        PLOT,
        &[Press::Typed('>'), Press::Typed('<')],
        tr_mark!("take cursor B to the next edge, or the one before"),
    ),
    keys(PLOT, ESCAPE, tr_mark!("take the cursors away")),
    keys(
        STRIP,
        LEFT_RIGHT,
        tr_mark!("move by a tenth of what's shown, or by all of it with Shift"),
    ),
    keys(STRIP, ENDS, tr_mark!("go to the start, the end")),
    keys(
        STRIP,
        &[
            Press::Key(Key::Plus),
            Press::Key(Key::Equals),
            Press::Key(Key::Minus),
        ],
        tr_mark!("zoom in, out"),
    ),
    keys(TIME, ENTER, tr_mark!("take it")),
    keys(TIME, ESCAPE, tr_mark!("leave it as it was")),
    keys(
        EDGE,
        UP_DOWN,
        tr_mark!("make the row shorter or taller, faster with Shift"),
    ),
    keys(EDGE, ENDS, tr_mark!("the least height, the greatest")),
    keys(EDGE, ENTER, tr_mark!("the usual height")),
    keys(
        EDGE,
        &[
            Press::Typed('.'),
            Press::Typed(','),
            Press::Typed('>'),
            Press::Typed('<'),
        ],
        tr_mark!("take a cursor along that row's edges"),
    ),
    keys(
        SCALE,
        UP_DOWN,
        tr_mark!("move the values, faster with Shift"),
    ),
    keys(
        SCALE,
        &[
            Press::Key(Key::Plus),
            Press::Key(Key::Equals),
            Press::Key(Key::Minus),
        ],
        tr_mark!("zoom them in, out"),
    ),
    keys(SCALE, ENTER, tr_mark!("fit what's in view")),
    keys(
        SCALE,
        &[Press::Key(Key::Home)],
        tr_mark!("show the whole range"),
    ),
    keys(
        ROW,
        UP_DOWN,
        tr_mark!("move the row, with all of its decoder's"),
    ),
    keys(
        GRIP,
        LEFT_RIGHT,
        tr_mark!("move the channel in time, faster with Shift"),
    ),
    keys(
        GRIP,
        UP_DOWN,
        tr_mark!("put it on the row above, the row below"),
    ),
    keys(BAR, LEFT_RIGHT, tr_mark!("trim there, faster with Shift")),
    keys(
        BAR,
        ENDS,
        tr_mark!("put back the start at the start's bar, the end at the end's"),
    ),
    keys(KEPT, LEFT_RIGHT, tr_mark!("move it, faster with Shift")),
    keys(
        KEPT,
        ENDS,
        tr_mark!("put back the start at the start, the end at the end"),
    ),
    keys(
        HEAD,
        LEFT_RIGHT,
        tr_mark!("move the recording in time, or stretch it where it's held, faster with Shift"),
    ),
    keys(DRAG, ESCAPE, tr_mark!("put back what you're dragging")),
    keys(NAME, ENTER, tr_mark!("open its settings")),
    keys(NAME, ITS_MENU, tr_mark!("open its menu")),
    keys(
        VIEW,
        &[Press::Typed('/')],
        tr_mark!("find anything in the recording, or go to a time"),
    ),
    keys(
        VIEW,
        &[Press::Key(Key::M)],
        tr_mark!("show what each channel does from cursor A to B, or put it away"),
    ),
    keys(
        VIEW,
        &[Press::Key(Key::E)],
        tr_mark!("show every pair of edges like the two at A and B, or put them away"),
    ),
    keys(
        SHELF_ANY,
        &[Press::Key(Key::N), Press::Key(Key::P)],
        tr_mark!("go to the next, the one before"),
    ),
    keys(LIST, UP_DOWN, tr_mark!("go through the rows")),
    keys(LIST, PAGES, tr_mark!("go through them a page at a time")),
    keys(LIST, ENDS, tr_mark!("go to the first row, the last")),
    keys(LIST, ENTER, tr_mark!("go to it on the plot")),
    keys(LIST, ITS_MENU, tr_mark!("open its menu")),
    keys(
        NOTES,
        &[Press::Alt(Key::ArrowUp), Press::Alt(Key::ArrowDown)],
        tr_mark!("move the note up, down among those of its file"),
    ),
    keys(CELLS, LEFT_RIGHT, tr_mark!("go from cell to cell")),
    keys(CELLS, ENDS, tr_mark!("go to the first cell, the last")),
    keys(
        CELLS,
        ENTER,
        tr_mark!("go to the part, or bring its stretch into view and open what it holds"),
    ),
    keys(HEADING, ITS_MENU, tr_mark!("open its menu")),
    keys(TEXT, UP_DOWN, tr_mark!("scroll by a line")),
    keys(TEXT, PAGES, tr_mark!("scroll by a page")),
    keys(TEXT, ENDS, tr_mark!("scroll to the start, the end")),
    keys(TABLE, UP_DOWN, tr_mark!("scroll by a row")),
    keys(
        TABLE,
        LEFT_RIGHT,
        tr_mark!("scroll sideways where it is wider than its room"),
    ),
    keys(TABLE, PAGES, tr_mark!("scroll by a page")),
    keys(TABLE, ENDS, tr_mark!("scroll to the start, the end")),
    keys(
        FIND,
        ENTER,
        tr_mark!("go to the next one found, with Shift to the one before"),
    ),
    keys(
        FIND,
        &[Press::Key(Key::ArrowDown)],
        tr_mark!("go into the rows"),
    ),
    keys(FIND, ESCAPE, tr_mark!("empty it, then go back to the plot")),
    keys(LIMIT, UP_DOWN, tr_mark!("move it a step")),
    keys(
        LIMIT,
        ENTER,
        tr_mark!("take what is typed, or with nothing there, none"),
    ),
    keys(LIMIT, ESCAPE, tr_mark!("undo what is typed")),
    keys(
        LEVEL,
        ENTER,
        tr_mark!("time rises and falls to and from it"),
    ),
    keys(LEVEL, ESCAPE, tr_mark!("undo what is typed")),
    keys(MADE, UP_DOWN, tr_mark!("move it a step")),
    keys(MADE, PAGES, tr_mark!("move it ten steps")),
    keys(MADE, ENTER, tr_mark!("take what is typed")),
    keys(
        MADE,
        ESCAPE,
        tr_mark!("undo what is typed, or put the form away"),
    ),
    keys(SHELF, ESCAPE, tr_mark!("go back to the plot")),
    keys(
        SHELF_EDGE,
        UP_DOWN,
        tr_mark!("make the shelf taller or lower, faster with Shift"),
    ),
    keys(SHELF_EDGE, ENTER, tr_mark!("as tall as what it holds")),
    keys(MENU, UP_DOWN, tr_mark!("go through it")),
    keys(MENU, ENTER, tr_mark!("choose")),
    keys(MENU, ESCAPE, tr_mark!("close it")),
    keys(CHOICES, UP_DOWN, tr_mark!("go through it")),
    keys(CHOICES, ENTER, tr_mark!("choose")),
    keys(CHOICES, ESCAPE, tr_mark!("close it")),
    keys(
        FORM,
        ENTER,
        tr_mark!("in a field, do what the form's button does"),
    ),
    keys(
        FORM,
        &[Press::Command(Key::Enter)],
        tr_mark!("the same, in a field of several lines"),
    ),
    keys(FORM, ESCAPE, tr_mark!("cancel")),
]);
