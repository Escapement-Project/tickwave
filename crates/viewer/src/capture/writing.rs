//! The note the reader writes on the card: where it begins, what the plot has of it meanwhile, how
//! it gets into the file, and every way out of it.

use std::ops::Range;

use eframe::egui;
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_egui::shelf::{
    AddedRole, FormAsk, Named, NoteForm, Writes, Writing as Shows, Written,
};
use escapement_tickwave_egui::view::format::annotations::{Annotation, Citation, Role};
use escapement_tickwave_egui::view::readouts::Measure;
use escapement_tickwave_egui::view::{ChannelInfo, ChannelKind};
use escapement_tickwave_egui::{Cursors, NoteMoves, Palette, SelectedItem, WrittenNote};
use escapement_tickwave_format::edit::Fields;
use escapement_tickwave_words::{of, tr, tr_mark};

use super::Capture;
use super::measures::{Ask, Measures};
use super::reworked::Rework;
use super::right_click::read_by;
use crate::annotation_edit::{Document, Editing, GONE, goes_by, id_from, role_name};
use crate::leaving::Lost;
use crate::navigation;
use crate::question;

/// Where in the window the form has a note whose place its file doesn't give, in percent of it.
const MIDDLE: [i64; 2] = [42, 58];
const UNFINISHED_STAYS: &str = tr_mark!(
    "The note you're writing isn't finished, so it can't come along. Add \
     another recording and lose it?"
);

/// What the reader asked to have written.
pub(super) enum About {
    /// A note where the plot has marks for one, else about the item or the pair selected, else with
    /// no place.
    New,
    Item(SelectedItem),
    /// A stretch, on these channels.
    Stretch(Range<i64>, Vec<usize>),
    /// The note of this id, which a program wrote, for the new one to name.
    Named(String),
    /// The reader's own note of this id, to say something else.
    Change(String),
    /// That one gone, which the reader said with this press.
    Remove(String, u64),
}

/// What comes once the note being written is let go.
pub(super) enum Then {
    /// What the reader went to in the shelf, which does it itself.
    Rest,
    Show(String),
    Write(About),
    Discard,
}

/// What waits on the reader's answer.
pub(super) enum Question {
    Drop(Then),
    Remove(String),
    /// Whether to open the recording with the channels it was opened with again.
    Channels,
}

/// How far a note is on its way into the file.
enum Put {
    Not,
    /// The document has another change under way, or a file dialog. The note, and the role that goes in
    /// with it.
    Waits(Box<(Fields, Option<Role>)>),
    Sent(String),
    /// In the file, and the list is being read.
    Landing(String),
}

/// The note being written.
pub(super) struct Writing {
    pub(super) form: NoteForm,
    /// The one it changes, as the file has it, and its place among those drawn.
    of: Option<Fields>,
    at: Option<u64>,
    /// The roles there were as it began.
    roles: Vec<Role>,
    /// The item it is about is on the card once it is in the file.
    stays: bool,
    /// Where it began, and where it is with no cursor placed.
    began: Option<(i64, Option<i64>)>,
    /// The cursors as they stood.
    before: Cursors,
    /// Where they stood as it was sent to the file: its ends there.
    sent: [Option<i64>; 2],
    /// The ticks its channels are drawn moved by.
    moved: i64,
    put: Put,
    /// The press that has it go into the file.
    press: u64,
    /// The id it gets where the reader types none.
    id: String,
    /// The figures last read, and the wire they are of.
    figures: (String, Vec<Option<String>>),
    /// What the plot draws of it.
    drawn: WrittenNote,
}

/// A stretch as a note has it, one of no length as a point.
fn ends(a: i64, b: i64) -> (i64, Option<i64>) {
    (a.min(b), (a != b).then_some(a.max(b)))
}

