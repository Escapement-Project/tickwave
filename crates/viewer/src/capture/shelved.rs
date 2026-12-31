//! The foot of the capture and the shelf over it: the notes it lists, and what the reader asks for
//! in it.

use eframe::egui::accesskit::Role;
use eframe::egui::{
    self, Button, Pos2, Rangef, Rect, Sense, Shape, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};
use escapement_tickwave_egui::controls::menu_item;
use escapement_tickwave_egui::shelf::{Asks, NoteCard, Notes, Room, Shelf};
use escapement_tickwave_egui::view::readouts::format_count;
use escapement_tickwave_egui::{Palette, RowAt, Shown};
use escapement_tickwave_words::{tr, tr_n};

use super::Capture;
use super::right_click::On;
use super::writing::About;
use crate::annotation_edit::Document;
use crate::capture_list::Shaping;
use crate::navigation;

/// How tall the button is that says how many rows the shelf covers, and how far from the edges.
const PILL: f32 = 26.0;
const PILL_IN: f32 = 10.0;
/// The room of its arrow.
const ARROW: f32 = 16.0;

/// A row that is to come into sight.
#[derive(Clone, Debug)]
pub(super) enum Reveal {
    /// Those of these channels, or of as many of them as there is room for, the first above all.
    Channels(Vec<usize>),
    /// The first of the decoder of this id.
    Decoder(String),
    /// That of the decoded item selected.
    Item,
    /// That of the form for a digital channel, and the one it's on.
    Form,
    /// The rows as they were before the last `Channels`.
    Back,
}

/// How far the rows were scrolled before one of them was brought into sight, and as they came to
/// be, once they are drawn so.
#[derive(Clone, Copy, Debug)]
pub(super) struct Revealed {
    from: f32,
    to: Option<f32>,
}

impl Revealed {
    /// Whether they still are, now that they are scrolled by `offset`.
    fn stands(&self, offset: f32) -> bool {
        self.to.is_some_and(|to| (to - offset).abs() < 1.0)
    }
}

impl Capture {
    /// Draws the shelf and the foot in `room`, over what the graph `shown` drew, `plot` its id.
    /// Whether the reader has just set the shelf's height.
    pub(super) fn shelved(
        &mut self,
        ui: &mut Ui,
        palette: &Palette,
        room: Room,
        (shown, plot): (&Shown, egui::Id),
    ) -> bool {
        let typed = self.stage.shaping().map(Shaping::names).unwrap_or_default();
        let names: Vec<(usize, &str)> = typed.iter().map(|(c, n)| (*c, n.as_str())).collect();
        let cursors = self.cursors.stretch();
        let (more, card) = (self.more_of_notes(), self.note_card());
        let (on_item, figures) = (self.annotating.on_item.clone(), self.note_figures());
        let shape = self.decoding.shape();
        let mut writing = self.annotating.writing.take();
        let writes = writing
            .as_mut()
            .map(|w| w.shown(self.annotating.editing.document()));
        let mut state = std::mem::take(&mut self.shelf);
        let mut decode = self.decoding.decode.take();
        let mut lays = std::mem::take(&mut self.folding.lays);
        let notes = Notes {
            figures: &figures,
            ..self.listed_notes(more.as_deref(), card.as_ref())
        };
        let generation = notes.generation;
        let mut shelf = Shelf::new(palette, &mut state, &self.viewer, shown, plot);
        if let Some((decode, state)) = &mut decode {
            shelf = shelf.decoded(decode, state);
        }
        let asks = (shelf.names(&names).notes(notes).measures(true))
            .shaped(&shape)
            .writing(writes)
            .marked(cursors)
            .lays(&mut lays)
            .show(ui, room);
        (self.shelf, self.decoding.decode) = (state, decode);
        self.folding.lays = lays;
        self.annotating.writing = writing;
        self.annotating.measures.read(ui.ctx(), &self.viewer);
        if self.lists_notes() {
            self.read_notes(ui.ctx());
        }
        self.annotating.on_item = (generation, asks.reads.clone());
        if self.annotating.on_item != on_item {
            ui.ctx().request_repaint();
        }
        let resized = asks.resized;
        self.asked_in_shelf(ui.ctx(), asks);
        let item = (self.decoding.decode.as_mut()).and_then(|(_, state)| state.take_menu());
        if let Some(menu) = item {
            self.right_click
                .ask(menu.at, On::Item(menu.item, menu.error));
        }
        resized
    }

