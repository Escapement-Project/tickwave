//! What a graph that shapes its rows lays over them (`Graph::shaping`), as the web view's shaping
//! editor does: each row's grip in the names column, which moves its channel in time and its row
//! among the rows, a bar at each end of its channel's kept span, which trims it, and a head band
//! with its group's name above each group's rows, whose grip moves the whole group.

use std::ops::Range;

use egui::{
    Align2, CursorIcon, Id, Key, PointerButton, Pos2, Rect, Response, Sense, Stroke, StrokeKind,
    Ui, WidgetInfo, pos2, vec2,
};
use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::readouts::format_interval;
use escapement_tickwave_view::shape::{held_keep, key_step, snap};
use escapement_tickwave_view::{ChannelKind, Drawn};

use super::{Graph, Head, Layout, Memory, ShapeChange, View, shown_name, take_keys};
use crate::keyboard;
use crate::palette::Palette;
use crate::probe::Row;
use crate::viewer::{Facts, Held};

/// A grip's width, at the names column's left, as the web view's `GRIP_PX`.
pub(super) const GRIP: f32 = 14.0;
/// How near another row's edge a grip, or its own row's edge a bar, lands on it, in points, as
/// the web view's `SNAP_PX`.
const SNAP: f64 = 6.0;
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
/// A grip's keys, and a bar's.
const GRIP_KEYS: [Key; 4] = [
    Key::ArrowLeft,
    Key::ArrowRight,
    Key::ArrowUp,
    Key::ArrowDown,
];
const BAR_KEYS: [Key; 4] = [Key::ArrowLeft, Key::ArrowRight, Key::Home, Key::End];
const HEAD_KEYS: [Key; 2] = [Key::ArrowLeft, Key::ArrowRight];
/// Where a group's alignment is said, from the pointer: right of it and above, as the web view's.
const SAYS_OFF: egui::Vec2 = vec2(14.0, 28.0);
/// The room around those words in their box.
const SAYS_PAD: egui::Vec2 = vec2(6.0, 2.0);

/// A drag under way on a grip or a bar.
#[derive(Clone, Copy, Debug)]
pub(super) enum ShapeDrag {
    /// A grip's: its channel, the pointer's x where it took hold, and the channel's move then.
    Grip {
        channel: usize,
        from: f32,
        offset: i64,
    },
    /// A bar's: its channel, the end of the kept span it sets, and what the channel kept when it
    /// took hold.
    Bar {
        channel: usize,
        end: End,
        was: Option<(i64, i64)>,
    },
    /// A group's grip's: its group, the tick under the pointer where it took hold, the group's
    /// alignment then, and whether the pointer has been in the plot since: the grip lies past its
    /// left edge, so a drag left from it isn't held at that edge.
    Head {
        group: usize,
        tick: f64,
        align: i64,
        been: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum End {
    Start,
    End,
}

/// The trim a bar made last: its channel and end, what the channel kept before, and what it keeps.
/// A keep the host has set since is past taking back.
#[derive(Clone, Debug)]
pub(super) struct LastTrim {
    pub(super) channel: usize,
    end: End,
    was: Option<Range<i64>>,
    now: Option<Range<i64>>,
}

/// What a group's grip reads of the frame: the rows laid out, the recording's facts, the answer
/// held, the view and the recording's extent, the rows' channels from the top, the pointer where
/// it is and where it pressed, whether Alt is held, and whether the keys moved the focus last.
struct HeadFrame<'f> {
    layout: &'f Layout,
    facts: &'f Facts,
    held: Option<&'f Held>,
    view: &'f View,
    extent: Option<&'f Range<i64>>,
    channels: &'f [usize],
    pointer: Option<Pos2>,
    origin: Option<Pos2>,
    alt: bool,
    keyboard: bool,
}

/// What a group's grip made in a frame: the group's alignment where it changed, whether its drag
/// holds it, what the grip draws as `Controls` has it, and its words beside the pointer.
struct HeadMade {
    align: Option<i64>,
    dragging: bool,
    grip: (Rect, bool, bool),
    says: Option<(Pos2, String)>,
}

impl HeadMade {
    fn at(rect: Rect) -> Self {
        Self {
            align: None,
            dragging: false,
            grip: (rect, false, false),
            says: None,
        }
    }
}

/// A row a grip shapes: its place in the rows' order, its channel and its rect.
struct Shaped {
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
/// whether it shows at full ink; and while a group's grip drags, its alignment's words beside the
/// pointer.
#[derive(Default)]
pub(super) struct Controls {
    grips: Vec<(Rect, bool, bool)>,
    bars: Vec<(Rect, f32, bool)>,
    says: Option<(Pos2, String)>,
}

/// A change to the host's shape a frame makes.
enum Edit {
    Offset(usize, i64),
    Keep(usize, Option<Range<i64>>),
    Align(usize, i64),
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

impl Graph<'_> {
    /// The channel each row of the order stands for: its trace's, an overlaid row's first's, or
    /// its lane's.
    fn row_channels(&self, layout: &Layout) -> Vec<usize> {
        let traces: Vec<usize> = self.trace_channels().collect();
        (layout.order.iter())
            .map(|&r| match r {
                Row::Trace(i) => traces[i],
                Row::Lane(k) => self.lanes[k],
            })
            .collect()
    }

