//! Analog traces and digital lanes on a shared time axis with markers and cursors.

use std::borrow::Cow;
use std::ops::Range;
use std::time::Instant;

use egui::{
    AsIdSalt, CursorIcon, IdSalt, Key, PointerButton, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, Vec2, Widget, WidgetInfo, pos2, vec2,
};
use escapement_tickwave_view::columns::Grid;
use escapement_tickwave_view::format::annotations::{OverlayScale, Role};
use escapement_tickwave_view::overlay::{self, Overlay, RowOf};
use escapement_tickwave_view::readouts::{format_interval, format_marks_said, widest_mark};
use escapement_tickwave_view::scale::{
    Marks, Rounded, ScaleLimits, ValueRange, edge_place, range_marks, rounded, scale_limits,
};
use escapement_tickwave_view::{ChannelKind, MarkerCursor, MarkerQuery, NoteLane, Resolution};
use escapement_tickwave_words::{Marked, of, tr, tr_mark};

use crate::column::{self as names, Column};
use crate::cursors::{self, Cursors, Hold, Step, Stepped, apart};
use crate::draw::{self, Decoded, DecodedPaint, Trace, fitted};
use crate::grip;
use crate::keyboard;
use crate::keys::{self, KEYS};
use crate::layout::{
    AXIS_HEIGHT, HEAD, Head, KEY_GAP, KEY_PAD, Keyed, Layout, MARKS_GAP, NameBy, Overlaid, Part,
    Shifts, Stays, View, row_label, shown_name, whole_name,
};
use crate::notes::{self, ClickedNote, NOTE_LANES, WrittenNote, notes_height};
use crate::palette::Palette;
use crate::probe::{self, Flag, Probed, REST, Reading};
use crate::rows::{self, Row, Sized};
use crate::state::{Kept, ShapeState, ViewState, Window, Y};
use crate::viewer::{Facts, Held, Landed, Measure, Measured, Moves, Request, Viewer, raw_whole};

mod ahead;
mod clocks;
mod column;
mod ends;
mod flags;
#[cfg(feature = "decode")]
mod lengths;
mod meets;
pub(crate) mod overview;
mod persistence;
mod place;
mod reading;
mod shaping;
mod sharing;
mod taking;
mod tools;
#[cfg(feature = "decode")]
mod two_levels;

pub(crate) use self::column::InColumn;
pub use self::column::RowsMoved;
#[cfg(feature = "decode")]
pub(crate) use self::column::{HeldRow, HeldRows};
pub use self::flags::typed_tick;
#[cfg(feature = "decode")]
pub(crate) use self::flags::{says_wrong, select_all};
pub use self::overview::{Corner, Goes, Overview};
pub use self::place::{Place, Placing};
pub use self::sharing::Share;
pub use self::taking::{HeadRoom, Rooms, Taking};
pub use self::tools::{CursorTool, CursorTools};

#[cfg(test)]
pub(crate) use persistence::line_words;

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
/// What the time axis says as the pointer comes onto it or clicks it, until a drag along one has
/// set the cursors (`axis_dragged`), as the web view's `AXIS_SETS`.
const AXIS_SETS: Marked =
    tr_mark!("Drag along the time axis, or Shift-drag on the plot, to set A and B");
/// What the plot says after a drag that moved neither the window nor a trace's values, as the web
/// view's `SHIFT_SETS`.
const SHIFT_SETS: Marked = tr_mark!("Shift-drag to set A and B");
/// What the axis says instead with `Graph::drag_sets_cursors`.
const DRAG_SETS: Marked = tr_mark!("Drag along the time axis or on the plot to set A and B");
/// What the plot says of a step where no digital channel shows, as the web view does.
const NO_DIGITAL: Marked = tr_mark!("No digital channel to step along");
/// The closest zoom: this many points a tick.
const MAX_POINTS_PER_TICK: f64 = 40.0;
const MAX_TICKS: f64 = (1u64 << 62) as f64;
const MIN_TRACE: f32 = 40.0;
const MIN_NAMED_TRACE: f32 = 112.0;
/// With `Graph::names_column`, where a trace's name and reading stand between its scale's figures.
const MIN_COLUMN_TRACE: f32 = 60.0;
/// The height of the row of a digital channel being made.
const MADE: f32 = 122.0;
/// A zoom step's ease, in seconds: a decode view's tracks slide and fade over it too.
pub(crate) const EASE: f64 = 0.15;
/// The Live toggle's word, and the room around it.
const LIVE: Marked = tr_mark!("Live");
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

/// What the plain wheel turned up or down does over a graph's plot (`Graph::wheel`). With Ctrl or Cmd
/// it zooms time whatever this says, and turned sideways or with Shift it moves along.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Wheel {
    /// It zooms time about the pointer.
    #[default]
    Zooms,
    /// It zooms once the reader has pressed in the graph, until the pointer leaves it. Until then it is
    /// left to the `Ui`, over a value scale and the strip too: for a graph in a page that scrolls.
    ZoomsAfterPress,
    /// It is left to the `Ui`, for a host to scroll the rows by. Over a value scale and the strip it
    /// zooms those.
    Scrolls,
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

/// One or more analog or derived traces and digital lanes on a shared time axis, the traces first
/// or in the host's `order`, each row as tall as the reader sets it by the handle on its lower
/// edge. A graph can also draw digital lanes alone. It draws its `Viewer`'s latest answer, mapped
/// to the window on screen while a newer one is on the way.
///
/// The wheel over the plot, and over a decode's tracks under it, zooms time about the pointer, as
/// Ctrl or Cmd with the wheel and a pinch do; Shift with the wheel, a sideways swipe or a drag
/// moves along it, held inside the recording so far where the window fits there. Over a trace's
/// value scale, the wheel, with Ctrl or Cmd or without, or a pinch zooms its values about the
/// pointer, a drag moves them and a double click fits them; once they are zoomed in from the
/// channel's whole range, a drag on the trace moves them too. A focused scale takes ↑ ↓, + −, Enter
/// and Home. A focused plot takes ← → to move along time, ↑ ↓ + − to zoom, Home for the whole
/// recording and each trace's whole range, and Enter for the cursors or a decoded item; `press`
/// takes one for the reader. With `cursors`, a drag along the time axis or a Shift-drag on the plot
/// sets both, and stops a followed window where it is drawn; a click on the axis says so. A zoom
/// keeps following. The response is `changed()` when the window or a cursor moved.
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
    traces: Traces<'a>,
    flags: &'a [Flag<'a>],
    lanes: &'a [usize],
    include_zero: bool,
    extras: Extras,
    /// Read and not worked on (`Graph::for_reading`).
    bare: bool,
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
    /// It holds those of the stretch from A to B (`cursor_statistics`).
    measures_cursors: bool,
    cursors: Option<&'a mut Cursors>,
    /// A click on the rows places one (`cursor_clicks`).
    clicks: bool,
    /// A drag on the rows sets both without Shift too (`drag_sets_cursors`).
    drags: bool,
    /// What stands beside their flags (`cursor_tools`).
    tools: Option<CursorTools>,
    /// The host's own menu pressed the scissors among them (`press_scissors`).
    cuts: bool,
    wheel: Wheel,
    /// The host's room, from the graph's top (`reaches`).
    reaches: f32,
    /// The rows' order, by channel.
    order: &'a [usize],
    /// How many of those are kept at the top (`Graph::kept`).
    kept: Option<usize>,
    /// The traces' value scales take their gestures and keys (`value_gestures`).
    values: bool,
    /// Each row has a handle on its lower edge that sets its height.
    /// The grips are drawn.
    grips: bool,
    /// A decoded item's span on the axis, which the window zooms to this frame.
    framing: Option<Range<i64>>,
    notes: Notes,
    /// What the lane of notes says where it takes nothing.
    empty_notes: Option<&'a str>,
    /// The note a reader is writing (`writing`).
    written: Option<&'a WrittenNote>,
    /// Every note's bounds ruled across the rows, not only the focused and the hovered note's.
    note_rules: bool,
    /// The overlays drawn; None for the recording's.
    overlays: Option<&'a [Overlay]>,
    /// The moves and kept spans the rows draw at (`shaping`).
    shape: Option<&'a mut ShapeState>,
    /// What a host takes of a recording that isn't saved, by the rows (`taking`).
    taking: Option<Taking<'a>>,
    /// The names the rows show channels under, by channel (`names`).
    names: &'a [(usize, &'a str)],
    /// The persistence view drawn in place of the rows, by its table's id (`persistence`).
    persistence: Option<&'a str>,
    /// The persistence views the reader sets up, one of which may show (`lays`).
    #[cfg(feature = "decode")]
    lays: Option<&'a mut crate::Lays>,
    /// The channels with a row of how long each pulse lasts (`lengths`).
    #[cfg(feature = "decode")]
    lengths: Option<&'a mut crate::Lengths>,
    /// The form of a digital channel being made from one of the traces (`two_levels`).
    #[cfg(feature = "decode")]
    two_levels: Option<&'a mut crate::TwoLevels>,
    /// A decode feeds the view's fold (`DecodedGraph`).
    fed: bool,
    /// The names' column (`names_column`).
    column: Option<Column<'a>>,
    /// Its names are buttons, and the channel whose sheet shows (`name_buttons`).
    name_buttons: Option<Option<usize>>,
    /// The reader has analog channels share a row (`shares`).
    shares: bool,
    /// The whole recording small over the rows (`overview`).
    overview: Option<Overview<'a>>,
}