    /// What there is to say of the notes besides their list.
    fn more_of_notes(&self) -> Option<String> {
        let navigation = &self.navigating.navigation;
        match (navigation.failed(), navigation.left_out().len()) {
            (Some(_), _) => Some(tr!("Could not be read").into()),
            (None, 0) => None,
            (None, n) => Some(tr_n!(n, "{n} left out", n = format_count(n as i64))),
        }
    }

    /// The notes as the shelf lists them.
    fn listed_notes<'a>(&'a self, more: Option<&'a str>, card: Option<&'a NoteCard>) -> Notes<'a> {
        let navigation = &self.navigating.navigation;
        Notes {
            rows: navigation.notes(),
            generation: navigation.generation(),
            chosen: navigation.selected_row(),
            card,
            figures: &[],
            may_write: self.may_note(),
            more,
        }
    }

    /// Does what the reader asked for in the shelf.
    fn asked_in_shelf(&mut self, ctx: &egui::Context, asks: Asks) {
        let id = |row: usize| self.navigating.navigation.id_at(row).map(str::to_owned);
        let (gone_to, menu) = (asks.note.and_then(id), asks.note_menu);
        let menu = menu.and_then(|(row, at)| Some((id(row)?, at)));
        let moves = asks.note_moves.and_then(|(row, up)| Some((id(row)?, up)));
        let moves = moves.filter(|(id, _)| self.unedited(id).is_none());
        if let Some(ask) = asks.form {
            self.asked_of_form(ask);
        }
        if let Some(id) = gone_to {
            self.show_note(&id);
        }
        if let Some((id, at)) = menu {
            self.right_click.ask(at, On::Note(id));
        }
        if let (Some((id, up)), Some(document)) = (moves, self.annotating.editing.document_mut()) {
            document.reorder(ctx, &id, up);
        }
        if let Some(what) = asks.writes {
            self.write(ctx, what);
        }
        if let Some(span) = asks.measure {
            let ends = [span.start, span.end];
            if self.cursors.resolved_ticks() == ends.map(Some) {
                self.cursors.clear();
            } else {
                let pair = self.shelf.pair().filter(|(at, _)| *at == span);
                let on = pair.map_or([None; 2], |(_, on)| {
                    [on.first().copied(), on.last().copied()]
                });
                self.cursors
                    .place_on([(span.start, on[0]), (span.end, on[1])]);
            }
            ctx.request_repaint();
        }
        if let Some(at) = asks.notes_menu {
            self.right_click.ask(at, On::LeftOut);
        }
        if asks.note_shut {
            self.leave_note();
        }
        if !asks.channels.is_empty() {
            self.show_rows(ctx, asks.channels);
        }
        if asks.rows_back {
            self.reveal = Some(Reveal::Back);
            ctx.request_repaint();
        }
        if asks.item {
            self.reveal = Some(Reveal::Item);
            ctx.request_repaint();
        }
        if let Some(span) = asks.time {
            self.state.go(navigation::around(span, self.length));
            ctx.request_repaint();
        }
        if let Some(window) = asks.window {
            self.state.go(window);
            ctx.request_repaint();
        }
    }

    /// The menu of what reading the notes left out, or why it failed.
    pub(super) fn left_out_items(&mut self, ui: &mut Ui) {
        let navigation = &self.navigating.navigation;
        ui.set_max_width(420.0);
        let failed = navigation.failed().map(str::to_owned);
        for line in failed.iter().chain(navigation.left_out()) {
            ui.add(egui::Label::new(line).wrap());
        }
        let own = self.annotating.editing.document().into_iter();
        let ids: Vec<String> = (navigation.unlisted(own.flat_map(Document::own)))
            .into_iter()
            .map(str::to_owned)
            .collect();
        if ids.is_empty() {
            return;
        }
        ui.separator();
        ui.menu_button(tr!("Edit one…"), |ui| {
            for id in &ids {
                let says = if id.is_empty() {
                    tr!("The one with no ID")
                } else {
                    id
                };
                if menu_item(ui, true, Button::new(says)) {
                    self.write_about(ui.ctx(), About::Change(id.clone()));
                }
            }
        });
    }

    /// Says how many rows of `shown` the shelf covers, below `view`, where it covers any: pressed,
    /// it brings them into sight. How far `view` is scrolled now is `offset`.
    pub(super) fn covered(
        &mut self,
        ui: &mut Ui,
        palette: &Palette,
        shown: &Shown,
        (view, offset): (Rect, f32),
    ) {
        // What stands over the rows that scroll stays as they do.
        let top = shown.rows_from.max(view.top());
        if let Some(Revealed { to: to @ None, .. }) = &mut self.revealed {
            *to = Some(offset);
        }
        let room = view.bottom() - top;
        let rows: Vec<RowAt> = match &self.reveal {
            Some(Reveal::Channels(channels)) => {
                (channels.iter().filter_map(|&c| shown.row_of(c))).collect()
            }
            Some(Reveal::Item) => {
                let decode = self.decoding.decode.as_ref();
                decode
                    .and_then(|(_, state)| state.chosen.row)
                    .into_iter()
                    .collect()
            }
            Some(Reveal::Form) => {
                let form = self.works.form.as_ref();
                let of = form.and_then(|form| shown.row_of(form.levels.channel()));
                // Once it is drawn.
                (shown.made).map_or_else(Vec::new, |made| of.into_iter().chain([made]).collect())
            }
            Some(Reveal::Decoder(id)) => (self.decoding.decode.iter())
                .filter_map(|(decode, state)| decode.row_of(state, id))
                .collect(),
            Some(Reveal::Back) | None => vec![],
        };
        // Those kept at the top are in sight already.
        let scroll = rows.iter().filter(|row| !row.kept).map(|row| row.at);
        let all = scroll.reduce(|all, at| {
            let both = Rangef::new(all.min.min(at.min), all.max.max(at.max));
            if both.span() <= room { both } else { all }
        });
        let revealed = all.or((!rows.is_empty()).then(|| Rangef::point(top)));
        match self.reveal {
            Some(Reveal::Back) => {
                self.reveal = None;
                let was = self.revealed.take().filter(|r| r.stands(offset));
                if let Some(was) = was {
                    self.scroll = Some(was.from);
                    ui.ctx().request_repaint();
                }
            }
            Some(Reveal::Channels(_)) if revealed.is_some() => {
                // From one to the next, the rows go back to where the first was gone from.
                let was = self.revealed.filter(|r| r.stands(offset));
                let from = was.map_or(offset, |was| was.from);
                self.revealed = Some(Revealed { from, to: None });
            }
            _ => {}
        }
        if let Some(at) = revealed {
            self.reveal = None;
            // Its foot, where there is no room for all of it.
            let top = top.min(view.bottom() - at.span());
            let out = (at.max - view.bottom()).max(0.0) + (at.min - top).min(0.0);
            self.scroll = (out != 0.0).then_some((offset + out).max(0.0));
            ui.ctx().request_repaint();
        }
        if !self.shelf.shows() {
            return;
        }
        let below = |at: &Rangef| at.center() > view.bottom();
        let mut covered = shown.rows.iter().map(|(_, row)| row.at).filter(below);
        let Some(first) = covered.next() else {
            return;
        };
        let (n, last) = covered.fold((1, first), |(n, _), at| (n + 1, at));
        let words = tr_n!(n, "{n} more row", "{n} more rows", n);
        if pill(
            ui,
            palette,
            view.right_bottom() - vec2(PILL_IN, PILL_IN),
            &words,
        ) {
            let to = (last.max - view.bottom()).min(first.min - top);
            self.scroll = Some(offset + to.max(0.0));
            ui.ctx().request_repaint();
        }
    }
}

