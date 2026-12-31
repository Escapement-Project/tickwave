//! The sidecar document that holds a capture's notes and its decoders, as the reader changes them.
//! Each change shows in the plot at once: the document checks it and the viewer reads the new text
//! (`Viewer::annotate`) on a worker. Save writes the file and the capture stays as it is.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui;
use escapement_tickwave_decode::recipe::{Recipe, Registry};
use escapement_tickwave_desktop::{Pending, Stopped};
use escapement_tickwave_egui::view::Error;
use escapement_tickwave_egui::{Expected, NoteMoves, Palette, Viewer};
use escapement_tickwave_format::annotations::{
    self, Analysis, Annotation, Checked, Included, Overlay, Persistence, Role, View,
    persistence::SpanOf,
};
use escapement_tickwave_format::edit::{self, Fields, Op};
use escapement_tickwave_format::header::Header;
use escapement_tickwave_format::record::MAX_BUNDLE;
use escapement_tickwave_import::sidecar;
use escapement_tickwave_words::{Marked, of, tr, tr_mark};

use crate::annotation_bundle;
use crate::carry::{self, Opens};
use crate::convert::Progress;
use crate::folders::filename;
use crate::question;
use crate::sidecar::{Agents, Sidecar, declares};
use crate::source::Source;
use crate::undo::Said;

mod brought;
mod decoded;
mod list;
mod note;
mod saving;
mod sharing;
mod undoing;

pub use decoded::Too;
use decoded::{Decoded, Held, Waits};
use list::List;
pub use note::{GoesBy, goes_by, id_from, role_name};
pub use saving::{Elsewhere, Makes};
use saving::{Has, Home, Output};
use sharing::Shared;
pub use sharing::Sharing;
pub use undoing::Made;

/// Why the notes of a capture shaped go into no file of their own: the page's words.
pub const HELD: Marked = tr_mark!("Save puts the notes in the recording it writes.");

/// Why Save, or another way to save the notes, does nothing.
pub const NOTHING_TO_SAVE: Marked = tr_mark!("There's nothing to save");
const UNDER_WAY: Marked = tr_mark!("The notes' last change is still under way");
pub const GONE: Marked = tr_mark!("The note is no longer in the file");
const LAID_OVER: Marked = tr_mark!("A persistence view lies over it, in the sidecar.");

/// The sidecar document, from the first time the reader writes a note or changes the decoders.
#[derive(Default)]
pub enum Editing {
    #[default]
    Idle,
    /// Reading the sidecar; what changes meanwhile, and the press of each, is taken in once it is read.
    Loading {
        pending: Pending<Result<Document, String>>,
        changes: Vec<(u64, Change)>,
    },
    Ready(Box<Document>),
    Failed(String),
}

/// A change the reader makes elsewhere that the sidecar keeps.
pub enum Change {
    /// The decoders, by their `[[decode]]` tables' TOML, or why they can't be written.
    Decoders(Result<String, String>),
    /// The errors they expect.
    Expected(Vec<Expected>),
    /// Which analog channels share a row, and that in words.
    Rows(Sharing, Said),
    /// Save, how the view stands with it.
    Save(Opens),
}

impl Change {
    /// Last among `waiting`, in place of one of its kind that the same `press` made; but for `Rows`,
    /// which each go on from the last.
    fn wait(self, press: u64, waiting: &mut Vec<(u64, Self)>) {
        let alike = |a: &Self| {
            !matches!(a, Self::Rows(..))
                && std::mem::discriminant(a) == std::mem::discriminant(&self)
        };
        waiting.retain(|(of, w)| *of != press || !alike(w));
        waiting.push((press, self));
    }
}

/// How the document opens, beside the sidecar it reads.
#[derive(Clone, Debug, Default)]
pub struct Mode {
    /// A sidecar of its own is on disk where it says (`Home::File`).
    pub placed: bool,
    /// The capture is shaped (`Document::held`).
    pub held: bool,
    pub makes: Option<Makes>,
}

