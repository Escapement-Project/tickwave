//! The foot, one line that says what a recording holds, and the shelf over it, which lists it.
//!
//! Each entry of the foot is a mark, how many there are and a name: find, the errors, each decoder,
//! the notes (`present::decoding::foot`). A press opens its list in the shelf and another shuts it.
//! The shelf has the open list at the left and what is selected at the right, a decoded item or a
//! note of the host's, or either alone. It is as tall as what is in it, up to a share of the view,
//! until the reader drags its upper edge.
//!
//! There is one list, whatever its rows are (`rows`): a head with what narrows it, the rows with a
//! small trace beside each of what one channel did around it (`trace`), and keys. It opens at the
//! time the plot shows and moves only as the reader moves it, or as another item is selected whose
//! row it doesn't show.
//!
//! A host asks `ShelfState::room` where the graph goes, draws that, and then a `Shelf` in the same
//! frame; `DecodedGraph::shelf` does all of it for one with no notes. An item chosen in the shelf
//! comes into view in the same frame, drawn in a second pass, as one a step goes to does.
//!
//! What it draws only reads its state: what the reader does is an `Act`, done once all is drawn.

mod act;
#[cfg(feature = "article")]
pub(crate) mod alone;
mod card;
mod foot;
mod head;
mod list;
mod long;
mod notes;
mod pairs;
mod rows;
mod source;
mod table;
mod text;
pub(crate) mod trace;
mod whole;
mod writing;

use std::collections::BTreeMap;
use std::ops::Range;

use egui::layers::ShapeIdx;
use egui::{
    Align, CursorIcon, EventFilter, Id, Key, Layout, Popup, Pos2, Rect, Response, Sense, Shape,
    Stroke, Ui, UiBuilder, Vec2, pos2,
};
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_decode::{KindId, Span};
use escapement_tickwave_present::decoding::{Common, Entry, Group, Opens, Running, SearchFor};
use escapement_tickwave_present::find::{Query, RowsOf};
use escapement_tickwave_present::{self as present, Index, persistence};
use escapement_tickwave_view::format::annotations::Role;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::shape::ChannelShape;

use crate::decode::about::Of;
use crate::decode::{
    Analysis, Around, Chosen, Decode, DecodeState, Expected, InnerGuard, KeptItem, rebound_since,
};
use crate::graph::{CursorTool, Shown};
use crate::grip;
use crate::icons;
use crate::keyboard::{keyboard_last, letters};
use crate::keys::{self, KEYS, Press};
use crate::layout::Name;
use crate::lays::Lays;
use crate::modal::button_height;
use crate::palette::Palette;
use crate::pick::Choice;
use crate::rows::ROW_STEP;
use crate::track::decoder_roles;
use crate::viewer::{Facts, Viewer};

use act::Act;
use card::{Beam, Card, Focus, FormOn, How, NoteOn, PairOn};
use list::View;
use pairs::{Does, Pairs};
use rows::Key as RowKey;
use table::{On, Table};

pub use crate::decode::Export;
pub use notes::{By, Note, NoteCard, Notes, Writes};
pub use writing::{AddedRole, FormAsk, Named, NoteForm, Writing, Written};

/// The foot's height.
pub const FOOT: f32 = 40.0;
/// The least the shelf is tall, and the plot over it by the reader's own drag.
const LEAST: f32 = 120.0;
/// The most of the view it takes by itself: a bit under half.
const MOST: f32 = 0.46;
/// The strip along its upper edge, which the pointer drags.
const EDGE: f32 = 9.0;
/// The room at the sides of what it holds.
const SIDE: f32 = 12.0;
/// Both parts show where the shelf is at least this wide, the list with this share of it.
const BOTH: f32 = 760.0;
const LIST: f32 = 0.47;
/// Seconds within which a second click is a double click's.
const DOUBLE: f64 = 0.3;
/// The room at the right of what is selected for what shuts it.
const SHUTS: f32 = 34.0;
/// The least width of each of two cards, and of a list beside them.
const CARD: f32 = 300.0;
const LISTED: f32 = 280.0;
/// The share of the list from A to B, which has more columns than the others.
const MEASURED: f32 = 0.52;

/// What a shelf lists.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum List {
    Find,
    Errors,
    /// What the analysis of this id gave.
    Decoder(String),
    Notes,
    /// What each channel shown does from cursor A to B, or reads at the one there is. It has no
    /// entry in the foot: Measure beside the cursors' flags opens it and shuts it
    /// (`CursorTools::measure`), and it goes with the cursors.
    Cursors,
    /// The time between two wires: every edge of one with the next of the other, where there is a
    /// digital channel. Every pair beside the cursors' flags opens it on the edges those stand on
    /// (`CursorTools::pairs`).
    Pairs,
}

/// What stands at the right of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stands {
    Item,
    Note,
    /// Two edges, or one that is in no pair.
    Pair,
}

/// What a list is of: all there is, or what meets a span.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Over {
    #[default]
    All,
    Window,
    Cursors,
    /// The selected summary's span, by its kind's name.
    Item(String, Range<i64>),
}

/// How the reader narrows a decoder's list.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Narrow {
    /// The lines of this kind's text, in place of the items.
    lines: Option<KindId>,
    /// The lines as the text they are, not a row each.
    as_text: bool,
    /// The kinds left out.
    hidden: Vec<KindId>,
    /// Only items holding a condition.
    marked: bool,
}

/// The span a decode was asked for the list, and the shelf's reading of its items; or why the
/// decode refused it.
struct Asked {
    rows: RowsOf,
    axis: Range<i64>,
    refused: Option<String>,
    index: Index,
}

/// What is typed in the find's field, and what was last looked for.
#[derive(Default)]
struct Finding {
    typed: String,
    sought: Option<Sought>,
    /// The field takes the focus as it is next drawn.
    focus: bool,
    /// It had the focus as the last frame ended: egui lets go of the focus as Escape comes.
    focused: bool,
    cited: Option<Cited>,
}

/// The item the reader goes to by the citation typed, which the decode may have yet to reach; or why
/// there is none.
struct Cited {
    citation: String,
    missing: Option<String>,
}

/// A find: its query, and the notes of the host's that match it, by their places in the list of
/// this generation.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Sought {
    query: Query,
    generation: u64,
    notes: Vec<usize>,
}

/// An item whose card stays beside the next one's.
struct Pinned {
    kept: KeptItem,
    /// The ids of the analyses it was read among, by their places.
    analyses: Vec<String>,
}

impl Pinned {
    fn ids(r: &Running) -> Vec<String> {
        (r.lanes.iter())
            .map(|lane| r.host.name(lane.id).to_owned())
            .collect()
    }

    /// It among `r`'s analyses, where they are bound otherwise than it was read: none where its
    /// own is gone. What it says of the others is of those there were, and goes.
    fn among(mut self, r: &Running) -> Option<Self> {
        let is = |(lane, id): (_, &String)| r.host.name(lane) == id;
        let lanes = r.lanes.iter().map(|lane| lane.id);
        if lanes.len() == self.analyses.len() && lanes.zip(&self.analyses).all(is) {
            return Some(self);
        }
        let analyses = Self::ids(r);
        let id = &self.analyses[self.kept.at.0];
        self.kept.at.0 = analyses.iter().position(|now| now == id)?;
        self.kept.about.moment = None;
        self.kept.sel.readers.clear();
        for link in &mut self.kept.sel.links {
            link.target = None;
        }
        self.analyses = analyses;
        Some(self)
    }
}