fn item_named(item: &SelectedItem, decoders: &Recipe) -> Named {
    let of = Citation::parse(&item.citation).map_or("", |c| c.analysis);
    let (start, end) = ends(item.start, item.end.unwrap_or(item.start));
    Named {
        names: item.citation.clone(),
        start,
        end,
        channels: read_by(decoders, of),
        label: item.label.clone(),
        kind: item.kind.clone(),
        text: String::new(),
        measures: true,
    }
}

/// The role the reader adds with `note` beside `roles`, as the file is to have it.
fn added(note: &Written, roles: &[Role]) -> Option<Role> {
    let AddedRole {
        label,
        colour,
        dash,
    } = note.role.clone()?;
    Some(Role {
        name: role_name(&label, |name| roles.iter().any(|r| r.name == name)),
        label,
        colour: Some(colour),
        weight: 0.0,
        dash,
    })
}

/// The note in `form` as the plot draws it so far, in place of the one it changes, what it names,
/// and itself once the file has it: nothing while it has no place. `roles` are those there are.
fn drawn(
    form: &NoteForm,
    (of, at): (Option<&Fields>, Option<u64>),
    roles: &[Role],
    put: &Put,
) -> WrittenNote {
    let note = form.note();
    let role = added(&note, roles);
    let named = form.named();
    let words = |own: &str, theirs: Option<&String>| {
        let theirs = theirs.map_or("", String::as_str);
        let says = if own.is_empty() { theirs } else { own };
        (!says.is_empty()).then(|| says.to_owned())
    };
    let label = match named.filter(|n| n.measures && !n.label.is_empty()) {
        Some(item) if !note.label.is_empty() => Some(format!("{}: {}", note.label, item.label)),
        _ => words(&note.label, named.map(|n| &n.label)),
    };
    let lands = match put {
        Put::Landing(id) | Put::Sent(id) => Some(id.clone()),
        _ => None,
    };
    let was = of.and_then(|of| of.id.clone());
    let instead = [was, note.names.clone(), lands];
    WrittenNote {
        annotation: note.start.map(|start| Annotation {
            id: String::new(),
            source: None,
            target: None,
            start,
            end: note.end,
            channels: note.channels,
            label: label.or_else(|| Some("…".to_owned())),
            kind: words(&note.kind, named.map(|n| &n.kind)),
            text: words(&note.text, named.map(|n| &n.text)),
            paint: role.as_ref().map(|role| role.name.clone()).or(note.paint),
            measure: None,
            values: None,
        }),
        instead: instead.into_iter().flatten().collect(),
        changes: at,
        role,
    }
}

impl Writing {
    /// The id it gets in `document` where the reader types none.
    pub(super) fn id_in(&self, document: &Document) -> String {
        let own = self.of.as_ref().and_then(|of| of.id.as_deref());
        id_from(self.form.follows(), |id| {
            Some(id) != own && document.has(id)
        })
    }

    /// Whether it is on its way into the file.
    pub(super) fn busy(&self) -> bool {
        !matches!(self.put, Put::Not)
    }

