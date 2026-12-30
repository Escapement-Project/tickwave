//! What a graph that shapes its rows lays over them (`Graph::shaping`), as the web view's shaping
//! editor does: each row's grip in the names column, which moves its channel in time and its row
//! among the rows, a bar at each end of its channel's kept span, which trims it, and a head band
//! with its group's name above each group's rows, whose grip moves the whole group.

use std::ops::Range;

use egui::{
    Align2, CursorIcon, Id, Key, PointerButton, Pos2, Rect, Response, Sense, Stroke, StrokeKind,
    Ui, WidgetInfo, pos2, vec2,
};
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::readouts::format_interval;
use escapement_tickwave_view::shape::{held_keep, key_step, snap};
use escapement_tickwave_view::{ChannelKind, Drawn};

use super::clocks::{Stretched, held_label};
use super::{Frame, Graph, Memory, ShapeChange, ShapeState};
use crate::grip;
use crate::keyboard;
use crate::keys::{self, KEYS};
use crate::layout::{Head, Layout, View, shown_name};
use crate::rows::Row;
use crate::two_clocks::Lie;
use crate::viewer::{Facts, Held};

/// A grip's width, at the names column's left, as the web view's `GRIP_PX`.
pub(super) const GRIP: f32 = grip::DOTS;
/// How near another row's edge a grip, or its own row's edge a bar, lands on it, in points, as
/// the web view's `SNAP_PX`.
const SNAP: f64 = 6.0;
/// How far the pointer goes from where it took hold of a row's grip before that says what it does, in
/// points, as the web view's `SETS_OFF_PX`.
const SETS_OFF: f32 = 4.0;
/// How near another group's edge a group's grip let go of lands it, in points, as the web view's
/// `RELEASE_SNAP_PX`.
const RELEASE_SNAP: f64 = 24.0;
/// How near the plot's edge a group's grip held scrolls the window that way, in points, as the
/// web view's `EDGE_PX`.
const EDGE: f32 = 8.0;
/// The longest frame an edge scroll moves the window for, in seconds: a frame late moves it no
/// further than this, as the web view's.
const EDGE_FRAME: f32 = 0.1;
/// The width a bar takes the pointer over, outside what its channel keeps, so a press on the data
/// is the plot's; the plot leaves as much at its right end for the bars there.
pub(super) const BAR: f32 = 8.0;
/// The opacity of a bar's line while nothing points at it and it hasn't the keys' focus, as the
/// web view's.
const BAR_REST: f32 = 0.55;
/// Where a group's alignment is said, from the pointer: right of it and above, as the web view's.
const SAYS_OFF: egui::Vec2 = vec2(14.0, 28.0);
/// The room around those words in their box.
const SAYS_PAD: egui::Vec2 = vec2(6.0, 2.0);

/// A drag under way on a grip or a bar.
#[derive(Clone, Copy, Debug)]
pub(super) enum ShapeDrag {
    /// A grip's: its channel, where the pointer took hold, the channel's move then, and which of the
    /// two it does, once the pointer has set off.
    Grip {
        channel: usize,
        from: Pos2,
        offset: i64,
        does: Option<Grips>,
    },
    /// A bar's: its channel, the end of the kept span it sets, and what the channel kept when it
    /// took hold.
    Bar {
        channel: usize,
        end: End,
        was: Option<(i64, i64)>,
    },
    /// A group's grip's: its group, the tick under the pointer where it took hold, where the group lay
    /// then, whether it has moved it, and whether the pointer has been in the plot since: the grip lies
    /// past its left edge, so a drag left from it isn't held at that edge.
    Head {
        group: usize,
        tick: f64,
        lie: Lie,
        moved: bool,
        been: bool,
    },
}

/// What a drag of a row's grip does: one of them from its start to its end, so that no row that is put
/// elsewhere moves in time with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Grips {
    /// Sideways, it moves the channel in time.
    Time,
    /// Up or down, it moves the row among the others.
    Row,
}

