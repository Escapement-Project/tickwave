//! The form that changes an annotation, and the sidecar document it edits. The capture keeps the
//! document while the form is closed. Each change applied shows in the plot at once: the document
//! checks it and the viewer reads the new text (`Viewer::annotate`) on a worker. Save writes the
//! file and the capture stays as it is.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui;
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_desktop::{Pending, Stopped};
use escapement_tickwave_egui::view::{ChannelInfo, Error};
use escapement_tickwave_egui::{Palette, Viewer};
use escapement_tickwave_format::annotations::{self, Analysis, Checked, Included, View};
use escapement_tickwave_format::edit::{self, Fields, Op};
use escapement_tickwave_format::header::Header;
use escapement_tickwave_format::record::MAX_BUNDLE;
use escapement_tickwave_import::sidecar;

use crate::annotation_bundle;
use crate::carry::Opens;
use crate::folders::filename;
use crate::look;
use crate::question;
use crate::sidecar::Sidecar;
use crate::source::Source;

mod brought;
mod form;
mod list;
mod saving;

pub use form::EVERY;
use form::{Act, Draft, Shows, acts, fields_of};
use list::{List, Of, Picked};
pub use saving::Elsewhere;
use saving::{Has, Home, Output};

/// What New… says where there is no span to take: the web's words.
pub const NO_SPAN: &str =
    "Select a span first, by dragging along the time axis, or place cursor A with a click.";

/// What Take the selection says where there is none to take: the web's words.
const NOTHING_TO_TAKE: &str = "There's no selection or cursor A to take: drag along the time axis, or click to place cursor A.";

/// What the editor asks where another annotation is picked while the form has changes.
pub const ASK: &str = "The form has changes that aren't applied.";

/// The form's head on a capture shaped, in place of the sidecar's name: the page's words.
pub const HELD: &str = "Save puts the notes in the recording it writes.";

/// Why Save, or another way to save the notes, does nothing.
pub const NOTHING_TO_SAVE: &str = "There's nothing to save";
const FORM_FIRST: &str = "The form in Annotations has changes: press its Add or Apply first";
const UNDER_WAY: &str = "The notes' last change is still under way";

/// The height of what the form's last change said went wrong, over its acts: two lines, past which
/// it scrolls.
const PROBLEM: f32 = 44.0;

/// The sidecar document, from the first time the editor opens or the decoders change.
#[derive(Default)]
pub enum Editing {
    #[default]
    Idle,
    /// Reading the sidecar; the decoders' change and what was asked of the form meanwhile are taken
    /// in once it is read.
    Loading {
        pending: Pending<Result<Document, String>>,
        recipe: Option<Result<String, String>>,
        first: Option<First>,
    },
    Ready(Box<Document>),
    Failed(String),
}

/// How the document opens, beside the sidecar it reads.
#[derive(Clone, Debug, Default)]
pub struct Mode {
    /// A sidecar of its own is on disk where it says (`Home::File`).
    pub placed: bool,
    /// The capture is shaped (`Document::held`).
    pub held: bool,
}

/// What the capture takes in when a change to the document lands.
pub enum Landed {
    /// The viewer reads the document's text, or the baseline's again; `aliases` where the
    /// decoded items' aliases changed with it, which a decode binds only as it starts.
    Shown { aliases: bool },
    /// The baseline back in the viewer, as `Shown`, with the decoders its `[[decode]]` tables
    /// give: a decoder change the Discard dropped from the text leaves the decode too.
    Discarded {
        aliases: bool,
        tables: Vec<Analysis>,
    },
    /// The sidecar saved, which the capture reads from now on: a file of its own where `placed`,
    /// else in the recording.
    /// It says that the recording opens on `view`, with the decoders of `tables`.
    Saved {
        sidecar: Arc<Sidecar>,
        placed: bool,
        view: Option<View>,
        tables: Vec<Analysis>,
    },
}

/// The save state of notes kept in the recording, in the web's words.
const IN_RECORDING: &str = "Changes not saved: Save puts them in the recording";

/// Where a new annotation can lie, as the plot has it when New… or Take the selection is pressed.
pub struct Plot {
    pub selection: Option<Range<i64>>,
    /// Cursors A and B.
    pub cursors: [Option<i64>; 2],
}

impl Plot {
    /// The selection, else the span between the cursors, or a point at cursor A.
    fn span(&self) -> Option<Range<i64>> {
        match (&self.selection, self.cursors) {
            (Some(span), _) => Some(span.clone()),
            (None, [Some(a), b]) => Some(a.min(b.unwrap_or(a))..a.max(b.unwrap_or(a))),
            (None, [None, _]) => None,
        }
    }
}

/// A note asked for on what the plot or the decoders show: its stretch, where it is drawn, its
/// channels, none for every one, and its first words.
pub struct NewNote {
    pub span: Range<i64>,
    pub channels: Vec<String>,
    pub label: String,
}

/// What the form is to show once the document is read.
pub enum First {
    /// The annotation of this id, which the plot is to show where so.
    Pick(String, bool),
    Note(NewNote),
    /// A new one where the plot has it.
    New(Plot),
}