    /// The notes are in another file now, which calls one that this one calls so what `now` says
    /// where it isn't that.
    pub(super) fn renamed<'a>(&mut self, now: impl Fn(&str) -> Option<&'a str>) {
        let of = self.of.as_mut().and_then(|of| of.id.as_mut());
        if let Some(of) = of
            && let Some(id) = now(of)
        {
            self.form.renamed(id);
            id.clone_into(of);
        }
    }

    pub(super) fn plotted(&self) -> &WrittenNote {
        &self.drawn
    }

    /// The recording has these `channels` now.
    pub(super) fn channels(&mut self, channels: &[ChannelInfo]) {
        self.form.channels(channels);
    }

    /// What the shelf shows of it, its id as `document` would have it.
    pub(super) fn shown(&mut self, document: Option<&Document>) -> Shows<'_> {
        self.id = document.map_or_else(String::new, |d| self.id_in(d));
        Shows {
            form: &mut self.form,
            id: &self.id,
            figures: &self.figures.1,
        }
    }

    /// Reads the figures its form shows, over its ends as they stand, and keeps the last ones until
    /// these are in.
    fn read_figures(&mut self, measures: &mut Measures, channels: &[ChannelInfo]) {
        let Some((wire, span, whats)) = self.form.figures() else {
            self.figures.1.clear();
            return;
        };
        if self.figures.0 != wire {
            self.figures = (wire.to_owned(), Vec::new());
        }
        let digital = |c: &ChannelInfo| c.name == wire && c.kind == ChannelKind::Digital;
        let Some(channel) = channels.iter().position(digital) else {
            return;
        };
        let span = span.start.saturating_sub(self.moved)..span.end.saturating_sub(self.moved);
        let mut figure = |what: &str| {
            let what = match what {
                "rate" => Measure::Rate,
                "period" => Measure::Period,
                "duration" => Measure::Duration,
                _ => return Some(None),
            };
            let answer = measures.of(Ask {
                channel,
                span: span.clone(),
                what,
                moves: true,
            })?;
            Some(answer.ok().flatten().map(|r| r.value))
        };
        // Each is asked for, whether the first is in or not.
        let read: Vec<_> = whats.into_iter().map(&mut figure).collect();
        if let Some(read) = read.into_iter().collect() {
            self.figures.1 = read;
        }
    }
}

impl Capture {
    /// Writes what the reader asked for on the shelf.
    pub(super) fn write(&mut self, ctx: &egui::Context, what: Writes) {
        let chosen = self.navigating.navigation.selected_id();
        let about = match (what, chosen) {
            (Writes::New, _) => About::New,
            (Writes::AboutItem, _) => match self.selected_item() {
                Some(item) => About::Item(item),
                None => return,
            },
            (Writes::AboutPair, _) => match self.shelf.pair() {
                Some((span, channels)) => About::Stretch(span, channels),
                None => return,
            },
            (Writes::AboutNote, Some(id)) => About::Named(id),
            (Writes::Change, Some(id)) => About::Change(id),
            (Writes::Remove, Some(id)) => {
                self.annotating.asking = Some(Question::Remove(id));
                return;
            }
            _ => return,
        };
        self.write_about(ctx, about);
    }

    /// Opens the form on what a note is to be `about`, once the reader has let go of the one they
    /// write and the sidecar is read.
    pub(super) fn write_about(&mut self, ctx: &egui::Context, about: About) {
        self.open_document(ctx);
        self.leave_form(Then::Write(about));
        ctx.request_repaint();
    }

    pub(super) fn selected_item(&self) -> Option<SelectedItem> {
        let (decode, state) = self.decoding.decode.as_ref()?;
        decode.selected(state)
    }

    /// Whether the reader has written something that isn't in the file.
    pub fn unfinished(&self) -> bool {
        (self.annotating.writing.as_ref()).is_some_and(|w| w.busy() || w.form.unfinished())
    }

    /// Lets the note being written go, whatever is in it.
    pub fn drop_form(&mut self) {
        if let Some(writing) = self.annotating.writing.take() {
            self.cursors = writing.before;
        }
    }

    /// Lets the note being written go, first asking where the reader has written something, and
    /// goes on to `then`.
    pub(super) fn leave_form(&mut self, then: Then) {
        if let Some(writing) = &self.annotating.writing {
            if writing.busy() {
                return self.shelf.stay();
            }
            if writing.form.unfinished() {
                self.annotating.asking = Some(Question::Drop(then));
                return;
            }
        }
        self.go_on(then);
    }

    fn go_on(&mut self, then: Then) {
        self.drop_form();
        match then {
            Then::Rest => {}
            Then::Show(id) => self.show_note(&id),
            Then::Write(about) => self.annotating.wants = Some(about),
            Then::Discard if self.stage.reworked().is_some() => {
                self.annotating.asking = Some(Question::Channels);
            }
            Then::Discard => {
                if let Some(document) = self.annotating.editing.document_mut() {
                    document.ask_discard();
                }
            }
        }
    }

