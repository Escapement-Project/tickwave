mod annotating;
mod channels;
mod cursor_time;
mod decoding;
mod folding;
mod followed;
mod handed;
mod left;
mod navigating;
mod notes_tab;
mod panel;
mod readout;
mod right_click;
mod showing;
mod stage;

use std::borrow::Cow;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use eframe::egui;
use escapement_tickwave_decode::recipe::{Recipe, Registry};
use escapement_tickwave_egui::panel::Export;
use escapement_tickwave_egui::view::format::annotations::{self, Analysis};
use escapement_tickwave_egui::view::format::mapping::Mapping;
use escapement_tickwave_egui::view::format::model::Ratio;
use escapement_tickwave_egui::view::format::record::MAX_BUNDLE;
use escapement_tickwave_egui::view::{ChannelInfo, ChannelKind, Error, Recording};
use escapement_tickwave_egui::{
    Cursors, Graph, Notes, Palette, Place, ShapeChange, Shown, Strip, TraceState, ViewState,
    Viewer, ViewerOptions, Window, Y,
};

use self::annotating::{Annotating, OWN_LEAD, PROBLEMS_LEAD, SidecarProblems};
pub use self::channels::Ticked;
use self::cursor_time::Typing;
use self::decoding::Decoding;
use self::folding::Folding;
pub use self::followed::{FOLLOWING, GROWING, QUIET, UNFINISHED};
use self::left::Stored;
use self::navigating::Navigating;
use self::right_click::RightClick;
pub use self::showing::Showing;
pub use self::stage::Stage;
use crate::annotation_edit::{self, Document, Editing, Elsewhere, Landed};
use crate::capture_list::{Adding, First, Shaping, TableFields, TakenSetup};
use crate::carry::{self, Axis, Carried, Opens};
use crate::convert::{Again, Progress};
use crate::explain::Failure;
use crate::export_form;
use crate::facts;
use crate::keys;
use crate::left::Left;
use crate::look;
use crate::measurements::Measurements;
use crate::merge::{Input, Merging, stem_of};
use crate::navigation::{self, Destination, OpenAt};
use crate::pairs::Went;
use crate::picture::Picture;
use crate::row::drags;
use crate::save::{Carry, Carrying, MergePlan, Written};
use crate::side::{MARGIN, Tab, Tabs};
use crate::sidecar::Sidecar;
use crate::source::{Hand, Loaded, Source};
use crate::stepper::Go;

const STRIP_HEIGHT: f32 = 64.0;
/// The least of the rows that a panel under the plot leaves in sight.
const ROWS_LEAST: f32 = 160.0;
/// The View menu's entries that each do what a key of the plot does.
pub const VIEW: [(&str, egui::Key); 3] = [
    ("Fit the whole capture", egui::Key::Home),
    ("Zoom in", egui::Key::ArrowUp),
    ("Zoom out", egui::Key::ArrowDown),
];
/// The Fit entry's words while a persistence view shows: the web view's.
const FIT_AROUND: &str = "Fit the window around each occurrence";
/// Why an entry of the menus is off.
const UNSAVED: &str = "Save it as a recording first";
const NO_CHANNEL: &str = "Choose a channel to display first";
const SAVING: &str = "It's being saved";
const BY_ADDRESS: &str =
    "A recording opened by its address can't be merged: download it, then open the file";
const UNREAD: &str = "The notes are being read";
const UNREADABLE: &str = "The notes couldn't be read: New… in Annotations says why";

/// What Save writes.
#[derive(Debug, PartialEq, Eq)]
pub enum Saves {
    /// The notes, where they are kept.
    Notes,
    /// A capture, or a merge, as a recording.
    Capture,
}

pub struct Capture {
    /// What its bytes are read from, and where it stands among the files.
    pub source: Source,
    /// The recording and its sidecar are shown as their files had them then.
    read_at: SystemTime,
    /// Whether it is a recording, a capture being shaped, a merge being made, or what Save wrote.
    pub stage: Stage,
    viewer: Arc<Viewer>,
    state: ViewState,
    cursors: Cursors,
    /// The time being typed for a cursor, in the readout.
    typing: Option<Typing>,
    measurements: Measurements,
    /// The panel's tabs, and the one that something on the plot brings up from the next frame.
    tabs: Tabs,
    brings: Option<Tab>,
    /// The focus was in the panel as the last frame ended.
    in_panel: bool,
    /// The least height a panel under the plot leaves it, as last drawn.
    keeps: f32,
    right_click: RightClick,
    timebase: Ratio,
    cursor_step: Ratio,
    /// Each channel's reading step: the ticks one tick of its source spans.
    steps: Vec<Ratio>,
    channels: Vec<ChannelInfo>,
    traces: Vec<TraceState>,
    lanes: Vec<usize>,
    /// Every channel, in the stored view's order and then the recording's: the graph's rows keep
    /// it, analog and digital interleaved, and the Channels menu lists each kind in it.
    order: Vec<usize>,
    /// When the viewer last went busy, in input time, while it stays so.
    busy_since: Option<f64>,
    annotating: Annotating,
    decoding: Decoding,
    navigating: Navigating,
    folding: Folding,
    /// How it opens as it was saved.
    stored: Stored,
    /// Where the file of where the reader left off has it, as this window last read or wrote that.
    had: Left,
    /// Nothing is kept of it.
    forgotten: bool,
    /// How the reader had it before `go_back` put it back as it was saved.
    before: Option<Left>,
    length: i64,
    /// A key the View menu or Home pressed for the plot, which the graph takes as it next draws.
    pub press: Option<egui::Key>,
    pub picture: Picture,
    /// Export…'s form, while it is open.
    pub exporting: Option<export_form::Form>,
    /// The channel whose trim Clear takes back: the one trimmed last, as the graph drew last.
    last_trim: Option<usize>,
    /// View → Keep values fitted: every trace fits the values in view, and no scale takes a
    /// gesture.
    fitted: bool,
    /// The recording's details, a label and a value a row, worked out as it opened.
    details: Vec<(String, String)>,
    /// What the graph drew last, for the timing log: the window, each trace's value range and
    /// where the plot lies.
    #[cfg(feature = "figures")]
    drawn: String,
    /// With the Measure tab open this frame, how many of its lines wait for a read and how
    /// many it shows, for the timing log.
    #[cfg(feature = "figures")]
    reads: Option<(usize, usize)>,
}

/// A recording's viewer, just opened, and what it was opened with.
struct Opened {
    source: Source,
    read_at: SystemTime,
    viewer: Viewer,
    sidecar: Option<Arc<Sidecar>>,
    placed: bool,
    problems: Option<SidecarProblems>,
    size: Option<u64>,
}

impl Opened {
    /// Of a recording with no sidecar of its own.
    fn new(source: Source, viewer: Viewer) -> Self {
        Self {
            source,
            read_at: SystemTime::now(),
            viewer,
            sidecar: None,
            placed: false,
            problems: None,
            size: None,
        }
    }
}

/// The `[[decode]]` tables `r` is read with, the decoders they ask for, and why others aren't.
fn decoders_of(r: &Recording) -> (Vec<Analysis>, Recipe, Option<String>) {
    match r.analyses() {
        Ok((tables, mut problems)) => {
            let recipe = Recipe::from_tables(&tables).unwrap_or_else(|error| {
                problems.push(error.to_string());
                Recipe::default()
            });
            let problem = (!problems.is_empty()).then(|| problems.join("; "));
            (tables, recipe, problem)
        }
        Err(error) => (Vec::new(), Recipe::default(), Some(error.to_string())),
    }
}

/// The hand-written file of the sidecar `r` has bundled, where it has one.
fn bundled_hand(r: &Recording) -> Option<String> {
    let bundle = r.bundled_sidecar(MAX_BUNDLE).ok()??;
    let sidecar = Sidecar::from_bundle(PathBuf::new(), bundle.files).ok()?;
    Some(sidecar.hand)
}

fn analog(kind: ChannelKind) -> bool {
    matches!(kind, ChannelKind::Analog | ChannelKind::Derived { .. })
}

/// A channel the graph draws as a lane: a digital one, or one this version can't read, whose row
/// holds its place and says so.
fn lane(kind: ChannelKind) -> bool {
    matches!(kind, ChannelKind::Digital | ChannelKind::Unavailable)
}

