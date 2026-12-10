use std::fs::File;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use eframe::egui;
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_egui::panel::{Export, Panel};
use escapement_tickwave_egui::view::format::annotations::{self, Analysis, MeasureKind};
use escapement_tickwave_egui::view::format::{mapping::axis_ratio, model::Ratio};
use escapement_tickwave_egui::view::readouts::{
    Measure, Reading, format_interval, format_rate, measure_reading,
};
use escapement_tickwave_egui::view::{Answer, Cache, ChannelInfo, ChannelKind, Error, Recording};
use escapement_tickwave_egui::{
    Cursors, Decode, DecodeOptions, DecodeState, Graph, Notes, Palette, Place, Shown, Step, Strip,
    TraceState, UNDER, ViewState, Viewer, Window, Y,
};

use crate::annotation_edit::{self, At, EDITOR_WIDTH, Editing, Landed, Show};
use crate::lines::{Line, NONE, WAITING, figures, live, words};
use crate::measurements::{self, MOST, Measurements};
use crate::navigation::{self, Destination, DestinationRequest, Navigation, OpenAt};
use crate::sidecar::Sidecar;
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

pub struct Capture {
    pub path: PathBuf,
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
    /// How many decodes have started.
    #[cfg(test)]
    starts: usize,
    target: Option<DestinationRequest>,
    citation: Option<String>,
    keep_window: bool,
    navigation_problem: Option<String>,
    length: i64,
    /// A key the View menu or Home pressed for the plot, which the graph takes as it next draws.
    press: Option<egui::Key>,
    /// View → Keep values fitted: every trace fits the values in view, and no scale takes a
    /// gesture.
    fitted: bool,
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

/// The lane's words while editing where no annotation lies on a channel shown: the web's
/// `EMPTY_LANE`.
const EMPTY_LANE: &str = "No annotations on the channels shown";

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

pub fn filename(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

impl Capture {
    pub fn open(
        ctx: &egui::Context,
        path: PathBuf,
        annotations: Option<PathBuf>,
    ) -> Result<Self, String> {
        let metadata = path.metadata().map_err(|error| error.to_string())?;
        if !metadata.is_file() {
            return Err("Choose a capture file".into());
        }
        let required = annotations.is_some();
        let sidecar = annotations.unwrap_or_else(|| Sidecar::adjacent(&path));
        let problems = |path: PathBuf, lines| {
            Some(SidecarProblems {
                path,
                lines,
                lead: PROBLEMS_LEAD,
                shown: true,
            })
        };
        let (viewer, sidecar, sidecar_problems) = match Sidecar::load(sidecar.clone(), required) {
            Ok(Some(sidecar)) => {
                match Viewer::open_annotated(ctx, &path, &sidecar.hand, &sidecar.included()) {
                    Ok(viewer) => (Ok(viewer), Some(Arc::new(sidecar)), None),
                    Err(Error::Annotations(problem)) => {
                        let viewer = Viewer::open(ctx, &path);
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
            Ok(None) => (Viewer::open(ctx, &path), None, None),
            Err(error) => (
                Viewer::open(ctx, &path),
                None,
                problems(sidecar, vec![error]),
            ),
        };
        let viewer = viewer.map_err(|error| error.to_string())?;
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
        let (length, timebase, cursor_step, steps) = viewer.recording(|r| {
            let timebase = r.timebase();
            let steps = (0..r.channels().len())
                .map(|c| r.mapping(c).map_or(Ratio::ONE, |m| m.m()))
                .collect();
            let step = r
                .sources()
                .iter()
                .filter_map(|s| axis_ratio(s.stretch.unwrap_or(Ratio::ONE), timebase, s.timebase))
                .min_by(|a, b| {
                    let cross = |a: Ratio, b: Ratio| u128::from(a.num()) * u128::from(b.den());
                    cross(*a, *b).cmp(&cross(*b, *a))
                })
                .unwrap_or(Ratio::ONE);
            (r.length(), timebase, step, steps)
        });
        let mut capture = Self {
            path,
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
            #[cfg(test)]
            starts: 0,
            target: None,
            citation: None,
            keep_window: false,
            navigation_problem: None,
            length,
            press: None,
            fitted: false,
            #[cfg(feature = "figures")]
            drawn: String::new(),
            #[cfg(feature = "figures")]
            reads: None,
        };
        if !recipe.analyses.is_empty() {
            capture.start_decode(ctx, recipe);
        }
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
                    self.keep_window = true;
                }
                Err(problem) => self.navigation_problem = Some(problem),
            }
        }
        if let Some(id) = target.id {
            self.target = Some(DestinationRequest::Id(id));
        }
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
        if let Some(target) = self.target.take() {
            match target {
                DestinationRequest::Destination(Destination::Marker(span)) => self.focus_span(span),
                DestinationRequest::Destination(Destination::Citation(citation)) => {
                    self.citation = Some(citation)
                }
                DestinationRequest::Id(id) => match self.navigation.locate(&id) {
                    Some(Ok(Destination::Marker(span))) => {
                        self.stepper.show(&self.navigation, &id);
                        self.focus_span(span);
                    }
                    Some(Ok(Destination::Citation(citation))) => {
                        self.stepper.show(&self.navigation, &id);
                        self.citation = Some(citation);
                    }
                    Some(Err(problem)) => {
                        self.navigation_problem = Some(problem);
                        self.keep_window = false;
                    }
                    None => self.target = Some(DestinationRequest::Id(id)),
                },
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
        match self.editing.poll(ui.ctx()) {
            Some(Landed::Shown { aliases }) => {
                self.navigation.reload(ui.ctx(), Arc::clone(&self.viewer));
                *self.viewed() = self.read_sidecar();
                if aliases && let Some((decode, _)) = &self.decode {
                    let recipe = decode.recipe();
                    self.start_decode(ui.ctx(), recipe);
                }
            }
            Some(Landed::Discarded { aliases, tables }) => {
                self.navigation.reload(ui.ctx(), Arc::clone(&self.viewer));
                *self.viewed() = self.read_sidecar();
                self.take_back_decoders(ui.ctx(), aliases, &tables);
            }
            Some(Landed::Saved(sidecar)) => {
                self.sidecar = Some(sidecar);
                *self.viewed() = self.read_sidecar();
            }
            None => {}
        }
        if let Some(show) = self.editing.take_show() {
            self.show_annotation(show);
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
                self.path.clone(),
                Arc::clone(&self.viewer),
                self.sidecar.clone(),
                self.channels.clone(),
                selected_id,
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

    /// Shows annotation `show` in the plot as a click on its label in the lane does, the stepper
    /// and the Annotations panel taking it: its span, or the decoded item an alias cites, which
    /// the decode finds.
    fn show_annotation(&mut self, show: Show) {
        self.stepper.show(&self.navigation, &show.id);
        self.navigation.select_id(&show.id);
        self.navigation_problem = None;
        self.keep_window = false;
        match show.at {
            At::Span(span) => {
                self.state.note = Some(show.id);
                self.focus_span(span);
            }
            At::Citation(citation) => self.citation = Some(citation),
        }
    }

    /// Opens or closes the editor; opening it the first time reads the sidecar on a worker.
    fn toggle_editor(&mut self, ctx: &egui::Context) {
        if self.editor_open {
            self.open_document(ctx, self.navigation.selected_id());
        }
    }

    /// The document has changes not saved.
    pub fn unsaved(&self) -> bool {
        self.editing.document().is_some_and(|d| d.changed())
    }

    /// The document's save state, where it says anything: "Changes not saved" and the like.
    #[cfg(test)]
    pub fn save_state(&self) -> Option<String> {
        let state = self.editing.document()?.state();
        (!state.is_empty()).then_some(state)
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
                if let Some(target) = target {
                    // A pick: the stepper takes its kind and place, as the web view's `show`.
                    if let (DestinationRequest::Destination(_), Some(id)) =
                        (&target, self.navigation.selected_id())
                    {
                        self.stepper.show(&self.navigation, &id);
                    }
                    self.citation = None;
                    self.navigation_problem = None;
                    self.keep_window = false;
                    self.target = Some(target);
                    self.poll_navigation();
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
        let path = self.path.clone();
        let viewed = Arc::clone(&self.viewed);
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
                let file = File::open(&path)?;
                let recording = Recording::open(Arc::new(file), Cache::new(DECODE_CACHE_BYTES))?;
                // The sidecar the viewer reads as the decode opens, not as it started.
                let sidecar = viewed.lock().unwrap_or_else(|e| e.into_inner()).clone();
                #[cfg(test)]
                tests::opened(&path, sidecar.as_deref());
                let recording = match &sidecar {
                    Some(sidecar) => recording.with_sidecar(&sidecar.hand, &sidecar.included())?,
                    None => recording,
                };
                Ok(Arc::new(recording))
            },
        );
        self.decode = Some((decode, DecodeState::default()));
        self.record_shown = false;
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
        if ui.toggle_value(&mut self.editor_open, "Edit").clicked() {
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
        match self
            .stepper
            .ui(ui, palette, &self.navigation, &decoded, &window)
        {
            Some(Go::Annotation { id, span }) => {
                self.navigation.select_id(&id);
                self.state.note = Some(id);
                self.keep_window = false;
                self.focus_span(span);
            }
            Some(Go::Item(step)) => {
                if let Some((decode, state)) = &mut self.decode {
                    decode.step(state, step);
                }
            }
            None => {}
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
        self.viewer
            .failure()
            .or_else(|| self.navigation_problem.clone())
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
    pub fn sidecar_path(&self) -> Option<&Path> {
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
        if self.traces.is_empty() && self.lanes.is_empty() {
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
            .id_salt(&self.path)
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
                let mut graph =
                    Graph::traces(&self.viewer, &mut self.state, palette, &mut self.traces)
                        .lanes(&self.lanes)
                        .order(&self.order)
                        .cursors(&mut self.cursors)
                        .press(press)
                        .motion(escapement_tickwave_desktop::motion(ui.ctx()))
                        .value_gestures(!self.fitted);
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
                if let Some(shown) = Graph::shown(&response) {
                    scroll_names(ui, &shown);
                    // A note clicked: the stepper takes its kind and place, as the web view's, and
                    // the Annotations panel shows it.
                    if let Some(note) = &shown.clicked_note {
                        self.stepper.show(&self.navigation, &note.id);
                        self.navigation.select_id(&note.id);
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
        if has_trace {
            ui.add(Strip::new(&self.viewer, &mut self.state, palette).height(STRIP_HEIGHT));
        }
        self.cursor_readout(ui, palette, readout_height, most);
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
        // Whether `copied` will hold a line: the cursor line needs A, and with A unplaced the
        // panel's only line is the selection's.
        let copyable = a.is_some() || (open && self.state.selection.is_some());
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
            for (name, ticks, width) in
                [("A", a, width), ("B", b, width), ("Δt", delta, 2.0 * width)]
            {
                let time = ticks.map_or_else(
                    || NONE.into(),
                    |ticks| match name {
                        "Δt" => self.delta(ticks),
                        _ => format_interval(ticks, self.timebase, self.cursor_step),
                    },
                );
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
                if a.is_none() {
                    label.on_hover_text("Click the plot to place A, then B");
                }
            }
            if ui
                .add_enabled(
                    a.is_some() || self.state.selection.is_some(),
                    egui::Button::new("Clear").min_size(egui::vec2(button_width, height)),
                )
                .on_hover_text("Clear cursors and selection")
                .clicked()
            {
                self.cursors.clear();
                self.state.selection = None;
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
        measurements.update(ui.ctx(), &self.viewer, &shown);
        if copy {
            ui.ctx().copy_text(self.copied(&measurements, &shown));
        }
        if let Some(rect) = panel.filter(|_| measurements.open) {
            let mut panel = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("measurements")
                    .max_rect(rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            panel.shrink_clip_rect(rect);
            measurements.show(&mut panel, palette, &shown, most);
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
    use super::*;
    use crate::lines::WAITING;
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
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let size = egui::vec2(1000.0, 700.0);
        let mut capture = Capture::open(&ctx, recording, Some(sidecar)).unwrap();
        assert_eq!(capture.annotation_failure(), None);
        drawn(&mut capture, &ctx, size, vec![]);
        let nodes = drawn(&mut capture, &ctx, size, vec![]);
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
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let size = egui::vec2(1000.0, 700.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        let names = |capture: &Capture, of: &[usize]| -> Vec<String> {
            of.iter()
                .map(|&c| capture.channels[c].name.clone())
                .collect()
        };
        assert_eq!(names(&capture, &capture.lanes), ["V", "D", "E", "P", "Q"]);
        let nodes = drawn(&mut capture, &ctx, size, vec![]);
        let (_, menu) = (nodes.iter())
            .find(|(l, _)| l == "Channels")
            .expect("the Channels menu");
        for events in click(menu.center()) {
            drawn(&mut capture, &ctx, size, events);
        }
        let nodes = drawn(&mut capture, &ctx, size, vec![]);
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
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let size = egui::vec2(1000.0, 700.0);
        let mut capture = Capture::open(&ctx, fixture("energy.tickwave"), Some(sidecar)).unwrap();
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
        let nodes = drawn(&mut capture, &ctx, size, vec![]);
        for events in click(at(&nodes, "Channels").center()) {
            drawn(&mut capture, &ctx, size, events);
        }
        let nodes = drawn(&mut capture, &ctx, size, vec![]);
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
        let ctx = egui::Context::default();
        let size = egui::vec2(1000.0, 700.0);
        let mut capture = energy(&ctx, size);
        let shown = capture.state.window.clone();
        let palette = Palette::from_visuals(&ctx.style_of(egui::Theme::Light).visuals);
        let mut text = String::from("ready");
        let mut frame = |capture: &mut Capture, pressed: bool, focus: bool| {
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            if pressed {
                input.events.push(home());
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

    /// A frame as the app draws one, on a screen `size` points: the annotations' reading taken in,
    /// the toolbar, the capture, then Home.
    fn frame(
        capture: &mut Capture,
        ctx: &egui::Context,
        size: egui::Vec2,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let palette = Palette::from_visuals(&ctx.style_of(egui::Theme::Light).visuals);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        capture.poll_navigation();
        ctx.run_ui(input, |ui| {
            ui.horizontal_wrapped(|ui| capture.controls(ui, &palette));
            capture.show(ui, &palette);
            capture.home(ui.ctx());
        })
    }

    /// A frame as `frame` draws one. Returns the AccessKit nodes it gave with labels, and their
    /// bounds.
    fn drawn(
        capture: &mut Capture,
        ctx: &egui::Context,
        size: egui::Vec2,
        events: Vec<egui::Event>,
    ) -> Vec<(String, egui::Rect)> {
        let output = frame(capture, ctx, size, events);
        let labelled = labelled(&output);
        output.drop_without_applying_deltas();
        labelled
    }

    /// The AccessKit nodes `output` gave with labels, or a label's text, and their bounds.
    fn labelled(output: &egui::FullOutput) -> Vec<(String, egui::Rect)> {
        let nodes = output.platform_output.accesskit_update.as_ref();
        nodes.map_or(vec![], |update| {
            (update.nodes.iter())
                .filter_map(|(_, node)| {
                    let text = (node.role() == egui::accesskit::Role::Label)
                        .then(|| node.value())
                        .flatten();
                    let label = node.label().or(text)?;
                    let b = node.bounds()?;
                    let rect = egui::Rect::from_min_max(
                        egui::pos2(b.x0 as f32, b.y0 as f32),
                        egui::pos2(b.x1 as f32, b.y1 as f32),
                    );
                    Some((label.to_owned(), rect))
                })
                .collect()
        })
    }

    /// The View menu's items do what their keys do on the plot: Zoom in zooms the window by 1.6
    /// about its middle, and Fit the whole capture shows it whole, each trace at its whole range.
    #[test]
    fn the_view_menus_items_do_what_their_keys_do() {
        let ctx = egui::Context::default();
        let size = egui::vec2(1000.0, 700.0);
        let mut capture = energy(&ctx, size);
        let take = |capture: &mut Capture, item: &str| {
            for label in ["View", item] {
                let nodes = drawn(capture, &ctx, size, vec![]);
                let (_, at) = (nodes.iter())
                    .find(|(l, _)| l.starts_with(label))
                    .unwrap_or_else(|| panic!("{label} in {nodes:?}"));
                for events in click(at.center()) {
                    drawn(capture, &ctx, size, events);
                }
            }
            drawn(capture, &ctx, size, vec![]);
        };
        take(&mut capture, "Zoom in");
        let Window::At(w) = capture.state.window.clone() else {
            panic!("zoomed in: {:?}", capture.state.window);
        };
        let by = (1920000 - 480000) as f64 / (w.end - w.start) as f64;
        assert!((by / 1.6 - 1.0).abs() < 1e-6, "in by {by}");
        assert!(
            (w.start + w.end - 480000 - 1920000).abs() <= 2,
            "about the middle: {w:?}"
        );
        take(&mut capture, "Fit the whole capture");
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

    /// The energy fixture opened over 0.48 s to 1.92 s and drawn until its answer has landed.
    fn energy(ctx: &egui::Context, size: egui::Vec2) -> Capture {
        let recording = PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/fixtures/energy.tickwave"
        ));
        ctx.enable_accesskit();
        let mut capture = Capture::open(ctx, recording, None).unwrap();
        capture.state.window = Window::At(480000..1920000);
        let deadline = Instant::now() + Duration::from_secs(5);
        while capture.viewer.answer().is_none() || capture.viewer.busy() {
            assert!(Instant::now() < deadline, "no answer");
            drawn(&mut capture, ctx, size, vec![]);
            std::thread::sleep(Duration::from_millis(10));
        }
        capture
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
        let fixture = |name: &str| {
            PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fixtures")).join(name)
        };
        let opened = [
            (fixture("identify-swd.tickwave"), None, 2),
            (fixture("energy.tickwave"), Some(verge), 4),
        ];
        for (recording, sidecar, handles) in opened {
            let ctx = egui::Context::default();
            escapement_tickwave_desktop::install(&ctx);
            ctx.enable_accesskit();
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
                    ui.horizontal_wrapped(|ui| capture.controls(ui, &palette));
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
                frame(&mut capture, vec![tab()]).drop_without_applying_deltas();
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
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let size = egui::vec2(1000.0, 700.0);
        let mut capture = energy(&ctx, size);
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
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let size = egui::vec2(1400.0, 900.0);
        let labels = |name: &str, a: i64| {
            let mut capture = Capture::open(&ctx, fixture(name), None).unwrap();
            capture.measurements.open = true;
            capture.cursors.place_at(a);
            settled(&mut capture, &ctx, size);
            let nodes = drawn(&mut capture, &ctx, size, vec![]);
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

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fixtures")).join(name)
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

    /// Frames until the stepper has read the catalog as it stands; the nodes the last gave.
    fn catalogued(
        capture: &mut Capture,
        ctx: &egui::Context,
        size: egui::Vec2,
    ) -> Vec<(String, egui::Rect)> {
        let t = Instant::now();
        while !capture.stepper.ready(&capture.navigation) {
            assert!(t.elapsed() < Duration::from_secs(20), "the catalog read");
            drawn(capture, ctx, size, vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        drawn(capture, ctx, size, vec![]);
        drawn(capture, ctx, size, vec![])
    }

    /// The stepper on identify-swd with its sidecar starts on the first annotation's kind, `wait`,
    /// from no place: "– of 16". Its › goes to the first WAIT, "1 of 16", the window round it and
    /// its note focused.
    #[test]
    fn the_stepper_starts_on_the_first_kind_and_steps_from_no_place() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, fixture("identify-swd.tickwave"), None).unwrap();
        assert_eq!(capture.annotation_failure(), None);
        let nodes = catalogued(&mut capture, &ctx, size);
        assert_eq!(capture.stepper.kind(), (Some("wait"), false));
        assert_eq!(count(&nodes), "\u{2013} of 16");
        for events in click(at(&nodes, "\u{203a}").center()) {
            drawn(&mut capture, &ctx, size, events);
        }
        let nodes = drawn(&mut capture, &ctx, size, vec![]);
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
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, fixture("identify-swd.tickwave"), None).unwrap();
        capture.state.window = Window::At(376_600_000..377_200_000);
        catalogued(&mut capture, &ctx, size);
        let out = frame(&mut capture, &ctx, size, vec![]);
        let note = text_at(&out, "Attaching");
        out.drop_without_applying_deltas();
        let note = note.expect("the attach note drawn");
        for events in click(note) {
            drawn(&mut capture, &ctx, size, events);
        }
        let nodes = drawn(&mut capture, &ctx, size, vec![]);
        assert_eq!(capture.stepper.kind(), (Some("attach"), false));
        assert_eq!(count(&nodes), "1 of 1");
    }

    /// A frame's labelled nodes and the focused node's label.
    type Seen = (Vec<(String, egui::Rect)>, Option<String>);

    /// The desktop face's frames, as the app draws them: the annotations' reading taken in, the
    /// toolbar, the capture, Home and the focus ring. Each gives the labelled nodes, a dropdown's
    /// value as a node of its own labelled "{label}: {value}", and the focused node's label.
    fn desktop(path: PathBuf) -> (Capture, impl FnMut(&mut Capture, Vec<egui::Event>) -> Seen) {
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let palette = Palette::from(&escapement_tickwave_desktop::DAY);
        let size = egui::vec2(1600.0, 900.0);
        let capture = Capture::open(&ctx, path, None).unwrap();
        let frame = move |capture: &mut Capture, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events,
                ..Default::default()
            };
            capture.poll_navigation();
            let out = ctx.run_ui(input, |ui| {
                ui.horizontal_wrapped(|ui| capture.controls(ui, &palette));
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
                    let rect = egui::Rect::from_min_max(
                        egui::pos2(b.x0 as f32, b.y0 as f32),
                        egui::pos2(b.x1 as f32, b.y1 as f32),
                    );
                    nodes.push((format!("{label}: {value}"), rect));
                }
            }
            let focused = (update.nodes.iter())
                .find(|(id, _)| *id == update.focus)
                .and_then(|(_, n)| n.label().map(str::to_owned));
            out.drop_without_applying_deltas();
            (nodes, focused)
        };
        (capture, frame)
    }

    /// Nothing in the stepper moves, in the desktop face: the dropdown, ‹, the count and › hold
    /// their places from the first frame through "– of 16", "16 of 16" and another kind's
    /// "1 of 1".
    #[test]
    fn the_stepper_holds_its_places() {
        let (mut capture, mut frame) = desktop(fixture("identify-swd.tickwave"));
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
        let (first, _) = frame(&mut capture, vec![]);
        let held = places(&first);
        let mut counts = vec![];
        let seen = |nodes: &[(String, egui::Rect)], counts: &mut Vec<String>| {
            assert_eq!(places(nodes), held, "at {}", count(nodes));
            counts.push(count(nodes));
        };
        seen(&first, &mut counts);
        let t = Instant::now();
        while !capture.stepper.ready(&capture.navigation) {
            assert!(t.elapsed() < Duration::from_secs(20), "the catalog read");
            frame(&mut capture, vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        let (nodes, _) = frame(&mut capture, vec![]);
        seen(&nodes, &mut counts);
        for events in click(at(&nodes, "\u{2039}").center()) {
            frame(&mut capture, events);
        }
        let (nodes, _) = frame(&mut capture, vec![]);
        seen(&nodes, &mut counts);
        capture.stepper.show(&capture.navigation, "attach");
        let (nodes, _) = frame(&mut capture, vec![]);
        seen(&nodes, &mut counts);
        assert_eq!(
            counts[counts.len() - 3..],
            ["\u{2013} of 16", "16 of 16", "1 of 1"]
        );
    }

    /// Presses `key` until the focus is on the node labelled `on`, as `desktop`'s `frame` draws.
    fn focus_on(
        capture: &mut Capture,
        frame: &mut impl FnMut(&mut Capture, Vec<egui::Event>) -> Seen,
        key: egui::Event,
        on: &str,
    ) {
        for _ in 0..40 {
            frame(capture, vec![key.clone()]);
            if frame(capture, vec![]).1.as_deref() == Some(on) {
                return;
            }
        }
        panic!("{on} never focused");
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
        let (mut capture, mut frame) = desktop(recording);
        let t = Instant::now();
        while !capture.stepper.ready(&capture.navigation) {
            assert!(t.elapsed() < Duration::from_secs(20), "the catalog read");
            frame(&mut capture, vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        let places = |nodes: &[(String, egui::Rect)]| -> Vec<(f32, f32)> {
            ["Step through", "\u{2039}", "\u{203a}"]
                .iter()
                .map(|l| at(nodes, l))
                .map(|r| (r.left(), r.right()))
                .collect()
        };
        let (nodes, _) = frame(&mut capture, vec![]);
        assert_eq!(capture.stepper.kind(), (Some("a"), false));
        let short = places(&nodes);
        capture.stepper.show(&capture.navigation, "long");
        let (nodes, _) = frame(&mut capture, vec![]);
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
        let (mut capture, mut frame) = desktop(fixture("identify-swd.tickwave"));
        let t = Instant::now();
        while !capture.stepper.ready(&capture.navigation) {
            assert!(t.elapsed() < Duration::from_secs(20), "the catalog read");
            frame(&mut capture, vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        focus_on(&mut capture, &mut frame, tab(), "\u{203a}");
        for _ in 0..2 {
            frame(&mut capture, vec![pressed(egui::Key::Enter)]);
            frame(&mut capture, vec![]);
        }
        let (nodes, _) = frame(&mut capture, vec![]);
        assert_eq!(count(&nodes), "2 of 16");
        let back = egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::SHIFT,
        };
        focus_on(&mut capture, &mut frame, back, "\u{2039}");
        frame(&mut capture, vec![pressed(egui::Key::Enter)]);
        frame(&mut capture, vec![]);
        let (nodes, focused) = frame(&mut capture, vec![]);
        assert_eq!(count(&nodes), "1 of 16");
        assert_eq!(focused.as_deref(), Some("Step through"));
    }

    /// A frame as the app draws one: the toolbar, the sidecar's problems, the Annotations panel,
    /// the capture.
    fn whole_output(
        capture: &mut Capture,
        ctx: &egui::Context,
        size: egui::Vec2,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let palette = Palette::from_visuals(&ctx.style_of(egui::Theme::Light).visuals);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        annotation_edit::tests::as_frame(|| {
            capture.poll_navigation();
            ctx.run_ui(input, |ui| {
                ui.horizontal_wrapped(|ui| capture.controls(ui, &palette));
                capture.sidecar_problems(ui);
                capture.editor_panel(ui, None, &palette);
                capture.annotation_panel(ui, &palette);
                capture.show(ui, &palette);
            })
        })
    }

    /// A frame as `whole_output` draws one. Returns the labelled nodes.
    fn whole(
        capture: &mut Capture,
        ctx: &egui::Context,
        size: egui::Vec2,
        events: Vec<egui::Event>,
    ) -> Vec<(String, egui::Rect)> {
        let output = whole_output(capture, ctx, size, events);
        let nodes = labelled(&output);
        output.drop_without_applying_deltas();
        nodes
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
                    "the TOML file: \"tickwave-annotations/1.2\" is newer than this reader, \
                     which leaves out chart",
                ][..],
            ),
        ];
        for (name, line, listed) in cases {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let size = egui::vec2(1600.0, 900.0);
            let mut capture = Capture::open(&ctx, fixture(name), None).unwrap();
            assert_eq!(capture.left_out_line(), None, "{name} before the catalog");
            catalogued(&mut capture, &ctx, size);
            assert_eq!(capture.left_out_line().as_deref(), Some(line), "{name}");
            capture.navigation.open = true;
            whole(&mut capture, &ctx, size, vec![]);
            let labels = heard(&whole(&mut capture, &ctx, size, vec![]));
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
        let ctx = egui::Context::default();
        // The desktop face, whose Close is taller than the lead: the box cut its list off in it.
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        assert_eq!(capture.failure(), None, "no toolbar notice");
        let nodes = whole(&mut capture, &ctx, size, vec![]);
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
            whole(&mut capture, &ctx, size, vec![]);
        }
        // The lines drawn, each with its bounds and clip, taken before the output drops:
        // dropped as a failing assertion unwinds, an output that carries texture changes aborts
        // the run.
        let out = whole_output(&mut capture, &ctx, size, vec![]);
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
        for events in click(at(&nodes, "Close").center()) {
            whole(&mut capture, &ctx, size, events);
        }
        let labels = heard(&whole(&mut capture, &ctx, size, vec![]));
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

    /// Edit pressed, and frames until the editor has read the sidecar.
    fn edit(capture: &mut Capture, ctx: &egui::Context, size: egui::Vec2) {
        press(capture, ctx, size, "Edit");
        let t = Instant::now();
        while capture.editing.document().is_none() {
            assert!(t.elapsed() < Duration::from_secs(20), "the sidecar read");
            whole(capture, ctx, size, vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        whole(capture, ctx, size, vec![]);
    }

    /// Clicks the node labelled `label`, a frame for each of the click's events.
    fn press(capture: &mut Capture, ctx: &egui::Context, size: egui::Vec2, label: &str) {
        let nodes = whole(capture, ctx, size, vec![]);
        for events in click(at(&nodes, label).center()) {
            whole(capture, ctx, size, events);
        }
    }

    /// The editor list's row of annotation `id`: its words start with the id.
    fn row_of(nodes: &[(String, egui::Rect)], id: &str) -> Option<egui::Rect> {
        let (dot, comma) = (format!("{id} · "), format!("{id}, "));
        (nodes.iter())
            .find(|(l, _)| l == id || l.starts_with(&dot) || l.starts_with(&comma))
            .map(|(_, r)| *r)
    }

    /// The editor list's row of `id`, brought into the window: the editor's body turned to its
    /// foot first, so the whole list is in the window, then the list to its top and down a row at
    /// a time until the row is. The nodes of the frame it shows in.
    fn show_row(
        capture: &mut Capture,
        ctx: &egui::Context,
        size: egui::Vec2,
        id: &str,
    ) -> (egui::Rect, Vec<(String, egui::Rect)>) {
        let body = egui::pos2(size.x - EDITOR_WIDTH / 2.0, 150.0);
        for _ in 0..4 {
            turn(capture, ctx, size, body, -400.0);
        }
        let list = egui::pos2(size.x - 200.0, size.y - 30.0);
        turn(capture, ctx, size, list, 100_000.0);
        for _ in 0..200 {
            let nodes = whole(capture, ctx, size, vec![]);
            if let Some(r) = row_of(&nodes, id).filter(|r| r.bottom() <= size.y) {
                return (r, nodes);
            }
            turn(capture, ctx, size, list, -30.0);
        }
        let nodes = whole(capture, ctx, size, vec![]);
        panic!("{id}'s row never in the window: {nodes:?}");
    }

    /// Clicks the editor list's row of `id`, brought into the window first.
    fn press_row(capture: &mut Capture, ctx: &egui::Context, size: egui::Vec2, id: &str) {
        let (r, _) = show_row(capture, ctx, size, id);
        for events in click(r.center()) {
            whole(capture, ctx, size, events);
        }
    }

    /// The wheel turned `by` points over `at`, and the frames that ease it.
    fn turn(capture: &mut Capture, ctx: &egui::Context, size: egui::Vec2, at: egui::Pos2, by: f32) {
        let turn = vec![
            egui::Event::PointerMoved(at),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, by),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        whole(capture, ctx, size, turn);
        for _ in 0..30 {
            whole(capture, ctx, size, vec![]);
        }
    }

    /// Frames until the document has taken in what its worker did.
    fn landed(capture: &mut Capture, ctx: &egui::Context, size: egui::Vec2) {
        let t = Instant::now();
        loop {
            let nodes = whole(capture, ctx, size, vec![]);
            if !heard(&nodes).iter().any(|l| l == "Working…") {
                return;
            }
            assert!(t.elapsed() < Duration::from_secs(20), "the change landed");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// The ids of the notes the graph's answer holds in its window: the lane's page.
    fn lane_ids(capture: &Capture) -> Vec<String> {
        let answer = capture.viewer.answer();
        (answer.iter())
            .flat_map(|a| a.markers.window.entries.iter())
            .map(|m| m.annotation.id.clone())
            .collect()
    }

    /// Frames until the lane's page holds `id`, or no longer does.
    fn lane_holds(
        capture: &mut Capture,
        ctx: &egui::Context,
        size: egui::Vec2,
        id: &str,
        holds: bool,
    ) {
        let t = Instant::now();
        while lane_ids(capture).iter().any(|i| i == id) != holds {
            assert!(
                t.elapsed() < Duration::from_secs(20),
                "{id} in the lane {holds}: {:?}",
                lane_ids(capture)
            );
            whole(capture, ctx, size, vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Frames until the catalog the stepper and the Annotations panel read holds `id`: read
    /// again after the change, a decoded alias resolved.
    fn catalog_holds(capture: &mut Capture, ctx: &egui::Context, size: egui::Vec2, id: &str) {
        let t = Instant::now();
        loop {
            let marks = capture.navigation.marks();
            let held = marks.is_some_and(|m| {
                m.markers.iter().any(|m| m.id == id)
                    || m.aliases.iter().any(|(_, a)| a.id == id && a.end.is_some())
            });
            if held {
                return;
            }
            assert!(t.elapsed() < Duration::from_secs(20), "{id} in the catalog");
            whole(capture, ctx, size, vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// An alias of a decoded item added in the editor resolves: the decode binds again, as it
    /// binds a sidecar's aliases only as it starts.
    #[test]
    fn an_alias_added_binds_the_decode_again() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("decoding.bundle.tickwave");
        fs::copy(fixture("decoding.bundle.tickwave"), &recording).unwrap();
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        capture.state.window = Window::At(377_000_000..377_600_000);
        edit(&mut capture, &ctx, size);
        capture.state.selection = Some(377_200_000..377_300_000);
        press(&mut capture, &ctx, size, "New annotation");
        let nodes = whole(&mut capture, &ctx, size, vec![]);
        let reference = at(&nodes, "Reference");
        let field = egui::pos2(reference.right() + 120.0, reference.center().y);
        for events in click(field) {
            whole(&mut capture, &ctx, size, events);
        }
        let typed = egui::Event::Text("wire/transfer/377230978".into());
        whole(&mut capture, &ctx, size, vec![typed]);
        press(&mut capture, &ctx, size, "Add");
        landed(&mut capture, &ctx, size);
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
            whole(&mut capture, &ctx, size, vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// An alias the decode resolved stays resolved through a change that leaves the aliases as
    /// they were: the decode, which says what changed only once, isn't started again, and the
    /// catalog read again takes what it said from the one before.
    #[test]
    fn a_resolved_alias_stays_resolved_through_a_reload() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("decoding.bundle.tickwave");
        fs::copy(fixture("decoding.bundle.tickwave"), &recording).unwrap();
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        capture.state.window = Window::At(377_000_000..377_600_000);
        let resolved = |capture: &Capture| {
            let marks = capture.navigation.marks();
            (marks.iter().flat_map(|m| &m.aliases))
                .any(|(_, a)| a.id == "first-read" && a.end.is_some())
        };
        let t = Instant::now();
        while !resolved(&capture) {
            assert!(t.elapsed() < Duration::from_secs(20), "first-read resolved");
            whole(&mut capture, &ctx, size, vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        edit(&mut capture, &ctx, size);
        capture.state.selection = Some(377_200_000..377_300_000);
        press(&mut capture, &ctx, size, "New annotation");
        press(&mut capture, &ctx, size, "Add");
        landed(&mut capture, &ctx, size);
        catalog_holds(&mut capture, &ctx, size, "annotation");
        for _ in 0..10 {
            whole(&mut capture, &ctx, size, vec![]);
        }
        assert!(resolved(&capture), "first-read after the reload");
    }

    /// An alias whose reference an edit changes to an item no decode holds keeps no place of the
    /// item it cited before, in any frame from the one that reads the catalog again: the decode
    /// bound again says where the new one is.
    #[test]
    fn an_alias_whose_reference_changed_waits_and_keeps_no_old_place() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("decoding.bundle.tickwave");
        fs::copy(fixture("decoding.bundle.tickwave"), &recording).unwrap();
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        capture.state.window = Window::At(377_000_000..377_600_000);
        let t = Instant::now();
        let current = Some((Look::Current, 377_094_557));
        while capture.navigation.alias("first-read").and_then(|a| a.1) != current {
            assert!(t.elapsed() < Duration::from_secs(20), "first-read resolved");
            whole(&mut capture, &ctx, size, vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        let (old, _) = capture.navigation.alias("first-read").unwrap();
        assert_eq!(old, "wire/transfer/377095057");
        capture.navigation.select_id("first-read");
        edit(&mut capture, &ctx, size);
        let nodes = whole(&mut capture, &ctx, size, vec![]);
        let reference = at(&nodes, "Reference");
        for events in click(egui::pos2(reference.right() + 120.0, reference.center().y)) {
            whole(&mut capture, &ctx, size, events);
        }
        let all = egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        };
        whole(&mut capture, &ctx, size, vec![all]);
        let typed = egui::Event::Text("wire/transfer/1".into());
        whole(&mut capture, &ctx, size, vec![typed]);
        press(&mut capture, &ctx, size, "Apply");
        landed(&mut capture, &ctx, size);
        let t = Instant::now();
        while capture.navigation.alias("first-read").map(|a| a.0) != Some("wire/transfer/1") {
            assert!(
                t.elapsed() < Duration::from_secs(20),
                "the catalog read again"
            );
            whole(&mut capture, &ctx, size, vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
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
            whole(&mut capture, &ctx, size, vec![]);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// A node's role, words, whether it is off, and where.
    struct Node {
        role: egui::accesskit::Role,
        label: String,
        value: String,
        off: bool,
        rect: egui::Rect,
    }

    fn nodes_of(output: &egui::FullOutput) -> Vec<Node> {
        let update = output.platform_output.accesskit_update.as_ref().unwrap();
        (update.nodes.iter())
            .filter_map(|(_, n)| {
                let b = n.bounds()?;
                Some(Node {
                    role: n.role(),
                    label: n.label().unwrap_or_default().replace('\u{a0}', " "),
                    value: n.value().unwrap_or_default().replace('\u{a0}', " "),
                    off: n.is_disabled(),
                    rect: egui::Rect::from_min_max(
                        egui::pos2(b.x0 as f32, b.y0 as f32),
                        egui::pos2(b.x1 as f32, b.y1 as f32),
                    ),
                })
            })
            .collect()
    }

    /// A frame's nodes and the text it drew, each with where, the frame's output dropped first:
    /// dropped as a failing assertion unwinds, an output that carries texture changes panics and
    /// aborts the run.
    fn seen(
        capture: &mut Capture,
        ctx: &egui::Context,
        size: egui::Vec2,
    ) -> (Vec<Node>, Vec<(String, egui::Rect)>) {
        let out = whole_output(capture, ctx, size, vec![]);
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

    /// The form's title: the strong label over its Add or Apply.
    fn title(capture: &mut Capture, ctx: &egui::Context, size: egui::Vec2) -> String {
        let out = whole_output(capture, ctx, size, vec![]);
        let nodes = nodes_of(&out);
        out.drop_without_applying_deltas();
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

    /// Clicks the button `label` names in the ask about the form's changes, not the form's of the
    /// same words.
    fn answer(capture: &mut Capture, ctx: &egui::Context, size: egui::Vec2, label: &str) {
        let nodes = whole(capture, ctx, size, vec![]);
        let ask = *at(&nodes, annotation_edit::ASK);
        let button = (nodes.iter())
            .filter(|(l, r)| l == label && r.top() >= ask.bottom() - 1.0)
            .map(|(_, r)| *r)
            .min_by(|a, b| a.top().total_cmp(&b.top()))
            .unwrap_or_else(|| panic!("{label} in the ask"));
        for events in click(button.center()) {
            whole(capture, ctx, size, events);
        }
    }

    /// Types `text` into the form's field that `label` names, in place of what it holds.
    fn retype(
        capture: &mut Capture,
        ctx: &egui::Context,
        size: egui::Vec2,
        label: &str,
        text: &str,
    ) {
        let at = field(&seen(capture, ctx, size).0, label).rect.center();
        for events in click(at) {
            whole(capture, ctx, size, events);
        }
        whole(
            capture,
            ctx,
            size,
            vec![pressed_with(egui::Key::A, egui::Modifiers::COMMAND)],
        );
        whole(capture, ctx, size, vec![egui::Event::Text(text.into())]);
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
        let (_dir, recording) = identify_copy(true);
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        edit(&mut capture, &ctx, size);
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
        let nodes = whole(&mut capture, &ctx, size, vec![]);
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
        let (_dir, recording) = identify_copy(true);
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        edit(&mut capture, &ctx, size);
        let out = whole_output(&mut capture, &ctx, size, vec![]);
        let nodes = nodes_of(&out);
        out.drop_without_applying_deltas();
        let arrow = |label: &str| (nodes.iter()).find(|n| n.label == label).map(|n| n.off);
        assert_eq!(
            arrow("Move up: first-wait"),
            Some(true),
            "the first can't go up"
        );
        assert_eq!(arrow("Move down: first-wait"), Some(false));
        press(&mut capture, &ctx, size, "Move down: first-wait");
        landed(&mut capture, &ctx, size);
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
        press(&mut capture, &ctx, size, "Move up: first-wait");
        landed(&mut capture, &ctx, size);
        let (attach, first) = order(&capture);
        assert!(first < attach, "and up again");
        // The form follows the annotation it shows as it moves: Apply then changes that one.
        press_row(&mut capture, &ctx, size, "attach");
        press(&mut capture, &ctx, size, "Move up: attach");
        landed(&mut capture, &ctx, size);
        let rows = capture.editing.document().unwrap().rows();
        assert!(rows[0][0].starts_with("attach · "), "{:?}", rows[0]);
        retype(&mut capture, &ctx, size, "Label", "Attaching");
        let nodes = whole(&mut capture, &ctx, size, vec![]);
        let apply = (nodes.iter())
            .filter(|(l, _)| l == "Apply")
            .map(|(_, r)| *r)
            .min_by(|a, b| a.top().total_cmp(&b.top()))
            .unwrap();
        for events in click(apply.center()) {
            whole(&mut capture, &ctx, size, events);
        }
        landed(&mut capture, &ctx, size);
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
        let (_, nodes) = show_row(&mut capture, &ctx, size, "swd/reset/376719436");
        let has = |label: &str| nodes.iter().any(|(l, _)| l == label);
        assert!(
            has("Move up: reset-clock") && has("Move down: reset-clock"),
            "{nodes:?}"
        );
        assert!(!has("Move up: swd/reset/376719436") && !has("Move down: swd/reset/376719436"));
        let last = (seen(&mut capture, &ctx, size).0.into_iter())
            .find(|n| n.label == "Move down: reset-clock");
        assert!(last.unwrap().off, "the last can't go down");
    }

    /// Another annotation picked while the form differs from the one it shows asks first.
    /// Keep editing stays with the changes; Discard drops them and takes the other; Apply applies
    /// them, then takes the other. With the form as it opened, nothing is asked.
    #[test]
    fn picking_another_annotation_asks_first_where_the_form_has_changes() {
        let (_dir, recording) = identify_copy(true);
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        edit(&mut capture, &ctx, size);
        let before = capture.editing.document().unwrap().text().to_owned();
        let asked = |capture: &Capture| capture.editing.document().unwrap().asking();
        // Unchanged: nothing asked.
        press_row(&mut capture, &ctx, size, "attach");
        assert_eq!(title(&mut capture, &ctx, size), "attach");
        press_row(&mut capture, &ctx, size, "dpidr-read");
        assert!(!asked(&capture));
        assert_eq!(title(&mut capture, &ctx, size), "dpidr-read");
        // Keep editing.
        retype(&mut capture, &ctx, size, "Label", "Reading DPIDR");
        press_row(&mut capture, &ctx, size, "attach");
        assert!(asked(&capture));
        let said = heard(&whole(&mut capture, &ctx, size, vec![]));
        assert!(said.iter().any(|l| l == annotation_edit::ASK), "{said:?}");
        answer(&mut capture, &ctx, size, "Keep editing");
        assert!(!asked(&capture));
        assert_eq!(title(&mut capture, &ctx, size), "dpidr-read");
        let nodes = seen(&mut capture, &ctx, size).0;
        assert_eq!(field(&nodes, "Label").value, "Reading DPIDR");
        // Discard.
        press_row(&mut capture, &ctx, size, "attach");
        answer(&mut capture, &ctx, size, "Discard");
        assert_eq!(title(&mut capture, &ctx, size), "attach");
        assert_eq!(capture.editing.document().unwrap().text(), before);
        // Apply.
        retype(&mut capture, &ctx, size, "Label", "Attach");
        press_row(&mut capture, &ctx, size, "first-wait");
        answer(&mut capture, &ctx, size, "Apply");
        landed(&mut capture, &ctx, size);
        let text = capture.editing.document().unwrap().text().to_owned();
        assert!(text.contains("label = \"Attach\"\n"), "{text}");
        assert_eq!(title(&mut capture, &ctx, size), "first-wait");
    }

    /// An alias's span and channels are the annotation's it names, shown with their fields off and
    /// its times in the list's words; the form keeps its height from a span's annotation to an alias.
    #[test]
    fn an_aliass_span_and_channels_are_off_and_the_form_keeps_its_height() {
        let (_dir, recording) = identify_copy(true);
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        edit(&mut capture, &ctx, size);
        let form = |capture: &mut Capture| {
            let out = whole_output(capture, &ctx, size, vec![]);
            let nodes = nodes_of(&out);
            out.drop_without_applying_deltas();
            let f = |label: &str| {
                let n = field(&nodes, label);
                (n.label.clone(), n.value.clone(), n.off)
            };
            let foot = field(&nodes, "Text").rect.bottom();
            ([f("Label"), f("Start"), f("End"), f("Channels")], foot)
        };
        press_row(&mut capture, &ctx, size, "attach");
        let (span, foot) = form(&mut capture);
        assert_eq!(span[1].1, "376.719436 ms");
        assert!(!span[1].2 && !span[2].2 && !span[3].2, "{span:?}");
        assert_eq!(span[3].0, "2 channels");
        press_row(&mut capture, &ctx, size, "first-wait");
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
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        edit(&mut capture, &ctx, size);
        press_row(&mut capture, &ctx, size, "events/ready");
        assert_eq!(title(&mut capture, &ctx, size), "events/ready");
        let out = whole_output(&mut capture, &ctx, size, vec![]);
        let nodes = nodes_of(&out);
        out.drop_without_applying_deltas();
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
        press(&mut capture, &ctx, size, "⋯");
        press(&mut capture, &ctx, size, "Name it");
        assert_eq!(title(&mut capture, &ctx, size), "A name for events/ready");
        let (nodes, texts) = seen(&mut capture, &ctx, size);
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
        let (_dir, recording) = identify_copy(true);
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        edit(&mut capture, &ctx, size);
        capture.state.selection = Some(377_000_000..377_100_000);
        press(&mut capture, &ctx, size, "New annotation");
        let says = |capture: &mut Capture| {
            field(&seen(capture, &ctx, size).0, "Channels")
                .label
                .clone()
        };
        assert_eq!(says(&mut capture), "Every channel");
        press(&mut capture, &ctx, size, "Every channel");
        let tick = |capture: &mut Capture, name: &str| {
            let at = (seen(capture, &ctx, size).0.into_iter())
                .find(|n| n.role == egui::accesskit::Role::CheckBox && n.label == name)
                .unwrap_or_else(|| panic!("{name}'s choice"))
                .rect
                .center();
            for events in click(at) {
                whole(capture, &ctx, size, events);
            }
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
        let (_dir, recording) = identify_copy(true);
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        edit(&mut capture, &ctx, size);
        capture.state.selection = Some(377_000_000..377_100_000);
        press(&mut capture, &ctx, size, "New annotation");
        let kind = |capture: &mut Capture| {
            let out = whole_output(capture, &ctx, size, vec![]);
            let nodes = nodes_of(&out);
            out.drop_without_applying_deltas();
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
        for events in click(field_at.center()) {
            whole(&mut capture, &ctx, size, events);
        }
        whole(
            &mut capture,
            &ctx,
            size,
            vec![egui::Event::Text("wa".into())],
        );
        let (typed, _, offered) = kind(&mut capture);
        assert_eq!(typed, "wa");
        assert_eq!(offered, ["wait"], "the kinds that match");
        let wait = (seen(&mut capture, &ctx, size).0.into_iter())
            .find(|n| n.role == egui::accesskit::Role::Button && n.label == "wait")
            .unwrap()
            .rect;
        for events in click(wait.center()) {
            whole(&mut capture, &ctx, size, events);
        }
        assert_eq!(kind(&mut capture).0, "wait");
        for events in click(field_at.center()) {
            whole(&mut capture, &ctx, size, events);
        }
        whole(
            &mut capture,
            &ctx,
            size,
            vec![pressed_with(egui::Key::A, egui::Modifiers::COMMAND)],
        );
        whole(
            &mut capture,
            &ctx,
            size,
            vec![egui::Event::Text("rese".into())],
        );
        assert_eq!(kind(&mut capture).2, ["reset"]);
        whole(&mut capture, &ctx, size, vec![pressed(egui::Key::Enter)]);
        assert_eq!(kind(&mut capture).0, "reset");
    }

    /// While editing, a note clicked in the lane goes into the form: a generated one read-only.
    /// A row clicked in the list shows its annotation in the plot as a note's click does.
    #[test]
    fn a_notes_click_fills_the_form_and_a_rows_click_shows_it_in_the_plot() {
        let (_dir, recording) = identify_copy(true);
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        capture.state.window = Window::At(377_150_000..377_260_000);
        edit(&mut capture, &ctx, size);
        catalogued(&mut capture, &ctx, size);
        let out = whole_output(&mut capture, &ctx, size, vec![]);
        let note = text_at(&out, "ABORT write");
        out.drop_without_applying_deltas();
        let note = note.expect("a generated note drawn");
        for events in click(note) {
            whole(&mut capture, &ctx, size, events);
        }
        let id = title(&mut capture, &ctx, size);
        assert!(id.starts_with("swd/write/"), "{id}");
        press_row(&mut capture, &ctx, size, "attach");
        for _ in 0..5 {
            whole(&mut capture, &ctx, size, vec![]);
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
        let (_dir, recording) = identify_copy(true);
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1400.0, 900.0);
        let mut capture = Capture::open(&ctx, recording.clone(), None).unwrap();
        assert!(capture.decode.is_none());
        press(&mut capture, &ctx, size, "Decoders");
        press(&mut capture, &ctx, size, "Add decoder…");
        let t = Instant::now();
        while !heard(&whole(&mut capture, &ctx, size, vec![]))
            .iter()
            .any(|l| l == "SWD")
        {
            assert!(t.elapsed() < Duration::from_secs(20), "the dialog");
            std::thread::sleep(Duration::from_millis(2));
        }
        press(&mut capture, &ctx, size, "SWD");
        press(&mut capture, &ctx, size, "Save");
        // The dialog binds the change in place: no decode starts.
        let starts = capture.starts;
        let t = Instant::now();
        let text = loop {
            whole(&mut capture, &ctx, size, vec![]);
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
        landed(&mut capture, &ctx, size);
        let tables = capture.viewer.recording(|r| r.analyses().unwrap().0);
        assert_eq!(tables.len(), 1, "the viewer reads them");
        assert_eq!(tables[0].decoder, "swd");
        let opens = opened_with(&recording).len();
        for _ in 0..30 {
            whole(&mut capture, &ctx, size, vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(opened_with(&recording).len(), opens, "nor opened again");
        assert_eq!(capture.starts, starts, "not started again");
        let (decode, _) = capture.decode.as_ref().unwrap();
        assert_eq!(decode.recipe(), capture.recipe);
        assert_eq!(capture.save_state().as_deref(), Some("Changes not saved"));
    }

    /// The decode of none, its dialog's SWD added and saved: a decoder change the sidecar takes.
    fn add_swd(capture: &mut Capture, ctx: &egui::Context, size: egui::Vec2) {
        press(capture, ctx, size, "Decoders");
        press(capture, ctx, size, "Add decoder…");
        let t = Instant::now();
        while !heard(&whole(capture, ctx, size, vec![]))
            .iter()
            .any(|l| l == "SWD")
        {
            assert!(t.elapsed() < Duration::from_secs(20), "the dialog");
            std::thread::sleep(Duration::from_millis(2));
        }
        press(capture, ctx, size, "SWD");
        press(capture, ctx, size, "Save");
    }

    /// Decoders that can't be written as tables are refused as a change the file can't take:
    /// the sidecar is read first, nothing is written, and with the editor closed the toolbar says
    /// why. No recipe fails `recipe_text` (every setting is a bool, a whole number, a string, a
    /// list of whole numbers or a finite decimal), so the refusal is handed in as the capture
    /// hands it on.
    #[test]
    fn decoders_that_cant_be_written_say_why() {
        let (_dir, recording) = identify_copy(true);
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        assert!(matches!(capture.editing, Editing::Idle));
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
            whole(&mut capture, &ctx, size, vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(!capture.unsaved(), "nothing written");
        edit(&mut capture, &ctx, size);
        let said = heard(&whole(&mut capture, &ctx, size, vec![]));
        assert!(said.iter().any(|l| l == says), "{said:?}");
    }

    /// Discard after a decoder change puts the decoders back with the text: the decode takes the
    /// sidecar's (none here), nothing is unsaved, and nothing is written back.
    #[test]
    fn discarding_a_decoder_change_puts_the_decoders_back() {
        let (_dir, recording) = identify_copy(true);
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1400.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        add_swd(&mut capture, &ctx, size);
        let t = Instant::now();
        while !capture.unsaved() {
            assert!(t.elapsed() < Duration::from_secs(20), "the tables written");
            whole(&mut capture, &ctx, size, vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        edit(&mut capture, &ctx, size);
        press(&mut capture, &ctx, size, "Discard changes…");
        press(&mut capture, &ctx, size, "Discard changes");
        landed(&mut capture, &ctx, size);
        for _ in 0..30 {
            whole(&mut capture, &ctx, size, vec![]);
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
        let (_dir, recording) = identify_copy(true);
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1400.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        edit(&mut capture, &ctx, size);
        let held = annotation_edit::tests::hold(&capture.viewer);
        capture.state.selection = Some(377_000_000..377_100_000);
        press(&mut capture, &ctx, size, "New annotation");
        press(&mut capture, &ctx, size, "Add");
        add_swd(&mut capture, &ctx, size);
        let t = Instant::now();
        while !capture.editing.document().unwrap().queued() {
            assert!(t.elapsed() < Duration::from_secs(20), "the decoders queued");
            whole(&mut capture, &ctx, size, vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        let text = capture.editing.document().unwrap().text().to_owned();
        assert!(
            !text.contains("id = \"annotation\""),
            "the Add still under way"
        );
        drop(held);
        let t = Instant::now();
        let text = loop {
            whole(&mut capture, &ctx, size, vec![]);
            let doc = capture.editing.document().unwrap();
            if doc.text().contains("[[decode]]") && !doc.queued() {
                break doc.text().to_owned();
            }
            assert!(t.elapsed() < Duration::from_secs(20), "both landed");
            std::thread::sleep(Duration::from_millis(2));
        };
        landed(&mut capture, &ctx, size);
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
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1400.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        let t = Instant::now();
        while !capture
            .decode
            .as_ref()
            .is_some_and(|(d, _)| matches!(d.progress(), Progress::Running(_)))
        {
            assert!(t.elapsed() < Duration::from_secs(20), "bound");
            whole(&mut capture, &ctx, size, vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        // The decoders as the sidecar gives them aren't written back: nothing has read it.
        assert!(matches!(capture.editing, Editing::Idle));
        press(&mut capture, &ctx, size, "Decoders");
        press(&mut capture, &ctx, size, "Add decoder…");
        let t = Instant::now();
        while !heard(&whole(&mut capture, &ctx, size, vec![]))
            .iter()
            .any(|l| l == "ADIv5 on SWD")
        {
            assert!(t.elapsed() < Duration::from_secs(20), "the dialog");
            std::thread::sleep(Duration::from_millis(2));
        }
        press(&mut capture, &ctx, size, "ADIv5 on SWD");
        press(&mut capture, &ctx, size, "Save");
        let lead = "The decoders' change can't go into the sidecar: ";
        let t = Instant::now();
        let line = loop {
            whole(&mut capture, &ctx, size, vec![]);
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
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("decoding.bundle.tickwave");
        fs::copy(fixture("decoding.bundle.tickwave"), &recording).unwrap();
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording.clone(), None).unwrap();
        edit(&mut capture, &ctx, size);
        capture.state.selection = Some(377_200_000..377_300_000);
        press(&mut capture, &ctx, size, "New annotation");
        press(&mut capture, &ctx, size, "Add");
        landed(&mut capture, &ctx, size);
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
        let (_dir, recording) = identify_copy(true);
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        catalogued(&mut capture, &ctx, size);
        capture.navigation.open = true;
        capture.navigation.select_id("first-wait");
        // The panel's first row in view: the topmost button under its search field.
        let first = |capture: &mut Capture| {
            use egui::accesskit::Role;
            let out = whole_output(capture, &ctx, size, vec![]);
            let nodes = nodes_of(&out);
            out.drop_without_applying_deltas();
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
            turn(&mut capture, &ctx, size, list, -400.0);
        }
        let away = first(&mut capture);
        assert_ne!(away, shown, "turned");
        edit(&mut capture, &ctx, size);
        capture.state.selection = Some(377_000_000..377_100_000);
        press(&mut capture, &ctx, size, "New annotation");
        press(&mut capture, &ctx, size, "Add");
        landed(&mut capture, &ctx, size);
        catalog_holds(&mut capture, &ctx, size, "annotation");
        for _ in 0..10 {
            whole(&mut capture, &ctx, size, vec![]);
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
        let (_dir, recording) = identify_copy(true);
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        capture.navigation.open = true;
        let closed = heard(&whole(&mut capture, &ctx, size, vec![]));
        assert!(
            !closed.iter().any(|l| l == "Edit annotations"),
            "{closed:?}"
        );
        assert!(
            !closed.iter().any(|l| l == "Edit annotations…"),
            "{closed:?}"
        );
        edit(&mut capture, &ctx, size);
        let nodes = whole(&mut capture, &ctx, size, vec![]);
        let title = at(&nodes, "Edit annotations");
        assert!(
            title.left() > at(&nodes, PLOT).right() - 1.0,
            "beside the plot"
        );
        press(&mut capture, &ctx, size, "Edit");
        let shut = heard(&whole(&mut capture, &ctx, size, vec![]));
        assert!(!shut.iter().any(|l| l == "Edit annotations"), "{shut:?}");
    }

    /// An annotation added shows in the graph's answer, the lane's page holding it, with no save:
    /// the file stays as it was. Discarding takes it out again.
    #[test]
    fn an_applied_change_shows_in_the_lane_without_a_save() {
        let (dir, recording) = identify_copy(true);
        let sidecar = dir.path().join("identify-swd.annotations.toml");
        let before = fs::read_to_string(&sidecar).unwrap();
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        edit(&mut capture, &ctx, size);
        // A window where the lane lays the new note out among the generated ones.
        capture.state.window = Window::At(376_990_000..377_110_000);
        capture.state.selection = Some(377_000_000..377_100_000);
        press(&mut capture, &ctx, size, "New annotation");
        press(&mut capture, &ctx, size, "Add");
        landed(&mut capture, &ctx, size);
        lane_holds(&mut capture, &ctx, size, "annotation", true);
        catalog_holds(&mut capture, &ctx, size, "annotation");
        assert_eq!(fs::read_to_string(&sidecar).unwrap(), before, "no save");
        assert!(capture.unsaved());
        press(&mut capture, &ctx, size, "Discard changes…");
        press(&mut capture, &ctx, size, "Discard changes");
        landed(&mut capture, &ctx, size);
        lane_holds(&mut capture, &ctx, size, "annotation", false);
        assert!(!capture.unsaved());
    }

    /// The viewer reads an applied change on a worker: with the worker held, frames go on and
    /// the lane keeps what it had; let go, the lane takes the change. One reached on the frame's
    /// thread panics in the hold.
    #[test]
    fn annotate_runs_off_the_frame() {
        let (_dir, recording) = identify_copy(true);
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        edit(&mut capture, &ctx, size);
        // A window where the lane lays the new note out among the generated ones.
        capture.state.window = Window::At(376_990_000..377_110_000);
        capture.state.selection = Some(377_000_000..377_100_000);
        let held = annotation_edit::tests::hold(&capture.viewer);
        press(&mut capture, &ctx, size, "New annotation");
        press(&mut capture, &ctx, size, "Add");
        for _ in 0..20 {
            let nodes = whole(&mut capture, &ctx, size, vec![]);
            assert!(heard(&nodes).iter().any(|l| l == "Working…"), "held");
            assert!(!lane_ids(&capture).iter().any(|i| i == "annotation"));
        }
        drop(held);
        landed(&mut capture, &ctx, size);
        lane_holds(&mut capture, &ctx, size, "annotation", true);
    }

    /// Save writes the file and opens nothing again: the window, the cursors, the selection and
    /// the viewer stay as they are.
    #[test]
    fn save_keeps_the_view_and_reopens_nothing() {
        let (dir, recording) = identify_copy(true);
        let sidecar = dir.path().join("identify-swd.annotations.toml");
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        edit(&mut capture, &ctx, size);
        capture.state.selection = Some(377_000_000..377_100_000);
        press(&mut capture, &ctx, size, "New annotation");
        press(&mut capture, &ctx, size, "Add");
        landed(&mut capture, &ctx, size);
        let window = Window::At(376_900_000..377_300_000);
        capture.state.window = window.clone();
        capture.cursors.place_at(377_010_000);
        capture.cursors.place_at(377_020_000);
        capture.state.selection = Some(377_030_000..377_040_000);
        let viewer = Arc::clone(&capture.viewer);
        press(&mut capture, &ctx, size, "Save sidecar");
        landed(&mut capture, &ctx, size);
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
        let (_dir, recording) = identify_copy(true);
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        edit(&mut capture, &ctx, size);
        let times = |capture: &Capture| {
            let doc = capture.editing.document().unwrap();
            doc.draft_times().map(|(s, e)| (s.to_owned(), e.to_owned()))
        };
        press(&mut capture, &ctx, size, "New annotation");
        let said = heard(&whole(&mut capture, &ctx, size, vec![]));
        assert!(
            said.iter().any(|l| l == annotation_edit::NO_SPAN),
            "{said:?}"
        );
        assert_eq!(times(&capture), None, "no form");
        capture.cursors.place_at(377_050_000);
        press(&mut capture, &ctx, size, "New annotation");
        assert_eq!(times(&capture), Some(("377050000".into(), String::new())));
        // The new one untouched, New annotation takes the selection in its place: the button,
        // over the form's title that says the same.
        capture.state.selection = Some(377_000_000..377_100_000);
        let nodes = whole(&mut capture, &ctx, size, vec![]);
        let button = (nodes.iter())
            .filter(|(l, _)| l == "New annotation")
            .map(|(_, r)| *r)
            .min_by(|a, b| a.top().total_cmp(&b.top()))
            .unwrap();
        for events in click(button.center()) {
            whole(&mut capture, &ctx, size, events);
        }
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
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording.clone(), None).unwrap();
        edit(&mut capture, &ctx, size);
        let state = |capture: &mut Capture| {
            // Taken before the output drops: dropped as a failing assertion unwinds, an output
            // that carries texture changes aborts the run.
            let out = whole_output(capture, &ctx, size, vec![]);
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
        press(&mut capture, &ctx, size, "New annotation");
        press(&mut capture, &ctx, size, "Add");
        landed(&mut capture, &ctx, size);
        assert_eq!(
            state(&mut capture).as_deref(),
            Some("New sidecar, not saved yet")
        );
        press(&mut capture, &ctx, size, "Save sidecar");
        landed(&mut capture, &ctx, size);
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
        press(&mut capture, &ctx, size, "New annotation");
        press(&mut capture, &ctx, size, "Add");
        landed(&mut capture, &ctx, size);
        assert_eq!(state(&mut capture).as_deref(), Some("Changes not saved"));
        press(&mut capture, &ctx, size, "Edit");
        assert_eq!(capture.save_state().as_deref(), Some("Changes not saved"));
    }

    /// While the editor is open the lane of notes stays, though the capture has no annotation,
    /// and says so: the web's `EMPTY_LANE`. Closed, the lane goes with nothing to show.
    #[test]
    fn the_lane_stays_while_editing_and_says_when_empty() {
        let (_dir, recording) = identify_copy(false);
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        let words = |capture: &mut Capture| {
            let out = whole_output(capture, &ctx, size, vec![]);
            let said = (out.shapes.iter())
                .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == EMPTY_LANE));
            out.drop_without_applying_deltas();
            said
        };
        for _ in 0..5 {
            assert!(!words(&mut capture), "no lane, the editor closed");
        }
        edit(&mut capture, &ctx, size);
        let t = Instant::now();
        while !words(&mut capture) {
            assert!(t.elapsed() < Duration::from_secs(20), "the lane's words");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Where the first row's handle lies: lower while the lane of notes is laid out over the rows.
    fn first_row(capture: &mut Capture, ctx: &egui::Context, size: egui::Vec2) -> egui::Rect {
        *at(&whole(capture, ctx, size, vec![]), "Height of SWCLK")
    }

    /// A capture opened with no annotation, given one in the editor: once the editor closes, the
    /// lane stays and shows it, as it would for a capture opened with it.
    #[test]
    fn a_lane_given_its_first_note_in_the_editor_stays_once_it_closes() {
        let (_dir, recording) = identify_copy(false);
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        capture.state.window = Window::At(376_990_000..377_110_000);
        let bare = first_row(&mut capture, &ctx, size);
        edit(&mut capture, &ctx, size);
        capture.state.selection = Some(377_000_000..377_100_000);
        press(&mut capture, &ctx, size, "New annotation");
        retype(&mut capture, &ctx, size, "Label", "Idle before the read");
        press(&mut capture, &ctx, size, "Add");
        landed(&mut capture, &ctx, size);
        catalog_holds(&mut capture, &ctx, size, "idle-before-the-read");
        press(&mut capture, &ctx, size, "Edit");
        let drawn = |capture: &mut Capture| {
            let out = whole_output(capture, &ctx, size, vec![]);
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
            first_row(&mut capture, &ctx, size).top() > bare.top(),
            "the lane over the rows"
        );
    }

    /// A capture opened with no annotation, the editor opened and closed with nothing applied:
    /// the lane goes with the editor.
    #[test]
    fn a_lane_never_given_a_note_goes_when_the_editor_closes() {
        let (_dir, recording) = identify_copy(false);
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        catalogued(&mut capture, &ctx, size);
        let bare = first_row(&mut capture, &ctx, size);
        edit(&mut capture, &ctx, size);
        assert!(
            first_row(&mut capture, &ctx, size).top() > bare.top(),
            "the lane while editing"
        );
        press(&mut capture, &ctx, size, "Edit");
        for _ in 0..10 {
            assert_eq!(first_row(&mut capture, &ctx, size), bare, "no lane");
        }
    }

    /// A wheel's turn over `at`, then frames for its scroll to settle.
    fn wheel(capture: &mut Capture, ctx: &egui::Context, size: egui::Vec2, at: egui::Pos2) {
        let turn = vec![
            egui::Event::PointerMoved(at),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -200.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        whole(capture, ctx, size, turn);
        for _ in 0..30 {
            whole(capture, ctx, size, vec![]);
        }
    }

    /// In a short window the editor's body scrolls under its head: the form's last field and the
    /// line saying what went wrong come into the panel, and the head and the state line stay put.
    #[test]
    fn the_editors_body_scrolls_under_its_head() {
        let (_dir, recording) = identify_copy(true);
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 600.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        edit(&mut capture, &ctx, size);
        press_row(&mut capture, &ctx, size, "attach");
        // The body back at its top, the list's row picked.
        let top = egui::pos2(size.x - EDITOR_WIDTH / 2.0, 150.0);
        for _ in 0..4 {
            turn(&mut capture, &ctx, size, top, 400.0);
        }
        // A start that doesn't read: Apply says why, under the form.
        let nodes = whole(&mut capture, &ctx, size, vec![]);
        let start = at(&nodes, "Start");
        assert!(start.bottom() < size.y, "Start in reach: {start:?}");
        for events in click(egui::pos2(start.right() + 120.0, start.center().y)) {
            whole(&mut capture, &ctx, size, events);
        }
        let all = egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        };
        whole(&mut capture, &ctx, size, vec![all]);
        whole(
            &mut capture,
            &ctx,
            size,
            vec![egui::Event::Text("soon".into())],
        );
        press(&mut capture, &ctx, size, "Apply");
        landed(&mut capture, &ctx, size);
        let problem = (capture.editing.document().unwrap().problem())
            .expect("Apply says why")
            .to_owned();
        let nodes = whole(&mut capture, &ctx, size, vec![]);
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
            let nodes = whole(&mut capture, &ctx, size, vec![]);
            if inside(&nodes, "Text") && inside(&nodes, &problem) {
                assert_eq!(*at(&nodes, "Edit annotations"), head, "the head stays");
                return;
            }
            wheel(&mut capture, &ctx, size, body);
        }
        let nodes = whole(&mut capture, &ctx, size, vec![]);
        panic!("Text and {problem:?} never in the panel: {nodes:?}");
    }

    /// While the catalog is read again after a change, the Annotations panel keeps the one it
    /// has: its rows and the annotation selected stay, and so do the details. The new one then
    /// swaps in, the selection kept by id.
    #[test]
    fn the_annotations_panel_keeps_its_catalog_while_it_is_read_again() {
        let (_dir, recording) = identify_copy(true);
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        capture.state.window = Window::At(376_990_000..377_110_000);
        catalogued(&mut capture, &ctx, size);
        capture.navigation.open = true;
        capture.navigation.select_id("attach");
        let title = "Attaching: line reset, select, line reset, then the first read";
        let shown = |capture: &mut Capture| {
            let labels = heard(&whole(capture, &ctx, size, vec![]));
            assert!(
                !labels.iter().any(|l| l == "Reading annotations…"),
                "{labels:?}"
            );
            labels.iter().filter(|l| *l == title).count()
        };
        let rows = shown(&mut capture);
        assert!(rows >= 2, "the row and the details");
        edit(&mut capture, &ctx, size);
        let held = annotation_edit::tests::hold_catalog(&capture.viewer);
        capture.state.selection = Some(377_000_000..377_100_000);
        press(&mut capture, &ctx, size, "New annotation");
        press(&mut capture, &ctx, size, "Add");
        landed(&mut capture, &ctx, size);
        for _ in 0..20 {
            assert_eq!(shown(&mut capture), rows);
            assert_eq!(capture.navigation.selected_id().as_deref(), Some("attach"));
        }
        drop(held);
        catalog_holds(&mut capture, &ctx, size, "annotation");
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
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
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
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        assert_eq!(capture.failure(), None);
        catalogued(&mut capture, &ctx, size);
        let left = Some("1 left out of the annotations".to_owned());
        assert_eq!(capture.status_line(), left);
        edit(&mut capture, &ctx, size);
        capture.state.selection = Some(10_000..20_000);
        press(&mut capture, &ctx, size, "New annotation");
        press(&mut capture, &ctx, size, "Add");
        landed(&mut capture, &ctx, size);
        catalog_holds(&mut capture, &ctx, size, "annotation");
        assert_eq!(capture.status_line(), left, "the editor says it");
        press(&mut capture, &ctx, size, "Edit");
        assert_eq!(capture.status_line().as_deref(), Some("Changes not saved"));
        capture.target = Some(DestinationRequest::Id("annotation".into()));
        assert_eq!(
            capture.status_line().as_deref(),
            Some("Reading annotations…")
        );
        capture.target = None;
        press(&mut capture, &ctx, size, "Edit");
        press(&mut capture, &ctx, size, "Save sidecar");
        landed(&mut capture, &ctx, size);
        press(&mut capture, &ctx, size, "Edit");
        assert!(!capture.unsaved());
        assert_eq!(capture.status_line(), left, "saved: no state words");
    }

    /// New annotation keeps its place as the state line goes from saying nothing to "Changes
    /// not saved".
    #[test]
    fn the_editors_controls_hold_their_place_as_the_state_line_fills() {
        let (_dir, recording) = identify_copy(true);
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        edit(&mut capture, &ctx, size);
        let nodes = whole(&mut capture, &ctx, size, vec![]);
        assert_eq!(capture.save_state(), None, "says nothing");
        let before = *at(&nodes, "New annotation");
        capture.state.selection = Some(377_000_000..377_100_000);
        press(&mut capture, &ctx, size, "New annotation");
        press(&mut capture, &ctx, size, "Add");
        landed(&mut capture, &ctx, size);
        let nodes = whole(&mut capture, &ctx, size, vec![]);
        assert_eq!(capture.save_state().as_deref(), Some("Changes not saved"));
        assert_eq!(*at(&nodes, "New annotation"), before);
    }

    /// The editor keeps its width as its form changes, an alias's, with no span, and a span's,
    /// so the plot beside it doesn't move.
    #[test]
    fn the_plot_holds_its_place_as_the_form_changes() {
        let (_dir, recording) = identify_copy(true);
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        edit(&mut capture, &ctx, size);
        let plot = |capture: &mut Capture| *at(&whole(capture, &ctx, size, vec![]), PLOT);
        let none = plot(&mut capture);
        press_row(&mut capture, &ctx, size, "first-wait");
        let alias = plot(&mut capture);
        press_row(&mut capture, &ctx, size, "attach");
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
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let recording = fixture("identify-swd.tickwave");
        let own = Sidecar::adjacent(&recording);
        let mut shown = Capture::open(&ctx, recording.clone(), None).unwrap();
        catalogued(&mut shown, &ctx, size);
        let mut good = Capture::open(&ctx, recording.clone(), Some(own.clone())).unwrap();
        assert!(!shown.refuse_sidecar(&mut good), "one that opens");
        let mut opened = Capture::open(&ctx, recording, Some(sidecar)).unwrap();
        assert!(shown.refuse_sidecar(&mut opened));
        let nodes = whole(&mut shown, &ctx, size, vec![]);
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
        for events in click(at(&nodes, "Close").center()) {
            whole(&mut shown, &ctx, size, events);
        }
        let nodes = whole(&mut shown, &ctx, size, vec![]);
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
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, fixture("identify-swd.tickwave"), None).unwrap();
        catalogued(&mut capture, &ctx, size);
        capture.navigation.open = true;
        whole(&mut capture, &ctx, size, vec![]);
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
        let select_all = egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        };
        for (id, title, text, reading) in cases {
            // The search field, left of Go: the id typed there leaves the row first in the list.
            let nodes = whole(&mut capture, &ctx, size, vec![]);
            let go = at(&nodes, "Go");
            for events in click(egui::pos2(go.left() - 40.0, go.center().y)) {
                whole(&mut capture, &ctx, size, events);
            }
            whole(&mut capture, &ctx, size, vec![select_all.clone()]);
            whole(&mut capture, &ctx, size, vec![egui::Event::Text(id.into())]);
            let nodes = whole(&mut capture, &ctx, size, vec![]);
            let row = (nodes.iter())
                .filter(|(l, r)| l == title && r.bottom() <= size.y)
                .min_by(|a, b| a.1.left().total_cmp(&b.1.left()))
                .map(|(_, r)| r.center())
                .unwrap_or_else(|| panic!("no row {title} in {nodes:?}"));
            for events in click(row) {
                whole(&mut capture, &ctx, size, events);
            }
            let t = Instant::now();
            let labels = loop {
                let labels = heard(&whole(&mut capture, &ctx, size, vec![]));
                if labels.iter().any(|l| l == reading) {
                    break labels;
                }
                assert!(
                    t.elapsed() < Duration::from_secs(20),
                    "{reading} in {labels:?}"
                );
                std::thread::sleep(Duration::from_millis(2));
            };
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
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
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
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        assert_eq!(capture.failure(), None);
        catalogued(&mut capture, &ctx, size);
        capture.navigation.open = true;
        capture.navigation.select_id("clock");
        let reading = "rate of A: 100.0000 kHz mean of 27 periods";
        let t = Instant::now();
        loop {
            let labels = heard(&whole(&mut capture, &ctx, size, vec![]));
            if labels.iter().any(|l| l == reading) {
                break;
            }
            assert!(
                t.elapsed() < Duration::from_secs(20),
                "{reading} in {labels:?}"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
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
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        capture.measurements.open = true;
        capture.cursors.place_at(span.start);
        capture.cursors.place_at(span.end);
        let lines = settled(&mut capture, &ctx, size);
        let swdio = (lines.iter())
            .find(|l| l.starts_with("SWDIO from A to B"))
            .unwrap_or_else(|| panic!("no SWDIO periods in {lines:?}"));
        let (_, clock) = swdio.split_once(" clock ").expect("a clock");
        let reading = format!("rate of SWDIO: {}", clock.replace('\u{a0}', " "));
        capture.measurements.open = false;
        catalogued(&mut capture, &ctx, size);
        capture.navigation.open = true;
        capture.navigation.select_id("dio");
        let t = Instant::now();
        loop {
            let labels = heard(&whole(&mut capture, &ctx, size, vec![]));
            if labels.contains(&reading) {
                break;
            }
            assert!(
                t.elapsed() < Duration::from_secs(20),
                "{reading} in {labels:?}"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// A decoded item an annotation of the stepper's kind names moves its place there, the kind
    /// kept, as the web view's `namedSelection`: on the decoding bundle, the transfer its
    /// first-read alias names, the alias's kind chosen in the dropdown.
    #[test]
    fn a_named_item_moves_the_steppers_place() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, fixture("decoding.bundle.tickwave"), None).unwrap();
        capture.state.window = Window::At(377_000_000..377_600_000);
        catalogued(&mut capture, &ctx, size);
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
            drawn(&mut capture, &ctx, size, vec![]);
            std::thread::sleep(Duration::from_millis(2));
        };
        let nodes = drawn(&mut capture, &ctx, size, vec![]);
        for events in click(at(&nodes, "Step through").center()) {
            drawn(&mut capture, &ctx, size, events);
        }
        let nodes = drawn(&mut capture, &ctx, size, vec![]);
        for events in click(at(&nodes, &kind).center()) {
            drawn(&mut capture, &ctx, size, events);
        }
        let nodes = drawn(&mut capture, &ctx, size, vec![]);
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
            drawn(&mut capture, &ctx, size, vec![]);
        }
        let mut nodes = drawn(&mut capture, &ctx, size, vec![]);
        while count(&nodes) != "1 of 1" {
            assert!(
                t.elapsed() < Duration::from_secs(20),
                "the place: {}",
                count(&nodes)
            );
            std::thread::sleep(Duration::from_millis(2));
            nodes = drawn(&mut capture, &ctx, size, vec![]);
        }
        assert_eq!(capture.stepper.kind(), (Some(kind.as_str()), false));
    }

    /// A decoded item selected that no annotation of the stepper's kind names takes the dropdown to
    /// the item's kind, its count "–": › steps through the decode (`Decode::step`) to the next
    /// transfer.
    #[test]
    fn a_decoded_items_kind_steps_through_the_decode() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let size = egui::vec2(1600.0, 900.0);
        let mut capture = Capture::open(&ctx, fixture("decoding.bundle.tickwave"), None).unwrap();
        capture.state.window = Window::At(377_000_000..377_600_000);
        catalogued(&mut capture, &ctx, size);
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
            drawn(&mut capture, &ctx, size, vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        while selected(&capture).is_none() {
            assert!(t.elapsed() < Duration::from_secs(20), "the transfer shown");
            drawn(&mut capture, &ctx, size, vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        let nodes = drawn(&mut capture, &ctx, size, vec![]);
        assert!(capture.stepper.kind().1, "on the item's kind");
        assert_eq!(count(&nodes), "\u{2013}");
        for events in click(at(&nodes, "\u{203a}").center()) {
            drawn(&mut capture, &ctx, size, events);
        }
        while selected(&capture).as_deref() == Some("wire/transfer/377095057") {
            assert!(t.elapsed() < Duration::from_secs(20), "the next transfer");
            drawn(&mut capture, &ctx, size, vec![]);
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
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let size = egui::vec2(1400.0, 900.0);
        let mut capture = Capture::open(&ctx, fixture("energy.tickwave"), None).unwrap();
        assert!(capture.decode.is_none());
        let at = |nodes: &[(String, egui::Rect)], label: &str| {
            (nodes.iter())
                .find(|(l, _)| l == label)
                .map(|(_, r)| r.center())
                .unwrap_or_else(|| panic!("{label} in {nodes:?}"))
        };
        let nodes = drawn(&mut capture, &ctx, size, vec![]);
        for events in click(at(&nodes, "Decoders")) {
            drawn(&mut capture, &ctx, size, events);
        }
        let nodes = drawn(&mut capture, &ctx, size, vec![]);
        assert!(
            nodes.iter().all(|(l, _)| l != "Enable decoding"),
            "{nodes:?}"
        );
        for events in click(at(&nodes, "Add decoder…")) {
            drawn(&mut capture, &ctx, size, events);
        }
        assert!(capture.decode.is_some(), "a decode of none");
        let t = Instant::now();
        loop {
            let nodes = drawn(&mut capture, &ctx, size, vec![]);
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

    /// Fixture `name` with the Measurements panel open, A and B placed at `cursors` and `selected`
    /// selected.
    fn measured(
        ctx: &egui::Context,
        name: &str,
        cursors: [i64; 2],
        selected: Range<i64>,
    ) -> Capture {
        ctx.enable_accesskit();
        let mut capture = Capture::open(ctx, fixture(name), None).unwrap();
        capture.measurements.open = true;
        for tick in cursors {
            capture.cursors.place_at(tick);
        }
        capture.state.selection = Some(selected);
        capture
    }

    /// The text of what `frame` copies, one line each, as it stands after the last frame.
    fn copied(capture: &Capture) -> Vec<String> {
        let answer = capture.viewer.answer();
        let shown = capture.readout(answer.as_deref());
        let text = capture.copied(&capture.measurements, &shown);
        text.lines().map(str::to_owned).collect()
    }

    /// Draws frames until every figure of the readout is read: Copy's text holds no "…", and the
    /// viewer has answered. Gives that text's lines.
    fn settled(capture: &mut Capture, ctx: &egui::Context, size: egui::Vec2) -> Vec<String> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            drawn(capture, ctx, size, vec![]);
            let lines = copied(capture);
            if !lines.iter().any(|l| l.contains(WAITING)) && !capture.viewer.busy() {
                return lines;
            }
            assert!(Instant::now() < deadline, "still reading: {lines:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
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
        let ctx = egui::Context::default();
        let size = egui::vec2(1400.0, 900.0);
        let span = 376_000_000..390_000_000;
        let mut capture = measured(&ctx, "identify-swd.tickwave", [span.start, span.end], span);
        let lines = settled(&mut capture, &ctx, size);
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
        let back = settled(&mut capture, &ctx, size);
        assert_eq!(
            back[0],
            "A 390.000000\u{a0}ms B 376.000000\u{a0}ms Δt −14.000000\u{a0}ms (71.428571\u{a0}Hz)"
        );
        assert_eq!(back[3..5], lines[3..5]);
    }

    /// Δt gives the rate one period that long makes, B before A too: 14 ms is 71.428571 Hz.
    #[test]
    fn the_dt_reads_its_rate() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let size = egui::vec2(1400.0, 900.0);
        let mut capture = Capture::open(&ctx, fixture("identify-swd.tickwave"), None).unwrap();
        let dt = |capture: &mut Capture| {
            let nodes = drawn(capture, &ctx, size, vec![]);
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
        let ctx = egui::Context::default();
        let size = egui::vec2(1400.0, 1200.0);
        let mut capture = energy(&ctx, size);
        capture.measurements.open = true;
        // Samples 50 and 100.
        capture.cursors.place_at(48_000);
        capture.cursors.place_at(96_000);
        capture.state.selection = Some(0..96_000);
        let lines = settled(&mut capture, &ctx, size);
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
        assert_eq!(
            settled(&mut capture, &ctx, size),
            [want[0].as_str(), want[10].as_str()]
        );
    }

    /// A readout overtaken waits again, each figure a "…" in the figures font where it will go,
    /// in a panel that keeps the room the first one took: identify-swd's cursors and selection
    /// moved from every edge to the first read's.
    #[test]
    fn each_figure_waits_in_the_figures_font_until_read() {
        let ctx = egui::Context::default();
        let size = egui::vec2(1400.0, 900.0);
        let span = 376_000_000..390_000_000;
        let mut capture = measured(&ctx, "identify-swd.tickwave", [span.start, span.end], span);
        settled(&mut capture, &ctx, size);
        let room = capture.measurements.height(0.0, f32::INFINITY);
        capture.cursors.clear();
        capture.cursors.place_at(377_090_000);
        capture.cursors.place_at(377_145_000);
        capture.state.selection = Some(377_090_000..377_145_000);
        let output = frame(&mut capture, &ctx, size, vec![]);
        let lines = copied(&capture);
        let palette = Palette::from_visuals(&ctx.style_of(egui::Theme::Light).visuals);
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
        let ctx = egui::Context::default();
        let size = egui::vec2(1400.0, 1200.0);
        let mut capture = energy(&ctx, size);
        let unmeasured = foot(&drawn(&mut capture, &ctx, size, vec![]));
        capture.measurements.open = true;
        capture.cursors.place_at(48_000);
        capture.cursors.place_at(96_000);
        capture.state.selection = Some(0..96_000);
        assert_eq!(settled(&mut capture, &ctx, size).len(), 16);
        let nodes = drawn(&mut capture, &ctx, size, vec![]);
        let measured = foot(&nodes);
        assert!(
            measured < unmeasured - 100.0,
            "{measured} under {unmeasured}"
        );
        for events in click(at(&nodes, "Clear").center()) {
            drawn(&mut capture, &ctx, size, events);
        }
        assert_eq!(settled(&mut capture, &ctx, size), Vec::<String>::new());
        let nodes = drawn(&mut capture, &ctx, size, vec![]);
        at(&nodes, "Place cursor A to measure channels.");
        assert_eq!(foot(&nodes), measured);
    }

    /// The panel's lines take no more than `MOST` of the room under the toolbar, and scroll past
    /// it: energy's fifteen lines in a short window.
    #[test]
    fn the_panel_takes_at_most_its_share_of_the_window() {
        let ctx = egui::Context::default();
        let size = egui::vec2(1400.0, 500.0);
        let mut capture = energy(&ctx, size);
        capture.measurements.open = true;
        capture.cursors.place_at(48_000);
        capture.cursors.place_at(96_000);
        capture.state.selection = Some(0..96_000);
        assert_eq!(settled(&mut capture, &ctx, size).len(), 16);
        drawn(&mut capture, &ctx, size, vec![]);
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
        let nodes = drawn(&mut capture, &ctx, size, vec![]);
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
        let ctx = egui::Context::default();
        let size = egui::vec2(1400.0, 900.0);
        let span = 376_000_000..390_000_000;
        let mut capture = measured(&ctx, "identify-swd.tickwave", [span.start, span.end], span);
        let last = |lines: Vec<String>| lines.last().unwrap().clone();
        assert_eq!(
            last(settled(&mut capture, &ctx, size)),
            format!("Periods of SWCLK {SWCLK}")
        );
        let shut = drawn(&mut capture, &ctx, size, vec![]);
        for events in click(at(&shut, "Channel for periods").center()) {
            drawn(&mut capture, &ctx, size, events);
        }
        let open = drawn(&mut capture, &ctx, size, vec![]);
        let (_, item) = (open.iter())
            .find(|node| node.0 == "SWDIO" && !shut.contains(node))
            .expect("SWDIO in the menu");
        for events in click(item.center()) {
            drawn(&mut capture, &ctx, size, events);
        }
        assert_eq!(
            last(settled(&mut capture, &ctx, size)),
            format!("Periods of SWDIO {SWDIO}")
        );
        // With SWDIO hidden, the first lane's again.
        let swdio = capture.viewer.recording(|r| r.channel("SWDIO")).unwrap();
        capture.lanes.retain(|&c| c != swdio);
        assert_eq!(
            last(settled(&mut capture, &ctx, size)),
            format!("Periods of SWCLK {SWCLK}")
        );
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
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let size = egui::vec2(1400.0, 900.0);
        let mut capture = Capture::open(&ctx, fixture("identify-swd.tickwave"), None).unwrap();
        let off = |capture: &mut Capture| {
            let output = frame(capture, &ctx, size, vec![]);
            let off = copy_off(&output);
            output.drop_without_applying_deltas();
            let lines = copied(capture);
            assert_eq!(off, lines.is_empty(), "{lines:?}");
            off
        };
        assert!(off(&mut capture));
        let copy = |capture: &mut Capture| {
            let nodes = drawn(capture, &ctx, size, vec![]);
            let mut texts = vec![];
            for events in click(at(&nodes, "Copy").center()) {
                let output = frame(capture, &ctx, size, events);
                texts.extend(copy_texts(&output));
                output.drop_without_applying_deltas();
            }
            texts
        };
        capture.cursors.place_at(376_000_000);
        drawn(&mut capture, &ctx, size, vec![]);
        assert!(!off(&mut capture));
        assert_eq!(copy(&mut capture), ["A 376.000000\u{a0}ms"]);
        capture.measurements.open = true;
        capture.cursors.place_at(390_000_000);
        capture.state.selection = Some(376_000_000..390_000_000);
        let lines = settled(&mut capture, &ctx, size);
        assert_eq!(lines.len(), 8);
        assert!(!off(&mut capture));
        assert_eq!(copy(&mut capture), [lines.join("\n")]);
        capture.cursors.clear();
        assert!(!off(&mut capture));
        capture.measurements.open = false;
        assert!(off(&mut capture));
    }

    /// Clicks the middle of the plot, which places A and gives the plot the keys, and draws until
    /// every figure is read.
    fn click_plot(capture: &mut Capture, ctx: &egui::Context, size: egui::Vec2) {
        let nodes = drawn(capture, ctx, size, vec![]);
        let (_, plot) = (nodes.iter())
            .find(|(l, _)| l.starts_with("Plot."))
            .expect("the plot");
        for events in click(plot.center()) {
            drawn(capture, ctx, size, events);
        }
        assert!(capture.cursors.ticks()[0].is_some(), "the click placed A");
        settled(capture, ctx, size);
    }

    /// Copy is off in the frame Escape clears the cursors with the panel open, as that frame shows
    /// nothing to copy: the cells it showed for A the frame before don't count.
    #[test]
    fn copy_is_off_in_the_frame_escape_clears_the_cursors() {
        let ctx = egui::Context::default();
        let size = egui::vec2(1400.0, 1200.0);
        let mut capture = energy(&ctx, size);
        capture.measurements.open = true;
        click_plot(&mut capture, &ctx, size);
        let output = frame(&mut capture, &ctx, size, vec![pressed(egui::Key::Escape)]);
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
        let ctx = egui::Context::default();
        let size = egui::vec2(1400.0, 1200.0);
        let mut capture = energy(&ctx, size);
        capture.measurements.open = true;
        click_plot(&mut capture, &ctx, size);
        let to = at(&drawn(&mut capture, &ctx, size, vec![]), "Copy").center();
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
        let output = frame(&mut capture, &ctx, size, events);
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
        let ctx = egui::Context::default();
        let size = egui::vec2(1400.0, 1200.0);
        let mut capture = energy(&ctx, size);
        capture.measurements.open = true;
        capture.state.selection = Some(0..96_000);
        settled(&mut capture, &ctx, size);
        let shown = capture.figures_line();
        let parts: Vec<&str> = shown.split(" ; ").collect();
        assert_eq!(parts.len(), 3, "{shown}");
        capture.traces.clear();
        capture.lanes.clear();
        for _ in 0..3 {
            drawn(&mut capture, &ctx, size, vec![]);
        }
        let hidden = capture.figures_line();
        assert_eq!(
            hidden.split(" ; ").collect::<Vec<_>>(),
            [parts[0], parts[1], "0 1"]
        );
        capture.measurements.open = false;
        drawn(&mut capture, &ctx, size, vec![]);
        assert_eq!(capture.figures_line(), [parts[0], parts[1]].join(" ; "));
    }

    /// Every line of the readout is a polite live region, as the web view's readout is: each
    /// line's own label, and each of a cursor row's cells.
    #[test]
    fn each_readout_line_is_a_live_region() {
        let ctx = egui::Context::default();
        let size = egui::vec2(1400.0, 1200.0);
        let mut capture = energy(&ctx, size);
        capture.measurements.open = true;
        capture.cursors.place_at(48_000);
        capture.cursors.place_at(96_000);
        capture.state.selection = Some(0..96_000);
        let lines = settled(&mut capture, &ctx, size);
        let output = frame(&mut capture, &ctx, size, vec![]);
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
        let ctx = egui::Context::default();
        let size = egui::vec2(1400.0, 900.0);
        let mut capture = measured(
            &ctx,
            "middle-gap.tickwave",
            [500_000, 900_000],
            500_000..900_000,
        );
        let a = "count 27 min 10.000\u{a0}µs median 10.000\u{a0}µs max 10.000\u{a0}µs clock \
            100.0000\u{a0}kHz mean of 27 periods 1 gap in span";
        let lines = settled(&mut capture, &ctx, size);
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
        let ctx = egui::Context::default();
        let size = egui::vec2(1400.0, 900.0);
        let mut capture = measured(
            &ctx,
            "paged-gaps.tickwave",
            [10_000, 50_000],
            10_000..50_000,
        );
        let a = "count 4 min 4.000\u{a0}µs median 4.000\u{a0}µs max 4.000\u{a0}µs clock \
            250.00\u{a0}kHz mean of 4 periods 5 gaps in span";
        let lines = settled(&mut capture, &ctx, size);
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
        let lines = settled(&mut capture, &ctx, size);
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
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        ctx.global_style_mut(|s| {
            s.interaction.tooltip_delay = 0.0;
            s.interaction.show_tooltips_only_when_still = false;
        });
        let size = egui::vec2(1400.0, 900.0);
        let mut bare = Capture::open(&ctx, recording.clone(), None).unwrap();
        let unrecorded = foot(&drawn(&mut bare, &ctx, size, vec![]));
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
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        let said = "Decoded from the start, as the recording has no decode record";
        let deadline = Instant::now() + Duration::from_secs(10);
        let nodes = loop {
            let nodes = drawn(&mut capture, &ctx, size, vec![]);
            if nodes.iter().any(|(l, _)| l == said) {
                break nodes;
            }
            assert!(Instant::now() < deadline, "no record line in {nodes:?}");
            std::thread::sleep(Duration::from_millis(10));
        };
        let recorded = foot(&nodes);
        assert!(recorded > unrecorded, "{recorded} under {unrecorded}");
        let line = *at(&nodes, said);
        drawn(
            &mut capture,
            &ctx,
            size,
            vec![egui::Event::PointerMoved(line.center())],
        );
        let hovered = drawn(&mut capture, &ctx, size, vec![]);
        at(&hovered, "decode record: none; decoded");
        capture.decode.as_ref().unwrap().0.release();
        let released = drawn(&mut capture, &ctx, size, vec![]);
        assert!(!released.iter().any(|(l, _)| l == said));
        assert_eq!(foot(&released), recorded);
        // A decode with no analyses has no line, and the last decode's row goes with it.
        capture.start_decode(&ctx, Recipe::default());
        assert_eq!(foot(&drawn(&mut capture, &ctx, size, vec![])), unrecorded);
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
        let ctx = egui::Context::default();
        let size = egui::vec2(1000.0, 260.0);
        let mut capture = energy(&ctx, size);
        // One trace, so the rows run past the window and the wheel has them to scroll.
        capture.traces.truncate(1);
        capture.traces[0].y = Y::Fixed {
            low: 3.29,
            high: 3.30,
        };
        let take = |capture: &mut Capture, item: &str| {
            for label in ["View", item] {
                let nodes = drawn(capture, &ctx, size, vec![]);
                let (_, at) = (nodes.iter())
                    .find(|(l, _)| l.starts_with(label))
                    .unwrap_or_else(|| panic!("{label} in {nodes:?}"));
                for events in click(at.center()) {
                    drawn(capture, &ctx, size, events);
                }
            }
            drawn(capture, &ctx, size, vec![]);
        };
        let fitted = |capture: &Capture| capture.traces.iter().all(|t| t.y == Y::Fit);
        take(&mut capture, "Keep values fitted");
        assert!(capture.fitted());
        assert!(fitted(&capture), "{:?}", capture.traces);
        take(&mut capture, "Fit the whole capture");
        assert_eq!(capture.state.window, ViewState::default().window);
        assert!(fitted(&capture), "Fit the whole capture");
        capture.state.window = Window::At(480000..1920000);
        drawn(&mut capture, &ctx, size, vec![home()]);
        drawn(&mut capture, &ctx, size, vec![]);
        assert_eq!(capture.state.window, ViewState::default().window);
        assert!(fitted(&capture), "Home");
        let wheel = |at: egui::Pos2| {
            vec![
                egui::Event::PointerMoved(at),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -20.0),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        };
        let settle = |capture: &mut Capture, events| {
            drawn(capture, &ctx, size, events);
            let last = (0..30).map(|_| drawn(capture, &ctx, size, vec![])).last();
            scales(last.unwrap())[0].1
        };
        let scale = settle(&mut capture, vec![]);
        let on_scale = egui::pos2(scale.center().x, scale.top() + 20.0);
        let scrolled = settle(&mut capture, wheel(on_scale));
        assert!(
            (scale.top() - scrolled.top() - 20.0).abs() < 0.5,
            "{scale:?} to {scrolled:?}"
        );
        assert!(fitted(&capture), "the wheel over a scale");
        take(&mut capture, "Keep values fitted");
        assert!(!capture.fitted());
        assert!(fitted(&capture), "turned off");
        let on_scale = egui::pos2(scrolled.center().x, scrolled.top() + 20.0);
        let still = settle(&mut capture, wheel(on_scale));
        assert_eq!(still.top(), scrolled.top());
        assert!(matches!(capture.traces[0].y, Y::Fixed { .. }));
    }

    fn tab() -> egui::Event {
        egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn click(at: egui::Pos2) -> Vec<Vec<egui::Event>> {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        vec![
            vec![egui::Event::PointerMoved(at)],
            vec![button(true)],
            vec![button(false)],
        ]
    }

    fn pressed(key: egui::Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn home() -> egui::Event {
        egui::Event::Key {
            key: egui::Key::Home,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    /// A value scale the reader clicked has the focus, and Home shows its channel's whole range
    /// there: the toolbar's Home, drawn before the capture, leaves it the key.
    #[test]
    fn home_on_a_focused_value_scale_is_the_scales() {
        let ctx = egui::Context::default();
        let size = egui::vec2(1000.0, 700.0);
        let mut capture = energy(&ctx, size);
        let shown = capture.state.window.clone();
        let scales = scales(drawn(&mut capture, &ctx, size, vec![]));
        let (_, first) = (scales.iter())
            .min_by(|a, b| a.1.top().total_cmp(&b.1.top()))
            .expect("a scale's node");
        for events in click(first.center()) {
            drawn(&mut capture, &ctx, size, events);
        }
        drawn(&mut capture, &ctx, size, vec![home()]);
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
        let ctx = egui::Context::default();
        let size = egui::vec2(1000.0, 330.0);
        let mut capture = energy(&ctx, size);
        // One trace, so the first lane's name is in sight under its scale, the rows still running
        // past the window.
        capture.traces.truncate(1);
        let shown = capture.state.window.clone();
        drawn(&mut capture, &ctx, size, vec![]);
        let scales = scales(drawn(&mut capture, &ctx, size, vec![]));
        let [(label, scale)] = &scales[..] else {
            panic!("one scale: {scales:?}");
        };
        let (label, scale) = (label.clone(), *scale);
        let wheel = |at: egui::Pos2, delta: egui::Vec2| {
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
        };
        let settle = |capture: &mut Capture, events| {
            drawn(capture, &ctx, size, events);
            (0..30)
                .map(|_| drawn(capture, &ctx, size, vec![]))
                .last()
                .unwrap()
        };
        // Its label goes on to the range it shows, which a zoom changes.
        let name = |label: &str| label.split(',').next().unwrap_or_default().to_owned();
        let at = |scales: &[(String, egui::Rect)]| {
            (scales.iter())
                .find(|(l, _)| name(l) == name(&label))
                .map(|(_, r)| *r)
                .expect("the scale's node")
        };
        let on_scale = egui::pos2(scale.center().x, scale.top() + 20.0);
        let after = at(&settle(
            &mut capture,
            wheel(on_scale, egui::vec2(0.0, -30.0)),
        ));
        assert_eq!(after, scale, "the wheel over the scale");
        let zoomed = capture.traces[0].y;
        assert!(matches!(zoomed, Y::Fixed { .. }), "{zoomed:?}");
        // egui hands a swipe over a frame at a time, each axis eased apart, so one twice as far
        // sideways as up has a frame turned more up as its upward part runs out.
        let after = at(&settle(
            &mut capture,
            wheel(on_scale, egui::vec2(200.0, -30.0)),
        ));
        assert_eq!(after, scale, "a swipe more sideways than up over the scale");
        assert_eq!(capture.traces[0].y, zoomed);
        let lane = egui::pos2(scale.center().x, scale.bottom() + 8.0);
        let scrolled = at(&settle(&mut capture, wheel(lane, egui::vec2(0.0, -20.0))));
        assert!(
            (scale.top() - scrolled.top() - 20.0).abs() < 0.5,
            "{scale:?} to {scrolled:?}"
        );
        assert_eq!(capture.state.window, shown);
        let plot = egui::pos2(size.x / 2.0, scrolled.top() + 20.0);
        let still = at(&settle(&mut capture, wheel(plot, egui::vec2(0.0, -20.0))));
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
}