    /// Asks what waits on the reader's answer, over the window.
    pub(super) fn ask_of_note(&mut self, ctx: &egui::Context, palette: &Palette) {
        self.annotating.editing.ask(ctx, palette);
        let yes = match &self.annotating.asking {
            None => return,
            Some(Question::Drop(_)) => self.ask_to_drop(ctx, palette, None),
            Some(Question::Remove(_)) => {
                let answers = [tr!("Remove it"), tr!("Keep it")];
                let answer = question::ask(ctx, palette, tr!("Remove this note?"), &answers, 1);
                answer.map(|answer| answer == 0)
            }
            Some(Question::Channels) => {
                let words = match self.changed() {
                    Lost::Annotations => tr!(
                        "The annotations have changes that aren't saved. Discard the changes and lose \
                         them?"
                    ),
                    Lost::Channels => tr!(
                        "The channels have changes that aren't saved. Discard the changes and lose them?"
                    ),
                    Lost::Both => tr!(
                        "The channels and the annotations have changes that aren't saved. Discard the \
                         changes and lose them?"
                    ),
                };
                let answers = [tr!("Discard changes"), tr!("Keep editing")];
                let answer = question::ask(ctx, palette, words, &answers, 1);
                answer.map(|answer| answer == 0)
            }
        };
        let Some((question, yes)) = yes.and_then(|yes| Some((self.annotating.asking.take()?, yes)))
        else {
            return;
        };
        match (question, yes) {
            (Question::Drop(then), true) => self.go_on(then),
            (Question::Drop(_), false) => self.shelf.stay(),
            (Question::Remove(id), true) => {
                self.open_document(ctx);
                self.annotating.wants = Some(About::Remove(id, self.undoing.press()));
            }
            (Question::Remove(_), false) => self.shelf.focus_remove(),
            (Question::Channels, true) => self.works.asked = Some(Rework::Back),
            (Question::Channels, false) => {}
        }
        ctx.request_repaint();
    }

    /// The same for the window, which is to close or show another recording: nothing else that
    /// waited for the note to go is to come. `adding` where that is a merge with this one.
    pub fn ask_to_leave(
        &mut self,
        ctx: &egui::Context,
        palette: &Palette,
        adding: bool,
    ) -> Option<bool> {
        self.annotating.asking = None;
        self.shelf.stay();
        self.ask_to_drop(ctx, palette, adding.then_some(UNFINISHED_STAYS))
    }

    /// Asks before what is written goes: once the reader has answered, whether they let it go. They
    /// go on writing where they were otherwise.
    fn ask_to_drop(
        &mut self,
        ctx: &egui::Context,
        palette: &Palette,
        words: Option<&str>,
    ) -> Option<bool> {
        let writing = self.annotating.writing.as_mut()?;
        let words = words.map(of).unwrap_or(match writing.of.is_some() {
            true => tr!("Drop your changes to the note?"),
            false => tr!("Drop the note you're writing?"),
        });
        let ways = [tr!("Drop it"), tr!("Keep writing")];
        let drops = question::ask(ctx, palette, words, &ways, 1)? == 0;
        match drops {
            true => self.drop_form(),
            false => writing.form.resume(),
        }
        Some(drops)
    }

    /// Does what the reader asked of the form.
    pub(super) fn asked_of_form(&mut self, ask: FormAsk) {
        match ask {
            FormAsk::Put => self.put(),
            FormAsk::Drop => self.drop_form(),
            FormAsk::Leave => self.leave_form(Then::Rest),
            FormAsk::Ends => {
                if let Some(writing) = &self.annotating.writing {
                    place(&mut self.cursors, ends_of(&writing.form.note()));
                }
            }
            FormAsk::Unplace => self.cursors.clear(),
            _ => {}
        }
    }

    // Where it begins ----------------------------------------------------------------------------