/// The analog and derived rows.
enum Traces<'a> {
    /// One channel's (`Graph::new`): its scale is the view state's, and its host names it.
    One(usize),
    /// Each with its own scale and its name beside it.
    Each(&'a mut [TraceState]),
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
            traces: Traces::One(trace),
            flags: &[],
            lanes: &[],
            include_zero: false,
            extras: Extras::default(),
            bare: false,
            height: None,
            lanes_fill: None,
            reaches: 0.0,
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
            measures_cursors: false,
            cursors: None,
            clicks: true,
            drags: false,
            tools: None,
            cuts: false,
            wheel: Wheel::Zooms,
            order: &[],
            kept: None,
            values: true,
            grips: true,
            framing: None,
            notes: Notes::Annotated,
            empty_notes: None,
            written: None,
            note_rules: false,
            overlays: None,
            shape: None,
            taking: None,
            names: &[],
            persistence: None,
            #[cfg(feature = "decode")]
            lays: None,
            #[cfg(feature = "decode")]
            lengths: None,
            #[cfg(feature = "decode")]
            two_levels: None,
            fed: false,
            column: None,
            name_buttons: None,
            shares: false,
            overview: None,
        }
    }

    /// Digital channels alone, in the lanes `lanes` gives, with no trace: the graph is its lanes,
    /// the lane of notes over them where it shows (`notes`), and the time axis, and its height is
    /// what those take unless `height` gives one. A flag, with no samples to draw, does nothing,
    /// and there is no value scale.
    pub fn lanes_only(viewer: &'a Viewer, state: &'a mut ViewState, palette: &'a Palette) -> Self {
        Self::traces(viewer, state, palette, &mut [])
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
            traces: Traces::Each(traces),
            ..Self::new(viewer, state, palette, 0)
        }
    }

    /// Place A/B cursors on clicks on the plot's rows, not the time axis, snapping to a nearby
    /// transition on the clicked digital lane, and by Enter at the window's middle, Shift and Enter
    /// placing B. Each shows as a line down the rows under a flag in a strip across the graph's
    /// top, there whether or not one is placed, and the rows and the time axis are washed between
    /// the two. A drag along that axis, or with Shift on the plot, sets A where it began and B
    /// where it goes, and one on a cursor's line or its flag moves that one, snapping the same
    /// way; Escape puts back what was there. "." and "," take A to the next edge and the one
    /// before, and ">" and "<" take B, along the digital channel a cursor was last placed or
    /// dragged on; the window pans where the edge is outside it. Escape clears the marks when the
    /// graph has focus. A cursor change marks the response as changed.
    pub fn cursors(mut self, cursors: &'a mut Cursors) -> Self {
        self.cursors = Some(cursors);
        self
    }

    fn trace_channels(&self) -> impl Iterator<Item = usize> + '_ {
        let (one, each) = match &self.traces {
            Traces::One(channel) => (Some(*channel), &[][..]),
            Traces::Each(traces) => (None, &**traces),
        };
        one.into_iter().chain(each.iter().map(|t| t.channel))
    }

    /// The rows of the traces show their channels' names.
    fn names_traces(&self) -> bool {
        matches!(self.traces, Traces::Each(_))
    }

    fn scale(&mut self, row: usize) -> &mut Y {
        match &mut self.traces {
            Traces::One(_) => &mut self.state.y,
            Traces::Each(traces) => &mut traces[row].y,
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
    pub(crate) fn cited(mut self, markers: &'a [notes::CitedMarker]) -> Self {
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

    /// How it moves and trims the channels, where it does.
    #[cfg(feature = "decode")]
    pub(crate) fn shaped(&self) -> Option<Vec<escapement_tickwave_view::shape::ChannelShape>> {
        self.shape.as_deref().map(ShapeState::shaped)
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

    /// Enter on the plot selects the decoded item under cursor A, or under the window's middle
    /// with no cursors: the graph places A where none is, and `Shown` says where it read. While the
    /// note of `writing`, which comes first, has no place, Enter gives it one and selects nothing.
    #[cfg(feature = "decode")]
    pub(crate) fn items_on_enter(mut self) -> Self {
        self.items_on_enter = !self.nowhere();
        self
    }

    /// Whether the note of `writing` has no place yet: every click on the plot gives it one.
    fn nowhere(&self) -> bool {
        self.written.is_some_and(|w| w.annotation.is_none())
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
    /// apart from the stretch between the cursors.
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

    /// Whether each answer holds the statistics of the window drawn, before those of the cursors'
    /// stretch (`cursor_statistics`); on by default. Turn it off where no panel shows them: a float
    /// channel's take every sample of the window, so the whole capture is read as it opens.
    pub fn window_statistics(mut self, on: bool) -> Self {
        self.measures_window = on;
        self
    }

    /// Whether each answer holds the statistics of the stretch from A to B (`Cursors::stretch`),
    /// after the window's (`Viewer::answer`); off by default, as each is a read of all of it.
    pub fn cursor_statistics(mut self, on: bool) -> Self {
        self.measures_cursors = on;
        self
    }

    /// Whether a click on the rows places a cursor (`cursors`); on by default. Off, it leaves A and
    /// B alone, so that a stretch typed or taken from elsewhere isn't lost to a stray click: a drag
    /// along the time axis or with Shift, the flags and the keys still place them.
    pub fn cursor_clicks(mut self, on: bool) -> Self {
        self.clicks = on;
        self
    }

    /// Whether any drag on the rows sets A and B (`cursors`), as one with Shift does, and pans
    /// nothing; off by default. A drag on a cursor or its flag still moves that one. For a host
    /// with a button that switches between the two.
    pub fn drag_sets_cursors(mut self, on: bool) -> Self {
        self.drags = on;
        self
    }

    /// What the plain wheel turned up or down does over the plot: it zooms time unless this says
    /// otherwise.
    pub fn wheel(mut self, does: Wheel) -> Self {
        self.wheel = does;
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

    /// The room the host has for the graph, in points from its top. What the rows and a decode's
    /// tracks leave of it works as the plot does: the wheel zooms, a drag moves along time or sets
    /// the cursors, and a click places one (`cursor_clicks`). Without it, the default, the plot
    /// ends with them.
    pub fn reaches(mut self, height: f32) -> Self {
        self.reaches = height;
        self
    }

    /// Whether what can be dragged in the names column is drawn there: each row's handle, a grip of
    /// `shaping`, a decoder's place among its siblings; and the buttons beside `overview`'s strip. On by
    /// default; a host taking a picture of the graph turns it off for that frame, and each still takes
    /// the pointer. The rows of `taking` then have their names in place of the host's fields, and those
    /// not taken go, the rest as tall as they were; one of `lays` says in words what it is of.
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

    /// Shows the note a reader is writing, in the first sub-lane of the lane of notes, which it
    /// has to itself, or nothing of it before it has a place. Meanwhile a click on another note only
    /// reports it (`Shown::clicked_note`), and Escape on the plot takes no cursor away: it says that
    /// the reader is done with the note (`Shown::escaped`). Until it has a place, a click anywhere on
    /// the plot and Enter place a cursor, and neither goes to a note or a decoded item.
    pub fn writing(mut self, note: Option<&'a WrittenNote>) -> Self {
        self.written = note;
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

    /// Shapes the rows, as the web view's `shaping` attribute does: each row draws at its channel's
    /// move in `shape`, and the parts of a channel's data outside the span `shape` keeps of it fade
    /// under the surface. A grip at the left of each row's name moves its channel: a drag sideways
    /// moves it in time, an edge of it landing on another row's edge shown within 6 points unless
    /// Alt is held, and up or down over another row moves its row there. A bar at each end of the
    /// kept span trims it: a drag moves that end, landing on the channel's own edge shown within 6
    /// points. With a grip's focus, ← → move the channel about a point's worth, ten with Shift, and
    /// ↑ ↓ its row; with a bar's, ← → move its end, and Home a start bar and End an end bar to the
    /// data's own; beside the one dragged or with the focus stands what its channel keeps. Escape,
    /// there or on the plot, takes back the trim just made (`Shown::last_trim`). A derived
    /// channel's row, an overlaid row and the row of a channel this version can't read have
    /// neither. The graph changes `shape` itself and says what it changed (`Shown::shape_change`).
    /// The rows stay in the host's `order`: a row moves among them once the host puts it where
    /// `ShapeChange::Reordered` says, and its grip stays under the pointer meanwhile.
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
    /// held moved by its channel's move since, a note or a paint with its channels where they all
    /// move alike, and the probe reads none of those rows, nor anything while a grip or a bar drags.
    pub fn shaping(mut self, shape: &'a mut ShapeState) -> Self {
        self.shape = Some(shape);
        self
    }

    /// Shows each listed channel under the name given, in the names column, the probe's reading,
    /// AccessKit's labels and, with `decoded`, the decoder dialog's channel choosers, as the web
    /// view shows a name as it is typed. What names a channel to the recording keeps its own name:
    /// the lane of notes takes the annotations on it, a row draws the paints on it, and a decoder
    /// reads it. A channel that isn't listed shows without the scopes that all of the recording's
    /// channels share (`Viewer::names`).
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

    /// Draws the one of `lays` that shows in place of the rows, for the reader to set up: over it
    /// the whole recording small, where the part the view looks at is chosen, and in words what each
    /// occurrence laid over the others is, and what it is of. It wants `overview`, and takes the
    /// host's `cursors` as leave for its own, a pair for each view. The rest of the host's state
    /// stays as it was, for when none shows. `persistence` goes before it.
    #[cfg(feature = "decode")]
    pub fn lays(mut self, lays: &'a mut crate::Lays) -> Self {
        self.lays = Some(lays);
        self
    }

    /// The persistence view's fold is fed by the decode the graph's tracks show: a table that
    /// needs the decode folds rather than refusing.
    #[cfg(feature = "decode")]
    pub(crate) fn fed(mut self) -> Self {
        self.fed = true;
        self
    }

    /// Has the reader's persistence views, where it was given them, take in what each decoder has
    /// found.
    #[cfg(feature = "decode")]
    pub(crate) fn lays_decoded(
        &mut self,
        decoders: impl FnOnce() -> Option<Vec<escapement_tickwave_present::persistence::Decoder>>,
    ) {
        if let Some(lays) = &mut self.lays {
            lays.decoded(decoders().unwrap_or_default());
        }
    }

    /// The persistence views it was given, for what draws after it; `with_lays` gives them back.
    #[cfg(feature = "decode")]
    pub(crate) fn take_lays(&mut self) -> Option<&'a mut crate::Lays> {
        self.lays.take()
    }

    #[cfg(feature = "decode")]
    pub(crate) fn with_lays<'b>(self, lays: Option<&'b mut crate::Lays>) -> Graph<'b>
    where
        'a: 'b,
    {
        Graph { lays, ..self }
    }

    /// Whether the graph shows a persistence view.
    #[cfg(feature = "decode")]
    pub(crate) fn persisting(&self) -> bool {
        self.persistence.is_some() || self.lays.as_ref().is_some_and(|l| l.shown().is_some())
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
        #[cfg(feature = "decode")]
        if let Some(lays) = self.lays.as_ref().filter(|l| l.shown().is_some()) {
            return least.max(self.lays_least(ctx, lays, &facts));
        }
        match self.persistence {
            Some(id) => least.max(self.table_least(ctx, id, &facts)),
            None => least,
        }
    }

    fn plan_now(&self, ctx: &egui::Context, facts: &Facts) -> Plan {
        let lines = self.palette.line_heights(ctx);
        self.plan(lines, facts, self.notes_now(facts), &[])
    }

    /// A key the host presses for the reader this frame, taken as the focused plot takes it,
    /// with no modifier: Home, the arrows, + −, Enter. For a menu item that does what its key
    /// does; any other key does nothing. While a persistence view shows (`persistence`), Escape
    /// too, which clears the view's own cursors; and after a trim (`Shown::last_trim`), which it
    /// takes back.
    pub fn press(mut self, key: Option<Key>) -> Self {
        self.press = key;
        self
    }
}

/// What a frame's gestures and keys read and none of them changes: the rows laid out, the
/// recording's facts, the answer held and its extent, the plot's response and the drag's over it
/// and the room under it, the Live toggle or what stands at the strip's end in its place while the
/// recording is being written, and that room's response.
#[derive(Clone, Copy)]
struct Frame<'f> {
    layout: &'f Layout,
    facts: &'f Facts,
    held: Option<&'f Held>,
    extent: Option<&'f Range<i64>>,
    response: &'f Response,
    drag: &'f Response,
    toggle: Option<Rect>,
    under: Option<&'f Response>,
}

/// How a graph's rows are sized, in their order, and the room the lanes grow into, if they do.
struct Heights {
    sized: Vec<Sized>,
    grows: Option<f32>,
}

/// Where a frame's rows lie, as `Layout` has them.
struct RowRects {
    traces: Vec<Rect>,
    lanes: Vec<Rect>,
    held: Vec<Rect>,
    under: Vec<Rect>,
    made: Rect,
    heads: Vec<Head>,
}

impl RowRects {
    fn row(&self, r: Row) -> Rect {
        match r {
            Row::Trace(i) => self.traces[i],
            Row::Lane(k) => self.lanes[k],
            Row::Held(k) => self.held[k],
            Row::Under(k) => self.under[k],
            Row::Made(_) => self.made,
        }
    }
}

/// The rows a graph lays out: in order, the overlaid ones, how each is sized, the head bands as
/// each headed row's place and its group, the heights of the recording small over them, of the strip
/// the cursors' flags lie in and of the lane of notes, the key's height, what isn't the rows', the
/// least height the graph takes, and the height it takes where none is given.
struct Plan {
    order: Vec<Row>,
    overlaid: Vec<Overlaid>,
    heights: Heights,
    heads: Vec<(usize, usize)>,
    over: f32,
    strip: f32,
    band: f32,
    key: f32,
    least: f32,
    natural: f32,
}

/// Holds the shape's moves back from the viewer of the graph `id` names, as a grip's drag does,
/// until it is called with `on` false.
#[cfg(test)]
pub(crate) fn hold_moves(ctx: &egui::Context, id: egui::Id, on: bool) {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Memory>(id).holding = on);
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
    /// Group `group`'s alignment in the host's `ShapeState`, or where it is held, how it's stretched.
    Aligned { group: usize },
    /// What every channel keeps: the stretch from A to B, or what it kept before that
    /// (`Graph::cursor_tools`), or by an end of all that is kept (`Graph::taking`).
    TrimmedAll,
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
    /// The window it goes to: another than `window` while it eases there.
    pub target: Range<i64>,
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
    /// of notes that shows none in the window. One of `Graph::lays` ends with its rows.
    pub picture: Rect,
    /// What the capture is drawn on: the lane of notes, the rows and the time axis, right of the
    /// names and under the cursors' strip, as far as the host shows them.
    pub ground: Rect,
    /// Where a host can draw beside the strip, with `Graph::overview`.
    pub corner: Option<Corner>,
    /// Where a host stands what it has at the rows, with `Graph::taking`.
    pub rooms: Option<Rooms>,
    /// The columns the lanes were drawn in, from the answer held; none before one has come. A
    /// track bins its density in them, so a bin lies under the column it counts.
    pub grid: Option<Grid>,
    /// What the probe read under the pointer in that frame; None where it read nothing, while a
    /// drag held the graph, and with the probe off.
    pub reading: Option<Reading>,
    /// The span between two distinct cursors once both placements are resolved. While the reader
    /// drags one, it stays as the drag found it.
    pub cursor_span: Option<Range<i64>>,
    /// Where each trace row's value scale lay as far as it showed, in the traces' order, an
    /// overlaid row's in its first trace's place: the wheel over one zooms its values, so a host
    /// that scrolls with the wheel over the names column leaves these out. None with
    /// `value_gestures` off, when the wheel over a scale is the host's.
    pub scales: Vec<Rect>,
    /// The rows from the top, each with its channel: none for one of a decode's, and for an overlaid
    /// row its first trace's. A host that shows less than all of the graph can say how many it
    /// leaves out, and bring one into sight.
    pub rows: Vec<(Option<usize>, RowAt)>,
    /// Where the rows that scroll come into sight, in the points of `rows`: under what stays in sight
    /// over them, the rows kept at the top among it.
    pub rows_from: f32,
    /// The row of the digital channel being made (`Graph::two_levels`), while that shows.
    pub made: Option<RowAt>,
    /// The persistence view drawn in place of the rows, where one was.
    pub persistence: Option<Folded>,
    /// The note clicked in the lane of notes in that frame, which the graph shows.
    pub clicked_note: Option<ClickedNote>,
    /// Escape was pressed on the plot while a note is written (`Graph::writing`), or the cursors'
    /// cross.
    pub escaped: bool,
    /// What the reader pressed beside the cursors' flags in that frame, or its key, for the host to
    /// do (`Graph::cursor_tools`).
    pub tool: Option<CursorTool>,
    /// The note clicked with the secondary button in that frame, for a menu of the host's.
    pub menu_note: Option<ClickedNote>,
    /// The channels of the row clicked with the secondary button in that frame, on its name, its
    /// scale or its plot, for a menu of the host's: one, or an overlaid row's in its order.
    pub menu_row: Option<Vec<usize>>,
    /// The rows a grip or its keys moved in that frame, with `Graph::names_column`.
    pub rows_moved: Option<RowsMoved>,
    /// What the reader asked in that frame of the analog channels that share a row, with
    /// `Graph::shares`, by a grip or by a × at a name. Where rows moved in it too, they went back to
    /// where their drag began.
    pub share: Option<Share>,
    /// Where the reader asked to go in that frame, with `Graph::overview`: the host moves the window
    /// there.
    pub goes: Option<Goes>,
    /// What a grip, a bar or a key changed in that frame, with `Graph::shaping`: a frame that
    /// both moves a row's channel and its row says it reordered it.
    pub shape_change: Option<ShapeChange>,
    /// The trim Escape takes back, on the plot or pressed by the host (`Graph::press`): the last a
    /// bar made (`ShapeChange::Trimmed`), or that of every channel to the stretch from A to B or by an
    /// end of all that is kept (`ShapeChange::TrimmedAll`), until a channel moves or a cursor does.
    pub last_trim: Option<ShapeChange>,
    /// Each channel's row, as `rows` has them, in their order: a trace of an overlaid row has that
    /// one, and a wire folded away under a decoder the decoder's first.
    pub(crate) channels: Vec<(usize, RowAt)>,
    /// Cursors A and B as drawn.
    pub(crate) marks: [Option<i64>; 2],
    /// Where they are once their edge searches are done (`Cursors::resolved_ticks`), the channels
    /// they are on, and whether the reader drags one.
    #[cfg_attr(
        not(feature = "decode"),
        expect(dead_code, reason = "a shelf reads them")
    )]
    pub(crate) cursors: ([Option<i64>; 2], [Option<usize>; 2], bool),
    pub(crate) column: InColumn,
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

/// Where a row lies down the graph, in points, and whether it is kept in sight at the top while the
/// others scroll (`Graph::kept`).
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct RowAt {
    pub at: egui::Rangef,
    pub kept: bool,
}

impl RowAt {
    pub(crate) fn of(layout: &Layout, r: Row) -> Self {
        Self {
            at: layout.row(r).y_range(),
            kept: layout.keeps(r),
        }
    }
}

impl Shown {
    /// The row that shows `channel`: its own, the one it shares, or the first of the decoder it is
    /// folded away under.
    pub fn row_of(&self, channel: usize) -> Option<RowAt> {
        let row = self.channels.iter().find(|(c, _)| *c == channel);
        row.map(|(_, at)| *at)
    }

    /// Where the rows that move with `channel`'s stand among the others, for a host's own ways to move
    /// them (`Place::ways`). None in a graph without `Graph::names_column`.
    pub fn place_of(&self, channel: usize) -> Option<&Place> {
        let mut places = self.column.places.iter();
        places.find(|place| place.channels.contains(&channel))
    }

    /// The channel whose name was pressed in that frame, an overlaid row's first, and the name's
    /// button, with `Graph::name_buttons`.
    pub fn name_pressed(&self) -> Option<(usize, &Response)> {
        self.column.pressed.as_ref().map(|(c, by)| (*c, by))
    }

    /// The channel whose row shows at `y`.
    #[cfg(feature = "decode")]
    pub(crate) fn channel_at(&self, y: f32) -> Option<usize> {
        let shows = |row: &RowAt| row.kept || y >= self.rows_from;
        let mut rows = self.channels.iter();
        let row = rows.find(|(_, row)| row.at.contains(y) && shows(row));
        row.map(|(channel, _)| *channel)
    }

    /// Forgets what a gesture did in the frame it was of.
    fn settle(&mut self) {
        self.reading = None;
        self.clicked_note = None;
        self.escaped = false;
        self.tool = None;
        self.menu_note = None;
        self.menu_row = None;
        self.rows_moved = None;
        self.share = None;
        self.goes = None;
        self.shape_change = None;
        self.last_trim = None;
        self.column.pressed = None;
        #[cfg(feature = "decode")]
        {
            self.entered = None;
        }
    }

    /// What a graph would have drawn over `window` across `plot`, for a host that draws a track
    /// without a graph above it, a bench for one.
    pub fn new(window: Range<i64>, plot: Range<f32>) -> Self {
        Self {
            target: window.clone(),
            window,
            plot,
            y: (0.0, 1.0),
            traces: Vec::new(),
            picture: Rect::NOTHING,
            ground: Rect::NOTHING,
            corner: None,
            rooms: None,
            grid: None,
            reading: None,
            cursor_span: None,
            scales: Vec::new(),
            rows: Vec::new(),
            rows_from: 0.0,
            made: None,
            clicked_note: None,
            escaped: false,
            tool: None,
            menu_note: None,
            menu_row: None,
            rows_moved: None,
            share: None,
            goes: None,
            shape_change: None,
            last_trim: None,
            channels: Vec::new(),
            marks: [None, None],
            cursors: ([None; 2], [None; 2], false),
            column: InColumn::default(),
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
                held: Vec::new(),
                under: Vec::new(),
                made: Rect::NOTHING,
                order: Vec::new(),
                overview: None,
                strip: None,
                axis: Rect::NOTHING,
                room: None,
                label_row: 0.0,
                figure_row: 0.0,
                notes: None,
                key: None,
                overlaid: Vec::new(),
                heads: Vec::new(),
                column: None,
                keys: Vec::new(),
                stays: None,
            },
            #[cfg(test)]
            placed: None,
            #[cfg(test)]
            laid: Vec::new(),
        }
    }
}