pub struct Document {
    capture: Source,
    viewer: Arc<Viewer>,
    /// The capture's header, read once: what a change's check and the list resolve the sidecar
    /// against.
    header: Arc<Header>,
    /// The sidecar as last saved, or as the capture read it: what discarding puts back.
    baseline: Arc<Sidecar>,
    home: Home,
    /// The capture is shaped: its notes go into the recording Save writes, so the editor saves no
    /// file of its own, and the form and the list show each note where it is
    /// drawn, moved with its one channel, while the file holds it unmoved.
    held: bool,
    /// Each moved channel's move, by its name, while the capture is shaped.
    moves: Vec<(String, i64)>,
    /// How the view stands, for a copy of the capture to open so.
    opens: Opens,
    hand: String,
    entries: Vec<Fields>,
    /// The baseline's.
    saved_entries: Vec<Fields>,
    list: List,
    draft: Option<Draft>,
    channels: Vec<ChannelInfo>,
    roles: Vec<String>,
    problem: Option<String>,
    /// What the last save said, until the next change.
    done: Option<String>,
    /// Why the decoders' last change didn't go into the sidecar, until the next change.
    unwritten: Option<String>,
    /// Where a copy went.
    notice: Option<String>,
    pending: Option<(Pending<Result<Outcome, String>>, After)>,
    /// The decoders' change that came while another change was under way, taken once it lands.
    queued: Option<Result<String, String>>,
    /// A save dialog that is open, and what to write where it says.
    dialog: Option<(Pending<Option<PathBuf>>, Output)>,
    confirm_discard: bool,
    confirm_remove: bool,
    /// Where the reader goes from a form that has changes: the ask waits.
    asking: Option<Next>,
    /// Where the ask's Apply goes on to once the change lands.
    then: Option<Next>,
    /// The annotation for the plot to show, by its id, which the capture takes.
    show: Option<String>,
    /// The one the form was shut on as its changes went in, for the list to choose.
    left: Option<String>,
}

enum Outcome {
    Applied {
        hand: String,
        entries: Vec<Fields>,
        list: List,
        aliases: bool,
    },
    Discarded {
        list: List,
        aliases: bool,
        tables: Vec<Analysis>,
    },
    /// The edit left the text as it was: nothing for the viewer to read again.
    Unchanged,
    /// The sidecar saved, where it is kept from now on, and what it says of how the recording opens.
    Saved {
        sidecar: Sidecar,
        home: Home,
        view: Option<View>,
        tables: Vec<Analysis>,
    },
    Copied(PathBuf),
}

/// What the form does once a change lands: show the hand-written annotation at a place, follow
/// one moved, show none after a removal, or stay as it is through the decoders' change.
#[derive(Clone, Copy)]
enum After {
    Show(usize),
    Moved { from: usize, to: usize },
    Removed,
    Decoders,
    Other,
}

/// Where the reader goes from the form: to another annotation, or back to the one chosen.
#[derive(Clone, Debug, PartialEq)]
enum Next {
    Pick(Picked),
    /// To one that the list has and the document doesn't, a recorder's before the recording is
    /// finished, which has no form. The plot goes to it where so.
    Listed(String, bool),
    Close,
}

impl Outcome {
    fn saved(sidecar: Sidecar, home: Home, header: &Header) -> Self {
        let view = annotations::view(&sidecar.hand, header).ok().flatten();
        let (tables, _) = annotations::analyses(&sidecar.hand, &sidecar.included(), header);
        Self::Saved {
            sidecar,
            home,
            view,
            tables,
        }
    }
}

impl Editing {
    /// Reads the sidecar to edit on a worker: `sidecar` where the capture has one of its own, else
    /// the one the recording bundles, else a new one beside the capture.
    pub fn open(
        ctx: &egui::Context,
        capture: Source,
        viewer: Arc<Viewer>,
        sidecar: Option<Arc<Sidecar>>,
        channels: Vec<ChannelInfo>,
        mode: Mode,
    ) -> Self {
        match Pending::spawn(ctx, "load annotations", move || {
            Document::open(capture, viewer, sidecar, channels, None, mode)
        }) {
            Ok(pending) => Self::Loading {
                pending,
                recipe: None,
                first: None,
            },
            Err(error) => Self::Failed(error.to_string()),
        }
    }

    /// Takes in the document once read, and a change once it lands.
    pub fn poll(&mut self, ctx: &egui::Context) -> Option<Landed> {
        if let Self::Loading { pending, .. } = self {
            let read = pending.poll()?;
            let Self::Loading { recipe, first, .. } = std::mem::take(self) else {
                unreachable!("loading")
            };
            *self = match read {
                Ok(Ok(mut doc)) => {
                    match first {
                        Some(First::Pick(id, show)) => doc.pick_id(&id, show),
                        Some(First::Note(note)) => doc.note(note),
                        Some(First::New(plot)) => doc.new_draft(None, &plot),
                        None => {}
                    }
                    if let Some(recipe) = recipe {
                        doc.take_recipe(ctx, recipe);
                    }
                    Self::Ready(Box::new(doc))
                }
                Ok(Err(error)) => Self::Failed(error),
                Err(Stopped) => Self::Failed("The annotation reader stopped.".into()),
            };
        }
        match self {
            Self::Ready(doc) => doc.poll(ctx),
            _ => None,
        }
    }

    pub fn document(&self) -> Option<&Document> {
        match self {
            Self::Ready(doc) => Some(doc),
            _ => None,
        }
    }

    pub fn document_mut(&mut self) -> Option<&mut Document> {
        match self {
            Self::Ready(doc) => Some(doc),
            _ => None,
        }
    }

    /// The decoders as the reader changed them, `recipe` their `[[decode]]` tables' TOML or why
    /// they can't be written, into the document: once it is read, where it isn't yet. The
    /// capture reads the sidecar first where nothing has.
    pub fn take_recipe(&mut self, ctx: &egui::Context, recipe: Result<String, String>) {
        match self {
            Self::Ready(doc) => doc.take_recipe(ctx, recipe),
            Self::Loading { recipe: r, .. } => *r = Some(recipe),
            Self::Idle | Self::Failed(_) => {}
        }
    }