/// The wheel over the names column, left of the plot, scrolls the rows of the scroll area `ui` is
/// in, the value scales aside: called after the graph, which leaves the wheel there and zooms a
/// scale's values with it.
fn scroll_names(ui: &egui::Ui, shown: &Shown) {
    let clip = ui.clip_rect();
    let left = shown.plot.start;
    let names = egui::Rect::from_min_max(clip.left_top(), egui::pos2(left, clip.bottom()));
    let on_scale = shown.scales.iter().any(|&s| ui.rect_contains_pointer(s));
    if on_scale || !ui.rect_contains_pointer(names) {
        return;
    }
    let dy = ui.input_mut(|input| std::mem::take(&mut input.smooth_scroll_delta.y));
    if dy != 0.0 {
        ui.scroll_with_delta_animation(egui::vec2(0.0, dy), egui::style::ScrollAnimation::none());
    }
}

/// The lane's words while editing where no annotation lies on a channel shown: the web's
/// `EMPTY_LANE`.
const EMPTY_LANE: &str = "No annotations on the channels shown";
/// Why Edit is off on a merge being made, which the page hides its editor's control for.
pub const MERGE_UNEDITED: &str =
    "A merge being made has no annotations to edit: Save it, then edit the recording Save writes.";

impl Capture {
    /// The recording at `path`, with the sidecar `annotations` or the one beside it; or why it
    /// didn't open.
    #[cfg(test)]
    pub fn open(
        ctx: &egui::Context,
        path: PathBuf,
        annotations: Option<PathBuf>,
    ) -> Result<Self, Failure> {
        Self::open_source(ctx, Source::File(path), annotations.map(Hand::Path))
    }

    /// The recording `source` holds, with the sidecar `hand` or, without one, the one on disk
    /// beside where it stands; or why it didn't open.
    pub fn open_source(
        ctx: &egui::Context,
        source: Source,
        hand: Option<Hand>,
    ) -> Result<Self, Failure> {
        let read_at = SystemTime::now();
        let name = source.name();
        let other = |why: &dyn std::fmt::Display| Failure::Other {
            message: format!("Could not open {name}: {why}"),
        };
        let size = match source.file() {
            Some(file) => {
                let metadata = file.metadata().map_err(|error| other(&error))?;
                if !metadata.is_file() {
                    return Err(other(&"Choose a capture file"));
                }
                metadata.len()
            }
            None => (source.bytes())
                .and_then(|bytes| bytes.size())
                .map_err(|error| other(&error))?,
        };
        let opener = {
            let source = source.clone();
            move || source.bytes()
        };
        let open = |sidecar: Option<&Sidecar>| {
            let sidecar = sidecar.map(|s| (s.hand.as_str(), s.included()));
            let sidecar = sidecar
                .as_ref()
                .map(|(hand, included)| (*hand, included.as_slice()));
            Viewer::open_bytes(ctx, opener.clone(), ViewerOptions::default(), sidecar)
        };
        let Loaded {
            path: problem_path,
            sidecar: loaded,
            unread,
            placed,
        } = Hand::load(hand, &source);
        // Whether the recording's own annotations show, where the sidecar is refused whole.
        let holds = |viewer: &Result<Viewer, Error>| {
            (viewer.as_ref()).is_ok_and(|v| v.recording(bundled_hand).is_some())
        };
        let problems = |path: PathBuf, lines, own: bool| {
            Some(SidecarProblems {
                path,
                lines,
                lead: if own { OWN_LEAD } else { PROBLEMS_LEAD },
                shown: true,
            })
        };
        let (viewer, sidecar, sidecar_problems) = match loaded {
            Ok(Some(sidecar)) => {
                // One problem a line, where opening joins them.
                let check = |viewer: &Viewer| -> Vec<String> {
                    let checked =
                        viewer.recording(|r| r.check_sidecar(&sidecar.hand, &sidecar.included()));
                    let mut lines = unread.clone();
                    if let Err(Error::Annotations(list)) = checked {
                        lines.extend(list.lines().map(str::to_owned));
                    }
                    lines
                };
                match open(Some(&sidecar)) {
                    Ok(viewer) => {
                        let whole = viewer.recording(|r| r.markers_left_out().is_empty());
                        let lines = if whole { Vec::new() } else { check(&viewer) };
                        let said = (!lines.is_empty())
                            .then(|| problems(sidecar.path.clone(), lines, false))
                            .flatten();
                        (Ok(viewer), Some(Arc::new(sidecar)), said)
                    }
                    Err(Error::Annotations(problem)) => {
                        let viewer = open(None);
                        let mut lines = viewer.as_ref().map_or(Vec::new(), check);
                        if lines.is_empty() {
                            lines.push(problem);
                        }
                        let own = holds(&viewer);
                        (viewer, None, problems(sidecar.path.clone(), lines, own))
                    }
                    Err(error) => (Err(error), None, None),
                }
            }
            Ok(None) => (open(None), None, None),
            Err(error) => {
                let viewer = open(None);
                let own = holds(&viewer);
                (viewer, None, problems(problem_path, vec![error], own))
            }
        };
        let viewer = viewer.map_err(|error| match Failure::of_open(&error, &name) {
            // Only a copy downloaded or unzipped can be repaired.
            Failure::Unfinished { name } if matches!(source, Source::Url(_)) => {
                Failure::UnfinishedAddress { name }
            }
            Failure::Unfinished { name } if matches!(source, Source::Zipped(_)) => {
                Failure::UnfinishedZipped { name }
            }
            failure => failure,
        })?;
        Ok(Self::of(
            ctx,
            Opened {
                source,
                read_at,
                viewer,
                sidecar,
                placed,
                problems: sidecar_problems,
                size: Some(size),
            },
        ))
    }

    /// The recording `opened` as it was saved, its decoders and the list of its annotations started.
    fn of(ctx: &egui::Context, opened: Opened) -> Self {
        let viewer = opened.viewer;
        let (stored, channels) = viewer.recording(|recording| {
            let view = recording.stored_view().ok().flatten();
            let stored = Stored::of(recording, view.as_ref());
            (stored, recording.channels().to_vec())
        });
        let visible = &stored.shown;
        let mut order = visible.clone();
        order.extend((0..channels.len()).filter(|index| !visible.contains(index)));
        let traces = (visible.iter().copied())
            .filter(|&index| analog(channels[index].kind))
            .map(TraceState::new)
            .collect();
        let lanes = (visible.iter().copied())
            .filter(|&index| lane(channels[index].kind))
            .collect();
        let mut state = ViewState::default();
        state.window = stored.window();

        let (tables, recipe, decode_problem) = viewer.recording(decoders_of);
        let name = opened.source.name();
        let details = viewer.recording(|r| facts::rows(&facts::describe(r, &name, opened.size)));
        let (length, timebase, cursor_step, steps) = viewer.recording(|r| {
            let timebase = r.timebase();
            let steps = (0..r.channels().len())
                .map(|c| r.mapping(c).map_or(Ratio::ONE, |m| m.m()))
                .collect();
            let step = facts::finest(
                timebase,
                r.sources().iter().map(|s| (s.stretch, s.timebase)),
            );
            (r.length(), timebase, step, steps)
        });
        let mut capture = Self {
            source: opened.source,
            read_at: opened.read_at,
            stage: Stage::Recording,
            busy_since: None,
            viewer: Arc::new(viewer),
            state,
            cursors: Cursors::default(),
            typing: None,
            measurements: Measurements::default(),
            tabs: Tabs::new(left::own_tab(&recipe)),
            brings: None,
            in_panel: false,
            keeps: ROWS_LEAST,
            right_click: RightClick::default(),
            timebase,
            cursor_step,
            steps,
            channels,
            traces,
            lanes,
            order,
            annotating: Annotating::new(opened.sidecar, opened.placed, opened.problems),
            decoding: Decoding::new(tables, decode_problem),
            navigating: Navigating::default(),
            folding: Folding::default(),
            stored,
            had: Left::default(),
            forgotten: false,
            before: None,
            length,
            press: None,
            picture: Picture::default(),
            exporting: None,
            last_trim: None,
            fitted: false,
            details,
            #[cfg(feature = "figures")]
            drawn: String::new(),
            #[cfg(feature = "figures")]
            reads: None,
        };
        capture.begin(ctx, recipe);
        capture
    }

    /// Starts what is read of the recording from the first frame: the decoders of `recipe`, the
    /// persistence tables, and the catalog the stepper and the Annotations panel read.
    fn begin(&mut self, ctx: &egui::Context, recipe: Recipe) {
        if !recipe.analyses.is_empty() {
            (self.decoding).start(ctx, &self.source, &self.annotating.viewed, recipe);
        }
        (self.folding).read_tables(&self.viewer, &self.channels);
        (self.navigating.navigation).load(ctx, vec![Arc::clone(&self.viewer)]);
        // For the timing harness: the panel open from the first frame.
        #[cfg(feature = "figures")]
        if std::env::var_os("TICKWAVE_FIGURES_MEASUREMENTS").is_some() {
            self.tabs.show(Tab::Measure);
        }
    }

