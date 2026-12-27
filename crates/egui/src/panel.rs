//! The side panel: the items of an analysis as a list, and under it the one selected, in full, with
//! a grip between them (`Split`). Its host gives it a fixed width and reserves it while a decode
//! track shows, so selecting an item never narrows the plot under the reader. Where the plot would
//! be left narrower than `Panel::PLOT_AT_LEAST`, the host puts the panel under the plot instead, at
//! a height it reserves, and the panel's parts scroll inside it. Its collapse control sits at the
//! top right, where it stays open or collapsed. In a room too low for both parts, the item selected
//! takes the list's place, from when the reader selects one until they go back to the list.
//!
//! Items | Text at the list's head says what it holds: the items as rows, or their text.
//!
//! The items' rows are in time order, those of an analysis chosen from a dropdown where the panel
//! has several: each its start, its kind while more than one kind is shown, its label and, where it
//! holds a condition, a mark. Its Kinds button opens a list of the kinds, filtered as the reader
//! types, each ticked while the list shows it, and "marked only", which shows the items holding a
//! condition alone. A row the pointer rests on lights its span, and a click selects it. An item
//! selected elsewhere is brought into sight in the list, which stays as it is where it shows it
//! already. Its ⋯ menu copies the rows shown, a row a line, the columns tab-separated
//! (`Row::tabbed`). Where a decode view gives the panel what it can list (`spans`), the list is of
//! the window, or from its "Items over" dropdown of the graph's selection, the span from the host's
//! cursor A to its B, or the selected session: the decode decodes that span for the list alone,
//! whatever the plot shows, and the list says how far it has come, that it waits for the pass to
//! count the span, or that the span holds more items than it lists. With something typed in its
//! Find box, the list shows what matches that in place of the window's items: over the whole
//! capture, or over the span it lists. The line over the rows says how many there are and how far
//! the decode has looked.
//!
//! The text joins the bytes of an analysis whose schema declares a kind's text, chosen from a
//! dropdown where several do, into lines, each after its start: a line ends at a newline, shown as
//! `\n` with a carriage return before it dropped, or wraps at `LINE_AT_MOST` characters. Any other
//! byte that is not printable shows as an escape, `\r`, `\t` or `\x15`, and a value the decoder
//! could not know as ·: characters a host's fonts all hold. The character under the pointer lights
//! its item's span, and a click selects that item. Its ⋯ menu copies the lines, each after its
//! start. Where the tracks count the window's items rather than hold them, a decode view has the
//! window decoded for the text alone, as a span is for the list. With nothing selected the text has
//! all of the room.
//!
//! The item selected shows its fullest label, its time and duration, its status and its citation;
//! then its unspanned fields flat, its spanned fields as sections that open to their span and bits,
//! the values it could not know as one sentence for each reason, its links, and among them the
//! items in the analyses stacked on its own that read it, by title, which select them. Under it,
//! fixed where they are pressed, previous and next step to the items of its kind before and after
//! it, and a ⋯ menu copies the citation or what the part shows as text, or zooms to the item.
//! Pointing at a section, the heading, a link or a reader lights its span, which the host passes to
//! its tracks and graph. With nothing selected, a line says how to select something.
//!
//! Its keys are the web view's. The list is one Tab stop, a list box: ↑ ↓ PageUp PageDown Home End
//! move its active row, from the selected item's row where none is active, stopping at either end,
//! and Enter selects the active row as a click does; its rows take clicks, not the focus. The text
//! is one Tab stop too, which the same keys scroll. In a decode view, Escape in the panel gives the
//! plot the focus, unless it closes a popup or menu there or empties the Find box.
//!
//! The panel holds the decode's results alone: the decoders are set in the decoder dialog, which a
//! track's name and the host's menu open (`Decode::menu`). With nothing decoded, it says how to add
//! a decoder.
//!
//! The panel keeps its own reading of each analysis's store and draws from that, so a selection, a
//! filter or another analysis chosen costs a few lookups, however many items the store holds. Each
//! frame it takes in what the store's change log says changed. A store it has not read, or one
//! whose log no longer reaches back to where it read, it reads `READ_AT_MOST` ids a frame, shared
//! between the analyses. Until it has read a store through, the list and the text say so in place
//! of their rows, an item's previous waits until the reading has passed it, and the item selected
//! says what it shows may be missing.

use std::collections::BTreeSet;
use std::ops::Range;

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Align, Align2, Button, CollapsingHeader, Color32, ComboBox, CornerRadius, EventFilter,
    FontFamily, Frame, Grid, Key, Label, Layout, Margin, Painter, Popup, Pos2, Rect, Response,
    RichText, Role, ScrollArea, Sense, Shape, Stroke, TextEdit, Ui, UiBuilder, Widget, WidgetInfo,
    WidgetText, pos2, vec2,
};
use escapement_tickwave_decode::{Id, Item, KindId, Schema, Span, Store, Tick};
use escapement_tickwave_present::decoding::{
    Finding, Listing, SpanFor, list_empty, span_says, text_empty,
};
use escapement_tickwave_present::find::{Match, Query};
use escapement_tickwave_present::selected::{self, Panelled, Selected, span_of};
use escapement_tickwave_present::{
    self as present, Found, Index, Labels, Line, Row, Shown, named_texts, text_file, wrapped,
};
use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::readouts::format_interval;

use crate::keys::{self, KEYS};
use crate::modal::{button_height, words_font};
use crate::palette::Palette;
use crate::split::Split;
use crate::state::Step;

pub mod pick;

pub use escapement_tickwave_present::{LINE_AT_MOST, READ_AT_MOST};

/// The collapse control's size.
const CONTROL: f32 = 24.0;
/// The least height of a row of the list; one is as tall as the host's buttons.
const ROW: f32 = 18.0;
/// A line of the text's height.
const LINE: f32 = 20.0;
/// The room at the sides of what the panel holds and over and under its controls, where the panel
/// has the host's own room, and beside or under a plot.
const ROOM: [(f32, f32); 2] = [(12.0, 10.0), (4.0, 4.0)];
/// The least width of the Find box, under which it has a row of its own.
const FIND: f32 = 96.0;
/// What the Find box takes, as its tip says.
const FIND_TAKES: &str = "Items side by side that hold these words, such as 0x1A 0x20. \
                          \"Text\" in quotes is its bytes.";

/// One analysis as the panel reads it: its id, which its items' citations name it by, its name,
/// its schema, the labels its track draws it with, its store, the analysis it is stacked on, by
/// its index among the panel's, and the map that places its items' ticks on the recording's axis.
/// An analysis keeps its place among them: the panel's reading of the store at a place is kept
/// between frames.
pub struct Analysis<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub schema: &'a Schema,
    pub labels: &'a Labels,
    pub store: &'a Store,
    pub reads: Option<usize>,
    pub map: Mapping,
}

/// Where a list row's columns start, from its left: the kind's where it has one, and the label's.
#[derive(Clone, Copy)]
struct Columns {
    kind: Option<f32>,
    label: f32,
}

/// What the panel says where a change of the decoders, or of the moves the recording is read with,
/// leaves no item where the one selected was.
const GONE: &str = "The change leaves no such item here.";

/// What the panel says in the place of an item selected.
const NONE_SELECTED: &str = "Click an item in the list or on its track.";

/// What a key in the list asked: the active row moved to this row, or this row selected.
enum Listed {
    Move(usize),
    Pick(usize),
    Menu(usize),
}

/// Whether the item `item` of the menu `ui` is in was chosen this frame, which closes the menu:
/// egui's own closes on a click alone, and stays open where a key presses an item. `Decode::menu`'s
/// items do so, and a host's beside them can.
pub fn menu_item(ui: &mut Ui, enabled: bool, item: impl Widget) -> bool {
    let clicked = ui.add_enabled(enabled, item).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

/// Lays out what `add` does as controls joined at their edges, on one row.
pub fn joined<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        // Two edges between them are one.
        ui.spacing_mut().item_spacing.x = -1.0;
        add(ui)
    })
    .inner
}

/// The corners of a joined control: rounded at the end it is at, the `first` or the last.
pub fn end(ui: &Ui, first: bool) -> CornerRadius {
    let r = ui.visuals().widgets.inactive.corner_radius;
    match first {
        true => CornerRadius { ne: 0, se: 0, ..r },
        false => CornerRadius { nw: 0, sw: 0, ..r },
    }
}

/// Two joined buttons, one of them on: the second where `second` says so, else the first. The
/// second pressed again goes back to the first. Both are off where `second` says why.
pub fn either(ui: &mut Ui, words: [&str; 2], second: Result<&mut bool, &str>) {
    let on = second.as_deref().copied();
    let pressed = joined(ui, |ui| {
        [false, true].map(|this| {
            let button = Button::selectable(on == Ok(this), words[usize::from(this)])
                .frame_when_inactive(true)
                .corner_radius(end(ui, !this));
            let button = ui.add_enabled(on.is_ok(), button);
            match on {
                Ok(_) => button.clicked(),
                Err(why) => button.on_disabled_hover_text(*why).clicked(),
            }
        })
    });
    if let Ok(second) = second {
        *second = !pressed[0] && (*second ^ pressed[1]);
    }
}

/// The List's key this frame, from row `at` (the active row, else the selected item's), of
/// `total`, `shown` of them in view: ↑ ↓ a row, PageUp PageDown a page (the rows shown less one, at
/// least one), Home End the first and last, all held to the list's ends; ↑ and ↓ from none go to
/// the first. Enter selects `at`, or from none the first, and the keys for its menu open that.
fn list_key(ui: &Ui, at: Option<usize>, total: usize, shown: usize) -> Option<Listed> {
    let last = total.checked_sub(1)?;
    let page = shown.saturating_sub(1).max(1);
    let (key, _) = KEYS.taken(ui.ctx(), keys::LIST).first().copied()?;
    let to = match key {
        Key::ArrowDown => at.map_or(0, |k| k + 1),
        Key::ArrowUp => at.map_or(0, |k| k.saturating_sub(1)),
        Key::PageDown => at.map_or(page - 1, |k| k + page),
        Key::PageUp => at.map_or(0, |k| k.saturating_sub(page)),
        Key::Home => 0,
        Key::End => last,
        Key::Menu | Key::F10 => return Some(Listed::Menu(at.unwrap_or(0))),
        _ => return Some(Listed::Pick(at.unwrap_or(0))),
    };
    Some(Listed::Move(to.min(last)))
}

/// The colours of a row of a list.
struct Inks {
    words: Color32,
    quiet: Color32,
    mark: Color32,
}

