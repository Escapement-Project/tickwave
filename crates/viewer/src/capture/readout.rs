//! What the cursors read: their times in the row at the foot, which the reader can type over, and
//! the Measure tab.

use eframe::egui::{self, Rect, Response, Ui, vec2};
use escapement_tickwave_egui::controls::{end, joined};
use escapement_tickwave_egui::view::Answer;
use escapement_tickwave_egui::view::readouts::{format_interval, format_rate};
use escapement_tickwave_egui::{CursorTool, CursorTools, Graph, Palette, ShapeChange};

use super::cursor_time::{self, Typed, Typing};
use super::folding::ViewMarks;
use super::{Capture, Offer};
use crate::lines::{Line, figures, live, words};
use crate::look;
use crate::measurements::{self, Measurements};
use crate::side::Tab;

/// The least that holds a cursor's time in the readout, and the most it takes; and how many times
/// that Δt takes, for its rate.
const TIME_SLOT: std::ops::RangeInclusive<f32> = 142.0..=170.0;
const DELTA: f32 = 1.7;

impl Capture {
    /// What the measurements read of the capture this frame.
    pub(super) fn readout<'a>(&'a self, answer: Option<&'a Answer>) -> measurements::Shown<'a> {
        let stretch = self.cursors.stretch();
        let statistics = (answer.filter(|_| stretch.is_some()).into_iter())
            .flat_map(|a| &a.statistics)
            .map(|s| (Some(&s.interval) == stretch.as_ref(), &s.channels[..]))
            .next();
        measurements::Shown {
            channels: self.named(),
            steps: &self.steps,
            free: self.cursor_step,
            timebase: self.timebase,
            traces: self.rows.traces.iter().map(|t| t.channel).collect(),
            lanes: &self.rows.lanes,
            cursors: self.cursors.resolved_ticks(),
            placed: self.cursors.ticks()[0].is_some(),
            moving: self.cursors.moving(),
            stretch,
            statistics,
            shape: self.decoding.shape(),
        }
    }

    /// `ticks` as the readouts write a time between edges or cursors.
    pub(super) fn time(&self, ticks: i64) -> String {
        format_interval(ticks, self.timebase, self.cursor_step)
    }

    /// The persistence view's marks, while one shows.
    fn view_marks(&self) -> Option<ViewMarks> {
        self.folding.view_marks(self.timebase, self.cursor_step)
    }

    /// Δt as the cursor line gives it: the time, and the rate a period that long makes.
    fn delta(&self, ticks: i64) -> String {
        let time = self.time(ticks);
        let rate = (ticks.checked_abs())
            .and_then(|span| format_rate(1, span, self.timebase, 1, self.cursor_step));
        match rate {
            Some(rate) => format!("{time} ({rate})"),
            None => time,
        }
    }

    /// The cursor line in the web view's words: A, and B and Δt where B is placed.
    fn cursor_line(&self) -> Option<Line> {
        let [a, b] = self.cursors.ticks();
        let at = |ticks| self.time(ticks);
        let a = a?;
        let mut parts = vec![words("A"), figures(at(a))];
        if let Some(b) = b {
            parts.extend([words("B"), figures(at(b))]);
            if let Some(dt) = b.checked_sub(a) {
                parts.extend([words("Δt"), figures(self.delta(dt))]);
            }
        }
        Some(Line(parts))
    }

    /// Every line the readout shows, and the Measure tab's while that is open, one per line, in the
    /// web view's words: what Copy copies.
    pub(super) fn copied(&self) -> String {
        let open = self.tabs.open == Some(Tab::Measure);
        let lines: Vec<String> = match self.view_marks() {
            Some(view) => {
                let span = view.span.as_ref().filter(|_| open);
                view.cursor.iter().chain(span).map(Line::text).collect()
            }
            None => {
                let mut lines: Vec<String> = self.cursor_line().iter().map(Line::text).collect();
                if open {
                    let answer = self.viewer.answer();
                    lines.extend(self.measurements.text(&self.readout(answer.as_deref())));
                }
                lines
            }
        };
        lines.join("\n")
    }

    /// Reads what the Measure tab shows, where it is the open `tab`, and the pairs asked for in it. A
    /// persistence view has neither.
    pub(super) fn measure(
        &mut self,
        ctx: &egui::Context,
        plot: Option<&Response>,
        tab: Option<Tab>,
    ) {
        #[cfg(feature = "figures")]
        {
            self.reads = None;
        }
        let open = tab == Some(Tab::Measure);
        if (!open && self.measurements.at_rest()) || self.folding.persistence.is_some() {
            return;
        }
        let answer = self.viewer.answer();
        let mut wants_pairs = self.wants_pairs && self.cursors.ticks()[1].is_some();
        let mut measurements = std::mem::take(&mut self.measurements);
        let shown = self.readout(answer.as_deref());
        // Until a drag's last search is done, they are where the one before it left them.
        if let [Some(a), Some(b)] = shown.cursors
            && !shown.moving
            && std::mem::take(&mut wants_pairs)
        {
            let [on_a, on_b] = self.cursors.channels();
            (measurements.pairs).ask([(a, on_a), (b, on_b)], shown.digital());
        }
        let says = measurements.update(ctx, &self.viewer, &shown, open);
        drop(shown);
        (self.measurements, self.wants_pairs) = (measurements, wants_pairs);
        if let Some((plot, why)) = plot.zip(says) {
            Graph::say(plot, &why);
        }
    }