/// A persistence view's frame (`Graph::persistence`): the table shown, where its fold stands an
/// anchor at a time, the view's own window and cursors, and what it read under the pointer. The
/// window and the cursors count the recording's ticks from the anchor: zero is each occurrence, not
/// a time on the recording's timeline. A host builds none.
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
    /// Moves the cursor its press took hold of (`Cursors::take`), or sets both (`take_both`).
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

/// Whether a drag along an axis has set a stretch in a graph of this context, which ends
/// `AXIS_SETS`, as the web view's `axisDragged` does on its page.
fn axis_dragged(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(axis_dragged_id()))
        .unwrap_or(false)
}

/// The id of the value scale of a trace on `channel`, in the graph whose id is `graph`.
fn scale_id(graph: egui::Id, channel: usize) -> egui::Id {
    graph.with(("value axis", channel))
}

fn axis_dragged_id() -> egui::Id {
    egui::Id::unique("tickwave axis dragged")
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
    /// asked for `Wheel::ZoomsAfterPress`.
    armed: bool,
    /// A pan's part of a tick not yet moved.
    pan: f64,
    /// What the primary drag under way does, decided where it started.
    drag: Option<Drag>,
    /// The pointer was on the time axis last frame, the Live toggle on it included.
    on_axis: bool,
    shown: Option<Shown>,
    /// The pulse under the pointer, waiting on the rest or on its measurement.
    rest: Option<Rest>,
    /// The last pulse measured: it reads at once anywhere within it.
    measured: Option<Measured>,
    /// The viewer `rest`'s ask and `measured` came from: a host may hand the graph's id another.
    viewer: u64,
    /// How many lines the lane of notes has, as `Notes::Annotated` decided it at the first layout of
    /// this viewer, by its id; and as a graph that is read has counted them (`Graph::for_reading`).
    notes: Option<(u64, usize)>,
    lines: Option<reading::Lines>,
    /// A grip or a bar of `Graph::shaping` drags: the moves go to the viewer once it lets go.
    holding: bool,
    /// The grip's or the bar's drag under way.
    shape_drag: Option<shaping::ShapeDrag>,
    /// The trim a bar made last, which Escape takes back, until a channel moves or a mark changes.
    last_trim: Option<shaping::LastTrim>,
    /// The ends of all that is kept, at the strip's (`Graph::taking`).
    ends: ends::Ends,
    /// The last frame showed a persistence table: a frame without one drops its fold.
    folding: bool,
    /// What `names_column` keeps, and `overview`.
    column: self::column::Kept,
    overview: self::overview::Kept,
    /// The time being typed at a cursor's flag.
    typing: Option<flags::Typing>,
    /// `Graph::nowhere` as last drawn, and the click that `click` took meanwhile.
    nowhere: bool,
    clicked: Option<Pos2>,
    /// Whether the last click gave the note being written its place.
    placed: bool,
}

impl Memory {
    /// Whether a click in this frame goes on a double click whose first gave the note being written
    /// its place: it does nothing.
    fn spent(&self, ctx: &egui::Context) -> bool {
        // egui may count a double click's second as a third, after a click elsewhere just before.
        let again = |p: &egui::PointerState| {
            p.button_double_clicked(PointerButton::Primary)
                || p.button_triple_clicked(PointerButton::Primary)
        };
        self.placed && ctx.input(|i| again(&i.pointer))
    }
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

/// A trace row's value scale in a frame: where the row is, the range it shows, whether the reader
/// or the host fixed that range, how far it may move and zoom, and the channel's whole range.
#[derive(Clone, Copy)]
struct Scale {
    rect: Rect,
    now: ValueRange,
    fixed: bool,
    limits: ScaleLimits,
    whole: Option<ValueRange>,
}

fn nows(scales: &[(usize, Scale)]) -> Vec<ValueRange> {
    scales.iter().map(|(_, s)| s.now).collect()
}

fn limits(scales: &[(usize, Scale)]) -> Vec<ScaleLimits> {
    scales.iter().map(|(_, s)| s.limits).collect()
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
                .is_some_and(|w| self.now.hi - self.now.lo < (w.hi - w.lo) * (1.0 - 1e-9))
    }
}

/// What a scale is called, `named` with its range, and which `keys` move it, where any do.
pub(crate) fn scale_said(named: &str, keys: &str) -> String {
    let scale = tr!("Scale of {scale}.", scale = named);
    match keys.is_empty() {
        true => scale,
        false => format!("{scale} {keys}"),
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

/// The factor the wheel turned by `y` zooms by, the wheel's turn taken.
fn wheel_factor(ui: &Ui, y: f32) -> f32 {
    ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
    let speed = ui.ctx().options(|o| o.input_options.scroll_zoom_speed);
    (y * speed).exp()
}

/// Runs `add` with what it draws and the pointer it takes clipped to `rect`.
pub(crate) fn clipped<R>(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui) -> R) -> R {
    let before = ui.clip_rect();
    ui.set_clip_rect(rect);
    let r = add(ui);
    ui.set_clip_rect(before);
    r
}

/// What trace row `row`'s scale labels over its range: at its whole range `whole`, that range's
/// ends to the place it was rounded to, as the web view marks it; else its marks (`range_marks`)
/// by its channel's resolution, a shared overlaid row's by the finest of its traces', and under an
/// overlaid row's own scale, but with `Graph::names_column`, the range's ends at `edge_place`.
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
        Some(o) if !o.shared && layout.column.is_none() => {
            edge_place(r, resolution(facts, t.channel)).map(|place| Marks {
                top: r.hi,
                bottom: r.lo,
                place,
            })
        }
        Some(o) if o.shared => {
            let own: Vec<Option<f64>> = (o.traces.iter())
                .map(|&(k, _)| resolution(facts, traces[k].channel))
                .collect();
            let finest = overlay::resolutions(OverlayScale::Shared, &own)
                .first()
                .copied();
            range_marks(r, finest.flatten())
        }
        _ => range_marks(r, resolution(facts, t.channel)),
    }
}

impl<'a> Graph<'a> {
    /// How wide the names column is over the rows `plan` lays out: as wide as the widest value label
    /// a unit can take, so the plot stays where it is as the labels change; with no trace, as wide as
    /// the lanes' names. With `names_column`, as wide for every recording.
    fn gutter_width(&self, ui: &Ui, facts: &Facts, plan: &Plan) -> f32 {
        if self.column.is_some() {
            return names::width(ui.available_width(), self.gutter);
        }
        let p = self.palette;
        let measure =
            |text: &str, font: &egui::FontId| draw::text_width(ui.painter(), p, text, font);
        let marks = |c: usize| measure(&widest_mark(facts.unit(c)), &p.figures);
        let mut gutter = self.trace_channels().map(marks).fold(0.0, f32::max);
        let name = |c: usize| shown_name(self.names, facts, c);
        for c in self.trace_channels() {
            if self.names_traces() && c < facts.channels.len() {
                gutter = gutter.max(measure(name(c), &p.labels));
            }
        }
        for &c in self.lanes.iter().filter(|&&c| c < facts.channels.len()) {
            gutter = gutter.max(measure(name(c), &p.labels));
        }
        #[cfg(feature = "decode")]
        if self.lanes.iter().any(|&c| self.has_lengths(c)) {
            gutter = gutter.max(measure(lengths::WIDEST, &p.figures));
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
            let key = (o.traces.iter())
                .map(|&(i, place)| swatch(place) + KEY_GAP + measure(name(i), &p.labels));
            let left = key.fold(measure(&label, &p.labels), f32::max);
            let right = match o.shared {
                true => marks(traces[o.traces[0].0]),
                false => (o.traces.iter())
                    .map(|&(i, place)| marks(traces[i]) + KEY_GAP + swatch(place))
                    .fold(0.0, f32::max),
            };
            gutter = gutter.max(left + MARKS_GAP + right);
        }
        // With `shaping`, room for the grips at the left.
        let grip = self.shape.as_ref().map_or(0.0, |_| shaping::GRIP);
        ((gutter + 12.0).ceil().max(40.0) + grip).max(self.gutter)
    }