/// What a shelf shows and keeps between frames. Its host owns it.
#[derive(Default)]
pub struct ShelfState {
    open: Option<List>,
    stands: Option<Stands>,
    /// What stands at the right has the list's place, where there is no room for both: from when
    /// the reader selects it until they go back.
    in_front: bool,
    /// When the item just clicked shows, in input time, where the shelf would cover it before the
    /// second click of a double one, and whether its row may then lie under it.
    waits: Option<(f64, bool)>,
    /// As tall as the reader dragged it.
    height: Option<f32>,
    /// As tall as what was in it since it opened.
    needs: f32,
    /// How far under the edge the pointer took hold of it, as a distance up.
    held: f32,
    narrow: BTreeMap<String, Narrow>,
    group: Option<Common>,
    over: Over,
    /// The channel whose small traces show, where the reader chose one.
    channel: Option<usize>,
    find: Finding,
    view: View,
    asked: Option<Asked>,
    /// What the open list has the rows of until those `asked` for have come (`Running::list_rows`).
    behind: Option<Asked>,
    /// What the open list is of, where that is too much to have all of its rows; and whether it has
    /// yet to come to where it is to stand in it.
    long: Option<long::Long>,
    away: bool,
    /// All its rows, as they are read for a copy or a file.
    whole: Option<whole::Whole>,
    /// The errors' entry stood in the foot before anybody had looked for them: it keeps the room of
    /// as many as there can be.
    unsearched: bool,
    traces: trace::Traces,
    marks: Marks,
    /// How many notes there are of each kind, for the rows of this generation.
    kinds: (u64, Vec<Group>),
    /// The notes the list goes by, as this generation had them, and the one gone to by `then`.
    noted: (u64, [Option<Id>; 3]),
    /// A note is being written, in the place of what stands at the right.
    writing: bool,
    /// What the reader did that takes its place, once the host lets go of it.
    then: Option<Act>,
    /// The next card drawn takes the focus.
    focus: Option<Focus>,
    alike: notes::Alike,
    /// The reader has gone to an item by other ways than its row on the plot, which is to come into
    /// sight: with whether the host has been asked for it once.
    goes: Option<bool>,
    /// The item whose card stays beside the next one's.
    pinned: Option<Pinned>,
    /// How the card of the selected item was last drawn, and the one that stays beside it.
    cards: [card::View; 2],
    stays: Stays,
    /// The place of what is selected in the open list, and how many rows that has.
    listed: Option<(usize, usize)>,
    /// It had a row there until the reader expected it: a step goes on in the list.
    left: bool,
    /// What the reader expects, and whether they changed that since the list opened: the shelf
    /// doesn't grow then, as it would under the pointer.
    expects: Option<Vec<Expected>>,
    turned: bool,
    grouped: Grouped,
    /// How the text last counted reads.
    bytes: text::Counted,
    table: Table,
    pairs: Pairs,
    /// The window as the last frame had it.
    stood: Range<i64>,
    /// The focus was in the shelf as the last frame ended.
    focus_in: bool,
    at: At,
    /// It stays where it is as the form of a note goes.
    rests: bool,
    exports: bool,
    export: Option<Export>,
    /// A persistence view shows in the rows' place, and nothing of the shelf until it goes.
    aside: bool,
}

/// Where the reader was as the last frame ended, by the focus.
#[derive(Clone, Copy, Default, PartialEq)]
enum At {
    /// At what stands at the right, or nowhere, as a press on a button leaves it.
    #[default]
    Card,
    /// At the open list or the foot.
    List,
    Elsewhere,
}

/// What keeps the shelf as tall as it is while the reader steps from one to the next, so that they
/// can press again without looking where the arrow went.
#[derive(Default)]
struct Stays {
    /// The item or the note whose card stood last.
    of: Option<RowKey>,
    /// A step was the last the reader did.
    stepped: bool,
    /// That one came by a step.
    by_step: bool,
}

impl Stays {
    /// Takes in what the frame has: whether the reader `did` something, or stepped, and what the
    /// card that stands is of.
    fn take(&mut self, (did, stepped): (bool, bool), of: Option<RowKey>) {
        self.stepped = stepped || self.stepped && !did;
        if of.is_some() && of != self.of {
            self.by_step = self.stepped && self.of.is_some();
            self.of = of;
        }
    }
}

/// The groups of the errors, as last found. While all are looked for again, since the reader
/// expects some no longer, they stand as they were, in the places they come to.
#[derive(Default)]
struct Grouped {
    groups: Vec<Group>,
    /// How far the search had come, and whether one began again and hasn't yet.
    through: i64,
    again: bool,
}

impl Grouped {
    /// Takes in what `r` has found by now. The reader may have `turned` what they expect since the
    /// last time.
    fn take(&mut self, r: &Running, turned: bool) {
        let Some(s) = r.search(SearchFor::Errors) else {
            *self = Self::default();
            return;
        };
        self.again = (self.again || turned) && !s.over() && s.through() < self.through;
        if self.again {
            for g in &mut self.groups {
                g.expected = r.expected().contains(&g.of);
            }
            (self.groups).sort_by_key(|g| (g.expected, std::cmp::Reverse(g.count)));
            return;
        }
        self.through = s.through();
        if self.groups != s.groups() {
            self.groups = s.groups().to_vec();
        }
    }
}

/// Where the open list's rows start on the axis, for the strip's top, and what they were read for.
#[derive(Default)]
struct Marks {
    of: Option<MarksOf>,
    at: Vec<i64>,
}

#[derive(PartialEq)]
struct MarksOf {
    list: List,
    narrow: Option<(Option<KindId>, Vec<KindId>, bool)>,
    group: Option<Common>,
    expected: Vec<Common>,
    sought: Option<Sought>,
    notes: u64,
    of: usize,
    read: bool,
}

impl ShelfState {
    /// The list open, where one is.
    pub fn opened(&self) -> Option<&List> {
        self.open.as_ref()
    }

    /// Opens `list`, or with none, shuts the one open.
    pub fn open(&mut self, list: Option<List>) {
        if list == self.open {
            return;
        }
        if !self.shows() {
            self.needs = 0.0;
            self.stays = Stays::default();
        }
        if list == Some(List::Find) {
            self.find.focus = true;
        }
        self.in_front = false;
        self.pairs.looks_no_more();
        (self.open, self.group, self.over) = (list, None, Over::All);
        self.turned = false;
        // The find's own field has it.
        self.view = View::opening(self.open != Some(List::Find));
        self.traces = trace::Traces::default();
        self.table = Table::opening(&self.table);
    }

    /// As tall as the reader set it, where they did.
    pub fn height(&self) -> Option<f32> {
        self.height
    }

    /// Sets it as tall, or with none, as tall as what is in it.
    pub fn set_height(&mut self, height: Option<f32>) {
        self.height = height;
    }

    /// How many of the list A to B's rows wait for a figure, and how many it has. None where it
    /// isn't open.
    pub fn waits(&self) -> Option<(usize, usize)> {
        (self.open == Some(List::Cursors)).then(|| self.table.waits())
    }

    /// Whether the list A to B reads figures or small traces, and whether it reads or has read any
    /// rises and falls.
    #[cfg(test)]
    pub(crate) fn reading(&self) -> (bool, bool) {
        self.table.reading()
    }

    /// Goes on as `was` was left, for a recording that takes another's place: its list as narrowed
    /// and scrolled there, and a note of the host's at the right. `now` gives each of the other's
    /// channels its number in this one, where it has it.
    pub fn carry(&mut self, was: &ShelfState, now: impl Fn(usize) -> Option<usize>) {
        *self = Self {
            open: was.open.clone(),
            stands: was.stands.filter(|stands| *stands == Stands::Note),
            in_front: was.in_front,
            height: was.height,
            needs: was.needs,
            narrow: was.narrow.clone(),
            group: was.group.clone(),
            over: was.over.clone(),
            channel: was.channel.and_then(&now),
            find: Finding {
                typed: was.find.typed.clone(),
                focused: was.find.focused,
                ..Finding::default()
            },
            view: was.view.clone(),
            noted: was.noted,
            stood: was.stood.clone(),
            expects: was.expects.clone(),
            turned: was.turned,
            focus_in: was.focus_in,
            at: was.at,
            pairs: Pairs::carry(&was.pairs, now),
            exports: self.exports,
            ..Self::default()
        };
    }

    /// Whether there is a shelf over the foot.
    pub fn shows(&self) -> bool {
        !self.aside && (self.open.is_some() || self.stands.is_some() || self.writing)
    }

    /// The reader goes on with the note being written: what they went to instead (`FormAsk::Leave`)
    /// is not to come.
    pub fn stay(&mut self) {
        self.then = None;
    }

    /// The note being written is in its file, or one is out of it: the card takes the focus, where
    /// the reader hasn't gone elsewhere meanwhile. Whether the host is to show what it is of now:
    /// not to a reader at the list, whose place it can take.
    pub fn wrote(&mut self) -> bool {
        self.rests = self.at != At::Card;
        if !self.rests {
            self.focus = Some(Focus::Heading);
        }
        self.at != At::List
    }

    /// The focus goes back to what does away with the note on the card.
    pub fn focus_remove(&mut self) {
        self.focus = Some(Focus::Bin);
    }

    /// Whether the focus was in the shelf or the foot as the last frame ended.
    pub fn focused(&self) -> bool {
        self.focus_in
    }

    /// Takes in whether a note is `written` in this frame. What the reader went to instead of one
    /// that was, once it isn't, and whether they went back to the plot.
    fn writes(&mut self, written: bool) -> (Option<Act>, bool) {
        if written && !self.writing {
            if !self.shows() {
                self.needs = 0.0;
                self.stays = Stays::default();
            }
            self.in_front = true;
        }
        let ended = self.writing && !written;
        self.writing = written;
        let then = self.then.take_if(|_| !written);
        let rests = std::mem::take(&mut self.rests);
        let back = ended && !rests && then.is_none() && self.focus.is_none();
        (then, back)
    }

