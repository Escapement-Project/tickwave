//! What the reader does in a shelf, done once all of a frame is drawn: what drew it only read.

use std::ops::Range;

use egui::{Pos2, Response, Ui};
use escapement_tickwave_decode::Id as ItemId;
use escapement_tickwave_present::decoding::{Common, Running, bring};
use escapement_tickwave_present::figures::Figure;

use super::pairs::Does;
use super::rows::Key as RowKey;
use super::whole::{To, Whole};
use super::{Asks, Cited, Did, Export, FormAsk, List, Narrow, Over, Pinned, Shelf, Stands, Writes};
use crate::decode::{DecodeState, Told};
use crate::graph::Shown;
use crate::state::Step;

pub(super) enum Act {
    /// Opens a list, and one that is open takes the focus.
    Open(List),
    /// Opens a list, or shuts it where it is open.
    Toggle(List),
    /// Of what the open list is.
    Over(Over),
    Group(Option<Common>),
    /// Has the errors of a group expected, or no longer.
    Expect(Common, bool),
    /// How the open decoder's list is narrowed.
    Narrow(Narrow),
    /// The open list's rows are others: it stands where the plot is again.
    Again,
    Pairs(Does),
    /// The channel of the small traces.
    Trace(usize),
    /// What the figure beside each trace is, none for what its channel reads as the row starts.
    Figure(Option<Figure>),
    /// Stops adding up what the rows come to, or goes on.
    Turn,
    /// The settings of the analysis of this id, by the control that asked.
    SetUp(String, Response),
    /// To what a row stands for, which lies there.
    Go(RowKey, Range<i64>),
    /// To an item that a link of the selected one names.
    Link(usize, ItemId),
    /// To the next item of the selected one's row, or the previous.
    Step(bool),
    /// To the next note of the chosen one's kind, or the one before.
    NoteStep(bool),
    Frame,
    /// Has this stretch in view.
    Bring(Range<i64>),
    /// To the parts of the selected item that its card has no cell for, of the analysis at this
    /// place, from this one on.
    Rest(usize, Option<ItemId>),
    /// Keeps the selected item's card beside the next one, or lets go of the one kept.
    Pin(bool),
    /// The host's cursors on the ends of this span, or away where they are there.
    Measure(Range<i64>),
    Write(Writes),
    Menu(Pos2, RowKey, Option<Told>),
    /// Moves a note among those of its file, up or down.
    Move(usize, bool),
    /// Shuts what stands at the right.
    Unselect,
    /// From what is selected to the list it has the place of.
    Back,
    Export(Export),
    /// Reads all the rows of the open list through for this.
    Whole(Box<Whole>),
    /// Has this file go there, once the figure of each of these rows is read for it.
    Figured(To, Export, Vec<Range<i64>>),
    /// Reads no further for a file or a copy.
    WriteNoMore,
    NotesMenu(Pos2),
    /// To the persistence view that showed last, or back from it.
    Lay,
}

impl Act {
    /// Whether it puts something else where a note is being written.
    fn takes_the_card(&self) -> bool {
        match self {
            Act::Go(key, _) => !matches!(key, RowKey::Channel(_) | RowKey::Time(_)),
            Act::Menu(_, key, _) => matches!(key, RowKey::Item(..) | RowKey::Cited),
            Act::Pairs(does) => does.takes_the_card(),
            Act::Link(..) | Act::Step(_) | Act::NoteStep(_) | Act::Write(_) | Act::Unselect => true,
            _ => false,
        }
    }
}

/// Selects `item` in `state` and brings it into view, `at` where its row says it lies: of a window
/// that only counts its items, the view zooms to it, for panned there it would hold none to show.
pub(super) fn go(
    state: &mut DecodeState,
    shown: &Shown,
    r: Option<&Running>,
    (item, at): ((usize, ItemId), Option<Range<i64>>),
) {
    state.chosen.selected = Some(item);
    let Some(r) = r else { return };
    let (window, width) = (&shown.window, shown.plot.end - shown.plot.start);
    let counted = || {
        r.source(item.0, window).counted(window, width)
            && r.item_in(item.0, window, &item.1).is_none()
    };
    let framed = at.is_some() && counted();
    let Some(at) = at.or_else(|| crate::decode::place(r, window, item)) else {
        return;
    };
    match framed {
        true => state.zoom_to(at),
        false => {
            if let Some(to) = bring(window, at) {
                state.jump_to(to);
            }
        }
    }
}

