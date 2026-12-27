//! Analog traces and digital lanes on a shared time axis with markers and selection.

use std::borrow::Cow;
use std::ops::Range;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use egui::{
    AsIdSalt, CursorIcon, IdSalt, Key, PointerButton, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, Vec2, Widget, WidgetInfo, pos2, vec2,
};
use escapement_tickwave_view::columns::Grid;
use escapement_tickwave_view::format::annotations::{Annotation, OverlayScale, Role};
use escapement_tickwave_view::overlay::{self, Overlay, RowOf};
use escapement_tickwave_view::readouts::{format_marks_said, widest_mark};
use escapement_tickwave_view::scale::{
    Marks, Rounded, ScaleLimits, ValueRange, edge_place, range_marks, rounded, scale_limits,
};
use escapement_tickwave_view::{
    Answer, ChannelKind, Drawn, MarkerCursor, MarkerQuery, NoteLane, Resolution, StripAnswer,
};

use crate::cursors::{self, Cursors, Hold, Near, Span, Step, Stepped};
use crate::draw::{self, Trace};
use crate::grip;
use crate::keyboard;
use crate::keys::{self, KEYS};
use crate::notes;
use crate::palette::Palette;
use crate::probe::{self, Probed, REST, Reading, Row};
use crate::rows::{self, Sized};
use crate::state::{Kept, ShapeState, ViewState, Window, Y};
use crate::viewer::{Facts, Held, Landed, Measured, Request, Viewer};

mod persistence;
mod shaping;

#[cfg(test)]
pub(crate) use persistence::{key_job, line_words};

/// The window's markers a graph with no lane of notes asks for.
const MARKER_LIMIT: usize = 512;
/// A focused scale's ↑ and ↓ move its values this share of their span, or the second with Shift.
const SCALE_STEP: [f64; 2] = [0.125, 0.5];
/// A focused scale's + and − zoom its values by this factor.
const SCALE_ZOOM: f64 = 1.6;
/// A focused plot's ← and → move the window this share of its span, or the second with Shift.
const PAN_STEP: [f64; 2] = [0.125, 0.5];
/// A focused plot's ↑ ↓ + − zoom the window by this factor.
const STEP_ZOOM: f32 = 1.6;
/// A frame at 60 Hz, in seconds: where the graph's last frames each took longer, a step jumps.
const FRAME: f64 = 1.0 / 60.0;
/// How long the keys hint shows, and any other hint.
const KEYS_SHOWN: f64 = 5.0;
pub(crate) const HINT_SHOWN: f64 = 2.0;
/// What the time axis says as the pointer comes onto it or clicks it, until a drag has selected
/// (`selected_by_drag`), as the web view's `AXIS_SELECTS`.
const AXIS_SELECTS: &str = "Drag along the time axis, or Shift-drag on the plot, to select a span";
/// What the plot says after a drag that moved neither the window nor a trace's values, as the web
/// view's `SHIFT_SELECTS`.
const SHIFT_SELECTS: &str = "Shift-drag to select a span";
/// What the plot says of a step where no digital channel shows, as the web view does.
const NO_DIGITAL: &str = "No digital channel to step along";
/// The closest zoom: this many points a tick.
const MAX_POINTS_PER_TICK: f64 = 40.0;
const MAX_TICKS: f64 = (1u64 << 62) as f64;
pub(crate) const AXIS_HEIGHT: f32 = 24.0;
/// The notes' lane holds this many sub-lanes, each a label's row and its bracket under it.
pub(crate) const NOTE_LANES: usize = 3;
/// Room above and below the key's labels.
const KEY_PAD: f32 = 3.0;
/// An overlaid row's names column: its key's swatches at least this long, then this far to each
/// trace's name, and the label and key this far from the marks, as the web view's.
pub(crate) const KEY_SWATCH: f32 = 18.0;
pub(crate) const KEY_GAP: f32 = 4.0;
pub(crate) const MARKS_GAP: f32 = 10.0;
const MIN_TRACE: f32 = 40.0;
/// A group's head band (`ShapeState::set_groups`): its name at the labels' size, with room above
/// and below, as the web view's `HEAD_PX`.
pub(crate) const HEAD: f32 = 22.0;
const MIN_NAMED_TRACE: f32 = 112.0;
/// A zoom step's ease, in seconds: a decode view's tracks slide and fade over it too.
pub(crate) const EASE: f64 = 0.15;
/// The Live toggle's word, and the room around it.
const LIVE: &str = "Live";
const LIVE_PAD: Vec2 = vec2(7.0, 2.0);

/// What a host adds to the graph's query for its own panel. A host builds one with `default` and
/// sets its fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Extras {
    /// A page of the list of every marker: from after a cursor, at most so many.
    pub marker_list: Option<(Option<MarkerCursor>, usize)>,
    /// The marker after this one, wherever it starts.
    pub successor_of: Option<MarkerCursor>,
}

/// When a graph shows the lane of notes, the recording's annotations as brackets and ticks, over
/// its rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Notes {
    /// Where the recording has annotations as the graph first lays it out, a decode's aliases of
    /// decoded items among them: kept for the graph's viewer, so the lane never comes or goes
    /// under the reader. A recording a writer is still adding annotations to wants `Always`.
    #[default]
    Annotated,
    Always,
    Never,
}

/// A digital channel that marks some of a trace's samples, as an instrument's "under range" does.
/// Where it is high at a single sample's tick, the sample draws pale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flag<'a> {
    /// The trace whose samples it marks, by its channel.
    pub trace: usize,
    /// The digital channel, high at the samples it marks.
    pub channel: usize,
    /// What the probe says on a second line where it reads such a sample, "under range" say. It is
    /// the host's, since nothing in a recording says what a flag means; None for no line.
    pub word: Option<&'a str>,
}

impl<'a> Flag<'a> {
    /// The one of `flags` that marks channel `trace`'s samples.
    pub(crate) fn of(flags: &'a [Flag<'a>], trace: usize) -> Option<&'a Flag<'a>> {
        flags.iter().find(|f| f.trace == trace)
    }
}

/// One or more analog or derived traces and digital lanes on a shared time axis, the traces first
/// or in the host's `order`, each row as tall as the reader sets it by the handle on its lower
/// edge. A graph can also draw digital lanes alone. It draws its `Viewer`'s latest answer, mapped
/// to the window on screen while a newer one is on the way.
///
/// The wheel over the plot, and over a decode's tracks under it, zooms time about the pointer, as
/// Ctrl or Cmd with the wheel and a pinch do; Shift with the wheel, a sideways swipe or a drag
/// moves along it, held inside the recording so far where the window fits there. Over a trace's
/// value scale, the wheel, with Ctrl or Cmd or without, or a pinch zooms its values about the
/// pointer, a drag moves them and a double click fits them; once they
/// are zoomed in from the channel's whole range, a drag on the trace moves them too. A focused
/// scale takes ↑ ↓, + −, Enter and Home. A focused plot takes ← → to move along time, ↑ ↓ + − to
/// zoom, Home for the whole recording and each trace's whole range, and Enter for the cursors or
/// a decoded item; `press` takes one for the reader. A drag along the time axis, a Shift-drag on
/// the plot, or with `select_mode` any drag, selects, and stops a followed window where it is
/// drawn; a click on the axis says so. A zoom keeps following. The response is `changed()` when the
/// window or the selection moved.
///
/// A zoom step or an arrow's move sets the host's window to where it goes at once, and the graph
/// eases the window it draws there over 150 ms, unless `motion` is off or its frames are slow. A
/// step during an ease starts again from the window drawn; a drag's pan, or a window the host sets,
/// jumps.
///
/// The probe reads the row under the pointer from the answer the graph holds, beside the row:
/// an analog value, or the range its pixel draws; a lane's pulse, its level and width, period,
/// duty, frequency and the width's inverse, marked on the lane; a crowded pixel's edges and share
/// high. A pulse whose edges lie past the answer reads "measuring…" until the pointer has rested
/// in it 150 ms and the viewer's query thread has found them. It hides while a drag holds the
/// graph. `probe` turns it off; `Graph::shown` gives what it read, and AccessKit a label.
pub struct Graph<'a> {
    viewer: &'a Viewer,
    state: &'a mut ViewState,
    palette: &'a Palette,
    trace: Option<usize>,
    traces: &'a mut [TraceState],
    flags: &'a [Flag<'a>],
    lanes: &'a [usize],
    include_zero: bool,
    extras: Extras,
    height: Option<f32>,
    lanes_fill: Option<f32>,
    now: Option<i64>,
    /// A zoom of a followed window keeps it followed (`follow_zoomed`).
    follow_zoomed: bool,
    id_salt: IdSalt,
    motion: bool,
    /// A gesture this frame zoomed the window.
    zoomed: bool,
    /// A key this frame moved the window along time: it glides there, as a zoom step eases.
    glide: bool,
    /// A key the host presses for the reader this frame (`press`).
    press: Option<Key>,
    /// The steps the reader's keys ask of the cursors this frame.
    steps: Vec<Step>,
    /// Enter selects the decoded item under cursor A, for a decode view that wraps the graph.
    items_on_enter: bool,
    decoded: Decoded<'a>,
    lit: Option<Range<i64>>,
    gutter: f32,
    probe: bool,
    /// The answer holds the window's statistics (`window_statistics`).
    measures_window: bool,
    cursors: Option<&'a mut Cursors>,
    wheel_after_press: bool,
    /// The height of a decode's tracks drawn under the graph, which take its wheel as it does.
    tracks: f32,
    /// The rows' order, by channel.
    order: &'a [usize],
    /// The traces' value scales take their gestures and keys (`value_gestures`).
    values: bool,
    /// Each row has a handle on its lower edge that sets its height.
    handles: bool,
    /// The grips are drawn.
    grips: bool,
    /// A decoded item's span on the axis, which the window zooms to this frame.
    framing: Option<Range<i64>>,
    notes: Notes,
    /// What the lane of notes says where it takes nothing.
    empty_notes: Option<&'a str>,
    /// Every note's bounds ruled across the rows, not only the focused and the hovered note's.
    note_rules: bool,
    /// The overlays drawn; None for the recording's.
    overlays: Option<&'a [Overlay]>,
    /// The moves and kept spans the rows draw at (`shaping`).
    shape: Option<&'a mut ShapeState>,
    /// The names the rows show channels under, by channel (`names`).
    names: &'a [(usize, &'a str)],
    /// The persistence view drawn in place of the rows, by its table's id (`persistence`).
    persistence: Option<&'a str>,
    /// A decode feeds the view's fold (`DecodedGraph`).
    fed: bool,
}

/// An analog or derived row's channel index and value scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TraceState {
    pub channel: usize,
    pub y: Y,
}

impl TraceState {
    pub fn new(channel: usize) -> Self {
        Self { channel, y: Y::Fit }
    }
}

pub use escapement_tickwave_view::roles::Driven;

/// One analysis's paint from decoded output: its stretches, the channels they paint (empty: every
/// one), and the roles their indices name, the analysis's own.
#[derive(Clone, Copy, Debug, Default)]
pub struct DecodedPaint<'a> {
    pub paints: &'a [Driven],
    pub channels: &'a [String],
    pub roles: &'a [Role],
    /// The paints come from a window decoded ahead of the forward pass, as a track's
    /// `provisional` says of its items: they draw at the palette's `pale`, dashed where their
    /// role's look has no dash of its own.
    pub provisional: bool,
}

/// Paint from decoded output, an analysis's at a time; and the aliases a decode resolves from a
/// sidecar's aliases of decoded items.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Decoded<'a> {
    pub paints: &'a [DecodedPaint<'a>],
    pub cited: &'a [CitedMarker],
}

/// A sidecar's alias of a decoded item as a decode resolves it (ANNOTATIONS.md, "Decoded items"):
/// the annotation it stands for, resolved while current, else its own fields at its anchor; the
/// anchor, where it takes its sub-lane and its label in every state; its place in sidecar order;
/// how it looks; and what the pointer resting on it shows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CitedMarker {
    pub annotation: Annotation,
    pub anchor: i64,
    pub arrival: u64,
    pub look: CitedLook,
    pub hover: String,
}

/// How a cited alias draws: current, as any note; pending, pale and dashed, as a provisional
/// window's items; missing, dashed in the attention ink. Each keeps its place in the lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    not(feature = "decode"),
    expect(dead_code, reason = "a decode resolves markers pending or missing")
)]
pub(crate) enum CitedLook {
    Current,
    Pending,
    Missing,
}

impl<'a> Graph<'a> {
    /// `trace` is the analog or derived channel drawn, by index.
    pub fn new(
        viewer: &'a Viewer,
        state: &'a mut ViewState,
        palette: &'a Palette,
        trace: usize,
    ) -> Self {
        Self {
            viewer,
            state,
            palette,
            trace: Some(trace),
            traces: &mut [],
            flags: &[],
            lanes: &[],
            include_zero: false,
            extras: Extras::default(),
            height: None,
            lanes_fill: None,
            now: None,
            follow_zoomed: true,
            id_salt: IdSalt::new("tickwave graph"),
            motion: true,
            zoomed: false,
            glide: false,
            press: None,
            steps: Vec::new(),
            items_on_enter: false,
            decoded: Decoded::default(),
            lit: None,
            gutter: 0.0,
            probe: true,
            measures_window: true,
            cursors: None,
            wheel_after_press: false,
            tracks: 0.0,
            order: &[],
            values: true,
            handles: true,
            grips: true,
            framing: None,
            notes: Notes::Annotated,
            empty_notes: None,
            note_rules: false,
            overlays: None,
            shape: None,
            names: &[],
            persistence: None,
            fed: false,
        }
    }

    /// Digital channels alone, in the lanes `lanes` gives, with no trace: the graph is its lanes,
    /// the lane of notes over them where it shows (`notes`), and the time axis, and its height is
    /// what those take unless `height` gives one. A flag, with no samples to draw, does nothing,
    /// and there is no value scale.
    pub fn lanes_only(viewer: &'a Viewer, state: &'a mut ViewState, palette: &'a Palette) -> Self {
        Self {
            trace: None,
            ..Self::new(viewer, state, palette, 0)
        }
    }

    /// Draw these analog or derived channels, in order, with an independent scale for each.
    /// The first channel supplies the overview strip.
    pub fn traces(
        viewer: &'a Viewer,
        state: &'a mut ViewState,
        palette: &'a Palette,
        traces: &'a mut [TraceState],
    ) -> Self {
        Self {
            traces,
            ..Self::lanes_only(viewer, state, palette)
        }
    }

    /// Place A/B cursors on clicks on the plot's rows, not the time axis, snapping to a nearby
    /// transition on the clicked digital lane, and by Enter at the window's middle, Shift and Enter
    /// placing B. Each shows as a line down the rows under a flag in a strip across the graph's top,
    /// there whether or not one is placed. A drag on a cursor's line or its flag moves it, snapping
    /// the same way, and Escape puts it back. "." and "," take A to the next edge and the one before,
    /// and ">" and "<" take B, along the digital channel a cursor was last placed or dragged on; the
    /// window pans where the edge is outside it. Escape clears the marks and selection when the graph
    /// has focus. A cursor change marks the response as changed.
    pub fn cursors(mut self, cursors: &'a mut Cursors) -> Self {
        self.cursors = Some(cursors);
        self
    }

