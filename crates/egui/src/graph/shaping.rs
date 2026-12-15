//! What a graph that shapes its rows lays over them (`Graph::shaping`), as the web view's shaping
//! editor does: each row's grip in the names column, which moves its channel in time and its row
//! among the rows, a bar at each end of its channel's kept span, which trims it, and a head band
//! with its group's name above each group's rows.

use std::ops::Range;

use egui::{
    Align2, CursorIcon, Id, Key, PointerButton, Rect, Sense, Stroke, StrokeKind, Ui, WidgetInfo,
    pos2, vec2,
};
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::readouts::format_interval;
use escapement_tickwave_view::shape::{held_keep, key_step, snap};
use escapement_tickwave_view::{ChannelKind, Drawn};

use super::{Graph, Layout, Memory, ShapeChange, View, shown_name, take_keys};
use crate::keyboard;
use crate::palette::Palette;
use crate::probe::Row;
use crate::viewer::{Facts, Held};

/// A grip's width, at the names column's left, as the web view's `GRIP_PX`.
pub(super) const GRIP: f32 = 14.0;
/// How near another row's edge a grip, or its own row's edge a bar, lands on it, in points, as
/// the web view's `SNAP_PX`.
const SNAP: f64 = 6.0;
/// The width a bar takes the pointer over, about its line.
const BAR: f32 = 8.0;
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

