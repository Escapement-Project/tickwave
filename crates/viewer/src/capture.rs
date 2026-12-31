mod add_row;
mod annotating;
mod begun;
mod beside;
pub mod body;
mod channel;
mod decoder;
mod decoding;
mod digital;
mod folding;
mod followed;
mod going;
mod handed;
mod left;
pub mod made;
mod measures;
mod navigating;
mod noted;
mod off;
mod over_foot;
mod readout;
mod reworked;
pub mod right_click;
mod rows;
mod saving;
pub mod sending;
mod sharing;
mod shelved;
mod showing;
mod stage;
mod tabbing;
mod taken_over;
mod taking;
mod undoing;
mod worked_out;
mod writing;

use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use eframe::egui;
use escapement_tickwave_decode::recipe::{Recipe, Registry};
use escapement_tickwave_egui::shelf::{Export, List, ShelfState};
use escapement_tickwave_egui::view::format::annotations::{self, Analysis};
use escapement_tickwave_egui::view::format::mapping::Mapping;
use escapement_tickwave_egui::view::format::model::Ratio;
use escapement_tickwave_egui::view::format::record::MAX_BUNDLE;
use escapement_tickwave_egui::view::{ChannelInfo, ChannelKind, Error, Recording, time};
use escapement_tickwave_egui::{
    Cursors, Graph, Lengths, Names, Notes, Overview, Palette, ShapeChange, Shown, ViewState,
    Viewer, ViewerOptions, Wheel, Window, Y,
};
use escapement_tickwave_present::persistence::By;
use escapement_tickwave_present::trail::Trail;
use escapement_tickwave_render::{Ask, Unfold};
use escapement_tickwave_words::{Marked, in_english, of, tr, tr_mark};

use self::annotating::{Annotating, OWN_LEAD, PROBLEMS_LEAD, SidecarProblems};
use self::begun::Begun;
use self::beside::Beside;
use self::channel::AtNames;
use self::decoding::Decoding;
use self::folding::Folding;
use self::left::Stored;
use self::made::Again;
use self::navigating::Navigating;
#[cfg(test)]
pub use self::off::{
    BY_ADDRESS, CAPTURE_SIDECAR, MERGE_UNEDITED, UNFINISHED, UNFINISHED_SIDECAR, UNSAVED,
};
pub use self::off::{NO_SETUP, OPENING, Offer, SAVING, Saves, UNREAD};
pub use self::reworked::{Lost, Refused, Rework, Reworking};
use self::right_click::RightClick;
use self::rows::Rows;
use self::saving::Saving;
use self::shelved::{Reveal, Revealed};
pub use self::showing::Showing;
pub use self::stage::{Saved, Stage};
pub use self::taken_over::places;
use self::undoing::Undoing;
use self::worked_out::Works;
use self::writing::{About, Then, Writing};
use crate::annotation_edit::{self, Change, Document, Editing, Elsewhere, Landed, SavedNotes};
use crate::capture_list::{Shaping, TableFields, TakenSetup};
use crate::carry;
use crate::convert::{Adding, First};
use crate::explain::Failure;
use crate::export_form;
use crate::facts;
use crate::figure::{Figure, Shows};
use crate::folders::filename;
use crate::keys;
use crate::left::Left;
use crate::look;
use crate::merge::{Input, Merging, stem_of};
use crate::navigation::{self, OpenAt};
use crate::picture::Picture;
use crate::preferences::Held;
use crate::said::{Listed, Said};
use crate::settings::Settings;
use crate::sidecar::Sidecar;
use crate::source::{Hand, Loaded, Source};
use crate::undo::{NO_PRESS, SETUP_TAKEN};

/// Seconds of input time an open, or the plot's data, may take before the window says it is
/// still loading: the web's `STALL_MS`.
pub const STALL: f64 = 5.0;
pub const STILL_LOADING: Marked = tr_mark!("Still loading after 5 s.");