impl Inks {
    /// Draws the ground of the row at `rect`, one that is `on` or washed, and gives its colours.
    fn of(p: &Palette, ui: &Ui, painter: &Painter, rect: Rect, (on, washed): (bool, bool)) -> Self {
        if on {
            painter.rect_filled(rect, 0.0, p.ink);
            let ground = ui.visuals().panel_fill;
            return Self {
                words: ground,
                quiet: ground,
                mark: ground,
            };
        }
        if washed {
            painter.rect_filled(rect, 0.0, p.wash);
        }
        let hair = Stroke::new(1.0, p.hair.gamma_multiply(0.6));
        painter.hline(rect.x_range(), rect.bottom() - 0.5, hair);
        Self {
            words: p.ink,
            quiet: p.ink_2,
            mark: p.attention_ink,
        }
    }
}

/// `words` with one of the signs ⋯, ◂, ▸ and ▾, which not every host's own font has: in monospace
/// where it lacks one, so that no box is drawn.
fn signed(ui: &Ui, words: impl Into<String>) -> WidgetText {
    let words = words.into();
    let mut font = words_font(ui);
    let (has, height) = ui.fonts_mut(|f| (f.has_glyphs(&font, &words), f.row_height(&font)));
    if has {
        return words.into();
    }
    font.family = FontFamily::Monospace;
    let text = RichText::new(words).font(font);
    text.line_height(Some(height)).into()
}

/// The button that goes back to what a part has the place of: `to`, "list".
pub fn back_to(ui: &mut Ui, to: &str) -> Response {
    ui.add(Button::new(signed(ui, format!("◂ Back to the {to}"))))
}

/// The dropdown of the analyses to choose from, by their `names`, `now` the one chosen: another the
/// reader chose. None where there is only the one.
fn choose_analysis<T: Copy + PartialEq>(
    ui: &mut Ui,
    salt: &str,
    names: &[(T, &str)],
    now: T,
) -> Option<T> {
    if names.len() < 2 {
        return None;
    }
    let mut to = now;
    let says = names.iter().find(|(of, _)| *of == now).map(|(_, n)| *n);
    ComboBox::from_id_salt(salt)
        .selected_text(says.unwrap_or_default())
        .show_ui(ui, |ui| {
            for (of, name) in names {
                ui.selectable_value(&mut to, *of, *name);
            }
        })
        .response
        .widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, "Analysis"));
    (to != now).then_some(to)
}

/// What the list lists: the window, as the tracks draw it, or a span decoded for it alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Over {
    Window,
    Selection,
    Cursors,
    Item,
}

/// A span the List lists in place of the window.
#[derive(Clone, Debug)]
pub(crate) struct Spanned {
    over: Over,
    /// What the dropdown names it by while its item is no longer selected: "In the session".
    words: String,
    /// On the axis.
    axis: Range<i64>,
    /// The analysis it was decoded for, by its place.
    pub(crate) lane: usize,
    /// The panel's reading of its items.
    index: Index,
}

/// What the Find box asks the decode for: a query over a span of the axis, among the items of the
/// analysis at place `lane`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Sought {
    pub query: Query,
    pub lane: usize,
    pub axis: Range<i64>,
}

/// The rows the List shows: items of a store, or what the Find box finds.
enum Rows<'s> {
    Items(Shown<'s>, &'s Store),
    Found(Vec<&'s Match>),
}

/// One of them: the item it selects, the span it lights, and what it reads.
struct Written {
    id: Id,
    span: Span,
    row: Row,
}

/// What a menu on a row is of: the item's words, as its box's, or all a row of the Find box's says;
/// and the ends of what it names, the last where that is recorded.
pub(crate) type Told = (String, Tick, Option<Tick>);

impl Rows<'_> {
    /// Row `k` of analysis `an`'s items, for its menu.
    fn told(&self, k: usize, an: &Analysis<'_>) -> Option<Told> {
        match self {
            Self::Items(_, store) => {
                let items = store.items();
                let i = items.get(&self.id(k)?)?;
                let label = present::label(an.schema, an.labels, items, i);
                Some((label, i.start, i.recorded_end()))
            }
            Self::Found(found) => {
                let m = found.get(k)?;
                Some((m.says.clone(), m.start, m.end))
            }
        }
    }

    fn len(&self) -> usize {
        match self {
            Self::Items(shown, _) => shown.len(),
            Self::Found(found) => found.len(),
        }
    }

    /// The item that row `k` selects.
    fn id(&self, k: usize) -> Option<Id> {
        match self {
            Self::Items(shown, _) => shown.rows(k..k + 1).first().copied(),
            Self::Found(found) => found.get(k).map(|m| m.id),
        }
    }

    /// The row that selects item `id`.
    fn place(&self, id: Id) -> Option<usize> {
        match self {
            Self::Items(shown, _) => shown.row(id),
            Self::Found(found) => found.iter().position(|m| m.id == id),
        }
    }

    /// Rows `range`, each with its place, of analysis `an`'s items; `kinds` where they name them.
    fn written(
        &self,
        range: Range<usize>,
        an: &Analysis<'_>,
        timebase: Ratio,
        kinds: bool,
    ) -> Vec<(usize, Written)> {
        let span = |start, end: Option<Tick>| Span {
            start,
            end: end.unwrap_or(start),
        };
        match self {
            Self::Items(shown, store) => {
                let items = store.items();
                let ids = range.clone().zip(shown.rows(range));
                ids.filter_map(|(k, id)| {
                    let i = items.get(&id)?;
                    let row = Row::of(an.schema, an.labels, items, i, &an.map, timebase, kinds);
                    let span = span(i.start, i.end);
                    Some((k, Written { id, span, row }))
                })
                .collect()
            }
            Self::Found(found) => {
                let of = range.clone().zip(&found[range]);
                of.map(|(k, m)| {
                    let row = m.row(an.schema, &an.map, timebase, kinds);
                    let (id, span) = (m.id, span(m.start, m.end));
                    (k, Written { id, span, row })
                })
                .collect()
            }
        }
    }
}

/// The window decoded for the Text, where the tracks count its items.
#[derive(Clone, Debug)]
pub(crate) struct Texted {
    /// On the axis.
    axis: Range<i64>,
    /// The analysis, by its place.
    lane: usize,
    /// Whether the decode was asked for it: once the window has stood for a frame.
    asked: bool,
    /// The decode refused it.
    pub(crate) refused: bool,
    /// The panel's reading of its items.
    index: Index,
    /// The text of the window before, drawn until this one's is read.
    before: Option<Index>,
}

/// What the List can list besides the window, and where the span it lists stands: what a decode
/// view gives the panel for the List's "Items over" dropdown (`Panel::spans`).
pub(crate) struct Spans<'a> {
    /// The window the graph draws, on the axis: the List lists the items that meet it.
    pub window: Range<i64>,
    /// The selected item as the window's decode holds it, its summaries looked in too
    /// (`Running::item_in`).
    pub held: Option<&'a Item>,
    /// The graph's selection, on the axis.
    pub selection: Option<Range<i64>>,
    /// From the host's cursor A to its B, on the axis, where it has both apart.
    pub cursors: Option<Range<i64>>,
    /// The selected item, where it is a summary with a length: its kind's name, and its span on
    /// the axis.
    pub item: Option<(String, Range<i64>)>,
    /// The tab a span is decoded for (`Running::list_tab`), where that stands (`Running::listed`),
    /// and its analysis's items over it once decoded (`Running::listed_store`).
    pub tab: Option<SpanFor>,
    pub listing: Option<Listing>,
    pub store: Option<&'a Store>,
    /// The most items a span may hold (`Running::list_at_most`).
    pub at_most: u64,
    /// Whether the window counts each analysis's items rather than holding them, by its place.
    pub counted: &'a [bool],
    /// The recording has grown since it was decoded, and the window goes on past what was.
    pub behind: bool,
    /// What the List and the Text say in place of nothing, of each analysis whose decoder stopped
    /// before the window's end, by its place, and of the span's before that ends
    /// (`Running::stopped_before`).
    pub stopped: Vec<Option<String>>,
    pub span_stopped: Option<String>,
    /// The Find box's find, the line over its rows for as many as show of it
    /// (`Running::find_line`), and why it looked no further (`Running::find_short`).
    pub finding: Option<&'a Finding>,
    pub find_line: &'a dyn Fn(usize) -> Option<String>,
    pub find_short: Option<String>,
    /// What the box asked of the decode this frame: to find that, or with none, to let its find go.
    pub find: &'a mut Option<Option<Sought>>,
    /// What a tab asked of the decode this frame: a span of an analysis's chain decoded for it, or
    /// with none, the span decoded let go. A span the decode refuses puts the List back on the
    /// window (`PanelState::span`).
    pub ask: &'a mut Option<Option<(SpanFor, usize, Range<i64>)>>,
    /// Whether previous, then next, may look past the window from the selected item, where the
    /// window's items hold none that way (`Decode::can_step`).
    pub beyond: [bool; 2],
    /// Whether the selected item comes from a provisional window.
    pub selected_provisional: bool,
    /// Previous or next pressed in the Selected tab this frame, which the decode view takes
    /// (`Decode::step`) in place of the panel's own step among the window's items.
    pub step: &'a mut Option<Step>,
    /// The plot, which Escape in the panel gives the focus.
    pub back: egui::Id,
}

/// A region that scrolls, `role` named `name`: one Tab stop, which keeps the arrow keys while it has
/// the focus. `add` is given its id and whether it has the focus, and says whether a press on a row
/// of it gives it the focus.
fn region<R>(
    ui: &mut Ui,
    salt: impl egui::AsIdSalt,
    (role, name): (Role, &str),
    add: impl FnOnce(&mut Ui, egui::Id, bool) -> (bool, R),
) -> R {
    let region = UiBuilder::new()
        .id_salt(salt)
        .sense(Sense::focusable_noninteractive())
        .accessibility_role(role);
    let shown = ui.scope_builder(region, |ui| {
        let id = ui.unique_id();
        let focused = ui.memory(|m| m.has_focus(id));
        if focused {
            let filter = EventFilter {
                vertical_arrows: true,
                ..EventFilter::default()
            };
            ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
        }
        add(ui, id, focused)
    });
    let (pressed, inner) = shown.inner;
    let r = &shown.response;
    r.widget_info(|| WidgetInfo::labeled(role, true, name));
    // After the region's own response, which a press on a row, not on it, lets go of the focus.
    if pressed {
        r.request_focus();
    }
    inner
}

/// Text to save after the panel has drawn, and the name it offers: the list's rows as
/// `<analysis id>.tsv`, the text's lines as `<analysis id>.txt`
/// (`<analysis id>-<kind>.txt` where it has more than one kind of text), the selected item as
/// `<analysis id>-item.txt`; `items.tsv`, `text.txt` and `item.txt` where no id names the analysis.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Export {
    pub filename: String,
    pub text: String,
}

/// An export's name: `ending` after analysis `id`, or `alone` where it has no id.
fn export_name(id: &str, ending: &str, alone: &str) -> String {
    match id.is_empty() {
        true => alone.to_owned(),
        false => format!("{id}{ending}"),
    }
}