    /// Shows a note of the host's at the right, or with `on` false, no longer.
    pub fn show_note(&mut self, on: bool) {
        match (on, self.stands) {
            (true, _) => self.stand(Stands::Note),
            (false, Some(Stands::Note)) => self.stands = None,
            _ => {}
        }
    }

    /// Shows the selected item at the right, as one the reader has gone to.
    pub fn show_item(&mut self) {
        self.goes = Some(false);
        self.stand(Stands::Item);
    }

    /// Whether a note of the host's stands at the right.
    pub fn notes_stand(&self) -> bool {
        self.stands == Some(Stands::Note)
    }

    /// Whether the time between two wires is open on the edges that the cursors stand on: what the
    /// host's Every pair shows (`CursorTools::pairs`).
    pub fn every_pair(&self) -> bool {
        self.open == Some(List::Pairs) && self.pairs.every()
    }

    /// The pair of edges that stands at the right, or the edge in none: where it lies, and the
    /// channels it is of, the first edge's first.
    pub fn pair(&self) -> Option<(Range<i64>, Vec<usize>)> {
        let one = (self.pairs.selected).filter(|_| self.stands == Some(Stands::Pair))?;
        Some((one.span(), self.pairs.channels(&one)))
    }

    /// The note that waits to be gone to.
    fn goes_to(&self) -> Option<usize> {
        match self.then {
            Some(Act::Go(RowKey::Note(n), _)) => Some(n),
            _ => None,
        }
    }

    fn stand(&mut self, what: Stands) {
        if !self.shows() {
            self.needs = 0.0;
            self.stays = Stays::default();
        }
        if what != Stands::Pair {
            self.pairs.lets_go();
        }
        (self.stands, self.in_front) = (Some(what), true);
    }

    /// Offers to save what is listed as a file, for a host that can: it reads `take_export`.
    pub fn enable_export(&mut self, enabled: bool) {
        self.exports = enabled;
    }

    /// Offers `export` as what it lists, for a menu of the host's: whether files are saved at all
    /// is `exports`.
    pub fn save(&mut self, export: Export) {
        self.export = Some(export);
    }

    pub fn exports(&self) -> bool {
        self.exports
    }

    pub fn take_export(&mut self) -> Option<Export> {
        self.export.take()
    }

    /// Where the rows of the open list start on the axis, in order: a strip marks them
    /// (`Overview::listed`).
    pub fn marks(&self) -> &[i64] {
        match self.open {
            Some(List::Pairs) => self.pairs.marks(),
            Some(_) => &self.marks.at,
            None => &[],
        }
    }

    /// The parts of `all`: the foot, the shelf over it where one shows, and what is left for the
    /// graph.
    pub fn room(&self, all: Rect) -> Room {
        let foot = all.with_min_y((all.bottom() - FOOT).max(all.top()));
        let left = all.with_max_y(foot.top());
        let height = match self.shows() {
            true => self.tall(left.height()),
            false => 0.0,
        };
        let edge = (left.bottom() - height).round();
        Room {
            above: left.with_max_y(edge),
            shelf: left.with_min_y(edge),
            foot,
        }
    }

    /// Has room in the shelf for all of what is in it, `needs` points tall, once that is more than
    /// it had.
    fn grows(&mut self, ctx: &egui::Context, needs: f32) {
        let needs = EDGE + needs.ceil();
        if needs > self.needs {
            self.needs = needs;
            if self.height.is_none() {
                ctx.request_discard("the shelf holds more than it was tall");
            }
        }
    }

    /// How tall it is over a foot with `room` points above it.
    fn tall(&self, room: f32) -> f32 {
        match self.height {
            Some(height) => height.clamp(LEAST.min(room), (room - LEAST).max(LEAST.min(room))),
            None => (self.needs.max(LEAST)).min((room * MOST).max(LEAST.min(room))),
        }
    }
}

/// Where a view's parts go (`ShelfState::room`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub above: Rect,
    /// Of no height where no shelf shows.
    pub shelf: Rect,
    pub foot: Rect,
}

/// What the reader asked of the host in a frame.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct Asks {
    /// To go to a note, by its place.
    pub note: Option<usize>,
    /// The notes that an item's card has a line of, which says what they measure too once the host
    /// has read it (`Notes::figures`).
    pub reads: Vec<usize>,
    /// The menu of a note, and where.
    pub note_menu: Option<(usize, Pos2)>,
    /// To move a note among its file's: up, or down.
    pub note_moves: Option<(usize, bool)>,
    /// To write a note, or to do away with the one chosen.
    pub writes: Option<Writes>,
    /// The cursors on the ends of this span, or away where they are there (`Shelf::measures`): of a
    /// pair of edges, each on the channel of its edge (`ShelfState::pair`).
    pub measure: Option<Range<i64>>,
    /// The menu of what else there is to say of the notes, and where.
    pub notes_menu: Option<Pos2>,
    /// What stood at the right was shut: the host's note, with it.
    pub note_shut: bool,
    /// To bring the rows of these channels into sight, the first above all.
    pub channels: Vec<usize>,
    /// To bring the row of the item selected into sight, where `Chosen::row` has it.
    pub item: bool,
    /// To bring this span of the axis into view.
    pub time: Option<Range<i64>>,
    /// To show this window, neither more nor less.
    pub window: Option<Range<i64>>,
    /// To scroll the rows back to where they were before the last `channels`, unless the reader has
    /// scrolled them since.
    pub rows_back: bool,
    /// What the reader asked of the note being written (`Shelf::writing`).
    pub form: Option<FormAsk>,
    /// The reader has just set the shelf's height.
    pub resized: bool,
}

/// What a frame of a shelf is drawn from.
struct Scene<'a> {
    p: &'a Palette,
    analyses: Vec<Analysis<'a>>,
    /// The mark of each analysis, as the foot has it.
    marks: Vec<icons::Mark>,
    /// Whether the window counts each analysis's items rather than holding them.
    counted: Vec<bool>,
    /// What the shelf read of each analysis's window.
    chosen: &'a Chosen,
    r: Option<&'a Running>,
    recipe: Option<&'a Recipe>,
    facts: &'a Facts,
    names: &'a [(usize, &'a str)],
    timebase: Ratio,
    length: i64,
    window: Range<i64>,
    notes: Notes<'a>,
    cursors: Option<Range<i64>>,
    /// The selected item where it is a summary with a length: its kind's name, and its span.
    session: Option<(String, Range<i64>)>,
    /// Whether a step can go from the selected item to the previous, then to the next, and what an
    /// item of its row is called.
    steps: [bool; 2],
    called: String,
    exports: bool,
    /// The roles the graph draws its wires in: the recording's, then the decoders'.
    roles: Vec<Role>,
}

impl Scene<'_> {
    /// The name channel `c` shows under, and its whole one.
    fn named(&self, c: usize) -> Name<'_> {
        Name::of(self.names, self.facts, c)
    }

    /// The name that is drawn for channel `c`.
    fn channel(&self, c: usize) -> &str {
        self.named(c).shown
    }

    /// Channel `c` in a list to choose from.
    fn choice(&self, c: usize) -> Choice<'_> {
        let name = self.named(c);
        Choice::new(name.shown).whole(name.whole)
    }

    /// The name channel `c` is said and copied by.
    fn whole(&self, c: usize) -> &str {
        self.named(c).whole
    }

    /// The tick of channel `c`'s source: what a time of that channel alone reads to.
    fn step(&self, c: usize) -> Ratio {
        self.facts.steps.get(c).copied().unwrap_or(self.facts.step)
    }

    /// The place of the analysis of this `id`.
    fn lane(&self, id: &str) -> Option<usize> {
        self.analyses.iter().position(|a| a.id == id)
    }
}

/// The shelf and the foot of a view, drawn after its graph.
pub struct Shelf<'a> {
    palette: &'a Palette,
    state: &'a mut ShelfState,
    viewer: &'a Viewer,
    shown: &'a Shown,
    /// The plot, which Escape in the shelf gives the focus.
    plot: Id,
    decoded: Option<(&'a Decode, &'a mut DecodeState)>,
    names: &'a [(usize, &'a str)],
    notes: Notes<'a>,
    cursors: Option<Range<i64>>,
    measures: bool,
    shape: Option<&'a [ChannelShape]>,
    writing: Option<Writing<'a>>,
    lays: Option<&'a mut Lays>,
}

/// What the pointer rests on in the shelf, and what was asked in it.
#[derive(Default)]
struct Did {
    lit: Option<Span>,
    acts: Vec<Act>,
    form: Option<FormAsk>,
    reads: Vec<usize>,
    sees: Option<Sees>,
}

/// Where the list from A to B goes on the plot (`Asks`), or back from.
#[derive(Default)]
struct Sees {
    channel: Option<usize>,
    window: Option<Range<i64>>,
    back: bool,
}