impl Shelf<'_> {
    /// Does what the reader did. What takes the card from a note being written waits until the
    /// host has let go of that.
    pub(super) fn act(&mut self, ui: &Ui, mut r: Option<&mut Running>, did: Did, asks: &mut Asks) {
        if let Some((_, state)) = &mut self.decoded {
            state.chosen.lit = did.lit;
        }
        asks.form = did.form;
        if did.acts.is_empty() {
            return;
        }
        for act in did.acts {
            match self.state.writing && act.takes_the_card() {
                true => self.waits(act, asks),
                false => self.one(r.as_deref_mut(), act, asks),
            }
        }
        // Drawn again, for what this frame drew is what was there before.
        ui.ctx().request_discard("the shelf was pressed");
        ui.ctx().request_repaint();
    }

    /// Has `act` wait for the note being written to be let go of.
    pub(super) fn waits(&mut self, act: Act, asks: &mut Asks) {
        self.state.then = Some(act);
        asks.form = Some(FormAsk::Leave);
    }

    fn one(&mut self, r: Option<&mut Running>, act: Act, asks: &mut Asks) {
        match act {
            Act::Lay => self.toggle_lays(),
            Act::Toggle(list) if !self.state.aside => {
                let shut = self.state.open.as_ref() == Some(&list);
                self.state.open((!shut).then_some(list));
            }
            Act::Open(list) | Act::Toggle(list) => self.open(list),
            Act::Over(over) => {
                self.state.over = over;
                self.state.view.again();
            }
            Act::Group(group) => {
                self.state.group = group;
                self.state.view.again();
            }
            Act::Expect(of, on) => {
                if let (Some(r), Some((_, state))) = (r, &mut self.decoded) {
                    state.turn_expected(r, &of, on);
                }
            }
            Act::Narrow(narrow) => {
                if let Some(List::Decoder(id)) = &self.state.open {
                    self.state.narrow.insert(id.clone(), narrow);
                    self.state.traces.settle_again();
                    self.state.view.again();
                }
            }
            Act::Again => self.state.view.again(),
            Act::Pairs(does) => self.pairs(does, asks),
            Act::Trace(channel) => self.state.channel = Some(channel),
            Act::Figure(figure) => self.state.figures.choose(figure),
            Act::Turn => self.state.figures.turn(),
            Act::SetUp(id, opener) => {
                if let Some((_, state)) = &mut self.decoded {
                    state.edit_decoder(&id, &opener);
                }
            }
            Act::Go(key, at) => self.go_to(r, (key, at), asks),
            Act::Link(k, id) => self.go(r, (k, id), None),
            Act::Step(next) => {
                let step = if next { Step::Next } else { Step::Previous };
                if let (Some(r), Some((_, state))) = (r, &mut self.decoded) {
                    self.state.goes = Some(false);
                    state.step_on(r, step);
                }
            }
            Act::NoteStep(next) => {
                asks.note = self.state.alike.beside[usize::from(next)].or(asks.note);
            }
            Act::Frame => {
                if let (Some(r), Some((_, state))) = (r, &mut self.decoded) {
                    state.frame_selected(r, &self.shown.window);
                }
            }
            Act::Bring(at) => {
                let to = bring(&self.shown.target, at);
                match (to, &mut self.decoded) {
                    (Some(to), Some((_, state))) => state.jump_to(to),
                    (to, _) => asks.window = to.or(asks.window.take()),
                }
            }
            Act::Rest(k, after) => self.rest(r.as_deref(), k, after),
            Act::Pin(keeps) => self.state.pinned = r.filter(|_| keeps).and_then(|r| self.pin(r)),
            Act::Measure(span) => asks.measure = Some(span),
            Act::Write(what) => asks.writes = Some(what),
            Act::Menu(at, key, told) => self.menu(r, (at, key), told, asks),
            Act::Move(n, up) => asks.note_moves = Some((n, up)),
            Act::Unselect => self.unselect(asks),
            Act::Back => self.state.in_front = false,
            Act::Export(export) => self.state.export = Some(export),
            Act::Whole(whole) => self.state.reads_whole(r, Some(*whole)),
            Act::Figured(to, file, rows) => self.state.figures.write(to, file, rows),
            Act::WriteNoMore => self.state.reads_whole(r, None),
            Act::NotesMenu(at) => asks.notes_menu = Some(at),
        }
    }

    /// Opens `list` over the rows, back from the persistence view where one shows.
    fn open(&mut self, list: List) {
        self.back_from_lays();
        self.state.find.focus |= list == List::Find;
        self.state.open(Some(list));
    }

    /// Goes to the row `key`, which lies at `at`.
    fn go_to(&mut self, r: Option<&mut Running>, (key, at): (RowKey, Range<i64>), asks: &mut Asks) {
        match key {
            RowKey::Item(k, id) => self.go(r, (k, id), Some(at)),
            RowKey::Note(n) => {
                asks.note = Some(n);
                self.state.stand(Stands::Note);
            }
            RowKey::Pair(..) | RowKey::Edge(_) => {
                if let Some(one) = self.state.pairs.one(key) {
                    self.pair(one, asks);
                }
            }
            RowKey::Channel(c) => asks.channels = vec![c],
            RowKey::Time(t) => {
                let long = self.shown.target.end - self.shown.target.start;
                let from = t.saturating_sub(long / 2);
                asks.time = Some(from..from.saturating_add(long));
            }
            RowKey::Cited => {
                let citation = self.state.find.typed.trim().to_owned();
                self.state.find.cited = Some(Cited {
                    citation,
                    missing: None,
                });
            }
        }
    }

    /// Opens the list of analysis `k` over the selected item's span, at its part `after`.
    fn rest(&mut self, r: Option<&Running>, k: usize, after: Option<ItemId>) {
        let kept = self.decoded.as_ref().and_then(|(_, s)| s.chosen.shown());
        let (Some(r), Some(kept), Some(after)) = (r, kept, after) else {
            return;
        };
        let id = r.host.name(r.lanes[k].id).to_owned();
        let over = Over::Item(kept.sel.kind.clone(), kept.about.at.clone());
        self.state.open(Some(List::Decoder(id.clone())));
        // The list has its place beside the card, or behind it.
        self.state.over = over;
        let schema = &r.lanes[k].schema;
        let narrow = (self.state.narrow.entry(id)).or_insert_with(|| Narrow::of(schema, false));
        narrow.lines = None;
        narrow.marked = false;
        narrow.hidden.retain(|kind| *kind != after.kind);
        self.state.view.opens_at(RowKey::Item(k, after));
    }

    /// The selected item's card, to stay beside the next one.
    fn pin(&self, r: &Running) -> Option<Pinned> {
        let kept = self.decoded.as_ref().and_then(|(_, s)| s.chosen.shown())?;
        Some(Pinned {
            kept: kept.clone(),
            analyses: Pinned::ids(r),
        })
    }

    pub(super) fn unselect(&mut self, asks: &mut Asks) {
        self.state.pinned = None;
        match self.state.stands.take() {
            Some(Stands::Note) => asks.note_shut = true,
            Some(Stands::Pair) => self.state.pairs.lets_go(),
            _ => {
                if let Some((_, state)) = &mut self.decoded {
                    state.chosen.selected = None;
                    state.chosen.gone = false;
                }
            }
        }
        self.state.in_front = false;
    }

    /// Selects an item, its card in front, and brings it into view (`go`).
    pub(super) fn go(
        &mut self,
        r: Option<&mut Running>,
        item: (usize, ItemId),
        at: Option<Range<i64>>,
    ) {
        let Some((_, state)) = &mut self.decoded else {
            return;
        };
        go(state, self.shown, r.as_deref(), (item, at));
        self.state.stand(Stands::Item);
        self.state.goes = Some(false);
    }

    /// A menu is of what its row stands for, which it selects where the window stands.
    fn menu(
        &mut self,
        r: Option<&mut Running>,
        (at, key): (Pos2, RowKey),
        told: Option<Told>,
        asks: &mut Asks,
    ) {
        match key {
            RowKey::Item(k, id) => {
                if let (Some(r), Some((_, state)), Some(told)) = (r, &mut self.decoded, told) {
                    state.chosen.selected = Some((k, id));
                    state.ask_menu(r, at, (k, id), told);
                }
            }
            RowKey::Note(n) => asks.note_menu = Some((n, at)),
            RowKey::Pair(..)
            | RowKey::Edge(_)
            | RowKey::Channel(_)
            | RowKey::Time(_)
            | RowKey::Cited => {}
        }
    }
}
