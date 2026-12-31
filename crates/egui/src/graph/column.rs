//! A graph whose names stand in a column with their readings (`Graph::names_column`): the time
//! axis and the lane of notes over the rows, the rows a decode lists among the graph's own, the
//! grips that move them, and the slide from one order to the next.

use egui::layers::ShapeIdx;
use egui::{EventFilter, Rangef};
use escapement_tickwave_words::tr;

use super::*;
use crate::cells;
use crate::column::{self, Block, Column, ListedRow, Listing, Moment, Placed, grip_rect, landed};

/// The most of what the host shows of a graph that rows kept at its top take (`Graph::kept`), as the
/// web view has it: with less left for the others they scroll with them.
const MOST_KEPT: f32 = 0.6;

/// Rows the reader moved by their grip (`Graph::names_column`): the host puts `channels`, in this
/// order, before channel `before` in its order of channels, or last where that is None. They are
/// one channel, an overlaid row's, or every channel the decoders of one row read.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct RowsMoved {
    pub channels: Vec<usize>,
    pub before: Option<usize>,
}

/// Where a decode draws the rows it listed: each row in the listing's order; where the plot starts;
/// what shows of the plot from its top to its foot; whether the selected item's stretch is washed
/// over that; the tick the names read at; and the parts the rows show in.
#[derive(Clone, Debug)]
#[cfg_attr(
    not(feature = "decode"),
    expect(dead_code, reason = "a decode draws in them")
)]
pub(crate) struct HeldRows {
    pub rows: Vec<HeldRow>,
    pub plot: f32,
    pub shows: Rangef,
    pub washed: bool,
    pub at: Option<i64>,
    pub parts: Vec<HeldPart>,
}

/// Where a listed row lies across the graph, a channel's the line of its name and `Rect::NOTHING` for
/// one that has none; and whether it is kept in sight.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(
    not(feature = "decode"),
    expect(dead_code, reason = "a decode draws in them")
)]
pub(crate) struct HeldRow {
    pub rect: Rect,
    pub kept: bool,
}

/// What shows of the rows of one `Part`, and the shape the graph kept for their plots, under its
/// cursors.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(
    not(feature = "decode"),
    expect(dead_code, reason = "a decode draws in them")
)]
pub(crate) struct HeldPart {
    pub clip: Rect,
    pub plots: ShapeIdx,
}

/// What a frame had in the names' column.
#[derive(Clone, Debug, Default)]
pub(crate) struct InColumn {
    /// Where the rows a decode listed lie.
    #[cfg_attr(
        not(feature = "decode"),
        expect(dead_code, reason = "a decode draws its rows there")
    )]
    pub held: Option<HeldRows>,
    /// The rows from the top, as the reader moves them.
    pub places: Vec<Place>,
    /// The channel of the name pressed in that frame, and the name's button.
    pub pressed: Option<(usize, egui::Response)>,
    /// The overlaid rows, each by its label and its channels.
    #[cfg_attr(
        not(feature = "decode"),
        expect(dead_code, reason = "a channel's sheet reads them")
    )]
    pub overlaid: Vec<(String, Vec<usize>)>,
    /// With `Graph::shares`, the rows of analog channels from the top, each by its name and its first
    /// channel.
    #[cfg_attr(
        not(feature = "decode"),
        expect(dead_code, reason = "a channel's sheet reads them")
    )]
    pub analog: Vec<(String, usize)>,
}

/// What the grips did in a frame.
#[derive(Default)]
pub(super) struct Gripped {
    pub moved: Option<RowsMoved>,
    pub share: Option<Share>,
    /// Each grip's rect, whether it is lit, and whether the keys gave it the focus.
    grips: Vec<(Rect, bool, bool)>,
    /// The block that the one dragged joins if it is let go now.
    onto: Option<usize>,
}

/// What a row is from frame to frame: a channel's, or a decode's by its key.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Same {
    Channel(usize),
    Held(egui::Id),
    Under(usize),
    Made,
}

/// A grip held: the channel that stands for its block, and the one the block stood before when the
/// drag began.
#[derive(Clone, Copy, Debug)]
struct Holding {
    channel: usize,
    before: Option<usize>,
}

/// Rows sliding to where another order put them: since when, and how far each was from there.
#[derive(Clone, Debug)]
struct Slide {
    since: f64,
    from: Vec<(Same, f32)>,
}