    fn trace_channels(&self) -> impl Iterator<Item = usize> + '_ {
        self.trace
            .into_iter()
            .chain(self.traces.iter().map(|t| t.channel))
    }

    fn scale(&mut self, row: usize) -> &mut Y {
        if self.trace.is_some() {
            &mut self.state.y
        } else {
            &mut self.traces[row].y
        }
    }

    /// The digital channels that mark some of the traces' samples, one a trace at most: the first
    /// here that names it. None by default.
    pub fn flags(mut self, flags: &'a [Flag<'a>]) -> Self {
        self.flags = flags;
        self
    }

    /// Digital channels, a lane each under the trace, in this order.
    pub fn lanes(mut self, lanes: &'a [usize]) -> Self {
        self.lanes = lanes;
        self
    }

    /// Paint from decoded output over the window, each analysis's on its channels with the roles
    /// its decoder declares, which a paint's role indexes: a part of a wire painted by who drives
    /// it. A role the sidecar declares keeps the sidecar's look, and a decoder's role it does not
    /// declare is added after the sidecar's. Where two analyses paint a channel at a tick, the
    /// later draws it. Paint the sidecar gives draws over decoded paint.
    pub fn decoded_paint(mut self, paints: &'a [DecodedPaint<'a>]) -> Self {
        self.decoded.paints = paints;
        self
    }

    /// Markers a decode resolves from the sidecar's aliases of decoded items, drawn with the
    /// recording's own, their labels in the same rows, which the graph keeps room for.
    #[cfg(feature = "decode")]
    pub(crate) fn cited(mut self, markers: &'a [CitedMarker]) -> Self {
        self.decoded.cited = markers;
        self
    }

    /// The viewer and palette it draws with, for a widget that wraps it.
    #[cfg(feature = "decode")]
    pub(crate) fn borrows(&self) -> (&'a Viewer, &'a Palette) {
        (self.viewer, self.palette)
    }

    /// The names the host shows channels under (`names`).
    #[cfg(feature = "decode")]
    pub(crate) fn shown_names(&self) -> &'a [(usize, &'a str)] {
        self.names
    }

    /// Whether what moves eases (`motion`), for a widget that wraps it and moves things of its own.
    #[cfg(feature = "decode")]
    pub(crate) fn eases(&self) -> bool {
        self.motion
    }

    /// The host's view state, for a widget that wraps it and moves the window.
    #[cfg(feature = "decode")]
    pub(crate) fn state_mut(&mut self) -> &mut ViewState {
        self.state
    }

    /// Zooms to `item`, a decoded item's span on the axis, as the web view's `#frame` does: the
    /// item with a quarter of its length either side, no narrower than the closest zoom, or the
    /// window's span about an item with no length; held inside the recording where it fits, and
    /// eased as a zoom step is.
    #[cfg(feature = "decode")]
    pub(crate) fn frame(mut self, item: Range<i64>) -> Self {
        self.framing = Some(item);
        self
    }

    /// The tracks `height` points tall that a wrapping widget draws right under the graph: the
    /// wheel over them moves time as over the plot, and their names column is the graph's.
    #[cfg(feature = "decode")]
    pub(crate) fn tracks_under(mut self, height: f32) -> Self {
        self.tracks = height;
        self
    }

    /// Enter on the plot selects the decoded item under cursor A, or under the window's middle
    /// with no cursors: the graph places A where none is, and `Shown` says where it read.
    #[cfg(feature = "decode")]
    pub(crate) fn items_on_enter(mut self) -> Self {
        self.items_on_enter = true;
        self
    }

    /// Whether the host gave the graph cursors, for a widget that wraps it.
    #[cfg(feature = "decode")]
    pub(crate) fn has_cursors(&self) -> bool {
        self.cursors.is_some()
    }

    /// Whether the graph draws its grips, for a widget that wraps it.
    #[cfg(feature = "decode")]
    pub(crate) fn has_grips(&self) -> bool {
        self.grips
    }

    /// The fitted value range reaches zero.
    pub fn include_zero(mut self, include: bool) -> Self {
        self.include_zero = include;
        self
    }

    pub fn extras(mut self, extras: Extras) -> Self {
        self.extras = extras;
        self
    }

    /// The whole graph's height, lanes and time axis included; the space left in the `Ui` by
    /// default. Where the traces at their least leave the lanes less than their heights, the lanes
    /// give way, down to 24 points each, and take their heights again as the graph grows.
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    /// The host's now, in ticks, while the recording is being written: a followed window ends
    /// there where it is past the data, and the graph asks for every frame. None once the recording
    /// is finished, for a finished file, and where the window is to move only as data comes.
    pub fn now(mut self, now: Option<i64>) -> Self {
        self.now = now;
        self
    }

    /// Whether a zoom keeps following a recording being written, about its end; on by default. Off,
    /// it stops there, as a pan does, zoomed about the pointer or, by a key, the plot's middle.
    pub fn follow_zoomed(mut self, on: bool) -> Self {
        self.follow_zoomed = on;
        self
    }

    /// Tells two graphs in one `Ui` apart.
    pub fn id_salt(mut self, salt: impl AsIdSalt) -> Self {
        self.id_salt = IdSalt::new(salt);
        self
    }

    /// A span the reader points at elsewhere, in axis ticks: a side panel's section, say
    /// (`PanelState::lit`). Washed as the pointer's wash is and edged with hairlines, so it reads
    /// apart from the selection.
    pub fn lit(mut self, span: Option<Range<i64>>) -> Self {
        self.lit = span;
        self
    }

    /// Whether a zoom step eases the window drawn to where it goes; on by default. Off, it jumps,
    /// for a host whose reader asked for reduced motion.
    pub fn motion(mut self, on: bool) -> Self {
        self.motion = on;
        self
    }

    /// The gutter left of the plot at least `width` points wide: room for the names of tracks
    /// drawn under it, which `track::gutter` measures.
    pub fn gutter(mut self, width: f32) -> Self {
        self.gutter = width;
        self
    }

    /// Whether the probe reads the row under the pointer; on by default. Off, the graph draws no
    /// reading and no marks, gives no reading in `Graph::shown` and AccessKit none.
    pub fn probe(mut self, on: bool) -> Self {
        self.probe = on;
        self
    }

    /// Whether each answer holds the statistics of the window drawn, before the selection's
    /// (`Viewer::answer`); on by default. Turn it off where no panel shows them: a float channel's
    /// take every sample of the window, so the whole capture is read as it opens.
    pub fn window_statistics(mut self, on: bool) -> Self {
        self.measures_window = on;
        self
    }

    /// Whether the plain wheel zooms time only after a press in the graph, until the pointer
    /// leaves it; off by default, when it zooms at once. Until then the vertical wheel is left to
    /// the `Ui`, for a host that puts the graph in a scrolling area.
    pub fn wheel_after_press(mut self, on: bool) -> Self {
        self.wheel_after_press = on;
        self
    }

    /// The rows in this order of channels, analog and digital interleaved: each trace and lane
    /// where `channels` names its channel, then those it leaves out, traces first. A channel it
    /// names that has no row is passed over, so a host may give its whole order of channels.
    /// Without it, the traces come first, then the lanes.
    pub fn order(mut self, channels: &'a [usize]) -> Self {
        self.order = channels;
        self
    }

    /// Has the lanes the reader hasn't sized share the room the rows leave of `height`, which the
    /// whole graph may take: as much each as such a trace, up to 84 points. Without it, the default,
    /// a lane keeps its own height whatever the room. A handle moved holds the lanes over it at the
    /// height they are drawn, so that its edge follows the pointer.
    pub fn lanes_fill(mut self, height: f32) -> Self {
        self.lanes_fill = Some(height);
        self
    }

    /// Whether each row has a handle on its lower edge, in the names column, that sets its height
    /// (`ViewState::heights`); on by default. In a graph of a fixed height, which `height` gives
    /// or the traces take from the space left, a trace's handle trades height with the row below
    /// it, so the total holds, and a last trace has none; a lane's sets its own height, and the
    /// traces take up the difference. Where the lanes give way (`height`), a handle moved keeps
    /// each lane at the height it is drawn.
    pub fn row_handles(mut self, on: bool) -> Self {
        self.handles = on;
        self
    }

    /// Whether what can be dragged in the names column is drawn there: each row's handle, a grip of
    /// `shaping`, a decoder's place among its siblings. On by default; a host taking a picture of the
    /// graph turns it off for that frame, and each still takes the pointer.
    pub fn grips(mut self, on: bool) -> Self {
        self.grips = on;
        self
    }

    /// Whether the traces' value scales take gestures and keys; on by default. Off, no scale takes
    /// the wheel, a pinch, a drag, a double click or keys, and none is a Tab stop: the wheel over a
    /// scale is left to the `Ui`, as over the names column, and `Shown::scales` lists none. A drag
    /// on the plot moves time alone, and Home, on the plot or by `press`, shows the whole recording
    /// and leaves each trace's `Y` as it is, so a trace's `Y` changes only as the host sets it.
    /// Each scale keeps its labels, and its AccessKit node names its range. It holds for the frame
    /// the graph is built in and nothing keeps it, so a host that turns it off once a gesture fits a
    /// trace takes no gesture from the next frame.
    pub fn value_gestures(mut self, on: bool) -> Self {
        self.values = on;
        self
    }

    /// When the lane of notes shows over the rows; `Notes::Annotated` by default.
    pub fn notes(mut self, notes: Notes) -> Self {
        self.notes = notes;
        self
    }

    /// What the lane of notes says, in its first sub-lane, where no annotation, painting or not,
    /// lies on a channel shown anywhere in the recording, an alias a decode resolves among them
    /// wherever its anchor is; one naming no channel lies on every one. Without it the lane says
    /// nothing.
    pub fn empty_notes(mut self, words: &'a str) -> Self {
        self.empty_notes = Some(words);
        self
    }

    /// Rules every note's bounds across the rows, as the web's inset does, and washes the hovered
    /// span across them. Without it only the focused note's (`ViewState::note`) and the hovered
    /// note's are ruled.
    pub fn note_rules(mut self, every: bool) -> Self {
        self.note_rules = every;
        self
    }

    /// The overlays drawn (ANNOTATIONS.md, "Overlays"): each one's traces shown in one row, at the
    /// place in the rows' order of the earliest of them, the later over the earlier; one with
    /// fewer than two traces shown is a channel's row as any other. None, the default, draws those
    /// the recording declares (`Recording::overlays`), and `Some(&[])` none. A host chooses among
    /// the declared overlays, some or all of them, and declares none of its own.
    pub fn overlays(mut self, overlays: Option<&'a [Overlay]>) -> Self {
        self.overlays = overlays;
        self
    }

    /// Shapes the rows, as the web view's `shaping` attribute does: each row draws at its
    /// channel's move in `shape`, and the parts of a channel's data outside the span `shape` keeps
    /// of it fade under the surface. A grip at the left of each row's name moves its channel: a
    /// drag sideways moves it in time, an edge of it landing on another row's edge shown within 6
    /// points unless Alt is held, and up or down over another row moves its row there. A bar at
    /// each end of the kept span trims it: a drag moves that end, landing on the channel's own
    /// edge shown within 6 points. With a grip's focus, ← → move the channel about a point's
    /// worth, ten with Shift, and ↑ ↓ its row; with a bar's, ← → move its end, and Home a start
    /// bar and End an end bar to the data's own. Escape, there or on the plot, takes back the trim
    /// just made (`Shown::last_trim`). A derived channel's row, an overlaid row and the row of a
    /// channel this version can't read have neither. The graph changes `shape` itself and says what
    /// it changed (`Shown::shape_change`). The rows stay in the host's `order`: a row moves among
    /// them once the host puts it where `ShapeChange::Reordered` says, and its grip stays under the
    /// pointer meanwhile.
    ///
    /// With the channels in groups (`ShapeState::set_groups`), a band with a group's name heads
    /// each run of its rows in the host's order, every row of a group draws at its group's
    /// alignment on top of its own move, and a channel's grip moves its row only among its group's
    /// rows. A grip on each group's first band aligns the group: a drag sideways moves it by the
    /// ticks the pointer crosses, an edge of it landing on another row's edge shown within 6
    /// points, and on its let-go within 24, unless Alt is held, and beside the pointer it says the
    /// alignment; held at the plot's edge it scrolls the window that way. With its focus, ← →
    /// move the group about a point's worth, ten with Shift. It comes before its rows' grips in the
    /// focus order, and says what it changed as `ShapeChange::Aligned`.
    ///
    /// A frame whose moves differ from those the graph last gave its viewer gives them, and the
    /// viewer reads its recording moved (`Recording::moved`) from its next query on; while a drag
    /// holds a grip or a bar, once it lets go. Until that answer lands, each row draws the answer
    /// held moved by its channel's move since, a note or a paint on that one channel with it, and
    /// the probe reads none of those rows, nor anything while a grip or a bar drags.
    pub fn shaping(mut self, shape: &'a mut ShapeState) -> Self {
        self.shape = Some(shape);
        self
    }

    /// Shows each listed channel under the name given, in the names column, the probe's reading,
    /// AccessKit's labels and, with `decoded`, the decoder dialog's channel choosers, as the web
    /// view shows a name as it is typed. What names a channel to the recording keeps its own name:
    /// the lane of notes takes the annotations on it, a row draws the paints on it, and a decoder
    /// reads it.
    pub fn names(mut self, names: &'a [(usize, &'a str)]) -> Self {
        self.names = names;
        self
    }

    /// Draws a persistence view in place of the rows (ANNOTATIONS.md, "Persistence"): the table
    /// of the recording's sidecar with the id `table`, its occurrences folded on the viewer's query
    /// thread and drawn as they come, each trace's pixels shaded by the share of the occurrences
    /// that passed through them. None, the default, draws the rows. The graph keeps the height the
    /// rows would take, and takes more only where the table needs it (`least_height`). An id the
    /// sidecar has no table of says so in the view's key. While a table shows, the graph changes
    /// none of the host's state: the window, the cursors, the traces' values and the shape are the
    /// rows', and come back as they were with None. `Graph::shown` gives what the view showed.
    ///
    /// A viewer folds one table at a time: two graphs of one viewer showing two tables replace
    /// each other's fold every frame. The first frame without a table drops the fold and its image.
    pub fn persistence(mut self, table: Option<&'a str>) -> Self {
        self.persistence = table;
        self
    }

    /// The persistence view's fold is fed by the decode the graph's tracks show: a table that
    /// needs the decode folds rather than refusing.
    #[cfg(feature = "decode")]
    pub(crate) fn fed(mut self) -> Self {
        self.fed = true;
        self
    }

    /// The table the graph shows a persistence view of, where it does.
    #[cfg(feature = "decode")]
    pub(crate) fn persisting(&self) -> Option<&'a str> {
        self.persistence
    }

    /// The least height the graph takes, in points: its rows' least, a lane's 24 in a graph of a
    /// fixed height, the head bands of `shaping`'s groups, the time axis, the key of the roles, and
    /// the lane of notes where it shows. While a persistence view shows, the larger of that and
    /// what its table needs, once the viewer has read the table.
    /// For `Notes::Annotated`, before the graph's first frame and after, that is where the
    /// recording has annotations now. It draws this tall where `height`, or the space left, is
    /// less.
    pub fn least_height(&self, ctx: &egui::Context) -> f32 {
        let facts = self.viewer.facts();
        let least = self.plan_now(ctx, &facts).least;
        match self.persistence {
            Some(id) => least.max(self.table_least(ctx, id, &facts)),
            None => least,
        }
    }

    /// How much of `least_height` isn't the rows': a host that gives the graph less than all of it
    /// shows this much less of them than that.
    pub fn round_rows(&self, ctx: &egui::Context) -> f32 {
        self.plan_now(ctx, &self.viewer.facts()).around
    }

    fn plan_now(&self, ctx: &egui::Context, facts: &Facts) -> Plan {
        let label_row = (ctx.fonts_mut(|f| f.row_height(&self.palette.labels)) + 2.0).ceil();
        let figure_row = ctx.fonts_mut(|f| f.row_height(&self.palette.figures));
        self.plan((label_row, figure_row), facts, self.notes_now(facts))
    }

    /// A key the host presses for the reader this frame, taken as the focused plot takes it,
    /// with no modifier: Home, the arrows, + −, Enter. For a menu item that does what its key
    /// does; any other key does nothing. While a persistence view shows (`persistence`), Escape
    /// too, which clears the view's own cursors and selection; and after a trim
    /// (`Shown::last_trim`), which it takes back.
    pub fn press(mut self, key: Option<Key>) -> Self {
        self.press = key;
        self
    }
}

/// What a frame's gestures and keys read and none of them changes: the rows laid out, the
/// recording's facts, the answer held and its extent, the plot's response and the drag's over it
/// and a decode's tracks, the Live toggle while the recording is being written, and the tracks'
/// rect.
#[derive(Clone, Copy)]
struct Frame<'f> {
    layout: &'f Layout,
    facts: &'f Facts,
    held: Option<&'f Held>,
    extent: Option<&'f Range<i64>>,
    response: &'f Response,
    drag: &'f Response,
    toggle: Option<Rect>,
    tracks: Option<Rect>,
}

/// Where the graph's parts sit, in points.
#[derive(Clone, Debug)]
pub(crate) struct Layout {
    pub rect: Rect,
    /// The names column left of the plot, beside every row: the value scales beside the traces,
    /// the lanes' names, and the rows' handles.
    pub gutter: Rect,
    /// Right of the names column, from the graph's top or the cursors' strip to the time axis:
    /// what shows of the rows, and above them of the lane of notes where that is drawn.
    pub plot: Rect,
    /// The rows, which run on under the strip and the time axis where those are held in sight
    /// (`Graph::layout`): `on_rows` says whether a point is on what shows of them.
    pub traces: Vec<Rect>,
    pub lanes: Vec<Rect>,
    /// The rows from the top: an overlaid row's is its first trace's.
    pub order: Vec<Row>,
    /// The overlaid rows, whose traces share the first's rect in `traces`.
    pub overlaid: Vec<Overlaid>,
    /// The head bands of a graph that shapes grouped channels, from the top.
    pub heads: Vec<Head>,
    /// The strip across the graph's top that the cursors' flags lie in, in a graph with cursors.
    pub strip: Option<Rect>,
    pub axis: Rect,
    /// The height the rows share, in a graph of a fixed height.
    pub room: Option<f32>,
    /// A label's row, a sub-lane's label among them.
    pub label_row: f32,
    /// A value scale's figure's row, which an overlaid row's marks stack in.
    pub figure_row: f32,
    /// The lane of notes, across the plot right over the first row, where it shows.
    pub notes: Option<Rect>,
    /// The key of the recording's paint roles, under the time axis: kept whenever the recording
    /// declares a role, so its height never changes as the reader moves.
    pub key: Option<Rect>,
}

impl Layout {
    /// What shows of the rows and of their names, between the strip and the time axis.
    pub(crate) fn rows(&self) -> Rect {
        Rect::from_x_y_ranges(self.rect.x_range(), self.plot.y_range())
    }

    /// Whether `p` is beside what shows of the rows.
    pub(crate) fn on_rows(&self, p: Pos2) -> bool {
        self.plot.y_range().contains(p.y)
    }

    pub(crate) fn row(&self, r: Row) -> Rect {
        match r {
            Row::Trace(i) => self.traces[i],
            Row::Lane(k) => self.lanes[k],
        }
    }

    /// The overlaid row trace `i` is drawn in, if it is.
    pub(crate) fn overlaid_of(&self, i: usize) -> Option<&Overlaid> {
        (self.overlaid.iter()).find(|o| o.traces.iter().any(|&(t, _)| t == i))
    }

    /// Whether trace `i` is a later trace of an overlaid row, which has no row of its own: its
    /// first trace's stands for the row.
    pub(crate) fn later(&self, i: usize) -> bool {
        self.overlaid_of(i).is_some_and(|o| o.traces[0].0 != i)
    }

    /// The row trace `i` is drawn in, its own or its overlaid row's first trace's.
    pub(crate) fn lead(&self, i: usize) -> usize {
        self.overlaid_of(i).map_or(i, |o| o.traces[0].0)
    }
}

/// A group's head band, above a row whose group differs from the row's above: the group, by its
/// place in the host's `ShapeState`, the row it heads, by its place in the order, and the band,
/// across the names column and the plot.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Head {
    pub group: usize,
    pub place: usize,
    pub rect: Rect,
}

/// An overlaid row's name: the overlay's label, else its traces' channel names, `names`, joined.
pub(crate) fn row_label<'n>(o: &Overlay, names: impl IntoIterator<Item = &'n str>) -> String {
    match o.label() {
        Some(label) => label.to_owned(),
        None => names.into_iter().collect::<Vec<_>>().join(" / "),
    }
}

impl Kept {
    /// Where overlaid row `o`'s height is kept, `overlays` those the graph draws.
    pub(crate) fn of(overlays: &[Overlay], o: &Overlaid) -> Self {
        Self::Overlay(overlays[o.overlay].traces()[0].channel())
    }
}

/// An overlay's row: the overlay, by its index in those the graph draws, whether its traces share
/// one scale, and its traces shown, in its list's order, each by its index among the graph's traces
/// and its place in the list. The first stands for the row: the rows' order names it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Overlaid {
    pub overlay: usize,
    pub shared: bool,
    pub traces: Vec<(usize, usize)>,
}

#[cfg(test)]
impl Layout {
    /// From the plot's top to the last trace's bottom, or with no trace to the first row's top:
    /// the traces and the band over them where the traces come first.
    pub(crate) fn traced(&self) -> Rect {
        let bottom = match self.traces.iter().map(|r| r.bottom()).reduce(f32::max) {
            Some(b) => b,
            None => self
                .order
                .first()
                .map_or(self.plot.bottom(), |&r| self.row(r).top()),
        };
        Rect::from_min_max(self.plot.min, pos2(self.plot.right(), bottom))
    }
}

/// The rows a graph lays out: in order, the overlaid ones, how each is sized, the head bands as
/// each headed row's place and its group, the band of the lane of notes over them, the key's
/// height, the room the lanes grow into, what isn't the rows', the least height the graph takes,
/// and the height it takes where none is given.
struct Plan {
    order: Vec<Row>,
    overlaid: Vec<Overlaid>,
    sized: Vec<Sized>,
    heads: Vec<(usize, usize)>,
    strip: f32,
    band: f32,
    key: f32,
    grows: Option<f32>,
    around: f32,
    least: f32,
    natural: f32,
}

/// The window on screen, along the plot.
#[derive(Clone, Debug)]
pub(crate) struct View {
    pub window: Range<i64>,
    pub left: f32,
    pub width: f32,
    /// Ticks a point.
    pub per: f64,
}

impl View {
    pub(crate) fn new(window: Range<i64>, plot: Rect) -> Self {
        let width = plot.width().max(1.0);
        Self {
            per: (window.end - window.start) as f64 / f64::from(width),
            window,
            left: plot.left(),
            width,
        }
    }

    pub fn x(&self, tick: f64) -> f32 {
        self.left + ((tick - self.window.start as f64) / self.per) as f32
    }

    pub fn tick(&self, x: f32) -> f64 {
        self.window.start as f64 + f64::from(x - self.left) * self.per
    }

    /// The view a row draws an answer through whose channel has moved `d` ticks since it was
    /// read: the window `d` earlier.
    pub(crate) fn shifted(&self, d: i64) -> Self {
        let w = &self.window;
        Self {
            window: w.start.saturating_sub(d)..w.end.saturating_sub(d),
            left: self.left,
            width: self.width,
            per: self.per,
        }
    }
}

/// Each channel whose row draws the answer held moved, by its move since that answer was read.
#[derive(Clone, Debug, Default)]
pub(crate) struct Shifts(Vec<(usize, i64)>);

impl Shifts {
    /// `live`'s move of each channel against `held`'s.
    fn of_moves(live: &[(usize, i64)], held: &[(usize, i64)]) -> Self {
        let at = |m: &[(usize, i64)], c: usize| m.iter().find(|x| x.0 == c).map_or(0, |x| x.1);
        let mut shifts: Vec<(usize, i64)> = (live.iter().chain(held))
            .map(|&(c, _)| (c, at(live, c).saturating_sub(at(held, c))))
            .filter(|&(_, d)| d != 0)
            .collect();
        shifts.sort_unstable();
        shifts.dedup();
        Self(shifts)
    }

    /// Channel `c`'s.
    pub(crate) fn of(&self, c: usize) -> i64 {
        self.0.iter().find(|x| x.0 == c).map_or(0, |x| x.1)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// An annotation's on `channels`, by name: its one channel's, as `Recording::moved` moves an
    /// annotation on one channel and leaves one on none or several.
    pub(crate) fn of_named(&self, channels: &[String], facts: &Facts) -> i64 {
        match channels {
            [one] if !self.is_empty() => (facts.channels.iter())
                .position(|c| c.name == *one)
                .map_or(0, |c| self.of(c)),
            _ => 0,
        }
    }
}

/// Holds the shape's moves back from the viewer of the graph `id` names, as a grip's drag does,
/// until it is called with `on` false.
#[cfg(test)]
pub(crate) fn hold_moves(ctx: &egui::Context, id: egui::Id, on: bool) {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Memory>(id).holding = on);
}

