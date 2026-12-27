//! The form that changes an annotation, and the sidecar document it edits. The capture keeps the
//! document while the form is closed. Each change applied shows in the plot at once: the document
//! checks it and the viewer reads the new text (`Viewer::annotate`) on a worker. Save writes the
//! file and the capture stays as it is.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui;
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_desktop::rfd::AsyncFileDialog;
use escapement_tickwave_desktop::{Pending, Stopped};
use escapement_tickwave_egui::modal::Rows;
use escapement_tickwave_egui::panel::menu_item;
use escapement_tickwave_egui::panel::pick::{self, Choice, Pick};
use escapement_tickwave_egui::view::readouts::format_interval;
use escapement_tickwave_egui::view::time::{parse_time, to_ticks};
use escapement_tickwave_egui::view::{ChannelInfo, ChannelKind, Error};
use escapement_tickwave_egui::{Palette, Viewer};
use escapement_tickwave_format::annotations::{
    self, Analysis, Annotation, Checked, Included, MeasureKind, Time, View,
};
use escapement_tickwave_format::edit::{self, Fields, MeasureField, Op};
use escapement_tickwave_format::header::Header;
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::record::MAX_BUNDLE;
use escapement_tickwave_import::sidecar;
use escapement_tickwave_present::rank;

use crate::annotation_bundle;
use crate::capture_words::time_of;
use crate::carry::Opens;
use crate::keys::{self, VIEWS};
use crate::lines::named;
use crate::look;
use crate::question;
use crate::sidecar::Sidecar;
use crate::source::{Source, filename};

mod brought;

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

/// The Channels picker's words for an annotation on every channel.
pub const EVERY: &str = "Every channel";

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

/// Where a document's notes are kept, and Save writes them.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Home {
    /// A sidecar of its own at the baseline's path, on disk there where `placed`. One read by its
    /// address or from a zip isn't, and the first Save asks where.
    File { placed: bool },
    /// The recording's file `at`; None for a recording read by its address or from a zip, whose
    /// first Save asks where.
    Recording { at: Option<PathBuf>, has: Has },
}

/// What of a document's notes the recording's file has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Has {
    /// None: they were started here.
    Nothing,
    /// Those it opened with, as the viewer has them.
    Opened,
    /// Those Save has put there since, which the viewer's own reading of the file doesn't have.
    Saved,
}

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

/// Another way to save the notes than Save's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Elsewhere {
    /// The sidecar as a file of its own, which Save writes from then on where the notes were in
    /// the recording.
    Sidecar,
    /// A copy of the recording with the notes in it.
    Copy,
}

/// What a write leaves, and where Save then writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Output {
    /// The sidecar as a file of its own, which Save writes from then on.
    Sidecar,
    /// The recording with the notes in it, which Save writes from then on.
    Recording,
    /// A copy of the sidecar and its includes.
    SidecarCopy,
    /// A copy of the recording with the notes in it.
    RecordingCopy,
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

/// What was pressed of the form's acts.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    Submit,
    Done,
    Take,
    Name,
    Delete,
}

/// An annotation picked from the list or the lane: by id, and whether it is generated, as the
/// list has it again after a change.
#[derive(Clone, Debug, PartialEq)]
struct Picked {
    id: String,
    generated: bool,
    /// Picked from the list: the plot shows it as the form takes it. A lane click shows it already.
    show: bool,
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