impl Grips {
    /// By the way the pointer set off, `by` from where it took hold; None before it has.
    fn of(by: egui::Vec2) -> Option<Self> {
        let far = by.x.abs().max(by.y.abs()) >= SETS_OFF;
        far.then_some(match by.x.abs() > by.y.abs() {
            true => Self::Time,
            false => Self::Row,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum End {
    Start,
    End,
}

/// What a channel keeps, None for all of it.
pub(super) type Keep = Option<Range<i64>>;

/// Whether a channel holds data of its own, and not another's or some this version can't read.
pub(super) fn own_kind(kind: &ChannelKind) -> bool {
    matches!(kind, ChannelKind::Digital | ChannelKind::Analog)
}

/// What made a trim.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum By {
    /// The bar at an end of a channel's own part.
    Bar(usize, End),
    /// An end of all that is kept, which was at this tick before.
    Kept(End, i64),
    /// Every channel's, to the stretch from A to B.
    Stretch,
}

/// The trim made last. A keep the host has set since, or a move, is past taking back.
#[derive(Clone, Debug)]
pub(super) struct LastTrim {
    by: By,
    /// Each channel trimmed, with what it kept before and what it keeps.
    kept: Vec<(usize, Keep, Keep)>,
    /// The shape's moves as it was made.
    moves: Vec<(usize, i64)>,
}

impl LastTrim {
    pub(super) fn new(by: By, kept: Vec<(usize, Keep, Keep)>, shape: &ShapeState) -> Self {
        let moves = shape.moves();
        Self { by, kept, moves }
    }

    /// As a host hears of it.
    pub(super) fn change(&self) -> ShapeChange {
        match self.by {
            By::Bar(channel, _) => ShapeChange::Trimmed { channel },
            By::Kept(..) | By::Stretch => ShapeChange::TrimmedAll,
        }
    }

    pub(super) fn to_stretch(&self) -> bool {
        self.by == By::Stretch
    }

    pub(super) fn stands(&self, shape: &ShapeState) -> bool {
        (self.kept.iter()).all(|(c, _, now)| shape.keep(*c) == *now) && shape.moves() == self.moves
    }

    /// What its channel kept before it, where the bar at `end` of channel `c` made it.
    fn before(&self, c: usize, end: End) -> Option<Keep> {
        (self.by == By::Bar(c, end)).then(|| self.kept.first().and_then(|(_, was, _)| was.clone()))
    }

    /// Where `end` of all that is kept was before it, and what each channel kept, where that end made
    /// it.
    pub(super) fn before_end(&self, end: End) -> Option<(i64, Vec<(usize, Keep)>)> {
        let By::Kept(by, edge) = self.by else {
            return None;
        };
        let was = self.kept.iter().map(|(c, was, _)| (*c, was.clone()));
        (by == end).then(|| (edge, was.collect()))
    }
}

/// What the grips and bars read of the frame: with the view, the rows' channels from the top,
/// the pointer where it is and where it pressed, whether Alt is held, and whether the keys moved
/// the focus last.
struct ShapeFrame<'f> {
    frame: &'f Frame<'f>,
    id: Id,
    view: &'f View,
    channels: &'f [usize],
    pointer: Option<Pos2>,
    origin: Option<Pos2>,
    alt: bool,
    keyboard: bool,
}

impl<'f> ShapeFrame<'f> {
    fn of(ui: &Ui, frame: &'f Frame<'f>, view: &'f View, channels: &'f [usize]) -> Self {
        let keyboard = keyboard::keyboard_last(ui.ctx());
        ui.input(|i| Self {
            frame,
            id: frame.response.id,
            view,
            channels,
            pointer: i.pointer.interact_pos(),
            origin: i.pointer.press_origin(),
            alt: i.modifiers.alt,
            keyboard,
        })
    }
}

/// What the grips and bars made in a frame.
#[derive(Default)]
struct Made {
    /// The changes to the host's shape, put in once every control has read it.
    edits: Vec<Edit>,
    reordered: Option<ShapeChange>,
    /// Whether a drag holds a grip or a bar.
    dragging: bool,
    controls: Controls,
}

impl Made {
    /// What changed: a row's place before its move, then its trim, then its group's alignment, and
    /// the last edit of a kind.
    fn change(&self) -> Option<ShapeChange> {
        let edits = self.edits.iter().rev().map(|e| match *e {
            Edit::Offset(channel, _) => (0, ShapeChange::Moved { channel }),
            Edit::Keep(channel, _) => (1, ShapeChange::Trimmed { channel }),
            Edit::Align(group, _) | Edit::Stretch(group, _) => (2, ShapeChange::Aligned { group }),
        });
        (self.reordered).or(edits
            .min_by_key(|&(kind, _)| kind)
            .map(|(_, change)| change))
    }
}

/// A row a grip shapes: its place in the rows' order, its channel and its rect.
struct Shaped {
    /// Its place among the rows of channels.
    nth: usize,
    place: usize,
    channel: usize,
    rect: Rect,
}

/// A bar at an end of a channel's kept span where the window shows it: that end, in the
/// channel's own ticks, the x of its line, and the rect it takes the pointer over.
struct Bar {
    end: End,
    own: i64,
    x: f32,
    rect: Rect,
}

/// What the grips and bars draw over the graph once it is drawn: each grip's rect, whether the
/// pointer is on it or drags it, and whether it has the keys' focus; each bar's rect, x, and
/// whether it shows at full ink; and what is said beside the pointer or a bar.
#[derive(Default)]
pub(super) struct Controls {
    grips: Vec<(Rect, bool, bool)>,
    /// The groups', each its whole band, with `Graph::taking`.
    bands: Vec<(Rect, bool, bool)>,
    bars: Vec<(Rect, f32, bool)>,
    says: Option<Says>,
}

/// Words in a box beside a point: a group's alignment beside the pointer that drags its grip, or
/// beside a bar what its channel keeps.
struct Says {
    at: Pos2,
    /// How far over the point the box begins.
    up: f32,
    /// To its left, where there is room.
    before: bool,
    words: String,
}

impl Says {
    fn by_pointer(at: Pos2, words: String) -> Self {
        Self {
            at,
            up: SAYS_OFF.y,
            before: false,
            words,
        }
    }
}

/// A change to the host's shape a frame makes.
enum Edit {
    Offset(usize, i64),
    Keep(usize, Keep),
    Align(usize, i64),
    Stretch(usize, Stretched),
}

impl Edit {
    /// Whether it leaves a group of `shape` elsewhere than it lies. Any other edit is one.
    fn changes(&self, shape: &ShapeState) -> bool {
        match self {
            Self::Align(g, to) => shape.align(*g) != *to,
            Self::Stretch(g, to) => {
                shape.align(*g) != to.align || shape.clock(*g) != Some(&to.clock)
            }
            Self::Offset(..) | Self::Keep(..) => true,
        }
    }
}

/// Where a channel or a recording lies, `moved` ticks from where it was recorded, `step` the ticks
/// one tick of its source spans.
fn moved_words(moved: i64, timebase: Ratio, step: Ratio) -> String {
    match moved {
        0 => "where it was recorded".to_owned(),
        d => format!(
            "{} {} than recorded",
            format_interval(d.saturating_abs(), timebase, step),
            if d > 0 { "later" } else { "earlier" }
        ),
    }
}

/// A grip's AccessKit name: a channel's, or where `group`, a recording's on its head band, moved
/// `moved` ticks. testdata/view/shape.json's `grip_label` holds it, as it holds the web view's.
fn grip_label(name: &str, moved: i64, timebase: Ratio, step: Ratio, group: bool) -> String {
    let at = moved_words(moved, timebase, step);
    match group {
        true => format!(
            "Move {name}, now {at}. Left and right move all its channels in time, with Shift \
             further."
        ),
        false => format!(
            "Move {name}, now {at}. Left and right move it in time, with Shift further; up and \
             down move its row."
        ),
    }
}

/// What a recording's grip says beside the pointer as it drags: its alignment, in the Merging
/// table's words, and where `snapped`, that it lies on an edge. testdata/view/shape.json's
/// `aligned_by` holds it.
fn aligned_by(aligned: i64, timebase: Ratio, step: Ratio, snapped: bool) -> String {
    let on = if snapped { ", on an edge" } else { "" };
    format!(
        "Aligned by {}{on}",
        format_interval(aligned, timebase, step)
    )
}

/// What a channel's grip says beside the pointer as it drags, as `aligned_by` says it of a
/// recording's. testdata/view/capture-rows.json's `moved_by` holds it.
fn moved_by(moved: i64, timebase: Ratio, step: Ratio, snapped: bool) -> String {
    let on = if snapped { ", on an edge" } else { "" };
    format!("Moved by {}{on}", format_interval(moved, timebase, step))
}

/// A grip over `rect`, named `label`. Drags only, so egui gives the drag at the press, as the web's
/// grip moves from the first pixel, rather than once the pointer leaves its click distance.
fn grip_widget(ui: &Ui, rect: Rect, id: Id, label: impl Fn() -> String) -> Response {
    let g = ui.interact(rect, id, Sense::drag());
    g.widget_info(|| WidgetInfo::labeled(egui::Role::Group, true, label()));
    ui.ctx()
        .accesskit_node_builder(g.id, |node| node.set_role_description("move grip"));
    g
}

/// Ends the frame of grip `g` over `rect`: a press takes the focus, as a browser gives it, so the
/// keys work after a drag, and the pointer is a hand on it. How it draws, as `Controls` has it.
fn end_grip(ui: &Ui, rect: Rect, g: &Response, keyboard: bool) -> (Rect, bool, bool) {
    if g.drag_started() {
        g.request_focus();
    }
    if g.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    } else if g.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::Grab);
    }
    (rect, g.hovered() || g.dragged(), g.has_focus() && keyboard)
}