    /// The annotation `id` picked: the form takes it, asking first where it has changes. Where it
    /// is to `show`, the plot goes to it once the form has it.
    pub fn pick_id(&mut self, id: &str, show: bool) {
        match self {
            Self::Ready(doc) => doc.pick_id(id, show),
            Self::Loading { first, .. } => *first = Some(First::Pick(id.to_owned(), show)),
            Self::Idle | Self::Failed(_) => {}
        }
    }

    /// The form on a new annotation where `plot` has it.
    pub fn new_note(&mut self, plot: Plot) {
        match self {
            Self::Ready(doc) => doc.new_draft(None, &plot),
            Self::Loading { first, .. } => *first = Some(First::New(plot)),
            Self::Idle | Self::Failed(_) => {}
        }
    }

    /// The form on a new annotation, as `note` has it.
    pub fn note(&mut self, note: NewNote) {
        match self {
            Self::Ready(doc) => doc.note(note),
            Self::Loading { first, .. } => *first = Some(First::Note(note)),
            Self::Idle | Self::Failed(_) => {}
        }
    }

    /// The capture's shape changed: each moved channel's move, by its name. The form shows its note
    /// where it is now drawn.
    pub fn shaped(&mut self, moves: Vec<(String, i64)>) {
        if let Self::Ready(doc) = self {
            doc.shaped(moves);
        }
    }

    /// `op` applied to the document once it is read: false while it isn't, or while a change is
    /// under way.
    #[cfg(test)]
    pub fn apply(&mut self, ctx: &egui::Context, op: Op) -> bool {
        match self {
            Self::Ready(doc) if doc.pending.is_none() => {
                doc.apply(ctx, op);
                true
            }
            _ => false,
        }
    }

    /// The annotation the form was shut on, once.
    pub fn take_left(&mut self) -> Option<String> {
        self.document_mut()?.left.take()
    }

    /// The annotation the plot is to show, now that the form has it.
    pub fn take_show(&mut self) -> Option<String> {
        match self {
            Self::Ready(doc) => doc.show.take(),
            _ => None,
        }
    }

    /// What waits on the reader's answer, over the window.
    pub fn ask(&mut self, ctx: &egui::Context, palette: &Palette) {
        if let Self::Ready(doc) = self {
            doc.ask(ctx, palette);
        }
    }

    /// Saves the notes, or where `to` says, once `opens` says how a recording saved with them in it
    /// is to open.
    pub fn save(
        &mut self,
        ctx: &egui::Context,
        frame: Option<&eframe::Frame>,
        to: Option<Elsewhere>,
        opens: Opens,
    ) {
        if let Self::Ready(doc) = self {
            doc.opens = opens;
            match to {
                None => doc.save(ctx, frame),
                Some(to) => doc.save_elsewhere(ctx, frame, to),
            }
        }
    }

    /// The form in `at`, or why there is none yet. Whether the reader pressed Done with no document
    /// to have a form.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        at: egui::Rect,
        plot: &Plot,
        palette: &Palette,
    ) -> bool {
        let says = match self {
            Self::Idle | Self::Loading { .. } => look::quiet(ui, "Reading the sidecar…"),
            Self::Failed(error) => {
                egui::RichText::new(error.as_str()).color(ui.visuals().error_fg_color)
            }
            Self::Ready(doc) => {
                doc.show(ui, at, plot, palette);
                return false;
            }
        };
        let mut done = false;
        look::footed(
            ui,
            (at, 0.0),
            "the form",
            |ui| done = ui.button("Done").clicked(),
            |ui| {
                look::band(ui, |ui| ui.add(egui::Label::new(says).wrap()));
            },
        );
        done
    }
}

impl Document {
    pub fn open(
        capture: impl Into<Source>,
        viewer: Arc<Viewer>,
        sidecar: Option<Arc<Sidecar>>,
        channels: Vec<ChannelInfo>,
        selected_id: Option<String>,
        mode: Mode,
    ) -> Result<Self, String> {
        let Mode { placed, held } = mode;
        let capture = capture.into();
        let bytes = capture.bytes().map_err(message)?;
        let header = Arc::new(annotation_bundle::footer(&*bytes).map_err(message)?.header);
        let mut has = Has::Opened;
        let own = sidecar.is_some();
        let baseline = match sidecar {
            Some(sidecar) => sidecar,
            None => Arc::new(viewer.recording(|r| {
                let path = sidecar::beside(&capture.path());
                if let Some(bundled) = r.bundled_sidecar(MAX_BUNDLE).map_err(message)? {
                    return Sidecar::from_bundle(path, bundled.files);
                }
                has = Has::Nothing;
                let hand = edit::edit(
                    "",
                    &Op::Start {
                        recording: capture.name(),
                        recording_id: r
                            .content_id()
                            .ok_or("Finish the capture before editing annotations.")?
                            .to_string(),
                    },
                )
                .map_err(message)?;
                Ok(Sidecar {
                    path,
                    hand,
                    files: Vec::new(),
                })
            })?),
        };
        let home = match own {
            true => Home::File { placed },
            false => {
                let at = capture.file().map(Path::to_owned);
                Home::Recording { at, has }
            }
        };
        let hand = baseline.hand.clone();
        let entries = edit::fields(&hand).map_err(message)?;
        let included = baseline.included();
        let list = List::read(&entries, &hand, &included, &header);
        let (roles, _) = annotations::roles(&hand, &included);
        let mut doc = Self {
            capture,
            viewer,
            header,
            baseline: Arc::clone(&baseline),
            home,
            held,
            moves: Vec::new(),
            opens: Opens::default(),
            hand,
            saved_entries: entries.clone(),
            entries,
            list,
            draft: None,
            channels,
            roles: roles.into_iter().map(|role| role.name).collect(),
            problem: None,
            done: None,
            unwritten: None,
            notice: None,
            pending: None,
            queued: None,
            dialog: None,
            confirm_discard: false,
            confirm_remove: false,
            asking: None,
            then: None,
            show: None,
            left: None,
        };
        if let Some(id) = selected_id {
            doc.pick_id(&id, false);
        }
        Ok(doc)
    }