    /// Why the notes can't be saved elsewhere now, where they can't.
    pub fn uncopied(&self) -> Option<&'static str> {
        self.held.then_some(HELD).or_else(|| self.occupied())
    }

    /// Why the form can't be given another note now, where it can't.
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
        (self.uncopied()).or((!self.changed()).then_some(NOTHING_TO_SAVE))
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

    /// Save: the notes where they are kept, or, for what is on no disk, where a file dialog says.
    fn save(&mut self, ctx: &egui::Context, frame: Option<&eframe::Frame>) {
        let (output, to) = match &self.home {
            Home::File { placed } => (Output::Sidecar, placed.then(|| self.baseline.path.clone())),
            Home::Recording { at, .. } => (Output::Recording, at.clone()),
        };
        match to {
            Some(path) => self.write(ctx, path, output, false),
            None => self.save_where(ctx, frame, output),
        }
    }

    fn save_elsewhere(
        &mut self,
        ctx: &egui::Context,
        frame: Option<&eframe::Frame>,
        to: Elsewhere,
    ) {
        let output = match (to, &self.home) {
            (Elsewhere::Sidecar, Home::File { placed: true }) => Output::SidecarCopy,
            (Elsewhere::Sidecar, _) => Output::Sidecar,
            (Elsewhere::Copy, _) => Output::RecordingCopy,
        };
        self.save_where(ctx, frame, output);
    }

    /// Asks where `output` goes: a file dialog that starts beside the recording, or the sidecar it
    /// copies, and in the Downloads folder for one read by its address.
    fn save_where(&mut self, ctx: &egui::Context, frame: Option<&eframe::Frame>, output: Output) {
        #[cfg(test)]
        if let Some(to) = crate::testing::save_to(ctx) {
            return self.write(ctx, to, output, true);
        }
        let (title, kind, extension) = match output {
            Output::Sidecar | Output::SidecarCopy => ("Save sidecar", "Annotation sidecar", "toml"),
            Output::Recording | Output::RecordingCopy => {
                ("Save recording", "Recording", "tickwave")
            }
        };
        let recording = self.capture.path();
        let offered = match output {
            Output::Sidecar => sidecar::beside(&recording),
            Output::SidecarCopy => self.baseline.path.clone(),
            Output::Recording => recording,
            Output::RecordingCopy => {
                let stem = recording.file_stem().unwrap_or_default().to_string_lossy();
                recording.with_file_name(format!("{stem}-annotated.tickwave"))
            }
        };
        let mut dialog = AsyncFileDialog::new()
            .set_title(title)
            .set_file_name(filename(&offered))
            .add_filter(kind, &[extension]);
        if let Some(frame) = frame {
            dialog = dialog.set_parent(frame);
        }
        let beside = offered.parent().filter(|p| p.is_absolute());
        if let Some(folder) = beside
            .map(Path::to_owned)
            .or_else(crate::folders::downloads)
        {
            dialog = dialog.set_directory(folder);
        }
        match crate::picker::save_file(ctx, dialog) {
            Ok(picked) => self.dialog = Some((picked, output)),
            Err(error) => self.problem = Some(format!("Could not show the file dialog: {error}")),
        }
    }

    fn poll_dialog(&mut self, ctx: &egui::Context) {
        let Some(picked) = self.dialog.as_ref().and_then(|(picked, _)| picked.poll()) else {
            return;
        };
        let Some((_, output)) = self.dialog.take() else {
            return;
        };
        // The dialog asked before it gave a file that is there: Linux's portal, Windows' and
        // macOS' dialogs each do.
        match picked {
            Ok(Some(path)) => self.write(ctx, path, output, true),
            Ok(None) => {}
            Err(Stopped) => self.problem = Some("The file dialog stopped.".into()),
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

    /// Writes `output` at `path`; over a file there where `over`, as the reader said to replace it,
    /// in the save dialog or the editor's own ask.
    fn write(&mut self, ctx: &egui::Context, path: PathBuf, output: Output, over: bool) {
        let baseline = Arc::clone(&self.baseline);
        let capture = self.capture.clone();
        let viewer = Arc::clone(&self.viewer);
        let header = Arc::clone(&self.header);
        let mut hand = self.hand.clone();
        let opens = self.opens.clone();
        let home = self.home.clone();
        self.run(ctx, "write annotations", After::Other, move || {
            if let Output::Recording | Output::RecordingCopy = output {
                hand = opens.kept_in(&hand, &header)?;
            }
            // A program may have written to a file it includes since: that's no change to what the
            // person wrote, which is checked with the includes as they are now.
            let baseline = match home {
                Home::File { placed: true } => Arc::new(Sidecar {
                    hand: baseline.hand.clone(),
                    ..Sidecar::including(baseline.path.clone(), hand.clone())
                }),
                _ => baseline,
            };
            baseline.check_size(&hand)?;
            check(&hand, &baseline.included(), &header, false)?;
            match output {
                Output::Sidecar => {
                    let source = capture.bytes().map_err(message)?;
                    let id = annotation_bundle::footer(&*source)
                        .map_err(message)?
                        .header
                        .content_id;
                    if viewer.recording(|r| r.content_id()) != Some(id) {
                        return Err("The capture changed on disk. Reopen it before saving.".into());
                    }
                    // A sidecar of its own on disk is replaced; anything else is written new, with
                    // its includes, where it is to go, and over a file there once the reader says.
                    if home == (Home::File { placed: true }) {
                        baseline.replace(&hand, |new| {
                            new.check_size(&hand)?;
                            check(&hand, &new.included(), &header, false).map(drop)
                        })?;
                    } else {
                        baseline.copy_to(&path, &hand, over)?;
                    }
                    // As the next save reads the disk to check it: its includes in the file's
                    // order, which a bundle's need not be. The file itself isn't read back, as what
                    // an editor has saved there since isn't what this wrote.
                    let saved = Sidecar::including(path, hand);
                    Ok(Outcome::saved(saved, Home::File { placed: true }, &header))
                }
                Output::SidecarCopy => {
                    baseline.copy_to(&path, &hand, over)?;
                    Ok(Outcome::Copied(path))
                }
                Output::Recording | Output::RecordingCopy => {
                    let expected = viewer
                        .recording(|r| r.content_id())
                        .ok_or("Recording has no content ID.")?;
                    let files = baseline.bundle_files(hand.clone());
                    let written = match &home {
                        Home::Recording { at: Some(at), has } if output == Output::Recording => {
                            let held = (*has != Has::Nothing).then_some(&*baseline);
                            annotation_bundle::put_in(at, expected, held, files)
                        }
                        _ => annotation_bundle::write(&capture, &path, expected, files, over),
                    }
                    .map_err(message)?;
                    if output == Output::RecordingCopy {
                        return Ok(Outcome::Copied(path));
                    }
                    // As the next save reads the file to check it, under the name it would have.
                    let saved = Sidecar {
                        path: baseline.path.clone(),
                        ..written
                    };
                    let (at, has) = (Some(path), Has::Saved);
                    Ok(Outcome::saved(saved, Home::Recording { at, has }, &header))
                }
            }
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
    tests::gate(viewer, "preview");
    let aliases = || viewer.recording(|r| r.decoded_aliases().ok());
    let before = aliases();
    viewer.annotate(sidecar).map_err(message)?;
    Ok(aliases() != before)
}

/// A row of the list: hand-written, by its place in the file, or generated, by its place among
/// the generated annotations.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Of {
    Hand(usize),
    Generated(usize),
}

impl Of {
    fn shows(self) -> Shows {
        match self {
            Of::Hand(i) => Shows::Own(i),
            Of::Generated(k) => Shows::Generated(k),
        }
    }
}

/// One annotation of the sidecar.
struct Row {
    id: String,
    of: Of,
}

/// Every annotation in sidecar order, the hand-written file's then each generator's, and the kinds
/// they name. Built on a worker with each change.
#[derive(Default)]
struct List {
    rows: Vec<Row>,
    /// The first row of each id.
    by_id: HashMap<String, usize>,
    /// The generated annotations, in the rows' order: what the form shows of one, read-only, and
    /// what an alias of one takes as hints.
    generated: Vec<Annotation>,
    /// Each kind the annotations name, once, in sidecar order: the Kind field's popup.
    kinds: Vec<String>,
}

impl List {
    /// The list of a sidecar as it was read, leaving out what breaks a rule.
    fn read(entries: &[Fields], hand: &str, included: &[Included<'_>], header: &Header) -> Self {
        let resolved = annotations::resolve_lenient(hand, included, header, None);
        Self::build(entries, resolved.annotations)
    }

    /// `entries` the hand-written file's annotations, `annotations` the sidecar resolved.
    fn build(entries: &[Fields], annotations: Vec<Annotation>) -> Self {
        #[cfg(test)]
        assert!(!tests::on_frame(), "the list built on the frame's thread");
        let (own, generated): (Vec<Annotation>, Vec<Annotation>) =
            annotations.into_iter().partition(|a| a.source.is_none());
        let own: HashMap<&str, &Annotation> = own.iter().map(|a| (a.id.as_str(), a)).collect();
        let mut list = Self::default();
        let mut seen = HashSet::new();
        let mut kind = |k: Option<&str>| {
            if let Some(k) = k.filter(|k| !k.is_empty())
                && seen.insert(k.to_owned())
            {
                list.kinds.push(k.to_owned());
            }
        };
        for (i, f) in entries.iter().enumerate() {
            let id = f.id.clone().unwrap_or_default();
            let a = own.get(id.as_str());
            kind(a.map_or(f.kind.as_deref(), |a| a.kind.as_deref()));
            list.rows.push(Row {
                of: Of::Hand(i),
                id,
            });
        }
        for (k, a) in generated.iter().enumerate() {
            kind(a.kind.as_deref());
            list.rows.push(Row {
                id: a.id.clone(),
                of: Of::Generated(k),
            });
        }
        for (k, row) in list.rows.iter().enumerate() {
            list.by_id.entry(row.id.clone()).or_insert(k);
        }
        Self { generated, ..list }
    }

    /// The row `picked` names.
    fn find(&self, picked: &Picked) -> Option<usize> {
        (self.rows.iter())
            .position(|r| r.id == picked.id && matches!(r.of, Of::Generated(_)) == picked.generated)
    }

    /// The generated annotation of full id `id`.
    fn generated(&self, id: &str) -> Option<&Annotation> {
        self.generated.iter().find(|a| a.id == id)
    }
}

/// What the form shows: a new annotation, one of the hand-written file's, or a generated one, by
/// its place among the list's.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Shows {
    New,
    Own(usize),
    Generated(usize),
}

/// What an alias takes from the annotation it names, shown in its empty fields as hints, and its
/// span, in the list's words, and channels, shown in its fields that are off.
#[derive(Default)]
struct Named {
    label: Option<String>,
    kind: Option<String>,
    text: Option<String>,
    span: Option<(String, String)>,
    channels: Vec<String>,
}

struct Draft {
    shows: Shows,
    /// The fields as the form showed them when it opened: what it differs from.
    original: Fields,
    edited: Fields,
    start: String,
    end: String,
    /// The times as the form showed them when it opened, and the ticks they were moved by.
    times: (String, String, i64),
    /// The ticks the times are shown moved by: the move of the channels ticked.
    moved: i64,
    id_typed: bool,
    named: Named,
}

impl Draft {
    /// `tb` the recording's timebase: the times a form can't change read as the list's do. Each
    /// time shows `moved` ticks later, where its note is drawn.
    fn new(
        shows: Shows,
        original: Fields,
        named: Option<&Annotation>,
        tb: Ratio,
        moved: i64,
    ) -> Self {
        let words = |t: i64| read_only_time(t.saturating_add(moved), tb);
        let named = named.map_or_else(Named::default, |a| Named {
            label: a.label.clone(),
            kind: a.kind.clone(),
            text: a.text.clone(),
            span: Some((words(a.start), a.end.map(words).unwrap_or_default())),
            channels: a.channels.clone(),
        });
        let time = |t: Option<&Time>| match (shows, t) {
            (Shows::Generated(_), Some(Time::Ticks(t))) => words(*t),
            _ => shifted(&time_text(t), moved, tb),
        };
        let (start, end) = match (&original.target, &named.span) {
            (Some(_), Some((start, end))) => (start.clone(), end.clone()),
            _ => (time(original.start.as_ref()), time(original.end.as_ref())),
        };
        Self {
            shows,
            times: (start.clone(), end.clone(), moved),
            start,
            end,
            moved,
            edited: original.clone(),
            original,
            id_typed: shows != Shows::New,
            named,
        }
    }

    /// The channels the form has ticked: an alias's own, else those of the annotation it names.
    fn ticked(&self) -> Vec<String> {
        match (&self.edited.channels, &self.edited.target) {
            (Some(on), _) => on.clone(),
            (None, Some(_)) => self.named.channels.clone(),
            (None, None) => Vec::new(),
        }
    }

    /// The times shown `by` ticks later, as they were opened too, so the form differs no more
    /// than it did: the note's channel moved.
    fn shift(&mut self, by: i64, tb: Ratio) {
        if by == 0 {
            return;
        }
        for time in [
            &mut self.start,
            &mut self.end,
            &mut self.times.0,
            &mut self.times.1,
        ] {
            *time = shifted(time, by, tb);
        }
        self.moved += by;
        self.times.2 += by;
    }

    /// The form as it stands is what it differs from from now on: a new annotation's span and id
    /// once taken.
    fn opened(&mut self) {
        self.original = self.edited.clone();
        self.times = (self.start.clone(), self.end.clone(), self.moved);
    }

    /// Where `plot` has a new annotation, into the time fields; false where nowhere.
    fn take_span(&mut self, plot: &Plot, tb: Ratio) -> bool {
        let Some(span) = plot.span() else {
            return false;
        };
        self.start = time_of(span.start, tb);
        self.end = match span.is_empty() {
            true => String::new(),
            false => time_of(span.end, tb),
        };
        true
    }

    /// The form differs from the annotation it shows, or from a new one as it opened.
    fn differs(&self) -> bool {
        self.edited.changes_from(&self.original) != Default::default()
            || (&self.start, &self.end) != (&self.times.0, &self.times.1)
    }

    fn is_timed(&self) -> bool {
        self.edited.target.is_none()
    }

    /// The form as the file's fields, each time `tb`'s ticks earlier by the move it is shown
    /// with: the file holds a note unmoved.
    fn fields(&self, tb: Ratio) -> Fields {
        let mut fields = self.edited.clone();
        if self.is_timed() {
            let back = |t: &str| shifted(t, -self.moved, tb);
            fields.start = time_value(&back(&self.start), self.original.start.as_ref());
            fields.end = time_value(&back(&self.end), self.original.end.as_ref());
        } else {
            fields.start = None;
            fields.end = None;
        }
        fields
    }

    /// What the reader changed of the annotation the form opened on (`Fields::changes_from`). A time
    /// that stands as it did then is as the file has it, however a move words it.
    fn changes(&self, tb: Ratio) -> (Fields, Vec<String>) {
        let was = &self.original;
        let mut now = self.fields(tb);
        // An alias has no times, so one that gains or loses its reference gives them up or takes
        // those shown.
        if was.target.is_some() == now.target.is_some() && self.moved == self.times.2 {
            if self.start == self.times.0 {
                now.start = was.start.clone();
            }
            if self.end == self.times.1 {
                now.end = was.end.clone();
            }
        }
        now.changes_from(was)
    }

    /// An id from the label, else the label an alias takes, else the kind, unlike every other.
    fn suggest_id(&mut self, entries: &[Fields]) {
        let label = (self.edited.label.as_deref())
            .filter(|l| !l.is_empty())
            .or(self.named.label.as_deref())
            .or(self.edited.kind.as_deref())
            .unwrap_or_default();
        let base = label
            .split(|c: char| !c.is_alphanumeric())
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("-")
            .to_lowercase();
        let base: String = base.chars().take(40).collect();
        let base = base.trim_end_matches('-');
        let base = if base.is_empty() { "annotation" } else { base };
        let taken = |id: &str| entries.iter().any(|entry| entry.id.as_deref() == Some(id));
        self.edited.id = std::iter::once(base.to_owned())
            .chain((2..).map(|n| format!("{base}-{n}")))
            .find(|id| !taken(id));
    }

    fn show(
        &mut self,
        ui: &mut egui::Ui,
        palette: &Palette,
        channels: &[ChannelInfo],
        roles: &[String],
        entries: &[Fields],
        kinds: &[String],
    ) {
        let editable = !matches!(self.shows, Shows::Generated(_));
        let timed = editable && self.is_timed();
        let rows = Rows::new(
            ui,
            [
                "Label",
                "Start",
                "Channels",
                "Kind",
                "Reference",
                "Paint",
                "Text",
            ],
        );
        let ink = ui.visuals().weak_text_color();
        let name = |words: &str| egui::RichText::new(words).color(ink);
        // An empty field the file gives is empty; one left out is the named annotation's.
        fn hint<'a>(own: &Option<String>, named: &'a Option<String>) -> &'a str {
            let named = named.as_deref().filter(|_| own.as_deref() != Some(""));
            named.unwrap_or("")
        }
        rows.row(ui, name("Label"), |ui, label| {
            let hinted = hint(&self.edited.label, &self.named.label);
            if optional_text(ui, label, &mut self.edited.label, hinted, editable) && !self.id_typed
            {
                self.suggest_id(entries);
            }
        });
        rows.row(ui, name("Start"), |ui, label| {
            pair(ui, "End", |ui, end| {
                let (text, hint, label) = match end {
                    None => (&mut self.start, "ticks or time with units", label),
                    Some(end) => (&mut self.end, "none for a point", end),
                };
                let field = egui::TextEdit::singleline(text).hint_text(hint);
                wide(ui, timed, field).labelled_by(label.id);
            });
        });
        rows.row(ui, name("Channels"), |ui, _| {
            ui.add_enabled_ui(timed, |ui| self.channels(ui, palette, channels));
        });
        rows.row(ui, name("Kind"), |ui, label| {
            pair(ui, "ID", |ui, id| match id {
                None => {
                    let hinted = hint(&self.edited.kind, &self.named.kind);
                    ui.add_enabled_ui(editable, |ui| {
                        kind_field(ui, palette, label, &mut self.edited.kind, kinds, hinted);
                    });
                }
                Some(id) => {
                    let hint = "stable name";
                    self.id_typed |= optional_text(ui, id, &mut self.edited.id, hint, editable);
                }
            });
        });
        rows.row(ui, name("Reference"), |ui, label| {
            let hint = "generated ID or decoded citation";
            optional_text(ui, label, &mut self.edited.target, hint, editable);
        });
        rows.row(ui, name("Paint"), |ui, _| {
            pair(ui, "Measure", |ui, measure| {
                ui.add_enabled_ui(editable, |ui| match measure {
                    None => self.paint(ui, roles),
                    Some(_) => self.measure(ui, channels),
                });
            });
        });
        rows.row(ui, name("Text"), |ui, label| {
            let mut text = self.edited.text.clone().unwrap_or_default();
            let hint = hint(&self.edited.text, &self.named.text);
            let field = egui::TextEdit::multiline(&mut text)
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                .hint_text(hint);
            let field = ui.add_enabled(editable, field).labelled_by(label.id);
            if field.changed() {
                self.edited.text = (!text.is_empty()).then_some(text);
            }
        });
    }

    fn paint(&mut self, ui: &mut egui::Ui, roles: &[String]) {
        let menu = egui::ComboBox::from_id_salt("annotation paint")
            .width(ui.available_width())
            .truncate()
            .selected_text(self.edited.paint.as_deref().unwrap_or("None"))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.edited.paint, None, "None");
                for role in roles {
                    ui.selectable_value(&mut self.edited.paint, Some(role.clone()), role);
                }
            });
        named(ui, &menu.response, "Paint");
    }

    fn measure(&mut self, ui: &mut egui::Ui, channels: &[ChannelInfo]) {
        let title = self.edited.measure.as_ref().map_or_else(
            || "None".to_owned(),
            |m| format!("{} {}", m.channel, m.what).trim_start().to_owned(),
        );
        let menu = egui::ComboBox::from_id_salt("annotation measure")
            .width(ui.available_width())
            .truncate()
            .selected_text(title)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.edited.measure, None, "None");
                for c in channels.iter().filter(|c| c.kind == ChannelKind::Digital) {
                    for what in ["rate", "period", "duration"] {
                        let measure = MeasureField {
                            channel: c.name.clone(),
                            what: what.into(),
                        };
                        let words = format!("{} {what}", c.name);
                        ui.selectable_value(&mut self.edited.measure, Some(measure), words);
                    }
                }
            });
        named(ui, &menu.response, "Measure");
    }

    /// The Channels picker: the recording's channels filtered as the reader types, the ones the
    /// annotation is on ticked. It says "Every channel", the one, or how many; an alias's says
    /// its own channels, else those of the annotation it names.
    fn channels(&mut self, ui: &mut egui::Ui, palette: &Palette, channels: &[ChannelInfo]) {
        let names: Vec<&str> = channels.iter().map(|c| c.name.as_str()).collect();
        let on = self.ticked();
        let choices: Vec<Choice<'_>> = (names.iter())
            .map(|n| Choice::new(n).ticked(on.iter().any(|o| o == n)))
            .collect();
        let many = |n: usize| format!("{n} channels");
        let says = match on.as_slice() {
            [] => EVERY.to_owned(),
            [one] => one.clone(),
            _ => many(on.len()),
        };
        let width = ui.available_width();
        let id = ui.make_persistent_id("annotation channels");
        let (_, taken) = pick::pick(
            ui,
            palette,
            &Pick::new(id, says, "Channels", &choices)
                .width(width)
                .multi(true),
        );
        if let Some(k) = taken {
            let name = names[k];
            let mut chosen: Vec<&str> = on.iter().map(String::as_str).collect();
            match chosen.iter().position(|c| *c == name) {
                Some(at) => {
                    chosen.remove(at);
                }
                None => chosen.push(name),
            }
            // In the recording's order, as the web's picker keeps them.
            let kept: Vec<String> = (names.iter())
                .filter(|n| chosen.contains(n))
                .map(|n| n.to_string())
                .collect();
            self.edited.channels = (!kept.is_empty()).then_some(kept);
        }
    }
}