/// Channel `c`'s name as the rows show it: the one `names` gives it, else the recording's.
pub(crate) fn shown_name<'n>(names: &[(usize, &'n str)], facts: &'n Facts, c: usize) -> &'n str {
    match names.iter().find(|n| n.0 == c) {
        Some(&(_, name)) => name,
        None => facts.channels.get(c).map_or("", |i| i.name.as_str()),
    }
}

/// What a grip, a bar or a key changed in a frame of a graph that shapes (`Graph::shaping`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ShapeChange {
    /// The channel's move in the host's `ShapeState`.
    Moved { channel: usize },
    /// The span of the channel's data the host's `ShapeState` keeps.
    Trimmed { channel: usize },
    /// The reader moved the channel's row: the host puts the channel before channel `before` in
    /// its order of channels, or last where that is None.
    Reordered {
        channel: usize,
        before: Option<usize>,
    },
    /// Group `group`'s alignment in the host's `ShapeState`.
    Aligned { group: usize },
}

/// What a graph drew in its last frame: the window across its plot, and the trace's value range.
/// A host reads it with `Graph::shown`, to fix Y where it is on screen, say. A host builds none.
/// While a persistence view shows (`Graph::persistence`), `plot` and `scales` are its own and
/// `persistence` says what it shows; `window`, `y`, `traces`, `grid` and `cursor_span` stay the
/// rows' as they last drew, and `reading` is None.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Shown {
    pub window: Range<i64>,
    /// Where the plot lies across the graph, in points: a track drawn under the graph on its
    /// time axis lines up with it.
    pub plot: Range<f32>,
    /// Low, then high, in the first trace's unit. For lanes alone this is the range a trace
    /// would start from.
    pub y: (f64, f64),
    /// Value ranges of the trace rows, by channel, in their drawn order.
    pub traces: Vec<(usize, (f64, f64))>,
    /// The graph's part a picture of it holds: without the grips of `Graph::shaping` at its left
    /// and the bars past its end, and without the cursors' strip where none is placed or a lane
    /// of notes that shows none in the window.
    pub picture: Rect,
    /// What the capture is drawn on: the lane of notes, the rows and the time axis, right of the
    /// names and under the cursors' strip, as far as the host shows them.
    pub ground: Rect,
    /// The columns the lanes were drawn in, from the answer held; none before one has come. A
    /// track bins its density in them, so a bin lies under the column it counts.
    pub grid: Option<Grid>,
    /// What the probe read under the pointer in that frame; None where it read nothing, while a
    /// drag held the graph, and with the probe off.
    pub reading: Option<Reading>,
    /// The span between two distinct cursors once both placements are resolved. While the reader
    /// drags one, it stays as the drag found it.
    pub cursor_span: Option<Range<i64>>,
    /// Where each trace row's value scale lay, in the traces' order, an overlaid row's in its
    /// first trace's place: the wheel over one zooms its values, so a host that scrolls with the
    /// wheel over the names column leaves these out. None with `value_gestures` off, when the
    /// wheel over a scale is the host's.
    pub scales: Vec<Rect>,
    /// The persistence view drawn in place of the rows, where one was.
    pub persistence: Option<Folded>,
    /// The note clicked in the lane of notes in that frame, which the graph shows.
    pub clicked_note: Option<ClickedNote>,
    /// The note clicked with the secondary button in that frame, for a menu of the host's.
    pub menu_note: Option<ClickedNote>,
    /// The channels of the row clicked with the secondary button in that frame, on its name, its
    /// scale or its plot, for a menu of the host's: one, or an overlaid row's in its order.
    pub menu_row: Option<Vec<usize>>,
    /// What a grip, a bar or a key changed in that frame, with `Graph::shaping`: a frame that
    /// both moves a row's channel and its row says it reordered it.
    pub shape_change: Option<ShapeChange>,
    /// The channel whose trim Escape takes back, on the plot or pressed by the host
    /// (`Graph::press`): the one a bar trimmed last, until a channel moves or a mark changes.
    pub last_trim: Option<usize>,
    /// Cursors A and B as drawn, which a decode's tracks draw on.
    pub(crate) marks: [Option<i64>; 2],
    /// The pointer is on a cursor it could take hold of, or drags one.
    #[cfg_attr(
        not(feature = "decode"),
        expect(dead_code, reason = "a decode's tracks read it")
    )]
    pub(crate) on_cursor: bool,
    /// Enter on the plot this frame, with `Graph::items_on_enter`: the tick a decode view selects
    /// the item under.
    #[cfg_attr(
        not(feature = "decode"),
        expect(dead_code, reason = "a decode view reads it")
    )]
    pub(crate) entered: Option<i64>,
    #[cfg(test)]
    pub(crate) layout: Layout,
    /// Where the reading was painted, before the clip.
    #[cfg(test)]
    pub(crate) placed: Option<Rect>,
    /// Each note the lane of notes laid out, by id, and its sub-lane.
    #[cfg(test)]
    pub(crate) laid: Vec<(String, usize)>,
}

impl Shown {
    /// What a graph would have drawn over `window` across `plot`, for a host that draws a track
    /// without a graph above it, a bench for one.
    pub fn new(window: Range<i64>, plot: Range<f32>) -> Self {
        Self {
            window,
            plot,
            y: (0.0, 1.0),
            traces: Vec::new(),
            picture: Rect::NOTHING,
            ground: Rect::NOTHING,
            grid: None,
            reading: None,
            cursor_span: None,
            scales: Vec::new(),
            clicked_note: None,
            menu_note: None,
            menu_row: None,
            shape_change: None,
            last_trim: None,
            marks: [None, None],
            on_cursor: false,
            entered: None,
            persistence: None,
            #[cfg(test)]
            layout: Layout {
                rect: Rect::NOTHING,
                gutter: Rect::NOTHING,
                plot: Rect::NOTHING,
                traces: Vec::new(),
                lanes: Vec::new(),
                order: Vec::new(),
                strip: None,
                axis: Rect::NOTHING,
                room: None,
                label_row: 0.0,
                figure_row: 0.0,
                notes: None,
                key: None,
                overlaid: Vec::new(),
                heads: Vec::new(),
            },
            #[cfg(test)]
            placed: None,
            #[cfg(test)]
            laid: Vec::new(),
        }
    }
}

/// A persistence view's frame (`Graph::persistence`): the table shown, where its fold stands an
/// anchor at a time, the view's own window, cursors and selection, and what it read under the
/// pointer. The window, the cursors and the selection count the recording's ticks from the anchor:
/// zero is each occurrence, not a time on the recording's timeline. A host builds none.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Folded {
    /// The table's id.
    pub id: String,
    /// By anchor, in the table's order of anchors.
    pub anchors: Vec<FoldedAnchor>,
    /// The fold of the window shown is complete and no refold waits: what a host or a test waits
    /// for.
    pub complete: bool,
    /// The window shown, in ticks from the anchor.
    pub window: Range<i64>,
    /// Cursors A and B, in ticks from the anchor.
    pub cursors: [Option<i64>; 2],
    /// The selection, in ticks from the anchor.
    pub selection: Option<Range<i64>>,
    /// The pointer's reading, a line a trace under it.
    pub reading: Vec<String>,
}

/// One anchor of a persistence view's table: its occurrences folded, how many there are in all,
/// and the key's line for it.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct FoldedAnchor {
    /// The occurrences folded so far.
    pub folded: u64,
    /// None where it isn't known yet, or where the anchor's fold refused or failed: its `key` says
    /// which.
    pub total: Option<u64>,
    /// The key's line, as drawn: the count, or what the fold waits for, or why it refuses, or
    /// that it failed.
    pub key: String,
}

/// The note the reader clicked in the lane of notes in a frame. The graph shows it, as the web
/// view's label click does: the window `notes::around` it, eased, and `ViewState::note`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ClickedNote {
    /// A marker's annotation id, or an alias's a decode resolves.
    pub id: String,
    /// The marker's cursor; None for an alias a decode resolves, which has none.
    pub cursor: Option<MarkerCursor>,
    /// On the axis; a point's is `start..start`.
    pub span: Range<i64>,
}

/// A zoom step under way: the window drawn eases from `from` to the window the graph set.
#[derive(Clone, Debug)]
struct Ease {
    /// The window drawn when the step was taken.
    from: Range<i64>,
    /// The window the graph set: the host's, until the host sets another.
    to: Window,
    /// When the step was taken, in egui's input time.
    since: f64,
}

/// What a primary drag on the graph or a decode's tracks does.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Drag {
    /// Pans from the host's window as the drag started.
    Pan { from: Window },
    /// Selects a span (`Memory::span`).
    Select,
    /// Moves the cursor its press took hold of (`Cursors::take`).
    Cursor,
    /// Started on the Live toggle: the press stays the toggle's, and the graph takes nothing from
    /// it.
    Live,
}

/// A drag on row `row`'s height handle, by its place from the top, and every row's height as it
/// started.
#[derive(Clone, Debug)]
struct Resize {
    row: usize,
    from: Vec<f32>,
}

/// A drag moving a trace row's values: the channel of the trace that stands for the row, and
/// each of its traces' range where the drag started (`Graph::scales_of`).
#[derive(Clone, Debug)]
struct Moving {
    channel: usize,
    from: Vec<ValueRange>,
}

/// What the graph says over its rows for a while: the keys it takes, or why a key did nothing.
#[derive(Clone, Debug)]
struct Hint {
    text: String,
    /// The keys it takes, which the next key press on the plot takes away.
    keys: bool,
    since: f64,
    until: f64,
}

impl Hint {
    /// `text` from `time` for `secs`.
    fn said(text: &str, time: f64, secs: f64) -> Self {
        Self {
            text: text.into(),
            keys: false,
            since: time,
            until: time + secs,
        }
    }
}

/// Whether a drag has selected in a graph of this context, which ends `AXIS_SELECTS`, as the web
/// view's `axisSelected` does on its page.
fn selected_by_drag(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(selected_by_drag_id()))
        .unwrap_or(false)
}

/// The id of the value scale of a trace on `channel`, in the graph whose id is `graph`.
fn scale_id(graph: egui::Id, channel: usize) -> egui::Id {
    graph.with(("value axis", channel))
}

fn selected_by_drag_id() -> egui::Id {
    egui::Id::unique("tickwave selected by a drag")
}

#[derive(Clone, Debug, Default)]
struct Memory {
    ease: Option<Ease>,
    moving: Option<Moving>,
    resize: Option<Resize>,
    /// What the graph's own frames cost, the last three, in seconds: where each took longer than a
    /// frame at 60 Hz, an ease ends at once.
    costs: [f64; 3],
    hint: Option<Hint>,
    /// The plot had the focus at the end of the last frame: a host may give it the focus between
    /// frames, or after drawing the graph, where egui reports no gain.
    focused: bool,
    /// A press in the graph since the pointer came onto it: the plain wheel zooms where the host
    /// asked for `wheel_after_press`.
    armed: bool,
    /// A pan's part of a tick not yet moved.
    pan: f64,
    /// What the primary drag under way does, decided where it started.
    drag: Option<Drag>,
    /// The span a drag selects, until both its ends have come to rest after it.
    span: Option<Arc<Mutex<Span>>>,
    /// The pointer was on the time axis last frame, the Live toggle on it included.
    on_axis: bool,
    shown: Option<Shown>,
    /// The pulse under the pointer, waiting on the rest or on its measurement.
    rest: Option<Rest>,
    /// The last pulse measured: it reads at once anywhere within it.
    measured: Option<Measured>,
    /// The viewer `rest`'s ask and `measured` came from: a host may hand the graph's id another.
    viewer: u64,
    /// Whether the lane of notes shows, as `Notes::Annotated` decided it at the first layout of
    /// this viewer, by its id.
    notes: Option<(u64, bool)>,
    /// A grip or a bar of `Graph::shaping` drags: the moves go to the viewer once it lets go.
    holding: bool,
    /// The grip's or the bar's drag under way.
    shape_drag: Option<shaping::ShapeDrag>,
    /// The trim a bar made last, which Escape takes back, until a channel moves or a mark changes.
    last_trim: Option<shaping::LastTrim>,
    /// The last frame showed a persistence table: a frame without one drops its fold.
    folding: bool,
}

/// A pulse the pointer rests in, as the probe read it first, with the window the reader had then;
/// the tick read last frame, its measurement's ask once asked, whether that failed, and whether for
/// a tick outside the channel's data, which says nothing of another tick.
#[derive(Clone, Debug)]
struct Rest {
    channel: usize,
    level: bool,
    tick: i64,
    since: f64,
    window: Window,
    ask: Option<u64>,
    failed: bool,
    outside: bool,
}

/// Ranges with low below high: a fixed range with none gets one.
fn ordered((lo, hi): (f64, f64)) -> (f64, f64) {
    if hi > lo {
        (lo, hi)
    } else {
        (lo - 1.0, lo + 1.0)
    }
}

/// The fitted range from the values shown: zero where the graph includes it, and a twentieth
/// either side.
pub(crate) fn fitted((lo, hi): (f64, f64), include_zero: bool) -> (f64, f64) {
    let (lo, hi) = if include_zero {
        (lo.min(0.0), hi.max(0.0))
    } else {
        (lo, hi)
    };
    let margin = if hi > lo { (hi - lo) * 0.05 } else { 1.0 };
    (lo - margin, hi + margin)
}

/// The height of the lane of notes: its sub-lanes, each a label's row and four points for its
/// bracket, and two points over and under them.
pub(crate) fn notes_height(label_row: f32) -> f32 {
    NOTE_LANES as f32 * (label_row + 4.0) + 4.0
}

/// A trace row's value scale in a frame: where the row is, the range it shows, whether the reader
/// or the host fixed that range, how far it may move and zoom, and the channel's whole range.
#[derive(Clone, Copy)]
struct Scale {
    rect: Rect,
    now: ValueRange,
    fixed: bool,
    limits: ScaleLimits,
    whole: Option<(f64, f64)>,
}

impl Scale {
    /// Where `y` lies across the row: 0 at its foot, 1 at its top.
    fn place_at(&self, y: f32) -> f64 {
        f64::from(self.rect.bottom() - y) / f64::from(self.rect.height().max(1.0))
    }

    /// A fixed range narrower than the channel's whole range: a drag on the trace moves it.
    fn zoomed_in(&self) -> bool {
        self.fixed
            && (self.whole)
                .is_some_and(|(lo, hi)| self.now.hi - self.now.lo < (hi - lo) * (1.0 - 1e-9))
    }
}

/// Whether the graph's last three frames each took longer than a frame at 60 Hz: one or two may be
/// the machine's hiccup, not the graph's cost.
fn slow(memory: &Memory) -> bool {
    memory.costs.iter().all(|&c| c > FRAME)
}

/// What a frame of the graph that began at `started` cost, in seconds.
#[cfg(not(test))]
fn cost(started: Instant) -> f64 {
    started.elapsed().as_secs_f64()
}

#[cfg(test)]
thread_local! {
    /// What each frame of a graph costs in this crate's tests: none, unless a test sets it, so a
    /// debug build's frames don't end the tests' eases.
    pub(crate) static FRAME_COST: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
}

#[cfg(test)]
fn cost(_: Instant) -> f64 {
    FRAME_COST.with(std::cell::Cell::get)
}

/// `w` moved inside `extent` where it fits there, its span kept; else as it is.
fn inside(w: Range<i64>, extent: Option<&Range<i64>>) -> Range<i64> {
    let span = w.end - w.start;
    match extent.filter(|e| span <= e.end - e.start) {
        Some(e) => {
            let start = w.start.clamp(e.start, e.end - span);
            start..start + span
        }
        None => w,
    }
}

/// `view`'s window moved `by` points along time, held inside `held` where it fits there; None
/// where it stays. `rest` carries the part of a tick not yet moved from one pan to the next.
fn panned(view: &View, by: f32, rest: &mut f64, held: Option<&Range<i64>>) -> Option<Range<i64>> {
    let ticks = *rest - f64::from(by) * view.per;
    let whole = ticks.round();
    *rest = ticks - whole;
    if whole == 0.0 {
        return None;
    }
    let (w, by) = (&view.window, whole as i64);
    let to = inside(w.start.saturating_add(by)..w.end.saturating_add(by), held);
    if to == *w {
        *rest = 0.0;
        return None;
    }
    Some(to)
}

/// Window `w` moved along time by ← or →, an eighth of its span or half with Shift, held inside
/// `held` where it fits there.
fn stepped(w: &Range<i64>, key: Key, shift: bool, held: Option<&Range<i64>>) -> Range<i64> {
    let by = PAN_STEP[usize::from(shift)];
    let by = if key == Key::ArrowLeft { -by } else { by };
    let span = w.end - w.start;
    let start = w.start.saturating_add((span as f64 * by).round() as i64);
    inside(start..start.saturating_add(span), held)
}

/// The instrument's step of channel `channel`, where it has one.
fn resolution(facts: &Facts, channel: usize) -> Option<f64> {
    (facts.channels.get(channel))
        .and_then(|c| c.resolution)
        .map(Resolution::step)
}

