//! What the host keeps between frames: the window on screen, the value range, the rows' heights.

use std::collections::BTreeMap;
use std::fmt;
use std::ops::Range;

use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::shape::{ChannelShape, on_source_ticks};

use crate::met::{EdgeOf, Met};
use crate::two_clocks::Lie;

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
    /// With `Graph::names_column`, the channel whose scale stands at the right of an overlaid row whose
    /// traces have one each, by the overlay's first channel, which has its own beside the row. The
    /// second trace shown without one. A press on a name sets it.
    pub overlay_right: BTreeMap<usize, usize>,
    /// Heights the reader set for the rows of pulse lengths, held to 24 to 400, by channel.
    pub length_heights: BTreeMap<usize, f32>,
    /// The focused note in the lane of notes, by annotation id: drawn in ink and its bounds ruled
    /// across the rows. A click on a note sets it; a host may too.
    pub note: Option<String>,
    /// The window was gone to (`ViewState::go`), and not yet drawn.
    pub(crate) goes: bool,
}

impl Default for ViewState {
    /// The whole recording, following its end.
    fn default() -> Self {
        Self {
            window: Window::Follow { span: i64::MAX },
            y: Y::Fit,
            heights: BTreeMap::new(),
            overlay_heights: BTreeMap::new(),
            overlay_right: BTreeMap::new(),
            length_heights: BTreeMap::new(),
            note: None,
            goes: false,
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
    /// Shows `window`, and has the graph ease there from what it shows as a zoom step does. One set in
    /// `ViewState::window` is drawn at once.
    pub fn go(&mut self, window: Range<i64>) {
        (self.window, self.goes) = (Window::At(window), true);
    }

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
    /// The channels that lie as another does, each with that one.
    follows: Keyed<usize>,
    groups: Vec<(String, Vec<usize>)>,
    aligns: Keyed<i64>,
    /// The groups held, and how each is stretched.
    clocks: Keyed<Clock>,
    /// The stretch the recording shown has each group's ticks at already, 1 where none is given.
    read: Keyed<Ratio>,
    /// Each channel's step, by index: the axis ticks one tick of its source spans.
    steps: Vec<Ratio>,
    /// The channels that Save leaves out.
    left_out: Vec<usize>,
    /// The edges that met as each group was let go of, and how far apart its stretch's rounding left
    /// them.
    mets: Keyed<(Met, i64)>,
}

/// How a group is held whose clock doesn't run as the others' do (`ShapeState::hold`): dragged anywhere
/// but where it's held, it stretches about that place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clock {
    /// How many times as long its ticks are on the axis as its clock says.
    pub stretch: Ratio,
    /// Where it is held, by its own tick, and after that the tick it was stretched at last.
    pub pins: Vec<i64>,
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
    /// Channel `channel`'s move, in ticks; 0 where it has none. One that follows another has that one's
    /// (`set_follows`).
    pub fn offset(&self, channel: usize) -> i64 {
        self.offsets.get(self.led(channel)).copied().unwrap_or(0)
    }

    /// Has channels move with others and keep the same span, each given with the one it follows, which
    /// may follow another in its turn: a channel worked out from others lies as the first of them
    /// does. Such a channel has no grip, and `set_offset` and `set_keep` leave it as it is.
    pub fn set_follows(&mut self, follows: impl IntoIterator<Item = (usize, usize)>) {
        let follows: BTreeMap<usize, usize> = follows.into_iter().collect();
        self.follows = Keyed::default();
        for &channel in follows.keys() {
            // As many steps as there are channels that follow, should they follow each other round.
            let led =
                (0..follows.len()).fold(channel, |c, _| follows.get(&c).copied().unwrap_or(c));
            if led != channel {
                self.follows.insert(channel, led);
            }
        }
    }

    /// The channels that Save leaves out: a note that is on others too goes by those.
    pub fn set_left_out(&mut self, channels: Vec<usize>) {
        self.left_out = channels;
    }

    pub(crate) fn is_left_out(&self, channel: usize) -> bool {
        self.left_out.contains(&channel)
    }

    pub(crate) fn is_led(&self, channel: usize) -> bool {
        self.follows.get(channel).is_some()
    }

    /// The channel whose own move and span are `channel`'s: itself where it follows none.
    fn led(&self, channel: usize) -> usize {
        self.follows.get(channel).copied().unwrap_or(channel)
    }

    /// `channels` with those that follow one of them, in order.
    fn with_led(&self, mut channels: Vec<usize>) -> Vec<usize> {
        let of = self
            .follows
            .0
            .iter()
            .filter(|(_, led)| channels.contains(led));
        channels.extend(of.map(|f| f.0).collect::<Vec<_>>());
        channels.sort_unstable();
        channels.dedup();
        channels
    }

    /// Moves channel `channel` by `ticks` from where the recording has it, in place of the move
    /// it had, landed on whole ticks of its source (`landed`); 0 leaves it where the recording has
    /// it.
    pub fn set_offset(&mut self, channel: usize, ticks: i64) {
        if self.is_led(channel) {
            return;
        }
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
        self.keeps.get(self.led(channel)).cloned()
    }

    /// Keeps `keep` of channel `channel`'s own data, in its own ticks, as given; None keeps all of
    /// it.
    pub fn set_keep(&mut self, channel: usize, keep: Option<Range<i64>>) {
        if self.is_led(channel) {
            return;
        }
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
        self.clocks.0.retain(|&(g, _)| g < groups.len());
        self.read.0.retain(|&(g, _)| g < groups.len());
        self.mets.0.retain(|&(g, _)| g < groups.len());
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

    /// How group `group` is held; None where it isn't.
    pub fn clock(&self, group: usize) -> Option<&Clock> {
        self.clocks.get(group)
    }

    /// Holds group `group` as `clock` says; None lets go of it, its ticks as long as its clock says
    /// they are and its alignment as it is. A group past the last takes none.
    pub fn set_clock(&mut self, group: usize, clock: Option<Clock>) {
        match clock {
            Some(clock) if group < self.groups.len() => self.clocks.insert(group, clock),
            _ => self.clocks.remove(group),
        }
    }

    /// Holds group `group` at the axis tick `at`; or where it is held, lets go of it, and the place it
    /// was held at stays where it is.
    pub fn hold(&mut self, group: usize, at: i64) {
        let lie = self.lie(group);
        let Some(&pin) = self.clock(group).and_then(|c| c.pins.first()) else {
            let (stretch, pins) = (lie.stretch, vec![lie.tick(at)]);
            return self.set_clock(group, Some(Clock { stretch, pins }));
        };
        self.set_clock(group, None);
        self.set_align(group, lie.alike(pin).align);
    }

    /// Where group `group`'s ticks lie on the axis, each as long as its own clock says it is.
    pub fn lie(&self, group: usize) -> Lie {
        Lie {
            align: self.align(group),
            stretch: self.clock(group).map_or(Ratio::ONE, |c| c.stretch),
        }
    }

    /// The edges that met as a drag let go of group `group`, for as long as they lie on each other:
    /// until either's channel or group is moved.
    pub fn met(&self, group: usize) -> Option<&Met> {
        let (met, apart) = self.mets.get(group)?;
        (self.between(met) == *apart).then_some(met)
    }

    /// Group `group` lies where the edges of `met` do; None where a drag put none of its own on
    /// another's. A group past the last takes none.
    pub fn set_met(&mut self, group: usize, met: Option<Met>) {
        match met {
            Some(met) if group < self.groups.len() => {
                self.mets.insert(group, (met, self.between(&met)));
            }
            _ => self.mets.remove(group),
        }
    }

    /// Forgets the edges that met and lie on each other no more, so that they don't meet again where
    /// they are put back.
    pub(crate) fn part(&mut self) {
        let parted = |g: &usize| self.met(*g).is_none();
        for g in self.mets.keys().filter(parted).collect::<Vec<_>>() {
            self.mets.remove(g);
        }
    }

    /// How far apart the two edges of `met` lie.
    fn between(&self, met: &Met) -> i64 {
        let at = |e: EdgeOf| self.placing(e.channel).place(e.tick);
        at(met.moved).saturating_sub(at(met.onto))
    }

    /// Where the ticks of channel `channel`, each as long as its own clock says, lie on the axis.
    pub fn placing(&self, channel: usize) -> Lie {
        let group = self.group_of(channel);
        Lie {
            align: self.moved(channel),
            stretch: group.map_or(Ratio::ONE, |g| self.lie(g).stretch),
        }
    }

    /// The recording shown has group `group`'s ticks `stretch` times as long as its clock says: a merge
    /// made with that stretch. While the group's clock has another one, its rows are drawn from what
    /// was read, stretched to where they lie; the host then gives a recording with that stretch.
    pub fn set_read(&mut self, group: usize, stretch: Ratio) {
        match stretch {
            _ if group >= self.groups.len() => {}
            Ratio::ONE => self.read.remove(group),
            _ => self.read.insert(group, stretch),
        }
    }

    /// Whether the recording shown has every group's ticks as long as its clock is held to have them.
    pub fn is_read(&self) -> bool {
        (0..self.groups.len()).all(|g| self.lie(g).stretch == self.read_stretch(g))
    }

    /// Where the ticks of channel `channel`, each as long as its own clock says, lie in the recording
    /// shown.
    pub fn read(&self, channel: usize) -> Lie {
        let group = self.group_of(channel);
        Lie {
            align: 0,
            stretch: group.map_or(Ratio::ONE, |g| self.read_stretch(g)),
        }
    }

    fn read_stretch(&self, group: usize) -> Ratio {
        self.read.get(group).copied().unwrap_or(Ratio::ONE)
    }

    /// Group `of`'s stretch as it's held and as the recording shown has it, where they differ.
    fn apart(&self, of: Option<usize>) -> Option<(Ratio, Ratio)> {
        let (held, read) = (self.lie(of?).stretch, self.read_stretch(of?));
        (held != read).then_some((held, read))
    }

    /// By how much longer channel `channel`'s ticks are to be than the recording shown has them: 0
    /// where it has them right.
    pub(crate) fn longer(&self, channel: usize) -> f64 {
        self.longer_by(self.group_of(channel))
    }

    /// `longer` of the channels of `group`.
    pub(crate) fn longer_by(&self, group: Option<usize>) -> f64 {
        let Some((held, read)) = self.apart(group) else {
            return 0.0;
        };
        let of = |a: u64, b: u64| i128::from(a) * i128::from(b);
        let whole = of(held.den(), read.num());
        (of(held.num(), read.den()) - whole) as f64 / whole as f64
    }

    /// Where tick `t` of channel `channel` as the recording shown has it lies on the axis, moved and
    /// stretched.
    pub(crate) fn onto(&self, channel: usize, t: i64) -> i64 {
        let align = self.moved(channel);
        let Some((stretch, read)) = self.apart(self.group_of(channel)) else {
            return t.saturating_add(align);
        };
        let own = Lie {
            align: 0,
            stretch: read,
        }
        .tick(t);
        Lie { align, stretch }.place(own)
    }

    /// The first tick of channel `channel`, as the recording shown has it, that lies at axis tick `t` or
    /// later: `onto` undone.
    pub(crate) fn back(&self, channel: usize, t: i64) -> i64 {
        let align = self.moved(channel);
        let Some((stretch, read)) = self.apart(self.group_of(channel)) else {
            return t.saturating_sub(align);
        };
        let own = Lie { align, stretch }.tick(t);
        Lie {
            align: 0,
            stretch: read,
        }
        .place(own)
    }

    /// Every channel moved, by index, with its whole move: its own and its group's alignment.
    pub fn moves(&self) -> Vec<(usize, i64)> {
        let aligned = (self.aligns.keys()).flat_map(|g| self.groups.get(g).map(|(_, c)| c));
        let channels = (self.offsets.keys()).chain(aligned.flatten().copied());
        (self.with_led(channels.collect()).into_iter())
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
        (self.with_led(channels).into_iter())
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

    /// Every channel where the recording has it, each kept whole, and every group unaligned and held
    /// nowhere. The groups stay.
    pub fn clear(&mut self) {
        self.offsets.0.clear();
        self.keeps.0.clear();
        self.aligns.0.clear();
        self.clocks.0.clear();
        self.mets.0.clear();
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
        (self.with_led(self.keeps.keys().collect()).into_iter())
            .filter_map(|c| {
                let keep = self.keep(c)?;
                Some((c, self.onto(c, keep.start)..self.onto(c, keep.end)))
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

    /// Whether `resolve` gives times of something: a followed window has none to press at while there
    /// is neither data nor a now.
    pub(crate) fn timed(&self, extent: Option<&Range<i64>>, now: Option<i64>) -> bool {
        matches!(self, Self::At(_)) || extent.is_some() || now.is_some()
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