impl Asks {
    fn see(&mut self, sees: Sees) {
        self.channels = sees.channel.into_iter().collect();
        (self.window, self.rows_back) = (sees.window, sees.back);
    }
}

impl<'a> Shelf<'a> {
    /// Over what the graph `shown` drew of `viewer`, whose response is `plot`'s.
    pub fn new(
        palette: &'a Palette,
        state: &'a mut ShelfState,
        viewer: &'a Viewer,
        shown: &'a Shown,
        plot: Id,
    ) -> Self {
        Self {
            palette,
            state,
            viewer,
            shown,
            plot,
            decoded: None,
            names: &[],
            notes: Notes::default(),
            cursors: None,
            measures: false,
            shape: None,
            writing: None,
            lays: None,
        }
    }

    pub fn decoded(mut self, decode: &'a Decode, state: &'a mut DecodeState) -> Self {
        self.decoded = Some((decode, state));
        self
    }

    /// The names channels show under, where they are others than the recording's own.
    pub fn names(mut self, names: &'a [(usize, &'a str)]) -> Self {
        self.names = names;
        self
    }

    pub fn notes(mut self, notes: Notes<'a>) -> Self {
        self.notes = notes;
        self
    }

    /// From the host's cursor A to its B, where it has both: a list can be of what meets that.
    pub fn marked(mut self, cursors: Option<Range<i64>>) -> Self {
        self.cursors = cursors.filter(|s| s.end > s.start);
        self
    }

    /// The host can put its cursors on the ends of what is selected (`Asks::measure`).
    pub fn measures(mut self, on: bool) -> Self {
        self.measures = on;
        self
    }

    /// How the graph moves and trims the channels (`GraphState::shaped`): the time between two wires
    /// is of them as they are drawn.
    pub fn shaped(mut self, shape: &'a [ChannelShape]) -> Self {
        self.shape = Some(shape);
        self
    }

    /// The note the reader is writing, whose form stands in the card's place: `Asks::form` has what
    /// they ask of it.
    pub fn writing(mut self, writing: Option<Writing<'a>>) -> Self {
        self.writing = writing;
        self
    }

    /// The persistence views the graph shows (`Graph::lays`): the foot's entry opens one, and goes
    /// back to the rows. While one shows, the shelf is out of its way, and what the reader opens
    /// here has the rows come back.
    pub fn lays(mut self, lays: &'a mut Lays) -> Self {
        self.lays = Some(lays);
        self
    }

    /// The decode, held while a frame draws the shelf, with the decoders that it has by now.
    fn held(&mut self, ctx: &egui::Context) -> Option<InnerGuard<'a>> {
        let (decode, state) = self.decoded.as_mut()?;
        let decode: &'a Decode = decode;
        let g = decode.lock();
        rebound_since(ctx, &g, state);
        Some(g)
    }

    /// Draws it in `room`, which `ShelfState::room` gave before the graph was drawn.
    pub fn show(mut self, ui: &mut Ui, room: Room) -> Asks {
        // One open as the frame began takes this frame's Escape.
        let popup = Popup::is_any_open(ui.ctx());
        let mut g = self.held(ui.ctx());
        let mut bound = g.as_mut().and_then(|g| g.bound());
        let mut asks = Asks::default();
        let mut did = Did::default();
        self.state.aside = self.lays_show();
        let (then, back) = self.state.writes(self.writing.is_some());
        did.acts.extend(then);
        // A form that takes the focus has something to say.
        self.state.in_front |= self.writing.as_ref().is_some_and(|w| w.form.focus);
        did.acts.extend(self.tool());
        let writes = self.notes.may_write.is_some();
        let r = bound.as_mut().map(|(r, _)| &mut **r);
        let entries = present::decoding::foot(r, self.notes.rows.len(), writes);
        let wires = self.follow_pairs(ui);
        self.follow(&entries, bound.as_ref().map(|(r, _)| &**r));
        self.picked(ui, room, &mut did);
        self.renumber();
        self.state.alike.take(&self.notes);
        if self.state.open == Some(List::Notes) {
            source::sort(&mut self.state.kinds, self.notes);
        }
        let step = self.take_keys(ui, &mut did);
        let works = bound.as_mut().is_some_and(|(r, _)| self.ask(ui.ctx(), r));
        let works = self.seek(bound.as_mut().map(|(r, _)| &mut **r)) || works;
        let works = bound.as_mut().is_some_and(|(r, _)| self.cited(r)) || works;
        let held = bound.as_ref().map(|(r, recipe)| (&**r, *recipe));
        let r = held.map(|(r, _)| r);
        let ids = foot::ids(&entries, r);
        let facts = self.viewer.facts();
        let firsts = foot::first_wires(&entries, held, (&facts, self.names));
        let errors = entries.iter().find(|e| e.opens == Opens::Errors);
        self.state.unsearched |= errors.is_some_and(|e| e.count.is_none());
        foot::show(
            ui,
            self.palette,
            room.foot,
            (&entries, &firsts),
            (&ids, r),
            (self.state, wires, self.lays_entry().as_ref()),
            &mut did,
        );
        let shows = self.state.shows() && room.shelf.height() > 0.0;
        let edge = shows.then(|| self.edge(ui, room));
        // Under all the shelf holds, but known only once that is drawn.
        let under = ui.painter().add(Shape::Noop);
        let needed = self.state.needs;
        let beam = self.parts(ui, (room.shelf, &entries), held, step, &mut did);
        if let Some(beam) = &beam {
            let room = (room.above, room.shelf.top());
            join(ui, self.palette, (self.shown, room), (under, beam));
        }
        let joined = beam.is_some() && self.shown.column.held.is_some();
        self.light(ui, room.above, joined);
        if let Some((resized, lit)) = edge {
            asks.resized = resized;
            self.bar(ui, room.shelf, lit);
        }
        asks.reads = std::mem::take(&mut did.reads);
        asks.see(did.sees.take().unwrap_or_default());
        self.act(ui, bound.map(|(r, _)| r), did, &mut asks);
        asks.item = self.brings(needed);
        if works && let Some((decode, _)) = &self.decoded {
            decode.wake();
            ui.ctx().request_repaint();
        }
        self.leave(ui, room, popup, &mut asks);
        self.state.in_front |= asks.form == Some(FormAsk::Leave);
        // With no card to take the focus, the plot does.
        if back || !self.state.shows() && self.state.focus.is_some() {
            self.state.focus = None;
            ui.memory_mut(|m| m.request_focus(self.plot));
        }
        self.keep_noted();
        let showed = room.shelf.height() > 0.0;
        self.state.aside = self.lays_show();
        if self.state.shows() != showed && room.above.height() > 0.0 {
            ui.ctx().request_discard("the shelf came or went");
            ui.ctx().request_repaint();
        }
        asks
    }

    /// The notes the shelf shows, by their ids, for when the host gives others.
    fn keep_noted(&mut self) {
        let id = |n: Option<usize>| self.notes.rows.get(n?)?.id;
        let [a, b] = self.state.view.notes();
        let ids = [a, b, self.state.goes_to()].map(id);
        self.state.noted = (self.notes.generation, ids);
    }

    fn lays_show(&self) -> bool {
        self.lays.as_ref().is_some_and(|l| l.shown().is_some())
    }

    fn toggle_lays(&mut self) {
        if let Some(lays) = &mut self.lays {
            lays.toggle(self.cursors.clone());
        }
    }

    fn back_from_lays(&mut self) {
        if let Some(lays) = &mut self.lays {
            lays.show(None);
        }
        self.state.aside = false;
    }

    /// The persistence views' entry in the foot, where there is anything for one to be of.
    fn lays_entry(&self) -> Option<foot::LaysEntry> {
        let lays = self.lays.as_ref().filter(|l| l.any(self.viewer))?;
        let does = match lays.views().latest() {
            _ if self.state.aside => "Back to the timeline".to_owned(),
            Some(view) => lays.every(&view.table.anchor, persistence::By::Whole),
            None => match lays.holds().first() {
                Some(at) => format!(
                    "Lay {} over the others",
                    lays.every(&at, persistence::By::Whole)
                ),
                None => String::new(),
            },
        };
        Some(foot::LaysEntry {
            named: lays.named(persistence::By::Shown),
            whole: lays.named(persistence::By::Whole).map(|(name, _)| name),
            does,
            on: self.state.aside,
        })
    }

    /// What a cursor tool pressed on the plot opens here.
    fn tool(&self) -> Option<Act> {
        match self.shown.tool? {
            CursorTool::Measure => Some(Act::Toggle(List::Cursors)),
            CursorTool::Pairs => Some(Act::Pairs(Does::Every)),
            _ => None,
        }
    }

    /// Lights on the plot what the list A to B went to, and the pair selected where what joins its
    /// card to the plot hasn't.
    fn light(&self, ui: &Ui, plot: Rect, joined: bool) {
        let clip = ui.clip_rect().intersect(plot);
        let plot = ui.painter().with_clip_rect(clip);
        if self.state.open == Some(List::Cursors) {
            self.state.table.light(&plot, self.shown, self.palette);
        }
        if let Some(one) = self.state.pairs.selected.filter(|_| !joined) {
            table::light(&one.span(), &plot, self.shown, self.palette);
        }
    }

    /// Has the time between two wires go on with what it reads, and opens it on the edges at the
    /// cursors once they are found. Whether there is a wire to read.
    fn follow_pairs(&mut self, ui: &Ui) -> bool {
        let facts = self.viewer.facts();
        let source = pairs::Source {
            viewer: self.viewer,
            shown: self.shown,
            facts: &facts,
            shape: self.shape,
        };
        let state = &mut *self.state;
        let open = state.open == Some(List::Pairs);
        if state.pairs.follow(ui, &source, open) {
            state.open(Some(List::Pairs));
        }
        if state.stands == Some(Stands::Pair) && state.pairs.selected.is_none() {
            (state.stands, state.in_front) = (None, false);
        }
        let wires = !source.wires().is_empty();
        if open && !wires {
            state.open(None);
        }
        wires
    }

    /// Asks the decode for what the open list lists. Whether its worker has more to do.
    fn ask(&mut self, ctx: &egui::Context, r: &mut Running) -> bool {
        let window = &self.shown.window;
        let width = self.shown.plot.end - self.shown.plot.start;
        let stands = self.state.stood == *window;
        if !stands {
            self.state.stood = window.clone();
            if self.state.asked.is_some() && self.state.over == Over::Window {
                ctx.request_repaint();
            }
        }
        let counted = |r: &Running, k| r.source(k, window).counted(window, width);
        let cursors = &self.cursors;
        let spans = |over: &Over| match over {
            Over::Cursors => cursors.clone(),
            Over::Item(_, span) => Some(span.clone()),
            Over::All | Over::Window => None,
        };
        let mut works = source::ask(self.state, r, (window, stands), counted, &spans);
        works |= self.state.takes_whole(r);
        // Errors nobody looked for are looked for once the reader has their list open.
        if self.state.open == Some(List::Errors) && r.search(SearchFor::Errors).is_none() {
            r.find_errors();
            return true;
        }
        works
    }

    /// Whether the item's row is to come into sight now: as the reader goes to it, and again once it
    /// stands here in full, for the shelf then covers all it will. The shelf had room for `needed`.
    fn brings(&mut self, needed: f32) -> bool {
        let stands = self.decoded.as_ref().is_some_and(|(_, state)| {
            state.chosen.selected.is_some()
                && state.chosen.shown().map(|k| k.at) == state.chosen.selected
        });
        let (goes, asks) = match self.state.goes {
            Some(false) => (Some(true), true),
            Some(true) if stands && self.state.needs == needed => (None, true),
            still => (still, false),
        };
        self.state.goes = goes;
        asks
    }

    /// Finds the notes the list goes by in another reading of them.
    fn renumber(&mut self) {
        let (generation, ids) = self.state.noted;
        if generation != self.notes.generation {
            let place = |id| self.notes.rows.iter().position(|note| note.id == Some(id));
            let [a, b, to] = ids.map(|id| id.and_then(place));
            self.state.view.renumber([a, b]);
            if let Some(Act::Go(RowKey::Note(n), _)) = &mut self.state.then {
                match to {
                    Some(to) => *n = to,
                    None => self.state.then = None,
                }
            }
        }
    }

    /// Looks for what is typed in the find, while its list is open.
    fn seek(&mut self, r: Option<&mut Running>) -> bool {
        // While the decoders are bound again there is nothing to look in.
        if self.state.open != Some(List::Find) || (self.decoded.is_some() && r.is_none()) {
            return false;
        }
        let query = |s: &ShelfState| s.find.sought.as_ref().map(|s| s.query.clone());
        let was = query(self.state);
        let works = source::seek(&mut self.state.find, r, self.notes);
        if query(self.state) != was {
            self.state.view.anew();
        }
        works
    }

    /// Goes to the item whose citation the reader took, once the decode has it. Whether its worker
    /// has more to do.
    fn cited(&mut self, r: &mut Running) -> bool {
        // A note begun meanwhile keeps the card.
        let on = !self.state.writing;
        let find = &mut self.state.find;
        let Some(cited) = find.cited.as_mut().filter(|c| on && c.missing.is_none()) else {
            return false;
        };
        let asked = r.request_citation(&cited.citation);
        match asked.and_then(|asked| Ok((asked, r.citation_target(&cited.citation)?))) {
            Ok((_, Some((span, lane, id)))) => {
                find.cited = None;
                self.go(Some(r), (lane, id), Some(span));
                false
            }
            Ok((asked, None)) => asked,
            Err(why) => {
                cited.missing = Some(why);
                false
            }
        }
    }

    /// Lets go of a list whose entry the foot no longer has, of a span that went, and of an item no
    /// longer selected.
    fn follow(&mut self, entries: &[Entry], r: Option<&Running>) {
        let ids = foot::ids(entries, r);
        // While the decoders are bound again their lists wait.
        let binding = self.decoded.is_some() && r.is_none();
        if self.state.open == Some(List::Cursors) {
            if !Table::has(self.shown) {
                self.state.open(None);
            }
        } else if let Some(open) = self.state.open.as_ref().filter(|o| **o != List::Pairs) {
            let entry = ids.iter().position(|id| id == open);
            match (entry.map(|k| &entries[k]), r) {
                (None, _) if !binding => self.state.open(None),
                (
                    Some(Entry {
                        opens: Opens::Decoder(k),
                        text,
                        ..
                    }),
                    Some(r),
                ) => {
                    let narrow = || Narrow::of(&r.lanes[*k].schema, *text);
                    let id = r.host.name(r.lanes[*k].id).to_owned();
                    self.state.narrow.entry(id).or_insert_with(narrow);
                }
                _ => {}
            }
        }
        if self.state.over == Over::Cursors && self.cursors.is_none() {
            self.state.over = Over::All;
        }
        let mut turned = false;
        if let Some((_, state)) = &self.decoded {
            let was = self.state.expects.as_deref();
            if was != Some(state.expected()) {
                turned = was.is_some();
                self.state.turned |= turned;
                self.state.expects = Some(state.expected().to_vec());
            }
        }
        if let Some(r) = r {
            self.state.grouped.take(r, turned);
            self.state.pinned = self.state.pinned.take().and_then(|p| p.among(r));
            if let Some(p) = &mut self.state.pinned {
                p.kept.about.mark(r, p.kept.at.0);
            }
            // Errors that the reader expects by now have no rows to narrow it to.
            let group = self.state.group.as_ref();
            if group.is_some_and(|of| r.expected().contains(of)) {
                self.state.group = None;
            }
        }
        if let Some((_, state)) = &self.decoded
            && state.chosen.selected.is_none()
            && !state.chosen.gone
            && self.state.stands == Some(Stands::Item)
            && self.state.pinned.is_none()
        {
            self.state.stands = None;
        }
    }

    /// Shows the item the reader has just gone to on the plot: one clicked where the shelf is to
    /// open, once a second click can't be of the same double click.
    fn picked(&mut self, ui: &Ui, room: Room, did: &mut Did) {
        let now = ui.input(|i| i.time);
        if let Some((_, state)) = &mut self.decoded
            && state.take_picked()
        {
            if self.writing.is_some() {
                let picked = state.chosen.selected;
                state.chosen.selected = state.chosen.shown().map(|kept| kept.at);
                did.acts.extend(picked.map(|(k, id)| Act::Link(k, id)));
                return;
            }
            let covers = room.foot.top() - MOST * (room.foot.top() - room.above.top());
            let clicked = ui.input(|i| {
                let at = i.pointer.interact_pos();
                at.filter(|_| i.pointer.any_click())
            });
            let low = clicked.is_none_or(|p| p.y > covers);
            let twice = clicked.is_some() && low && !self.state.shows();
            self.state.waits = Some((if twice { now + DOUBLE } else { now }, low));
            self.state.goes = None;
        }
        match self.state.waits {
            Some((at, low)) if at <= now => {
                self.state.waits = None;
                self.state.stand(Stands::Item);
                // One the shelf can't cover stays under the pointer.
                self.state.goes = low.then_some(false);
            }
            Some((at, _)) => ui.ctx().request_repaint_after_secs((at - now) as f32),
            None => {}
        }
    }

    /// The card's arrows to the one before and the next.
    fn arrows(&self) -> [Id; 2] {
        [false, true].map(|next| self.plot.with(("the card's step", next)))
    }

    /// The keys that work wherever the focus is but in a field: `/` opens the find, and N and P go
    /// to the next row or item and the one before, which is what they give, as a card's arrows do.
    fn take_keys(&mut self, ui: &Ui, did: &mut Did) -> Option<bool> {
        let ctx = ui.ctx();
        // Read before the card is drawn, so that the list goes on in the same pass.
        let pressed = |id: &Id| ctx.read_response(*id).is_some_and(|r| r.clicked());
        let arrow = self.arrows().iter().position(pressed).map(|k| k == 1);
        let may = letters(ctx);
        if may && KEYS.typed(ctx, keys::VIEW).contains(&'/') {
            did.acts.push(Act::Open(List::Find));
        }
        if !self.state.shows() || self.state.writing {
            return None;
        }
        let keys = [(Key::N, true), (Key::P, false)];
        let mut keys = keys.into_iter().filter(|_| may);
        let step = arrow.or_else(|| {
            keys.find_map(|(key, next)| KEYS.take(ctx, keys::SHELF_ANY, key).then_some(next))
        });
        // From A to B there are no rows to go to.
        let open = (self.state.open.as_ref()).filter(|list| **list != List::Cursors);
        match (step, open, self.state.stands) {
            (Some(next), None, Some(Stands::Item)) => did.acts.push(Act::Step(next)),
            (Some(next), None, Some(Stands::Note)) => did.acts.push(Act::NoteStep(next)),
            (Some(next), None, Some(Stands::Pair)) => {
                did.acts.push(Act::Pairs(Does::Step(next)));
            }
            _ => return step,
        }
        None
    }

    /// The shelf's upper edge, which the pointer drags; whether the reader has just let go of it,
    /// and whether its bar is lit.
    fn edge(&mut self, ui: &Ui, room: Room) -> (bool, bool) {
        let (shelf, left) = (room.shelf, room.above.height() + room.shelf.height());
        let id = ui.unique_id().with("the edge of the shelf");
        let strip = shelf.with_max_y(shelf.top() + EDGE);
        let response = ui.interact(strip, id, Sense::click_and_drag());
        let mut to = grip::asked(ui.ctx(), id, shelf.height())
            .or_else(|| stepped(&response, shelf.height()));
        let mut resized = to.is_some() || response.drag_stopped();
        if response.double_clicked()
            || response.has_focus() && KEYS.take(ui.ctx(), keys::SHELF_EDGE, Key::Enter)
        {
            (self.state.height, to, resized) = (None, None, true);
            ui.ctx().request_repaint();
        }
        if let Some(at) = response.interact_pointer_pos() {
            if response.drag_started() {
                let from = ui.input(|i| i.pointer.press_origin()).unwrap_or(at);
                self.state.held = shelf.top() - from.y;
            }
            if response.dragged() {
                to = Some(shelf.bottom() - at.y - self.state.held);
            }
        }
        let most = (left - LEAST).max(LEAST);
        if let Some(to) = to {
            let to = to.clamp(LEAST, most).round();
            resized &= self.state.height != Some(to) || !response.dragged();
            self.state.height = Some(to);
            ui.ctx().request_repaint();
        }
        grip::splitter(
            &response,
            "Height of the shelf",
            shelf.height(),
            LEAST..=most,
        );
        let focused = response.has_focus() && keyboard_last(ui.ctx());
        let lit = response.hovered() || response.dragged() || focused;
        if response.hovered() || response.dragged() {
            ui.set_cursor_icon(CursorIcon::ResizeVertical);
        }
        let p = self.palette;
        let painter = ui.painter();
        painter.rect_filled(shelf, 0.0, ui.visuals().panel_fill);
        painter.hline(shelf.x_range(), shelf.top() + 0.5, Stroke::new(1.0, p.hair));
        (resized, lit)
    }

    /// The bar the pointer drags it by, over what the shelf holds.
    fn bar(&self, ui: &Ui, shelf: Rect, lit: bool) {
        let middle = pos2(shelf.center().x, shelf.top() + EDGE / 2.0);
        let (p, painter) = (self.palette, ui.painter());
        grip::bar(p, painter, grip::EDGE, middle, false, shelf.width(), lit);
    }

    fn standing(&self) -> Standing<'a> {
        Standing {
            shown: self.shown,
            viewer: self.viewer,
            plot: self.plot,
            arrows: self.arrows(),
            measures: self.measures,
            shape: self.shape,
        }
    }

    /// The list and what stands beside it, in `room`, over the analyses `held` runs, which the foot
    /// has among its `entries`. What joins the card in it to the plot.
    fn parts(
        &mut self,
        ui: &mut Ui,
        (room, entries): (Rect, &[Entry]),
        held: Option<(&Running, &Recipe)>,
        step: Option<bool>,
        did: &mut Did,
    ) -> Option<Beam> {
        let note = (self.notes.card.zip(self.notes.chosen))
            .filter(|_| self.state.notes_stand())
            .and_then(|(card, n)| Some((self.notes.rows.get(n)?.at.as_ref()?, &*card.channels)));
        let pair = self.state.pair();
        let note = note.or(pair.as_ref().map(|(at, channels)| (at, &**channels)));
        if note.is_none()
            && let Some((_, state)) = &mut self.decoded
        {
            state.chosen.no_note();
        }
        // A step from the selected item reads around it though no shelf shows.
        let selected = (self.decoded.as_ref())
            .is_some_and(|(_, state)| state.chosen.selected.is_some() || state.chosen.gone);
        if !self.state.shows() && !selected {
            self.state.traces.let_go();
            return None;
        }
        let r = held.map(|(r, _)| r);
        let window = self.shown.window.clone();
        let analyses = r.map_or_else(Vec::new, |r| analyses(r, &window));
        let none = Chosen::default();
        let stands = self.standing();
        let (chosen, around) = match &mut self.decoded {
            Some((_, state)) => {
                if let Some(((r, recipe), note)) = held.zip(note) {
                    let window = &window;
                    let of = Of {
                        r,
                        recipe,
                        window,
                        moment: true,
                    };
                    state.chosen.note(note, (&analyses, &of));
                }
                if selected || matches!(self.state.open, Some(List::Decoder(_))) {
                    let (asked, chosen) = (self.state.asked.as_mut(), &mut state.chosen);
                    let asked = (asked, self.state.behind.as_mut());
                    source::read(ui.ctx(), asked, chosen, held, (&analyses, &window));
                }
                let around = r.map(|r| state.around(r, &window));
                (&state.chosen, around.unwrap_or_default())
            }
            None => (&none, Around::default()),
        };
        let width = self.shown.plot.end - self.shown.plot.start;
        let counted = |k| r.is_some_and(|r| r.source(k, &window).counted(&window, width));
        let facts = &self.viewer.facts();
        let scene = Scene {
            p: self.palette,
            counted: (0..analyses.len()).map(counted).collect(),
            marks: foot::marks(entries, analyses.len()),
            analyses,
            chosen,
            r,
            recipe: held.map(|(_, recipe)| recipe),
            facts,
            names: self.names,
            timebase: facts.timebase,
            length: r.map_or(facts.length, |r| r.recording.length()),
            window: window.clone(),
            notes: self.notes,
            cursors: self.cursors.clone(),
            session: around.session,
            steps: around.steps,
            called: around.called,
            exports: self.state.exports,
            roles: roles(facts, r),
        };
        let writing = self.writing.as_mut();
        stands.beside(ui, (room, step), self.state, &scene, (writing, did))
    }

    /// Escape with the focus in the shelf or the foot, in `room`, gives the plot the focus, but where a
    /// `popup` took it. It lets go of a note being written, on the plot too and with the focus
    /// nowhere, as a press on a button leaves it.
    fn leave(&mut self, ui: &Ui, room: Room, popup: bool, asks: &mut Asks) {
        let under = !ui.memory(|m| m.allows_interaction(ui.layer_id()));
        let ours = self.state.focus_in && !popup && !under;
        let escaped = ours && KEYS.take(ui.ctx(), keys::SHELF, Key::Escape);
        // It stops what takes long first.
        let anywhere = escaped || self.shown.escaped;
        let open = self.state.open.as_ref().filter(|_| !self.state.writing);
        let mut decoded = self.decoded.as_mut().map(|(_, state)| state);
        let stops = (anywhere && decoded.as_mut().is_some_and(|state| state.stop_look()))
            || match open {
                Some(List::Cursors) => escaped && self.state.table.stop(),
                Some(List::Pairs) => anywhere && self.state.pairs.stop(),
                _ => false,
            };
        let reads = self.state.open == Some(List::Pairs) && self.state.pairs.reads();
        let looks = decoded.is_some_and(|state| state.looks());
        hold_escape(ui.ctx(), self.plot, reads || looks);
        if stops {
            // Escape has had the focus let go of.
            match escaped {
                true => self.state.view.focus = true,
                false => ui.memory_mut(|m| m.request_focus(self.plot)),
            }
            ui.ctx().request_repaint();
            return;
        }
        if self.state.writing {
            if anywhere {
                let placed = self.shown.marks[0].is_some();
                let form = self.writing.as_mut().map(|w| &mut *w.form);
                asks.form = Some(match form.filter(|f| placed && f.floats() && !f.busy()) {
                    Some(form) => {
                        // Escape has had the field let go of the focus.
                        let field = |f| ui.memory(|m| m.had_focus_last_frame(f));
                        if form.field.is_some_and(field) {
                            form.resume();
                        }
                        FormAsk::Unplace
                    }
                    None => FormAsk::Leave,
                });
            }
        } else if escaped {
            ui.memory_mut(|m| m.request_focus(self.plot));
        }
        // In a frame with a press, from where it came: reading the focused widget's response then
        // would let go of its focus where the press missed it, as one on a row misses the list.
        let focus = ui.memory(|m| m.focused());
        let press = ui.input(|i| {
            (i.pointer.any_pressed() || i.pointer.any_click()).then(|| i.pointer.interact_pos())
        });
        let place = match press {
            Some(on) => focus.and(on).map(Rect::from_pos),
            // The plot goes on under the shelf.
            None => (focus.filter(|id| *id != self.plot))
                .and_then(|id| ui.ctx().read_response(id))
                .filter(|r| r.layer_id == ui.layer_id())
                .map(|r| r.rect),
        };
        let place = place.filter(|r| room.shelf.union(room.foot).intersects(*r));
        // One of the form's that is scrolled out of sight.
        let field = self.writing.as_ref().and_then(|w| w.form.field);
        let form = focus.is_some() && focus == field;
        let card = split(self.state, room.shelf).1;
        self.state.focus_in = place.is_some() || form || focus.is_none() && self.state.writing;
        self.state.at = match place {
            _ if form || focus.is_none() => At::Card,
            Some(r) if card.is_some_and(|card| card.intersects(r)) => At::Card,
            Some(_) => At::List,
            None => At::Elsewhere,
        };
    }
}

