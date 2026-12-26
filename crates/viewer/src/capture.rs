mod annotating;
mod cursor_time;
mod decoding;
mod folding;
mod left;
mod navigating;
mod right_click;
mod showing;
mod stage;

use std::borrow::Cow;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;
use eframe::egui::containers::menu::{MenuButton, MenuConfig};
use escapement_tickwave_decode::recipe::{Recipe, Registry};
use escapement_tickwave_egui::panel::{Export, Panel};
use escapement_tickwave_egui::view::format::annotations;
use escapement_tickwave_egui::view::format::mapping::Mapping;
use escapement_tickwave_egui::view::format::model::Ratio;
use escapement_tickwave_egui::view::format::record::MAX_BUNDLE;
use escapement_tickwave_egui::view::readouts::{format_interval, format_rate};
use escapement_tickwave_egui::view::{Answer, ChannelInfo, ChannelKind, Error, Recording};
use escapement_tickwave_egui::{
    Cursors, Graph, Notes, Palette, Place, ShapeChange, Shown, Strip, TraceState, UNDER, ViewState,
    Viewer, ViewerOptions, Window, Y,
};

use self::annotating::{Annotating, OWN_LEAD, PROBLEMS_LEAD, SidecarProblems};
use self::cursor_time::{Typed, Typing};
use self::decoding::Decoding;
use self::folding::Folding;
use self::left::Stored;
use self::navigating::Navigating;
use self::right_click::RightClick;
pub use self::showing::Showing;
pub use self::stage::Stage;
use crate::annotation_edit::{self, Document, EDITOR_WIDTH, Editing, Elsewhere, Landed};
use crate::asked::READ_BY;
use crate::capture_list::{self, Adding, First, Listed, Pressed, Shaping, TableFields, TakenSetup};
use crate::carry::{self, Axis, Carried, Opens};
use crate::convert::{Again, Progress};
use crate::explain::Failure;
use crate::export_form;
use crate::facts;
use crate::keys;
use crate::left::Left;
use crate::lines::{Line, NONE, figures, live, words};
use crate::look;
use crate::measurements::{self, LEAST, MOST, Measurements};
use crate::merge::{Input, Merging, stem_of};
use crate::navigation::{self, Destination, DestinationRequest, OpenAt};
use crate::pairs::Went;
use crate::picture::Picture;
use crate::row::drags;
use crate::save::{Carry, Carrying, MergePlan, Written};
use crate::sidecar::Sidecar;
use crate::source::{Hand, Loaded, Source};
use crate::stepper::Go;

/// The readout's buttons, in order.
const READOUT_BUTTONS: [&str; 4] = ["Clear", "Copy", "Measurements", "Every pair like this"];
/// The least that holds a cursor's time in the readout, and the most it takes. Δt takes twice that,
/// for its rate.
const TIME_SLOT: std::ops::RangeInclusive<f32> = 136.0..=164.0;
const STRIP_HEIGHT: f32 = 64.0;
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
const UNREAD: &str = "Press Edit first, which reads the notes";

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
    /// Whether it is a recording, a capture being shaped, a merge being made, or what Save wrote.
    pub stage: Stage,
    viewer: Arc<Viewer>,
    state: ViewState,
    cursors: Cursors,
    /// The time being typed for a cursor, in the readout.
    typing: Option<Typing>,
    measurements: Measurements,
    /// The height the view took last frame beside the Measurements panel, with the plot's rows at
    /// their least.
    plot_least: f32,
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
    /// File → Recording details: the details' panel is shown.
    pub details_open: bool,
    /// What the graph drew last, for the timing log: the window, each trace's value range and
    /// where the plot lies.
    #[cfg(feature = "figures")]
    drawn: String,
    /// With the Measurements panel open this frame, how many of its lines wait for a read and how
    /// many it shows, for the timing log.
    #[cfg(feature = "figures")]
    reads: Option<(usize, usize)>,
}

