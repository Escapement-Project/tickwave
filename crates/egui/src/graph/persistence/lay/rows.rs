//! The names beside a persistence view's rows, each with the cross that takes its row away, and
//! "+ Row" under them: the channels that have none, each as it looks laid over itself.

use std::sync::Arc;

use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align2, Button, Galley, Pos2, Rect, RectAlign, Response, RichText, Role, ScrollArea, Sense,
    Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};
use escapement_tickwave_decode::grouped;
use escapement_tickwave_present::persistence::{By, Channel};
use escapement_tickwave_view::format::annotations::persistence::TRACES_AT_MOST;
use escapement_tickwave_view::readouts::format_interval;
use escapement_tickwave_words::{tr, tr_n};

use super::super::{Laid, Table, TableTrace, TraceRow, draw_marks};
use super::{Kept, On, Reads};
use crate::cells::{self, Cell};
use crate::column::Moment;
use crate::draw;
use crate::graph::Graph;
use crate::icons::{self, Mark};
use crate::keyboard::keyboard_last;
use crate::layout::{KEY_GAP, View};
use crate::palette::Palette;
use crate::{Lays, Window};

/// The side of the cross's button, and how far it is from the column's edge.
const CROSS: f32 = 24.0;
const EDGE: f32 = 8.0;
/// What a row reads at its widest.
const READS: &str = "0,000,000";
/// "+ Row": from the column's edge and from the rows, and how tall it is.
const LEFT: f32 = 12.0;
const UNDER: f32 = 4.0;
const TALL: f32 = 28.0;
/// The list it opens: how wide it is and how tall at most, and in each of its lines, how tall that
/// and its picture are, and how wide the names are at least and at most.
const WIDE: f32 = 344.0;
const MOST: f32 = 420.0;
const LINE: f32 = 40.0;
const PICTURE: f32 = 30.0;
const NAMES: [f32; 2] = [74.0, 190.0];
const PAD: f32 = 8.0;

/// What the reader asks of the rows.
pub(super) enum Asks {
    Add(String),
    /// By the trace's place in the table.
    Away(usize),
}

impl Asks {
    pub fn done(self, lays: &mut Lays) {
        lays.change(|holds, table| match self {
            Self::Add(channel) => holds.with_row(table, &channel),
            Self::Away(k) => holds.without_row(table, &[k]),
        });
    }
}

/// How tall a line of the names of a row of several channels is.
fn line(t: &Table<'_>) -> f32 {
    t.label_row.max(CROSS - 4.0)
}

impl Table<'_> {
    /// Row `r`'s least height in a view the reader sets up.
    pub(super) fn lay_row_least(&self, r: &TraceRow) -> f32 {
        match r.digital {
            true => (2.0 * self.figure_row).max(self.row_least(r)),
            false => self.row_least(r).max(r.traces.len() as f32 * line(self)),
        }
    }
}