    pub fn open_at(&mut self, target: OpenAt) {
        if let Some(window) = target.window {
            match navigation::window_ticks(window, self.viewer.recording(|r| r.timebase())) {
                Ok(window) => {
                    self.state.window = Window::At(window);
                    self.navigating.keep_window = target.id.is_some();
                }
                Err(problem) => self.navigating.problem = Some(problem),
            }
        }
        if let Some(id) = target.id {
            self.navigating.target = Some(id);
        }
        if let Some(id) = target.persistence {
            self.folding.show_table(Some(id));
        }
    }

    /// The persistence view shown, by its table's id.
    #[cfg(test)]
    pub fn persistence(&self) -> Option<&str> {
        self.folding.persistence.as_deref()
    }

    /// Shows the persistence view `shown` shows, for Open annotations…: a sidecar opened over the
    /// capture keeps the table where it still declares it.
    pub fn carry_table(&mut self, shown: &Capture) {
        self.folding.show_table(shown.folding.persistence.clone());
    }

    pub fn poll_navigation(&mut self) {
        self.navigating
            .poll(&mut self.state, &mut self.decoding.decode, self.length);
    }

    /// The document's changes as they land, which the viewer already reads: the catalog the stepper
    /// and the Annotations tab read is read again, and a decode binds again where the decoded
    /// items' aliases changed. The decoders as the reader changed them go into the document, read
    /// first where it isn't. Called every frame, whichever tab is open.
    pub(super) fn follow_document(&mut self, ctx: &egui::Context) {
        self.take_recipe(ctx);
        if let Some(shaping) = self.stage.shaping() {
            let moves: Vec<_> = (shaping.shape.moves().into_iter())
                .filter_map(|(c, d)| Some((self.channels.get(c)?.name.clone(), d)))
                .collect();
            self.navigating.navigation.shaped(&moves);
            self.annotating.editing.shaped(moves);
        }
        let chosen = self.navigating.navigation.selected_id();
        // One that only the list has, as its writer's on a recording followed, goes with none.
        let chosen =
            chosen.filter(|id| (self.annotating.editing.document()).is_some_and(|d| d.has(id)));
        match self.annotating.editing.poll(ctx) {
            Some(Landed::Shown { aliases }) => {
                if self.take_notes(ctx) && aliases {
                    self.decoding.restart();
                }
            }
            Some(Landed::Discarded { aliases, tables }) => {
                let aliases = self.take_notes(ctx) && aliases;
                self.decoding.take_back(
                    ctx,
                    &self.source,
                    &self.annotating.viewed,
                    aliases,
                    &tables,
                );
            }
            Some(Landed::Saved {
                sidecar,
                placed,
                view,
                tables,
            }) => {
                self.stored = (self.viewer).recording(|r| Stored::of(r, view.as_ref()));
                self.decoding.saved = Arc::new(tables);
                self.before = None;
                self.annotating.sidecar = Some(sidecar);
                self.annotating.placed = placed;
                self.read_at = SystemTime::now();
                *self.annotating.viewed() = self.annotating.read_sidecar();
            }
            None => {}
        }
        let navigation = &mut self.navigating.navigation;
        // One deleted goes from the panel at once, not once the catalog is read again.
        if let (Some(document), Some(id)) = (self.annotating.editing.document(), chosen)
            && !document.has(&id)
        {
            navigation.unselect();
        }
        if let Some(id) = self.annotating.editing.take_left()
            && navigation.selected_id().as_ref() != Some(&id)
        {
            navigation.select_id(&id);
        }
        if let Some(id) = self.annotating.editing.take_show() {
            let to = self.navigating.navigation.destination(&id);
            self.navigating.show(&mut self.state, &id, to, self.length);
        }
        let plot = self.plot();
        if let Some(document) = self.annotating.editing.document_mut() {
            document.spanned(&plot);
        }
        self.shut_form();
    }

    /// Takes in the document's notes as they are now. Whether the decoders can read an alias of one of
    /// their items among them: a recording followed is read with none until it's finished.
    fn take_notes(&mut self, ctx: &egui::Context) -> bool {
        self.read_list(ctx);
        if self.show_notes() {
            return false;
        }
        self.folding.read_tables(&self.viewer, &self.channels);
        *self.annotating.viewed() = self.annotating.read_sidecar();
        true
    }

    /// Where the decoders differ from those last bound or written, their tables go into the
    /// document on its worker, the sidecar read first where it isn't (the web's `takeRecipe`).
    fn take_recipe(&mut self, ctx: &egui::Context) {
        let Some((decode, _)) = &self.decoding.decode else {
            return;
        };
        let recipe = decode.recipe();
        if recipe == self.decoding.recipe {
            return;
        }
        let text = annotations::recipe_text(&recipe.to_tables());
        self.decoding.recipe = recipe;
        self.write_recipe(ctx, text);
    }

    /// The decoders' tables' TOML into the document, or why they can't be written, which the
    /// state line then says: the sidecar read first where it isn't.
    fn write_recipe(&mut self, ctx: &egui::Context, text: Result<String, String>) {
        self.open_document(ctx);
        self.annotating.editing.take_recipe(ctx, text);
    }

    /// Reads the sidecar into the document on a worker, where it isn't read or being read.
    fn open_document(&mut self, ctx: &egui::Context) {
        if matches!(self.annotating.editing, Editing::Idle | Editing::Failed(_)) {
            self.annotating.editing = match self.edited(ctx) {
                Ok((source, viewer)) => Editing::open(
                    ctx,
                    source,
                    viewer,
                    self.annotating.sidecar.clone(),
                    self.channels.clone(),
                    annotation_edit::Mode {
                        placed: self.annotating.placed,
                        held: self.stage.shaping().is_some(),
                    },
                ),
                Err(why) => Editing::Failed(why),
            };
        }
    }

    /// What another in its place, or the window's close, would lose of the annotations: all of
    /// `editing_changed`, or the notes' changes alone where the decoders are `kept` for the recording
    /// to open with again.
    pub fn editing_lost(&self, kept: bool) -> bool {
        match kept {
            true => (self.annotating.editing.document()).is_some_and(Document::notes_changed),
            false => self.editing_changed(),
        }
    }

    /// The sidecar it opened with was read at `address`, where it was read at one.
    pub fn sidecar_from(&mut self, address: Option<String>) {
        self.annotating.address = address.map(|url| (url, self.annotating.sidecar.clone()));
    }

    /// The document has changes not saved, or the shaped capture isn't saved as it stands.
    pub fn unsaved(&self) -> bool {
        self.editing_changed() || self.capture_changed()
    }

    /// The annotation document has changes not saved: on a capture shaped, there are notes or
    /// decoders on it.
    pub fn editing_changed(&self) -> bool {
        match self.annotating.editing.document() {
            Some(d) if d.held() => d.notes() > 0 || !self.decoding.recipe.analyses.is_empty(),
            Some(d) => d.changed(),
            None => false,
        }
    }

    /// A sidecar saved for the recording since says otherwise than the one in it, which has the
    /// notes the capture has.
    pub fn sidecar_since(&self) -> bool {
        (self.annotating.sidecar.as_ref()).is_some_and(|sidecar| {
            self.viewer.recording(bundled_hand).as_ref() != Some(&sidecar.hand)
        })
    }

    /// The document's save state, where it says anything: "Changes not saved" and the like.
    #[cfg(test)]
    pub fn save_state(&self) -> Option<String> {
        let state = self.annotating.editing.document()?.state();
        (!state.is_empty()).then_some(state)
    }

    /// Where the recording stands among the files: its file's path, or its name in its zip's
    /// folder; an address's name alone. Its sidecar goes beside it.
    pub fn path(&self) -> PathBuf {
        self.source.path()
    }

    /// The recording's extent, for the tests that move the window over it.
    #[cfg(test)]
    pub fn extent(&self) -> Option<Range<i64>> {
        self.viewer.recording(|r| r.extent())
    }

    #[cfg(test)]
    pub fn place_cursors(&mut self, [a, b]: [i64; 2]) {
        self.cursors.place_a_at(a);
        self.cursors.place_b_at(b);
    }

    /// Shows `window`, as a pan or a zoom does.
    #[cfg(test)]
    pub fn set_window(&mut self, window: Range<i64>) {
        self.state.window = Window::At(window);
    }

    /// Selects `span`, as a drag over the plot does.
    #[cfg(test)]
    pub fn select(&mut self, span: Range<i64>) {
        self.state.selection = Some(span);
    }

