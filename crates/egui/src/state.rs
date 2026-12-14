//! What the host keeps between frames: the window on screen, the value range, the selection.

use std::collections::BTreeMap;
use std::ops::Range;

/// The time on screen, in ticks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Window {
    /// The last `span` ticks, moving with the recording's end, or with the host's now where that
    /// is later: `span` wide from the start, its part before the recording empty, so data enters
    /// from the right. `span` `i64::MAX` follows the whole recording, from its start.
    Follow {
        span: i64,
    },
    At(Range<i64>),
}

/// The trace's value range, in its unit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Y {
    /// What the window shows, with zero where the graph includes it, and a margin.
    Fit,
    Fixed {
        low: f64,
        high: f64,
    },
}

/// The view a host keeps for a `Graph`. The graph's gestures change it, and so may the host. A
/// host builds one with `default` and sets its fields:
///
/// ```
/// # use escapement_tickwave_egui::{ViewState, Window};
/// let mut state = ViewState::default();
/// state.window = Window::At(0..1_000);
/// ```
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ViewState {
    pub window: Window,
    pub y: Y,
    pub selection: Option<Range<i64>>,
    /// A drag selects rather than pans.
    pub select_mode: bool,
    /// Row heights the reader set, in points, by channel; a row without one takes its kind's.
    /// A lane's is held to 24 to 400; a trace's, at least 40, is its share of what the traces
    /// fill, in proportion to the others'. One for a channel the graph draws no row for is
    /// passed over.
    pub heights: BTreeMap<usize, f32>,
    /// Row heights the reader set for overlaid rows, as `heights`, by the first channel in each
    /// overlay's list of traces, whichever of them a graph shows. An overlaid row is at least as
    /// tall as its names column needs.
    pub overlay_heights: BTreeMap<usize, f32>,
    /// The focused note in the lane of notes, by annotation id: drawn in ink and its bounds ruled
    /// across the rows. A click on a note sets it; a host may too.
    pub note: Option<String>,
}

impl Default for ViewState {
    /// The whole recording, following its end.
    fn default() -> Self {
        Self {
            window: Window::Follow { span: i64::MAX },
            y: Y::Fit,
            selection: None,
            select_mode: false,
            heights: BTreeMap::new(),
            overlay_heights: BTreeMap::new(),
            note: None,
        }
    }
}

/// Where a row's height is kept: a channel's row's by its channel in `ViewState::heights`, an
/// overlaid row's by its overlay's first channel in `overlay_heights`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kept {
    Channel(usize),
    Overlay(usize),
}

impl ViewState {
    fn kept(&mut self, k: Kept) -> (&mut BTreeMap<usize, f32>, usize) {
        match k {
            Kept::Channel(c) => (&mut self.heights, c),
            Kept::Overlay(c) => (&mut self.overlay_heights, c),
        }
    }

    /// The height the reader set for the row `k` keeps, if any.
    pub(crate) fn height(&self, k: Kept) -> Option<f32> {
        match k {
            Kept::Channel(c) => self.heights.get(&c).copied(),
            Kept::Overlay(c) => self.overlay_heights.get(&c).copied(),
        }
    }

    pub(crate) fn set_height(&mut self, k: Kept, h: f32) {
        let (heights, key) = self.kept(k);
        heights.insert(key, h);
    }

    pub(crate) fn unset_height(&mut self, k: Kept) {
        let (heights, key) = self.kept(k);
        heights.remove(&key);
    }
}

/// The shape a host keeps for a `Graph` that shapes its rows (`Graph::shaping`), as it keeps a
/// `ViewState`: each channel's move along the axis, in ticks, later where positive, and the span of
/// its own data it keeps, in its own ticks before the move. The graph draws each row at its move
/// and fades the parts outside its kept span; the host sets both, and so may the graph.
///
/// ```
/// # use escapement_tickwave_egui::ShapeState;
/// let mut shape = ShapeState::default();
/// shape.set_offset(3, -1_500);
/// shape.set_keep(3, Some(2_000..9_000));
/// assert_eq!(shape.moves(), [(3, -1_500)]);
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ShapeState {
    offsets: BTreeMap<usize, i64>,
    keeps: BTreeMap<usize, Range<i64>>,
}

impl ShapeState {
    /// Channel `channel`'s move, in ticks; 0 where it has none.
    pub fn offset(&self, channel: usize) -> i64 {
        self.offsets.get(&channel).copied().unwrap_or(0)
    }

    /// Moves channel `channel` by `ticks` from where the recording has it, in place of the move
    /// it had; 0 leaves it where the recording has it.
    pub fn set_offset(&mut self, channel: usize, ticks: i64) {
        match ticks {
            0 => self.offsets.remove(&channel),
            _ => self.offsets.insert(channel, ticks),
        };
    }

    /// The span of channel `channel`'s own data it keeps, in its own ticks; None keeps all of it.
    pub fn keep(&self, channel: usize) -> Option<Range<i64>> {
        self.keeps.get(&channel).cloned()
    }

    /// Keeps `keep` of channel `channel`'s own data, in its own ticks, as given; None keeps all of
    /// it.
    pub fn set_keep(&mut self, channel: usize, keep: Option<Range<i64>>) {
        match keep {
            Some(k) => self.keeps.insert(channel, k),
            None => self.keeps.remove(&channel),
        };
    }

    /// Every channel moved, by index, with its move.
    pub fn moves(&self) -> Vec<(usize, i64)> {
        self.offsets.iter().map(|(&c, &d)| (c, d)).collect()
    }

    /// Every channel where the recording has it, each kept whole.
    pub fn clear(&mut self) {
        self.offsets.clear();
        self.keeps.clear();
    }

    /// Each channel's kept span where its row shows it: moved with the channel.
    pub(crate) fn kept(&self) -> Vec<(usize, Range<i64>)> {
        (self.keeps.iter())
            .map(|(&c, k)| {
                let d = self.offset(c);
                (c, k.start.saturating_add(d)..k.end.saturating_add(d))
            })
            .collect()
    }
}

impl Window {
    /// The ticks on screen given the recording's extent and the host's now, at least one wide. A
    /// followed window ends at the later of the extent's end and now, or at tick 0 before any
    /// data and with no now, and starts `span` before that. The whole recording followed starts
    /// at the extent's start, or at tick 0 before any data.
    pub fn resolve(&self, extent: Option<&Range<i64>>, now: Option<i64>) -> Range<i64> {
        match self {
            Self::At(r) => r.start..r.end.max(r.start.saturating_add(1)),
            Self::Follow { span: i64::MAX } => {
                let (start, end) = match (extent, now) {
                    (Some(e), now) => (e.start, now.map_or(e.end, |n| n.max(e.end))),
                    (None, Some(n)) => (0, n),
                    (None, None) => return 0..i64::MAX,
                };
                start..end.max(start + 1)
            }
            Self::Follow { span } => {
                let end = match (extent, now) {
                    (Some(e), now) => now.map_or(e.end, |n| n.max(e.end)),
                    (None, now) => now.unwrap_or(0),
                };
                end.saturating_sub((*span).max(1))..end
            }
        }
    }
}