enum Output {
    Copy,
    Save,
}

impl Output {
    fn write(
        self,
        ctx: &egui::Context,
        export: &mut Option<Export>,
        filename: String,
        text: String,
    ) {
        match self {
            Self::Copy => ctx.copy_text(text),
            Self::Save => *export = Some(Export { filename, text }),
        }
    }
}

/// What the reader pointed at in the panel this frame: the span under the pointer, and the item
/// pressed, by its analysis's place.
#[derive(Default)]
struct Pointed {
    lit: Option<Span>,
    go: Option<(usize, Id)>,
}

/// What the panel shows and keeps between frames. Its host owns it, as it owns a graph's
/// `ViewState`: it passes the selection to its tracks, sets it from `Track::clicked`, and passes
/// `lit` to its tracks and graph.
#[derive(Clone, Debug, Default)]
pub struct PanelState {
    /// The item selected, by the index of its analysis. The panel's previous, next, link,
    /// "read as" and list controls set it too.
    pub selected: Option<(usize, Id)>,
    /// That item as the window's decode last held it, which the panel shows once it no longer does.
    kept: Option<Kept>,
    /// The item selected is in the list's place, where the panel is too low for both: from when the
    /// reader selects one until they go back.
    pub(crate) in_front: bool,
    /// The list's place holds the items' text, not their rows.
    pub text: bool,
    /// The room the item selected has under the list.
    pub split: Split,
    /// The height of the list's head, as it was last laid out.
    head: f32,
    /// The analysis listed, by index; None for the selected item's, else the first.
    pub listed: Option<usize>,
    /// The text shown, by its analysis's index and its kind; None for the selected
    /// item's kind where it reads as text, else its analysis's first, else the first of all.
    pub texted: Option<(usize, KindId)>,
    /// Collapsed to its control, by the reader.
    pub collapsed: bool,
    /// What the pointer rests on in the panel this frame: its span on the items' timeline.
    pub lit: Option<Span>,
    /// The kinds the list leaves out, by analysis.
    hidden: BTreeSet<(usize, KindId)>,
    /// The list shows only items holding a condition.
    conditions: bool,
    list: ListView,
    /// The item the panel selected this frame is a row of the list.
    pub(crate) from_list: bool,
    /// The text's offset and its view's height, as it last drew.
    text_view: (f32, f32),
    /// The focus was in the panel as the last frame ended. egui lets go of the focus as Escape
    /// comes, so the frame Escape comes in reads where it was.
    focus_in: bool,
    /// A change of the decoders or the moves left no item where the one selected was: the panel
    /// says so (`GONE`) until another is selected.
    pub(crate) gone: bool,
    /// Each analysis's store as the panel has read it, by its place.
    indexes: Vec<Index>,
    /// The frame it last read them in: a frame of several passes reads once.
    read_at: Option<u64>,
    /// The span the List lists in place of the window, where it lists one.
    pub(crate) span: Option<Spanned>,
    /// What is typed in the List's Find box, and what the decode was last asked to find for it.
    find: String,
    sought: Option<Sought>,
    /// Why the decode didn't look for it.
    pub(crate) unsought: Option<String>,
    /// The find is one just asked for: its rows start from their top.
    find_fresh: bool,
    /// The focus was in the Find box as the last frame ended, as `focus_in` has it of the panel.
    find_focused: bool,
    /// The window as decoded for the Text, while that tab shows and the tracks count its items.
    pub(crate) windowed: Option<Texted>,
    /// The reader asked to zoom to the selected item; its host takes it.
    pub(crate) frame: bool,
    /// Where the reader asked for a menu on the selected item in the List this frame, and what its
    /// row is of (`Rows::told`).
    pub(crate) menu: Option<(Pos2, Told)>,
    export_enabled: bool,
    export: Option<Export>,
}

/// The list as it last drew.
#[derive(Clone, Debug, Default)]
struct ListView {
    /// Which analysis's, and whether it was of a find.
    of: (usize, bool),
    /// Its scroll's offset and its view's height.
    offset: f32,
    height: f32,
    /// The selected item's row: the item, and its place.
    scrolled: Option<((usize, Id), usize)>,
    /// The active row, which its keys move, by its analysis and item; none until they do.
    active: Option<(usize, Id)>,
}

/// An item, and what the panel shows of it.
#[derive(Clone, Debug)]
struct Kept {
    at: (usize, Id),
    item: Item,
    sel: Selected,
}

impl PanelState {
    /// Item `at`, where it is the one selected and a window's decode has held it since.
    pub(crate) fn kept(&self, at: (usize, Id)) -> Option<&Item> {
        (self.kept.as_ref()).filter(|k| k.at == at).map(|k| &k.item)
    }

    /// Selects item `at` as the reader does, which shows it.
    pub(crate) fn pick(&mut self, at: (usize, Id)) {
        self.selected = Some(at);
        self.in_front = true;
    }

    /// Show file export commands when the host can save an export.
    pub fn enable_export(&mut self, enabled: bool) {
        self.export_enabled = enabled;
    }

    pub fn take_export(&mut self) -> Option<Export> {
        self.export.take()
    }

    fn output_menu(&self, ui: &mut Ui, copy: &str, save: &str) -> Option<Output> {
        if menu_item(ui, true, Button::new(copy)) {
            return Some(Output::Copy);
        }
        (self.export_enabled && menu_item(ui, true, Button::new(save))).then_some(Output::Save)
    }

    /// The items of `id`'s kind just before and after it, as the panel's index of analysis `a`'s
    /// store holds them (`Index::neighbours`).
    pub(crate) fn neighbours(&self, (a, id): (usize, Id)) -> (Option<Id>, Option<Id>) {
        self.indexes
            .get(a)
            .map_or((None, None), |i| i.neighbours(id))
    }

    /// Lets go of what it read of each analysis and what it selected: for analyses bound anew,
    /// whose places no longer hold the same ones. What the Find box holds is looked for again.
    pub(crate) fn forget(&mut self) {
        *self = PanelState {
            find: std::mem::take(&mut self.find),
            text: self.text,
            split: self.split,
            head: self.head,
            in_front: self.in_front,
            collapsed: self.collapsed,
            export_enabled: self.export_enabled,
            export: self.export.take(),
            ..PanelState::default()
        };
    }
}

/// Where a panel is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Seat {
    /// Beside the plot, this wide when open.
    Beside(f32),
    /// Under the plot, this tall when open.
    Under(f32),
    /// All of the room it's given, open: whether it shows is its host's.
    Filling,
    /// Not shown, and only read.
    Unseen,
}

/// The side panel, `width` points wide when open.
pub struct Panel<'a> {
    palette: &'a Palette,
    state: &'a mut PanelState,
    analyses: &'a [Analysis<'a>],
    seat: Seat,
    timebase: Ratio,
    /// The recording's length, in the axis's ticks: as wide as an item's time gets.
    length: i64,
    /// What the List can list besides the window.
    spans: Option<Spans<'a>>,
}

impl<'a> Panel<'a> {
    /// The width a collapsed panel keeps beside the plot, and the height it keeps under it: its
    /// control's.
    pub const COLLAPSED: f32 = CONTROL;
    /// The least width a plot keeps beside an open panel, in points.
    pub const PLOT_AT_LEAST: f32 = 480.0;

    /// How wide a panel is beside a plot, of the `available` points they share: a third, from 360
    /// to 480, as the web view's is.
    pub fn width_beside(available: f32) -> f32 {
        (available / 3.0).round().clamp(360.0, 480.0)
    }