/// Has the graph of `plot` leave the next Escape on it to the shelf, which stops what it reads or the
/// look for the next item by that before the cursors go.
fn hold_escape(ctx: &egui::Context, plot: Id, reads: bool) {
    let id = keys::held_escape(plot);
    ctx.data_mut(|d| match reads {
        true => _ = d.insert_temp(id, ()),
        false => d.remove::<()>(id),
    });
}

/// Joins a card's item on the plot, over `top` in `above`, to its cells, `under` what else the shelf
/// holds.
fn join(
    ui: &Ui,
    p: &Palette,
    (shown, (above, top)): (&Shown, (Rect, f32)),
    (under, beam): (ShapeIdx, &Beam),
) {
    let shapes = beam.shapes(shown, top + 1.0, p);
    ui.painter().set(under, Shape::Vec(shapes));
    let clip = ui.clip_rect().intersect(above);
    let plot = ui.painter().with_clip_rect(clip);
    beam.wash(&plot, shown, top, p.wash);
}

/// The button that shuts what stands at the right, in `at`, and the line that parts it from a list
/// `beside` it.
fn ends(ui: &mut Ui, p: &Palette, at: Rect, beside: bool, did: &mut Did) {
    if shut(ui, p, at) {
        did.acts.push(Act::Unselect);
    }
    if beside {
        let hair = Stroke::new(1.0, p.hair);
        ui.painter().vline(at.left() - 0.5, at.y_range(), hair);
    }
}