    /// The window, where it isn't the whole recording.
    #[cfg(test)]
    pub fn window(&self) -> Option<Range<i64>> {
        match &self.state.window {
            Window::At(window) => Some(window.clone()),
            Window::Follow { .. } => None,
        }
    }

    /// The channels shown, in the order of their rows.
    #[cfg(test)]
    pub fn rows(&self) -> Vec<usize> {
        (self.order.iter().copied())
            .filter(|&c| self.shows(c))
            .collect()
    }

    /// Every channel, in the order the graph's rows take them.
    #[cfg(test)]
    pub fn order(&self) -> &[usize] {
        &self.order
    }

    /// The traces shown, in the order the graph takes them: the first supplies the overview.
    #[cfg(test)]
    pub fn trace_order(&self) -> Vec<usize> {
        self.traces.iter().map(|t| t.channel).collect()
    }

    /// Selects `span`, as a drag along the time axis does.
    #[cfg(test)]
    pub fn set_selection(&mut self, span: Option<Range<i64>>) {
        self.state.selection = span;
    }

    /// Decodes `recipe`, as a decoder added in the decoder dialog does.
    #[cfg(test)]
    pub fn decode_with(&mut self, ctx: &egui::Context, recipe: Recipe) {
        let written = self.decoding.recipe.clone();
        self.decoding
            .start(ctx, &self.source, &self.annotating.viewed, recipe);
        self.decoding.recipe = written;
    }

    /// The span on the axis of the decoded item `citation` names, selected and shown, as `--at`
    /// shows one, once the decode finds it; why it can't where the decode refused.
    #[cfg(test)]
    pub fn decoded_span(&mut self, citation: &str) -> Result<Option<Range<i64>>, String> {
        let (decode, state) = self.decoding.decode.as_mut().ok_or("no decode")?;
        let span = decode.select_citation(state, citation)?;
        if let Some(span) = &span {
            self.navigating
                .focus(&mut self.state, span.clone(), self.length);
        }
        Ok(span)
    }

    /// The decode and its view's state, and the decoders as last bound or written.
    #[cfg(test)]
    pub fn decoding(
        &self,
    ) -> Option<(
        &escapement_tickwave_egui::Decode,
        &escapement_tickwave_egui::DecodeState,
        &Recipe,
    )> {
        let (decode, state) = self.decoding.decode.as_ref()?;
        Some((decode, state, &self.decoding.recipe))
    }

    /// How many decodes have started, or started again in place.
    #[cfg(test)]
    pub fn starts(&self) -> usize {
        self.decoding.starts
    }

    /// The viewer the graph reads.
    #[cfg(test)]
    pub fn viewer(&self) -> &Viewer {
        &self.viewer
    }

    /// Whether the plot's data is on its way, or its decoded items are.
    #[cfg(test)]
    pub fn viewer_busy(&self) -> bool {
        self.viewer.busy() || (self.decoding.decode.as_ref()).is_some_and(|(d, _)| d.busy())
    }

    /// Whether the plot holds an answer to a query, the first frame's data.
    #[cfg(test)]
    pub fn viewer_answered(&self) -> bool {
        self.viewer.answer().is_some()
    }

    /// Where cursors A and B lie, each once its search for an edge to snap to is done.
    #[cfg(test)]
    pub fn placed(&self) -> [Option<i64>; 2] {
        self.cursors.resolved_ticks()
    }

    /// Whether the plot's data has been on its way for `crate::STALL` seconds of input time at
    /// `now`, by the last frame's account.
    pub fn stalled(&self, now: f64) -> bool {
        self.busy_since
            .is_some_and(|since| now - since >= crate::STALL)
    }

    /// Notes when the viewer went busy, each frame, and asks for the frame that says it stalled.
    fn watch_busy(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        // The next of a recording followed can come before the last is drawn, and what was shows.
        let shows = self.stage.followed().is_some() && self.viewer.answer().is_some();
        self.busy_since = match (self.viewer.busy() && !shows, self.busy_since) {
            (false, _) => None,
            (true, Some(since)) => Some(since),
            (true, None) => Some(now),
        };
        if let Some(since) = self.busy_since
            && now - since < crate::STALL
        {
            ctx.request_repaint_after_secs((since + crate::STALL - now) as f32);
        }
    }

    /// The status at the foot where no problem shows: how far a Save has got, what the navigation
    /// is under way with, else where a copy of the notes went, or their save state while there are
    /// changes not saved, why the decoders' change didn't go into the sidecar, or while the form is
    /// open, that they are; else what reading the annotations left out, or what a conversion found.
    pub fn status_line(&self) -> Option<String> {
        let saving = || self.stage.shaping().and_then(Shaping::saves);
        let notes = self.annotating.editing.document().and_then(|d| {
            let says = d.changed() || d.unwritten().is_some() || self.annotating.editor_open;
            let state = Some(d.state()).filter(|state| says && !state.is_empty());
            d.notice().map(str::to_owned).or(state)
        });
        (saving().or_else(|| self.navigating.status()))
            .or(notes)
            .or_else(|| self.navigating.left_out_line())
            .or_else(|| self.found())
    }

    /// What a conversion or a merge found.
    fn found(&self) -> Option<String> {
        match &self.stage {
            Stage::Recording | Stage::Followed(_) => None,
            // The list says it itself.
            Stage::Shaped(_) | Stage::Merge { .. } if self.tabs.open == Some(Tab::Channels) => None,
            Stage::Shaped(shaping) | Stage::Merge { shaping, .. } => shaping.found(),
            Stage::Saved(saved) => saved.found(),
        }
    }

    /// Whether the form of a note is open.
    pub fn editing(&self) -> bool {
        self.annotating.editor_open
    }

    /// The annotation document while its form, which says what went wrong, isn't shown.
    fn unseen(&self) -> Option<&Document> {
        let shown = self.annotating.editor_open && self.tabs.open == Some(Tab::Annotations);
        (self.annotating.editing.document()).filter(|_| !shown)
    }

    /// The bar's controls of the capture: what a drag does, the stepper, and the persistence views
    /// where there are any.
    pub fn controls(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        drags(ui, Ok(&mut self.state.select_mode));
        ui.separator();
        let decoded = self.decoding.selected();
        let window = self.state.window.resolve(Some(&(0..self.length)), None);
        // Under a persistence view the stepper keeps its room and takes nothing: it steps the
        // timeline's window.
        let shown = self.folding.persistence.is_none();
        let pairs = (self.measurements.pairs.open())
            .then(|| self.readout(None).steps(&self.measurements))
            .flatten();
        let go = crate::row::group(ui, "stepper", |ui| {
            let builder = match shown {
                true => egui::UiBuilder::new(),
                false => egui::UiBuilder::new().invisible(),
            };
            ui.scope_builder(builder, |ui| {
                (self.navigating.stepper).ui(
                    ui,
                    palette,
                    &self.navigating.navigation,
                    (&decoded, pairs.as_ref()),
                    &window,
                )
            })
            .inner
        });
        // Last: as it comes and goes with the sidecar's tables, no control moves.
        self.folding.picker(ui);
        match go {
            Some(Go::Annotation { id, span }) => self.navigating.show(
                &mut self.state,
                &id,
                Some(Destination::Marker(span)),
                self.length,
            ),
            Some(Go::Item(step)) => {
                if let Some((decode, state)) = &mut self.decoding.decode {
                    decode.step(state, step);
                }
            }
            Some(Go::Pair(step)) => {
                let mut measurements = std::mem::take(&mut self.measurements);
                let went = measurements.step_pair(step, &self.readout(None));
                self.measurements = measurements;
                if let Some(went) = went {
                    self.go_to_pair(went);
                }
            }
            None => {}
        }
    }

    /// Puts the cursors on a pair, or A alone on an edge in none, in a window around it.
    fn go_to_pair(&mut self, Went { from, to }: Went) {
        self.cursors.clear();
        self.cursors.place_a_at(from);
        if let Some(to) = to {
            self.cursors.place_b_at(to);
        }
        let end = to.unwrap_or(from);
        let half = (end - from) / 2;
        let span = from.saturating_sub(half)..end.saturating_add(half);
        self.state.window = Window::At(navigation::around(span, self.length));
        self.navigating.stepper.show_pairs();
    }

