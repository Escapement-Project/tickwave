//! A persistence view's own controls (proposal section 4): its window, its analog row's value
//! scale, its cursors and selection, kept in the graph's egui memory while its table shows and
//! never the host's; what the fold is asked once they settle; the reading under the pointer; and
//! the view's hints and accessible names.

use std::ops::Range;

use egui::{Key, PointerButton, Pos2, Rect, Response, Sense, Ui, Vec2, WidgetInfo, pos2};
use escapement_tickwave_view::format::annotations::OverlayScale;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::overlay;
use escapement_tickwave_view::persistence::reading_words;
use escapement_tickwave_view::readouts::format_marks_said;
use escapement_tickwave_view::scale::{ScaleLimits, ValueRange, fit_range};

use super::super::{
    AXIS_SELECTS, Graph, HINT_SHOWN, Hint, KEYS_SHOWN, MAX_POINTS_PER_TICK, PAN_STEP, PLOT_KEYS,
    SCALE_KEYS, SCALE_STEP, SCALE_ZOOM, STEP_ZOOM, View, inside, selected_by_drag,
    selected_by_drag_id, take_keys,
};
use super::{INSET, KEY_SWATCH, Laid, Table, shown_marks, shown_ranges};
use crate::draw::{self, Pen};
use crate::keyboard;
use crate::probe::{self, Probed, Reading};
use crate::viewer::Folding;

/// The view's state under its graph's id.
pub(super) const PERSIST: &str = "persistence view";
/// How long the view stays still after a wheel or key step before it folds again (Q4), seconds.
const SETTLE: f64 = 0.15;
/// The reading's distance from the pointer, as the web's `READING_GAP`.
const READING_GAP: f32 = 12.0;

/// What a view shows: its window, and the ranges the reader set, by trace (`Persist::set`).
pub(super) type Shows = (Range<i64>, Option<Vec<Option<ValueRange>>>);

/// What a graph's persistence view keeps between frames while table `table` shows, in ticks from
/// the anchor: dropped when another table shows or none does, as the web drops them.
#[derive(Clone, Debug, Default)]
pub(super) struct Persist {
    table: String,
    /// The window shown; None at home, the table's `around`.
    window: Option<Range<i64>>,
    /// The ranges the reader gave the analog row's traces, by trace; None at their whole ranges.
    pub set: Option<Vec<Option<ValueRange>>>,
    /// The window and ranges the fold is asked for: the view's as it last settled.
    asked: Option<Shows>,
    /// The frame time the view's last step settles at, and the fold follows it.
    pub settles: Option<f64>,
    drag: Option<Dragging>,
    /// A pan's part of a tick not yet moved.
    pan: f64,
    pub cursors: [Option<i64>; 2],
    /// The next click or Enter places B.
    next_b: bool,
    pub selection: Option<Range<i64>>,
    /// The reading's ask for the counts at a pixel of the fold's grid, and the pixel.
    pub reading: Option<(u64, u32, u32)>,
    /// The key's lines the view's accessible name says: set as a fold starts and as it ends, not
    /// at each count.
    pub named: Option<Vec<String>>,
    hint: Option<Hint>,
    focused: bool,
    on_axis: bool,
    /// A press in the graph since the pointer came onto it, for `wheel_after_press`.
    armed: bool,
}

/// What a primary drag on the view does.
#[derive(Clone, Debug)]
enum Dragging {
    Pan,
    /// Selects from this tick.
    Select(i64),
    /// Moves the analog row's values from these, its traces' in the row's order.
    Scale(Vec<ValueRange>),
}

/// The view's parts: the graph's rect, the plot and the time axis.
pub(super) struct Areas {
    pub rect: Rect,
    pub plot: Rect,
    pub axis: Rect,
}

