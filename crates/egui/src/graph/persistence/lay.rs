//! A persistence view the reader sets up, in a graph's place (`Graph::lays`), arranged as the graph
//! is with `overview`: the whole recording small over the time axis, the window of that which the
//! view looks at, the view's own window under the axis, and its rows beside their names. What the
//! view is of stands over the rows, in words the reader changes (`says`).

mod rows;
mod says;

use std::sync::Arc;

use egui::{Key, Pos2, Rangef, Rect, Response, Sense, Stroke, Ui, vec2};
use escapement_tickwave_present::persistence::By;
use escapement_tickwave_view::persistence::Persistence;
use escapement_tickwave_words::tr;

use super::super::names;
use super::super::overview::{LANE, OVER, STRIP};
use super::super::{Frame, Graph, Memory, Overview};
use super::controls::{Areas, Persist};
use super::{Laid, Of, Table, draw_axis, draw_rows, draw_rule, fold_is, grid, stretched};
use crate::column::{self, Placed};
use crate::keys::{self, KEYS};
use crate::layout::{AXIS_HEIGHT, Layout, View};
use crate::lays::{Laying, part_of};
use crate::viewer::{Facts, FoldAsk, Folding, Held};
use crate::{CursorTools, Cursors, Folded, FoldedAnchor, Lays, ViewState, Window};

use std::ops::Range;

/// The room under the rows.
const FOOT: f32 = 48.0;
/// How tall a row's box is at most, and the room over and under it: this much of the row, between
/// these.
const TALLEST: f32 = 520.0;
const APART: f32 = 0.14;
const APART_IN: (f32, f32) = (4.0, 20.0);
/// The least part of the recording that a drag leaves for the view to look at.
const PART: i64 = 200;
/// The view's own state, under its graph's id.
const LAY: &str = "a view set up";

/// What a view keeps from frame to frame beside what `Lays` does.
#[derive(Clone, Default)]
struct Kept {
    /// The view, by its id.
    of: String,
    persist: Persist,
    plot: Memory,
    strip: Memory,
    /// The window as the last frame left it.
    window: Option<Window>,
    /// The channels of its traces, which `persist` keeps their ranges by.
    channels: Vec<usize>,
    /// The last ask of the fold.
    asked: u64,
}

/// Where a view's parts lie: `head` for what it says.
struct Lain {
    layout: Layout,
    areas: Areas,
    head: Rect,
}

/// The parts of a frame that its steps share.
struct On<'f> {
    facts: &'f Facts,
    folding: &'f Folding,
    lain: &'f Lain,
    response: &'f Response,
    time: f64,
}

/// The fold a frame asks for, and why it can't.
struct Asked {
    ask: Option<FoldAsk>,
    refused: Option<String>,
    /// It is of what the view shows.
    settled: bool,
}

impl Kept {
    /// The state graph `id` kept for the view `of`, which shows `table`.
    fn of(ui: &Ui, id: egui::Id, of: &str, table: Option<&Persistence>) -> Self {
        let kept = ui.data(|d| d.get_temp::<Self>(id.with(LAY)));
        let mut kept = kept.filter(|k| k.of == of).unwrap_or_default();
        of.clone_into(&mut kept.of);
        let now = |t: &Persistence| t.traces().iter().map(|t| t.channel()).collect::<Vec<_>>();
        let was = std::mem::replace(&mut kept.channels, table.map(now).unwrap_or_default());
        if was != kept.channels
            && let Some(set) = &mut kept.persist.set
        {
            let of = |c: &usize| set[was.iter().position(|w| w == c)?];
            *set = kept.channels.iter().map(of).collect();
        }
        kept
    }
}

impl Table<'_> {
    /// Its rows over `room`, evenly, each at least its least.
    fn lay_over(&self, room: Rect) -> Vec<Laid> {
        let per = room.height() / self.rows.len().max(1) as f32;
        let mut top = room.top();
        let rows = self.rows.iter().map(|r| {
            let gap = (per * APART).clamp(APART_IN.0, APART_IN.1);
            let height = (per - 2.0 * gap).min(TALLEST).max(self.lay_row_least(r));
            let row = Laid {
                top: top + gap,
                height,
            };
            top = row.bottom() + gap;
            row
        });
        rows.collect()
    }

    /// The least room they take.
    fn lay_least(&self) -> f32 {
        let rows = self.rows.iter().map(|r| self.lay_row_least(r));
        rows.map(|least| least + 2.0 * APART_IN.0).sum()
    }
}

