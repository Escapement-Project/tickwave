use std::ops::Range;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use eframe::egui;
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_egui::panel::{Export, Panel};
use escapement_tickwave_egui::view::format::annotations::{self, Analysis, MeasureKind};
use escapement_tickwave_egui::view::format::mapping::Mapping;
use escapement_tickwave_egui::view::format::model::Ratio;
use escapement_tickwave_egui::view::persistence::readout_words;
use escapement_tickwave_egui::view::readouts::{
    Measure, Reading, format_interval, format_rate, measure_reading,
};
use escapement_tickwave_egui::view::shape::ChannelShape;
use escapement_tickwave_egui::view::{Answer, Cache, ChannelInfo, ChannelKind, Error, Recording};
use escapement_tickwave_egui::{
    Cursors, Decode, DecodeOptions, DecodeState, Folded, Graph, Notes, Palette, Place, ShapeChange,
    Shown, Step, Strip, TraceState, UNDER, ViewState, Viewer, ViewerOptions, Window, Y,
};

use crate::annotation_edit::{self, EDITOR_WIDTH, Editing, Landed};
use crate::capture_list::{First, Pressed, Saved, Shaping, TableFields};
use crate::convert::Progress;
use crate::explain::Failure;
use crate::facts;
use crate::lines::{Line, NONE, WAITING, figures, live, words};
use crate::measurements::{self, MOST, Measurements};
use crate::merge::{Input, Merging, stem_of};
use crate::navigation::{self, Destination, DestinationRequest, Navigation, OpenAt};
use crate::save::{Carry, Carrying, MergePlan, Written};
use crate::sidecar::Sidecar;
use crate::source::{Hand, Loaded, Source};
use crate::stepper::{self, Go, Stepper};

const STRIP_HEIGHT: f32 = 64.0;
const DECODE_PANEL_WIDTH: f32 = 360.0;
const DECODE_CACHE_BYTES: usize = 64 << 20;
/// The View menu's items: each with the key it presses for the plot, and how the menu shows it.
const VIEW: [(&str, egui::Key, &str); 3] = [
    ("Fit the whole capture", egui::Key::Home, "Home"),
    ("Zoom in", egui::Key::ArrowUp, "↑"),
    ("Zoom out", egui::Key::ArrowDown, "↓"),
];
/// The keys that move a grip or a trim bar of a shaped capture's rows while held.
const SHAPING_KEYS: [egui::Key; 4] = [
    egui::Key::ArrowLeft,
    egui::Key::ArrowRight,
    egui::Key::Home,
    egui::Key::End,
];
/// The Fit item's words while a persistence view shows: the web view's.
const FIT_AROUND: &str = "Fit the window around each occurrence";
/// The picker's words while no persistence view shows, and its first item's.
const PERSISTENCE: &str = "Persistence";
const NO_TABLE: &str = "None";
/// What the picker is, as a screen reader names it: the web's label for its select.
const PICKER_NAME: &str = "Persistence view";
/// The most the picker takes across, for a table whose label is long.
const PICKER_MOST: f32 = 240.0;