impl Persist {
    /// The state graph `id` kept for table `table`, or a new one.
    pub fn of(ui: &Ui, id: egui::Id, table: &str) -> Self {
        let kept = ui.data(|d| d.get_temp::<Self>(id.with(PERSIST)));
        kept.filter(|v| v.table == table).unwrap_or_else(|| Self {
            table: table.into(),
            ..Self::default()
        })
    }

    pub fn window(&self, home: &Range<i64>) -> Range<i64> {
        self.window.clone().unwrap_or_else(|| home.clone())
    }

    /// What the fold is asked for: the window and ranges shown once they have settled, which they
    /// have once `settles` has passed with no drag under way. Whether that is what the view shows.
    pub fn asked(&mut self, home: &Range<i64>, time: f64) -> (Shows, bool) {
        let now = (self.window(home), self.set.clone());
        let due = self.drag.is_none() && self.settles.is_none_or(|at| time >= at);
        if due || self.asked.is_none() {
            self.asked = Some(now.clone());
            self.settles = None;
        }
        let asked = self.asked.clone().unwrap_or(now.clone());
        let settled = asked == now;
        (asked, settled)
    }

    /// Moves the view to `to`, folding again `settle` seconds after its last step.
    fn moved(&mut self, to: Range<i64>, time: f64, settle: f64) {
        self.window = Some(to);
        self.settles = Some(time + settle);
    }

    /// Gives row traces `ks` the ranges `to`, in the row's order, of `n` traces.
    fn set_row(&mut self, ks: &[usize], to: &[ValueRange], n: usize, time: f64, settle: f64) {
        let set = self.set.get_or_insert_with(|| vec![None; n]);
        for (&k, r) in ks.iter().zip(to) {
            if let Some(s) = set.get_mut(k) {
                *s = Some(*r);
            }
        }
        self.settles = Some(time + settle);
    }

    /// Places A, then B, then a new A with B cleared.
    fn place(&mut self, tick: i64) {
        match self.next_b {
            true => self.cursors[1] = Some(tick),
            false => self.cursors = [Some(tick), None],
        }
        self.next_b = !self.next_b;
    }

    fn clear(&mut self) {
        (self.cursors, self.selection, self.next_b) = ([None, None], None, false);
    }
}

/// `w` zoomed by `factor` (above 1 zooms in) about tick `at`, which keeps its place, held inside
/// `home` and no narrower than `least` ticks.
fn zoomed(w: &Range<i64>, home: &Range<i64>, at: f64, factor: f64, least: i64) -> Range<i64> {
    let width = (w.end - w.start).max(1) as f64;
    let most = (home.end - home.start).max(1) as f64;
    let new = (width / factor)
        .clamp((least as f64).min(most), most)
        .round();
    let start = (at - (at - w.start as f64) / width * new).round() as i64;
    inside(start..start.saturating_add(new as i64), Some(home))
}