    /// The View menu's entries that press a key of the plot, each with its words.
    pub fn view_entries(&self) -> [(&'static str, egui::Key); 3] {
        VIEW.map(|(words, key)| match (key, &self.folding.persistence) {
            (egui::Key::Home, Some(_)) => (FIT_AROUND, key),
            _ => (words, key),
        })
    }

    /// Why no other recording can be added to merge with this one, where none can.
    pub fn unmergeable(&self) -> Option<&'static str> {
        if matches!(self.source, Source::Url(_)) {
            return Some(BY_ADDRESS);
        }
        if self.stage.followed().is_some() {
            return Some(UNFINISHED);
        }
        (self.stage.shaping())
            .is_some_and(Shaping::saving)
            .then_some(SAVING)
    }

    /// The notes have changes that a Save of their own writes: a capture's go into the recording
    /// its own Save writes.
    pub fn notes_changed(&self) -> bool {
        let changed = |d: &Document| d.changed() && !d.held();
        (self.annotating.editing.document()).is_some_and(changed)
    }

    /// Whether the notes' changes can be put back now.
    pub fn discards(&self) -> bool {
        self.notes_changed()
            && self
                .annotating
                .editing
                .document()
                .is_some_and(Document::idle)
    }

    /// Asks whether to put the notes and the decoders back as they were last saved.
    pub fn ask_discard(&mut self) {
        if let Some(document) = self.annotating.editing.document_mut() {
            document.ask_discard();
        }
    }

