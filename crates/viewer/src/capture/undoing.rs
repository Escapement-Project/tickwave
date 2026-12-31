//! Undo over the capture. The notes' document says what a change made of it as that lands; the rest of
//! what Save would write, the rows, the persistence views and a capture's setup, is held once a frame
//! against how it was.

use std::collections::VecDeque;
use std::ops::Range;
use std::sync::Arc;

use eframe::egui::{Context, Event, Id, Key};
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_format::annotations::Persistence;
use escapement_tickwave_present::decoding;
use escapement_tickwave_present::persistence::View;

use super::over_foot::OverFoot;
use super::shelved::Reveal;
use super::writing::{About, Writing};
use super::{Capture, Document, Editing};
use crate::annotation_edit::Made;
use crate::capture_list::Shaping;
use crate::keys;
use crate::navigation::Destination;
use crate::setup_stand::SetupStand;
use crate::undo::{
    CHANGES_DISCARDED, Changed, NO_PRESS, Presses, RowsStand, Said, Sight, Step, Steps, What,
    decoder_called, laid_said, rows_said, setup_said,
};

#[derive(Default)]
pub(super) struct Undoing {
    pub(super) steps: Steps,
    presses: Presses,
    /// The last frame whose presses it has.
    heeded: Option<u64>,
    /// None until the capture has been drawn.
    stood: Option<Stood>,
    /// The press that changed a persistence view whose window is still to come.
    laid_due: Option<u64>,
    /// The text field that had the focus in the last frame.
    typing: Option<Id>,
    /// The setup with what was typed there, as something was pressed.
    typed: Option<SetupStand>,
    /// A press all of whose changes are one thing, whatever they are.
    whole: Option<(u64, What)>,
    /// What the reader asked for that waits for what is under way: true to make again.
    asked: VecDeque<bool>,
    /// The step whose text is on its way back into the document, true where it's made again.
    turning: Option<(Arc<Step>, bool)>,
    /// The note to bring into sight once the list is read again.
    sees: Option<String>,
}

/// The parts that aren't the document's, as they were last.
struct Stood {
    laid: Arc<Vec<View>>,
    rows: Arc<RowsStand>,
    /// The decoders there were.
    ran: Recipe,
    setup: Option<Arc<SetupStand>>,
}

impl Undoing {
    /// The parts are as they are by no change of the reader's.
    pub(super) fn begins(&mut self) {
        (self.stood, self.laid_due) = (None, None);
    }

    /// The notes are in another sidecar's text now.
    pub(super) fn refiled(&mut self) {
        self.steps.refiled();
        self.turning = None;
        self.begins();
    }

    pub(super) fn rewritten(&mut self, was: &str, is: &str) {
        self.steps.rewritten(was, is);
    }

    /// The press that whatever changes now comes of.
    pub(super) fn press(&self) -> u64 {
        self.presses.now
    }

    /// Whether something waits to be taken back or made again, or is on its way.
    pub(super) fn under_way(&self) -> bool {
        !self.asked.is_empty() || self.turning.is_some()
    }
}

impl Capture {
    /// Takes in what the reader pressed for this frame, before any of that changes something, and what
    /// they changed of the decoders since this was last called.
    pub fn heed_presses(&mut self, ctx: &Context) {
        self.take_recipe(ctx);
        self.take_expected(ctx);
        let frame = Some(ctx.cumulative_frame_nr());
        if std::mem::replace(&mut self.undoing.heeded, frame) == frame {
            return;
        }
        self.undoing.presses.heed(ctx);
        let presses = |e: &Event| {
            use Event::{AccessKitActionRequest, PointerButton};
            matches!(
                e,
                PointerButton { pressed: true, .. } | AccessKitActionRequest(_)
            )
        };
        if self.undoing.typing.is_some() && ctx.input(|i| i.events.iter().any(presses)) {
            self.undoing.typed = self.stage.shaping().map(Shaping::stand);
        }
    }