/// What the column keeps from frame to frame: each row's top from the graph's as drawn last, the
/// slide and the grip's drag under way, and the channels the sidecar has painted in an answer.
#[derive(Clone, Debug, Default)]
pub(super) struct Kept {
    tops: Vec<(Same, f32)>,
    slide: Option<Slide>,
    holding: Option<Holding>,
    pub painted: Vec<usize>,
}

/// Where a graph's parts lie down it: its strip, its time axis, its lane of notes, what shows of
/// its rows, where they start, and the height they share.
pub(super) struct Down {
    pub strip: f32,
    pub axis: f32,
    pub notes: f32,
    pub plot: Rangef,
    pub from: f32,
    pub room: f32,
}

/// Where a frame drew the names.
#[derive(Default)]
pub(super) struct Named {
    /// How far down each row's is, by its place.
    pub lines: Vec<f32>,
    /// Where what says when they read starts, over them.
    pub when: Option<f32>,
    /// Where a decode draws the rows it listed, over the graph's own and under its cursors.
    pub held: Option<HeldRows>,
    /// What was done at the names.
    pub presses: cells::Presses,
}

impl<'a> Graph<'a> {
    /// Arranges the graph as tickwave's own viewer has it. The time axis and the lane of notes lie
    /// over the rows and stay in sight while those scroll. The names stand in a column as wide for
    /// every recording, cut before a figure is and shown whole under the pointer, each after a grip
    /// that moves its row (`Shown::rows_moved`), by a drag or its keys (`keys::ROW`). Each row reads
    /// there what its channel does at the pointer. A press on an analog row's scale fits it to what
    /// the window shows, or where it fits already goes back to the whole recording's (`Y::Whole`),
    /// which Home sets too. The key of who drives a wire stands under the wire's name.
    ///
    /// Off, the default, the time axis lies under the rows and the names column holds only names
    /// and scales.
    pub fn names_column(mut self, on: bool) -> Self {
        self.column = on.then(Column::default);
        self.overview = self.overview.filter(|_| on);
        self
    }

    /// Keeps the rows of the first `channels` of `Graph::order` in sight over the others as those
    /// scroll, under the time axis and the lane of notes, in a graph with `names_column` whose rows
    /// aren't shaped. What moves as one is kept whole. They scroll with the rest where they'd take
    /// more than three fifths of what the host shows of the graph.
    ///
    /// A grip then moves a row among those kept, or among the others: `Shown::rows_moved` never
    /// takes one across.
    pub fn kept(mut self, channels: usize) -> Self {
        self.kept = Some(channels);
        self
    }

    /// Has each channel's name in the column of `names_column` be a button, for a sheet of the host's
    /// with what can be done with its row (`ChannelSheet`): `Shown::name_pressed` says which was
    /// pressed. `open` is the channel whose sheet shows. An overlaid row's is its label. The names that
    /// `taking` leaves to the host stay the host's.
    pub fn name_buttons(mut self, open: Option<usize>) -> Self {
        self.name_buttons = Some(open);
        self
    }

    /// The channels it draws as a decode lists its rows: its traces, its lanes and the host's order.
    #[cfg(feature = "decode")]
    pub(crate) fn channels(&self) -> (Vec<usize>, &'a [usize], &'a [usize]) {
        (self.trace_channels().collect(), self.lanes, self.order)
    }

    /// Whether the rows are being shaped, each channel by its own.
    #[cfg(feature = "decode")]
    pub(crate) fn is_shaping(&self) -> bool {
        self.shape.is_some()
    }

    /// The column with the rows a decode lists, those of the graph's `lanes` that have one, the
    /// channels it paints with their roles, and what the rows read at while the pointer is on none.
    #[cfg(feature = "decode")]
    pub(crate) fn listed(
        mut self,
        listing: &'a Listing,
        lanes: &'a [usize],
        keyed: &'a [(usize, Vec<Role>)],
        at: Option<Moment>,
    ) -> Self {
        self.lanes = lanes;
        self.column = Some(Column {
            listing: Some(listing),
            keyed,
            at,
        });
        self
    }