    /// The rows a grip and bars shape: neither an overlaid row, nor a derived channel's, which
    /// moves with its first operand, nor one this version can't read.
    fn shaped_rows(&self, layout: &Layout, facts: &Facts) -> Vec<Shaped> {
        let channels = self.row_channels(layout);
        (layout.order.iter().enumerate())
            .filter(|&(_, &r)| !matches!(r, Row::Trace(i) if layout.overlaid_of(i).is_some()))
            .filter_map(|(place, &r)| {
                let channel = channels[place];
                let kind = &facts.channels.get(channel)?.kind;
                let shapes = matches!(kind, ChannelKind::Digital | ChannelKind::Analog);
                shapes.then(|| Shaped {
                    place,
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

    /// The channel's whole move in the host's shape, its group's alignment with its own: where its
    /// row draws it.
    fn whole_move(&self, channel: usize) -> i64 {
        self.shape.as_deref().map_or(0, |s| s.moved(channel))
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
        let d = self.whole_move(channel);
        let bars = [(End::Start, kept.start), (End::End, kept.end)]
            .into_iter()
            .filter_map(|(end, own)| {
                let x = view.x(own.saturating_add(d) as f64);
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
        let mut bands: Vec<(Id, Rect)> = (Self::first_heads(layout).iter())
            .map(|h| (id.with(("head", h.group)), Self::head_grip_rect(layout, h)))
            .collect();
        for row in self.shaped_rows(layout, facts) {
            let c = row.channel;
            bands.push((id.with(("grip", c)), Self::grip_rect(layout, row.rect)));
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
        let at = held.request.channels.iter().position(|&c| c == channel)?;
        let Some(Drawn::Digital {
            edges: Some(spans), ..
        }) = held.answer.channels.get(at)
        else {
            return None;
        };
        Some(spans.iter().flat_map(|s| s.ticks.iter().copied()).collect())
    }

    /// Channel `channel`'s move in the answer `held` holds.
    fn held_offset(held: &Held, channel: usize) -> i64 {
        (held.moves.iter())
            .find(|m| m.0 == channel)
            .map_or(0, |m| m.1)
    }

    /// Channel `channel`'s edges as drawn, `less` ticks earlier: `held_edges` at the channel's
    /// whole move now, where they were read at another.
    fn drawn_edges(&self, held: &Held, channel: usize, less: i64) -> Option<Vec<i64>> {
        let d = (self.whole_move(channel))
            .saturating_sub(Self::held_offset(held, channel))
            .saturating_sub(less);
        let edges = Self::held_edges(held, channel)?;
        Some(edges.into_iter().map(|t| t.saturating_add(d)).collect())
    }

    /// The view's whole ticks, its last, at the plot's right edge, among them, as the web's
    /// `[ceil(start), floor(end) + 1)`: where a snap looks for edges.
    fn snap_window(view: &View) -> Range<i64> {
        view.window.start..view.window.end.saturating_add(1)
    }

    /// The further move that lands an edge of `channel`, its own move set to `to`, on an edge of
    /// another of `rows` as drawn, within `SNAP` points across `view`: the web's `#snapMove`.
    fn snap_move(&self, held: &Held, rows: &[usize], channel: usize, to: i64, view: &View) -> i64 {
        let Some(mine) = Self::held_edges(held, channel) else {
            return 0;
        };
        let others: Vec<Vec<i64>> = (rows.iter())
            .filter(|&&c| c != channel)
            .filter_map(|&c| self.drawn_edges(held, c, 0))
            .collect();
        let others: Vec<&[i64]> = others.iter().map(Vec::as_slice).collect();
        let align = self
            .whole_move(channel)
            .saturating_sub(self.offset(channel));
        let by = (to.saturating_add(align)).saturating_sub(Self::held_offset(held, channel));
        let window = Self::snap_window(view);
        snap(&[&mine], &others, by, window, SNAP * view.per).unwrap_or(0)
    }

    /// Where a bar of `channel` dropped at axis tick `tick` sets its end, in the channel's own
    /// ticks: on the channel's own nearest edge as drawn within `SNAP` points, else `tick` to the
    /// nearest whole tick, as the web view's `#snapped` rounds it.
    fn bar_end(&self, held: Option<&Held>, channel: usize, tick: f64, view: &View) -> i64 {
        let d = self.whole_move(channel);
        let edge = held.and_then(|h| {
            let drawn = self.drawn_edges(h, channel, 0)?;
            let at = tick.round() as i64;
            let window = Self::snap_window(view);
            snap(&[&[at]], &[&drawn], 0, window, SNAP * view.per).map(|by| at.saturating_add(by))
        });
        match edge {
            Some(e) => e.saturating_sub(d),
            None => (tick - d as f64).round() as i64,
        }
    }

    /// The reorder that puts the row at `at` of the rows' `channels` at `to`, or as near it as
    /// its group's rows reach where it is grouped, as the web's `#reorder` holds it: the channel,
    /// and the channel after it there, None where it goes last.
    fn reordered(&self, channels: &[usize], at: usize, to: usize) -> Option<ShapeChange> {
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
        held.and_then(|h| {
            let at = h.request.channels.iter().position(|&c| c == channel)?;
            h.maps.get(at).map(Mapping::m)
        })
        .unwrap_or(Ratio::ONE)
    }

    /// The frame's grips and bars, as the web view's shaping editor has them. A grip's drag
    /// sideways moves its channel, an edge of it landing on another row's edge shown within
    /// `SNAP` points unless Alt is held; up or down over another row moves its row there. With
    /// its focus, ← → move the channel a point's worth of ticks (`key_step`), ten with Shift, and
    /// ↑ ↓ its row. A bar's drag sets its end of the kept span, landing on the channel's own edge
    /// shown within `SNAP` points; with its focus, ← → move that end, and Home a start bar and End
    /// an end bar to the data's own. Escape there or on the `plot`, or pressed by the host, takes
    /// back the trim just made: a drag, held still or let go of, or a run of keys. While a drag
    /// holds a grip or a bar, the moves wait for its let-go (`Memory::holding`). Each group's grip, on its first head band, comes before its
    /// rows' grips (`head_grip`). What changed, and what the controls draw once the graph is
    /// drawn.
    #[expect(
        clippy::too_many_arguments,
        reason = "the frame's layout, facts, answer held, view and extent, and what it keeps"
    )]
    pub(super) fn shape_controls(
        &mut self,
        ui: &Ui,
        plot: &Response,
        layout: &Layout,
        facts: &Facts,
        held: Option<&Held>,
        view: &View,
        extent: Option<&Range<i64>>,
        memory: &mut Memory,
    ) -> (Option<ShapeChange>, Controls) {
        let id = plot.id;
        let mut controls = Controls::default();
        let Some(shape) = self.shape.as_deref() else {
            memory.last_trim = None;
            return (None, controls);
        };
        (memory.last_trim).take_if(|t| shape.keep(t.channel) != t.now);
        let mut left = plot.lost_focus();
        let channels = self.row_channels(layout);
        let rows = self.shaped_rows(layout, facts);
        let (pointer, origin, alt) = ui.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.press_origin(),
                i.modifiers.alt,
            )
        });
        let keyboard = keyboard::keyboard_last(ui.ctx());
        let mut edits = Vec::new();
        let (mut moved, mut trimmed, mut reordered, mut aligned) = (None, None, None, None);
        let mut dragging = false;
        let mut heads = Self::first_heads(layout).into_iter().peekable();
        let frame = HeadFrame {
            layout,
            facts,
            held,
            view,
            extent,
            channels: &channels,
            pointer,
            origin,
            alt,
            keyboard,
        };
        for row in rows.iter().map(Some).chain([None]) {
            // A group's grip before the first of its rows, and after the last row those left.
            while let Some(head) = heads.next_if(|h| row.is_none_or(|r| h.place <= r.place)) {
                let made = self.head_grip(ui, id, &head, &frame, memory);
                if let Some(to) = made.align {
                    edits.push(Edit::Align(head.group, to));
                    aligned = Some(head.group);
                }
                dragging |= made.dragging;
                controls.grips.push(made.grip);
                controls.says = made.says.or(controls.says.take());
            }
            let Some(row) = row else { break };
            let c = row.channel;
            let name = shown_name(self.names, facts, c);
            let step = Self::step(held, c);
            let offset = self.offset(c);

            let grip = Self::grip_rect(layout, row.rect);
            let gid = id.with(("grip", c));
            // Drags only, so egui gives the drag at the press, as the web's grip moves from the
            // first pixel, rather than once the pointer leaves its click distance.
            let g = ui.interact(grip, gid, Sense::drag());
            g.widget_info(|| {
                let label = grip_label(name, offset, facts.timebase, step, false);
                WidgetInfo::labeled(egui::Role::Group, true, label)
            });
            ui.ctx()
                .accesskit_node_builder(g.id, |node| node.set_role_description("move grip"));
            if g.has_focus() {
                let mut now = offset;
                for (key, shift) in take_keys(ui, &GRIP_KEYS) {
                    let by = key_step(view.per, shift, self.own_step(c));
                    match key {
                        Key::ArrowLeft | Key::ArrowRight => {
                            let sign = if key == Key::ArrowLeft { -1 } else { 1 };
                            now = self.landed(c, now.saturating_add(sign * by));
                            edits.push(Edit::Offset(c, now));
                            moved = Some(c);
                        }
                        Key::ArrowUp => {
                            let to = row.place.checked_sub(1);
                            reordered = to.and_then(|to| self.reordered(&channels, row.place, to));
                        }
                        Key::ArrowDown => {
                            reordered = self.reordered(&channels, row.place, row.place + 1);
                        }
                        _ => {}
                    }
                }
            }
            // A press takes the focus, as a browser gives it, so the keys work after a drag.
            if g.drag_started() {
                g.request_focus();
            }
            if g.drag_started_by(PointerButton::Primary)
                && let Some(o) = origin
            {
                memory.shape_drag = Some(ShapeDrag::Grip {
                    channel: c,
                    from: o.x,
                    offset,
                });
                memory.holding = true;
            }
            if g.dragged_by(PointerButton::Primary)
                && let Some(ShapeDrag::Grip {
                    channel,
                    from,
                    offset: then,
                }) = memory.shape_drag
                && channel == c
                && let Some(p) = pointer
            {
                dragging = true;
                let to = (then as f64 + f64::from(p.x - from) * view.per).round() as i64;
                let to = match (alt, held) {
                    (false, Some(h)) => {
                        to.saturating_add(self.snap_move(h, &channels, c, to, view))
                    }
                    _ => to,
                };
                let to = self.landed(c, to);
                if to != offset {
                    edits.push(Edit::Offset(c, to));
                    moved = Some(c);
                }
                let over = (layout.order.iter()).position(|&r| {
                    let rect = layout.row(r);
                    p.y >= rect.top() && p.y < rect.bottom()
                });
                if let Some(over) = over {
                    reordered = self.reordered(&channels, row.place, over).or(reordered);
                }
            }
            if g.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            } else if g.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::Grab);
            }
            controls
                .grips
                .push((grip, g.hovered() || g.dragged(), g.has_focus() && keyboard));

            let (span, bars) = self.bars(facts, c, row.rect, view).unwrap_or_default();
            for bar in bars {
                let bid = id.with(("trim", c, bar.end as u8));
                let b = ui.interact(bar.rect, bid, Sense::drag());
                let at = bar.own.saturating_add(self.whole_move(c));
                b.widget_info(|| {
                    let which = match bar.end {
                        End::Start => "Start",
                        End::End => "End",
                    };
                    WidgetInfo::slider(
                        true,
                        at as f64,
                        format!("{which} of what is kept of {name}"),
                    )
                });
                ui.ctx().accesskit_node_builder(b.id, |node| {
                    node.set_value(format_interval(at, facts.timebase, step));
                });
                left |= b.lost_focus();
                let mut to = None;
                // What the channel kept before the change made now.
                let mut was = (memory.last_trim.as_ref())
                    .filter(|t| (t.channel, t.end) == (c, bar.end))
                    .map_or_else(|| self.kept(c), |t| t.was.clone());
                if b.has_focus() {
                    for (key, shift) in take_keys(ui, &BAR_KEYS) {
                        let by = key_step(view.per, shift, Ratio::ONE);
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
                        was: self.kept(c).map(|k| (k.start, k.end)),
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
                    && let Some(p) = pointer
                {
                    dragging = true;
                    to = Some(self.bar_end(held, c, view.tick(p.x), view));
                    was = then.map(|(from, to)| from..to);
                }
                if let Some(to) = to {
                    let kept = self.kept(c).unwrap_or(span.clone());
                    let keep = match bar.end {
                        End::Start => to..kept.end,
                        End::End => kept.start..to,
                    };
                    let keep = held_keep(keep, span.clone());
                    if self.kept(c) != keep {
                        memory.last_trim = (was != keep).then(|| LastTrim {
                            channel: c,
                            end: bar.end,
                            was,
                            now: keep.clone(),
                        });
                        edits.push(Edit::Keep(c, keep));
                        trimmed = Some(c);
                    }
                }
                if b.hovered() || b.dragged() {
                    ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
                }
                let lit = b.hovered() || b.dragged() || (b.has_focus() && keyboard);
                controls.bars.push((bar.rect, bar.x, lit));
            }
        }
        if moved.is_some() || aligned.is_some() {
            memory.last_trim = None;
        }
        if memory.last_trim.is_some()
            && self.escaped(ui, left)
            && let Some(t) = memory.last_trim.take()
        {
            edits.push(Edit::Keep(t.channel, t.was));
            trimmed = Some(t.channel);
            dragging = false;
        }
        // A drag that ended, or whose control is gone, holds the moves no longer.
        if !dragging && memory.shape_drag.take().is_some() {
            memory.holding = false;
        }
        if let Some(shape) = self.shape.as_deref_mut() {
            for edit in edits {
                match edit {
                    Edit::Offset(c, d) => shape.set_offset(c, d),
                    Edit::Keep(c, k) => shape.set_keep(c, k),
                    Edit::Align(g, a) => shape.set_align(g, a),
                }
            }
        }
        let change = (reordered)
            .or(moved.map(|channel| ShapeChange::Moved { channel }))
            .or(trimmed.map(|channel| ShapeChange::Trimmed { channel }))
            .or(aligned.map(|group| ShapeChange::Aligned { group }));
        (change, controls)
    }

    /// What the shape keeps of `channel`'s own data; None for all of it.
    fn kept(&self, channel: usize) -> Option<Range<i64>> {
        self.shape.as_deref().and_then(|s| s.keep(channel))
    }

    /// Escape this frame, taken: pressed by the host, or by the reader where a control or the plot
    /// `left` the focus for it.
    fn escaped(&mut self, ui: &Ui, left: bool) -> bool {
        let host = self.press.take_if(|k| *k == Key::Escape).is_some();
        host || left && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
    }

    /// Each group's first head band, from the top: the one its grip goes on.
    fn first_heads(layout: &Layout) -> Vec<Head> {
        (layout.heads.iter().enumerate())
            .filter(|&(k, h)| !layout.heads[..k].iter().any(|o| o.group == h.group))
            .map(|(_, h)| h.clone())
            .collect()
    }

    /// The grip on head band `head`, at the names column's left.
    fn head_grip_rect(layout: &Layout, head: &Head) -> Rect {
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
    /// `#snapGroup`. Each row's edges as drawn, its group's alignment taken off the group's own.
    fn snap_group(
        &self,
        held: &Held,
        channels: &[usize],
        group: usize,
        to: i64,
        px: f64,
        view: &View,
    ) -> i64 {
        let Some(shape) = self.shape.as_deref() else {
            return 0;
        };
        let now = shape.align(group);
        let (mut mine, mut others) = (Vec::new(), Vec::new());
        for &c in channels {
            let (rows, less) = match shape.group_of(c) == Some(group) {
                true => (&mut mine, now),
                false => (&mut others, 0),
            };
            rows.extend(self.drawn_edges(held, c, less));
        }
        let mine: Vec<&[i64]> = mine.iter().map(Vec::as_slice).collect();
        let others: Vec<&[i64]> = others.iter().map(Vec::as_slice).collect();
        let window = Self::snap_window(view);
        snap(&mine, &others, to, window, px * view.per).unwrap_or(0)
    }

    /// Group `head.group`'s grip, on its head band: a drag sideways moves every channel of the
    /// group in time, by the ticks the pointer has crossed, an edge of it landing on another row's
    /// edge shown within `SNAP` points, and on its let-go within `RELEASE_SNAP`, unless Alt is
    /// held; beside the pointer it says the alignment. Held at the plot's edge, or past it, toward
    /// where it went, it scrolls the window that way a plot's width a second, and the alignment
    /// follows the tick under the pointer. With its focus, ← → move the group a point's worth of
    /// ticks, ten with Shift. What it made.
    fn head_grip(
        &mut self,
        ui: &Ui,
        id: Id,
        head: &Head,
        f: &HeadFrame<'_>,
        memory: &mut Memory,
    ) -> HeadMade {
        let g = head.group;
        let rect = Self::head_grip_rect(f.layout, head);
        let r = ui.interact(rect, id.with(("head", g)), Sense::drag());
        let Some(shape) = self.shape.as_deref() else {
            return HeadMade::at(rect);
        };
        let now = shape.align(g);
        let name = shape.groups().get(g).map_or("", |(name, _)| name.as_str());
        let mine = (f.channels.iter().copied()).filter(|&c| shape.group_of(c) == Some(g));
        let step = Self::coarsest(f.held, mine);
        r.widget_info(|| {
            let label = grip_label(name, now, f.facts.timebase, step, true);
            WidgetInfo::labeled(egui::Role::Group, true, label)
        });
        ui.ctx()
            .accesskit_node_builder(r.id, |node| node.set_role_description("move grip"));
        let mut to = None;
        if r.has_focus() {
            for (key, shift) in take_keys(ui, &HEAD_KEYS) {
                let by = key_step(f.view.per, shift, Ratio::ONE);
                let at = to.unwrap_or(now);
                to = Some(match key {
                    Key::ArrowLeft => at.saturating_sub(by),
                    _ => at.saturating_add(by),
                });
            }
        }
        if r.drag_started() {
            r.request_focus();
        }
        if r.drag_started_by(PointerButton::Primary)
            && let Some(o) = f.origin
        {
            memory.shape_drag = Some(ShapeDrag::Head {
                group: g,
                tick: f.view.tick(o.x),
                align: now,
                been: false,
            });
            memory.holding = true;
        }
        let mut made = HeadMade::at(rect);
        if r.dragged_by(PointerButton::Primary)
            && let Some(ShapeDrag::Head {
                group,
                tick,
                align,
                been,
            }) = &mut memory.shape_drag
            && *group == g
            && let Some(p) = f.pointer
        {
            made.dragging = true;
            let plot = f.layout.plot;
            *been |= p.x > plot.left() + EDGE;
            let edge = match p.x {
                _ if !*been => 0.0,
                x if x <= plot.left() + EDGE => -1.0,
                x if x >= plot.right() - EDGE => 1.0,
                _ => 0.0,
            };
            let free = (*align as f64 + f.view.tick(p.x) - *tick).round() as i64;
            let landed = match (f.alt, f.held) {
                (false, Some(h)) => {
                    free.saturating_add(self.snap_group(h, f.channels, g, free, SNAP, f.view))
                }
                _ => free,
            };
            to = Some(landed);
            let words = aligned_by(landed, f.facts.timebase, step, landed != free);
            made.says = Some((p, words));
            if edge != 0.0 {
                let dt = ui.input(|i| i.unstable_dt).min(EDGE_FRAME);
                self.pan(f.view, -edge * plot.width() * dt, f.extent, memory);
                ui.ctx().request_repaint();
            }
        }
        // Let go short of an edge: within the wider reach, it lands on it.
        if r.drag_stopped()
            && matches!(memory.shape_drag, Some(ShapeDrag::Head { group, .. }) if group == g)
            && !f.alt
            && let Some(h) = f.held
        {
            let landed =
                now.saturating_add(self.snap_group(h, f.channels, g, now, RELEASE_SNAP, f.view));
            to = Some(landed);
        }
        if r.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else if r.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        made.align = to.filter(|&t| t != now);
        made.grip = (
            rect,
            r.hovered() || r.dragged(),
            r.has_focus() && f.keyboard,
        );
        made
    }

    /// Each head band's group name, at the labels' size in ink right of the grips' column, over a
    /// hairline that runs from past it to the plot's right edge, as the web view's `#drawHeads`.
    pub(super) fn paint_heads(&self, ui: &Ui, layout: &Layout) {
        let Some(shape) = self.shape.as_deref() else {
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
    pub(super) fn paint_controls(ui: &Ui, layout: &Layout, controls: &Controls, p: &Palette) {
        let clip = layout.rect.intersect(ui.clip_rect());
        let painter = ui.painter().with_clip_rect(clip);
        for &(rect, hot, ring) in &controls.grips {
            if hot {
                painter.rect_filled(rect, 4.0, p.wash);
            }
            for y in [-6.0, 0.0, 6.0] {
                painter.circle_filled(rect.center() + vec2(0.0, y), 1.2, p.ink_2);
            }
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
        // A group's alignment beside the pointer, on the side of it with room, in a raised box.
        if let Some((at, words)) = &controls.says {
            let text = painter.layout_no_wrap(words.clone(), p.figures.clone(), p.ink);
            let size = text.size() + 2.0 * SAYS_PAD;
            let right = at.x + SAYS_OFF.x + size.x > layout.rect.right();
            let left = if right {
                at.x - SAYS_OFF.x - size.x
            } else {
                at.x + SAYS_OFF.x
            };
            let min = pos2(
                left.max(layout.rect.left()),
                (at.y - SAYS_OFF.y).max(layout.rect.top()),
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

    /// The grips' words as testdata/view/shape.json has them, which the web's shaping editor is
    /// held to too: its `grip_label` and `aligned_by` rows. The view core's tests read the rest.
    #[test]
    fn a_grip_says_what_the_shared_table_says() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/view/shape.json"
        );
        let table: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let (mut failures, mut rows) = (Vec::new(), 0);
        for group in table["tests"].as_array().unwrap() {
            let name = group["name"].as_str().unwrap();
            for (i, row) in group["rows"].as_array().unwrap().iter().enumerate() {
                let a = &row["args"];
                let f = row["fn"].as_str().unwrap();
                if !["grip_label", "aligned_by"].contains(&f) {
                    continue;
                }
                let (timebase, step) = (ratio(&a["timebase"]), ratio(&a["step"]));
                let got = match f {
                    "grip_label" => grip_label(
                        a["name"].as_str().unwrap(),
                        a["moved"].as_i64().unwrap(),
                        timebase,
                        step,
                        a["group"].as_bool().unwrap(),
                    ),
                    _ => aligned_by(
                        a["aligned"].as_i64().unwrap(),
                        timebase,
                        step,
                        a["snapped"].as_bool().unwrap(),
                    ),
                };
                rows += 1;
                if got != row["expect"] {
                    failures.push(format!("{name} [{i}]: {got:?}"));
                }
            }
        }
        assert!(rows >= 10, "{rows} rows");
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}