/// What trace row `row`'s scale labels over its range: at its whole range `whole`, that range's
/// ends to the place it was rounded to, as the web view marks it; else its marks (`range_marks`)
/// by its channel's resolution, a shared overlaid row's by the finest of its traces', and under an
/// overlaid row's own scale the range's ends at `edge_place`.
fn marks_of(
    row: usize,
    traces: &[draw::TraceRow<'_>],
    layout: &Layout,
    facts: &Facts,
    whole: Option<Rounded>,
) -> Option<Marks> {
    let t = &traces[row];
    let r = ValueRange {
        lo: t.y.0,
        hi: t.y.1,
    };
    if let Some(w) = whole.filter(|w| (w.lo, w.hi) == t.y) {
        return Some(Marks {
            top: w.hi,
            bottom: w.lo,
            place: w.place,
        });
    }
    match layout.overlaid_of(row) {
        Some(o) if !o.shared => edge_place(r, resolution(facts, t.channel)).map(|place| Marks {
            top: r.hi,
            bottom: r.lo,
            place,
        }),
        Some(o) => {
            let own: Vec<Option<f64>> = (o.traces.iter())
                .map(|&(k, _)| resolution(facts, traces[k].channel))
                .collect();
            let finest = overlay::resolutions(OverlayScale::Shared, &own)
                .first()
                .copied();
            range_marks(r, finest.flatten())
        }
        None => range_marks(r, resolution(facts, t.channel)),
    }
}

/// The values over the extent of each channel `request` asks a strip or a fallback of, from its
/// columns in `answer`: their least and greatest, as the web view's `Track.wholeRange` gives them
/// before zero and rounding; None until they hold a value. The strip's channel first, then each
/// fallback's: a channel takes its first. `Held` keeps them for `raw_whole`.
pub(crate) fn wholes(request: &Request, answer: &Answer) -> Arc<[(usize, Option<ValueRange>)]> {
    let strip = (request.strip).map(|(c, _)| (c, answer.strip.as_ref()));
    let fallbacks =
        (request.fallbacks.iter().enumerate()).map(|(i, &(c, _))| (c, answer.fallbacks.get(i)));
    (strip.into_iter().chain(fallbacks))
        .map(|(c, over)| (c, over.and_then(extremes)))
        .collect()
}

/// An analog strip's least and greatest finite value, None where it holds none.
fn extremes(over: &StripAnswer) -> Option<ValueRange> {
    let Drawn::Analog { columns, .. } = &over.channel else {
        return None;
    };
    let finite = |v: &&f64| v.is_finite();
    let lo = columns
        .min
        .iter()
        .filter(finite)
        .fold(f64::INFINITY, |a, &b| a.min(b));
    let hi = columns
        .max
        .iter()
        .filter(finite)
        .fold(f64::NEG_INFINITY, |a, &b| a.max(b));
    (lo <= hi).then_some(ValueRange { lo, hi })
}

/// Channel `channel`'s values over the extent in the answer held (`wholes`), reaching zero with
/// `include_zero`. None until they hold a value.
fn raw_whole(held: &Held, channel: usize, include_zero: bool) -> Option<ValueRange> {
    let (_, whole) = held.wholes.iter().find(|(c, _)| *c == channel)?;
    let ValueRange { lo, hi } = (*whole)?;
    Some(match include_zero {
        true => ValueRange {
            lo: lo.min(0.0),
            hi: hi.max(0.0),
        },
        false => ValueRange { lo, hi },
    })
}

impl<'a> Graph<'a> {
    fn layout(&self, ui: &mut Ui, facts: &Facts, notes: bool) -> Layout {
        let _span = tracing::debug_span!("layout").entered();
        let p = self.palette;
        let measure = |text: String, font: &egui::FontId| {
            ui.painter()
                .layout_no_wrap(text, font.clone(), p.ink_2)
                .size()
                .x
        };
        let label_row = (ui.fonts_mut(|f| f.row_height(&p.labels)) + 2.0).ceil();
        let figure_row = ui.fonts_mut(|f| f.row_height(&p.figures));
        let plan = self.plan((label_row, figure_row), facts, notes);
        // As wide as the widest value label a unit can take, so the plot stays where it is as
        // the labels change; with no trace, as wide as the lanes' names.
        let mut gutter: f32 = 0.0;
        let marks = |c: usize| {
            let unit = facts.channels.get(c).map_or("", |c| c.unit.as_str());
            measure(widest_mark(unit), &p.figures)
        };
        let name = |c: usize| shown_name(self.names, facts, c).to_owned();
        for c in self.trace_channels() {
            gutter = gutter.max(marks(c));
            if self.trace.is_none() && c < facts.channels.len() {
                gutter = gutter.max(measure(name(c), &p.labels));
            }
        }
        for &c in self.lanes.iter().filter(|&&c| c < facts.channels.len()) {
            gutter = gutter.max(measure(name(c), &p.labels));
        }
        // An overlaid row's label and key, beside its marks: each own scale's with its trace's
        // swatch before them.
        let overlays = self.overlays_in(facts);
        for o in &plan.overlaid {
            let traces: Vec<usize> = self.trace_channels().collect();
            let overlay = &overlays[o.overlay];
            let swatch = |place| p.swatch(overlay, place);
            let name = |i: usize| shown_name(self.names, facts, traces[i]);
            let label = row_label(overlay, o.traces.iter().map(|&(i, _)| name(i)));
            let key = (o.traces.iter()).map(|&(i, place)| {
                swatch(place) + KEY_GAP + measure(name(i).to_owned(), &p.labels)
            });
            let left = key.fold(measure(label, &p.labels), f32::max);
            let right = match o.shared {
                true => marks(traces[o.traces[0].0]),
                false => (o.traces.iter())
                    .map(|&(i, place)| marks(traces[i]) + KEY_GAP + swatch(place))
                    .fold(0.0, f32::max),
            };
            gutter = gutter.max(left + MARKS_GAP + right);
        }
        // With `shaping`, room for the grips at the left, and for the bars past the plot's end.
        let (grip, bar) = match self.shape {
            Some(_) => (shaping::GRIP, shaping::BAR),
            None => (0.0, 0.0),
        };
        let gutter = ((gutter + 12.0).ceil().max(40.0) + grip).max(self.gutter);
        let height = match self.fixed() {
            true => self.height.unwrap_or_else(|| ui.available_height()),
            false => plan.natural,
        }
        .max(plan.least);
        let width = ui.available_width().max(gutter + 40.0);
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        // The strip and the time axis stay in sight where the graph is taller than what shows of
        // it, the rows scrolling between them.
        let shown = ui.clip_rect();
        let foot = rect.bottom() - plan.key - AXIS_HEIGHT;
        let head = rect.top().max(shown.top()).min(foot - plan.strip);
        let top = head + plan.strip;
        let bottom = foot.min(shown.bottom() - AXIS_HEIGHT).max(top);
        let plot = Rect::from_min_max(
            pos2(rect.left() + gutter, top),
            pos2(rect.right() - bar, bottom),
        );
        let banded = HEAD * plan.heads.len() as f32;
        let from = rect.top() + plan.strip;
        let room = self.fixed().then_some(foot - from - plan.band - banded);
        let heights = rows::heights(&plan.sized, room);
        // A fixed height that no trace takes up is left over the rows.
        let over = room.map_or(0.0, |r| (r - heights.iter().sum::<f32>()).max(0.0));
        let mut traces = vec![Rect::NOTHING; self.trace_channels().count()];
        let mut lanes = vec![Rect::NOTHING; self.lanes.len()];
        // The lane of notes right over the first row.
        let notes = (plan.band > 0.0).then(|| {
            let top = from + over;
            Rect::from_min_max(pos2(plot.left(), top), pos2(plot.right(), top + plan.band))
        });
        let mut top = from + plan.band + over;
        let mut heads = Vec::new();
        for (place, (&r, &h)) in plan.order.iter().zip(&heights).enumerate() {
            if let Some(&(_, group)) = plan.heads.iter().find(|&&(p, _)| p == place) {
                let band =
                    Rect::from_min_max(pos2(rect.left(), top), pos2(plot.right(), top + HEAD));
                heads.push(Head {
                    group,
                    place,
                    rect: band,
                });
                top += HEAD;
            }
            let row = Rect::from_min_max(pos2(plot.left(), top), pos2(plot.right(), top + h));
            match r {
                Row::Trace(i) => match plan.overlaid.iter().find(|o| o.traces[0].0 == i) {
                    Some(o) => o.traces.iter().for_each(|&(t, _)| traces[t] = row),
                    None => traces[i] = row,
                },
                Row::Lane(k) => lanes[k] = row,
            }
            top += h;
        }
        Layout {
            gutter: Rect::from_min_max(pos2(rect.left(), plot.top()), plot.left_bottom()),
            strip: (plan.strip > 0.0).then(|| {
                Rect::from_min_size(pos2(rect.left(), head), vec2(rect.width(), plan.strip))
            }),
            room,
            axis: Rect::from_min_max(
                pos2(plot.left(), bottom),
                pos2(plot.right(), bottom + AXIS_HEIGHT),
            ),
            key: (plan.key > 0.0).then(|| {
                Rect::from_min_max(
                    pos2(plot.left(), rect.bottom() - plan.key),
                    rect.right_bottom(),
                )
            }),
            rect,
            plot,
            traces,
            lanes,
            order: plan.order,
            overlaid: plan.overlaid,
            heads,
            label_row,
            figure_row,
            notes,
        }
    }

    /// Whether the graph's height is fixed: given, or the space left that its traces take up.
    fn fixed(&self) -> bool {
        self.height.is_some() || self.trace_channels().next().is_some()
    }

    /// The overlays drawn: the host's, else the recording's.
    fn overlays_in<'f>(&self, facts: &'f Facts) -> &'f [Overlay]
    where
        'a: 'f,
    {
        self.overlays.unwrap_or(&facts.overlays)
    }

    /// The rows from the top, the traces `traces` and the lanes as `rows::ordered` orders them,
    /// but each overlay with two or more of its traces shown in one row (`overlay::rows`), its
    /// first trace's in its list, at the place of the earliest of them; and those overlaid rows.
    fn rows_of(&self, traces: &[usize], facts: &Facts) -> (Vec<Row>, Vec<Overlaid>) {
        let order = rows::ordered(traces, self.lanes, self.order);
        let overlays = self.overlays_in(facts);
        if overlays.is_empty() {
            return (order, Vec::new());
        }
        let shown: Vec<usize> = (order.iter())
            .filter_map(|&r| match r {
                Row::Trace(i) => Some(traces[i]),
                Row::Lane(_) => None,
            })
            .collect();
        let unavailable: Vec<usize> = (shown.iter().copied())
            .filter(|&c| {
                let kind = facts.channels.get(c).map(|c| &c.kind);
                matches!(kind, Some(ChannelKind::Unavailable))
            })
            .collect();
        let overlaid: Vec<Overlaid> =
            (overlay::rows(&shown, overlays.iter().map(Overlay::channels), &unavailable))
                .into_iter()
                .filter_map(|r| match r {
                    RowOf::Overlay {
                        overlay,
                        traces: places,
                    } => {
                        let o = &overlays[overlay];
                        let traces = (places.into_iter())
                            .filter_map(|place| {
                                let c = o.traces()[place].channel();
                                Some((traces.iter().position(|&t| t == c)?, place))
                            })
                            .collect();
                        let shared = o.scale() == OverlayScale::Shared;
                        Some(Overlaid {
                            overlay,
                            shared,
                            traces,
                        })
                    }
                    RowOf::Channel(_) => None,
                })
                .collect();
        let row_of = |i: usize| {
            (0..overlaid.len()).find(|&k| {
                overlaid[k]
                    .traces
                    .iter()
                    .any(|&(t, _)| traces[t] == traces[i])
            })
        };
        let mut placed = vec![false; overlaid.len()];
        let order = (order.into_iter())
            .filter_map(|r| match r {
                Row::Trace(i) => match row_of(i) {
                    Some(k) if placed[k] => None,
                    Some(k) => {
                        placed[k] = true;
                        Some(Row::Trace(overlaid[k].traces[0].0))
                    }
                    None => Some(r),
                },
                Row::Lane(_) => Some(r),
            })
            .collect();
        (order, overlaid)
    }

    /// Whether the lane of notes shows, as `Notes` asks, `Annotated` by whether the recording has
    /// annotations now.
    fn notes_now(&self, facts: &Facts) -> bool {
        match self.notes {
            Notes::Always => true,
            Notes::Never => false,
            Notes::Annotated => facts.markers || !self.decoded.cited.is_empty(),
        }
    }

    /// Whether the lane of notes shows this frame: `notes_now`, but for `Notes::Annotated` as
    /// the graph's first layout of its viewer decided it, which `memory` keeps.
    fn notes_laid_out(&self, facts: &Facts, memory: &mut Memory) -> bool {
        if self.notes != Notes::Annotated {
            return self.notes_now(facts);
        }
        let viewer = self.viewer.id();
        match memory.notes {
            Some((v, shown)) if v == viewer => shown,
            _ => {
                let shown = self.notes_now(facts);
                memory.notes = Some((viewer, shown));
                shown
            }
        }
    }

    /// The height of the strip the cursors' flags lie in, there whether or not any is placed.
    fn strip(&self) -> f32 {
        match self.cursors {
            Some(_) => cursors::STRIP,
            None => 0.0,
        }
    }

    /// The rows in order, each sized by the height the reader set for it, if any, and the least
    /// height the graph takes: each row's least, the cursors' strip, the lane of notes where
    /// `notes` has it show, the time axis and the key. `rows` is a label's row and a figure's, which
    /// an overlaid row's names column stacks.
    fn plan(&self, (label_row, figure_row): (f32, f32), facts: &Facts, notes: bool) -> Plan {
        let traces: Vec<usize> = self.trace_channels().collect();
        let (order, overlaid) = self.rows_of(&traces, facts);
        let overlays = self.overlays_in(facts);
        let key = match facts.roles.is_empty() {
            true => 0.0,
            false => label_row + 2.0 * KEY_PAD,
        };
        let least = match self.trace {
            Some(_) => MIN_TRACE,
            None => MIN_NAMED_TRACE,
        };
        let mut sized: Vec<Sized> = (order.iter())
            .map(|&r| {
                if let Row::Trace(i) = r
                    && let Some(o) = overlaid.iter().find(|o| o.traces[0].0 == i)
                {
                    let set = self.state.height(Kept::of(overlays, o));
                    // The label and the key, a line a trace, beside the marks: two under a
                    // shared scale, two a trace each its own.
                    let n = o.traces.len() as f32;
                    let marks = if o.shared { 2.0 } else { 2.0 * n };
                    let need = ((n + 1.0) * label_row).max(marks * figure_row) + 12.0;
                    return Sized::overlaid(set, least, need.ceil());
                }
                let (trace, channel) = match r {
                    Row::Trace(i) => (true, traces[i]),
                    Row::Lane(k) => (false, self.lanes[k]),
                };
                Sized::new(trace, self.state.heights.get(&channel).copied(), least)
            })
            .collect();
        let band = match notes {
            true => notes_height(label_row),
            false => 0.0,
        };
        let heads = self.headed(&order, &traces);
        let strip = self.strip();
        let around = strip + band + HEAD * heads.len() as f32 + AXIS_HEIGHT + key;
        let least = around + rows::least(&sized, self.fixed());
        let grows = self.lanes_fill.map(|height| height - around);
        if let Some(room) = grows {
            rows::grow(&mut sized, room);
        }
        let natural = around + rows::least(&sized, false);
        Plan {
            order,
            overlaid,
            sized,
            strip,
            band,
            key,
            grows,
            around,
            least,
            natural,
            heads,
        }
    }

    /// The rows of `order` a head band goes above, with `shaping` grouped: each whose group
    /// differs from the row's above, by its place, with its group. An overlaid row is its first
    /// trace's channel's, by index among `traces`.
    fn headed(&self, order: &[Row], traces: &[usize]) -> Vec<(usize, usize)> {
        let Some(shape) = self.shape.as_deref().filter(|s| !s.groups().is_empty()) else {
            return Vec::new();
        };
        let group = |r: &Row| {
            let channel = match *r {
                Row::Trace(i) => traces[i],
                Row::Lane(k) => self.lanes[k],
            };
            shape.group_of(channel)
        };
        let mut above = None;
        let mut heads = Vec::new();
        for (place, r) in order.iter().enumerate() {
            let g = group(r);
            if let Some(g) = g
                && above != Some(g)
            {
                heads.push((place, g));
            }
            above = g;
        }
        heads
    }

    /// Trace `row`'s range as drawn over `view`, and the fit of the values it shows there, a
    /// margin added. An overlaid row's traces under a shared scale draw one range: the fit is
    /// over all of them, and a range fixed is the first of them with one in its list (`row_y`).
    fn trace_range(
        &self,
        row: usize,
        traces: &[draw::TraceRow<'_>],
        layout: &Layout,
        view: &View,
        before: Option<&Shown>,
    ) -> ((f64, f64), Option<(f64, f64)>) {
        let trace = &traces[row];
        let raw = |t: &draw::TraceRow<'_>| {
            (t.data.as_ref())
                .and_then(|d| d.fit(&view.shifted(t.shift)))
                .map(|(lo, hi)| ValueRange { lo, hi })
        };
        let fit = match layout.overlaid_of(row).filter(|o| o.shared) {
            Some(o) => {
                let fits: Vec<_> = o.traces.iter().map(|&(t, _)| raw(&traces[t])).collect();
                overlay::ranges(OverlayScale::Shared, &fits)[0]
            }
            None => raw(trace),
        }
        .map(|r| fitted((r.lo, r.hi), self.include_zero));
        let scale = self.row_y(layout, row);
        let previous = if self.trace.is_some() {
            before.map(|s| s.y)
        } else {
            before.and_then(|shown| {
                shown
                    .traces
                    .iter()
                    .find(|(c, _)| *c == trace.channel)
                    .map(|(_, y)| *y)
            })
        };
        let y = match scale {
            Y::Fixed { low, high } => (low, high),
            Y::Fit => fit.or(previous).unwrap_or(if self.include_zero {
                (0.0, 1.0)
            } else {
                (-1.0, 1.0)
            }),
        };
        (ordered(y), fit)
    }

    fn limits(channel: usize, facts: &Facts, whole: (f64, f64)) -> ScaleLimits {
        let (lo, hi) = ordered(whole);
        scale_limits(ValueRange { lo, hi }, resolution(facts, channel))
    }

    fn y_of(&self, row: usize) -> Y {
        if self.trace.is_some() {
            self.state.y
        } else {
            self.traces[row].y
        }
    }

    /// The `Y` trace `row` draws by: its own, but under an overlaid row's shared scale the first
    /// fixed one among the row's traces in its list, so a range the reader set holds whichever
    /// of them shows; Fit where none is fixed.
    fn row_y(&self, layout: &Layout, row: usize) -> Y {
        match layout.overlaid_of(row).filter(|o| o.shared) {
            Some(o) => (o.traces.iter())
                .map(|&(t, _)| self.y_of(t))
                .find(|y| matches!(y, Y::Fixed { .. }))
                .unwrap_or(Y::Fit),
            None => self.y_of(row),
        }
    }

    /// The window `view` shows, as one the user has moved.
    fn moved(&mut self, window: Range<i64>) {
        self.state.window = Window::At(window);
    }

    /// The recording so far, which a pan holds the window inside: its extent, running on to the
    /// host's now where that is later, as a followed window runs to it.
    fn recorded(&self, extent: Option<&Range<i64>>) -> Option<Range<i64>> {
        extent.map(|e| e.start..e.end.max(self.now.unwrap_or(e.end)))
    }

    /// Moves the window `view` shows `by` points along time, held inside the recording so far
    /// where it fits there. A window held where it is stays as it was, followed or not.
    fn pan(&mut self, view: &View, by: f32, extent: Option<&Range<i64>>, memory: &mut Memory) {
        let held = self.recorded(extent);
        if let Some(to) = panned(view, by, &mut memory.pan, held.as_ref()) {
            self.moved(to);
        }
    }

    /// Whether a followed window of a recording being written moves every frame: with the host's now.
    /// Without one it moves only as a snapshot is taken, which asks for its own frame.
    fn moves_with_now(&self) -> bool {
        self.now.is_some() && matches!(self.state.window, Window::Follow { .. })
    }

    /// Zooms the window the view goes to, `target`, by `factor` about the tick under `at` there. A
    /// followed window of a recording being written keeps following, its span zoomed about its
    /// end, unless `follow_zoomed` is off. A zoom out never narrows the window, and grows it no
    /// wider than `extent`, the recording's, or the window where that is wider already: a host's
    /// window wider than the recording stays as the host set it. A window it widens is held inside
    /// the extent where it fits there.
    fn zoom(
        &mut self,
        target: &View,
        at: f32,
        factor: f32,
        live: bool,
        extent: Option<&Range<i64>>,
    ) {
        let w = &target.window;
        let width = (w.end - w.start) as f64;
        let min = (f64::from(target.width) / MAX_POINTS_PER_TICK)
            .ceil()
            .max(1.0);
        let mut new = (width / f64::from(factor)).clamp(min, MAX_TICKS).round();
        let whole = extent.map(|e| (e.end - e.start) as f64);
        if new > width
            && let Some(whole) = whole
        {
            new = new.min(width.max(whole));
            if new <= width {
                return;
            }
        }
        self.zoomed = true;
        if live
            && self.follow_zoomed
            && let Window::Follow { .. } = self.state.window
        {
            self.state.window = Window::Follow { span: new as i64 };
            return;
        }
        let tick = target.tick(at);
        let mut start = (tick - (tick - w.start as f64) / width * new).round();
        if new > width
            && let Some(e) = extent
            && new <= (e.end - e.start) as f64
        {
            start = start.clamp(e.start as f64, e.end as f64 - new);
        }
        self.moved(start as i64..(start + new) as i64);
    }

    /// The window drawn: the ease's at time `now`, or the target where none is under way. An ease
    /// that has run its time ends, and so does one while the graph's frames are slow (`slow`).
    fn drawn(&self, memory: &mut Memory, extent: Option<&Range<i64>>, now: f64) -> Range<i64> {
        let target = self.state.window.resolve(extent, self.now);
        let Some(e) = &memory.ease else {
            return target;
        };
        let k = ((now - e.since) / EASE).clamp(0.0, 1.0);
        if k >= 1.0 || slow(memory) {
            memory.ease = None;
            return target;
        }
        // Ease-out: quick at first, settling into place.
        let f = 1.0 - (1.0 - k).powi(3);
        let along = |a: i64, b: i64| (a as f64 + (b as f64 - a as f64) * f).round() as i64;
        match &e.to {
            Window::At(_) => along(e.from.start, target.start)..along(e.from.end, target.end),
            // The span eases, its end where the followed window's end is now.
            Window::Follow { span } => Window::Follow {
                span: along(e.from.end - e.from.start, *span),
            }
            .resolve(extent, self.now),
        }
    }

    /// The span a drag selects, until its ends have come to rest after it, or the selection is
    /// another.
    fn select(&mut self, ui: &Ui, frame: &Frame, view: &View, memory: &mut Memory) {
        let Frame {
            layout,
            facts,
            drag,
            ..
        } = *frame;
        let selecting = memory.drag == Some(Drag::Select);
        if !selecting && memory.span.is_none() {
            return;
        }
        let digital = self.digital_rows(layout, facts);
        let near = Near {
            lanes: self.lanes,
            digital: &digital,
            cursors: self.cursors.as_ref().map_or([None; 2], |c| c.ticks()),
        };
        if memory.span.is_none() {
            let press = ui.input(|i| i.pointer.press_origin());
            memory.span = press.map(|at| {
                let span = Span::from(at, view, layout, near, self.viewer);
                Arc::new(Mutex::new(span))
            });
        }
        let Some(held) = memory.span.clone() else {
            return;
        };
        let mut span = held.lock().unwrap_or_else(|e| e.into_inner());
        // Where it was let go too: its last move may come in the same frame.
        let ends = selecting || drag.drag_stopped();
        if ends && let Some(p) = drag.interact_pointer_pos() {
            span.to(p, view, layout, near, self.viewer);
        } else if self.state.selection.as_ref() != span.given() {
            memory.span = None;
            return;
        }
        if let Some(selected) = span.span() {
            self.state.selection = Some(selected);
            ui.data_mut(|d| d.insert_temp(selected_by_drag_id(), true));
            // The span marked stays where it was drawn: a followed window stops there.
            if let Window::Follow { .. } = self.state.window {
                self.moved(view.window.clone());
            }
        }
        if !selecting && !span.landing() {
            memory.span = None;
        }
    }

    /// The channels of the row `p` is beside.
    fn channels_at(&self, layout: &Layout, p: Pos2) -> Option<Vec<usize>> {
        let row = (layout.order.iter())
            .find(|&&r| layout.on_rows(p) && layout.row(r).y_range().contains(p.y))?;
        Some(match *row {
            Row::Lane(k) => vec![self.lanes[k]],
            Row::Trace(i) => {
                let channels: Vec<usize> = self.trace_channels().collect();
                match layout.overlaid_of(i) {
                    Some(o) => o.traces.iter().map(|&(t, _)| channels[t]).collect(),
                    None => vec![channels[i]],
                }
            }
        })
    }

    /// The digital channels shown, in the order drawn.
    fn digital_rows(&self, layout: &Layout, facts: &Facts) -> Vec<usize> {
        let digital =
            |c: &usize| (facts.channels.get(*c)).is_some_and(|i| i.kind == ChannelKind::Digital);
        (layout.order.iter())
            .filter_map(|&r| match r {
                Row::Lane(k) => Some(self.lanes[k]).filter(digital),
                Row::Trace(_) => None,
            })
            .collect()
    }

    /// Time's gestures. Over the graph and a decode's tracks under it, Ctrl or Cmd with the wheel,
    /// or a pinch, zooms about the pointer anywhere but on a value scale. Right of the names
    /// column, the wheel turned up or down zooms, unless `wheel_after_press` holds it until a
    /// press, and turned sideways, or with Shift, pans; over the names column it is left to the
    /// `Ui`. A drag on the graph, or on a decode's tracks across the plot (`tracks`), moves
    /// the cursor it started on (`hold`), selects as `selects_from` says, or pans; `drag` is the
    /// two's response. `toggle` is the Live toggle, there while the recording is being written.
    fn gestures(
        &mut self,
        ui: &Ui,
        frame: &Frame,
        view: &View,
        target: &View,
        on_scale: bool,
        memory: &mut Memory,
    ) {
        let Frame {
            layout,
            extent,
            response,
            drag,
            toggle,
            tracks,
            ..
        } = *frame;
        let (plot, live) = (layout.plot, toggle.is_some());
        let r = response.rect;
        let area = Rect::from_min_max(r.min, pos2(r.right(), r.bottom() + self.tracks));
        let (zooms, sideways) = self.wheel(ui, area, plot.left(), on_scale, &mut memory.armed);
        for (x, factor) in zooms.into_iter().flatten() {
            self.zoom(target, x, factor, live, extent);
        }
        let pointer = ui.input(|i| i.pointer.hover_pos());
        let time = ui.input(|i| i.time);
        // Before the scales' gestures, which end `moving` in the frame the drag stops.
        if drag.drag_stopped()
            && let Some(Drag::Pan { from }) = &memory.drag
            && *from == self.state.window
            && memory.moving.is_none()
        {
            memory.hint = Some(Hint::said(SHIFT_SELECTS, time, HINT_SHOWN));
        }
        if !drag.dragged_by(PointerButton::Primary) {
            memory.drag = None;
        } else if drag.drag_started() || memory.drag.is_none() {
            let origin = ui.input(|i| i.pointer.press_origin());
            memory.span = None;
            memory.drag = origin.map(|o| {
                if toggle.is_some_and(|t| t.contains(o)) {
                    Drag::Live
                } else if let Some(hold) = self.hold(ui, frame, view, o)
                    && let Some(cursors) = &mut self.cursors
                {
                    cursors.take(hold, o, view);
                    Drag::Cursor
                } else if self.selects_from(o, ui.input(|i| i.modifiers.shift), layout, tracks) {
                    Drag::Select
                } else {
                    Drag::Pan {
                        from: self.state.window.clone(),
                    }
                }
            });
        }
        self.select(ui, frame, view, memory);
        // Coming onto the time axis anywhere but on Live or a cursor's flag, the plot says how to
        // select, until a drag has.
        if !drag.dragged() {
            let on = ui.rect_contains_pointer(layout.axis);
            let taken = |p: Pos2| {
                toggle.is_some_and(|t| t.contains(p)) || self.hold(ui, frame, view, p).is_some()
            };
            let taken = pointer.is_some_and(taken);
            if on && !memory.on_axis && !taken && !selected_by_drag(ui.ctx()) {
                memory.hint = Some(Hint::said(AXIS_SELECTS, time, HINT_SHOWN));
            }
            memory.on_axis = on;
        }
        let panning = matches!(memory.drag, Some(Drag::Pan { .. }));
        let by = if panning { drag.drag_delta().x } else { 0.0 };
        // A pan during an ease moves on from where the ease was going.
        if sideways + by != 0.0 {
            self.pan(target, sideways + by, extent, memory);
        }
    }

    /// Time's wheel and pinch over `area`, whose plot starts at `left`: a pinch, or Ctrl or Cmd
    /// with the wheel, anywhere off a value scale (`on_scale`); right of the names column, the
    /// wheel turned up or down, unless `wheel_after_press` holds it until `armed`, and turned
    /// sideways, or with Shift, which pans. Each zoom about the pointer's x by its factor, the
    /// pinch's then the wheel's, and how far the wheel pans, in points. `armed` is set by a press
    /// in the area and cleared as the pointer leaves it.
    fn wheel(
        &self,
        ui: &Ui,
        area: Rect,
        left: f32,
        on_scale: bool,
        armed: &mut bool,
    ) -> ([Option<(f32, f32)>; 2], f32) {
        let pointer = ui.input(|i| i.pointer.hover_pos());
        // Read from the pointer: `contains_pointer` still holds in the frame it leaves the window.
        let over = pointer.is_some() && ui.rect_contains_pointer(area);
        if !over {
            *armed = false;
        } else if ui.input(|i| i.pointer.any_pressed()) {
            *armed = true;
        }
        let Some(p) = pointer.filter(|_| over) else {
            return ([None, None], 0.0);
        };
        let pinch = ui.input(|i| i.zoom_delta_2d().x);
        let mut zooms = [(!on_scale && pinch != 1.0).then_some((p.x, pinch)), None];
        let mut sideways = 0.0;
        if p.x >= left {
            let scroll = ui.input(|i| i.smooth_scroll_delta);
            if scroll.y != 0.0 && scroll.y.abs() >= scroll.x.abs() {
                if !self.wheel_after_press || *armed {
                    ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
                    let speed = ui.ctx().options(|o| o.input_options.scroll_zoom_speed);
                    zooms[1] = Some((p.x, (scroll.y * speed).exp()));
                }
            } else if scroll.x != 0.0 {
                ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
                sideways = scroll.x;
            }
        }
        (zooms, sideways)
    }

    /// The cursor a press at `at` takes hold of: none where a drag there would select whatever lies
    /// under it, with Shift or in `select_mode`.
    fn hold(&self, ui: &Ui, frame: &Frame, view: &View, at: Pos2) -> Option<Hold> {
        let cursors = self.cursors.as_ref()?;
        let (shift, finger) = ui.input(|i| (i.modifiers.shift, i.any_touches()));
        if shift || self.state.select_mode {
            return None;
        }
        let places = (view, frame.layout, frame.tracks);
        cursors.hold(ui, places, self.palette, at, finger)
    }

    /// Whether a drag from `origin` selects: along the time axis, with Shift on the plot's rows or
    /// a decode's `tracks`, or anywhere in `select_mode`.
    fn selects_from(
        &self,
        origin: Pos2,
        shift: bool,
        layout: &Layout,
        tracks: Option<Rect>,
    ) -> bool {
        let on_rows = layout.plot.contains(origin) || tracks.is_some_and(|t| t.contains(origin));
        self.state.select_mode || layout.axis.contains(origin) || (shift && on_rows)
    }

    /// Row `row`'s scale as drawn over `view`: its range, and how far it may move and zoom, within
    /// the channel's whole range where the answer held gives it.
    fn scale_of(
        &self,
        row: usize,
        traces: &[draw::TraceRow<'_>],
        view: &View,
        frame: &Frame,
        shown: Option<&Shown>,
    ) -> Scale {
        let Frame {
            layout,
            facts,
            held,
            ..
        } = *frame;
        let trace = &traces[row];
        let (drawn, fit) = self.trace_range(row, traces, layout, view, shown);
        let whole = held
            .and_then(|h| self.whole(h, facts, trace.channel))
            .map(|r| (r.lo, r.hi));
        let (now, fixed) = match self.row_y(layout, row) {
            Y::Fixed { low, high } => (ordered((low, high)), true),
            Y::Fit => (drawn, false),
        };
        Scale {
            rect: trace.rect,
            now: ValueRange {
                lo: now.0,
                hi: now.1,
            },
            fixed,
            limits: Self::limits(trace.channel, facts, whole.or(fit).unwrap_or(drawn)),
            whole,
        }
    }

    /// Trace row `row`'s scales as drawn over `view`, each trace's by its index among the graph's
    /// traces (`scale_of`): a channel's row's one, an overlaid row's each its own; or under a
    /// shared scale the row's for all of them, over the whole range of all of them, zooming in as
    /// far as the finest of them allows (`overlay::limits`).
    fn scales_of(
        &self,
        row: usize,
        traces: &[draw::TraceRow<'_>],
        view: &View,
        frame: &Frame,
        shown: Option<&Shown>,
    ) -> Vec<(usize, Scale)> {
        let scale_of = |t| (t, self.scale_of(t, traces, view, frame, shown));
        let Some(o) = frame.layout.overlaid_of(row) else {
            return vec![scale_of(row)];
        };
        if !o.shared {
            return o.traces.iter().map(|&(t, _)| scale_of(t)).collect();
        }
        let Frame {
            facts,
            held,
            layout,
            ..
        } = *frame;
        let (_, mut shared) = scale_of(row);
        let whole = held
            .and_then(|h| self.row_whole(h, facts, layout, traces, row))
            .map(|r| ValueRange { lo: r.lo, hi: r.hi });
        let wholes = vec![whole; o.traces.len()];
        let resolutions: Vec<Option<f64>> = (o.traces.iter())
            .map(|&(t, _)| resolution(facts, traces[t].channel))
            .collect();
        if let Some(l) = overlay::limits(OverlayScale::Shared, &wholes, &resolutions)[0] {
            shared.limits = l;
            shared.whole = Some((l.whole.lo, l.whole.hi));
        }
        o.traces.iter().map(|&(t, _)| (t, shared)).collect()
    }

    /// A value scale over `rect`: a Tab stop that takes its gestures, under a hand that grabs, or
    /// with `value_gestures` off one that only hovers.
    fn scale_widget(&self, ui: &Ui, rect: Rect, id: egui::Id) -> Response {
        if !self.values {
            return ui.interact(rect, id, Sense::hover());
        }
        let scale = ui.interact(rect, id, Sense::click_and_drag());
        let icon = match scale.dragged() {
            true => CursorIcon::Grabbing,
            false => CursorIcon::Grab,
        };
        scale.on_hover_and_drag_cursor(icon)
    }

    /// What a value scale under the pointer zooms its values by this frame: a pinch's factor,
    /// times the wheel's turned up or down, which it takes, as time's is held by
    /// `wheel_after_press` until `armed`, a press in the graph since the pointer came onto it.
    fn scale_zoom(&self, ui: &Ui, armed: bool) -> f32 {
        let (pinch, scroll) = ui.input(|i| (i.zoom_delta_2d().y, i.smooth_scroll_delta));
        let mut factor = pinch;
        if scroll.y != 0.0 && scroll.y.abs() >= scroll.x.abs() && (!self.wheel_after_press || armed)
        {
            ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
            let speed = ui.ctx().options(|o| o.input_options.scroll_zoom_speed);
            factor *= (scroll.y * speed).exp();
        }
        factor
    }

    /// Fixes each trace of `scales` (`scales_of`) at its range of `to`.
    fn set_scales(&mut self, scales: &[(usize, Scale)], to: &[ValueRange]) {
        for (&(t, _), r) in scales.iter().zip(to) {
            self.set_scale(t, *r);
        }
    }

    /// Fits trace row `row`'s values to what the window shows: each of an overlaid row's traces.
    fn fit_row(&mut self, row: usize, layout: &Layout) {
        match layout.overlaid_of(row) {
            Some(o) => (o.traces.iter()).for_each(|&(t, _)| *self.scale(t) = Y::Fit),
            None => *self.scale(row) = Y::Fit,
        }
    }

    /// The value scales' gestures. On a trace row's scale, the wheel turned up or down, as time's
    /// is held by `wheel_after_press`, Ctrl or Cmd with the wheel, or a pinch, zooms its values
    /// about the pointer, a drag moves them, and a double click fits them; while it has the focus,
    /// its keys (`keys::SCALE`). A drag on the plot that starts on a row whose values are zoomed in
    /// from the channel's whole range moves them too. An overlaid row's traces each take the
    /// gesture (`overlay::zoom_each`, `move_each`), under a shared scale as one.
    fn scale_gestures(
        &mut self,
        ui: &Ui,
        frame: &Frame,
        scales: &[(usize, Response)],
        traces: &[draw::TraceRow<'_>],
        view: &View,
        memory: &mut Memory,
    ) {
        let response = frame.response;
        let shown = memory.shown.take();
        let scales_of = |this: &Self, row| this.scales_of(row, traces, view, frame, shown.as_ref());
        let nows = |s: &[(usize, Scale)]| s.iter().map(|(_, s)| s.now).collect::<Vec<_>>();
        let limits = |s: &[(usize, Scale)]| s.iter().map(|(_, s)| s.limits).collect::<Vec<_>>();
        let (pointer, origin) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.press_origin()));
        let row_at = |y: f32| {
            (traces.iter().position(|t| t.rect.y_range().contains(y))).map(|i| frame.layout.lead(i))
        };
        let plot_drag = response.dragged_by(PointerButton::Primary)
            && matches!(memory.drag, Some(Drag::Pan { .. }));
        if response.drag_started()
            && plot_drag
            && let Some(row) = origin.and_then(|o| row_at(o.y))
        {
            let s = scales_of(self, row);
            memory.moving = s.iter().any(|(_, s)| s.zoomed_in()).then(|| Moving {
                channel: traces[row].channel,
                from: nows(&s),
            });
        }
        for &(row, ref scale) in scales {
            let channel = traces[row].channel;
            // A press takes the focus, as a browser gives it, so the keys work after a click.
            if scale.clicked() || scale.drag_started() {
                scale.request_focus();
            }
            if scale.double_clicked() {
                self.fit_row(row, frame.layout);
            } else if scale.drag_started_by(PointerButton::Primary) {
                memory.moving = Some(Moving {
                    channel,
                    from: nows(&scales_of(self, row)),
                });
            }
            if let Some(p) = ui.input(|i| i.pointer.hover_pos())
                && ui.rect_contains_pointer(scale.rect)
            {
                let factor = self.scale_zoom(ui, memory.armed);
                if factor != 1.0 {
                    let s = scales_of(self, row);
                    let place = s[0].1.place_at(p.y);
                    let factor = 1.0 / f64::from(factor);
                    let to = overlay::zoom_each(&nows(&s), &limits(&s), place, factor);
                    self.set_scales(&s, &to);
                }
            }
            if scale.has_focus() {
                for (key, shift) in KEYS.taken(ui.ctx(), keys::SCALE) {
                    let s = scales_of(self, row);
                    let (now, limits) = (nows(&s), limits(&s));
                    let step = SCALE_STEP[usize::from(shift)];
                    let to = match key {
                        // Up moves the trace up: the values shown move down.
                        Key::ArrowUp => Some(overlay::move_each(&now, &limits, -step)),
                        Key::ArrowDown => Some(overlay::move_each(&now, &limits, step)),
                        Key::Plus | Key::Equals => {
                            Some(overlay::zoom_each(&now, &limits, 0.5, 1.0 / SCALE_ZOOM))
                        }
                        Key::Minus => Some(overlay::zoom_each(&now, &limits, 0.5, SCALE_ZOOM)),
                        Key::Home => (s.iter())
                            .map(|(_, s)| s.whole.map(|(lo, hi)| ValueRange { lo, hi }))
                            .collect(),
                        Key::Enter => {
                            self.fit_row(row, frame.layout);
                            None
                        }
                        _ => None,
                    };
                    if let Some(to) = to {
                        self.set_scales(&s, &to);
                    }
                }
            }
        }
        let held_by = (scales.iter())
            .find(|(_, s)| s.dragged_by(PointerButton::Primary))
            .map(|&(row, _)| row);
        let row = match held_by {
            Some(row) => Some(row),
            None if plot_drag => origin.and_then(|o| row_at(o.y)),
            None => None,
        };
        match (row, &memory.moving, pointer.zip(origin)) {
            (Some(row), Some(m), Some((p, o))) if m.channel == traces[row].channel => {
                let s = scales_of(self, row);
                if s.len() == m.from.len() {
                    let share = f64::from(p.y - o.y) / f64::from(s[0].1.rect.height().max(1.0));
                    let to = overlay::move_each(&m.from, &limits(&s), share);
                    self.set_scales(&s, &to);
                }
            }
            (None, ..) => memory.moving = None,
            _ => {}
        }
        memory.shown = shown;
    }

    /// The plot's keys, taken while it has the focus, or pressed by the host (`press`). ← and →
    /// glide the window an eighth of its span, or half with Shift, held inside the recording; ↑ +
    /// and ↓ − are zoom steps about its middle; Home shows the whole recording and each trace's
    /// whole range. Enter, for the cursors, is returned with whether Shift was held.
    fn plot_keys(
        &mut self,
        ui: &Ui,
        frame: &Frame,
        traces: &[draw::TraceRow<'_>],
        memory: &mut Memory,
    ) -> Option<bool> {
        let Frame {
            layout,
            facts,
            held,
            extent,
            response,
            ..
        } = *frame;
        let (plot, live) = (layout.plot, facts.live);
        let mut keys = Vec::new();
        if response.has_focus() {
            keys = KEYS.taken(ui.ctx(), keys::PLOT);
            self.take_steps(ui, keys::PLOT, None);
        }
        keys.extend(self.press.take().map(|key| (key, false)));
        if !(keys.is_empty() && self.steps.is_empty())
            && memory.hint.as_ref().is_some_and(|h| h.keys)
        {
            memory.hint = None;
        }
        let mut enter = None;
        for (key, shift) in keys {
            let target = View::new(self.state.window.resolve(extent, self.now), plot);
            let middle = plot.center().x;
            match key {
                Key::ArrowLeft | Key::ArrowRight => {
                    let held = self.recorded(extent);
                    self.moved(stepped(&target.window, key, shift, held.as_ref()));
                    // As a window the reader moved: it glides there.
                    self.glide = true;
                }
                Key::ArrowUp | Key::Plus | Key::Equals => {
                    self.zoom(&target, middle, STEP_ZOOM, live, extent);
                }
                Key::ArrowDown | Key::Minus => {
                    self.zoom(&target, middle, 1.0 / STEP_ZOOM, live, extent);
                }
                Key::Home => self.fit(traces, layout, facts, held),
                Key::Enter => enter = Some(shift),
                _ => {}
            }
        }
        enter
    }

    /// Takes the characters typed this frame that step a cursor from edge to edge, as `place` has
    /// them, for a graph with cursors: along `row`, the channel of the row whose handle has the
    /// focus, where it has.
    fn take_steps(&mut self, ui: &Ui, place: keys::Place, row: Option<usize>) {
        if self.cursors.is_none() {
            return;
        }
        for typed in KEYS.typed(ui.ctx(), place) {
            self.steps.push(Step {
                b: matches!(typed, '>' | '<'),
                forward: matches!(typed, '.' | '>'),
                row,
            });
        }
    }

    /// The whole recording, followed, and each trace's channel's whole range where the answer held
    /// gives it, else its fit; an overlaid row's traces under a shared scale the whole range of all
    /// of them. While the recording is being written, each trace fits instead: the window is the
    /// whole recording, so the fit covers it and grows with it. With `value_gestures` off, the
    /// traces are left as they are.
    fn fit(
        &mut self,
        traces: &[draw::TraceRow<'_>],
        layout: &Layout,
        facts: &Facts,
        held: Option<&Held>,
    ) {
        self.state.window = Window::Follow { span: i64::MAX };
        if !self.values {
            return;
        }
        for row in 0..traces.len() {
            let whole = (held.filter(|_| !facts.live))
                .and_then(|h| self.row_whole(h, facts, layout, traces, row));
            *self.scale(row) = whole.map_or(Y::Fit, |r| Y::Fixed {
                low: r.lo,
                high: r.hi,
            });
        }
    }

    /// Gives a drag that started on a handle's band, or on a grip or a bar of `bands`, to that
    /// control. Where the press and the first move land in one frame, egui hands the drag to the
    /// widget under the moved point: the plot or a value scale. Called before those widgets read
    /// the drag; egui then reports the drag it took from them as stopped this frame, one they
    /// never saw start.
    fn flicked(&self, ui: &Ui, id: egui::Id, layout: &Layout, bands: &[(egui::Id, Rect)]) {
        let ctx = ui.ctx();
        let ours = |w: egui::Id| w == id || self.trace_channels().any(|c| w == scale_id(id, c));
        if ctx.drag_started_id().is_some_and(ours)
            && let Some(o) = ui.input(|i| i.pointer.press_origin())
        {
            let handles = match self.handles {
                true => self.handle_bands(id, layout),
                false => Vec::new(),
            };
            let handles = handles.into_iter().map(|(_, grip, band)| (grip, band));
            if let Some((grip, _)) =
                (bands.iter().copied().chain(handles)).find(|(_, b)| b.contains(o))
            {
                ctx.set_dragged_id(grip);
            }
        }
    }

    /// Each row's height handle: its row's place in the order, the id of its grip, and the band
    /// on the row's lower edge in the names column that grip takes the pointer over: none, less
    /// than no height, where the edge is out of sight. In a graph of a fixed height a last trace
    /// has no handle.
    fn handle_bands(&self, id: egui::Id, layout: &Layout) -> Vec<(usize, egui::Id, Rect)> {
        let last_trace = self.fixed() && matches!(layout.order.last(), Some(Row::Trace(_)));
        let count = layout.order.len() - usize::from(last_trace);
        (layout.order.iter().enumerate().take(count))
            .map(|(i, &r)| {
                let edge = layout.row(r).bottom();
                let place = match r {
                    Row::Trace(t) => (0, t),
                    Row::Lane(k) => (1, k),
                };
                let reach = match layout.plot.y_range().expand(0.5).contains(edge) {
                    true => 4.0,
                    false => -1.0,
                };
                let rect = Rect::from_min_max(
                    pos2(layout.rect.left(), edge - reach),
                    pos2(layout.plot.left(), edge + reach),
                );
                (i, id.with(("row height", place)), rect)
            })
            .collect()
    }

    /// Each row's handle on its lower edge, in the names column: a drag moves the edge, and with
    /// the focus ↑ and ↓ move it by `ROW_STEP`, the larger with Shift, Home and End give the row
    /// the least and greatest height it can take (`rows::reach`), and Enter its default, as a
    /// double click does. In a graph of a fixed height a trace trades with the row below, and a
    /// last trace has no handle; then every trace keeps the height it is drawn at, so that they
    /// share the graph's height as drawn. A lane there takes its height from the traces. Each
    /// handle's rect, and whether it is lit: while the pointer is on it, a drag holds it, or the
    /// keys gave it the focus.
    fn handles(
        &mut self,
        ui: &Ui,
        id: egui::Id,
        layout: &Layout,
        facts: &Facts,
        memory: &mut Memory,
    ) -> Vec<(Rect, bool)> {
        let rows = (layout.label_row, layout.figure_row);
        let plan = self.plan(rows, facts, layout.notes.is_some());
        let room = layout.room;
        let traces: Vec<usize> = self.trace_channels().collect();
        let overlays = self.overlays_in(facts);
        let kept = |r: Row| match r {
            Row::Trace(i) => match layout.overlaid_of(i) {
                Some(o) => Kept::of(overlays, o),
                None => Kept::Channel(traces[i]),
            },
            Row::Lane(k) => Kept::Channel(self.lanes[k]),
        };
        let now: Vec<f32> = (layout.order.iter())
            .map(|&r| layout.row(r).height())
            .collect();
        let (pointer, origin) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.press_origin()));
        let keyboard = keyboard::keyboard_last(ui.ctx());
        let mut shown = Vec::new();
        let mut to: Option<(usize, Option<f32>)> = None;
        let mut held = false;
        for (i, grip, rect) in self.handle_bands(id, layout) {
            let r = layout.order[i];
            let g = ui
                .interact(rect, grip, Sense::CLICK | Sense::DRAG)
                .on_hover_and_drag_cursor(CursorIcon::ResizeVertical);
            // The Tab stop, its keys and its AccessKit node: the edge itself, so a focus ring the
            // host draws round it hugs the edge rather than the band, clear of the rows' names.
            let edge = Rect::from_x_y_ranges(rect.x_range(), rect.center().y..=rect.center().y);
            let h = ui.interact(edge, grip.with("focus"), Sense::FOCUSABLE);
            h.widget_info(|| {
                let name = self.row_name(layout, facts, r);
                let mut info =
                    WidgetInfo::labeled(egui::Role::Splitter, true, format!("Height of {name}"));
                info.value = Some(f64::from(now[i].round()));
                info
            });
            let (least, greatest) = rows::reach(&now, &plan.sized, i, room);
            ui.ctx().accesskit_node_builder(h.id, |node| {
                node.set_min_numeric_value(f64::from(least.round()));
                node.set_max_numeric_value(f64::from(greatest.round()));
            });
            if g.drag_started_by(PointerButton::Primary) {
                memory.resize = Some(Resize {
                    row: i,
                    from: now.clone(),
                });
            }
            if g.dragged_by(PointerButton::Primary) {
                held = true;
                // A drag over rows that have changed since it started moves nothing.
                if let Some(m) =
                    (memory.resize.as_ref()).filter(|m| m.row == i && m.from.len() == now.len())
                    && let (Some(p), Some(o)) = (pointer, origin)
                {
                    to = Some((i, Some(m.from[i] + p.y - o.y)));
                }
            }
            if g.double_clicked() {
                to = Some((i, None));
            }
            if h.has_focus() {
                for (key, shift) in KEYS.taken(ui.ctx(), keys::EDGE) {
                    let step = rows::ROW_STEP[usize::from(shift)];
                    to = match key {
                        Key::ArrowUp => Some((i, Some(now[i] - step))),
                        Key::ArrowDown => Some((i, Some(now[i] + step))),
                        Key::Home => Some((i, Some(least))),
                        Key::End => Some((i, Some(greatest))),
                        Key::Enter => Some((i, None)),
                        _ => to,
                    };
                }
                let row = match r {
                    Row::Lane(k) => Some(self.lanes[k]),
                    Row::Trace(_) => None,
                };
                self.take_steps(ui, keys::EDGE, row);
            }
            shown.push((
                rect,
                g.hovered() || g.dragged() || (h.has_focus() && keyboard),
            ));
        }
        if !held {
            memory.resize = None;
        }
        let Some((i, to)) = to else {
            return shown;
        };
        let from = (memory.resize.as_ref())
            .filter(|m| m.row == i && m.from.len() == now.len())
            .map_or(&now, |m| &m.from);
        let state = &mut *self.state;
        let before = (state.heights.clone(), state.overlay_heights.clone());
        let mine = kept(layout.order[i]);
        // A lane drawn shorter than its height, giving way to the traces' floors, is held where
        // it is drawn, so that the edge a handle moves follows the pointer.
        for (j, r) in plan.sized.iter().enumerate() {
            if !r.trace && r.set.is_some_and(|set| set > from[j] + 0.01) {
                state.set_height(kept(layout.order[j]), from[j]);
            }
        }
        // Lanes over it that would share the room anew are held as they are drawn, too.
        if let (Some(room), Some(to), false) = (plan.grows, to, plan.sized[i].trace) {
            let mut after = plan.sized.clone();
            after[i].set = Some(rows::resized(from, &plan.sized, i, to, None)[i]);
            rows::grow(&mut after, room);
            for (j, r) in after.iter().enumerate().take(i) {
                if !r.trace && r.set.is_none() && (r.own - from[j]).abs() > 0.01 {
                    state.set_height(kept(layout.order[j]), from[j]);
                }
            }
        }
        match (room, plan.sized[i].trace, to) {
            (_, false, None) | (None, true, None) => state.unset_height(mine),
            (_, false, Some(to)) | (None, true, Some(to)) => {
                let new = rows::resized(from, &plan.sized, i, to, room);
                state.set_height(mine, new[i]);
            }
            (Some(_), true, to) => {
                // A trace's default is an equal share of what the trace rows take.
                let traced = (layout.order.iter()).filter(|r| matches!(r, Row::Trace(_)));
                let (sum, count) =
                    traced.fold((0.0, 0), |(h, n), &r| (h + layout.row(r).height(), n + 1));
                let share = sum / count.max(1) as f32;
                let new = rows::resized(from, &plan.sized, i, to.unwrap_or(share), room);
                for (j, &r) in layout.order.iter().enumerate() {
                    if matches!(r, Row::Trace(_)) || j == i + 1 {
                        state.set_height(kept(r), new[j]);
                    }
                }
            }
        }
        if (&state.heights, &state.overlay_heights) != (&before.0, &before.1) {
            ui.ctx().request_discard("a row's height changed");
        }
        shown
    }

    /// With `shaping`, each channel's move since the answer `held` was read. Where the shape's
    /// moves differ from those the viewer was last given and no grip or bar holds them, it gives
    /// them first, and drops the pulse measured and the one waiting on its measurement: both were
    /// read at the moves before.
    fn shape_moves(&self, facts: &Facts, held: Option<&Held>, memory: &mut Memory) -> Shifts {
        let Some(live) = self.give_moves(facts, memory) else {
            return Shifts::default();
        };
        held.map_or_else(Shifts::default, |h| Shifts::of_moves(&live, &h.moves))
    }

    /// The shape's moves, given to the viewer where they differ from those it reads with and no
    /// drag holds them; None without `shaping`.
    fn give_moves(&self, facts: &Facts, memory: &mut Memory) -> Option<Vec<(usize, i64)>> {
        let shape = self.shape.as_deref()?;
        let mut live = shape.moves();
        live.retain(|&(c, _)| c < facts.channels.len());
        if !memory.holding {
            self.viewer.trims(shape.trims());
        }
        if !memory.holding && self.viewer.asked().as_deref() != Some(&live[..]) {
            self.viewer.shape(live.clone());
            (memory.rest, memory.measured) = (None, None);
        }
        Some(live)
    }

    /// Row `r`'s name: its channel's as shown, or its overlaid row's label (`row_label`).
    fn row_name(&self, layout: &Layout, facts: &Facts, r: Row) -> String {
        let name = |c: usize| shown_name(self.names, facts, c);
        let trace = |i: usize| self.trace_channels().nth(i).map_or("", name);
        match r {
            Row::Trace(i) => match layout.overlaid_of(i) {
                Some(o) => {
                    let overlay = &self.overlays_in(facts)[o.overlay];
                    row_label(overlay, o.traces.iter().map(|&(t, _)| trace(t)))
                }
                None => trace(i).to_owned(),
            },
            Row::Lane(k) => name(self.lanes[k]).to_owned(),
        }
    }

    /// Channel `channel`'s whole range from the answer held, reaching zero where the graph
    /// includes zero (`include_zero`).
    fn whole(&self, held: &Held, facts: &Facts, channel: usize) -> Option<Rounded> {
        let raw = raw_whole(held, channel, self.include_zero)?;
        rounded(raw, resolution(facts, channel))
    }

    /// Trace row `row`'s whole range: its channel's (`whole`), but an overlaid row's under a shared
    /// scale is the one over all its traces' values, rounded once by the finest resolution among
    /// them, as the web view's `#sharedWhole` gives it.
    fn row_whole(
        &self,
        held: &Held,
        facts: &Facts,
        layout: &Layout,
        traces: &[draw::TraceRow<'_>],
        row: usize,
    ) -> Option<Rounded> {
        let Some(o) = layout.overlaid_of(row).filter(|o| o.shared) else {
            return self.whole(held, facts, traces[row].channel);
        };
        let channels = o.traces.iter().map(|&(t, _)| traces[t].channel);
        let raws: Vec<Option<ValueRange>> = (channels.clone())
            .map(|c| raw_whole(held, c, self.include_zero))
            .collect();
        let own: Vec<Option<f64>> = channels.map(|c| resolution(facts, c)).collect();
        overlay::wholes(OverlayScale::Shared, &raws, &own)
            .first()
            .copied()
            .flatten()
    }

    fn set_scale(&mut self, row: usize, r: ValueRange) {
        *self.scale(row) = Y::Fixed {
            low: r.lo,
            high: r.hi,
        };
    }

    /// What the graph asks of its viewer: with `notes`, the window's page of notes for a lane that
    /// wide in whole points over the channels shown, as many as room thinning can keep.
    fn request(&self, columns: u32, facts: &Facts, notes: Option<(&[String], u32)>) -> Request {
        let mut channels: Vec<usize> = self.trace_channels().collect();
        let first = channels.first().copied();
        channels.extend_from_slice(self.lanes);
        let flags: Vec<&Flag<'_>> = self
            .trace_channels()
            .filter_map(|t| Flag::of(self.flags, t))
            .collect();
        // The columns of a flag with a word too, undrawn, for the probe: a column of its trace
        // too crowded for single samples reads the word where any of its samples is flagged.
        for f in flags.iter().filter(|f| self.probe && f.word.is_some()) {
            if !channels.contains(&f.channel) {
                channels.push(f.channel);
            }
        }
        let following = matches!(self.state.window, Window::Follow { .. });
        let mut markers = MarkerQuery::default();
        markers.limit = match notes {
            Some((_, width)) => NOTE_LANES * (width as usize + 3),
            None => MARKER_LIMIT,
        };
        markers.list = self.extras.marker_list;
        markers.successor_of = self.extras.successor_of;
        markers.notes =
            notes.map(|(names, width)| NoteLane::new(names.to_vec(), width, NOTE_LANES));
        // Every paint over the answer's span, however many markers the window holds, where the
        // recording declares a role to draw it in.
        markers.paints = !facts.roles.is_empty();
        let mut fallbacks: Vec<(usize, u32)> = self.lanes.iter().map(|&l| (l, columns)).collect();
        // The first trace's whole range is the strip's; each other's is one column over the extent.
        fallbacks.extend(self.trace_channels().skip(1).map(|t| (t, 1)));
        Request {
            window: self.state.window.clone(),
            // A window of its own doesn't move with now, so a moving now asks nothing.
            now: self.now.filter(|_| following),
            columns,
            channels,
            flags: flags.iter().map(|f| (f.trace, f.channel)).collect(),
            strip: first.map(|t| (t, columns)),
            fallbacks,
            measures_window: self.measures_window,
            selection: self.state.selection.clone(),
            markers,
        }
    }

    /// Asks for `wanted` when it differs from what was asked, now aside. A followed window also
    /// asks when the window on screen has left what the held answer covers; a moving now alone
    /// asks nothing, since the held answer covers a width either side and is drawn moved with
    /// it, and the viewer answers a followed request again after each snapshot itself, ending its
    /// window at the now it is given every frame. A change of the channels drawn asks at once;
    /// anything else waits for a request under way, so a pan draws its answers as they come
    /// rather than cancelling each one, and cancels a snapshot's follow-up, which the next
    /// snapshot runs again. A query that failed is asked again once `RETRY` seconds of input
    /// time have passed since a frame first saw it failed, while nothing else asks; a repaint is
    /// asked for then. `held` and `asking` are what `Viewer::held_asking` read together.
    fn ask(
        &self,
        ui: &Ui,
        wanted: Request,
        window: &Range<i64>,
        held: Option<&Held>,
        asking: bool,
    ) {
        #[cfg(feature = "live")]
        self.viewer.set_now(wanted.now);
        let sent = self.viewer.sent();
        let structural = sent.as_ref().is_none_or(|s| {
            s.channels != wanted.channels
                || s.flags != wanted.flags
                || s.strip.map(|s| s.0) != wanted.strip.map(|s| s.0)
        });
        let changed = sent.as_deref().is_none_or(|s| {
            *s != Request {
                now: s.now,
                ..wanted.clone()
            }
        });
        let following = matches!(wanted.window, Window::Follow { .. });
        let left = following
            && held.is_some_and(|h| {
                window.start < h.answer.around.start || window.end > h.answer.around.end
            });
        let due = !(structural || asking || changed || left)
            && match self.viewer.retry_in(ui.input(|i| i.time)) {
                Some(wait) if wait > 0.0 => {
                    ui.ctx().request_repaint_after_secs(wait as f32);
                    false
                }
                Some(_) => true,
                None => false,
            };
        if structural || (!asking && (changed || left || due)) {
            self.viewer.request(wanted);
        }
    }
}

impl Widget for Graph<'_> {
    fn ui(mut self, ui: &mut Ui) -> Response {
        let started = Instant::now();
        let _span = tracing::debug_span!("graph").entered();
        let id = ui.make_persistent_id(self.id_salt);
        if let Some(table) = self.persistence {
            return self.persistence_ui(ui, id, table);
        }
        let facts = self.viewer.facts();
        let (held, asking) = self.viewer.held_asking();
        let mut memory: Memory = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        if memory.folding {
            self.viewer.fold(None);
            persistence::forget(ui, id);
            memory.folding = false;
        }
        let notes = self.notes_laid_out(&facts, &mut memory);
        let layout = self.layout(ui, &facts, notes);
        // The bars where the last frame drew them, where a press lands.
        let last = (memory.shown.as_ref()).map(|s| View::new(s.window.clone(), layout.plot));
        let bands = self.shape_bands(id, &layout, &facts, last.as_ref());
        if self.handles || !bands.is_empty() {
            self.flicked(ui, id, &layout, &bands);
        }
        // Where the rows show: what is on them neither draws nor takes the pointer past it.
        let whole = ui.clip_rect();
        let rows = whole.intersect(layout.rows());
        let (mut response, drag, tracks) = self.interact(ui, id, &layout);
        ui.set_clip_rect(rows);
        let scales = self.scale_widgets(ui, id, &layout);
        ui.set_clip_rect(whole);
        // After the scales, so a handle takes the press over a scale's edge.
        let handles = match self.handles {
            true => self.handles(ui, id, &layout, &facts, &mut memory),
            false => Vec::new(),
        };
        let before = (self.state.window.clone(), self.state.selection.clone());
        // As last drawn, so a change the host has made since counts too.
        let marks = memory.shown.as_ref().map(|s| s.marks);
        let extent = held.as_ref().and_then(|h| h.answer.extent.clone());
        let time = ui.input(|i| i.time);
        // The host set a window other than the one the ease is going to: it jumps there.
        if memory
            .ease
            .as_ref()
            .is_some_and(|e| e.to != self.state.window)
        {
            memory.ease = None;
        }

        let view = View::new(self.drawn(&mut memory, extent.as_ref(), time), layout.plot);
        // After the handles, a row's grip then its bars, the order Tab takes them in; before the
        // moves are given, so a drag let go of gives them this frame.
        ui.set_clip_rect(rows);
        let (shape_change, controls) = self.shape_controls(
            ui,
            &response,
            &layout,
            &facts,
            held.as_ref(),
            &view,
            extent.as_ref(),
            &mut memory,
        );
        ui.set_clip_rect(whole);
        let shifts = self.shape_moves(&facts, held.as_ref(), &mut memory);
        let mut traces: Vec<_> = (self.trace_channels().zip(&layout.traces))
            .map(|(channel, &rect)| draw::TraceRow {
                channel,
                rect,
                shift: shifts.of(channel),
                y: (0.0, 1.0),
                marks: None,
                data: held.as_ref().and_then(|h| Trace::of(h, channel)),
            })
            .collect();
        // After the window drawn is read, so the zoom eases from it.
        if let Some(item) = self.framing.take() {
            self.frame_item(item, layout.plot, extent.as_ref());
        }
        let target = View::new(
            self.state.window.resolve(extent.as_ref(), self.now),
            layout.plot,
        );
        let live = facts.live.then(|| self.live_rect(ui, &layout));
        let frame = Frame {
            layout: &layout,
            facts: &facts,
            held: held.as_ref(),
            extent: extent.as_ref(),
            response: &response,
            drag: &drag,
            toggle: live,
            tracks,
        };
        let on_scale = self.values && scales.iter().any(|(_, s)| ui.rect_contains_pointer(s.rect));
        self.gestures(ui, &frame, &view, &target, on_scale, &mut memory);
        if self.values {
            self.scale_gestures(ui, &frame, &scales, &traces, &view, &mut memory);
        }
        let axis_drag = scales.iter().position(|(_, s)| s.dragged());
        let menu_row = (scales.iter().map(|(_, s)| s).chain([&response]))
            .find(|r| r.secondary_clicked())
            .and_then(|r| self.channels_at(&layout, r.interact_pointer_pos()?));
        // A press takes the focus, as a browser gives it, so the keys work after a click. A drag
        // from the tracks is the plot's too; a click there is the track's (`decode::tracked`).
        let from_live = matches!(memory.drag, Some(Drag::Live));
        if response.clicked() || (drag.drag_started() && !from_live) {
            response.request_focus();
        }
        let enter = self.plot_keys(ui, &frame, &traces, &mut memory);
        if self.state.window != before.0 {
            memory.ease = ((self.zoomed || self.glide) && self.motion).then(|| Ease {
                from: view.window.clone(),
                to: self.state.window.clone(),
                since: time,
            });
        }

        let view = View::new(self.drawn(&mut memory, extent.as_ref(), time), layout.plot);
        // The channels shown, by name, which the lane of notes takes annotations on.
        let names: Vec<String> = (self.trace_channels().chain(self.lanes.iter().copied()))
            .filter_map(|c| facts.channels.get(c).map(|c| c.name.clone()))
            .collect();
        // The lane's width in whole points, the scale its page is asked and laid out at.
        let lane_width = layout.plot.width().round().max(1.0) as u32;
        let moved_notes = (held.as_ref())
            .filter(|_| layout.notes.is_some() && !shifts.is_empty())
            .map_or_else(Vec::new, |h| {
                notes::moved(&h.answer.markers.window, |a| {
                    shifts.of_named(&a.channels, &facts)
                })
            });
        let notes = layout.notes.map(|rect| {
            let _span = tracing::debug_span!("notes").entered();
            let markers = held.as_ref().map(|h| &h.answer.markers);
            let lane = notes::Lane {
                rect,
                width: lane_width,
                label_row: layout.label_row,
                page: markers.map(|m| &m.window),
                anywhere: markers.and_then(|m| m.notes_anywhere),
                cited: self.decoded.cited,
                channels: &names,
                empty: self.empty_notes,
                moved: &moved_notes,
            };
            lane.lay_out(ui, self.palette, &view)
        });
        let note_under = |button| {
            (notes.as_ref().zip(response.interact_pointer_pos()))
                .filter(|&(_, p)| response.clicked_by(button) && layout.on_rows(p))
                .and_then(|(lane, p)| lane.at(p).and_then(|i| lane.clicked(i)))
        };
        let menu_note = note_under(PointerButton::Secondary);
        let clicked_note = note_under(PointerButton::Primary);
        if let Some(c) = &clicked_note {
            self.show_note(c, &view, extent.as_ref(), &mut memory, time);
        }
        let on_note = clicked_note.is_some();
        let (entered, cursors_changed) =
            self.cursor_input(ui, &frame, &view, (enter, on_note), &mut memory);
        let on_cursor = self.on_cursor(ui, &frame, &view, &memory);
        if on_cursor.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        let ticks = (self.cursors.as_ref()).map_or([None, None], |c| c.ticks());
        if marks.is_some_and(|m| m != ticks) || self.state.selection != before.1 {
            memory.last_trim = None;
        }
        self.hint_and_name(ui, &response, &layout, &mut memory, time);
        // Each trace's range, a shared overlaid row's once for all its traces.
        for i in 0..traces.len() {
            let shown = memory.shown.as_ref();
            match layout.overlaid_of(i).filter(|o| o.shared) {
                Some(o) if o.traces[0].0 != i => {}
                _ => traces[i].y = self.trace_range(i, &traces, &layout, &view, shown).0,
            }
        }
        for o in layout.overlaid.iter().filter(|o| o.shared) {
            let y = traces[o.traces[0].0].y;
            o.traces.iter().for_each(|&(t, _)| traces[t].y = y);
        }
        for i in 0..traces.len() {
            let whole =
                (held.as_ref()).and_then(|h| self.row_whole(h, &facts, &layout, &traces, i));
            traces[i].marks = marks_of(i, &traces, &layout, &facts, whole);
        }
        self.name_scales(&scales, &traces, &layout, &facts);
        if let Some(rect) = live {
            self.live_toggle(ui, id, rect, &view);
        }
        // Not where a menu or a window lies over the graph.
        let hover = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|_| ui.rect_contains_pointer(layout.rect));
        // The note under the pointer, while no drag holds the graph: washed, and its words shown.
        let lit = (notes.as_ref().zip(hover))
            .filter(|&(_, p)| !drag.dragged() && layout.on_rows(p))
            .and_then(|(l, p)| l.at(p));
        // What the probe reads at the pointer, from the answer held, while no drag holds the
        // graph.
        let probing = tracing::debug_span!("probe").entered();
        let pointer = hover.filter(|&p| self.probe && layout.on_rows(p));
        let shaping = memory.shape_drag.is_some();
        let pointer = pointer.filter(|_| !drag.dragged() && axis_drag.is_none() && !shaping);
        if memory.viewer != self.viewer.id() {
            (memory.rest, memory.measured) = (None, None);
            memory.viewer = self.viewer.id();
        }
        let ask = memory.rest.as_ref().and_then(|r| r.ask);
        match ask.and_then(|ask| self.viewer.measured(ask)) {
            Some(Landed::Measured(found)) => {
                memory.measured = Some(found);
                memory.rest = None;
            }
            Some(landed) => {
                let outside = landed == Landed::Outside;
                (memory.rest.iter_mut()).for_each(|r| (r.failed, r.outside) = (true, outside));
            }
            None => {}
        }
        let mut probed = (pointer.zip(held.as_ref())).and_then(|(p, h)| {
            let measured = memory.measured.as_ref();
            probe::read(
                p,
                &layout,
                &view,
                h,
                (&traces, self.lanes, &shifts),
                (&facts, self.names),
                self.flags,
                measured,
            )
        });
        // An overlaid row's reading goes under the row's name, a line a trace after its swatch.
        if let Some(probed) = probed.as_mut()
            && let probe::Row::Trace(i) = probed.row
            && let Some(o) = layout.overlaid_of(i)
        {
            let p = self.palette;
            let overlay = &self.overlays_in(&facts)[o.overlay];
            let (ink, ppp) = (p.trace_colour(facts.stored.as_ref()), ui.pixels_per_point());
            probed.name = self.row_name(&layout, &facts, probed.row);
            probed.swatches = (o.traces.iter())
                .map(|&(_, place)| {
                    let pen = draw::overlay_pen(p, overlay, place, ink, ppp);
                    (pen, p.swatch(overlay, place))
                })
                .collect();
        }
        self.rest(ui, &mut memory, probed.as_mut(), held.as_ref(), time);
        drop(probing);
        {
            let _span = tracing::debug_span!("build query").entered();
            let columns = (layout.plot.width() * ui.pixels_per_point())
                .round()
                .max(1.0) as u32;
            let notes = layout.notes.map(|_| (&names[..], lane_width));
            let wanted = self.request(columns, &facts, notes);
            self.ask(ui, wanted, &view.window, held.as_ref(), asking);
        }
        let paints = held.as_ref().map_or(&[][..], |h| &h.answer.markers.paints);
        let declared = (self.decoded.paints.iter()).flat_map(|p| p.roles);
        let roles: Cow<[Role]> = if declared.clone().next().is_none() {
            Cow::Borrowed(&facts.roles[..])
        } else {
            let mut roles = facts.roles.to_vec();
            for r in declared {
                if !roles.iter().any(|d| d.name == r.name) {
                    roles.push(r.clone());
                }
            }
            Cow::Owned(roles)
        };
        // The reading laid out before the frame, which washes the row it reads where it is short.
        let laid = probed.as_ref().map(|probed| {
            let (lines, swatches) = (&probed.reading.lines, &probed.swatches[..]);
            let swatched = !swatches.is_empty();
            let (many, one) = (
                probe::lay_out(ui, lines, self.palette, false, swatched),
                probe::lay_out(ui, lines, self.palette, true, swatched),
            );
            let size = probe::size_of(&many, swatches, false);
            let one_size = probe::size_of(&one, swatches, true);
            (many, one, size, one_size)
        });
        let tall = (probed.as_ref()).is_some_and(|probed| {
            let traces = match probed.row {
                probe::Row::Trace(i) => layout.overlaid_of(i).map_or(1, |o| o.traces.len()),
                probe::Row::Lane(_) => 1,
            };
            let word = Flag::of(self.flags, probed.reading.channel).and_then(|f| f.word);
            probe::tall(
                probed.rect,
                probe::tallest(ui, probed.row, traces, word, self.palette),
            )
        });
        let wash = probed.is_some() && !tall;
        let fades = self
            .shape
            .as_deref()
            .map_or_else(Vec::new, ShapeState::kept);
        ui.set_clip_rect(rows);
        draw::graph(
            ui,
            &draw::Frame {
                visible: whole.intersect(layout.rect),
                layout: &layout,
                view: &view,
                traces: &traces,
                named_traces: self.trace.is_none(),
                palette: self.palette,
                facts: &facts,
                held: held.as_ref(),
                lanes: self.lanes,
                selection: self.state.selection.as_ref(),
                lit: self.lit.as_ref(),
                ink: self.palette.trace_colour(facts.stored.as_ref()),
                roles: &roles,
                paints,
                decoded: self.decoded,
                pixels_per_point: ui.pixels_per_point(),
                live,
                probed: probed.as_ref().map(|x| (x.row, x.rect)),
                wash,
                spots: (probed.as_ref())
                    .filter(|x| !x.spots.is_empty())
                    .map(|x| (x.under, &x.spots[..])),
                mark: (probed.as_ref())
                    .and_then(|x| x.mark.map(|m| (x.rect, m)))
                    .filter(|_| {
                        matches!(probed.as_ref().map(|x| x.row), Some(probe::Row::Lane(_)))
                    }),
                notes: notes.as_ref().map(|laid| notes::Drawing {
                    laid,
                    lit,
                    focus: self.state.note.as_deref(),
                    every: self.note_rules,
                }),
                overlays: self.overlays_in(&facts),
                shifts: &shifts,
                fades: &fades,
                names: self.names,
            },
        );
        self.paint_heads(ui, &layout);
        ui.set_clip_rect(whole);
        if let Some(cursors) = &self.cursors {
            cursors.paint(ui, &view, &layout, on_cursor, self.palette);
        }
        let painter = ui
            .painter()
            .with_clip_rect(layout.rect.intersect(ui.clip_rect()));
        let handles = handles.iter().filter(|(rect, _)| rect.is_positive());
        for &(rect, lit) in handles.filter(|_| self.grips) {
            let at = rect.center();
            if lit {
                let across = layout.rect.left()..=layout.plot.right();
                painter.hline(across, at.y, Stroke::new(1.0, self.palette.ink));
            }
            let room = rect.width() - 4.0;
            grip::bar(self.palette, &painter, grip::ROW, at, false, room, lit);
        }
        ui.set_clip_rect(rows);
        self.paint_controls(ui, &layout, &controls);
        ui.set_clip_rect(whole);
        if let Some(rect) = live {
            self.paint_live(ui, id.with("live"), rect);
        }
        if let Some(lane) = &notes {
            if let Some(i) = lit {
                lane.hover(ui, id, i, (facts.timebase, facts.step));
            }
            lane.count(ui, id, layout.gutter, self.palette);
        }
        #[cfg(test)]
        let mut placed = None;
        if let (Some(probed), Some(p), Some((many, one, size, one_size))) = (&probed, pointer, laid)
        {
            let _span = tracing::debug_span!("reading").entered();
            let visible = layout.rect.intersect(ui.clip_rect());
            // The ranges under a reading across [x0, x1] of the trace read, or of each an
            // overlaid row shows, as y spans.
            let read: Vec<&draw::TraceRow<'_>> = match probed.row {
                probe::Row::Trace(i) => match layout.overlaid_of(i) {
                    Some(o) => o.traces.iter().map(|&(t, _)| &traces[t]).collect(),
                    None => traces.get(i).into_iter().collect(),
                },
                probe::Row::Lane(_) => Vec::new(),
            };
            let band = |x0: f32, x1: f32| -> Vec<(f32, f32)> {
                let (a, b) = (view.tick(x0).floor() as i64, view.tick(x1).ceil() as i64);
                let mut ys = Vec::new();
                for (row, t) in read.iter().filter_map(|r| r.data.as_ref().map(|t| (r, t))) {
                    ys.extend(
                        (t.ranges(&(a..b.max(a + 1))).into_iter())
                            .map(|(lo, hi)| (row.y_at(hi), row.y_at(lo))),
                    );
                }
                ys
            };
            let (rect, on_one) = probe::place(
                size, one_size, probed, tall, p, &layout, visible, live, band,
            );
            let galleys = if on_one { one } else { many };
            let said = (
                probed.name.as_str(),
                &probed.reading.lines[..],
                &probed.swatches[..],
            );
            probe::paint(ui, id, said, galleys, on_one, rect, visible, self.palette);
            #[cfg(test)]
            {
                placed = Some(rect);
            }
        }
        if memory.hint.as_ref().is_some_and(|h| time >= h.until) {
            memory.hint = None;
        }
        if let Some(hint) = &memory.hint {
            self.paint_hint(ui, &layout, hint, time);
        }
        memory.shown = Some(Shown {
            reading: probed.map(|x| x.reading),
            cursor_span: self.cursors.as_ref().and_then(|c| c.span()),
            scales: (scales.iter())
                .filter(|_| self.values)
                .map(|(_, s)| s.rect)
                .collect(),
            clicked_note,
            menu_note,
            menu_row,
            shape_change,
            last_trim: memory.last_trim.as_ref().map(|t| t.channel),
            marks: ticks,
            on_cursor: on_cursor.is_some(),
            entered,
            persistence: None,
            y: traces.first().map_or_else(
                || {
                    let y = match self.state.y {
                        Y::Fixed { low, high } => (low, high),
                        Y::Fit => memory.shown.as_ref().map_or(
                            if self.include_zero {
                                (0.0, 1.0)
                            } else {
                                (-1.0, 1.0)
                            },
                            |s| s.y,
                        ),
                    };
                    ordered(y)
                },
                |t| t.y,
            ),
            traces: traces.iter().map(|r| (r.channel, r.y)).collect(),
            ground: Rect::from_x_y_ranges(
                layout.plot.x_range(),
                layout.strip.map_or(layout.rect.top(), |s| s.bottom())..=layout.axis.bottom(),
            ),
            picture: {
                let sides = self.shape.as_ref().map_or(0.0, |_| shaping::GRIP);
                let bare = notes
                    .as_ref()
                    .filter(|lane| lane.out.is_empty() && lane.left_out == 0);
                // The strip where a flag stands in it, the lane of notes where it holds any.
                let top = match layout.strip.filter(|_| ticks[0].is_some()) {
                    Some(strip) => strip.top(),
                    None => bare.map_or(layout.plot.top(), |lane| lane.rect.bottom()),
                };
                Rect::from_min_max(
                    pos2(layout.rect.left() + sides, top),
                    pos2(layout.plot.right(), layout.rect.bottom()),
                )
            },
            grid: held.as_ref().map(|h| h.answer.grid),
            window: view.window.clone(),
            plot: layout.plot.left()..layout.plot.right(),
            #[cfg(test)]
            layout,
            #[cfg(test)]
            placed,
            #[cfg(test)]
            laid: (notes.as_ref())
                .map(|l| {
                    l.out
                        .iter()
                        .map(|o| (l.notes[o.note].annotation.id.clone(), o.lane))
                })
                .into_iter()
                .flatten()
                .collect(),
        });
        let easing = memory.ease.is_some();
        memory.costs.rotate_left(1);
        memory.costs[2] = cost(started);
        ui.data_mut(|d| d.insert_temp(id, memory));
        if easing || (facts.live && self.moves_with_now()) {
            ui.request_repaint();
        }
        let now = (self.state.window.clone(), self.state.selection.clone());
        if cursors_changed || now != before {
            response.mark_changed();
        }
        response
    }
}