impl Graph<'_> {
    /// The analog row's value scale, over its names column: the row, its rect and its response,
    /// a Tab stop that takes its gestures, or with `value_gestures` off none.
    pub(super) fn persist_scale_of(
        &self,
        ui: &Ui,
        id: egui::Id,
        t: &Table<'_>,
        laid: &[Laid],
        rect: Rect,
        plot: Rect,
    ) -> Option<(usize, Rect, Response)> {
        let r = t.rows.iter().position(|(_, digital)| !digital)?;
        let row = laid.get(r)?;
        let at = Rect::from_min_max(
            pos2(rect.left(), row.top),
            pos2(plot.left(), row.top + row.height),
        );
        let sense = match self.values {
            true => Sense::click_and_drag(),
            false => Sense::hover(),
        };
        let response = ui.interact(at, id.with((PERSIST, "scale")), sense);
        let response = match (self.values, response.dragged()) {
            (true, true) => response.on_hover_and_drag_cursor(egui::CursorIcon::Grabbing),
            (true, false) => response.on_hover_and_drag_cursor(egui::CursorIcon::Grab),
            (false, _) => response,
        };
        Some((r, at, response))
    }

    /// The view's gestures and keys, on its own window, ranges and marks, never the host's: the
    /// wheel, Ctrl or Cmd with it, a pinch and the arrows, + and − zoom and pan inside `around`,
    /// folding again once they settle; a drag pans, folding again once let go, or selects; Home
    /// goes back to `around` and the whole ranges at once. The analog row's scale takes the
    /// timeline's scale gestures. With cursors given (`Graph::cursors`), a click on the rows
    /// places one, Enter one at the middle, Shift+Enter B, and Escape, or `press(Escape)`, clears
    /// them and the selection.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn persist_input(
        &mut self,
        ui: &Ui,
        s: &mut Persist,
        response: &mut Response,
        scale: Option<&(usize, Rect, Response)>,
        t: &Table<'_>,
        laid: &[Laid],
        folding: &Folding,
        a: &Areas,
        time: f64,
    ) {
        let home = t.table.around();
        let least = ((f64::from(a.plot.width()) / MAX_POINTS_PER_TICK).ceil() as i64).max(1);
        let pointer = ui.input(|i| i.pointer.hover_pos());
        let over = pointer.is_some() && ui.rect_contains_pointer(a.rect);
        if !over {
            s.armed = false;
        } else if ui.input(|i| i.pointer.any_pressed()) {
            s.armed = true;
        }
        if response.clicked() || response.drag_started() {
            response.request_focus();
        }
        let on_scale = scale.is_some_and(|(_, r, _)| self.values && ui.rect_contains_pointer(*r));
        let view = |s: &Persist| View::new(s.window(&home), a.plot);
        let speed = ui.ctx().options(|o| o.input_options.scroll_zoom_speed);

        // Time: a pinch, or Ctrl or Cmd with the wheel, anywhere off the scale; the wheel right of
        // the names column.
        if over
            && !on_scale
            && let Some(p) = pointer
        {
            let factor = ui.input(|i| i.zoom_delta_2d().x);
            if factor != 1.0 {
                let v = view(s);
                let to = zoomed(&v.window, &home, v.tick(p.x), f64::from(factor), least);
                s.moved(to, time, SETTLE);
            }
        }
        if over && let Some(p) = pointer.filter(|p| p.x >= a.plot.left()) {
            let scroll = ui.input(|i| i.smooth_scroll_delta);
            if scroll.y != 0.0 && scroll.y.abs() >= scroll.x.abs() {
                if !self.wheel_after_press || s.armed {
                    ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
                    let v = view(s);
                    let factor = f64::from((scroll.y * speed).exp());
                    s.moved(
                        zoomed(&v.window, &home, v.tick(p.x), factor, least),
                        time,
                        SETTLE,
                    );
                }
            } else if scroll.x != 0.0 {
                ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
                pan(s, &view(s), scroll.x, &home, time);
            }
        }

        // A drag on the plot or the axis: pans, or with cursors given selects.
        let tick = |s: &Persist, x: f32| view(s).tick(x.clamp(a.plot.left(), a.plot.right()));
        if response.drag_started_by(PointerButton::Primary) {
            let (origin, shift) = ui.input(|i| (i.pointer.press_origin(), i.modifiers.shift));
            s.drag = origin.map(|o| {
                let on_rows = a.plot.contains(o);
                let selects = self.cursors.is_some()
                    && (self.state.select_mode || a.axis.contains(o) || (shift && on_rows));
                match selects {
                    true => Dragging::Select(tick(s, o.x).round() as i64),
                    false => Dragging::Pan,
                }
            });
        }
        if response.dragged_by(PointerButton::Primary) {
            match s.drag {
                Some(Dragging::Select(from)) => {
                    if let Some(p) = response.interact_pointer_pos() {
                        let to = tick(s, p.x).round() as i64;
                        if from != to {
                            s.selection = Some(from.min(to)..from.max(to));
                            ui.data_mut(|d| d.insert_temp(selected_by_drag_id(), true));
                        }
                    }
                }
                Some(Dragging::Pan) => {
                    let dx = response.drag_delta().x;
                    if dx != 0.0 {
                        pan(s, &view(s), dx, &home, time);
                    }
                }
                _ => {}
            }
        }
        if response.drag_stopped() && matches!(s.drag, Some(Dragging::Pan | Dragging::Select(_))) {
            s.drag = None;
            s.settles = Some(time);
        }
        if response.clicked_by(PointerButton::Primary)
            && self.cursors.is_some()
            && let Some(p) = response.interact_pointer_pos()
            && a.plot.contains(p)
        {
            s.place(tick(s, p.x).round() as i64);
        }

        if let Some((r, _, scale)) = scale
            && self.values
        {
            self.persist_scale(ui, s, scale, t, &laid[*r], *r, folding, time);
        }

        // The plot's keys, with its focus or pressed by the host.
        let mut keys = match response.has_focus() {
            true => take_keys(ui, &PLOT_KEYS),
            false => Vec::new(),
        };
        keys.extend(self.press.take().map(|key| (key, false)));
        if !keys.is_empty() && s.hint.as_ref().is_some_and(|h| h.keys) {
            s.hint = None;
        }
        for (key, shift) in keys {
            let v = view(s);
            let (w, span) = (v.window.clone(), v.window.end - v.window.start);
            let middle = (w.start as f64 + w.end as f64) / 2.0;
            match key {
                Key::ArrowLeft | Key::ArrowRight => {
                    let by = PAN_STEP[usize::from(shift)];
                    let by = if key == Key::ArrowLeft { -by } else { by };
                    let start = w.start.saturating_add((span as f64 * by).round() as i64);
                    let to = inside(start..start.saturating_add(span), Some(&home));
                    s.moved(to, time, SETTLE);
                }
                Key::ArrowUp | Key::Plus | Key::Equals => {
                    let factor = f64::from(STEP_ZOOM);
                    s.moved(zoomed(&w, &home, middle, factor, least), time, SETTLE);
                }
                Key::ArrowDown | Key::Minus => {
                    let factor = 1.0 / f64::from(STEP_ZOOM);
                    s.moved(zoomed(&w, &home, middle, factor, least), time, SETTLE);
                }
                Key::Home => {
                    (s.window, s.set, s.settles) = (None, None, Some(time));
                }
                Key::Enter if self.cursors.is_some() => {
                    if shift && s.cursors[0].is_some() {
                        s.next_b = true;
                    }
                    s.place(middle.round() as i64);
                }
                Key::Escape if self.cursors.is_some() => s.clear(),
                _ => {}
            }
        }
        // Escape on the plot, as it lets the focus go.
        if self.cursors.is_some()
            && response.lost_focus()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            s.clear();
        }
    }

    /// The analog row's scale's gestures, as an overlaid row's on the timeline: the wheel, as
    /// time's is held by `wheel_after_press`, or a pinch zooms its values about the pointer, a
    /// drag moves them, a double click fits them to what the fold shows (`Fold::values`); with
    /// its focus, ↑ ↓ + − step them, Enter fits them and Home gives back their whole ranges.
    #[allow(clippy::too_many_arguments)]
    fn persist_scale(
        &self,
        ui: &Ui,
        s: &mut Persist,
        scale: &Response,
        t: &Table<'_>,
        row: &Laid,
        r: usize,
        folding: &Folding,
        time: f64,
    ) {
        let ks = &t.rows[r].0;
        let n = t.wholes.len();
        let shown = shown_ranges(t, s.set.as_deref());
        let Some(now) = ks.iter().map(|&k| shown[k]).collect::<Option<Vec<_>>>() else {
            return;
        };
        let Some(limits) = (ks.iter())
            .map(|&k| t.limits[k])
            .collect::<Option<Vec<ScaleLimits>>>()
        else {
            return;
        };
        let (top, bottom) = (row.top + INSET, row.top + row.height - INSET);
        let place_at = |y: f32| f64::from(((bottom - y) / (bottom - top).max(1.0)).clamp(0.0, 1.0));
        if scale.clicked() || scale.drag_started() {
            scale.request_focus();
        }
        let fit = |s: &mut Persist| {
            let scaled = t.table.scale().unwrap_or(OverlayScale::Shared);
            let seen: Vec<Option<ValueRange>> = (ks.iter())
                .map(|&k| folding.state.values.get(k).copied().flatten())
                .collect();
            let fits = overlay::ranges(scaled, &seen);
            let to: Vec<ValueRange> = (fits.iter().zip(&now).zip(&limits))
                .map(|((f, r), l)| f.and_then(|f| fit_range(f.lo, f.hi, l)).unwrap_or(*r))
                .collect();
            s.set_row(ks, &to, n, time, 0.0);
        };
        if scale.double_clicked() {
            fit(s);
        }
        if let Some(p) = ui.input(|i| i.pointer.hover_pos())
            && ui.rect_contains_pointer(scale.rect)
        {
            let (pinch, scroll) = ui.input(|i| (i.zoom_delta_2d().y, i.smooth_scroll_delta));
            let mut factor = pinch;
            if scroll.y != 0.0
                && scroll.y.abs() >= scroll.x.abs()
                && (!self.wheel_after_press || s.armed)
            {
                ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
                let speed = ui.ctx().options(|o| o.input_options.scroll_zoom_speed);
                factor *= (scroll.y * speed).exp();
            }
            if factor != 1.0 {
                let to = overlay::zoom_each(&now, &limits, place_at(p.y), 1.0 / f64::from(factor));
                s.set_row(ks, &to, n, time, SETTLE);
            }
        }
        if scale.drag_started_by(PointerButton::Primary) {
            s.drag = Some(Dragging::Scale(now.clone()));
        }
        if let Some(Dragging::Scale(from)) = &s.drag
            && let Some((p, o)) =
                ui.input(|i| i.pointer.interact_pos().zip(i.pointer.press_origin()))
        {
            let share = f64::from((p.y - o.y) / (bottom - top).max(1.0));
            let to = overlay::move_each(from, &limits, share);
            s.set_row(ks, &to, n, time, 0.0);
        }
        if scale.drag_stopped() && matches!(s.drag, Some(Dragging::Scale(_))) {
            s.drag = None;
            s.settles = Some(time);
        }
        if scale.has_focus() {
            for (key, shift) in take_keys(ui, &SCALE_KEYS) {
                let step = SCALE_STEP[usize::from(shift)];
                let to = match key {
                    // Up moves the trace up: the values shown move down.
                    Key::ArrowUp => Some(overlay::move_each(&now, &limits, -step)),
                    Key::ArrowDown => Some(overlay::move_each(&now, &limits, step)),
                    Key::Plus | Key::Equals => {
                        Some(overlay::zoom_each(&now, &limits, 0.5, 1.0 / SCALE_ZOOM))
                    }
                    Key::Minus => Some(overlay::zoom_each(&now, &limits, 0.5, SCALE_ZOOM)),
                    Key::Home => {
                        if let Some(set) = &mut s.set {
                            ks.iter().for_each(|&k| set[k] = None);
                        }
                        s.settles = Some(time);
                        None
                    }
                    Key::Enter => {
                        fit(s);
                        None
                    }
                    _ => None,
                };
                if let Some(to) = to {
                    s.set_row(ks, &to, n, time, SETTLE);
                }
            }
        }
    }

    /// What the pointer reads over the rows of a fold of what the view shows, with `probe` on and
    /// no drag under way: a line a trace whose row holds the pixel, its time from the anchor and
    /// its share of the occurrences (`reading_words`), placed beside the pointer as the web's and
    /// painted as the probe's reading, each after its trace's swatch. The counts come from
    /// `Viewer::fold_at` and land as soon as no slice runs.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn reading(
        &self,
        ui: &Ui,
        id: egui::Id,
        s: &mut Persist,
        t: &Table<'_>,
        folding: &Folding,
        response: &Response,
        a: &Areas,
        view: &View,
        timebase: Ratio,
    ) -> Option<Vec<String>> {
        let image = folding.image.as_ref()?;
        let pointer = (ui.input(|i| i.pointer.hover_pos()))
            .filter(|&p| self.probe && a.plot.contains(p) && ui.rect_contains_pointer(a.plot))
            .filter(|_| !response.dragged() && s.drag.is_none());
        let Some(p) = pointer else {
            s.reading = None;
            return None;
        };
        let ratio = f64::from(image.grid.columns) / f64::from(a.plot.width().max(1.0));
        let x = (f64::from(p.x - a.plot.left()) * ratio).floor() as u32;
        let y = (f64::from(p.y - a.plot.top()) * ratio).floor() as u32;
        let ask = match s.reading {
            Some((ask, ax, ay)) if (ax, ay) == (x, y) => ask,
            _ => {
                let ask = self.viewer.fold_at(x, y);
                s.reading = Some((ask, x, y));
                ask
            }
        };
        let at = (self.viewer.folded_at(ask)).filter(|at| at.generation == image.generation)?;
        if at.counts.is_empty() {
            return None;
        }
        let tick = view.tick(p.x).round() as i64;
        let step = folding.step.unwrap_or(Ratio::ONE);
        let pal = self.palette;
        let ppp = ui.pixels_per_point();
        let traces = t.table.traces();
        let (mut lines, mut swatches) = (Vec::new(), Vec::new());
        for &(k, count) in &at.counts {
            let folded =
                (traces.get(k)).map_or(0, |tr| at.folded.get(tr.anchor()).copied().unwrap_or(0));
            lines.push(reading_words(tick, timebase, step, count, folded));
            let (colour, dash) = t.looks[k].clone();
            let length =
                overlay::swatch_length(&dash, f64::from(pal.line_weight), f64::from(KEY_SWATCH));
            swatches.push((draw::pen(pal, colour, dash, ppp), length as f32));
        }
        self.paint_reading(ui, id, &lines, swatches, &t.label, p, a);
        Some(lines)
    }

    /// The reading's `lines` beside the pointer `p`, right of it or left where the right has no
    /// room, and down from it inside the graph.
    #[allow(clippy::too_many_arguments)]
    fn paint_reading(
        &self,
        ui: &Ui,
        id: egui::Id,
        lines: &[String],
        swatches: Vec<(Pen, f32)>,
        label: &str,
        p: Pos2,
        a: &Areas,
    ) {
        let galleys = probe::lay_out(ui, lines, self.palette, false, true);
        let size = probe::size_of(&galleys, &swatches, false);
        let right = p.x + READING_GAP;
        let x = match right + size.x > a.plot.right() {
            true => p.x - READING_GAP - size.x,
            false => right,
        };
        let y = (p.y + READING_GAP)
            .min(a.rect.bottom() - size.y)
            .max(a.rect.top());
        let at = Rect::from_min_size(pos2(x.max(a.rect.left()), y), size);
        let probed = Probed {
            row: probe::Row::Trace(0),
            rect: a.plot,
            name: label.into(),
            reading: Reading {
                channel: 0,
                traces: Vec::new(),
                tick: 0,
                lines: lines.to_vec(),
                measuring: false,
            },
            mark: None,
            spots: Vec::new(),
            swatches,
            under: p.x,
            wants: None,
            stale: None,
        };
        let clip = a.rect.intersect(ui.clip_rect());
        probe::paint(
            ui,
            id.with(PERSIST),
            &probed,
            galleys,
            false,
            at,
            clip,
            self.palette,
        );
    }

    /// The hint a click on the time axis, or coming onto it, gives where the view selects; the
    /// keys' hint as the plot takes the focus from the keyboard; and the plot's accessible name,
    /// "Persistence view of" its label, the key's lines as the fold started or ended, and its
    /// keys, Home's in the web's words.
    pub(super) fn persist_hint_and_name(
        &self,
        ui: &Ui,
        s: &mut Persist,
        response: &Response,
        a: &Areas,
        label: &str,
        time: f64,
    ) {
        let selects = self.cursors.is_some() && !selected_by_drag(ui.ctx());
        let clicked = response.clicked_by(PointerButton::Primary)
            && response
                .interact_pointer_pos()
                .is_some_and(|p| a.axis.contains(p));
        let on = !response.dragged() && ui.rect_contains_pointer(a.axis);
        if selects && (clicked || (on && !s.on_axis)) {
            s.hint = Some(Hint::said(AXIS_SELECTS, time, HINT_SHOWN));
        }
        if !response.dragged() {
            s.on_axis = on;
        }
        const HOME: &str = "fits the window around each occurrence";
        let keyboard = keyboard::keyboard_last(ui.ctx());
        let gained = response.has_focus() && !s.focused;
        s.focused = response.has_focus();
        if gained && keyboard {
            let arrows = keyboard::draws_arrows(ui, &self.palette.labels);
            s.hint = Some(Hint {
                text: self.keys_said_home(arrows, HOME),
                keys: true,
                since: time,
                until: time + KEYS_SHOWN,
            });
        }
        if s.hint.as_ref().is_some_and(|h| time >= h.until) {
            s.hint = None;
        }
        if let Some(hint) = &s.hint {
            self.paint_hint_over(ui, a.plot, a.rect, hint, time);
        }
        let named = s.named.as_deref().unwrap_or_default().join("; ");
        let keys = self.keys_said_home(true, HOME);
        response.widget_info(|| {
            let said = format!("Persistence view of {label}, {named}. {keys}");
            WidgetInfo::labeled(egui::Role::Group, true, said)
        });
    }

    /// The scale's accessible name: the row's label, the range it shows, under a shared scale the
    /// row's and each trace's by its name otherwise, and its keys where it takes them.
    pub(super) fn name_persist_scale(
        &self,
        scale: &Response,
        t: Option<&Table<'_>>,
        s: &Persist,
        label: &str,
    ) {
        let Some(t) = t else { return };
        let Some((ks, _)) = t.rows.iter().find(|(_, digital)| !digital) else {
            return;
        };
        let marks = shown_marks(t, s.set.as_deref());
        let said =
            |k: usize| (marks[k]).and_then(|m| format_marks_said(m.hi, m.lo, m.place, &t.units[k]));
        let range = match t.table.scale() != Some(OverlayScale::Own) {
            true => said(ks[0]).unwrap_or_default(),
            false => (ks.iter())
                .filter_map(|&k| said(k).map(|r| format!("{} {r}", t.names[k])))
                .collect::<Vec<_>>()
                .join(", "),
        };
        let range = match range.is_empty() {
            true => range,
            false => format!(", {range}"),
        };
        let keys = match self.values {
            true => {
                " Up and down move it, plus and minus zoom it, Enter fits it to what the fold \
                 shows, Home shows the whole range."
            }
            false => "",
        };
        scale.widget_info(|| {
            let said = format!("Scale of {label}{range}.{keys}");
            WidgetInfo::labeled(egui::Role::Group, true, said)
        });
    }
}

/// Pans the view `by` points along time, held inside `home`, folding again once it settles.
fn pan(s: &mut Persist, view: &View, by: f32, home: &Range<i64>, time: f64) {
    let ticks = s.pan - f64::from(by) * view.per;
    let whole = ticks.round();
    s.pan = ticks - whole;
    if whole == 0.0 {
        return;
    }
    let w = &view.window;
    let by = whole as i64;
    let to = inside(
        w.start.saturating_add(by)..w.end.saturating_add(by),
        Some(home),
    );
    match to == *w {
        true => s.pan = 0.0,
        false => s.moved(to, time, SETTLE),
    }
}