    /// The frame's rows laid out, and how they were sized, which the handles change.
    fn layout(
        &self,
        ui: &mut Ui,
        facts: &Facts,
        notes: usize,
        painted: &[usize],
    ) -> (Layout, Heights) {
        let _span = tracing::debug_span!("layout").entered();
        let (label_row, figure_row) = self.palette.line_heights(ui.ctx());
        let keys = self.keys(ui, facts, painted);
        let mut plan = self.plan((label_row, figure_row), facts, notes, &keys);
        let gutter = self.gutter_width(ui, facts, &plan);
        // With `shaping`, room for the bars past the plot's end.
        let bar = self.bars_room();
        let height = self.height_of(ui, &plan);
        let width = ui.available_width().max(gutter + 40.0);
        let (mut rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let banded = self.band() * plan.heads.len() as f32;
        let down = self.down(rect, ui.clip_rect(), &plan, banded);
        let mut plot = Rect::from_x_y_ranges(rect.left() + gutter..=rect.right() - bar, down.plot);
        let wide = plot.x_range();
        let across = |top: f32, height: f32| Rect::from_x_y_ranges(wide, top..=top + height);
        let room = self.fixed().then_some(down.room);
        let mut heights = rows::heights(&plan.heights.sized, room);
        // A fixed height that no trace takes up is left over the rows, or with `names_column`, under
        // which the time axis lies, under them.
        let over = room
            .filter(|_| self.column.is_none())
            .map_or(0.0, |r| (r - heights.iter().sum::<f32>()).max(0.0));
        let lay = |from, plan: &Plan, heights: &[f32]| {
            self.rows_from(from, (plan, heights), rect.left(), across)
        };
        let rows = lay(down.from + over, &plan, &heights);
        let taken = (&mut plan, &mut heights[..]);
        let (rows, foot) = self.only_taken(taken, rows, plot.y_range(), lay);
        if let Some(foot) = foot {
            (rect.max.y, plot.max.y) = (foot, plot.max.y.min(foot));
        }
        let mut layout = Layout {
            gutter: Rect::from_min_max(pos2(rect.left(), plot.top()), plot.left_bottom()),
            overview: (plan.over > 0.0)
                .then(|| across(down.strip - overview::STRIP, overview::STRIP)),
            strip: (plan.strip > 0.0)
                .then(|| across(down.strip, plan.strip).with_min_x(rect.left()))
                .map(|lane| lane.with_max_x(rect.right())),
            room,
            axis: across(down.axis, AXIS_HEIGHT),
            key: (plan.key > 0.0).then(|| {
                Rect::from_min_max(
                    pos2(plot.left(), rect.bottom() - plan.key),
                    rect.right_bottom(),
                )
            }),
            rect,
            plot,
            traces: rows.traces,
            lanes: rows.lanes,
            held: rows.held,
            under: rows.under,
            made: rows.made,
            order: plan.order,
            overlaid: plan.overlaid,
            heads: rows.heads,
            label_row,
            figure_row,
            notes: (plan.band > 0.0).then(|| across(down.notes + over, plan.band)),
            column: None,
            keys,
            stays: None,
        };
        layout.column = self.columned(&layout, facts);
        self.stay(&mut layout, down.from, ui.clip_rect().height());
        (layout, plan.heights)
    }

    /// The rows `plan` has, as tall as `heights`, one under the other from `top`, each over the plot as
    /// `across` lays it. A group's head begins at `left`.
    fn rows_from(
        &self,
        mut top: f32,
        (plan, heights): (&Plan, &[f32]),
        left: f32,
        across: impl Fn(f32, f32) -> Rect,
    ) -> RowRects {
        let mut rows = RowRects {
            traces: vec![Rect::NOTHING; self.trace_channels().count()],
            lanes: vec![Rect::NOTHING; self.lanes.len()],
            held: Vec::new(),
            under: vec![Rect::NOTHING; self.lanes.len()],
            made: Rect::NOTHING,
            heads: Vec::new(),
        };
        let band = self.band();
        let mut heads = plan.heads.iter().peekable();
        let mut head = |rows: &mut RowRects, top: &mut f32, row: usize| {
            while let Some(&(place, group)) = heads.next_if(|h| h.0 <= row) {
                let rect = across(*top, band).with_min_x(left);
                rows.heads.push(Head { group, place, rect });
                *top += band;
            }
        };
        for (place, (&r, &h)) in plan.order.iter().zip(heights).enumerate() {
            head(&mut rows, &mut top, place);
            let row = across(top, h);
            match r {
                Row::Trace(i) => match plan.overlaid.iter().find(|o| o.traces[0].0 == i) {
                    Some(o) => o.traces.iter().for_each(|&(t, _)| rows.traces[t] = row),
                    None => rows.traces[i] = row,
                },
                Row::Lane(k) => rows.lanes[k] = row,
                Row::Held(_) => rows.held.push(row),
                Row::Under(k) => rows.under[k] = row,
                Row::Made(_) => rows.made = row,
            }
            top += h;
        }
        head(&mut rows, &mut top, plan.order.len());
        rows
    }

    /// The height a graph of the rows `plan` takes in `ui`.
    fn height_of(&self, ui: &Ui, plan: &Plan) -> f32 {
        match self.fixed() {
            true => self.height.unwrap_or_else(|| ui.available_height()),
            false => plan.natural,
        }
        .max(plan.least)
    }

    /// Whether the graph's height is fixed: given, or the space left that its traces take up.
    fn fixed(&self) -> bool {
        self.height.is_some() || (self.trace_channels().next().is_some() && !self.bare)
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
        let order = match self.listing() {
            Some(listing) => listing.order(traces, self.lanes),
            None => rows::ordered(traces, self.lanes, self.order),
        };
        #[cfg(feature = "decode")]
        let order = self.with_lengths(order);
        let overlays = self.overlays_in(facts);
        if overlays.is_empty() {
            #[cfg(feature = "decode")]
            let order = self.with_made(order, traces, &[]);
            return (order, Vec::new());
        }
        let shown: Vec<usize> = (order.iter())
            .filter_map(|&r| match r {
                Row::Trace(i) => Some(traces[i]),
                Row::Lane(_) | Row::Held(_) | Row::Under(_) | Row::Made(_) => None,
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
                        let traces: Vec<_> = (places.into_iter())
                            .filter_map(|place| {
                                let c = o.traces()[place].channel();
                                Some((traces.iter().position(|&t| t == c)?, place))
                            })
                            .collect();
                        let shared = o.scale() == OverlayScale::Shared;
                        Some(Overlaid {
                            overlay,
                            shared,
                            right: (!shared).then(|| self.at_right(o, &traces)).flatten(),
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
                Row::Lane(_) | Row::Held(_) | Row::Under(_) | Row::Made(_) => Some(r),
            })
            .collect();
        #[cfg(feature = "decode")]
        let order = self.with_made(order, traces, &overlaid);
        (order, overlaid)
    }

    /// Which of overlay `o`'s `traces` shown has its scale at the row's right
    /// (`ViewState::overlay_right`).
    fn at_right(&self, o: &Overlay, traces: &[(usize, usize)]) -> Option<usize> {
        self.column.as_ref()?;
        let chosen = self.state.overlay_right.get(&o.traces()[0].channel());
        let of =
            |&(_, place): &(usize, usize)| Some(o.traces()[place].channel()) == chosen.copied();
        Some(traces.iter().position(of).unwrap_or(1).max(1))
    }

    /// How many lines the lane of notes has, as `Notes` asks, `Annotated` by whether the recording
    /// has annotations now; 0 where it doesn't show.
    fn notes_now(&self, facts: &Facts) -> usize {
        let shows = match self.notes {
            Notes::Always => true,
            Notes::Never => false,
            Notes::Annotated => facts.markers || !self.decoded.cited.is_empty(),
        };
        if shows { self.most_lines() } else { 0 }
    }

    /// How many the lane of notes has this frame: `notes_now`, but for `Notes::Annotated` as
    /// the graph's first layout of its viewer decided it, which `memory` keeps.
    fn notes_laid_out(&self, facts: &Facts, held: Option<&Held>, memory: &mut Memory) -> usize {
        if self.notes != Notes::Annotated {
            return self.notes_now(facts);
        }
        if self.bare {
            return self.lines_read(facts, held, memory);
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
        match (&self.overview, &self.cursors) {
            (Some(_), _) if self.bare => 0.0,
            (Some(_), _) => overview::LANE,
            (None, Some(_)) => cursors::STRIP,
            (None, None) => 0.0,
        }
    }

    /// The height of the recording small over that strip, with the room above it.
    fn over(&self) -> f32 {
        (self.overview.as_ref().filter(|_| !self.bare))
            .map_or(0.0, |_| overview::OVER + overview::STRIP)
    }

    /// What the names of overlaid row `o` of `overlays` take, `label_row` and `figure_row` being a
    /// line's height: in a column a line each; without one the label and the key, a line a trace,
    /// beside the marks, two under a shared scale, two a trace each its own.
    fn needs(
        &self,
        (o, overlays): (&Overlaid, &[Overlay]),
        (label_row, figure_row): (f32, f32),
    ) -> f32 {
        let n = o.traces.len();
        if self.column.is_some() {
            let label = overlays[o.overlay].label().is_some();
            return crate::cells::names_need(n + usize::from(label), label_row);
        }
        let marks = if o.shared { 2 } else { 2 * n };
        let need = ((n + 1) as f32 * label_row).max(marks as f32 * figure_row);
        (need + 12.0).ceil()
    }

    /// The rows in order, each sized by the height the reader set for it, if any, and the least
    /// height the graph takes: each row's least, the cursors' strip, the lane of `notes` lines, the
    /// time axis and the key. `rows` is a label's row and a figure's, which
    /// an overlaid row's names column stacks; `keys` the channels whose rows have the key of
    /// who drives them, with how many lines it takes (`keys`).
    fn plan(
        &self,
        (label_row, figure_row): (f32, f32),
        facts: &Facts,
        notes: usize,
        keys: &[Keyed],
    ) -> Plan {
        let traces: Vec<usize> = self.trace_channels().collect();
        let (order, overlaid) = self.rows_of(&traces, facts);
        let overlays = self.overlays_in(facts);
        let key = match facts.roles.is_empty() || self.column.is_some() {
            true => 0.0,
            false => label_row + 2.0 * KEY_PAD,
        };
        let least = match (self.names_traces(), &self.column) {
            (true, Some(_)) => MIN_COLUMN_TRACE,
            (true, None) => MIN_NAMED_TRACE,
            (false, _) => MIN_TRACE,
        };
        let mut sized: Vec<Sized> = (order.iter())
            .map(|&r| {
                if let Row::Trace(i) = r
                    && let Some(o) = overlaid.iter().find(|o| o.traces[0].0 == i)
                {
                    let set = self.state.height(Kept::of(overlays, o));
                    let need = self.needs((o, overlays), (label_row, figure_row));
                    return Sized::needing(set, least, need);
                }
                let set = |c: usize| self.state.heights.get(&c).copied();
                match r {
                    Row::Trace(i) => Sized::needing(set(traces[i]), least, self.words(label_row)),
                    Row::Lane(k) => {
                        let c = self.lanes[k];
                        let row = Sized::new(false, set(c), least);
                        let lines = keys.iter().find(|k| k.channel == c).map(|k| k.lines as f32);
                        match (self.taking, lines) {
                            (None, None) => row,
                            (None, Some(n)) => row.keyed((1.0 + n) * label_row + 6.0),
                            (Some(_), n) => {
                                row.keyed(taking::TAKEN_LANE + n.unwrap_or(0.0) * label_row)
                            }
                        }
                    }
                    Row::Held(k) => {
                        let held = self.listing().and_then(|l| l.held(k));
                        Sized::held(held.map_or(0.0, |h| h.1))
                    }
                    Row::Made(_) => Sized::held(MADE),
                    Row::Under(k) => {
                        Sized::lengths(self.state.height(Kept::Lengths(self.lanes[k])))
                    }
                }
            })
            .collect();
        let band = notes_height(notes, label_row);
        let mut heads = self.headed(&order, &traces);
        self.with_empty(&mut heads, order.len());
        let (over, strip) = (self.over(), self.strip());
        let around = over + strip + band + self.band() * heads.len() as f32 + AXIS_HEIGHT + key;
        let least = around + rows::least(&sized, self.fixed());
        let grows = self.lanes_fill.map(|height| height - around);
        if let Some(room) = grows {
            rows::grow(&mut sized, room);
        }
        let natural = around + rows::least(&sized, false);
        Plan {
            order,
            overlaid,
            heights: Heights { sized, grows },
            over,
            strip,
            band,
            key,
            least,
            natural,
            heads,
        }
    }

    /// The rows of `order` a head band goes above, with `shaping` grouped: each whose group
    /// differs from the row's above, by its place, with its group. An overlaid row is its first
    /// trace's channel's, by index among `traces`. A decoder's row over its wires is in their first
    /// one's group; another row a decode draws, in the group above it.
    fn headed(&self, order: &[Row], traces: &[usize]) -> Vec<(usize, usize)> {
        let Some(shape) = self.shape.as_deref().filter(|s| !s.groups().is_empty()) else {
            return Vec::new();
        };
        let (mut above, mut block) = (None, None);
        let mut heads = Vec::new();
        for (place, r) in order.iter().enumerate() {
            let channel = match *r {
                Row::Trace(i) => traces[i],
                Row::Lane(k) | Row::Made(Some(k)) => self.lanes[k],
                Row::Held(k) => match self.wire_under(k, &mut block) {
                    Some(c) => c,
                    None => continue,
                },
                Row::Under(_) | Row::Made(None) => continue,
            };
            let g = shape.group_of(channel);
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
        frame: &Frame,
        view: &View,
        before: Option<&Shown>,
    ) -> ((f64, f64), Option<(f64, f64)>) {
        let layout = frame.layout;
        let trace = &traces[row];
        let raw = |t: &draw::TraceRow<'_>| {
            (t.data.as_ref())
                .and_then(|d| d.fit(&view.shifted(t.shift)))
                .map(|(lo, hi)| ValueRange { lo, hi })
        };
        let fit = match layout.shared(row) {
            Some(o) => {
                let fits: Vec<_> = o.traces.iter().map(|&(t, _)| raw(&traces[t])).collect();
                overlay::ranges(OverlayScale::Shared, &fits)[0]
            }
            None => raw(trace),
        }
        .map(|r| fitted((r.lo, r.hi), self.include_zero));
        let previous = before.and_then(|shown| match &self.traces {
            Traces::One(_) => Some(shown.y),
            Traces::Each(_) => (shown.traces.iter())
                .find(|(c, _)| *c == trace.channel)
                .map(|(_, y)| *y),
        });
        let y = self.row_y(layout, row);
        let whole = (frame.held.filter(|_| y == Y::Whole))
            .and_then(|h| self.row_whole(h, frame.facts, layout, traces, row))
            .map(|r| (r.lo, r.hi));
        (
            whole.unwrap_or_else(|| self.range(y, fit.or(previous))),
            fit,
        )
    }

    /// The range `y` draws, lower end first: where it fits, or the whole range isn't known yet,
    /// `fit`, or before there is one, a range to start from.
    fn range(&self, y: Y, fit: Option<(f64, f64)>) -> (f64, f64) {
        ordered(match (y, fit) {
            (Y::Fixed { low, high }, _) => (low, high),
            (_, Some(fit)) => fit,
            (_, None) if self.include_zero => (0.0, 1.0),
            (_, None) => (-1.0, 1.0),
        })
    }

    /// Sets each trace's range as drawn over `view`, a shared overlaid row's once for all its
    /// traces, then the marks on its scale.
    fn set_ranges(
        &self,
        traces: &mut [draw::TraceRow<'_>],
        frame: &Frame,
        view: &View,
        shown: Option<&Shown>,
    ) {
        let layout = frame.layout;
        for i in 0..traces.len() {
            if layout.shared(i).is_none_or(|o| o.traces[0].0 == i) {
                traces[i].y = self.trace_range(i, traces, frame, view, shown).0;
            }
        }
        for o in layout.overlaid.iter().filter(|o| o.shared) {
            let y = traces[o.traces[0].0].y;
            o.traces.iter().for_each(|&(t, _)| traces[t].y = y);
        }
        for i in 0..traces.len() {
            let whole =
                (frame.held).and_then(|h| self.row_whole(h, frame.facts, layout, traces, i));
            traces[i].marks = marks_of(i, traces, layout, frame.facts, whole);
        }
    }

    fn y_of(&self, row: usize) -> Y {
        match &self.traces {
            Traces::One(_) => self.state.y,
            Traces::Each(traces) => traces[row].y,
        }
    }

    /// The `Y` trace `row` draws by: its own, but under an overlaid row's shared scale the first
    /// fixed one among the row's traces in its list, so a range the reader set holds whichever
    /// of them shows; where none is, the whole range where any has that, else Fit.
    fn row_y(&self, layout: &Layout, row: usize) -> Y {
        let Some(o) = layout.shared(row) else {
            return self.y_of(row);
        };
        let ys = || o.traces.iter().map(|&(t, _)| self.y_of(t));
        (ys().find(|y| matches!(y, Y::Fixed { .. })))
            .or_else(|| ys().find(|y| *y == Y::Whole))
            .unwrap_or(Y::Fit)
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

    /// An ease from the window `view` shows to the one set, begun at `time`, where the graph moves.
    fn ease(&self, view: &View, time: f64) -> Option<Ease> {
        self.motion.then(|| Ease {
            from: view.window.clone(),
            to: self.state.window.clone(),
            since: time,
        })
    }

    /// Has the view ease from the view `shown` last where its host had it go to a window
    /// (`ViewState::go`).
    fn goes(&mut self, shown: Option<&View>, memory: &mut Memory, now: f64) {
        if std::mem::take(&mut self.state.goes) {
            memory.ease = shown.and_then(|view| self.ease(view, now));
        }
    }

    /// The window drawn: the ease's at time `now`, or the target where none is under way. An ease
    /// that has run its time ends, and so does one while the graph's frames are slow (`slow`), or
    /// to a window that is no longer the one set: the host's jumps.
    fn drawn(&self, memory: &mut Memory, extent: Option<&Range<i64>>, now: f64) -> Range<i64> {
        let target = self.state.window.resolve(extent, self.now);
        let Some(e) = &memory.ease else {
            return target;
        };
        let k = ((now - e.since) / EASE).clamp(0.0, 1.0);
        if k >= 1.0 || slow(memory) || e.to != self.state.window {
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

    /// The channels of the row `p` is beside.
    fn channels_at(&self, layout: &Layout, p: Pos2) -> Option<Vec<usize>> {
        Some(match layout.row_at(p.y)? {
            Row::Held(_) | Row::Made(_) => return None,
            Row::Lane(k) | Row::Under(k) => vec![self.lanes[k]],
            Row::Trace(i) => {
                let channels: Vec<usize> = self.trace_channels().collect();
                layout.row_traces(i).map(|t| channels[t]).collect()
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
                Row::Trace(_) | Row::Held(_) | Row::Under(_) | Row::Made(_) => None,
            })
            .collect()
    }

    /// Time's gestures. Over the graph and a decode's tracks under it, Ctrl or Cmd with the wheel,
    /// or a pinch, zooms about the pointer anywhere but on a value scale. Right of the names
    /// column, the wheel turned up or down does as the host says (`Wheel`), and turned sideways, or with Shift, pans; over the names column it is left to the
    /// `Ui`. A drag on the graph, or on a decode's tracks across the plot (`tracks`), moves
    /// the cursor it started on (`hold`), sets both as `sets_from` says, or pans; `drag` is the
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
            ..
        } = *frame;
        if !self.state.window.timed(extent, self.now) {
            memory.drag = None;
            return;
        }
        let (plot, live) = (layout.plot, toggle.is_some());
        let r = response.rect;
        let foot = r.bottom().max(r.top() + self.reaches);
        let area = Rect::from_min_max(r.min, pos2(r.right(), foot));
        let (zooms, sideways) = self.turned(ui, area, plot.left(), on_scale, &mut memory.armed);
        // Over the recording small, the wheel is that strip's (`overview_input`).
        let small = layout.overview.is_some_and(|o| ui.rect_contains_pointer(o));
        for (x, factor) in zooms.into_iter().flatten().filter(|_| !small) {
            self.zoom(target, x, factor, live, extent);
        }
        let (pointer, time) = ui.input(|i| (i.pointer.hover_pos(), i.time));
        // Before the scales' gestures, which end `moving` in the frame the drag stops.
        if drag.drag_stopped()
            && self.cursors.is_some()
            && !self.drags
            && let Some(Drag::Pan { from }) = &memory.drag
            && *from == self.state.window
            && memory.moving.is_none()
        {
            memory.hint = Some(Hint::said(of(SHIFT_SETS), time, HINT_SHOWN));
        }
        if !drag.dragged_by(PointerButton::Primary) {
            memory.drag = None;
        } else if drag.drag_started() || memory.drag.is_none() {
            let (origin, shift) = ui.input(|i| (i.pointer.press_origin(), i.modifiers.shift));
            memory.drag = origin.map(|o| {
                if toggle.is_some_and(|t| t.contains(o)) {
                    Drag::Live
                } else if let Some(hold) = self.hold(ui, frame, view, o)
                    && let Some(cursors) = &mut self.cursors
                {
                    cursors.take(hold, o, view);
                    Drag::Cursor
                } else if self.sets_from(o, shift, frame) {
                    self.set_both(o, frame, view);
                    // The reader is doing what it says.
                    memory.hint = None;
                    Drag::Cursor
                } else {
                    Drag::Pan {
                        from: self.state.window.clone(),
                    }
                }
            });
        }
        // Coming onto the time axis anywhere but on Live or a cursor's flag, the plot says how to
        // set the two, until a drag has.
        if !drag.dragged() && self.cursors.is_some() {
            let on = ui.rect_contains_pointer(layout.axis);
            let taken = |p: Pos2| {
                toggle.is_some_and(|t| t.contains(p)) || self.hold(ui, frame, view, p).is_some()
            };
            let taken = pointer.is_some_and(taken);
            if on && !memory.on_axis && !taken && !axis_dragged(ui.ctx()) {
                memory.hint = Some(Hint::said(self.axis_sets(), time, HINT_SHOWN));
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
    /// wheel turned up or down, unless `Wheel` leaves it to the `Ui`, and turned
    /// sideways, or with Shift, which pans. Each zoom about the pointer's x by its factor, the
    /// pinch's then the wheel's, and how far the wheel pans, in points. `armed` is set by a press
    /// in the area and cleared as the pointer leaves it.
    fn turned(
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
                if self.wheel != Wheel::Scrolls && !self.waits(*armed) {
                    zooms[1] = Some((p.x, wheel_factor(ui, scroll.y)));
                }
            } else if scroll.x != 0.0 {
                ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
                sideways = scroll.x;
            }
        }
        (zooms, sideways)
    }

    /// The cursor a press at `at` takes hold of: none with Shift, where a drag sets both whatever
    /// lies under it.
    fn hold(&self, ui: &Ui, frame: &Frame, view: &View, at: Pos2) -> Option<Hold> {
        let cursors = self.cursors.as_ref()?;
        let (shift, finger) = ui.input(|i| (i.modifiers.shift, i.any_touches()));
        if shift {
            return None;
        }
        let ink = (self.palette, (frame.facts.timebase, frame.facts.step));
        cursors.hold(ui, (view, frame.layout), ink, at, finger)
    }

    /// Whether a drag from `origin` sets both cursors: along the time axis, or on the plot
    /// (`on_plot`) with Shift or `drag_sets_cursors`.
    fn sets_from(&self, origin: Pos2, shift: bool, frame: &Frame) -> bool {
        let on_plot = (shift || self.drags) && on_plot(origin, frame);
        self.cursors.is_some() && (frame.layout.axis.contains(origin) || on_plot)
    }

    /// The pointer over a cursor, or where a drag on the plot sets both without Shift.
    fn point(&self, ui: &Ui, on_cursor: bool, frame: &Frame) {
        let drag = &frame.drag;
        let over = |p| on_plot(p, frame);
        let sets = (self.drags && self.cursors.is_some() && drag.hovered() && !drag.dragged())
            && ui.input(|i| i.pointer.hover_pos()).is_some_and(over);
        if on_cursor || sets {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
    }

    /// `Shown::cursors`.
    fn cursors_held(&self) -> ([Option<i64>; 2], [Option<usize>; 2], bool) {
        let cursors = self.cursors.as_ref();
        cursors.map_or(([None; 2], [None; 2], false), |c| {
            (c.resolved_ticks(), c.channels(), c.moving())
        })
    }

    /// What the time axis says of setting both.
    fn axis_sets(&self) -> &'static str {
        of(if self.drags { DRAG_SETS } else { AXIS_SETS })
    }

    /// Has a drag from `press` set both cursors.
    fn set_both(&mut self, press: Pos2, frame: &Frame, view: &View) {
        let rows = self.digital_rows(frame.layout, frame.facts);
        if let Some(cursors) = &mut self.cursors {
            let channels = (self.lanes, &rows[..]);
            cursors.take_both(press, view, frame.layout, channels, self.viewer);
        }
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
        let (drawn, fit) = self.trace_range(row, traces, frame, view, shown);
        let values = |(lo, hi)| ValueRange { lo, hi };
        let whole = held
            .and_then(|h| self.whole(h, facts, trace.channel))
            .map(|r| (r.lo, r.hi));
        let widest = ordered(whole.or(fit).unwrap_or(drawn));
        Scale {
            rect: trace.rect,
            now: values(drawn),
            fixed: matches!(self.row_y(layout, row), Y::Fixed { .. }),
            limits: scale_limits(values(widest), resolution(facts, trace.channel)),
            whole: whole.map(values),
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
        let Some(o) = frame.layout.shared(row) else {
            return frame.layout.row_traces(row).map(scale_of).collect();
        };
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
            shared.whole = Some(l.whole);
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

    /// Whether the plain wheel waits for a press in the graph, where it isn't `armed` by one since the
    /// pointer came onto it.
    fn waits(&self, armed: bool) -> bool {
        self.wheel == Wheel::ZoomsAfterPress && !armed
    }

    /// What a value scale under the pointer zooms its values by this frame: a pinch's factor,
    /// times the wheel's turned up or down, which it takes unless that `waits`.
    fn scale_zoom(&self, ui: &Ui, armed: bool) -> f32 {
        let (pinch, scroll) = ui.input(|i| (i.zoom_delta_2d().y, i.smooth_scroll_delta));
        let mut factor = pinch;
        if scroll.y != 0.0 && scroll.y.abs() >= scroll.x.abs() && !self.waits(armed) {
            factor *= wheel_factor(ui, scroll.y);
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
    /// With `names_column`, where they fit already it goes back to the whole recording's.
    fn fit_row(&mut self, row: usize, layout: &Layout) {
        let fits = self.column.is_some() && self.row_y(layout, row) == Y::Fit;
        self.scale_row(row, layout, if fits { Y::Whole } else { Y::Fit });
    }

    fn scale_row(&mut self, row: usize, layout: &Layout, to: Y) {
        for t in layout.row_traces(row) {
            *self.scale(t) = to;
        }
    }

    /// `key`, held with Shift or not, on the scale of trace row `row`, whose traces' are `s`.
    fn scale_key(
        &mut self,
        (key, shift): (Key, bool),
        row: usize,
        layout: &Layout,
        s: &[(usize, Scale)],
    ) {
        let (now, limits) = (nows(s), limits(s));
        let step = SCALE_STEP[usize::from(shift)];
        let to = match key {
            // Up moves the trace up: the values shown move down.
            Key::ArrowUp => overlay::move_each(&now, &limits, -step),
            Key::ArrowDown => overlay::move_each(&now, &limits, step),
            Key::Plus | Key::Equals => overlay::zoom_each(&now, &limits, 0.5, 1.0 / SCALE_ZOOM),
            Key::Minus => overlay::zoom_each(&now, &limits, 0.5, SCALE_ZOOM),
            Key::Home if self.column.is_some() => {
                return self.scale_row(row, layout, Y::Whole);
            }
            Key::Home => match s.iter().map(|(_, s)| s.whole).collect() {
                Some(whole) => whole,
                None => return,
            },
            // With the names' column a press fits it, and egui has Enter press what has the focus.
            Key::Enter if self.column.is_none() => return self.fit_row(row, layout),
            _ => return,
        };
        self.set_scales(s, &to);
    }

    /// The value scales' gestures. On a trace row's scale, the wheel turned up or down, unless it
    /// `waits`, Ctrl or Cmd with the wheel, or a pinch, zooms its values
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
        let (pointer, origin) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.press_origin()));
        let row_at = |y: f32| frame.layout.trace_at(y);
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
            let pressed = match self.column {
                Some(_) => scale.clicked(),
                None => scale.double_clicked(),
            };
            if pressed {
                self.fit_row(row, frame.layout);
            } else if scale.drag_started_by(PointerButton::Primary) {
                memory.moving = Some(Moving {
                    channel,
                    from: nows(&scales_of(self, row)),
                });
            }
            if let Some(p) = ui.input(|i| i.pointer.hover_pos())
                && ui.rect_contains_pointer(scale.interact_rect)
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
                    self.scale_key((key, shift), row, frame.layout, &s);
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
        if !self.state.window.timed(extent, self.now) {
            keys.retain(|(key, _)| *key == Key::Home);
            self.steps.clear();
        }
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
    /// whole recording, so the fit covers it and grows with it. With `names_column` each takes
    /// `Y::Whole`. With `value_gestures` off, the traces are left as they are.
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
            if self.column.is_some() {
                *self.scale(row) = Y::Whole;
                continue;
            }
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
            let handles = self.handle_bands(id, layout).into_iter();
            let handles = handles.map(|(_, grip, band)| (grip, band));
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
    /// has no handle, and a decode's row none in any, nor has any where it is read (`for_reading`).
    fn handle_bands(&self, id: egui::Id, layout: &Layout) -> Vec<(usize, egui::Id, Rect)> {
        if self.bare {
            return Vec::new();
        }
        let last = (layout.order.iter()).rposition(|r| !matches!(r, Row::Held(_) | Row::Made(_)));
        (layout.order.iter().enumerate())
            .filter_map(|(i, &r)| {
                let edge = layout.row(r).bottom();
                let place = match r {
                    Row::Trace(_) if self.fixed() && last == Some(i) => return None,
                    Row::Trace(t) => (0, t),
                    Row::Lane(k) => (1, k),
                    Row::Under(k) => (2, k),
                    Row::Held(_) | Row::Made(_) => return None,
                };
                let seen = layout.seen_of(r).y_range();
                let reach = match seen.expand(0.5).contains(edge) {
                    true => 4.0,
                    false => -1.0,
                };
                let rect = Rect::from_min_max(
                    pos2(layout.rect.left(), edge - reach),
                    pos2(layout.plot.left(), edge + reach),
                );
                Some((i, id.with(("row height", place)), rect))
            })
            .collect()
    }

    /// Where each row's height is kept, in the rows' order.
    fn heights_at(&self, layout: &Layout, facts: &Facts) -> Vec<Kept> {
        let traces: Vec<usize> = self.trace_channels().collect();
        let overlays = self.overlays_in(facts);
        (layout.order.iter())
            .map(|&r| match r {
                Row::Trace(i) => match layout.overlaid_of(i) {
                    Some(o) => Kept::of(overlays, o),
                    None => Kept::Channel(traces[i]),
                },
                Row::Lane(k) => Kept::Channel(self.lanes[k]),
                Row::Under(k) => Kept::Lengths(self.lanes[k]),
                // It takes no height: `handles` leaves it out.
                Row::Held(_) | Row::Made(_) => Kept::Channel(usize::MAX),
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
        (layout, heights): (&Layout, &Heights),
        facts: &Facts,
        memory: &mut Memory,
    ) -> Vec<(Rect, bool)> {
        let Heights { sized, grows } = heights;
        let room = layout.room;
        let kept = self.heights_at(layout, facts);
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
                let name = self.row_name(layout, facts, r, whole_name);
                let mut info =
                    WidgetInfo::labeled(egui::Role::Splitter, true, tr!("Height of {name}", name));
                info.value = Some(f64::from(now[i].round()));
                info
            });
            let (least, greatest) = rows::reach(&now, sized, i, room);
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
                    Row::Trace(_) | Row::Held(_) | Row::Under(_) | Row::Made(_) => None,
                };
                self.take_steps(ui, keys::EDGE, row);
            }
            shown.push((
                rect,
                g.hovered() || g.dragged() || (h.has_focus() && keyboard),
            ));
        }
        memory.resize = memory.resize.take().filter(|_| held);
        let Some((i, to)) = to else {
            return shown;
        };
        let from = (memory.resize.as_ref())
            .filter(|m| m.row == i && m.from.len() == now.len())
            .map_or(&now, |m| &m.from);
        let state = &mut *self.state;
        let before = state.heights_kept();
        let mine = kept[i];
        // A lane drawn shorter than its height, giving way to the traces' floors, is held where
        // it is drawn, so that the edge a handle moves follows the pointer.
        for (j, r) in sized.iter().enumerate() {
            if !r.trace && !r.held && r.set.is_some_and(|set| set > from[j] + 0.01) {
                state.set_height(kept[j], from[j]);
            }
        }
        // Lanes over it that would share the room anew are held as they are drawn, too.
        if let (Some(room), Some(to), false) = (*grows, to, sized[i].trace) {
            let mut after = sized.clone();
            after[i].set = Some(rows::resized(from, sized, i, to, None)[i]);
            rows::grow(&mut after, room);
            for (j, r) in after.iter().enumerate().take(i) {
                if !r.trace && r.set.is_none() && (r.own - from[j]).abs() > 0.01 {
                    state.set_height(kept[j], from[j]);
                }
            }
        }
        match (room, sized[i].trace, to) {
            (_, false, None) | (None, true, None) => state.unset_height(mine),
            (_, false, Some(to)) | (None, true, Some(to)) => {
                let new = rows::resized(from, sized, i, to, room);
                state.set_height(mine, new[i]);
            }
            (Some(_), true, to) => {
                // A trace's default is an equal share of what the trace rows take.
                let traced = (layout.order.iter()).filter(|r| matches!(r, Row::Trace(_)));
                let (sum, count) =
                    traced.fold((0.0, 0), |(h, n), &r| (h + layout.row(r).height(), n + 1));
                let share = sum / count.max(1) as f32;
                let new = rows::resized(from, sized, i, to.unwrap_or(share), room);
                for (j, &r) in layout.order.iter().enumerate() {
                    if matches!(r, Row::Trace(_)) || Some(j) == rows::below(sized, i) {
                        state.set_height(kept[j], new[j]);
                    }
                }
            }
        }
        if state.heights_kept() != before {
            ui.ctx().request_discard("a row's height changed");
        }
        shown
    }

    /// With `shaping`, how each channel has moved since the answer `held` was read. Where the shape's
    /// moves differ from those the viewer was last given and nothing holds them, it gives them first,
    /// and drops the pulse measured and the one waiting on its measurement: both were read at the
    /// moves before.
    fn shape_moves(&self, facts: &Facts, held: Option<&Held>, memory: &mut Memory) -> Shifts {
        self.give_moves(facts, memory);
        let (Some(shape), Some(held)) = (self.shape.as_deref(), held) else {
            return Shifts::default();
        };
        Shifts::since(shape, &facts.channels, &held.moves)
    }

    /// The shape's moves, given to the viewer where they differ from those it reads with and nothing
    /// holds them: neither a drag, nor a clock that the recording shown hasn't yet, by which they'd
    /// leave out what the window shows.
    fn give_moves(&self, facts: &Facts, memory: &mut Memory) {
        let Some(shape) = self.shape.as_deref() else {
            return;
        };
        if memory.holding || !shape.is_read() {
            return;
        }
        self.viewer.trims(shape.trims());
        let mut live = shape.moves();
        live.retain(|&(c, _)| c < facts.channels.len());
        let live = Moves::new(live, shape.note_moves(&facts.channels));
        if self.viewer.asked().as_ref() != Some(&live) {
            self.viewer.shape(live);
            (memory.rest, memory.measured) = (None, None);
        }
    }

    /// Row `r`'s name: its channel's, `shown_name` or `whole_name` as `by` has it, or its overlaid
    /// row's label (`row_label`).
    fn row_name(&self, layout: &Layout, facts: &Facts, r: Row, by: NameBy) -> String {
        let name = |c: usize| by(self.names, facts, c);
        let trace = |i: usize| self.trace_channels().nth(i).map_or("", name);
        match r {
            Row::Trace(i) => match layout.overlaid_of(i) {
                Some(o) => {
                    let overlay = &self.overlays_in(facts)[o.overlay];
                    row_label(overlay, o.traces.iter().map(|&(t, _)| trace(t)))
                }
                None => trace(i).to_owned(),
            },
            Row::Lane(k) | Row::Made(Some(k)) => name(self.lanes[k]).to_owned(),
            Row::Under(k) => tr!("{name}'s pulse lengths", name = name(self.lanes[k])),
            Row::Held(_) | Row::Made(None) => String::new(),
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
        let Some(o) = layout.shared(row) else {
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

    /// The paint roles the sidecar declares, then the one of the note being written, then the decoders'
    /// that neither has, those yet to paint too where the column has a key of them.
    fn roles<'f>(&self, facts: &'f Facts) -> Cow<'f, [Role]> {
        let mut roles = Cow::Borrowed(&facts.roles[..]);
        let written = self.written.iter().flat_map(|w| &w.role);
        let keyed = (self.column.iter()).flat_map(|c| c.keyed.iter().flat_map(|(_, on)| on));
        let decoded = self.decoded.paints.iter().flat_map(|p| p.roles);
        for r in written.chain(decoded).chain(keyed) {
            if !roles.iter().any(|d| d.name == r.name) {
                roles.to_mut().push(r.clone());
            }
        }
        roles
    }

    fn set_scale(&mut self, row: usize, r: ValueRange) {
        *self.scale(row) = Y::Fixed {
            low: r.lo,
            high: r.hi,
        };
    }

    /// Asks the viewer for what `frame` needs, drawn over `window` (`request`, `ask`).
    fn ask_for(
        &self,
        ui: &Ui,
        frame: &Frame,
        notes: Option<(&[String], u32)>,
        window: &Range<i64>,
        asking: bool,
    ) {
        let _span = tracing::debug_span!("build query").entered();
        let columns = (frame.layout.plot.width() * ui.pixels_per_point())
            .round()
            .max(1.0) as u32;
        let wanted = self.request(columns, frame.facts, notes);
        self.ask(ui, wanted, window, frame.held, asking);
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
            Some((_, width)) => self.most_lines() * (width as usize + 3),
            None => MARKER_LIMIT,
        };
        markers.list = self.extras.marker_list;
        markers.successor_of = self.extras.successor_of;
        markers.notes =
            notes.map(|(names, width)| NoteLane::new(names.to_vec(), width, self.most_lines()));
        // Every paint over the answer's span, however many markers the window holds, where the
        // recording declares a role to draw it in.
        markers.paints = !facts.roles.is_empty();
        let mut fallbacks: Vec<(usize, u32)> = self.lanes.iter().map(|&l| (l, columns)).collect();
        // The first trace's whole range is the strip's; each other's is one column over the extent.
        fallbacks.extend(self.trace_channels().skip(1).map(|t| (t, 1)));
        fallbacks.extend(self.counted().iter().map(|&c| (c, columns)));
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
            stretch: (self.cursors.as_ref())
                .filter(|_| self.measures_cursors)
                .and_then(|c| c.stretch()),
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

impl Graph<'_> {
    /// The note of `lane` that a click in this frame was on, by the primary button and by the
    /// secondary, and whether the pointer that presses is on one. The primary one's is on none while
    /// the note being written waits for a place, nor where it is spent.
    fn pressed(
        &self,
        lane: Option<&notes::Laid<'_>>,
        &Frame {
            layout, response, ..
        }: &Frame,
        memory: &Memory,
    ) -> ([Option<ClickedNote>; 2], bool) {
        let on = (lane.zip(response.interact_pointer_pos()))
            .filter(|&(_, p)| layout.on_notes(p))
            .and_then(|(lane, p)| Some((lane, lane.at(p)?)));
        let of = |button| {
            on.filter(|_| response.clicked_by(button))
                .and_then(|(lane, i)| lane.clicked(i))
        };
        let own = !self.nowhere() && !memory.spent(&response.ctx);
        let primary = own.then(|| of(PointerButton::Primary)).flatten();
        ([primary, of(PointerButton::Secondary)], own && on.is_some())
    }

    /// Where a click in this frame places a cursor: on the plot, not on a note.
    fn clicked(&self, frame: &Frame, on_note: bool, memory: &mut Memory) -> Option<Pos2> {
        let own = || {
            ([Some(frame.response), frame.under].into_iter().flatten())
                .find(|r| r.clicked_by(PointerButton::Primary))
                .and_then(Response::interact_pointer_pos)
        };
        memory.nowhere = self.nowhere();
        let at = memory.clicked.take().or_else(own)?;
        if memory.spent(&frame.response.ctx) {
            return None;
        }
        let timed = self.state.window.timed(frame.extent, self.now);
        let places = self.clicks && timed && !on_note && on_plot(at, frame);
        memory.placed = places && memory.nowhere;
        places.then_some(at)
    }

    /// Whether Escape on the plot lets go of the note being written, or is the shelf's.
    fn lets_go(&self, ui: &Ui, response: &Response) -> bool {
        #[cfg(feature = "decode")]
        let shelf = (ui.data(|d| d.get_temp::<()>(keys::held_escape(response.id)))).is_some();
        #[cfg(not(feature = "decode"))]
        let shelf = false;
        (self.written.is_some() || shelf)
            && !(self.cursors.as_ref()).is_some_and(|c| c.dragged().is_some())
            && response.lost_focus()
            && KEYS.take(ui.ctx(), keys::PLOT, Key::Escape)
    }
}

impl Widget for Graph<'_> {
    fn ui(mut self, ui: &mut Ui) -> Response {
        let started = Instant::now();
        let _span = tracing::debug_span!("graph").entered();
        let id = ui.make_persistent_id(self.id_salt);
        if let Some(response) = self.persistence_view(ui, id) {
            return response;
        }
        let facts = self.viewer.facts();
        let (held, asking) = self.viewer.held_asking();
        let mut memory: Memory = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        if memory.folding {
            self.viewer.fold(None);
            persistence::forget(ui, id);
            memory.folding = false;
        }
        let notes = self.notes_laid_out(&facts, held.as_ref(), &mut memory);
        let time = ui.input(|i| i.time);
        let (layout, heights) = self.placed(ui, &facts, held.as_ref(), notes, (&mut memory, time));
        // The bars where the last frame drew them, where a press lands.
        let last = (memory.shown.as_ref()).map(|s| View::new(s.window.clone(), layout.plot));
        let bands = self.shape_bands(id, &layout, &facts, last.as_ref());
        self.flicked(ui, id, &layout, &bands);
        // Where the rows show: what is on them neither draws nor takes the pointer past it.
        let whole = ui.clip_rect();
        let rows = whole.intersect(layout.rows());
        let (mut response, drag, under) = self.interact(ui, id, &layout);
        let gripped = self.row_grips(ui, (id, rows), (&layout, &facts), &mut memory);
        let scales = clipped(ui, rows, |ui| self.scale_widgets(ui, id, &layout));
        // After the scales, so a handle takes the press over a scale's edge.
        let handles = self.handles(ui, id, (&layout, &heights), &facts, &mut memory);
        let before = self.state.window.clone();
        let extent = facts.covers(held.as_ref());
        let lies = self.lies(&layout, extent.as_ref(), facts.live, &mut memory.overview);
        let live = facts.live.then(|| self.live_rect(ui, &layout));
        let frame = Frame {
            layout: &layout,
            facts: &facts,
            held: held.as_ref(),
            extent: extent.as_ref(),
            response: &response,
            drag: &drag,
            toggle: live,
            under: under.as_ref(),
        };
        self.goes(last.as_ref(), &mut memory, time);
        let view = View::new(self.drawn(&mut memory, extent.as_ref(), time), layout.plot);
        // After the handles, a row's grip then its bars, the order Tab takes them in; before the
        // moves are given, so a drag let go of gives them this frame.
        let (shape_change, controls) = clipped(ui, rows, |ui| {
            self.shape_controls(ui, &frame, &view, &mut memory)
        });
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
        let goes = self.overview_input(ui, id, &frame, lies.as_ref(), &mut memory);
        let target = View::new(
            self.state.window.resolve(extent.as_ref(), self.now),
            layout.plot,
        );
        let on_scale = (self.scales_at(&scales).iter()).any(|&s| ui.rect_contains_pointer(s));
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
        let clicked = response.clicked() || under.as_ref().is_some_and(Response::clicked);
        if clicked || (drag.drag_started() && !from_live) {
            response.request_focus();
        }
        let enter = self.plot_keys(ui, &frame, &traces, &mut memory);
        if self.state.window != before {
            let eases = self.zoomed || self.glide;
            memory.ease = self.ease(&view, time).filter(|_| eases);
        }
        let view = View::new(self.drawn(&mut memory, extent.as_ref(), time), layout.plot);
        let names = self.noted(&facts);
        // The lane's width in whole points, the scale its page is asked and laid out at.
        let lane_width = layout.plot.width().round().max(1.0) as u32;
        let moved_notes = (held.as_ref())
            .filter(|_| layout.notes.is_some() && !shifts.no_notes())
            .map_or_else(Vec::new, |h| {
                notes::moved(&h.answer.markers.window, |a| shifts.of_note(a))
            });
        let lane = (&names[..], lane_width, &moved_notes[..]);
        let notes = self.lay_notes(ui, (&layout, &view), held.as_ref(), lane);
        let ([clicked_note, menu_note], on_note) = self.pressed(notes.as_ref(), &frame, &memory);
        if let Some(c) = clicked_note.as_ref().filter(|_| self.written.is_none()) {
            self.show_note(c, &view, extent.as_ref(), &mut memory, time);
        }
        self.press_flags(ui, id, &frame, &view, &mut memory);
        #[cfg(feature = "decode")]
        self.leave_two_levels(ui, &response);
        let escaped = self.lets_go(ui, &response);
        let (entered, mut cursors_changed) =
            self.cursor_input(ui, &frame, &view, (enter, on_note), &mut memory);
        let beside = self.beside_flags(ui, id, &frame, &view, &mut memory);
        cursors_changed |= beside.cleared;
        let on_cursor = self.on_cursor(ui, &frame, &view, &memory);
        self.point(ui, on_cursor.is_some(), &frame);
        let ticks = (self.cursors.as_ref()).map_or([None, None], |c| c.ticks());
        self.hint_and_name(ui, (&response, &layout), &mut memory, time, &Self::named);
        self.set_ranges(&mut traces, &frame, &view, memory.shown.as_ref());
        self.name_scales(&scales, &traces, &layout, &facts);
        if let Some(rect) = live {
            self.live_toggle(ui, id, rect, &view, extent.as_ref());
        }
        // Not where a menu or a window lies over the graph.
        let hover = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|&p| ui.rect_contains_pointer(layout.rect) && !layout.on_overview(p));
        // The note under the pointer, while no drag holds the graph: washed, and its words shown.
        let lit = (notes.as_ref().zip(hover))
            .filter(|&(_, p)| !drag.dragged() && layout.on_notes(p))
            .and_then(|(l, p)| l.at(p));
        let roles = self.roles(&facts);
        let fades = (self.shape.as_deref()).map_or_else(Vec::new, ShapeState::kept);
        let pale = self.left_out();
        let stretch = apart(ticks);
        #[cfg(feature = "decode")]
        let (lengths, mut two_levels) = (self.lengths.take(), self.two_levels.take());
        let mut drawn = draw::Frame {
            visible: whole.intersect(layout.rect),
            layout: &layout,
            view: &view,
            traces: &traces,
            named_traces: self.names_traces(),
            palette: self.palette,
            facts: &facts,
            held: held.as_ref(),
            lanes: self.lanes,
            stretch: stretch.as_ref(),
            lit: self.lit.as_ref(),
            ink: self.palette.trace_colour(facts.stored.as_ref()),
            roles: &roles,
            paints: (held.as_ref()).map_or(&[], |h| &h.answer.markers.paints),
            written: self.written,
            decoded: self.decoded,
            pixels_per_point: ui.pixels_per_point(),
            live: live.filter(|_| layout.overview.is_none()),
            read: None,
            part: Part::Whole,
            notes: notes.as_ref().map(|laid| notes::Drawing {
                laid,
                lit,
                focus: self.state.note.as_deref(),
                every: self.note_rules,
            }),
            overlays: self.overlays_in(&facts),
            shifts: &shifts,
            fades: &fades,
            pale: &pale,
            names: self.names,
            item: (self.column.as_ref()).and_then(|c| c.at.as_ref()?.span.as_ref()),
            flags: None,
        };
        // What the probe reads at the pointer, from the answer held, while no drag holds the
        // graph.
        let probing = tracing::debug_span!("probe").entered();
        let shaping = memory.shape_drag.is_some();
        let still = hover.filter(|_| !drag.dragged() && axis_drag.is_none() && !shaping);
        #[cfg(feature = "decode")]
        let still = match &mut two_levels {
            Some(form) => two_levels::point(ui, id, form, self.viewer, &mut drawn, still),
            None => still,
        };
        let pointer = still.filter(|&p| self.probe && layout.on_rows(p));
        let flags = drawn.flags;
        self.take_measured(&mut memory);
        let mut probed =
            pointer.and_then(|p| probe::read(p, &drawn, self.flags, memory.measured.as_ref()));
        self.rest(ui, &mut memory, probed.as_mut(), held.as_ref(), time);
        drop(probing);
        let notes_of = (self.asks_notes(&layout, &facts)).then_some((&names[..], lane_width));
        self.ask_for(ui, &frame, notes_of, &view.window, asking);
        // The reading laid out before the frame, which washes the row it reads where it is short.
        let laid = (probed.as_ref()).map(|r| probe::LaidOut::of(ui, r, self.flags, self.palette));
        drawn.read = (probed.as_ref().zip(laid.as_ref())).map(|(r, laid)| r.on_row(!laid.tall));
        let mut named = self.paint_rows(ui, rows, &mut drawn, hover, &gripped);
        #[cfg(feature = "decode")]
        let pulse = lengths.and_then(|l| {
            clipped(ui, rows, |ui| {
                self::lengths::show(ui, id, l, self.viewer, &drawn)
            })
        });
        self.paint_overview(ui, id, &frame, lies.as_ref(), (&view, ticks), &mut memory);
        self.paint_cursors(ui, &frame, &view, on_cursor, &beside);
        self.paint_handles(ui, &layout, &handles);
        // Over the cursors, whose lines would cross its buttons.
        #[cfg(feature = "decode")]
        if let Some(form) = two_levels {
            clipped(ui, rows, |ui| {
                two_levels::show(ui, (id, &response), form, self.viewer, &drawn);
            });
        }
        clipped(ui, rows, |ui| self.paint_controls(ui, &layout, &controls));
        if let Some(rect) = live {
            self.paint_live(ui, id.with("live"), rect, lies.as_ref());
        }
        if let Some(lane) = &notes {
            if let Some(i) = lit {
                lane.hover(ui, id, i, (facts.timebase, facts.step));
            }
            lane.count(ui, id, layout.gutter, self.palette);
        }
        #[cfg(test)]
        let mut placed = None;
        if let (Some(probed), Some(p), Some(laid)) = (&probed, pointer, laid) {
            let _span = tracing::debug_span!("reading").entered();
            let _rect = laid.paint(ui, id, probed, p, &drawn);
            #[cfg(test)]
            {
                placed = Some(_rect);
            }
        }
        #[cfg(feature = "decode")]
        if let Some(pulse) = pulse {
            cursors_changed |= self.take_pulse(ui, &pulse);
        }
        self.paint_hint(ui, &layout, &mut memory, time);
        // Over all else, as a field is.
        let trimmed = self.paint_ends(ui, id, &frame, lies.as_ref(), &mut memory);
        let typed = self.type_time(ui, id, &frame, &view, &mut memory);
        memory.shown = Some(Shown {
            reading: probed.map(|x| x.reading),
            cursor_span: self.cursors.as_ref().and_then(|c| c.span()),
            scales: self.scales_at(&scales),
            rows: self.rows_at(&layout),
            rows_from: layout.stays.map_or(layout.plot.top(), |s| s.foot),
            made: (layout.order.iter().find(|r| matches!(r, Row::Made(_))))
                .map(|&r| RowAt::of(&layout, r)),
            clicked_note,
            escaped: escaped || beside.escaped,
            tool: beside.tool,
            menu_note,
            menu_row: menu_row.or_else(|| named.presses.menu.take()),
            rows_moved: gripped.moved,
            share: (gripped.share).or_else(|| named.presses.out.map(Share::Split)),
            goes,
            shape_change: shape_change.or(beside.trimmed).or(trimmed),
            column: self.in_column(&layout, &facts, &mut named),
            last_trim: memory.last_trim.as_ref().map(shaping::LastTrim::change),
            channels: self.channel_rows(&layout),
            marks: ticks,
            cursors: self.cursors_held(),
            on_cursor: on_cursor.is_some(),
            entered,
            persistence: None,
            y: traces.first().map_or_else(
                || self.range(self.state.y, memory.shown.as_ref().map(|s| s.y)),
                |t| t.y,
            ),
            traces: traces.iter().map(|r| (r.channel, r.y)).collect(),
            ground: layout.ground(),
            corner: self.corner(ui, &layout, self.bar_clear()),
            rooms: self.rooms(id, &layout, &named, flags),
            picture: self.picture(&layout, notes.as_ref()),
            grid: held.as_ref().map(|h| h.answer.grid),
            window: view.window.clone(),
            target: self.state.window.resolve(extent.as_ref(), self.now),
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
        if cursors_changed || typed || self.state.window != before {
            response.mark_changed();
        }
        response
    }
}

impl<'a> Graph<'a> {
    /// The lane of notes laid out, where the graph has one: of the channels `names`, over `width` points,
    /// with those that `moved` since the answer `held` was read.
    fn lay_notes<'f>(
        &self,
        ui: &Ui,
        (layout, view): (&Layout, &View),
        held: Option<&'f Held>,
        (names, width, moved): (&'f [String], u32, &'f [notes::Moved]),
    ) -> Option<notes::Laid<'f>>
    where
        'a: 'f,
    {
        let rect = layout.notes?;
        let _span = tracing::debug_span!("notes").entered();
        let markers = held.map(|h| &h.answer.markers);
        let lane = notes::Lane {
            rect,
            width,
            label_row: layout.label_row,
            page: markers.map(|m| &m.window),
            anywhere: markers.and_then(|m| m.notes_anywhere),
            cited: self.decoded.cited,
            channels: names,
            empty: self.empty_notes,
            moved,
            written: self.written.filter(|w| w.annotation.is_some()),
        };
        Some(lane.lay_out(ui, self.palette, view))
    }
}

impl Graph<'_> {
    /// Takes in the pulse a rest asked to be measured, once the viewer has it, or that it can't
    /// be; and forgets what was read of another viewer.
    fn take_measured(&self, memory: &mut Memory) {
        if memory.viewer != self.viewer.id() {
            (memory.rest, memory.measured) = (None, None);
            memory.viewer = self.viewer.id();
        }
        let Some(rest) = &mut memory.rest else {
            return;
        };
        match rest.ask.and_then(|ask| self.viewer.measured(ask)) {
            Some(Landed::Measured(found)) => {
                memory.measured = Some(found);
                memory.rest = None;
            }
            Some(landed) => {
                (rest.failed, rest.outside) = (true, landed == Landed::Outside);
            }
            None => {}
        }
    }

    /// The bar on each row's handle, and a rule across the graph where it is lit.
    fn paint_handles(&self, ui: &Ui, layout: &Layout, handles: &[(Rect, bool)]) {
        if !self.grips {
            return;
        }
        let painter = ui
            .painter()
            .with_clip_rect(layout.rect.intersect(ui.clip_rect()));
        for &(rect, lit) in handles.iter().filter(|(rect, _)| rect.is_positive()) {
            let at = rect.center();
            if lit {
                let across = layout.rect.left()..=layout.plot.right();
                painter.hline(across, at.y, Stroke::new(1.0, self.palette.ink));
            }
            let room = rect.width() - 4.0;
            grip::bar(self.palette, &painter, grip::ROW, at, false, room, lit);
        }
    }

    /// The value scales for a host that scrolls with the wheel.
    fn scales_at(&self, scales: &[(usize, Response)]) -> Vec<Rect> {
        let zoomed = scales.iter().filter(|_| self.values);
        zoomed.map(|(_, s)| s.interact_rect).collect()
    }

    /// Its rows for a host, from the top.
    fn rows_at(&self, layout: &Layout) -> Vec<(Option<usize>, RowAt)> {
        let channel = |r| match r {
            Row::Trace(i) => self.trace_channels().nth(i),
            Row::Lane(k) => Some(self.lanes[k]),
            Row::Held(_) | Row::Under(_) | Row::Made(_) => None,
        };
        (layout.order.iter())
            .map(|&r| (channel(r), RowAt::of(layout, r)))
            .collect()
    }

    /// Every channel shown and its row, in the rows' order (`Shown::row_of`).
    fn channel_rows(&self, layout: &Layout) -> Vec<(usize, RowAt)> {
        let mut channels = Vec::with_capacity(layout.order.len());
        let mut block = None;
        for &r in &layout.order {
            let at = RowAt::of(layout, r);
            match r {
                Row::Lane(k) | Row::Made(Some(k)) => channels.push((self.lanes[k], at)),
                Row::Trace(i) => {
                    let of = |t: usize| self.trace_channels().nth(t);
                    channels.extend(layout.row_traces(i).filter_map(of).map(|c| (c, at)));
                }
                Row::Held(k) => {
                    let folded = self.folded_under(k, &mut block);
                    channels.extend(folded.map(|c| (c, at)));
                }
                Row::Under(_) | Row::Made(None) => {}
            }
        }
        channels
    }

    /// What a picture of the graph shows of it: all but the grips' column and the bars', and at the
    /// top the strip only where a flag stands in it, the lane of notes only where it holds any, or
    /// where the time axis is over it.
    fn picture(&self, layout: &Layout, notes: Option<&notes::Laid<'_>>) -> Rect {
        let gripped = self.shape.is_some() || self.column.is_some();
        let sides = if gripped { shaping::GRIP } else { 0.0 };
        let flagged = (self.cursors.as_ref()).is_some_and(|c| c.ticks()[0].is_some());
        let bare = notes.filter(|lane| lane.out.is_empty() && lane.left_out == 0);
        let top = match layout.strip.filter(|_| flagged) {
            Some(strip) => strip.top(),
            None if self.column.is_some() => layout.axis.top(),
            None => bare.map_or(layout.plot.top(), |lane| lane.rect.bottom()),
        };
        Rect::from_min_max(
            pos2(layout.rect.left() + sides, top),
            pos2(layout.plot.right(), layout.rect.bottom()),
        )
    }

    /// The plot's response; the drag's over it and over the room under it; and that room's response.
    fn interact(
        &self,
        ui: &Ui,
        id: egui::Id,
        layout: &Layout,
    ) -> (Response, Response, Option<Response>) {
        let response = ui.interact(layout.rect, id, Sense::click_and_drag());
        let (top, foot) = (layout.rect.bottom(), layout.rect.top() + self.reaches);
        let room = (foot > top).then(|| Rect::from_x_y_ranges(layout.plot.x_range(), top..=foot));
        // The plot's drags and clicks reach over it, but the plot is the Tab stop.
        let sense = Sense::CLICK | Sense::DRAG;
        let under = room.map(|r| ui.interact(r, id.with("under"), sense));
        let drag = (under.iter().cloned()).fold(response.clone(), |d, r| d.union(r));
        (response, drag, under)
    }

    /// Each trace row's value scale's response, with the trace that stands for its row: beside it
    /// in the gutter, a Tab stop of its own, while it takes its gestures. An overlaid row's is its
    /// first trace's.
    fn scale_widgets(&self, ui: &mut Ui, id: egui::Id, layout: &Layout) -> Vec<(usize, Response)> {
        (layout.traces.iter().zip(self.trace_channels()).enumerate())
            .filter(|&(i, _)| !layout.later(i))
            .map(|(i, (rect, channel))| {
                // With `names_column`, its figures alone: the name beside them is the row's.
                let left = (layout.column.as_ref()).map_or(layout.gutter.left(), |c| c.marks);
                let gutter = Rect::from_min_max(
                    pos2(left, rect.top()),
                    pos2(layout.gutter.right(), rect.bottom()),
                );
                let seen = layout.seen_of(Row::Trace(i)).intersect(ui.clip_rect());
                let id = scale_id(id, channel);
                (i, clipped(ui, seen, |ui| self.scale_widget(ui, gutter, id)))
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
        memory.ease = self.ease(view, time);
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

    /// The cursors' input: a drag moves what it holds, until Escape puts it back; Escape on the
    /// plot else, as it lets the focus go, clears them; a click on the plot places one, unless
    /// `cursor_clicks` is off, snapped to a lane's edge on a lane; Enter places A at the middle of
    /// the window, Shift+Enter B; and the keys' steps take one from edge to edge. Gives the tick
    /// Enter selects a decoded item at, where it does, and whether the cursors have changed.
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
        let clicked = self.clicked(frame, on_note, memory);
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
        } else if cursors.dragged().is_some() {
            let shown = (view, layout, self.viewer);
            let window = self.state.window.clone();
            if drag_on(cursors, ui, shown, (self.lanes, &rows), window, memory) {
                // The stretch stays where it was drawn: a followed window stops there.
                if let Window::Follow { .. } = self.state.window {
                    self.state.window = Window::At(view.window.clone());
                }
            }
        } else if let Some(p) = clicked {
            let lane = (layout.lane_at(p.y))
                .map(|k| self.lanes[k])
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
            Some(Stepped::To { channel, new }) => {
                new.then(|| tr!("Along {channel}", channel = name(channel)))
            }
            Some(Stepped::NoEdge { channel, forward }) => {
                let channel = name(channel);
                Some(match forward {
                    true => tr!("No edge of {channel} after this", channel),
                    false => tr!("No edge of {channel} before this", channel),
                })
            }
            Some(Stepped::Failed(why)) => Some(tr!("Data did not load: {why}", why)),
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
            said = Some(of(NO_DIGITAL).into());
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
    /// after a key press; and the plot's accessible name, `named`.
    fn hint_and_name(
        &self,
        ui: &Ui,
        (response, layout): (&Response, &Layout),
        memory: &mut Memory,
        time: f64,
        named: &dyn Fn(&Self) -> String,
    ) {
        if response.clicked_by(PointerButton::Primary)
            && let Some(p) = response.interact_pointer_pos()
            && layout.axis.contains(p)
            && self.cursors.is_some()
            && !axis_dragged(ui.ctx())
        {
            memory.hint = Some(Hint::said(self.axis_sets(), time, HINT_SHOWN));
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
        response.widget_info(|| WidgetInfo::labeled(egui::Role::Group, true, named(self)));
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
        let name = |c: usize| whole_name(self.names, facts, c);
        let says = |t: &draw::TraceRow<'_>| {
            let m = t.marks?;
            format_marks_said(m.top, m.bottom, m.place, facts.unit(t.channel))
        };
        for (row, scale) in scales {
            scale.widget_info(|| {
                let mut label = self.row_name(layout, facts, Row::Trace(*row), whole_name);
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
                let keys = match (self.values, &self.column) {
                    (true, None) => {
                        tr!(
                            "Up and down move it, plus and minus zoom it, Enter fits it to the \
                             values in view, Home shows the whole range."
                        )
                    }
                    (true, Some(_)) => {
                        tr!(
                            "Up and down move it, plus and minus zoom it, Enter fits it to the \
                             values in view and back, Home shows the whole range."
                        )
                    }
                    (false, _) => "",
                };
                WidgetInfo::labeled(
                    egui::Role::Group,
                    true,
                    scale_said(&format!("{label}{range}"), keys),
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
        let same = |m: &Measure| {
            memory.rest.as_ref().is_some_and(|r| {
                r.channel == m.channel
                    && r.level == m.pulse.level
                    && r.window == self.state.window
                    && (!r.outside || r.tick == m.tick)
                    && memory.ease.is_none()
                    && held.is_some_and(|h| probe::one_pulse(h, m.channel, r.tick, m.tick))
            })
        };
        let goes_on = wanted.as_ref().is_some_and(same);
        if !goes_on && memory.rest.take().is_some_and(|r| r.ask.is_some()) {
            self.viewer.cancel_measure();
        }
        let Some(m) = wanted else {
            return;
        };
        if !goes_on {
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
            let level = if r.level { tr!("high") } else { tr!("low") };
            (p.reading.lines, p.reading.measuring) = (vec![level.into()], false);
            p.reading.level = Some(r.level);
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

    /// The accessible name of a plot that shows the rows.
    fn named(&self) -> String {
        tr!("Plot. {keys}", keys = self.keys_said(true))
    }

    /// The keys the plot takes, as its hint and its accessible name say them: Enter and Escape only
    /// where the host gave it cursors, or Enter where it selects a decoded item; the arrows drawn
    /// as arrows where `arrows`, else in words.
    fn keys_said(&self, arrows: bool) -> String {
        let step = tr!(". takes A to the next edge and > B");
        self.keys_said_with(arrows, tr!("Home fits"), Some(step))
    }

    /// `keys_said`, with what Home does in `home`'s words, and those of the keys that step a
    /// cursor, `step`.
    fn keys_said_with(&self, arrows: bool, home: &str, step: Option<&str>) -> String {
        let mut said = match arrows {
            true => tr!("← → pan, ↑ ↓ zoom").to_owned(),
            false => tr!("left and right arrows pan, up and down zoom").to_owned(),
        };
        let mut and = |clause: &str| {
            said.push_str(", ");
            said.push_str(clause);
        };
        and(home);
        if self.cursors.is_some() {
            and(tr!("Enter places a cursor"));
            step.into_iter().for_each(&mut and);
            and(tr!("Esc clears"));
        } else if self.items_on_enter {
            and(tr!("Enter selects the item in the middle"));
        }
        said
    }

    /// The hint, until it has been up long enough, over the middle of the rows in ink, the page's
    /// ground in its words, as the web view's: fading in and out over an ease unless `motion` is off.
    fn paint_hint(&self, ui: &Ui, layout: &Layout, memory: &mut Memory, time: f64) {
        memory.hint.take_if(|h| time >= h.until);
        if let Some(hint) = &memory.hint {
            self.paint_hint_over(ui, layout.plot, layout.rect, hint, time);
        }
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

    /// Where the Live toggle sits: at the time axis's right end, one size whichever its state. A graph
    /// with a strip has Follow at that one's end instead, or how long nothing has come.
    fn live_rect(&self, ui: &Ui, layout: &Layout) -> Rect {
        if let Some(at) = self.ahead(ui, layout) {
            return at;
        }
        let p = self.palette;
        let word = ui
            .painter()
            .layout_no_wrap(of(LIVE).into(), p.labels.clone(), p.ink);
        let size = word.size() + 2.0 * LIVE_PAD;
        let axis = layout.axis;
        Rect::from_min_size(
            pos2(axis.right() - size.x - 1.0, axis.center().y - size.y / 2.0),
            size,
        )
    }

    /// The Live toggle, while the recording is being written: a click, or Space or Enter while it
    /// has the focus, stops following at the window drawn, or follows again at its span.
    fn live_toggle(
        &mut self,
        ui: &Ui,
        id: egui::Id,
        rect: Rect,
        view: &View,
        extent: Option<&Range<i64>>,
    ) {
        if self.say_quiet(ui, id, rect) {
            return;
        }
        let following = matches!(self.state.window, Window::Follow { .. });
        let (word, says) = self.live_words(following);
        let mut response = ui.interact(rect, id.with("live"), Sense::click());
        response.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, following, word));
        if let Some(says) = says {
            response = response.on_hover_text(says);
        }
        if response.clicked() {
            let w = &view.window;
            self.state.window = match following {
                true => Window::At(w.clone()),
                false => self.followed(w, extent),
            };
        }
    }

    /// The toggle as the window is now: filled in ink while it follows, outlined while not, with
    /// an ink ring while it has the focus.
    fn paint_live(&self, ui: &Ui, id: egui::Id, rect: Rect, lies: Option<&overview::Lies>) {
        if self.overview.is_some() {
            return self.paint_ahead(ui, Some(id), rect, lies);
        }
        let p = self.palette;
        let following = matches!(self.state.window, Window::Follow { .. });
        let (fill, text) = match following {
            true => (p.ink, p.surface),
            false => (p.surface, p.ink),
        };
        let painter = ui.painter();
        painter.rect(rect, 3.0, fill, Stroke::new(1.0, p.ink), StrokeKind::Inside);
        let word = painter.layout_no_wrap(of(LIVE).into(), p.labels.clone(), text);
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

/// Takes what a drag of the cursors holds to the pointer, and lets go of it with the press. A
/// second finger puts back both where the drag sets them, and pans from the host's `window` from
/// then on. Whether it has set a stretch.
fn drag_on(
    cursors: &mut Cursors,
    ui: &Ui,
    (view, layout, viewer): (&View, &Layout, &Viewer),
    channels: (&[usize], &[usize]),
    window: Window,
    memory: &mut Memory,
) -> bool {
    let (at, fingers) = ui.input(|i| (i.pointer.interact_pos(), i.multi_touch().is_some()));
    if fingers && cursors.sets_both() {
        cursors.put_back();
        memory.drag = Some(Drag::Pan { from: window });
        return false;
    }
    // Where it was let go too: its last move may come in the same frame.
    if let Some(p) = at {
        cursors.drag(p, view, layout, channels, viewer);
    }
    let set = cursors.sets_both() && cursors.ticks()[1].is_some();
    if set {
        ui.data_mut(|d| d.insert_temp(axis_dragged_id(), true));
    }
    if memory.drag != Some(Drag::Cursor) {
        cursors.let_go();
    }
    set
}

/// Whether `p` is on the plot's rows or the room under them.
fn on_plot(p: Pos2, frame: &Frame) -> bool {
    frame.layout.plotted(p) || frame.under.is_some_and(|u| u.rect.contains(p))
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

/// Whether the graph with id `id` takes the click at `at`, on what lies over it, as one of its own: it
/// does while the note being written has no place, and draws this frame again. The second click of a
/// double click that placed it is taken too, and does nothing.
#[cfg(feature = "decode")]
pub(crate) fn click(ctx: &egui::Context, id: egui::Id, at: Pos2) -> bool {
    let mut memory = ctx.data(|d| d.get_temp::<Memory>(id)).unwrap_or_default();
    if memory.spent(ctx) {
        return true;
    }
    let takes = memory.nowhere;
    memory.clicked = takes.then_some(at);
    memory.placed = false;
    ctx.data_mut(|d| d.insert_temp(id, memory));
    if takes {
        ctx.request_discard("a click on a decoded row is the plot's");
        ctx.request_repaint();
    }
    takes
}

/// The graph with id `id` says `text` over its rows for `secs`, from its next frame.
pub(crate) fn say(ctx: &egui::Context, id: egui::Id, text: &str, secs: f64) {
    let time = ctx.input(|i| i.time);
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Memory>(id).hint = Some(Hint::said(text, time, secs));
    });
    ctx.request_repaint();
}