/// What the capture takes in when a change to the document lands.
pub enum Landed {
    /// The viewer reads the document's text, or the baseline's again; `aliases` where the
    /// decoded items' aliases changed with it, which a decode binds only as it starts.
    Shown {
        aliases: bool,
        made: Option<Made>,
    },
    /// A text that the document had back in the viewer, as `Shown`, with the decoders its `[[decode]]`
    /// tables give, which the decode takes too, and the errors it expects: a turn of Undo's, or a
    /// Discard, which is a change of its own.
    Back {
        aliases: bool,
        tables: Vec<Analysis>,
        expected: Vec<Expected>,
        made: Option<Made>,
    },
    Saved(Box<SavedNotes>),
}

/// The sidecar saved, which the capture reads from now on.
pub struct SavedNotes {
    /// None where it is a recording that was saved with no notes in it.
    pub sidecar: Option<Arc<Sidecar>>,
    /// It is a file of its own, not in the recording.
    pub placed: bool,
    /// What it says the recording opens on.
    pub view: Option<View>,
    pub tables: Vec<Analysis>,
    pub laid: Vec<Persistence>,
    /// The text as it was and as it was saved, where how the recording opens went into it.
    pub rewritten: Option<[String; 2]>,
}

pub struct Document {
    capture: Source,
    viewer: Arc<Viewer>,
    /// The capture's header, read once: what a change's check and the list resolve the sidecar
    /// against.
    header: Arc<Header>,
    /// The sidecar as last saved, or as the capture read it: what discarding puts back.
    baseline: Arc<Sidecar>,
    /// The baseline with the notes of `agents` that the reader has taken out of its includes, or put
    /// back.
    standing: Arc<Sidecar>,
    agents: Agents,
    /// What is written elsewhere than Save writes has the notes of agents too.
    agents_too: bool,
    /// What was decoded, which goes along in a recording written.
    decoded: Decoded,
    /// What is written once that is.
    waits: Option<Waits>,
    /// How far the stretch is that is being written as a recording of its own.
    cutting: Option<Arc<Progress>>,
    home: Home,
    /// The recording is in no file, until it's saved.
    makes: Option<Makes>,
    /// The capture is shaped: its notes go into the recording Save writes, so the document saves no
    /// file of its own, and each note is drawn moved with its one channel, while the file holds it
    /// unmoved.
    held: bool,
    /// Where the capture's shape has the notes, while it's shaped.
    moves: NoteMoves,
    /// How the view stands, for a copy of the capture to open so.
    opens: Opens,
    hand: String,
    entries: Arc<Vec<Fields>>,
    /// The baseline's.
    saved_entries: Arc<Vec<Fields>>,
    list: List,
    shared: Shared,
    /// What the last change that isn't a note's said went wrong, until the next change.
    problem: Option<String>,
    /// How the last change to a note went, until `take_wrote`.
    wrote: Option<Result<(), String>>,
    /// How the last turn of Undo's went, until `take_turned`.
    turned: Option<Result<(), String>>,
    /// The press that a change comes of.
    press: u64,
    /// What the last save said, until the next change, and of how the recording opens, where that is
    /// new.
    done: Option<String>,
    opens_so: Option<String>,
    /// Why the last `Change` didn't go into the sidecar, until the next change.
    unwritten: Option<String>,
    /// Where a copy went.
    notice: Option<String>,
    pending: Option<(Pending<Result<Outcome, String>>, After)>,
    /// Those that came while another change was under way, each with its press, taken once it lands.
    queued: Vec<(u64, Change)>,
    /// A save dialog that is open, and what to write where it says.
    dialog: Option<(Pending<Option<PathBuf>>, Output)>,
    confirm_discard: bool,
}

enum Outcome {
    /// None where the edit left the text as it was: nothing for the viewer to read again.
    Applied(Option<Applied>),
    Back {
        applied: Applied,
        tables: Vec<Analysis>,
        expected: Vec<Expected>,
    },
    Saved(Box<Saved>),
    Copied(PathBuf),
    /// A stretch saved, and what to say of it.
    Trimmed(String),
}

