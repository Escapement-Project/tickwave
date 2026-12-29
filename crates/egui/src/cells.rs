//! What the names' column of a graph says beside its rows (`Graph::names_column`): a name, cut before
//! what the row reads is, and the corner over the names that says when the readings are for.

use std::sync::Arc;

use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align2, AsIdSalt, Color32, FontId, Galley, Id, Painter, Pos2, Rangef, Rect, Response, Role,
    Sense, Stroke, StrokeKind, TextStyle, Ui, WidgetInfo, pos2, vec2,
};

use crate::column::{Column, Moment, Placed};
use crate::draw::{self, Frame};
use crate::palette::Palette;
use crate::probe;
use crate::rows::Row;

/// From a row's left, where its name starts, without a chevron and after one.
pub(crate) const NAME_AT: f32 = 25.0;
const NAME_AFTER: f32 = 45.0;
/// Between a cell's words, and at the column's right.
const GAP: f32 = 8.0;
const PAD: f32 = 10.0;
/// The height that a host's field takes at a row (`Graph::taking`), and from the row's left, where
/// its room starts, right of the grip.
pub(crate) const FIELD: f32 = 28.0;
pub(crate) const ROOM_AT: f32 = 16.0;
/// How large what a row says beside them is.
const SAID: f32 = 11.5;
/// In a key, a role's line, and how far roles are apart.
const SWATCH: f32 = 12.0;
const ROLES_APART: f32 = 8.0;
/// In the corner, the room between its words, and that of the cross before them.
const BETWEEN: f32 = 4.0;
const MARK: f32 = 16.0;
/// Each side of a chevron.
#[cfg(feature = "decode")]
const CHEVRON: f32 = 3.5;

/// A chevron about `at`: down where `open`, else to the right.
#[cfg(feature = "decode")]
pub(crate) fn chevron(painter: &Painter, at: Pos2, open: bool, ink: Color32) {
    let turned = |x: f32, y: f32| match open {
        true => at + vec2(x, y),
        false => at + vec2(y, x),
    };
    let half = CHEVRON / 2.0;
    let line = vec![
        turned(-CHEVRON, -half),
        turned(0.0, half),
        turned(CHEVRON, -half),
    ];
    painter.line(line, Stroke::new(1.5, ink));
}

/// `text` in `font`, cut to `width` with an ellipsis where it is wider, and whether it was cut.
pub(crate) fn cut(
    painter: &Painter,
    text: &str,
    font: &FontId,
    ink: Color32,
    width: f32,
) -> (Arc<Galley>, bool) {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font.clone(), ink);
    job.wrap = TextWrapping::truncate_at_width(width.max(0.0));
    let galley = painter.layout_job(job);
    let was = galley.elided;
    (galley, was)
}

/// What a row's cell says: its name in `ink`, cut before its reading is and shown whole where the
/// pointer rests on it, and after it, while the row reads nothing, `quiet`.
pub(crate) struct Cell<'c> {
    /// The row's part of the column.
    pub rect: Rect,
    /// The middle of its line of words.
    pub y: f32,
    pub inset: f32,
    /// The name stands after a chevron.
    pub folds: bool,
    /// Where the reading ends.
    pub right: f32,
    pub name: &'c str,
    pub ink: Color32,
    pub quiet: &'c str,
    /// A line each, from the top.
    pub reading: &'c [String],
}

impl Cell<'_> {
    /// Where the name starts.
    pub(crate) fn left(&self) -> f32 {
        let at = if self.folds { NAME_AFTER } else { NAME_AT };
        self.rect.left() + at + self.inset
    }

    /// Paints it with `painter`; the rect of the name, and whether it was cut.
    pub(crate) fn paint(&self, painter: &Painter, p: &Palette) -> (Rect, bool) {
        let mut right = self.right;
        for (k, line) in self.reading.iter().enumerate() {
            let galley = painter.layout_no_wrap(line.clone(), p.figures.clone(), p.ink);
            let down = k as f32 - (self.reading.len() - 1) as f32 / 2.0;
            let on = pos2(self.right, self.y + down * galley.size().y);
            let at = Align2::RIGHT_CENTER.anchor_size(on, galley.size());
            right = right.min(at.left() - GAP);
            painter.galley(at.min, galley, p.ink);
        }
        let left = self.left();
        let (name, was_cut) = cut(painter, self.name, &p.labels, self.ink, right - left);
        let at = Align2::LEFT_CENTER.anchor_size(pos2(left, self.y), name.size());
        painter.galley(at.min, name, self.ink);
        let after = at.right() + GAP;
        if self.reading.is_empty() && !self.quiet.is_empty() && right - after > 2.0 * GAP {
            let (quiet, _) = cut(painter, self.quiet, &p.labels, p.ink_2, right - after);
            let beside = Align2::LEFT_CENTER.anchor_size(pos2(after, self.y), quiet.size());
            painter.galley(beside.min, quiet, p.ink_2);
        }
        (at, was_cut)
    }
}