impl Graph<'_> {
    /// The plot's response, the drag's over it and over a decode's tracks, and the tracks' rect.
    fn interact(
        &self,
        ui: &Ui,
        id: egui::Id,
        layout: &Layout,
    ) -> (Response, Response, Option<Rect>) {
        let response = ui.interact(layout.rect, id, Sense::click_and_drag());
        // A decode's tracks across the plot: a drag there is the plot's, a click the track's.
        let tracks = (self.tracks > 0.0).then(|| {
            let top = layout.rect.bottom();
            Rect::from_min_max(
                pos2(layout.plot.left(), top),
                pos2(layout.plot.right(), top + self.tracks),
            )
        });
        // The plot's drags and clicks reach over the tracks, but the plot is the Tab stop.
        let drag = match tracks {
            Some(r) => {
                response.union(ui.interact(r, id.with("tracks"), Sense::CLICK | Sense::DRAG))
            }
            None => response.clone(),
        };
        (response, drag, tracks)
    }

    /// Each trace row's value scale's response, with the trace that stands for its row: beside it
    /// in the gutter, a Tab stop of its own, while it takes its gestures. An overlaid row's is its
    /// first trace's.
    fn scale_widgets(&self, ui: &Ui, id: egui::Id, layout: &Layout) -> Vec<(usize, Response)> {
        (layout.traces.iter().zip(self.trace_channels()).enumerate())
            .filter(|&(i, _)| !layout.later(i))
            .map(|(i, (rect, channel))| {
                let gutter = Rect::from_min_max(
                    pos2(layout.gutter.left(), rect.top()),
                    pos2(layout.gutter.right(), rect.bottom()),
                );
                (i, self.scale_widget(ui, gutter, scale_id(id, channel)))
            })
            .collect()
    }

    /// Shows the note `c` the reader clicked, as the web view's label click does: the window
    /// `notes::around` it, held inside the recording so far, eased there from `view`'s; and the
    /// note focused.
    fn show_note(
        &mut self,
        c: &ClickedNote,
        view: &View,
        extent: Option<&Range<i64>>,
        memory: &mut Memory,
        time: f64,
    ) {
        let length = extent.map_or(0, |e| e.end - e.start);
        // The narrowest span the view shows, as the web's `minSpan`.
        let closest = ((f64::from(view.width) / MAX_POINTS_PER_TICK).ceil() as i64).max(2);
        let to = escapement_tickwave_view::notes::around(
            c.span.start,
            Some(c.span.end),
            length,
            closest,
        );
        self.glide_to(to, view, extent, memory, time);
        self.state.note = Some(c.id.clone());
    }

    /// Pans until `tick` is in the window's middle, or as near it as the recording's ends let it
    /// be, where it is outside the window.
    fn reveal(
        &mut self,
        tick: i64,
        view: &View,
        extent: Option<&Range<i64>>,
        memory: &mut Memory,
        time: f64,
    ) {
        let w = self.state.window.resolve(extent, self.now);
        if !(w.start..=w.end).contains(&tick) {
            let span = w.end - w.start;
            let start = tick.saturating_sub(span / 2);
            self.glide_to(
                start..start.saturating_add(span),
                view,
                extent,
                memory,
                time,
            );
        }
    }

    /// Moves the window to `to`, held inside the recording so far, eased there from `view`'s.
    fn glide_to(
        &mut self,
        to: Range<i64>,
        view: &View,
        extent: Option<&Range<i64>>,
        memory: &mut Memory,
        time: f64,
    ) {
        let held = self.recorded(extent);
        self.moved(inside(to, held.as_ref()));
        memory.ease = self.motion.then(|| Ease {
            from: view.window.clone(),
            to: self.state.window.clone(),
            since: time,
        });
    }

    /// Zooms to a decoded item's span `item` on the axis, as a double click or Zoom to it asks: the
    /// window half as wide again as the span and centred on it, at least as wide as `plot` shows at
    /// the closest zoom, held inside the recording so far. A point keeps the window's width.
    fn frame_item(&mut self, item: Range<i64>, plot: Rect, extent: Option<&Range<i64>>) {
        let length = item.end - item.start;
        let least = (f64::from(plot.width()) / MAX_POINTS_PER_TICK).ceil() as i64;
        let now = self.state.window.resolve(extent, self.now);
        let span = match length > 0 {
            true => (length + length / 2).max(least.max(1)),
            false => now.end - now.start,
        };
        let start = item.start + length / 2 - span / 2;
        let held = self.recorded(extent);
        self.moved(inside(start..start.saturating_add(span), held.as_ref()));
        self.zoomed = true;
    }

    /// The cursors' input: a drag moves the one it holds, until Escape puts it back; Escape on the
    /// plot else, as it lets the focus go, clears them and the selection; a click on the plot
    /// places one, snapped to a lane's edge on a lane; Enter places A at the middle of the window,
    /// Shift+Enter B; and the keys' steps take one from edge to edge. Gives the tick Enter selects a
    /// decoded item at, where it does, and whether the cursors have changed.
    fn cursor_input(
        &mut self,
        ui: &Ui,
        frame: &Frame,
        view: &View,
        (enter, on_note): (Option<bool>, bool),
        memory: &mut Memory,
    ) -> (Option<i64>, bool) {
        let Frame {
            layout,
            facts,
            extent,
            response,
            ..
        } = *frame;
        let middle = view.window.start + (view.window.end - view.window.start) / 2;
        // Enter selecting a decoded item reads at cursor A, or the middle with no cursors.
        let mut entered = (enter == Some(false) && self.items_on_enter).then_some(middle);
        let rows = self.digital_rows(layout, facts);
        let Some(cursors) = self.cursors.as_deref_mut() else {
            return (entered, false);
        };
        let before = (cursors.ticks(), cursors.span());
        cursors.of(self.viewer);
        cursors.poll();
        // A drag has given the plot the focus.
        let escaped = response.lost_focus()
            && match cursors.dragged().is_some() {
                true => KEYS.take(ui.ctx(), keys::DRAG, Key::Escape),
                false => KEYS.take(ui.ctx(), keys::PLOT, Key::Escape),
            };
        if escaped && cursors.dragged().is_some() {
            cursors.put_back();
            response.request_focus();
        } else if escaped {
            cursors.clear();
            self.state.selection = None;
        } else if cursors.dragged().is_some() {
            // Where it was let go too: its last move may come in the same frame.
            if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
                cursors.drag(p, view, layout, (self.lanes, &rows), self.viewer);
            }
            if memory.drag != Some(Drag::Cursor) {
                cursors.let_go();
            }
        } else if response.clicked_by(PointerButton::Primary)
            && !on_note
            && let Some(p) = response.interact_pointer_pos()
            && layout.plot.contains(p)
        {
            let lane = (layout.lanes.iter().position(|r| r.contains(p)))
                .map(|i| self.lanes[i])
                .filter(|c| rows.contains(c));
            cursors.place(p.x, view, lane, self.viewer);
        }
        match enter {
            Some(true) => cursors.place_b_at(middle),
            Some(false) if self.items_on_enter => {
                if cursors.ticks()[0].is_none() {
                    cursors.place_at(middle);
                }
                entered = cursors.ticks()[0];
            }
            Some(false) => cursors.place_at(middle),
            None => {}
        }
        for step in self.steps.drain(..) {
            cursors.step(step);
        }
        let name = |c: usize| shown_name(self.names, facts, c);
        let mut said = match cursors.stepped() {
            Some(Stepped::To { channel, new }) => new.then(|| format!("Along {}", name(channel))),
            Some(Stepped::NoEdge { channel, forward }) => {
                let side = if forward { "after" } else { "before" };
                Some(format!("No edge of {} {side} this", name(channel)))
            }
            Some(Stepped::Failed(why)) => Some(format!("Data did not load: {why}")),
            None => None,
        };
        let time = ui.input(|i| i.time);
        if let Some(tick) = cursors.take_showing() {
            self.reveal(tick, view, extent, memory, time);
            ui.ctx().request_repaint();
        }
        let window = self.state.window.resolve(extent, self.now);
        let Some(cursors) = self.cursors.as_deref_mut() else {
            return (entered, false);
        };
        if !cursors.start_step(&rows, &window, self.viewer) {
            said = Some(NO_DIGITAL.into());
        }
        if let Some(said) = said {
            memory.hint = Some(Hint::said(&said, time, HINT_SHOWN));
        }
        (entered, (cursors.ticks(), cursors.span()) != before)
    }

    /// The cursor the pointer drags, or a press where it is would take hold of.
    fn on_cursor(&self, ui: &Ui, frame: &Frame, view: &View, memory: &Memory) -> Option<usize> {
        if frame.drag.dragged() {
            return (self.cursors.as_ref()?.dragged())
                .filter(|_| memory.drag == Some(Drag::Cursor));
        }
        let p = ui.input(|i| i.pointer.hover_pos())?;
        let hold = frame.drag.hovered().then(|| self.hold(ui, frame, view, p));
        Some(hold??.which)
    }

    /// The hint a click on the time axis gives, and the keys' hint when the plot takes the focus
    /// after a key press; and the plot's accessible name.
    fn hint_and_name(
        &self,
        ui: &Ui,
        response: &Response,
        layout: &Layout,
        memory: &mut Memory,
        time: f64,
    ) {
        if response.clicked_by(PointerButton::Primary)
            && let Some(p) = response.interact_pointer_pos()
            && layout.axis.contains(p)
            && !selected_by_drag(ui.ctx())
        {
            memory.hint = Some(Hint::said(AXIS_SELECTS, time, HINT_SHOWN));
        }
        // Called every frame, so the input is watched from the graph's first frame on.
        let keyboard = keyboard::keyboard_last(ui.ctx());
        let gained = response.has_focus() && !memory.focused;
        memory.focused = response.has_focus();
        if gained && keyboard {
            memory.hint = Some(Hint {
                text: self.keys_said(keyboard::draws_arrows(ui, &self.palette.labels)),
                keys: true,
                since: time,
                until: time + KEYS_SHOWN,
            });
        }
        response.widget_info(|| {
            let said = self.keys_said(true);
            WidgetInfo::labeled(egui::Role::Group, true, format!("Plot. {said}"))
        });
    }

    /// Each value scale's accessible name: its row, the range it shows, and its keys where it
    /// takes them. An overlaid row's names each trace: each with its range under scales of their
    /// own, and after a label of the row's own under a shared one.
    fn name_scales(
        &self,
        scales: &[(usize, Response)],
        traces: &[draw::TraceRow<'_>],
        layout: &Layout,
        facts: &Facts,
    ) {
        let name = |c: usize| shown_name(self.names, facts, c);
        let says = |t: &draw::TraceRow<'_>| {
            let unit = facts
                .channels
                .get(t.channel)
                .map_or("", |c| c.unit.as_str());
            let m = t.marks?;
            format_marks_said(m.top, m.bottom, m.place, unit)
        };
        for (row, scale) in scales {
            scale.widget_info(|| {
                let mut label = self.row_name(layout, facts, Row::Trace(*row));
                let range = match layout.overlaid_of(*row) {
                    Some(o) if !o.shared => (o.traces.iter())
                        .filter_map(|&(t, _)| {
                            let t = &traces[t];
                            says(t).map(|s| format!("{} {s}", name(t.channel)))
                        })
                        .collect::<Vec<_>>()
                        .join(", "),
                    Some(o) => {
                        let names: Vec<&str> = o
                            .traces
                            .iter()
                            .map(|&(t, _)| name(traces[t].channel))
                            .collect();
                        if label != names.join(" / ") {
                            label = format!("{label} ({})", names.join(", "));
                        }
                        says(&traces[*row]).unwrap_or_default()
                    }
                    None => says(&traces[*row]).unwrap_or_default(),
                };
                let range = match range.is_empty() {
                    true => range,
                    false => format!(", {range}"),
                };
                let keys = match self.values {
                    true => {
                        " Up and down move it, plus and minus zoom it, Enter fits it to the \
                         values in view, Home shows the whole range."
                    }
                    false => "",
                };
                WidgetInfo::labeled(
                    egui::Role::Group,
                    true,
                    format!("Scale of {label}{range}.{keys}"),
                )
            });
        }
    }

    /// The rest before a pulse whose edges lie past the answer is measured: it goes on while the
    /// pointer stays within one pulse, the reader leaves the window be and no zoom step eases
    /// it, and anything else ends it, cancelling its measurement. A measured pulse that runs to
    /// the end of a recording since grown is measured again after a rest too, its figures read
    /// meanwhile, so a pulse whose end isn't recorded yet is measured at most once a rest.
    fn rest(
        &self,
        ui: &Ui,
        memory: &mut Memory,
        probed: Option<&mut Probed>,
        held: Option<&Held>,
        time: f64,
    ) {
        let wanted = probed
            .as_deref()
            .and_then(|p| p.wants.clone().or_else(|| p.stale.clone()));
        let Some(m) = wanted else {
            if memory.rest.take().is_some_and(|r| r.ask.is_some()) {
                self.viewer.cancel_measure();
            }
            return;
        };
        let same = memory.rest.as_ref().is_some_and(|r| {
            r.channel == m.channel
                && r.level == m.pulse.level
                && r.window == self.state.window
                && (!r.outside || r.tick == m.tick)
                && memory.ease.is_none()
                && held.is_some_and(|h| probe::one_pulse(h, m.channel, r.tick, m.tick))
        });
        if !same {
            if memory.rest.take().is_some_and(|r| r.ask.is_some()) {
                self.viewer.cancel_measure();
            }
            memory.rest = Some(Rest {
                channel: m.channel,
                level: m.pulse.level,
                tick: m.tick,
                since: time,
                window: self.state.window.clone(),
                ask: None,
                failed: false,
                outside: false,
            });
        }
        let Some(r) = memory.rest.as_mut() else {
            return;
        };
        // Each frame's tick is checked against the last one's, not the first: under a followed
        // window the tick a rest started on leaves the answer while the pointer rests.
        r.tick = m.tick;
        // A pulse whose measurement failed reads its level alone, and isn't asked again until the
        // rest ends.
        if r.failed
            && let Some(p) = probed
            && p.reading.measuring
        {
            let level = if r.level { "high" } else { "low" };
            (p.reading.lines, p.reading.measuring) = (vec![level.into()], false);
        }
        if r.ask.is_some() {
            return;
        }
        let waited = time - r.since;
        if waited >= REST {
            r.ask = Some(self.viewer.measure(m));
        } else {
            ui.ctx().request_repaint_after_secs((REST - waited) as f32);
        }
    }

    /// The keys the plot takes, as its hint and its accessible name say them: Enter and Escape only
    /// where the host gave it cursors, or Enter where it selects a decoded item; the arrows drawn
    /// as arrows where `arrows`, else in words.
    fn keys_said(&self, arrows: bool) -> String {
        self.keys_said_with(arrows, "fits", ", . takes A to the next edge and > B")
    }

    /// `keys_said`, with what Home does in `home`'s words, and those of the keys that step a
    /// cursor, `step`.
    fn keys_said_with(&self, arrows: bool, home: &str, step: &str) -> String {
        let mut said = match arrows {
            true => format!("← → pan, ↑ ↓ zoom, Home {home}"),
            false => format!("left and right arrows pan, up and down zoom, Home {home}"),
        };
        if self.cursors.is_some() {
            said.push_str(", Enter places a cursor");
            said.push_str(step);
            said.push_str(", Esc clears");
        } else if self.items_on_enter {
            said.push_str(", Enter selects the item in the middle");
        }
        said
    }

    /// `hint` over the middle of the rows in ink, the page's ground in its words, as the web
    /// view's: fading in and out over an ease unless `motion` is off.
    fn paint_hint(&self, ui: &Ui, layout: &Layout, hint: &Hint, time: f64) {
        self.paint_hint_over(ui, layout.plot, layout.rect, hint, time);
    }

    /// `paint_hint` over `rows`, clipped to `rect`.
    fn paint_hint_over(&self, ui: &Ui, rows: Rect, rect: Rect, hint: &Hint, time: f64) {
        let p = self.palette;
        let (alpha, fading) = match self.motion {
            true => {
                let k = ((time - hint.since).min(hint.until - time) / EASE).clamp(0.0, 1.0);
                (k as f32, k < 1.0)
            }
            false => (1.0, false),
        };
        let pad = vec2(12.0, 6.0);
        let wrap = (rows.width() - 24.0 - 2.0 * pad.x).max(1.0);
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        let galley = painter.layout(hint.text.clone(), p.labels.clone(), p.surface, wrap);
        let rect = Rect::from_center_size(rows.center(), galley.size() + 2.0 * pad);
        painter.rect_filled(rect, 6.0, p.ink.gamma_multiply(alpha));
        let words = p.surface.gamma_multiply(alpha);
        painter.galley_with_override_text_color(rect.min + pad, galley, words);
        match fading {
            true => ui.ctx().request_repaint(),
            false => ui
                .ctx()
                .request_repaint_after_secs((hint.until - time) as f32),
        }
    }

    /// Where the Live toggle sits: at the time axis's right end, one size whichever its state.
    fn live_rect(&self, ui: &Ui, layout: &Layout) -> Rect {
        let p = self.palette;
        let word = ui
            .painter()
            .layout_no_wrap(LIVE.into(), p.labels.clone(), p.ink);
        let size = word.size() + 2.0 * LIVE_PAD;
        let axis = layout.axis;
        Rect::from_min_size(
            pos2(axis.right() - size.x - 1.0, axis.center().y - size.y / 2.0),
            size,
        )
    }

    /// The Live toggle, while the recording is being written: a click, or Space or Enter while it
    /// has the focus, stops following at the window drawn, or follows again at its span.
    fn live_toggle(&mut self, ui: &Ui, id: egui::Id, rect: Rect, view: &View) {
        let following = matches!(self.state.window, Window::Follow { .. });
        let response = ui.interact(rect, id.with("live"), Sense::click());
        response.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, following, LIVE));
        if response.clicked() {
            let w = &view.window;
            self.state.window = match following {
                true => Window::At(w.clone()),
                false => Window::Follow {
                    span: w.end - w.start,
                },
            };
        }
    }

    /// The toggle as the window is now: filled in ink while it follows, outlined while not, with
    /// an ink ring while it has the focus.
    fn paint_live(&self, ui: &Ui, id: egui::Id, rect: Rect) {
        let p = self.palette;
        let following = matches!(self.state.window, Window::Follow { .. });
        let (fill, text) = match following {
            true => (p.ink, p.surface),
            false => (p.surface, p.ink),
        };
        let painter = ui.painter();
        painter.rect(rect, 3.0, fill, Stroke::new(1.0, p.ink), StrokeKind::Inside);
        let word = painter.layout_no_wrap(LIVE.into(), p.labels.clone(), text);
        painter.galley(rect.min + LIVE_PAD, word, text);
        if ui.memory(|m| m.has_focus(id)) {
            painter.rect_stroke(
                rect.expand(2.0),
                4.0,
                Stroke::new(2.0, p.ink),
                StrokeKind::Outside,
            );
        }
    }
}

