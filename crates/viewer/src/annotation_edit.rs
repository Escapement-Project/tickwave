//! The annotation editor beside the plot, and the sidecar document it edits. The capture keeps the
//! document while the editor is closed. Each change applied shows in the plot at once: the
//! document checks it and the viewer reads the new text (`Viewer::annotate`) on a worker, which
//! builds the list under the form too. Save writes the file and the capture stays as it is.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui;
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_desktop::rfd::AsyncFileDialog;
use escapement_tickwave_desktop::{Pending, Role, Stopped, text};
use escapement_tickwave_egui::panel::menu_item;
use escapement_tickwave_egui::panel::pick::{self, Choice, Pick};
use escapement_tickwave_egui::view::readouts::{finest_step, format_interval};
use escapement_tickwave_egui::view::time::{parse_time, to_ticks};
use escapement_tickwave_egui::view::{ChannelInfo, ChannelKind, Error};
use escapement_tickwave_egui::{Palette, Viewer};
use escapement_tickwave_format::annotations::{
    self, Analysis, Annotation, Checked, Included, MeasureKind, Pending as Decoded, Time, View,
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
use crate::lines::live;
use crate::look;
use crate::navigation::Destination;
use crate::sidecar::Sidecar;
use crate::source::{Source, filename};

/// The editor's width: the form's fields never change it, so the plot beside it doesn't move.
pub const EDITOR_WIDTH: f32 = 400.0;

/// What New annotation says where there is no span to take: the web's words.
pub const NO_SPAN: &str =
    "Select a span first, by dragging along the time axis, or place cursor A with a click.";

/// What Take the selection says where there is none to take: the web's words.
const NOTHING_TO_TAKE: &str = "There's no selection or cursor A to take: drag along the time axis, or click to place cursor A.";

/// What the editor asks where another annotation is picked while the form has changes.
pub const ASK: &str = "The form has changes that aren't applied.";

/// The editor's head on a capture shaped, in place of the sidecar's path: the page's words.
pub const HELD: &str = "Save puts the notes in the recording it writes.";

/// Why Save, or another way to save the notes, does nothing.
pub const NOTHING_TO_SAVE: &str = "There's nothing to save";
const FORM_FIRST: &str = "The form in Edit has changes: press its Add or Apply first";
const UNDER_WAY: &str = "The notes' last change is still under way";

/// The Channels picker's words for an annotation on every channel.
const EVERY: &str = "Every channel";

/// The fewest of the list's rows it shows, however little room the panel leaves it: each row two
/// lines, its words, then its times and where it comes from.
const LIST_ROWS: f32 = 3.0;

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

/// Where a new annotation can lie, as the plot has it when New annotation or Take the selection
/// is pressed.
pub struct Plot {
    pub selection: Option<Range<i64>>,
    /// Cursors A and B.
    pub cursors: [Option<i64>; 2],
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
    /// The annotation of this id.
    Pick(String),
    Note(NewNote),
}

/// An annotation for the plot to show, as a click on its label shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Show {
    pub id: String,
    pub at: Destination,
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
    /// Another annotation picked while the form differs from the one it shows: the ask waits.
    asking: Option<Picked>,
    /// The annotation the ask's Apply goes on to once the change lands.
    then: Option<Picked>,
    /// An annotation for the plot to show, which the capture takes.
    show: Option<Show>,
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
        selected_id: Option<String>,
        mode: Mode,
    ) -> Self {
        match Pending::spawn(ctx, "load annotations", move || {
            Document::open(capture, viewer, sidecar, channels, selected_id, mode)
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
                        Some(First::Pick(id)) => doc.pick_id(&id),
                        Some(First::Note(note)) => doc.note(note),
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

    /// A note clicked in the lane: the form takes it, asking first where it has changes.
    pub fn pick_id(&mut self, id: &str) {
        match self {
            Self::Ready(doc) => doc.pick_id(id),
            Self::Loading { first, .. } => *first = Some(First::Pick(id.to_owned())),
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

    /// The capture's shape changed: each moved channel's move, by its name. The form and the list
    /// show the notes where they are now drawn.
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

    /// An annotation the list asked the plot to show.
    pub fn take_show(&mut self) -> Option<Show> {
        match self {
            Self::Ready(doc) => doc.show.take(),
            _ => None,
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

    /// The editor's panel: its head and its save state, then the document's controls, form and
    /// list.
    pub fn show(&mut self, ui: &mut egui::Ui, plot: &Plot, palette: &Palette) {
        ui.label(text(Role::Title, "Edit annotations"));
        match self {
            Self::Idle | Self::Loading { .. } => {
                ui.label("Reading the sidecar…");
            }
            Self::Failed(error) => {
                ui.colored_label(ui.visuals().error_fg_color, error.as_str());
            }
            Self::Ready(doc) => doc.show(ui, plot, palette),
        }
    }
}

impl Document {
    fn open(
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
        };
        if let Some(id) = selected_id {
            doc.pick_id(&id);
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
        if self.pending.is_some() || self.dialog.is_some() {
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

    /// The list's rows as they read: their words, their times and where they come from, each
    /// no-break space a space.
    #[cfg(test)]
    pub fn rows(&self) -> Vec<[String; 3]> {
        let plain = |s: &str| s.replace('\u{a0}', " ");
        (self.list.rows.iter())
            .map(|r| {
                let when = self.list.when(r, self.moved(&r.channels));
                [plain(&r.what), plain(&when), plain(&r.from)]
            })
            .collect()
    }

    /// Whether the ask about the form's changes waits on the reader.
    #[cfg(test)]
    pub fn asking(&self) -> bool {
        self.asking.is_some()
    }

    /// No change is under way.
    #[cfg(test)]
    pub fn idle(&self) -> bool {
        self.pending.is_none()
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

    fn show(&mut self, ui: &mut egui::Ui, plot: &Plot, palette: &Palette) {
        // The file's name, which a long path would push out of the panel.
        match &self.home {
            _ if self.held => {
                ui.add(egui::Label::new(HELD).truncate());
            }
            home => {
                let path = match home {
                    Home::File { .. } => self.baseline.path.clone(),
                    Home::Recording { at, .. } => at.clone().unwrap_or_else(|| self.capture.path()),
                };
                ui.add(egui::Label::new(filename(&path)).truncate())
                    .on_hover_text(path.display().to_string());
            }
        }
        let state = ui.add(egui::Label::new(self.state()).truncate());
        live(ui, state.id);
        // Under the head the body scrolls: in a short window the form runs past the panel's foot.
        let room = ui.available_height();
        egui::ScrollArea::vertical()
            .id_salt("editor body")
            .auto_shrink([false, false])
            .show(ui, |ui| self.body(ui, plot, palette, room));
        self.ask(ui.ctx());
    }

    /// The editor under its head: the controls, the form, what the last change said, and the list,
    /// which takes the rest of the panel's `room`.
    fn body(&mut self, ui: &mut egui::Ui, plot: &Plot, palette: &Palette, room: f32) {
        let top = ui.cursor().top();
        let dirty = self.draft.as_ref().is_some_and(Draft::differs);
        let idle = self.pending.is_none() && self.dialog.is_none();
        ui.add_enabled_ui(idle, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!dirty, egui::Button::new("New annotation"))
                    .clicked()
                {
                    self.new_draft(None, plot);
                }
                // A capture's notes go into the recording Save writes: none are saved to go back to.
                if self.held {
                    return;
                }
                if ui
                    .add_enabled(self.changed(), egui::Button::new("Discard changes…"))
                    .clicked()
                {
                    self.confirm_discard = true;
                }
            });
            if self.confirm_discard {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Discard changes to this sidecar?");
                    if ui.button("Discard changes").clicked() {
                        self.discard(ui.ctx());
                    }
                    if ui.button("Keep editing").clicked() {
                        self.confirm_discard = false;
                    }
                });
            }
            ui.separator();
            self.form(ui, plot, palette);
        });
        self.said(ui);
        ui.separator();
        let left = room - (ui.cursor().top() - top) - ui.spacing().item_spacing.y;
        ui.add_enabled_ui(idle, |ui| self.list(ui, palette, left));
    }

    /// What a change is doing, or why the last failed, in a slot two lines tall whatever it
    /// holds, so the list under it stays put; a longer problem scrolls.
    fn said(&self, ui: &mut egui::Ui) {
        let height = 2.0 * ui.text_style_height(&egui::TextStyle::Body);
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), height),
            egui::Sense::hover(),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            if self.pending.is_some() {
                ui.label("Working…");
            } else if let Some(problem) = &self.problem {
                egui::ScrollArea::vertical()
                    .id_salt("annotation error")
                    .max_height(height)
                    .show(ui, |ui| {
                        ui.colored_label(ui.visuals().error_fg_color, problem)
                    });
            } else if let Some(notice) = &self.notice {
                ui.add(egui::Label::new(notice).truncate())
                    .on_hover_text(notice);
            }
        });
    }

    /// Every annotation in sidecar order, the one in the form marked; ↑ ↓ move a hand-written one.
    /// As tall as `left`, or `LIST_ROWS` rows where that is less.
    fn list(&mut self, ui: &mut egui::Ui, palette: &Palette, left: f32) {
        let line = ui.text_style_height(&egui::TextStyle::Body);
        let pad = ui.spacing().button_padding;
        let row = (2.0 * line + 4.0).max(ui.spacing().interact_size.y);
        let height = left.max(LIST_ROWS * row);
        let arrow = egui::WidgetText::from("↑")
            .into_galley(
                ui,
                Some(egui::TextWrapMode::Extend),
                f32::INFINITY,
                egui::TextStyle::Button,
            )
            .size()
            .x
            + 2.0 * pad.x;
        let shows = self.draft.as_ref().map(|d| d.shows);
        let hand = self.entries.len();
        let mut picked = None;
        let mut moved = None;
        // Its edge is drawn in its height.
        let inside = height - 2.0;
        let scroll = egui::ScrollArea::vertical()
            .id_salt("annotation list")
            .max_height(inside)
            .min_scrolled_height(inside)
            .auto_shrink([false, false]);
        look::list(ui, |ui| {
            scroll.show_rows(ui, row, self.list.rows.len(), |ui, rows| {
                for k in rows {
                    let r = &self.list.rows[k];
                    ui.horizontal(|ui| {
                        let arrows = match r.of {
                            Of::Hand(_) => 2.0 * (arrow + ui.spacing().item_spacing.x),
                            Of::Generated(_) => 0.0,
                        };
                        let width = (ui.available_width() - arrows).max(0.0);
                        let current = match (r.of, shows) {
                            (Of::Hand(i), Some(Shows::Own(j))) => i == j,
                            (Of::Generated(i), Some(Shows::Generated(j))) => i == j,
                            _ => false,
                        };
                        let when = self.list.when(r, self.moved(&r.channels));
                        if row_button(ui, palette, r, &when, width, row, current).clicked() {
                            picked = Some(k);
                        }
                        if let Of::Hand(i) = r.of {
                            for (glyph, to, words) in [
                                ("↑", i.checked_sub(1), "Move up"),
                                ("↓", Some(i + 1), "Move down"),
                            ] {
                                let to = to.filter(|&to| to < hand);
                                let b = ui.add_enabled(to.is_some(), egui::Button::new(glyph));
                                let label = format!("{words}: {}", r.id);
                                b.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::Role::Button,
                                        to.is_some(),
                                        &label,
                                    )
                                });
                                if b.clicked()
                                    && let Some(to) = to
                                {
                                    moved = Some((i, to));
                                }
                            }
                        }
                    });
                }
            })
        });
        if let Some(k) = picked {
            let r = &self.list.rows[k];
            self.pick(Picked {
                id: r.id.clone(),
                generated: matches!(r.of, Of::Generated(_)),
                show: true,
            });
        }
        if let Some((from, to)) = moved {
            self.apply(ui.ctx(), Op::Move { from, to });
        }
    }

    /// Takes the annotation `picked` into the form, asking first where the form has changes. The
    /// one the form shows keeps its changes, and the plot shows it where it was picked from the
    /// list.
    fn pick(&mut self, picked: Picked) {
        let Some(k) = self.list.find(&picked) else {
            return;
        };
        if let Some(d) = &self.draft
            && d.shows == self.list.rows[k].of.shows()
        {
            if picked.show {
                self.show = self.shown(k);
            }
            return;
        }
        if self.draft.as_ref().is_some_and(Draft::differs) {
            self.asking = Some(picked);
            return;
        }
        self.take(picked);
    }

    /// Where the plot shows row `k`'s annotation: a note on one channel moved, where it is drawn.
    fn shown(&self, k: usize) -> Option<Show> {
        let r = &self.list.rows[k];
        let d = self.moved(&r.channels);
        (r.show.clone()).map(|show| match show.at {
            Destination::Marker(span) if d != 0 => Show {
                at: Destination::Marker(span.start.saturating_add(d)..span.end.saturating_add(d)),
                ..show
            },
            _ => show,
        })
    }

    /// A note clicked in the lane: its row in the list, hand-written or generated.
    fn pick_id(&mut self, id: &str) {
        let Some(k) = self.list.rows.iter().position(|r| r.id == id) else {
            return;
        };
        let generated = matches!(self.list.rows[k].of, Of::Generated(_));
        self.pick(Picked {
            id: id.to_owned(),
            generated,
            show: false,
        });
    }

    /// The form on the annotation `picked`, its changes dropped; the plot shows it where it was
    /// picked from the list.
    fn take(&mut self, picked: Picked) {
        let Some(k) = self.list.find(&picked) else {
            return;
        };
        self.confirm_remove = false;
        self.problem = None;
        self.draft = Some(self.draft_of(self.list.rows[k].of));
        if picked.show {
            self.show = self.shown(k);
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

    /// Another annotation picked while the form has changes. Apply applies them and goes on
    /// to it once they land; Discard drops them; Keep editing stays.
    fn ask(&mut self, ctx: &egui::Context) {
        if self.asking.is_none() {
            return;
        }
        let mut answer = None;
        let modal = egui::Modal::new(egui::Id::unique("annotation form changes")).show(ctx, |ui| {
            ui.label(ASK);
            ui.horizontal(|ui| {
                for (words, a) in [
                    ("Apply", Answer::Apply),
                    ("Discard", Answer::Discard),
                    ("Keep editing", Answer::Keep),
                ] {
                    if ui.button(words).clicked() {
                        answer = Some(a);
                    }
                }
            });
        });
        if modal.should_close() && answer.is_none() {
            answer = Some(Answer::Keep);
        }
        let Some(answer) = answer else { return };
        let Some(picked) = self.asking.take() else {
            return;
        };
        match answer {
            Answer::Apply => {
                if let Some(op) = self.submit() {
                    self.then = Some(picked);
                    self.apply(ctx, op);
                }
            }
            Answer::Discard => self.take(picked),
            Answer::Keep => {}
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

    /// The form: its title, Add or Apply and the ⋯ menu, then its fields, which keep their
    /// places whatever it shows. With nothing in it, every field is off.
    fn form(&mut self, ui: &mut egui::Ui, plot: &Plot, palette: &Palette) {
        let title = match &self.draft {
            None => "No annotation chosen".to_owned(),
            Some(d) => match (d.shows, &d.edited.target) {
                (Shows::New, Some(target)) => format!("A name for {target}"),
                (Shows::New, None) => "New annotation".to_owned(),
                _ => d.original.id.clone().unwrap_or_default(),
            },
        };
        ui.add(egui::Label::new(egui::RichText::new(title).strong()).truncate());
        let shows = self.draft.as_ref().map(|d| d.shows);
        let mut submit = false;
        let mut take = false;
        let mut name = false;
        ui.horizontal(|ui| {
            let words = match shows {
                Some(Shows::Own(_)) => "Apply",
                _ => "Add",
            };
            let editable = matches!(shows, Some(Shows::New | Shows::Own(_)));
            submit = ui.add_enabled(editable, egui::Button::new(words)).clicked();
            let takes = self
                .draft
                .as_ref()
                .is_some_and(|d| editable && d.is_timed());
            ui.menu_button("⋯", |ui| {
                let mut item = |can, says: &str| menu_item(ui, can, egui::Button::new(says));
                take = item(takes, "Take the selection");
                name = item(matches!(shows, Some(Shows::Generated(_))), "Name it");
                if item(matches!(shows, Some(Shows::Own(_))), "Delete…") {
                    self.confirm_remove = true;
                }
            })
            .response
            .on_hover_text("More for the annotation");
        });
        if take && let Some(draft) = &mut self.draft {
            self.problem =
                (!draft.take_span(plot, self.header.timebase)).then(|| NOTHING_TO_TAKE.into());
        }
        if name && let Some(Shows::Generated(k)) = shows {
            let id = self.list.generated[k].id.clone();
            self.new_draft(Some(id), plot);
        }
        let mut op = None;
        if submit {
            op = self.submit();
        }
        if let Some(Shows::Own(index)) = shows.filter(|_| self.confirm_remove) {
            ui.horizontal_wrapped(|ui| {
                ui.label("Delete this annotation?");
                if ui.button("Delete annotation").clicked() {
                    op = Some(Op::Remove { index });
                }
                if ui.button("Keep annotation").clicked() {
                    self.confirm_remove = false;
                }
            });
        }
        if let Some(op) = op {
            self.apply(ui.ctx(), op);
        }
        let ticked = self.draft.as_ref().map(Draft::ticked);
        match &mut self.draft {
            Some(draft) => draft.show(
                ui,
                palette,
                &self.channels,
                &self.roles,
                &self.entries,
                &self.list.kinds,
            ),
            None => {
                ui.add_enabled_ui(false, |ui| {
                    Draft::new(Shows::New, Fields::default(), None, self.header.timebase, 0).show(
                        ui,
                        palette,
                        &self.channels,
                        &self.roles,
                        &self.entries,
                        &[],
                    )
                });
            }
        }
        // Its channels ticked otherwise, the times still say where the note is to be drawn.
        let now = (self.draft.as_ref())
            .filter(|d| Some(d.ticked()) != ticked)
            .map(|d| self.moved(&d.ticked()));
        if let (Some(now), Some(draft)) = (now, &mut self.draft) {
            draft.moved = now;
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
                _ => {
                    // The decoders' tables take the place of the file's, and one the viewer left
                    // out isn't among them: it would be gone, and the file then check.
                    if decoders {
                        let included = baseline.included();
                        let (_, problems) = annotations::analyses(&hand, &included, &header);
                        if !problems.is_empty() {
                            return Err(problems.join("; "));
                        }
                    }
                    edit::edit(&hand, &op).map_err(message)?
                }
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
            let list = List::build(&entries, checked.annotations, &checked.pending, &header);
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
                if let Some(picked) = then {
                    self.take(picked);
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
                if let Some(picked) = then {
                    self.take(picked);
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

/// The ask's three answers.
#[derive(Clone, Copy)]
enum Answer {
    Apply,
    Discard,
    Keep,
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

/// One annotation in the list, in the web's words (`renderList`): "id · kind · label", its times,
/// and "names X" for an alias or "from src, named Y" for a generated one.
struct Row {
    id: String,
    what: String,
    /// Its times, as `List::when` words them: a span's the first time they are read, the rest's
    /// as the list is built.
    when: OnceCell<String>,
    /// The span its times are, where it resolves to one.
    span: Option<(i64, Option<i64>)>,
    /// The channels it is on, as it resolves: none for every channel.
    channels: Vec<String>,
    from: String,
    of: Of,
    show: Option<Show>,
}

/// The list under the form: every annotation in sidecar order, the hand-written file's then each
/// generator's, and the kinds they name. Built on a worker with each change.
#[derive(Default)]
struct List {
    rows: Vec<Row>,
    /// The timebase its spans' times are worded in, and the finest source's tick, their last digit;
    /// none for a list with no rows.
    tick: Option<(Ratio, Ratio)>,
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
        Self::build(entries, resolved.annotations, &resolved.pending, header)
    }

    /// `entries` the hand-written file's annotations, `annotations` and `decoded` the sidecar
    /// resolved: each hand-written row has its times where it resolves.
    fn build(
        entries: &[Fields],
        annotations: Vec<Annotation>,
        decoded: &[(usize, Decoded)],
        header: &Header,
    ) -> Self {
        #[cfg(test)]
        assert!(!tests::on_frame(), "the list built on the frame's thread");
        let tb = header.timebase;
        let (own, generated): (Vec<Annotation>, Vec<Annotation>) =
            annotations.into_iter().partition(|a| a.source.is_none());
        let resolved = |id: &str| own.iter().find(|a| a.id == id);
        let cited = |id: &str| decoded.iter().find(|(_, a)| a.id == id).map(|(_, a)| a);
        let mut kinds = Vec::new();
        let mut seen = HashSet::new();
        let mut kind = |k: Option<&str>| {
            if let Some(k) = k.filter(|k| !k.is_empty())
                && seen.insert(k.to_owned())
            {
                kinds.push(k.to_owned());
            }
        };
        // Each generated annotation an alias names, by its full id: the first alias that does.
        let mut named: HashMap<&str, &str> = HashMap::new();
        for f in entries {
            if let (Some(target), Some(id)) = (f.target.as_deref(), f.id.as_deref()) {
                named.entry(target).or_insert(id);
            }
        }
        let mut rows = Vec::with_capacity(entries.len() + generated.len());
        let mut own_at = 0;
        for (i, f) in entries.iter().enumerate() {
            let id = f.id.clone().unwrap_or_default();
            // In file order, as `own` is: most rows find theirs next.
            let a = match own.get(own_at).filter(|a| a.id == id) {
                Some(a) => {
                    own_at += 1;
                    Some(a)
                }
                None => resolved(&id),
            };
            let (when, span, show) = match (a, cited(&id)) {
                (Some(a), _) => (
                    OnceCell::new(),
                    Some((a.start, a.end)),
                    Some(Destination::Marker(a.start..a.end.unwrap_or(a.start))),
                ),
                (None, Some(alias)) => (
                    OnceCell::from(String::new()),
                    None,
                    Some(Destination::Citation(alias.citation.clone())),
                ),
                (None, None) => {
                    let start = time_text(f.start.as_ref());
                    let when = match &f.end {
                        Some(end) => format!("{start} to {}", time_text(Some(end))),
                        None => start,
                    };
                    (OnceCell::from(when), None, None)
                }
            };
            let k = a.map_or(f.kind.as_deref(), |a| a.kind.as_deref());
            let label = a.map_or(f.label.as_deref(), |a| a.label.as_deref());
            kind(k);
            rows.push(Row {
                what: what_words(&id, k, label),
                when,
                span,
                channels: a.map(|a| a.channels.clone()).unwrap_or_default(),
                from: f
                    .target
                    .as_ref()
                    .map(|t| format!("names {t}"))
                    .unwrap_or_default(),
                of: Of::Hand(i),
                show: show.map(|at| Show { id: id.clone(), at }),
                id,
            });
        }
        for (k, a) in generated.iter().enumerate() {
            kind(a.kind.as_deref());
            let named = named.get(a.id.as_str());
            let source = a.source.as_deref().unwrap_or_default();
            rows.push(Row {
                id: a.id.clone(),
                what: what_words(&a.id, a.kind.as_deref(), a.label.as_deref()),
                when: OnceCell::new(),
                span: Some((a.start, a.end)),
                channels: a.channels.clone(),
                from: match named {
                    Some(named) => format!("from {source}, named {named}"),
                    None => format!("from {source}"),
                },
                of: Of::Generated(k),
                show: Some(Show {
                    id: a.id.clone(),
                    at: Destination::Marker(a.start..a.end.unwrap_or(a.start)),
                }),
            });
        }
        Self {
            rows,
            tick: Some((tb, finest_step(tb, &header.sources))),
            generated,
            kinds,
        }
    }

    /// Row `r`'s times as the list words them: a span's worked out the first time a frame draws the
    /// row, so a change on a long list words only the rows shown. A span `moved` ticks later, as
    /// its note is drawn on a channel moved, is worded each time.
    fn when<'r>(&self, r: &'r Row, moved: i64) -> std::borrow::Cow<'r, str> {
        match (r.span, self.tick) {
            (Some((start, end)), Some(tick)) if moved != 0 => {
                let later = |t: i64| t.saturating_add(moved);
                std::borrow::Cow::Owned(span_words(later(start), end.map(later), tick))
            }
            _ => std::borrow::Cow::Borrowed(r.when.get_or_init(|| match (r.span, self.tick) {
                (Some((start, end)), Some(tick)) => span_words(start, end, tick),
                _ => String::new(),
            })),
        }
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

/// "id · kind · label", each where it says anything.
fn what_words(id: &str, kind: Option<&str>, label: Option<&str>) -> String {
    [Some(id), kind, label]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

/// A span's times, "a to b", or a point's, at timebase `tb` to one tick of the finest source's,
/// `step`.
fn span_words(start: i64, end: Option<i64>, (tb, step): (Ratio, Ratio)) -> String {
    let time = |t| format_interval(t, tb, step);
    match end {
        Some(end) => format!("{} to {}", time(start), time(end)),
        None => time(start),
    }
}

/// A row of the list: its words on the first line, its times and where it comes from under them
/// in the second ink, each cut to the row's width. Lit while its annotation is in the form.
fn row_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    r: &Row,
    when: &str,
    width: f32,
    height: f32,
    current: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
    let said: Vec<&str> = [r.what.as_str(), when, r.from.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect();
    let label = said.join(", ");
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, current, &label));
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact_selectable(&response, current);
        if current || response.hovered() || response.has_focus() {
            ui.painter()
                .rect_filled(rect, visuals.corner_radius, visuals.weak_bg_fill);
        }
        let pad = ui.spacing().button_padding;
        let inner = (width - 2.0 * pad.x).max(0.0);
        let line = |text: &str, colour| {
            egui::WidgetText::from(egui::RichText::new(text).color(colour)).into_galley(
                ui,
                Some(egui::TextWrapMode::Truncate),
                inner,
                egui::TextStyle::Body,
            )
        };
        let top = line(&r.what, visuals.text_color());
        let second = match (when.is_empty(), r.from.is_empty()) {
            (false, false) => format!("{when} · {}", r.from),
            _ => format!("{when}{}", r.from),
        };
        // The second ink is for the page's ground, not the lit row's.
        let second_ink = match current {
            true => visuals.text_color(),
            false => palette.ink_2,
        };
        let under = line(&second, second_ink);
        let at = rect.min + egui::vec2(pad.x, 2.0);
        let below = at + egui::vec2(0.0, top.size().y);
        ui.painter().galley(at, top, visuals.text_color());
        ui.painter().galley(below, under, second_ink);
    }
    response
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

    /// The plot's selection, else the span between the cursors, or a point at cursor A, into the
    /// time fields; false with none.
    fn take_span(&mut self, plot: &Plot, tb: Ratio) -> bool {
        let span = match (&plot.selection, plot.cursors) {
            (Some(span), _) => span.clone(),
            (None, [Some(a), b]) => a.min(b.unwrap_or(a))..a.max(b.unwrap_or(a)),
            (None, [None, _]) => return false,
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
        egui::Grid::new("annotation fields")
            .num_columns(2)
            .show(ui, |ui| {
                // An empty field the file gives is empty; one left out is the named annotation's.
                fn hint<'a>(own: &Option<String>, named: &'a Option<String>) -> &'a str {
                    let named = named.as_deref().filter(|_| own.as_deref() != Some(""));
                    named.unwrap_or("")
                }
                let hinted = hint(&self.edited.label, &self.named.label);
                if optional_text(ui, "Label", &mut self.edited.label, hinted, editable)
                    && !self.id_typed
                {
                    self.suggest_id(entries);
                }
                self.id_typed |=
                    optional_text(ui, "ID", &mut self.edited.id, "stable name", editable);
                optional_text(
                    ui,
                    "Reference",
                    &mut self.edited.target,
                    "generated ID or decoded citation",
                    editable,
                );
                ui.label("Start");
                ui.add_enabled(
                    timed,
                    egui::TextEdit::singleline(&mut self.start)
                        .hint_text("ticks or time with units"),
                );
                ui.end_row();
                ui.label("End");
                ui.add_enabled(
                    timed,
                    egui::TextEdit::singleline(&mut self.end).hint_text("leave blank for a point"),
                );
                ui.end_row();
                ui.label("Channels");
                ui.add_enabled_ui(timed, |ui| self.channels(ui, palette, channels));
                ui.end_row();
                ui.label("Kind");
                ui.add_enabled_ui(editable, |ui| {
                    let hinted = hint(&self.edited.kind, &self.named.kind);
                    kind_field(ui, palette, &mut self.edited.kind, kinds, hinted)
                });
                ui.end_row();
                // Paint and Measure share a row, so the list under the form keeps more of the
                // panel.
                ui.label("Paint");
                ui.horizontal(|ui| {
                    if !editable {
                        ui.disable();
                    }
                    egui::ComboBox::from_id_salt("annotation paint")
                        .selected_text(self.edited.paint.as_deref().unwrap_or("None"))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.edited.paint, None, "None");
                            for role in roles {
                                ui.selectable_value(
                                    &mut self.edited.paint,
                                    Some(role.clone()),
                                    role,
                                );
                            }
                        });
                    ui.label("Measure");
                    let title = self.edited.measure.as_ref().map_or_else(
                        || "None".to_owned(),
                        |m| format!("{} {}", m.channel, m.what).trim_start().to_owned(),
                    );
                    egui::ComboBox::from_id_salt("annotation measure")
                        .selected_text(title)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.edited.measure, None, "None");
                            for c in channels.iter().filter(|c| c.kind == ChannelKind::Digital) {
                                for what in ["rate", "period", "duration"] {
                                    let measure = MeasureField {
                                        channel: c.name.clone(),
                                        what: what.into(),
                                    };
                                    ui.selectable_value(
                                        &mut self.edited.measure,
                                        Some(measure),
                                        format!("{} {what}", c.name),
                                    );
                                }
                            }
                        });
                });
                ui.end_row();
                ui.label("Text");
                ui.add_enabled_ui(editable, |ui| {
                    let mut text = self.edited.text.clone().unwrap_or_default();
                    let hint = hint(&self.edited.text, &self.named.text);
                    if ui
                        .add(
                            egui::TextEdit::multiline(&mut text)
                                .desired_rows(2)
                                .hint_text(hint),
                        )
                        .changed()
                    {
                        self.edited.text = (!text.is_empty()).then_some(text);
                    }
                });
                ui.end_row();
            });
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
        // As wide as the widest it can say, so what follows it holds its place.
        let widest = std::iter::once(EVERY.to_owned())
            .chain(names.iter().map(|n| n.to_string()))
            .chain([many(names.len())])
            .map(|w| {
                egui::WidgetText::from(w)
                    .into_galley(
                        ui,
                        Some(egui::TextWrapMode::Extend),
                        f32::INFINITY,
                        egui::TextStyle::Button,
                    )
                    .size()
                    .x
            })
            .fold(0.0, f32::max);
        let width = widest + 2.0 * ui.spacing().button_padding.x;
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
    let field = ui.add(
        egui::TextEdit::singleline(&mut text)
            .id(id.with("field"))
            .hint_text(hint),
    );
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

/// A grid row: `label`, then its field, off where not `enabled`. Whether the reader changed it.
fn optional_text(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut Option<String>,
    hint: &str,
    enabled: bool,
) -> bool {
    ui.label(label);
    let mut text = value.clone().unwrap_or_default();
    let changed = ui
        .add_enabled(
            enabled,
            egui::TextEdit::singleline(&mut text).hint_text(hint),
        )
        .changed();
    if changed {
        *value = (!text.is_empty()).then_some(text);
    }
    ui.end_row();
    changed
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

    /// A merged recording ticks finer than its sources: the list's times read to the finest
    /// source's tick, 1 ns of a recording at 12 GHz.
    #[test]
    fn the_lists_times_read_to_the_finest_sources_tick() {
        let file = include_bytes!("../../../web/fixtures/identify-swd.tickwave");
        let footer = escapement_tickwave_format::decode::Footer::parse_file(file);
        let mut header = footer.unwrap().header;
        header.timebase = Ratio::integer(12_000_000_000).unwrap();
        let hand = format!(
            "format = \"tickwave-annotations/1\"\nrecording_id = \"{}\"\n\n\
             [[annotation]]\nid = \"one\"\nstart = 120007\nend = 360011\n",
            header.content_id
        );
        let one = Fields {
            id: Some("one".into()),
            start: Some(Time::Ticks(120_007)),
            end: Some(Time::Ticks(360_011)),
            ..Fields::default()
        };
        let list = List::read(&[one], &hand, &[], &header);
        // 10.00058 and 30.00092 µs, on ticks of 1/12 ns.
        let when = |moved| list.when(&list.rows[0], moved).replace('\u{a0}', " ");
        assert_eq!(when(0), "10.001 µs to 30.001 µs");
        assert_eq!(when(12_000), "11.001 µs to 31.001 µs");
    }

    pub(crate) fn finish(document: &mut Document) -> Option<Landed> {
        let landed = settle(document);
        assert!(document.problem.is_none(), "{:?}", document.problem);
        landed
    }

    /// What lands of the change under way, a refused one too.
    /// On a capture shaped, the editor holds the notes for the recording Save writes: it says so
    /// in place of a path and says no save state. A note on one moved channel shows where it is
    /// drawn, in the list and in the form, and follows the move as it changes; one on every
    /// channel stays. The form's times go back to the file unmoved.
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
        let when = |doc: &Document| {
            doc.rows()
                .into_iter()
                .map(|r| r[1].clone())
                .collect::<Vec<_>>()
        };
        let words =
            |a: i64, b: i64| span_words(a, Some(b), (tb, Ratio::ONE)).replace('\u{a0}', " ");
        assert_eq!(when(&document), [words(2000, 3000), words(2000, 3000)]);
        document.shaped(vec![("SWCLK".into(), 500)]);
        assert_eq!(
            when(&document),
            [words(2500, 3500), words(2000, 3000)],
            "the list"
        );
        document.pick_id("clk");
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
        document.pick_id("all");
        assert_eq!(
            times(&document),
            ("2000".to_owned(), "3000".to_owned()),
            "every channel's"
        );
        // With only its label changed, its times stay as the file has them, though it moved with
        // the form on it.
        document.pick_id("clk");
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
            document.pick_id(id);
            document.draft.as_mut().unwrap().edited.target = to.map(str::to_owned);
            let op = document.submit().unwrap();
            document.apply(&ctx, op);
            finish(document);
        };
        refer(&mut document, "own", Some("gen/read"));
        let named = "\n[[annotation]]\nid = \"own\"\nref = \"gen/read\"\n";
        assert_eq!(document.hand, [&head, named, alias].concat());
        document.shaped(vec![("SWCLK".into(), 100), ("SWDIO".into(), 500)]);
        document.pick_id("alias");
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