    /// `timebase` gives the ticks of the recording's axis, which each analysis's map places its
    /// items on.
    pub fn new(
        palette: &'a Palette,
        state: &'a mut PanelState,
        analyses: &'a [Analysis<'a>],
        width: f32,
        timebase: Ratio,
    ) -> Self {
        Self {
            palette,
            state,
            analyses,
            seat: Seat::Beside(width),
            timebase,
            length: i64::MAX / 2,
            spans: None,
        }
    }

    /// The recording's length, in the axis's ticks: the rows keep room for a time that long.
    pub(crate) fn length(mut self, ticks: i64) -> Self {
        self.length = ticks;
        self
    }

    /// What the List can list besides the window, for its "Items over" dropdown.
    pub(crate) fn spans(mut self, spans: Spans<'a>) -> Self {
        self.spans = Some(spans);
        self
    }

    /// Whether a panel `width` wide fits beside a plot in `available` points; if not, a host puts
    /// it under the plot with `under`.
    pub fn fits_beside(available: f32, width: f32) -> bool {
        available >= width + Self::PLOT_AT_LEAST
    }

    /// The panel under the plot: the whole width, `height` points tall when open and its control's
    /// row collapsed. Its parts scroll inside it.
    pub fn under(self, height: f32) -> Self {
        self.seat(Seat::Under(height))
    }

    pub(crate) fn seat(mut self, seat: Seat) -> Self {
        self.seat = seat;
        self
    }

    /// Reads the stores and keeps the item selected with nothing drawn, so a step from it works
    /// while the panel isn't shown.
    pub(crate) fn take_in(mut self, ctx: &egui::Context) {
        self.read(ctx);
        self.keep();
        (self.state.focus_in, self.state.find_focused) = (false, false);
    }

    /// The height a host reserves under its plot for a panel `height` tall when open, as `state`
    /// has it.
    pub fn reserved_height(state: &PanelState, height: f32) -> f32 {
        Self::reserved(state, height)
    }

    /// Whether its parts show: a host's own panel is put away by not drawing it.
    fn open(&self) -> bool {
        self.seat == Seat::Filling || !self.state.collapsed
    }

    /// The control at the top right of the panel at `rect`, where it stays open or collapsed.
    fn collapse(&mut self, ui: &mut Ui, control: Rect) {
        let (sign, hint) = if self.state.collapsed {
            ("⇤", "Open the panel")
        } else {
            ("⇥", "Collapse the panel")
        };
        let toggle = ui.put(control, Button::new(self.text(sign)).frame(false));
        if toggle.on_hover_text(hint).clicked() {
            self.state.collapsed = !self.state.collapsed;
            // Put away, a span decoded for it is let go.
            if self.state.collapsed {
                self.let_text_go();
            }
            if self.state.collapsed
                && self.state.span.take().is_some()
                && let Some(spans) = self.spans.as_mut()
            {
                *spans.ask = Some(None);
            }
        }
    }

    /// The panel's edge where it meets the capture, `rect` its own room.
    fn edge(&self, ui: &Ui, rect: Rect) {
        let hair = Stroke::new(1.0, self.palette.hair);
        let painter = ui.painter();
        match self.seat {
            Seat::Beside(_) => {
                let x = rect.left() - ui.spacing().item_spacing.x;
                painter.vline(x, rect.y_range(), hair);
            }
            _ => _ = painter.hline(rect.x_range(), rect.top(), hair),
        }
    }

    /// The room at the sides of what the panel holds, and over and under its controls.
    fn room(&self) -> (f32, f32) {
        ROOM[usize::from(self.seat != Seat::Filling)]
    }

    /// The item a control in the panel whose response is `response` selected this frame, by the
    /// index of its analysis: previous, next, a link, a reader's "select it", or a List or Text
    /// row. A host brings it into view where its plot does not show it; a click on a track, whose
    /// item the plot shows, moves nothing.
    pub fn went(response: &Response) -> Option<(usize, Id)> {
        (response.ctx)
            .data(|d| d.get_temp::<Option<(usize, Id)>>(response.id))
            .flatten()
    }

    /// The width a host reserves for a panel `width` wide when open, as `state` has it.
    pub fn reserved(state: &PanelState, width: f32) -> f32 {
        if state.collapsed {
            Self::COLLAPSED
        } else {
            width
        }
    }

    /// A tick of analysis `a`'s items' timeline as a time on the recording's axis, to the axis's
    /// resolution.
    fn time(&self, a: usize, t: Tick) -> String {
        present::time(&self.analyses[a].map, self.timebase, t)
    }

    fn text(&self, t: impl Into<String>) -> RichText {
        RichText::new(t)
            .font(self.palette.labels.clone())
            .color(self.palette.ink)
    }

    fn quiet(&self, t: impl Into<String>) -> RichText {
        RichText::new(t)
            .font(self.palette.labels.clone())
            .color(self.palette.ink_2)
    }

    /// What the panel says in words, in the host's own font.
    fn words(&self, t: impl Into<String>) -> RichText {
        RichText::new(t).color(self.palette.ink_2)
    }

    /// A part of the panel with its room around it.
    fn roomy(&self) -> Frame {
        let (sides, over) = self.room();
        Frame::new().inner_margin(Margin::symmetric(sides as i8, over as i8))
    }

    /// What a part of the panel says in place of what it would hold.
    fn note(&self, ui: &mut Ui, words: impl Into<String>) {
        self.roomy().show(ui, |ui| ui.label(self.words(words)));
    }

    /// A ⋯ button, called `name`, and its menu.
    fn more(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) {
        let more = ui
            .menu_button(signed(ui, "⋯"), add)
            .response
            .on_hover_text(name);
        ui.ctx()
            .accesskit_node_builder(more.id, |n| n.set_label(name));
    }

    /// The list's head, over a rule: a row of Items | Text, what `first` lays out after them and
    /// from its end the ⋯ menu called `name`, which copies as `copy` says and saves as `save` does;
    /// then what `rest` lays out. What was asked of the menu, and what `rest` gave.
    fn head<R>(
        &mut self,
        ui: &mut Ui,
        [name, copy, save]: [&str; 3],
        first: impl FnOnce(&mut Self, &mut Ui),
        rest: impl FnOnce(&mut Self, &mut Ui) -> R,
    ) -> (Option<Output>, R) {
        let ground = ui.painter().add(Shape::Noop);
        let from = ui.cursor().min;
        let shown = self.roomy().show(ui, |ui| {
            let gap = ui.ctx().global_style().spacing.item_spacing.y;
            ui.spacing_mut().item_spacing.y = gap;
            let mut output = None;
            let mut row = ui.available_rect_before_wrap();
            if self.seat != Seat::Filling {
                // The collapse control stands at the end.
                row.max.x -= CONTROL;
            }
            row.max.y = row.top() + button_height(ui);
            let row = UiBuilder::new()
                .max_rect(row)
                .layout(Layout::left_to_right(Align::Center));
            ui.scope_builder(row, |ui| {
                either(ui, ["Items", "Text"], Ok(&mut self.state.text));
                first(self, ui);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    Self::more(ui, name, |ui| {
                        output = self.state.output_menu(ui, copy, save);
                    });
                });
            });
            (output, rest(self, ui))
        });
        let at = Rect::from_min_max(from, pos2(ui.max_rect().right(), ui.cursor().top()));
        let hair = Stroke::new(1.0, self.palette.hair);
        ui.painter().set(
            ground,
            Shape::Vec(vec![
                Shape::rect_filled(at, 0.0, self.palette.raised),
                Shape::hline(at.x_range(), at.bottom() - 0.5, hair),
            ]),
        );
        shown.inner
    }

    /// Whether the item selected shows in place of the list, in `room` points.
    fn alone(&self, room: f32) -> bool {
        let shows = self.state.in_front && self.state.selected.is_some();
        shows && !Split::fits(room - self.state.head)
    }

    /// What is left of `room` under the list's head, which `ui` has laid out: the list's part, and
    /// where there is the room for it, the part of the item selected.
    fn parts(&mut self, ui: &Ui, room: Rect) -> (Rect, Option<Rect>) {
        let left = room.with_min_y(ui.cursor().top().min(room.bottom()));
        self.state.head = left.top() - room.top();
        if self.alone(room.height()) {
            // Before the head was laid out there was room for both.
            ui.ctx()
                .request_discard("the item selected has no room under the list");
            ui.ctx().request_repaint();
        }
        // The text has all of it while the other part would say nothing.
        let says = !self.state.text || self.state.selected.is_some() || self.state.gone;
        let ground = ui.visuals().panel_fill;
        let (list, item) = match says && Split::fits(left.height()) {
            true => {
                let name = "Height of the item selected";
                let (list, item) = self.state.split.show(ui, self.palette, left, name);
                (list, Some(item))
            }
            false => (left, None),
        };
        ui.painter().rect_filled(list, 0.0, ground);
        (list, item)
    }

    /// `ui`'s child at `at`, which it doesn't draw past, its rows touching.
    fn within(ui: &mut Ui, at: Rect) -> Ui {
        let layout = Layout::top_down(Align::Min);
        let mut ui = ui.new_child(UiBuilder::new().max_rect(at).layout(layout));
        ui.shrink_clip_rect(at);
        ui.spacing_mut().item_spacing.y = 0.0;
        ui
    }

    fn figures(&self, t: impl Into<String>) -> RichText {
        RichText::new(t)
            .font(self.palette.figures.clone())
            .color(self.palette.ink)
    }

    /// Takes in what each analysis's store changed, then reads on where an index is behind, all
    /// of them `READ_AT_MOST` ids a frame at most. While one is behind, the panel asks for another
    /// frame.
    fn read(&mut self, ctx: &egui::Context) {
        let frame = ctx.cumulative_frame_nr();
        if self.state.read_at == Some(frame) {
            return;
        }
        self.state.read_at = Some(frame);
        let n = self.analyses.len();
        self.state.indexes.resize_with(n, Index::default);
        // An equal share each, then what those with less to read left to those still behind.
        let mut left = READ_AT_MOST;
        let share = (left / n.max(1)).max(1);
        for (index, an) in self.state.indexes.iter_mut().zip(self.analyses) {
            left -= index.step(an.store, an.schema, an.reads.is_some(), share.min(left));
        }
        for (index, an) in self.state.indexes.iter_mut().zip(self.analyses) {
            if left == 0 {
                break;
            }
            if !index.current() {
                left -= index.step(an.store, an.schema, an.reads.is_some(), left);
            }
        }
        let mut behind = self.state.indexes.iter().any(|i| !i.current());
        // A span decoded for the panel, once it is, with what the analyses left, a few ids at
        // least.
        let decoded = (self.spans.as_ref())
            .filter(|s| s.listing == Some(Listing::Listed))
            .and_then(|s| Some((s.tab?, s.store?)));
        if let Some((tab, store)) = decoded {
            let read = match tab {
                SpanFor::List => (self.state.span.as_mut()).map(|s| (s.lane, &mut s.index)),
                SpanFor::Text => (self.state.windowed.as_mut())
                    .filter(|t| t.asked)
                    .map(|t| (t.lane, &mut t.index)),
            };
            if let Some((lane, index)) = read
                && let Some(an) = self.analyses.get(lane)
            {
                index.step(store, an.schema, an.reads.is_some(), left.max(1));
                behind |= !index.current();
            }
        }
        if behind {
            ctx.request_repaint();
        }
    }

    /// Keeps the selected item as the window's decode holds it.
    fn keep(&mut self) {
        let Some(at @ (a, id)) = self.state.selected else {
            self.state.kept = None;
            return;
        };
        let stored = (self.analyses.get(a)).and_then(|an| an.store.items().get(&id));
        let held = self.spans.as_ref().map_or(stored, |s| s.held);
        if let Some(item) = held {
            let reads = self.analyses.iter().map(|a| a.reads);
            let found = Found::of(&self.state.indexes, reads, at);
            let mut sel = selected::selected(&self.panelled(), &found, a, item, self.timebase);
            let unknown = |s: &Spans| present::unknown_end(item, s.selected_provisional);
            if self.spans.as_ref().is_some_and(unknown) {
                sel.status = present::END_UNKNOWN.to_owned();
            }
            let item = item.clone();
            self.state.kept = Some(Kept { at, item, sel });
        }
        self.state.kept.take_if(|k| k.at != at);
    }

    /// The items as rows, under their head: the room it leaves the item selected.
    fn list_part(&mut self, ui: &mut Ui, room: Rect, pointed: &mut Pointed) -> Option<Rect> {
        let listed = (self.state.listed)
            .or(self.state.selected.map(|(a, _)| a))
            .unwrap_or(0)
            .min(self.analyses.len() - 1);
        let mut spans = self.spans.take();
        // A span decoded for another analysis than the one listed now, or let go for the text's:
        // decoded again for this one.
        if let (Some(span), Some(spans)) = (self.state.span.as_mut(), spans.as_mut())
            && (span.lane != listed || spans.tab != Some(SpanFor::List))
        {
            (span.lane, span.index) = (listed, Index::default());
            *spans.ask = Some(Some((SpanFor::List, listed, span.axis.clone())));
        }
        let analyses = |panel: &mut Self, ui: &mut Ui| {
            let names = panel.analyses.iter().map(|a| a.name);
            let names: Vec<_> = names.enumerate().collect();
            if let Some(to) = choose_analysis(ui, "panel list analysis", &names, listed) {
                panel.state.listed = Some(to);
            }
        };
        let words = ["More for the List", "Copy the rows", "Save rows as TSV…"];
        let (output, found) = self.head(ui, words, analyses, |panel, ui| {
            ui.horizontal_wrapped(|ui| {
                if let Some(spans) = spans.as_mut() {
                    panel.span_dropdown(ui, listed, spans);
                }
                panel.kinds(ui, listed, panel.analyses[listed].schema);
                let spans = spans.as_mut()?;
                if ui.available_size_before_wrap().x < FIND {
                    ui.end_row();
                }
                panel.find_box(ui, listed, spans)
            })
            .inner
        });
        let (list, item) = self.parts(ui, room);
        let ui = &mut Self::within(ui, list);
        self.rows(ui, listed, (found, output), spans.as_ref(), pointed);
        self.spans = spans;
        item
    }

    /// The rows of analysis `listed`, or those `found` for the Find box, and what the ⋯ menu asked
    /// of them.
    fn rows(
        &mut self,
        ui: &mut Ui,
        listed: usize,
        (found, output): (Option<Vec<&'a Match>>, Option<Output>),
        spans: Option<&Spans<'a>>,
        pointed: &mut Pointed,
    ) {
        let schema = self.analyses[listed].schema;
        let hidden = self.hidden(listed);
        let kinds = schema.kinds.len().saturating_sub(hidden.len()) > 1;
        let finding = found.is_some();
        let rows = match found {
            Some(found) => {
                if let Some(spans) = spans {
                    self.find_line(ui, spans, found.len());
                }
                let short = spans.and_then(|s| s.find_short.clone());
                Ok((Rows::Found(found), short))
            }
            None => self.items_listed(listed, &hidden, spans),
        };
        let (rows, none) = match rows {
            Ok(read) => read,
            Err(unread) => {
                if let Some(says) = unread {
                    self.note(ui, says);
                }
                return;
            }
        };
        let text = output.map(|output| {
            let an = &self.analyses[listed];
            let written = rows.written(0..rows.len(), an, self.timebase, kinds);
            let lines = std::iter::once(Row::header(kinds).to_owned())
                .chain(written.iter().map(|(_, w)| w.row.tabbed()));
            let text: String = lines.map(|l| l + "\n").collect();
            (output, export_name(an.id, ".tsv", "items.tsv"), text)
        });
        let drawn =
            (rows.len() > 0).then(|| self.list_box(ui, (listed, finding), &rows, kinds, pointed));
        if let (None, Some(none)) = (&drawn, none) {
            self.note(ui, none);
        }
        if let Some((output, name, text)) = text {
            output.write(ui.ctx(), &mut self.state.export, name, text);
        }
        if let Some((list, menu)) = drawn {
            self.state.find_fresh &= !finding;
            self.state.from_list = pointed.go.is_some();
            // A menu's item is selected where the window stands.
            if menu.is_some() {
                self.state.selected = list.active;
            }
            (self.state.list, self.state.menu) = (list, menu);
        }
    }

    /// The items of analysis `listed` the List shows, those of the kinds `hidden` left out: of the
    /// span it lists, where it lists one, else of the window; with why there are none, where that
    /// is said. Err before its store is read through, so no rows come in above those shown: what to
    /// say meanwhile.
    fn items_listed<'s>(
        &'s self,
        listed: usize,
        hidden: &'s [KindId],
        spans: Option<&Spans<'a>>,
    ) -> Result<(Rows<'s>, Option<String>), Option<String>> {
        let an = &self.analyses[listed];
        let (index, store) = match (&self.state.span, spans) {
            (Some(span), Some(spans)) => {
                // Its length to the analysis's times' resolution, as `Running::span_line` gives the
                // web's. In the frame the span is chosen, before the decode has it, its line starts
                // from none.
                let ticks = span.axis.end - span.axis.start;
                let step = self.analyses[span.lane].map.m();
                let length = format_interval(ticks, self.timebase, step);
                let read = span.index.read();
                let listing = spans.listing.filter(|_| spans.tab == Some(SpanFor::List));
                let says = span_says(SpanFor::List, listing, read, &length, spans.at_most);
                if says.is_some() {
                    return Err(says);
                }
                (&span.index, spans.store.ok_or(None)?)
            }
            _ => (&self.state.indexes[listed], an.store),
        };
        let span = self.state.span.is_some();
        let counted = spans.is_some_and(|s| s.counted.get(listed) == Some(&true));
        if !index.read() {
            return Err(list_empty(false, 0, span, counted).map(Into::into));
        }
        let mut shown = index.shown(hidden, self.state.conditions);
        if let (None, Some(spans)) = (&self.state.span, spans) {
            shown = shown.within(index.meeting(store, &an.map, &spans.window));
        }
        let read = span || !spans.is_some_and(|s| s.behind) || !shown.is_empty();
        let none = list_empty(read, shown.len(), span, counted).map(|none| {
            let stopped = spans.and_then(|s| match span {
                true => s.span_stopped.clone(),
                false => s.stopped.get(listed)?.clone(),
            });
            stopped.unwrap_or(none.into())
        });
        Ok((Rows::Items(shown, store), none))
    }

    /// The list box over `rows`, of analysis `listed` and of a find where `finding`: its keys move
    /// the active row, from the selected item's row where none is active, and Enter selects it, as
    /// the web view's List does; with a column of kind names where `kinds`. How it drew, and where
    /// the reader asked for a menu, and what of.
    fn list_box(
        &self,
        ui: &mut Ui,
        of @ (listed, finding): (usize, bool),
        rows: &Rows<'_>,
        kinds: bool,
        pointed: &mut Pointed,
    ) -> (ListView, Option<(Pos2, Told)>) {
        let total = rows.len();
        let tall = ui.spacing().interact_size.y.max(ROW);
        let mut scroll =
            (ScrollArea::vertical())
                .auto_shrink(false)
                .id_salt(("panel list", listed, finding));
        if finding && self.state.find_fresh {
            scroll = scroll.vertical_scroll_offset(0.0);
        }
        let place = |item: Option<(usize, Id)>| {
            let (_, id) = item.filter(|(a, _)| *a == listed)?;
            rows.place(id)
        };
        let picked = place(self.state.selected);
        // The selected item's row comes into sight, near the middle, as the item is selected and as
        // its row moves while it is in sight. The list stays where it shows the row already.
        let last = &self.state.list;
        let (offset, view) = (last.offset, last.height);
        let sight = |k: usize| {
            let top = k as f32 * tall;
            last.of == of && top >= offset && top + tall <= offset + view
        };
        let stays = match (last.scrolled, picked) {
            (Some((at, was)), Some(k)) if self.state.selected == Some(at) => {
                k == was || !sight(was) || sight(k)
            }
            (_, picked) => picked.is_none_or(sight),
        };
        if let Some(k) = picked.filter(|_| !stays) {
            // Within the list's extent, so the area has no overscroll to spring back from.
            let view = ui.available_height();
            let most = (total as f32 * tall - view).max(0.0);
            let to = k as f32 * tall - (view - tall) / 2.0;
            scroll = scroll.vertical_scroll_offset(to.clamp(0.0, most));
        }
        let mut active = place(last.active);
        // With more than one kind shown, a column of kind names between the time and the label, as
        // wide as the schema's widest so it stays put as kinds are shown and left out.
        let an = &self.analyses[listed];
        let mut columns = Columns {
            kind: None,
            label: self.label_at(ui, listed),
        };
        if kinds {
            let widest = (an.schema.kinds.iter())
                .map(|k| self.width(ui, k.name.to_string(), &self.palette.labels))
                .fold(0.0, f32::max);
            columns.kind = Some(columns.label);
            columns.label += widest + 12.0;
        }
        let selected = self.state.selected;
        let mut menu = None;
        let salt = ("panel list box", listed);
        let (offset, height) = region(ui, salt, (Role::ListBox, "Items"), |ui, id, focused| {
            let mut keyed = false;
            let page = (view / tall) as usize;
            match (focused.then(|| list_key(ui, active.or(picked), total, page))).flatten() {
                Some(Listed::Pick(k)) => pointed.go = rows.id(k).map(|id| (listed, id)),
                Some(to @ (Listed::Move(k) | Listed::Menu(k))) => {
                    keyed = matches!(to, Listed::Menu(_));
                    active = Some(k);
                    let top = k as f32 * tall;
                    let into = top.min(offset).max(top + tall - view);
                    scroll = scroll.vertical_scroll_offset(into);
                }
                None => {}
            }
            let mut pressed = false;
            let mut active_node = None;
            let out = scroll.show_rows(ui, tall, total, |ui, range| {
                for (k, written) in rows.written(range, an, self.timebase, kinds) {
                    let item = Some((listed, written.id));
                    let on = (selected == item, active == Some(k));
                    let r = self.row(ui, written, columns, on, pointed);
                    if r.clicked() {
                        (active, pressed) = (Some(k), true);
                        pointed.go = item;
                    }
                    if r.secondary_clicked() {
                        (active, pressed) = (Some(k), true);
                        menu = r.interact_pointer_pos();
                    }
                    if active == Some(k) {
                        active_node = Some(r.id);
                        if keyed {
                            menu = Some(r.rect.left_bottom());
                        }
                    }
                }
            });
            if let Some(row) = active_node {
                ui.ctx().accesskit_node_builder(id, |n| {
                    n.set_active_descendant(row.accesskit_id());
                });
            }
            let viewed = (out.state.clamped_offset().y, out.inner_rect.height());
            (pressed, viewed)
        });
        let menu = menu.and_then(|at| Some((at, rows.told(active?, an)?)));
        let item = active.and_then(|k| rows.id(k)).map(|id| (listed, id));
        // A row picked, in part of sight only maybe, stays where it was picked.
        let scrolled = match (&menu, pointed.go) {
            (Some(_), _) => item.zip(active),
            (None, Some(to)) => Some(to).zip(active),
            (None, None) => selected.zip(picked),
        };
        let list = ListView {
            of,
            offset,
            height,
            scrolled,
            active: item,
        };
        (list, menu)
    }

    /// The List's Find box. The matches among analysis `listed`'s items, a row each; None with
    /// nothing typed.
    fn find_box(
        &mut self,
        ui: &mut Ui,
        listed: usize,
        spans: &mut Spans<'a>,
    ) -> Option<Vec<&'a Match>> {
        let id = ui.make_persistent_id("panel find");
        if self.state.find_focused
            && !self.state.find.is_empty()
            && KEYS.take(ui.ctx(), keys::FIND, Key::Escape)
        {
            self.state.find.clear();
            ui.memory_mut(|m| m.request_focus(id));
        }
        let field = TextEdit::singleline(&mut self.state.find)
            .id(id)
            .hint_text("Find")
            .desired_width(ui.available_size_before_wrap().x)
            .return_key(None);
        let field = ui.add(field).on_hover_text(FIND_TAKES);
        // The tip describes the box; its name is Find.
        (ui.ctx()).accesskit_node_builder(field.id, |n| {
            n.set_label("Find");
            n.set_description(FIND_TAKES);
        });
        self.state.find_focused = field.has_focus();
        let over = (self.state.span.as_ref()).map_or(0..self.length, |s| s.axis.clone());
        let want = Query::parse(&self.state.find).map(|query| Sought {
            query,
            lane: listed,
            axis: over,
        });
        if want != self.state.sought {
            self.state.find_fresh = true;
            self.state.unsought = None;
            self.state.sought.clone_from(&want);
            *spans.find = Some(want.clone());
            return want.map(|_| vec![]);
        }
        want?;
        let hidden = self.hidden(listed);
        let found = spans
            .finding
            .map(|f| f.rows(&hidden, self.state.conditions));
        Some(found.unwrap_or_default())
    }

    /// The line over the rows of what the Find box finds, `rows` of them: how many there are and
    /// how far it has looked, and as its tip, why no further.
    fn find_line(&self, ui: &mut Ui, spans: &Spans<'_>, rows: usize) {
        let says = (self.state.unsought.clone()).or((spans.find_line)(rows));
        let line = Label::new(self.words(says.unwrap_or_default())).truncate();
        let (sides, over) = self.room();
        let room = Margin::symmetric(sides as i8, (over / 2.0) as i8);
        let line = (Frame::new().inner_margin(room)).show(ui, |ui| ui.add(line));
        if let Some(short) = &spans.find_short {
            line.inner.on_hover_text(short);
        }
    }

    /// The kinds the List leaves out of analysis `a`'s rows.
    fn hidden(&self, a: usize) -> Vec<KindId> {
        (self.state.hidden.iter())
            .filter(|(b, _)| *b == a)
            .map(|&(_, k)| k)
            .collect()
    }

    /// The List's "Items over" dropdown: the window, and each span there is to list besides it, the
    /// one listed while it is, whatever the marks do since. A span chosen is decoded for analysis
    /// `a`; the window chosen lets the span go.
    fn span_dropdown(&mut self, ui: &mut Ui, a: usize, spans: &mut Spans<'_>) {
        let now = self.state.span.as_ref();
        let over = now.map_or(Over::Window, |s| s.over);
        let item =
            (spans.item.as_ref()).map(|(kind, span)| (format!("In the {kind}"), span.clone()));
        let mut options = vec![(Over::Window, "In the window".to_owned())];
        if spans.selection.is_some() || over == Over::Selection {
            options.push((Over::Selection, "In the selection".to_owned()));
        }
        if spans.cursors.is_some() || over == Over::Cursors {
            options.push((Over::Cursors, "From A to B".to_owned()));
        }
        match (&item, now) {
            (Some((words, _)), _) => options.push((Over::Item, words.clone())),
            (None, Some(s)) if s.over == Over::Item => options.push((Over::Item, s.words.clone())),
            _ => {}
        }
        let says = (options.iter())
            .find(|(o, _)| *o == over)
            .map_or_else(String::new, |(_, w)| w.clone());
        let mut chosen = over;
        ComboBox::from_id_salt("panel list span")
            .selected_text(says)
            .show_ui(ui, |ui| {
                for (o, words) in &options {
                    ui.selectable_value(&mut chosen, *o, words);
                }
            })
            .response
            .widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, "Items over"));
        if chosen == over {
            return;
        }
        let at = match chosen {
            Over::Window => None,
            Over::Selection => spans.selection.clone(),
            Over::Cursors => spans.cursors.clone(),
            Over::Item => item.as_ref().map(|(_, span)| span.clone()),
        };
        self.state.span = at.clone().map(|axis| Spanned {
            over: chosen,
            words: (item.as_ref())
                .filter(|_| chosen == Over::Item)
                .map_or_else(String::new, |(w, _)| w.clone()),
            axis,
            lane: a,
            index: Index::default(),
        });
        *spans.ask = Some(at.map(|axis| (SpanFor::List, a, axis)));
    }

    /// The List's Kinds button: a list of analysis `a`'s kinds, filtered as typed, each ticked
    /// while the List shows it, and "marked only" at its top. It says how many are shown.
    fn kinds(&mut self, ui: &mut Ui, a: usize, schema: &Schema) {
        let all = schema.kinds.len();
        let shown = (0..all)
            .filter(|&k| !self.state.hidden.contains(&(a, KindId(k as u16))))
            .count();
        let says = match self.state.conditions {
            true => format!("Marked, {shown} of {all}"),
            false if shown == all => format!("All {all} kinds"),
            false => format!("{shown} of {all} kinds"),
        };
        // As wide as the widest it can say, so what follows it holds its place.
        let widest = [
            format!("Marked, {all} of {all}"),
            format!("{all} of {all} kinds"),
        ];
        let width = pick::width(ui, &widest);
        let names: Vec<String> = std::iter::once("marked only".to_owned())
            .chain(schema.kinds.iter().map(|k| k.name.to_string()))
            .collect();
        let choices: Vec<pick::Choice<'_>> = (names.iter().enumerate())
            .map(|(i, n)| pick::Choice {
                label: n,
                ticked: Some(match i {
                    0 => self.state.conditions,
                    k => !self.state.hidden.contains(&(a, KindId(k as u16 - 1))),
                }),
                hint: (i == 0).then_some("items marked on their tracks"),
            })
            .collect();
        let (button, taken) = pick::pick(
            ui,
            self.palette,
            &pick::Pick {
                id: ui.make_persistent_id(("panel kinds", a)),
                text: says.into(),
                width,
                name: "Kinds",
                choices: &choices,
                first: &[],
                multi: true,
            },
        );
        button.on_hover_text("Choose which kinds the List shows");
        match taken {
            Some(0) => self.state.conditions = !self.state.conditions,
            Some(k) => {
                let kind = (a, KindId(k as u16 - 1));
                if !self.state.hidden.remove(&kind) {
                    self.state.hidden.insert(kind);
                }
            }
            None => {}
        }
    }

    /// One list row: its start, its kind where `at` has a column for it, its label, and a mark
    /// where it is marked. In ink where `selected`, else washed where `active` or under the
    /// pointer, which lights its span; it takes clicks, not the focus.
    fn row(
        &self,
        ui: &mut Ui,
        Written { span, row, .. }: Written,
        at: Columns,
        (selected, active): (bool, bool),
        pointed: &mut Pointed,
    ) -> Response {
        let p = self.palette;
        let tall = ui.spacing().interact_size.y.max(ROW);
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::CLICK);
        let named = row.line();
        let Row {
            time,
            kind,
            label,
            marked,
            ..
        } = row;
        response.widget_info(|| WidgetInfo::labeled(Role::ListBoxOption, true, &named));
        (ui.ctx()).accesskit_node_builder(response.id, |n| n.set_selected(selected));
        if response.hovered() {
            pointed.lit = Some(span);
        }
        let painter = ui.painter_at(rect);
        let ink = Inks::of(
            p,
            ui,
            &painter,
            rect,
            (selected, active || response.hovered()),
        );
        let y = rect.center().y;
        let x = |dx: f32| pos2(rect.left() + dx, y);
        let (figures, labels) = (p.figures.clone(), p.labels.clone());
        let (left, centre) = (self.room().0, Align2::LEFT_CENTER);
        painter.text(x(left), centre, time, figures, ink.quiet);
        if let (Some(k), Some(dx)) = (kind, at.kind) {
            painter.text(x(dx), centre, k, labels.clone(), ink.quiet);
        }
        let mut right = rect.right() - left;
        if marked {
            let at = pos2(right, y);
            let mark = painter.text(at, Align2::RIGHT_CENTER, "!", labels.clone(), ink.mark);
            right = mark.left() - 12.0;
        }
        let mut job = LayoutJob::simple_singleline(label, labels, ink.words);
        job.wrap = TextWrapping::truncate_at_width(right - x(at.label).x);
        let label = painter.layout_job(job);
        painter.galley(
            x(at.label) - vec2(0.0, label.size().y / 2.0),
            label,
            ink.words,
        );
        response
    }

    fn width(&self, ui: &Ui, text: impl Into<String>, font: &egui::FontId) -> f32 {
        let galley = (ui.painter()).layout_no_wrap(text.into(), font.clone(), self.palette.ink);
        galley.size().x
    }

    /// Where a row of analysis `a`'s text starts: past the widest time.
    fn label_at(&self, ui: &Ui, a: usize) -> f32 {
        let step = self.analyses[a].map.m();
        let longest = format_interval(self.length, self.timebase, step);
        let widest = self.width(ui, longest, &self.palette.figures);
        self.room().0 + widest + 12.0
    }

    /// Whether the Text draws analysis `a` from the window decoded for it, where the tracks count
    /// the window's items: asked for once the window has stood for a frame, and again as it moves
    /// and as the decode starts again, which lets it go. Not where the decode refused it.
    fn window_text(&mut self, ctx: &egui::Context, a: usize) -> bool {
        let Some(spans) = (self.spans.as_mut()).filter(|s| s.counted.get(a) == Some(&true)) else {
            self.let_text_go();
            return false;
        };
        let had = self.state.windowed.take();
        let same = |t: &Texted| t.lane == a && t.axis == spans.window;
        let refused = had.as_ref().is_some_and(|t| same(t) && t.refused);
        let held = refused || spans.tab == Some(SpanFor::Text);
        self.state.windowed = Some(match had {
            Some(t) if same(&t) && t.asked && held => t,
            Some(t) if same(&t) => {
                *spans.ask = Some(Some((SpanFor::Text, a, t.axis.clone())));
                spans.listing = None;
                Texted {
                    asked: true,
                    index: Index::default(),
                    before: match t.index.read() {
                        true => Some(t.index),
                        false => t.before,
                    },
                    ..t
                }
            }
            had => {
                ctx.request_repaint();
                Texted {
                    axis: spans.window.clone(),
                    lane: a,
                    asked: false,
                    refused: false,
                    index: Index::default(),
                    before: (had.filter(|t| t.lane == a)).and_then(|t| match t.index.read() {
                        true => Some(t.index),
                        false => t.before,
                    }),
                }
            }
        });
        !refused
    }

    /// Lets go of the window decoded for the Text, where it was.
    fn let_text_go(&mut self) {
        if self.state.windowed.take().is_some_and(|t| t.asked)
            && let Some(spans) = self.spans.as_mut()
            && spans.tab == Some(SpanFor::Text)
        {
            *spans.ask = Some(None);
        }
    }

    /// The items' text, under its head: the room it leaves the item selected.
    fn text_part(&mut self, ui: &mut Ui, room: Rect, pointed: &mut Pointed) -> Option<Rect> {
        let texted: Vec<((usize, KindId), String)> = (self.analyses.iter().enumerate())
            .flat_map(|(k, a)| {
                let texts = named_texts(a.name, a.schema).into_iter();
                texts.map(move |(kind, name)| ((k, kind), name))
            })
            .collect();
        let selected = self.state.selected;
        let place = (self.state.texted)
            .and_then(|t| texted.iter().position(|(of, _)| *of == t))
            .or_else(|| {
                let (a, id) = selected?;
                let own = texted.iter().position(|(of, _)| *of == (a, id.kind));
                own.or_else(|| texted.iter().position(|((k, _), _)| *k == a))
            })
            .unwrap_or(0);
        let of = texted.get(place).map(|(of, _)| *of);
        let analyses = |panel: &mut Self, ui: &mut Ui| {
            let names: Vec<_> = texted.iter().map(|(of, n)| (*of, n.as_str())).collect();
            if let Some(of) = of
                && let Some(to) = choose_analysis(ui, "panel text analysis", &names, of)
            {
                panel.state.texted = Some(to);
            }
        };
        let words = ["More for the Text", "Copy the text", "Save the text…"];
        let (output, ()) = self.head(ui, words, analyses, |_, _| ());
        let (list, item) = self.parts(ui, room);
        let ui = &mut Self::within(ui, list);
        match of {
            Some(of) => self.lines(ui, of, output, pointed),
            None => self.note(ui, "No analysis here reads as text."),
        }
        item
    }

    /// The lines of the text of a kind of an analysis, and what the ⋯ menu asked of them.
    fn lines(
        &mut self,
        ui: &mut Ui,
        (chosen, kind): (usize, KindId),
        output: Option<Output>,
        pointed: &mut Pointed,
    ) {
        let windowed = self.window_text(ui.ctx(), chosen);
        let index = match (&self.state.windowed, &self.spans) {
            (Some(t), Some(spans)) if windowed => {
                let ticks = t.axis.end - t.axis.start;
                let length = format_interval(ticks, self.timebase, self.analyses[chosen].map.m());
                let listing = spans.listing.filter(|_| t.asked);
                let (read, most) = (t.index.read(), spans.at_most);
                let says = span_says(SpanFor::Text, listing, read, &length, most);
                let refused = matches!(listing, Some(Listing::TooMany(_)));
                match (says, t.before.as_ref().filter(|_| !refused)) {
                    (None, _) => &t.index,
                    // The window before's, until this one's is read.
                    (Some(_), Some(before)) => before,
                    (Some(says), None) => {
                        self.note(ui, says);
                        return;
                    }
                }
            }
            _ => &self.state.indexes[chosen],
        };
        if let Some(output) = output
            && index.read()
        {
            let text: String = (index.lines(kind).iter())
                .map(|l| {
                    let mark = if l.doubted.is_empty() { "" } else { "\t!" };
                    format!("{}\t{}{mark}\n", self.time(chosen, l.start), l.text)
                })
                .collect();
            let a = &self.analyses[chosen];
            let file = match a.id.is_empty() {
                true => String::new(),
                false => text_file(a.id, a.schema, kind),
            };
            let name = export_name(&file, ".txt", "text.txt");
            output.write(ui.ctx(), &mut self.state.export, name, text);
        }
        if let Some(none) = text_empty(index.read(), index.lines(kind).len()) {
            let stopped = (self.spans.as_ref().filter(|_| index.read()))
                .and_then(|s| s.stopped.get(chosen)?.clone());
            self.note(ui, stopped.unwrap_or(none.into()));
            return;
        }
        let label_at = self.label_at(ui, chosen);
        // A line longer than the panel goes on in the rows under it, each with room for its mark.
        let mark = self.width(ui, "!", &self.palette.labels) + 12.0;
        let scroll_bar = ui.spacing().scroll.allocated_width();
        let room = ui.available_width() - label_at - scroll_bar - self.room().0 - mark;
        let eight = self.width(ui, "\\xff".repeat(8), &self.palette.figures);
        let columns = (room * 32.0 / eight).max(8.0) as usize;
        let lines = index.lines(kind);
        let rows = wrapped(lines, columns);
        let mut scroll =
            (ScrollArea::vertical())
                .auto_shrink(false)
                .id_salt(("panel text", chosen, kind.0));
        // Its keys scroll it, as a focused region of a page scrolls; its lines take clicks, not the
        // focus.
        let (offset, view) = self.state.text_view;
        let salt = ("panel text box", chosen, kind.0);
        let viewed = region(ui, salt, (Role::ScrollView, "Lines"), |ui, _, focused| {
            if focused {
                let page = (view - LINE).max(LINE);
                let key = KEYS.taken(ui.ctx(), keys::TEXT).first().copied();
                let by = key.map(|(key, _)| match key {
                    Key::ArrowDown => LINE,
                    Key::ArrowUp => -LINE,
                    Key::PageDown => page,
                    Key::PageUp => -page,
                    Key::Home => f32::NEG_INFINITY,
                    _ => f32::INFINITY,
                });
                if let Some(by) = by {
                    let most = (rows.len() as f32 * LINE - view).max(0.0);
                    scroll = scroll.vertical_scroll_offset((offset + by).clamp(0.0, most));
                }
            }
            let mut clicked = false;
            let out = scroll.show_rows(ui, LINE, rows.len(), |ui, range| {
                for &(k, from) in &rows[range] {
                    let part = from..from + columns;
                    clicked |= self.text_row(ui, chosen, &lines[k], part, label_at, pointed);
                }
            });
            (
                clicked,
                (out.state.clamped_offset().y, out.inner_rect.height()),
            )
        });
        self.state.text_view = viewed;
    }

    /// The characters `part` of a line of text, the first after the line's start: the character
    /// under the pointer lights its item's span, and a click selects that item. A character whose
    /// item's text is in doubt is underlined in the ink of a track's marks, and its row marked as a
    /// List's is. It takes clicks, not the focus; whether it was clicked.
    fn text_row(
        &self,
        ui: &mut Ui,
        a: usize,
        line: &Line,
        part: Range<usize>,
        label_at: f32,
        pointed: &mut Pointed,
    ) -> bool {
        let p = self.palette;
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), LINE), Sense::CLICK);
        let text: String = line
            .text
            .chars()
            .skip(part.start)
            .take(part.len())
            .collect();
        let time = (part.start == 0).then(|| self.time(a, line.start));
        let marked = line.doubts(part.clone());
        let said = match &time {
            Some(time) => format!("{time}  {text}"),
            None => text.clone(),
        };
        let named = if marked { said + "  !" } else { said };
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &named));
        let painter = ui.painter_at(rect);
        let y = rect.center().y;
        painter.text(
            pos2(rect.left() + self.room().0, y),
            Align2::LEFT_CENTER,
            time.unwrap_or_default(),
            p.figures.clone(),
            p.ink_2,
        );
        if marked {
            let at = pos2(rect.right() - self.room().0, y);
            let font = p.labels.clone();
            painter.text(at, Align2::RIGHT_CENTER, "!", font, p.attention_ink);
        }
        let mut job = LayoutJob::default();
        job.wrap.max_width = f32::INFINITY;
        let from = &line.from[part.start.min(line.from.len())..];
        let mut runs: Vec<(bool, String)> = vec![];
        for (c, id) in text.chars().zip(from) {
            let doubted = marked && line.doubted.contains(id);
            match runs.last_mut() {
                Some((was, run)) if *was == doubted => run.push(c),
                _ => runs.push((doubted, c.into())),
            }
        }
        for (doubted, run) in &runs {
            let ink = if *doubted { p.attention_ink } else { p.ink };
            let mut format = TextFormat::simple(p.figures.clone(), ink);
            if *doubted {
                format.underline = Stroke::new(1.0, ink);
            }
            job.append(run, 0.0, format);
        }
        let galley = painter.layout_job(job);
        let origin = pos2(rect.left() + label_at, y - galley.size().y / 2.0);
        let under = response.hover_pos().and_then(|q| {
            let placed = galley.rows.first()?;
            let x = q.x - origin.x - placed.pos.x;
            let k = (placed.row.glyphs.iter()).position(|g| {
                let r = g.logical_rect();
                r.left() <= x && x < r.right()
            })?;
            let cell = placed.row.glyphs[k]
                .logical_rect()
                .translate(origin.to_vec2() + placed.pos.to_vec2());
            Some((k, cell))
        });
        // Of the window decoded for the Text, where the tracks only count it.
        let decoded = (self.spans.as_ref())
            .filter(|s| s.tab == Some(SpanFor::Text))
            .and_then(|s| s.store);
        let held = |id| {
            let stores = [Some(self.analyses[a].store), decoded];
            stores.into_iter().flatten().find_map(|s| s.items().get(id))
        };
        if let Some((k, cell)) = under
            && let Some(item) = line.from.get(part.start + k).and_then(held)
        {
            painter.rect_filled(cell, 0.0, p.wash);
            pointed.lit = Some(span_of(item));
            if response.clicked() {
                pointed.go = Some((a, item.id));
            }
        }
        painter.galley(origin, galley, p.ink);
        response.clicked()
    }

    /// The item selected, in `at`, over a row of what goes to others of its kind and of its ⋯ menu.
    /// Where it is `alone`, in the list's place, the way back to that is at its head.
    fn item_part(&mut self, ui: &mut Ui, at: Rect, alone: bool, pointed: &mut Pointed) {
        ui.painter().rect_filled(at, 0.0, self.palette.raised);
        let ui = &mut Self::within(ui, at);
        let (sides, over) = self.room();
        let hair = Stroke::new(1.0, self.palette.hair);
        if alone {
            let to = if self.state.text { "text" } else { "list" };
            let back = |ui: &mut Ui| back_to(ui, to).clicked();
            if self.roomy().show(ui, back).inner {
                self.state.in_front = false;
            }
            let y = ui.cursor().top() - 0.5;
            ui.painter().hline(at.x_range(), y, hair);
        }
        let Some(kept) = self.state.kept.take() else {
            let note = match self.state.selected {
                None if self.state.gone => GONE,
                None => NONE_SELECTED,
                Some(_) => "The item selected is not decoded here.",
            };
            self.note(ui, note);
            return;
        };
        let (Kept { item, sel, .. }, (a, _)) = (&kept, kept.at);
        let foot = at.with_min_y(at.bottom() - button_height(ui) - 2.0 * over);
        let mut body = ui.available_rect_before_wrap();
        body.max.y = foot.top();
        // Fixed, so stepping through a run keeps the pointer on the control. In the decode view, a
        // step may look past the window, and goes through the view.
        let mut acts = Self::within(ui, foot.shrink2(vec2(sides, over)));
        let pressed = self.acts(&mut acts, a, sel);
        match (pressed, self.spans.as_mut()) {
            (Some((step, _)), Some(spans)) => *spans.step = Some(step),
            (Some((_, near)), None) => pointed.go = near.map(|id| (a, id)),
            (None, _) => {}
        }
        ScrollArea::vertical()
            .auto_shrink(false)
            .id_salt("panel selected")
            .show(&mut Self::within(ui, body), |ui| {
                self.roomy().show(ui, |ui| {
                    // Its lines are read, not pressed, and closer together than controls.
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.spacing_mut().interact_size.y = ROW;
                    ui.spacing_mut().button_padding.y = 1.0;
                    ui.set_width(ui.available_width());
                    self.show(ui, a, item, sel, pointed);
                })
            });
        self.state.kept = Some(kept);
    }

    /// Previous and next, joined, and the ⋯ menu of the item selected, of analysis `a`: which of
    /// the two was pressed, and the item of its kind it goes to among those the panel has read.
    fn acts(&mut self, ui: &mut Ui, a: usize, sel: &Selected) -> Option<(Step, Option<Id>)> {
        let beyond = self.spans.as_ref().map_or([false; 2], |s| s.beyond);
        let kind = &sel.kind;
        let ways = [
            (Step::Previous, sel.previous, format!("◂ previous {kind}")),
            (Step::Next, sel.next, format!("next {kind} ▸")),
        ];
        let mut pressed = None;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            Self::more(ui, "More for the selected item", |ui| {
                if menu_item(ui, true, Button::new("Copy the citation")) {
                    ui.ctx().copy_text(sel.citation.clone());
                }
                let menu = self
                    .state
                    .output_menu(ui, "Copy as text", "Save item as text…");
                if let Some(output) = menu {
                    let name = export_name(self.analyses[a].id, "-item.txt", "item.txt");
                    output.write(ui.ctx(), &mut self.state.export, name, sel.as_text());
                }
                self.state.frame |= menu_item(ui, true, Button::new("Zoom to it"));
            });
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                joined(ui, |ui| {
                    // A kind's name may be too long for both: each then has half.
                    let half = (ui.available_width() / 2.0).floor();
                    for (k, (step, near, words)) in ways.into_iter().enumerate() {
                        let words = signed(ui, words);
                        let button = Button::new(words).truncate().corner_radius(end(ui, k == 0));
                        let on = near.is_some() || beyond[k];
                        let button = ui.scope(|ui| {
                            ui.set_max_width(half);
                            ui.add_enabled(on, button)
                        });
                        if button.inner.clicked() {
                            pressed = Some((step, near));
                        }
                    }
                });
            });
        });
        pressed
    }

    /// The analyses as the composition of the item selected reads them.
    fn panelled(&self) -> Vec<Panelled<'_>> {
        (self.analyses.iter())
            .map(|an| Panelled {
                id: an.id,
                name: an.name,
                schema: an.schema,
                labels: an.labels,
                items: an.store.items(),
                reads: an.reads,
                map: an.map,
            })
            .collect()
    }

    /// The selected item in full.
    fn show(&self, ui: &mut Ui, a: usize, item: &Item, sel: &Selected, pointed: &mut Pointed) {
        let mut heading = self.palette.labels.clone();
        heading.size *= 1.15;
        let heading = self.text(sel.heading.clone()).font(heading).strong();
        let head = ui.add(Label::new(heading).sense(Sense::hover()));
        if head.hovered() {
            pointed.lit = Some(span_of(item));
        }
        // The status on a line of its own, so an open item closing moves nothing after it.
        ui.label(self.figures(sel.when.clone()).color(self.palette.ink_2));
        ui.label(self.text(sel.status.clone()));
        if let Some(cut) = item.cut {
            let widest = present::cut_label(escapement_tickwave_decode::CutBy::RecordingEnd);
            let width = self
                .width(ui, widest, &self.palette.labels)
                .min(ui.available_width());
            ui.add_sized(
                [width, 0.],
                Label::new(self.text(present::cut_label(cut))).wrap(),
            );
        }
        // Why the track marks it, in the ink it marks it with.
        if let Some(why) = &sel.marked {
            ui.label(self.text(why.clone()).color(self.palette.attention_ink));
        }
        ui.add(Label::new(self.quiet(sel.citation.clone())).wrap());
        ui.add_space(4.0);

        self.flat(ui, &sel.fields, ("panel fields", item.id));
        let spanned = item.fields.iter().filter(|f| f.span.is_some());
        for (f, part) in spanned.zip(&sel.parts) {
            let section = CollapsingHeader::new(self.figures(part.title.clone()))
                .id_salt(("panel part", item.id, f.field.0))
                .show(ui, |ui| self.part(ui, a, item, f, part));
            if section.header_response.hovered() {
                pointed.lit = part.span;
            }
        }
        for sentence in &sel.unknowns {
            ui.label(self.words(sentence.clone()));
        }
        if !sel.links.is_empty() || !sel.readers.is_empty() {
            ui.add_space(6.0);
            Grid::new(("panel links", item.id))
                .num_columns(2)
                .show(ui, |ui| {
                    for l in &sel.links {
                        ui.label(self.quiet(l.role.clone()));
                        // A link selects the item it names. One the panel doesn't hold is for a
                        // decode view, which brings it into view.
                        let held = l
                            .target
                            .and_then(|(b, id)| self.analyses.get(b)?.store.items().get(&id));
                        let target = l.target.filter(|_| held.is_some() || self.spans.is_some());
                        // The item by name where the decode holds it, its citation on hover.
                        let named = match &l.name {
                            Some(name) => self.text(name.clone()),
                            None => self.figures(l.citation.clone()),
                        };
                        let sense = match target {
                            Some(_) => Sense::click(),
                            None => Sense::hover(),
                        };
                        let link = ui.add(Label::new(named).sense(sense).wrap());
                        let link = link.on_hover_text(l.citation.clone());
                        if link.hovered() {
                            pointed.lit = held.map(span_of).or(pointed.lit);
                        }
                        if link.clicked() {
                            pointed.go = target;
                        }
                        ui.end_row();
                    }
                    // Each item that reads it, by its title, which names how; its fields on hover.
                    for r in &sel.readers {
                        let fields: Vec<String> = (r.fields.iter())
                            .map(|(n, v)| format!("{n}: {v}"))
                            .collect();
                        ui.label("");
                        let link = ui.add(
                            (Label::new(self.text(r.title.clone())).sense(Sense::click())).wrap(),
                        );
                        let link = link.on_hover_text(fields.join("\n"));
                        if link.hovered() {
                            pointed.lit = Some(r.span);
                        }
                        if link.clicked() {
                            pointed.go = Some((r.analysis, r.id));
                        }
                        ui.end_row();
                    }
                });
        }
        if let Some(more) = &sel.more_readers {
            ui.label(self.words(more.clone()));
        }
        // Last, so it moves nothing when it goes.
        if sel.reading {
            ui.add_space(6.0);
            ui.label(
                self.words("Still reading the decode: its neighbours and readers may be missing."),
            );
        }
    }

    /// Fields without a span and with a value, as name and value.
    fn flat(&self, ui: &mut Ui, fields: &[(String, String)], salt: (&str, Id)) {
        Grid::new(salt).num_columns(2).show(ui, |ui| {
            for (name, value) in fields {
                ui.label(self.quiet(name.clone()));
                // A grid's cells don't wrap of themselves.
                ui.add(Label::new(self.figures(value.clone())).wrap());
                ui.end_row();
            }
        });
    }

    /// A spanned field's section of analysis `a`'s item: its span, who drives it, and its
    /// sequence's elements where it has one of its name.
    fn part(
        &self,
        ui: &mut Ui,
        a: usize,
        item: &Item,
        f: &escapement_tickwave_decode::Field,
        part: &selected::Part,
    ) {
        if let Some(when) = &part.when {
            ui.label(self.figures(when.clone()));
        }
        if let Some(role) = &part.driver {
            ui.label(self.quiet(format!("driven by {role}")));
        }
        let an = &self.analyses[a];
        let (elements, more) = selected::part_elements(an.schema, &an.map, self.timebase, item, f);
        if elements.is_empty() && more == 0 {
            return;
        }
        Grid::new(("panel elements", item.id, f.field.0))
            .num_columns(3)
            .show(ui, |ui| {
                for (n, value, at) in elements {
                    ui.label(self.quiet(n.to_string()));
                    ui.label(self.figures(value));
                    ui.label(self.quiet(at));
                    ui.end_row();
                }
            });
        if more > 0 {
            ui.label(self.quiet(format!("and {more} more")));
        }
    }
}

