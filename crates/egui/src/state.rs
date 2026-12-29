//! What the host keeps between frames: the window on screen, the value range, the rows' heights.

use std::collections::BTreeMap;
use std::fmt;
use std::ops::Range;

use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::shape::{ChannelShape, on_source_ticks};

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
    /// The channel's least to greatest value over the whole recording, rounded out, with zero where
    /// the graph includes it: the same whatever the window shows. It grows with a recording being
    /// written.
    Whole,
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
    /// Row heights the reader set, in points, by channel; a row without one takes its kind's.
    /// A lane's is held to 24 to 400; a trace's, at least 40, is its share of what the traces
    /// fill, in proportion to the others'. One for a channel the graph draws no row for is
    /// passed over.
    pub heights: BTreeMap<usize, f32>,
    /// Row heights the reader set for overlaid rows, as `heights`, by the first channel in each
    /// overlay's list of traces, whichever of them a graph shows. An overlaid row is at least as
    /// tall as its names column needs.
    pub overlay_heights: BTreeMap<usize, f32>,
    /// Heights the reader set for the rows of pulse lengths, held to 24 to 400, by channel.
    pub length_heights: BTreeMap<usize, f32>,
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
            heights: BTreeMap::new(),
            overlay_heights: BTreeMap::new(),
            length_heights: BTreeMap::new(),
            note: None,
        }
    }
}

/// Where a row's height is kept: a channel's row's by its channel in `ViewState::heights`, an
/// overlaid row's by its overlay's first channel in `overlay_heights`, a row of pulse lengths' by
/// its channel in `length_heights`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kept {
    Channel(usize),
    Overlay(usize),
    Lengths(usize),
}

impl ViewState {
    fn kept(&mut self, k: Kept) -> (&mut BTreeMap<usize, f32>, usize) {
        match k {
            Kept::Channel(c) => (&mut self.heights, c),
            Kept::Overlay(c) => (&mut self.overlay_heights, c),
            Kept::Lengths(c) => (&mut self.length_heights, c),
        }
    }

    /// Every height the reader set, to compare.
    pub(crate) fn heights_kept(&self) -> [BTreeMap<usize, f32>; 3] {
        [&self.heights, &self.overlay_heights, &self.length_heights].map(Clone::clone)
    }

    /// The height the reader set for the row `k` keeps, if any.
    pub(crate) fn height(&self, k: Kept) -> Option<f32> {
        match k {
            Kept::Channel(c) => self.heights.get(&c).copied(),
            Kept::Overlay(c) => self.overlay_heights.get(&c).copied(),
            Kept::Lengths(c) => self.length_heights.get(&c).copied(),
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
/// its own data it keeps, in its own ticks before the move. Channels may move together in groups,
/// each one input of a merge: a group's alignment moves every channel of it on top of its own
/// move. In a merge a channel's own move lands on whole ticks of its source, as Save writes it,
/// where the host gives each channel's step (`set_steps`); an alignment takes any merged tick. The
/// graph draws each row at its whole move and fades the parts outside its kept span; the host sets
/// all of these, and so may the graph.
///
/// ```
/// # use escapement_tickwave_egui::ShapeState;
/// let mut shape = ShapeState::default();
/// shape.set_offset(3, -1_500);
/// shape.set_keep(3, Some(2_000..9_000));
/// assert_eq!(shape.moves(), [(3, -1_500)]);
/// shape.set_groups(vec![("energy".into(), vec![3, 4])]);
/// shape.set_align(0, 500);
/// assert_eq!(shape.moves(), [(3, -1_000), (4, 500)]);
/// let trimmed = &shape.shaped()[0];
/// assert_eq!((trimmed.by, trimmed.keep.clone()), (-1_000, Some(2_000..9_000)));
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ShapeState {
    offsets: Keyed<i64>,
    keeps: Keyed<Range<i64>>,
    groups: Vec<(String, Vec<usize>)>,
    aligns: Keyed<i64>,
    /// Each channel's step, by index: the axis ticks one tick of its source spans.
    steps: Vec<Ratio>,
}

/// Values by channel or group, in key order: a shape holds a handful, so a sorted list does
/// what a map would.
#[derive(Clone, PartialEq, Eq)]
struct Keyed<T>(Vec<(usize, T)>);

impl<T> Default for Keyed<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T: fmt::Debug> fmt::Debug for Keyed<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map()
            .entries(self.0.iter().map(|(k, v)| (k, v)))
            .finish()
    }
}

impl<T> Keyed<T> {
    fn get(&self, key: usize) -> Option<&T> {
        let at = self.0.binary_search_by_key(&key, |e| e.0).ok()?;
        Some(&self.0[at].1)
    }

    fn insert(&mut self, key: usize, value: T) {
        match self.0.binary_search_by_key(&key, |e| e.0) {
            Ok(at) => self.0[at].1 = value,
            Err(at) => self.0.insert(at, (key, value)),
        }
    }

    fn remove(&mut self, key: usize) {
        if let Ok(at) = self.0.binary_search_by_key(&key, |e| e.0) {
            self.0.remove(at);
        }
    }

    fn keys(&self) -> impl Iterator<Item = usize> + '_ {
        self.0.iter().map(|e| e.0)
    }
}

impl ShapeState {
    /// Channel `channel`'s move, in ticks; 0 where it has none.
    pub fn offset(&self, channel: usize) -> i64 {
        self.offsets.get(channel).copied().unwrap_or(0)
    }