impl Graph<'_> {
    /// The frame of a graph that shows one of `lays` in place of its rows.
    pub(super) fn lay_ui(&mut self, ui: &mut Ui, id: egui::Id, lays: &mut Lays) -> Response {
        let (facts, time) = (self.viewer.facts(), ui.input(|i| i.time));
        let mut memory: Memory = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        self.give_moves(&facts, &mut memory);
        let before = (lays.written(), lays.cursors.ticks());
        lays.follow(self.viewer);
        let laying = lays.laying().unwrap_or(Laying {
            table: Err(String::new()),
            waits: true,
            home: 0..1,
            reach: 0..1,
        });
        let table = laying.table.as_deref().ok();
        let of = lays.shown().unwrap_or_default().to_owned();
        let mut kept = Kept::of(ui, id, &of, table);
        let folding = self.viewer.fold_shown();
        let t = table.map(|t| self.laid_table(ui.ctx(), t, &folding, &facts));
        let head = says::height(ui, self.palette, lays, self.lay_wide(ui));
        let lain = self.lay_placed(ui, t.as_ref(), head);
        let (mut response, drag, under) = self.interact(ui, id, &lain.layout);
        let on = On {
            facts: &facts,
            folding: &folding,
            lain: &lain,
            response: &response,
            time,
        };
        self.lay_strip(ui, id, &on, lays, &mut kept.strip);
        if kept.window.as_ref() != Some(&lays.plot.window) {
            kept.persist.turned(false, time);
        }
        let stands = lays.stands(ui.ctx(), self.viewer, &folding);
        let mut plot = std::mem::take(&mut lays.plot);
        let mut cursors = std::mem::take(&mut lays.cursors);
        let frame = Frame {
            layout: &lain.layout,
            facts: &facts,
            held: None,
            extent: Some(&laying.reach),
            response: &response,
            drag: &drag,
            toggle: None,
            under: under.as_ref(),
        };
        let (folded, washed) = self.lay_plot(
            ui,
            (id, &on, &frame),
            (t.as_ref(), &laying, stands),
            (&mut plot, &mut cursors),
            &mut kept,
            lays,
        );
        (lays.plot, lays.cursors) = (plot, cursors);
        lays.looked(None);
        kept.window = Some(lays.plot.window.clone());
        self.lay_set_up(ui, &lain, washed, lays);
        self.lay_shown(ui, &mut memory, &lain, folded);
        memory.focused = response.has_focus();
        ui.data_mut(|d| {
            d.insert_temp(id, memory);
            d.insert_temp(id.with(LAY), kept);
        });
        if (lays.written(), lays.cursors.ticks()) != before {
            response.mark_changed();
        }
        response
    }

    /// The controls that set up the view that shows: its sentence, and the button that adds a row.
    /// `washed` is the stretch between A and B. A picture has the sentence alone.
    fn lay_set_up(&self, ui: &mut Ui, lain: &Lain, washed: Option<Rect>, lays: &mut Lays) {
        let over = says::Over {
            p: self.palette,
            line: lain.head,
            washed,
        };
        if !self.grips {
            return says::plain(ui, &over, lays);
        }
        if let Some(says) = says::sentence(ui, &over, lays) {
            says.done(lays);
            ui.ctx().request_repaint();
        }
        let names = (lain.layout.gutter, lain.areas.plot.bottom());
        if let Some(asks) = self.lay_add(ui, names, lays) {
            asks.done(lays);
            ui.ctx().request_repaint();
        }
    }

    /// The least height the view of `lays` that shows needs.
    pub(in super::super) fn lays_least(
        &self,
        ctx: &egui::Context,
        lays: &Lays,
        facts: &Facts,
    ) -> f32 {
        let folding = self.viewer.fold_shown();
        let laying = lays.laying().and_then(|l| l.table.ok());
        let table = laying.map(|t| self.laid_table(ctx, &t, &folding, facts).lay_least());
        OVER + STRIP + LANE + AXIS_HEIGHT + says::MOST + table.unwrap_or(0.0) + FOOT
    }

    /// How wide the view's plot is.
    fn lay_wide(&self, ui: &Ui) -> f32 {
        let wide = ui.available_width();
        (wide - names::width(wide, self.gutter)).max(40.0)
    }

    /// The view's box and its parts in it, `head` the height of what it says. What is over the rows
    /// stays in sight where they are taller than what shows of them.
    fn lay_placed(&self, ui: &mut Ui, t: Option<&Table<'_>>, head: f32) -> Lain {
        let (label_row, figure_row) = self.palette.line_heights(ui.ctx());
        let gutter = names::width(ui.available_width(), self.gutter);
        let over = OVER + STRIP + LANE + AXIS_HEIGHT;
        let least = over + head + t.map_or(0.0, Table::lay_least) + FOOT;
        let room = self.height.or(self.lanes_fill);
        let height = room.unwrap_or_else(|| ui.available_height()).max(least);
        let width = ui.available_width().max(gutter + 40.0);
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let clip = ui.clip_rect();
        let first = rect.top().max(clip.top());
        let first = first.min(rect.bottom() - over - head);
        let across = Rangef::new(rect.left() + gutter, rect.right());
        let down = |from: f32, tall: f32| Rect::from_x_y_ranges(across, from..=from + tall);
        let (strip, lane) = (first + OVER, first + OVER + STRIP);
        let axis = down(lane + LANE, AXIS_HEIGHT);
        let rows = rect.top() + over + head..=rect.bottom() - FOOT;
        let rows = Rect::from_x_y_ranges(across, rows);
        let foot = rows.bottom().min(clip.bottom()).max(axis.bottom());
        let plot = Rect::from_x_y_ranges(across, axis.bottom()..=foot);
        let names = Rangef::new(rect.left(), across.min);
        let scale = across.min - column::MARKS;
        let corner = Rangef::new(plot.top() - label_row - 10.0, plot.top());
        let layout = Layout {
            rect,
            gutter: Rect::from_x_y_ranges(names, plot.y_range()),
            plot,
            traces: Vec::new(),
            lanes: Vec::new(),
            held: Vec::new(),
            under: Vec::new(),
            made: Rect::NOTHING,
            order: Vec::new(),
            overlaid: Vec::new(),
            heads: Vec::new(),
            overview: Some(down(strip, STRIP)),
            strip: Some(Rect::from_x_y_ranges(rect.x_range(), lane..=lane + LANE)),
            axis,
            room: None,
            label_row,
            figure_row,
            notes: None,
            key: None,
            column: Some(Placed {
                kept: 0,
                marks: scale,
                corner: Rect::from_x_y_ranges(names, corner),
                blocks: Vec::new(),
                insets: Vec::new(),
            }),
            keys: Vec::new(),
            stays: None,
        };
        Lain {
            areas: Areas {
                rect,
                scale,
                plot: rows,
                axis,
                key: Rect::NOTHING,
                rows: t.map_or_else(Vec::new, |t| t.lay_over(rows)),
            },
            head: down(axis.bottom(), head),
            layout,
        }
    }

    /// A graph of its own for a part of a view, over `state`, which looks as this one does.
    fn part<'b>(&self, state: &'b mut ViewState) -> Graph<'b>
    where
        Self: 'b,
    {
        let mut part = Graph::new(self.viewer, state, self.palette, 0);
        part.names = self.names;
        part.motion = self.motion;
        part.grips = self.grips;
        part.values = self.values;
        part.wheel = self.wheel;
        part.follow_zoomed = false;
        part.overview(Overview::default())
    }

    /// The whole recording small over the view, and the window of it that the view looks at.
    fn lay_strip(
        &mut self,
        ui: &Ui,
        id: egui::Id,
        on: &On<'_>,
        lays: &mut Lays,
        memory: &mut Memory,
    ) {
        let layout = &on.lain.layout;
        let held: Option<Held> = self.viewer.held_asking().0;
        let extent = on.facts.covers(held.as_ref());
        let mut lies = self.lies(layout, extent.as_ref(), on.facts.live, &mut memory.overview);
        if let (Some(lies), Some(e)) = (&mut lies, &extent) {
            lies.least = Some((e.end - e.start) / PART);
        }
        let mut state = std::mem::take(&mut lays.strip);
        let before = state.window.clone();
        let mut part = self.part(&mut state);
        part.overview = self.overview.clone().map(|o| Overview {
            leads: [false; 2],
            listed: lays.marks(),
            ..o
        });
        let ahead = (on.facts.live).then(|| part.ahead(ui, layout)).flatten();
        // Its ends are the reader's to drag while the recording grows too.
        let facts = Facts {
            live: false,
            ..on.facts.clone()
        };
        let frame = Frame {
            layout,
            facts: &facts,
            held: held.as_ref(),
            extent: extent.as_ref(),
            response: on.response,
            drag: on.response,
            toggle: ahead.filter(|_| part.quiet().is_some()),
            under: None,
        };
        if let Some(lies) = &lies {
            part.strip_input(ui, id, &frame, lies, memory);
        }
        let window = part.state.window.resolve(extent.as_ref(), None);
        let view = View::new(window.clone(), layout.plot);
        part.paint_overview(ui, id, &frame, lies.as_ref(), (&view, [None; 2]), memory);
        if let Some(at) = ahead {
            part.say_quiet(ui, id, at);
            part.paint_ahead(ui, None, at, lies.as_ref());
        }
        lays.strip = state;
        if lays.strip.window != before
            && let Some(e) = extent
        {
            lays.looked(Some(part_of(&e, &window)));
        }
    }

    /// The view's own window: its gestures, its keys and its cursors, the fold asked for it, and
    /// what has come drawn.
    fn lay_plot(
        &mut self,
        ui: &mut Ui,
        (id, on, frame): (egui::Id, &On<'_>, &Frame<'_>),
        (t, laying, stands): (Option<&Table<'_>>, &Laying, (i64, u64)),
        (plot, cursors): (&mut ViewState, &mut Cursors),
        kept: &mut Kept,
        lays: &mut Lays,
    ) -> (Folded, Option<Rect>) {
        let (layout, areas, time) = (&on.lain.layout, &on.lain.areas, on.time);
        let extent = Some(&laying.reach);
        let with_cursors = self.cursors.take().is_some();
        let before = plot.window.clone();
        let mut part = self.part(plot);
        part.cursors = with_cursors.then_some(cursors);
        (part.clicks, part.drags, part.press) = (self.clicks, self.drags, self.press.take());
        part.tools = Some(CursorTools::default());
        let memory = &mut kept.plot;
        let scale = t.and_then(|t| part.persist_scale_of(ui, id, t, areas));
        let view = View::new(part.drawn(memory, extent, time), layout.plot);
        let target = part.state.window.resolve(extent, None);
        part.overview_buttons(ui, id, frame, target == laying.home);
        let target = View::new(target, layout.plot);
        let on_scale = |r: &Rect| part.values && ui.rect_contains_pointer(*r);
        let on_scale = scale.as_ref().is_some_and(|(_, r, _)| on_scale(r));
        part.gestures(ui, frame, &view, &target, on_scale, memory);
        kept.persist.armed = memory.armed;
        if let (Some(t), Some((r, _, scale))) = (t, &scale)
            && part.values
        {
            let row = (*r, &areas.rows[*r]);
            part.persist_scale(ui, &mut kept.persist, scale, t, row, on.folding, time);
        }
        if on.response.clicked() || frame.drag.drag_started() {
            on.response.request_focus();
        }
        let enter = part.plot_keys(ui, frame, &[], memory);
        // There is no channel under it to step along.
        part.steps.clear();
        part.lay_moved(&before, &laying.home, (&view, time), kept);
        let memory = &mut kept.plot;
        let view = View::new(part.drawn(memory, extent, time), layout.plot);
        part.lay_left(ui, on, lays);
        part.press_flags(ui, id, frame, &view, memory);
        part.cursor_input(ui, frame, &view, (enter, false), memory);
        let beside = part.beside_flags(ui, id, frame, &view, memory);
        let on_cursor = part.on_cursor(ui, frame, &view, memory);
        part.point(ui, on_cursor.is_some(), frame);
        let target = part.state.window.resolve(extent, None);
        let (of, persist) = ((t, laying, stands), &mut kept.persist);
        let asked = part.lay_ask(ui, on, of, &target, persist, self.fed);
        // While the lens is dragged, what was asked last goes on until some of it shows.
        if !kept.strip.overview.held() || kept.asked <= on.folding.stood {
            kept.asked = part.viewer.fold(asked.ask.clone());
        }
        let drawn = Drawing {
            t,
            laying,
            asked: &asked,
            view: &view,
        };
        let (folded, key, over) = part.lay_draw(ui, id, on, &drawn, kept, lays);
        part.paint_cursors(ui, frame, &view, on_cursor, &beside);
        key.draw(ui, &over, layout.plot.with_min_y(on.lain.head.bottom()));
        let washed = over.washed;
        if let (Some((r, _, scale)), Some(t)) = (&scale, t) {
            part.name_persist_scale(scale, t, *r, &kept.persist, &|| {
                t.said(t.rows[*r].traces.iter().copied())
            });
        }
        let memory = &mut kept.plot;
        let named = |part: &Graph<'_>| part.lay_says(&folded, lays);
        part.hint_and_name(ui, (on.response, layout), memory, time, &named);
        part.paint_hint(ui, layout, memory, time);
        part.type_time(ui, id, frame, &view, memory);
        if memory.ease.is_some() {
            ui.request_repaint();
        }
        (folded, washed)
    }

    /// Has the fold wait for the window to settle, and the view ease there, where the frame's
    /// gestures moved it from `before`. Home, which would follow a recording's end, is the window
    /// the view opened with.
    fn lay_moved(
        &mut self,
        before: &Window,
        home: &Range<i64>,
        (view, time): (&View, f64),
        kept: &mut Kept,
    ) {
        if let Window::Follow { .. } = self.state.window {
            self.state.window = Window::At(home.clone());
            (self.glide, kept.persist.set) = (true, None);
            kept.persist.turned(false, time);
        } else if self.state.window != *before {
            kept.persist.turned(!self.glide, time);
        }
        if self.state.window != *before {
            let eases = self.zoomed || self.glide;
            kept.plot.ease = self.ease(view, time).filter(|_| eases);
        }
    }

    /// Goes back to the rows on Escape, where the view has no cursor to take away.
    fn lay_left(&self, ui: &Ui, on: &On<'_>, lays: &mut Lays) {
        let marked = (self.cursors.as_ref())
            .is_some_and(|c| c.ticks() != [None; 2] || c.dragged().is_some());
        if !marked && on.response.lost_focus() && KEYS.take(ui.ctx(), keys::PLOT, Key::Escape) {
            lays.show(None);
            on.response.request_focus();
            ui.request_repaint();
        }
    }

    /// The view as a reader hears it.
    fn lay_says(&self, folded: &Folded, lays: &Lays) -> String {
        let key = folded.anchors.first().map_or("", |a| a.key.as_str());
        let keys = self.keys_said_with(
            true,
            tr!("Home fits the window around each occurrence"),
            None,
        );
        let of = lays.views().shown();
        let of = of.map_or(String::new(), |v| lays.every(&v.table.anchor, By::Whole));
        tr!(
            "Persistence view of {label}, {named}. {keys}",
            label = of,
            named = key,
            keys
        )
    }

    /// What the frame asks of the fold: the view's table over the window `target` once that has
    /// settled, or while its window is to come, what it is taken at alone.
    fn lay_ask(
        &self,
        ui: &Ui,
        on: &On<'_>,
        (t, laying, stands): (Option<&Table<'_>>, &Laying, (i64, u64)),
        target: &Range<i64>,
        persist: &mut Persist,
        fed: bool,
    ) -> Asked {
        let (Some(t), Ok(table)) = (t, &laying.table) else {
            return Asked {
                ask: None,
                refused: laying.table.as_ref().err().cloned(),
                settled: true,
            };
        };
        let (shows, settled) = persist.asked(target, on.time);
        if let Some(at) = persist.settles {
            let wait = (at - on.time).max(0.0) as f32;
            ui.ctx().request_repaint_after_secs(wait);
        }
        let mut ask = FoldAsk {
            table: Of::Given(Arc::clone(table), stands),
            grid: None,
            dashes: Vec::new(),
            fed,
        };
        let mut refused = None;
        if !(laying.waits || t.unmeasured) {
            let values = t.ranges(shows.1.as_deref());
            match grid(t, &on.lain.areas, shows.0, &values, self.palette, ui) {
                Ok((g, dashes)) => (ask.grid, ask.dashes) = (Some(g), dashes),
                Err(why) => refused = Some(why),
            }
        }
        Asked {
            ask: Some(ask),
            refused,
            settled: settled && !laying.waits,
        }
    }

    /// What has come of the fold, over the rows, with their names and the time axis; and the key,
    /// for the caller to draw over the cursors.
    fn lay_draw(
        &self,
        ui: &Ui,
        id: egui::Id,
        on: &On<'_>,
        drawn: &Drawing<'_, '_>,
        kept: &mut Kept,
        lays: &mut Lays,
    ) -> (Folded, says::Key, says::Over<'_>) {
        let (p, facts, layout) = (self.palette, on.facts, &on.lain.layout);
        let (areas, view) = (&on.lain.areas, drawn.view);
        let painter = ui.painter();
        let hair = Stroke::new(1.0, p.hair);
        let rows = Rect::from_min_max(
            Pos2::new(layout.rect.left(), on.lain.head.bottom()),
            layout.plot.max,
        );
        let clipped = painter.with_clip_rect(rows.intersect(ui.clip_rect()));
        // Another view's picture says nothing of this one.
        let mut folding = on.folding.clone();
        let of = |t: &Table<'_>| t.table.id() == kept.of;
        (folding.image).take_if(|i| i.table.id() != kept.of || !drawn.t.is_some_and(of));
        let window = drawn.shown(&folding);
        let state = &folding.state;
        let mut reads = None;
        if let Some(t) = drawn.t {
            let view = View::new(window.clone(), layout.plot);
            let exact = drawn.exact(&folding);
            let ranges = t.ranges(kept.persist.set.as_deref());
            let refused = drawn.asked.refused.is_some();
            let shows = (!refused).then_some(&folding);
            draw_rows(
                &clipped,
                p,
                (t, facts),
                areas,
                shows,
                (&view, &ranges, exact),
            );
            reads = (exact && !refused)
                .then(|| self.lay_reads(ui, id, on, (t, &folding), &view, kept))
                .flatten();
            if let Some(asks) = self.lay_names(ui, &clipped, on, t, (kept, reads.as_ref())) {
                asks.done(lays);
                ui.ctx().request_repaint();
            }
        }
        let plot = layout.plot;
        let ticks = (self.cursors.as_ref()).map_or([None; 2], |c| c.ticks());
        let over = says::Over {
            p,
            line: on.lain.head,
            washed: stretched(ticks, view, plot),
        };
        if let Some(washed) = over.washed {
            painter.rect_filled(washed, 0.0, p.wash);
        }
        if !drawn.laying.waits || folding.image.is_some() {
            draw_axis(painter, p, areas, &window, facts.timebase);
            let shown = View::new(window.clone(), plot);
            draw_rule(painter, p, &shown, plot.y_range());
        }
        painter.hline(plot.x_range(), areas.plot.bottom(), hair);
        let key = says::Key::of(state, drawn, folding.image.is_some());
        lays.count(key.total);
        let folded = Folded {
            id: kept.of.clone(),
            anchors: vec![FoldedAnchor {
                folded: key.folded,
                total: key.total,
                key: key.words.clone(),
            }],
            complete: state.complete && drawn.exact(&folding),
            window: view.window.clone(),
            cursors: ticks,
            reading: reads.unwrap_or_default().1,
        };
        (folded, key, over)
    }

    /// What the fold counts under the pointer: how many of each digital row are high there and low,
    /// by its trace, and over the analog row, as `Graph::reading` says it.
    fn lay_reads(
        &self,
        ui: &Ui,
        id: egui::Id,
        on: &On<'_>,
        (t, folding): (&Table<'_>, &Folding),
        view: &View,
        kept: &mut Kept,
    ) -> Option<Reads> {
        let (areas, plot) = (&on.lain.areas, on.lain.layout.plot);
        let s = &mut kept.persist;
        let pointer = ui.input(|i| i.pointer.hover_pos()).filter(|&p| {
            plot.contains(p) && ui.rect_contains_pointer(plot) && !on.response.dragged()
        });
        let (Some(p), Some(image)) = (pointer.filter(|_| s.drag.is_none()), &folding.image) else {
            s.reading = None;
            return None;
        };
        let rows = || t.rows.iter().zip(&areas.rows);
        let mut ys = Vec::new();
        for (_, row) in rows().filter(|(r, _)| r.digital) {
            let (high, low) = row.inside();
            ys.extend([high + 0.1, low - 0.1]);
        }
        let digital = ys.len();
        let analog = rows().find(|(r, row)| {
            !r.digital && (row.top..=row.bottom()).contains(&p.y) && p.y > on.lain.head.bottom()
        });
        ys.extend(analog.map(|_| p.y));
        let mut at = self.counts_at(s, image, areas, (p.x, &ys))?;
        let mut counts = std::mem::take(&mut at.counts);
        let digital_trace = |k: usize| t.rows.iter().any(|r| r.digital && r.traces == [k]);
        at.counts = counts.extract_if(.., |(k, _)| !digital_trace(*k)).collect();
        debug_assert!(counts.len() <= digital, "a row's rails are its own");
        let mut said = Vec::new();
        if !at.counts.is_empty() {
            let shown = (view, folding.step, on.facts.timebase);
            said = (self.read_counts(ui, id, t, &at, (areas, p), shown)).unwrap_or_default();
        }
        Some((counts, said))
    }

    /// What a host reads of the frame (`Graph::shown`).
    fn lay_shown(&self, ui: &Ui, memory: &mut Memory, lain: &Lain, folded: Folded) {
        let layout = &lain.layout;
        let across = layout.plot.left()..layout.plot.right();
        let mut shown = self.last_shown(memory, across);
        shown.ground = layout.ground();
        // All but the recording small over it, the strip of no cursor, and what adds a row.
        let top = match (layout.strip, folded.cursors[0]) {
            (Some(strip), Some(_)) => strip.top(),
            _ => layout.axis.top(),
        };
        shown.picture = layout.rect.with_min_y(top);
        shown.picture.max.y = lain.areas.plot.bottom() + 1.0;
        (shown.corner, shown.rooms) = (self.corner(ui, layout, 0.0), None);
        shown.settle();
        shown.persistence = Some(folded);
        memory.shown = Some(shown);
        memory.folding = true;
    }
}

/// How many are high and low, by the trace, twice each, and what is said beside the pointer.
type Reads = (Vec<(usize, u32)>, Vec<String>);

/// What is to be drawn of a view: its table laid out, how it stands, what was asked, and its own
/// window.
struct Drawing<'d, 't> {
    t: Option<&'d Table<'t>>,
    laying: &'d Laying,
    asked: &'d Asked,
    view: &'d View,
}

impl Drawing<'_, '_> {
    /// The window drawn: the view's, or while the picture is still of what it was taken at before,
    /// that picture's.
    fn shown(&self, folding: &Folding) -> Range<i64> {
        let other = |i: &&crate::viewer::Image| {
            (self.t).is_some_and(|t| i.table.anchors() != t.table.anchors())
        };
        let was = folding.image.as_ref().filter(other);
        was.map_or_else(|| self.view.window.clone(), |i| i.grid.window.clone())
    }

    /// The picture is of just what the view shows.
    fn exact(&self, folding: &Folding) -> bool {
        let asked = self.asked.ask.as_ref();
        let grid = asked.and_then(|a| a.grid.as_ref());
        self.asked.settled
            && asked.is_some_and(|a| fold_is(folding, a))
            && grid.is_some_and(|g| g.window == self.view.window)
            && (folding.image.as_ref().zip(self.t)).is_some_and(|(i, t)| i.table == *t.table)
    }
}