/// The Kind field: free text, with a popup under it of the kinds the sidecar names that match
/// what is typed, ranked as the browser's lists rank theirs; ↑ ↓ light one and Enter or a click
/// takes it.
fn kind_field(
    ui: &mut egui::Ui,
    palette: &Palette,
    label: &egui::Response,
    value: &mut Option<String>,
    kinds: &[String],
    hint: &str,
) {
    #[derive(Clone, Copy, Default)]
    struct Open {
        open: bool,
        lit: usize,
        below: Option<egui::Rect>,
    }
    let id = ui.make_persistent_id("annotation kind");
    let mut text = value.clone().unwrap_or_default();
    let field = egui::TextEdit::singleline(&mut text)
        .id(id.with("field"))
        .hint_text(hint);
    let field = wide(ui, true, field).labelled_by(label.id);
    let mut o: Open = ui.data(|d| d.get_temp(id).unwrap_or_default());
    let matches: Vec<usize> = (rank(&text, kinds).into_iter())
        .map(|(k, _)| k)
        .filter(|&k| kinds[k] != text)
        .collect();
    if field.gained_focus() || field.changed() {
        o.open = true;
        o.lit = 0;
    }
    let [down, up, enter, escape] = [
        egui::Key::ArrowDown,
        egui::Key::ArrowUp,
        egui::Key::Enter,
        egui::Key::Escape,
    ]
    .map(|key| VIEWS.pressed(ui.ctx(), keys::CHOICES, key));
    let mut taken = None;
    if o.open && !matches.is_empty() {
        if field.has_focus() && down {
            o.lit = (o.lit + 1) % matches.len();
        }
        if field.has_focus() && up {
            o.lit = (o.lit + matches.len() - 1) % matches.len();
        }
        if field.lost_focus() && enter {
            taken = matches.get(o.lit).copied();
            field.request_focus();
        }
        if escape {
            o.open = false;
        }
    }
    // Over the popup, a layer above the field's: the press there takes the focus off the field,
    // and the popup stays for the click.
    let pointer = ui.input(|i| i.pointer.interact_pos());
    let pointer_over = (o.below).zip(pointer).is_some_and(|(r, p)| r.contains(p));
    if !field.has_focus() && !pointer_over && taken.is_none() {
        o.open = false;
    }
    o.lit = o.lit.min(matches.len().saturating_sub(1));
    let shown = o.open && !matches.is_empty() && taken.is_none();
    o.below = None;
    if let Some(r) = egui::Popup::from_response(&field)
        .id(id.with("popup"))
        .open(shown)
        .width(field.rect.width())
        .show(|ui| {
            for (i, &k) in matches.iter().enumerate() {
                let fill = match i == o.lit {
                    true => palette.wash,
                    false => egui::Color32::TRANSPARENT,
                };
                let r = egui::Frame::new()
                    .fill(fill)
                    .corner_radius(4.0)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(egui::Button::new(&kinds[k]).frame(false))
                    })
                    .inner;
                if r.hovered() {
                    o.lit = i;
                }
                if r.clicked() {
                    taken = Some(k);
                }
            }
        })
    {
        o.below = Some(r.response.rect);
    }
    if let Some(k) = taken {
        text = kinds[k].clone();
        o.open = false;
    }
    ui.data_mut(|d| d.insert_temp(id, o));
    if text != value.as_deref().unwrap_or("") {
        *value = (!text.is_empty()).then_some(text);
    }
}