    /// Begins what the reader asked to have written, once the sidecar is read and nothing changes
    /// it.
    fn begin_wanted(&mut self, ctx: &egui::Context) {
        match &self.annotating.editing {
            _ if self.annotating.wants.is_none() => return,
            Editing::Ready(document) if document.idle() => {}
            Editing::Failed(why) => {
                self.navigating.problem = Some(why.clone());
                self.annotating.wants = None;
                return;
            }
            _ => return,
        }
        let Some(about) = self.annotating.wants.take() else {
            return;
        };
        if let About::Remove(id, press) = &about {
            if let Some(document) = self.annotating.editing.document_mut() {
                document.pressed(*press);
                document.remove(ctx, id);
            }
            return;
        }
        match self.beginning(about) {
            Some((form, of, stays)) => self.write_in(form, of, stays),
            None => self.navigating.problem = Some(GONE.to_owned()),
        }
        ctx.request_repaint();
    }

    /// The form for a note `about` this, the note of the file it changes, and whether the item or
    /// the note on the card is the one it is about. None where the file no longer has the note.
    fn beginning(&self, about: About) -> Option<(NoteForm, Option<Fields>, bool)> {
        let document = self.annotating.editing.document()?;
        let fresh = |ends: Option<(i64, _)>, named: Option<Named>, names: bool, on: Vec<String>| {
            let note = Written {
                start: ends.map(|(start, _)| start),
                end: ends.and_then(|(_, end)| end),
                channels: named.as_ref().map_or(on, |n| n.channels.clone()),
                names: (named.as_ref().filter(|_| names)).map(|n| n.names.clone()),
                ..Written::default()
            };
            NoteForm::new(note, named, &self.channels)
        };
        let selected = self.selected_item().map(|on| on.citation);
        let item = |item: &SelectedItem| {
            let named = item_named(item, &self.decoding.running());
            let stays = selected.as_ref() == Some(&named.names);
            (
                fresh(Some((named.start, named.end)), Some(named), false, vec![]),
                None,
                stays,
            )
        };
        let stretch = |ends, on| (fresh(ends, None, false, on), None, false);
        let about = match about {
            About::New => self.new_about(),
            about => about,
        };
        Some(match about {
            About::New => stretch(None, vec![]),
            About::Item(about) => item(&about),
            About::Stretch(span, on) => {
                let on = on.iter().map(|&c| self.channels[c].name.clone()).collect();
                stretch(Some(ends(span.start, span.end)), on)
            }
            About::Named(id) => {
                let named = document.naming(document.generated(&id)?);
                (
                    fresh(Some((named.start, named.end)), Some(named), true, vec![]),
                    None,
                    false,
                )
            }
            About::Change(id) => {
                let of = document.entry(&id)?.clone();
                let both = self.navigating.navigation.aliased(&id);
                let (note, named) = document.written(&of, both, self.middle());
                (
                    NoteForm::change(note, named, &self.channels),
                    Some(of),
                    false,
                )
            }
            About::Remove(..) => return None,
        })
    }

    /// What a new note is about: from A to B or at A, else the item or the pair selected. `About::New`
    /// where there is none of them: it is nowhere until the reader places it.
    fn new_about(&self) -> About {
        let [a, b] = self.cursors.ticks();
        let marks = a.map(|a| a..b.unwrap_or(a));
        // Measured, an item has the cursors on its ends.
        let on = |i: &SelectedItem| {
            let of = ends(i.start, i.end.unwrap_or(i.start));
            (marks.as_ref()).is_none_or(|m| ends(m.start, m.end) == of)
        };
        if let Some(item) = self.selected_item().filter(on) {
            return About::Item(item);
        }
        let marks = marks.map(|at| (at, vec![]));
        let lies = marks.or_else(|| self.shelf.pair());
        lies.map_or(About::New, |(at, on)| About::Stretch(at, on))
    }