    pub(super) fn listing(&self) -> Option<&'a Listing> {
        self.column.as_ref()?.listing
    }

    /// The first wire of the rows that move with the decode's `k`th, where that is the first of them:
    /// `block` is the last such rows met.
    pub(super) fn wire_under(&self, k: usize, block: &mut Option<usize>) -> Option<usize> {
        let listing = self.listing()?;
        let of = listing.held(k)?.0.block;
        let first = listing.rows.iter().find(|r| r.block == of)?;
        let starts = !matches!(first.row, ListedRow::Channel(_)) && block.replace(of) != Some(of);
        let wires = &listing.blocks[of].1;
        wires.first().copied().filter(|_| starts)
    }

    /// The channels folded away under the decode's `k`th row, where that is the first of those that
    /// move with it: `block` is the last such rows met.
    pub(super) fn folded_under(
        &self,
        k: usize,
        block: &mut Option<usize>,
    ) -> impl Iterator<Item = usize> + use<'a> {
        let under = self.listing().and_then(|listing| {
            let of = listing.held(k)?.0.block;
            let first = block.replace(of) != Some(of);
            first.then_some((listing, &listing.blocks[of].1))
        });
        (under.into_iter()).flat_map(|(listing, channels)| {
            let folded = |c: &usize| listing.folded.contains(c);
            channels.iter().copied().filter(folded)
        })
    }

    /// Where the parts lie down a graph at `rect`, of which `shown` is in sight, the rows' head
    /// bands `banded` tall in all.
    pub(super) fn down(&self, rect: Rect, shown: Rect, plan: &Plan, banded: f32) -> Down {
        if self.column.is_some() {
            let over = plan.over + plan.strip + AXIS_HEIGHT + plan.band;
            let first = rect.top().max(shown.top()).min(rect.bottom() - over);
            let strip = first + plan.over;
            let axis = strip + plan.strip;
            let top = first + over;
            return Down {
                strip,
                axis,
                notes: axis + AXIS_HEIGHT,
                plot: Rangef::new(top, rect.bottom().min(shown.bottom()).max(top)),
                from: rect.top() + over,
                room: rect.height() - over - banded,
            };
        }
        // The strip and the time axis stay in sight where the graph is taller than what shows of
        // it, the rows scrolling between them.
        let foot = rect.bottom() - plan.key - AXIS_HEIGHT;
        let strip = rect.top().max(shown.top()).min(foot - plan.strip);
        let top = strip + plan.strip;
        let axis = foot.min(shown.bottom() - AXIS_HEIGHT).max(top);
        let notes = rect.top() + plan.strip;
        Down {
            strip,
            axis,
            notes,
            plot: Rangef::new(top, axis),
            from: notes + plan.band,
            room: foot - notes - plan.band - banded,
        }
    }

    /// The graph laid out for this frame at `time`, its rows on their way to an order they have only
    /// just taken, and how they were sized.
    pub(super) fn placed(
        &self,
        ui: &mut Ui,
        facts: &Facts,
        held: Option<&Held>,
        notes: usize,
        (memory, time): (&mut Memory, f64),
    ) -> (Layout, Heights) {
        self.see_painted(facts, held, memory);
        let (mut layout, heights) = self.layout(ui, facts, notes, &memory.column.painted);
        self.on_axis_line(&mut layout);
        self.slide(ui, &mut layout, memory, time);
        (layout, heights)
    }

    /// The column over the rows of `layout`.
    pub(super) fn columned(&self, layout: &Layout, facts: &Facts) -> Option<Placed> {
        self.column.as_ref()?;
        let listing = self.listing();
        let traces: Vec<usize> = self.trace_channels().collect();
        let mut blocks: Vec<(Option<usize>, Block)> = Vec::new();
        let mut insets = Vec::new();
        for (place, &r) in layout.order.iter().enumerate() {
            // It goes where the lane over it does.
            if let (Row::Under(_) | Row::Made(None), Some((_, over))) = (r, blocks.last_mut()) {
                (over.rows.end, over.span.max) = (place + 1, layout.row(r).bottom());
                insets.push(insets[place - 1]);
                continue;
            }
            let channels: Vec<usize> = match r {
                Row::Trace(i) => layout.row_traces(i).map(|t| traces[t]).collect(),
                Row::Lane(k) | Row::Under(k) | Row::Made(Some(k)) => vec![self.lanes[k]],
                Row::Held(_) | Row::Made(None) => Vec::new(),
            };
            let listed = listing.and_then(|l| match r {
                Row::Held(k) => l.held(k).map(|h| h.0),
                _ => l.channel(channels[0]),
            });
            insets.push(listed.map_or(0.0, |l| l.inset));
            let span = layout.row(r).y_range();
            let of = listed.map(|l| l.block);
            if let Some((was, b)) = blocks.last_mut()
                && of.is_some()
                && *was == of
            {
                (b.rows.end, b.span.max) = (place + 1, span.max);
                continue;
            }
            let (name, mut all) = match listing.zip(of) {
                // The listing knows a row of several by its first alone.
                Some((l, b)) if channels.len() < 2 => l.blocks[b].clone(),
                _ => (self.row_name(layout, facts, r, whole_name), Vec::new()),
            };
            all.extend(channels);
            let at = |c: &usize| self.order.iter().position(|o| o == c);
            all.sort_by_key(|c| (at(c).is_none(), at(c), *c));
            all.dedup();
            let rows = place..place + 1;
            blocks.push((
                of,
                Block {
                    rows,
                    span,
                    channels: all,
                    name,
                },
            ));
        }
        let gutter = layout.gutter;
        let over = Rangef::new(
            layout.plot.top() - layout.label_row - 10.0,
            layout.plot.top(),
        );
        let blocks: Vec<Block> = blocks.into_iter().map(|(_, b)| b).collect();
        let first = match self.shape {
            Some(_) => &[],
            None => &self.order[..self.kept.unwrap_or_default().min(self.order.len())],
        };
        let is_kept = |b: &&Block| b.channels.iter().any(|c| first.contains(c));
        Some(Placed {
            marks: gutter.right() - column::MARKS,
            corner: Rect::from_x_y_ranges(gutter.x_range(), over),
            kept: blocks.iter().take_while(is_kept).count(),
            blocks,
            insets,
        })
    }

    /// Moves the rows kept of `layout`, whose first row starts at `from`, down to the plot's top where
    /// that is under them, as far as the graph's foot leaves room, unless they take too much of the
    /// `shown` points the host shows of the graph.
    pub(super) fn stay(&self, layout: &mut Layout, from: f32, shown: f32) {
        let Some(mut placed) = layout.column.take() else {
            return;
        };
        if let Some(last) = placed.kept.checked_sub(1) {
            let (foot, rows) = (placed.blocks[last].span.max, placed.blocks[last].rows.end);
            if foot - from <= MOST_KEPT * shown {
                let by = (layout.plot.top() - from).min(layout.rect.bottom() - foot);
                let by = by.max(0.0);
                for place in 0..rows {
                    layout.move_row(layout.order[place], by);
                }
                for block in &mut placed.blocks[..=last] {
                    block.span = Rangef::new(block.span.min + by, block.span.max + by);
                }
                layout.stays = Some(Stays {
                    rows,
                    foot: foot + by,
                    over: by > 0.0,
                });
            }
        }
        layout.column = Some(placed);
    }

    /// Slides the rows of `layout` from where the last frame drew them to where they lie now, where
    /// their order is another, unless the graph's motion is off. In a picture they are there at
    /// once, and in the frame after it back.
    fn slide(&self, ui: &Ui, layout: &mut Layout, memory: &mut Memory, time: f64) {
        if layout.column.is_none() || !self.grips {
            return;
        }
        let top = layout.rect.top();
        let traces: Vec<usize> = self.trace_channels().collect();
        let now: Vec<(Same, f32)> = (layout.order.iter())
            .map(|&r| {
                let same = match r {
                    Row::Trace(i) => Same::Channel(traces[i]),
                    Row::Lane(k) => Same::Channel(self.lanes[k]),
                    Row::Under(k) => Same::Under(self.lanes[k]),
                    Row::Made(_) => Same::Made,
                    Row::Held(k) => (self.listing().and_then(|l| l.held(k)))
                        .map_or(Same::Channel(usize::MAX), |h| Same::Held(h.2)),
                };
                (same, layout.row(r).top() - top)
            })
            .collect();
        let kept = &mut memory.column;
        let same = |a: &[(Same, f32)]| a.iter().map(|x| x.0).eq(now.iter().map(|x| x.0));
        if !kept.tops.is_empty() && !same(&kept.tops) {
            let was = |s: Same| kept.tops.iter().find(|t| t.0 == s).map(|t| t.1);
            let from = (now.iter())
                .filter_map(|&(s, y)| Some((s, was(s)? - y)))
                .filter(|(_, d)| *d != 0.0)
                .collect();
            kept.slide = Some(Slide { since: time, from });
        }
        let left = (kept.slide.as_ref())
            .map(|s| 1.0 - ((time - s.since) / EASE).clamp(0.0, 1.0) as f32)
            .filter(|&k| k > 0.0 && self.motion && memory.costs.iter().any(|&c| c <= FRAME));
        kept.tops = now;
        let Some(left) = left else {
            kept.slide = None;
            return;
        };
        for (place, (same, y)) in kept.tops.iter_mut().enumerate() {
            let from = kept.slide.iter().flat_map(|s| &s.from);
            if let Some(&(_, d)) = from.into_iter().find(|(s, _)| s == same) {
                // Quick at first, settling into place, as a zoom step eases.
                let d = d * left.powi(3);
                layout.move_row(layout.order[place], d);
                *y += d;
            }
        }
        ui.ctx().request_repaint();
    }

    /// The grip of each block of rows, on its first row's cell: a drag moves the block past each
    /// neighbour whose middle the pointer passes, and with the focus ↑ and ↓ move it one place.
    /// Escape while one drags puts it back. With `shares`, let go over the middle of another row it
    /// joins that one.
    pub(super) fn row_grips(
        &self,
        ui: &mut Ui,
        (id, clip): (egui::Id, Rect),
        (layout, facts): (&Layout, &Facts),
        memory: &mut Memory,
    ) -> Gripped {
        let mut did = Gripped::default();
        // While the rows are shaped each has a grip of its own, which moves its row too.
        let gripped = self.shape.is_none() && !self.bare;
        let Some(placed) = layout.column.as_ref().filter(|_| gripped) else {
            return did;
        };
        let blocks = &placed.blocks;
        let whole = ui.clip_rect();
        let keyboard = keyboard::keyboard_last(ui.ctx());
        let mut held = false;
        for (at, b) in blocks.iter().enumerate() {
            let first = layout.order[b.rows.start];
            let row = named_at(layout, first);
            ui.set_clip_rect(layout.seen_of(first).intersect(clip));
            let rect = grip_rect(Rect::from_x_y_ranges(
                layout.gutter.x_range(),
                row.y_range(),
            ));
            let g = ui.interact(rect, id.with(("row grip", b.channels[0])), Sense::drag());
            g.widget_info(|| {
                WidgetInfo::labeled(egui::Role::Group, true, tr!("Move {name}", name = b.name))
            });
            (ui.ctx()).accesskit_node_builder(g.id, |n| n.set_role_description(tr!("move grip")));
            if g.drag_started() {
                g.request_focus();
            }
            if g.has_focus() {
                // The arrows are the grip's, not egui's move of the focus.
                let filter = EventFilter {
                    vertical_arrows: true,
                    ..EventFilter::default()
                };
                ui.memory_mut(|m| m.set_focus_lock_filter(g.id, filter));
                for (key, _) in KEYS.taken(ui.ctx(), keys::ROW) {
                    let to = match key {
                        Key::ArrowUp => at.checked_sub(1),
                        _ => Some(at + 1),
                    };
                    let to = to.filter(|to| placed.mates(at).contains(to));
                    did.moved = to.map(|to| moved_to(blocks, at, to)).or(did.moved);
                }
            }
            if g.dragged_by(PointerButton::Primary) {
                held = true;
                let to = self.dragged_to(ui, placed, at, memory);
                did.onto = self.joins(ui, (layout, facts), at).map(|(k, _)| k);
                // Over the middle of one it would join, the order stays as it is.
                did.moved = to.filter(|_| did.onto.is_none()).or(did.moved);
            }
            let lit = g.hovered() || g.dragged();
            did.grips.push((rect, lit, g.has_focus() && keyboard));
            g.on_hover_and_drag_cursor(match held {
                true => CursorIcon::Grabbing,
                false => CursorIcon::Grab,
            })
            .on_hover_ui(|ui| grip_said(ui, &b.name));
        }
        ui.set_clip_rect(whole);
        if !held
            && let Some(was) = memory.column.holding.take()
            && let Some(at) = blocks.iter().position(|b| b.channels[0] == was.channel)
        {
            let released = ui.input(|i| i.pointer.button_released(PointerButton::Primary));
            let onto = (self.joins(ui, (layout, facts), at)).filter(|_| released);
            did.share = onto.map(|(_, share)| share);
            // egui ends a drag on Escape itself. What joins another row goes from where it was.
            let back = did.share.is_some() || KEYS.take(ui.ctx(), keys::DRAG, Key::Escape);
            did.moved = (back && next_to(blocks, at) != was.before).then(|| RowsMoved {
                channels: blocks[at].channels.clone(),
                before: was.before,
            });
        }
        did
    }

    /// Where the grip of block `at` of those `placed`, held by the pointer, moves it this frame.
    fn dragged_to(
        &self,
        ui: &Ui,
        placed: &Placed,
        at: usize,
        memory: &mut Memory,
    ) -> Option<RowsMoved> {
        let (blocks, mates) = (&placed.blocks, placed.mates(at));
        let b = &blocks[at];
        let holding = memory.column.holding.get_or_insert(Holding {
            channel: b.channels[0],
            before: next_to(blocks, at),
        });
        if holding.channel != b.channels[0] {
            return None;
        }
        let y = ui.input(|i| i.pointer.interact_pos())?.y;
        let among = &blocks[mates.clone()];
        let heights: Vec<f32> = among.iter().map(|b| b.span.span()).collect();
        let to = mates.start + landed(&heights, among[0].span.min, at - mates.start, y);
        (to != at).then(|| moved_to(blocks, at, to))
    }

    /// The grips' dots, where they are drawn, and what a grip lit or focused has round it; and the row
    /// that the one dragged would join.
    fn paint_grips(&self, ui: &Ui, layout: &Layout, did: &Gripped) {
        let p = self.palette;
        if let Some(k) = did.onto {
            self.paint_onto(ui, layout, k);
        }
        let blocks = layout.column.iter().flat_map(|placed| &placed.blocks);
        for (b, &(rect, lit, ring)) in blocks.zip(&did.grips).filter(|_| self.grips) {
            let seen = layout.seen_of(layout.order[b.rows.start]);
            let painter = ui.painter().with_clip_rect(seen);
            grip::dots(p, &painter, rect.center(), lit || ring);
            if ring {
                painter.rect_stroke(rect, 4.0, Stroke::new(1.5, p.ink), StrokeKind::Inside);
            }
        }
    }

    /// Where a decode draws the rows it listed, in `parts`: `lines` how far down each row's name is, by
    /// its place, and `at` the tick the names read at.
    fn held_rows(
        &self,
        ui: &Ui,
        f: &draw::Frame<'_>,
        lines: &[f32],
        at: Option<i64>,
        parts: Vec<HeldPart>,
    ) -> Option<HeldRows> {
        let layout = f.layout;
        let listing = self.listing()?;
        let traces: Vec<usize> = self.trace_channels().collect();
        let across = |y: Rangef| Rect::from_x_y_ranges(layout.rect.x_range(), y);
        let mut held = 0;
        let rows = listing.rows.iter().map(|r| {
            let (rect, row) = match r.row {
                ListedRow::Channel(c) => (layout.order.iter())
                    .position(|r| match *r {
                        Row::Trace(i) => traces[i] == c,
                        Row::Lane(k) | Row::Made(Some(k)) => self.lanes[k] == c,
                        Row::Held(_) | Row::Under(_) | Row::Made(None) => false,
                    })
                    .map_or((Rect::NOTHING, None), |place| {
                        let at = across(Rangef::point(lines[place]));
                        (at, Some(layout.order[place]))
                    }),
                ListedRow::Held { .. } => {
                    held += 1;
                    let row = Row::Held(held - 1);
                    (across(layout.row(row).y_range()), Some(row))
                }
            };
            HeldRow {
                rect,
                kept: row.is_some_and(|r| layout.keeps(r)),
            }
        });
        Some(HeldRows {
            rows: rows.collect(),
            plot: layout.plot.left(),
            shows: layout.plot.intersect(ui.clip_rect()).y_range(),
            washed: f.item.is_some(),
            at,
            parts,
        })
    }

    /// The rows in `clip`, with their heads, and with the column what the names read and when, their
    /// grips, and the lane of notes over them.
    pub(super) fn paint_rows(
        &self,
        ui: &mut Ui,
        clip: Rect,
        f: &mut draw::Frame<'_>,
        hover: Option<Pos2>,
        did: &Gripped,
    ) -> Named {
        let layout = f.layout;
        let mut moment = self.moment(f, hover);
        // Of what a host takes, how many are kept stands beside the time (`Rooms::over`).
        if let Some(moment) = moment.as_mut().filter(|_| self.table().is_some()) {
            moment.long = None;
        }
        let rows = layout.order.iter();
        let mut lines: Vec<f32> = rows.map(|&r| layout.row(r).center().y).collect();
        let mut parts = Vec::new();
        let mut presses = cells::Presses::default();
        for &part in layout.parts() {
            f.part = part;
            let clip = clip.intersect(layout.seen(part));
            clipped(ui, clip, |ui| {
                draw::graph(ui, f);
                self.paint_heads(ui, layout);
                if let Some(placed) = &layout.column {
                    let names = cells::Names {
                        says: self.table().map(|t| t.says),
                        fields: self.table().map_or(0.0, |t| t.fields),
                        buttons: self.name_buttons,
                        grips: self.grips,
                        shares: self.shares_rows(),
                    };
                    let of = (placed, &names);
                    cells::rows(ui, f, of, moment.as_ref(), &mut lines, &mut presses);
                }
                let plots = ui.painter().add(egui::Shape::Noop);
                parts.push(HeldPart { clip, plots });
            });
        }
        let at = moment.as_ref().map(|m| m.tick);
        let held = clipped(ui, clip, |ui| {
            self.paint_grips(ui, layout, did);
            if let Some(Stays {
                over: true, foot, ..
            }) = layout.stays
            {
                let line = Stroke::new(1.0, self.palette.hair);
                ui.painter().hline(layout.rect.x_range(), foot, line);
            }
            self.held_rows(ui, f, &lines, at, parts)
        });
        let mut named = Named {
            lines,
            when: None,
            held,
            presses,
        };
        if let Some(placed) = &layout.column {
            clipped(ui, f.visible, |ui| {
                if let Some(notes) = &f.notes {
                    notes.lane(ui, self.palette);
                }
                if let Some(moment) = moment.as_ref().filter(|_| !self.bare) {
                    let from = cells::corner(ui.painter(), self.palette, placed.corner, moment);
                    named.when = Some(from);
                }
            });
        }
        named
    }

    pub(super) fn in_column(
        &mut self,
        layout: &Layout,
        facts: &Facts,
        named: &mut Named,
    ) -> InColumn {
        self.state.overlay_right.extend(named.presses.right.take());
        let overlaid = layout.overlaid.iter().filter_map(|o| {
            let row = Row::Trace(o.traces.first()?.0);
            let channel = |&(t, _): &(usize, usize)| self.trace_channels().nth(t);
            let channels = o.traces.iter().filter_map(channel).collect();
            Some((self.row_name(layout, facts, row, shown_name), channels))
        });
        let blocks = layout.column.iter().flat_map(|placed| &placed.blocks);
        let analog = blocks.enumerate().filter_map(|(k, b)| {
            let channel = self.joinable(layout, facts, k)?;
            let row = layout.order[b.rows.start];
            Some((self.row_name(layout, facts, row, shown_name), channel))
        });
        InColumn {
            held: named.held.take(),
            places: self.places(layout),
            pressed: named.presses.name.take(),
            overlaid: overlaid.collect(),
            analog: analog.collect(),
        }
    }

    /// The channels shown, by name, which the lane of notes takes annotations on.
    pub(super) fn noted(&self, facts: &Facts) -> Vec<String> {
        let folded = self.listing().map_or(&[][..], |l| &l.folded);
        (self.trace_channels())
            .chain(self.lanes.iter().chain(folded).copied())
            .filter_map(|c| facts.channels.get(c).map(|c| c.name.clone()))
            .collect()
    }

    /// What the names read at: the pointer's tick where `hover` is on the plot, else what the decode
    /// has them read at.
    fn moment(&self, f: &draw::Frame<'_>, hover: Option<Pos2>) -> Option<Moment> {
        let column = self.column.as_ref()?;
        let Some(p) = hover.filter(|p| f.layout.plot.x_range().contains(p.x)) else {
            return column.at.clone();
        };
        let tick = f.view.tick(p.x).floor() as i64;
        Some(Moment {
            tick,
            span: None,
            time: format_interval(tick, f.facts.timebase, f.facts.step),
            long: None,
            marked: false,
        })
    }

    /// The channels the sidecar paints in the answer held, added to those it has been seen to.
    fn see_painted(&self, facts: &Facts, held: Option<&Held>, memory: &mut Memory) {
        if self.column.is_none() || facts.roles.is_empty() {
            return;
        }
        let seen = &mut memory.column.painted;
        for paint in held.iter().flat_map(|h| &h.answer.markers.paints) {
            let every = match paint.channels.is_empty() {
                true => 0..facts.channels.len(),
                false => 0..0,
            };
            let named = (paint.channels.iter())
                .filter_map(|c| facts.channels.iter().position(|i| i.name == *c));
            for c in every.chain(named) {
                if !seen.contains(&c) {
                    seen.push(c);
                }
            }
        }
    }

    /// The keys of who drives a channel: of the roles a decode paints it with, and where the sidecar
    /// does (`painted`) of all that declares. A channel has none where several all draw alike, for it
    /// would tell nothing.
    pub(super) fn keys(&self, ui: &Ui, facts: &Facts, painted: &[usize]) -> Vec<Keyed> {
        let Some(column) = &self.column else {
            return Vec::new();
        };
        let roles = self.roles(facts);
        let trace = self.palette.trace_colour(facts.stored.as_ref());
        let pens: Vec<_> = (roles.iter())
            .map(|r| {
                let on = (trace, ui.pixels_per_point());
                draw::role_pen_of(&roles, &r.name, self.palette, on)
            })
            .collect();
        let across = Rangef::new(0.0, names::width(ui.available_width(), self.gutter));
        let mut keys = Vec::new();
        let only = |c: &&usize| column.keyed.iter().all(|(k, _)| k != *c);
        let decoded = column.keyed.iter().map(|(c, on)| (*c, &on[..]));
        for (c, on) in decoded.chain(painted.iter().filter(only).map(|&c| (c, &[][..]))) {
            let declared = if painted.contains(&c) {
                &facts.roles[..]
            } else {
                &[]
            };
            let has = |k: &usize| (declared.iter().chain(on)).any(|r| r.name == roles[*k].name);
            let key: Vec<usize> = (0..roles.len()).filter(has).collect();
            if key.len() > 1 && key.iter().all(|&k| pens[k] == pens[key[0]]) {
                continue;
            }
            let listed = self.listing().and_then(|l| l.channel(c));
            let from = cells::NAME_AT + listed.map_or(0.0, |l| l.inset);
            let labels = key.iter().map(|&k| roles[k].label.as_str());
            let width = cells::reads_to(across) - from;
            let lines = cells::key_lines(ui.painter(), self.palette, labels, width);
            keys.push(Keyed {
                channel: c,
                roles: key,
                lines,
            });
        }
        keys
    }
}