pub struct Capture {
    /// What its bytes are read from, and where it stands among the files.
    pub source: Source,
    /// A capture converted as it opened, while it is shaped: the list that describes it and what
    /// its conversion found.
    pub shaping: Option<Shaping>,
    /// A recording Save wrote from a shaped capture, which Shape again puts away for it.
    pub saved: Option<Saved>,
    /// The recordings this one merged as they were added: a merge being made, not saved yet.
    pub merging: Option<Merging>,
    /// The sidecar Save carried into this recording from the capture it was written from, saved
    /// nowhere yet: the document opens with it over a new sidecar's text.
    carried_in: Option<String>,
    viewer: Arc<Viewer>,
    state: ViewState,
    cursors: Cursors,
    measurements: Measurements,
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
    sidecar: Option<Arc<Sidecar>>,
    /// Save writes the sidecar where it stands: one read from disk, or beside a local recording.
    /// Otherwise the editor's first Save asks where.
    placed: bool,
    /// When the viewer last went busy, in input time, while it stays so.
    busy_since: Option<f64>,
    /// The sidecar that didn't resolve, the capture shown without it.
    sidecar_problems: Option<SidecarProblems>,
    /// The measure reading of the annotation the Annotations panel shows.
    measure: measurements::Read<MeasureAsk, Result<Option<Reading>, Error>>,
    decode_problem: Option<String>,
    decode: Option<(Decode, DecodeState)>,
    /// The decode's record line has been shown: its row stays until another decode starts, so
    /// nothing moves under the reader as it comes and goes.
    record_shown: bool,
    navigation: Navigation,
    /// The toolbar's stepper, through one kind of annotation or the selected decoded item's kind.
    stepper: Stepper,
    /// The annotation editor is open beside the plot.
    editor_open: bool,
    /// The sidecar document the editor edits, kept while it is closed.
    editing: Editing,
    /// The decoders as last bound or written into the document: a change the reader makes in
    /// the decoder dialog differs from it, and goes into the document's `[[decode]]` tables.
    recipe: Recipe,
    /// The sidecar the viewer reads now, which the decode's opener reads each time it opens the
    /// recording: a decode bound again in place takes the document's text as it is then.
    viewed: Arc<Mutex<Option<Arc<Sidecar>>>>,
    /// The shape the decode's opener reads the recording with each time it opens it, by channel
    /// index: the shaped capture's, once it settles (`shape_decode`). A name typed in the list
    /// renames nothing in the recording, so a channel keeps its shape.
    decoded_shape: Arc<Mutex<Vec<ChannelShape>>>,
    /// How many decodes have started, or started again in place.
    #[cfg(test)]
    starts: usize,
    /// An annotation or a citation asked for by ID (`--at`, the panel's Go), shown once the
    /// catalog is read.
    target: Option<String>,
    citation: Option<String>,
    /// `--at`'s target opens in the window `--window` gave: the next framing keeps the window.
    keep_window: bool,
    navigation_problem: Option<String>,
    length: i64,
    /// A key the View menu or Home pressed for the plot, which the graph takes as it next draws.
    press: Option<egui::Key>,
    /// View → Keep values fitted: every trace fits the values in view, and no scale takes a
    /// gesture.
    fitted: bool,
    /// The recording's details, a label and a value a row, worked out as it opened.
    details: Vec<(String, String)>,
    /// The persistence views the sidecar declares, each its id and label, in file order: read as
    /// the capture opens and each time the viewer takes another sidecar.
    tables: Vec<(String, String)>,
    /// The persistence view shown in the graph's place, by its id.
    persistence: Option<String>,
    /// Why the persistence view asked for doesn't show: the sidecar has no such table.
    persistence_problem: Option<String>,
    /// What the persistence view drew last: its marks, for the readout.
    folded: Option<Folded>,
    /// View → Recording details: the details' panel is shown.
    details_open: bool,
    /// What the graph drew last, for the timing log: the window, each trace's value range and
    /// where the plot lies.
    #[cfg(feature = "figures")]
    drawn: String,
    /// With the Measurements panel open this frame, how many of its lines wait for a read and how
    /// many it shows, for the timing log.
    #[cfg(feature = "figures")]
    reads: Option<(usize, usize)>,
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

/// The details' rows whose values are figures alone, set in the figures font.
const FIGURES: [&str; 4] = ["Length", "One tick", "Size", "Content id"];

/// A details row's value, in the figures font where it is figures alone.
fn detail(label: &str, value: &str, palette: &Palette) -> egui::RichText {
    let text = egui::RichText::new(value);
    match FIGURES.contains(&label) {
        true => text.font(palette.figures.clone()),
        false => text,
    }
}

/// The lane's words while editing where no annotation lies on a channel shown: the web's
/// `EMPTY_LANE`.
const EMPTY_LANE: &str = "No annotations on the channels shown";
/// Why Edit is off on a merge being made, which the page hides its editor's control for.
pub const MERGE_UNEDITED: &str =
    "A merge being made has no annotations to edit: Save it, then edit the recording Save writes.";

/// The web's lead over a sidecar's problems.
const PROBLEMS_LEAD: &str =
    "The sidecar has problems, so the recording shows without its annotations:";
/// The lead over the problems of a sidecar opened over the capture shown, which keeps its own.
const REFUSED_LEAD: &str = "The sidecar has problems, so it wasn't opened:";
/// The most the problems' list takes of the window's height; past it, it scrolls.
const PROBLEMS_HEIGHT: f32 = 96.0;

/// A sidecar that didn't resolve: where it is, a line a problem, the lead over them, and whether
/// its box is shown.
struct SidecarProblems {
    path: PathBuf,
    lines: Vec<String>,
    lead: &'static str,
    shown: bool,
}

/// A measure to read: a digital channel's edges over a span.
#[derive(Clone, PartialEq)]
struct MeasureAsk {
    channel: usize,
    span: Range<i64>,
    what: Measure,
}

/// A measure's reading, as the web's insets read it: the span's edges and gaps, to the digit of
/// the channel's source's tick.
fn read_measure(
    r: &Recording,
    ask: &MeasureAsk,
    cancel: &AtomicBool,
) -> Result<Option<Reading>, Error> {
    let MeasureAsk {
        channel,
        span,
        what,
    } = ask;
    let (level, ticks) = r.edges(*channel, span.start, span.end, cancel)?;
    let gaps = r.gap_ends(*channel, span.clone(), cancel)?;
    let step = r.mapping(*channel).map_or(Ratio::ONE, |m| m.m());
    Ok(measure_reading(
        *what,
        level,
        &ticks,
        &gaps,
        r.timebase(),
        step,
    ))
}

/// A measure's name in the panel's line: "rate of SWCLK".
fn measure_word(what: Measure) -> &'static str {
    match what {
        Measure::Rate => "rate",
        Measure::Period => "period",
        Measure::Duration => "duration",
    }
}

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
            placed,
        } = Hand::load(hand, &source);
        let problems = |path: PathBuf, lines| {
            Some(SidecarProblems {
                path,
                lines,
                lead: PROBLEMS_LEAD,
                shown: true,
            })
        };
        let (viewer, sidecar, sidecar_problems) = match loaded {
            Ok(Some(sidecar)) => {
                match open(Some(&sidecar)) {
                    Ok(viewer) => (Ok(viewer), Some(Arc::new(sidecar)), None),
                    Err(Error::Annotations(problem)) => {
                        let viewer = open(None);
                        // `open_annotated` joins the problems on one line; `check_sidecar` gives
                        // one a line.
                        let check = (viewer.as_ref().ok()).map(|v| {
                            v.recording(|r| r.check_sidecar(&sidecar.hand, &sidecar.included()))
                        });
                        let lines = match check {
                            Some(Err(Error::Annotations(list))) => {
                                list.lines().map(str::to_owned).collect()
                            }
                            _ => vec![problem],
                        };
                        (viewer, None, problems(sidecar.path.clone(), lines))
                    }
                    Err(error) => (Err(error), None, None),
                }
            }
            Ok(None) => (open(None), None, None),
            Err(error) => (open(None), None, problems(problem_path, vec![error])),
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
        let (state, channels, traces, lanes, order) = viewer.recording(|recording| {
            let channels = recording.channels().to_vec();
            let stored = recording.stored_view().ok().flatten();
            let listed: Vec<_> = (0..channels.len()).collect();
            let visible = stored
                .as_ref()
                .and_then(|view| view.channels.as_ref())
                .map_or_else(
                    || listed.clone(),
                    |names| {
                        names
                            .iter()
                            .filter_map(|name| recording.channel(name))
                            .collect()
                    },
                );
            let mut order = visible.clone();
            order.extend(listed.iter().filter(|index| !visible.contains(index)));
            let traces = (visible.iter().copied())
                .filter(|&index| analog(channels[index].kind))
                .map(TraceState::new)
                .collect();
            let lanes = (visible.into_iter())
                .filter(|&index| lane(channels[index].kind))
                .collect();

            let mut state = ViewState::default();
            if let Some(view) = stored.filter(|view| view.start.is_some() || view.end.is_some()) {
                state.window =
                    Window::At(view.start.unwrap_or(0)..view.end.unwrap_or(recording.length()));
            }
            (state, channels, traces, lanes, order)
        });

        let (recipe, decode_problem) = viewer.recording(|r| match r.analyses() {
            Ok((tables, mut problems)) => {
                let recipe = Recipe::from_tables(&tables).unwrap_or_else(|error| {
                    problems.push(error.to_string());
                    Recipe::default()
                });
                (recipe, (!problems.is_empty()).then(|| problems.join("; ")))
            }
            Err(error) => (Recipe::default(), Some(error.to_string())),
        });
        let details = viewer.recording(|r| facts::rows(&facts::describe(r, &name, Some(size))));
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
            source,
            shaping: None,
            saved: None,
            merging: None,
            carried_in: None,
            placed,
            busy_since: None,
            viewer: Arc::new(viewer),
            state,
            cursors: Cursors::default(),
            measurements: Measurements::default(),
            timebase,
            cursor_step,
            steps,
            channels,
            traces,
            lanes,
            order,
            sidecar: sidecar.clone(),
            sidecar_problems,
            measure: Default::default(),
            decode_problem,
            decode: None,
            record_shown: false,
            navigation: Navigation::default(),
            stepper: Stepper::default(),
            editor_open: false,
            editing: Editing::Idle,
            recipe: Recipe::default(),
            viewed: Arc::new(Mutex::new(sidecar)),
            decoded_shape: Arc::default(),
            #[cfg(test)]
            starts: 0,
            target: None,
            citation: None,
            keep_window: false,
            navigation_problem: None,
            length,
            press: None,
            fitted: false,
            details,
            details_open: false,
            tables: Vec::new(),
            persistence: None,
            persistence_problem: None,
            folded: None,
            #[cfg(feature = "figures")]
            drawn: String::new(),
            #[cfg(feature = "figures")]
            reads: None,
        };
        if !recipe.analyses.is_empty() {
            capture.start_decode(ctx, recipe);
        }
        capture.read_tables();
        // The catalog the stepper and the Annotations panel read, on a worker from the first
        // frame.
        capture.navigation.load(ctx, Arc::clone(&capture.viewer));
        // For the timing harness: the panel open from the first frame.
        #[cfg(feature = "figures")]
        if std::env::var_os("TICKWAVE_FIGURES_MEASUREMENTS").is_some() {
            capture.measurements.open = true;
        }
        Ok(capture)
    }

    pub fn open_at(&mut self, target: OpenAt) {
        if let Some(window) = target.window {
            match navigation::window_ticks(window, self.viewer.recording(|r| r.timebase())) {
                Ok(window) => {
                    self.state.window = Window::At(window);
                    self.keep_window = target.id.is_some();
                }
                Err(problem) => self.navigation_problem = Some(problem),
            }
        }
        if let Some(id) = target.id {
            self.target = Some(id);
        }
        if let Some(id) = target.persistence {
            self.show_table(Some(id));
        }
    }

    /// The persistence views the sidecar the viewer reads declares, read again: where the one
    /// shown is gone, the rows show again and the toolbar's line says why.
    fn read_tables(&mut self) {
        let channels = &self.channels;
        let label = |t: &escapement_tickwave_egui::view::persistence::Persistence| {
            // As the web's `tableLabel`: its own, else every trace's channel joined.
            t.label().map(str::to_owned).unwrap_or_else(|| {
                (t.traces().iter())
                    .filter_map(|tr| channels.get(tr.channel()).map(|c| c.name.as_str()))
                    .collect::<Vec<_>>()
                    .join(" / ")
            })
        };
        let read = self.viewer.recording(|r| r.persistences());
        self.tables = (read.unwrap_or_default().iter())
            .map(|t| (t.id().to_owned(), label(t)))
            .collect();
        self.show_table(self.persistence.clone());
    }

    /// Shows the persistence view `id` in the graph's place, or the rows with None; one the
    /// sidecar doesn't declare shows the rows, and the toolbar's line says so.
    fn show_table(&mut self, id: Option<String>) {
        self.persistence_problem = None;
        self.persistence = match id {
            Some(id) if !self.tables.iter().any(|(t, _)| *t == id) => {
                self.persistence_problem = Some(format!(
                    "Persistence: the sidecar has no [[persistence]] table {id:?}"
                ));
                None
            }
            id => id,
        };
        if self.persistence.is_none() {
            self.folded = None;
        }
    }

    /// The persistence view shown, by its table's id.
    #[cfg(test)]
    pub fn persistence(&self) -> Option<&str> {
        self.persistence.as_deref()
    }

    /// Shows the persistence view `shown` shows, for Open annotations…: a sidecar opened over the
    /// capture keeps the table where it still declares it.
    pub fn carry_table(&mut self, shown: &Capture) {
        self.show_table(shown.persistence.clone());
    }

    fn focus_span(&mut self, span: std::ops::Range<i64>) {
        if !self.keep_window {
            self.state.window = Window::At(navigation::around(span, self.length));
        }
        self.keep_window = false;
    }

    pub fn poll_navigation(&mut self) {
        self.navigation.poll();
        self.navigation
            .sync_aliases(self.decode.as_ref().map(|(decode, _)| decode));
        if let Some(id) = self.target.take() {
            match self.navigation.locate(&id) {
                // An annotation, which locating selects in the panel.
                Some(Ok(to)) if self.navigation.selected_id().as_deref() == Some(id.as_str()) => {
                    // Here the line holds only this request's own problem, why `--window`
                    // couldn't be taken, and it stays; the panel's Go clears the line as it asks.
                    let problem = self.navigation_problem.take();
                    self.show_annotation(&id, Some(to));
                    self.navigation_problem = problem;
                }
                // A decoded item's citation that no annotation names.
                Some(Ok(to)) => {
                    self.stepper.show(&self.navigation, &id);
                    if let Destination::Citation(citation) = to {
                        self.citation = Some(citation);
                    }
                }
                Some(Err(problem)) => {
                    self.navigation_problem = Some(problem);
                    self.keep_window = false;
                }
                None => self.target = Some(id),
            }
        }
        let Some(citation) = &self.citation else {
            return;
        };
        let result = match &mut self.decode {
            Some((decoder, state)) => decoder.select_citation(state, citation),
            None => Err("The capture has no active decoder for this citation.".into()),
        };
        match result {
            Ok(Some(span)) => {
                self.citation = None;
                self.focus_span(span);
            }
            Err(error) => {
                self.navigation_problem = Some(format!("Could not find {citation:?}: {error}"));
                self.citation = None;
                self.keep_window = false;
            }
            Ok(None) => {}
        }
    }

    /// The editor beside the plot, and the document's changes as they land, which the viewer
    /// already reads: the catalog the stepper and the Annotations panel read is read again, and a
    /// decode binds again where the decoded items' aliases changed. The decoders as the reader
    /// changed them go into the document, read first where it isn't. Called every frame, the
    /// editor open or not.
    pub fn editor_panel(
        &mut self,
        ui: &mut egui::Ui,
        frame: Option<&eframe::Frame>,
        palette: &Palette,
    ) {
        self.take_recipe(ui.ctx());
        if let Some(shaping) = &self.shaping {
            let moves = (shaping.shape.moves().into_iter())
                .filter_map(|(c, d)| Some((self.channels.get(c)?.name.clone(), d)))
                .collect();
            self.editing.shaped(moves);
        }
        match self.editing.poll(ui.ctx()) {
            Some(Landed::Shown { aliases }) => {
                self.navigation.reload(ui.ctx(), Arc::clone(&self.viewer));
                self.read_tables();
                *self.viewed() = self.read_sidecar();
                if aliases {
                    self.restart_decode();
                }
            }
            Some(Landed::Discarded { aliases, tables }) => {
                self.carried_in = None;
                self.navigation.reload(ui.ctx(), Arc::clone(&self.viewer));
                self.read_tables();
                *self.viewed() = self.read_sidecar();
                self.take_back_decoders(ui.ctx(), aliases, &tables);
            }
            Some(Landed::Saved(sidecar)) => {
                self.carried_in = None;
                self.sidecar = Some(sidecar);
                self.placed = true;
                *self.viewed() = self.read_sidecar();
            }
            None => {}
        }
        if let Some(show) = self.editing.take_show() {
            self.show_annotation(&show.id, Some(show.at));
        }
        if !self.editor_open {
            return;
        }
        let plot = annotation_edit::Plot {
            selection: self.state.selection.clone(),
            a: self.cursors.resolved_ticks()[0],
        };
        egui::Panel::right("annotation editor")
            .resizable(false)
            .exact_size(EDITOR_WIDTH)
            .show(ui, |ui| self.editing.show(ui, frame, &plot, palette));
    }

    /// The sidecar the decode's opener reads.
    fn viewed(&self) -> std::sync::MutexGuard<'_, Option<Arc<Sidecar>>> {
        self.viewed.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The sidecar the viewer reads: the document's text where it has changes, else the
    /// capture's own sidecar, or None for the recording's bundled one.
    fn read_sidecar(&self) -> Option<Arc<Sidecar>> {
        (self.editing.document())
            .filter(|d| d.changed())
            .map(|d| d.previewed())
            .or_else(|| self.sidecar.clone())
    }

    /// Where the decoders differ from those last bound or written, their tables go into the
    /// document on its worker, the sidecar read first where it isn't (the web's `takeRecipe`).
    fn take_recipe(&mut self, ctx: &egui::Context) {
        let Some((decode, _)) = &self.decode else {
            return;
        };
        let recipe = decode.recipe();
        if recipe == self.recipe {
            return;
        }
        let text = annotations::recipe_text(&recipe.to_tables());
        self.recipe = recipe;
        self.write_recipe(ctx, text);
    }

    /// The decoders' tables' TOML into the document, or why they can't be written, which the
    /// state line then says: the sidecar read first where it isn't.
    fn write_recipe(&mut self, ctx: &egui::Context, text: Result<String, String>) {
        self.open_document(ctx, None);
        self.editing.take_recipe(ctx, text);
    }

    /// Reads the sidecar into the editor on a worker, where it isn't read or being read; the
    /// document opens on annotation `selected_id`.
    fn open_document(&mut self, ctx: &egui::Context, selected_id: Option<String>) {
        if matches!(self.editing, Editing::Idle | Editing::Failed(_)) {
            self.editing = Editing::open(
                ctx,
                self.source.clone(),
                Arc::clone(&self.viewer),
                self.sidecar.clone(),
                self.channels.clone(),
                selected_id,
                annotation_edit::Mode {
                    placed: self.placed,
                    held: self.shaping.is_some(),
                    carried: self.carried_in.clone(),
                },
            );
        }
    }

    /// After a Discard, the decode takes the decoders the sidecar's `[[decode]]` tables give, none
    /// where it has none, starting again where the reader had changed them; `Capture::recipe`
    /// takes them too, so nothing is written back. Where the decoders are the sidecar's, it
    /// starts again only where the aliases changed, as after any change.
    fn take_back_decoders(&mut self, ctx: &egui::Context, aliases: bool, tables: &[Analysis]) {
        let Some((decode, _)) = &self.decode else {
            return;
        };
        let recipe = Recipe::from_tables(tables).unwrap_or_else(|error| {
            self.decode_problem = Some(error.to_string());
            Recipe::default()
        });
        let bound = decode.recipe();
        if bound != recipe {
            self.start_decode(ctx, recipe);
        } else if aliases {
            self.start_decode(ctx, bound);
        }
    }

    /// Shows annotation `id`, as the web view's `show`, from wherever it was asked: the stepper
    /// takes its kind and place, the Annotations panel selects it, the plot focuses its note, the
    /// problem line clears, and the window goes to `to`, or the decode finds the item an alias
    /// cites there. With no `to` the window stays: a note's click, which the graph has framed.
    fn show_annotation(&mut self, id: &str, to: Option<Destination>) {
        self.stepper.show(&self.navigation, id);
        // Selected already where the panel's pick or locating chose it: selecting again would
        // scroll the list to it.
        if self.navigation.selected_id().as_deref() != Some(id) {
            self.navigation.select_id(id);
        }
        self.state.note = Some(id.to_owned());
        self.navigation_problem = None;
        self.citation = None;
        match to {
            Some(Destination::Marker(span)) => self.focus_span(span),
            Some(Destination::Citation(citation)) => self.citation = Some(citation),
            None => {}
        }
    }

    /// Opens or closes the editor; opening it the first time reads the sidecar on a worker.
    fn toggle_editor(&mut self, ctx: &egui::Context) {
        if self.editor_open {
            self.open_document(ctx, self.navigation.selected_id());
        }
    }

    /// The document has changes not saved, or the shaped capture isn't saved as it stands.
    pub fn unsaved(&self) -> bool {
        self.editing_changed() || self.capture_changed()
    }

    /// The annotation document has changes not saved: on a capture shaped, there are notes or
    /// decoders on it; on a recording, a sidecar carried into it isn't saved yet.
    pub fn editing_changed(&self) -> bool {
        match self.editing.document() {
            Some(d) if d.held() => d.notes() > 0 || !self.recipe.analyses.is_empty(),
            Some(d) => d.changed(),
            None => self.carried_in.is_some(),
        }
    }

    /// This recording opens with `text`, a sidecar Save carried into it from the capture it was
    /// written from: shown from the first frame, beside the recording once saved, and not saved
    /// yet.
    pub fn carry_in(&mut self, text: String) {
        self.sidecar = None;
        self.placed = true;
        self.carried_in = Some(text);
    }

    /// Reads a sidecar carried into the recording into the editor at once, so it counts as not
    /// saved from the first frame on.
    pub fn read_carried(&mut self, ctx: &egui::Context) {
        if self.carried_in.is_some() {
            self.open_document(ctx, None);
        }
    }

    /// The document's save state, where it says anything: "Changes not saved" and the like.
    #[cfg(test)]
    pub fn save_state(&self) -> Option<String> {
        let state = self.editing.document()?.state();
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

    /// Shows `window`, as a pan or a zoom does.
    #[cfg(test)]
    pub fn set_window(&mut self, window: Range<i64>) {
        self.state.window = Window::At(window);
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
        self.start_decode(ctx, recipe);
    }

    /// The span on the axis of the decoded item `citation` names, selected and shown, as `--at`
    /// shows one, once the decode finds it; why it can't where the decode refused.
    #[cfg(test)]
    pub fn decoded_span(&mut self, citation: &str) -> Result<Option<Range<i64>>, String> {
        let (decode, state) = self.decode.as_mut().ok_or("no decode")?;
        let span = decode.select_citation(state, citation)?;
        if let Some(span) = &span {
            self.focus_span(span.clone());
        }
        Ok(span)
    }

    /// The decode and its view's state, and the decoders as last bound or written.
    #[cfg(test)]
    pub fn decoding(&self) -> Option<(&Decode, &DecodeState, &Recipe)> {
        let (decode, state) = self.decode.as_ref()?;
        Some((decode, state, &self.recipe))
    }

    /// How many decodes have started, or started again in place.
    #[cfg(test)]
    pub fn starts(&self) -> usize {
        self.starts
    }

    /// The viewer the graph reads.
    #[cfg(test)]
    pub fn viewer(&self) -> &Viewer {
        &self.viewer
    }

    /// Whether the plot's data is on its way.
    #[cfg(test)]
    pub fn viewer_busy(&self) -> bool {
        self.viewer.busy()
    }

    /// Whether the plot holds an answer to a query, the first frame's data.
    #[cfg(test)]
    pub fn viewer_answered(&self) -> bool {
        self.viewer.answer().is_some()
    }

    /// Whether cursor A is placed, its search for an edge to snap to done.
    #[cfg(test)]
    pub fn placed_a(&self) -> bool {
        self.cursors.resolved_ticks()[0].is_some()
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
        self.busy_since = match (self.viewer.busy(), self.busy_since) {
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

    /// The toolbar's status line where no problem shows: what the navigation is under way with,
    /// else, with the editor closed (open, it says so itself), the save state while there are
    /// changes not saved or why the decoders' change didn't go into the sidecar, else what
    /// reading the annotations left out.
    pub fn status_line(&self) -> Option<String> {
        let unsaved = (self.editing.document())
            .filter(|d| !self.editor_open && (d.changed() || d.unwritten().is_some()))
            .map(|d| d.state());
        (self.navigation_status())
            .or(unsaved)
            .or_else(|| self.left_out_line())
    }

    pub fn annotation_panel(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        if !self.navigation.open {
            return;
        }
        egui::Panel::bottom("annotation navigation")
            .default_size(190.0)
            .resizable(true)
            .size_range(132.0..=(ui.available_height() - 120.0).max(132.0))
            .show(ui, |ui| {
                self.navigation.left_out_ui(ui);
                // The list beside the annotation it shows, each keeping its width.
                let spacing = ui.spacing().item_spacing.x;
                let details = (ui.available_width() * 0.4).clamp(200.0, 520.0);
                let list = (ui.available_width() - details - 2.0 * spacing).max(0.0);
                let mut target = None;
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(list);
                        target = self.navigation.panel(ui);
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        ui.set_width(details);
                        self.annotation_details(ui, palette);
                    });
                });
                match target {
                    Some(DestinationRequest::Destination(to)) => {
                        if let Some(id) = self.navigation.selected_id() {
                            self.show_annotation(&id, Some(to));
                        }
                    }
                    Some(DestinationRequest::Id(id)) => {
                        self.citation = None;
                        self.navigation_problem = None;
                        self.target = Some(id);
                        self.poll_navigation();
                    }
                    None => {}
                }
            });
    }

    /// The annotation the panel shows: its title, its text, and its measure with the reading,
    /// read on a worker.
    fn annotation_details(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let shown = self.navigation.selected();
        let mut ask = None;
        if let Some(shown) = &shown {
            ui.label(egui::RichText::new(shown.title).strong());
            if let Some(text) = shown.text {
                ui.label(text);
            }
        }
        let measured = shown
            .as_ref()
            .and_then(|s| Some((s.id, s.measure.clone()?)));
        if let Some((id, (measure, span))) = measured {
            let channel = (self.channels.iter())
                .position(|c| c.name == measure.channel && c.kind == ChannelKind::Digital);
            match channel {
                Some(channel) => {
                    let what = match measure.what {
                        MeasureKind::Rate => Measure::Rate,
                        MeasureKind::Period => Measure::Period,
                        MeasureKind::Duration => Measure::Duration,
                    };
                    let name = format!("{} of {}:", measure_word(what), measure.channel);
                    ask = Some((
                        MeasureAsk {
                            channel,
                            span,
                            what,
                        },
                        name,
                    ));
                }
                // The web view's words.
                None => {
                    let problem = format!(
                        "annotation {id} measures {}, which is not a digital channel",
                        measure.channel
                    );
                    Line(vec![words(problem)]).show(ui, palette);
                }
            }
        }
        let (ask, name) = ask.unzip();
        let ctx = ui.ctx().clone();
        (self.measure).ask(&ctx, &self.viewer, ask, "tickwave measure", read_measure);
        let Some(name) = name else {
            return;
        };
        let reading = match (&self.measure.answer, &self.measure.problem) {
            (Some(Ok(Some(r))), _) => vec![figures(r.value.clone()), words(r.note.clone())],
            (Some(Ok(None)), _) => vec![figures(NONE)],
            (Some(Err(error)), _) => vec![words(error.to_string())],
            (None, Some(problem)) => vec![words(problem.clone())],
            (None, None) => vec![figures(WAITING)],
        };
        let mut parts = vec![words(name)];
        parts.extend(reading);
        Line(parts).show(ui, palette);
    }

    fn start_decode(&mut self, ctx: &egui::Context, recipe: Recipe) {
        let source = self.source.clone();
        #[cfg(test)]
        let path = self.path();
        let viewed = Arc::clone(&self.viewed);
        let shape = Arc::clone(&self.decoded_shape);
        self.recipe = recipe.clone();
        #[cfg(test)]
        {
            self.starts += 1;
        }
        let decode = Decode::start(
            ctx,
            DecodeOptions::default(),
            registry(),
            recipe,
            move || {
                let recording = Recording::open(source.bytes()?, Cache::new(DECODE_CACHE_BYTES))?;
                // The sidecar the viewer reads as the decode opens, not as it started.
                let sidecar = viewed.lock().unwrap_or_else(|e| e.into_inner()).clone();
                #[cfg(test)]
                tests::opened(&path, sidecar.as_deref());
                let recording = match &sidecar {
                    Some(sidecar) => recording.with_sidecar(&sidecar.hand, &sidecar.included())?,
                    None => recording,
                };
                let shape = shape.lock().unwrap_or_else(|e| e.into_inner()).clone();
                Ok(Arc::new(match shape.is_empty() {
                    true => recording,
                    false => recording.shaped(&shape)?,
                }))
            },
        );
        self.decode = Some((decode, DecodeState::default()));
        self.record_shown = false;
    }

    /// Binds the decode again in place (`Decode::restart`): its opener reads the sidecar and the
    /// shape as they are now, and the panel, the dialog and what the decode started with stay. The
    /// item selected stays where the recording opened now holds it.
    fn restart_decode(&mut self) {
        if let Some((decode, state)) = &mut self.decode {
            #[cfg(test)]
            {
                self.starts += 1;
            }
            decode.restart(state);
        }
    }

    /// The decode reads the shaped capture as Save's recording holds it: where the shape differs
    /// from the one it read with, it binds again with it, but not while a drag is under way or a
    /// key that moves a grip or a trim bar is held. A drag or a held key restarts it once, as it
    /// ends, wherever the focus is by then, and a typed Time as it lands.
    fn shape_decode(&mut self, ctx: &egui::Context) {
        let Some(shaping) = &self.shaping else {
            return;
        };
        let mut shape = shaping.as_saved();
        shape.retain(|s| s.channel < self.channels.len());
        let held = ctx.dragged_id().is_some()
            || ctx.input(|i| SHAPING_KEYS.iter().any(|&k| i.key_down(k)));
        let mut read = self.decoded_shape.lock().unwrap_or_else(|e| e.into_inner());
        if held || *read == shape {
            return;
        }
        *read = shape;
        drop(read);
        self.restart_decode();
    }

    pub fn controls(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        ui.menu_button("Channels", |ui| {
            egui::ScrollArea::vertical()
                .max_height(280.0)
                .show(ui, |ui| {
                    let (trace_order, lane_order) = (self.ordered(analog), self.ordered(lane));
                    if !trace_order.is_empty() {
                        ui.label("Analog and derived traces");
                        self.traces = trace_order
                            .iter()
                            .filter_map(|&index| {
                                let shown = self.traces.iter().find(|row| row.channel == index);
                                let mut visible = shown.is_some();
                                ui.checkbox(&mut visible, &self.channels[index].name);
                                visible.then(|| {
                                    shown.copied().unwrap_or_else(|| TraceState::new(index))
                                })
                            })
                            .collect();
                    }
                    let mut shown: Vec<bool> = (lane_order.iter())
                        .map(|index| self.lanes.contains(index))
                        .collect();
                    let mut listed = !trace_order.is_empty();
                    for (title, kind) in [
                        ("Digital lanes", ChannelKind::Digital),
                        ("Unavailable to this version", ChannelKind::Unavailable),
                    ] {
                        let mut kept = (lane_order.iter().zip(&mut shown))
                            .filter(|(index, _)| self.channels[**index].kind == kind)
                            .peekable();
                        if kept.peek().is_none() {
                            continue;
                        }
                        if listed {
                            ui.separator();
                        }
                        listed = true;
                        ui.label(title);
                        for (&index, visible) in kept {
                            ui.checkbox(visible, &self.channels[index].name);
                        }
                    }
                    self.lanes = (lane_order.iter().zip(shown))
                        .filter_map(|(&index, visible)| visible.then_some(index))
                        .collect();
                });
        });
        ui.menu_button("Decoders", |ui| {
            let start = match &mut self.decode {
                Some((decode, _)) if decode.failure().is_some() => {
                    ui.button("Start with no decoders").clicked()
                }
                Some((decode, state)) => {
                    decode.menu(ui, state);
                    false
                }
                // A decode of none, its dialog open on what can be added once it binds.
                None if ui.button("Add decoder…").clicked() => {
                    self.decode_problem = None;
                    self.start_decode(ui.ctx(), Recipe::default());
                    if let Some((_, state)) = &mut self.decode {
                        state.add_decoder(ui);
                    }
                    false
                }
                None => false,
            };
            if start {
                self.decode_problem = None;
                self.start_decode(ui.ctx(), Recipe::default());
            }
        });
        ui.toggle_value(&mut self.navigation.open, "Annotations");
        let edit = ui.add_enabled_ui(self.merging.is_none(), |ui| {
            ui.toggle_value(&mut self.editor_open, "Edit")
        });
        if edit.inner.on_disabled_hover_text(MERGE_UNEDITED).clicked() {
            self.toggle_editor(ui.ctx());
        }
        let select =
            egui::Button::selectable(self.state.select_mode, "Select").frame_when_inactive(true);
        if ui.add(select).clicked() {
            self.state.select_mode = !self.state.select_mode;
        }
        ui.menu_button("View", |ui| {
            // Each does what its key does on the focused plot, which the graph takes as it draws.
            for (words, key, shows) in VIEW {
                let words = match (key, &self.persistence) {
                    (egui::Key::Home, Some(_)) => FIT_AROUND,
                    _ => words,
                };
                if ui
                    .add(egui::Button::new(words).shortcut_text(shows))
                    .clicked()
                {
                    self.press = Some(key);
                }
            }
            ui.separator();
            let mut fitted = self.fitted;
            if ui.checkbox(&mut fitted, "Keep values fitted").clicked() {
                self.keep_fitted(fitted);
            }
            ui.checkbox(&mut self.details_open, "Recording details");
        });
        let decoded = match &self.decode {
            Some((decode, state)) if state.panel.selected.is_some() => stepper::Decoded {
                selected: decode.selected(state),
                any: true,
                can: [Step::Previous, Step::Next].map(|s| decode.can_step(state, s)),
            },
            _ => stepper::Decoded {
                selected: None,
                any: false,
                can: [false; 2],
            },
        };
        let window = self.state.window.resolve(Some(&(0..self.length)), None);
        // Under a persistence view the stepper keeps its room and takes nothing: it steps the
        // timeline's window.
        let shown = self.persistence.is_none();
        let go = crate::group(ui, "stepper", |ui| {
            let builder = match shown {
                true => egui::UiBuilder::new(),
                false => egui::UiBuilder::new().invisible(),
            };
            ui.scope_builder(builder, |ui| {
                (self.stepper).ui(ui, palette, &self.navigation, &decoded, &window)
            })
            .inner
        });
        match go {
            Some(Go::Annotation { id, span }) => {
                self.show_annotation(&id, Some(Destination::Marker(span)))
            }
            Some(Go::Item(step)) => {
                if let Some((decode, state)) = &mut self.decode {
                    decode.step(state, step);
                }
            }
            None => {}
        }
    }

    /// The persistence view's picker, the toolbar's last control, where the sidecar declares any:
    /// "Persistence" while the rows show, else the table's label; None and each table's label in
    /// its list. As wide as the widest of its words, at most `PICKER_MOST`, so it holds its place
    /// as the choice changes. Named "Persistence view", the web's label, its value the words it
    /// shows; it draws no label of its own.
    pub fn picker(&mut self, ui: &mut egui::Ui) {
        if self.tables.is_empty() {
            return;
        }
        let font = egui::TextStyle::Button.resolve(ui.style());
        let width = |text: &str| {
            let galley =
                ui.painter()
                    .layout_no_wrap(text.to_owned(), font.clone(), egui::Color32::WHITE);
            galley.size().x
        };
        let widest = (self.tables.iter())
            .map(|(_, label)| width(label))
            .fold(width(PERSISTENCE).max(width(NO_TABLE)), f32::max);
        let shown = (self.persistence.as_ref())
            .and_then(|id| self.tables.iter().find(|(t, _)| t == id))
            .map_or(PERSISTENCE, |(_, label)| label.as_str())
            .to_owned();
        let mut chosen = self.persistence.clone();
        let value = shown.clone();
        // Its button's words, then a gap and the icon, padded either side.
        let sp = ui.spacing();
        let icon = sp.item_spacing.x + sp.icon_spacing + sp.icon_width + 2.0 * sp.button_padding.x;
        let picked = egui::ComboBox::from_id_salt("persistence")
            .selected_text(shown)
            .width((widest + icon).min(PICKER_MOST))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut chosen, None, NO_TABLE);
                for (id, label) in &self.tables {
                    ui.selectable_value(&mut chosen, Some(id.clone()), label);
                }
            });
        let enabled = ui.is_enabled();
        picked.response.widget_info(|| {
            let mut info = egui::WidgetInfo::labeled(egui::Role::ComboBox, enabled, PICKER_NAME);
            info.current_text_value = Some(value.clone());
            info
        });
        if chosen != self.persistence {
            self.show_table(chosen);
        }
    }

    /// Whether another recording can be added to merge with this one: not one read by its
    /// address, nor while Save writes the capture.
    pub fn takes_another(&self) -> bool {
        let saving = self.shaping.as_ref().is_some_and(Shaping::saving);
        !matches!(self.source, Source::Url(_)) && !saving
    }

    /// The recordings a merge with this one starts from: the merge's own, or this recording alone,
    /// named by its file or by the capture it was converted from, with the sidecar it shows, and
    /// a capture with its first conversion.
    pub fn merged_so_far(&self) -> Vec<Input> {
        if let Some(merging) = &self.merging {
            return merging.inputs.clone();
        }
        let file = self.source.name();
        let name = self.shaping.as_ref().map_or(file.as_str(), Shaping::name);
        let hand = match (&self.sidecar, self.placed) {
            (Some(sidecar), true) => Some(Hand::Path(sidecar.path.clone())),
            (Some(sidecar), false) => Some(Hand::Read(Arc::clone(sidecar))),
            (None, _) => None,
        };
        let mut input = Input::named(name, stem_of(&file), self.source.clone(), hand, &[]);
        input.capture = self.shaping.as_ref().and_then(Shaping::first).cloned();
        vec![input]
    }

    /// The list's fields, to keep across a merge's previews, where the recording is shaped.
    pub fn table_fields(&self) -> Option<TableFields> {
        self.shaping.as_ref().map(Shaping::table_fields)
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
        let grouped: Vec<usize> = groups.iter().flat_map(|(_, cs)| cs.clone()).collect();
        let rest: Vec<usize> = (self.order.iter().copied())
            .filter(|c| !grouped.contains(c))
            .collect();
        self.order = [grouped, rest].concat();
        self.traces = (self.ordered(analog).into_iter())
            .filter_map(|c| self.traces.iter().find(|t| t.channel == c).copied())
            .collect();
        self.lanes = (self.ordered(lane).into_iter())
            .filter(|c| self.lanes.contains(c))
            .collect();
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
        self.shaping = Some(shaping);
        self.merging = Some(merging);
        if let Some(fields) = fields {
            self.restore_fields(fields);
        }
    }

    /// `fields`, kept from another list, on this one: each channel shown as its row is taken.
    pub fn restore_fields(&mut self, fields: TableFields) {
        let Some(shaping) = &mut self.shaping else {
            return;
        };
        for (channel, taken) in shaping.restore_fields(&fields) {
            self.set_shown(channel, taken);
        }
        self.show_derived();
    }

    /// Each derived channel shown while both its operands' rows are taken, as the Open page
    /// shows a merge's.
    fn show_derived(&mut self) {
        let Some(shaping) = &self.shaping else {
            return;
        };
        let derived: Vec<(usize, bool)> = (self.channels.iter().enumerate())
            .filter_map(|(c, info)| match info.kind {
                ChannelKind::Derived { operands: (a, b) } => {
                    let taken = |o: usize| shaping.taken(o).unwrap_or(true);
                    Some((c, taken(a) && taken(b)))
                }
                _ => None,
            })
            .collect();
        for (channel, shown) in derived {
            self.set_shown(channel, shown);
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
        let channels: Vec<&str> = self.channels.iter().map(|c| c.name.as_str()).collect();
        self.shaping = Some(Shaping::new(first, &channels, spans, self.timebase));
    }

    /// The bar under the toolbar while the capture is shaped, or once Save has written it: what
    /// was pressed on it.
    pub fn capture_bar(&mut self, ui: &mut egui::Ui) -> Option<Pressed> {
        let selection = self.state.selection.clone();
        let carries = self.carried().is_some();
        match (&mut self.shaping, &self.saved) {
            (Some(shaping), _) => shaping.bar(ui, selection, carries),
            (None, Some(saved)) => saved.bar(ui),
            (None, None) => None,
        }
    }

    /// Whether the shaped capture or merge can be saved as the list stands; where it can't, the
    /// toolbar's line says why.
    pub fn save_check(&mut self) -> bool {
        let Some(shaping) = &mut self.shaping else {
            return false;
        };
        let checked = match &self.merging {
            Some(merging) => shaping.merge_settings(merging, String::new()).map(drop),
            None => shaping.chosen().map(drop),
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
        (self.shaping.as_ref())
            .and_then(|s| s.last.clone())
            .unwrap_or_else(|| self.path())
    }

    /// Saves the shaped capture to `destination` on a worker, `progress` counting its passes, with
    /// the sidecar it carries bundled in it where `bundle`: the list's settings, or, where they
    /// are what the first conversion took, a copy of its recording. A merge's recordings are
    /// merged with the list's settings, the generator files it bundles named after
    /// `destination`, as `tickwave merge` names them after its output.
    pub fn start_save(
        &mut self,
        ctx: &egui::Context,
        destination: PathBuf,
        bundle: bool,
        progress: Arc<Progress>,
    ) {
        if let (Some(merging), Some(shaping)) = (&self.merging, &mut self.shaping) {
            let stem = stem_of(&crate::source::filename(&destination));
            match shaping.merge_settings(merging, stem) {
                Ok(settings) => {
                    let plan = MergePlan {
                        inputs: merging.inputs.clone(),
                        settings,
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
        let Some(shaping) = &mut self.shaping else {
            return;
        };
        match shaping.chosen() {
            Ok(chosen) => {
                let carry = carried.map(|carrying| Carry {
                    carrying,
                    kept: shaping.kept(&chosen),
                    bundle,
                });
                shaping.save(ctx, chosen, carry, first, destination, progress)
            }
            Err(why) => shaping.problem = Some(why),
        }
    }

    /// What Save carries into the recording it writes, where there are notes or decoders on the
    /// shaped capture: its sidecar's text, and the header it's held to.
    pub fn carried(&self) -> Option<Carrying> {
        self.shaping.as_ref()?;
        let doc = self.editing.document()?;
        if doc.notes() == 0 && self.recipe.analyses.is_empty() {
            return None;
        }
        let (hand, header) = doc.carrying();
        Some(Carrying { hand, header })
    }

    /// `op` applied to the annotation document, once it is read: false while it isn't, or while a
    /// change is under way.
    #[cfg(test)]
    pub fn edit(&mut self, ctx: &egui::Context, op: escapement_tickwave_format::edit::Op) -> bool {
        self.open_document(ctx, None);
        self.editing.apply(ctx, op)
    }

    /// The annotation document, once read.
    #[cfg(test)]
    pub fn document(&self) -> Option<&annotation_edit::Document> {
        self.editing.document()
    }

    /// Cancels a Save under way, its partial file gone once this returns, or a few seconds on.
    pub fn stop_save(&mut self) {
        if let Some(shaping) = &mut self.shaping {
            shaping.stop_save();
        }
    }

    /// The recording a Save under way wrote, opened, once it has; a Save that failed says why on
    /// the toolbar's line.
    pub fn poll_save(&mut self) -> Option<Written> {
        let shaping = self.shaping.as_mut()?;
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
        self.shaping.as_ref().is_some_and(Shaping::changed)
    }

    /// The list under the view while the capture is shaped. A channel taken shows in the view,
    /// one not taken doesn't. The recording of a merge whose Remove was pressed, by its place.
    pub fn capture_list(&mut self, ui: &mut egui::Ui, palette: &Palette) -> Option<usize> {
        let shaping = self.shaping.as_mut()?;
        let (taken, remove) = shaping.list(ui, palette);
        let changed = !taken.is_empty();
        for (channel, taken) in taken {
            self.set_shown(channel, taken);
        }
        if changed {
            self.show_derived();
        }
        remove
    }

    /// What a grip, a bar or a key changed of the shape: a row the reader moved takes its place
    /// in the order, and the list follows.
    fn follow_shape(&mut self, change: ShapeChange) {
        if let ShapeChange::Reordered { channel, before } = change {
            self.order.retain(|&c| c != channel);
            let at = before.and_then(|b| self.order.iter().position(|&c| c == b));
            self.order.insert(at.unwrap_or(self.order.len()), channel);
        }
        if let Some(shaping) = &mut self.shaping {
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

    /// Takes the view settings `shown` was left with, as it gives this capture its place: View →
    /// Recording details stays as the reader set it.
    pub fn carry_view(&mut self, shown: &Capture) {
        self.details_open = shown.details_open;
    }

    /// The recording's title, or its file's name where it has none: the details' first row.
    pub fn title(&self) -> &str {
        (self.details.first()).map_or("", |(_, title)| title.as_str())
    }

    /// The recording's details under the plot while View → Recording details is on: a label and
    /// a value a row, the figures in the figures font.
    pub fn details_panel(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        if !self.details_open {
            return;
        }
        egui::Panel::bottom("recording details")
            .default_size(220.0)
            .resizable(true)
            .size_range(96.0..=(ui.available_height() - 120.0).max(96.0))
            .show(ui, |ui| {
                ui.label(egui::RichText::new("Recording details").strong());
                egui::ScrollArea::vertical()
                    .id_salt("recording details")
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        egui::Grid::new("recording details")
                            .num_columns(2)
                            .spacing([16.0, 4.0])
                            .show(ui, |ui| {
                                for (label, value) in &self.details {
                                    ui.label(egui::RichText::new(label).weak());
                                    ui.add(egui::Label::new(detail(label, value, palette)).wrap());
                                    ui.end_row();
                                }
                            });
                    });
            });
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
        if !ctx.text_edit_focused()
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Home))
        {
            self.press = Some(egui::Key::Home);
            ctx.request_repaint();
        }
    }

    pub fn failure(&self) -> Option<String> {
        (self.shaping.as_ref().and_then(|s| s.problem.clone()))
            .or_else(|| {
                self.viewer
                    .failure()
                    .map(|why| format!("Data did not load: {why}"))
            })
            .or_else(|| self.navigation_problem.clone())
            .or_else(|| self.persistence_problem.clone())
            .or_else(|| {
                self.decode_problem
                    .as_ref()
                    .map(|p| format!("Decoders: {p}"))
            })
            .or_else(|| {
                let (decode, _) = self.decode.as_ref()?;
                decode
                    .failure()
                    .map(|problem| format!("Decoders: {problem}"))
            })
    }

    /// The sidecar's problems on one line.
    #[cfg(test)]
    pub fn annotation_failure(&self) -> Option<String> {
        let p = self.sidecar_problems.as_ref()?;
        let path = p.path.display();
        Some(format!(
            "Could not load annotations from {path}: {}",
            p.lines.join("; ")
        ))
    }

    /// "3 left out of the annotations", once the catalog is read and it left any out.
    fn left_out_line(&self) -> Option<String> {
        let n = self.navigation.left_out().len();
        (n > 0).then(|| navigation::left_out_words(n))
    }

    /// A sidecar opened over this capture, `opened` the capture read with it: where it has
    /// problems, this capture keeps its own annotations and its box lists the other's, and it
    /// says so. Where the sidecar opened, false, and `opened` takes this capture's place.
    pub fn refuse_sidecar(&mut self, opened: &mut Capture) -> bool {
        let Some(problems) = opened.sidecar_problems.take() else {
            return false;
        };
        self.sidecar_problems = Some(SidecarProblems {
            lead: REFUSED_LEAD,
            shown: true,
            ..problems
        });
        true
    }

    /// The sidecar's problems under the toolbar, from the capture's first frame until closed: the
    /// lead, then a line a problem, scrolling past a few.
    pub fn sidecar_problems(&mut self, ui: &mut egui::Ui) {
        let Some(problems) = self.sidecar_problems.as_mut().filter(|p| p.shown) else {
            return;
        };
        egui::Panel::top("sidecar problems")
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(ui.visuals().panel_fill)
                    .inner_margin(egui::Margin::symmetric(16, 8)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let lead =
                        egui::RichText::new(problems.lead).color(ui.visuals().error_fg_color);
                    ui.label(lead)
                        .on_hover_text(problems.path.display().to_string());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            problems.shown = false;
                        }
                    });
                });
                // At least its bound where the lines fill it: the panel is as tall as its first
                // frame's content, which a scroll area otherwise sizes to the room it is offered.
                egui::ScrollArea::vertical()
                    .id_salt("sidecar problems")
                    .max_height(PROBLEMS_HEIGHT)
                    .min_scrolled_height(PROBLEMS_HEIGHT)
                    .show(ui, |ui| {
                        for line in &problems.lines {
                            ui.label(line);
                        }
                    });
            });
    }

    #[cfg(test)]
    pub fn sidecar_path(&self) -> Option<&std::path::Path> {
        self.sidecar.as_ref().map(|sidecar| sidecar.path.as_path())
    }

    fn navigation_status(&self) -> Option<String> {
        if let Some(citation) = &self.citation {
            return Some(format!("Finding {citation}…"));
        }
        self.target.as_ref().map(|_| "Reading annotations…".into())
    }

    pub fn enable_export(&mut self, enabled: bool) {
        if let Some((_, state)) = &mut self.decode {
            state.panel.enable_export(enabled);
        }
    }

    pub fn take_export(&mut self) -> Option<Export> {
        self.decode.as_mut()?.1.panel.take_export()
    }

    pub fn show(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        self.watch_busy(ui.ctx());
        self.shape_decode(ui.ctx());
        let readout_height = ui.spacing().interact_size.y.max(
            ui.text_style_height(&egui::TextStyle::Button) + 2.0 * ui.spacing().button_padding.y,
        );
        let most = MOST * ui.available_height();
        let measurements_space = if self.measurements.open {
            let line = measurements::row_height(ui, palette);
            self.measurements.height(line, most) + ui.spacing().item_spacing.y
        } else {
            0.0
        };
        let readout_space = readout_height + ui.spacing().item_spacing.y + measurements_space;
        // With no channel shown there is no graph to take it.
        let press = self.press.take();
        // A persistence view shows its table's channels, whichever the reader chose.
        if self.traces.is_empty() && self.lanes.is_empty() && self.persistence.is_none() {
            self.cursors.poll();
            ui.allocate_ui_with_layout(
                egui::vec2(
                    ui.available_width(),
                    (ui.available_height() - readout_space).max(0.0),
                ),
                egui::Layout::centered_and_justified(egui::Direction::TopDown),
                |ui| ui.label("Choose a channel to display."),
            );
            self.cursor_readout(ui, palette, readout_height, most);
            return;
        }
        self.record_line(ui, palette);
        let has_trace = !self.traces.is_empty();
        let strip_space = if has_trace {
            STRIP_HEIGHT + ui.spacing().item_spacing.y
        } else {
            0.0
        };
        let height = (ui.available_height() - strip_space - readout_space).max(0.0);
        // The graph takes the wheel over its plot for time; over the names column the wheel
        // scrolls the rows (`scroll_names`), and so does the scrollbar.
        egui::ScrollArea::both()
            .id_salt(self.path())
            .max_height(height)
            .auto_shrink([true, false])
            .scroll_source(egui::scroll_area::ScrollSource::SCROLL_BAR)
            .show(ui, |ui| {
                let tracks = self.decode.as_ref().map_or(0.0, |(d, _)| d.tracks_height());
                let place = if tracks > 0.0 {
                    Place::Beside(DECODE_PANEL_WIDTH)
                } else {
                    Place::Nowhere
                };
                let under = match &self.decode {
                    Some((_, state))
                        if tracks > 0.0
                            && !Panel::fits_beside(ui.available_width(), DECODE_PANEL_WIDTH) =>
                    {
                        Panel::reserved_height(&state.panel, UNDER) + ui.spacing().item_spacing.y
                    }
                    _ => 0.0,
                };
                let typed = self
                    .shaping
                    .as_ref()
                    .map(Shaping::names)
                    .unwrap_or_default();
                let names: Vec<(usize, &str)> =
                    typed.iter().map(|(c, n)| (*c, n.as_str())).collect();
                let mut graph =
                    Graph::traces(&self.viewer, &mut self.state, palette, &mut self.traces)
                        .lanes(&self.lanes)
                        .order(&self.order)
                        .cursors(&mut self.cursors)
                        .press(press)
                        .motion(escapement_tickwave_desktop::motion(ui.ctx()))
                        .value_gestures(!self.fitted)
                        .persistence(self.persistence.as_deref());
                if let Some(shaping) = &mut self.shaping {
                    graph = graph.shaping(&mut shaping.shape).names(&names);
                }
                if has_trace {
                    graph = graph.height(height - tracks - under);
                }
                // While editing, the lane stays, saying so where it holds nothing. Closed, it stays
                // while the annotations hold any: `Notes::Annotated` alone keeps its first
                // layout's decision, so a capture opened with none would lose the lane as the
                // editor that gave it its first note closes.
                if self.editor_open {
                    graph = graph.notes(Notes::Always).empty_notes(EMPTY_LANE);
                } else if self.navigation.annotated() {
                    graph = graph.notes(Notes::Always);
                }
                let response = if let Some((decode, state)) = &mut self.decode {
                    ui.add(graph.decoded(decode, state).panel(place))
                } else {
                    ui.add(graph)
                };
                let shown = Graph::shown(&response);
                self.folded = shown.as_ref().and_then(|s| s.persistence.clone());
                if let Some(shown) = shown {
                    scroll_names(ui, &shown);
                    if let Some(change) = shown.shape_change {
                        self.follow_shape(change);
                    }
                    if let Some(note) = &shown.clicked_note {
                        self.show_annotation(&note.id, None);
                        // While editing, the form takes it, asking first where it has changes.
                        if self.editor_open {
                            self.editing.pick_id(&note.id);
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
            });
        // Under a persistence view the strip keeps its room: it moves the timeline's window.
        match (has_trace, self.persistence.is_some()) {
            (true, false) => {
                ui.add(Strip::new(&self.viewer, &mut self.state, palette).height(STRIP_HEIGHT));
            }
            (true, true) => {
                ui.allocate_space(egui::vec2(ui.available_width(), STRIP_HEIGHT));
            }
            (false, _) => {}
        }
        self.cursor_readout(ui, palette, readout_height, most);
    }

    /// The persistence view's marks as the readout gives them; None while the rows show.
    fn view_marks(&self) -> Option<ViewMarks> {
        self.persistence.as_ref()?;
        let f = self.folded.as_ref();
        let [a, b] = f.map_or([None, None], |f| f.cursors);
        let selection = f
            .and_then(|f| f.selection.as_ref())
            .map(|s| (s.start, s.end));
        let mut lines = readout_words(a, b, selection, self.timebase, self.cursor_step).into_iter();
        let line = |l: &[(&str, String)]| {
            Line(
                l.iter()
                    .flat_map(|(name, value)| [words(*name), figures(value.clone())])
                    .collect(),
            )
        };
        let slots = a.and_then(|_| lines.next()).unwrap_or_default();
        let span = selection.and_then(|_| lines.next()).map(|l| line(&l));
        Some(ViewMarks {
            cursor: a.map(|_| line(&slots)),
            span,
            slots,
        })
    }

    /// The decode record line, as the web view's: why the decode record doesn't give every
    /// analysis and how far the pass has come, in plain words, with the record's own words as its
    /// hover text.
    fn record_line(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let line = self.decode.as_ref().and_then(|(d, _)| d.record_line());
        self.record_shown |= line.is_some();
        if !self.record_shown {
            return;
        }
        let height = measurements::row_height(ui, palette);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), height), layout, |ui| {
            ui.set_min_size(egui::vec2(ui.available_width(), height));
            if let Some(line) = line {
                let job = record_job(&line.said, ui, palette);
                ui.add(egui::Label::new(job).truncate())
                    .on_hover_text(line.worker);
            }
        });
    }

    /// What the measurements panel reads of the capture this frame.
    fn readout<'a>(&'a self, answer: Option<&'a Answer>) -> measurements::Shown<'a> {
        let selection = self.state.selection.clone();
        let statistics = (answer.into_iter())
            .flat_map(|a| &a.statistics)
            .find(|s| Some(&s.interval) == selection.as_ref())
            .map(|s| &s.channels[..]);
        measurements::Shown {
            channels: &self.channels,
            steps: &self.steps,
            free: self.cursor_step,
            timebase: self.timebase,
            traces: self.traces.iter().map(|t| t.channel).collect(),
            lanes: &self.lanes,
            cursors: self.cursors.resolved_ticks(),
            placed: self.cursors.ticks()[0].is_some(),
            selection,
            statistics,
        }
    }

    /// Δt as the cursor line gives it: the time, and the rate a period that long makes.
    fn delta(&self, ticks: i64) -> String {
        let time = format_interval(ticks, self.timebase, self.cursor_step);
        let rate = (ticks.checked_abs())
            .and_then(|span| format_rate(1, span, self.timebase, 1, self.cursor_step));
        match rate {
            Some(rate) => format!("{time} ({rate})"),
            None => time,
        }
    }

    /// The cursor line in the web view's words: A, and B and Δt where B is placed.
    fn cursor_line(&self) -> Option<Line> {
        let [a, b] = self.cursors.ticks();
        let at = |ticks| format_interval(ticks, self.timebase, self.cursor_step);
        let a = a?;
        let mut parts = vec![words("A"), figures(at(a))];
        if let Some(b) = b {
            parts.extend([words("B"), figures(at(b))]);
            if let Some(dt) = b.checked_sub(a) {
                parts.extend([words("Δt"), figures(self.delta(dt))]);
            }
        }
        Some(Line(parts))
    }

    /// Every line the readout shows, one per line, in the web view's words: what Copy copies.
    fn copied(&self, measurements: &Measurements, shown: &measurements::Shown) -> String {
        let mut lines: Vec<String> = self.cursor_line().iter().map(Line::text).collect();
        if measurements.open {
            lines.extend(measurements.text(shown));
        }
        lines.join("\n")
    }

    fn cursor_readout(&mut self, ui: &mut egui::Ui, palette: &Palette, height: f32, most: f32) {
        let [a, b] = self.cursors.ticks();
        let delta = a.zip(b).and_then(|(a, b)| b.checked_sub(a));
        let open = self.measurements.open;
        let panel = open.then(|| {
            let line = measurements::row_height(ui, palette);
            let height = self.measurements.height(line, most);
            let (_, rect) = ui.allocate_space(egui::vec2(ui.available_width(), height));
            rect
        });
        let answer = self.viewer.answer();
        let mut measurements = std::mem::take(&mut self.measurements);
        // Under a persistence view, the view's own marks: its cursor line in the slots, the
        // selection's line in the panel, both from the anchor (Q9).
        let view = self.view_marks();
        // Whether there is a cursor line, and a selection's.
        let (cursor, span) = match &view {
            Some(v) => (v.cursor.is_some(), v.span.is_some()),
            None => (a.is_some(), self.state.selection.is_some()),
        };
        // Whether `copied` will hold a line: the cursor line needs A, and with A unplaced the
        // panel's only line is the selection's.
        let copyable = cursor || (open && span);
        let slots = match &view {
            Some(v) => ["A", "B", "B \u{2212} A"].map(|name| {
                let figure = v.slots.iter().find(|(n, _)| *n == name);
                (name, figure.map(|(_, value)| value.clone()))
            }),
            None => {
                let at = |t| format_interval(t, self.timebase, self.cursor_step);
                [
                    ("A", a.map(at)),
                    ("B", b.map(at)),
                    ("Δt", delta.map(|t| self.delta(t))),
                ]
            }
        };
        let mut copy = false;
        ui.horizontal(|ui| {
            let button_width = 56.0;
            let toggle_width = 110.0;
            // Δt takes twice as much as A or B, for its rate.
            let width = ((ui.available_width()
                - 2.0 * button_width
                - toggle_width
                - 5.0 * ui.spacing().item_spacing.x)
                / 4.0)
                .clamp(0.0, 164.0);
            for ((name, time), width) in slots.into_iter().zip([width, width, 2.0 * width]) {
                let time = time.unwrap_or_else(|| NONE.into());
                let text =
                    egui::RichText::new(format!("{name}  {time}")).font(palette.figures.clone());
                let label = ui
                    .allocate_ui_with_layout(
                        egui::vec2(width, height),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_min_width(width);
                            ui.add(egui::Label::new(text).truncate())
                        },
                    )
                    .inner;
                live(ui, label.id);
                if view.is_none() && a.is_none() {
                    label.on_hover_text("Click the plot to place A, then B");
                }
            }
            if ui
                .add_enabled(
                    cursor || span,
                    egui::Button::new("Clear").min_size(egui::vec2(button_width, height)),
                )
                .on_hover_text("Clear cursors and selection")
                .clicked()
            {
                match view {
                    // The view's own marks, which the graph clears as it takes the key (E4).
                    Some(_) => self.press = Some(egui::Key::Escape),
                    None => {
                        self.cursors.clear();
                        self.state.selection = None;
                    }
                }
                ui.request_repaint();
            }
            copy = ui
                .add_enabled(
                    copyable,
                    egui::Button::new("Copy").min_size(egui::vec2(button_width, height)),
                )
                .on_hover_text("Copy the readout's lines")
                .clicked();
            if ui
                .add(
                    egui::Button::selectable(open, "Measurements")
                        .min_size(egui::vec2(toggle_width, height)),
                )
                .clicked()
            {
                measurements.open = !open;
            }
        });
        let shown = self.readout(answer.as_deref());
        if view.is_none() {
            measurements.update(ui.ctx(), &self.viewer, &shown);
        }
        if copy {
            let text = match &view {
                Some(v) => {
                    let span = v.span.as_ref().filter(|_| measurements.open);
                    let lines: Vec<String> = v.cursor.iter().chain(span).map(Line::text).collect();
                    lines.join("\n")
                }
                None => self.copied(&measurements, &shown),
            };
            ui.ctx().copy_text(text);
        }
        if let Some(rect) = panel.filter(|_| measurements.open) {
            let mut panel = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("measurements")
                    .max_rect(rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            panel.shrink_clip_rect(rect);
            match &view {
                // A fold's selection, not a recording's: no periods or edge counts.
                Some(v) => {
                    if let Some(span) = &v.span {
                        span.show(&mut panel, palette);
                    }
                }
                None => measurements.show(&mut panel, palette, &shown, most),
            }
        }
        #[cfg(feature = "figures")]
        let read = measurements.open.then(|| {
            let lines = measurements.text(&shown);
            let waiting = lines.iter().filter(|l| l.contains(crate::lines::WAITING));
            (waiting.count(), lines.len())
        });
        drop(shown);
        #[cfg(feature = "figures")]
        {
            self.reads = read;
        }
        self.measurements = measurements;
    }
}