    /// The text differs from the baseline's: changes not saved.
    pub fn changed(&self) -> bool {
        self.hand != self.baseline.hand
    }

    /// The notes differ from the baseline's, whatever the decoders do.
    pub fn notes_changed(&self) -> bool {
        self.entries != self.saved_entries
    }

    /// The capture is shaped, and the notes go into the recording Save writes.
    pub fn held(&self) -> bool {
        self.held
    }

    /// The sidecar as last saved, which holds nothing where it never was, and the header it's
    /// resolved against.
    pub fn saved(&self) -> (Arc<Sidecar>, Arc<Header>) {
        (Arc::clone(&self.baseline), Arc::clone(&self.header))
    }

    /// The sidecar as last saved, where it is a file of its own rather than in the recording, and
    /// whether that is on disk at its path.
    pub fn own_sidecar(&self) -> Option<(&Sidecar, bool)> {
        match self.home {
            Home::File { placed } => Some((&*self.baseline, placed)),
            Home::Recording { .. } => None,
        }
    }

    /// Annotation `id` is one the sidecar as last saved doesn't hold.
    pub fn added(&self, id: &str) -> bool {
        let holds = |entries: &[Fields]| entries.iter().any(|e| e.id.as_deref() == Some(id));
        holds(&self.entries) && !holds(&self.saved_entries)
    }

    /// How many notes the hand-written file holds.
    pub fn notes(&self) -> usize {
        self.entries.len()
    }

    /// What Save carries: the hand-written file's text, and the header it is held to.
    pub fn carrying(&self) -> (String, Arc<Header>) {
        (self.hand.clone(), Arc::clone(&self.header))
    }

    /// The ticks a note on `channels` is drawn moved by: its channel's move where it is on one.
    fn moved(&self, channels: &[String]) -> i64 {
        match channels {
            [one] => (self.moves.iter()).find_map(|(c, d)| (c == one).then_some(*d)),
            _ => None,
        }
        .unwrap_or(0)
    }

    /// The capture's moves changed: the form shows the note it holds where it is now drawn, a
    /// generated one again as the list has it.
    fn shaped(&mut self, moves: Vec<(String, i64)>) {
        if self.moves == moves {
            return;
        }
        self.moves = moves;
        let Some(draft) = &self.draft else { return };
        if let Shows::Generated(k) = draft.shows {
            self.draft = Some(self.draft_of(Of::Generated(k)));
            return;
        }
        let now = self.moved(&draft.ticked());
        let tb = self.header.timebase;
        if let Some(draft) = &mut self.draft {
            draft.shift(now - draft.moved, tb);
        }
    }

    /// The save state, in the web's words (`showState`). Where the decoders' last change didn't go
    /// into the sidecar, why, until the next change.
    pub fn state(&self) -> String {
        if self.held && self.unwritten.is_none() {
            return String::new();
        }
        if let Some(why) = &self.unwritten {
            why.clone()
        } else if self.changed() {
            match self.home {
                Home::File { .. } => "Changes not saved".into(),
                Home::Recording { .. } => IN_RECORDING.into(),
            }
        } else {
            self.done.clone().unwrap_or_default()
        }
    }

    /// Why the decoders' last change didn't go into the sidecar.
    pub fn unwritten(&self) -> Option<&str> {
        self.unwritten.as_deref()
    }