/// Where the name of row `r` stands, which its grip is beside: of a digital channel being made, its field.
fn named_at(layout: &Layout, r: Row) -> Rect {
    match r {
        #[cfg(feature = "decode")]
        Row::Made(_) => super::two_levels::trace_of(layout.made),
        _ => layout.row(r),
    }
}

/// The channel that stands for the block after `at` in `blocks`.
fn next_to(blocks: &[Block], at: usize) -> Option<usize> {
    blocks.get(at + 1).map(|b| b.channels[0])
}

/// Block `at` of `blocks` moved to place `to` among them.
pub(super) fn moved_to(blocks: &[Block], at: usize, to: usize) -> RowsMoved {
    let next = if to > at { to + 1 } else { to };
    RowsMoved {
        channels: blocks[at].channels.clone(),
        before: blocks.get(next).map(|b| b.channels[0]),
    }
}

/// The tooltip of the grip of the rows named `name`: its keys drawn where the font has them.
fn grip_said(ui: &mut Ui, name: &str) {
    // As `on_hover_text` lays a tooltip out, in the font its words take.
    ui.set_max_width(ui.spacing().tooltip_width);
    let font = egui::FontSelection::Default.resolve(ui.style());
    ui.label(match keyboard::draws_arrows(ui, &font) {
        true => tr!(
            "Move {name}: drag it up or down, or press \u{2191} or \u{2193}",
            name
        ),
        false => tr!(
            "Move {name}: drag it up or down, or press the up or down arrow",
            name
        ),
    });
}