impl Graph<'_> {
    /// What the graph whose response `response` is drew in its last frame; None before its first.
    pub fn shown(response: &Response) -> Option<Shown> {
        shown(&response.ctx, response.id)
    }

    /// Has the graph whose response `response` is say `text` over its rows for two seconds, from
    /// its next frame, as it says what a key of its own did.
    pub fn say(response: &Response, text: &str) {
        say(&response.ctx, response.id, text, HINT_SHOWN);
    }
}

/// What the graph with id `id` drew last.
pub(crate) fn shown(ctx: &egui::Context, id: egui::Id) -> Option<Shown> {
    ctx.data(|d| d.get_temp::<Memory>(id)).and_then(|m| m.shown)
}

/// The graph with id `id` says `text` over its rows for `secs`, from its next frame.
pub(crate) fn say(ctx: &egui::Context, id: egui::Id, text: &str, secs: f64) {
    let time = ctx.input(|i| i.time);
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Memory>(id).hint = Some(Hint::said(text, time, secs));
    });
    ctx.request_repaint();
}

#[cfg(test)]
mod wholes {
    use std::sync::atomic::AtomicBool;

    use escapement_tickwave_view::format::mapping::Mapping;
    use escapement_tickwave_view::{Cache, Recording};

    use super::*;
    use crate::tests::{EN, OVERLAID, OVERLAID_LENGTH, POWER, V3, V5};