impl Graph<'_> {
    /// The names beside the rows, and with the pointer on the plot, what each row reads there and
    /// when that is.
    pub(super) fn lay_names(
        &self,
        ui: &Ui,
        painter: &egui::Painter,
        on: &On<'_>,
        t: &Table<'_>,
        (kept, reads): (&Kept, Option<&Reads>),
    ) -> Option<Asks> {
        let marks = t.marks(kept.persist.set.as_deref());
        let mut labels = Vec::new();
        let mut away = None;
        for (row, laid) in t.rows.iter().zip(&on.lain.areas.rows) {
            let pressed = if row.digital {
                let k = row.traces[0];
                let counts = reads.map(|(counts, _)| counts.iter().filter(|(j, _)| *j == k));
                let found: Option<Vec<u32>> = counts.map(|c| c.map(|(_, n)| *n).collect());
                let counts = found.and_then(|c| <[u32; 2]>::try_from(c).ok());
                self.wire_name(ui, painter, on, t, (k, laid), counts)
            } else {
                let right = on.lain.areas.plot.left() - 6.0;
                draw_marks(
                    painter,
                    self.palette,
                    t,
                    (row, laid),
                    right,
                    &marks,
                    &mut labels,
                );
                self.valued_names(ui, painter, on, t, (row, laid))
            };
            away = pressed.or(away);
        }
        for (text, at, align, font, ink) in labels {
            painter.text(at, align, text, font, ink);
        }
        self.lay_moment(ui, on);
        away.map(Asks::Away)
    }

    /// The name of the digital row `laid` of trace `k`, with how many are high under the pointer and
    /// how many low, `counts`. The trace, where its cross was pressed: a picture has none.
    fn wire_name(
        &self,
        ui: &Ui,
        painter: &egui::Painter,
        on: &On<'_>,
        t: &Table<'_>,
        (k, laid): (usize, &Laid),
        counts: Option<[u32; 2]>,
    ) -> Option<usize> {
        let p = self.palette;
        let gutter = on.lain.layout.gutter.x_range();
        let rect = Rect::from_x_y_ranges(gutter, laid.top..=laid.bottom());
        let right = cells::reads_to(gutter);
        // Between what a tall row reads, before what a low one does.
        let mut cross = pos2(gutter.max - EDGE - CROSS / 2.0, rect.center().y);
        if laid.height < CROSS + 2.0 * t.figure_row {
            let reads = [tr!("high"), tr!("low")]
                .map(|level| draw::text_width(painter, p, &format!("{READS} {level}"), &p.figures));
            cross.x = right - reads[0].max(reads[1]) - CROSS / 2.0;
        }
        let TableTrace { name, said, .. } = &t.traces[k];
        let several = t.traces.len() > 1 && self.grips;
        let cell = Cell {
            rect,
            y: rect.center().y,
            inset: 0.0,
            folds: false,
            right: if several {
                cross.x - CROSS / 2.0
            } else {
                right
            },
            name,
            ink: p.ink,
            quiet: "",
            reading: &[],
        };
        let (at, cut) = cell.paint(painter, p);
        if cut || name != said {
            cells::whole_name(ui, at, ("a name of the view", k), said);
        }
        if let Some([high, low]) = counts {
            let (top, bottom) = laid.inside();
            for (y, align, n, level) in [
                (top, Align2::RIGHT_TOP, high, tr!("high")),
                (bottom, Align2::RIGHT_BOTTOM, low, tr!("low")),
            ] {
                let job = p.counted(&format!("{} {level}", grouped(n.into())), p.ink_2);
                let words = painter.layout_job(job);
                let at = align.anchor_size(Pos2::new(right, y), words.size());
                painter.galley(at.min, words, p.ink_2);
            }
        }
        (several && away(ui, p, k, cross, said)).then_some(k)
    }

    /// The names of `row`, of channels with values, a line each with its look and its cross. The
    /// trace whose cross was pressed.
    fn valued_names(
        &self,
        ui: &Ui,
        painter: &egui::Painter,
        on: &On<'_>,
        t: &Table<'_>,
        (row, laid): (&TraceRow, &Laid),
    ) -> Option<usize> {
        let p = self.palette;
        let ppp = painter.ctx().pixels_per_point();
        let left = on.lain.layout.gutter.left() + cells::NAME_AT;
        let right = on.lain.areas.plot.left() - 6.0 - self.marks_width(ui, t, row);
        let tall = line(t);
        let top = laid.top + (laid.height - row.traces.len() as f32 * tall) / 2.0;
        let looks = row.traces.iter().map(|&k| t.traces[k].swatch);
        let from = left + looks.fold(0.0, f32::max) + KEY_GAP;
        let several = t.traces.len() > 1 && self.grips;
        let mut pressed = None;
        for (n, &k) in row.traces.iter().enumerate() {
            let y = top + (n as f32 + 0.5) * tall;
            let (pen, length) = t.traces[k].swatch(p, ppp);
            draw::swatch(painter, pos2(left, y), length, &pen);
            let room = right - from - if several { CROSS } else { 0.0 };
            let TableTrace { name, said, .. } = &t.traces[k];
            let (words, cut) = cells::cut_name(painter, name, &p.labels, p.ink, room);
            let at = Align2::LEFT_CENTER.anchor_size(pos2(from, y), words.size());
            painter.galley(at.min, words, p.ink);
            if cut || name != said {
                cells::whole_name(ui, at, ("a name of the view", k), said);
            }
            if several && away(ui, p, k, pos2(right - CROSS / 2.0, y), said) {
                pressed = Some(k);
            }
        }
        pressed
    }

    /// When the pointer is, over the names.
    fn lay_moment(&self, ui: &Ui, on: &On<'_>) {
        let layout = &on.lain.layout;
        let pointer = ui.input(|i| i.pointer.hover_pos());
        let on_plot = |q: &Pos2| layout.plot.contains(*q) && ui.rect_contains_pointer(layout.plot);
        if let (Some(q), Some(placed)) = (pointer.filter(on_plot), &layout.column)
            && let Window::At(window) = &self.state.window
        {
            let tick = View::new(window.clone(), layout.plot).tick(q.x).floor() as i64;
            let moment = Moment {
                tick,
                span: None,
                time: format_interval(tick, on.facts.timebase, on.facts.step),
                long: None,
                marked: false,
            };
            cells::corner(ui.painter(), self.palette, placed.corner, &moment);
        }
    }

    /// "+ Row" under the rows, and the list it opens. The channel taken there.
    pub(super) fn lay_add(&self, ui: &mut Ui, on: (Rect, f32), lays: &mut Lays) -> Option<Asks> {
        let p = self.palette;
        let table = &lays.views().shown()?.table;
        let without = lays.holds().channels.iter();
        let without: Vec<Channel> = without
            .filter(|c| table.traces.iter().all(|t| t.channel != c.name))
            .cloned()
            .collect();
        let off = match (table.traces.len() >= TRACES_AT_MOST, without.is_empty()) {
            (true, _) => Some(tr_n!(
                TRACES_AT_MOST,
                "A view holds at most {n} rows",
                n = TRACES_AT_MOST
            )),
            (_, true) => Some(tr!("Every channel has a row").to_owned()),
            _ => None,
        };
        let (names, foot) = on;
        let at = pos2(names.left() + LEFT, foot + UNDER);
        let room = Rect::from_min_size(at, vec2(names.width() - LEFT, TALL));
        let build = UiBuilder::new().id_salt("a view's rows").max_rect(room);
        let mut ui = ui.new_child(build);
        let words = RichText::new(tr!("+ Row")).font(p.labels.clone());
        let button = Button::new(words.color(p.ink_2)).frame_when_inactive(false);
        let button = button.min_size(vec2(0.0, TALL));
        let button = ui.add_enabled(off.is_none(), button);
        let button = match &off {
            Some(why) => button.on_disabled_hover_text(why),
            None => button.on_hover_text(tr!("Lay another channel under these")),
        };
        let popup = egui::Popup::from_toggle_button_response(&button)
            .align(RectAlign::TOP_START)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .width(WIDE);
        let shown = popup.show(|ui| {
            let taken = self.lay_list(ui, &without, lays);
            if taken.is_some() {
                ui.close();
            }
            taken
        });
        shown?.inner.map(Asks::Add)
    }

    /// The channels `without` a row, as they are shown. The name of the one taken.
    fn lay_list(&self, ui: &mut Ui, without: &[Channel], lays: &mut Lays) -> Option<String> {
        let p = self.palette;
        ui.set_width(WIDE);
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            ui.label(RichText::new(tr!("Add a row")).color(p.ink).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::button(ui, p, Mark::Shut, tr!("Close")).clicked() {
                    ui.close();
                }
            });
        });
        ui.separator();
        let ppp = ui.ctx().pixels_per_point();
        let words: Vec<_> = (without.iter())
            .map(|c| add_name(ui, p, &c.shown))
            .collect();
        let widest = (words.iter()).fold(NAMES[0], |wide, w| wide.max(w.size().x.ceil()));
        let picture = vec2(WIDE - widest - 3.0 * PAD, PICTURE);
        let size = [picture.x, picture.y].map(|n| (n * ppp).round() as u32);
        let names = without.iter().map(|c| c.name.clone()).collect();
        let pictures = lays.pictures((ui.ctx(), self.viewer), names, size);
        let list = ScrollArea::vertical().max_height(MOST - LINE);
        let list = list.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut taken = None;
            for (c, words) in without.iter().zip(words) {
                let r = add_line(ui, p, (c, words), (pictures.get(&c.name), picture));
                if r.clicked() {
                    taken = Some(c.name.clone());
                }
            }
            taken
        });
        list.inner
    }
}

