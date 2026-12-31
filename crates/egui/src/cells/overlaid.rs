//! The names of channels that share a row, beside it: a line each, after a stretch of the line its
//! trace draws in, with what the channel reads or, for all but the first, a × that gives it its row
//! back.

use egui::{Pos2, pos2};

use super::*;
use crate::icons::{self, Mark as Icon};
use crate::layout::Overlaid;

/// The least that a line of them is tall, so that each name has room to be pressed.
const LINE: f32 = 20.0;
/// The side of what takes the press of a ×, that of its cross, and what is left between it and a name.
const OUT: f32 = 20.0;
const CROSS: f32 = 12.0;
const OUT_GAP: f32 = 2.0;
/// The part of a name that stays beside what its channel reads: with no room for both, the reading is
/// left to the pointer's box.
const LEAST_NAME: f32 = 24.0;

/// What `lines` of names take of a row, a label's font `label_row` tall.
pub(crate) fn need(lines: usize, label_row: f32) -> f32 {
    lines as f32 * LINE.max(label_row) + 4.0
}

/// Where the names of a row stand: from where, and to where, a × and what a channel reads aside.
struct Room {
    from: f32,
    to: f32,
    /// What the scale's figures take beside the row.
    figures: Vec<Rect>,
    /// What the channels read ends here, where no figure is in its way.
    reads: f32,
}

/// The names beside overlaid row `o`, `rect` its part of the column, `ink` for the row's name: its
/// label's, or without one its channels'.
pub(super) fn paint(
    ui: &Ui,
    f: &Frame,
    (o, rect, ink): (&Overlaid, Rect, Color32),
    moment: Option<&Moment>,
    (placed, names): (&Placed, &Names<'_>),
    presses: &mut Presses,
) {
    let (p, painter) = (f.palette, ui.painter());
    let overlay = &f.overlays[o.overlay];
    let channels: Vec<usize> = o.traces.iter().map(|&(t, _)| f.traces[t].channel).collect();
    let lines = channels.len() + usize::from(overlay.label().is_some());
    let line = LINE.max(f.layout.label_row);
    let middle = |k: usize| rect.center().y + (k as f32 - (lines - 1) as f32 / 2.0) * line;
    let left = rect.left() + NAME_AT;
    let scale = scale_left(f, placed, o.traces[0].0);
    if let Some(label) = overlay.label() {
        let (galley, _) = cut(painter, label, &p.labels, ink, scale - left);
        let at = Align2::LEFT_CENTER.anchor_size(pos2(left, middle(0)), galley.size());
        painter.galley(at.min, galley, ink);
        let id = ("tickwave row name", channels[0]);
        names.press(ui, p, (at, id), (label, &channels), presses);
    }
    let ink = overlay.label().map_or(ink, |_| p.ink_2);
    let at = |k: usize| middle(k + lines - channels.len());

    let outs: Vec<Response> = (channels.iter().enumerate().skip(1))
        .filter(|_| names.shares)
        .map(|(k, &c)| out(ui, pos2(scale - OUT / 2.0, at(k)), (c, f.named(c).whole)))
        .collect();
    // They and the readings take the same room: the readings have it while the pointer is elsewhere.
    let crosses = !outs.is_empty()
        && (moment.is_none()
            || ui.rect_contains_pointer(rect)
            || outs.iter().any(|r| r.has_focus()));
    for (r, &c) in outs.iter().zip(&channels[1..]) {
        if crosses && names.grips {
            wash(ui, p, r, false);
            let ink = if r.hovered() { p.ink } else { p.ink_2 };
            icons::sized(painter, (Icon::Shut, CROSS), r.rect.center(), ink);
        }
        if r.clicked() {
            ui.ctx().request_repaint();
            presses.out = Some(c);
        }
        if r.secondary_clicked() {
            presses.menu = Some(channels.clone());
        }
    }

    let looks = o.traces.iter().map(|t| draw::overlay_swatch(f, o, t.1));
    let looks: Vec<draw::Swatch> = looks.collect();
    let widest = looks.iter().map(|look| look.1).fold(0.0, f32::max);
    let moment = moment.filter(|_| !crosses);
    let room = Room {
        from: left + widest + draw::SWATCH_GAP,
        to: scale - if crosses { OUT + OUT_GAP } else { 0.0 },
        figures: moment.map_or_else(Vec::new, |_| {
            draw::figures_beside(painter, f, o.traces[0].0)
        }),
        reads: match f.flags {
            Some((first, _)) if first == o.traces[0].0 => scale,
            _ => reads_to(rect.x_range()),
        },
    };
    for (k, (pen, length)) in looks.iter().enumerate() {
        draw::swatch(painter, pos2(left, at(k)), *length, pen);
        let reading = moment.and_then(|m| probe::said_at(f, channels[k], m.tick));
        let reading = reading.map(|ends| on_a_line(&ends));
        let name = room.name(ui, p, (f.name(channels[k]), ink), at(k), reading);
        press(ui, f, name, (o, k, &channels), names, presses);
    }
}

impl Room {
    /// Paints `name` with its middle at `y`, and its channel's `reading` after it where both have room.
    /// The name's rect, and whether it was cut.
    fn name(
        &self,
        ui: &Ui,
        p: &Palette,
        (name, ink): (&str, Color32),
        y: f32,
        reading: Option<String>,
    ) -> (Rect, bool) {
        let painter = ui.painter();
        let whole = draw::text_width(painter, p, name, &p.labels);
        let mut to = self.to;
        if let Some(reading) = reading {
            let galley = painter.layout_no_wrap(reading, p.figures.clone(), p.ink);
            let on = Rangef::point(y).expand(galley.size().y / 2.0);
            let clear = |at: &&Rect| at.y_range().intersects(on);
            let right = (self.figures.iter().filter(clear)).map(|at| at.left() - GAP);
            let right = right.fold(self.reads, f32::min);
            let at = Align2::RIGHT_CENTER.anchor_size(pos2(right, y), galley.size());
            if at.left() - GAP >= self.from + whole.min(LEAST_NAME) {
                to = at.left() - GAP;
                painter.galley(at.min, galley, p.ink);
            }
        }
        let (galley, was_cut) = cut_name(painter, name, &p.labels, ink, to - self.from);
        let at = Align2::LEFT_CENTER.anchor_size(pos2(self.from, y), galley.size());
        painter.galley(at.min, galley, ink);
        (at, was_cut)
    }
}

/// Has the name at `at`, that of trace `k` of `o`'s `channels`, take presses: one that opens the row's
/// sheet, or where each trace has a scale and there are more than two, one that puts its scale at the
/// row's right.
fn press(
    ui: &Ui,
    f: &Frame,
    (at, was_cut): (Rect, bool),
    (o, k, channels): (&Overlaid, usize, &[usize]),
    names: &Names<'_>,
    presses: &mut Presses,
) {
    let (p, name) = (f.palette, f.named(channels[k]));
    let id = ("tickwave trace name", channels[k]);
    let Some(right) = o.right.filter(|_| k > 0 && channels.len() > 2) else {
        if (was_cut || name.is_short()) && names.buttons.is_none() {
            whole_name(ui, at, id, name.whole);
        }
        return names.press(ui, p, (at, id), (name.whole, channels), presses);
    };
    let r = presses_at(ui, at, ui.make_persistent_id(id));
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, right == k, name.whole));
    if names.grips {
        wash(ui, p, &r, right == k);
    }
    if r.clicked() {
        ui.ctx().request_repaint();
        presses.right = Some((f.overlays[o.overlay].traces()[0].channel(), channels[k]));
    }
    if r.secondary_clicked() {
        presses.menu = Some(channels.to_vec());
    }
    r.on_hover_text(format!("{}: its scale at the row's right", name.whole));
}