/// How tall the keys make the shelf whose edge answers as `edge`, `now` as tall.
fn stepped(edge: &Response, now: f32) -> Option<f32> {
    if !edge.has_focus() {
        return None;
    }
    let filter = EventFilter {
        vertical_arrows: true,
        ..EventFilter::default()
    };
    (edge.ctx).memory_mut(|m| m.set_focus_lock_filter(edge.id, filter));
    [(Key::ArrowUp, 1.0), (Key::ArrowDown, -1.0)]
        .into_iter()
        .find_map(|(key, way)| {
            let far = KEYS.take(&edge.ctx, keys::SHELF_EDGE, Press::Shift(key));
            let near = || KEYS.take(&edge.ctx, keys::SHELF_EDGE, key);
            let step = ROW_STEP[usize::from(far)];
            (far || near()).then_some(now + way * step)
        })
}

/// What stands at the right: the card of the item selected or of the host's note, or the form of one
/// being written, and beside it the card that was kept.
struct Standing<'s> {
    shown: &'s Shown,
    viewer: &'s Viewer,
    plot: Id,
    arrows: [Id; 2],
    measures: bool,
    shape: Option<&'s [ChannelShape]>,
}

impl Standing<'_> {
    /// Draws the open list in `room`, which goes the way `step` says, and what stands beside it.
    /// What joins that to the plot.
    fn beside(
        &self,
        ui: &mut Ui,
        (room, step): (Rect, Option<bool>),
        state: &mut ShelfState,
        scene: &Scene<'_>,
        (writing, did): (Option<&mut Writing<'_>>, &mut Did),
    ) -> Option<Beam> {
        let shows = state.shows() && room.height() > 0.0;
        let did_other = ui.input(|i| i.pointer.any_pressed());
        let stood = match state.stands {
            Some(Stands::Note) => scene.notes.chosen.map(RowKey::Note),
            Some(Stands::Pair) => state.pairs.selected.map(|one| one.key()),
            _ => (scene.chosen.shown()).map(|kept| RowKey::Item(kept.at.0, kept.at.1)),
        };
        let steps = |act: &Act| {
            matches!(
                act,
                Act::Step(_) | Act::NoteStep(_) | Act::Pairs(Does::Step(_))
            )
        };
        let stepped = step.is_some() || did.acts.iter().any(steps);
        (state.stays).take((did_other, stepped), stood);
        let (list, item) = match shows {
            true => split(state, room),
            false => (None, None),
        };
        (state.listed, state.left) = (None, false);
        let mut needs = self.list(ui, (room.width(), list, step), state, scene, did);
        if state.stands == Some(Stands::Pair) {
            state.listed = state.pairs.place();
        }
        let mut beam = None;
        if let Some(at) = item {
            let sides = (list.is_some(), room.width() >= BOTH);
            let steps = state.stays.by_step && writing.is_none();
            let (tall, joins) = self.show(ui, (at, sides), state, scene, (writing, did));
            if !steps || state.cards[0].moment.whole() {
                needs = needs.max(tall);
            }
            beam = joins;
            ends(ui, scene.p, at, list.is_some(), did);
        }
        state.traces.ask(self.viewer);
        let [card, kept] = &mut state.cards;
        // One waits at a time: another ask would take its place.
        if !card.moment.ask(ui.ctx(), self.viewer) {
            kept.moment.ask(ui.ctx(), self.viewer);
        }
        if shows {
            state.grows(ui.ctx(), needs);
        }
        beam
    }

    /// Draws the open list in `list`, of a shelf as wide as `wide`: where it has no place it is
    /// followed all the same. How tall what it holds is.
    fn list(
        &self,
        ui: &mut Ui,
        (wide, list, step): (f32, Option<Rect>, Option<bool>),
        state: &mut ShelfState,
        scene: &Scene<'_>,
        did: &mut Did,
    ) -> f32 {
        let (shown, viewer) = (self.shown, self.viewer);
        let open = state.open.clone();
        if matches!(open, None | Some(List::Cursors | List::Pairs)) {
            state.traces.let_go();
        }
        match open {
            None => 0.0,
            Some(List::Cursors) => {
                (state.marks, state.over) = (Marks::default(), Over::All);
                let on = On {
                    scene,
                    shown,
                    viewer,
                };
                state.table.show(ui, list, &on, did)
            }
            Some(List::Pairs) => {
                (state.marks, state.over) = (Marks::default(), Over::All);
                let from = pairs::Source {
                    viewer,
                    shown,
                    facts: scene.facts,
                    shape: self.shape,
                };
                let from = &from;
                let on = pairs::On { scene, from, wide };
                (state.pairs).show(ui, list, &on, (&mut state.view, step), did)
            }
            Some(open) => {
                // Its rows are read for the strip's marks and a step though the item has its place.
                let at = (list.unwrap_or(Rect::NOTHING), list.is_some());
                let needs = head::list(ui, at, state, scene, (&open, step), did);
                if state.turned { 0.0 } else { needs }
            }
        }
    }

    /// Draws what stands in `at`, which `sides` says whether a list is beside, and whether two
    /// cards have room there. How tall what it holds is, and what joins it to the plot.
    fn show(
        &self,
        ui: &mut Ui,
        (at, sides): (Rect, (bool, bool)),
        state: &mut ShelfState,
        scene: &Scene<'_>,
        (writing, did): (Option<&mut Writing<'_>>, &mut Did),
    ) -> (f32, Option<Beam>) {
        let pinned = state.pinned.take();
        let item = state.stands == Some(Stands::Item) && writing.is_none();
        // While the decoders are bound again, or can't be, there are none to say anything of an
        // item.
        let here = |kept: &&KeptItem| kept.at.0 < scene.analyses.len();
        let now = (scene.chosen.shown()).filter(|kept| item && here(kept));
        let kept = (pinned.as_ref().map(|p| &p.kept))
            .filter(|kept| here(kept) && now.is_none_or(|now| now.at != kept.at));
        let selected = !item || scene.chosen.selected.is_some() || scene.chosen.gone;
        let how = How {
            kept: false,
            alone: false,
            shuts: false,
            back: state.open.is_some() && !sides.0,
            pinned: (pinned.as_ref()).is_some_and(|p| Some(p.kept.at) == now.map(|now| now.at)),
            pins: sides.1,
            measures: self.measures,
            listed: state.listed,
            left: state.left,
            counted: matches!(state.open, Some(List::Find | List::Errors)),
            steps: self.arrows,
            focus: None,
        };
        let (left, right) = halves(at, selected, kept.is_some());
        let [first, second] = &mut state.cards;
        // The one kept goes on as it was drawn, wherever it stands.
        if kept.is_some_and(|kept| first.of == Some(kept.at))
            || now.is_some_and(|now| second.of == Some(now.at))
        {
            std::mem::swap(first, second);
        }
        let (mut needs, mut beam) = (0.0_f32, None);
        if let Some((at, kept)) = right.zip(kept) {
            let how = How {
                kept: true,
                shuts: true,
                pinned: true,
                ..how
            };
            let card = Card {
                scene,
                shown: self.shown,
                kept,
                how,
            };
            (needs, _) = card.show(ui, at, second, did);
            if left.is_some() {
                let line = Stroke::new(1.0, scene.p.rule);
                ui.painter().vline(at.left() - 0.5, at.y_range(), line);
            }
        }
        if let Some(at) = left {
            let shuts = right.is_none();
            let on = (at, How { shuts, ..how });
            let (tall, joins) = self.first(ui, on, state, (scene, now), (writing, did));
            (needs, beam) = (needs.max(tall), joins);
        }
        state.pinned = pinned;
        (needs, beam)
    }

    /// Draws the first card in `at`: of the note being written, else of the item `now` selected,
    /// else of the note chosen. How tall what it holds is, and what joins it to the plot.
    fn first(
        &self,
        ui: &mut Ui,
        (at, how): (Rect, How),
        state: &mut ShelfState,
        (scene, now): (&Scene<'_>, Option<&KeptItem>),
        (writing, did): (Option<&mut Writing<'_>>, &mut Did),
    ) -> (f32, Option<Beam>) {
        let note = scene.notes.card.zip(scene.notes.chosen);
        let stands = writing.is_some() || now.is_some() || note.is_some();
        let takes = stands && state.focus.is_some() && takes_focus(ui);
        let focus = state.focus.take_if(|_| takes);
        let how = How { focus, ..how };
        let (first, shown) = (&mut state.cards[0], self.shown);
        if let Some(writing) = writing {
            let how = How { back: false, ..how };
            let id = self.plot;
            let form = FormOn {
                scene,
                shown,
                how,
                id,
            };
            return form.show(ui, at, writing, (first, did));
        }
        if let Some(kept) = now {
            let card = Card {
                scene,
                shown,
                kept,
                how,
            };
            return card.show(ui, at, first, did);
        }
        if state.stands == Some(Stands::Pair) {
            let pair = PairOn::of(&state.pairs, (scene, shown), how);
            return pair.map_or((0.0, None), |pair| pair.show(ui, at, first, did));
        }
        let Some((note, n)) = note else {
            let item = state.stands == Some(Stands::Item);
            return (card::empty(ui, at, scene, item), None);
        };
        let card = NoteOn {
            scene,
            shown,
            note,
            n,
            nth: state.alike.nth,
            steps: state.alike.beside.map(|to| to.is_some()),
            how,
        };
        (card.show(ui, at, first, did), None)
    }
}

/// Where in `at` what is `selected` goes, and the card that is `kept`.
fn halves(at: Rect, selected: bool, kept: bool) -> (Option<Rect>, Option<Rect>) {
    let x = at.center().x.round();
    match (selected, kept) {
        (true, true) => (Some(at.with_max_x(x)), Some(at.with_min_x(x + 1.0))),
        (false, true) => (None, Some(at)),
        (_, false) => (Some(at), None),
    }
}

/// Where the list goes in the shelf's `room`, and what is selected.
fn split(state: &ShelfState, room: Rect) -> (Option<Rect>, Option<Rect>) {
    let room = room.with_min_y(room.top() + EDGE);
    // Two cards may take of the list's room, and where that is too little, its place.
    let cards = if state.pinned.is_some() {
        2.0 * CARD
    } else {
        0.0
    };
    let share = match state.open {
        Some(List::Cursors) => MEASURED,
        _ => LIST,
    };
    let list = (room.width() * share).min(room.width() - cards);
    match (
        state.open.is_some(),
        state.stands.is_some() || state.writing,
    ) {
        (true, true) if room.width() >= BOTH && list >= LISTED => {
            let x = (room.left() + list).round();
            (Some(room.with_max_x(x)), Some(room.with_min_x(x + 1.0)))
        }
        (true, true) if state.in_front => (None, Some(room)),
        (true, _) => (Some(room), None),
        (false, true) => (None, Some(room)),
        (false, false) => (None, None),
    }
}

/// The roles a graph draws the decoded `facts` in: the recording's, then those of the decoders
/// that paint its wires (`Graph::roles`).
pub(crate) fn roles(facts: &Facts, r: Option<&Running>) -> Vec<Role> {
    let mut roles = facts.roles.to_vec();
    let painted = r.into_iter().flat_map(|r| {
        let lanes = r.painted().into_iter().map(|(_, k)| k);
        lanes.flat_map(|k| decoder_roles(&r.lanes[k].schema))
    });
    for role in painted {
        if !roles.iter().any(|had| had.name == role.name) {
            roles.push(role);
        }
    }
    roles
}

/// Whether what is drawn in `ui` keeps a focus it asks for. In the frame after a question went,
/// what was under it still loses it, as what a click missed does in the click's, so whoever waits
/// for it asks again in the next.
fn takes_focus(ui: &Ui) -> bool {
    let clicks = ui.input(|i| i.pointer.any_pressed() || i.pointer.any_click());
    let takes = !clicks && ui.memory(|m| m.allows_interaction(ui.layer_id()));
    if !takes {
        ui.ctx().request_repaint();
    }
    takes
}

/// The ✕ at the top right of what is selected, in `at`; whether it was pressed.
fn shut(ui: &mut Ui, p: &Palette, at: Rect) -> bool {
    // Its right edge stays where it is, however large the host's style has its buttons.
    let side = button_height(ui).max(26.0);
    let corner = pos2(at.right() - SHUTS + 28.0 - side, at.top());
    let ui = &mut within(ui, Rect::from_min_size(corner, Vec2::splat(side)), "shut");
    icons::button(ui, p, icons::Mark::Shut, "Shut what's selected").clicked()
}

/// `ui`'s child at `at`, which it doesn't draw past, what it lays out touching.
fn within(ui: &mut Ui, at: Rect, salt: &str) -> Ui {
    let layout = Layout::top_down(Align::Min);
    let mut ui = ui.new_child(placed(ui, at, salt).layout(layout));
    ui.shrink_clip_rect(at);
    ui.spacing_mut().item_spacing.y = 0.0;
    ui
}

/// A part of `ui` at `at`, whose controls keep their ids, and with them the focus, whatever else is
/// drawn before it.
fn placed(ui: &Ui, at: Rect, salt: &str) -> UiBuilder {
    UiBuilder::new()
        .scope_id(ui.scope_id().with(salt))
        .max_rect(at)
}

/// `r`'s analyses as a frame that shows `window` reads them.
pub(crate) fn analyses<'r>(r: &'r Running, window: &Range<i64>) -> Vec<Analysis<'r>> {
    let of = |k: usize| {
        let lane = &r.lanes[k];
        Analysis {
            id: r.host.name(lane.id),
            name: &lane.name,
            schema: &lane.schema,
            labels: &lane.labels,
            store: r.source(k, window).store,
            reads: lane.reads,
            map: lane.map,
        }
    };
    (0..r.lanes.len()).map(of).collect()
}