pub struct Capture {
    /// What its bytes are read from, and where it stands among the files.
    pub source: Source,
    /// What opens it again, as the list of recent ones has it. None for a merge that isn't saved.
    pub place: Option<String>,
    /// The recording and its sidecar are shown as their files had them then.
    read_at: SystemTime,
    /// Whether it is a recording, a capture being shaped, a merge being made, or what Save wrote.
    pub stage: Stage,
    /// The Save of a capture shaped or a merge, while it's under way.
    saving: Option<Saving>,
    viewer: Arc<Viewer>,
    /// The bytes of decoded data its viewer may keep, once told.
    room: Option<usize>,
    state: ViewState,
    /// The windows the plot has shown.
    trail: Trail,
    cursors: Cursors,
    /// How tall what stands under the rows is, as last drawn, and the button there.
    under_rows: f32,
    adds_from: Option<egui::Response>,
    /// The channels worked out from others here.
    pub works: Works,
    /// Why no other recording can join this one now, and whether the reader asked for one, from a
    /// folder where true.
    joins_off: Option<Marked>,
    joins: Option<bool>,
    corner: Option<Beside>,
    /// How much of its lane's right end the window draws in.
    lane_taken: f32,
    shelf: ShelfState,
    /// Where the rows scroll to as they are next drawn, and the row that comes into sight.
    scroll: Option<f32>,
    tabbing: tabbing::Tabbing,
    reveal: Option<Reveal>,
    revealed: Option<Revealed>,
    right_click: RightClick,
    at_names: AtNames,
    timebase: Ratio,
    cursor_step: Ratio,
    /// Each channel's reading step: the ticks one tick of its source spans.
    steps: Vec<Ratio>,
    channels: Vec<ChannelInfo>,
    rows: Rows,
    /// The channels with a row of how long each pulse lasts.
    lengths: Lengths,
    /// When the viewer last went busy, in input time, while it stays so.
    busy_since: Option<f64>,
    annotating: Annotating,
    decoding: Decoding,
    navigating: Navigating,
    folding: Folding,
    undoing: Undoing,
    /// What a merge goes on with of what was shown before it.
    begun: Begun,
    /// How it opens as it was saved.
    stored: Stored,
    /// Where the file of where the reader left off has it, as this window last read or wrote that.
    /// None once nothing is kept of it.
    had: Option<Left>,
    /// How the reader had it before `go_back` put it back as it was saved.
    before: Option<Left>,
    length: i64,
    /// Home, pressed for the plot with the focus elsewhere, which the graph takes as it next draws.
    pub press: Option<egui::Key>,
    pub picture: Picture,
    /// The export's form, while it is open.
    pub exporting: Option<export_form::Form>,
    /// The trim that the scissors take back, as the graph drew last.
    last_trim: Option<ShapeChange>,
    /// Every trace fits the values in view, and no scale takes a gesture (`heed`).
    fitted: bool,
    /// What the wheel does over the plot (`heed`).
    wheel: Wheel,
    /// What it is, as it opened, and as it has grown since.
    described: facts::Described,
    /// What the graph drew last, for the timing log: the window, each trace's value range and
    /// where the plot lies.
    #[cfg(feature = "figures")]
    drawn: String,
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

/// What `Capture::show` drew.
struct Drawn {
    shown: Shown,
    /// What takes the focus from the shelf.
    focus: egui::Id,
}

/// The timing log's line of what the graph drew in `rect`: the window, each trace's range, and
/// where a driver points, the plot's span across, the first row's top and the graph's foot.
#[cfg(feature = "figures")]
fn figures_of(shown: &Shown, rect: egui::Rect) -> String {
    use std::fmt::Write as _;
    let mut out = format!("{}..{}", shown.window.start, shown.window.end);
    for (_, (lo, hi)) in &shown.traces {
        let _ = write!(out, " {lo}..{hi}");
    }
    // The strip and the axis are over the first row.
    let top = rect.top() + shown.rows.first().map_or(0.0, |(_, row)| row.at.min);
    let (p, foot) = (&shown.plot, rect.bottom());
    let _ = write!(out, " ; {} {} {top} {foot}", p.start, p.end);
    out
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

/// The sidecar `r` has bundled, where it has one.
fn bundled(r: &Recording) -> Option<Sidecar> {
    let bundle = r.bundled_sidecar(MAX_BUNDLE).ok()??;
    Sidecar::from_bundle(PathBuf::new(), bundle.files).ok()
}

/// Its hand-written file.
fn bundled_hand(r: &Recording) -> Option<String> {
    Some(bundled(r)?.hand)
}

fn analog(kind: ChannelKind) -> bool {
    matches!(kind, ChannelKind::Analog | ChannelKind::Derived { .. })
}

/// The wheel over the names column, left of the plot, and where it `scrolls` over the plot too,
/// scrolls the rows of the scroll area `ui` is in, the value scales aside: called after the graph,
/// which leaves the wheel there and zooms a scale's values with it.
fn scroll_rows(ui: &egui::Ui, shown: &Shown) {
    let rows = ui.clip_rect();
    let on_scale = shown.scales.iter().any(|&s| ui.rect_contains_pointer(s));
    if on_scale || !ui.rect_contains_pointer(rows) {
        return;
    }
    let dy = ui.input_mut(|input| std::mem::take(&mut input.smooth_scroll_delta.y));
    if dy != 0.0 {
        ui.scroll_with_delta_animation(egui::vec2(0.0, dy), egui::style::ScrollAnimation::none());
    }
}

/// The lane's words where no annotation lies on a channel shown: the web's `EMPTY_LANE`.
const CURSORS: Marked = tr_mark!("The cursors asked for are outside the tick range.");
const EMPTY_LANE: Marked = tr_mark!("No notes on the channels shown");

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
            message: tr!("Could not open {name}: {why}", name, why),
        };
        let size = match source.file() {
            Some(file) => {
                let metadata = file.metadata().map_err(|error| other(&error))?;
                if !metadata.is_file() {
                    return Err(other(&tr!("Choose a capture file")));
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
        let (stored, expected, channels) = viewer.recording(|recording| {
            let view = recording.stored_view().ok().flatten();
            let stored = Stored::of(recording, view.as_ref());
            let expected = carry::expected_in(view.as_ref());
            (stored, expected, recording.channels().to_vec())
        });
        let visible = &stored.shown;
        let mut order = visible.clone();
        order.extend((0..channels.len()).filter(|index| !visible.contains(index)));
        let rows = Rows::new(&channels, order, visible, Y::Whole);
        let (tables, recipe, decode_problem) = viewer.recording(decoders_of);
        let name = opened.source.name();
        let described = viewer.recording(|r| facts::describe(r, &name, opened.size));
        let (length, timebase, cursor_step, steps) = viewer.recording(|r| {
            let timebase = r.timebase();
            let steps = (0..r.channels().len())
                .map(|c| r.mapping(c).map_or(Ratio::ONE, |m| m.m()))
                .collect();
            let sources = r.sources().iter().map(|s| (s.stretch, s.timebase));
            let step = facts::finest(timebase, sources);
            (r.length(), timebase, step, steps)
        });
        let mut capture = Self {
            source: opened.source,
            read_at: opened.read_at,
            place: None,
            stage: Stage::Recording,
            saving: None,
            busy_since: None,
            viewer: Arc::new(viewer),
            room: None,
            state: ViewState::default(),
            trail: Trail::default(),
            cursors: Cursors::default(),
            under_rows: add_row::TALL,
            adds_from: None,
            works: Works::default(),
            joins_off: None,
            joins: None,
            corner: None,
            lane_taken: 0.0,
            shelf: ShelfState::default(),
            scroll: None,
            tabbing: tabbing::Tabbing::default(),
            reveal: None,
            revealed: None,
            right_click: RightClick::default(),
            at_names: AtNames::default(),
            timebase,
            cursor_step,
            steps,
            channels,
            rows,
            annotating: Annotating::new(opened.sidecar, opened.placed, opened.problems),
            decoding: Decoding::new(tables, decode_problem, expected, stored.hidden.clone()),
            navigating: Navigating::default(),
            folding: Folding::default(),
            undoing: Undoing::default(),
            begun: Begun::default(),
            lengths: Lengths::default(),
            stored,
            had: Some(Left::default()),
            before: None,
            length,
            press: None,
            picture: Picture::default(),
            exporting: None,
            last_trim: None,
            fitted: false,
            wheel: Wheel::Zooms,
            described,
            #[cfg(feature = "figures")]
            drawn: String::new(),
        };
        capture.state.window = capture.stored.window();
        capture.begin(ctx, recipe);
        capture
    }

    /// Starts what is read of the recording from the first frame: the decoders of `recipe`, the
    /// persistence tables, and the catalog of the annotations.
    fn begin(&mut self, ctx: &egui::Context, recipe: Recipe) {
        if !recipe.analyses.is_empty() {
            self.decode(ctx, recipe);
        }
        self.read_views();
        (self.navigating.navigation).load(ctx, vec![Arc::clone(&self.viewer)]);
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
        if !target.cursors.is_empty() {
            self.mark(&target.cursors);
        }
        if let Some(id) = target.id {
            self.navigating.target = Some(id);
        }
        if let Some(id) = target.persistence {
            self.folding.show_table(Some(id));
        }
    }

    /// Places cursor A at the first of `times`, and B at the second, inside the capture, in place of
    /// those there are.
    fn mark(&mut self, times: &[time::TimeSpec]) {
        let rate = self.viewer.recording(|r| r.timebase());
        let ticks: Option<Vec<_>> = times.iter().map(|t| time::to_ticks(t, rate)).collect();
        let (Some(ticks), Some(extent)) = (ticks, self.extent()) else {
            self.navigating.problem = Some(of(CURSORS).into());
            return;
        };
        self.cursors.clear();
        for tick in ticks.into_iter().take(2) {
            self.cursors.place_at(tick.clamp(extent.start, extent.end));
        }
    }

    /// The persistence view shown, by its table's id.
    #[cfg(test)]
    pub fn persistence(&self) -> Option<&str> {
        self.folding.shown()
    }

    /// Goes on with the persistence views of `shown`, the same recording: a sidecar opened over it
    /// keeps the one that shows where it still declares it, and those the reader set up.
    pub fn carry_views(&mut self, shown: &Capture) {
        self.folding.carry(&shown.folding);
    }

    pub fn poll_navigation(&mut self) {
        self.navigating
            .poll(&mut self.state, &mut self.decoding.decode, self.length);
    }

    /// The document's changes as they land, which the viewer already reads: the catalog is read
    /// again, and a decode binds again where the decoded items' aliases changed. The decoders as
    /// the reader changed them go into the document, read first where it isn't. Called every frame,
    /// whatever is open.
    pub(super) fn follow_document(&mut self, ctx: &egui::Context) {
        self.heed_presses(ctx);
        let chosen = self.navigating.navigation.selected_id();
        // One that only the list has, as its writer's on a recording followed, goes with none.
        let chosen =
            chosen.filter(|id| (self.annotating.editing.document()).is_some_and(|d| d.has(id)));
        let landed = (self.annotating.editing).poll(ctx, &self.decoding.registry());
        if let Some(document) = self.annotating.editing.document_mut() {
            document.pressed(self.undoing.press());
        }
        // After the poll: a document read in this frame doesn't know the shape yet.
        let left_out = (0..self.channels.len()).filter(|&c| !self.saves(c));
        let left_out = left_out.collect();
        if let Some(shaping) = self.stage.shaping_mut() {
            shaping.shape.set_left_out(left_out);
            let moves = shaping.shape.note_moves(&self.channels);
            self.move_views(&moves);
            self.shape_notes(moves);
        }
        match landed {
            Some(Landed::Shown { aliases, made }) => {
                if self.take_notes(ctx) && aliases {
                    self.decoding.restart();
                }
                if let Some(made) = made {
                    self.note_made(made);
                }
            }
            Some(Landed::Back {
                aliases,
                tables,
                expected,
                made,
            }) => {
                let aliases = self.take_notes(ctx) && aliases;
                self.decoding.take_back(
                    ctx,
                    &self.source,
                    &self.annotating.viewed,
                    aliases,
                    (&tables, expected),
                );
                if let Some(made) = made {
                    self.folding.stand(None);
                    self.note_discarded(made);
                }
            }
            Some(Landed::Saved(saved)) => self.take_saved(*saved),
            None => {}
        }
        self.take_turns(ctx);
        let navigation = &mut self.navigating.navigation;
        // One deleted goes from the shelf at once, not once the catalog is read again.
        if let (Some(document), Some(id)) = (self.annotating.editing.document(), chosen)
            && !document.has(&id)
        {
            navigation.unselect();
        }
        self.follow_note(ctx);
    }

    /// Takes in what a Save of the notes wrote.
    fn take_saved(&mut self, saved: SavedNotes) {
        let SavedNotes {
            sidecar,
            placed,
            view,
            tables,
            laid,
            rewritten,
        } = saved;
        if let Some([was, is]) = rewritten {
            self.undoing.rewritten(&was, &is);
        }
        self.laid_saved(laid);
        self.stored = (self.viewer).recording(|r| Stored::of(r, view.as_ref()));
        self.decoding.saved = Arc::new(tables);
        self.decoding.expect_saved = carry::expected_in(view.as_ref());
        self.before = None;
        self.annotating.sidecar = sidecar;
        self.annotating.placed = placed;
        self.read_at = SystemTime::now();
        *self.annotating.viewed() = self.annotating.read_sidecar();
        self.is_filed();
    }

    /// Takes in the document's notes as they are now. Whether the decoders can read an alias of one of
    /// their items among them: a recording followed is read with none until it's finished.
    fn take_notes(&mut self, ctx: &egui::Context) -> bool {
        self.read_list(ctx);
        if self.show_notes() {
            return false;
        }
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
        self.open_document(ctx);
        self.decoding.recipe = recipe;
        // It was of the tables that these take the place of.
        self.decoding.problem = None;
        self.change_document(ctx, Change::Decoders(text));
    }

    /// The errors the reader expects into the document, where they are others than it has.
    fn take_expected(&mut self, ctx: &egui::Context) {
        if self.decoding.expected() == self.decoding.expect_written {
            return;
        }
        let expected = self.decoding.expected().to_vec();
        self.open_document(ctx);
        self.decoding.expect_written = expected.clone();
        self.change_document(ctx, Change::Expected(expected));
    }

    /// Has `change`, which comes of the reader's last press, go into the document, the sidecar read
    /// first where it isn't.
    fn change_document(&mut self, ctx: &egui::Context, change: Change) {
        self.open_document(ctx);
        let press = self.undoing.press();
        self.annotating.editing.take(ctx, press, change);
    }

    /// Decodes with `recipe` in place of the decoders running.
    fn decode(&mut self, ctx: &egui::Context, recipe: Recipe) {
        (self.decoding).start(ctx, &self.source, &self.annotating.viewed, recipe);
    }

    fn editing_mode(&self) -> annotation_edit::Mode {
        annotation_edit::Mode {
            placed: self.annotating.placed,
            held: self.stage.shaping().is_some(),
            makes: self.stage.reworked().map(|r| r.makes().clone()),
        }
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
                    self.editing_mode(),
                ),
                Err(why) => Editing::Failed(why),
            };
            self.begin_document(ctx);
        }
    }

    /// Has a merge's document say what came with the recording it began with, which is in no file of the
    /// merge's: Undo goes back to there.
    fn begin_document(&mut self, ctx: &egui::Context) {
        if self.stage.merging().is_none() {
            return;
        }
        let decoders = annotations::recipe_text(&self.decoding.recipe.to_tables());
        let expected = self.decoding.expect_written.clone();
        for change in [Change::Decoders(decoders), Change::Expected(expected)] {
            self.annotating.editing.take(ctx, NO_PRESS, change);
        }
    }

    /// What another in its place, or the window's close, would lose of the annotations: all of
    /// `editing_changed`, or the notes' changes alone where the decoders, the rows that channels share
    /// and the persistence views are `kept` for the recording to open with again.
    pub fn editing_lost(&self, kept: bool) -> bool {
        self.notes_landing()
            || match kept {
                true => (self.annotating.editing.document()).is_some_and(Document::notes_changed),
                false => self.editing_changed(),
            }
    }

    /// Whether a change to what is on it is on its way into the text.
    pub fn changing(&self) -> bool {
        let decode = self.decoding.decode.as_ref();
        decode.is_some_and(|(decode, _)| decode.recipe() != self.decoding.recipe)
            || match &self.annotating.editing {
                Editing::Loading { changes, .. } => !changes.is_empty(),
                Editing::Ready(document) => document.changing(),
                Editing::Idle | Editing::Failed(_) => false,
            }
    }

    /// Whether the reader has changed a note in a way the document doesn't say yet, or asked for Undo or
    /// Redo, which may.
    fn notes_landing(&self) -> bool {
        matches!(self.annotating.wants, Some(About::Remove(..)))
            || self.undoing.under_way()
            || (self.annotating.editing.document()).is_some_and(Document::notes_landing)
    }

    /// The sidecar it opened with was read at `address`, where it was read at one.
    pub fn sidecar_from(&mut self, address: Option<String>) {
        self.annotating.address = address.map(|url| (url, self.annotating.sidecar.clone()));
    }

    /// The annotations have changes not saved, or the shaped capture isn't saved as it stands.
    pub fn unsaved(&self) -> bool {
        self.editing_changed() || self.capture_changed() || self.notes_landing()
    }

    /// The annotation document has changes not saved, or the persistence views have: on a capture
    /// shaped, there are notes or decoders on it. Of a recording whose channels have changed, those.
    pub fn editing_changed(&self) -> bool {
        self.stage.reworked().is_some() || self.notes_changed()
    }

    fn notes_changed(&self) -> bool {
        if self.stage.merging().is_some() {
            return self.merge_changed();
        }
        let document = match self.annotating.editing.document() {
            Some(d) if d.held() => d.notes() > 0 || !self.decoding.recipe.analyses.is_empty(),
            Some(d) => d.changed(),
            None => false,
        };
        document || self.folding.lays.unsaved()
    }

    /// A sidecar saved for the recording since says otherwise than the one in it, which has the
    /// notes the capture has.
    pub fn sidecar_since(&self) -> bool {
        (self.annotating.sidecar.as_ref()).is_some_and(|sidecar| {
            self.viewer.recording(bundled_hand).as_ref() != Some(&sidecar.hand)
        })
    }

    /// Where the recording stands among the files: its file's path, or its name in its zip's
    /// folder; an address's name alone. Its sidecar goes beside it.
    pub fn path(&self) -> PathBuf {
        self.source.path()
    }

    /// Keeps about `bytes` of decoded data at the most.
    pub fn give_room(&mut self, bytes: usize) {
        if self.room != Some(bytes) {
            self.viewer.resize_cache(bytes);
            self.room = Some(bytes);
        }
    }

    #[cfg(test)]
    pub fn room(&self) -> Option<usize> {
        self.room
    }

    /// What it was opened as: a file's name, a capture's before it's converted, or a merge's.
    pub fn name(&self) -> String {
        let shaping = self.stage.shaping();
        match shaping.map(|shaping| (shaping.first(), shaping)) {
            Some((Some(first), _)) => first.name.clone(),
            Some((None, merging)) => merging.recording(),
            None => self.source.name(),
        }
    }

    /// Where it's read from, as a whole path or an address.
    pub fn at(&self) -> Option<String> {
        match &self.source {
            Source::Url(http) => Some(http.url().into()),
            source => Some(source.read_from()?.display().to_string()),
        }
    }

    /// The recording's extent.
    pub fn extent(&self) -> Option<Range<i64>> {
        self.viewer.recording(|r| r.extent())
    }

    #[cfg(test)]
    pub fn place_cursors(&mut self, [a, b]: [i64; 2]) {
        self.cursors.place_a_at(a);
        self.cursors.place_b_at(b);
    }

    #[cfg(test)]
    pub fn cursor_ticks(&self) -> [Option<i64>; 2] {
        self.cursors.ticks()
    }

    /// Shows `window`, as a pan or a zoom does.
    #[cfg(test)]
    pub fn set_window(&mut self, window: Range<i64>) {
        self.state.window = Window::At(window);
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
        self.rows.shown().collect()
    }

    /// Every channel, in the order the graph's rows take them.
    #[cfg(test)]
    pub fn order(&self) -> &[usize] {
        &self.rows.order
    }

    /// The traces shown, in the order the graph takes them: the first supplies the overview.
    #[cfg(test)]
    pub fn trace_order(&self) -> Vec<usize> {
        self.rows.traces.iter().map(|t| t.channel).collect()
    }

    /// Decodes `recipe`, as a decoder added in the decoder dialog does.
    #[cfg(test)]
    pub fn decode_with(&mut self, ctx: &egui::Context, recipe: Recipe) {
        let written = self.decoding.recipe.clone();
        self.decode(ctx, recipe);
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
            self.shelf.show_item();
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

    /// Whether the notes' document is being read, or a change to it is under way.
    #[cfg(test)]
    pub fn notes_busy(&self) -> bool {
        match &self.annotating.editing {
            Editing::Loading { .. } => true,
            Editing::Ready(document) => !document.idle() || document.queued(),
            Editing::Idle | Editing::Failed(_) => false,
        }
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

    /// Whether the plot's data has been on its way for `STALL` seconds of input time at
    /// `now`, by the last frame's account.
    pub fn stalled(&self, now: f64) -> bool {
        self.busy_since.is_some_and(|since| now - since >= STALL)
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
            && now - since < STALL
        {
            ctx.request_repaint_after_secs((since + STALL - now) as f32);
        }
    }

    /// What there is to say of it at input time `now`, what comes first of it first: what went
    /// wrong, what is under way, where a copy of the notes went, why the decoders' change didn't go
    /// into the sidecar, and what a conversion found.
    pub fn says(&self, now: f64) -> Vec<Said> {
        let notes = self.annotating.editing.document();
        let under_way = [
            self.save_line(),
            notes.and_then(Document::write_line),
            (self.stalled(now)).then(|| of(STILL_LOADING).to_owned()),
            self.navigating.status(),
            self.unread(),
        ];
        let copied = notes.and_then(Document::notice).map(str::to_owned);
        let unwritten = notes.and_then(Document::unwritten).map(str::to_owned);
        (self.failure().map(Said::Problem).into_iter())
            .chain(under_way.into_iter().flatten().map(Said::UnderWay))
            .chain(copied.map(Said::Notice))
            .chain(unwritten.map(Said::Problem))
            .chain(self.found().map(Said::Notice))
            .collect()
    }

    /// What the last Save wrote, and how the recording opens since, while nothing has changed.
    pub fn saved(&self) -> Option<String> {
        if self.unsaved() {
            return None;
        }
        let notes = self.annotating.editing.document();
        let written = matches!(self.stage, Stage::Saved(_));
        (notes.and_then(|d| d.last_saved(!self.opens_otherwise())))
            .or_else(|| written.then(|| tr!("Saved {file}", file = self.name())))
    }

    /// What Save says it does with the notes, the decoders and how it opens.
    pub fn saves_to(&self) -> String {
        match (self.annotating.own_sidecar(), self.source.file()) {
            (Some((sidecar, true)), Some(recording))
                if sidecar.path.parent() == recording.parent() =>
            {
                tr!(
                    "Save the notes, the decoders and how it opens to {file}, beside the recording",
                    file = filename(&sidecar.path)
                )
            }
            (Some((sidecar, true)), _) => tr!(
                "Save the notes, the decoders and how it opens to {file}",
                file = filename(&sidecar.path)
            ),
            (Some((sidecar, false)), _) => tr!(
                "Save the notes, the decoders and how it opens as {file}",
                file = filename(&sidecar.path)
            ),
            (None, Some(recording)) => tr!(
                "Save the notes, the decoders and how it opens in {file}",
                file = filename(recording)
            ),
            (None, None) => tr!(
                "Save the notes, the decoders and how it opens as {file}",
                file = self.name()
            ),
        }
    }

    /// What a conversion or a merge found.
    fn found(&self) -> Option<String> {
        match &self.stage {
            Stage::Recording | Stage::Followed(_) | Stage::Reworked(_) => None,
            // It's said under the rows.
            Stage::Shaped(_) => None,
            Stage::Saved(saved) => saved.found(),
        }
    }

    /// Whether the list of notes is open.
    pub fn lists_notes(&self) -> bool {
        self.shelf.opened() == Some(&List::Notes)
    }

    /// Whether a note is being written.
    pub fn editing(&self) -> bool {
        self.annotating.writing.is_some()
    }

    /// What a note to write waits for.
    fn unread(&self) -> Option<String> {
        let waits = self.annotating.wants.is_some();
        let reads = matches!(self.annotating.editing, Editing::Loading { .. });
        (waits && reads).then(|| tr!("Reading the sidecar…").to_owned())
    }

    /// Asks whether to put the notes, the decoders and the persistence views back as they were last
    /// saved.
    pub fn ask_discard(&mut self) {
        self.leave_form(Then::Discard);
    }

    /// Has the notes read, where nothing has: for what saves them elsewhere, or adds to them.
    pub fn read_notes(&mut self, ctx: &egui::Context) {
        if self.off(Offer::Annotate).is_none() && matches!(self.annotating.editing, Editing::Idle) {
            self.open_document(ctx);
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
        if to.is_none() && self.annotating.editing.document().is_none() {
            // Only the view has changed, and nothing has read the notes yet.
            return self.change_document(ctx, Change::Save(opens));
        }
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
        input.on = Some(self.on());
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

    /// Shapes the merge this recording previews, as `merging` merged it: the graph has a band a
    /// recording over its rows. Reads where each channel's data lies, so it belongs off the frame.
    pub fn start_merging(&mut self, merging: Merging) {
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
            merging,
            &self.source.name(),
            &self.channels,
            self.spans(),
            &self.mappings(),
            self.timebase,
        );
        shaping.shape.set_groups(groups);
        shaping.set_clocks(&self.channels, &self.steps);
        self.shape(shaping);
    }

    /// Has the rows be `shaping`'s table.
    fn shape(&mut self, mut shaping: Shaping) {
        shaping.edges = self.edges();
        shaping.names = self.viewer.names(&[]);
        for c in (0..self.channels.len()).filter(|&c| !shaping.holds(c)) {
            self.rows.set(c, false);
        }
        self.stage = Stage::Shaped(Box::new(shaping));
    }

    /// How many edges each digital channel has, which its index counts.
    fn edges(&self) -> Vec<Option<u64>> {
        let digital = |c: &ChannelInfo| c.kind == ChannelKind::Digital;
        let going = AtomicBool::new(false);
        let count = |r: &Recording, c| r.edge_count(c, 0, r.length(), &going).ok();
        let each = self.channels.iter().enumerate();
        (self.viewer).recording(|r| {
            each.map(|(c, of)| count(r, c).filter(|_| digital(of)))
                .collect()
        })
    }

    /// Puts the rows of `first` first in a recording just opened, whose traces' scales are as they start.
    fn order_first(&mut self, first: Vec<usize>) {
        let shown: Vec<usize> = self.rows.shown().collect();
        self.rows.put_first(first);
        let order = std::mem::take(&mut self.rows.order);
        self.rows = Rows::new(&self.channels, order, &shown, self.rows.scale);
    }

    /// `fields`, kept from another list, on this one.
    pub fn restore_fields(&mut self, fields: TableFields) {
        if let Some(shaping) = self.stage.shaping_mut() {
            shaping.restore_fields(&fields);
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
        self.shape(shaping);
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

    /// Removes its spool files, and those of the capture Save wrote this from, as the process is
    /// about to end: any thread that holds a source would keep its file past that. One that reads a
    /// file has it open, and isn't waited for.
    pub fn remove_spools(&self) {
        let inputs = self.merged_so_far();
        let sources = inputs.iter().map(|i| &i.source).chain([&self.source]);
        let followed = self.stage.followed().into_iter();
        let spools = followed.flat_map(followed::Followed::spools);
        let spools = spools.chain(self.earlier_spools());
        for spool in sources.filter_map(Source::spool).chain(spools) {
            let _ = std::fs::remove_file(spool);
        }
        let saved = match &self.stage {
            Stage::Saved(saved) => Some(saved),
            stage => stage.reworked().and_then(|r| r.saved()),
        };
        if let Some(saved) = saved {
            saved.again.remove_spools();
        }
        if let Some(first) = &self.begun.first {
            first.capture.remove_spools();
        }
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

    /// Stands as `shown` does, the same capture this was converted again from to add a channel, or the
    /// same capture or merge made again to go `on` as it is: its list and shape too.
    pub fn take_over(&mut self, ctx: &egui::Context, shown: &mut Capture, on: bool) {
        shown.note_changed();
        let (Some(shaping), Some(was)) = (self.stage.shaping_mut(), shown.stage.shaping_mut())
        else {
            return;
        };
        shaping.take_over(was, on);
        let form = shown.works.form.as_ref();
        if let Some((name, levels)) = form.and_then(|f| Some((f.adds.as_ref()?, &f.levels)))
            && let Some(made) = levels.changed()
        {
            shaping.call(&shown.channels[made].name, name);
        }
        let listed = shaping.order();
        self.stand_as(ctx, shown, &listed);
        // Its steps are of the same channels. One with a channel added begins anew.
        if on {
            self.take_expected(ctx);
            self.undoing = std::mem::take(&mut shown.undoing);
            self.undoing.refiled();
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
        // A Save under way keeps the list as it was when pressed, so the setup waits for it.
        if self.saving() {
            return;
        }
        if !(self.stage.shaping()).is_some_and(Shaping::reading_setup) {
            return;
        }
        // Before the list takes it.
        self.note_changed();
        let taken = self.stage.shaping_mut().and_then(Shaping::poll_setup);
        if let Some(taken) = taken {
            self.as_one(SETUP_TAKEN, |capture| capture.take_setup(ctx, taken));
        }
    }

    fn take_setup(&mut self, ctx: &egui::Context, taken: TakenSetup) {
        let TakenSetup {
            rows,
            decoders,
            mut hidden,
        } = taken;
        self.rows.put_first(rows.iter().map(|&(c, _)| c).collect());
        for (channel, shown) in rows {
            if let Some(shown) = shown {
                self.rows.set(channel, shown);
            }
        }
        if decoders.is_empty() {
            return;
        }
        match Recipe::from_tables(&decoders) {
            Ok(recipe) => {
                // Those hidden that go now stay so for Undo, which brings them back.
                let goes = |id: &&String| !decoders.iter().any(|d| d.id == **id);
                hidden.extend(self.decoding.hidden().iter().filter(goes).cloned());
                self.decoding.hide(hidden);
                self.decode(ctx, recipe);
                let text = annotations::recipe_text(&decoders);
                self.change_document(ctx, Change::Decoders(text));
            }
            Err(why) => self.decoding.problem = Some(why.to_string()),
        }
    }

    /// What a grip, a bar or a key changed of the shape: a row the reader moved takes its place
    /// in the order, and the list follows.
    fn follow_shape(&mut self, change: ShapeChange) {
        if let ShapeChange::Reordered { channel, before } = change {
            self.rows.move_to(&[channel], before);
        }
        if let Some(shaping) = self.stage.shaping_mut() {
            shaping.follow(change, &self.rows.order);
        }
    }

    /// This frame's line of the timing log: what the graph drew last, then with the list A to B
    /// open, how many of its rows wait for a figure and how many it has.
    #[cfg(feature = "figures")]
    pub fn figures_line(&self) -> String {
        match self.shelf.waits() {
            Some((waiting, rows)) => format!("{} ; {waiting} {rows}", self.drawn),
            None => self.drawn.clone(),
        }
    }

    /// Has the shelf as `shown` was left with it, its decoders opened and hidden, and the errors
    /// expected that were there, as it gives this capture its place. `places` has the number that
    /// each of its channels has here.
    pub fn carry_view(&mut self, shown: &Capture, places: &[Option<usize>]) {
        (self.shelf).carry(&shown.shelf, |c| places.get(c).copied().flatten());
        self.decoding.open(shown.decoding.open_still());
        self.decoding.expect(shown.decoding.expected().to_vec());
        (self.decoding).carry_hidden(&shown.stored.hidden, shown.decoding.hidden());
    }

    /// The recording's title, or its file's name where it has none.
    pub fn title(&self) -> &str {
        self.described.called()
    }

    /// Does as the reader has it in the settings, which are of every recording: before each frame that
    /// shows it.
    pub fn heed(&mut self, settings: &Settings) {
        if self.fitted != settings.keep_values_fitted {
            self.keep_fitted(settings.keep_values_fitted);
        }
        self.wheel = match settings.wheel_scrolls {
            true => Wheel::Scrolls,
            false => Wheel::Zooms,
        };
        if let Some((decode, _)) = &self.decoding.decode {
            decode.write_values(settings.notation());
            decode.list_at_most(settings.items());
        }
    }

    /// What stays decoded, of the list that is open or else the longest, in so many `columns`. None
    /// with no decoder.
    pub fn held(&self, columns: usize) -> Option<Held> {
        let (decode, _) = self.decoding.decode.as_ref()?;
        let open = match self.shelf.opened() {
            Some(List::Decoder(id)) => Some(id.as_str()),
            _ => None,
        };
        let window = self.state.window.resolve(Some(&(0..self.length)), None);
        let (name, keeps) = decode.list_keeps(open, &window, columns)?;
        Some(Held {
            name,
            keeps,
            window,
            length: self.length,
        })
    }

    /// On, every trace fits the values in view, and no scale takes a gesture; off, the gestures
    /// come back and each trace stays fitted until the reader moves it.
    fn keep_fitted(&mut self, on: bool) {
        self.fitted = on;
        self.rows.scale = if on { Y::Fit } else { Y::Whole };
        if on {
            for trace in &mut self.rows.traces {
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
                    .map(|why| tr!("Data did not load: {why}", why))
            })
            .or_else(|| self.navigating.problem.clone())
            .or_else(|| Some(self.annotating.editing.document()?.problem()?.to_owned()))
            .or_else(|| self.folding.problem.clone())
            .or_else(|| {
                self.decoding
                    .problem
                    .as_ref()
                    .map(|why| tr!("Decoders: {why}", why))
            })
            .or_else(|| {
                let (decode, _) = self.decoding.decode.as_ref()?;
                (decode.failure().or_else(|| decode.left_out()))
                    .map(|why| tr!("Decoders: {why}", why))
            })
    }

    /// The sidecar's problems on one line.
    #[cfg(test)]
    pub fn annotation_failure(&self) -> Option<String> {
        let p = self.annotating.problems.as_ref()?;
        let path = p.path.display();
        Some(tr!(
            "Could not load annotations from {file}: {why}",
            file = path,
            why = p.lines.join("; ")
        ))
    }

    /// `Annotating::refuse`, with `opened`'s sidecar.
    pub fn refuse_sidecar(&mut self, opened: &mut Capture) -> bool {
        self.annotating.refuse(&mut opened.annotating)
    }

    /// The sidecar's problems, where it has any, until they are put away.
    pub fn sidecar_problems(&self) -> Option<Listed<'_>> {
        let problems = self.annotating.problems.as_ref().filter(|p| p.shown)?;
        Some(Listed {
            lead: problems.lead,
            lines: &problems.lines,
            at: problems.path.display().to_string(),
        })
    }

    pub fn put_problems_away(&mut self) {
        if let Some(problems) = &mut self.annotating.problems {
            problems.shown = false;
        }
    }

    #[cfg(test)]
    pub fn sidecar_path(&self) -> Option<&std::path::Path> {
        self.annotating
            .sidecar
            .as_ref()
            .map(|sidecar| sidecar.path.as_path())
    }

    pub fn enable_export(&mut self, enabled: bool) {
        self.shelf.enable_export(enabled);
    }

    /// The decoders its tables may name are `registry`'s.
    pub fn take_registry(&mut self, registry: &Arc<Registry>) {
        self.decoding.take_registry(registry);
    }

    /// Whether the reader asked to load a module of decoders since the last call.
    pub fn take_module_asked(&mut self) -> bool {
        (self.decoding.decode.as_mut()).is_some_and(|(_, state)| state.take_module_asked())
    }

    /// Has the decoders' sheet say what came of the module named `file`.
    pub fn module_loaded(&mut self, file: &str, gave: Result<Vec<String>, String>) {
        if let Some((_, state)) = &mut self.decoding.decode {
            state.module_loaded(file, gave);
        }
    }

    pub fn take_export(&mut self) -> Option<Export> {
        self.shelf.take_export()
    }

    /// The stretch from cursor A to B. A persistence view shows no one stretch of the recording.
    pub fn stretch(&self) -> Option<Range<i64>> {
        (self.folding.shown().is_none())
            .then(|| self.cursors.stretch())
            .flatten()
    }

    /// The export's form for what the view shows, opened by `opener`.
    pub fn export_form(&self, opener: egui::Id) -> export_form::Form {
        let shown: Vec<String> = (self.rows.shown())
            .map(|c| self.channels[c].name.clone())
            .collect();
        let hidden = self.channels.len() - shown.len();
        let window = (self.state.window).resolve(Some(&(0..self.length)), None);
        let stretch = self.stretch();
        let screen = self.folding.shown().is_none().then_some(window);
        export_form::Form::new(self.source.clone(), shown, hidden, screen, stretch, opener)
    }

    /// No plot is drawn. A persistence view shows its table's channels, whichever the reader chose.
    fn nothing_shown(&self) -> bool {
        self.rows.none() && self.folding.shown().is_none()
    }

    /// Draws the rows in `ui`, as though it reached `covered` points further down, where the shelf
    /// lies over them: they stand where they stood as that comes and goes. The fields of what is shaped
    /// take changes while `idle`.
    fn show(&mut self, ui: &mut egui::Ui, palette: &Palette, covered: f32, idle: bool) -> Drawn {
        self.watch_busy(ui.ctx());
        self.shaping_sheets(ui.ctx(), palette, idle);
        self.works_while(idle);
        self.worked_out_sheet(ui.ctx(), palette);
        self.decoders_sheet(ui.ctx(), palette);
        self.channel_sheet(ui.ctx(), palette);
        if let Some(shaping) = self.stage.shaping() {
            self.decoding
                .take_shape(ui.ctx(), shaping, self.channels.len());
        }
        // With no channel shown there is no graph to take it.
        let press = self.press.take();
        if self.nothing_shown() {
            self.cursors.poll();
            self.at_names.plot = None;
            let window = (self.state.window).resolve(Some(&(0..self.length)), None);
            let at = ui.available_rect_before_wrap();
            let across = at.x_range();
            self.corner.get_or_insert_with(|| Beside::alone(at));
            return Drawn {
                shown: Shown::new(window, across.min..across.max),
                focus: self.no_rows(ui, palette),
            };
        }
        let folded = self.folding.shown().is_some();
        let view = ui.available_height().max(0.0);
        let ground = ui.painter().add(egui::Shape::Noop);
        // The graph takes the wheel over its plot for time, unless the reader has it scroll the rows;
        // over the names column it does that (`scroll_rows`), and so does the scrollbar.
        let mut area = egui::ScrollArea::both()
            .id_salt(self.scrolls_as())
            .max_height(view)
            .auto_shrink([true, false])
            .scroll_source(egui::scroll_area::ScrollSource::SCROLL_BAR);
        if let Some(offset) = self.scroll.take() {
            area = area.vertical_scroll_offset(offset);
        }
        let adds = if folded { 0.0 } else { self.under_rows };
        let height = (view + covered - adds).max(0.0);
        let first = self.tabbing.begin(ui);
        let plot = area.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let (response, shown) = self.graph(ui, palette, height, press);
            if let Some(shown) = &shown {
                self.fields_at_rows(ui, palette, (&response, shown), idle);
            }
            if !folded {
                self.under_rows(ui, palette, idle);
            }
            (response, shown)
        });
        let (response, shown) = plot.inner;
        let mut drawn = response.rect;
        if let Some(shown) = &shown {
            // A persistence view's ends at its plot, and what is said of a capture that is shaped lies
            // under its rows, from side to side.
            let foot = match (folded, self.stage.shaping()) {
                (true, _) => shown.ground.bottom(),
                (false, Some(_)) => drawn.bottom(),
                (false, None) => f32::INFINITY,
            };
            let foot = foot.min(plot.inner_rect.bottom());
            let at = shown.ground.with_max_y(foot);
            ui.painter().set(ground, look::sheet(palette, at));
            let view = (plot.inner_rect, plot.state.clamped_offset().y);
            self.follow_tab(ui, first, shown, view);
            self.covered(ui, palette, shown, view);
            drawn = shown.picture;
        }
        // As far as the window shows them.
        let drawn = drawn.intersect(plot.inner_rect);
        let shown_now = shown.as_ref().filter(|_| self.picture.next());
        let figure = shown_now.and_then(|shown| self.figure(shown, drawn.width()));
        self.picture.drawn(ui.ctx(), drawn, figure);
        let across = response.rect.x_range();
        let window = || (self.state.window).resolve(Some(&(0..self.length)), None);
        Drawn {
            focus: response.id,
            shown: shown.unwrap_or_else(|| Shown::new(window(), across.min..across.max)),
        }
    }

    /// The graph, `height` tall, and what it drew.
    fn graph(
        &mut self,
        ui: &mut egui::Ui,
        palette: &Palette,
        height: f32,
        press: Option<egui::Key>,
    ) -> (egui::Response, Option<Shown>) {
        let away = self.rows.take_out(&self.left_out());
        let table = self.takes();
        let wider = (self.stage.shaping()).map_or(0.0, |shaping| shaping.wider(ui, palette));
        let mut overview = Overview::default();
        overview.leads = self.trail.leads();
        overview.quiet = self.quiet();
        overview.listed = self.shelf.marks();
        overview.keeps = self.lane_taken;
        let typed = self.stage.shaping().map(Shaping::names).unwrap_or_default();
        let names: Vec<(usize, &str)> = typed.iter().map(|(c, n)| (*c, n.as_str())).collect();
        let has_trace = !self.rows.traces.is_empty();
        let written = self.annotating.writing.as_ref().map(Writing::plotted);
        let lane = self.writes_in_lane();
        let (tools, cuts) = (self.tools(), std::mem::take(&mut self.right_click.cuts));
        let (order, kept) = self.rows.drawn();
        let shares = self.shares_rows();
        let mut graph = Graph::traces(
            &self.viewer,
            &mut self.state,
            palette,
            &mut self.rows.traces,
        )
        .lanes(&self.rows.lanes)
        .order(&order)
        .names_column(true)
        .kept(kept)
        .overview(overview)
        .cursors(&mut self.cursors)
        .press(press)
        .motion(escapement_tickwave_desktop::motion(ui.ctx()))
        .window_statistics(false)
        .cursor_tools(tools)
        .press_scissors(cuts)
        .wheel(self.wheel)
        .value_gestures(!self.fitted)
        .lays(&mut self.folding.lays)
        .lengths(&mut self.lengths)
        .grips(!self.picture.next())
        .follow_zoomed(false);
        if let Some(shaping) = self.stage.shaping_mut() {
            // Each channel's own row, whatever its recording lays over another.
            graph = graph.overlays(Some(&[]));
            let gutter = taking::NAMES + wider;
            let wide = ui.available_width() - gutter;
            graph = graph.gutter(gutter);
            if let Some((taken, says)) = &table {
                graph = graph.taking(shaping.taking(ui, palette, (taken, says), wide));
            }
            graph = graph.shaping(&mut shaping.shape).names(&names);
        } else {
            graph = (graph.name_buttons(self.at_names.sheet.channel())).shares(shares);
        }
        graph = graph.lanes_fill(height).reaches(height);
        if has_trace {
            graph = graph.height(height);
        }
        // The lane stays while the annotations hold any: `Notes::Annotated` alone keeps its first
        // layout's decision, so a capture opened with none would lose the lane as its first note has
        // been written.
        if lane || self.navigating.navigation.annotated() {
            graph = graph.notes(Notes::Always);
            // A picture says nothing of where a note could go.
            if !self.picture.next() {
                graph = graph.empty_notes(of(EMPTY_LANE));
            }
        }
        graph = graph.writing(written);
        // A picture has the rows there are.
        if let Some(form) = self.works.form.as_mut().filter(|_| !self.picture.next()) {
            graph = graph.two_levels(&mut form.levels);
        }
        let response = if let Some((decode, state)) = &mut self.decoding.decode {
            ui.add(graph.decoded(decode, state).shelved())
        } else {
            ui.add(graph)
        };
        self.at_names.plot = Some(response.clone());
        self.rows.put_back(away);
        self.right_clicked(&response);
        let shown = self.drew_graph(ui, &response);
        (response, shown)
    }

    /// Follows the graph just drawn: what it shows, and what the reader did on it.
    fn drew_graph(&mut self, ui: &mut egui::Ui, response: &egui::Response) -> Option<Shown> {
        let shown = Graph::shown(response);
        self.folding.folded = shown.as_ref().and_then(|s| s.persistence.clone());
        self.last_trim = shown.as_ref().and_then(|s| s.last_trim);
        if let Some(shown) = &shown {
            self.lies_beside(ui.ctx(), shown);
            scroll_rows(ui, shown);
            self.drew(ui.ctx(), shown);
            #[cfg(feature = "figures")]
            {
                self.drawn = figures_of(shown, response.rect);
            }
        }
        self.follow_form(ui.ctx());
        shown
    }

    /// Follows what the reader did on the graph `shown` drew.
    fn drew(&mut self, ctx: &egui::Context, shown: &Shown) {
        self.going(ctx, shown);
        // The scissors beside A and B write the notes there too.
        if self.off(Offer::Trim) == Some(off::UNREAD) {
            self.read_notes(ctx);
        }
        if let Some(change) = shown.shape_change {
            self.follow_shape(change);
        }
        if let Some(tool) = shown.tool {
            self.press_tool(tool);
            ctx.request_repaint();
        }
        if let Some((channel, by)) = shown.name_pressed() {
            self.at_names.sheet.toggle(channel, by);
        }
        if let Some(moved) = &shown.rows_moved {
            self.move_rows(moved);
        }
        if let Some(share) = shown.share {
            self.share(ctx, share);
        }
        if let Some(note) = &shown.clicked_note {
            match self.editing() {
                true => self.leave_form(Then::Show(note.id.clone())),
                // The graph has framed it.
                false => self
                    .navigating
                    .show(&mut self.state, &note.id, None, self.length),
            }
        }
    }

    /// What an SVG of the plot, `width` points wide, is drawn from: all its rows, those scrolled out
    /// of sight too. None for a recording still being written, whose notes lie over another.
    fn figure(&self, shown: &Shown, width: f32) -> Option<Figure> {
        if self.stage.followed().is_some() {
            return None;
        }
        let open = self.decoding.opener(&self.source, &self.annotating.viewed);
        let shaping = self.stage.shaping();
        let names = self.names();
        let called = |c: usize| (c, names.of(c).shown.to_owned());
        let names = (0..self.channels.len()).map(called).collect();
        let lays = &self.folding.lays;
        let shows = match lays.table().zip(in_english(|| lays.said(By::Shown))) {
            Some((table, says)) => Shows::Persistence(Box::new(table.clone()), says, names),
            None => {
                let away = self.left_out();
                let (drawn, _) = self.rows.drawn();
                let shows = |c: &usize| self.rows.shows(*c) && self.saves(*c) && !away.contains(c);
                let drawn = drawn.into_iter().filter(shows);
                let heights = shown.rows.iter();
                let heights = heights.filter_map(|(c, y)| Some(((*c)?, f64::from(y.at.span()))));
                let ask = Ask::new(shown.window.clone(), drawn.collect())
                    .overlays(shaping.map(|_| Vec::new()))
                    .unfold(Unfold::Only(self.decoding.opened().to_vec()))
                    .as_window()
                    .cursors(self.cursors.ticks())
                    .names(names)
                    .heights(heights)
                    .lengths(self.lengths.channels().collect())
                    .ranges(shown.traces.iter().copied());
                Shows::Rows(shown.window.clone(), Box::new(ask))
            }
        };
        Some(Figure {
            open: Box::new(move || Ok(open()?.0)),
            registry: self.decoding.registry(),
            decoders: self.decoding.running(),
            expected: self.decoding.expected().to_vec(),
            hidden: self.decoding.hidden().to_vec(),
            shows,
            width: f64::from(width),
        })
    }

    /// What each channel's row says it is called: a name typed for one counts before Save writes it.
    fn names(&self) -> Names {
        let typed = self.stage.shaping().map(Shaping::names).unwrap_or_default();
        let typed: Vec<_> = typed.iter().map(|(c, name)| (*c, name.as_str())).collect();
        self.viewer.names(&typed)
    }

    fn shown_as(&self, channel: usize) -> String {
        self.names().of(channel).shown.to_string()
    }
}

#[cfg(test)]
mod tests;