/// The form's fields of a generated annotation, which it shows read-only.
fn fields_of(a: &Annotation) -> Fields {
    Fields {
        id: Some(a.id.clone()),
        start: Some(Time::Ticks(a.start)),
        end: a.end.map(Time::Ticks),
        channels: (!a.channels.is_empty()).then(|| a.channels.clone()),
        label: a.label.clone(),
        kind: a.kind.clone(),
        text: a.text.clone(),
        paint: a.paint.clone(),
        measure: a.measure.as_ref().map(|m| MeasureField {
            channel: m.channel.clone(),
            what: match m.what {
                MeasureKind::Rate => "rate",
                MeasureKind::Period => "period",
                MeasureKind::Duration => "duration",
            }
            .into(),
        }),
        target: None,
    }
}

/// The form's acts, from the left: Add or Apply, Done, and the ⋯ menu. The form's is what it
/// `shows`, and whether that has times of its own.
fn acts(ui: &mut egui::Ui, shows: Option<(Shows, bool)>) -> Option<Act> {
    let (shows, timed) = shows.unzip();
    let editable = matches!(shows, Some(Shows::New | Shows::Own(_)));
    let mut act = None;
    let words = match shows {
        Some(Shows::Own(_)) => "Apply",
        _ => "Add",
    };
    if ui.add_enabled(editable, look::prime(words)).clicked() {
        act = Some(Act::Submit);
    }
    if ui.button("Done").clicked() {
        act = Some(Act::Done);
    }
    let menu = ui.menu_button("⋯", |ui| {
        let takes = editable && timed == Some(true);
        for (can, words, does) in [
            (takes, "Take the selection", Act::Take),
            (
                matches!(shows, Some(Shows::Generated(_))),
                "Name it",
                Act::Name,
            ),
            (matches!(shows, Some(Shows::Own(_))), "Delete…", Act::Delete),
        ] {
            if menu_item(ui, can, egui::Button::new(words)) {
                act = Some(does);
            }
        }
    });
    named(ui, &menu.response, "More for the annotation");
    act
}

/// The field of `value`, called by `label`, off where not `enabled`. Whether the reader changed it.
fn optional_text(
    ui: &mut egui::Ui,
    label: &egui::Response,
    value: &mut Option<String>,
    hint: &str,
    enabled: bool,
) -> bool {
    let mut text = value.clone().unwrap_or_default();
    let field = egui::TextEdit::singleline(&mut text).hint_text(hint);
    let changed = wide(ui, enabled, field).labelled_by(label.id).changed();
    if changed {
        *value = (!text.is_empty()).then_some(text);
    }
    changed
}

/// `field` across the room there is, as tall as a button.
fn wide(ui: &mut egui::Ui, enabled: bool, field: egui::TextEdit<'_>) -> egui::Response {
    let size = egui::vec2(ui.available_width(), look::TALL);
    let field = field.min_size(size).desired_width(size.x);
    ui.add_enabled(enabled, field)
}

/// Two fields side by side in a form's row, the second called `name`: `add` lays each out, the
/// second given its name's label.
fn pair(
    ui: &mut egui::Ui,
    name: &str,
    mut add: impl FnMut(&mut egui::Ui, Option<&egui::Response>),
) {
    /// The second name's column, as wide in every row.
    const NAME: f32 = 58.0;
    let gap = ui.spacing().item_spacing.x;
    let field = ((ui.available_width() - NAME - 2.0 * gap) / 2.0).floor();
    ui.horizontal(|ui| {
        look::cell(ui, field, |ui| add(ui, None));
        let name = egui::RichText::new(name).color(ui.visuals().weak_text_color());
        let name = look::cell(ui, NAME, |ui| ui.label(name));
        look::cell(ui, ui.available_width(), |ui| add(ui, Some(&name)));
    });
}

/// A time a form shows but can't change, to the recording's own tick, its no-break space a space, as
/// the web's form writes one.
fn read_only_time(tick: i64, tb: Ratio) -> String {
    format_interval(tick, tb, Ratio::ONE).replace('\u{a0}', " ")
}

fn time_text(time: Option<&Time>) -> String {
    match time {
        Some(Time::Ticks(tick)) => tick.to_string(),
        Some(Time::Text(text)) => text.clone(),
        None => String::new(),
    }
}

/// A form's time `by` ticks of `tb` later: ticks, or a time with its unit, as the page's `shifted`
/// writes it. One that reads as neither stays as it is.
fn shifted(text: &str, by: i64, tb: Ratio) -> String {
    if by == 0 || text.trim().is_empty() {
        return text.to_owned();
    }
    let t = text.trim();
    let tick = match t.parse::<i64>() {
        Ok(tick) => Some(tick),
        Err(_) => parse_time(t).and_then(|spec| to_ticks(&spec, tb)),
    };
    match tick {
        Some(tick) => match crate::carry::time_value(tick.saturating_add(by), tb) {
            Time::Ticks(tick) => tick.to_string(),
            Time::Text(text) => text,
        },
        None => text.to_owned(),
    }
}

