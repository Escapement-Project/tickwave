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
mod tests;