    /// The readings at the cursors and from one to the other, a card a channel, and every pair of
    /// edges like the cursors'.
    pub(super) fn measure_tab(&mut self, ui: &mut Ui, palette: &Palette) {
        // Under a persistence view, the view's own marks, from the anchor (Q9).
        if let Some(view) = self.view_marks() {
            look::head(ui, Tab::Measure.words(), None, |_| {});
            if let Some(span) = &view.span {
                look::band(ui, |ui| span.show(ui, palette));
            }
            return;
        }
        let [a, b] = self.cursors.ticks();
        let title = match (a, b) {
            (Some(_), Some(_)) => "Between A and B",
            (Some(_), None) => "At A",
            _ => Tab::Measure.words(),
        };
        let delta = a.zip(b).and_then(|(a, b)| b.checked_sub(a));
        look::head(ui, title, None, |ui| {
            if let Some(delta) = delta {
                let delta = egui::RichText::new(self.delta(delta)).font(palette.figures.clone());
                ui.label(delta);
            }
        });
        look::page(ui);
        // Every pair is of edges both cursors are at rest on.
        let placed = self.cursors.resolved_ticks();
        let on_two = placed.iter().all(Option::is_some) && !self.rows.lanes.is_empty();
        let answer = self.viewer.answer();
        let mut measurements: Measurements = std::mem::take(&mut self.measurements);
        let shown = self.readout(answer.as_deref());
        let can_pair = on_two || measurements.pairs.open();
        let did = measurements.show(ui, palette, &shown, can_pair);
        #[cfg(feature = "figures")]
        let reads = {
            let lines = measurements.text(&shown);
            let waiting = lines.iter().filter(|l| l.contains(crate::lines::WAITING));
            Some((waiting.count(), lines.len()))
        };
        drop(shown);
        #[cfg(feature = "figures")]
        {
            self.reads = reads;
        }
        if did.every {
            self.wants_pairs = measurements.pairs.at_rest();
            // Pressed here, the button is in sight, and stays where it is.
            measurements.to_pairs = false;
            measurements.pairs.close();
            ui.request_repaint();
        }
        self.measurements = measurements;
        if let Some(went) = did.went {
            self.go_to_pair(went);
        }
    }

    /// What stands beside the cursors' flags.
    pub(super) fn tools(&self) -> CursorTools {
        let measures = self.tabs.open == Some(Tab::Measure);
        let mut tools = CursorTools::default();
        tools.measure = Some(measures);
        tools.pairs = Some(measures && (self.wants_pairs || !self.measurements.pairs.at_rest()));
        tools.save = Some(self.off(Offer::Trim).map_or(Ok(()), Err));
        tools
    }

    /// Does what the reader pressed there. A second press has the panel as it was before the first:
    /// Every pair, pressed where the tab was open already, leaves it open.
    pub(super) fn press_tool(&mut self, tool: CursorTool) {
        let lit = match tool {
            CursorTool::Measure => self.tools().measure == Some(true),
            CursorTool::Pairs => self.tools().pairs == Some(true),
            _ => {
                if let Some(span) = self.stretch() {
                    self.save_stretch(span);
                }
                return;
            }
        };
        if tool == CursorTool::Pairs {
            self.wants_pairs = !lit;
            self.measurements.to_pairs = !lit;
            self.measurements.pairs.close();
        }
        if !lit {
            if self.tabs.open != Some(Tab::Measure) {
                self.tab_before = Some((tool, self.tabs.open));
                self.tabs.show(Tab::Measure);
            }
            return;
        }
        let opened = self
            .tab_before
            .take_if(|(by, _)| tool == CursorTool::Measure || *by == tool);
        match opened {
            Some((_, Some(tab))) => self.tabs.show(tab),
            Some((_, None)) => self.tabs.close(),
            None if tool == CursorTool::Measure => self.tabs.close(),
            None => {}
        }
    }