fn time_value(text: &str, original: Option<&Time>) -> Option<Time> {
    if text == time_text(original) {
        return original.cloned();
    }
    let text = text.trim();
    (!text.is_empty()).then(|| match text.parse() {
        Ok(tick) => Time::Ticks(tick),
        Err(_) => Time::Text(text.to_owned()),
    })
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
pub(crate) mod tests {
    use super::*;
    use std::fs;
    use std::sync::{Condvar, Mutex};
    use std::thread::ThreadId;
    use std::time::{Duration, Instant};

    /// A document's mode with only where Save writes given.
    fn placed(placed: bool) -> Mode {
        Mode {
            placed,
            ..Mode::default()
        }
    }

    /// What waits, by the viewer's address and the gate's name ("preview", "catalog"), each with
    /// the thread that holds it: the frame's.
    static HELD: Mutex<Vec<(usize, &'static str, ThreadId)>> = Mutex::new(Vec::new());
    static TURN: Condvar = Condvar::new();

    /// Holds `viewer`'s previews on their workers until the guard drops; one reached on the
    /// calling thread, the frame's, panics.
    pub(crate) fn hold(viewer: &Viewer) -> Held {
        hold_at(viewer, "preview")
    }

    /// Holds `viewer`'s catalog reads the same way.
    pub(crate) fn hold_catalog(viewer: &Viewer) -> Held {
        hold_at(viewer, "catalog")
    }

    fn hold_at(viewer: &Viewer, what: &'static str) -> Held {
        let at = viewer as *const Viewer as usize;
        held().push((at, what, std::thread::current().id()));
        Held(at, what)
    }

    /// The held viewers, whatever a test that panicked holding them left.
    fn held() -> std::sync::MutexGuard<'static, Vec<(usize, &'static str, ThreadId)>> {
        HELD.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) struct Held(usize, &'static str);

    impl Drop for Held {
        fn drop(&mut self) {
            held().retain(|(at, what, _)| (*at, *what) != (self.0, self.1));
            TURN.notify_all();
        }
    }

    thread_local! {
        /// The thread draws a test's frame: nothing that waits or builds the list may run there.
        static ON_FRAME: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// `run` on the frame's thread, as a frame: `on_frame` says so while it runs.
    pub(crate) fn as_frame<T>(run: impl FnOnce() -> T) -> T {
        ON_FRAME.set(true);
        let out = run();
        ON_FRAME.set(false);
        out
    }

    pub(crate) fn on_frame() -> bool {
        ON_FRAME.get()
    }

    pub(crate) fn gate(viewer: &Viewer, what: &'static str) {
        let at = viewer as *const Viewer as usize;
        let me = std::thread::current().id();
        let mut guard = held();
        while let Some(&(_, _, frame)) = guard.iter().find(|(a, w, _)| (*a, *w) == (at, what)) {
            // Let go first: the hold's guard drops as the panic unwinds, and takes the lock.
            if frame == me {
                drop(guard);
                panic!("the frame's thread reached the held {what}");
            }
            guard = TURN.wait(guard).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// An alias of a generated annotation changed, previewed with no save, saved, and bundled
    /// into a copy: Save writes the file and opens nothing, and the next save checks against what
    /// it wrote.
    #[test]
    fn edit_a_generated_alias_save_and_bundle_a_copy() {
        let dir = tempfile::tempdir().unwrap();
        let capture = dir.path().join("capture.tickwave");
        let before = include_bytes!("../../../web/fixtures/identify-swd.tickwave");
        fs::write(&capture, before).unwrap();
        let ctx = egui::Context::default();
        let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
        let id = viewer.recording(|r| r.content_id()).unwrap();
        let path = sidecar::beside(&capture);
        let hand = format!(
            r#"format = "tickwave-annotations/1"
recording_id = "{id}"
include = ["events.jsonl"]

# Keep this note.
[[annotation]]
id = "on-page"
ref = "events/ready"
label = "Ready"
values = {{ evidence = "17" }}
"#
        );
        let generated = format!(
            "{{\"format\":\"tickwave-annotations/1\",\"source\":\"events\",\"recording_id\":\"{id}\"}}\n\
             {{\"id\":\"ready\",\"start\":377100000}}\n"
        );
        fs::write(&path, &hand).unwrap();
        fs::write(dir.path().join("events.jsonl"), &generated).unwrap();
        let sidecar = Some(Arc::new(Sidecar::load(path.clone()).unwrap().0));
        let mut document = Document::open(
            capture.clone(),
            Arc::clone(&viewer),
            sidecar,
            Vec::new(),
            Some("on-page".into()),
            placed(true),
        )
        .unwrap();
        assert_eq!(document.state(), "");
        let label = |viewer: &Viewer| {
            viewer.recording(|r| {
                let page = r.markers(i64::MIN..i64::MAX, None, 100);
                (page.entries.iter())
                    .find(|m| m.annotation.id == "on-page")
                    .and_then(|m| m.annotation.label.clone())
            })
        };
        let mut alias = document
            .draft
            .as_ref()
            .unwrap()
            .fields(document.header.timebase);
        alias.label = Some("Ready to read".into());
        document.apply(
            &ctx,
            Op::Replace {
                index: 0,
                fields: alias,
            },
        );
        assert!(matches!(
            finish(&mut document),
            Some(Landed::Shown { aliases: false })
        ));
        let updated = hand.replace("label = \"Ready\"", "label = \"Ready to read\"");
        assert_eq!(document.hand, updated);
        assert_eq!(document.state(), "Changes not saved");
        assert_eq!(
            label(&viewer).as_deref(),
            Some("Ready to read"),
            "previewed"
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), hand, "not saved yet");
        let dest = dir.path().join("share.tickwave");
        document.write(&ctx, dest.clone(), Output::RecordingCopy, false);
        assert!(finish(&mut document).is_none());
        assert_eq!(fs::read(&capture).unwrap(), before);
        let bundled = Viewer::open(&ctx, &dest).unwrap();
        bundled.recording(|r| {
            assert_eq!(r.content_id(), Some(id));
            let files = r.bundled_sidecar(MAX_BUNDLE).unwrap().unwrap().files;
            assert_eq!(files["capture.annotations.toml"], updated);
            assert_eq!(files["events.jsonl"], generated);
        });
        document.write(&ctx, path.clone(), Output::Sidecar, false);
        let Some(Landed::Saved { sidecar: saved, .. }) = finish(&mut document) else {
            panic!("saved");
        };
        assert_eq!(saved.hand, updated);
        assert_eq!(document.state(), "Saved capture.annotations.toml");
        assert_eq!(fs::read_to_string(&path).unwrap(), updated);
        assert_eq!(
            fs::read_to_string(dir.path().join("events.jsonl")).unwrap(),
            generated
        );
        // The next save checks against the file it wrote.
        let mut alias = document
            .draft
            .as_ref()
            .unwrap()
            .fields(document.header.timebase);
        alias.label = Some("Ready again".into());
        document.apply(
            &ctx,
            Op::Replace {
                index: 0,
                fields: alias,
            },
        );
        finish(&mut document);
        assert_eq!(document.state(), "Changes not saved");
        document.write(&ctx, path.clone(), Output::Sidecar, false);
        assert!(matches!(finish(&mut document), Some(Landed::Saved { .. })));
        assert!(fs::read_to_string(&path).unwrap().contains("Ready again"));
    }

    /// A copy of the capture opens as the view stands, whatever its sidecar said of that; the
    /// sidecar saved, or copied by itself, says what it did. A view as the sidecar has it leaves
    /// the copy's as it's written.
    #[test]
    fn a_copy_of_the_capture_opens_as_the_view_stands() {
        let dir = tempfile::tempdir().unwrap();
        let capture = dir.path().join("capture.tickwave");
        fs::write(
            &capture,
            include_bytes!("../../../web/fixtures/identify-swd.tickwave"),
        )
        .unwrap();
        let ctx = egui::Context::default();
        let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
        let id = viewer.recording(|r| r.content_id()).unwrap();
        let path = sidecar::beside(&capture);
        let hand = format!(
            "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\n[view]\n\
             channels = ['SWDIO']  # alone\nend = \"0.4 s\"\ncolour = \"#d9480f\"\n"
        );
        fs::write(&path, &hand).unwrap();
        let sidecar = Some(Arc::new(Sidecar::load(path.clone()).unwrap().0));
        let mut document = Document::open(
            capture,
            Arc::clone(&viewer),
            sidecar,
            Vec::new(),
            None,
            placed(true),
        )
        .unwrap();
        let axis = crate::carry::Axis::of(document.header.timebase, &document.header.sources);
        let length = document.header.length;
        let mut copied = |channels: &[&str], window: Option<Range<i64>>, name: &str| {
            document.opens = Opens {
                channels: channels.iter().map(|c| c.to_string()).collect(),
                window: window.map(|w| (w, axis)),
            };
            let dest = dir.path().join(name);
            document.write(&ctx, dest.clone(), Output::RecordingCopy, false);
            assert!(finish(&mut document).is_none());
            assert_eq!(document.problem, None);
            assert_eq!(document.hand, hand, "the sidecar stays");
            let copy = Viewer::open(&ctx, &dest).unwrap();
            copy.recording(|r| {
                let mut files = r.bundled_sidecar(MAX_BUNDLE).unwrap().unwrap().files;
                files.remove("capture.annotations.toml").unwrap()
            })
        };
        let table = |view: &str| hand[..hand.find("[view]").unwrap()].to_owned() + view;
        assert_eq!(
            copied(&["SWDIO"], Some(0..400_000_000), "same.tickwave"),
            hand
        );
        assert_eq!(
            copied(
                &["SWCLK", "SWDIO"],
                Some(377_000_000..378_000_000),
                "both.tickwave"
            ),
            table(
                "[view]\nstart = \"377.000000 ms\"\nend = \"378.000000 ms\"\ncolour = \"#d9480f\"\n"
            )
        );
        // In another order than the recording's, or the whole of it.
        assert_eq!(
            copied(&["SWDIO", "SWCLK"], Some(-5..length), "turned.tickwave"),
            table("[view]\nchannels = [\"SWDIO\", \"SWCLK\"]  # alone\ncolour = \"#d9480f\"\n")
        );
        document.write(&ctx, path.clone(), Output::Sidecar, false);
        finish(&mut document);
        assert_eq!(fs::read_to_string(&path).unwrap(), hand);
    }

    /// A sidecar the recording bundles, saved beside it, then changed and saved again: the
    /// second save checks the file against what the first wrote, read back. The bundle holds its
    /// includes in name order and the file names them in another, which the check must not take
    /// for a change on disk.
    #[test]
    fn a_bundled_sidecar_saved_beside_the_capture_saves_again() {
        let dir = tempfile::tempdir().unwrap();
        let plain = dir.path().join("plain.tickwave");
        fs::write(
            &plain,
            include_bytes!("../../../web/fixtures/identify-swd.tickwave"),
        )
        .unwrap();
        let ctx = egui::Context::default();
        let id = Viewer::open(&ctx, &plain)
            .unwrap()
            .recording(|r| r.content_id())
            .unwrap();
        let generator = |source: &str, at: i64| {
            format!(
                "{{\"format\":\"tickwave-annotations/1\",\"source\":\"{source}\",\"recording_id\":\"{id}\"}}\n\
                 {{\"id\":\"{source}1\",\"start\":{at}}}\n"
            )
        };
        let hand = format!(
            "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\
             include = [\"zz.jsonl\", \"aa.jsonl\"]\n"
        );
        let files = std::collections::BTreeMap::from([
            ("annotations.toml".to_owned(), hand),
            ("zz.jsonl".to_owned(), generator("zz", 377_100_000)),
            ("aa.jsonl".to_owned(), generator("aa", 377_200_000)),
        ]);
        let folder = dir.path().join("bundled");
        fs::create_dir(&folder).unwrap();
        let capture = folder.join("capture.tickwave");
        annotation_bundle::write(&plain.clone().into(), &capture, id, files, false).unwrap();
        let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
        let mut document = Document::open(
            capture.clone(),
            Arc::clone(&viewer),
            None,
            Vec::new(),
            None,
            placed(true),
        )
        .unwrap();
        let add = |document: &mut Document, name: &str| {
            let fields = Fields {
                id: Some(name.into()),
                start: Some(Time::Ticks(377_150_000)),
                ..Fields::default()
            };
            document.apply(&ctx, Op::Insert { index: 0, fields });
            finish(document);
            let path = document.baseline.path.clone();
            document.write(&ctx, path, Output::Sidecar, false);
            assert!(
                matches!(finish(document), Some(Landed::Saved { .. })),
                "{name}"
            );
        };
        add(&mut document, "first");
        add(&mut document, "second");
        let saved = fs::read_to_string(sidecar::beside(&capture)).unwrap();
        assert!(saved.contains("\"second\""), "{saved}");
    }

    /// A recording from a zip, deflated there, is edited through its bytes: Capture with
    /// sidecar… copies it, and Save checks it before replacing the sidecar beside the zip.
    #[test]
    fn a_zipped_recording_bundles_and_saves_through_its_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let zip = dir.path().join("shared.zip");
        fs::write(
            &zip,
            include_bytes!("../../../web/fixtures/zip/deflated.zip"),
        )
        .unwrap();
        let items = crate::source::unzip(&zip, &dir.path().join("spools")).unwrap();
        let source = items[0].source().unwrap();
        let crate::source::At::Text(text) = &items[1].at else {
            panic!("the zip's sidecar, read")
        };
        let path = dir.path().join("identify-swd.annotations.toml");
        fs::write(&path, text).unwrap();
        let sidecar = Some(Arc::new(Sidecar::load(path.clone()).unwrap().0));
        let ctx = egui::Context::default();
        let opener = {
            let source = source.clone();
            move || source.bytes()
        };
        let viewer = Viewer::open_bytes(&ctx, opener, Default::default(), None).unwrap();
        let viewer = Arc::new(viewer);
        let id = viewer.recording(|r| r.content_id()).unwrap();
        assert!(!source.path().exists(), "{:?}", source.path());
        let mut document = Document::open(
            source,
            Arc::clone(&viewer),
            sidecar,
            Vec::new(),
            None,
            placed(true),
        )
        .unwrap();
        let fields = Fields {
            id: Some("added".into()),
            start: Some(Time::Ticks(377_100_000)),
            ..Fields::default()
        };
        document.apply(&ctx, Op::Insert { index: 1, fields });
        finish(&mut document);
        let dest = dir.path().join("share.tickwave");
        document.write(&ctx, dest.clone(), Output::RecordingCopy, false);
        assert!(finish(&mut document).is_none());
        Viewer::open(&ctx, &dest).unwrap().recording(|r| {
            assert_eq!(r.content_id(), Some(id));
            let files = r.bundled_sidecar(MAX_BUNDLE).unwrap().unwrap().files;
            assert_eq!(files["identify-swd.annotations.toml"], document.hand);
        });
        document.write(&ctx, path.clone(), Output::Sidecar, false);
        let Some(Landed::Saved { .. }) = finish(&mut document) else {
            panic!("saved");
        };
        let saved = fs::read_to_string(&path).unwrap();
        assert!(saved.contains("id = \"from-a-zip\""), "{saved}");
        assert!(saved.contains("id = \"added\""), "{saved}");
    }

    /// A sidecar with no place of its own, as one read by its address or from a zip, is written
    /// new where the first Save is pointed, its includes beside it, and replaced there from then
    /// on; nothing is written where it seemed to stand.
    #[test]
    fn the_first_save_of_a_sidecar_with_no_place_writes_it_new_where_it_is_pointed() {
        let dir = tempfile::tempdir().unwrap();
        let capture = dir.path().join("capture.tickwave");
        fs::write(
            &capture,
            include_bytes!("../../../web/fixtures/identify-swd.tickwave"),
        )
        .unwrap();
        let ctx = egui::Context::default();
        let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
        let id = viewer.recording(|r| r.content_id()).unwrap();
        let hand = format!(
            "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\ninclude = [\"more.jsonl\"]\n"
        );
        let generated = format!(
            "{{\"format\":\"tickwave-annotations/1\",\"source\":\"more\",\"recording_id\":\"{id}\"}}\n"
        );
        // As a sidecar by its address reads: its name alone for a path.
        let sidecar = Arc::new(Sidecar {
            path: PathBuf::from("capture.annotations.toml"),
            hand: hand.clone(),
            files: vec![("more.jsonl".into(), generated.clone())],
        });
        let mut document = Document::open(
            capture,
            viewer,
            Some(sidecar),
            Vec::new(),
            None,
            placed(false),
        )
        .unwrap();
        assert_eq!(document.home, Home::File { placed: false });
        let fields = Fields {
            id: Some("added".into()),
            start: Some(Time::Ticks(377_100_000)),
            ..Fields::default()
        };
        document.apply(&ctx, Op::Insert { index: 0, fields });
        finish(&mut document);
        let chosen = dir.path().join("chosen").join("mine.annotations.toml");
        fs::create_dir(chosen.parent().unwrap()).unwrap();
        document.write(&ctx, chosen.clone(), Output::Sidecar, false);
        let Some(Landed::Saved { sidecar: saved, .. }) = finish(&mut document) else {
            panic!("saved");
        };
        assert_eq!(saved.path, chosen);
        assert_eq!(document.home, Home::File { placed: true });
        assert_eq!(fs::read_to_string(&chosen).unwrap(), document.hand);
        assert_eq!(
            fs::read_to_string(chosen.with_file_name("more.jsonl")).unwrap(),
            generated
        );
        assert!(!Path::new("capture.annotations.toml").exists());
        // From then on Save replaces it where it went.
        let mut fields = document
            .draft
            .as_ref()
            .unwrap()
            .fields(document.header.timebase);
        fields.label = Some("again".into());
        document.apply(&ctx, Op::Replace { index: 0, fields });
        finish(&mut document);
        assert!(document.notes_changed());
        document.write(&ctx, document.baseline.path.clone(), Output::Sidecar, false);
        assert!(matches!(finish(&mut document), Some(Landed::Saved { .. })));
        assert!(!document.notes_changed());
        assert!(
            fs::read_to_string(&chosen)
                .unwrap()
                .contains("label = \"again\"")
        );
    }

    /// A file the save dialog gave has been asked about there: the first Save of a sidecar with
    /// no place of its own writes over one, and so do the menu's sidecar and copy of the recording;
    /// but a copy can't take the place of the recording it copies.
    #[test]
    fn a_file_picked_in_the_save_dialog_is_written_over() {
        let dir = tempfile::tempdir().unwrap();
        let capture = dir.path().join("capture.tickwave");
        let recorded = include_bytes!("../../../web/fixtures/identify-swd.tickwave");
        fs::write(&capture, recorded).unwrap();
        let ctx = egui::Context::default();
        let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
        let id = viewer.recording(|r| r.content_id()).unwrap();
        // As a sidecar by its address reads: no place of its own on disk.
        let sidecar = Arc::new(Sidecar {
            path: PathBuf::from("capture.annotations.toml"),
            hand: format!("format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n"),
            files: Vec::new(),
        });
        let mut document = Document::open(
            capture.clone(),
            viewer,
            Some(sidecar),
            Vec::new(),
            None,
            placed(false),
        )
        .unwrap();
        let fields = Fields {
            id: Some("added".into()),
            start: Some(Time::Ticks(377_100_000)),
            ..Fields::default()
        };
        document.apply(&ctx, Op::Insert { index: 0, fields });
        finish(&mut document);
        // The dialog gives `path` for `output`.
        let picked = |document: &mut Document, path: &Path, output: Output| {
            let path = path.to_owned();
            let answer = Pending::spawn(&ctx, "picked", move || Some(path)).unwrap();
            document.dialog = Some((answer, output));
            let t = Instant::now();
            while document.dialog.is_some() {
                document.poll_dialog(&ctx);
                assert!(t.elapsed() < Duration::from_secs(20), "the dialog's answer");
                std::thread::sleep(Duration::from_millis(2));
            }
            settle(document)
        };
        let stale = "# another file\n";
        let chosen = dir.path().join("chosen.annotations.toml");
        fs::write(&chosen, stale).unwrap();
        let landed = picked(&mut document, &chosen, Output::Sidecar);
        assert!(
            matches!(landed, Some(Landed::Saved { .. })),
            "{:?}",
            document.problem
        );
        assert_eq!(fs::read_to_string(&chosen).unwrap(), document.hand);
        let copy = dir.path().join("copy.toml");
        fs::write(&copy, stale).unwrap();
        picked(&mut document, &copy, Output::SidecarCopy);
        assert_eq!(fs::read_to_string(&copy).unwrap(), document.hand);
        let bundled = dir.path().join("bundled.tickwave");
        fs::write(&bundled, stale).unwrap();
        picked(&mut document, &bundled, Output::RecordingCopy);
        let files = Viewer::open(&ctx, &bundled)
            .unwrap()
            .recording(|r| r.bundled_sidecar(MAX_BUNDLE).unwrap().unwrap().files);
        assert_eq!(files["chosen.annotations.toml"], document.hand);
        picked(&mut document, &capture, Output::RecordingCopy);
        let problem = document.problem.clone().unwrap_or_default();
        assert!(problem.contains("can't take the place"), "{problem}");
        assert_eq!(
            fs::read(&capture).unwrap(),
            recorded,
            "the recording as it was"
        );
    }

    /// A sidecar opened with problems is refused at a change and at Save, its problems a line
    /// each in the viewer's words, the decoders' change's on one line in the web's. The text and
    /// the file are left as they were.
    #[test]
    fn a_sidecar_with_problems_is_refused_at_a_change_and_at_save() {
        let dir = tempfile::tempdir().unwrap();
        let capture = dir.path().join("capture.tickwave");
        fs::write(
            &capture,
            include_bytes!("../../../web/fixtures/identify-swd.tickwave"),
        )
        .unwrap();
        let ctx = egui::Context::default();
        let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
        let id = viewer.recording(|r| r.content_id()).unwrap();
        let path = sidecar::beside(&capture);
        let hand = format!(
            r#"format = "tickwave-annotations/1"
recording_id = "{id}"

[[annotation]]
id = "nowhere"
start = 376800000
channels = ["NOPE"]

[[annotation]]
id = "backwards"
start = 376800000
end = 376700000
"#
        );
        fs::write(&path, &hand).unwrap();
        let sidecar = Some(Arc::new(Sidecar::load(path.clone()).unwrap().0));
        let mut document =
            Document::open(capture, viewer, sidecar, Vec::new(), None, placed(true)).unwrap();
        let words = "annotation 1: no channel \"NOPE\"\nannotation 2: ends before it starts";
        let fields = Fields {
            id: Some("fine".into()),
            start: Some(Time::Ticks(377_100_000)),
            ..Fields::default()
        };
        document.apply(&ctx, Op::Insert { index: 2, fields });
        settle(&mut document);
        let refused = format!("the annotations: {words}");
        assert_eq!(document.problem(), Some(refused.as_str()), "the edit");
        let swd = "[[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\n\
                   inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n";
        document.take_recipe(&ctx, Ok(swd.into()));
        settle(&mut document);
        let one_line = words.replace('\n', "; ");
        assert_eq!(
            document.unwritten(),
            Some(format!("The decoders' change can't go into the sidecar: {one_line}").as_str()),
            "the decoders'"
        );
        assert_eq!(document.hand, hand, "the text as it was");
        document.write(&ctx, path.clone(), Output::Sidecar, false);
        settle(&mut document);
        assert_eq!(document.problem(), Some(refused.as_str()), "the save");
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            hand,
            "the file as it was"
        );
    }

    /// A change clears what the last one said: a refusal's problem, an export's notice.
    #[test]
    fn a_change_clears_the_last_ones_problem_and_notice() {
        let dir = tempfile::tempdir().unwrap();
        let capture = dir.path().join("capture.tickwave");
        fs::write(
            &capture,
            include_bytes!("../../../web/fixtures/identify-swd.tickwave"),
        )
        .unwrap();
        let ctx = egui::Context::default();
        let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
        let mut document =
            Document::open(capture, viewer, None, Vec::new(), None, placed(true)).unwrap();
        let here = |channel: &str| Fields {
            id: Some("here".into()),
            start: Some(Time::Ticks(377_100_000)),
            channels: Some(vec![channel.into()]),
            ..Fields::default()
        };
        let fields = here("NOPE");
        document.apply(&ctx, Op::Insert { index: 0, fields });
        settle(&mut document);
        assert!(document.problem().is_some(), "refused");
        let fields = here("SWDIO");
        document.apply(&ctx, Op::Insert { index: 0, fields });
        settle(&mut document);
        assert_eq!(document.problem(), None, "the problem cleared");
        document.write(
            &ctx,
            dir.path().join("copy.toml"),
            Output::SidecarCopy,
            false,
        );
        settle(&mut document);
        assert!(document.notice.is_some(), "exported");
        document.apply(&ctx, Op::Remove { index: 0 });
        settle(&mut document);
        assert_eq!(document.notice, None, "the notice cleared");
    }

    /// The form offers a derived channel among the recording's, and a note on one is taken and
    /// saved.
    #[test]
    fn a_note_on_a_derived_channel_is_saved() {
        let dir = tempfile::tempdir().unwrap();
        let capture = dir.path().join("energy.tickwave");
        fs::write(
            &capture,
            include_bytes!("../../../web/fixtures/energy.tickwave"),
        )
        .unwrap();
        let ctx = egui::Context::default();
        let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
        let mut document =
            Document::open(capture, viewer, None, Vec::new(), None, placed(true)).unwrap();
        let fields = Fields {
            id: Some("peak".into()),
            start: Some(Time::Ticks(1000)),
            channels: Some(vec!["P".into()]),
            ..Fields::default()
        };
        document.apply(&ctx, Op::Insert { index: 0, fields });
        settle(&mut document);
        assert_eq!(document.problem(), None);
        let path = dir.path().join("energy.annotations.toml");
        document.write(&ctx, path.clone(), Output::Sidecar, false);
        settle(&mut document);
        assert_eq!(document.problem(), None);
        let saved = fs::read_to_string(&path).unwrap();
        assert!(saved.contains("channels = [\"P\"]"), "{saved}");
    }

    /// Save puts the notes in the recording's own file, its content as it was, and writes no file
    /// beside it, and has it open as the view stands. It saves there again, a generator's lines out of
    /// order in what the recording held; discarding goes back to what was saved last; and notes
    /// another program has put in the recording since are left there.
    #[test]
    fn save_puts_the_notes_in_the_recording() {
        let dir = tempfile::tempdir().unwrap();
        let capture = dir.path().join("capture.tickwave");
        let plain = dir.path().join("plain.tickwave");
        let recorded = include_bytes!("../../../web/fixtures/identify-swd.tickwave");
        fs::write(&plain, recorded).unwrap();
        let ctx = egui::Context::default();
        let id = Viewer::open(&ctx, &plain)
            .unwrap()
            .recording(|r| r.content_id())
            .unwrap();
        let hand = format!(
            "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\ninclude = [\"more.jsonl\"]\n"
        );
        let generated = format!(
            "{{\"format\":\"tickwave-annotations/1\",\"source\":\"more\",\"recording_id\":\"{id}\"}}\n\
             {{\"id\":\"late\",\"start\":377200000}}\n{{\"id\":\"early\",\"start\":377100000}}\n"
        );
        let files = |hand: &str| {
            let hand = ("capture.annotations.toml".to_owned(), hand.to_owned());
            std::collections::BTreeMap::from([hand, ("more.jsonl".to_owned(), generated.clone())])
        };
        annotation_bundle::write(&plain.into(), &capture, id, files(&hand), false).unwrap();
        let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
        let mut document = Document::open(
            capture.clone(),
            Arc::clone(&viewer),
            None,
            Vec::new(),
            None,
            placed(true),
        )
        .unwrap();
        let held = || {
            let viewer = Viewer::open(&ctx, &capture).unwrap();
            viewer.recording(|r| {
                assert_eq!(r.content_id(), Some(id));
                r.bundled_sidecar(MAX_BUNDLE).unwrap().unwrap().files
            })
        };
        let insert = |document: &mut Document, id: &str| {
            let fields = Fields {
                id: Some(id.into()),
                start: Some(Time::Ticks(377_100_000)),
                ..Fields::default()
            };
            document.apply(&ctx, Op::Insert { index: 0, fields });
            finish(document);
            assert_eq!(document.state(), IN_RECORDING);
        };
        for (note, shown) in [("first", "SWDIO"), ("second", "SWCLK")] {
            insert(&mut document, note);
            document.opens.channels = vec![shown.into()];
            document.save(&ctx, None);
            let landed = finish(&mut document);
            assert!(
                matches!(landed, Some(Landed::Saved { placed: false, .. })),
                "{:?}",
                document.problem
            );
            assert_eq!(document.state(), "Saved capture.tickwave");
            assert_eq!(held()["capture.annotations.toml"], document.hand);
            assert!(document.hand.contains(&format!("id = \"{note}\"")));
            assert!(
                document
                    .hand
                    .contains(&format!("[view]\nchannels = [\"{shown}\"]"))
            );
        }
        assert!(!sidecar::beside(&capture).exists());

        insert(&mut document, "third");
        document.discard(&ctx);
        finish(&mut document);
        let shown = viewer.recording(|r| {
            let page = r.markers(i64::MIN..i64::MAX, None, 100);
            let mut ids: Vec<_> = page
                .entries
                .iter()
                .map(|m| m.annotation.id.clone())
                .collect();
            ids.sort();
            ids
        });
        assert_eq!(shown, ["first", "more/early", "more/late", "second"]);

        insert(&mut document, "fourth");
        let other = fs::read(&capture).unwrap();
        let source = dir.path().join("other.tickwave");
        fs::write(&source, other).unwrap();
        annotation_bundle::write(&source.into(), &capture, id, files(&hand), true).unwrap();
        document.save(&ctx, None);
        assert!(settle(&mut document).is_none());
        let problem = document.problem.clone().unwrap_or_default();
        assert!(problem.contains("changed on disk"), "{problem}");
        assert_eq!(
            held()["capture.annotations.toml"],
            hand,
            "left as they were"
        );
        assert!(document.changed(), "still to save");
    }

    /// A program writes its own notes into a file the sidecar includes, and the first time a line that
    /// includes it into the sidecar.
    #[test]
    fn a_save_and_a_programs_notes_are_both_kept() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        let capture = at("capture.tickwave");
        let recorded = include_bytes!("../../../web/fixtures/identify-swd.tickwave");
        fs::write(&capture, recorded).unwrap();
        let ctx = egui::Context::default();
        let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
        let id = viewer.recording(|r| r.content_id()).unwrap();
        let head = format!("format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n");
        let with = format!("{head}include = [\"capture.agent.jsonl\"]\n");
        let agents = |notes: &[&str]| {
            let head = format!(
                "{{\"format\":\"tickwave-annotations/1\",\"source\":\"agent\",\"recording_id\":\"{id}\"}}\n"
            );
            let note = |id: &&str| format!("{{\"id\":\"{id}\",\"start\":377200000}}\n");
            let text = head + &notes.iter().map(note).collect::<String>();
            fs::write(at("capture.agent.jsonl"), &text).unwrap();
            text
        };
        let hand = at("capture.annotations.toml");
        let open = || {
            let sidecar = Sidecar::load(hand.clone()).unwrap().0;
            let (viewer, sidecar) = (Arc::clone(&viewer), Some(Arc::new(sidecar)));
            Document::open(
                capture.clone(),
                viewer,
                sidecar,
                Vec::new(),
                None,
                placed(true),
            )
            .unwrap()
        };
        let insert = |document: &mut Document, fields: Fields| {
            document.apply(&ctx, Op::Insert { index: 0, fields });
            finish(document);
        };
        let mine = |id: &str| Fields {
            id: Some(id.into()),
            start: Some(Time::Ticks(377_100_000)),
            ..Fields::default()
        };

        // The first of them changes the sidecar, and what it says to do then can be done.
        fs::write(&hand, &head).unwrap();
        let mut document = open();
        insert(&mut document, mine("early"));
        agents(&["one"]);
        fs::write(&hand, &with).unwrap();
        document.save(&ctx, None);
        settle(&mut document);
        let problem = document.problem.clone().unwrap_or_default();
        assert!(
            problem.contains("Save yours as a sidecar on its own"),
            "{problem}"
        );
        assert_eq!(fs::read_to_string(&hand).unwrap(), with);
        document.write(&ctx, at("mine.toml"), Output::SidecarCopy, false);
        finish(&mut document);
        assert!(
            fs::read_to_string(at("mine.toml"))
                .unwrap()
                .contains("early")
        );

        // Those after it don't, wherever the notes are saved.
        let mut document = open();
        insert(&mut document, mine("late"));
        let more = agents(&["one", "two"]);
        document.write(&ctx, at("copy.toml"), Output::SidecarCopy, false);
        finish(&mut document);
        assert_eq!(document.problem, None);
        document.save(&ctx, None);
        assert!(
            matches!(finish(&mut document), Some(Landed::Saved { .. })),
            "{:?}",
            document.problem
        );
        assert!(fs::read_to_string(&hand).unwrap().contains("late"));
        assert_eq!(fs::read_to_string(at("capture.agent.jsonl")).unwrap(), more);

        // What is saved checks with them as they are now.
        let alias = Fields {
            id: Some("it".into()),
            target: Some("agent/two".into()),
            ..Fields::default()
        };
        insert(&mut document, alias);
        assert_eq!(document.problem, None);
        let before = fs::read_to_string(&hand).unwrap();
        agents(&["one"]);
        document.save(&ctx, None);
        settle(&mut document);
        let problem = document.problem.clone().unwrap_or_default();
        assert!(problem.contains("agent/two"), "{problem}");
        assert_eq!(fs::read_to_string(&hand).unwrap(), before);
    }

    /// Notes kept in the recording would be hidden by a sidecar that a program has put beside it.
    #[test]
    fn notes_are_not_saved_in_a_recording_with_a_sidecar_beside_it_since() {
        let dir = tempfile::tempdir().unwrap();
        let capture = dir.path().join("capture.tickwave");
        let recorded = include_bytes!("../../../web/fixtures/identify-swd.tickwave");
        fs::write(&capture, recorded).unwrap();
        let ctx = egui::Context::default();
        let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
        let mut document = Document::open(
            capture.clone(),
            viewer,
            None,
            Vec::new(),
            None,
            placed(true),
        )
        .unwrap();
        let fields = Fields {
            id: Some("mine".into()),
            start: Some(Time::Ticks(377_100_000)),
            ..Fields::default()
        };
        document.apply(&ctx, Op::Insert { index: 0, fields });
        finish(&mut document);
        fs::write(sidecar::beside(&capture), "theirs").unwrap();
        document.save(&ctx, None);
        settle(&mut document);
        let problem = document.problem.clone().unwrap_or_default();
        assert!(
            problem.contains("a sidecar beside the recording"),
            "{problem}"
        );
        assert_eq!(fs::read(&capture).unwrap(), recorded);
        assert!(document.changed(), "still to save");
        let copy = dir.path().join("copy.tickwave");
        document.write(&ctx, copy, Output::RecordingCopy, false);
        finish(&mut document);
        assert_eq!(document.problem, None);
    }

    /// Discarding puts the baseline back in the document and in the viewer.
    #[test]
    fn discarding_puts_the_baseline_back_in_the_viewer() {
        let dir = tempfile::tempdir().unwrap();
        let capture = dir.path().join("capture.tickwave");
        fs::write(
            &capture,
            include_bytes!("../../../web/fixtures/identify-swd.tickwave"),
        )
        .unwrap();
        let ctx = egui::Context::default();
        let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
        let mut document = Document::open(
            capture.clone(),
            Arc::clone(&viewer),
            None,
            Vec::new(),
            None,
            placed(true),
        )
        .unwrap();
        assert_eq!(document.state(), "");
        let ids = |viewer: &Viewer| {
            viewer.recording(|r| {
                let page = r.markers(i64::MIN..i64::MAX, None, 100);
                (page.entries.iter())
                    .map(|m| m.annotation.id.clone())
                    .collect::<Vec<_>>()
            })
        };
        let baseline = ids(&viewer);
        let fields = Fields {
            id: Some("here".into()),
            start: Some(Time::Ticks(377_100_000)),
            ..Fields::default()
        };
        document.apply(&ctx, Op::Insert { index: 0, fields });
        finish(&mut document);
        assert!(ids(&viewer).contains(&"here".to_owned()));
        assert_eq!(document.state(), IN_RECORDING);
        assert!(document.changed() && document.notes_changed());
        document.discard(&ctx);
        assert!(matches!(
            finish(&mut document),
            Some(Landed::Discarded { .. })
        ));
        assert!(!document.changed() && !document.notes_changed());
        assert_eq!(document.notes(), 0);
        assert_eq!(ids(&viewer), baseline);
    }

    pub(crate) fn finish(document: &mut Document) -> Option<Landed> {
        let landed = settle(document);
        assert!(document.problem.is_none(), "{:?}", document.problem);
        landed
    }

    /// On a capture shaped, the document holds the notes for the recording Save writes, and says no
    /// save state. The form shows a note on one moved channel where it is drawn, and follows the
    /// move as it changes; one on every channel stays. Its times go back to the file unmoved.
    #[test]
    fn a_held_document_shows_its_notes_moved_and_keeps_them_unmoved() {
        let dir = tempfile::tempdir().unwrap();
        let capture = dir.path().join("capture.tickwave");
        fs::write(
            &capture,
            include_bytes!("../../../web/fixtures/identify-swd.tickwave"),
        )
        .unwrap();
        let ctx = egui::Context::default();
        let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
        let id = viewer.recording(|r| r.content_id()).unwrap();
        let hand = format!(
            "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\n\
             [[annotation]]\nid = \"clk\"\nstart = 2000\nend = 3000\nchannels = [\"SWCLK\"]\n\n\
             [[annotation]]\nid = \"all\"\nstart = 2000\nend = 3000\n"
        );
        let sidecar = Arc::new(Sidecar {
            path: sidecar::beside(&capture),
            hand,
            files: Vec::new(),
        });
        let mode = Mode {
            placed: true,
            held: true,
        };
        let mut document =
            Document::open(capture, viewer, Some(sidecar), Vec::new(), None, mode).unwrap();
        assert_eq!(document.state(), "", "no save state");
        assert_eq!(document.notes(), 2);
        let tb = document.header.timebase;
        document.shaped(vec![("SWCLK".into(), 500)]);
        document.pick_id("clk", false);
        let shown = |t: i64| match crate::carry::time_value(t, tb) {
            Time::Text(text) => text,
            Time::Ticks(t) => t.to_string(),
        };
        let times = |doc: &Document| {
            let (start, end) = doc.draft_times().unwrap();
            (start.to_owned(), end.to_owned())
        };
        assert_eq!(times(&document), (shown(2500), shown(3500)), "the form");
        document.shaped(vec![("SWCLK".into(), 800)]);
        assert_eq!(
            times(&document),
            (shown(2800), shown(3800)),
            "the form follows"
        );
        assert!(
            !document.draft.as_ref().unwrap().differs(),
            "no change of its own"
        );
        let fields = document.draft.as_ref().unwrap().fields(tb);
        let tick = |t: Option<Time>| match t {
            Some(Time::Ticks(t)) => Some(t),
            Some(Time::Text(text)) => parse_time(&text).and_then(|s| to_ticks(&s, tb)),
            None => None,
        };
        assert_eq!(
            (tick(fields.start), tick(fields.end)),
            (Some(2000), Some(3000)),
            "unmoved"
        );
        document.pick_id("all", false);
        assert_eq!(
            times(&document),
            ("2000".to_owned(), "3000".to_owned()),
            "every channel's"
        );
        // With only its label changed, its times stay as the file has them, though it moved with
        // the form on it.
        document.pick_id("clk", false);
        document.shaped(vec![("SWCLK".into(), 900)]);
        let apply = |document: &mut Document, change: &dyn Fn(&mut Draft)| {
            change(document.draft.as_mut().unwrap());
            let op = document.submit().unwrap();
            document.apply(&ctx, op);
            finish(document);
            document.hand.clone()
        };
        let text = apply(&mut document, &|d| d.edited.label = Some("Clock".into()));
        assert!(
            text.contains("start = 2000\nend = 3000\nchannels = [\"SWCLK\"]\nlabel = \"Clock\"\n"),
            "{text}"
        );
        // On both channels it has no move, as the form gives it once they're ticked: it stays
        // where it was drawn.
        let text = apply(&mut document, &|d| {
            d.edited.channels = Some(vec!["SWCLK".into(), "SWDIO".into()]);
            d.moved = 0;
        });
        let (start, end) = (shown(2900), shown(3900));
        assert!(
            text.contains(&format!(
                "start = \"{start}\"\nend = \"{end}\"\nchannels = [\"SWCLK\", \"SWDIO\"]\n"
            )),
            "{text}"
        );
    }

    /// A reference typed into the form of an annotation with times takes them out, and one taken
    /// out of an alias's leaves it the times the form showed. An alias on channels of its own is
    /// shown moved with those, not with the annotation's it names.
    #[test]
    fn a_reference_given_or_taken_out_changes_the_times_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let capture = dir.path().join("capture.tickwave");
        let bytes = include_bytes!("../../../web/fixtures/identify-swd.tickwave");
        fs::write(&capture, bytes).unwrap();
        let ctx = egui::Context::default();
        let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
        let id = viewer.recording(|r| r.content_id()).unwrap();
        let head = format!(
            "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\
             include = [\"capture.gen.jsonl\"]\n"
        );
        let own = "\n[[annotation]]\nid = \"own\"\nstart = 2000\nend = 3000\n";
        let alias =
            "\n[[annotation]]\nid = \"alias\"\nref = \"gen/read\"\nchannels = [\"SWDIO\"]\n";
        let generated = format!(
            "{{\"format\":\"tickwave-annotations/1\",\"source\":\"gen\",\"recording_id\":\"{id}\"}}\n\
             {{\"id\":\"read\",\"start\":5000,\"end\":6000,\"channels\":[\"SWCLK\"]}}\n"
        );
        fs::write(sidecar::beside(&capture), [&head, own, alias].concat()).unwrap();
        fs::write(dir.path().join("capture.gen.jsonl"), generated).unwrap();
        let sidecar = Some(Sidecar::load(sidecar::beside(&capture)).unwrap().0);
        let mut document = Document::open(
            capture,
            viewer,
            sidecar.map(Arc::new),
            Vec::new(),
            None,
            placed(true),
        )
        .unwrap();
        let refer = |document: &mut Document, id: &str, to: Option<&str>| {
            document.pick_id(id, false);
            document.draft.as_mut().unwrap().edited.target = to.map(str::to_owned);
            let op = document.submit().unwrap();
            document.apply(&ctx, op);
            finish(document);
        };
        refer(&mut document, "own", Some("gen/read"));
        let named = "\n[[annotation]]\nid = \"own\"\nref = \"gen/read\"\n";
        assert_eq!(document.hand, [&head, named, alias].concat());
        document.shaped(vec![("SWCLK".into(), 100), ("SWDIO".into(), 500)]);
        document.pick_id("alias", false);
        assert_eq!(document.draft_times(), Some(("5.500 µs", "6.500 µs")));
        document.shaped(Vec::new());
        refer(&mut document, "alias", None);
        let timed = "\n[[annotation]]\nid = \"alias\"\nstart = \"5.000 µs\"\nend = \"6.000 µs\"\n\
                     channels = [\"SWDIO\"]\n";
        assert_eq!(document.hand, [&head, named, timed].concat());
    }

    fn settle(document: &mut Document) -> Option<Landed> {
        let ctx = egui::Context::default();
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let landed = document.poll(&ctx);
            if document.pending.is_none() {
                return landed;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