/// A round button whose lower right corner is at `at`, which says `words` after an arrow down.
/// Whether it was pressed.
fn pill(ui: &Ui, palette: &Palette, at: Pos2, words: &str) -> bool {
    let (ground, ink) = (ui.visuals().panel_fill, palette.ink);
    let font = palette.labels.clone();
    let galley = ui.painter().layout_no_wrap(words.to_owned(), font, ground);
    let size = vec2(galley.size().x + ARROW + 2.0 * PILL_IN, PILL);
    let rect = Rect::from_min_size(at - size, size);
    let response = ui.interact(rect, ui.unique_id().with("rows covered"), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, words));
    let painter = ui.painter();
    painter.rect_filled(rect, PILL / 2.0, ink);
    if response.has_focus() {
        let ring = Stroke::new(1.5, ink);
        painter.rect_stroke(rect.expand(3.0), PILL / 2.0 + 3.0, ring, StrokeKind::Inside);
    }
    let (x, y) = (rect.left() + PILL_IN + 5.0, rect.center().y);
    let arrow = vec![
        pos2(x - 4.0, y - 2.0),
        pos2(x, y + 2.0),
        pos2(x + 4.0, y - 2.0),
    ];
    painter.add(Shape::line(arrow, Stroke::new(1.5, ground)));
    let left = pos2(rect.left() + PILL_IN + ARROW, y - galley.size().y / 2.0);
    painter.galley(left, galley, ground);
    let clicked = response.clicked();
    response.on_hover_text(tr!("Scroll to the rows the list covers"));
    clicked
}