    /// What Save writes now, or why it writes nothing.
    pub fn to_save(&self) -> Result<Saves, &'static str> {
        match (self.stage.shaping(), self.annotating.editing.document()) {
            (Some(shaping), _) if shaping.saving() => Err(SAVING),
            (Some(_), _) => Ok(Saves::Capture),
            (None, _) if self.stage.followed().is_some() && self.editing_changed() => {
                Err(UNFINISHED)
            }
            (None, Some(notes)) => notes.unsaved().map_or(Ok(Saves::Notes), Err),
            (None, None) => Err(annotation_edit::NOTHING_TO_SAVE),
        }
    }

    /// Has the notes read, where nothing has: the File menu, which saves them elsewhere.
    pub fn read_notes(&mut self, ctx: &egui::Context) {
        if self.unnoted().is_none() && matches!(self.annotating.editing, Editing::Idle) {
            self.open_document(ctx);
        }
    }

    /// Why the notes can't be saved elsewhere now, where they can't.
    pub fn uncopied(&self) -> Option<&'static str> {
        match (&self.stage, self.annotating.editing.document()) {
            (Stage::Merge { .. }, _) => Some(MERGE_UNEDITED),
            (Stage::Shaped(_), _) => Some(annotation_edit::HELD),
            (Stage::Followed(_), _) => Some(UNFINISHED),
            (_, None) => Some(match self.annotating.editing {
                Editing::Failed(_) => UNREADABLE,
                _ => UNREAD,
            }),
            (_, Some(notes)) => notes.uncopied(),
        }
    }

    /// Saves the notes, or where `to` says.
    pub fn save_notes(
        &mut self,
        ctx: &egui::Context,
        frame: Option<&eframe::Frame>,
        to: Option<Elsewhere>,
    ) {
        let opens = self.opens();
        self.annotating.editing.save(ctx, frame, to, opens);
    }

    /// The recordings a merge with this one starts from: the merge's own, or this recording alone,
    /// named by its file or by the capture it was converted from, with the sidecar it shows, and
    /// a capture with its first conversion.
    pub fn merged_so_far(&self) -> Vec<Input> {
        if let Some(merging) = self.stage.merging() {
            return merging.inputs.clone();
        }
        let file = self.source.name();
        let name = self.stage.shaping().map_or(file.as_str(), Shaping::name);
        let hand = match (&self.annotating.sidecar, self.annotating.placed) {
            (Some(sidecar), true) => Some(Hand::Path(sidecar.path.clone())),
            (Some(sidecar), false) => Some(Hand::Read(Arc::clone(sidecar))),
            (None, _) => None,
        };
        let mut input = Input::named(name, stem_of(&file), self.source.clone(), hand, &[]);
        if let Some(shaping) = self.stage.shaping() {
            input.capture = shaping.first().cloned();
            input.added = shaping.added_as();
        }
        vec![input]
    }

    /// The list's fields, to keep across a merge's previews, where the recording is shaped.
    pub fn table_fields(&self) -> Option<TableFields> {
        self.stage.shaping().map(Shaping::table_fields)
    }

    /// Shapes the merge this recording previews, as `merging` merged it: the list a head row a
    /// recording, the graph a head band a recording, the rows grouped by recording, and the
    /// list's `fields` as they were. Reads where each channel's data lies, so it belongs off the
    /// frame.
    pub fn start_merging(&mut self, merging: Merging, fields: Option<TableFields>) {
        let index = |name: &str| self.channels.iter().position(|c| c.name == name);
        let groups: Vec<(String, Vec<usize>)> = (merging.inputs.iter().enumerate())
            .map(|(k, input)| {
                let channels = (merging.channels.iter())
                    .filter(|c| c.input == k)
                    .filter_map(|c| index(&c.name))
                    .collect();
                (input.name.clone(), channels)
            })
            .collect();
        // Each recording's rows together, as the merged file lists every derived channel after
        // every stored one.
        self.order_first(groups.iter().flat_map(|(_, cs)| cs.clone()).collect());
        let mut shaping = Shaping::merging(
            &merging,
            self.source.name(),
            &self.channels,
            self.spans(),
            &self.mappings(),
            self.timebase,
        );
        shaping.shape.set_groups(groups);
        shaping.shape.set_steps(self.steps.clone());
        self.stage = Stage::Merge { merging, shaping };
        self.tabs.show(Tab::Channels);
        if let Some(fields) = fields {
            self.restore_fields(fields);
        }
    }

    /// Puts the rows of `first` first, in that order, the rest after them as they were.
    fn order_first(&mut self, first: Vec<usize>) {
        let rest: Vec<usize> = (self.order.iter().copied())
            .filter(|c| !first.contains(c))
            .collect();
        self.order = [first, rest].concat();
        self.traces = (self.ordered(analog).into_iter())
            .filter_map(|c| self.traces.iter().find(|t| t.channel == c).copied())
            .collect();
        self.lanes = (self.ordered(lane).into_iter())
            .filter(|c| self.lanes.contains(c))
            .collect();
    }

    /// `fields`, kept from another list, on this one: each channel shown as its row is taken.
    pub fn restore_fields(&mut self, fields: TableFields) {
        let Some(shaping) = self.stage.shaping_mut() else {
            return;
        };
        for (channel, taken) in shaping.restore_fields(&fields) {
            self.set_shown(channel, taken);
        }
        self.show_derived();
    }

    /// A merge's derived channels shown while both their operands' rows are taken, as the Open page
    /// shows them, and any with a row of its own while that is taken.
    fn show_derived(&mut self) {
        for channel in 0..self.channels.len() {
            if matches!(self.channels[channel].kind, ChannelKind::Derived { .. }) {
                self.set_shown(channel, self.saves(channel));
            }
        }
    }

    /// Where each of the recording's channels' data lies, in its own ticks.
    fn spans(&self) -> Vec<Option<Range<i64>>> {
        let n = self.channels.len();
        self.viewer.recording(|r| {
            (0..n)
                .map(|c| r.known(c).ok().map(|p| p.start()..p.end()))
                .collect()
        })
    }

    /// Where each of the recording's channels' source's ticks lie on its axis.
    fn mappings(&self) -> Vec<Option<Mapping>> {
        let n = self.channels.len();
        self.viewer
            .recording(|r| (0..n).map(|c| r.mapping(c).ok()).collect())
    }

    /// Shapes the capture this recording was converted from, as `first` describes it. Reads where
    /// each channel's data lies, so it belongs off the frame.
    pub fn start_shaping(&mut self, first: First) {
        let spans = self.spans();
        let begin_s = (self.viewer).recording(|r| r.sources().first().and_then(|s| s.begin_s));
        let shaping = Shaping::new(first, &self.channels, spans, self.timebase, begin_s);
        // One worked out from others stands under the first of them, as in the list.
        self.order_first(shaping.order());
        self.stage = Stage::Shaped(shaping);
        self.tabs.show(Tab::Channels);
    }

    /// Whether the shaped capture or merge can be saved as the list stands; where it can't, the
    /// row at the foot says why.
    pub fn save_check(&mut self) -> bool {
        let (checked, shaping) = match &mut self.stage {
            Stage::Merge { merging, shaping } => {
                let settings = shaping.merge_settings(merging, String::new());
                (settings.map(drop), shaping)
            }
            Stage::Shaped(shaping) => (shaping.chosen().map(drop), shaping),
            Stage::Recording | Stage::Followed(_) | Stage::Saved(_) => return false,
        };
        match checked {
            Ok(()) => true,
            Err(why) => {
                shaping.problem = Some(why);
                false
            }
        }
    }

    /// Where Save offers to write: where it last wrote, else where the converted capture stands,
    /// `<stem>.tickwave` beside the capture; a merge's, its recordings' stems joined by `+` beside
    /// the first.
    pub fn save_destination(&self) -> PathBuf {
        (self.stage.shaping())
            .and_then(|s| s.last.clone())
            .unwrap_or_else(|| self.path())
    }

    /// Saves the shaped capture to `destination` on a worker, `progress` counting its passes, with
    /// the notes and decoders on it, to open as the view stands: the list's settings, or, where
    /// they are what the first conversion took, a copy of its recording. A merge's recordings are
    /// merged with the list's settings, the generator files it bundles named after `destination`,
    /// as `tickwave merge` names them after its output.
    pub fn start_save(
        &mut self,
        ctx: &egui::Context,
        destination: PathBuf,
        progress: Arc<Progress>,
    ) {
        let opens = self.opens();
        let decoders = self.decoders_by_saved_name();
        if let Stage::Merge { merging, shaping } = &mut self.stage {
            let stem = stem_of(&crate::source::filename(&destination));
            match shaping.merge_settings(merging, stem) {
                Ok(settings) => {
                    let plan = MergePlan {
                        inputs: merging.inputs.clone(),
                        settings,
                        decoders,
                        opens,
                        destination,
                    };
                    shaping.save_merge(ctx, plan, progress);
                }
                Err(why) => shaping.problem = Some(why),
            }
            return;
        }
        let first = match &self.source {
            Source::Converted(c) => c.spool.reopen().ok(),
            _ => None,
        };
        let carried = self.carried();
        let Stage::Shaped(shaping) = &mut self.stage else {
            return;
        };
        match shaping.chosen() {
            Ok(chosen) => {
                let carry = Carry {
                    carrying: carried,
                    kept: shaping.kept(&chosen),
                    opens,
                };
                shaping.save(ctx, chosen, carry, first, destination, progress)
            }
            Err(why) => shaping.problem = Some(why),
        }
    }

    /// How the view stands, by the names and on the axis of what Save writes: the first recording
    /// of a merge where its alignment puts it. A view of all the data as captured has no window,
    /// though a channel moved ends past it.
    fn opens(&self) -> Opens {
        let shaping = self.stage.shaping();
        let named = self.saved_names();
        let end = shaping.map_or_else(|| self.viewer.recording(|r| r.length()), Shaping::end);
        let window = match &self.state.window {
            Window::At(window) if window.start <= 0 && window.end >= end => None,
            Window::At(window) => {
                let mut axis = (self.viewer).recording(|r| Axis::of(r.timebase(), r.sources()));
                if self.stage.merging().is_some() {
                    axis.origin += shaping.map_or(0, |s| s.shape.align(0));
                }
                Some((window.clone(), axis))
            }
            Window::Follow { .. } => None,
        };
        Opens {
            channels: (self.order.iter().copied())
                .filter(|&c| self.shows(c) && self.saves(c))
                .map(|c| named[c].clone())
                .collect(),
            window,
        }
    }

    /// Each channel's name in what Save writes: the one typed for it, else its own.
    fn saved_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.channels.iter().map(|c| c.name.clone()).collect();
        for (c, name) in (self.stage.shaping())
            .map(Shaping::names)
            .unwrap_or_default()
        {
            names[c] = name;
        }
        names
    }

    /// The decoders running, reading the channels Save writes by the names it gives them, and how
    /// many of them read one it leaves out.
    fn decoders_by_saved_name(&self) -> Carried {
        let tables = self.decoding.recipe.to_tables();
        let names = self.saved_names();
        let named = |name: &str| {
            let c = self.channels.iter().position(|c| c.name == name)?;
            self.saves(c).then(|| names[c].clone())
        };
        let decode = carry::decoders(&tables, named);
        Carried {
            decoders: tables.len() - decode.len(),
            decode,
            ..Default::default()
        }
    }

    /// Whether channel `c` has its row in the view.
    fn shows(&self, c: usize) -> bool {
        self.lanes.contains(&c) || self.traces.iter().any(|t| t.channel == c)
    }

    /// Whether Save writes channel `c`: one whose row the list takes, or a merge's derived one, which
    /// has no row, of two it takes. One of a capture that has no row was removed.
    fn saves(&self, c: usize) -> bool {
        let row = |c| self.stage.shaping().and_then(|s| s.taken(c));
        match (row(c), &self.channels[c].kind, &self.stage) {
            (Some(false), ..) => false,
            (_, &ChannelKind::Derived { operands: (a, b) }, Stage::Merge { .. }) => {
                row(a).unwrap_or(true) && row(b).unwrap_or(true)
            }
            (Some(true), ..) => true,
            (None, ChannelKind::Derived { .. }, _) => self.stage.shaping().is_none(),
            (None, ..) => true,
        }
    }

    /// What Save carries into the recording it writes, where there are notes or decoders on the
    /// shaped capture: its sidecar's text, and the header it's held to.
    pub fn carried(&self) -> Option<Carrying> {
        self.stage.shaping()?;
        let Some(doc) = self.annotating.editing.document() else {
            // Not read yet: what it was converted again with, to add a channel.
            let sidecar = self.annotating.sidecar.as_ref()?;
            let header = Arc::clone(&self.stage.shaping()?.first()?.header);
            return Some(Carrying {
                hand: sidecar.hand.clone(),
                header,
            });
        };
        if doc.notes() == 0 && self.decoding.recipe.analyses.is_empty() {
            return None;
        }
        let (hand, header) = doc.carrying();
        Some(Carrying { hand, header })
    }

    /// `op` applied to the annotation document, once it is read: false while it isn't, or while a
    /// change is under way.
    #[cfg(test)]
    pub fn edit(&mut self, ctx: &egui::Context, op: escapement_tickwave_format::edit::Op) -> bool {
        self.open_document(ctx);
        self.annotating.editing.apply(ctx, op)
    }

    /// The annotation document, once read.
    #[cfg(test)]
    pub fn document(&self) -> Option<&annotation_edit::Document> {
        self.annotating.editing.document()
    }

    /// Cancels a Save under way, its partial file gone once this returns, or a few seconds on.
    pub fn stop_save(&mut self) {
        if let Some(shaping) = self.stage.shaping_mut() {
            shaping.stop_save();
        }
    }

    /// Removes its spool files, and those of the capture Save wrote this from, as the process is
    /// about to end: any thread that holds a source would keep its file past that. One that reads a
    /// file has it open, and isn't waited for.
    pub fn remove_spools(&self) {
        let inputs = self.merged_so_far();
        let sources = inputs.iter().map(|i| &i.source).chain([&self.source]);
        let followed = self.stage.followed().into_iter();
        let spools = followed.flat_map(followed::Followed::spools);
        for spool in sources.filter_map(Source::spool).chain(spools) {
            let _ = std::fs::remove_file(spool);
        }
        if let Stage::Saved(saved) = &self.stage {
            saved.again.remove_spools();
        }
    }

    /// The recording a Save under way wrote, opened, once it has; a Save that failed says why on
    /// the toolbar's line.
    pub fn poll_save(&mut self) -> Option<Written> {
        let shaping = self.stage.shaping_mut()?;
        match shaping.poll_save()? {
            Ok(written) => Some(written),
            Err(why) => {
                shaping.problem = Some(why);
                None
            }
        }
    }

    /// The capture is shaped, and what Save would write isn't the capture as converted.
    pub fn capture_changed(&self) -> bool {
        self.stage.shaping().is_some_and(Shaping::changed)
    }

    /// The capture to convert again with the channels `adding`.
    pub fn again(&self, adding: Adding) -> Option<Again> {
        let mut first = self.stage.shaping()?.first()?.clone();
        first.added = adding;
        let Source::Converted(converted) = &self.source else {
            return None;
        };
        Some(Again {
            first,
            beside: converted.beside.clone(),
            carrying: self.carried(),
        })
    }

    /// Stands as `shown` does, the same capture this was converted again from to add a channel:
    /// its list and shape, the rows' order, heights and scales, the window, the selection and the
    /// cursors.
    pub fn take_over(&mut self, ctx: &egui::Context, shown: &mut Capture) {
        let (Some(shaping), Some(was)) = (self.stage.shaping_mut(), shown.stage.shaping()) else {
            return;
        };
        let taken = shaping.take_over(was);
        let now = |c: usize| {
            let name = &shown.channels.get(c)?.name;
            self.channels.iter().position(|i| i.name == *name)
        };
        self.order = taken.iter().map(|&(c, _)| c).collect();
        let rest = (0..self.channels.len()).filter(|c| !taken.iter().any(|(t, _)| t == c));
        self.order.extend(rest);
        let traces: Vec<TraceState> = (shown.traces.iter())
            .filter_map(|t| {
                Some(TraceState {
                    channel: now(t.channel)?,
                    y: t.y,
                })
            })
            .collect();
        let heights = (shown.state.heights.iter())
            .filter_map(|(&c, &h)| Some((now(c)?, h)))
            .collect();
        self.state = shown.state.clone();
        self.state.heights = heights;
        self.traces = traces;
        self.lanes.clear();
        for c in 0..self.channels.len() {
            self.set_shown(c, taken.contains(&(c, true)));
        }
        self.cursors = std::mem::take(&mut shown.cursors);
        self.tabs = shown.tabs;
        self.annotating.editor_open = shown.annotating.editor_open;
        if self.annotating.editor_open || self.annotating.sidecar.is_some() {
            self.open_document(ctx);
        }
    }

    /// Takes the names, order and decoders of the recording at `path`, once they're read.
    pub fn read_setup(&mut self, ctx: &egui::Context, path: PathBuf) {
        if let Some(shaping) = self.stage.shaping_mut() {
            shaping.read_setup(ctx, path);
        }
    }

    /// A setup read, once it is: the rows in its order, those it hides hidden, and its decoders in
    /// place of the capture's, where it has any that read its channels.
    pub fn poll_setup(&mut self, ctx: &egui::Context) {
        let taken = self.stage.shaping_mut().and_then(Shaping::poll_setup);
        let Some(TakenSetup { rows, decoders }) = taken else {
            return;
        };
        let rest: Vec<usize> = (self.order.iter().copied())
            .filter(|c| !rows.iter().any(|(r, _)| r == c))
            .collect();
        self.order = rows.iter().map(|&(c, _)| c).chain(rest).collect();
        for (channel, shown) in rows {
            self.set_shown(channel, shown);
        }
        if decoders.is_empty() {
            return;
        }
        match Recipe::from_tables(&decoders) {
            Ok(recipe) => {
                self.decoding
                    .start(ctx, &self.source, &self.annotating.viewed, recipe);
                self.write_recipe(ctx, annotations::recipe_text(&decoders));
            }
            Err(why) => self.decoding.problem = Some(why.to_string()),
        }
    }

    /// What a grip, a bar or a key changed of the shape: a row the reader moved takes its place
    /// in the order, and the list follows.
    fn follow_shape(&mut self, change: ShapeChange) {
        if let ShapeChange::Reordered { channel, before } = change {
            self.order.retain(|&c| c != channel);
            let at = before.and_then(|b| self.order.iter().position(|&c| c == b));
            self.order.insert(at.unwrap_or(self.order.len()), channel);
        }
        if let Some(shaping) = self.stage.shaping_mut() {
            shaping.follow(change, &self.order);
        }
    }

    /// Shows or hides `channel`'s row, the rest as they are, in the order.
    fn set_shown(&mut self, channel: usize, shown: bool) {
        if analog(self.channels[channel].kind) {
            self.traces = (self.ordered(analog).into_iter())
                .filter_map(|c| {
                    let now = self.traces.iter().find(|t| t.channel == c).copied();
                    match c == channel {
                        true => shown.then(|| now.unwrap_or_else(|| TraceState::new(c))),
                        false => now,
                    }
                })
                .collect();
        } else {
            self.lanes = (self.ordered(lane).into_iter())
                .filter(|&c| match c == channel {
                    true => shown,
                    false => self.lanes.contains(&c),
                })
                .collect();
        }
    }

    /// The channels `kind` takes, in the rows' order.
    fn ordered(&self, kind: fn(ChannelKind) -> bool) -> Vec<usize> {
        (self.order.iter().copied())
            .filter(|&index| kind(self.channels[index].kind))
            .collect()
    }

    /// This frame's line of the timing log: what the graph drew last, then the panel's reads.
    #[cfg(feature = "figures")]
    pub fn figures_line(&self) -> String {
        match self.reads {
            Some((waiting, lines)) => format!("{} ; {waiting} {lines}", self.drawn),
            None => self.drawn.clone(),
        }
    }

    /// Has the panel as `shown` was left with it, as it gives this capture its place.
    pub fn carry_view(&mut self, shown: &Capture) {
        self.tabs = shown.tabs;
    }

    /// The recording's title, or its file's name where it has none: the details' first row.
    pub fn title(&self) -> &str {
        (self.details.first()).map_or("", |(_, title)| title.as_str())
    }

    /// Whether every trace keeps its values fitted (View → Keep values fitted).
    pub fn fitted(&self) -> bool {
        self.fitted
    }

    /// On, every trace fits the values in view, and no scale takes a gesture; off, the gestures
    /// come back and each trace stays fitted until the reader moves it.
    pub fn keep_fitted(&mut self, on: bool) {
        self.fitted = on;
        if on {
            for trace in &mut self.traces {
                trace.y = Y::Fit;
            }
        }
    }

    /// Home fits the capture and each trace's whole range where nothing drawn before took it:
    /// called after the capture is drawn, so a focused value scale or plot takes it first, and the
    /// graph takes it for the next frame. A text field with the focus keeps it for its caret.
    pub fn home(&mut self, ctx: &egui::Context) {
        if !ctx.text_edit_focused() && keys::APP.take(ctx, keys::ANYWHERE, keys::WHOLE) {
            self.press = Some(egui::Key::Home);
            ctx.request_repaint();
        }
    }

    pub fn failure(&self) -> Option<String> {
        let stopped = || self.stage.followed()?.stopped().map(str::to_owned);
        (self.stage.shaping().and_then(|s| s.problem.clone()))
            .or_else(stopped)
            .or_else(|| {
                self.viewer
                    .failure()
                    .map(|why| format!("Data did not load: {why}"))
            })
            .or_else(|| self.navigating.problem.clone())
            .or_else(|| Some(self.unseen()?.problem()?.to_owned()))
            .or_else(|| self.folding.problem.clone())
            .or_else(|| {
                self.decoding
                    .problem
                    .as_ref()
                    .map(|p| format!("Decoders: {p}"))
            })
            .or_else(|| {
                let (decode, _) = self.decoding.decode.as_ref()?;
                (decode.failure().or_else(|| decode.left_out()))
                    .map(|problem| format!("Decoders: {problem}"))
            })
    }

    /// The sidecar's problems on one line.
    #[cfg(test)]
    pub fn annotation_failure(&self) -> Option<String> {
        let p = self.annotating.problems.as_ref()?;
        let path = p.path.display();
        Some(format!(
            "Could not load annotations from {path}: {}",
            p.lines.join("; ")
        ))
    }

    /// `Annotating::refuse`, with `opened`'s sidecar.
    pub fn refuse_sidecar(&mut self, opened: &mut Capture) -> bool {
        self.annotating.refuse(&mut opened.annotating)
    }

    /// The box of the sidecar's problems, where it has any, until closed.
    pub fn sidecar_problems(&mut self, ui: &mut egui::Ui) {
        self.annotating.show_problems(ui);
    }

    #[cfg(test)]
    pub fn sidecar_path(&self) -> Option<&std::path::Path> {
        self.annotating
            .sidecar
            .as_ref()
            .map(|sidecar| sidecar.path.as_path())
    }

    pub fn enable_export(&mut self, enabled: bool) {
        if let Some((_, state)) = &mut self.decoding.decode {
            state.panel.enable_export(enabled);
        }
    }

    /// The decoders its tables may name are `registry`'s.
    pub fn take_registry(&mut self, registry: &Arc<Registry>) {
        self.decoding.take_registry(registry);
    }

    /// Whether the reader asked to load a module of decoders since the last call.
    pub fn take_module_asked(&mut self) -> bool {
        (self.decoding.decode.as_mut()).is_some_and(|(_, state)| state.take_module_asked())
    }

    /// Says in the decoder dialog what came of the module named `file`.
    pub fn module_loaded(&mut self, file: &str, gave: Result<Vec<String>, String>) {
        if let Some((_, state)) = &mut self.decoding.decode {
            state.module_loaded(file, gave);
        }
    }

    pub fn take_export(&mut self) -> Option<Export> {
        self.decoding.decode.as_mut()?.1.panel.take_export()
    }

    /// Why there's nothing to take a picture of, where there isn't.
    pub fn unpictured(&self) -> Option<&'static str> {
        self.nothing_shown().then_some(NO_CHANNEL)
    }

    /// Why Export… has nothing to write, where it hasn't.
    pub fn unexported(&self) -> Option<&'static str> {
        if self.stage.shaping().is_some() {
            Some(UNSAVED)
        } else if self.stage.followed().is_some() {
            Some(UNFINISHED)
        } else {
            (self.traces.is_empty() && self.lanes.is_empty()).then_some(NO_CHANNEL)
        }
    }

    /// Export…'s form for what the view shows, opened by `opener`.
    pub fn export_form(&self, opener: egui::Id) -> export_form::Form {
        let shown: Vec<String> = (self.order.iter())
            .filter(|&&c| self.lanes.contains(&c) || self.traces.iter().any(|t| t.channel == c))
            .map(|&c| self.channels[c].name.clone())
            .collect();
        let hidden = self.channels.len() - shown.len();
        // A persistence view shows no one span of the recording.
        let timeline = self.folding.persistence.is_none();
        let window = (self.state.window).resolve(Some(&(0..self.length)), None);
        let selection = (self.state.selection.clone()).filter(|s| timeline && !s.is_empty());
        let screen = timeline.then_some(window);
        export_form::Form::new(
            self.source.clone(),
            shown,
            hidden,
            screen,
            selection,
            opener,
        )
    }

    /// No plot is drawn. A persistence view shows its table's channels, whichever the reader chose.
    fn nothing_shown(&self) -> bool {
        self.traces.is_empty() && self.lanes.is_empty() && self.folding.persistence.is_none()
    }

    /// Draws the plot in `ui`, and gives the graph, where there is one. `tab` is the panel's, open
    /// beside it or over it.
    fn show(
        &mut self,
        ui: &mut egui::Ui,
        palette: &Palette,
        tab: Option<Tab>,
    ) -> Option<egui::Response> {
        self.watch_busy(ui.ctx());
        if let Some(shaping) = self.stage.shaping() {
            self.decoding
                .take_shape(ui.ctx(), shaping, self.channels.len());
        }
        // With no channel shown there is no graph to take it.
        let press = self.press.take();
        if self.nothing_shown() {
            self.cursors.poll();
            ui.centered_and_justified(|ui| ui.label("Choose a channel to display."));
            return None;
        }
        let hidden = match self.folding.persistence {
            Some(_) => 0,
            None => (0..self.channels.len())
                .filter(|&c| self.saves(c) && !self.shows(c))
                .count(),
        };
        let whole = ui.available_height();
        self.decoding.record_line(ui, palette, hidden);
        let has_trace = !self.traces.is_empty();
        let strip_space = if has_trace {
            STRIP_HEIGHT + ui.spacing().item_spacing.y
        } else {
            0.0
        };
        let height = (ui.available_height() - strip_space).max(0.0);
        let around = whole - ui.available_height() + strip_space + 2.0 * MARGIN;
        let ground = ui.painter().add(egui::Shape::Noop);
        // The graph takes the wheel over its plot for time; over the names column the wheel
        // scrolls the rows (`scroll_names`), and so does the scrollbar.
        let plot = egui::ScrollArea::both()
            .id_salt(self.path())
            .max_height(height)
            .auto_shrink([true, false])
            .scroll_source(egui::scroll_area::ScrollSource::SCROLL_BAR)
            .show(ui, |ui| {
                let tracks = self
                    .decoding
                    .decode
                    .as_ref()
                    .map_or(0.0, |(d, _)| d.tracks_height());
                let place = match tracks > 0.0 {
                    true => Place::Host {
                        drawn: tab == Some(Tab::Decoders),
                    },
                    false => Place::Nowhere,
                };
                let typed = self.stage.shaping().map(Shaping::names).unwrap_or_default();
                let names: Vec<(usize, &str)> =
                    typed.iter().map(|(c, n)| (*c, n.as_str())).collect();
                let mut graph =
                    Graph::traces(&self.viewer, &mut self.state, palette, &mut self.traces)
                        .lanes(&self.lanes)
                        .order(&self.order)
                        .cursors(&mut self.cursors)
                        .press(press)
                        .motion(escapement_tickwave_desktop::motion(ui.ctx()))
                        .window_statistics(false)
                        .value_gestures(!self.fitted)
                        .persistence(self.folding.persistence.as_deref())
                        .grips(!self.picture.next())
                        .follow_zoomed(false);
                if let Some(shaping) = self.stage.shaping_mut() {
                    graph = graph.shaping(&mut shaping.shape).names(&names);
                }
                graph = graph.lanes_fill(height - tracks);
                if has_trace {
                    graph = graph.height(height - tracks);
                }
                // While the form is open, the lane stays, saying so where it holds nothing. Closed,
                // it stays while the annotations hold any: `Notes::Annotated` alone keeps its first
                // layout's decision, so a capture opened with none would lose the lane as the form
                // that gave it its first note closes.
                if self.annotating.editor_open {
                    graph = graph.notes(Notes::Always).empty_notes(EMPTY_LANE);
                } else if self.navigating.navigation.annotated() {
                    graph = graph.notes(Notes::Always);
                }
                self.keeps = around + graph.round_rows(ui.ctx()) + ROWS_LEAST;
                let response = if let Some((decode, state)) = &mut self.decoding.decode {
                    ui.add(graph.decoded(decode, state).panel(place))
                } else {
                    ui.add(graph)
                };
                self.right_clicked(&response);
                let shown = Graph::shown(&response);
                self.folding.folded = shown.as_ref().and_then(|s| s.persistence.clone());
                self.last_trim = shown.as_ref().and_then(|s| s.last_trim);
                if let Some(shown) = shown {
                    scroll_names(ui, &shown);
                    if let Some(change) = shown.shape_change {
                        self.follow_shape(change);
                    }
                    if let Some(note) = &shown.clicked_note {
                        self.navigating
                            .show(&mut self.state, &note.id, None, self.length);
                        self.bring(ui.ctx(), Tab::Annotations);
                        // While editing, the form takes it, asking first where it has changes.
                        if self.annotating.editor_open {
                            self.annotating.editing.pick_id(&note.id, false);
                        }
                    }
                    #[cfg(feature = "figures")]
                    {
                        use std::fmt::Write as _;
                        let w = &shown.window;
                        self.drawn = format!("{}..{}", w.start, w.end);
                        for (_, (lo, hi)) in &shown.traces {
                            let _ = write!(self.drawn, " {lo}..{hi}");
                        }
                        // Where a driver points: the plot's span across, and the graph's top
                        // and foot.
                        let r = response.rect;
                        let (p, top, foot) = (&shown.plot, r.top(), r.bottom());
                        let _ = write!(self.drawn, " ; {} {} {top} {foot}", p.start, p.end);
                    }
                }
                response
            });
        let picked = (self.decoding.decode.as_mut()).is_some_and(|(_, state)| state.take_picked());
        if picked {
            self.bring(ui.ctx(), Tab::Decoders);
        }
        // Under a persistence view the strip keeps its room: it moves the timeline's window.
        match (has_trace, self.folding.persistence.is_some()) {
            (true, false) => {
                let overview =
                    ui.add(Strip::new(&self.viewer, &mut self.state, palette).height(STRIP_HEIGHT));
                let edge = egui::Stroke::new(1.0, palette.hair);
                ui.painter()
                    .rect_stroke(overview.rect, 0.0, edge, egui::StrokeKind::Inside);
            }
            (true, true) => {
                ui.allocate_space(egui::vec2(ui.available_width(), STRIP_HEIGHT));
            }
            (false, _) => {}
        }
        // The graph and the tracks under it, as far as the window shows them.
        let tracks = match (&self.decoding.decode, &self.folding.persistence) {
            (Some((decode, _)), None) => decode.tracks_height(),
            _ => 0.0,
        };
        let shown = Graph::shown(&plot.inner);
        if let Some(shown) = &shown {
            let at = shown.ground.with_max_y(plot.inner_rect.bottom());
            ui.painter().set(ground, look::sheet(palette, at));
        }
        let mut drawn =
            (shown.filter(|s| s.persistence.is_none())).map_or(plot.inner.rect, |s| s.picture);
        drawn.max.y += tracks;
        (self.picture).drawn(ui.ctx(), drawn.intersect(plot.inner_rect));
        Some(plot.inner)
    }

    /// The recording's channels under the names their rows show: a name typed for one counts before
    /// Save writes it.
    fn named(&self) -> Cow<'_, [ChannelInfo]> {
        let typed = self.stage.shaping().map(Shaping::names).unwrap_or_default();
        let mut channels = Cow::Borrowed(&self.channels[..]);
        for (c, name) in typed {
            if channels[c].name != name {
                channels.to_mut()[c].name = name;
            }
        }
        channels
    }
}

#[cfg(test)]
mod tests;