/// The id of group `group`'s grip in the graph `graph`.
pub(super) fn head_id(graph: Id, group: usize) -> Id {
    graph.with(("head", group))
}

/// Each group's first head band, from the top: the one its grip goes on.
pub(super) fn first_heads(layout: &Layout) -> Vec<Head> {
    (layout.heads.iter().enumerate())
        .filter(|&(k, h)| !layout.heads[..k].iter().any(|o| o.group == h.group))
        .map(|(_, h)| h.clone())
        .collect()
}

impl Graph<'_> {
    /// The channel each row of the order stands for: its trace's, an overlaid row's first's, or
    /// its lane's.
    pub(super) fn row_channels(&self, layout: &Layout) -> Vec<usize> {
        let traces: Vec<usize> = self.trace_channels().collect();
        (layout.order.iter())
            .filter_map(|&r| match r {
                Row::Trace(i) => Some(traces[i]),
                Row::Lane(k) => Some(self.lanes[k]),
                Row::Held(_) | Row::Under(_) => None,
            })
            .collect()
    }

    /// The rows of channels, a decode's and those of pulse lengths left out, each with its place in
    /// the order.
    pub(super) fn own_rows(layout: &Layout) -> impl Iterator<Item = (usize, Row)> {
        (layout.order.iter().copied().enumerate())
            .filter(|(_, r)| !matches!(r, Row::Held(_) | Row::Under(_)))
    }

    /// The rows a grip and bars shape: neither an overlaid row, nor a derived channel's, which
    /// moves with its first operand, nor one this version can't read.
    fn shaped_rows(&self, layout: &Layout, facts: &Facts) -> Vec<Shaped> {
        let channels = self.row_channels(layout);
        Self::own_rows(layout)
            .enumerate()
            .filter(|(_, (_, r))| !matches!(*r, Row::Trace(i) if layout.overlaid_of(i).is_some()))
            .filter_map(|(nth, (place, r))| {
                let channel = channels[nth];
                let kind = &facts.channels.get(channel)?.kind;
                own_kind(kind).then(|| Shaped {
                    place,
                    nth,
                    channel,
                    rect: layout.row(r),
                })
            })
            .collect()
    }

    /// The channel's own move in the host's shape.
    fn offset(&self, channel: usize) -> i64 {
        self.shape.as_deref().map_or(0, |s| s.offset(channel))
    }

    /// The channel's step in the host's shape: the axis ticks one tick of its source spans, which
    /// its own move lands on whole numbers of.
    fn own_step(&self, channel: usize) -> Ratio {
        self.shape
            .as_deref()
            .map_or(Ratio::ONE, |s| s.step(channel))
    }

    /// Where the channel's own move of `ticks` lands in the host's shape (`ShapeState::landed`).
    fn landed(&self, channel: usize, ticks: i64) -> i64 {
        self.shape
            .as_deref()
            .map_or(ticks, |s| s.landed(channel, ticks))
    }

    /// Where the recording's tick `t` of `channel` lies as its row draws it, moved as the host's shape has
    /// it.
    fn onto(&self, channel: usize, t: i64) -> i64 {
        (self.shape.as_deref()).map_or(t, |s| s.onto(channel, t))
    }

    /// Row `rect`'s grip, at the names column's left, clear of the height handles on the rows'
    /// edges.
    fn grip_rect(layout: &Layout, rect: Rect) -> Rect {
        let left = layout.gutter.left();
        Rect::from_min_max(
            pos2(left, rect.top() + 4.0),
            pos2(left + GRIP, rect.bottom() - 4.0),
        )
    }

    /// The span of `channel`'s own data, and the bars of its row `rect` where `view` shows them:
    /// at the ends of the span the shape keeps of its data, else of all of it, moved with it. None
    /// before the viewer has read where the channel's data lies.
    fn bars(
        &self,
        facts: &Facts,
        channel: usize,
        rect: Rect,
        view: &View,
    ) -> Option<(Range<i64>, Vec<Bar>)> {
        let span = facts.spans.as_ref()?.get(channel)?.clone()?;
        let kept = (self.shape.as_deref())
            .and_then(|s| s.keep(channel))
            .unwrap_or_else(|| span.clone());
        let bars = [(End::Start, kept.start), (End::End, kept.end)]
            .into_iter()
            .filter_map(|(end, own)| {
                let x = view.x(self.onto(channel, own) as f64);
                let shown = x >= rect.left() - 1.0 && x <= rect.right() + 1.0;
                let (line, across) = match end {
                    End::Start => (x - 1.0, x - BAR..=x),
                    End::End => (x + 1.0, x..=x + BAR),
                };
                shown.then(|| Bar {
                    end,
                    own,
                    x: line,
                    rect: Rect::from_x_y_ranges(across, rect.y_range()),
                })
            })
            .collect();
        Some((span, bars))
    }

    /// Each grip's and bar's id and rect, the bars where the window `drawn` put them: for
    /// `flicked`, which hands a drag that started on one to it.
    pub(super) fn shape_bands(
        &self,
        id: Id,
        layout: &Layout,
        facts: &Facts,
        drawn: Option<&View>,
    ) -> Vec<(Id, Rect)> {
        if self.shape.is_none() {
            return Vec::new();
        }
        let mut bands: Vec<(Id, Rect)> = (first_heads(layout).iter())
            .map(|h| (head_id(id, h.group), self.head_grip_rect(layout, h)))
            .collect();
        for row in self.shaped_rows(layout, facts) {
            let c = row.channel;
            bands.push((id.with(("grip", c)), Self::grip_rect(layout, row.rect)));
            let drawn = drawn.filter(|_| self.barred(c));
            let bars = drawn.and_then(|v| self.bars(facts, c, row.rect, v));
            for bar in bars.map_or_else(Vec::new, |(_, bars)| bars) {
                bands.push((id.with(("trim", c, bar.end as u8)), bar.rect));
            }
        }
        bands
    }

    /// Channel `channel`'s edges in the answer `held` holds, at the moves it was read with,
    /// where its columns were read from the edges themselves: those a grip or a bar lands on.
    fn held_edges(held: &Held, channel: usize) -> Option<Vec<i64>> {
        let Drawn::Digital {
            edges: Some(spans), ..
        } = held.drawn(channel)?
        else {
            return None;
        };
        Some(spans.iter().flat_map(|s| s.ticks.iter().copied()).collect())
    }

    /// Where tick `t` of channel `channel`, as the answer `held` has it, lies as its row draws it.
    pub(super) fn drawn_at(&self, held: &Held, channel: usize, t: i64) -> i64 {
        let read = held.moves.iter().find(|m| m.0 == channel);
        self.onto(channel, t.saturating_sub(read.map_or(0, |m| m.1)))
    }

    /// Channel `channel`'s edges as drawn: `held_edges` where the channel lies now.
    pub(super) fn drawn_edges(&self, held: &Held, channel: usize) -> Option<Vec<i64>> {
        let edges = Self::held_edges(held, channel)?.into_iter();
        Some(edges.map(|t| self.drawn_at(held, channel, t)).collect())
    }

    /// The view's whole ticks, its last, at the plot's right edge, among them, as the web's
    /// `[ceil(start), floor(end) + 1)`: where a snap looks for edges.
    pub(super) fn snap_window(view: &View) -> Range<i64> {
        view.window.start..view.window.end.saturating_add(1)
    }

    /// The further move that lands an edge of `channel`, its own move set to `to`, on an edge of
    /// another of `rows` as drawn, within `SNAP` points across `view`: the web's `#snapMove`.
    fn snap_move(&self, held: &Held, rows: &[usize], channel: usize, to: i64, view: &View) -> i64 {
        let Some(mine) = self.drawn_edges(held, channel) else {
            return 0;
        };
        let others: Vec<Vec<i64>> = (rows.iter())
            .filter(|&&c| c != channel)
            .filter_map(|&c| self.drawn_edges(held, c))
            .collect();
        let others: Vec<&[i64]> = others.iter().map(Vec::as_slice).collect();
        let by = to.saturating_sub(self.offset(channel));
        let window = Self::snap_window(view);
        snap(&[&mine], &others, by, window, SNAP * view.per).unwrap_or(0)
    }

    /// Where a bar of `channel` dropped at axis tick `tick` sets its end, in the channel's own
    /// ticks: on the channel's own nearest edge as drawn within `SNAP` points, else `tick` to the
    /// nearest whole tick, as the web view's `#snapped` rounds it.
    fn bar_end(&self, held: Option<&Held>, channel: usize, tick: f64, view: &View) -> i64 {
        let at = tick.round() as i64;
        let edge = held.and_then(|h| {
            let drawn = self.drawn_edges(h, channel)?;
            let window = Self::snap_window(view);
            snap(&[&[at]], &[&drawn], 0, window, SNAP * view.per).map(|by| at.saturating_add(by))
        });
        let to = edge.unwrap_or(at);
        (self.shape.as_deref()).map_or(to, |s| s.back(channel, to))
    }

    /// The reorder that puts the row at `at` of the rows' `channels` at `to`, or as near it as
    /// its group's rows reach where it is grouped, as the web's `#reorder` holds it: the channel,
    /// and the channel after it there, None where it goes last.
    pub(super) fn reordered(
        &self,
        channels: &[usize],
        at: usize,
        to: usize,
    ) -> Option<ShapeChange> {
        if to >= channels.len() {
            return None;
        }
        let mut order = channels.to_vec();
        let channel = order.remove(at);
        let shape = self.shape.as_deref();
        let group = |c: usize| shape.and_then(|s| s.group_of(c));
        let to = match group(channel) {
            Some(g) => {
                let mates: Vec<usize> = (order.iter().enumerate())
                    .filter(|&(_, &c)| group(c) == Some(g))
                    .map(|(k, _)| k)
                    .collect();
                match (mates.first(), mates.last()) {
                    (Some(&lo), Some(&hi)) => to.clamp(lo, hi + 1),
                    _ => at,
                }
            }
            None => to,
        };
        if to == at {
            return None;
        }
        order.insert(to, channel);
        Some(ShapeChange::Reordered {
            channel,
            before: order.get(to + 1).copied(),
        })
    }

    /// Channel `channel`'s step, the ticks one tick of its source spans, from the answer held.
    fn step(held: Option<&Held>, channel: usize) -> Ratio {
        (held.and_then(|h| h.mapping(channel))).map_or(Ratio::ONE, |m| m.m())
    }

    /// The frame's grips and bars, as the web view's shaping editor has them: each group's grip, on
    /// its first head band (`head_grip`), before its rows', and each row's grip (`row_grip`) before
    /// its bars (`row_bar`). Escape on a bar, on the scissors or on the plot, or pressed by the
    /// host, takes back the trim just made: a drag, held still or let go of, or a run of keys.
    /// While a drag holds a grip or a bar, the moves wait for its let-go (`Memory::holding`). What
    /// changed, and what the controls draw once the graph is drawn.
    pub(super) fn shape_controls(
        &mut self,
        ui: &Ui,
        f: &Frame,
        view: &View,
        memory: &mut Memory,
    ) -> (Option<ShapeChange>, Controls) {
        let Some(shape) = self.shape.as_deref() else {
            memory.last_trim = None;
            return (None, Controls::default());
        };
        (memory.last_trim).take_if(|t| !t.stands(shape));
        let channels = self.row_channels(f.layout);
        let f = ShapeFrame::of(ui, f, view, &channels);
        let mut made = Made::default();
        let holds = self.taking.and_then(|t| t.hold);
        let held = holds.and_then(|g| self.hold_group(g, (f.frame.held, &channels), view));
        let scissors = super::tools::scissors(f.id);
        let mut left = f.frame.response.lost_focus()
            || ui.memory(|m| m.had_focus_last_frame(scissors) && !m.has_focus(scissors));
        let mut heads = first_heads(f.frame.layout).into_iter().peekable();
        for row in self.shaped_rows(f.frame.layout, f.frame.facts) {
            while let Some(head) = heads.next_if(|h| h.place <= row.place) {
                self.head_grip(ui, &head, &f, memory, &mut made);
            }
            self.row_grip(ui, &row, &f, memory, &mut made);
            let (span, bars) = (self.barred(row.channel))
                .then(|| self.bars(f.frame.facts, row.channel, row.rect, view))
                .flatten()
                .unwrap_or_default();
            for bar in bars {
                left |= self.row_bar(ui, row.channel, (&span, &bar), &f, memory, &mut made);
            }
        }
        // The groups under the last row a grip shapes.
        for head in heads {
            self.head_grip(ui, &head, &f, memory, &mut made);
        }
        if let Some(shape) = self.shape.as_deref() {
            made.edits.retain(|e| e.changes(shape));
        }
        let moved = |e: &Edit| !matches!(e, Edit::Keep(..));
        if held.is_some() || made.edits.iter().any(moved) {
            memory.last_trim = None;
        }
        let mut change = made.change().or(held);
        if let Some(shape) = self.shape.as_deref_mut() {
            for edit in made.edits {
                match edit {
                    Edit::Offset(c, d) => shape.set_offset(c, d),
                    Edit::Keep(c, k) => shape.set_keep(c, k),
                    Edit::Align(g, a) => shape.set_align(g, a),
                    Edit::Stretch(g, to) => {
                        shape.set_align(g, to.align);
                        shape.set_clock(g, Some(to.clock));
                    }
                }
            }
        }
        if memory.last_trim.is_some() && self.escaped(ui, left) {
            change = self.take_back(memory);
            made.dragging = false;
        }
        // A drag that ended, or whose control is gone, holds the moves no longer.
        if !made.dragging && memory.shape_drag.take().is_some() {
            memory.holding = false;
        }
        (change, made.controls)
    }

    /// Puts back what the channels trimmed last kept before.
    pub(super) fn take_back(&mut self, memory: &mut Memory) -> Option<ShapeChange> {
        let last = memory.last_trim.take()?;
        let shape = self.shape.as_deref_mut()?;
        let change = last.change();
        for (c, was, _) in last.kept {
            shape.set_keep(c, was);
        }
        Some(change)
    }

    /// Row `row`'s grip. A drag that sets off sideways moves its channel, an edge of it landing on
    /// another row's edge shown within `SNAP` points unless Alt is held; one that sets off up or down
    /// moves its row to the one it is over (`Grips`). With its focus, ← → move the channel a point's worth of ticks (`key_step`),
    /// ten with Shift, and ↑ ↓ its row.
    fn row_grip(
        &self,
        ui: &Ui,
        row: &Shaped,
        f: &ShapeFrame<'_>,
        memory: &mut Memory,
        made: &mut Made,
    ) {
        let Frame {
            layout,
            facts,
            held,
            ..
        } = *f.frame;
        let c = row.channel;
        let offset = self.offset(c);
        let rect = Self::grip_rect(layout, row.rect);
        let label = || {
            let name = shown_name(self.names, facts, c);
            grip_label(name, offset, facts.timebase, Self::step(held, c), false)
        };
        let g = grip_widget(ui, rect, f.id.with(("grip", c)), label);
        if g.has_focus() {
            self.grip_keys(ui, row, f, made);
        }
        if g.drag_started_by(PointerButton::Primary)
            && let Some(o) = f.origin
        {
            memory.shape_drag = Some(ShapeDrag::Grip {
                channel: c,
                from: o,
                offset,
                does: None,
            });
            memory.holding = true;
        }
        if g.dragged_by(PointerButton::Primary)
            && let Some(ShapeDrag::Grip {
                channel,
                from,
                offset: then,
                does,
            }) = &mut memory.shape_drag
            && *channel == c
            && let Some(p) = f.pointer
        {
            made.dragging = true;
            *does = does.or_else(|| Grips::of(p - *from));
            match does {
                Some(Grips::Time) => self.grip_moves(row, (p, from.x, *then), f, made),
                Some(Grips::Row) => {
                    let over = Self::own_rows(layout).position(|(_, r)| {
                        let rect = layout.row(r);
                        p.y >= rect.top() && p.y < rect.bottom()
                    });
                    let reordered = over.and_then(|to| self.reordered(f.channels, row.nth, to));
                    made.reordered = reordered.or(made.reordered.take());
                }
                None => {}
            }
        }
        made.controls.grips.push(end_grip(ui, rect, &g, f.keyboard));
    }

    /// Moves the channel of `row` in time, its grip held at `p`: from `x`, where it had moved by `then`.
    fn grip_moves(
        &self,
        row: &Shaped,
        (p, x, then): (Pos2, f32, i64),
        f: &ShapeFrame<'_>,
        made: &mut Made,
    ) {
        let Frame { facts, held, .. } = *f.frame;
        let c = row.channel;
        let free = (then as f64 + f64::from(p.x - x) * f.view.per).round() as i64;
        let by = match (f.alt, held) {
            (false, Some(h)) => self.snap_move(h, f.channels, c, free, f.view),
            _ => 0,
        };
        let to = self.landed(c, free.saturating_add(by));
        if to != then {
            let words = moved_by(to, facts.timebase, Self::step(held, c), by != 0);
            made.controls.says = Some(Says::by_pointer(p, words));
        }
        if to != self.offset(c) {
            made.edits.push(Edit::Offset(c, to));
        }
    }

    /// The keys of row `row`'s grip, which has the focus.
    fn grip_keys(&self, ui: &Ui, row: &Shaped, f: &ShapeFrame<'_>, made: &mut Made) {
        let (c, mut now) = (row.channel, self.offset(row.channel));
        for (key, shift) in KEYS.taken(ui.ctx(), keys::GRIP) {
            let by = key_step(f.view.per, shift, self.own_step(c));
            match key {
                Key::ArrowLeft | Key::ArrowRight => {
                    let sign = if key == Key::ArrowLeft { -1 } else { 1 };
                    now = self.landed(c, now.saturating_add(sign * by));
                    made.edits.push(Edit::Offset(c, now));
                }
                Key::ArrowUp => {
                    let to = row.nth.checked_sub(1);
                    made.reordered = to.and_then(|to| self.reordered(f.channels, row.nth, to));
                }
                Key::ArrowDown => {
                    made.reordered = self.reordered(f.channels, row.nth, row.nth + 1);
                }
                _ => {}
            }
        }
    }

    /// Bar `bar` of channel `c`, whose own data spans `span`. Its drag sets its end of the kept
    /// span, landing on the channel's own edge shown within `SNAP` points; with its focus, ← → move
    /// that end, and Home a start bar and End an end bar to the data's own. Whether it lost the
    /// focus.
    fn row_bar(
        &self,
        ui: &Ui,
        c: usize,
        (span, bar): (&Range<i64>, &Bar),
        f: &ShapeFrame<'_>,
        memory: &mut Memory,
        made: &mut Made,
    ) -> bool {
        let Frame { facts, held, .. } = *f.frame;
        let b = ui.interact(
            bar.rect,
            f.id.with(("trim", c, bar.end as u8)),
            Sense::drag(),
        );
        let at = self.onto(c, bar.own);
        b.widget_info(|| {
            let which = match bar.end {
                End::Start => "Start",
                End::End => "End",
            };
            let name = shown_name(self.names, facts, c);
            WidgetInfo::slider(
                true,
                at as f64,
                format!("{which} of what is kept of {name}"),
            )
        });
        ui.ctx().accesskit_node_builder(b.id, |node| {
            node.set_value(format_interval(at, facts.timebase, Self::step(held, c)));
        });
        // Read before a let-go below takes the focus again: egui ends a drag on Escape.
        let left = b.lost_focus();
        let mut to = None;
        // What the channel kept before the change made now.
        let mut was = (memory.last_trim.as_ref())
            .and_then(|t| t.before(c, bar.end))
            .unwrap_or_else(|| self.keep_of(c));
        if b.has_focus() {
            for (key, shift) in KEYS.taken(ui.ctx(), keys::BAR) {
                let by = key_step(f.view.per, shift, Ratio::ONE);
                let now = to.unwrap_or(bar.own);
                to = match (key, bar.end) {
                    (Key::ArrowLeft, _) => Some(now.saturating_sub(by)),
                    (Key::ArrowRight, _) => Some(now.saturating_add(by)),
                    (Key::Home, End::Start) => Some(span.start),
                    (Key::End, End::End) => Some(span.end),
                    _ => to,
                };
            }
        }
        // At its end too: a drag shorter than a click's reach lets go as a click, off the bar
        // where the bar lies beside the pointer, which would take the focus.
        if b.drag_started() || b.drag_stopped() {
            b.request_focus();
        }
        if b.drag_started_by(PointerButton::Primary) {
            memory.shape_drag = Some(ShapeDrag::Bar {
                channel: c,
                end: bar.end,
                was: self.keep_of(c).map(|k| (k.start, k.end)),
            });
            memory.holding = true;
        }
        if b.dragged_by(PointerButton::Primary)
            && let Some(ShapeDrag::Bar {
                channel,
                end,
                was: then,
            }) = memory.shape_drag
            && (channel, end) == (c, bar.end)
            && let Some(p) = f.pointer
        {
            made.dragging = true;
            to = Some(self.bar_end(held, c, f.view.tick(p.x), f.view));
            was = then.map(|(from, to)| from..to);
        }
        let mut kept = self.keep_of(c).unwrap_or(span.clone());
        if let Some(to) = to {
            let keep = match bar.end {
                End::Start => to..kept.end,
                End::End => kept.start..to,
            };
            let keep = held_keep(keep, span.clone());
            kept = keep.clone().unwrap_or(span.clone());
            if self.keep_of(c) != keep {
                memory.last_trim =
                    (was != keep).then(|| self.trimmed((c, bar.end), was, keep.clone()));
                made.edits.push(Edit::Keep(c, keep));
            }
        }
        if b.dragged() || b.has_focus() {
            made.controls.says = Some(self.says_kept(c, &kept, bar, f));
        }
        if b.hovered() || b.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        let lit = b.hovered() || b.dragged() || (b.has_focus() && f.keyboard);
        made.controls.bars.push((bar.rect, bar.x, lit));
        left
    }

    /// The trim that the bar `by` has just made.
    fn trimmed(&self, by: (usize, End), was: Keep, now: Keep) -> LastTrim {
        LastTrim {
            by: By::Bar(by.0, by.1),
            kept: vec![(by.0, was, now)],
            moves: (self.shape.as_deref()).map_or_else(Vec::new, ShapeState::moves),
        }
    }

    /// What is said beside `bar` of channel `c`, off what the channel keeps: from when to when that
    /// is, `kept` of its own data.
    fn says_kept(&self, c: usize, kept: &Range<i64>, bar: &Bar, f: &ShapeFrame<'_>) -> Says {
        let Frame { facts, held, .. } = *f.frame;
        let times = [kept.start, kept.end]
            .map(|t| format_interval(self.onto(c, t), facts.timebase, Self::step(held, c)));
        // Where the change this frame puts the bar.
        let own = match bar.end {
            End::Start => kept.start,
            End::End => kept.end,
        };
        let x = f.view.x(self.onto(c, own) as f64);
        Says {
            at: pos2(x, bar.rect.top()),
            up: 0.0,
            before: bar.end == End::Start,
            words: times.join(" to "),
        }
    }

    /// Has every channel keep what is drawn of it in `stretch`, or where that is the trim just
    /// made, puts back what each kept before. Whether it could: not before the viewer has read
    /// where the channels' data lie.
    pub(super) fn trim_all(
        &mut self,
        facts: &Facts,
        stretch: &Range<i64>,
        memory: &mut Memory,
    ) -> bool {
        if facts.spans.is_none() {
            return false;
        }
        if memory.last_trim.as_ref().is_some_and(LastTrim::to_stretch) {
            return self.take_back(memory).is_some();
        }
        let Some(shape) = self.shape.as_deref_mut() else {
            return false;
        };
        let mut kept = Vec::new();
        for (c, span) in Self::own_spans(facts) {
            let keep = shape.back(c, stretch.start)..shape.back(c, stretch.end);
            let keep = held_keep(keep, span.clone());
            kept.push((c, shape.keep(c), keep.clone()));
            shape.set_keep(c, keep);
        }
        memory.last_trim = Some(LastTrim::new(By::Stretch, kept, shape));
        true
    }

    /// What the shape keeps of `channel`'s own data; None for all of it.
    fn keep_of(&self, channel: usize) -> Keep {
        self.shape.as_deref().and_then(|s| s.keep(channel))
    }

    /// Escape this frame, taken: pressed by the host, or by the reader where a control or the plot
    /// `left` the focus for it.
    pub(super) fn escaped(&mut self, ui: &Ui, left: bool) -> bool {
        let host = self.press.take_if(|k| *k == Key::Escape).is_some();
        host || left && KEYS.take(ui.ctx(), keys::DRAG, Key::Escape)
    }

    /// The grip on head band `head`, at the names column's left, or with `taking` all of it beside the
    /// plot.
    fn head_grip_rect(&self, layout: &Layout, head: &Head) -> Rect {
        if self.taking.is_some() {
            return head.rect.with_min_x(layout.plot.left());
        }
        let left = layout.gutter.left();
        Rect::from_min_max(
            pos2(left, head.rect.top()),
            pos2(left + GRIP, head.rect.bottom()),
        )
    }

    /// The coarsest of the steps of `channels`, as the web's `readingStep` keeps a reading of
    /// several channels to the coarsest of their sources' ticks.
    fn coarsest(held: Option<&Held>, channels: impl IntoIterator<Item = usize>) -> Ratio {
        let wider = |a: Ratio, b: Ratio| if a.less_than(b) { b } else { a };
        (channels.into_iter())
            .map(|c| Self::step(held, c))
            .reduce(wider)
            .unwrap_or(Ratio::ONE)
    }

    /// The further move that lands an edge of group `group`'s rows, aligned at `to`, on an edge of
    /// another of the rows `channels` shown, within `px` points across `view`: the web's
    /// `#snapGroup`.
    fn snap_group(
        &self,
        held: &Held,
        channels: &[usize],
        group: usize,
        to: i64,
        px: f64,
        view: &View,
    ) -> i64 {
        let (mine, others) = self.edges_of(held, channels, group);
        let mine: Vec<&[i64]> = mine.iter().map(Vec::as_slice).collect();
        let others: Vec<&[i64]> = others.iter().map(Vec::as_slice).collect();
        let now = self.shape.as_deref().map_or(0, |s| s.align(group));
        let window = Self::snap_window(view);
        snap(
            &mine,
            &others,
            to.saturating_sub(now),
            window,
            px * view.per,
        )
        .unwrap_or(0)
    }

    /// Group `head.group`'s grip, on its head band: a drag sideways moves every channel of the
    /// group in time, by the ticks the pointer has crossed, an edge of it landing on another row's
    /// edge shown within `SNAP` points, and on its let-go within `RELEASE_SNAP`, unless Alt is
    /// held; beside the pointer it says the alignment. A group that is held it stretches about that
    /// place instead (`stretched`), and says by how much. Held at the plot's edge, or past it, toward
    /// where it went, it scrolls the window that way a plot's width a second, and the group
    /// follows the tick under the pointer. With its focus, ← → move the group a point's worth of
    /// ticks, ten with Shift.
    fn head_grip(
        &mut self,
        ui: &Ui,
        head: &Head,
        f: &ShapeFrame<'_>,
        memory: &mut Memory,
        made: &mut Made,
    ) {
        let Some(shape) = self.shape.as_deref() else {
            return;
        };
        let Frame {
            layout,
            facts,
            held,
            ..
        } = *f.frame;
        let g = head.group;
        let name = shape.groups().get(g).map_or("", |(name, _)| name.as_str());
        let mine = (f.channels.iter().copied()).filter(|&c| shape.group_of(c) == Some(g));
        let step = Self::coarsest(held, mine);
        let rect = self.head_grip_rect(layout, head);
        let label = || match shape.clock(g) {
            Some(clock) => held_label(name, clock),
            None => grip_label(name, shape.align(g), facts.timebase, step, true),
        };
        let r = grip_widget(ui, rect, head_id(f.id, g), label);
        let mut edit = None;
        if r.has_focus() {
            edit = self.head_keys(ui, g, f);
        }
        if r.drag_started_by(PointerButton::Primary)
            && let Some(o) = f.origin
        {
            memory.shape_drag = Some(ShapeDrag::Head {
                group: g,
                tick: f.view.tick(o.x),
                lie: shape.lie(g),
                moved: false,
                been: false,
            });
            memory.holding = true;
        }
        if r.dragged_by(PointerButton::Primary) {
            edit = self.head_drag(ui, (g, step), f, memory, made).or(edit);
        }
        let moved = matches!(memory.shape_drag,
            Some(ShapeDrag::Head { group, moved: true, .. }) if group == g);
        if r.drag_stopped() && moved && !f.alt {
            edit = self.head_let_go(g, f).or(edit);
        }
        made.edits.extend(edit);
        let drawn = end_grip(ui, rect, &r, f.keyboard);
        match self.taking {
            Some(_) => made.controls.bands.push(drawn),
            None => made.controls.grips.push(drawn),
        }
    }

    /// What the keys of group `g`'s grip, which has the focus, make of where it lies.
    fn head_keys(&self, ui: &Ui, g: usize, f: &ShapeFrame<'_>) -> Option<Edit> {
        let keys = KEYS.taken(ui.ctx(), keys::HEAD).into_iter();
        let by = keys.fold(0i64, |by, (key, shift)| {
            let step = key_step(f.view.per, shift, Ratio::ONE);
            match key {
                Key::ArrowLeft => by.saturating_sub(step),
                _ => by.saturating_add(step),
            }
        });
        let shape = self.shape.as_deref().filter(|_| by != 0)?;
        if shape.clock(g).is_some() {
            return Some(Edit::Stretch(g, self.stretched_by(g, by, f.view)?));
        }
        Some(Edit::Align(g, shape.align(g).saturating_add(by)))
    }

    /// Let go short of an edge: within the wider reach, group `g` lands on it.
    fn head_let_go(&self, g: usize, f: &ShapeFrame<'_>) -> Option<Edit> {
        let (held, shape) = (f.frame.held?, self.shape.as_deref()?);
        if shape.clock(g).is_some() {
            let landed = self.stretch_let_go(g, (held, f.channels), (f.view, RELEASE_SNAP));
            return Some(Edit::Stretch(g, landed?));
        }
        let now = shape.align(g);
        let by = self.snap_group(held, f.channels, g, now, RELEASE_SNAP, f.view);
        (by != 0).then(|| Edit::Align(g, now.saturating_add(by)))
    }

    /// Where the pointer has group `g`'s grip, whose words read by `step`, snapped unless Alt is held and
    /// said beside the pointer; held at the plot's edge, it scrolls the window.
    fn head_drag(
        &mut self,
        ui: &Ui,
        (g, step): (usize, Ratio),
        f: &ShapeFrame<'_>,
        memory: &mut Memory,
        made: &mut Made,
    ) -> Option<Edit> {
        let Frame {
            layout,
            facts,
            held,
            extent,
            ..
        } = *f.frame;
        let p = f.pointer?;
        let Some(ShapeDrag::Head {
            group,
            tick,
            lie,
            moved,
            been,
        }) = &mut memory.shape_drag
        else {
            return None;
        };
        if *group != g {
            return None;
        }
        made.dragging = true;
        let still = match self.taking {
            Some(taking) if taking.pressed => !ui.input(|i| i.pointer.is_decidedly_dragging()),
            _ => f.origin == Some(p) && !*moved,
        };
        if still {
            return None;
        }
        let plot = layout.plot;
        *been |= p.x > plot.left() + EDGE;
        let edge = match p.x {
            _ if !*been => 0.0,
            x if x <= plot.left() + EDGE => -1.0,
            x if x >= plot.right() - EDGE => 1.0,
            _ => 0.0,
        };
        let shape = self.shape.as_deref()?;
        let (edit, words) = if shape.clock(g).is_some() {
            let own = lie.tick(tick.round() as i64);
            let to = f.view.tick(p.x).round() as i64;
            let snaps = (held.filter(|_| !f.alt), f.channels);
            let to = self.stretched((g, *lie), (own, to), snaps, (f.view, SNAP))?;
            *moved |= to.clock.stretch != lie.stretch;
            let words = to.words();
            (Edit::Stretch(g, to), words)
        } else {
            let free = (lie.align as f64 + f.view.tick(p.x) - *tick).round() as i64;
            let landed = match (f.alt, held) {
                (false, Some(h)) => {
                    free.saturating_add(self.snap_group(h, f.channels, g, free, SNAP, f.view))
                }
                _ => free,
            };
            *moved |= landed != lie.align;
            let words = aligned_by(landed, facts.timebase, step, landed != free);
            (Edit::Align(g, landed), words)
        };
        made.controls.says = Some(Says::by_pointer(p, words));
        if edge != 0.0 {
            let dt = ui.input(|i| i.unstable_dt).min(EDGE_FRAME);
            self.pan(f.view, -edge * plot.width() * dt, extent, memory);
            ui.ctx().request_repaint();
        }
        Some(edit)
    }

    /// Each head band's group name, at the labels' size in ink right of the grips' column, over a
    /// hairline that runs from past it to the plot's right edge, as the web view's `#drawHeads`. With
    /// `taking`, the host says it, but in a picture.
    pub(super) fn paint_heads(&self, ui: &Ui, layout: &Layout) {
        let Some(shape) = self.shape.as_deref().filter(|_| self.table().is_none()) else {
            return;
        };
        let p = self.palette;
        let painter = ui
            .painter()
            .with_clip_rect(layout.rect.intersect(ui.clip_rect()));
        for head in &layout.heads {
            let Some((name, _)) = shape.groups().get(head.group) else {
                continue;
            };
            let y = head.rect.center().y;
            let at = pos2(layout.gutter.left() + GRIP + 6.0, y);
            let text = painter.text(at, Align2::LEFT_CENTER, name, p.labels.clone(), p.ink);
            let from = (text.right() + 8.0).max(layout.plot.left());
            if from < layout.plot.right() {
                let line = [pos2(from, y), pos2(layout.plot.right(), y)];
                painter.line_segment(line, Stroke::new(1.0, p.hair));
            }
        }
    }

    /// Draws the grips and bars over the graph drawn: a grip's dots, washed while the pointer is
    /// on it or drags it, and ringed in ink with the keys' focus; a bar's line, at full ink while
    /// the pointer is on it, drags it or the keys gave it the focus.
    pub(super) fn paint_controls(&self, ui: &Ui, layout: &Layout, controls: &Controls) {
        let p = self.palette;
        let clip = layout.rect.intersect(ui.clip_rect());
        let painter = ui.painter().with_clip_rect(clip);
        self.paint_bands(ui, layout, &controls.bands);
        for &(rect, hot, ring) in controls.grips.iter().filter(|_| self.grips) {
            if hot {
                painter.rect_filled(rect, 4.0, p.wash);
            }
            grip::dots(p, &painter, rect.center(), hot || ring);
            if ring {
                painter.rect_stroke(rect, 4.0, Stroke::new(1.5, p.ink), StrokeKind::Outside);
            }
        }
        let across = layout.plot.expand2(vec2(BAR, 0.0));
        let plot = ui
            .painter()
            .with_clip_rect(across.intersect(ui.clip_rect()));
        for &(rect, x, lit) in &controls.bars {
            let ink = p.ink.gamma_multiply(if lit { 1.0 } else { BAR_REST });
            let line = [pos2(x, rect.top() + 2.0), pos2(x, rect.bottom() - 2.0)];
            plot.line_segment(line, Stroke::new(2.0, ink));
        }
        // Beside its point, on the side of it with room, in a raised box.
        if let Some(says) = &controls.says {
            let text = painter.layout_no_wrap(says.words.clone(), p.figures.clone(), p.ink);
            let size = text.size() + 2.0 * SAYS_PAD;
            let (before, after) = (says.at.x - SAYS_OFF.x - size.x, says.at.x + SAYS_OFF.x);
            let left = match says.before {
                true if before < layout.plot.left() => after,
                false if after + size.x <= layout.rect.right() => after,
                _ => before,
            };
            let min = pos2(
                left.max(layout.rect.left()),
                (says.at.y - says.up).max(layout.rect.top()),
            );
            let rect = Rect::from_min_size(min, size);
            painter.rect(
                rect,
                4.0,
                p.surface,
                Stroke::new(1.0, p.hair),
                StrokeKind::Inside,
            );
            painter.galley(min + SAYS_PAD, text, p.ink);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    fn ratio(v: &Value) -> Ratio {
        let n = |k: usize| v[k].as_u64().unwrap();
        Ratio::new(n(0), n(1)).unwrap()
    }

    /// The groups of rows of testdata/view's `file`.
    fn table(file: &str) -> Vec<Value> {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/view/");
        let table = std::fs::read_to_string(format!("{path}{file}")).unwrap();
        let table: Value = serde_json::from_str(&table).unwrap();
        table["tests"].as_array().unwrap().clone()
    }

    /// The grips' words as shape.json's `grip_label` and `aligned_by` rows have them, and
    /// capture-rows.json's `moved_by`, which the web's shaping editor is held to too.
    #[test]
    fn a_grip_says_what_the_shared_tables_say() {
        let (mut failures, mut rows) = (Vec::new(), 0);
        for group in table("shape.json")
            .iter()
            .chain(&table("capture-rows.json"))
        {
            let name = group["name"].as_str().unwrap();
            for (i, row) in group["rows"].as_array().unwrap().iter().enumerate() {
                let a = &row["args"];
                let f = row["fn"].as_str().unwrap();
                if !["grip_label", "aligned_by", "moved_by"].contains(&f) {
                    continue;
                }
                let (timebase, step) = (ratio(&a["timebase"]), ratio(&a["step"]));
                let ticks = |v: &Value| v.as_i64().unwrap();
                let on = |a: &Value| a["snapped"].as_bool().unwrap();
                let got = match f {
                    "grip_label" => grip_label(
                        a["name"].as_str().unwrap(),
                        ticks(&a["moved"]),
                        timebase,
                        step,
                        a["group"].as_bool().unwrap(),
                    ),
                    "aligned_by" => aligned_by(ticks(&a["aligned"]), timebase, step, on(a)),
                    _ => moved_by(ticks(&a["moved"]), timebase, step, on(a)),
                };
                rows += 1;
                if got != row["expect"] {
                    failures.push(format!("{name} [{i}]: {got:?}"));
                }
            }
        }
        assert!(rows >= 12, "{rows} rows");
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}