/// The × about `at` that gives channel `c`, by its `name`, a row of its own.
fn out(ui: &Ui, at: Pos2, (c, name): (usize, &str)) -> Response {
    let id = ui.make_persistent_id(("tickwave trace out", c));
    let rect = Rect::from_center_size(at, vec2(OUT, OUT));
    let says = format!("Give {name} a row of its own");
    let r = ui.interact(rect, id, Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &says));
    r.on_hover_text(says)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name gives a reading its room down to a part of it that still tells it from others.
    #[test]
    fn a_name_keeps_a_part_beside_a_reading() {
        let p = crate::tests::palette();
        let mut said = Vec::new();
        for reads in 60..160 {
            let room = Room {
                from: 10.0,
                to: 160.0,
                figures: Vec::new(),
                reads: reads as f32,
            };
            let mut out = egui::Context::default().run_ui(Default::default(), |ui| {
                let name = ("supply current", p.ink);
                room.name(ui, &p, name, 20.0, Some("1.5 A".to_owned()));
            });
            out.textures_delta.clear();
            let texts = out.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((t.galley.text() == "1.5 A", t.galley.size().x)),
                _ => None,
            });
            let texts: Vec<_> = texts.collect();
            let name = texts.iter().find(|t| !t.0).expect("the name").1;
            let read = texts.iter().any(|t| t.0);
            assert!(!read || name > LEAST_NAME - 12.0, "{name} at {reads}");
            said.push(read);
        }
        assert!(!said[0] && said[99], "{said:?}");
    }
}