    /// Moves channel `channel` by `ticks` from where the recording has it, in place of the move
    /// it had, landed on whole ticks of its source (`landed`); 0 leaves it where the recording has
    /// it.
    pub fn set_offset(&mut self, channel: usize, ticks: i64) {
        match self.landed(channel, ticks) {
            0 => self.offsets.remove(channel),
            ticks => self.offsets.insert(channel, ticks),
        }
    }

    /// Each channel's step, by index: the axis ticks one tick of its source spans, its source's
    /// `m`. A channel's own move lands on whole ticks of its source; one past the last, or with
    /// none given, ticks with the axis.
    pub fn set_steps(&mut self, steps: Vec<Ratio>) {
        self.steps = steps;
    }

    /// Channel `channel`'s step (`set_steps`): 1 where none is given.
    pub fn step(&self, channel: usize) -> Ratio {
        self.steps.get(channel).copied().unwrap_or(Ratio::ONE)
    }

    /// Where an own move of channel `channel` by `ticks` lands: on whole ticks of its source, as
    /// Save rounds a move (`shape::on_source_ticks`).
    pub fn landed(&self, channel: usize, ticks: i64) -> i64 {
        on_source_ticks(ticks, self.step(channel))
    }

    /// The span of channel `channel`'s own data it keeps, in its own ticks; None keeps all of it.
    pub fn keep(&self, channel: usize) -> Option<Range<i64>> {
        self.keeps.get(channel).cloned()
    }

    /// Keeps `keep` of channel `channel`'s own data, in its own ticks, as given; None keeps all of
    /// it.
    pub fn set_keep(&mut self, channel: usize, keep: Option<Range<i64>>) {
        match keep {
            Some(k) => self.keeps.insert(channel, k),
            None => self.keeps.remove(channel),
        }
    }

    /// Channels that move together, each group under a head band with its name: one input of a
    /// merge. A channel in no group has no head. An alignment stays with its group's place in the
    /// list; one past the last goes.
    pub fn set_groups(&mut self, groups: Vec<(String, Vec<usize>)>) {
        self.aligns.0.retain(|&(g, _)| g < groups.len());
        self.groups = groups;
    }

    /// The groups, each a name and its channels by index.
    pub fn groups(&self) -> &[(String, Vec<usize>)] {
        &self.groups
    }

    /// Group `group`'s alignment, in ticks, later where positive: every channel of it moves by
    /// this on top of its own move. 0 where it has none.
    pub fn align(&self, group: usize) -> i64 {
        self.aligns.get(group).copied().unwrap_or(0)
    }

    /// Aligns group `group` by `ticks`, in place of the alignment it had; 0 leaves it where the
    /// recording has it. A group past the last takes none.
    pub fn set_align(&mut self, group: usize, ticks: i64) {
        match ticks {
            _ if group >= self.groups.len() => {}
            0 => self.aligns.remove(group),
            _ => self.aligns.insert(group, ticks),
        }
    }

    /// Every channel moved, by index, with its whole move: its own and its group's alignment.
    pub fn moves(&self) -> Vec<(usize, i64)> {
        let aligned = (self.aligns.keys()).flat_map(|g| self.groups.get(g).map(|(_, c)| c));
        let mut channels: Vec<usize> = (self.offsets.keys())
            .chain(aligned.flatten().copied())
            .collect();
        channels.sort_unstable();
        channels.dedup();
        (channels.into_iter())
            .map(|c| (c, self.moved(c)))
            .filter(|&(_, d)| d != 0)
            .collect()
    }

    /// Every channel moved or trimmed, by index, as `Recording::shaped` reads it: its whole move
    /// (`moves`) and the span it keeps.
    pub fn shaped(&self) -> Vec<ChannelShape> {
        let moves = self.moves();
        let mut channels: Vec<usize> = moves.iter().map(|m| m.0).collect();
        channels.extend(self.keeps.keys());
        channels.sort_unstable();
        channels.dedup();
        (channels.into_iter())
            .map(|channel| ChannelShape {
                channel,
                by: self.moved(channel),
                keep: self.keep(channel),
            })
            .collect()
    }

    /// Whether any channel is trimmed.
    pub(crate) fn trims(&self) -> bool {
        !self.keeps.0.is_empty()
    }

    /// Every channel where the recording has it, each kept whole, and every group unaligned. The
    /// groups stay.
    pub fn clear(&mut self) {
        self.offsets.0.clear();
        self.keeps.0.clear();
        self.aligns.0.clear();
    }

    /// The group channel `channel` is in: the first that lists it.
    pub(crate) fn group_of(&self, channel: usize) -> Option<usize> {
        (self.groups.iter()).position(|(_, channels)| channels.contains(&channel))
    }

    /// Channel `channel`'s whole move: its own and its group's alignment.
    pub(crate) fn moved(&self, channel: usize) -> i64 {
        let align = self.group_of(channel).map_or(0, |g| self.align(g));
        self.offset(channel).saturating_add(align)
    }

    /// Each channel's kept span where its row shows it: moved with the channel.
    pub(crate) fn kept(&self) -> Vec<(usize, Range<i64>)> {
        (self.keeps.0.iter())
            .map(|&(c, ref k)| {
                let d = self.moved(c);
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

/// Which way `Decode::step` goes from the selected decoded item.
#[cfg(feature = "decode")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Previous,
    Next,
}

#[cfg(feature = "decode")]
impl Step {
    pub(crate) fn index(self) -> usize {
        match self {
            Step::Previous => 0,
            Step::Next => 1,
        }
    }

    pub(crate) fn word(self) -> &'static str {
        match self {
            Step::Previous => "previous",
            Step::Next => "next",
        }
    }
}