/// Where the readings of the column of `gutter` end, but an analog row's.
pub(crate) fn reads_to(gutter: Rangef) -> f32 {
    gutter.max - PAD
}

/// What a channel's row says of it, quietly, in the place of what the channel reads: an analog one
/// over the host's fields, a digital one at the right of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowSays {
    pub channel: usize,
    pub words: String,
    /// More of it, where the pointer rests on the words.
    pub more: String,
    /// In ink and in the figures' font: what the reader has made of the channel, not what it holds.
    pub made: bool,
}

/// What a row whose fields are the host's says and reads: `reading` a line each, else `says`. `y`
/// is the middle of its fields, `right` where its words end, and `analog` whether they lie over
/// and under those.
struct Given<'g> {
    rect: Rect,
    y: f32,
    right: f32,
    analog: bool,
    reading: &'g [String],
    says: Option<&'g RowSays>,
}

impl Given<'_> {
    /// How far under the middle of the fields the next line is, each `line` tall.
    fn under(&self, line: f32) -> f32 {
        (FIELD + line) / 2.0
    }

    fn paint(&self, ui: &Ui, p: &Palette, line: f32) {
        let painter = ui.painter();
        let past = if self.analog { self.under(line) } else { 0.0 };
        if !self.reading.is_empty() {
            let words = match self.analog {
                true => on_a_line(self.reading),
                false => self.reading.concat(),
            };
            let room = self.right - self.rect.left() - ROOM_AT;
            let (words, _) = cut(painter, &words, &p.figures, p.ink, room);
            let at = pos2(
                self.right - words.size().x,
                self.y + past - words.size().y / 2.0,
            );
            painter.galley(at, words, p.ink);
            return;
        }
        let Some(says) = self.says.filter(|s| !s.words.is_empty()) else {
            return;
        };
        let (family, ink) = match says.made {
            true => (p.figures.family.clone(), p.ink),
            false => (TextStyle::Body.resolve(ui.style()).family, p.ink_2),
        };
        let font = FontId::new(SAID, family);
        let words = painter.layout_no_wrap(says.words.clone(), font, ink);
        let left = match self.analog {
            true => self.rect.left() + ROOM_AT + 24.0,
            false => self.right - words.size().x,
        };
        let at = pos2(left, self.y - past - words.size().y / 2.0);
        let over = Rect::from_min_size(at, words.size());
        painter.galley(at, words, ink);
        if !says.more.is_empty() {
            whole_name(ui, over, ("tickwave row says", says.channel), &says.more);
        }
    }
}

/// What the names of a graph's own rows are drawn by: the column; what a host with names of its own
/// there says of the channels; where the names are buttons, the channel whose sheet is open; and
/// whether what is there for the pointer is drawn (`Graph::grips`).
pub(crate) struct Names<'n> {
    pub column: &'n Column<'n>,
    pub says: Option<&'n [RowSays]>,
    pub buttons: Option<Option<usize>>,
    pub grips: bool,
}

/// What the names took of a frame's clicks.
#[derive(Default)]
pub(crate) struct Presses {
    /// The channel of the name pressed, the first of an overlaid row's, and the name's button.
    pub name: Option<(usize, Response)>,
    /// The channels of the row whose name was clicked with the secondary button.
    pub menu: Option<Vec<usize>>,
}

impl Names<'_> {
    /// Has the name of the row of `channels` at `at` be a button, where names are.
    fn press(
        &self,
        ui: &Ui,
        p: &Palette,
        at: Rect,
        (name, channels): (&str, &[usize]),
        presses: &mut Presses,
    ) {
        let (Some(open), Some(&first)) = (self.buttons, channels.first()) else {
            return;
        };
        let id = ui.make_persistent_id(("tickwave row name", first));
        let says = format!("{name}: its scale and place");
        let is_open = open.is_some_and(|c| channels.contains(&c));
        let r = name_button(ui, p, (at, id), (name, &says), is_open, self.grips);
        if r.secondary_clicked() {
            presses.menu = Some(channels.to_vec());
        }
        if r.clicked() {
            ui.ctx().request_repaint();
            presses.name = Some((first, r));
        }
    }
}