/// A persistence view's marks as the readout gives them, from the anchor in `readout_words`'
/// words: its cursor line's figures, each with its name, and its cursor and selection lines.
struct ViewMarks {
    slots: Vec<(&'static str, String)>,
    cursor: Option<Line>,
    span: Option<Line>,
}

/// The record line's words, its share decoded in the figures font, as the web sets it in tabular
/// figures.
fn record_job(said: &str, ui: &egui::Ui, palette: &Palette) -> egui::text::LayoutJob {
    let color = ui.visuals().weak_text_color();
    let body = egui::TextStyle::Body.resolve(ui.style());
    let format = |font| egui::TextFormat {
        valign: egui::Align::Center,
        ..egui::TextFormat::simple(font, color)
    };
    let mut job = egui::text::LayoutJob::default();
    let share = said.find(" %").and_then(|at| {
        let from = said[..at]
            .trim_end_matches(|c: char| c.is_ascii_digit())
            .len();
        (from < at).then_some((from, at + " %".len()))
    });
    match share {
        Some((from, to)) => {
            job.append(&said[..from], 0.0, format(body.clone()));
            job.append(&said[from..to], 0.0, format(palette.figures.clone()));
            job.append(&said[to..], 0.0, format(body));
        }
        None => job.append(said, 0.0, format(body)),
    }
    job
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::lines::WAITING;
    use crate::testing::{self, Node, click, fixture, generated, labelled, nodes_of};
    use escapement_tickwave_egui::Look;
    use escapement_tickwave_egui::Progress;
    use escapement_tickwave_egui::view::readouts::format_value;
    use std::fs;
    use std::ops::Range;
    use std::time::{Duration, Instant};

    const CONTENT: &str = "blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697";

    /// The hand-written text each decode's opener opened the recording with, by the capture's
    /// path: None for the recording's bundled sidecar.
    static OPENED: std::sync::Mutex<Vec<(PathBuf, Option<String>)>> =
        std::sync::Mutex::new(Vec::new());

    pub(crate) fn opened(path: &Path, sidecar: Option<&Sidecar>) {
        let mut opened = OPENED.lock().unwrap_or_else(|e| e.into_inner());
        opened.push((path.to_owned(), sidecar.map(|s| s.hand.clone())));
    }

    /// What each decode's opener opened `path` with, in order.
    fn opened_with(path: &Path) -> Vec<Option<String>> {
        let opened = OPENED.lock().unwrap_or_else(|e| e.into_inner());
        (opened.iter())
            .filter(|(p, _)| p == path)
            .map(|(_, hand)| hand.clone())
            .collect()
    }

    #[test]
    fn stored_view_can_list_derived_traces_before_analog_traces() {
        let recording = PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/fixtures/energy.tickwave"
        ));
        let dir = tempfile::tempdir().unwrap();
        let sidecar = dir.path().join("view.toml");
        fs::write(
            &sidecar,
            r#"format = "tickwave-annotations/1"
recording_id = "blake3:d9a38a24d16a4cdb984ed2a901f89973b02a8c44d80cf3a5deed33b489148326"

[view]
channels = ["P", "I", "DIO0"]
start = 480000
end = 1920000
"#,
        )
        .unwrap();
        let capture = Capture::open(&egui::Context::default(), recording, Some(sidecar)).unwrap();
        assert_eq!(capture.annotation_failure(), None);
        assert_eq!(capture.state.window, Window::At(480000..1920000));
        assert_eq!(
            capture
                .traces
                .iter()
                .map(|t| capture.channels[t.channel].name.as_str())
                .collect::<Vec<_>>(),
            ["P", "I"]
        );
        assert_eq!(
            capture
                .lanes
                .iter()
                .map(|&c| capture.channels[c].name.as_str())
                .collect::<Vec<_>>(),
            ["DIO0"]
        );
    }

    /// The stored view's order holds in the graph: DIO0's row, then I's, then range's, each
    /// row's height handle on its lower edge and I's scale between them.
    #[test]
    fn a_stored_order_interleaves_the_rows() {
        let recording = PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/fixtures/energy.tickwave"
        ));
        let dir = tempfile::tempdir().unwrap();
        let sidecar = dir.path().join("view.toml");
        fs::write(
            &sidecar,
            r#"format = "tickwave-annotations/1"
recording_id = "blake3:d9a38a24d16a4cdb984ed2a901f89973b02a8c44d80cf3a5deed33b489148326"

[view]
channels = ["DIO0", "I", "range"]
"#,
        )
        .unwrap();
        let mut capture = Scene::open(recording, Some(sidecar), egui::vec2(1000.0, 700.0));
        assert_eq!(capture.annotation_failure(), None);
        capture.drawn(vec![]);
        let nodes = capture.drawn(vec![]);
        let at = |label: &str| {
            (nodes.iter())
                .find(|(l, _)| l.starts_with(label))
                .map(|(_, r)| *r)
                .unwrap_or_else(|| panic!("{label} in {nodes:?}"))
        };
        let (dio0, scale, i) = (at("Height of DIO0"), at("Scale of I"), at("Height of I"));
        assert!(
            (dio0.center().y - scale.top()).abs() < 0.5,
            "{dio0:?} over {scale:?}"
        );
        assert!(
            (i.center().y - scale.bottom()).abs() < 0.5,
            "{i:?} under {scale:?}"
        );
        assert!(
            at("Height of range").center().y > i.center().y,
            "a last lane's handle"
        );
    }

    /// Channels this version can't read are lanes, shown with the rest, and the Channels menu
    /// lists them apart.
    #[test]
    fn unavailable_channels_are_lanes_the_channels_menu_lists() {
        let recording = PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/fixtures/unavailable.tickwave"
        ));
        let mut capture = Scene::open(recording, None, egui::vec2(1000.0, 700.0));
        let names = |capture: &Capture, of: &[usize]| -> Vec<String> {
            of.iter()
                .map(|&c| capture.channels[c].name.clone())
                .collect()
        };
        assert_eq!(names(&capture, &capture.lanes), ["V", "D", "E", "P", "Q"]);
        let nodes = capture.drawn(vec![]);
        let (_, menu) = (nodes.iter())
            .find(|(l, _)| l == "Channels")
            .expect("the Channels menu");
        capture.click_drawn(menu.center());
        let nodes = capture.drawn(vec![]);
        let top = |label: &str| {
            (nodes.iter())
                .find(|(l, _)| l == label)
                .map(|(_, r)| r.top())
                .unwrap_or_else(|| panic!("{label} in {nodes:?}"))
        };
        let from_top = [
            "Digital lanes",
            "D",
            "Unavailable to this version",
            "V",
            "E",
            "P",
            "Q",
        ];
        let tops: Vec<f32> = from_top.iter().map(|l| top(l)).collect();
        assert!(tops.is_sorted(), "{from_top:?} at {tops:?}");
    }

    /// The Channels menu lists a stored view's traces in its order, then those it hides by index,
    /// and its lanes the same way: energy viewed as P, DIO0, I and under_range, hiding V and
    /// range.
    #[test]
    fn the_channels_menu_lists_a_stored_views_order_then_the_channels_it_hides() {
        let dir = tempfile::tempdir().unwrap();
        let sidecar = dir.path().join("view.toml");
        fs::write(
            &sidecar,
            r#"format = "tickwave-annotations/1"
recording_id = "blake3:d9a38a24d16a4cdb984ed2a901f89973b02a8c44d80cf3a5deed33b489148326"

[view]
channels = ["P", "DIO0", "I", "under_range"]
"#,
        )
        .unwrap();
        let mut capture = Scene::open(
            fixture("energy.tickwave"),
            Some(sidecar),
            egui::vec2(1000.0, 700.0),
        );
        assert_eq!(capture.annotation_failure(), None);
        let names = |capture: &Capture, of: Vec<usize>| -> Vec<String> {
            of.iter()
                .map(|&c| capture.channels[c].name.clone())
                .collect()
        };
        let traces = capture.traces.iter().map(|t| t.channel).collect();
        assert_eq!(names(&capture, traces), ["P", "I"]);
        assert_eq!(
            names(&capture, capture.lanes.clone()),
            ["DIO0", "under_range"]
        );
        let nodes = capture.drawn(vec![]);
        capture.click_drawn(at(&nodes, "Channels").center());
        let nodes = capture.drawn(vec![]);
        let from_top = [
            "Analog and derived traces",
            "P",
            "I",
            "V",
            "Digital lanes",
            "DIO0",
            "under_range",
            "range",
        ];
        let tops: Vec<f32> = from_top.iter().map(|l| at(&nodes, l).top()).collect();
        assert!(tops.is_sorted(), "{from_top:?} at {tops:?}");
    }

    /// Home, with nothing in the graph focused, shows the whole capture and each trace's whole
    /// range, as on the focused plot; a text field with the focus keeps it.
    #[test]
    fn home_fits_the_capture_unless_a_text_field_has_the_focus() {
        let size = egui::vec2(1000.0, 700.0);
        let mut capture = Scene::energy(size);
        let ctx = capture.ctx.clone();
        let shown = capture.state.window.clone();
        let palette = Palette::from_visuals(&ctx.style_of(egui::Theme::Light).visuals);
        let mut text = String::from("ready");
        let mut frame = |capture: &mut Capture, pressed: bool, focus: bool| {
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            if pressed {
                input
                    .events
                    .push(pressed_with(egui::Key::Home, egui::Modifiers::NONE));
            }
            ctx.run_ui(input, |ui| {
                capture.controls(ui, &palette);
                let edit = ui.add(egui::TextEdit::singleline(&mut text).id_salt("search"));
                if focus {
                    edit.request_focus();
                } else {
                    edit.surrender_focus();
                }
                capture.show(ui, &palette);
                capture.home(ui.ctx());
            })
            .drop_without_applying_deltas();
        };
        frame(&mut capture, false, true);
        frame(&mut capture, true, true);
        frame(&mut capture, false, true);
        assert_eq!(capture.state.window, shown, "Home in a text field");
        assert!(capture.traces.iter().all(|t| t.y == Y::Fit));
        frame(&mut capture, false, false);
        frame(&mut capture, true, false);
        frame(&mut capture, false, false);
        assert_eq!(capture.state.window, ViewState::default().window);
        let ys: Vec<Y> = capture.traces.iter().map(|t| t.y).collect();
        assert!(
            ys.iter().all(|y| matches!(y, Y::Fixed { .. })),
            "each trace's whole range: {ys:?}"
        );
    }

    /// A capture on a screen `size` points, and the context it draws in: what a test drives. It
    /// reads as the capture.
    struct Scene {
        capture: Capture,
        ctx: egui::Context,
        size: egui::Vec2,
    }

    impl std::ops::Deref for Scene {
        type Target = Capture;

        fn deref(&self) -> &Capture {
            &self.capture
        }
    }

    impl std::ops::DerefMut for Scene {
        fn deref_mut(&mut self) -> &mut Capture {
            &mut self.capture
        }
    }

    /// A context with AccessKit on, in the desktop face the app wears where `desktop`.
    fn context(desktop: bool) -> egui::Context {
        let ctx = egui::Context::default();
        if desktop {
            escapement_tickwave_desktop::install(&ctx);
        }
        ctx.enable_accesskit();
        ctx
    }

    impl Scene {
        /// `recording` opened in `ctx` with `sidecar`, on a screen `size` points.
        fn new(
            ctx: &egui::Context,
            recording: PathBuf,
            sidecar: Option<PathBuf>,
            size: egui::Vec2,
        ) -> Self {
            let capture = Capture::open(ctx, recording, sidecar).unwrap();
            let ctx = ctx.clone();
            Self { capture, ctx, size }
        }

        /// `recording` opened in a context of its own, in egui's face.
        fn open(recording: PathBuf, sidecar: Option<PathBuf>, size: egui::Vec2) -> Self {
            Self::new(&context(false), recording, sidecar, size)
        }

        /// `recording` opened in a context of its own, in the desktop face.
        fn desktop(recording: PathBuf, sidecar: Option<PathBuf>, size: egui::Vec2) -> Self {
            Self::new(&context(true), recording, sidecar, size)
        }

        /// The energy fixture opened over 0.48 s to 1.92 s and drawn until its answer has landed.
        fn energy(size: egui::Vec2) -> Self {
            let mut scene = Self::open(fixture("energy.tickwave"), None, size);
            scene.state.window = Window::At(480000..1920000);
            let deadline = Instant::now() + Duration::from_secs(5);
            while scene.viewer.answer().is_none() || scene.viewer.busy() {
                assert!(Instant::now() < deadline, "no answer");
                scene.drawn(vec![]);
                std::thread::sleep(Duration::from_millis(10));
            }
            scene
        }

        /// Fixture `name` with the Measurements panel open, A and B placed at `cursors` and
        /// `selected` selected.
        fn measured(name: &str, cursors: [i64; 2], selected: Range<i64>, size: egui::Vec2) -> Self {
            let mut scene = Self::open(fixture(name), None, size);
            scene.measurements.open = true;
            for tick in cursors {
                scene.cursors.place_at(tick);
            }
            scene.state.selection = Some(selected);
            scene
        }

        /// A frame as the app draws one: the annotations' reading taken in, the toolbar, the
        /// capture, then Home.
        fn frame(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
            let palette = Palette::from_visuals(&self.ctx.style_of(egui::Theme::Light).visuals);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)),
                events,
                ..Default::default()
            };
            let capture = &mut self.capture;
            capture.poll_navigation();
            self.ctx.run_ui(input, |ui| {
                ui.horizontal_wrapped(|ui| {
                    capture.controls(ui, &palette);
                    capture.picker(ui);
                });
                capture.show(ui, &palette);
                capture.home(ui.ctx());
            })
        }

        /// A frame as `frame` draws one. Returns the AccessKit nodes it gave with labels, and
        /// their bounds.
        fn drawn(&mut self, events: Vec<egui::Event>) -> Vec<(String, egui::Rect)> {
            let output = self.frame(events);
            let labelled = labelled(&output);
            output.drop_without_applying_deltas();
            labelled
        }

        /// A frame as the app draws one: the toolbar, the sidecar's problems, the editor, the
        /// Annotations panel, the capture.
        fn whole_output(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
            let palette = Palette::from_visuals(&self.ctx.style_of(egui::Theme::Light).visuals);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)),
                events,
                ..Default::default()
            };
            let (capture, ctx) = (&mut self.capture, &self.ctx);
            annotation_edit::tests::as_frame(|| {
                capture.poll_navigation();
                ctx.run_ui(input, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        capture.controls(ui, &palette);
                        capture.picker(ui);
                    });
                    capture.sidecar_problems(ui);
                    capture.editor_panel(ui, None, &palette);
                    capture.annotation_panel(ui, &palette);
                    capture.details_panel(ui, &palette);
                    capture.show(ui, &palette);
                })
            })
        }

        /// A frame as `whole_output` draws one. Returns the labelled nodes.
        fn whole(&mut self, events: Vec<egui::Event>) -> Vec<(String, egui::Rect)> {
            let output = self.whole_output(events);
            let nodes = labelled(&output);
            output.drop_without_applying_deltas();
            nodes
        }

        /// A whole frame's nodes and the text it drew, each with where, the frame's output
        /// dropped first: dropped as a failing assertion unwinds, an output that carries texture
        /// changes panics and aborts the run.
        fn seen(&mut self) -> (Vec<Node>, Vec<(String, egui::Rect)>) {
            let out = self.whole_output(vec![]);
            let nodes = nodes_of(&out);
            let texts = (out.shapes.iter())
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => {
                        Some((t.galley.text().to_owned(), t.visual_bounding_rect()))
                    }
                    _ => None,
                })
                .collect();
            out.drop_without_applying_deltas();
            (nodes, texts)
        }

        /// The desktop face's frame, as the app draws one: the annotations' reading taken in,
        /// the toolbar, the capture, Home and the focus ring. Gives the labelled nodes, a
        /// dropdown's value as a node of its own labelled "{label}: {value}", and the focused
        /// node's label.
        fn ringed(&mut self, events: Vec<egui::Event>) -> Seen {
            let palette = Palette::from(&escapement_tickwave_desktop::DAY);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)),
                events,
                ..Default::default()
            };
            let capture = &mut self.capture;
            capture.poll_navigation();
            let out = self.ctx.run_ui(input, |ui| {
                ui.horizontal_wrapped(|ui| {
                    capture.controls(ui, &palette);
                    capture.picker(ui);
                });
                capture.show(ui, &palette);
                capture.home(ui.ctx());
                escapement_tickwave_desktop::focus_ring(ui.ctx());
            });
            let mut nodes = labelled(&out);
            let update = out.platform_output.accesskit_update.as_ref().unwrap();
            for (_, n) in &update.nodes {
                if n.role() == egui::accesskit::Role::ComboBox
                    && let (Some(label), Some(value), Some(b)) = (n.label(), n.value(), n.bounds())
                {
                    nodes.push((format!("{label}: {value}"), testing::rect(b)));
                }
            }
            let focused = (update.nodes.iter())
                .find(|(id, _)| *id == update.focus)
                .and_then(|(_, n)| n.label().map(str::to_owned));
            out.drop_without_applying_deltas();
            (nodes, focused)
        }

        /// Whole frames until `done`, each with a moment for the workers.
        fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
            let t = Instant::now();
            while !done(self) {
                assert!(t.elapsed() < Duration::from_secs(20), "{what}");
                self.whole(vec![]);
                std::thread::sleep(Duration::from_millis(2));
            }
        }

        /// Whole frames until what one says, as `heard` gives it, is `done`.
        fn heard_until(&mut self, what: &str, done: impl Fn(&[String]) -> bool) {
            let t = Instant::now();
            while !done(&heard(&self.whole(vec![]))) {
                assert!(t.elapsed() < Duration::from_secs(20), "{what}");
                std::thread::sleep(Duration::from_millis(2));
            }
        }

        /// Whole frames until one says `reading`, as `heard` gives it; what that one says.
        fn hears(&mut self, reading: &str) -> Vec<String> {
            let t = Instant::now();
            loop {
                let labels = heard(&self.whole(vec![]));
                if labels.iter().any(|l| l == reading) {
                    return labels;
                }
                assert!(
                    t.elapsed() < Duration::from_secs(20),
                    "{reading} in {labels:?}"
                );
                std::thread::sleep(Duration::from_millis(2));
            }
        }

        /// Frames until the stepper has read the catalog as it stands; the nodes the last gave.
        fn catalogued(&mut self) -> Vec<(String, egui::Rect)> {
            let t = Instant::now();
            while !self.stepper.ready(&self.navigation) {
                assert!(t.elapsed() < Duration::from_secs(20), "the catalog read");
                self.drawn(vec![]);
                std::thread::sleep(Duration::from_millis(2));
            }
            self.drawn(vec![]);
            self.drawn(vec![])
        }

        /// Ringed frames until the stepper has read the catalog as it stands.
        fn ringed_catalogued(&mut self) {
            let t = Instant::now();
            while !self.stepper.ready(&self.navigation) {
                assert!(t.elapsed() < Duration::from_secs(20), "the catalog read");
                self.ringed(vec![]);
                std::thread::sleep(Duration::from_millis(2));
            }
        }

        /// Presses `key` until the focus is on the node labelled `on`, in ringed frames.
        fn focus_on(&mut self, key: egui::Event, on: &str) {
            for _ in 0..40 {
                self.ringed(vec![key.clone()]);
                if self.ringed(vec![]).1.as_deref() == Some(on) {
                    return;
                }
            }
            panic!("{on} never focused");
        }

        /// Clicks `at`, a whole frame for each of the click's events.
        fn click(&mut self, at: egui::Pos2) {
            for events in click(at) {
                self.whole(events);
            }
        }

        /// Clicks `at`, a frame as `frame` draws one for each of the click's events.
        fn click_drawn(&mut self, at: egui::Pos2) {
            for events in click(at) {
                self.drawn(events);
            }
        }

        /// Clicks the node labelled `label`, a frame for each of the click's events.
        fn press(&mut self, label: &str) {
            let nodes = self.whole(vec![]);
            self.click(at(&nodes, label).center());
        }

        /// Edit pressed, and frames until the editor has read the sidecar.
        fn edit(&mut self) {
            self.press("Edit");
            self.until("the sidecar read", |s| s.editing.document().is_some());
            self.whole(vec![]);
        }

        /// The View menu's `item` taken, in frames as `frame` draws them.
        fn view_item(&mut self, item: &str) {
            for label in ["View", item] {
                let nodes = self.drawn(vec![]);
                let (_, at) = (nodes.iter())
                    .find(|(l, _)| l.starts_with(label))
                    .unwrap_or_else(|| panic!("{label} in {nodes:?}"));
                self.click_drawn(at.center());
            }
            self.drawn(vec![]);
        }

        /// The editor list's row of `id`, brought into the window: the editor's body turned to
        /// its foot first, so the whole list is in the window, then the list to its top and down
        /// a row at a time until the row is. The nodes of the frame it shows in.
        fn show_row(&mut self, id: &str) -> (egui::Rect, Vec<(String, egui::Rect)>) {
            let size = self.size;
            let body = egui::pos2(size.x - EDITOR_WIDTH / 2.0, 150.0);
            for _ in 0..4 {
                self.turn(body, -400.0);
            }
            let list = egui::pos2(size.x - 200.0, size.y - 30.0);
            self.turn(list, 100_000.0);
            for _ in 0..200 {
                let nodes = self.whole(vec![]);
                if let Some(r) = row_of(&nodes, id).filter(|r| r.bottom() <= size.y) {
                    return (r, nodes);
                }
                self.turn(list, -30.0);
            }
            let nodes = self.whole(vec![]);
            panic!("{id}'s row never in the window: {nodes:?}");
        }

        /// Clicks the editor list's row of `id`, brought into the window first.
        fn press_row(&mut self, id: &str) {
            let (r, _) = self.show_row(id);
            self.click(r.center());
        }

        /// The wheel turned `by` points over `at`, and the frames that ease it.
        fn turn(&mut self, at: egui::Pos2, by: f32) {
            self.whole(wheel(at, egui::vec2(0.0, by)));
            for _ in 0..30 {
                self.whole(vec![]);
            }
        }

        /// A frame as `frame` draws one with `events`, then 30 for what they start to ease: the
        /// nodes the last gave.
        fn eased(&mut self, events: Vec<egui::Event>) -> Vec<(String, egui::Rect)> {
            self.drawn(events);
            (0..30).map(|_| self.drawn(vec![])).last().unwrap()
        }

        /// Frames until the document has taken in what its worker did.
        fn landed(&mut self) {
            self.heard_until("the change landed", |said| {
                !said.iter().any(|l| l == "Working…")
            });
        }

        /// Frames until the lane's page holds `id`, or no longer does.
        fn lane_holds(&mut self, id: &str, holds: bool) {
            let t = Instant::now();
            while lane_ids(self).iter().any(|i| i == id) != holds {
                assert!(
                    t.elapsed() < Duration::from_secs(20),
                    "{id} in the lane {holds}: {:?}",
                    lane_ids(self)
                );
                self.whole(vec![]);
                std::thread::sleep(Duration::from_millis(2));
            }
        }

        /// Frames until the catalog the stepper and the Annotations panel read holds `id`: read
        /// again after the change, a decoded alias resolved.
        fn catalog_holds(&mut self, id: &str) {
            self.until(&format!("{id} in the catalog"), |s| {
                s.navigation.marks().is_some_and(|m| {
                    m.markers.iter().any(|m| m.id == id)
                        || m.aliases.iter().any(|(_, a)| a.id == id && a.end.is_some())
                })
            });
        }

        /// The form's title: the strong label over its Add or Apply.
        fn title(&mut self) -> String {
            let nodes = self.seen().0;
            let button = (nodes.iter())
                .filter(|n| n.role == egui::accesskit::Role::Button)
                .find(|n| n.label == "Add" || n.label == "Apply")
                .expect("Add or Apply")
                .rect;
            (nodes.iter())
                .filter(|n| n.role == egui::accesskit::Role::Label)
                .filter(|n| {
                    n.rect.bottom() <= button.top() + 1.0 && n.rect.left() >= button.left() - 1.0
                })
                .max_by(|a, b| a.rect.top().total_cmp(&b.rect.top()))
                .map(|n| {
                    if n.label.is_empty() {
                        n.value.clone()
                    } else {
                        n.label.clone()
                    }
                })
                .expect("the form's title")
        }

        /// Clicks the button `label` names in the ask about the form's changes, not the form's
        /// of the same words.
        fn answer(&mut self, label: &str) {
            let nodes = self.whole(vec![]);
            let ask = *at(&nodes, annotation_edit::ASK);
            let button = (nodes.iter())
                .filter(|(l, r)| l == label && r.top() >= ask.bottom() - 1.0)
                .map(|(_, r)| *r)
                .min_by(|a, b| a.top().total_cmp(&b.top()))
                .unwrap_or_else(|| panic!("{label} in the ask"));
            self.click(button.center());
        }

        /// Types `text` into the form's field that `label` names, in place of what it holds.
        fn retype(&mut self, label: &str, text: &str) {
            let at = field(&self.seen().0, label).rect.center();
            self.click(at);
            self.whole(vec![pressed_with(egui::Key::A, egui::Modifiers::COMMAND)]);
            self.whole(vec![egui::Event::Text(text.into())]);
        }

        /// The decode of none, its dialog's SWD added and saved: a decoder change the sidecar
        /// takes.
        fn add_swd(&mut self) {
            self.press("Decoders");
            self.press("Add decoder…");
            self.heard_until("the dialog", |said| said.iter().any(|l| l == "SWD"));
            self.press("SWD");
            self.press("Save");
        }

        /// Where the first row's handle lies: lower while the lane of notes is laid out over the
        /// rows.
        fn first_row(&mut self) -> egui::Rect {
            *at(&self.whole(vec![]), "Height of SWCLK")
        }

        /// Draws frames until every figure of the readout is read: Copy's text holds no "…", and
        /// the viewer has answered. Gives that text's lines.
        fn settled(&mut self) -> Vec<String> {
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                self.drawn(vec![]);
                let lines = copied(self);
                if !lines.iter().any(|l| l.contains(WAITING)) && !self.viewer.busy() {
                    return lines;
                }
                assert!(Instant::now() < deadline, "still reading: {lines:?}");
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        /// Clicks the middle of the plot, which places A and gives the plot the keys, and draws
        /// until every figure is read.
        fn click_plot(&mut self) {
            let nodes = self.drawn(vec![]);
            let (_, plot) = (nodes.iter())
                .find(|(l, _)| l.starts_with("Plot."))
                .expect("the plot");
            self.click_drawn(plot.center());
            assert!(self.cursors.ticks()[0].is_some(), "the click placed A");
            self.settled();
        }
    }

    /// The wheel turned by `delta` points over `at`: a frame's events.
    fn wheel(at: egui::Pos2, delta: egui::Vec2) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(at),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    }

    /// The View menu's items do what their keys do on the plot: Zoom in zooms the window by 1.6
    /// about its middle, and Fit the whole capture shows it whole, each trace at its whole range.
    #[test]
    fn the_view_menus_items_do_what_their_keys_do() {
        let mut capture = Scene::energy(egui::vec2(1000.0, 700.0));
        capture.view_item("Zoom in");
        let Window::At(w) = capture.state.window.clone() else {
            panic!("zoomed in: {:?}", capture.state.window);
        };
        let by = (1920000 - 480000) as f64 / (w.end - w.start) as f64;
        assert!((by / 1.6 - 1.0).abs() < 1e-6, "in by {by}");
        assert!(
            (w.start + w.end - 480000 - 1920000).abs() <= 2,
            "about the middle: {w:?}"
        );
        capture.view_item("Fit the whole capture");
        assert_eq!(capture.state.window, ViewState::default().window);
        assert!(
            capture
                .traces
                .iter()
                .all(|t| matches!(t.y, Y::Fixed { .. }))
        );
    }

    /// In the desktop face the app wears, the View menu's shortcuts draw their arrows in the font
    /// a button lays them out in; egui's own fonts don't.
    #[test]
    fn the_view_menus_shortcuts_draw_in_the_desktop_face() {
        let drawn = |ctx: &egui::Context| {
            ctx.run_ui(egui::RawInput::default(), |_| {})
                .drop_without_applying_deltas();
            let font = egui::TextStyle::Button.resolve(&ctx.global_style());
            VIEW.iter()
                .all(|(_, _, shows)| ctx.fonts_mut(|f| f.has_glyphs(&font, shows)))
        };
        let ctx = egui::Context::default();
        assert!(!drawn(&ctx), "egui's own fonts draw ↑ and ↓");
        escapement_tickwave_desktop::install(&ctx);
        assert!(drawn(&ctx));
    }

    /// The value scales among the nodes a frame gave.
    fn scales(nodes: Vec<(String, egui::Rect)>) -> Vec<(String, egui::Rect)> {
        let scale = |(label, _): &(String, egui::Rect)| label.starts_with("Scale of");
        nodes.into_iter().filter(scale).collect()
    }

    /// In the desktop face the app wears, the focus ring round each row's height handle, which
    /// Tab brings, covers no name or value in the names column: on identify-swd's two lanes, and
    /// on Verge's layout, one trace over three lanes.
    #[test]
    fn a_handles_focus_ring_covers_no_label() {
        let dir = tempfile::tempdir().unwrap();
        let verge = dir.path().join("verge.toml");
        fs::write(
            &verge,
            r#"format = "tickwave-annotations/1"
recording_id = "blake3:d9a38a24d16a4cdb984ed2a901f89973b02a8c44d80cf3a5deed33b489148326"

[view]
channels = ["I", "range", "under_range", "DIO0"]
"#,
        )
        .unwrap();
        let opened = [
            (fixture("identify-swd.tickwave"), None, 2),
            (fixture("energy.tickwave"), Some(verge), 4),
        ];
        for (recording, sidecar, handles) in opened {
            let ctx = context(true);
            let palette = Palette::from(&escapement_tickwave_desktop::DAY);
            let size = egui::vec2(1440.0, 800.0);
            let mut capture = Capture::open(&ctx, recording.clone(), sidecar).unwrap();
            let frame = |capture: &mut Capture, events: Vec<egui::Event>| {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    events,
                    ..Default::default()
                };
                ctx.run_ui(input, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        capture.controls(ui, &palette);
                        capture.picker(ui);
                    });
                    capture.show(ui, &palette);
                    capture.home(ui.ctx());
                    escapement_tickwave_desktop::focus_ring(ui.ctx());
                })
            };
            let deadline = Instant::now() + Duration::from_secs(5);
            while capture.viewer.answer().is_none() || capture.viewer.busy() {
                assert!(Instant::now() < deadline, "no answer");
                frame(&mut capture, vec![]).drop_without_applying_deltas();
                std::thread::sleep(Duration::from_millis(10));
            }
            let mut ringed = vec![];
            for _ in 0..30 {
                frame(&mut capture, vec![pressed(egui::Key::Tab)]).drop_without_applying_deltas();
                // What the frame drew, taken before its output drops: dropped as a failing
                // assertion unwinds, an output that carries texture changes aborts the run.
                let out = frame(&mut capture, vec![]);
                let update = out.platform_output.accesskit_update.as_ref().unwrap();
                let focused = (update.nodes.iter())
                    .find(|(id, _)| *id == update.focus)
                    .and_then(|(_, n)| n.label().map(str::to_owned));
                let shapes = || out.shapes.iter().map(|s| &s.shape);
                let rings: Vec<egui::Rect> = (shapes())
                    .filter_map(|s| match s {
                        egui::Shape::Rect(r)
                            if r.stroke.width == escapement_tickwave_desktop::FOCUS_WIDTH =>
                        {
                            Some(r.rect.expand(r.stroke.width))
                        }
                        _ => None,
                    })
                    .collect();
                let texts: Vec<(String, egui::Rect)> = (shapes())
                    .filter_map(|s| match s {
                        egui::Shape::Text(t) => {
                            Some((t.galley.text().to_owned(), t.visual_bounding_rect()))
                        }
                        _ => None,
                    })
                    .collect();
                out.drop_without_applying_deltas();
                if let Some(label) = focused.filter(|l| l.starts_with("Height of")) {
                    assert_eq!(rings.len(), 1, "{label}");
                    for (words, text) in &texts {
                        // Bounds that only touch share no ink.
                        assert!(
                            !rings[0].intersect(*text).is_positive(),
                            "{recording:?}: {label}'s ring {:?} over {words:?} at {text:?}",
                            rings[0],
                        );
                    }
                    ringed.push(label);
                }
            }
            ringed.sort();
            ringed.dedup();
            assert_eq!(ringed.len(), handles, "{recording:?}: {ringed:?}");
        }
    }

    /// The cursor readout's A, B and Δt are polite live regions, as the web view's readout is.
    #[test]
    fn the_cursor_readout_is_a_live_region() {
        let size = egui::vec2(1000.0, 700.0);
        let mut capture = Scene::energy(size);
        let ctx = capture.ctx.clone();
        let palette = Palette::from_visuals(&ctx.style_of(egui::Theme::Light).visuals);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        };
        let output = ctx.run_ui(input, |ui| capture.show(ui, &palette));
        let update = output.platform_output.accesskit_update.as_ref().unwrap();
        let mut live: Vec<String> = (update.nodes.iter())
            .filter(|(_, n)| n.live() == Some(egui::accesskit::Live::Polite))
            .filter_map(|(_, n)| n.value().or(n.label()).map(str::to_owned))
            .collect();
        output.drop_without_applying_deltas();
        live.sort();
        assert_eq!(live, ["A", "B", "Δt"].map(|name| format!("{name}  {NONE}")));
    }

    /// A measurement cell with no value reads "–", as every line does: an analog row's B and Δ
    /// with B not placed, on energy, and a lane's pulse at A inside a gap, middle-gap's A at
    /// 650 µs. No label says "—".
    #[test]
    fn a_cell_with_no_value_reads_none() {
        let ctx = context(false);
        let labels = |name: &str, a: i64| {
            let mut capture = Scene::new(&ctx, fixture(name), None, egui::vec2(1400.0, 900.0));
            capture.measurements.open = true;
            capture.cursors.place_at(a);
            capture.settled();
            let nodes = capture.drawn(vec![]);
            nodes.into_iter().map(|(l, _)| l).collect::<Vec<_>>()
        };
        let energy = labels("energy.tickwave", 48_000);
        assert!(energy.contains(&format!("Δ  {NONE}")), "{energy:?}");
        let gap = labels("middle-gap.tickwave", 650_000);
        assert!(gap.contains(&format!("A  {NONE}")), "{gap:?}");
        for label in energy.iter().chain(&gap) {
            assert!(!label.contains('—'), "{label:?}");
        }
    }

    /// The stepper's count in `nodes`, between its ‹ and ›, without the room it holds.
    fn count(nodes: &[(String, egui::Rect)]) -> String {
        let (before, after) = (at(nodes, "\u{2039}"), at(nodes, "\u{203a}"));
        (nodes.iter())
            .find(|(_, r)| {
                r.center().x > before.right()
                    && r.center().x < after.left()
                    && (r.center().y - before.center().y).abs() < before.height()
            })
            .map(|(l, _)| l.trim_end_matches('\u{a0}').to_owned())
            .unwrap_or_else(|| panic!("no count in {nodes:?}"))
    }

    /// Where the text `starts` begins a galley of in `output`'s shapes.
    fn text_at(output: &egui::FullOutput, starts: &str) -> Option<egui::Pos2> {
        (output.shapes.iter()).find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().starts_with(starts) => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
    }

    /// The stepper on identify-swd with its sidecar starts on the first annotation's kind, `wait`,
    /// from no place: "– of 16". Its › goes to the first WAIT, "1 of 16", the window round it and
    /// its note focused.
    #[test]
    fn the_stepper_starts_on_the_first_kind_and_steps_from_no_place() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let mut capture = Scene::open(
            fixture("identify-swd.tickwave"),
            None,
            egui::vec2(1600.0, 900.0),
        );
        assert_eq!(capture.annotation_failure(), None);
        let nodes = capture.catalogued();
        assert_eq!(capture.stepper.kind(), (Some("wait"), false));
        assert_eq!(count(&nodes), "\u{2013} of 16");
        capture.click_drawn(at(&nodes, "\u{203a}").center());
        let nodes = capture.drawn(vec![]);
        assert_eq!(count(&nodes), "1 of 16");
        assert!(capture.state.note.is_some(), "its note focused");
        let Window::At(window) = capture.state.window.clone() else {
            panic!("a window round it: {:?}", capture.state.window);
        };
        assert!(window.end - window.start < 1_000_000, "{window:?}");
    }

    /// A note's click in the lane sets the stepper's kind and place, as the web view's `show`: the
    /// attach note, the only one of its kind, "1 of 1".
    #[test]
    fn a_notes_click_sets_the_steppers_kind_and_place() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let mut capture = Scene::open(
            fixture("identify-swd.tickwave"),
            None,
            egui::vec2(1600.0, 900.0),
        );
        capture.state.window = Window::At(376_600_000..377_200_000);
        capture.catalogued();
        let out = capture.frame(vec![]);
        let note = text_at(&out, "Attaching");
        out.drop_without_applying_deltas();
        let note = note.expect("the attach note drawn");
        capture.click_drawn(note);
        let nodes = capture.drawn(vec![]);
        assert_eq!(capture.stepper.kind(), (Some("attach"), false));
        assert_eq!(count(&nodes), "1 of 1");
    }

    /// The line saying what the navigation couldn't do, as `--at` with no such annotation
    /// leaves it.
    fn stale_problem(capture: &mut Capture) {
        jump(capture, "nope", None);
        let said = Some("No annotation named \"nope\".");
        assert_eq!(
            capture.navigation_problem.as_deref(),
            said,
            "the stale line"
        );
    }

    /// A pick in the Annotations panel focuses its note in the plot, as the web view's `show`
    /// does, and so does Go with an annotation's ID: attach picked from its row, reset-clock by
    /// Go.
    #[test]
    fn a_pick_in_the_panel_focuses_its_note() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Scene::open(fixture("identify-swd.tickwave"), None, size);
        capture.catalogued();
        capture.navigation.open = true;
        capture.whole(vec![]);
        let search = |capture: &mut Scene, id: &str| {
            let go = *at(&capture.whole(vec![]), "Go");
            capture.click(egui::pos2(go.left() - 40.0, go.center().y));
            capture.whole(vec![pressed_with(egui::Key::A, egui::Modifiers::COMMAND)]);
            capture.whole(vec![egui::Event::Text(id.into())]);
        };
        search(&mut capture, "attach");
        let title = "Attaching: line reset, select, line reset, then the first read";
        let nodes = capture.whole(vec![]);
        let row = (nodes.iter())
            .filter(|(l, r)| l == title && r.bottom() <= size.y)
            .min_by(|a, b| a.1.left().total_cmp(&b.1.left()))
            .map(|(_, r)| r.center())
            .unwrap_or_else(|| panic!("no row {title} in {nodes:?}"));
        capture.click(row);
        assert_eq!(capture.state.note.as_deref(), Some("attach"), "picked");
        search(&mut capture, "reset-clock");
        capture.press("Go");
        assert_eq!(capture.state.note.as_deref(), Some("reset-clock"), "by Go");
    }

    /// `--at` focuses its note and frames it; with `--window` it opens in that window. A window
    /// it can't take is said, and stays said once the annotation shows, framed as without one.
    #[test]
    fn at_focuses_its_note_and_opens_in_a_given_window() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let open = || Capture::open(&context(false), fixture("identify-swd.tickwave"), None);
        let attach = 376_719_436..377_140_560;
        let mut capture = open().unwrap();
        jump(&mut capture, "attach", None);
        assert_eq!(capture.state.note.as_deref(), Some("attach"));
        let framed = Window::At(navigation::around(attach, capture.length));
        assert_eq!(capture.state.window, framed);
        let mut capture = open().unwrap();
        jump(&mut capture, "attach", Some("376ms..378ms"));
        assert_eq!(capture.state.note.as_deref(), Some("attach"));
        assert_eq!(capture.state.window, Window::At(376_000_000..378_000_000));
        let mut capture = open().unwrap();
        jump(&mut capture, "attach", Some("378ms..376ms"));
        assert_eq!(capture.state.note.as_deref(), Some("attach"));
        assert_eq!(capture.state.window, framed);
        let said = "The requested window must increase and stay within the tick range.";
        assert_eq!(capture.navigation_problem.as_deref(), Some(said));
    }

    /// A step by › clears the line saying what the navigation couldn't do before.
    #[test]
    fn a_step_clears_a_stale_problem_line() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let mut capture = Scene::open(
            fixture("identify-swd.tickwave"),
            None,
            egui::vec2(1600.0, 900.0),
        );
        let nodes = capture.catalogued();
        stale_problem(&mut capture);
        capture.click_drawn(at(&nodes, "\u{203a}").center());
        let nodes = capture.drawn(vec![]);
        assert_eq!(count(&nodes), "1 of 16", "stepped");
        assert_eq!(capture.navigation_problem, None);
        let selected = capture.navigation.selected_id();
        assert_eq!(selected.as_deref(), Some("first-wait"), "in the panel");
    }

    /// `--window` with no `--at` holds the window for nothing after: the first step frames its
    /// annotation, first-wait.
    #[test]
    fn a_window_with_no_target_holds_for_no_step() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let mut capture = Scene::open(
            fixture("identify-swd.tickwave"),
            None,
            egui::vec2(1600.0, 900.0),
        );
        capture.open_at(OpenAt {
            id: None,
            window: Some(navigation::parse_window("376ms..378ms").unwrap()),
            persistence: None,
        });
        assert_eq!(capture.state.window, Window::At(376_000_000..378_000_000));
        let nodes = capture.catalogued();
        capture.click_drawn(at(&nodes, "\u{203a}").center());
        let first_wait = navigation::around(379_065_159..379_068_159, capture.length);
        assert_eq!(capture.state.window, Window::At(first_wait));
    }

    /// `--at` with a decoded item's citation that no annotation names finds the item, and
    /// focuses no note: there is none.
    #[test]
    fn a_citation_no_annotation_names_focuses_no_note() {
        if !generated("decoding.bundle.tickwave") {
            return;
        }
        let open = Capture::open(&context(false), fixture("decoding.bundle.tickwave"), None);
        let mut capture = open.unwrap();
        jump(&mut capture, "wire/transfer/377095057", None);
        assert_eq!(capture.navigation_problem, None);
        assert!(
            capture.decode.as_ref().unwrap().1.panel.selected.is_some(),
            "found"
        );
        assert_eq!(capture.state.note, None);
    }

    /// Showing an annotation drops a citation still being looked for: the window stays on what
    /// was shown last, and the line says nothing of the other.
    #[test]
    fn showing_drops_a_citation_still_looked_for() {
        let open = Capture::open(&context(false), fixture("identify-swd.tickwave"), None);
        let mut capture = open.unwrap();
        let attach = 376_719_436..377_140_560;
        capture.citation = Some("wire/transfer/1".into());
        capture.show_annotation("attach", Some(Destination::Marker(attach.clone())));
        capture.poll_navigation();
        assert_eq!(capture.navigation_problem, None);
        let framed = Window::At(navigation::around(attach, capture.length));
        assert_eq!(capture.state.window, framed);
    }

    /// A pick in the Annotations panel leaves its list where the reader turned it: the row picked
    /// stays where it was, and the first in view stays first.
    #[test]
    fn a_pick_in_the_panel_keeps_its_list_where_it_is() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Scene::desktop(fixture("identify-swd.tickwave"), None, size);
        capture.catalogued();
        capture.navigation.open = true;
        // The panel's rows in view, top first: the buttons under its search field.
        let rows = |capture: &mut Scene| {
            use egui::accesskit::Role;
            let nodes = capture.seen().0;
            let left = |n: &&Node| n.rect.left() < 800.0;
            let search = (nodes.iter())
                .filter(|n| n.role == Role::TextInput)
                .filter(left)
                .max_by(|a, b| a.rect.top().total_cmp(&b.rect.top()))
                .expect("the panel's search")
                .rect;
            let mut rows: Vec<(String, egui::Rect)> = (nodes.iter())
                .filter(|n| n.role == Role::Button && !n.label.is_empty())
                .filter(left)
                .filter(|n| n.rect.top() > search.bottom() && n.rect.bottom() <= size.y)
                .map(|n| (n.label.clone(), n.rect))
                .collect();
            rows.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
            rows
        };
        capture.turn(egui::pos2(200.0, size.y - 60.0), -100.0);
        let before = rows(&mut capture);
        assert!(before.len() >= 3, "{before:?}");
        capture.click(before[2].1.center());
        let picked = capture.navigation.selected().map(|s| s.title.to_string());
        assert_eq!(picked.as_ref(), Some(&before[2].0), "picked");
        let after = rows(&mut capture);
        assert_eq!(after[..3], before[..3], "the list where it was");
    }

    /// A note's click in the lane clears the line saying what the navigation couldn't do before,
    /// and the window is the one the graph framed the note in: for a point, the larger of ten
    /// closest spans and a 2000th of the capture either side, rounded out, where the
    /// navigation's own framing rounds in.
    #[test]
    fn a_notes_click_clears_a_stale_problem_line_and_keeps_the_graphs_window() {
        let (_dir, recording) = identify_copy(false);
        let here = 377_100_000;
        fs::write(
            Sidecar::adjacent(&recording),
            format!(
                "format = \"tickwave-annotations/1\"\nrecording_id = \"{CONTENT}\"\n\n\
                 [[annotation]]\nid = \"here\"\nstart = {here}\nlabel = \"Here\"\n"
            ),
        )
        .unwrap();
        let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
        capture.state.window = Window::At(377_000_000..377_200_000);
        capture.catalogued();
        stale_problem(&mut capture);
        let out = capture.frame(vec![]);
        let note = text_at(&out, "Here");
        out.drop_without_applying_deltas();
        capture.click_drawn(note.expect("the note drawn"));
        capture.drawn(vec![]);
        assert_eq!(capture.navigation_problem, None);
        assert_eq!(capture.state.note.as_deref(), Some("here"));
        let selected = capture.navigation.selected_id();
        assert_eq!(selected.as_deref(), Some("here"), "in the panel");
        let length = capture.length;
        let graphs = escapement_tickwave_egui::view::notes::around(here, Some(here), length, 2);
        assert_eq!(capture.state.window, Window::At(graphs.clone()));
        assert_ne!(graphs, navigation::around(here..here, length));
    }

    /// A frame's labelled nodes and the focused node's label.
    type Seen = (Vec<(String, egui::Rect)>, Option<String>);

    /// Nothing in the stepper moves, in the desktop face: the dropdown, ‹, the count and › hold
    /// their places from the first frame through "– of 16", "16 of 16" and another kind's
    /// "1 of 1".
    #[test]
    fn the_stepper_holds_its_places() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let mut capture = Scene::desktop(
            fixture("identify-swd.tickwave"),
            None,
            egui::vec2(1600.0, 900.0),
        );
        let places = |nodes: &[(String, egui::Rect)]| -> Vec<(f32, f32)> {
            let (before, after) = (at(nodes, "\u{2039}"), at(nodes, "\u{203a}"));
            let count = (nodes.iter())
                .find(|(_, r)| {
                    r.center().x > before.right()
                        && r.center().x < after.left()
                        && (r.center().y - before.center().y).abs() < before.height()
                })
                .map(|(_, r)| *r)
                .unwrap_or_else(|| panic!("no count in {nodes:?}"));
            let kind = *at(nodes, "Step through");
            [kind, *before, count, *after]
                .iter()
                .map(|r| (r.left(), r.right()))
                .collect()
        };
        let (first, _) = capture.ringed(vec![]);
        let held = places(&first);
        let mut counts = vec![];
        let seen = |nodes: &[(String, egui::Rect)], counts: &mut Vec<String>| {
            assert_eq!(places(nodes), held, "at {}", count(nodes));
            counts.push(count(nodes));
        };
        seen(&first, &mut counts);
        capture.ringed_catalogued();
        let (nodes, _) = capture.ringed(vec![]);
        seen(&nodes, &mut counts);
        for events in click(at(&nodes, "\u{2039}").center()) {
            capture.ringed(events);
        }
        let (nodes, _) = capture.ringed(vec![]);
        seen(&nodes, &mut counts);
        capture
            .capture
            .stepper
            .show(&capture.capture.navigation, "attach");
        let (nodes, _) = capture.ringed(vec![]);
        seen(&nodes, &mut counts);
        assert_eq!(
            counts[counts.len() - 3..],
            ["\u{2013} of 16", "16 of 16", "1 of 1"]
        );
    }

    /// A kind longer than the dropdown is cut short in it, the stepper holding its places, and
    /// read whole as the dropdown's value.
    #[test]
    fn a_long_kind_is_cut_short_and_nothing_moves() {
        let long = "a-kind-whose-name-is-far-longer-than-the-dropdown-is-wide";
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("capture.tickwave");
        fs::copy(fixture("identify-swd.tickwave"), &recording).unwrap();
        fs::write(
            Sidecar::adjacent(&recording),
            format!(
                r#"format = "tickwave-annotations/1"
recording_id = "{CONTENT}"

[[annotation]]
id = "short"
start = 376800000
kind = "a"
label = "Short"

[[annotation]]
id = "long"
start = 376900000
kind = "{long}"
label = "Long"
"#
            ),
        )
        .unwrap();
        let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
        capture.ringed_catalogued();
        let places = |nodes: &[(String, egui::Rect)]| -> Vec<(f32, f32)> {
            ["Step through", "\u{2039}", "\u{203a}"]
                .iter()
                .map(|l| at(nodes, l))
                .map(|r| (r.left(), r.right()))
                .collect()
        };
        let (nodes, _) = capture.ringed(vec![]);
        assert_eq!(capture.stepper.kind(), (Some("a"), false));
        let short = places(&nodes);
        capture
            .capture
            .stepper
            .show(&capture.capture.navigation, "long");
        let (nodes, _) = capture.ringed(vec![]);
        assert_eq!(capture.stepper.kind(), (Some(long), false));
        assert_eq!(
            places(&nodes),
            short,
            "the dropdown and the steps hold their places"
        );
        at(&nodes, &format!("Step through: {long}"));
    }

    /// A step button the step turns off hands its focus to the kind dropdown, as the web view's:
    /// › twice by its key, then ‹ to the first, where ‹ goes off.
    #[test]
    fn a_step_button_turned_off_hands_its_focus_to_the_dropdown() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let mut capture = Scene::desktop(
            fixture("identify-swd.tickwave"),
            None,
            egui::vec2(1600.0, 900.0),
        );
        capture.ringed_catalogued();
        capture.focus_on(pressed(egui::Key::Tab), "\u{203a}");
        for _ in 0..2 {
            capture.ringed(vec![pressed(egui::Key::Enter)]);
            capture.ringed(vec![]);
        }
        let (nodes, _) = capture.ringed(vec![]);
        assert_eq!(count(&nodes), "2 of 16");
        let back = pressed_with(egui::Key::Tab, egui::Modifiers::SHIFT);
        capture.focus_on(back, "\u{2039}");
        capture.ringed(vec![pressed(egui::Key::Enter)]);
        capture.ringed(vec![]);
        let (nodes, focused) = capture.ringed(vec![]);
        assert_eq!(count(&nodes), "1 of 16");
        assert_eq!(focused.as_deref(), Some("Step through"));
    }

    /// `nodes`' labels from the top of the screen, each no-break space a space, as a reader
    /// hears them.
    fn heard(nodes: &[(String, egui::Rect)]) -> Vec<String> {
        let mut nodes = nodes.to_vec();
        nodes.sort_by(|a, b| {
            (a.1.top(), a.1.left())
                .partial_cmp(&(b.1.top(), b.1.left()))
                .unwrap()
        });
        nodes
            .iter()
            .map(|(l, _)| l.replace('\u{a0}', " "))
            .collect()
    }

    /// Once the catalog is read, the count of what reading the markers left out speaks in the
    /// status line, and the list heads the Annotations panel: unavailable.tickwave's three, one
    /// past the length and two naming channels this version can't read; later.bundle.tickwave's
    /// note of a table a later version holds.
    #[test]
    fn what_reading_left_out_is_counted_and_listed() {
        let cases = [
            (
                "unavailable.tickwave",
                "3 left out of the annotations",
                &[
                    "verge/z: starts at or past the length, 100000",
                    "verge/a: names channel \"V\", which this version can't read",
                    "verge/b: names channel \"E\", which this version can't read",
                ][..],
            ),
            (
                "later.bundle.tickwave",
                "1 left out of the annotations",
                &[
                    "the TOML file: \"tickwave-annotations/1.9\" is newer than this reader, \
                     which leaves out chart",
                ][..],
            ),
        ];
        for (name, line, listed) in cases {
            if !generated(name) {
                continue;
            }
            let mut capture = Scene::open(fixture(name), None, egui::vec2(1600.0, 900.0));
            assert_eq!(capture.left_out_line(), None, "{name} before the catalog");
            capture.catalogued();
            assert_eq!(capture.left_out_line().as_deref(), Some(line), "{name}");
            capture.navigation.open = true;
            capture.whole(vec![]);
            let labels = heard(&capture.whole(vec![]));
            let head = labels.iter().position(|l| *l == format!("{line}:"));
            let head = head.unwrap_or_else(|| panic!("{name}: no head in {labels:?}"));
            let shown: Vec<&String> = (labels.iter())
                .filter(|l| listed.contains(&l.as_str()))
                .collect();
            assert_eq!(shown, listed, "{name}: {labels:?}");
            let search = labels.iter().position(|l| l == "Search or enter an ID");
            assert!(
                search.is_none_or(|s| s > head),
                "{name}: the list heads the panel"
            );
        }
    }

    /// A sidecar with three problems opens the capture without it, and lists them under the
    /// toolbar from the first frame, under the web's lead, a line each, in place of the toolbar's
    /// one-line notice. Close puts the box away.
    #[test]
    fn a_sidecars_problems_are_listed_a_line_each_and_the_box_closes() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("capture.tickwave");
        fs::copy(fixture("identify-swd.tickwave"), &recording).unwrap();
        fs::write(
            Sidecar::adjacent(&recording),
            format!(
                r#"format = "tickwave-annotations/1"
recording_id = "{CONTENT}"

[[annotation]]
id = "nowhere"
start = 376800000
channels = ["NOPE"]

[[annotation]]
id = "backwards"
start = 376800000
end = 376700000

[[annotation]]
id = "late"
start = 999999999999
"#
            ),
        )
        .unwrap();
        // The desktop face, whose Close is taller than the lead: the box cut its list off in it.
        let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
        assert_eq!(capture.failure(), None, "no toolbar notice");
        let nodes = capture.whole(vec![]);
        let labels = heard(&nodes);
        let lead = (labels.iter())
            .position(|l| l == PROBLEMS_LEAD)
            .unwrap_or_else(|| panic!("no lead in {labels:?}"));
        let problems: Vec<&str> = (labels.iter())
            .filter(|l| l.starts_with("annotation "))
            .map(String::as_str)
            .collect();
        let three = [
            "annotation 1: no channel \"NOPE\"",
            "annotation 2: ends before it starts",
            "annotation 3: ticks 999999999999 to 999999999999 fall outside the capture, 0..523583100",
        ];
        assert_eq!(problems, three, "{labels:?}");
        let first = labels.iter().position(|l| l.starts_with("annotation "));
        assert!(
            first.is_some_and(|f| f > lead),
            "under the lead: {labels:?}"
        );
        // Drawn whole, frames on: AccessKit gives a line the box cuts off too.
        for _ in 0..3 {
            capture.whole(vec![]);
        }
        // The lines drawn, each with its bounds and clip, taken before the output drops:
        // dropped as a failing assertion unwinds, an output that carries texture changes aborts
        // the run.
        let out = capture.whole_output(vec![]);
        let drawn: Vec<(String, egui::Rect, egui::Rect)> = (out.shapes.iter())
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(text) if text.galley.text().starts_with("annotation ") => Some((
                    text.galley.text().to_owned(),
                    text.visual_bounding_rect(),
                    s.clip_rect,
                )),
                _ => None,
            })
            .collect();
        out.drop_without_applying_deltas();
        for (words, bounds, clip) in &drawn {
            assert!(
                clip.contains_rect(*bounds),
                "{words:?} cut off: {bounds:?} in {clip:?}"
            );
        }
        assert_eq!(drawn.len(), 3);
        capture.click(at(&nodes, "Close").center());
        let labels = heard(&capture.whole(vec![]));
        assert!(!labels.iter().any(|l| l == PROBLEMS_LEAD), "{labels:?}");
        assert!(
            !labels.iter().any(|l| l.starts_with("annotation ")),
            "{labels:?}"
        );
    }

    /// A copy of identify-swd, with its sidecar and the file it includes where `sidecar`, in a
    /// folder of its own, so a save writes nothing of the fixtures.
    fn identify_copy(sidecar: bool) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("identify-swd.tickwave");
        fs::copy(fixture("identify-swd.tickwave"), &recording).unwrap();
        if sidecar {
            for name in ["identify-swd.annotations.toml", "identify-swd.swd.jsonl"] {
                fs::copy(fixture(name), dir.path().join(name)).unwrap();
            }
        }
        (dir, recording)
    }

    /// The editor list's row of annotation `id`: its words start with the id.
    fn row_of(nodes: &[(String, egui::Rect)], id: &str) -> Option<egui::Rect> {
        let (dot, comma) = (format!("{id} · "), format!("{id}, "));
        (nodes.iter())
            .find(|(l, _)| l == id || l.starts_with(&dot) || l.starts_with(&comma))
            .map(|(_, r)| *r)
    }

    /// The ids of the notes the graph's answer holds in its window: the lane's page.
    fn lane_ids(capture: &Capture) -> Vec<String> {
        let answer = capture.viewer.answer();
        (answer.iter())
            .flat_map(|a| a.markers.window.entries.iter())
            .map(|m| m.annotation.id.clone())
            .collect()
    }

    /// An alias of a decoded item added in the editor resolves: the decode binds again in place,
    /// as it binds a sidecar's aliases only as it starts, once, the item the panel shows still
    /// selected.
    #[test]
    fn an_alias_added_binds_the_decode_again() {
        if !generated("decoding.bundle.tickwave") {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("decoding.bundle.tickwave");
        fs::copy(fixture("decoding.bundle.tickwave"), &recording).unwrap();
        let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
        capture.state.window = Window::At(377_000_000..377_600_000);
        let t = Instant::now();
        loop {
            capture.whole(vec![]);
            let (decode, state) = capture.decode.as_mut().unwrap();
            if let Ok(Some(_)) = decode.select_citation(state, "wire/transfer/377230978") {
                break;
            }
            assert!(t.elapsed() < Duration::from_secs(20), "the item selected");
            std::thread::sleep(Duration::from_millis(2));
        }
        let selected = capture.decode.as_ref().unwrap().1.panel.selected;
        let starts = capture.starts;
        capture.edit();
        capture.state.selection = Some(377_200_000..377_300_000);
        capture.press("New annotation");
        let nodes = capture.whole(vec![]);
        let reference = at(&nodes, "Reference");
        let field = egui::pos2(reference.right() + 120.0, reference.center().y);
        capture.click(field);
        let typed = egui::Event::Text("wire/transfer/377230978".into());
        capture.whole(vec![typed]);
        capture.press("Add");
        capture.landed();
        // An alias, not a span: resolved by the decode, from the start of the transfer that
        // holds the citation's tick (377.230478 ms, as the Selected panel says).
        let t = Instant::now();
        loop {
            let marks = capture.navigation.marks();
            let alias = (marks.iter().flat_map(|m| &m.aliases))
                .find(|(_, a)| a.id == "annotation")
                .map(|(_, a)| (a.start, a.end));
            if let Some((start, Some(_))) = alias {
                assert_eq!(start, 377_230_478);
                break;
            }
            assert!(
                t.elapsed() < Duration::from_secs(20),
                "the alias resolved: {alias:?}"
            );
            capture.whole(vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(capture.starts, starts + 1, "bound again once");
        let now = capture.decode.as_ref().unwrap().1.panel.selected;
        assert_eq!(now, selected, "the item still selected");
    }

    /// An alias the decode resolved stays resolved through a change that leaves the aliases as
    /// they were: the decode, which says what changed only once, isn't started again, and the
    /// catalog read again takes what it said from the one before.
    #[test]
    fn a_resolved_alias_stays_resolved_through_a_reload() {
        if !generated("decoding.bundle.tickwave") {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("decoding.bundle.tickwave");
        fs::copy(fixture("decoding.bundle.tickwave"), &recording).unwrap();
        let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
        capture.state.window = Window::At(377_000_000..377_600_000);
        let resolved = |capture: &Capture| {
            let marks = capture.navigation.marks();
            (marks.iter().flat_map(|m| &m.aliases))
                .any(|(_, a)| a.id == "first-read" && a.end.is_some())
        };
        capture.until("first-read resolved", |c| resolved(c));
        capture.edit();
        capture.state.selection = Some(377_200_000..377_300_000);
        capture.press("New annotation");
        capture.press("Add");
        capture.landed();
        capture.catalog_holds("annotation");
        for _ in 0..10 {
            capture.whole(vec![]);
        }
        assert!(resolved(&capture), "first-read after the reload");
    }

    /// An alias whose reference an edit changes to an item no decode holds keeps no place of the
    /// item it cited before, in any frame from the one that reads the catalog again: the decode
    /// bound again says where the new one is.
    #[test]
    fn an_alias_whose_reference_changed_waits_and_keeps_no_old_place() {
        if !generated("decoding.bundle.tickwave") {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("decoding.bundle.tickwave");
        fs::copy(fixture("decoding.bundle.tickwave"), &recording).unwrap();
        let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
        capture.state.window = Window::At(377_000_000..377_600_000);
        let current = Some((Look::Current, 377_094_557));
        capture.until("first-read resolved", |c| {
            c.navigation.alias("first-read").and_then(|a| a.1) == current
        });
        let (old, _) = capture.navigation.alias("first-read").unwrap();
        assert_eq!(old, "wire/transfer/377095057");
        capture.navigation.select_id("first-read");
        capture.edit();
        let nodes = capture.whole(vec![]);
        let reference = at(&nodes, "Reference");
        capture.click(egui::pos2(reference.right() + 120.0, reference.center().y));
        let all = pressed_with(egui::Key::A, egui::Modifiers::COMMAND);
        capture.whole(vec![all]);
        let typed = egui::Event::Text("wire/transfer/1".into());
        capture.whole(vec![typed]);
        capture.press("Apply");
        capture.landed();
        capture.until("the catalog read again", |c| {
            c.navigation.alias("first-read").map(|a| a.0) == Some("wire/transfer/1")
        });
        // Until the decode bound again says the item isn't there, every frame: unbound, then
        // pending at the citation's tick, then missing there.
        let t = Instant::now();
        loop {
            let (_, state) = capture.navigation.alias("first-read").unwrap();
            if state == Some((Look::Missing, 1)) {
                break;
            }
            assert!(
                matches!(state, None | Some((Look::Pending, 1))),
                "{state:?}"
            );
            assert!(t.elapsed() < Duration::from_secs(20), "first-read missing");
            capture.whole(vec![]);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// The field or button in the form's row that `label` names: the first control right of it.
    fn field<'a>(nodes: &'a [Node], label: &str) -> &'a Node {
        use egui::accesskit::Role;
        let name = (nodes.iter())
            .find(|n| n.role == Role::Label && (n.label == label || n.value == label))
            .unwrap_or_else(|| panic!("{label}'s label"));
        let y = name.rect.center().y;
        (nodes.iter())
            .filter(|n| {
                matches!(
                    n.role,
                    Role::TextInput | Role::MultilineTextInput | Role::Button | Role::ComboBox
                ) && n.rect.left() > name.rect.right()
                    && n.rect.top() <= y + 12.0
                    && n.rect.bottom() >= y - 12.0
            })
            .min_by(|a, b| a.rect.left().total_cmp(&b.rect.left()))
            .unwrap_or_else(|| panic!("{label}'s field"))
    }

    fn pressed(key: egui::Key) -> egui::Event {
        pressed_with(key, egui::Modifiers::NONE)
    }

    fn pressed_with(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    /// The editor's list: every annotation in sidecar order, the hand-written file's then the
    /// generator's lines, each in the web's words (`renderList`): "id · kind · label", its times,
    /// and "names X" for an alias or "from src, named Y" for a generated one. The expected rows
    /// are identify-swd.annotations.toml's and identify-swd.swd.jsonl's, read by hand. The row
    /// drawn says the same.
    #[test]
    fn the_editors_list_holds_every_annotation_in_sidecar_order() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let (_dir, recording) = identify_copy(true);
        let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
        capture.edit();
        let rows = capture.editing.document().unwrap().rows();
        // 8 hand-written, and the generator file's 688 lines less its first.
        assert_eq!(rows.len(), 8 + 687);
        let ids: Vec<&str> = (rows.iter().take(9))
            .map(|r| r[0].split(" · ").next().unwrap())
            .collect();
        assert_eq!(
            ids,
            [
                "first-wait",
                "attach",
                "line-reset",
                "jtag-to-swd",
                "dpidr-read",
                "dpidr-request",
                "dpidr-ack",
                "reset-clock",
                "swd/reset/376719436"
            ]
        );
        let row = |what: &str, when: &str, from: &str| -> [String; 3] {
            [what.into(), when.into(), from.into()]
        };
        assert_eq!(
            rows[0],
            row(
                "first-wait · wait · The target answers WAIT",
                "379.065159 ms to 379.068159 ms",
                "names swd/wait/379065159"
            )
        );
        assert_eq!(
            rows[1],
            row(
                "attach · attach · Attaching: line reset, select, line reset, then the first read",
                "376.719436 ms to 377.140560 ms",
                ""
            )
        );
        assert_eq!(
            rows[8],
            row(
                "swd/reset/376719436 · reset · line reset, 51 clocks",
                "376.719436 ms to 376.774581 ms",
                "from swd, named line-reset"
            )
        );
        assert_eq!(
            rows[10],
            row(
                "swd/reset/376944982 · reset · line reset, 51 clocks",
                "376.944982 ms to 377.000125 ms",
                "from swd"
            )
        );
        let nodes = capture.whole(vec![]);
        assert!(
            nodes.iter().any(|(l, _)| l
                == "first-wait · wait · The target answers WAIT, 379.065159\u{a0}ms to \
                    379.068159\u{a0}ms, names swd/wait/379065159"),
            "{nodes:?}"
        );
    }

    /// ↑ and ↓ beside a hand-written row move it in the file; the first can't go up. A generated
    /// row has neither.
    #[test]
    fn the_arrows_move_a_hand_written_annotation() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let (_dir, recording) = identify_copy(true);
        let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
        capture.edit();
        let nodes = capture.seen().0;
        let arrow = |label: &str| (nodes.iter()).find(|n| n.label == label).map(|n| n.off);
        assert_eq!(
            arrow("Move up: first-wait"),
            Some(true),
            "the first can't go up"
        );
        assert_eq!(arrow("Move down: first-wait"), Some(false));
        capture.press("Move down: first-wait");
        capture.landed();
        let order = |capture: &Capture| {
            let text = capture.editing.document().unwrap().text().to_owned();
            (
                text.find("id = \"attach\"").unwrap(),
                text.find("id = \"first-wait\"").unwrap(),
            )
        };
        let (attach, first) = order(&capture);
        assert!(attach < first, "moved down");
        let rows = capture.editing.document().unwrap().rows();
        assert!(rows[0][0].starts_with("attach · "), "{:?}", rows[0]);
        assert!(rows[1][0].starts_with("first-wait · "), "{:?}", rows[1]);
        capture.press("Move up: first-wait");
        capture.landed();
        let (attach, first) = order(&capture);
        assert!(first < attach, "and up again");
        // The form follows the annotation it shows as it moves: Apply then changes that one.
        capture.press_row("attach");
        capture.press("Move up: attach");
        capture.landed();
        let rows = capture.editing.document().unwrap().rows();
        assert!(rows[0][0].starts_with("attach · "), "{:?}", rows[0]);
        capture.retype("Label", "Attaching");
        let nodes = capture.whole(vec![]);
        let apply = (nodes.iter())
            .filter(|(l, _)| l == "Apply")
            .map(|(_, r)| *r)
            .min_by(|a, b| a.top().total_cmp(&b.top()))
            .unwrap();
        capture.click(apply.center());
        capture.landed();
        let doc = capture.editing.document().unwrap();
        assert_eq!(doc.problem(), None);
        let text = doc.text();
        let table = |id: &str| {
            let at = text.find(&format!("id = \"{id}\"")).unwrap();
            text[at..]
                .split("[[annotation]]")
                .next()
                .unwrap()
                .to_owned()
        };
        assert!(table("attach").contains("label = \"Attaching\""), "{text}");
        assert!(
            table("first-wait").contains("The target answers WAIT"),
            "{text}"
        );
        // The last hand-written row and the first generated one, in view together: arrows on the
        // one, none on the other, and the last can't go down.
        let (_, nodes) = capture.show_row("swd/reset/376719436");
        let has = |label: &str| nodes.iter().any(|(l, _)| l == label);
        assert!(
            has("Move up: reset-clock") && has("Move down: reset-clock"),
            "{nodes:?}"
        );
        assert!(!has("Move up: swd/reset/376719436") && !has("Move down: swd/reset/376719436"));
        let last = (capture.seen().0.into_iter()).find(|n| n.label == "Move down: reset-clock");
        assert!(last.unwrap().off, "the last can't go down");
    }

    /// Another annotation picked while the form differs from the one it shows asks first.
    /// Keep editing stays with the changes; Discard drops them and takes the other; Apply applies
    /// them, then takes the other. With the form as it opened, nothing is asked.
    #[test]
    fn picking_another_annotation_asks_first_where_the_form_has_changes() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let (_dir, recording) = identify_copy(true);
        let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
        capture.edit();
        let before = capture.editing.document().unwrap().text().to_owned();
        let asked = |capture: &Capture| capture.editing.document().unwrap().asking();
        // Unchanged: nothing asked.
        capture.press_row("attach");
        assert_eq!(capture.title(), "attach");
        capture.press_row("dpidr-read");
        assert!(!asked(&capture));
        assert_eq!(capture.title(), "dpidr-read");
        // Keep editing.
        capture.retype("Label", "Reading DPIDR");
        capture.press_row("attach");
        assert!(asked(&capture));
        let said = heard(&capture.whole(vec![]));
        assert!(said.iter().any(|l| l == annotation_edit::ASK), "{said:?}");
        capture.answer("Keep editing");
        assert!(!asked(&capture));
        assert_eq!(capture.title(), "dpidr-read");
        let nodes = capture.seen().0;
        assert_eq!(field(&nodes, "Label").value, "Reading DPIDR");
        // Discard.
        capture.press_row("attach");
        capture.answer("Discard");
        assert_eq!(capture.title(), "attach");
        assert_eq!(capture.editing.document().unwrap().text(), before);
        // Apply.
        capture.retype("Label", "Attach");
        capture.press_row("first-wait");
        capture.answer("Apply");
        capture.landed();
        let text = capture.editing.document().unwrap().text().to_owned();
        assert!(text.contains("label = \"Attach\"\n"), "{text}");
        assert_eq!(capture.title(), "first-wait");
    }

    /// An alias's span and channels are the annotation's it names, shown with their fields off and
    /// its times in the list's words; the form keeps its height from a span's annotation to an alias.
    #[test]
    fn an_aliass_span_and_channels_are_off_and_the_form_keeps_its_height() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let (_dir, recording) = identify_copy(true);
        let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
        capture.edit();
        let form = |capture: &mut Scene| {
            let nodes = capture.seen().0;
            let f = |label: &str| {
                let n = field(&nodes, label);
                (n.label.clone(), n.value.clone(), n.off)
            };
            let foot = field(&nodes, "Text").rect.bottom();
            ([f("Label"), f("Start"), f("End"), f("Channels")], foot)
        };
        capture.press_row("attach");
        let (span, foot) = form(&mut capture);
        assert_eq!(span[1].1, "376.719436 ms");
        assert!(!span[1].2 && !span[2].2 && !span[3].2, "{span:?}");
        assert_eq!(span[3].0, "2 channels");
        capture.press_row("first-wait");
        let (alias, held) = form(&mut capture);
        assert!(!alias[0].2, "the label takes changes");
        assert_eq!(
            (alias[1].1.as_str(), alias[1].2),
            ("379.065159 ms", true),
            "the start of swd/wait/379065159"
        );
        assert_eq!((alias[2].1.as_str(), alias[2].2), ("379.068159 ms", true));
        assert_eq!((alias[3].0.as_str(), alias[3].2), ("SWDIO", true));
        assert_eq!(held, foot, "the form keeps its height");
    }

    /// A sidecar whose generator file holds one line with a label, a kind and a text.
    fn events_copy() -> (tempfile::TempDir, PathBuf) {
        let (dir, recording) = identify_copy(false);
        let hand = format!(
            "format = \"tickwave-annotations/1\"\nrecording_id = \"{CONTENT}\"\n\
             include = [\"identify-swd.events.jsonl\"]\n"
        );
        let generated = format!(
            "{{\"format\":\"tickwave-annotations/1\",\"source\":\"events\",\"recording_id\":\"{CONTENT}\"}}\n\
             {{\"id\":\"ready\",\"start\":377100000,\"end\":377120000,\"label\":\"Target ready\",\
             \"kind\":\"event\",\"text\":\"The target answers.\"}}\n"
        );
        fs::write(Sidecar::adjacent(&recording), hand).unwrap();
        fs::write(dir.path().join("identify-swd.events.jsonl"), generated).unwrap();
        (dir, recording)
    }

    /// Text drawn whose words start with `starts`, inside `rect`.
    fn drawn_in(texts: &[(String, egui::Rect)], starts: &str, rect: egui::Rect) -> bool {
        (texts.iter()).any(|(t, r)| t.starts_with(starts) && rect.contains(r.center()))
    }

    /// A generated annotation in the form is read-only. Name it opens a new alias of it, whose
    /// empty Label, Kind and Text show the generated one's as hints, its id made from the label.
    #[test]
    fn name_it_opens_an_alias_with_the_generated_ones_words_as_hints() {
        let (_dir, recording) = events_copy();
        let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
        capture.edit();
        capture.press_row("events/ready");
        assert_eq!(capture.title(), "events/ready");
        let nodes = capture.seen().0;
        for label in ["Label", "ID", "Start", "Kind", "Text"] {
            assert!(field(&nodes, label).off, "{label} read-only");
        }
        assert_eq!(field(&nodes, "Label").value, "Target ready");
        // Times it can't change, in the list's words.
        assert_eq!(field(&nodes, "Start").value, "377.100000 ms");
        assert_eq!(field(&nodes, "End").value, "377.120000 ms");
        let apply = (nodes.iter())
            .find(|n| n.label == "Add" || n.label == "Apply")
            .unwrap();
        assert!(apply.off);
        capture.press("⋯");
        capture.press("Name it");
        assert_eq!(capture.title(), "A name for events/ready");
        let (nodes, texts) = capture.seen();
        let (label, kind, text) = (
            field(&nodes, "Label"),
            field(&nodes, "Kind"),
            field(&nodes, "Text"),
        );
        assert_eq!((label.value.as_str(), label.off), ("", false));
        assert_eq!(kind.value, "");
        assert_eq!(text.value, "");
        assert!(
            drawn_in(&texts, "Target ready", label.rect),
            "the label's hint"
        );
        assert!(drawn_in(&texts, "event", kind.rect), "the kind's hint");
        assert!(
            drawn_in(&texts, "The target answers.", text.rect),
            "the text's hint"
        );
        assert_eq!(field(&nodes, "ID").value, "target-ready");
        assert_eq!(field(&nodes, "Start").value, "377.100000 ms");
        assert!(field(&nodes, "Start").off);
    }

    /// The Channels picker says "Every channel" for none, the channel's name for one, and "n
    /// channels" for several, as the web's; it filters as the reader types.
    #[test]
    fn the_channels_picker_says_every_channel_the_name_or_how_many() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let (_dir, recording) = identify_copy(true);
        let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
        capture.edit();
        capture.state.selection = Some(377_000_000..377_100_000);
        capture.press("New annotation");
        let says = |capture: &mut Scene| field(&capture.seen().0, "Channels").label.clone();
        assert_eq!(says(&mut capture), "Every channel");
        capture.press("Every channel");
        let tick = |capture: &mut Scene, name: &str| {
            let at = (capture.seen().0.into_iter())
                .find(|n| n.role == egui::accesskit::Role::CheckBox && n.label == name)
                .unwrap_or_else(|| panic!("{name}'s choice"))
                .rect
                .center();
            capture.click(at);
        };
        tick(&mut capture, "SWCLK");
        assert_eq!(says(&mut capture), "SWCLK");
        tick(&mut capture, "SWDIO");
        assert_eq!(says(&mut capture), "2 channels");
        tick(&mut capture, "SWCLK");
        assert_eq!(says(&mut capture), "SWDIO");
    }

    /// The Kind field offers the kinds the sidecar names that match what is typed, ranked as the
    /// browser's lists rank theirs: a click takes one, and so does Enter on the one lit.
    #[test]
    fn the_kind_field_offers_the_sidecars_kinds_that_match() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let (_dir, recording) = identify_copy(true);
        let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
        capture.edit();
        capture.state.selection = Some(377_000_000..377_100_000);
        capture.press("New annotation");
        let kind = |capture: &mut Scene| {
            let nodes = capture.seen().0;
            let f = field(&nodes, "Kind");
            let offered: Vec<String> = (nodes.iter())
                .filter(|n| {
                    n.role == egui::accesskit::Role::Button && n.rect.top() >= f.rect.bottom()
                })
                .filter(|n| {
                    n.rect.left() >= f.rect.left() - 1.0 && n.rect.top() < f.rect.bottom() + 200.0
                })
                // The list's arrows lie under the form too.
                .filter(|n| !n.label.starts_with("Move "))
                .map(|n| n.label.clone())
                .collect();
            (f.value.clone(), f.rect, offered)
        };
        let (_, field_at, _) = kind(&mut capture);
        capture.click(field_at.center());
        capture.whole(vec![egui::Event::Text("wa".into())]);
        let (typed, _, offered) = kind(&mut capture);
        assert_eq!(typed, "wa");
        assert_eq!(offered, ["wait"], "the kinds that match");
        let wait = (capture.seen().0.into_iter())
            .find(|n| n.role == egui::accesskit::Role::Button && n.label == "wait")
            .unwrap()
            .rect;
        capture.click(wait.center());
        assert_eq!(kind(&mut capture).0, "wait");
        capture.click(field_at.center());
        capture.whole(vec![pressed_with(egui::Key::A, egui::Modifiers::COMMAND)]);
        capture.whole(vec![egui::Event::Text("rese".into())]);
        assert_eq!(kind(&mut capture).2, ["reset"]);
        capture.whole(vec![pressed(egui::Key::Enter)]);
        assert_eq!(kind(&mut capture).0, "reset");
    }

    /// While editing, a note clicked in the lane goes into the form: a generated one read-only.
    /// A row clicked in the list shows its annotation in the plot as a note's click does.
    #[test]
    fn a_notes_click_fills_the_form_and_a_rows_click_shows_it_in_the_plot() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let (_dir, recording) = identify_copy(true);
        let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
        capture.state.window = Window::At(377_150_000..377_260_000);
        capture.edit();
        capture.catalogued();
        let out = capture.whole_output(vec![]);
        let note = text_at(&out, "ABORT write");
        out.drop_without_applying_deltas();
        let note = note.expect("a generated note drawn");
        capture.click(note);
        let id = capture.title();
        assert!(id.starts_with("swd/write/"), "{id}");
        capture.press_row("attach");
        for _ in 0..5 {
            capture.whole(vec![]);
        }
        assert_eq!(capture.state.note.as_deref(), Some("attach"));
        let Window::At(window) = &capture.state.window else {
            panic!("a window");
        };
        assert!(
            window.start <= 376_719_436 && window.end >= 377_140_560,
            "{window:?} around attach"
        );
    }

    /// The decoders as the reader changes them go into the document's `[[decode]]` tables,
    /// read first where nothing had read it, and the viewer reads them; the decode, which
    /// changed in place, isn't started again by its own tables coming back.
    #[test]
    fn a_decoder_added_in_the_dialog_goes_into_the_sidecar() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let (_dir, recording) = identify_copy(true);
        let mut capture = Scene::desktop(recording.clone(), None, egui::vec2(1400.0, 900.0));
        assert!(capture.decode.is_none());
        capture.press("Decoders");
        capture.press("Add decoder…");
        capture.heard_until("the dialog", |said| said.iter().any(|l| l == "SWD"));
        capture.press("SWD");
        capture.press("Save");
        // The dialog binds the change in place: no decode starts.
        let starts = capture.starts;
        let t = Instant::now();
        let text = loop {
            capture.whole(vec![]);
            if let Some(doc) = capture.editing.document()
                && doc.text().contains("[[decode]]")
            {
                break doc.text().to_owned();
            }
            assert!(
                t.elapsed() < Duration::from_secs(20),
                "the tables in the document"
            );
            std::thread::sleep(Duration::from_millis(2));
        };
        assert!(text.contains("decoder = \"swd\""), "{text}");
        assert!(
            text.contains("id = \"first-wait\""),
            "the sidecar read first: {text}"
        );
        capture.landed();
        let tables = capture.viewer.recording(|r| r.analyses().unwrap().0);
        assert_eq!(tables.len(), 1, "the viewer reads them");
        assert_eq!(tables[0].decoder, "swd");
        let opens = opened_with(&recording).len();
        for _ in 0..30 {
            capture.whole(vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(opened_with(&recording).len(), opens, "nor opened again");
        assert_eq!(capture.starts, starts, "not started again");
        let (decode, _) = capture.decode.as_ref().unwrap();
        assert_eq!(decode.recipe(), capture.recipe);
        assert_eq!(capture.save_state().as_deref(), Some("Changes not saved"));
    }

    /// Decoders that can't be written as tables are refused as a change the file can't take:
    /// the sidecar is read first, nothing is written, and with the editor closed the toolbar says
    /// why. No recipe fails `recipe_text` (every setting is a bool, a whole number, a string, a
    /// list of whole numbers or a finite decimal), so the refusal is handed in as the capture
    /// hands it on.
    #[test]
    fn decoders_that_cant_be_written_say_why() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let (_dir, recording) = identify_copy(true);
        let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
        assert!(matches!(capture.editing, Editing::Idle));
        let ctx = capture.ctx.clone();
        capture.write_recipe(&ctx, Err("the recipe: a value TOML can't hold".into()));
        let says = "The decoders' change can't go into the sidecar: the recipe: a value TOML \
                    can't hold";
        let t = Instant::now();
        while capture.status_line().as_deref() != Some(says) {
            assert!(
                t.elapsed() < Duration::from_secs(20),
                "{:?}",
                capture.status_line()
            );
            capture.whole(vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(!capture.unsaved(), "nothing written");
        capture.edit();
        let said = heard(&capture.whole(vec![]));
        assert!(said.iter().any(|l| l == says), "{said:?}");
    }

    /// Discard after a decoder change puts the decoders back with the text: the decode takes the
    /// sidecar's (none here), nothing is unsaved, and nothing is written back.
    #[test]
    fn discarding_a_decoder_change_puts_the_decoders_back() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let (_dir, recording) = identify_copy(true);
        let mut capture = Scene::desktop(recording, None, egui::vec2(1400.0, 900.0));
        capture.add_swd();
        capture.until("the tables written", |c| c.unsaved());
        capture.edit();
        capture.press("Discard changes…");
        capture.press("Discard changes");
        capture.landed();
        for _ in 0..30 {
            capture.whole(vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        let (decode, _) = capture.decode.as_ref().unwrap();
        assert_eq!(decode.recipe(), Recipe::default(), "the sidecar's decoders");
        assert_eq!(capture.recipe, Recipe::default());
        assert!(!capture.unsaved(), "nothing written back");
        let text = capture.editing.document().unwrap().text().to_owned();
        assert!(!text.contains("[[decode]]"), "{text}");
    }

    /// A decoder change that comes while another change is under way waits for it and goes in
    /// after: the annotation added and the decoder's table both land.
    #[test]
    fn a_decoder_change_during_another_goes_in_after_it() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let (_dir, recording) = identify_copy(true);
        let mut capture = Scene::desktop(recording, None, egui::vec2(1400.0, 900.0));
        capture.edit();
        let held = annotation_edit::tests::hold(&capture.viewer);
        capture.state.selection = Some(377_000_000..377_100_000);
        capture.press("New annotation");
        capture.press("Add");
        capture.add_swd();
        capture.until("the decoders queued", |c| {
            c.editing.document().unwrap().queued()
        });
        let text = capture.editing.document().unwrap().text().to_owned();
        assert!(
            !text.contains("id = \"annotation\""),
            "the Add still under way"
        );
        drop(held);
        let t = Instant::now();
        let text = loop {
            capture.whole(vec![]);
            let doc = capture.editing.document().unwrap();
            if doc.text().contains("[[decode]]") && !doc.queued() {
                break doc.text().to_owned();
            }
            assert!(t.elapsed() < Duration::from_secs(20), "both landed");
            std::thread::sleep(Duration::from_millis(2));
        };
        capture.landed();
        assert!(text.contains("id = \"annotation\""), "{text}");
        assert!(text.contains("decoder = \"swd\""), "{text}");
        let (decode, _) = capture.decode.as_ref().unwrap();
        assert_eq!(decode.recipe(), capture.recipe);
    }

    /// A sidecar whose decoders are an inline array can't take the dialog's change: the state
    /// says so in the web's words, and the change stays in the view.
    #[test]
    fn a_decoders_change_the_sidecar_cant_take_says_so() {
        let (dir, recording) = identify_copy(false);
        fs::write(
            Sidecar::adjacent(&recording),
            format!(
                "format = \"tickwave-annotations/1.1\"\nrecording_id = \"{CONTENT}\"\n\
                 decode = [{{ id = \"wire\", decoder = \"swd\", version = 1, inputs = {{ SWCLK = \
                 \"SWCLK\", SWDIO = \"SWDIO\" }} }}]\n"
            ),
        )
        .unwrap();
        let mut capture = Scene::desktop(recording, None, egui::vec2(1400.0, 900.0));
        capture.until("bound", |c| {
            c.decode
                .as_ref()
                .is_some_and(|(d, _)| matches!(d.progress(), Progress::Running(_)))
        });
        // The decoders as the sidecar gives them aren't written back: nothing has read it.
        assert!(matches!(capture.editing, Editing::Idle));
        capture.press("Decoders");
        capture.press("Add decoder…");
        capture.heard_until("the dialog", |said| {
            said.iter().any(|l| l == "ADIv5 on SWD")
        });
        capture.press("ADIv5 on SWD");
        capture.press("Save");
        let lead = "The decoders' change can't go into the sidecar: ";
        let t = Instant::now();
        let line = loop {
            capture.whole(vec![]);
            if let Some(line) = capture.status_line().filter(|l| l.starts_with(lead)) {
                break line;
            }
            assert!(
                t.elapsed() < Duration::from_secs(20),
                "{:?}",
                capture.status_line()
            );
            std::thread::sleep(Duration::from_millis(2));
        };
        assert!(line.len() > lead.len(), "and why: {line}");
        assert!(!capture.unsaved(), "the file as it was");
        let (decode, _) = capture.decode.as_ref().unwrap();
        assert_eq!(decode.recipe().analyses.len(), 2, "the view keeps it");
        drop(dir);
    }

    /// The decode's opener reads the sidecar the viewer reads as it opens, not as the decode
    /// started: a change that doesn't start the decode again is in what it opens next.
    #[test]
    fn the_decodes_opener_reads_the_documents_text_as_it_opens() {
        if !generated("decoding.bundle.tickwave") {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("decoding.bundle.tickwave");
        fs::copy(fixture("decoding.bundle.tickwave"), &recording).unwrap();
        let mut capture = Scene::desktop(recording.clone(), None, egui::vec2(1600.0, 900.0));
        capture.edit();
        capture.state.selection = Some(377_200_000..377_300_000);
        capture.press("New annotation");
        capture.press("Add");
        capture.landed();
        let opens = opened_with(&recording).len();
        let (decode, _) = capture.decode.as_ref().unwrap();
        decode.reopen().unwrap();
        let opened = opened_with(&recording);
        assert_eq!(opened.len(), opens + 1, "opened again, in place");
        let text = capture.editing.document().unwrap().text().to_owned();
        assert_eq!(opened.last().unwrap().as_deref(), Some(text.as_str()));
        assert!(text.contains("id = \"annotation\""));
    }

    /// After a change, the catalog read again keeps the Annotations panel's selection, by id,
    /// without scrolling its list back to it: the list stays turned away from the selected row.
    #[test]
    fn the_annotations_panel_keeps_its_scroll_through_a_reload() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let (_dir, recording) = identify_copy(true);
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Scene::desktop(recording, None, size);
        capture.catalogued();
        capture.navigation.open = true;
        capture.navigation.select_id("first-wait");
        // The panel's first row in view: the topmost button under its search field.
        let first = |capture: &mut Scene| {
            use egui::accesskit::Role;
            let nodes = capture.seen().0;
            let left = |n: &&Node| n.rect.left() < 800.0;
            let search = (nodes.iter())
                .filter(|n| n.role == Role::TextInput)
                .filter(left)
                .max_by(|a, b| a.rect.top().total_cmp(&b.rect.top()))
                .expect("the panel's search")
                .rect;
            (nodes.iter())
                .filter(|n| n.role == Role::Button && !n.label.is_empty())
                .filter(left)
                .filter(|n| n.rect.top() > search.bottom())
                .min_by(|a, b| a.rect.top().total_cmp(&b.rect.top()))
                .map(|n| n.label.clone())
        };
        let shown = first(&mut capture);
        // The panel's list turned well away from the selected row.
        let list = egui::pos2(200.0, size.y - 60.0);
        for _ in 0..4 {
            capture.turn(list, -400.0);
        }
        let away = first(&mut capture);
        assert_ne!(away, shown, "turned");
        capture.edit();
        capture.state.selection = Some(377_000_000..377_100_000);
        capture.press("New annotation");
        capture.press("Add");
        capture.landed();
        capture.catalog_holds("annotation");
        for _ in 0..10 {
            capture.whole(vec![]);
        }
        assert_eq!(
            capture.navigation.selected_id().as_deref(),
            Some("first-wait")
        );
        // The list as the reader turned it, the new annotation one row in it at most; scrolled
        // back, the selected row would head it.
        let selected = Some("The target answers WAIT".to_owned());
        assert_ne!(away, selected);
        assert_ne!(first(&mut capture), selected, "not scrolled back");
    }

    const PLOT: &str = "Plot. ← → pan, ↑ ↓ zoom, Home fits, Enter places a cursor, Esc clears";

    /// Edit opens the editor beside the plot and, pressed again, closes it; the Annotations
    /// panel has no Edit annotations… of its own.
    #[test]
    fn edit_opens_and_closes_the_editor_beside_the_plot() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let (_dir, recording) = identify_copy(true);
        let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
        capture.navigation.open = true;
        let closed = heard(&capture.whole(vec![]));
        assert!(
            !closed.iter().any(|l| l == "Edit annotations"),
            "{closed:?}"
        );
        assert!(
            !closed.iter().any(|l| l == "Edit annotations…"),
            "{closed:?}"
        );
        capture.edit();
        let nodes = capture.whole(vec![]);
        let title = at(&nodes, "Edit annotations");
        assert!(
            title.left() > at(&nodes, PLOT).right() - 1.0,
            "beside the plot"
        );
        capture.press("Edit");
        let shut = heard(&capture.whole(vec![]));
        assert!(!shut.iter().any(|l| l == "Edit annotations"), "{shut:?}");
    }

    /// An annotation added shows in the graph's answer, the lane's page holding it, with no save:
    /// the file stays as it was. Discarding takes it out again.
    #[test]
    fn an_applied_change_shows_in_the_lane_without_a_save() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let (dir, recording) = identify_copy(true);
        let sidecar = dir.path().join("identify-swd.annotations.toml");
        let before = fs::read_to_string(&sidecar).unwrap();
        let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
        capture.edit();
        // A window where the lane lays the new note out among the generated ones.
        capture.state.window = Window::At(376_990_000..377_110_000);
        capture.state.selection = Some(377_000_000..377_100_000);
        capture.press("New annotation");
        capture.press("Add");
        capture.landed();
        capture.lane_holds("annotation", true);
        capture.catalog_holds("annotation");
        assert_eq!(fs::read_to_string(&sidecar).unwrap(), before, "no save");
        assert!(capture.unsaved());
        capture.press("Discard changes…");
        capture.press("Discard changes");
        capture.landed();
        capture.lane_holds("annotation", false);
        assert!(!capture.unsaved());
    }

    /// The viewer reads an applied change on a worker: with the worker held, frames go on and
    /// the lane keeps what it had; let go, the lane takes the change. One reached on the frame's
    /// thread panics in the hold.
    #[test]
    fn annotate_runs_off_the_frame() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let (_dir, recording) = identify_copy(true);
        let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
        capture.edit();
        // A window where the lane lays the new note out among the generated ones.
        capture.state.window = Window::At(376_990_000..377_110_000);
        capture.state.selection = Some(377_000_000..377_100_000);
        let held = annotation_edit::tests::hold(&capture.viewer);
        capture.press("New annotation");
        capture.press("Add");
        for _ in 0..20 {
            let nodes = capture.whole(vec![]);
            assert!(heard(&nodes).iter().any(|l| l == "Working…"), "held");
            assert!(!lane_ids(&capture).iter().any(|i| i == "annotation"));
        }
        drop(held);
        capture.landed();
        capture.lane_holds("annotation", true);
    }

    /// Save writes the file and opens nothing again: the window, the cursors, the selection and
    /// the viewer stay as they are.
    #[test]
    fn save_keeps_the_view_and_reopens_nothing() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let (dir, recording) = identify_copy(true);
        let sidecar = dir.path().join("identify-swd.annotations.toml");
        let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
        capture.edit();
        capture.state.selection = Some(377_000_000..377_100_000);
        capture.press("New annotation");
        capture.press("Add");
        capture.landed();
        let window = Window::At(376_900_000..377_300_000);
        capture.state.window = window.clone();
        capture.cursors.place_at(377_010_000);
        capture.cursors.place_at(377_020_000);
        capture.state.selection = Some(377_030_000..377_040_000);
        let viewer = Arc::clone(&capture.viewer);
        capture.press("Save sidecar");
        capture.landed();
        assert!(!capture.unsaved());
        let saved = fs::read_to_string(&sidecar).unwrap();
        assert!(saved.contains("id = \"annotation\""), "{saved}");
        assert_eq!(capture.state.window, window);
        assert_eq!(
            capture.cursors.ticks(),
            [Some(377_010_000), Some(377_020_000)]
        );
        assert_eq!(capture.state.selection, Some(377_030_000..377_040_000));
        assert!(Arc::ptr_eq(&viewer, &capture.viewer), "the same viewer");
        assert_eq!(capture.sidecar_path(), Some(sidecar.as_path()));
        assert_eq!(
            capture.save_state().as_deref(),
            Some("Saved identify-swd.annotations.toml")
        );
    }

    /// New annotation takes the selection; else a point at cursor A; with neither, the web's
    /// words and no form.
    #[test]
    fn new_annotation_takes_the_selection_else_cursor_a_else_says_so() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let (_dir, recording) = identify_copy(true);
        let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
        capture.edit();
        let times = |capture: &Capture| {
            let doc = capture.editing.document().unwrap();
            doc.draft_times().map(|(s, e)| (s.to_owned(), e.to_owned()))
        };
        capture.press("New annotation");
        let said = heard(&capture.whole(vec![]));
        assert!(
            said.iter().any(|l| l == annotation_edit::NO_SPAN),
            "{said:?}"
        );
        assert_eq!(times(&capture), None, "no form");
        capture.cursors.place_at(377_050_000);
        capture.press("New annotation");
        assert_eq!(times(&capture), Some(("377050000".into(), String::new())));
        // The new one untouched, New annotation takes the selection in its place: the button,
        // over the form's title that says the same.
        capture.state.selection = Some(377_000_000..377_100_000);
        let nodes = capture.whole(vec![]);
        let button = (nodes.iter())
            .filter(|(l, _)| l == "New annotation")
            .map(|(_, r)| *r)
            .min_by(|a, b| a.top().total_cmp(&b.top()))
            .unwrap();
        capture.click(button.center());
        assert_eq!(
            times(&capture),
            Some(("377000000".into(), "377100000".into()))
        );
    }

    /// The save state line, a polite live region under the editor's head, in the web's words: a
    /// sidecar started here reads as not saved yet through its changes until its first save, then
    /// "Saved" and the file until the next change, then "Changes not saved". With the editor
    /// closed, the capture gives the same words for the toolbar.
    #[test]
    fn the_save_state_reads_new_then_saved_then_changed() {
        let (_dir, recording) = identify_copy(false);
        let mut capture = Scene::desktop(recording.clone(), None, egui::vec2(1600.0, 900.0));
        capture.edit();
        let state = |capture: &mut Scene| {
            // Taken before the output drops: dropped as a failing assertion unwinds, an output
            // that carries texture changes aborts the run.
            let out = capture.whole_output(vec![]);
            let update = out.platform_output.accesskit_update.as_ref().unwrap();
            // The label, not the text run inside it.
            let line = (update.nodes.iter())
                .filter(|(_, n)| n.role() == egui::accesskit::Role::Label)
                .find(|(_, n)| {
                    let words = n.label().or(n.value()).unwrap_or_default();
                    words.starts_with("New sidecar")
                        || words.starts_with("Saved ")
                        || words == "Changes not saved"
                })
                .map(|(_, n)| {
                    let words = n.label().or(n.value()).unwrap_or_default().to_owned();
                    (words, n.live())
                });
            out.drop_without_applying_deltas();
            line.map(|(words, live)| {
                assert_eq!(live, Some(egui::accesskit::Live::Polite));
                words
            })
        };
        assert_eq!(
            state(&mut capture).as_deref(),
            Some("New sidecar, not saved yet")
        );
        capture.state.selection = Some(377_000_000..377_100_000);
        capture.press("New annotation");
        capture.press("Add");
        capture.landed();
        assert_eq!(
            state(&mut capture).as_deref(),
            Some("New sidecar, not saved yet")
        );
        capture.press("Save sidecar");
        capture.landed();
        assert_eq!(
            state(&mut capture).as_deref(),
            Some("Saved identify-swd.annotations.toml")
        );
        let saved = recording.with_file_name("identify-swd.annotations.toml");
        assert_eq!(
            capture.sidecar_path(),
            Some(saved.as_path()),
            "read from now on"
        );
        capture.press("New annotation");
        capture.press("Add");
        capture.landed();
        assert_eq!(state(&mut capture).as_deref(), Some("Changes not saved"));
        capture.press("Edit");
        assert_eq!(capture.save_state().as_deref(), Some("Changes not saved"));
    }

    /// While the editor is open the lane of notes stays, though the capture has no annotation,
    /// and says so: the web's `EMPTY_LANE`. Closed, the lane goes with nothing to show.
    #[test]
    fn the_lane_stays_while_editing_and_says_when_empty() {
        let (_dir, recording) = identify_copy(false);
        let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
        let words = |capture: &mut Scene| {
            let out = capture.whole_output(vec![]);
            let said = (out.shapes.iter())
                .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == EMPTY_LANE));
            out.drop_without_applying_deltas();
            said
        };
        for _ in 0..5 {
            assert!(!words(&mut capture), "no lane, the editor closed");
        }
        capture.edit();
        let t = Instant::now();
        while !words(&mut capture) {
            assert!(t.elapsed() < Duration::from_secs(20), "the lane's words");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// A capture opened with no annotation, given one in the editor: once the editor closes, the
    /// lane stays and shows it, as it would for a capture opened with it.
    #[test]
    fn a_lane_given_its_first_note_in_the_editor_stays_once_it_closes() {
        let (_dir, recording) = identify_copy(false);
        let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
        capture.state.window = Window::At(376_990_000..377_110_000);
        let bare = capture.first_row();
        capture.edit();
        capture.state.selection = Some(377_000_000..377_100_000);
        capture.press("New annotation");
        capture.retype("Label", "Idle before the read");
        capture.press("Add");
        capture.landed();
        capture.catalog_holds("idle-before-the-read");
        capture.press("Edit");
        let drawn = |capture: &mut Scene| {
            let out = capture.whole_output(vec![]);
            let note = text_at(&out, "Idle before the read");
            out.drop_without_applying_deltas();
            note
        };
        let t = Instant::now();
        while drawn(&mut capture).is_none() {
            assert!(
                t.elapsed() < Duration::from_secs(20),
                "the note in the lane"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(!capture.editor_open);
        assert!(
            capture.first_row().top() > bare.top(),
            "the lane over the rows"
        );
    }

    /// A capture opened with no annotation, the editor opened and closed with nothing applied:
    /// the lane goes with the editor.
    #[test]
    fn a_lane_never_given_a_note_goes_when_the_editor_closes() {
        let (_dir, recording) = identify_copy(false);
        let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
        capture.catalogued();
        let bare = capture.first_row();
        capture.edit();
        assert!(
            capture.first_row().top() > bare.top(),
            "the lane while editing"
        );
        capture.press("Edit");
        for _ in 0..10 {
            assert_eq!(capture.first_row(), bare, "no lane");
        }
    }

    /// In a short window the editor's body scrolls under its head: the form's last field and the
    /// line saying what went wrong come into the panel, and the head and the state line stay put.
    #[test]
    fn the_editors_body_scrolls_under_its_head() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let (_dir, recording) = identify_copy(true);
        let size = egui::vec2(1600.0, 600.0);
        let mut capture = Scene::desktop(recording, None, size);
        capture.edit();
        capture.press_row("attach");
        // The body back at its top, the list's row picked.
        let top = egui::pos2(size.x - EDITOR_WIDTH / 2.0, 150.0);
        for _ in 0..4 {
            capture.turn(top, 400.0);
        }
        // A start that doesn't read: Apply says why, under the form.
        let nodes = capture.whole(vec![]);
        let start = at(&nodes, "Start");
        assert!(start.bottom() < size.y, "Start in reach: {start:?}");
        capture.click(egui::pos2(start.right() + 120.0, start.center().y));
        let all = pressed_with(egui::Key::A, egui::Modifiers::COMMAND);
        capture.whole(vec![all]);
        capture.whole(vec![egui::Event::Text("soon".into())]);
        capture.press("Apply");
        capture.landed();
        let problem = (capture.editing.document().unwrap().problem())
            .expect("Apply says why")
            .to_owned();
        let nodes = capture.whole(vec![]);
        let head = *at(&nodes, "Edit annotations");
        assert!(
            at(&nodes, "Text").bottom() > size.y,
            "the form runs past the foot"
        );
        let body = egui::pos2(size.x - EDITOR_WIDTH / 2.0, at(&nodes, "Label").center().y);
        let inside = |nodes: &[(String, egui::Rect)], label: &str| {
            (nodes.iter())
                .any(|(l, r)| l == label && r.bottom() <= size.y && r.top() > head.bottom())
        };
        for _ in 0..20 {
            let nodes = capture.whole(vec![]);
            if inside(&nodes, "Text") && inside(&nodes, &problem) {
                assert_eq!(*at(&nodes, "Edit annotations"), head, "the head stays");
                return;
            }
            capture.turn(body, -200.0);
        }
        let nodes = capture.whole(vec![]);
        panic!("Text and {problem:?} never in the panel: {nodes:?}");
    }

    /// While the catalog is read again after a change, the Annotations panel keeps the one it
    /// has: its rows and the annotation selected stay, and so do the details. The new one then
    /// swaps in, the selection kept by id.
    #[test]
    fn the_annotations_panel_keeps_its_catalog_while_it_is_read_again() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let (_dir, recording) = identify_copy(true);
        let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
        capture.state.window = Window::At(376_990_000..377_110_000);
        capture.catalogued();
        capture.navigation.open = true;
        capture.navigation.select_id("attach");
        let title = "Attaching: line reset, select, line reset, then the first read";
        let shown = |capture: &mut Scene| {
            let labels = heard(&capture.whole(vec![]));
            assert!(
                !labels.iter().any(|l| l == "Reading annotations…"),
                "{labels:?}"
            );
            labels.iter().filter(|l| *l == title).count()
        };
        let rows = shown(&mut capture);
        assert!(rows >= 2, "the row and the details");
        capture.edit();
        let held = annotation_edit::tests::hold_catalog(&capture.viewer);
        capture.state.selection = Some(377_000_000..377_100_000);
        capture.press("New annotation");
        capture.press("Add");
        capture.landed();
        for _ in 0..20 {
            assert_eq!(shown(&mut capture), rows);
            assert_eq!(capture.navigation.selected_id().as_deref(), Some("attach"));
        }
        drop(held);
        capture.catalog_holds("annotation");
        assert_eq!(capture.navigation.selected_id().as_deref(), Some("attach"));
        assert_eq!(shown(&mut capture), rows);
    }

    /// The toolbar's status line where no problem shows: what the navigation is under way with,
    /// else, with the editor closed, the save state while there are changes not saved, else what
    /// reading the annotations left out. Saved, or the editor open, it says no state. The capture
    /// is unavailable.tickwave with a sidecar of its own holding a note on V, a channel this
    /// version can't read: left out by the sidecar given at open and by the previewed one alike.
    #[test]
    fn the_toolbar_says_the_state_only_while_unsaved() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("unavailable.tickwave");
        fs::copy(fixture("unavailable.tickwave"), &recording).unwrap();
        let ctx = context(true);
        let id = Viewer::open(&ctx, &recording)
            .unwrap()
            .recording(|r| r.content_id())
            .unwrap();
        fs::write(
            Sidecar::adjacent(&recording),
            format!(
                "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\n\
                 [[annotation]]\nid = \"on-v\"\nstart = 1000\nchannels = [\"V\"]\n"
            ),
        )
        .unwrap();
        let mut capture = Scene::new(&ctx, recording, None, egui::vec2(1600.0, 900.0));
        assert_eq!(capture.failure(), None);
        capture.catalogued();
        let left = Some("1 left out of the annotations".to_owned());
        assert_eq!(capture.status_line(), left);
        capture.edit();
        capture.state.selection = Some(10_000..20_000);
        capture.press("New annotation");
        capture.press("Add");
        capture.landed();
        capture.catalog_holds("annotation");
        assert_eq!(capture.status_line(), left, "the editor says it");
        capture.press("Edit");
        assert_eq!(capture.status_line().as_deref(), Some("Changes not saved"));
        capture.target = Some("annotation".into());
        assert_eq!(
            capture.status_line().as_deref(),
            Some("Reading annotations…")
        );
        capture.target = None;
        capture.press("Edit");
        capture.press("Save sidecar");
        capture.landed();
        capture.press("Edit");
        assert!(!capture.unsaved());
        assert_eq!(capture.status_line(), left, "saved: no state words");
    }

    /// New annotation keeps its place as the state line goes from saying nothing to "Changes
    /// not saved".
    #[test]
    fn the_editors_controls_hold_their_place_as_the_state_line_fills() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let (_dir, recording) = identify_copy(true);
        let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
        capture.edit();
        let nodes = capture.whole(vec![]);
        assert_eq!(capture.save_state(), None, "says nothing");
        let before = *at(&nodes, "New annotation");
        capture.state.selection = Some(377_000_000..377_100_000);
        capture.press("New annotation");
        capture.press("Add");
        capture.landed();
        let nodes = capture.whole(vec![]);
        assert_eq!(capture.save_state().as_deref(), Some("Changes not saved"));
        assert_eq!(*at(&nodes, "New annotation"), before);
    }

    /// The editor keeps its width as its form changes, an alias's, with no span, and a span's,
    /// so the plot beside it doesn't move.
    #[test]
    fn the_plot_holds_its_place_as_the_form_changes() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let (_dir, recording) = identify_copy(true);
        let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
        capture.edit();
        let plot = |capture: &mut Scene| *at(&capture.whole(vec![]), PLOT);
        let none = plot(&mut capture);
        capture.press_row("first-wait");
        let alias = plot(&mut capture);
        capture.press_row("attach");
        let span = plot(&mut capture);
        assert_eq!(alias, none);
        assert_eq!(span, none);
    }

    /// A sidecar opened over the capture shown that has problems isn't opened: the capture keeps
    /// its own annotations, and its box lists the other's problems under "The sidecar has
    /// problems, so it wasn't opened:", a line each, in place of a one-line error. Close puts the
    /// box away. A sidecar that opens takes the capture's place.
    #[test]
    fn a_sidecar_with_problems_opened_over_a_capture_is_listed_and_not_opened() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let sidecar = dir.path().join("problems.annotations.toml");
        fs::write(
            &sidecar,
            format!(
                r#"format = "tickwave-annotations/1"
recording_id = "{CONTENT}"

[[annotation]]
id = "nowhere"
start = 376800000
channels = ["NOPE"]

[[annotation]]
id = "backwards"
start = 376800000
end = 376700000

[[annotation]]
id = "late"
start = 999999999999
"#
            ),
        )
        .unwrap();
        let ctx = context(true);
        let recording = fixture("identify-swd.tickwave");
        let own = Sidecar::adjacent(&recording);
        let mut shown = Scene::new(&ctx, recording.clone(), None, egui::vec2(1600.0, 900.0));
        shown.catalogued();
        let mut good = Capture::open(&ctx, recording.clone(), Some(own.clone())).unwrap();
        assert!(!shown.refuse_sidecar(&mut good), "one that opens");
        let mut opened = Capture::open(&ctx, recording, Some(sidecar)).unwrap();
        assert!(shown.refuse_sidecar(&mut opened));
        let nodes = shown.whole(vec![]);
        let labels = heard(&nodes);
        let lead = (labels.iter())
            .position(|l| l == REFUSED_LEAD)
            .unwrap_or_else(|| panic!("no lead in {labels:?}"));
        assert!(!labels.iter().any(|l| l == PROBLEMS_LEAD), "{labels:?}");
        let problems: Vec<&str> = (labels.iter())
            .filter(|l| l.starts_with("annotation "))
            .map(String::as_str)
            .collect();
        let three = [
            "annotation 1: no channel \"NOPE\"",
            "annotation 2: ends before it starts",
            "annotation 3: ticks 999999999999 to 999999999999 fall outside the capture, 0..523583100",
        ];
        assert_eq!(problems, three, "{labels:?}");
        let first = labels.iter().position(|l| l.starts_with("annotation "));
        assert!(
            first.is_some_and(|f| f > lead),
            "under the lead: {labels:?}"
        );
        assert_eq!(shown.failure(), None, "no one-line error");
        assert_eq!(shown.sidecar_path(), Some(own.as_path()));
        assert_eq!(count(&nodes), "\u{2013} of 16", "its own annotations");
        shown.click(at(&nodes, "Close").center());
        let nodes = shown.whole(vec![]);
        let labels = heard(&nodes);
        assert!(!labels.iter().any(|l| l == REFUSED_LEAD), "{labels:?}");
        assert!(
            !labels.iter().any(|l| l.starts_with("annotation ")),
            "{labels:?}"
        );
        assert_eq!(count(&nodes), "\u{2013} of 16");
    }

    /// The Annotations panel shows the annotation picked from its list: its title, its text, and
    /// its measure with the reading the web's insets give for it (web/e2e/dev.spec.ts and
    /// site.spec.ts): dpidr-read's rate and line-reset's duration, on identify-swd.
    #[test]
    fn the_panel_shows_the_picked_annotations_text_and_measure() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Scene::open(fixture("identify-swd.tickwave"), None, size);
        capture.catalogued();
        capture.navigation.open = true;
        capture.whole(vec![]);
        let dpidr = "A DP read of DPIDR. The probe drives the request; the target drives the \
                     acknowledge and the data, 0x6BA02477.";
        let cases = [
            (
                "dpidr-read",
                "Reading the debug port's ID register",
                Some(dpidr),
                "rate of SWCLK: 999.93 kHz mean of 45 periods",
            ),
            (
                "line-reset",
                "Line reset: SWDIO held high for 51 clocks",
                None,
                "duration of SWCLK: 54.644 µs first edge to last",
            ),
        ];
        let select_all = pressed_with(egui::Key::A, egui::Modifiers::COMMAND);
        for (id, title, text, reading) in cases {
            // The search field, left of Go: the id typed there leaves the row first in the list.
            let nodes = capture.whole(vec![]);
            let go = at(&nodes, "Go");
            capture.click(egui::pos2(go.left() - 40.0, go.center().y));
            capture.whole(vec![select_all.clone()]);
            capture.whole(vec![egui::Event::Text(id.into())]);
            let nodes = capture.whole(vec![]);
            let row = (nodes.iter())
                .filter(|(l, r)| l == title && r.bottom() <= size.y)
                .min_by(|a, b| a.1.left().total_cmp(&b.1.left()))
                .map(|(_, r)| r.center())
                .unwrap_or_else(|| panic!("no row {title} in {nodes:?}"));
            capture.click(row);
            let labels = capture.hears(reading);
            assert_eq!(
                labels.iter().filter(|l| *l == title).count(),
                2,
                "row and title"
            );
            if let Some(text) = text {
                assert!(labels.iter().any(|l| l == text), "{text} in {labels:?}");
            }
        }
    }

    /// A measure over a gap sets the gap aside, as the Measurements panel's periods do: on
    /// middle-gap.tickwave, A's rate from 500 µs to 900 µs, 59 edges and a gap, reads the clock
    /// `a_gap_in_the_span_is_said` gives the same span.
    #[test]
    fn a_measure_over_a_gap_sets_the_gap_aside() {
        let ctx = context(false);
        let bare = Capture::open(&ctx, fixture("middle-gap.tickwave"), None).unwrap();
        let id = bare.viewer.recording(|r| r.content_id()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("capture.tickwave");
        fs::copy(fixture("middle-gap.tickwave"), &recording).unwrap();
        fs::write(
            Sidecar::adjacent(&recording),
            format!(
                r#"format = "tickwave-annotations/1"
recording_id = "{id}"

[[annotation]]
id = "clock"
start = 500000
end = 900000
label = "A's clock"
measure = {{ channel = "A", what = "rate" }}
"#
            ),
        )
        .unwrap();
        let mut capture = Scene::new(&ctx, recording, None, egui::vec2(1600.0, 900.0));
        assert_eq!(capture.failure(), None);
        capture.catalogued();
        capture.navigation.open = true;
        capture.navigation.select_id("clock");
        let reading = "rate of A: 100.0000 kHz mean of 27 periods";
        capture.hears(reading);
    }

    /// A measure takes its rising edges from the channel's level at the span's start. SWDIO's
    /// edges are irregular, so its rising edges' periods are not its falling edges': a rate of
    /// SWDIO over dpidr-read's span reads the clock the cursor readout gives SWDIO between cursors
    /// at the span's ends.
    #[test]
    fn a_measure_reads_its_rising_edges_from_the_level_at_its_start() {
        let span = 377_094_557..377_140_560;
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("capture.tickwave");
        fs::copy(fixture("identify-swd.tickwave"), &recording).unwrap();
        fs::write(
            Sidecar::adjacent(&recording),
            format!(
                r#"format = "tickwave-annotations/1"
recording_id = "{CONTENT}"

[[annotation]]
id = "dio"
start = {}
end = {}
label = "SWDIO's edges"
measure = {{ channel = "SWDIO", what = "rate" }}
"#,
                span.start, span.end
            ),
        )
        .unwrap();
        let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
        capture.measurements.open = true;
        capture.cursors.place_at(span.start);
        capture.cursors.place_at(span.end);
        let lines = capture.settled();
        let swdio = (lines.iter())
            .find(|l| l.starts_with("SWDIO from A to B"))
            .unwrap_or_else(|| panic!("no SWDIO periods in {lines:?}"));
        let (_, clock) = swdio.split_once(" clock ").expect("a clock");
        let reading = format!("rate of SWDIO: {}", clock.replace('\u{a0}', " "));
        capture.measurements.open = false;
        capture.catalogued();
        capture.navigation.open = true;
        capture.navigation.select_id("dio");
        capture.hears(&reading);
    }

    /// A decoded item an annotation of the stepper's kind names moves its place there, the kind
    /// kept, as the web view's `namedSelection`: on the decoding bundle, the transfer its
    /// first-read alias names, the alias's kind chosen in the dropdown.
    #[test]
    fn a_named_item_moves_the_steppers_place() {
        if !generated("decoding.bundle.tickwave") {
            return;
        }
        let mut capture = Scene::open(
            fixture("decoding.bundle.tickwave"),
            None,
            egui::vec2(1600.0, 900.0),
        );
        capture.state.window = Window::At(377_000_000..377_600_000);
        capture.catalogued();
        let t = Instant::now();
        let kind = loop {
            let marks = capture.navigation.marks().unwrap();
            let resolved = (marks.aliases.iter())
                .find(|(_, a)| a.id == "first-read" && a.end.is_some())
                .and_then(|(_, a)| a.kind.clone());
            if let Some(kind) = resolved
                && capture.stepper.ready(&capture.navigation)
            {
                break kind;
            }
            assert!(t.elapsed() < Duration::from_secs(20), "first-read resolved");
            capture.drawn(vec![]);
            std::thread::sleep(Duration::from_millis(2));
        };
        let nodes = capture.drawn(vec![]);
        capture.click_drawn(at(&nodes, "Step through").center());
        let nodes = capture.drawn(vec![]);
        capture.click_drawn(at(&nodes, &kind).center());
        let nodes = capture.drawn(vec![]);
        assert_eq!(capture.stepper.kind(), (Some(kind.as_str()), false));
        assert_eq!(count(&nodes), "\u{2013} of 1");
        loop {
            let (decode, state) = capture.decode.as_mut().expect("a decode");
            if let Ok(Some(_)) = decode.select_citation(state, "wire/transfer/377095057") {
                break;
            }
            assert!(
                t.elapsed() < Duration::from_secs(20),
                "the transfer selected"
            );
            capture.drawn(vec![]);
        }
        let mut nodes = capture.drawn(vec![]);
        while count(&nodes) != "1 of 1" {
            assert!(
                t.elapsed() < Duration::from_secs(20),
                "the place: {}",
                count(&nodes)
            );
            std::thread::sleep(Duration::from_millis(2));
            nodes = capture.drawn(vec![]);
        }
        assert_eq!(capture.stepper.kind(), (Some(kind.as_str()), false));
    }

    /// A decoded item selected that no annotation of the stepper's kind names takes the dropdown to
    /// the item's kind, its count "–": › steps through the decode (`Decode::step`) to the next
    /// transfer.
    #[test]
    fn a_decoded_items_kind_steps_through_the_decode() {
        if !generated("decoding.bundle.tickwave") {
            return;
        }
        let mut capture = Scene::open(
            fixture("decoding.bundle.tickwave"),
            None,
            egui::vec2(1600.0, 900.0),
        );
        capture.state.window = Window::At(377_000_000..377_600_000);
        capture.catalogued();
        let selected = |capture: &Capture| {
            let (decode, state) = capture.decode.as_ref().unwrap();
            decode.selected(state).map(|s| s.citation)
        };
        let t = Instant::now();
        loop {
            let (decode, state) = capture.decode.as_mut().expect("a decode");
            if let Ok(Some(_)) = decode.select_citation(state, "wire/transfer/377095057") {
                break;
            }
            assert!(
                t.elapsed() < Duration::from_secs(20),
                "the transfer selected"
            );
            capture.drawn(vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        while selected(&capture).is_none() {
            assert!(t.elapsed() < Duration::from_secs(20), "the transfer shown");
            capture.drawn(vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        let nodes = capture.drawn(vec![]);
        assert!(capture.stepper.kind().1, "on the item's kind");
        assert_eq!(count(&nodes), "\u{2013}");
        capture.click_drawn(at(&nodes, "\u{203a}").center());
        while selected(&capture).as_deref() == Some("wire/transfer/377095057") {
            assert!(t.elapsed() < Duration::from_secs(20), "the next transfer");
            capture.drawn(vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(
            selected(&capture).as_deref(),
            Some("wire/transfer/377230978")
        );
    }

    /// With no decode, the Decoders menu offers "Add decoder…" where it offered "Enable decoding",
    /// and one press starts a decode of none and opens the decoder dialog once it binds.
    #[test]
    fn add_decoder_with_no_decode_opens_the_dialog_in_one_press() {
        let mut capture = Scene::open(fixture("energy.tickwave"), None, egui::vec2(1400.0, 900.0));
        assert!(capture.decode.is_none());
        let at = |nodes: &[(String, egui::Rect)], label: &str| {
            (nodes.iter())
                .find(|(l, _)| l == label)
                .map(|(_, r)| r.center())
                .unwrap_or_else(|| panic!("{label} in {nodes:?}"))
        };
        let nodes = capture.drawn(vec![]);
        capture.click_drawn(at(&nodes, "Decoders"));
        let nodes = capture.drawn(vec![]);
        assert!(
            nodes.iter().all(|(l, _)| l != "Enable decoding"),
            "{nodes:?}"
        );
        capture.click_drawn(at(&nodes, "Add decoder…"));
        assert!(capture.decode.is_some(), "a decode of none");
        let t = Instant::now();
        loop {
            let nodes = capture.drawn(vec![]);
            // The dialog's heading over what can be added.
            if nodes.iter().any(|(l, _)| l == "Add decoder") {
                break;
            }
            assert!(
                t.elapsed() < Duration::from_secs(20),
                "the dialog: {nodes:?}"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// The text of what `frame` copies, one line each, as it stands after the last frame.
    fn copied(capture: &Capture) -> Vec<String> {
        let answer = capture.viewer.answer();
        let shown = capture.readout(answer.as_deref());
        let text = capture.copied(&capture.measurements, &shown);
        text.lines().map(str::to_owned).collect()
    }

    /// The lowest row's height handle: where the graph's foot is.
    fn foot(nodes: &[(String, egui::Rect)]) -> f32 {
        (nodes.iter())
            .filter(|(l, _)| l.starts_with("Height of"))
            .map(|(_, r)| r.center().y)
            .fold(f32::NEG_INFINITY, f32::max)
    }

    fn at<'a>(nodes: &'a [(String, egui::Rect)], label: &str) -> &'a egui::Rect {
        (nodes.iter())
            .find(|(l, _)| l == label)
            .map(|(_, r)| r)
            .unwrap_or_else(|| panic!("{label} in {nodes:?}"))
    }

    /// SWCLK's periods over identify-swd's every edge, as the readout gives them after a name.
    const SWCLK: &str = "count 7,642 min 999\u{a0}ns median 1.000\u{a0}µs max 2.324735\u{a0}ms \
        clock 999.95\u{a0}kHz mean of 7,315 of 7,642 periods";
    const SWDIO: &str = "count 936 min 12\u{a0}ns median 5.000\u{a0}µs max 2.331217\u{a0}ms \
        clock 169.767\u{a0}kHz mean of 815 of 936 periods";

    /// identify-swd's readout over every edge, each figure read, in the web view's words: the
    /// cursor line with Δt's rate, each lane's pulse at A and its periods from A to B, then the
    /// selection's span, its edge counts and the first lane's periods. The counts are the export's
    /// own, (122348 - 60) / 8 and (15052 - 60) / 8, and SWCLK's 7,643 rising edges make 7,642
    /// periods, as the web's test has them; 14 ms is 71.428571 Hz. B before A gives the same
    /// periods, and Δt's rate is its length's.
    #[test]
    fn the_readouts_lines_on_identify_swd() {
        let span = 376_000_000..390_000_000;
        let mut capture = Scene::measured(
            "identify-swd.tickwave",
            [span.start, span.end],
            span,
            egui::vec2(1400.0, 900.0),
        );
        let lines = capture.settled();
        assert_eq!(
            lines,
            [
                "A 376.000000\u{a0}ms B 390.000000\u{a0}ms Δt 14.000000\u{a0}ms (71.428571\u{a0}Hz)",
                "SWCLK high at least 376.719436\u{a0}ms",
                "SWDIO high at least 376.845415\u{a0}ms",
                &format!("SWCLK from A to B {SWCLK}"),
                &format!("SWDIO from A to B {SWDIO}"),
                "Selection 376.000000\u{a0}ms to 390.000000\u{a0}ms Δt 14.000000\u{a0}ms",
                "SWCLK 15,286 edges SWDIO 1,874 edges",
                &format!("Periods of SWCLK {SWCLK}"),
            ]
        );
        capture.cursors.clear();
        capture.cursors.place_at(390_000_000);
        capture.cursors.place_at(376_000_000);
        let back = capture.settled();
        assert_eq!(
            back[0],
            "A 390.000000\u{a0}ms B 376.000000\u{a0}ms Δt −14.000000\u{a0}ms (71.428571\u{a0}Hz)"
        );
        assert_eq!(back[3..5], lines[3..5]);
    }

    /// Δt gives the rate one period that long makes, B before A too: 14 ms is 71.428571 Hz.
    #[test]
    fn the_dt_reads_its_rate() {
        let mut capture = Scene::open(
            fixture("identify-swd.tickwave"),
            None,
            egui::vec2(1400.0, 900.0),
        );
        let dt = |capture: &mut Scene| {
            let nodes = capture.drawn(vec![]);
            let label = nodes.into_iter().map(|(l, _)| l);
            label.filter(|l| l.starts_with("Δt")).collect::<Vec<_>>()
        };
        capture.cursors.place_at(376_000_000);
        capture.cursors.place_at(390_000_000);
        assert_eq!(
            dt(&mut capture),
            ["Δt  14.000000\u{a0}ms (71.428571\u{a0}Hz)"]
        );
        capture.cursors.clear();
        capture.cursors.place_at(390_000_000);
        capture.cursors.place_at(376_000_000);
        assert_eq!(
            dt(&mut capture),
            ["Δt  −14.000000\u{a0}ms (71.428571\u{a0}Hz)"]
        );
    }

    /// The energy example's V and I codes for sample `i`, in mV and nA: the `pair` of
    /// crates/format/examples/energy.rs.
    fn pair(i: u64) -> (u64, u64) {
        let step = (i / 50) % 4;
        (
            3300 - 5 * step + i % 3,
            1_000_000 + 250_000 * step + (i * 7919) % 1000,
        )
    }

    /// Channel `c`'s statistics line worked from `codes`, a sample every 10 µs, each `scale` of
    /// its unit, and the integral's name and unit.
    fn worked(c: &ChannelInfo, codes: &[u128], scale: f64, integral: [&str; 2]) -> String {
        let value = |v: f64, r: Option<f64>, unit: &str| {
            format_value(v, r, unit, c.significant.map(u32::from)).unwrap()
        };
        let resolution = c.resolution.map(|r| r.step());
        let (min, max) = (codes.iter().min().unwrap(), codes.iter().max().unwrap());
        let sum: u128 = codes.iter().sum();
        let mean = sum as f64 / codes.len() as f64 * scale;
        format!(
            "{} samples {} min {} mean {} max {} {} {}",
            c.name,
            codes.len(),
            value(*min as f64 * scale, resolution, &c.unit),
            value(mean, resolution, &c.unit),
            value(*max as f64 * scale, resolution, &c.unit),
            integral[0],
            value(sum as f64 * scale * 1e-5, None, integral[1]),
        )
    }

    /// The energy fixture's readout: each analog row's values at A and B worked from the
    /// example's codes, its lanes' pulses, and over the selection, the first 100 samples, each
    /// analog or derived row's statistics worked from the codes, power as V times I; 500 µs is
    /// 2 kHz. Then with no channel shown, the selection's line alone.
    #[test]
    fn the_readouts_lines_on_energy() {
        let mut capture = Scene::energy(egui::vec2(1400.0, 1200.0));
        capture.measurements.open = true;
        // Samples 50 and 100.
        capture.cursors.place_at(48_000);
        capture.cursors.place_at(96_000);
        capture.state.selection = Some(0..96_000);
        let lines = capture.settled();
        let channel = |name: &str| {
            let c = capture.viewer.recording(|r| r.channel(name)).unwrap();
            capture.channels[c].clone()
        };
        let (v, i, p) = (channel("V"), channel("I"), channel("P"));
        let codes = |f: fn((u64, u64)) -> u128| (0..100).map(|k| f(pair(k))).collect::<Vec<_>>();
        let stats = [
            worked(&v, &codes(|(v, _)| v.into()), 1e-3, ["integral", "V·s"]),
            worked(&i, &codes(|(_, i)| i.into()), 1e-9, ["charge", "C"]),
            worked(
                &p,
                &codes(|(v, i)| u128::from(v * i)),
                1e-12,
                ["energy", "J"],
            ),
        ];
        let (a, b) = (pair(50), pair(100));
        let figure = |v: f64, c: &ChannelInfo| {
            format_value(
                v,
                c.resolution.map(|r| r.step()),
                &c.unit,
                c.significant.map(u32::from),
            )
            .unwrap()
        };
        let analog = |c: &ChannelInfo, at: f64, to: f64| {
            let (fa, fb, fd) = (figure(at, c), figure(to, c), figure(to - at, c));
            format!("{} A {fa} B {fb} Δ {fd}", c.name)
        };
        let power = |(v, i): (u64, u64)| (v * i) as f64 * 1e-12;
        let mut want = vec![
            "A 500.00\u{a0}µs B 1.00000\u{a0}ms Δt 500.00\u{a0}µs (2.00000\u{a0}kHz)".to_owned(),
            analog(&v, a.0 as f64 * 1e-3, b.0 as f64 * 1e-3),
            analog(&i, a.1 as f64 * 1e-9, b.1 as f64 * 1e-9),
            analog(&p, power(a), power(b)),
            "range low at least 5.00000\u{a0}ms".into(),
            "under_range low at least 3.12500\u{a0}ms".into(),
            "DIO0 low at least 1.04167\u{a0}ms".into(),
            "range from A to B fewer than two rising edges".into(),
            "under_range from A to B fewer than two rising edges".into(),
            "DIO0 from A to B fewer than two rising edges".into(),
            "Selection 0\u{a0}ns to 1.00000\u{a0}ms Δt 1.00000\u{a0}ms".into(),
            "range 0 edges under_range 0 edges DIO0 2 edges".into(),
            "Periods of range fewer than two rising edges".into(),
        ];
        want.extend(stats);
        assert_eq!(lines, want);
        capture.traces.clear();
        capture.lanes.clear();
        assert_eq!(capture.settled(), [want[0].as_str(), want[10].as_str()]);
    }

    /// A readout overtaken waits again, each figure a "…" in the figures font where it will go,
    /// in a panel that keeps the room the first one took: identify-swd's cursors and selection
    /// moved from every edge to the first read's.
    #[test]
    fn each_figure_waits_in_the_figures_font_until_read() {
        let span = 376_000_000..390_000_000;
        let mut capture = Scene::measured(
            "identify-swd.tickwave",
            [span.start, span.end],
            span,
            egui::vec2(1400.0, 900.0),
        );
        capture.settled();
        let room = capture.measurements.height(0.0, f32::INFINITY);
        capture.cursors.clear();
        capture.cursors.place_at(377_090_000);
        capture.cursors.place_at(377_145_000);
        capture.state.selection = Some(377_090_000..377_145_000);
        let output = capture.frame(vec![]);
        let lines = copied(&capture);
        let palette = Palette::from_visuals(&capture.ctx.style_of(egui::Theme::Light).visuals);
        // Each "…" a figure waits as, and whether it is in the figures font.
        let mut waiting = vec![];
        for shape in &output.shapes {
            let egui::Shape::Text(t) = &shape.shape else {
                continue;
            };
            let job = &t.galley.job;
            for section in &job.sections {
                let range = section.byte_range.start.0..section.byte_range.end.0;
                if job.text[range] == *WAITING {
                    waiting.push(section.format.font_id == palette.figures);
                }
            }
        }
        output.drop_without_applying_deltas();
        assert_eq!(
            lines[1..],
            [
                "SWCLK …",
                "SWDIO …",
                "SWCLK from A to B …",
                "SWDIO from A to B …",
                "Selection 377.090000\u{a0}ms to 377.145000\u{a0}ms Δt 55.000\u{a0}µs",
                "SWCLK … SWDIO …",
                "Periods of SWCLK …",
            ]
        );
        // The two lanes' periods from A to B, their counts, and the selection's periods.
        assert_eq!(waiting, [true; 5]);
        assert_eq!(capture.measurements.height(0.0, f32::INFINITY), room);
    }

    /// The Measurements panel keeps the room its lines have taken as they go, so nothing above it
    /// moves: Clear leaves one line of energy's fifteen, and the graph's foot stays.
    #[test]
    fn the_panel_keeps_its_room_as_lines_go() {
        let mut capture = Scene::energy(egui::vec2(1400.0, 1200.0));
        let unmeasured = foot(&capture.drawn(vec![]));
        capture.measurements.open = true;
        capture.cursors.place_at(48_000);
        capture.cursors.place_at(96_000);
        capture.state.selection = Some(0..96_000);
        assert_eq!(capture.settled().len(), 16);
        let nodes = capture.drawn(vec![]);
        let measured = foot(&nodes);
        assert!(
            measured < unmeasured - 100.0,
            "{measured} under {unmeasured}"
        );
        capture.click_drawn(at(&nodes, "Clear").center());
        assert_eq!(capture.settled(), Vec::<String>::new());
        let nodes = capture.drawn(vec![]);
        at(&nodes, "Place cursor A to measure channels.");
        assert_eq!(foot(&nodes), measured);
    }

    /// The panel's lines take no more than `MOST` of the room under the toolbar, and scroll past
    /// it: energy's fifteen lines in a short window.
    #[test]
    fn the_panel_takes_at_most_its_share_of_the_window() {
        let size = egui::vec2(1400.0, 500.0);
        let mut capture = Scene::energy(size);
        capture.measurements.open = true;
        capture.cursors.place_at(48_000);
        capture.cursors.place_at(96_000);
        capture.state.selection = Some(0..96_000);
        assert_eq!(capture.settled().len(), 16);
        capture.drawn(vec![]);
        let ctx = capture.ctx.clone();
        let palette = Palette::from_visuals(&ctx.style_of(egui::Theme::Light).visuals);
        let mut line = 0.0;
        ctx.run_ui(egui::RawInput::default(), |ui| {
            line = measurements::row_height(ui, &palette);
        })
        .drop_without_applying_deltas();
        let room = capture.measurements.height(0.0, f32::INFINITY);
        assert!(15.0 * line > size.y * MOST, "the lines fit: {line}");
        assert!(room <= size.y * MOST, "{room}");
        assert!(room > size.y * MOST - 2.0 * line, "{room}");
        // In a shorter window it takes no more than its share of that: from its first line, V's
        // cells, to the cursor row's Clear.
        let size = egui::vec2(1400.0, 380.0);
        capture.size = size;
        let nodes = capture.drawn(vec![]);
        let first = (nodes.iter())
            .filter(|(l, _)| l == "V")
            .map(|(_, r)| r.top())
            .fold(f32::NEG_INFINITY, f32::max);
        let panel = at(&nodes, "Clear").top() - first;
        assert!(panel <= size.y * MOST, "{panel}");
    }

    /// The periods menu starts on the first lane, and choosing another gives its periods: SWDIO's
    /// over the selection are its periods from A to B over the same span.
    #[test]
    fn the_periods_menu_changes_the_periods_line() {
        let span = 376_000_000..390_000_000;
        let mut capture = Scene::measured(
            "identify-swd.tickwave",
            [span.start, span.end],
            span,
            egui::vec2(1400.0, 900.0),
        );
        let last = |lines: Vec<String>| lines.last().unwrap().clone();
        assert_eq!(last(capture.settled()), format!("Periods of SWCLK {SWCLK}"));
        let shut = capture.drawn(vec![]);
        capture.click_drawn(at(&shut, "Channel for periods").center());
        let open = capture.drawn(vec![]);
        let (_, item) = (open.iter())
            .find(|node| node.0 == "SWDIO" && !shut.contains(node))
            .expect("SWDIO in the menu");
        capture.click_drawn(item.center());
        assert_eq!(last(capture.settled()), format!("Periods of SWDIO {SWDIO}"));
        // With SWDIO hidden, the first lane's again.
        let swdio = capture.viewer.recording(|r| r.channel("SWDIO")).unwrap();
        capture.lanes.retain(|&c| c != swdio);
        assert_eq!(last(capture.settled()), format!("Periods of SWCLK {SWCLK}"));
    }

    /// Whether Copy is off in `output`.
    fn copy_off(output: &egui::FullOutput) -> bool {
        let update = output.platform_output.accesskit_update.as_ref().unwrap();
        let (_, copy) = (update.nodes.iter())
            .find(|(_, n)| n.label() == Some("Copy"))
            .expect("Copy");
        copy.is_disabled()
    }

    /// What `output` put on the clipboard.
    fn copy_texts(output: &egui::FullOutput) -> Vec<String> {
        (output.platform_output.commands.iter())
            .filter_map(|command| match command {
                egui::OutputCommand::CopyText(text) => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    /// Copy is off with nothing to copy, copies the cursor line alone with the panel shut, and
    /// with it open, every line it shows, in the web view's words. A span alone has its line to
    /// copy with the panel open, and none with it shut. At each step Copy is off exactly where the
    /// frame left nothing to copy.
    #[test]
    fn copy_copies_every_line_shown() {
        let mut capture = Scene::open(
            fixture("identify-swd.tickwave"),
            None,
            egui::vec2(1400.0, 900.0),
        );
        let off = |capture: &mut Scene| {
            let output = capture.frame(vec![]);
            let off = copy_off(&output);
            output.drop_without_applying_deltas();
            let lines = copied(capture);
            assert_eq!(off, lines.is_empty(), "{lines:?}");
            off
        };
        assert!(off(&mut capture));
        let copy = |capture: &mut Scene| {
            let nodes = capture.drawn(vec![]);
            let mut texts = vec![];
            for events in click(at(&nodes, "Copy").center()) {
                let output = capture.frame(events);
                texts.extend(copy_texts(&output));
                output.drop_without_applying_deltas();
            }
            texts
        };
        capture.cursors.place_at(376_000_000);
        capture.drawn(vec![]);
        assert!(!off(&mut capture));
        assert_eq!(copy(&mut capture), ["A 376.000000\u{a0}ms"]);
        capture.measurements.open = true;
        capture.cursors.place_at(390_000_000);
        capture.state.selection = Some(376_000_000..390_000_000);
        let lines = capture.settled();
        assert_eq!(lines.len(), 8);
        assert!(!off(&mut capture));
        assert_eq!(copy(&mut capture), [lines.join("\n")]);
        capture.cursors.clear();
        assert!(!off(&mut capture));
        capture.measurements.open = false;
        assert!(off(&mut capture));
    }

    /// Copy is off in the frame Escape clears the cursors with the panel open, as that frame shows
    /// nothing to copy: the cells it showed for A the frame before don't count.
    #[test]
    fn copy_is_off_in_the_frame_escape_clears_the_cursors() {
        let mut capture = Scene::energy(egui::vec2(1400.0, 1200.0));
        capture.measurements.open = true;
        capture.click_plot();
        let output = capture.frame(vec![pressed(egui::Key::Escape)]);
        let off = copy_off(&output);
        output.drop_without_applying_deltas();
        assert_eq!(capture.cursors.ticks(), [None, None], "Escape cleared them");
        assert!(off);
    }

    /// A frame in which Enter places B on the focused plot and Copy is clicked copies what that
    /// frame shows: A, B and Δt, and each cell waiting for the read of both, not the cells read for
    /// A alone.
    #[test]
    fn copy_in_the_frame_a_key_places_b_copies_what_that_frame_shows() {
        let mut capture = Scene::energy(egui::vec2(1400.0, 1200.0));
        capture.measurements.open = true;
        capture.click_plot();
        let to = at(&capture.drawn(vec![]), "Copy").center();
        let button = |pressed| egui::Event::PointerButton {
            pos: to,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let events = vec![
            pressed(egui::Key::Enter),
            egui::Event::PointerMoved(to),
            button(true),
            button(false),
        ];
        let output = capture.frame(events);
        let texts = copy_texts(&output);
        output.drop_without_applying_deltas();
        assert!(capture.cursors.ticks()[1].is_some(), "Enter placed B");
        assert!(copied(&capture).iter().any(|l| l.contains(WAITING)));
        assert_eq!(texts, [copied(&capture).join("\n")]);
    }

    /// The timing log's line gives the panel's reads once, after what the graph drew last, and
    /// none with the panel shut. Frames that draw no graph, every channel hidden, keep the graph's
    /// part and give their own reads.
    #[cfg(feature = "figures")]
    #[test]
    fn the_figures_line_gives_the_panels_reads_once() {
        let mut capture = Scene::energy(egui::vec2(1400.0, 1200.0));
        capture.measurements.open = true;
        capture.state.selection = Some(0..96_000);
        capture.settled();
        let shown = capture.figures_line();
        let parts: Vec<&str> = shown.split(" ; ").collect();
        assert_eq!(parts.len(), 3, "{shown}");
        capture.traces.clear();
        capture.lanes.clear();
        for _ in 0..3 {
            capture.drawn(vec![]);
        }
        let hidden = capture.figures_line();
        assert_eq!(
            hidden.split(" ; ").collect::<Vec<_>>(),
            [parts[0], parts[1], "0 1"]
        );
        capture.measurements.open = false;
        capture.drawn(vec![]);
        assert_eq!(capture.figures_line(), [parts[0], parts[1]].join(" ; "));
    }

    /// Every line of the readout is a polite live region, as the web view's readout is: each
    /// line's own label, and each of a cursor row's cells.
    #[test]
    fn each_readout_line_is_a_live_region() {
        let mut capture = Scene::energy(egui::vec2(1400.0, 1200.0));
        capture.measurements.open = true;
        capture.cursors.place_at(48_000);
        capture.cursors.place_at(96_000);
        capture.state.selection = Some(0..96_000);
        let lines = capture.settled();
        let output = capture.frame(vec![]);
        let update = output.platform_output.accesskit_update.as_ref().unwrap();
        let live: Vec<String> = (update.nodes.iter())
            .filter(|(_, n)| n.live() == Some(egui::accesskit::Live::Polite))
            .filter_map(|(_, n)| n.value().or(n.label()).map(str::to_owned))
            .collect();
        output.drop_without_applying_deltas();
        let names: Vec<&str> = capture.channels.iter().map(|c| c.name.as_str()).collect();
        for line in &lines[1..] {
            let first = line.split(' ').next().unwrap();
            let periods = line.strip_prefix("Periods of range ");
            let cells = names.contains(&first) && line.split(' ').nth(1) != Some("from");
            match periods {
                Some(figures) => assert!(live.iter().any(|l| l == figures), "{line} in {live:?}"),
                // A row's cells, its name the first, each live.
                None if cells && !line.contains("samples") && !line.contains(" edges") => {
                    assert!(live.iter().any(|l| l == first), "{first} in {live:?}");
                }
                None => assert!(live.iter().any(|l| l == line), "{line} in {live:?}"),
            }
        }
    }

    /// Over a span holding a gap, the readout says so beside the lane's edges, its periods and its
    /// periods from A to B: middle-gap's A, a 10 µs clock from 400 µs not known from 600 to
    /// 700 µs, holds 20 edges from 500 µs to the gap and 39 from 705 µs to 900 µs, and 9 periods
    /// before the gap and 18 after.
    #[test]
    fn a_gap_in_the_span_is_said() {
        let mut capture = Scene::measured(
            "middle-gap.tickwave",
            [500_000, 900_000],
            500_000..900_000,
            egui::vec2(1400.0, 900.0),
        );
        let a = "count 27 min 10.000\u{a0}µs median 10.000\u{a0}µs max 10.000\u{a0}µs clock \
            100.0000\u{a0}kHz mean of 27 periods 1 gap in span";
        let lines = capture.settled();
        assert_eq!(
            lines[3..],
            [
                format!("A from A to B {a}"),
                "B from A to B fewer than two rising edges".into(),
                "Selection 500.000\u{a0}µs to 900.000\u{a0}µs Δt 400.000\u{a0}µs".into(),
                "A 59 edges, 1 gap in span B 0 edges".into(),
                format!("Periods of A {a}"),
            ]
        );
    }

    /// paged-gaps' A has 100 gaps, its list in pages: from 10 µs to 50 µs it rises at 12 µs to
    /// 48 µs and falls at 10 µs to 46 µs, 20 edges, and has a gap in each odd cycle, 3 to 11,
    /// so 4 periods of the 9 between those rising edges. From 13.5 µs, where cycle 3's gap ends,
    /// to 16 µs it falls once and meets no gap.
    #[test]
    fn a_paged_gap_list_is_counted() {
        let mut capture = Scene::measured(
            "paged-gaps.tickwave",
            [10_000, 50_000],
            10_000..50_000,
            egui::vec2(1400.0, 900.0),
        );
        let a = "count 4 min 4.000\u{a0}µs median 4.000\u{a0}µs max 4.000\u{a0}µs clock \
            250.00\u{a0}kHz mean of 4 periods 5 gaps in span";
        let lines = capture.settled();
        assert_eq!(
            lines[3..],
            [
                format!("A from A to B {a}"),
                "B from A to B fewer than two rising edges".into(),
                "Selection 10.000\u{a0}µs to 50.000\u{a0}µs Δt 40.000\u{a0}µs".into(),
                "A 20 edges, 5 gaps in span B 0 edges".into(),
                format!("Periods of A {a}"),
            ]
        );
        capture.state.selection = Some(13_500..16_000);
        let lines = capture.settled();
        assert_eq!(lines[lines.len() - 2], "A 1 edge B 0 edges");
    }

    /// identify-swd with its decoders and no decode record: the line above the plot says so in
    /// plain words, the record's own as its hover text, and keeps its row once the decode lets go
    /// of the file, so the graph doesn't move; with no decoder there is no row.
    #[test]
    fn the_record_line_says_why_the_decode_runs_from_the_start() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("capture.tickwave");
        fs::copy(fixture("identify-swd.tickwave"), &recording).unwrap();
        let ctx = context(false);
        ctx.global_style_mut(|s| {
            s.interaction.tooltip_delay = 0.0;
            s.interaction.show_tooltips_only_when_still = false;
        });
        let size = egui::vec2(1400.0, 900.0);
        let mut bare = Scene::new(&ctx, recording.clone(), None, size);
        let unrecorded = foot(&bare.drawn(vec![]));
        fs::write(
            Sidecar::adjacent(&recording),
            format!(
                r#"format = "tickwave-annotations/1.1"
recording_id = "{CONTENT}"

[[decode]]
id = "wire"
decoder = "swd"
version = 1
inputs = {{ SWCLK = "SWCLK", SWDIO = "SWDIO" }}

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = {{ transfers = {{ analysis = "wire" }} }}

[[decode]]
id = "mem"
decoder = "mem-ap"
version = 1
inputs = {{ accesses = {{ analysis = "adi" }} }}
"#
            ),
        )
        .unwrap();
        let mut capture = Scene::new(&ctx, recording, None, size);
        let said = "Decoded from the start, as the recording has no decode record";
        let deadline = Instant::now() + Duration::from_secs(10);
        let nodes = loop {
            let nodes = capture.drawn(vec![]);
            if nodes.iter().any(|(l, _)| l == said) {
                break nodes;
            }
            assert!(Instant::now() < deadline, "no record line in {nodes:?}");
            std::thread::sleep(Duration::from_millis(10));
        };
        let recorded = foot(&nodes);
        assert!(recorded > unrecorded, "{recorded} under {unrecorded}");
        let line = *at(&nodes, said);
        capture.drawn(vec![egui::Event::PointerMoved(line.center())]);
        let hovered = capture.drawn(vec![]);
        at(&hovered, "decode record: none; decoded");
        capture.decode.as_ref().unwrap().0.release();
        let released = capture.drawn(vec![]);
        assert!(!released.iter().any(|(l, _)| l == said));
        assert_eq!(foot(&released), recorded);
        // A decode with no analyses has no line, and the last decode's row goes with it.
        capture.start_decode(&ctx, Recipe::default());
        assert_eq!(foot(&capture.drawn(vec![])), unrecorded);
    }

    /// A recording opened from a zip, deflated there and so read from a spool file, opens with
    /// the zip's sidecar, and its decode and its editor read it through its bytes: where it stands
    /// beside the zip there is no file.
    #[test]
    fn a_zipped_recording_decodes_and_edits_through_its_bytes() {
        let spools = tempfile::tempdir().unwrap();
        let items = crate::source::unzip(&fixture("zip/deflated.zip"), spools.path()).unwrap();
        let source = items[0].source().unwrap();
        let hand = crate::source::hand(&items[1], &[], &source.path());
        let ctx = egui::Context::default();
        let capture = Capture::open_source(&ctx, source, hand).unwrap();
        let mut scene = Scene {
            capture,
            ctx: ctx.clone(),
            size: egui::vec2(1000.0, 600.0),
        };
        let path = scene.path();
        assert!(!path.exists(), "{path:?}");
        let markers = |c: &Capture| {
            c.viewer.recording(|r| {
                r.load_markers().unwrap();
                r.marker_count()
            })
        };
        let plain = Capture::open(&ctx, fixture("identify-swd.tickwave"), None).unwrap();
        assert_ne!(markers(&plain), 1, "the file's own sidecar");
        assert_eq!(markers(&scene), 1, "the zip's");
        scene.start_decode(&ctx, Recipe::default());
        let t = Instant::now();
        while opened_with(&path).is_empty() {
            assert!(t.elapsed() < Duration::from_secs(20), "the decode's open");
            scene.drawn(vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        let hand = opened_with(&path).remove(0).unwrap_or_default();
        assert!(hand.contains("from-a-zip"), "{hand}");
        scene.open_document(&ctx, None);
        let text = loop {
            scene.whole(vec![]);
            if let Some(doc) = scene.editing.document() {
                break doc.text().to_owned();
            }
            assert!(
                matches!(scene.editing, Editing::Loading { .. }),
                "{}",
                scene.annotation_failure().unwrap_or_default()
            );
            assert!(t.elapsed() < Duration::from_secs(20), "the document");
            std::thread::sleep(Duration::from_millis(2));
        };
        assert!(text.contains("id = \"from-a-zip\""), "{text}");
    }

    /// `served` at an address of a server keeping to RFC 9110, opened by it and drawn: the
    /// server, and the scene.
    fn by_address(
        served: Vec<u8>,
        size: egui::Vec2,
    ) -> Result<(crate::http::tests::Server, Scene), String> {
        use crate::http::tests::{open, options, ranged, serve};
        let server = serve(move |asked| ranged(&served, asked, "\"v1\""));
        let spools = std::env::temp_dir();
        let http = open(&server.url("/r.tickwave"), options(&spools)).unwrap();
        let ctx = context(false);
        let source = crate::source::Source::Url(Arc::new(http));
        let capture = Capture::open_source(&ctx, source, None).map_err(|f| f.words())?;
        Ok((server, Scene { capture, ctx, size }))
    }

    /// Frames of `scene` until its viewer has answered and the server has taken no request for
    /// 300 ms: what has been fetched by then, requests and bytes.
    fn settled(scene: &mut Scene, server: &crate::http::tests::Server) -> (usize, u64) {
        let t = Instant::now();
        let mut last = (server.counts(), Instant::now());
        loop {
            scene.drawn(vec![]);
            let now = server.counts();
            if now != last.0 {
                last = (now, Instant::now());
            }
            let quiet = last.1.elapsed() > Duration::from_millis(300);
            if quiet && scene.viewer.answer().is_some() && !scene.viewer.busy() {
                return now;
            }
            assert!(t.elapsed() < Duration::from_secs(20), "settled");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A recording opened by its address fetches what its first frame needs, not the file: of a
    /// recording of many blocks, under a quarter of its bytes. The sidecar beside an address
    /// isn't guessed at.
    #[test]
    fn an_address_fetches_what_the_first_frame_needs() {
        let file = crate::http::tests::written_once();
        let (server, mut scene) = by_address(file.to_vec(), egui::vec2(1600.0, 900.0)).unwrap();
        assert_eq!(scene.path(), PathBuf::from("r.tickwave"));
        assert_eq!(scene.sidecar_path(), None);
        assert_eq!(scene.source.beside(), None);
        let (requests, bytes) = settled(&mut scene, &server);
        assert!(file.len() > 2 << 20, "{} bytes", file.len());
        assert!(
            bytes * 4 < file.len() as u64,
            "{requests} requests, {bytes} of {} bytes",
            file.len()
        );
        assert!(server.asked().iter().all(|a| a.path == "/r.tickwave"));
        // One reader, which everything that reads the recording shares: its end asked for once.
        let ends = (server.asked().iter())
            .filter(|a| a.range.as_deref() == Some("bytes=-32768"))
            .count();
        assert_eq!(ends, 1);
    }

    /// Save has a place of its own for a sidecar read from disk and beside a local recording;
    /// not for one read from a zip or by an address, or beside either, where it asks first.
    #[test]
    fn save_has_a_place_only_on_disk() {
        let ctx = egui::Context::default();
        let local = Capture::open(&ctx, fixture("identify-swd.tickwave"), None).unwrap();
        assert!(local.placed, "beside a local file");
        let spools = tempfile::tempdir().unwrap();
        let items = crate::source::unzip(&fixture("zip/deflated.zip"), spools.path()).unwrap();
        let source = items[0].source().unwrap();
        let hand = crate::source::hand(&items[1], &[], &source.path());
        let zipped = Capture::open_source(&ctx, source.clone(), hand).unwrap();
        assert!(!zipped.placed, "the zip's sidecar");
        let bare = Capture::open_source(&ctx, source, None).unwrap();
        assert!(!bare.placed, "beside a zip's file");
        let file = std::fs::read(fixture("identify-swd.tickwave")).unwrap();
        let (_server, scene) = by_address(file, egui::vec2(800.0, 600.0)).unwrap();
        assert!(!scene.placed, "an address");
    }

    /// View → Recording details shows the Open page's rows for the recording under the plot
    /// (testdata/view/facts.json holds them to site/facts.ts), and pressed again, hides them.
    #[test]
    fn view_recording_details_shows_the_open_pages_rows_and_hides_them_again() {
        let mut capture = Scene::open(
            fixture("identify-swd.tickwave"),
            None,
            egui::vec2(1000.0, 600.0),
        );
        let rows = |nodes: &[(String, egui::Rect)]| {
            [
                "Recording details",
                "Length",
                "523.583100\u{a0}ms",
                "Size",
                "4.6\u{a0}KiB",
            ]
            .iter()
            .filter(|said| nodes.iter().any(|(l, _)| l == *said))
            .count()
        };
        assert_eq!(rows(&capture.whole(vec![])), 0, "closed at first");
        capture.view_item("Recording details");
        let nodes = capture.whole(vec![]);
        assert_eq!(rows(&nodes), 5, "{nodes:?}");
        // Below the plot, which keeps the rest of the window.
        let plot = (nodes.iter())
            .find(|(l, _)| l.starts_with("Plot."))
            .unwrap()
            .1;
        assert!(at(&nodes, "Length").top() > plot.bottom(), "{nodes:?}");
        capture.view_item("Recording details");
        assert_eq!(rows(&capture.whole(vec![])), 0, "closed again");
    }

    /// The details' figures are set in the figures font, their words in the body's.
    #[test]
    fn the_details_figures_are_in_figures() {
        let ctx = egui::Context::default();
        let palette = Palette::from_visuals(&ctx.style_of(egui::Theme::Light).visuals);
        let figures = |label| {
            let mut font = None;
            ctx.run_ui(egui::RawInput::default(), |ui| {
                let job = egui::WidgetText::from(detail(label, "1\u{a0}ns", &palette))
                    .into_layout_job(ui.style(), egui::FontSelection::Default, egui::Align::LEFT);
                font = Some(job.sections[0].format.font_id.clone());
            })
            .drop_without_applying_deltas();
            font == Some(palette.figures.clone())
        };
        for label in ["Length", "One tick", "Size", "Content id"] {
            assert!(figures(label), "{label}");
        }
        for label in ["Recording", "Channels", "From", "Converted by"] {
            assert!(!figures(label), "{label}");
        }
    }

    /// The capture's title is the recording's, or its file's name where it states none.
    #[test]
    fn a_capture_is_titled_by_its_recording() {
        let ctx = egui::Context::default();
        let title = |name| {
            Capture::open(&ctx, fixture(name), None)
                .unwrap()
                .title()
                .to_owned()
        };
        assert_eq!(title("energy.tickwave"), "A synthetic energy capture");
        assert_eq!(title("identify-swd.tickwave"), "identify-swd.tickwave");
    }

    /// The record line's share decoded is set in the figures font, and the rest in words.
    #[test]
    fn the_record_lines_share_is_in_figures() {
        let ctx = egui::Context::default();
        let palette = Palette::from_visuals(&ctx.style_of(egui::Theme::Light).visuals);
        let said = "Decoding from the start, 37 %, as the recording has no decode record";
        let mut sections = vec![];
        ctx.run_ui(egui::RawInput::default(), |ui| {
            let job = record_job(said, ui, &palette);
            sections = (job.sections.iter())
                .map(|s| (s.byte_range.start.0..s.byte_range.end.0, &s.format.font_id))
                .map(|(range, font)| (said[range].to_owned(), *font == palette.figures))
                .collect();
        })
        .drop_without_applying_deltas();
        assert_eq!(
            sections,
            [
                ("Decoding from the start, ".to_owned(), false),
                ("37 %".into(), true),
                (", as the recording has no decode record".into(), false),
            ]
        );
    }

    /// View → Keep values fitted fits every trace to the values in view and keeps it so: Fit the
    /// whole capture and Home show the whole capture and leave the traces fitted, and the wheel
    /// over a scale scrolls the rows, as over a lane's name. Turned off, each trace stays fitted
    /// until the reader moves it, and the wheel over a scale zooms its values again.
    #[test]
    fn keep_values_fitted_fits_every_trace_and_keeps_it_so() {
        let mut capture = Scene::energy(egui::vec2(1000.0, 260.0));
        // One trace, so the rows run past the window and the wheel has them to scroll.
        capture.traces.truncate(1);
        capture.traces[0].y = Y::Fixed {
            low: 3.29,
            high: 3.30,
        };
        let fitted = |capture: &Capture| capture.traces.iter().all(|t| t.y == Y::Fit);
        capture.view_item("Keep values fitted");
        assert!(capture.fitted());
        assert!(fitted(&capture), "{:?}", capture.traces);
        capture.view_item("Fit the whole capture");
        assert_eq!(capture.state.window, ViewState::default().window);
        assert!(fitted(&capture), "Fit the whole capture");
        capture.state.window = Window::At(480000..1920000);
        capture.drawn(vec![pressed(egui::Key::Home)]);
        capture.drawn(vec![]);
        assert_eq!(capture.state.window, ViewState::default().window);
        assert!(fitted(&capture), "Home");
        let settle = |capture: &mut Scene, events| scales(capture.eased(events))[0].1;
        let scale = settle(&mut capture, vec![]);
        let on_scale = egui::pos2(scale.center().x, scale.top() + 20.0);
        let scrolled = settle(&mut capture, wheel(on_scale, egui::vec2(0.0, -20.0)));
        assert!(
            (scale.top() - scrolled.top() - 20.0).abs() < 0.5,
            "{scale:?} to {scrolled:?}"
        );
        assert!(fitted(&capture), "the wheel over a scale");
        capture.view_item("Keep values fitted");
        assert!(!capture.fitted());
        assert!(fitted(&capture), "turned off");
        let on_scale = egui::pos2(scrolled.center().x, scrolled.top() + 20.0);
        let still = settle(&mut capture, wheel(on_scale, egui::vec2(0.0, -20.0)));
        assert_eq!(still.top(), scrolled.top());
        assert!(matches!(capture.traces[0].y, Y::Fixed { .. }));
    }

    /// A value scale the reader clicked has the focus, and Home shows its channel's whole range
    /// there: the toolbar's Home, drawn before the capture, leaves it the key.
    #[test]
    fn home_on_a_focused_value_scale_is_the_scales() {
        let mut capture = Scene::energy(egui::vec2(1000.0, 700.0));
        let shown = capture.state.window.clone();
        let scales = scales(capture.drawn(vec![]));
        let (_, first) = (scales.iter())
            .min_by(|a, b| a.1.top().total_cmp(&b.1.top()))
            .expect("a scale's node");
        capture.click_drawn(first.center());
        capture.drawn(vec![pressed(egui::Key::Home)]);
        assert_eq!(capture.state.window, shown);
        assert!(
            matches!(capture.traces[0].y, Y::Fixed { .. }),
            "{:?}",
            capture.traces[0].y
        );
        assert!(capture.traces[1..].iter().all(|t| t.y == Y::Fit));
    }

    /// Rows taller than the window scroll by the wheel over a lane's name. Over a value scale the
    /// wheel zooms its values and moves no row, even turned more sideways than up, which the graph
    /// leaves; over the plot it zooms time and moves no row.
    #[test]
    fn the_wheel_over_a_lanes_name_scrolls_the_rows_and_over_a_scale_or_the_plot_zooms() {
        let size = egui::vec2(1000.0, 330.0);
        let mut capture = Scene::energy(size);
        // One trace, so the first lane's name is in sight under its scale, the rows still running
        // past the window.
        capture.traces.truncate(1);
        let shown = capture.state.window.clone();
        capture.drawn(vec![]);
        let scales = scales(capture.drawn(vec![]));
        let [(label, scale)] = &scales[..] else {
            panic!("one scale: {scales:?}");
        };
        let (label, scale) = (label.clone(), *scale);
        // Its label goes on to the range it shows, which a zoom changes.
        let name = |label: &str| label.split(',').next().unwrap_or_default().to_owned();
        let at = |scales: &[(String, egui::Rect)]| {
            (scales.iter())
                .find(|(l, _)| name(l) == name(&label))
                .map(|(_, r)| *r)
                .expect("the scale's node")
        };
        let on_scale = egui::pos2(scale.center().x, scale.top() + 20.0);
        let after = at(&capture.eased(wheel(on_scale, egui::vec2(0.0, -30.0))));
        assert_eq!(after, scale, "the wheel over the scale");
        let zoomed = capture.traces[0].y;
        assert!(matches!(zoomed, Y::Fixed { .. }), "{zoomed:?}");
        // egui hands a swipe over a frame at a time, each axis eased apart, so one twice as far
        // sideways as up has a frame turned more up as its upward part runs out.
        let after = at(&capture.eased(wheel(on_scale, egui::vec2(200.0, -30.0))));
        assert_eq!(after, scale, "a swipe more sideways than up over the scale");
        assert_eq!(capture.traces[0].y, zoomed);
        let lane = egui::pos2(scale.center().x, scale.bottom() + 8.0);
        let scrolled = at(&capture.eased(wheel(lane, egui::vec2(0.0, -20.0))));
        assert!(
            (scale.top() - scrolled.top() - 20.0).abs() < 0.5,
            "{scale:?} to {scrolled:?}"
        );
        assert_eq!(capture.state.window, shown);
        let plot = egui::pos2(size.x / 2.0, scrolled.top() + 20.0);
        let still = at(&capture.eased(wheel(plot, egui::vec2(0.0, -20.0))));
        assert_eq!(still, scrolled);
        assert_ne!(capture.state.window, shown);
    }

    #[test]
    fn adjacent_sidecar_loads_generated_markers_view_and_decoders() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("capture.tickwave");
        fs::copy(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../web/fixtures/identify-swd.tickwave"
            ),
            &recording,
        )
        .unwrap();
        fs::write(
            Sidecar::adjacent(&recording),
            format!(
                r#"format = "tickwave-annotations/1.1"
recording_id = "{CONTENT}"
include = ["events.jsonl"]

[view]
channels = ["SWDIO", "SWCLK"]
start = 377090000
end = 377250000

[[decode]]
id = "wire"
decoder = "swd"
version = 1
inputs = {{ SWCLK = "SWCLK", SWDIO = "SWDIO" }}

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = {{ transfers = {{ analysis = "wire" }} }}

[[decode]]
id = "mem"
decoder = "mem-ap"
version = 1
inputs = {{ accesses = {{ analysis = "adi" }} }}

[[annotation]]
id = "first-read"
ref = "wire/transfer/377095057"
label = "First read"
"#
            ),
        )
        .unwrap();
        let events = dir.path().join("events.jsonl");
        fs::write(
            &events,
            format!(
                "{{\"format\":\"tickwave-annotations/1\",\"source\":\"events\",\"recording_id\":\"{CONTENT}\"}}\n\
                 {{\"id\":\"ready\",\"start\":377100000,\"label\":\"Ready\"}}\n"
            ),
        )
        .unwrap();

        let ctx = egui::Context::default();
        let mut capture = Capture::open(&ctx, recording.clone(), None).unwrap();
        assert_eq!(capture.failure(), None);
        assert_eq!(capture.state.window, Window::At(377090000..377250000));
        capture.viewer.recording(|r| {
            let page = r.try_markers(377090000..377250000, None, 10).unwrap();
            assert_eq!(page.entries[0].annotation.id, "events/ready");
            assert_eq!(r.decoded_aliases().unwrap().len(), 1);
        });
        let (decode, _) = capture.decode.as_ref().unwrap();
        assert_eq!(decode.recipe().analyses[0].id, "wire");
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match decode.progress() {
                Progress::Running(analyses)
                    if analyses.len() == 3
                        && analyses.iter().all(|analysis| analysis.finished.is_some()) =>
                {
                    break;
                }
                Progress::Refused(problem) => panic!("{problem}"),
                _ => assert!(Instant::now() < deadline, "decoder did not bind"),
            }
            std::thread::sleep(Duration::from_millis(10));
        }

        jump(&mut capture, "events/ready", None);
        assert_eq!(
            capture.state.window,
            Window::At(navigation::around(377100000..377100000, capture.length))
        );
        jump(&mut capture, "first-read", None);
        assert_eq!(capture.navigation_problem, None);
        let framed = capture.state.window.clone();
        assert_ne!(framed, Window::At(377090000..377250000));
        assert!(capture.decode.as_ref().unwrap().1.panel.selected.is_some());

        jump(
            &mut capture,
            "wire/request/377095057",
            Some("377.09ms..377.25ms"),
        );
        assert_eq!(capture.navigation_problem, None);
        assert_eq!(capture.state.window, Window::At(377090000..377250000));

        jump(&mut capture, "not-an-annotation", None);
        assert_eq!(capture.state.window, Window::At(377090000..377250000));
        assert!(
            capture
                .navigation_problem
                .as_deref()
                .unwrap()
                .contains("No annotation")
        );
        capture.navigation_problem = None;
        jump(&mut capture, "mem/mem-read/380577389", None);
        assert_eq!(capture.navigation_problem, None);
        assert_eq!(
            capture.state.window,
            Window::At(navigation::around(380576889..380670081, capture.length))
        );

        let explicit = dir.path().join("explicit.toml");
        fs::write(
            &explicit,
            format!("format = \"tickwave-annotations/1\"\nrecording_id = \"{CONTENT}\"\n"),
        )
        .unwrap();
        let capture = Capture::open(&ctx, recording.clone(), Some(explicit)).unwrap();
        assert_eq!(capture.failure(), None);
        assert_eq!(capture.viewer.recording(|r| r.marker_count()), 0);
        assert!(capture.decode.is_none());

        fs::remove_file(events).unwrap();
        let capture = Capture::open(&ctx, recording, None).unwrap();
        assert!(
            capture
                .annotation_failure()
                .unwrap()
                .contains("events.jsonl")
        );
        assert!(!capture.lanes.is_empty());
    }

    fn jump(capture: &mut Capture, id: &str, window: Option<&str>) {
        capture.open_at(OpenAt {
            id: Some(id.to_owned()),
            window: window.map(|span| navigation::parse_window(span).unwrap()),
            persistence: None,
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            capture.poll_navigation();
            if capture.navigation_status().is_none() {
                return;
            }
            assert!(Instant::now() < deadline, "still finding {id}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The overlaid fixture's sidecar with two persistence views, "en" (EN's edges, no label) and
    /// "rails" (labelled Rails), and `more` after them, written into `dir`.
    fn tabled_sidecar(dir: &Path, more: &str) -> PathBuf {
        let bytes = fs::read(fixture("overlaid.tickwave")).unwrap();
        let id = escapement_tickwave_egui::view::format::decode::Footer::parse_file(&bytes)
            .unwrap()
            .header
            .content_id;
        let text = format!(
            "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n\
             [[persistence]]\nid = \"en\"\nanchor = \"EN:edge\"\naround = \"-2ms..4ms\"\n\
             traces = [{{ channel = \"EN\" }}]\n\n\
             [[persistence]]\nid = \"rails\"\nlabel = \"Rails\"\nanchor = \"EN:edge\"\n\
             around = \"-2ms..4ms\"\nscale = \"shared\"\n\
             traces = [{{ channel = \"V5\" }}, {{ channel = \"V3\" }}]\n{more}"
        );
        let path = dir.join("tabled.annotations.toml");
        fs::write(&path, text).unwrap();
        path
    }

    /// The overlaid fixture opened with `tabled_sidecar`, on a screen 1400 by 900.
    fn tabled(dir: &Path) -> Scene {
        let sidecar = tabled_sidecar(dir, "");
        Scene::open(
            fixture("overlaid.tickwave"),
            Some(sidecar),
            egui::vec2(1400.0, 900.0),
        )
    }

    /// The drawn text `text`'s rect, the first from the top.
    fn drawn_text(texts: &[(String, egui::Rect)], text: &str) -> Option<egui::Rect> {
        texts.iter().find(|(t, _)| t == text).map(|(_, r)| *r)
    }

    /// Whole frames until the persistence view's fold is complete.
    fn folded_whole(scene: &mut Scene) -> Folded {
        scene.until("the fold complete", |s| {
            s.folded.as_ref().is_some_and(|f| f.complete)
        });
        scene.whole(vec![]);
        scene.folded.clone().unwrap()
    }

    /// The picker, the toolbar's last control, offers the sidecar's tables where it declares any:
    /// "Persistence" while the rows show, None and each table's label in its list, the label of
    /// one without its own its traces' names. Picked, the table shows; None brings the rows back.
    /// The fixture's own sidecar declares none, and no picker shows.
    #[test]
    fn the_picker_shows_the_sidecars_tables_and_none_goes_back() {
        let mut plain = Scene::open(
            fixture("overlaid.tickwave"),
            None,
            egui::vec2(1400.0, 900.0),
        );
        let (_, texts) = plain.seen();
        assert!(
            drawn_text(&texts, PERSISTENCE).is_none(),
            "no picker without tables"
        );

        let dir = tempfile::tempdir().unwrap();
        let mut scene = tabled(dir.path());
        assert_eq!(
            scene.tables,
            [
                ("en".to_owned(), "EN".to_owned()),
                ("rails".to_owned(), "Rails".to_owned())
            ]
        );
        let (nodes, texts) = scene.seen();
        let picker = drawn_text(&texts, PERSISTENCE).expect("the picker");
        // The picker's node, by its name: AccessKit's nodes come in no set order.
        fn node(nodes: &[Node]) -> Option<&Node> {
            (nodes.iter())
                .find(|n| n.role == egui::accesskit::Role::ComboBox && n.label == PICKER_NAME)
        }
        let combo = |nodes: &[Node]| node(nodes).map(|n| n.rect);
        let box_was = combo(&nodes).expect("the picker's node");
        assert!(
            box_was.contains(picker.center()),
            "{box_was:?} holds {picker:?}"
        );
        // A screen reader hears what the control is, then what it shows.
        let named = |nodes: &[Node]| node(nodes).map(|n| n.value.clone());
        assert_eq!(named(&nodes).as_deref(), Some(PERSISTENCE));
        scene.click(picker.center());
        let (_, texts) = scene.seen();
        for item in [NO_TABLE, "EN", "Rails"] {
            assert!(
                drawn_text(&texts, item).is_some(),
                "{item} in the list: {texts:?}"
            );
        }
        scene.click(drawn_text(&texts, "Rails").unwrap().center());
        assert_eq!(scene.persistence.as_deref(), Some("rails"));
        let f = folded_whole(&mut scene);
        assert_eq!(f.id, "rails");
        let (nodes, texts) = scene.seen();
        let shown = drawn_text(&texts, "Rails").expect("the picker says the table");
        assert_eq!(
            combo(&nodes),
            Some(box_was),
            "the picker holds its place and width"
        );
        assert_eq!(named(&nodes).as_deref(), Some("Rails"));
        scene.click(shown.center());
        let (_, texts) = scene.seen();
        let none = (texts.iter()).rfind(|(t, _)| t == NO_TABLE).unwrap().1;
        scene.click(none.center());
        assert_eq!(scene.persistence, None);
        scene.whole(vec![]);
        assert!(scene.folded.is_none());
    }

    /// While a table shows, the stepper and the strip keep their room and draw nothing: the picker
    /// after the stepper and the readout row under the strip stay where they were. The View menu's
    /// Fit item says the web's words.
    #[test]
    fn the_stepper_and_strip_keep_their_room_under_a_table() {
        let dir = tempfile::tempdir().unwrap();
        let mut scene = tabled(dir.path());
        scene.catalogued();
        let combos = |nodes: &[Node]| {
            (nodes.iter())
                .filter(|n| n.role == egui::accesskit::Role::ComboBox)
                .count()
        };
        let (nodes, texts) = scene.seen();
        let picker = drawn_text(&texts, PERSISTENCE).unwrap();
        let clear = at_node(&nodes, "Clear");
        assert_eq!(combos(&nodes), 2, "the stepper's kind and the picker");
        scene.show_table(Some("en".into()));
        folded_whole(&mut scene);
        let (nodes, texts) = scene.seen();
        assert_eq!(combos(&nodes), 1, "the stepper draws nothing");
        assert_eq!(
            drawn_text(&texts, "EN").map(|r| r.left()),
            Some(picker.left())
        );
        assert_eq!(at_node(&nodes, "Clear"), clear, "the readout row stays");
        // Zoom in, then the Fit item in the web's words: the window around each occurrence.
        scene.view_item("Zoom in");
        let zoomed = scene.folded.as_ref().unwrap().window.clone();
        assert!(zoomed.end - zoomed.start < 6000, "{zoomed:?}");
        scene.view_item(FIT_AROUND);
        assert_eq!(scene.folded.as_ref().unwrap().window, -2000..4000);
    }

    /// The node labelled `label`'s rect, the parts of a node's label after a no-break space
    /// aside.
    fn at_node(nodes: &[Node], label: &str) -> egui::Rect {
        (nodes.iter())
            .find(|n| n.label == label)
            .map(|n| n.rect)
            .unwrap_or_else(|| panic!("{label} in the nodes"))
    }

    /// While a table shows, the readout row holds the view's cursor line in `readout_words`'
    /// words, A, B and B − A from the anchor; the Measurements panel holds its selection's line;
    /// Copy copies both; Clear clears the view's marks. The rows' cursors stay unplaced.
    #[test]
    fn the_readout_and_panel_say_the_views_marks_from_the_anchor() {
        let dir = tempfile::tempdir().unwrap();
        let mut scene = tabled(dir.path());
        scene.show_table(Some("en".into()));
        let f = folded_whole(&mut scene);
        assert_eq!(f.cursors, [None, None]);
        scene.measurements.open = true;
        let (nodes, _) = scene.seen();
        let plot = at_node(&nodes, "Clear");
        // Two clicks on the plot: A, then B, a third and two thirds across.
        let y = plot.top() - 200.0;
        for x in [0.3, 0.6] {
            scene.click(egui::pos2(1400.0 * x, y));
        }
        scene.whole(vec![]);
        let [a, b] = scene.folded.as_ref().unwrap().cursors;
        let (a, b) = (a.expect("A placed"), b.expect("B placed"));
        let said = readout_words(Some(a), Some(b), None, scene.timebase, scene.cursor_step);
        let labels = heard(&scene.whole(vec![]));
        for (name, value) in &said[0] {
            let label = format!("{name}  {value}").replace('\u{a0}', " ");
            assert!(labels.contains(&label), "{label:?} in {labels:?}");
            assert!(
                value.contains("from the anchor") || *name == "B \u{2212} A",
                "{value}"
            );
        }
        assert!(
            scene.cursors.ticks().iter().all(Option::is_none),
            "the rows' cursors unplaced"
        );
        // A selection by a Shift-drag across the plot: its line in the panel.
        scene.whole(vec![egui::Event::ModifiersChanged(egui::Modifiers::SHIFT)]);
        let (from, to) = (egui::pos2(1400.0 * 0.4, y), egui::pos2(1400.0 * 0.5, y));
        scene.whole(vec![egui::Event::PointerMoved(from)]);
        scene.whole(vec![egui::Event::PointerButton {
            pos: from,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::SHIFT,
        }]);
        for k in 1..=5 {
            let p = from + (to - from) * (k as f32 / 5.0);
            scene.whole(vec![egui::Event::PointerMoved(p)]);
        }
        scene.whole(vec![egui::Event::PointerButton {
            pos: to,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::SHIFT,
        }]);
        scene.whole(vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)]);
        let sel = scene
            .folded
            .as_ref()
            .unwrap()
            .selection
            .clone()
            .expect("selected");
        let span = readout_words(
            None,
            None,
            Some((sel.start, sel.end)),
            scene.timebase,
            scene.cursor_step,
        );
        let line = Line(
            span[0]
                .iter()
                .flat_map(|(n, v)| [words(*n), figures(v.clone())])
                .collect(),
        );
        let (_, texts) = scene.seen();
        assert!(
            texts
                .iter()
                .any(|(t, _)| t.replace('\u{a0}', " ").contains("duration")),
            "{texts:?}"
        );
        // Copy: the cursor line, then the selection's.
        let copy = at_node(&scene.seen().0, "Copy");
        let mut copied = Vec::new();
        for events in click(copy.center()) {
            let out = scene.whole_output(events);
            copied.extend(copy_texts(&out));
            out.drop_without_applying_deltas();
        }
        let cursor = Line(
            said[0]
                .iter()
                .flat_map(|(n, v)| [words(*n), figures(v.clone())])
                .collect(),
        );
        assert_eq!(copied, [format!("{}\n{}", cursor.text(), line.text())]);
        // Clear: the view's marks go, through the key the graph takes.
        scene.press("Clear");
        scene.whole(vec![]);
        let f = scene.folded.clone().unwrap();
        assert_eq!((f.cursors, f.selection), ([None, None], None));
    }

    /// A capture asked for a table by `--persistence` shows it; one the sidecar lacks shows the
    /// rows, and the toolbar's line says why. With no channel chosen, the table shows all the same.
    #[test]
    fn the_flag_shows_a_table_or_says_the_sidecar_lacks_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut scene = tabled(dir.path());
        scene.open_at(OpenAt {
            persistence: Some("rails".into()),
            ..OpenAt::default()
        });
        assert_eq!(scene.persistence.as_deref(), Some("rails"));
        assert_eq!(scene.failure(), None);
        (scene.traces, scene.lanes) = (Vec::new(), Vec::new());
        assert_eq!(folded_whole(&mut scene).id, "rails");
        let mut scene = tabled(dir.path());
        scene.open_at(OpenAt {
            persistence: Some("nothing".into()),
            ..OpenAt::default()
        });
        assert_eq!(scene.persistence, None);
        assert_eq!(
            scene.failure().as_deref(),
            Some("Persistence: the sidecar has no [[persistence]] table \"nothing\"")
        );
    }

    /// Open annotations… over a capture showing a table keeps it where the new sidecar declares it,
    /// and shows the rows where it doesn't, saying why; a capture opened anew starts at the rows.
    /// The sidecar read again after an edit drops a table it no longer has, alike.
    #[test]
    fn a_sidecar_without_the_shown_table_goes_back_to_the_rows_and_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let mut shown = tabled(dir.path());
        shown.show_table(Some("rails".into()));
        let mut kept = tabled(dir.path());
        assert_eq!(kept.persistence, None, "opened anew at the rows");
        kept.carry_table(&shown);
        assert_eq!(kept.persistence.as_deref(), Some("rails"));
        let other = dir.path().join("other");
        fs::create_dir(&other).unwrap();
        let bytes = fs::read(fixture("overlaid.tickwave")).unwrap();
        let id = escapement_tickwave_egui::view::format::decode::Footer::parse_file(&bytes)
            .unwrap()
            .header
            .content_id;
        let bare = other.join("bare.annotations.toml");
        fs::write(
            &bare,
            format!("format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n"),
        )
        .unwrap();
        let mut dropped = Scene::open(
            fixture("overlaid.tickwave"),
            Some(bare.clone()),
            egui::vec2(1400.0, 900.0),
        );
        dropped.carry_table(&shown);
        assert_eq!(dropped.persistence, None);
        let said = "Persistence: the sidecar has no [[persistence]] table \"rails\"";
        assert_eq!(dropped.failure().as_deref(), Some(said));
        // The viewer takes another sidecar, as an edit's preview has it take: read again, the
        // table it no longer declares goes.
        let text = fs::read_to_string(&bare).unwrap();
        shown.viewer.annotate(Some((&text, &[]))).unwrap();
        shown.read_tables();
        assert_eq!(shown.persistence, None);
        assert_eq!(shown.failure().as_deref(), Some(said));
        assert!(shown.tables.is_empty());
    }

    /// The tables are read again as an edit lands in the viewer: an annotation added in the
    /// editor, the tables the capture held cleared beforehand, are back once it lands.
    #[test]
    fn an_edit_landing_reads_the_tables_again() {
        let dir = tempfile::tempdir().unwrap();
        let sidecar = tabled_sidecar(dir.path(), "");
        let size = egui::vec2(1400.0, 900.0);
        let mut scene = Scene::desktop(fixture("overlaid.tickwave"), Some(sidecar), size);
        scene.edit();
        scene.tables.clear();
        scene.state.selection = Some(10_000..12_000);
        scene.press("New annotation");
        scene.press("Add");
        scene.landed();
        assert_eq!(scene.tables.len(), 2, "read again as the edit landed");
    }
}