    /// The window in ticks.
    pub fn in_view(&self) -> Range<i64> {
        (self.state.window).resolve(Some(&(0..self.length)), None)
    }

    fn middle(&self) -> Range<i64> {
        let window = self.in_view();
        let long = i128::from(window.end) - i128::from(window.start);
        let [from, to] = MIDDLE.map(|part| {
            let into = (long * i128::from(part) + 50) / 100;
            window
                .start
                .saturating_add(i64::try_from(into).unwrap_or(i64::MAX))
        });
        from..to
    }

    /// Has the reader write in `form`: A and B are the note's ends until it is let go.
    fn write_in(&mut self, form: NoteForm, of: Option<Fields>, stays: bool) {
        let note = form.note();
        let began = ends_of(&note);
        if let Some((start, end)) = began {
            let (span, window) = (start..end.unwrap_or(start), self.in_view());
            if span.start > window.end || span.end < window.start {
                self.state.go(navigation::around(span, self.length));
            }
        }
        let document = self.annotating.editing.document();
        let before = std::mem::take(&mut self.cursors);
        place(&mut self.cursors, began);
        let roles = (self.viewer.recording(|r| r.roles())).unwrap_or_default();
        let at = (of.as_ref().and_then(|of| of.id.as_deref()))
            .and_then(|id| self.navigating.navigation.arrival(id));
        let form = form.adds_roles(&roles);
        self.annotating.writing = Some(Writing {
            drawn: drawn(&form, (of.as_ref(), at), &roles, &Put::Not),
            form,
            of,
            at,
            roles,
            stays,
            began,
            before,
            sent: [None; 2],
            moved: document.map_or(0, |d| d.moved(goes_by(&note))),
            put: Put::Not,
            press: 0,
            id: String::new(),
            figures: Default::default(),
        });
    }

    // While it is written ------------------------------------------------------------------------

    /// Whether the note being written has the lane of notes there. A drag that places it is over
    /// first: rows moving under the pointer would have it go to another channel's edges.
    pub(super) fn writes_in_lane(&self) -> bool {
        let placed = |w: &Writing| w.began.is_some() || !self.cursors.arriving();
        (self.annotating.writing.as_ref())
            .is_some_and(|w| w.plotted().annotation.is_some() && placed(w))
    }

    /// Takes in where the reader has put A and B.
    pub(super) fn follow_ends(&mut self, ctx: &egui::Context) {
        let Some(writing) = &mut self.annotating.writing else {
            return;
        };
        // One on its way to an edge has its place once that is found.
        match (self.cursors.ticks(), self.cursors.resolved_ticks()) {
            _ if writing.busy() => {}
            ([None, _], _) => writing.form.moved(writing.began),
            ([_, None], [Some(a), _]) => writing.form.moved(Some((a, None))),
            (_, [Some(a), Some(b)]) => writing.form.moved(Some(ends(a, b))),
            _ => {}
        }
        writing.read_figures(&mut self.annotating.measures, &self.channels);
        let of = (writing.of.as_ref(), writing.at);
        let now = drawn(&writing.form, of, &writing.roles, &writing.put);
        if writing.drawn != now {
            writing.drawn = now;
            ctx.request_repaint();
        }
    }

    /// Has the list and the note being written go where the capture's shape has the notes, as those that
    /// are drawn do.
    pub(super) fn shape_notes(&mut self, moves: NoteMoves) {
        self.navigating.navigation.shaped(&moves);
        let Some(document) = self.annotating.editing.document_mut() else {
            return;
        };
        let others = document.shaped(moves);
        let Some(writing) = &mut self.annotating.writing else {
            return;
        };
        let moved = document.moved(goes_by(&writing.form.note()));
        let by = moved.saturating_sub(std::mem::replace(&mut writing.moved, moved));
        if others && by != 0 {
            let to = |tick: i64| tick.saturating_add(by);
            writing.form.shift(by);
            writing.began = (writing.began).map(|(start, end)| (to(start), end.map(to)));
            if let [Some(a), b] = self.cursors.ticks() {
                place(&mut self.cursors, Some((to(a), b.map(to))));
            }
        }
    }