/// The sidecar as saved, where it is kept from now on, and what it says of how the recording opens,
/// `said` in words where that is new.
struct Saved {
    sidecar: Sidecar,
    home: Home,
    said: Option<String>,
    view: Option<View>,
    tables: Vec<Analysis>,
    laid: Vec<Persistence>,
}

struct Applied {
    hand: String,
    entries: Arc<Vec<Fields>>,
    list: List,
    overlays: Vec<Overlay>,
    aliases: bool,
    /// `Document::agents` and `standing`, where they are others now.
    agents: Option<(Agents, Arc<Sidecar>)>,
    made: Option<Made>,
}

/// Whose change it is, which has what went wrong with it.
#[derive(Clone, Copy, PartialEq)]
enum After {
    Note,
    Decoders,
    Expected,
    Rows,
    /// The notes', in another order.
    Order,
    /// Undo's, or Redo's.
    Turn,
    Other,
}

impl Outcome {
    fn saved(sidecar: Sidecar, home: Home, said: Option<String>, header: &Header) -> Self {
        let view = annotations::view(&sidecar.hand, header).ok().flatten();
        let (tables, _) = annotations::analyses(&sidecar.hand, &sidecar.included(), header);
        let (laid, _) = annotations::persistences(&sidecar.hand, &sidecar.included(), header);
        Self::Saved(Box::new(Saved {
            sidecar,
            home,
            said,
            view,
            tables,
            laid,
        }))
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
        mode: Mode,
    ) -> Self {
        match Pending::spawn(ctx, "load annotations", move || {
            Document::open(capture, viewer, sidecar, mode)
        }) {
            Ok(pending) => Self::Loading {
                pending,
                changes: vec![],
            },
            Err(error) => Self::Failed(error.to_string()),
        }
    }