/// The button `id` over a row's `name` at `at`, for a sheet that is open or not, which `says` so on
/// hover: with `lit`, it shows the pointer and the focus on it.
pub(crate) fn name_button(
    ui: &Ui,
    p: &Palette,
    (at, id): (Rect, Id),
    (name, says): (&str, &str),
    is_open: bool,
    lit: bool,
) -> Response {
    let r = ui.interact(at.expand2(vec2(2.0, 1.0)), id, Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    // Hue-free: the ink's wash under the pointer, an ink ring for the focus.
    if lit && r.hovered() {
        ui.painter().rect_filled(r.rect, 4.0, p.wash);
    }
    if lit {
        ring(ui, p, &r);
    }
    (ui.ctx()).accesskit_node_builder(id, |node| node.set_expanded(is_open));
    r.on_hover_text(says)
}

/// The ring round what has the focus.
pub(crate) fn ring(ui: &Ui, p: &Palette, response: &Response) {
    if response.has_focus() {
        let ring = Stroke::new(1.5, p.ink);
        (ui.painter()).rect_stroke(response.rect, 4.0, ring, StrokeKind::Outside);
    }
}

/// The cells of the graph's own rows, each with what its channels read at `moment`, their names left
/// to a host that says more of them; in `lines` how far down the line of each's name is, by its
/// place; and in `presses` what was done at the names.
pub(crate) fn rows(
    ui: &Ui,
    f: &Frame,
    (placed, names): (&Placed, &Names<'_>),
    moment: Option<&Moment>,
    lines: &mut [f32],
    presses: &mut Presses,
) {
    let (l, p) = (f.layout, f.palette);
    let painter = ui.painter();
    let gutter = l.gutter.x_range();
    for (place, &r) in l.order.iter().enumerate() {
        let rect = Rect::from_x_y_ranges(gutter, l.row(r).y_range());
        if !f.draws(r) || !rect.intersects(ui.clip_rect()) {
            continue;
        }
        let read = (f.read.as_ref()).is_some_and(|read| read.row == r);
        let ink = if read { p.ink } else { p.ink_2 };
        let inset = placed.insets[place];
        let (channel, right) = match r {
            Row::Held(_) | Row::Under(_) => continue,
            Row::Trace(i) if l.overlaid_of(i).is_some() => {
                overlaid(ui, f, (rect, i, ink), moment, (names, presses));
                continue;
            }
            Row::Trace(i) => (f.traces[i].channel, placed.marks - 4.0),
            Row::Lane(k) => (f.lanes[k], reads_to(gutter)),
        };
        let line = l.label_row;
        // The key under the name, as far as the row has room for both.
        let room = (rect.height() / line) as usize;
        let from = rect.left() + NAME_AT + inset;
        let key = key_of(f, names.column, channel);
        let key = Key::of(painter, f, &key, reads_to(gutter) - from, room.max(1) - 1);
        let y = rect.center().y - key.lines as f32 * line / 2.0;
        lines[place] = y;
        let reading = moment.and_then(|m| probe::said_at(f, channel, m.tick));
        if let Some(says) = names.says {
            let right = match r {
                Row::Trace(i) => draw::lower_figure(painter, f, i)
                    .map_or(right, |figure| right.min(figure - GAP)),
                _ => right,
            };
            let given = Given {
                rect,
                y,
                right,
                analog: matches!(r, Row::Trace(_)),
                reading: reading.as_deref().unwrap_or_default(),
                says: says.iter().find(|s| s.channel == channel),
            };
            given.paint(ui, p, line);
            key.paint(painter, p, pos2(from, y + given.under(line)), line);
            continue;
        }
        let cell = Cell {
            rect,
            y,
            inset,
            folds: false,
            right,
            name: f.name(channel),
            ink,
            quiet: "",
            reading: reading.as_deref().unwrap_or_default(),
        };
        let (at, was_cut) = cell.paint(painter, p);
        if was_cut && names.buttons.is_none() {
            whole_name(ui, at, ("tickwave name", channel), cell.name);
        }
        names.press(ui, p, at, (cell.name, &[channel]), presses);
        key.paint(painter, p, pos2(from, y + line), line);
    }
}

/// Shows `name` whole where the pointer rests on what `at` shows of it.
pub(crate) fn whole_name(ui: &Ui, at: Rect, id: impl AsIdSalt, name: &str) {
    let id = ui.make_persistent_id(id);
    ui.interact(at, id, Sense::hover()).on_hover_text(name);
}

/// The roles that paint channel `c`, by their place in the frame's: those the decode paints it
/// with, and the sidecar's where it has painted the channel in an answer yet.
fn key_of(f: &Frame, column: &Column, c: usize) -> Vec<usize> {
    let decoded = (column.keyed.iter()).find(|(k, _)| *k == c);
    let declared = f.painted.contains(&c).then_some(f.facts.roles.iter());
    let named: Vec<&str> = (declared.into_iter().flatten().map(|r| r.name.as_str()))
        .chain(
            decoded
                .iter()
                .flat_map(|(_, on)| on.iter().map(|r| r.name.as_str())),
        )
        .collect();
    (0..f.roles.len())
        .filter(|&k| named.contains(&f.roles[k].name.as_str()))
        .collect()
}

/// How many lines the key of the roles labelled `labels` takes in `width`, as `Key::of` wraps it.
pub(crate) fn key_lines<'l>(
    painter: &Painter,
    p: &Palette,
    labels: impl Iterator<Item = &'l str>,
    width: f32,
) -> usize {
    let from = SWATCH + draw::SWATCH_GAP;
    let (mut lines, mut x) = (0, 0.0);
    for label in labels {
        let wide = from + draw::text_width(painter, p, label, &p.labels);
        if lines == 0 || x + wide > width {
            (lines, x) = (lines + 1, 0.0);
        }
        x += wide + ROLES_APART;
    }
    lines
}

/// The key of who drives a channel, laid out: each a short line drawn as the role's lines are, then
/// its label.
struct Key {
    /// Each with where it is, from the key's left and by its line down.
    roles: Vec<(draw::Pen, Arc<Galley>, f32, usize)>,
    lines: usize,
}

impl Key {
    /// Of `roles`, by their places in the frame's, in `width`: on one line, or as many as `most`. A
    /// label that has no room there is cut.
    fn of(painter: &Painter, f: &Frame, roles: &[usize], width: f32, most: usize) -> Self {
        let p = f.palette;
        let mut key = Self {
            roles: Vec::new(),
            lines: 0,
        };
        let mut x = 0.0;
        for role in roles.iter().map(|&k| &f.roles[k]) {
            let Some(pen) = draw::role_pen(f, &role.name).filter(|_| most > 0) else {
                continue;
            };
            let from = SWATCH + draw::SWATCH_GAP;
            let whole = cut(painter, &role.label, &p.labels, p.ink_2, width - from).0;
            let fits = x + from + whole.size().x <= width;
            if key.lines == 0 || !fits && key.lines < most {
                (key.lines, x) = (key.lines + 1, 0.0);
            }
            let label = match x + from + whole.size().x <= width {
                true => whole,
                false if width - x < 2.0 * from => return key,
                false => cut(painter, &role.label, &p.labels, p.ink_2, width - x - from).0,
            };
            let wide = label.size().x;
            key.roles.push((pen, label, x, key.lines - 1));
            x += from + wide + ROLES_APART;
        }
        key
    }

    /// Paints it from `at`, the middle of its first line at its left, the next `line` under that.
    fn paint(self, painter: &Painter, p: &Palette, at: Pos2, line: f32) {
        for (pen, label, x, down) in self.roles {
            let at = at + vec2(x, down as f32 * line);
            draw::swatch(painter, at, SWATCH, &pen);
            let up = vec2(SWATCH + draw::SWATCH_GAP, -label.size().y / 2.0);
            painter.galley(at + up, label, p.ink_2);
        }
    }
}

/// A reading's `ends`, the greatest first, on one line, their unit said once where it's one.
fn on_a_line(ends: &[String]) -> String {
    let [greatest, least] = ends else {
        return ends.concat();
    };
    let unit = |s: &str| s.rfind('\u{a0}').map_or("", |at| &s[at..]).to_owned();
    let least = match unit(least) == unit(greatest) {
        true => least.strip_suffix(&unit(least)).unwrap_or(least),
        false => least,
    };
    format!("{least} to {greatest}")
}

/// An overlaid row's cell, led by trace `i`: its label, then a line a trace, its swatch, its name
/// and what it reads, between its scales' figures at the row's top and foot.
fn overlaid(
    ui: &Ui,
    f: &Frame,
    (rect, i, ink): (Rect, usize, Color32),
    moment: Option<&Moment>,
    (names, presses): (&Names<'_>, &mut Presses),
) {
    let (l, p, painter) = (f.layout, f.palette, ui.painter());
    let Some(o) = l.overlaid_of(i) else { return };
    let line = l.label_row;
    let top = rect.center().y - (o.traces.len() + 1) as f32 * line / 2.0;
    let left = rect.left() + NAME_AT;
    let right = reads_to(rect.x_range());
    let label = draw::overlaid_label(f, o);
    let (galley, _) = cut(painter, &label, &p.labels, ink, right - left);
    let at = Rect::from_min_size(pos2(left, top), galley.size());
    painter.galley(at.min, galley, ink);
    let channels: Vec<usize> = o.traces.iter().map(|&(t, _)| f.traces[t].channel).collect();
    names.press(ui, p, at, (&label, &channels), presses);
    for (k, &(t, place)) in o.traces.iter().enumerate() {
        let y = top + (k as f32 + 1.5) * line;
        let (pen, length) = draw::overlay_swatch(f, o, place);
        draw::swatch(painter, pos2(left, y), length, &pen);
        let channel = f.traces[t].channel;
        let reading = moment.and_then(|m| probe::said_at(f, channel, m.tick));
        let reading: Vec<String> = reading.iter().map(|ends| on_a_line(ends)).collect();
        let cell = Cell {
            rect: rect.with_min_x(left + length + draw::SWATCH_GAP - NAME_AT),
            y,
            inset: 0.0,
            folds: false,
            right,
            name: f.name(channel),
            ink: p.ink_2,
            quiet: "",
            reading: &reading,
        };
        cell.paint(painter, p);
    }
}

/// What the corner says: when the readings under it are for, a cross before it where a condition
/// marks what they are of. How long that lasts goes before any of the time does: a time that lost
/// its first digits would read as another. Where it starts.
pub(crate) fn corner(painter: &Painter, p: &Palette, rect: Rect, moment: &Moment) -> f32 {
    let ink = Color32::PLACEHOLDER;
    let lay = |text: &str, font: &FontId, room: f32| {
        let mut job = LayoutJob::simple_singleline(text.to_owned(), font.clone(), ink);
        job.wrap = TextWrapping::truncate_at_width(room);
        painter.layout_job(job)
    };
    let right = reads_to(rect.x_range());
    let mark = if moment.marked { MARK } else { 0.0 };
    let room = (right - rect.left() - mark - BETWEEN).max(0.0);
    let mut words = vec![(lay(&moment.time, &p.figures, room), p.ink)];
    if let Some(long) = &moment.long {
        words.push((lay("for", &p.labels, room), p.ink_2));
        words.push((lay(long, &p.figures, room), p.ink));
        let wide = |words: &[(Arc<Galley>, Color32)]| -> f32 {
            words.iter().map(|(g, _)| g.size().x + BETWEEN).sum()
        };
        if wide(&words) - BETWEEN > room {
            words.truncate(1);
        }
    }
    let mut at = pos2(right, rect.center().y);
    for (galley, ink) in words.into_iter().rev() {
        let to = Align2::RIGHT_CENTER.anchor_size(at, galley.size());
        at.x = to.left() - BETWEEN;
        painter.galley(to.min, galley, ink);
    }
    if moment.marked {
        let (at, d) = (at - vec2(8.0, 0.0), 4.0);
        let stroke = Stroke::new(1.5, p.attention_ink);
        painter.line_segment([at + vec2(-d, -d), at + vec2(d, d)], stroke);
        painter.line_segment([at + vec2(-d, d), at + vec2(d, -d)], stroke);
        return at.x - d;
    }
    at.x + BETWEEN
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A column too narrow for both says the whole time and not how long; one too narrow for the
    /// time cuts it at its end, and says so.
    #[test]
    fn the_corner_never_cuts_the_start_of_a_time() {
        let moment = Moment {
            tick: 0,
            span: None,
            time: "520.061700 ms".into(),
            long: Some("90.000 µs".into()),
            marked: true,
        };
        let said = |wide: f32| {
            let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(wide, 20.0));
            let ctx = egui::Context::default();
            let out = ctx.run_ui(egui::RawInput::default(), |ui| {
                corner(ui.painter(), &crate::tests::palette(), rect, &moment);
            });
            let mut words = Vec::new();
            for clipped in &out.shapes {
                if let egui::Shape::Text(t) = &clipped.shape {
                    let at = t.visual_bounding_rect();
                    assert!(at.left() >= rect.left() + MARK - 1.0, "{wide}: {at:?}");
                    let cut = if t.galley.elided { "…" } else { "" };
                    words.push((t.pos.x, t.galley.text().to_owned() + cut));
                }
            }
            out.drop_without_applying_deltas();
            words.sort_by(|a, b| a.0.total_cmp(&b.0));
            words.into_iter().map(|(_, w)| w).collect::<Vec<_>>()
        };
        assert_eq!(said(300.0), ["520.061700 ms", "for", "90.000 µs"]);
        assert_eq!(said(180.0), ["520.061700 ms"]);
        assert_eq!(said(80.0), ["520.061700 ms…"]);
    }
}