/// What a cursor's time takes beside the readout's buttons on one line of `ui`; None where the
/// line is too short for both, and the buttons go under the times.
fn readout_slot(ui: &egui::Ui) -> Option<f32> {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let (pad, gap) = (ui.spacing().button_padding.x, ui.spacing().item_spacing.x);
    let ink = ui.visuals().text_color();
    // Each rounded up, as egui places a button on whole pixels.
    let width = |text: &str| {
        let text = (ui.painter()).layout_no_wrap(text.to_owned(), font.clone(), ink);
        (text.size().x + 2.0 * pad).ceil()
    };
    let buttons: f32 = READOUT_BUTTONS.into_iter().map(width).sum();
    // A, B and Δt, which counts for two, and the gaps between the three and the four buttons.
    let slot = ((ui.available_width() - buttons - 6.0 * gap) / 4.0).floor();
    (slot >= *TIME_SLOT.start()).then_some(slot)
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

        let (tables, recipe, decode_problem) = viewer.recording(|r| match r.analyses() {
            Ok((tables, mut problems)) => {
                let recipe = Recipe::from_tables(&tables).unwrap_or_else(|error| {
                    problems.push(error.to_string());
                    Recipe::default()
                });
                let problem = (!problems.is_empty()).then(|| problems.join("; "));
                (tables, recipe, problem)
            }
            Err(error) => (Vec::new(), Recipe::default(), Some(error.to_string())),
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
            stage: Stage::Recording,
            busy_since: None,
            viewer: Arc::new(viewer),
            state,
            cursors: Cursors::default(),
            typing: None,
            measurements: Measurements::default(),
            plot_least: 0.0,
            right_click: RightClick::default(),
            timebase,
            cursor_step,
            steps,
            channels,
            traces,
            lanes,
            order,
            annotating: Annotating::new(sidecar, placed, sidecar_problems),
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
            details_open: false,
            #[cfg(feature = "figures")]
            drawn: String::new(),
            #[cfg(feature = "figures")]
            reads: None,
        };
        if !recipe.analyses.is_empty() {
            capture
                .decoding
                .start(ctx, &capture.source, &capture.annotating.viewed, recipe);
        }
        capture
            .folding
            .read_tables(&capture.viewer, &capture.channels);
        // The catalog the stepper and the Annotations panel read, on a worker from the first
        // frame.
        capture
            .navigating
            .navigation
            .load(ctx, Arc::clone(&capture.viewer));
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

    /// The editor beside the plot, and the document's changes as they land, which the viewer
    /// already reads: the catalog the stepper and the Annotations panel read is read again, and a
    /// decode binds again where the decoded items' aliases changed. The decoders as the reader
    /// changed them go into the document, read first where it isn't. Called every frame, the
    /// editor open or not.
    pub fn editor_panel(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        self.take_recipe(ui.ctx());
        if let Some(shaping) = self.stage.shaping() {
            let moves = (shaping.shape.moves().into_iter())
                .filter_map(|(c, d)| Some((self.channels.get(c)?.name.clone(), d)))
                .collect();
            self.annotating.editing.shaped(moves);
        }
        match self.annotating.editing.poll(ui.ctx()) {
            Some(Landed::Shown { aliases }) => {
                self.navigating
                    .navigation
                    .reload(ui.ctx(), Arc::clone(&self.viewer));
                self.folding.read_tables(&self.viewer, &self.channels);
                *self.annotating.viewed() = self.annotating.read_sidecar();
                if aliases {
                    self.decoding.restart();
                }
            }
            Some(Landed::Discarded { aliases, tables }) => {
                self.navigating
                    .navigation
                    .reload(ui.ctx(), Arc::clone(&self.viewer));
                self.folding.read_tables(&self.viewer, &self.channels);
                *self.annotating.viewed() = self.annotating.read_sidecar();
                self.decoding.take_back(
                    ui.ctx(),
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
                *self.annotating.viewed() = self.annotating.read_sidecar();
            }
            None => {}
        }
        if let Some(show) = self.annotating.editing.take_show() {
            self.navigating
                .show(&mut self.state, &show.id, Some(show.at), self.length);
        }
        if !self.annotating.editor_open {
            return;
        }
        let plot = annotation_edit::Plot {
            selection: self.state.selection.clone(),
            cursors: self.cursors.resolved_ticks(),
        };
        egui::Panel::right("annotation editor")
            .frame(look::panel(ui))
            .resizable(false)
            .exact_size(EDITOR_WIDTH)
            .show(ui, |ui| self.annotating.editing.show(ui, &plot, palette));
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
        self.open_document(ctx, None);
        self.annotating.editing.take_recipe(ctx, text);
    }

    /// Reads the sidecar into the editor on a worker, where it isn't read or being read; the
    /// document opens on annotation `selected_id`.
    fn open_document(&mut self, ctx: &egui::Context, selected_id: Option<String>) {
        if matches!(self.annotating.editing, Editing::Idle | Editing::Failed(_)) {
            self.annotating.editing = Editing::open(
                ctx,
                self.source.clone(),
                Arc::clone(&self.viewer),
                self.annotating.sidecar.clone(),
                self.channels.clone(),
                selected_id,
                annotation_edit::Mode {
                    placed: self.annotating.placed,
                    held: self.stage.shaping().is_some(),
                },
            );
        }
    }

    /// Opens or closes the editor; opening it the first time reads the sidecar on a worker.
    fn toggle_editor(&mut self, ctx: &egui::Context) {
        if self.annotating.editor_open {
            self.open_document(ctx, self.navigating.navigation.selected_id());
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
        self.decoding
            .start(ctx, &self.source, &self.annotating.viewed, recipe);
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
    /// else, with the editor closed (open, it says so itself), where a copy of the notes went, or
    /// the save state while there are changes not saved or why the decoders' change didn't go into
    /// the sidecar, else what reading the annotations left out.
    pub fn status_line(&self) -> Option<String> {
        let notes = self.unseen().and_then(|d| {
            let state = (d.changed() || d.unwritten().is_some()).then(|| d.state());
            d.notice().map(str::to_owned).or(state)
        });
        (self.navigating.status())
            .or(notes)
            .or_else(|| self.navigating.left_out_line())
    }

    /// The annotation document while the editor, which says how it stands, is closed.
    fn unseen(&self) -> Option<&Document> {
        (self.annotating.editing.document()).filter(|_| !self.annotating.editor_open)
    }

    pub fn annotation_panel(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        if !self.navigating.navigation.open {
            return;
        }
        let panel = egui::Panel::bottom("annotation navigation")
            .frame(look::panel(ui))
            .default_size(200.0)
            .resizable(true)
            .size_range(132.0..=(ui.available_height() - 120.0).max(132.0))
            .show(ui, |ui| {
                self.navigating.navigation.left_out_ui(ui);
                // The list beside the annotation it shows, each keeping its width.
                let spacing = ui.spacing().item_spacing.x;
                let details = (ui.available_width() * 0.4).clamp(200.0, 520.0);
                let list = (ui.available_width() - details - 2.0 * spacing).max(0.0);
                let mut target = None;
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(list);
                        target = self.navigating.navigation.panel(ui);
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        ui.set_width(details);
                        self.annotating.details(
                            ui,
                            palette,
                            self.navigating.navigation.selected(),
                            &self.channels,
                            &self.viewer,
                        );
                    });
                });
                match target {
                    Some(DestinationRequest::Destination(to)) => {
                        if let Some(id) = self.navigating.navigation.selected_id() {
                            self.navigating
                                .show(&mut self.state, &id, Some(to), self.length);
                        }
                    }
                    Some(DestinationRequest::Id(id)) => {
                        self.navigating.citation = None;
                        self.navigating.problem = None;
                        self.navigating.target = Some(id);
                        self.poll_navigation();
                    }
                    Some(DestinationRequest::Menu { id, at }) => {
                        self.right_click.ask(at, right_click::On::Note(id));
                    }
                    None => {}
                }
            });
        let at = panel.response.rect;
        look::panel_grip(ui, palette, "annotation navigation", at);
    }

    pub fn controls(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let typed = self.stage.shaping().map(Shaping::names).unwrap_or_default();
        // The menu stays open as channels are ticked, and takes the window's height where it needs it.
        let stays = MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        let channels = MenuButton::from_button(look::opens("Channels")).config(stays);
        channels.ui(ui, |ui| {
            let mut names: Vec<String> = self.channels.iter().map(|c| c.name.clone()).collect();
            for (c, name) in typed {
                names[c] = name;
            }
            let below = ui.ctx().content_rect().bottom() - ui.cursor().top();
            let most = (below - 24.0).max(280.0);
            egui::ScrollArea::vertical()
                .max_height(most)
                // A menu offers its contents less than the window has.
                .min_scrolled_height(most)
                .show(ui, |ui| {
                    let (trace_order, lane_order) = (self.ordered(analog), self.ordered(lane));
                    if !trace_order.is_empty() {
                        ui.label("Analog and derived traces");
                        self.traces = trace_order
                            .iter()
                            .filter_map(|&index| {
                                let shown = self.traces.iter().find(|row| row.channel == index);
                                let mut visible = shown.is_some();
                                ui.checkbox(&mut visible, &names[index]);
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
                            ui.checkbox(visible, &names[index]);
                        }
                    }
                    self.lanes = (lane_order.iter().zip(shown))
                        .filter_map(|(&index, visible)| visible.then_some(index))
                        .collect();
                });
        });
        MenuButton::from_button(look::opens("Decoders")).ui(ui, |ui| {
            self.decoding
                .menu(ui, &self.source, &self.annotating.viewed);
        });
        let toggle = |on, words| egui::Button::selectable(on, words).frame_when_inactive(true);
        let open = &mut self.navigating.navigation.open;
        *open ^= ui.add(toggle(*open, "Annotations")).clicked();
        let editable = self.stage.merging().is_none();
        let edit = toggle(self.annotating.editor_open, "Edit");
        if (ui.add_enabled(editable, edit))
            .on_disabled_hover_text(MERGE_UNEDITED)
            .clicked()
        {
            self.annotating.editor_open = !self.annotating.editor_open;
            self.toggle_editor(ui.ctx());
        }
        drags(ui, Ok(&mut self.state.select_mode));
        let decoded = self.decoding.selected();
        let window = self.state.window.resolve(Some(&(0..self.length)), None);
        // Under a persistence view the stepper keeps its room and takes nothing: it steps the
        // timeline's window.
        let shown = self.folding.persistence.is_none();
        let pairs = self.readout(None).steps(&self.measurements);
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
        (self.stage.shaping())
            .is_some_and(Shaping::saving)
            .then_some(SAVING)
    }

    /// The notes have changes that a Save of their own writes: a capture's go into the recording
    /// its own Save writes.
    pub fn notes_changed(&self) -> bool {
        (self.annotating.editing.document()).is_some_and(|d| d.changed() && !d.held())
    }

    /// What Save writes now, or why it writes nothing.
    pub fn to_save(&self) -> Result<Saves, &'static str> {
        match (self.stage.shaping(), self.annotating.editing.document()) {
            (Some(shaping), _) if shaping.saving() => Err(SAVING),
            (Some(_), _) => Ok(Saves::Capture),
            (None, Some(notes)) => notes.unsaved().map_or(Ok(Saves::Notes), Err),
            (None, None) => Err(annotation_edit::NOTHING_TO_SAVE),
        }
    }

    /// Why the notes can't be saved elsewhere now, where they can't.
    pub fn uncopied(&self) -> Option<&'static str> {
        match (&self.stage, self.annotating.editing.document()) {
            (Stage::Merge { .. }, _) => Some(MERGE_UNEDITED),
            (Stage::Shaped(_), _) => Some(annotation_edit::HELD),
            (_, None) => Some(UNREAD),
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
    }

    /// The bar under the toolbar while the capture is shaped, or once Save has written it: what
    /// was pressed on it.
    pub fn capture_bar(&mut self, ui: &mut egui::Ui) -> Option<Pressed> {
        let selection = self.state.selection.clone();
        match &mut self.stage {
            Stage::Shaped(shaping) | Stage::Merge { shaping, .. } => shaping.bar(ui, selection),
            Stage::Saved(saved) => saved.bar(ui),
            Stage::Recording => None,
        }
    }

    /// Whether the shaped capture or merge can be saved as the list stands; where it can't, the
    /// toolbar's line says why.
    pub fn save_check(&mut self) -> bool {
        let (checked, shaping) = match &mut self.stage {
            Stage::Merge { merging, shaping } => {
                let settings = shaping.merge_settings(merging, String::new());
                (settings.map(drop), shaping)
            }
            Stage::Shaped(shaping) => (shaping.chosen().map(drop), shaping),
            Stage::Recording | Stage::Saved(_) => return false,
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
        self.open_document(ctx, None);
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
        for spool in sources.filter_map(Source::spool) {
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

    /// The list under the view while the capture is shaped, which takes nothing while
    /// `converting`. A channel taken shows in the view, one not taken doesn't. What was pressed.
    pub fn capture_list(
        &mut self,
        ui: &mut egui::Ui,
        palette: &Palette,
        converting: bool,
    ) -> Option<Listed> {
        // The view's height, over the list as it stands.
        let list = capture_list::Drawn::load(ui.ctx()).height;
        let measured = self.measurements_space(ui, palette, ui.available_height() - list);
        let shaping = self.stage.shaping_mut()?;
        let listed = shaping.list(ui, palette, measured, converting);
        for &(channel, taken) in &listed.taken {
            self.set_shown(channel, taken);
        }
        if !listed.taken.is_empty() {
            self.show_derived();
        }
        Some(listed)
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
        self.measurements.open = shown.measurements.open;
        self.annotating.editor_open = shown.annotating.editor_open;
        if self.annotating.editor_open || self.annotating.sidecar.is_some() {
            self.open_document(ctx, None);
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

    /// Takes the view settings `shown` was left with, as it gives this capture its place: View →
    /// Recording details stays as the reader set it.
    pub fn carry_view(&mut self, shown: &Capture) {
        self.details_open = shown.details_open;
    }

    /// The recording's title, or its file's name where it has none: the details' first row.
    pub fn title(&self) -> &str {
        (self.details.first()).map_or("", |(_, title)| title.as_str())
    }

    /// The recording's details under the plot while File → Recording details is on: a label and
    /// a value a row, the figures in the figures font. The last says when a program `read` what the
    /// viewer shows.
    pub fn details_panel(&mut self, ui: &mut egui::Ui, palette: &Palette, read: &str) {
        if !self.details_open {
            return;
        }
        let panel = egui::Panel::bottom("recording details")
            .frame(look::paged(ui))
            .default_size(228.0)
            .resizable(true)
            .size_range(96.0..=(ui.available_height() - 120.0).max(96.0))
            .show(ui, |ui| {
                let bands = look::Bands::new(ui);
                ui.label(egui::RichText::new("Recording details").strong());
                bands.head_ends(ui);
                egui::ScrollArea::vertical()
                    .id_salt("recording details")
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        egui::Grid::new("recording details")
                            .num_columns(2)
                            .spacing([16.0, 4.0])
                            .show(ui, |ui| {
                                let rows =
                                    self.details.iter().map(|(l, v)| (l.as_str(), v.as_str()));
                                for (label, value) in rows.chain([(READ_BY, read)]) {
                                    ui.label(egui::RichText::new(label).weak());
                                    ui.add(egui::Label::new(detail(label, value, palette)).wrap());
                                    ui.end_row();
                                }
                            });
                    });
            });
        let at = panel.response.rect;
        look::panel_grip(ui, palette, "recording details", at);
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
        (self.stage.shaping().and_then(|s| s.problem.clone()))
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

    /// The room the Measurements panel takes under the plot in a view `height` tall: none closed.
    fn measurements_space(&self, ui: &egui::Ui, palette: &Palette, height: f32) -> f32 {
        if !self.measurements.open {
            return 0.0;
        }
        let line = measurements::row_height(ui, palette);
        self.measurements
            .height(line, self.measurements_most(height))
            + ui.spacing().item_spacing.y
    }

    /// The most the panel takes of a view `height` tall: what the plot's rows leave at their least,
    /// between two shares of it. It scrolls the rest.
    fn measurements_most(&self, height: f32) -> f32 {
        (height - self.plot_least).clamp(LEAST * height, MOST * height)
    }

    /// Why there's nothing to take a picture of, where there isn't.
    pub fn unpictured(&self) -> Option<&'static str> {
        self.nothing_shown().then_some(NO_CHANNEL)
    }

    /// Why Export… has nothing to write, where it hasn't.
    pub fn unexported(&self) -> Option<&'static str> {
        if self.stage.shaping().is_some() {
            Some(UNSAVED)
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

    pub fn show(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        self.watch_busy(ui.ctx());
        if let Some(shaping) = self.stage.shaping() {
            self.decoding
                .take_shape(ui.ctx(), shaping, self.channels.len());
        }
        let readout_height = ui.spacing().interact_size.y.max(
            ui.text_style_height(&egui::TextStyle::Button) + 2.0 * ui.spacing().button_padding.y,
        );
        let most = self.measurements_most(ui.available_height());
        let measurements_space = self.measurements_space(ui, palette, ui.available_height());
        let gap = ui.spacing().item_spacing.y;
        let lines = match readout_slot(ui) {
            Some(_) => 1.0,
            None => 2.0,
        };
        let readout_space = lines * (readout_height + gap) + measurements_space;
        // With no channel shown there is no graph to take it.
        let press = self.press.take();
        if self.nothing_shown() {
            self.cursors.poll();
            ui.allocate_ui_with_layout(
                egui::vec2(
                    ui.available_width(),
                    (ui.available_height() - readout_space).max(0.0),
                ),
                egui::Layout::centered_and_justified(egui::Direction::TopDown),
                |ui| ui.label("Choose a channel to display."),
            );
            self.cursor_readout(ui, palette, readout_height, most, None);
            self.right_click_menu(ui.ctx());
            return;
        }
        let hidden = match self.folding.persistence {
            Some(_) => 0,
            None => (0..self.channels.len())
                .filter(|&c| self.saves(c) && !self.shows(c))
                .count(),
        };
        self.decoding.record_line(ui, palette, hidden);
        let has_trace = !self.traces.is_empty();
        let strip_space = if has_trace {
            STRIP_HEIGHT + ui.spacing().item_spacing.y
        } else {
            0.0
        };
        let height = (ui.available_height() - strip_space - readout_space).max(0.0);
        let ground = ui.painter().add(egui::Shape::Noop);
        let mut panelled = false;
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
                let beside = Panel::width_beside(ui.available_width());
                let place = if tracks > 0.0 {
                    Place::Beside(beside)
                } else {
                    Place::Nowhere
                };
                let under = match &self.decoding.decode {
                    Some((_, state))
                        if tracks > 0.0 && !Panel::fits_beside(ui.available_width(), beside) =>
                    {
                        Panel::reserved_height(&state.panel, UNDER) + ui.spacing().item_spacing.y
                    }
                    _ => 0.0,
                };
                panelled = under > 0.0;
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
                        .grips(!self.picture.next());
                if let Some(shaping) = self.stage.shaping_mut() {
                    graph = graph.shaping(&mut shaping.shape).names(&names);
                }
                graph = graph.lanes_fill(height - tracks - under);
                if has_trace {
                    graph = graph.height(height - tracks - under);
                }
                // While editing, the lane stays, saying so where it holds nothing. Closed, it stays
                // while the annotations hold any: `Notes::Annotated` alone keeps its first
                // layout's decision, so a capture opened with none would lose the lane as the
                // editor that gave it its first note closes.
                if self.annotating.editor_open {
                    graph = graph.notes(Notes::Always).empty_notes(EMPTY_LANE);
                } else if self.navigating.navigation.annotated() {
                    graph = graph.notes(Notes::Always);
                }
                let rows = graph.least_height(ui.ctx());
                self.plot_least =
                    rows + tracks + under + strip_space + lines * (readout_height + gap) + gap;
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
                        // While editing, the form takes it, asking first where it has changes.
                        if self.annotating.editor_open {
                            self.annotating.editing.pick_id(&note.id);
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
        // The graph and the tracks under it, as far as the window shows them, without the panel.
        let tracks = match (&self.decoding.decode, &self.folding.persistence) {
            (Some((decode, _)), None) => decode.tracks_height(),
            _ => 0.0,
        };
        let mut drawn = Graph::shown(&plot.inner)
            .filter(|s| s.persistence.is_none())
            .map_or(plot.inner.rect, |s| s.picture);
        drawn.max.y += tracks;
        if let Some(shown) = Graph::shown(&plot.inner) {
            // Down to the panel's edge where that is under the tracks, else to the foot.
            let foot = plot.inner_rect.bottom();
            let foot = if panelled {
                drawn.max.y.min(foot)
            } else {
                foot
            };
            let at = shown.ground.with_max_y(foot);
            ui.painter().set(ground, look::sheet(palette, at));
        }
        (self.picture).drawn(ui.ctx(), drawn.intersect(plot.inner_rect));
        self.cursor_readout(ui, palette, readout_height, most, Some(&plot.inner));
        self.right_click_menu(ui.ctx());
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

    /// What the measurements panel reads of the capture this frame.
    fn readout<'a>(&'a self, answer: Option<&'a Answer>) -> measurements::Shown<'a> {
        let selection = self.state.selection.clone();
        let statistics = (answer.into_iter())
            .flat_map(|a| &a.statistics)
            .find(|s| Some(&s.interval) == selection.as_ref())
            .map(|s| &s.channels[..]);
        measurements::Shown {
            channels: self.named(),
            steps: &self.steps,
            free: self.cursor_step,
            timebase: self.timebase,
            traces: self.traces.iter().map(|t| t.channel).collect(),
            lanes: &self.lanes,
            cursors: self.cursors.resolved_ticks(),
            placed: self.cursors.ticks()[0].is_some(),
            moving: self.cursors.moving(),
            selection,
            statistics,
            shape: self.decoding.shape(),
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

    /// Cursor A's slot of the readout, or `b`, B's, in `rect`: its time as a button, or the box it
    /// opens, over a timeline whose graph gave `plot`.
    fn time_slot(
        &mut self,
        ui: &mut egui::Ui,
        palette: &Palette,
        rect: egui::Rect,
        (b, time): (bool, Option<&str>),
        plot: &egui::Response,
    ) {
        let Some(typing) = self.typing.as_mut().filter(|t| t.b == b) else {
            let button = cursor_time::button(ui, palette, rect, if b { "B" } else { "A" }, time);
            let button = button.on_hover_text(match time {
                Some(_) => "Type a time",
                None => "Type a time, or click the plot to place A, then B",
            });
            self.live_slot(ui, button.id);
            if button.clicked() {
                self.typing = Some(Typing::new(b, time));
                ui.ctx().request_repaint();
            }
            return;
        };
        let clock = (self.timebase, self.cursor_step, self.length);
        let Some(ended) = typing.show(ui, palette, rect, clock) else {
            return;
        };
        match &ended {
            Typed::Wrong(why) => return Graph::say(plot, why),
            &Typed::Taken(Some(tick)) => {
                match b {
                    true => self.cursors.place_b_at(tick),
                    false => self.cursors.place_a_at(tick),
                }
                self.cursors.bring_into_view(tick);
            }
            Typed::Taken(None) | Typed::Escaped | Typed::Left => {}
        }
        if !matches!(ended, Typed::Left) {
            plot.request_focus();
        }
        self.typing = None;
        ui.ctx().request_repaint();
    }

    /// A slot of the readout, read out as it changes, but not at each move of a drag.
    fn live_slot(&self, ui: &egui::Ui, id: egui::Id) {
        live(ui, id);
        if self.cursors.moving() {
            ui.ctx().accesskit_node_builder(id, |node| node.set_busy());
        }
    }

    /// The readout: the cursors' times, which the reader can type over where the graph drew the
    /// timeline and gave `plot`, Clear, Copy and the Measurements panel.
    fn cursor_readout(
        &mut self,
        ui: &mut egui::Ui,
        palette: &Palette,
        height: f32,
        most: f32,
        plot: Option<&egui::Response>,
    ) {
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
        let view = self.folding.view_marks(self.timebase, self.cursor_step);
        // Whether there is a cursor line, and a selection's.
        let (cursor, span) = match &view {
            Some(v) => (v.cursor.is_some(), v.span.is_some()),
            None => (a.is_some(), self.state.selection.is_some()),
        };
        // The trim just made, which Clear takes back before the marks.
        let trim = self
            .last_trim
            .map(|c| format!("Clear the trim of {}", self.named()[c].name));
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
        let (mut copy, mut every) = (false, false);
        // Every pair is of edges both cursors are at rest on, in the timeline.
        let pairs = measurements.pairs.open() && open;
        let placed = self.cursors.resolved_ticks();
        let can_pair = view.is_none()
            && (pairs || (placed[0].is_some() && placed[1].is_some() && !self.lanes.is_empty()));
        // The timeline's plot, where there is one: under a persistence view no time is typed.
        let plot = plot.filter(|_| view.is_none());
        ui.horizontal_wrapped(|ui| {
            let slot = readout_slot(ui);
            // On a line of their own, the times take what there is.
            let own = || (ui.available_width() - 2.0 * ui.spacing().item_spacing.x) / 4.0;
            let width = slot.unwrap_or_else(own).clamp(0.0, *TIME_SLOT.end());
            for ((name, time), width) in slots.into_iter().zip([width, width, 2.0 * width]) {
                let b = name == "B";
                if let Some(plot) = plot.filter(|_| name == "A" || (b && a.is_some())) {
                    let (_, rect) = ui.allocate_space(egui::vec2(width, height));
                    self.time_slot(ui, palette, rect, (b, time.as_deref()), plot);
                    continue;
                }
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
                self.live_slot(ui, label.id);
                if view.is_none() && a.is_none() {
                    label.on_hover_text("Click the plot to place A, then B");
                }
            }
            if slot.is_none() {
                ui.end_row();
            }
            let [clear, copy_lines, toggle, every_pair] = READOUT_BUTTONS;
            let button = |text| egui::Button::new(text).min_size(egui::vec2(0.0, height));
            if ui
                .add_enabled(cursor || span || trim.is_some(), button(clear))
                .on_hover_text(trim.as_deref().unwrap_or("Clear cursors and selection"))
                .clicked()
            {
                match (&view, &trim) {
                    // The view's own marks, which the graph clears as it takes the key (E4), or the
                    // trim just made, which it takes back.
                    (Some(_), _) | (_, Some(_)) => self.press = Some(egui::Key::Escape),
                    (None, None) => {
                        self.cursors.clear();
                        self.state.selection = None;
                    }
                }
                ui.request_repaint();
            }
            copy = ui
                .add_enabled(copyable, button(copy_lines))
                .on_hover_text("Copy the readout's lines")
                .clicked();
            if ui
                .add(
                    egui::Button::selectable(open, toggle)
                        .frame_when_inactive(true)
                        .min_size(egui::vec2(0.0, height)),
                )
                .clicked()
            {
                measurements.open = !open;
                measurements.pairs.close();
                measurements.for_pairs = false;
            }
            every = ui
                .add_enabled(
                    can_pair,
                    egui::Button::selectable(pairs, every_pair)
                        .frame_when_inactive(true)
                        .min_size(egui::vec2(0.0, height)),
                )
                .on_hover_text("Find every pair of edges like the two the cursors are on")
                .on_disabled_hover_text("Place A and B on edges first")
                .clicked();
        });
        let shown = self.readout(answer.as_deref());
        if every {
            match (pairs, placed) {
                (false, [Some(a), Some(b)]) => {
                    let [on_a, on_b] = self.cursors.channels();
                    let digital = shown.digital();
                    measurements.pairs.ask([(a, on_a), (b, on_b)], digital);
                }
                _ => {
                    measurements.pairs.close();
                    measurements.open &= !std::mem::take(&mut measurements.for_pairs);
                }
            }
        }
        if view.is_none()
            && let Some(why) = measurements.update(ui.ctx(), &self.viewer, &shown)
            && let Some(plot) = plot
        {
            Graph::say(plot, &why);
        }
        if measurements.pairs.open() && !measurements.open {
            (measurements.open, measurements.for_pairs) = (true, true);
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
        let mut went = None;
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
                None => went = measurements.show(&mut panel, palette, &shown, most),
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
        if let Some(went) = went {
            self.go_to_pair(went);
        }
    }
}

#[cfg(test)]
mod tests;
