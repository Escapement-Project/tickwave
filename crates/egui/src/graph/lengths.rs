//! The rows of how long each pulse lasts, one under a digital channel's own.

use egui::{Align2, Id, StrokeKind};
use escapement_tickwave_look::{DotRow, Piece};
use escapement_tickwave_view::readouts::format_source_interval;
use escapement_tickwave_words::{Marked, tr, tr_mark, tr_n};

use super::*;
use crate::Lengths;
use crate::cells;
use crate::icons::{self, Mark};
use crate::lengths::{self, Place, Pointed};

/// What a row says of itself, how far in from the channel's name, and the side of its cross.
const SAYS: Marked = tr_mark!("how long each lasts");
const UNDER: f32 = 8.0;
const INSET: f32 = DotRow::INSET as f32;
const CROSS: f32 = 12.0;
/// The widest label a scale has, but one of very long times.
pub(super) const WIDEST: &str = "100\u{a0}µs";
/// How far from a dot the pointer may be.
const REACH: f32 = 7.0;

impl<'a> Graph<'a> {
    /// Gives each digital channel that `lengths` shows a row under its own: a dot for every pulse, where
    /// it begins across and how long it lasts up, on one scale for the whole recording. High pulses are
    /// in the trace's colour and low ones paler. One unlike the rest (`look::Lasts`) stands out, with how
    /// long it is beside it. The pointer on a dot reads its pulse, and a press sets the cursors on its
    /// two edges.
    pub fn lengths(mut self, lengths: &'a mut Lengths) -> Self {
        self.lengths = Some(lengths);
        self
    }

    pub(super) fn has_lengths(&self, channel: usize) -> bool {
        (self.lengths.as_ref()).is_some_and(|lengths| lengths.shows(channel))
    }

    /// `order` with such a row under each lane whose channel has one.
    pub(super) fn with_lengths(&self, order: Vec<Row>) -> Vec<Row> {
        let under = |r: Row| match r {
            Row::Lane(k) if self.has_lengths(self.lanes[k]) => Some(Row::Under(k)),
            _ => None,
        };
        (order.into_iter())
            .flat_map(|r| std::iter::once(r).chain(under(r)))
            .collect()
    }

    /// Sets the cursors on the edges of `pulse`, whose dot was pressed: whether there are cursors.
    pub(super) fn take_pulse(&mut self, ui: &Ui, pulse: &Piece) -> bool {
        let Some(cursors) = self.cursors.as_deref_mut() else {
            return false;
        };
        cursors.clear();
        cursors.place_a_at(pulse.from.axis);
        cursors.place_b_at(pulse.to.axis);
        ui.ctx().request_repaint();
        true
    }
}

/// Draws the rows of `lengths` that `f` has: the pulse whose dot was pressed.
pub(super) fn show(
    ui: &mut Ui,
    id: Id,
    lengths: &mut Lengths,
    viewer: &Viewer,
    f: &draw::Frame<'_>,
) -> Option<Piece> {
    let (mut shut, mut taken, mut on) = (None, None, false);
    let whole = ui.clip_rect();
    for (k, (&channel, &rect)) in f.lanes.iter().zip(&f.layout.under).enumerate() {
        ui.set_clip_rect(f.layout.seen_of(Row::Under(k)).intersect(whole));
        if !rect.intersects(ui.clip_rect()) {
            continue;
        }
        let place = Place {
            window: &f.view.window,
            size: rect.size().into(),
            pixels_per_point: f.pixels_per_point,
            palette: f.palette,
            ink: f.ink,
        };
        lengths.read(ui.ctx(), viewer, channel, &place);
        let id = id.with(("pulse lengths", channel));
        let r = ui.interact(rect, id, Sense::CLICK);
        // A finger is gone from the row as it lifts, and a mouse can be: the press stays where it was.
        let at = match lengths.pressed() {
            Some((of, at)) => (of == channel).then_some(at),
            None => r.hover_pos().or_else(|| r.interact_pointer_pos()),
        };
        if let Some(at) = at {
            let pointed = lengths.point(viewer, channel, (at, rect.min, REACH), &place);
            pointed.pressed |= r.clicked();
            (taken, on) = (taken.or(pointed.taken()), true);
        }
        let Some(of) = lengths.of(channel) else {
            continue;
        };
        name(&r, f.named(channel).whole, of);
        let cell = Rect::from_x_y_ranges(f.layout.gutter.x_range(), rect.y_range());
        draw(ui.painter(), f, (rect, cell), of);
        if cross(ui, f, cell, (id, f.named(channel).whole)) {
            shut = Some(channel);
        }
        let pointed = (lengths.pointed.as_ref()).filter(|p| p.channel == channel && r.hovered());
        if let Some((pointed, pulse)) = pointed.and_then(|p| Some((p, p.found?))) {
            read(&r, f, (rect, of), pointed, &pulse, viewer);
        }
    }
    ui.set_clip_rect(whole);
    if !on {
        lengths.pointed = None;
    }
    if let Some(channel) = shut {
        lengths.show(channel, false);
        let why = "a row of pulse lengths was taken away";
        ui.ctx().request_discard(why);
    }
    taken
}

fn name(r: &Response, channel: &str, of: &lengths::Of) {
    let odd = of.drawn.as_ref().map_or(0, |drawn| drawn.odd);
    let says = match odd {
        0 => tr!("How long each pulse of {channel} lasts", channel),
        n => tr_n!(
            n,
            "How long each pulse of {channel} lasts, {n} here unlike the rest",
            channel,
            n
        ),
    };
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, &says));
}