impl Widget for Panel<'_> {
    fn ui(mut self, ui: &mut Ui) -> Response {
        self.read(ui.ctx());
        self.keep();
        if self.state.selected.is_some() {
            self.state.gone = false;
        }
        // A popup or menu open as the frame began takes this frame's Escape.
        let popup = Popup::is_any_open(ui.ctx());
        let back = self.spans.as_ref().map(|s| s.back);
        let size = match self.seat {
            Seat::Under(h) => vec2(ui.available_width(), Self::reserved_height(self.state, h)),
            Seat::Beside(w) => vec2(Self::reserved(self.state, w), ui.available_height()),
            Seat::Filling | Seat::Unseen => ui.available_size(),
        };
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        if self.seat != Seat::Filling {
            self.edge(ui, rect);
            let corner = pos2(rect.right() - CONTROL, rect.top());
            // In a `Ui` of its own, so what the host lays out next follows the whole panel.
            let control = Rect::from_min_size(corner, vec2(CONTROL, CONTROL));
            self.collapse(&mut Self::within(ui, rect), control);
        }
        let mut pointed = Pointed::default();
        self.state.from_list = false;
        if self.open() {
            if !self.state.text {
                self.let_text_go();
            }
            let ui = &mut Self::within(ui, rect);
            if self.analyses.is_empty() {
                self.note(ui, "Nothing decoded yet: add a decoder with Add decoder….");
            } else if self.alone(rect.height()) {
                self.item_part(ui, rect, true, &mut pointed);
            } else {
                let item = match self.state.text {
                    true => self.text_part(ui, rect, &mut pointed),
                    false => self.list_part(ui, rect, &mut pointed),
                };
                if let Some(room) = item {
                    self.item_part(ui, room, false, &mut pointed);
                }
            }
        }
        let Pointed { lit, go } = pointed;
        self.state.lit = lit;
        if let Some(to) = go {
            self.state.pick(to);
            self.state.lit = None;
        }
        // Escape with the focus in the panel gives the plot the focus, as the web view's does.
        if let Some(back) = back
            && !popup
            && self.state.focus_in
            && KEYS.take(ui.ctx(), keys::PANEL, Key::Escape)
        {
            ui.memory_mut(|m| m.request_focus(back));
        }
        // In a frame with a press, from where it came: reading the focused widget's response then
        // would let go of its focus where the press missed it, as one on a List row misses the List.
        let focus = ui.memory(|m| m.focused());
        let press = ui.input(|i| {
            (i.pointer.any_pressed() || i.pointer.any_click()).then(|| i.pointer.interact_pos())
        });
        self.state.focus_in = match press {
            Some(at) => focus.is_some() && at.is_some_and(|p| rect.contains(p)),
            None => (focus.and_then(|id| ui.ctx().read_response(id)))
                .is_some_and(|r| r.layer_id == ui.layer_id() && rect.intersects(r.rect)),
        };
        ui.data_mut(|d| d.insert_temp(response.id, go));
        response
    }
}