    /// Why the form can't be given another note now, nor the notes saved, where they can't.
    pub fn occupied(&self) -> Option<&'static str> {
        if !self.idle() {
            Some(UNDER_WAY)
        } else {
            let dirty = self.draft.as_ref().is_some_and(Draft::differs);
            dirty.then_some(FORM_FIRST)
        }
    }

    /// Why Save writes nothing now, where it doesn't.
    pub fn unsaved(&self) -> Option<&'static str> {
        (self.occupied()).or((!self.changed()).then_some(NOTHING_TO_SAVE))
    }

    /// What the last change that wrote a copy says of it.
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    /// What the last change said went wrong.
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// The form's start and end, as typed.
    #[cfg(test)]
    pub fn draft_times(&self) -> Option<(&str, &str)> {
        (self.draft.as_ref()).map(|d| (d.start.as_str(), d.end.as_str()))
    }

    /// The document's text.
    #[cfg(test)]
    pub fn text(&self) -> &str {
        &self.hand
    }

    /// Whether the ask about the form's changes waits on the reader.
    pub fn asking(&self) -> bool {
        self.asking.is_some()
    }

    /// No change is under way, nor a file dialog open.
    pub fn idle(&self) -> bool {
        self.pending.is_none() && self.dialog.is_none()
    }

    /// Whether the form holds a note, and the id of the one it has from the file.
    pub fn form(&self) -> Option<Option<&str>> {
        self.draft.as_ref().map(|draft| match draft.shows {
            Shows::New => None,
            _ => draft.original.id.as_deref(),
        })
    }

    /// Where annotation `id` is among those written by hand, and how many there are.
    pub fn place(&self, id: &str) -> Option<(usize, usize)> {
        let &row = self.list.by_id.get(id)?;
        match self.list.rows[row].of {
            Of::Hand(i) => Some((i, self.entries.len())),
            Of::Generated(_) => None,
        }
    }

    /// Whether the file or a generator's has annotation `id`.
    pub fn has(&self, id: &str) -> bool {
        self.list.by_id.contains_key(id)
    }

    /// The ids of the annotations written by hand, none for one that has none.
    pub fn own(&self) -> impl Iterator<Item = &str> {
        (self.list.rows.iter())
            .filter(|r| matches!(r.of, Of::Hand(_)))
            .map(|r| r.id.as_str())
    }

    /// Moves annotation `id` before the one above it in the file, or after the one below, where
    /// there is one and no change is under way.
    pub fn reorder(&mut self, ctx: &egui::Context, id: &str, up: bool) {
        let Some((from, of)) = self.place(id).filter(|_| self.pending.is_none()) else {
            return;
        };
        let to = match up {
            true => from.checked_sub(1),
            false => Some(from + 1).filter(|&to| to < of),
        };
        if let Some(to) = to {
            self.apply(ctx, Op::Move { from, to });
        }
    }

    /// Asks whether to put the sidecar back as it was last saved.
    pub fn ask_discard(&mut self) {
        self.confirm_discard = true;
    }

    /// Lets go of having said there was no span for a new annotation, once `plot` has one.
    pub fn spanned(&mut self, plot: &Plot) {
        if self.problem.as_deref() == Some(NO_SPAN) && plot.span().is_some() {
            self.problem = None;
        }
    }

    /// Whether a decoders' change waits for the change under way.
    #[cfg(test)]
    pub fn queued(&self) -> bool {
        self.queued.is_some()
    }

    /// The sidecar as the viewer reads it now: the document's text, with the baseline's place
    /// and includes.
    pub fn previewed(&self) -> Arc<Sidecar> {
        Arc::new(Sidecar {
            path: self.baseline.path.clone(),
            hand: self.hand.clone(),
            files: self.baseline.files.clone(),
        })
    }

    /// The form, or while there is none, what is under way, in `at`, the lower part of its tab. Its
    /// acts stay at its foot.
    fn show(&mut self, ui: &mut egui::Ui, at: egui::Rect, plot: &Plot, palette: &Palette) {
        let idle = self.idle();
        let keep = match (&self.problem, idle) {
            (Some(_), true) => PROBLEM,
            _ => 0.0,
        };
        let shows = (self.draft.as_ref()).map(|d| (d.shows, d.is_timed()));
        let mut act = None;
        let over = look::footed(
            ui,
            (at, keep),
            "the form",
            |ui| {
                ui.add_enabled_ui(idle, |ui| act = acts(ui, shows));
                if !idle {
                    ui.label(look::quiet(ui, "Working…"));
                }
            },
            |ui| {
                ui.add_enabled_ui(idle, |ui| {
                    look::band(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        self.head(ui);
                        self.fields(ui, palette);
                    });
                });
            },
        );
        if let Some(problem) = (self.problem.as_ref()).filter(|_| keep > 0.0) {
            let over = &mut ui.new_child(egui::UiBuilder::new().max_rect(over));
            egui::ScrollArea::vertical()
                .id_salt("annotation error")
                .auto_shrink([false, false])
                .show(over, |ui| {
                    ui.colored_label(ui.visuals().error_fg_color, problem);
                });
        }
        if let Some(act) = act {
            self.act(ui.ctx(), act, plot);
        }
    }

    /// Takes annotation `id` into the form, or shuts it on one that has none, asking first where
    /// that has changes. The one the form shows keeps its changes. Where it is to `show`, the plot
    /// goes to it.
    fn pick_id(&mut self, id: &str, show: bool) {
        let of = self.list.by_id.get(id).map(|&k| self.list.rows[k].of);
        if of.is_some() && self.draft.as_ref().map(|d| d.shows) == of.map(Of::shows) {
            if show {
                self.show = Some(id.to_owned());
            }
            return;
        }
        let next = match of {
            Some(of) => Next::Pick(Picked {
                id: id.to_owned(),
                generated: matches!(of, Of::Generated(_)),
                show,
            }),
            None => Next::Listed(id.to_owned(), show),
        };
        match self.draft.as_ref().is_some_and(Draft::differs) {
            true => self.asking = Some(next),
            false => self.go(next),
        }
    }

    /// Goes on to `next`, the form's changes dropped.
    fn go(&mut self, next: Next) {
        self.problem = None;
        let picked = match next {
            Next::Pick(picked) => picked,
            Next::Listed(id, show) => {
                self.draft = None;
                self.show = show.then(|| id.clone());
                self.left = Some(id);
                return;
            }
            Next::Close => {
                self.left = self.form().flatten().map(str::to_owned);
                self.draft = None;
                return;
            }
        };
        if let Some(k) = self.list.find(&picked) {
            self.draft = Some(self.draft_of(self.list.rows[k].of));
            self.show = picked.show.then_some(picked.id);
        }
    }

    /// The form on a hand-written annotation or a generated one, as the file has it.
    fn draft_of(&self, of: Of) -> Draft {
        match of {
            Of::Hand(i) => {
                let fields = self.entries[i].clone();
                let named = (fields.target.as_deref()).and_then(|t| self.list.generated(t));
                // An alias of a generated annotation may be on channels of its own.
                let on = (fields.channels.as_deref()).or(named.map(|a| a.channels.as_slice()));
                let moved = self.moved(on.unwrap_or_default());
                Draft::new(Shows::Own(i), fields, named, self.header.timebase, moved)
            }
            Of::Generated(k) => {
                let a = &self.list.generated[k];
                Draft::new(
                    Shows::Generated(k),
                    fields_of(a),
                    None,
                    self.header.timebase,
                    self.moved(&a.channels),
                )
            }
        }
    }

    /// What waits on the reader's answer, over the window: where to go from a form that has
    /// changes, and what deleting its annotation or discarding every change would lose.
    fn ask(&mut self, ctx: &egui::Context, palette: &Palette) {
        let ask = |words, answers: &[&str], keep| question::ask(ctx, palette, words, answers, keep);
        if self.confirm_discard {
            let words = "Discard changes to this sidecar?";
            match ask(words, &["Discard changes", "Keep editing"], 1) {
                Some(0) => self.discard(ctx),
                Some(_) => self.confirm_discard = false,
                None => {}
            }
            return;
        }
        if self.confirm_remove {
            let words = "Delete this annotation?";
            let answer = ask(words, &["Delete annotation", "Keep annotation"], 1);
            self.confirm_remove = answer.is_none();
            if let (Some(0), Some(Shows::Own(index))) =
                (answer, self.draft.as_ref().map(|d| d.shows))
            {
                self.apply(ctx, Op::Remove { index });
            }
            return;
        }
        if self.asking.is_none() {
            return;
        }
        // Apply applies the changes and goes on once they land; Discard drops them.
        let Some(answer) = ask(ASK, &["Keep editing", "Discard", "Apply"], 0) else {
            return;
        };
        let Some(next) = self.asking.take() else {
            return;
        };
        match answer {
            1 => self.go(next),
            2 => {
                if let Some(op) = self.submit() {
                    self.then = Some(next);
                    self.apply(ctx, op);
                }
            }
            _ => {}
        }
    }

    /// A new annotation, or a name for the generated one `target`, on the plot's selection or
    /// cursor A; with neither, the web's words, and no form.
    fn new_draft(&mut self, target: Option<String>, plot: &Plot) {
        let named = target.as_deref().and_then(|t| self.list.generated(t));
        let naming = target.is_some();
        let moved = named.map_or(0, |a| self.moved(&a.channels));
        let mut draft = Draft::new(
            Shows::New,
            Fields {
                target,
                ..Fields::default()
            },
            named,
            self.header.timebase,
            moved,
        );
        self.confirm_remove = false;
        self.problem = None;
        if !naming && !draft.take_span(plot, self.header.timebase) {
            self.draft = None;
            self.problem = Some(NO_SPAN.into());
            return;
        }
        draft.suggest_id(&self.entries);
        draft.opened();
        self.draft = Some(draft);
    }

    /// The form on a new annotation of `note`'s stretch, words and channels, to add as it is or
    /// changed.
    fn note(&mut self, note: NewNote) {
        let plot = Plot {
            selection: Some(note.span),
            cursors: [None; 2],
        };
        self.new_draft(None, &plot);
        let moved = self.moved(&note.channels);
        if let Some(draft) = &mut self.draft {
            draft.moved = moved;
            draft.edited.label = Some(note.label).filter(|l| !l.is_empty());
            draft.edited.channels = Some(note.channels).filter(|c| !c.is_empty());
            draft.suggest_id(&self.entries);
            draft.opened();
        }
    }

    /// The form's change as an edit: a new annotation added, or what changed of the one it shows.
    fn submit(&self) -> Option<Op> {
        let draft = self.draft.as_ref()?;
        let tb = self.header.timebase;
        match draft.shows {
            Shows::New => Some(Op::Insert {
                index: self.entries.len(),
                fields: draft.fields(tb),
            }),
            Shows::Own(index) => {
                let (fields, remove) = draft.changes(tb);
                Some(Op::Change {
                    index,
                    fields,
                    remove,
                })
            }
            Shows::Generated(_) => None,
        }
    }

    /// What the form is of, and at its right the file that holds it.
    fn head(&self, ui: &mut egui::Ui) {
        let title = match &self.draft {
            None => String::new(),
            Some(d) => match (d.shows, &d.edited.target) {
                (Shows::New, Some(target)) => format!("A name for {target}"),
                (Shows::New, None) => "New annotation".to_owned(),
                _ => d.original.id.clone().unwrap_or_default(),
            },
        };
        let path = match &self.home {
            _ if self.held => None,
            Home::File { .. } => Some(self.baseline.path.clone()),
            Home::Recording { at, .. } => Some(at.clone().unwrap_or_else(|| self.capture.path())),
        };
        let (says, whole) = match &path {
            None => (HELD.to_owned(), HELD.to_owned()),
            Some(path) => (filename(path), path.display().to_string()),
        };
        look::ends(ui, egui::RichText::new(title).strong(), None, |ui| {
            ui.scope(|ui| {
                ui.set_max_width((0.6 * ui.available_width()).floor());
                ui.add(egui::Label::new(look::quiet(ui, says)).truncate())
                    .on_hover_text(whole);
            });
        });
    }

    fn fields(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let Some(draft) = &mut self.draft else {
            return;
        };
        let ticked = draft.ticked();
        draft.show(
            ui,
            palette,
            &self.channels,
            &self.roles,
            &self.entries,
            &self.list.kinds,
        );
        // Its channels ticked otherwise, the times still say where the note is to be drawn.
        let now = Some(draft.ticked()).filter(|now| *now != ticked);
        if let Some(moved) = now.map(|now| self.moved(&now))
            && let Some(draft) = &mut self.draft
        {
            draft.moved = moved;
        }
    }

    fn act(&mut self, ctx: &egui::Context, act: Act, plot: &Plot) {
        match act {
            Act::Submit => {
                if let Some(op) = self.submit() {
                    self.apply(ctx, op);
                }
            }
            Act::Done => match self.draft.as_ref().is_some_and(Draft::differs) {
                true => self.asking = Some(Next::Close),
                false => self.go(Next::Close),
            },
            Act::Take => {
                if let Some(draft) = &mut self.draft {
                    let took = draft.take_span(plot, self.header.timebase);
                    self.problem = (!took).then(|| NOTHING_TO_TAKE.into());
                }
            }
            Act::Name => {
                if let Some(Shows::Generated(k)) = self.draft.as_ref().map(|d| d.shows) {
                    let id = self.list.generated[k].id.clone();
                    self.new_draft(Some(id), plot);
                }
            }
            Act::Delete => self.confirm_remove = true,
        }
    }

    /// The decoders' change, `recipe` their tables' TOML, into the file's `[[decode]]` tables: at
    /// once, or once the change under way lands. Where they can't be written as tables, the state
    /// line says why, as where the file can't take them.
    fn take_recipe(&mut self, ctx: &egui::Context, recipe: Result<String, String>) {
        if self.pending.is_some() {
            self.queued = Some(recipe);
            return;
        }
        let recipe = match recipe {
            Ok(recipe) => recipe,
            Err(why) => {
                self.unwritten = Some(unwritten(&why));
                return;
            }
        };
        let op = Op::Decode {
            recipe: Some(recipe),
            tables: None,
        };
        self.start(ctx, op, After::Decoders);
    }

    /// Applies `op` on a worker: the edit, the sidecar's check, then the viewer reads the new
    /// text, so the plot shows it without a save, and the list is built again.
    fn apply(&mut self, ctx: &egui::Context, op: Op) {
        let after = match op {
            Op::Insert { index, .. } | Op::Replace { index, .. } | Op::Change { index, .. } => {
                After::Show(index)
            }
            Op::Move { from, to } => After::Moved { from, to },
            Op::Remove { .. } => After::Removed,
            Op::Decode { .. } => After::Decoders,
            Op::Start { .. } | Op::View { .. } | Op::Include { .. } => After::Other,
        };
        self.start(ctx, op, after);
    }

    fn start(&mut self, ctx: &egui::Context, op: Op, after: After) {
        let baseline = Arc::clone(&self.baseline);
        let viewer = Arc::clone(&self.viewer);
        let header = Arc::clone(&self.header);
        let hand = self.hand.clone();
        let decoders = matches!(after, After::Decoders);
        let notes_changed = self.notes_changed();
        self.run(ctx, "apply annotations", after, move || {
            let edited = match &op {
                Op::Decode {
                    recipe: Some(recipe),
                    ..
                } if !notes_changed && has_decoders(&baseline, recipe, &header) => {
                    baseline.hand.clone()
                }
                Op::Decode {
                    recipe: Some(recipe),
                    ..
                } => with_decoders(&hand, &baseline.included(), recipe, &header)?,
                _ => edit::edit(&hand, &op).map_err(message)?,
            };
            // The decoders' own tables coming back, or an Apply that changes nothing.
            if edited == hand {
                return Ok(Outcome::Unchanged);
            }
            let hand = edited;
            baseline.check_size(&hand)?;
            let included = baseline.included();
            let checked = check(&hand, &included, &header, decoders)?;
            let entries = edit::fields(&hand).map_err(message)?;
            let list = List::build(&entries, checked.annotations);
            let aliases = preview(&viewer, Some((hand.as_str(), included.as_slice())))?;
            Ok(Outcome::Applied {
                hand,
                entries,
                list,
                aliases,
            })
        });
    }

    /// Puts the baseline back, in the document and, on a worker, in the viewer: the notes as last
    /// saved, else those the recording opened with.
    fn discard(&mut self, ctx: &egui::Context) {
        let baseline = Arc::clone(&self.baseline);
        let viewer = Arc::clone(&self.viewer);
        let header = Arc::clone(&self.header);
        let own = !matches!(self.home, Home::Recording { has, .. } if has != Has::Saved);
        self.confirm_discard = false;
        self.draft = None;
        self.run(ctx, "discard annotations", After::Removed, move || {
            let included = baseline.included();
            let entries = edit::fields(&baseline.hand).map_err(message)?;
            let list = List::read(&entries, &baseline.hand, &included, &header);
            let (tables, _) = annotations::analyses(&baseline.hand, &included, &header);
            let sidecar = own.then(|| (baseline.hand.as_str(), &included[..]));
            let aliases = preview(&viewer, sidecar)?;
            Ok(Outcome::Discarded {
                list,
                aliases,
                tables,
            })
        });
    }

    /// Runs `job` on a worker called `name`, the last change's problem and notice cleared; what
    /// it gives lands in `poll`, `after` saying what follows.
    fn run(
        &mut self,
        ctx: &egui::Context,
        name: &str,
        after: After,
        job: impl FnOnce() -> Result<Outcome, String> + Send + 'static,
    ) {
        self.problem = None;
        self.notice = None;
        match Pending::spawn(ctx, name, job) {
            Ok(pending) => self.pending = Some((pending, after)),
            Err(error) => self.problem = Some(error.to_string()),
        }
    }

    fn poll(&mut self, ctx: &egui::Context) -> Option<Landed> {
        self.poll_dialog(ctx);
        let (pending, after) = self.pending.as_ref()?;
        let outcome = pending.poll()?;
        let after = *after;
        self.pending = None;
        let landed = self.landed(outcome, after);
        if self.pending.is_none()
            && let Some(recipe) = self.queued.take()
        {
            self.take_recipe(ctx, recipe);
        }
        landed
    }

    /// The form once a change lands, as `after` says.
    fn follow(&mut self, after: After) {
        match after {
            After::Show(index) => self.draft = Some(self.draft_of(Of::Hand(index))),
            After::Moved { from, to } => {
                if let Some(d) = &mut self.draft
                    && let Shows::Own(i) = &mut d.shows
                {
                    *i = match *i {
                        i if i == from => to,
                        i if i == to => from,
                        i => i,
                    };
                }
            }
            After::Removed => self.draft = None,
            After::Decoders | After::Other => {}
        }
    }

    fn landed(
        &mut self,
        outcome: Result<Result<Outcome, String>, Stopped>,
        after: After,
    ) -> Option<Landed> {
        let decoders = matches!(after, After::Decoders);
        let then = self.then.take();
        match outcome {
            Ok(Ok(Outcome::Saved {
                sidecar,
                home,
                view,
                tables,
            })) => {
                let sidecar = Arc::new(sidecar);
                let (file, placed) = match &home {
                    Home::Recording { at: Some(at), .. } => (at.as_path(), false),
                    _ => (sidecar.path.as_path(), true),
                };
                self.done = Some(format!("Saved {}", filename(file)));
                self.unwritten = None;
                // With how the recording opens, where it went into that.
                self.hand.clone_from(&sidecar.hand);
                self.baseline = Arc::clone(&sidecar);
                self.home = home;
                self.saved_entries.clone_from(&self.entries);
                return Some(Landed::Saved {
                    sidecar,
                    placed,
                    view,
                    tables,
                });
            }
            Ok(Ok(Outcome::Copied(path))) => {
                self.notice = Some(format!("Saved {}", path.display()))
            }
            Ok(Ok(Outcome::Unchanged)) => {
                self.unwritten = None;
                self.confirm_remove = false;
                self.follow(after);
                if let Some(next) = then {
                    self.go(next);
                }
            }
            Ok(Ok(Outcome::Applied {
                hand,
                entries,
                list,
                aliases,
            })) => {
                self.hand = hand;
                self.entries = entries;
                self.list = list;
                self.done = None;
                self.unwritten = None;
                self.confirm_remove = false;
                self.follow(after);
                if let Some(next) = then {
                    self.go(next);
                }
                return Some(Landed::Shown { aliases });
            }
            Ok(Ok(Outcome::Discarded {
                list,
                aliases,
                tables,
            })) => {
                self.hand = self.baseline.hand.clone();
                self.entries.clone_from(&self.saved_entries);
                self.list = list;
                self.unwritten = None;
                return Some(Landed::Discarded { aliases, tables });
            }
            Ok(Err(why)) if decoders => self.unwritten = Some(unwritten(&why)),
            Ok(Err(problem)) => self.problem = Some(problem),
            Err(Stopped) => self.problem = Some("The annotation writer stopped.".into()),
        }
        None
    }
}