/// A drag under way on a grip or a bar.
#[derive(Clone, Copy, Debug)]
pub(super) enum ShapeDrag {
    /// A grip's: its channel, the pointer's x where it took hold, and the channel's move then.
    Grip {
        channel: usize,
        from: f32,
        offset: i64,
    },
    /// A bar's: its channel and the end of the kept span it sets.
    Bar { channel: usize, end: End },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum End {
    Start,
    End,
}

/// A row a grip shapes: its place in the rows' order, its channel and its rect.
struct Shaped {
    place: usize,
    channel: usize,
    rect: Rect,
}

/// A bar at an end of a channel's kept span where the window shows it: that end, in the
/// channel's own ticks, its x, and the rect it takes the pointer over.
struct Bar {
    end: End,
    own: i64,
    x: f32,
    rect: Rect,
}

/// What the grips and bars draw over the graph once it is drawn: each grip's rect, whether the
/// pointer is on it or drags it, and whether it has the keys' focus; each bar's rect, x, and
/// whether it shows at full ink.
#[derive(Default)]
pub(super) struct Controls {
    grips: Vec<(Rect, bool, bool)>,
    bars: Vec<(Rect, f32, bool)>,
}

/// A change to the host's shape a frame makes.
enum Edit {
    Offset(usize, i64),
    Keep(usize, Option<Range<i64>>),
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
                shown.then(|| Bar {
                    end,
                    own,
                    x,
                    rect: Rect::from_x_y_ranges(x - BAR / 2.0..=x + BAR / 2.0, rect.y_range()),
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
        let mut bands = Vec::new();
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

    /// The further move that lands an edge of `channel`, its own move set to `to`, on an edge of
    /// another of `rows` as drawn, within `SNAP` points across `view`: the web's `#snapMove`. The
    /// window is the view's whole ticks, its last, at the plot's right edge, among them, as the
    /// web's `[ceil(start), floor(end) + 1)`.
    fn snap_move(&self, held: &Held, rows: &[usize], channel: usize, to: i64, view: &View) -> i64 {
        let Some(mine) = Self::held_edges(held, channel) else {
            return 0;
        };
        let others: Vec<Vec<i64>> = (rows.iter())
            .filter(|&&c| c != channel)
            .filter_map(|&c| {
                let d = self
                    .whole_move(c)
                    .saturating_sub(Self::held_offset(held, c));
                let edges = Self::held_edges(held, c)?;
                Some(edges.into_iter().map(|t| t.saturating_add(d)).collect())
            })
            .collect();
        let others: Vec<&[i64]> = others.iter().map(Vec::as_slice).collect();
        let align = self
            .whole_move(channel)
            .saturating_sub(self.offset(channel));
        let by = (to.saturating_add(align)).saturating_sub(Self::held_offset(held, channel));
        let w = &view.window;
        let window = w.start..w.end.saturating_add(1);
        snap(&[&mine], &others, by, window, SNAP * view.per).unwrap_or(0)
    }

    /// Where a bar of `channel` dropped at axis tick `tick` sets its end, in the channel's own
    /// ticks: on the channel's own nearest edge as drawn within `SNAP` points, else `tick` to the
    /// nearest whole tick, as the web view's `#snapped` rounds it.
    fn bar_end(&self, held: Option<&Held>, channel: usize, tick: f64, view: &View) -> i64 {
        let d = self.whole_move(channel);
        let edge = held.and_then(|h| {
            let shift = d.saturating_sub(Self::held_offset(h, channel));
            let drawn: Vec<i64> = (Self::held_edges(h, channel)?.into_iter())
                .map(|t| t.saturating_add(shift))
                .collect();
            let at = tick.round() as i64;
            let w = &view.window;
            let window = w.start..w.end.saturating_add(1);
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
            h.steps.get(at).copied()
        })
        .unwrap_or(Ratio::ONE)
    }

    /// The frame's grips and bars, as the web view's shaping editor has them. A grip's drag
    /// sideways moves its channel, an edge of it landing on another row's edge shown within
    /// `SNAP` points unless Alt is held; up or down over another row moves its row there. With
    /// its focus, ← → move the channel a point's worth of ticks (`key_step`), ten with Shift, and
    /// ↑ ↓ its row. A bar's drag sets its end of the kept span, landing on the channel's own edge
    /// shown within `SNAP` points; with its focus, ← → move that end, and Home a start bar and End
    /// an end bar to the data's own. While a drag holds a grip or a bar, the moves wait for its
    /// let-go (`Memory::holding`). What changed, and what the controls draw once the graph is
    /// drawn.
    #[expect(
        clippy::too_many_arguments,
        reason = "the frame's layout, facts, answer held and view, and what it keeps"
    )]
    pub(super) fn shape_controls(
        &mut self,
        ui: &Ui,
        id: Id,
        layout: &Layout,
        facts: &Facts,
        held: Option<&Held>,
        view: &View,
        memory: &mut Memory,
    ) -> (Option<ShapeChange>, Controls) {
        let mut controls = Controls::default();
        if self.shape.is_none() {
            return (None, controls);
        }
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
        let (mut moved, mut trimmed, mut reordered) = (None, None, None);
        let mut dragging = false;
        for row in &rows {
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
                let at = match offset {
                    0 => "where it was recorded".to_owned(),
                    d => format!(
                        "{} {} than recorded",
                        format_interval(d.saturating_abs(), facts.timebase, step),
                        if d > 0 { "later" } else { "earlier" }
                    ),
                };
                WidgetInfo::labeled(
                    egui::Role::Group,
                    true,
                    format!(
                        "Move {name}, now {at}. Left and right move it in time, with Shift \
                         further; up and down move its row."
                    ),
                )
            });
            ui.ctx()
                .accesskit_node_builder(g.id, |node| node.set_role_description("move grip"));
            if g.has_focus() {
                let mut now = offset;
                for (key, shift) in take_keys(ui, &GRIP_KEYS) {
                    let by = key_step(view.per, shift);
                    match key {
                        Key::ArrowLeft | Key::ArrowRight => {
                            let sign = if key == Key::ArrowLeft { -1 } else { 1 };
                            now = now.saturating_add(sign * by);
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
                let mut to = None;
                if b.has_focus() {
                    for (key, shift) in take_keys(ui, &BAR_KEYS) {
                        let by = key_step(view.per, shift);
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
                if b.drag_started() {
                    b.request_focus();
                }
                if b.drag_started_by(PointerButton::Primary) {
                    memory.shape_drag = Some(ShapeDrag::Bar {
                        channel: c,
                        end: bar.end,
                    });
                    memory.holding = true;
                }
                if b.dragged_by(PointerButton::Primary)
                    && let Some(ShapeDrag::Bar { channel, end }) = memory.shape_drag
                    && (channel, end) == (c, bar.end)
                    && let Some(p) = pointer
                {
                    dragging = true;
                    to = Some(self.bar_end(held, c, view.tick(p.x), view));
                }
                if let Some(to) = to {
                    let kept = (self.shape.as_deref())
                        .and_then(|s| s.keep(c))
                        .unwrap_or(span.clone());
                    let keep = match bar.end {
                        End::Start => to..kept.end,
                        End::End => kept.start..to,
                    };
                    let keep = held_keep(keep, span.clone());
                    if self.shape.as_deref().is_some_and(|s| s.keep(c) != keep) {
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
        // A drag that ended, or whose control is gone, holds the moves no longer.
        if !dragging && memory.shape_drag.take().is_some() {
            memory.holding = false;
        }
        if let Some(shape) = self.shape.as_deref_mut() {
            for edit in edits {
                match edit {
                    Edit::Offset(c, d) => shape.set_offset(c, d),
                    Edit::Keep(c, k) => shape.set_keep(c, k),
                }
            }
        }
        let change = (reordered)
            .or(moved.map(|channel| ShapeChange::Moved { channel }))
            .or(trimmed.map(|channel| ShapeChange::Trimmed { channel }));
        (change, controls)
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
        let plot = ui
            .painter()
            .with_clip_rect(layout.plot.intersect(ui.clip_rect()));
        for &(rect, x, lit) in &controls.bars {
            let ink = p.ink.gamma_multiply(if lit { 1.0 } else { BAR_REST });
            let line = [pos2(x, rect.top() + 2.0), pos2(x, rect.bottom() - 2.0)];
            plot.line_segment(line, Stroke::new(2.0, ink));
        }
    }
}