/// The name of a line of the list, on a second row where it is longer than the names may be.
fn add_name(ui: &Ui, p: &Palette, shown: &str) -> Arc<Galley> {
    let mut job = LayoutJob::simple(shown.to_owned(), p.labels.clone(), p.ink, 0.0);
    job.wrap = TextWrapping {
        max_width: NAMES[1],
        max_rows: 2,
        ..TextWrapping::default()
    };
    ui.painter().layout_job(job)
}

/// A line of the list: a `channel`, in `words`, and its picture, `size` large, once there is one.
fn add_line(
    ui: &mut Ui,
    p: &Palette,
    (channel, words): (&Channel, Arc<Galley>),
    (picture, size): (Option<&egui::TextureHandle>, egui::Vec2),
) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), LINE), Sense::click());
    let whole = channel.called(By::Whole);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, whole));
    if !ui.is_rect_visible(rect) {
        return r;
    }
    lit(ui, p, &r, rect);
    let painter = ui.painter();
    let (y, cut) = (rect.center().y, words.elided || channel.whole.is_some());
    let at = pos2(rect.left() + PAD, y - words.size().y / 2.0);
    painter.galley(at, words, p.ink);
    if let Some(picture) = picture {
        let at = pos2(rect.left() + WIDE - PAD - size.x, y - size.y / 2.0);
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        painter.image(picture.id(), Rect::from_min_size(at, size), uv, p.ink);
    }
    match cut {
        true => r.on_hover_text(whole),
        false => r,
    }
}

/// The wash and the ring of what may be pressed at `rect`, under the pointer and in focus.
fn lit(ui: &Ui, p: &Palette, r: &Response, rect: Rect) {
    if r.hovered() || r.is_pointer_button_down_on() {
        ui.painter().rect_filled(rect, 4.0, p.wash);
    }
    if r.has_focus() && keyboard_last(ui.ctx()) {
        let ring = Stroke::new(1.5, p.ink);
        ui.painter()
            .rect_stroke(rect, 4.0, ring, StrokeKind::Inside);
    }
}

/// The cross about `at` that takes away the row of `name`, trace `k`. Whether it was pressed.
fn away(ui: &Ui, p: &Palette, k: usize, at: Pos2, name: &str) -> bool {
    let rect = Rect::from_center_size(at, vec2(CROSS, CROSS));
    let id = ui.make_persistent_id(("away", k));
    let r = ui.interact(rect, id, Sense::click());
    let says = tr!("Take the row of {name} away", name);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &says));
    lit(ui, p, &r, rect);
    let ink = if r.hovered() { p.ink } else { p.ink_2 };
    icons::draw(ui.painter(), Mark::Shut, at, ink);
    r.on_hover_text(says).clicked()
}