/// The dots, over a hairline at each whole power of ten. In the names' column, `cell`, is what the row
/// is, with the powers, or where they're close the first and the last, that clear it.
fn draw(
    painter: &egui::Painter,
    f: &draw::Frame<'_>,
    (rect, cell): (Rect, Rect),
    of: &lengths::Of,
) {
    let (l, p) = (f.layout, f.palette);
    let smaller = |font: &egui::FontId| egui::FontId {
        size: font.size - crate::palette::SMALLER,
        ..font.clone()
    };
    let said = match of.drawn.is_none() && of.waits() {
        true => format!("{} \u{2026}", escapement_tickwave_words::of(SAYS)),
        false => escapement_tickwave_words::of(SAYS).to_owned(),
    };
    // Beside a graph that has no column for names, there is room for the scale alone.
    let said = l.column.as_ref().map(|_| {
        let at = pos2(cell.left() + cells::NAME_AT + UNDER, cell.center().y);
        let wide = cells::reads_to(cell.x_range()) - at.x;
        let (said, _) = cells::cut(painter, &said, &smaller(&p.labels), p.ink_2, wide);
        let at = Align2::LEFT_CENTER.anchor_size(at, said.size());
        painter.galley(at.min, said, p.ink_2);
        at
    });
    let (left, middle) = (rect.left() + 8.0, rect.center().y);
    if let Some(says) = of.says() {
        let at = pos2(left, middle);
        painter.text(at, Align2::LEFT_CENTER, says, p.labels.clone(), p.ink_2);
        return;
    }
    let Some(scale) = of.scale() else { return };
    let tall = rect.height() - 2.0 * INSET;
    let y = |power: i32| rect.top() + INSET + scale.down(f64::from(power)) as f32 * tall;
    let hair = Stroke::new(1.0, p.hair);
    for power in scale.decades() {
        let y = y(power).round() + 0.5;
        painter.hline(rect.x_range(), y, hair);
    }
    let mut labels: Vec<_> = scale.labels(0.0).collect();
    let close = |two: &[(i32, String)]| y(two[0].0) - y(two[1].0) < l.figure_row;
    if labels.windows(2).any(close) {
        labels.drain(1..labels.len() - 1);
    }
    for (power, says) in labels {
        let says = painter.layout_no_wrap(says, smaller(&p.figures), p.ink_2);
        let at = pos2(l.gutter.right() - 6.0, y(power));
        let at = Align2::RIGHT_CENTER.anchor_size(at, says.size());
        if said.is_none_or(|said| !at.expand2(vec2(4.0, 0.0)).intersects(said)) {
            painter.galley(at.min, says, p.ink_2);
        }
    }
    if let Some(drawn) = &of.drawn {
        let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
        lengths::paint(&painter, drawn, rect.y_range(), |t| f.view.x(t as f64));
    }
}

/// While the pointer is on the row's part of the names' column, or the focus on it, a cross that takes
/// the row away, where a channel's has its grip: whether it was pressed.
fn cross(ui: &Ui, f: &draw::Frame<'_>, cell: Rect, (id, channel): (Id, &str)) -> bool {
    let p = f.palette;
    let at = pos2(cell.left() + crate::column::GRIP_AT, cell.center().y);
    let rect = Rect::from_center_size(at, Vec2::splat(CROSS + 8.0));
    let r = ui.interact(rect, id.with("shut"), Sense::click());
    let words = tr!(
        "Take away the row of how long {channel}'s pulses last",
        channel
    );
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &words));
    if ui.rect_contains_pointer(cell) || r.has_focus() {
        if r.hovered() {
            ui.painter().rect_filled(rect, 4.0, p.wash);
        }
        if r.has_focus() {
            let ring = Stroke::new(1.5, p.ink);
            (ui.painter()).rect_stroke(rect, 4.0, ring, StrokeKind::Outside);
        }
        icons::sized(ui.painter(), (Mark::Shut, CROSS), at, p.ink_2);
    }
    r.on_hover_text(tr!("Take this row away")).clicked()
}

/// A ring about the dot of `pulse`, and what that is beside the pointer.
fn read(
    r: &Response,
    f: &draw::Frame<'_>,
    (rect, of): (Rect, &lengths::Of),
    pointed: &Pointed,
    pulse: &Piece,
    viewer: &Viewer,
) {
    let Some(down) = of.down(pulse) else { return };
    let y = rect.top() + INSET + down as f32 * (rect.height() - 2.0 * INSET);
    let at = pos2(f.view.x(pulse.from.axis as f64), y);
    let ring = Stroke::new(1.5, f.palette.ink);
    let clip = rect.intersect(r.ctx.input(|i| i.viewport_rect()));
    let painter = r.ctx.layer_painter(r.layer_id).with_clip_rect(clip);
    painter.circle_stroke(at, DotRow::RING as f32, ring);
    let own = viewer.recording(|r| r.mapping(pointed.channel).map(|map| map.m()));
    let Ok(m) = own else { return };
    let long = format_source_interval(pulse.length(), f.facts.timebase, m);
    let from = format_interval(pulse.from.axis, f.facts.timebase, f.facts.step);
    let says = match pulse.level {
        true => tr!("high for {time}, from {from}", time = long, from),
        false => tr!("low for {time}, from {from}", time = long, from),
    };
    r.clone().on_hover_text_at_pointer(says);
}