    /// What Undo takes back, in words, or with `forth` what Redo makes again.
    pub fn undoes(&self, forth: bool) -> Option<&'static str> {
        Some(self.undoing.steps.next(forth)?.said.says)
    }

    /// Takes the last change back, or with `forth` makes the one last taken back again, once nothing
    /// else is under way.
    pub fn undo(&mut self, ctx: &Context, forth: bool) {
        self.undoing.asked.push_back(forth);
        self.folding.said = None;
        ctx.request_repaint();
    }

    /// The same by their keys: called after the capture is drawn, as `home` is. A text field with the
    /// focus has them for what is typed there.
    pub fn undo_by_key(&mut self, ctx: &Context) {
        if ctx.text_edit_focused() || self.saving() || self.asks() {
            return;
        }
        // Undo's key is taken with Shift held too, so Redo's is looked for first.
        for (key, forth) in [(keys::REDO, true), (keys::UNDO, false)] {
            if keys::APP.take(ctx, keys::ANYWHERE, key) {
                self.undo(ctx, forth);
            }
        }
    }

    // What changed -------------------------------------------------------------------------------

    /// Notes what the reader changed of the parts since the last frame. What a drag changes is one, and
    /// what is typed in a field is noted with Enter or as the reader leaves it.
    pub(super) fn note_parts(&mut self, ctx: &Context) {
        let typing = ctx.memory(|m| m.focused());
        let typing = typing.filter(|_| ctx.text_edit_focused());
        let was = std::mem::replace(&mut self.undoing.typing, typing);
        let left = was.is_some() && was != typing;
        if self.undoing.stood.is_none() {
            return self.remember();
        }
        if !left && ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        self.note_laid();
        self.note_typed(left);
        if left || typing.is_none() || self.entered(ctx) {
            self.note_setup();
        }
        self.note_rows();
    }

    /// Notes what was typed in a field apart from what the reader pressed next, which it is `left` for
    /// or keeps the focus through.
    fn note_typed(&mut self, left: bool) {
        let typed = self.undoing.typed.take();
        let (Some(mut typed), Some(shaping)) = (typed, self.stage.shaping()) else {
            return;
        };
        if !left && shaping.stands_as(&typed) {
            return;
        }
        let stood = self.undoing.stood.as_ref();
        // A time typed is taken only as its field is left.
        if left && stood.is_some_and(|s| s.setup.as_deref() == Some(&typed)) {
            typed.takes_times(&shaping.stand());
        }
        if self.note_stand(typed) {
            self.undoing.presses.another();
        }
    }

    /// Enter was pressed in a field of the setup's, which stays in it. In the metadata it begins a line.
    fn entered(&self, ctx: &Context) -> bool {
        let enters = ctx.input(|i| i.key_pressed(Key::Enter));
        let (Some(stood), Some(shaping)) = (&self.undoing.stood, self.stage.shaping()) else {
            return false;
        };
        let meta = |was: &SetupStand| was.rest.meta == shaping.stand().rest.meta;
        enters && stood.setup.as_deref().is_some_and(meta)
    }

    /// All that `change` makes of the capture is one step, `what`, and what changed since `note_changed`.
    pub(super) fn as_one(&mut self, what: What, change: impl FnOnce(&mut Self)) {
        self.undoing.whole = Some((self.undoing.presses.another(), what));
        change(self);
        self.note_changed();
    }

    pub(super) fn note_changed(&mut self) {
        self.note_laid();
        self.note_setup();
        self.note_rows();
    }

    /// The parts are as they are now by no change of the reader's.
    pub(super) fn remember(&mut self) {
        let had = self.undoing.stood.take().map(|stood| stood.laid);
        let laid = (self.folding.lays.kept()).map(|laid| Arc::new(laid.to_vec()));
        self.undoing.laid_due = None;
        self.undoing.stood = Some(Stood {
            laid: laid.or(had).unwrap_or_default(),
            rows: Arc::new(self.rows_stand()),
            ran: self.decoding.running(),
            setup: self.stage.shaping().map(|s| Arc::new(s.stand())),
        });
    }

    /// `press` changed the capture to `changed` of it, `said` in words.
    fn step(&mut self, press: u64, said: Said, changed: Changed) {
        if press == NO_PRESS {
            return;
        }
        let whole = self.undoing.whole.filter(|(of, _)| *of == press);
        let said = whole.map_or(said, |(_, what)| what.said());
        let text = self
            .annotating
            .editing
            .document()
            .map_or("", Document::text);
        let step = self.undoing.steps.note(press, said, changed, text);
        let away = step.and_then(|step| step.said.away.clone());
        self.folding.said = away.map(OverFoot::undoes);
    }

    /// A change to the document landed.
    pub(super) fn note_made(&mut self, made: Made) {
        self.step(made.press, made.said, made.changed);
    }

    /// The changes since the last Save were discarded, which was `made` of the document.
    pub(super) fn note_discarded(&mut self, made: Made) {
        self.undoing.whole = Some((made.press, CHANGES_DISCARDED));
        self.undoing.laid_due = Some(made.press);
        self.note_made(made);
        self.note_laid();
    }

    /// The persistence views were saved as `laid`, which is no change of the reader's.
    pub(super) fn laid_saved(&mut self, laid: Vec<Persistence>) {
        self.note_laid();
        self.folding.lays.saved(laid);
        if let (Some(stood), Some(laid)) = (&mut self.undoing.stood, self.folding.lays.kept()) {
            stood.laid = Arc::new(laid.to_vec());
        }
    }

    fn note_laid(&mut self) {
        let (undoing, lays) = (&mut self.undoing, &self.folding.lays);
        let Some(stood) = &mut undoing.stood else {
            return;
        };
        let now = lays.kept();
        if now.is_some_and(|now| *now == **stood.laid) {
            undoing.laid_due = None;
            return;
        }
        let press = *undoing.laid_due.get_or_insert(undoing.presses.now);
        let Some(now) = now else {
            return;
        };
        undoing.laid_due = None;
        let is = Arc::new(now.to_vec());
        let was = std::mem::replace(&mut stood.laid, Arc::clone(&is));
        let ways = (|v: &View| lays.called(v), |v: &View| lays.changed(v));
        if let Some(said) = laid_said(&was, &is, ways) {
            let laid = Some([was, is]);
            self.step(
                press,
                said,
                Changed {
                    laid,
                    ..Changed::default()
                },
            );
        }
    }

    /// The setup stands as it was last noted: nothing in it is typed by half.
    pub(super) fn setup_noted(&self) -> bool {
        let noted = self.undoing.stood.as_ref().and_then(|s| s.setup.as_ref());
        let is = self.stage.shaping();
        is.is_some_and(|is| noted.is_some_and(|noted| is.stands_as(noted)))
    }

    fn note_setup(&mut self) {
        let was = (self.undoing.stood.as_ref()).and_then(|stood| stood.setup.as_ref());
        let is = self.stage.shaping();
        if let Some(is) = is.filter(|is| !was.is_some_and(|was| is.stands_as(was))) {
            self.note_stand(is.stand());
        }
    }

    /// The setup's come to stand as `is`. Whether there was something to note.
    fn note_stand(&mut self, is: SetupStand) -> bool {
        let (Some(stood), Some(shaping)) = (&mut self.undoing.stood, self.stage.shaping()) else {
            return false;
        };
        let is = Arc::new(is);
        let was = stood.setup.replace(Arc::clone(&is));
        let on_axis = |c: usize, own: i64| shaping.shape.placing(c).place(own);
        let called = |c: usize| self.shown_as(c);
        let said = was.and_then(|was| Some((setup_said(&was, &is, (called, on_axis))?, was)));
        let Some((said, was)) = said else {
            return false;
        };
        let setup = Some([was, is]);
        self.step(
            self.undoing.press(),
            said,
            Changed {
                setup,
                ..Changed::default()
            },
        );
        true
    }

    fn note_rows(&mut self) {
        let is = self.rows_stand();
        let Some(stood) = &mut self.undoing.stood else {
            return;
        };
        let ran = std::mem::replace(&mut stood.ran, self.decoding.running());
        if *stood.rows == is {
            return;
        }
        let mut is = Arc::new(is);
        let mut was = std::mem::replace(&mut stood.rows, Arc::clone(&is));
        // A hidden decoder that goes hasn't been brought back, nor has one that comes been hidden.
        let runs = |of: &Recipe, id: &String| of.analyses.iter().any(|a| a.id == *id);
        let stays = |id: &String| runs(&ran, id) && runs(&stood.ran, id);
        for rows in [&mut was, &mut is] {
            if !rows.decoders.iter().all(stays) {
                Arc::make_mut(rows).decoders.retain(stays);
            }
        }
        let registry = self.decoding.registry();
        let decoder = |id: &str| {
            let tables = self.decoding.running().to_tables();
            let table = tables.iter().find(|table| table.id == id);
            table.map_or_else(|| id.to_owned(), |table| decoder_called(table, &registry))
        };
        if let Some(said) = rows_said(&was, &is, (|c: usize| self.shown_as(c), decoder)) {
            let rows = Some([was, is]);
            self.step(
                self.undoing.press(),
                said,
                Changed {
                    rows,
                    ..Changed::default()
                },
            );
        }
    }

    pub(super) fn rows_stand(&self) -> RowsStand {
        let mut hidden = self.rows.order.clone();
        let shown: Vec<usize> = self.rows.shown().collect();
        hidden.retain(|c| !shown.contains(c));
        let hides = self.decoding.hidden();
        let mut decoders = hides.to_vec();
        if !hides.is_empty() {
            let running = self.decoding.running().analyses;
            decoders.retain(|id| running.iter().any(|a| a.id == *id));
        }
        RowsStand {
            order: self.rows.order.clone(),
            hidden,
            kept: self.rows.kept.clone(),
            decoders,
        }
    }

    // Taking it back -----------------------------------------------------------------------------

    /// Takes back or makes again what the reader asked for, one after the other. Called every frame.
    pub(super) fn take_turns(&mut self, ctx: &Context) {
        let document = self.annotating.editing.document_mut();
        if let Some(turned) = document.and_then(Document::take_turned) {
            self.turned(ctx, turned);
        }
        while self.may_turn(ctx)
            && let Some(forth) = self.undoing.asked.pop_front()
        {
            self.turn(ctx, forth);
        }
        self.see_note();
    }

    /// Nothing is under way that a step comes of.
    fn may_turn(&self, ctx: &Context) -> bool {
        let annotating = &self.annotating;
        let settled = match &annotating.editing {
            Editing::Loading { changes, .. } => changes.is_empty(),
            Editing::Ready(document) => document.settled().is_some(),
            Editing::Idle | Editing::Failed(_) => true,
        };
        let puts = annotating.writing.as_ref().is_some_and(Writing::busy);
        let removes = matches!(annotating.wants, Some(About::Remove(..)));
        let under_way = self.undoing.turning.is_some() || puts || removes || self.saving();
        settled && !under_way && !ctx.input(|i| i.pointer.any_down())
    }

    fn turn(&mut self, ctx: &Context, forth: bool) {
        self.note_changed();
        let Some(step) = self.undoing.steps.turn(forth) else {
            return;
        };
        self.put_back(&step.changed, forth);
        let document = self.annotating.editing.document_mut();
        match document.filter(|_| step.changed.of_file()) {
            Some(document) => {
                document.turn(ctx, &step.changed, forth);
                self.undoing.turning = Some((step, forth));
            }
            None => self.see(ctx, &step.said, forth),
        }
    }

    /// How a turn of the document's went.
    fn turned(&mut self, ctx: &Context, went: Result<(), String>) {
        let Some((step, forth)) = self.undoing.turning.take() else {
            return;
        };
        let Err(why) = went else {
            return self.see(ctx, &step.said, forth);
        };
        if self.undoing.steps.unturn(&step, forth) {
            self.put_back(&step.changed, !forth);
        }
        let what = if forth { "made again" } else { "undone" };
        self.folding.said = Some(OverFoot::says(format!("That can't be {what}: {why}")));
    }

    /// Nothing can be asked of it, where a question waits for its answer.
    fn asks(&self) -> bool {
        let document = self.annotating.editing.document();
        self.annotating.asking.is_some() || document.is_some_and(Document::asks)
    }

    /// Has the parts that aren't the document's be as they were before `changed`, or with `forth` as
    /// they were after.
    fn put_back(&mut self, changed: &Changed, forth: bool) {
        let (to, from) = if forth { (1, 0) } else { (0, 1) };
        if let Some(laid) = &changed.laid {
            self.folding.lays.put_back(&laid[to], &laid[from]);
        }
        if let (Some(setup), Some(shaping)) = (&changed.setup, self.stage.shaping_mut()) {
            shaping.set_up_as(&setup[to]);
        }
        if let Some(rows) = &changed.rows {
            let (to, from) = (&rows[to], &rows[from]);
            self.rows.arrange(to);
            let mut hidden = self.decoding.hidden().to_vec();
            hidden.retain(|id| !from.decoders.contains(id));
            hidden.extend(to.decoders.iter().cloned());
            self.decoding.hide(hidden);
        }
        self.remember();
    }

    // Into sight ---------------------------------------------------------------------------------

    /// Brings what a step that was turned changed into sight, on the timeline.
    fn see(&mut self, ctx: &Context, said: &Said, forth: bool) {
        let at = if forth { &said.forth } else { &said.back };
        let Some(at) = at.clone() else {
            return;
        };
        if self.folding.shown().is_some() {
            self.folding.show_table(None);
        }
        match at {
            Sight::Note(id) => self.undoing.sees = Some(id),
            Sight::Decoder(id) => self.reveal = Some(Reveal::Decoder(id)),
            Sight::Channel(c) => self.reveal = Some(Reveal::Channels(vec![c])),
            Sight::Tick(c, at) => {
                self.bring(at..at);
                self.reveal = Some(Reveal::Channels(vec![c]));
            }
        }
        ctx.request_repaint();
    }

    fn see_note(&mut self) {
        let navigation = &self.navigating.navigation;
        if self.undoing.sees.is_none() || navigation.reading() {
            return;
        }
        let Some(id) = self.undoing.sees.take() else {
            return;
        };
        let at = match navigation.destination(&id) {
            Some(Destination::Marker(span)) => Some(span),
            Some(Destination::Citation(_)) => {
                let item = navigation.aliased(&id).map(|of| &of.annotation);
                item.map(|item| item.start..item.end.unwrap_or(item.start))
            }
            None => None,
        };
        if let Some(at) = at {
            self.bring(at);
        }
    }

    /// The window over `at`, where it shows nothing of that.
    fn bring(&mut self, at: Range<i64>) {
        let window = self.in_view();
        let out = at.end < window.start || at.start > window.end;
        if let Some(to) = out.then(|| decoding::bring(&window, at)).flatten() {
            self.state.go(to);
        }
    }
}