    // Into the file ------------------------------------------------------------------------------

    /// Has the note go into the file.
    fn put(&mut self) {
        let (Some(writing), Some(document)) = (
            &mut self.annotating.writing,
            self.annotating.editing.document(),
        ) else {
            return;
        };
        let mut note = writing.form.note();
        let role = added(&note, &writing.roles);
        if let Some(role) = &role {
            note.paint = Some(role.name.clone());
        }
        let id = match note.id.is_empty() {
            true => writing.id_in(document),
            false => note.id.clone(),
        };
        let was = writing.form.was().zip(writing.of.as_ref());
        writing.put = Put::Waits(Box::new((document.filed(&note, id, was), role)));
        writing.press = self.undoing.press();
        writing.sent = self.cursors.ticks();
        writing.form.put();
    }

    /// Follows a note on its way into the file or out of it, then begins the next one wanted.
    /// Called each frame.
    pub(super) fn follow_note(&mut self, ctx: &egui::Context) {
        let wrote = (self.annotating.editing.document_mut()).and_then(Document::take_wrote);
        match (wrote, &mut self.annotating.writing) {
            (Some(Err(why)), Some(writing)) => {
                writing.put = Put::Not;
                writing.form.refused(why);
            }
            (Some(Err(why)), None) => self.navigating.problem = Some(why),
            (Some(Ok(())), Some(writing)) => {
                if let Put::Sent(id) = &writing.put {
                    writing.put = Put::Landing(id.clone());
                }
            }
            // One removed: what was on the card before it is there again.
            (Some(Ok(())), None) => {
                if self.shelf.wrote() && self.selected_item().is_some() {
                    self.shelf.show_item();
                }
            }
            (None, _) => {}
        }
        self.send(ctx);
        self.land();
        self.begin_wanted(ctx);
    }

    /// Sends a note that waits for the document to it, once that has nothing else under way.
    fn send(&mut self, ctx: &egui::Context) {
        let (Some(writing), Some(document)) = (
            &mut self.annotating.writing,
            self.annotating.editing.document_mut(),
        ) else {
            return;
        };
        if let Put::Waits(waits) = &writing.put
            && document.idle()
        {
            let (note, role) = &**waits;
            let id = note.id.clone().unwrap_or_default();
            document.pressed(writing.press);
            document.put(ctx, writing.of.as_ref(), note.clone(), role.as_ref());
            writing.put = Put::Sent(id);
        }
    }

    /// Puts the form away once the list has the note, which then stands on the card, or the item the
    /// reader was at does. What the reader went on to meanwhile stays: cursors they placed, and the
    /// list they are at.
    fn land(&mut self) {
        let Some(writing) = &mut self.annotating.writing else {
            return;
        };
        let Put::Landing(id) = &writing.put else {
            return;
        };
        if self.navigating.navigation.reading() {
            return;
        }
        let (id, stays) = (id.clone(), writing.stays);
        if writing.sent != self.cursors.ticks() {
            writing.before = std::mem::take(&mut self.cursors);
        }
        self.drop_form();
        match self.shelf.wrote() {
            true if stays => self.shelf.show_item(),
            true => (self.navigating).show(&mut self.state, &id, None, self.length),
            false => {}
        }
    }
}

/// The ends of `note`: none while it has no place.
fn ends_of(note: &Written) -> Option<(i64, Option<i64>)> {
    note.start.map(|start| (start, note.end))
}

/// A and B on the ends of a note, or A alone on a point, or neither.
fn place(cursors: &mut Cursors, ends: Option<(i64, Option<i64>)>) {
    cursors.clear();
    let Some((start, end)) = ends else {
        return;
    };
    cursors.place_a_at(start);
    if let Some(end) = end {
        cursors.place_b_at(end);
    }
}