    /// The whole range held for a channel is its strip's or fallback's columns' least and
    /// greatest finite value, as the graph folded them at each frame, and reaches zero only where
    /// the graph asks.
    #[test]
    fn the_whole_range_held_is_its_columns_least_and_greatest() {
        let rec = Recording::open(Arc::new(OVERLAID.to_vec()), Cache::new(1 << 20)).unwrap();
        let request = Request {
            window: Window::At(0..OVERLAID_LENGTH),
            now: None,
            columns: 16,
            channels: vec![V5],
            flags: Vec::new(),
            strip: Some((V5, 64)),
            fallbacks: vec![(V3, 64), (POWER, 64)],
            measures_window: true,
            selection: None,
            markers: MarkerQuery::default(),
        };
        let query = request.query(rec.extent().as_ref(), false);
        let answer = rec.query(&query, &AtomicBool::new(false)).unwrap();
        let held = Held {
            wholes: wholes(&request, &answer),
            request: Arc::new(request),
            moves: Arc::new([]),
            #[cfg(feature = "live")]
            generation: 1,
            query: Arc::new(query),
            answer: Arc::new(answer.clone()),
            maps: Arc::new([Mapping::IDENTITY; 3]),
        };
        let by_hand = |over: &StripAnswer| {
            let Drawn::Analog { columns, .. } = &over.channel else {
                panic!("not analog");
            };
            let finite = |v: &[f64]| {
                v.iter()
                    .copied()
                    .filter(|v| v.is_finite())
                    .collect::<Vec<_>>()
            };
            let lo = finite(&columns.min)
                .into_iter()
                .fold(f64::INFINITY, f64::min);
            let hi = finite(&columns.max)
                .into_iter()
                .fold(f64::NEG_INFINITY, f64::max);
            ValueRange { lo, hi }
        };
        let strips = [
            (V5, answer.strip.as_ref().unwrap()),
            (V3, &answer.fallbacks[0]),
            (POWER, &answer.fallbacks[1]),
        ];
        for (c, over) in strips {
            let want = by_hand(over);
            assert_eq!(raw_whole(&held, c, false), Some(want), "channel {c}");
            let zero = ValueRange {
                lo: want.lo.min(0.0),
                hi: want.hi.max(0.0),
            };
            assert_eq!(raw_whole(&held, c, true), Some(zero), "channel {c}");
        }
        // V5's values lie above zero: reaching zero moves its least.
        assert_ne!(raw_whole(&held, V5, true), raw_whole(&held, V5, false));
        assert_eq!(raw_whole(&held, EN, false), None, "asked of neither");
    }
}