/// What the state line says where the decoders' change didn't go into the sidecar: the web's
/// words.
fn unwritten(why: &str) -> String {
    format!("The decoders' change can't go into the sidecar: {why}")
}

/// `hand` with the decoders of `recipe`, their tables' TOML, in place of its own.
fn with_decoders(
    hand: &str,
    included: &[Included<'_>],
    recipe: &str,
    header: &Header,
) -> Result<String, String> {
    // One of the file's that the viewer left out isn't among them: it would be gone, and the file
    // then check.
    let (_, problems) = annotations::analyses(hand, included, header);
    if !problems.is_empty() {
        return Err(problems.join("; "));
    }
    let op = Op::Decode {
        recipe: Some(recipe.to_owned()),
        tables: None,
    };
    edit::edit(hand, &op).map_err(message)
}

/// The viewer reads `sidecar`, or the recording's bundled annotations with None. It waits for the
/// viewer's query thread, so it runs on a worker, never on the frame's thread. Whether the decoded
/// items' aliases changed with it.
fn preview(viewer: &Viewer, sidecar: Option<(&str, &[Included<'_>])>) -> Result<bool, String> {
    #[cfg(test)]
    crate::testing::gate(viewer, "preview");
    let aliases = || viewer.recording(|r| r.decoded_aliases().ok());
    let before = aliases();
    viewer.annotate(sidecar).map_err(message)?;
    Ok(aliases() != before)
}

fn message(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// Whether the decoders of `sidecar` are those of `recipe`, their tables' TOML: with its notes as
/// they are too, the document takes its text back, which an edit there and back needn't give.
fn has_decoders(sidecar: &Sidecar, recipe: &str, header: &Header) -> bool {
    let (tables, _) = annotations::analyses(&sidecar.hand, &sidecar.included(), header);
    Recipe::parse(recipe).is_ok_and(|r| Recipe::from_tables(&tables).is_ok_and(|t| t == r))
}

/// `hand` with its includes resolved against the capture's header, as a change and a write check
/// it. Its problems come back a line each, in the words the viewer refuses a sidecar with; the
/// decoders' change gives the web's, on one line.
fn check(
    hand: &str,
    included: &[Included<'_>],
    header: &Header,
    decoders: bool,
) -> Result<Checked, String> {
    annotations::resolve(hand, included, header, None).map_err(|why| match decoders {
        true => why.join("; "),
        false => Error::Annotations(why.join("\n")).to_string(),
    })
}

#[cfg(test)]
mod tests;