    /// Takes in the document once read, and a change once it lands. Its decoders are `registry`'s.
    pub fn poll(&mut self, ctx: &egui::Context, registry: &Arc<Registry>) -> Option<Landed> {
        if let Self::Loading { pending, .. } = self {
            let read = pending.poll()?;
            let Self::Loading { changes, .. } = std::mem::take(self) else {
                unreachable!("loading")
            };
            *self = match read {
                Ok(Ok(mut doc)) => {
                    doc.decoded.registry = Arc::clone(registry);
                    for (press, change) in changes {
                        doc.take(ctx, press, change);
                    }
                    Self::Ready(Box::new(doc))
                }
                Ok(Err(error)) => Self::Failed(error),
                Err(Stopped) => Self::Failed(tr!("The annotation reader stopped.").into()),
            };
        }
        match self {
            Self::Ready(doc) => {
                doc.decoded.registry = Arc::clone(registry);
                doc.poll(ctx)
            }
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

    /// `change`, which came of `press`, into the document: once it is read, where it isn't yet. The
    /// capture reads the sidecar first where nothing has.
    pub fn take(&mut self, ctx: &egui::Context, press: u64, change: Change) {
        match self {
            Self::Ready(doc) => doc.take(ctx, press, change),
            Self::Loading { changes, .. } => change.wait(press, changes),
            Self::Idle | Self::Failed(_) => {}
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
}

impl Document {
    pub fn open(
        capture: impl Into<Source>,
        viewer: Arc<Viewer>,
        sidecar: Option<Arc<Sidecar>>,
        mode: Mode,
    ) -> Result<Self, String> {
        let Mode {
            placed,
            held,
            makes,
        } = mode;
        let capture = capture.into();
        let bytes = capture.bytes().map_err(message)?;
        let footer = annotation_bundle::footer(&*bytes).map_err(message)?;
        let (baseline, home) = match sidecar {
            Some(sidecar) => (sidecar, Home::File { placed }),
            None => {
                let (sidecar, has) = in_recording(&capture, &viewer)?;
                let at = capture.file().map(Path::to_owned);
                (Arc::new(sidecar), Home::Recording { at, has })
            }
        };
        let held_in = Held::read(&footer, &baseline);
        let header = Arc::new(footer.header);
        let hand = baseline.hand.clone();
        let entries = Arc::new(edit::fields(&hand).map_err(message)?);
        let included = baseline.included();
        let list = List::read(&entries, &hand, &included, &header);
        let shared = Shared::of(&hand, &header);
        Ok(Self {
            capture,
            viewer,
            header,
            standing: Arc::clone(&baseline),
            baseline,
            agents: Agents::default(),
            agents_too: true,
            decoded: Decoded::new(held_in),
            waits: None,
            cutting: None,
            home,
            makes,
            held,
            moves: NoteMoves::default(),
            opens: Opens::default(),
            hand,
            saved_entries: Arc::clone(&entries),
            entries,
            list,
            shared,
            problem: None,
            wrote: None,
            turned: None,
            press: 0,
            done: None,
            opens_so: None,
            unwritten: None,
            notice: None,
            pending: None,
            queued: vec![],
            dialog: None,
            confirm_discard: false,
        })
    }

    /// The text differs from the baseline's, or an agent's note has gone or come back: changes not saved.
    pub fn changed(&self) -> bool {
        self.hand != self.baseline.hand || !self.agents.is_empty()
    }

    /// The notes differ from the baseline's, whatever the decoders do.
    pub fn notes_changed(&self) -> bool {
        self.entries != self.saved_entries || !self.agents.is_empty()
    }

    /// Whether a change to the notes is still on its way into the text.
    pub fn notes_landing(&self) -> bool {
        matches!(self.pending, Some((_, After::Note | After::Order)))
    }

    /// Whether a change of any kind is on its way into the text.
    pub fn changing(&self) -> bool {
        let pending = self.pending.as_ref();
        !self.queued.is_empty() || pending.is_some_and(|(_, after)| !matches!(after, After::Other))
    }

    /// How many notes of agents the reader has taken out that Save hasn't.
    pub fn agents_gone(&self) -> usize {
        self.agents.out().count()
    }

    /// How many notes agents wrote.
    pub fn agents(&self) -> usize {
        self.list.agents
    }

    /// Whether they are in what is written elsewhere than Save writes.
    pub fn agents_too(&self) -> bool {
        self.agents_too
    }

    pub fn set_agents_too(&mut self, too: bool) {
        self.agents_too = too;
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

    /// The ticks a note that goes by `on` is drawn moved by.
    pub fn moved(&self, (channels, measure): GoesBy<'_>) -> i64 {
        self.moves.of(channels, measure)
    }

    /// The capture's shape changed. Whether the notes lie elsewhere.
    pub fn shaped(&mut self, moves: NoteMoves) -> bool {
        let others = self.moves != moves;
        self.moves = moves;
        others
    }

    /// What the last save wrote, until the next change; and how the recording opens since, where that
    /// save stored it and it still shows `so`.
    pub fn last_saved(&self, so: bool) -> Option<String> {
        let saved = self.done.as_ref().filter(|_| !self.changed())?;
        Some(match self.opens_so.as_ref().filter(|_| so) {
            Some(how) => format!("{saved}. {how}"),
            None => saved.clone(),
        })
    }

    /// Why the last change made elsewhere didn't go into the sidecar.
    pub fn unwritten(&self) -> Option<&str> {
        self.unwritten.as_deref()
    }

    /// Why no note can be written now, nor any saved, where they can't.
    pub fn occupied(&self) -> Option<Marked> {
        (!self.idle()).then_some(UNDER_WAY)
    }

    /// Why Save writes nothing now, where it doesn't.
    pub fn unsaved(&self) -> Option<Marked> {
        (self.occupied()).or((!self.changed()).then_some(NOTHING_TO_SAVE))
    }

    /// What the last change that wrote a copy says of it.
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    /// What the last change that isn't a note's said went wrong.
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// The document's text.
    pub fn text(&self) -> &str {
        &self.hand
    }

    /// No change is under way, nor a file dialog open.
    pub fn idle(&self) -> bool {
        !self.busy() && self.dialog.is_none()
    }

    /// A change is under way, or a write that waits for what is to go into it.
    fn busy(&self) -> bool {
        self.pending.is_some() || self.waits.is_some()
    }

    /// Where annotation `id` is among those written by hand, and how many there are.
    pub fn place(&self, id: &str) -> Option<(usize, usize)> {
        let at = self.list.place(id).filter(|&i| i < self.entries.len())?;
        Some((at, self.entries.len()))
    }

    /// Annotation `id` as the file has it, where it was written by hand.
    pub fn entry(&self, id: &str) -> Option<&Fields> {
        self.place(id).map(|(at, _)| &self.entries[at])
    }

    /// Annotation `id`, where a generator wrote it.
    pub fn generated(&self, id: &str) -> Option<&Annotation> {
        self.list.generated.iter().find(|a| a.id == id)
    }

    /// Whether the file or a generator's has annotation `id`.
    pub fn has(&self, id: &str) -> bool {
        self.list.place(id).is_some()
    }

    /// The ids of the annotations written by hand, none for one that has none.
    pub fn own(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|e| e.id.as_deref().unwrap_or(""))
    }

    /// Moves annotation `id` before the one above it in the file, or after the one below, where
    /// there is one and no change is under way.
    pub fn reorder(&mut self, ctx: &egui::Context, id: &str, up: bool) {
        let Some((from, of)) = self.place(id).filter(|_| !self.busy()) else {
            return;
        };
        let to = match up {
            true => from.checked_sub(1),
            false => Some(from + 1).filter(|&to| to < of),
        };
        if let Some(to) = to {
            self.edit(ctx, Op::Move { from, to }, After::Order);
        }
    }

    /// Has the file say `note`, in place of what it says as `was`, or after its others where it says that
    /// no more, and declare the `role` that comes with it. `take_wrote` says how it went. Not while the
    /// document is `occupied`.
    pub fn put(
        &mut self,
        ctx: &egui::Context,
        was: Option<&Fields>,
        note: Fields,
        role: Option<&Role>,
    ) {
        let named = |e: &Fields, was: &Fields| e == was || (e.id.is_some() && e.id == was.id);
        let of = was.and_then(|was| {
            let index = self.entries.iter().position(|e| named(e, was))?;
            Some((index, was))
        });
        let op = match of {
            None => Op::Insert {
                index: self.entries.len(),
                fields: note,
            },
            Some((index, was)) => {
                let (fields, remove) = note.changes_from(was);
                Op::Change {
                    index,
                    fields,
                    remove,
                }
            }
        };
        let role = role.map(|role| Op::Role {
            fields: declares(role),
        });
        self.start(ctx, (After::Note, None), move |hand, _, _| {
            let with = role.map(|role| edit::edit(hand, &role)).transpose();
            let with = with.map_err(message)?;
            edit::edit(with.as_deref().unwrap_or(hand), &op).map_err(message)
        });
    }

    /// Takes annotation `id` out of the file, as `put` puts one in, or an agent's out of the agent's.
    pub fn remove(&mut self, ctx: &egui::Context, id: &str) {
        match self.place(id) {
            Some((index, _)) => self.edit(ctx, Op::Remove { index }, After::Note),
            None if self.generated(id).is_some_and(List::is_agents) => self.take_out(ctx, id),
            None => self.wrote = Some(Err(of(GONE).into())),
        }
    }

    /// Takes the agent's note `id` out of the file it is in, which Save then writes.
    fn take_out(&mut self, ctx: &egui::Context, id: &str) {
        let about = |e: &&Fields| e.target.as_deref() == Some(id);
        if let Some(mine) = self.entries.iter().find(about) {
            let mine = mine.id.as_deref().unwrap_or_default();
            let why = tr!(
                "Your note {name} is about this one. Remove yours first.",
                name = mine
            );
            self.wrote = Some(Err(why));
            return;
        }
        let label = self.generated(id).and_then(|a| a.label.clone());
        let called = label.unwrap_or_else(|| id.to_owned());
        let (was, all, id) = (self.was(), self.agents.clone(), id.to_owned());
        self.run(ctx, "apply annotations", After::Note, move || {
            let included = was.standing.included();
            let (laid, _) = annotations::persistences(&was.hand, &included, &was.header);
            let over = |span: &SpanOf| matches!(span, SpanOf::Annotation { id: of } if *of == id);
            if laid.iter().any(|view| view.span.as_ref().is_some_and(over)) {
                return Err(of(LAID_OVER).into());
            }
            was.without(&id, called, all)
        });
    }

    /// How what `put` or `remove` began went, once it has landed: the viewer reads it then, or it
    /// says what is wrong with it.
    pub fn take_wrote(&mut self) -> Option<Result<(), String>> {
        self.wrote.take()
    }

    /// Asks whether to put the sidecar back as it was last saved.
    pub fn ask_discard(&mut self) {
        self.confirm_discard = true;
    }

    /// Whether a decoders' change waits for the change under way.
    #[cfg(test)]
    pub fn queued(&self) -> bool {
        !self.queued.is_empty()
    }

    /// The sidecar as the viewer reads it now: the document's text, with the baseline's place
    /// and includes.
    pub fn previewed(&self) -> Arc<Sidecar> {
        Arc::new(Sidecar {
            path: self.baseline.path.clone(),
            hand: self.hand.clone(),
            files: self.standing.files.clone(),
        })
    }

    /// What waits on the reader's answer, over the window.
    fn ask(&mut self, ctx: &egui::Context, palette: &Palette) {
        if !self.confirm_discard {
            return;
        }
        let words = tr!("Discard changes to this sidecar?");
        let ways = [tr!("Discard changes"), tr!("Keep editing")];
        match question::ask(ctx, palette, words, &ways, 1) {
            Some(0) => self.discard(ctx),
            Some(_) => self.confirm_discard = false,
            None => {}
        }
    }

    /// `change`, which came of `press`, into the file: at once, or once the change under way lands. Where
    /// it can't be written, the state line says why.
    fn take(&mut self, ctx: &egui::Context, press: u64, change: Change) {
        if self.busy() {
            return change.wait(press, &mut self.queued);
        }
        self.press = press;
        match change {
            Change::Decoders(Err(why)) => self.failed(After::Decoders, why),
            Change::Decoders(Ok(recipe)) => {
                self.start(
                    ctx,
                    (After::Decoders, None),
                    move |hand, included, header| match has_decoders(
                        hand, included, &recipe, header,
                    ) {
                        true => Ok(hand.to_owned()),
                        false => with_decoders(hand, included, &recipe, header),
                    },
                );
            }
            Change::Expected(expected) => {
                self.start(ctx, (After::Expected, None), move |hand, _, header| {
                    carry::expecting(hand, &expected, header)
                });
            }
            Change::Rows(sharing, said) => self.share(ctx, sharing, said),
            Change::Save(opens) => {
                self.opens = opens;
                self.save(ctx, None);
            }
        }
    }

    #[cfg(test)]
    fn apply(&mut self, ctx: &egui::Context, op: Op) {
        match op {
            Op::Decode {
                recipe: Some(recipe),
                ..
            } => self.take(ctx, self.press, Change::Decoders(Ok(recipe))),
            op => self.edit(ctx, op, After::Other),
        }
    }

    /// Applies `op`, which is `after`'s.
    fn edit(&mut self, ctx: &egui::Context, op: Op, after: After) {
        self.start(ctx, (after, None), move |hand, _, _| {
            edit::edit(hand, &op).map_err(message)
        });
    }

    /// Makes `change`, which is `after`'s and may be `said` in words, of the text, its includes and the
    /// header on a worker: the edit, the sidecar's check, then the viewer reads the new text, so the plot
    /// shows it without a save, and the list is built again.
    fn start(
        &mut self,
        ctx: &egui::Context,
        (after, said): (After, Option<Said>),
        change: impl FnOnce(&str, &[Included<'_>], &Header) -> Result<String, String> + Send + 'static,
    ) {
        let was = self.was();
        let brief = matches!(after, After::Decoders | After::Rows);
        // A change of these taken back leaves the text as it was saved, its version too.
        let back = matches!(after, After::Decoders | After::Expected | After::Rows)
            && self.entries == self.saved_entries;
        self.run(ctx, "apply annotations", after, move || {
            let standing = &was.standing;
            let included = standing.included();
            let mut edited = change(&was.hand, &included, &was.header)?;
            if back && says_alike(&standing.hand, &edited, &included, &was.header) {
                edited.clone_from(&standing.hand);
            }
            // The decoders' own tables coming back, or an Apply that changes nothing.
            if edited == was.hand {
                return Ok(Outcome::Applied(None));
            }
            was.becomes(edited, said, brief)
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
            Err(error) => self.failed(after, error.to_string()),
        }
    }

    /// `why` the change that is `after`'s went into no file.
    fn failed(&mut self, after: After, why: String) {
        match after {
            After::Note => self.wrote = Some(Err(why)),
            After::Decoders | After::Expected | After::Rows => {
                self.unwritten = Some(unwritten(after, &why));
            }
            After::Turn => self.turned = Some(Err(why)),
            After::Order | After::Other => self.problem = Some(why),
        }
    }

    fn poll(&mut self, ctx: &egui::Context) -> Option<Landed> {
        self.poll_dialog(ctx);
        self.poll_decoded(ctx);
        let landed = self.poll_change();
        if !self.busy() && !self.queued.is_empty() {
            let (press, next) = self.queued.remove(0);
            self.take(ctx, press, next);
        }
        landed
    }

    fn poll_change(&mut self) -> Option<Landed> {
        let (pending, after) = self.pending.as_ref()?;
        let outcome = pending.poll()?;
        let after = *after;
        (self.pending, self.cutting) = (None, None);
        self.landed(outcome, after)
    }

    fn landed_saved(&mut self, saved: Saved) -> Landed {
        let Saved {
            sidecar,
            home,
            said,
            view,
            tables,
            laid,
        } = saved;
        let sidecar = Arc::new(sidecar);
        let (file, placed) = match &home {
            Home::Recording { at: Some(at), .. } => (at.as_path(), false),
            _ => (sidecar.path.as_path(), true),
        };
        if !placed && self.makes.take().is_some() {
            self.capture = Source::File(file.to_owned());
        }
        self.done = Some(tr!("Saved {file}", file = filename(file)));
        self.opens_so = said;
        self.unwritten = None;
        // With how the recording opens, where it went into that.
        let was = std::mem::replace(&mut self.hand, sidecar.hand.clone());
        let rewritten = (was != self.hand).then(|| [was, self.hand.clone()]);
        self.baseline = Arc::clone(&sidecar);
        (self.standing, self.agents) = (Arc::clone(&sidecar), Agents::default());
        self.saved_entries.clone_from(&self.entries);
        self.shared.saved.clone_from(&self.shared.now);
        self.home = home;
        let none = matches!(self.home, Home::Recording { has, .. } if has == Has::Nothing);
        Landed::Saved(Box::new(SavedNotes {
            sidecar: (!none).then_some(sidecar),
            placed,
            view,
            tables,
            laid,
            rewritten,
        }))
    }

    /// Takes in what a change made of the document.
    fn became(&mut self, applied: Applied) -> (bool, Option<Made>) {
        if let Some(agents) = applied.agents {
            (self.agents, self.standing) = agents;
        }
        self.hand = applied.hand;
        self.entries = applied.entries;
        self.list = applied.list;
        self.shared.now = applied.overlays;
        self.unwritten = None;
        (applied.aliases, applied.made)
    }

    fn landed(
        &mut self,
        outcome: Result<Result<Outcome, String>, Stopped>,
        after: After,
    ) -> Option<Landed> {
        match outcome {
            Ok(Ok(Outcome::Saved(saved))) => return Some(self.landed_saved(*saved)),
            Ok(Ok(Outcome::Copied(path))) => {
                self.notice = Some(tr!("Saved {file}", file = path.display()))
            }
            Ok(Ok(Outcome::Trimmed(said))) => self.notice = Some(said),
            Ok(Ok(Outcome::Applied(applied))) => {
                self.unwritten = None;
                if after == After::Note {
                    self.wrote = Some(Ok(()));
                }
                let (aliases, made) = self.became(applied?);
                (self.done, self.opens_so) = (None, None);
                return Some(Landed::Shown { aliases, made });
            }
            Ok(Ok(Outcome::Back {
                applied,
                tables,
                expected,
            })) => {
                if after == After::Turn {
                    self.turned = Some(Ok(()));
                }
                let (aliases, made) = self.became(applied);
                return Some(Landed::Back {
                    aliases,
                    tables,
                    expected,
                    made,
                });
            }
            Ok(Err(why)) => self.failed(after, why),
            Err(Stopped) => self.failed(after, tr!("The annotation writer stopped.").into()),
        }
        None
    }
}

/// The sidecar `hand` with the files of `standing`, checked, `brief` as `check` has it, and in the
/// plot.
fn applied(
    hand: String,
    standing: &Sidecar,
    (viewer, header): (&Viewer, &Header),
    brief: bool,
) -> Result<Applied, String> {
    standing.check_size(&hand)?;
    let included = standing.included();
    let checked = check(&hand, &included, header, brief)?;
    let entries = edit::fields(&hand).map_err(message)?;
    let list = List::build(&entries, checked.annotations);
    let (overlays, _) = annotations::overlays(&hand, header);
    let aliases = preview(viewer, Some((hand.as_str(), included.as_slice())))?;
    Ok(Applied {
        hand,
        entries: Arc::new(entries),
        list,
        overlays,
        aliases,
        agents: None,
        made: None,
    })
}

/// The sidecar the recording at `capture` bundles, or one begun for it, and which of the two it is.
fn in_recording(capture: &Source, viewer: &Viewer) -> Result<(Sidecar, Has), String> {
    let path = sidecar::beside(&capture.path());
    viewer.recording(|r| {
        if let Some(bundled) = r.bundled_sidecar(MAX_BUNDLE).map_err(message)? {
            return Ok((Sidecar::from_bundle(path, bundled.files)?, Has::Opened));
        }
        let id = (r.content_id()).ok_or(tr!("Finish the capture before editing annotations."))?;
        let start = Op::Start {
            recording: capture.name(),
            recording_id: id.to_string(),
        };
        let begun = Sidecar {
            path,
            hand: edit::edit("", &start).map_err(message)?,
            files: Vec::new(),
        };
        Ok((begun, Has::Nothing))
    })
}

/// What the state line says where the change that is `after`'s didn't go into the sidecar, in the web's
/// words.
fn unwritten(after: After, why: &str) -> String {
    match after {
        After::Decoders => tr!("The decoders' change can't go into the sidecar: {why}", why),
        After::Expected => tr!(
            "Which errors you expect can't go into the sidecar: {why}",
            why
        ),
        _ => tr!(
            "Which channels share a row can't go into the sidecar: {why}",
            why
        ),
    }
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

/// Whether the decoders of the sidecar `hand` are those of `recipe`, their tables' TOML.
fn has_decoders(hand: &str, included: &[Included<'_>], recipe: &str, header: &Header) -> bool {
    let (tables, _) = annotations::analyses(hand, included, header);
    Recipe::parse(recipe).is_ok_and(|r| Recipe::from_tables(&tables).is_ok_and(|t| t == r))
}

/// Whether two sidecars that hold the same notes have the same decoders, the same channels in one row,
/// and open alike: the document takes its text back then, which an edit there and back needn't give.
fn says_alike(a: &str, b: &str, included: &[Included<'_>], header: &Header) -> bool {
    let of = |hand| {
        let (tables, problems) = annotations::analyses(hand, included, header);
        let view = annotations::view(hand, header).ok().flatten();
        let shared = annotations::overlays(hand, header);
        (tables, problems, shared, view.unwrap_or_default())
    };
    of(a) == of(b)
}

/// `hand` with its includes resolved against the capture's header, as a change and a write check
/// it. Its problems come back a line each, in the words the viewer refuses a sidecar with, or
/// `brief`, in the web's on one line.
fn check(
    hand: &str,
    included: &[Included<'_>],
    header: &Header,
    brief: bool,
) -> Result<Checked, String> {
    annotations::resolve(hand, included, header, None).map_err(|why| match brief {
        true => why.join("; "),
        false => Error::Annotations(why.join("\n")).to_string(),
    })
}

#[cfg(test)]
mod tests;