    /// The cursors' times and Δt in `room` points of the row at the foot. The reader can type over
    /// a time where the graph drew the timeline and gave `plot`.
    pub fn times(&mut self, ui: &mut Ui, palette: &Palette, plot: Option<&Response>, room: f32) {
        let [a, b] = self.cursors.ticks();
        // Under a persistence view, its cursor line, and no time is typed.
        let view = self.view_marks();
        let slots = match &view {
            Some(v) => ["A", "B", "B \u{2212} A"].map(|name| {
                let figure = v.slots.iter().find(|(n, _)| *n == name);
                (name, figure.map(|(_, value)| value.clone()))
            }),
            None => {
                let at = |t| self.time(t);
                let delta = a.zip(b).and_then(|(a, b)| b.checked_sub(a));
                [
                    ("A", a.map(at)),
                    ("B", b.map(at)),
                    ("Δt", delta.map(|t| self.delta(t))),
                ]
            }
        };
        let plot = plot.filter(|_| view.is_none());
        let gaps = 2.0 * ui.spacing().item_spacing.x;
        let width = ((room - gaps) / (2.0 + DELTA)).floor();
        let width = width.clamp(0.0, *TIME_SLOT.end());
        for ((name, time), width) in slots.into_iter().zip([width, width, DELTA * width]) {
            let (_, rect) = ui.allocate_space(vec2(width, look::TALL));
            let b = name == "B";
            if let Some(plot) = plot.filter(|_| name == "A" || (b && a.is_some())) {
                self.time_slot(ui, palette, rect, (b, time.as_deref()), plot);
                continue;
            }
            let slot = cursor_time::still(ui, palette, rect, name, time.as_deref());
            self.live_slot(ui, slot.id);
            if view.is_none() && a.is_none() {
                slot.on_hover_text("Click the plot to place A, then B");
            }
        }
    }

    /// The least room `times` takes, `gap` between them.
    pub fn times_least(gap: f32) -> f32 {
        (2.0 + DELTA) * TIME_SLOT.start() + 2.0 * gap
    }

    /// Cursor A's slot of the readout, or `b`, B's, in `rect`: its time as a button, or the box it
    /// opens, over a timeline whose graph gave `plot`.
    fn time_slot(
        &mut self,
        ui: &mut Ui,
        palette: &Palette,
        rect: Rect,
        (b, time): (bool, Option<&str>),
        plot: &Response,
    ) {
        let Some(typing) = self.typing.as_mut().filter(|t| t.b == b) else {
            let button = cursor_time::button(ui, palette, rect, if b { "B" } else { "A" }, time);
            let button = button.on_hover_text(match time {
                Some(_) => "Type a time",
                None => "Type a time, or click the plot to place A, then B",
            });
            self.live_slot(ui, button.id);
            if button.clicked() {
                self.typing = Some(Typing::new(b, time));
                ui.ctx().request_repaint();
            }
            return;
        };
        let clock = (self.timebase, self.cursor_step, self.length);
        let Some(ended) = typing.show(ui, palette, rect, clock) else {
            return;
        };
        match &ended {
            Typed::Wrong(why) => return Graph::say(plot, why),
            &Typed::Taken(Some(tick)) => {
                match b {
                    true => self.cursors.place_b_at(tick),
                    false => self.cursors.place_a_at(tick),
                }
                self.cursors.bring_into_view(tick);
            }
            Typed::Taken(None) | Typed::Escaped | Typed::Left => {}
        }
        if !matches!(ended, Typed::Left) {
            plot.request_focus();
        }
        self.typing = None;
        ui.ctx().request_repaint();
    }

    /// A slot of the readout, read out as it changes, but not at each move of a drag.
    fn live_slot(&self, ui: &Ui, id: egui::Id) {
        live(ui, id);
        if self.cursors.moving() {
            ui.ctx().accesskit_node_builder(id, |node| node.set_busy());
        }
    }

    /// Clear and Copy, for the row at the foot.
    pub fn clear_and_copy(&mut self, ui: &mut Ui) {
        // Whether there is a cursor line, and a line of a persistence view's selection.
        let view = self.view_marks();
        let (cursor, span) = match &view {
            Some(v) => (v.cursor.is_some(), v.span.is_some()),
            None => (self.cursors.ticks()[0].is_some(), false),
        };
        // The trim just made, which Clear takes back before the marks.
        let trim = self.last_trim.map(|trim| match trim {
            ShapeChange::Trimmed { channel } => {
                format!("Clear the trim of {}", self.named()[channel].name)
            }
            _ => "Put back what each channel kept".to_owned(),
        });
        let copyable = cursor || (span && self.tabs.open == Some(Tab::Measure));
        let button =
            |ui: &Ui, words| egui::Button::new(words).corner_radius(end(ui, words == "Clear"));
        joined(ui, |ui| {
            let clear = button(ui, "Clear");
            if ui
                .add_enabled(cursor || span || trim.is_some(), clear)
                .on_hover_text(trim.as_deref().unwrap_or("Take the cursors away"))
                .clicked()
            {
                match (&view, &trim) {
                    // The view's own marks, which the graph clears as it takes the key (E4), or the
                    // trim just made, which it takes back.
                    (Some(_), _) | (_, Some(_)) => self.press = Some(egui::Key::Escape),
                    (None, None) => self.cursors.clear(),
                }
                ui.request_repaint();
            }
            let copy = button(ui, "Copy");
            if ui
                .add_enabled(copyable, copy)
                .on_hover_text("Copy the readout's lines")
                .clicked()
            {
                ui.ctx().copy_text(self.copied());
            }
        });
    }
}
