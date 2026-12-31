//! What the names' column of a graph says beside its rows (`Graph::names_column`): a name, cut before
//! what the row reads is, and the corner over the names that says when the readings are for.

use std::sync::Arc;

use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align2, AsIdSalt, Color32, FontId, Galley, Id, Painter, Pos2, Rangef, Rect, Response, Role,
    Sense, Stroke, StrokeKind, TextStyle, Ui, WidgetInfo, pos2, vec2,
};

use crate::column::{Moment, Placed};
use crate::draw::{self, Frame};
use crate::palette::Palette;
use crate::probe;
use crate::rows::Row;

mod overlaid;
pub(crate) use overlaid::need as names_need;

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

/// Whether `name` is a wire's path through a simulator's scopes, as `top.i2c.scl`: many of a recording
/// then begin alike, and its end says which it is.
pub(crate) fn is_path(name: &str) -> bool {
    let begins = name.starts_with(|c: char| c.is_alphabetic() || matches!(c, '_' | '\\' | '$'));
    let last = name.rsplit(['.', '/']).next().map_or(0, str::len);
    begins && (1..name.len()).contains(&last) && !name.contains(char::is_whitespace)
}

/// How many bytes of each of `names` a list to choose from leaves out: the scopes that all of them share,
/// where they are paths.
#[cfg(any(feature = "decode", test))]
pub(crate) fn scopes<'n>(names: impl Iterator<Item = &'n str> + Clone) -> usize {
    let Some(first) = names.clone().next() else {
        return 0;
    };
    if !names.clone().all(is_path) {
        return 0;
    }
    let mut shared = first;
    loop {
        // As far as, and with, the last separator before the one before.
        let Some(end) = shared[..shared.len().saturating_sub(1)].rfind(['.', '/']) else {
            return 0;
        };
        shared = &first[..=end];
        if names.clone().all(|name| name.starts_with(shared)) {
            return shared.len();
        }
    }
}

/// A channel's `name` in `font`, cut to `width` with an ellipsis where it is wider, and whether it was
/// cut. A path through a simulator's scopes, as `top.i2c.scl`, keeps its end.
pub fn cut_name(
    painter: &Painter,
    name: &str,
    font: &FontId,
    ink: Color32,
    width: f32,
) -> (Arc<Galley>, bool) {
    let whole = painter.layout_no_wrap(name.to_owned(), font.clone(), ink);
    if whole.size().x <= width {
        return (whole, false);
    }
    if !is_path(name) {
        return cut(painter, name, font, ink, width);
    }
    let from: Vec<usize> = name.char_indices().map(|(at, _)| at).collect();
    let end =
        |k: usize| painter.layout_no_wrap(format!("…{}", &name[from[k]..]), font.clone(), ink);
    // The first of the ends that fits, or the last letter.
    let fits: Vec<usize> = (1..from.len()).collect();
    let k = fits.partition_point(|&k| end(k).size().x > width) + 1;
    (end(k.min(from.len() - 1)), true)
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
        let (name, was_cut) = cut_name(painter, self.name, &p.labels, self.ink, right - left);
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
    /// What it says, then the same in ever less room: the first is drawn that has room beside the
    /// fields (`Taking::fields`), and never a part of one.
    pub words: Vec<String>,
    /// More of it, where the pointer rests on the words.
    pub more: String,
    /// In ink and in the figures' font: what the reader has made of the channel, not what it holds.
    pub made: bool,
}

/// What a row whose fields are the host's says and reads: `reading` a line each, else `says`. `y`
/// is the middle of its fields, `fields` where these end, `right` where its words do, and `analog`
/// whether they lie over and under those.
struct Given<'g> {
    rect: Rect,
    y: f32,
    fields: f32,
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

    /// Where what it reads can start: right of the fields, but that an analog row's lies under them.
    fn left(&self) -> f32 {
        match self.analog {
            true => self.rect.left() + ROOM_AT,
            false => self.fields + BETWEEN,
        }
    }

    fn paint(&self, ui: &Ui, p: &Palette, line: f32) {
        let painter = ui.painter();
        let past = if self.analog { self.under(line) } else { 0.0 };
        if !self.reading.is_empty() {
            let words = match self.analog {
                true => on_a_line(self.reading),
                false => self.reading.concat(),
            };
            let room = self.right - self.left();
            let (words, _) = cut(painter, &words, &p.figures, p.ink, room);
            let at = pos2(
                self.right - words.size().x,
                self.y + past - words.size().y / 2.0,
            );
            painter.galley(at, words, p.ink);
            return;
        }
        let Some(says) = self.says else { return };
        let (family, ink) = match says.made {
            true => (p.figures.family.clone(), p.ink),
            false => (TextStyle::Body.resolve(ui.style()).family, p.ink_2),
        };
        let font = FontId::new(SAID, family);
        let from = match self.analog {
            true => self.rect.left() + ROOM_AT + 24.0,
            false => self.left(),
        };
        let fits = |words: &String| {
            let words = painter.layout_no_wrap(words.clone(), font.clone(), ink);
            (words.size().x <= self.right - from).then_some(words)
        };
        let Some(words) = says.words.iter().find_map(fits) else {
            return;
        };
        let left = match self.analog {
            true => from,
            false => self.right - words.size().x,
        };
        let at = pos2(left, self.y - past - words.size().y / 2.0);
        let over = Rect::from_min_size(at, words.size());
        let whole = says.words.first().filter(|w| ***w != *words.text());
        painter.galley(at, words, ink);
        let more = Some(&says.more).filter(|m| !m.is_empty());
        let more: Vec<&str> = (whole.filter(|w| Some(*w) != more).into_iter())
            .chain(more)
            .map(String::as_str)
            .collect();
        if !more.is_empty() {
            let id = ("tickwave row says", says.channel);
            whole_name(ui, over, id, &more.join(", "));
        }
    }
}

/// What the names of a graph's own rows are drawn by: what a host with names of its own there says of
/// the channels, and how wide its fields are; where the names are buttons, the channel whose sheet
/// is open; whether what is there for the pointer is drawn (`Graph::grips`); and whether a channel
/// can be taken out of the row it shares (`Graph::shares`).
pub(crate) struct Names<'n> {
    pub says: Option<&'n [RowSays]>,
    pub fields: f32,
    pub buttons: Option<Option<usize>>,
    pub grips: bool,
    pub shares: bool,
}

/// What the names took of a frame's clicks.
#[derive(Default)]
pub(crate) struct Presses {
    /// The channel of the name pressed, the first of an overlaid row's, and the name's button.
    pub name: Option<(usize, Response)>,
    /// The channels of the row whose name was clicked with the secondary button.
    pub menu: Option<Vec<usize>>,
    /// The channel to stand its scale at the right of the row it shares, after the first of the
    /// row's overlay.
    pub right: Option<(usize, usize)>,
    /// The channel to take out of the row it shares.
    pub out: Option<usize>,
}

impl Names<'_> {
    /// Has the name of the row of `channels` at `at` be a button, where names are.
    fn press(
        &self,
        ui: &Ui,
        p: &Palette,
        (at, id): (Rect, (&str, usize)),
        (name, channels): (&str, &[usize]),
        presses: &mut Presses,
    ) {
        let (Some(open), Some(&first)) = (self.buttons, channels.first()) else {
            return;
        };
        let id = ui.make_persistent_id(id);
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
    let r = presses_at(ui, at, id);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    if lit {
        wash(ui, p, &r, false);
    }
    (ui.ctx()).accesskit_node_builder(id, |node| node.set_expanded(is_open));
    r.on_hover_text(says)
}

/// What takes the presses of a name at `at`.
fn presses_at(ui: &Ui, at: Rect, id: Id) -> Response {
    ui.interact(at.expand2(vec2(2.0, 1.0)), id, Sense::click())
}

/// What shows the pointer and the focus on a control in the column, hue-free, and that it is `on`.
fn wash(ui: &Ui, p: &Palette, response: &Response, on: bool) {
    if on || response.hovered() {
        ui.painter().rect_filled(response.rect, 4.0, p.wash);
    }
    ring(ui, p, response);
}

/// The ring round what has the focus.
pub(crate) fn ring(ui: &Ui, p: &Palette, response: &Response) {
    if response.has_focus() {
        let ring = Stroke::new(1.5, p.ink);
        (ui.painter()).rect_stroke(response.rect, 4.0, ring, StrokeKind::Outside);
    }
}

/// Of `rows` with something to press, each by its place and whether it is in sight, those out of it
/// that are laid out for Tab to go on to: the first, the last, and the ones beside those in sight.
pub(crate) fn beyond_sight(rows: impl Iterator<Item = (usize, bool)>) -> Vec<usize> {
    let rows: Vec<(usize, bool)> = rows.collect();
    let seen = |i: usize| rows.get(i).is_some_and(|&(_, seen)| seen);
    let last = rows.len().saturating_sub(1);
    let beyond = |&i: &usize| !seen(i) && (i == 0 || i == last || seen(i - 1) || seen(i + 1));
    (0..rows.len()).filter(beyond).map(|i| rows[i].0).collect()
}

/// The graph's own rows that `f` draws this time and `clip` shows, each with its place and its cell
/// across `gutter`, and those `beyond_sight`.
fn laid_out<'a>(
    f: &'a Frame,
    gutter: Rangef,
    clip: Rect,
) -> impl Iterator<Item = (usize, Row, Rect)> + 'a {
    let cell = move |r| Rect::from_x_y_ranges(gutter, f.layout.row(r).y_range());
    let own = |r: Row| f.draws(r) && !matches!(r, Row::Held(_) | Row::Under(_) | Row::Made(_));
    let rows = (f.layout.order.iter().enumerate())
        .map(move |(place, &r)| (place, r, cell(r)))
        .filter(move |&(_, r, _)| own(r));
    let beyond = beyond_sight(rows.clone().map(|(i, _, at)| (i, at.intersects(clip))));
    rows.filter(move |(i, _, at)| at.intersects(clip) || beyond.contains(i))
}

/// Where what stands beside the scale of the row whose first trace is `i` ends.
fn scale_left(f: &Frame, placed: &Placed, i: usize) -> f32 {
    let flags = f.flags.filter(|flags| flags.0 == i);
    flags.map_or(placed.marks, |flags| flags.1) - 4.0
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
    for (place, r, rect) in laid_out(f, gutter, ui.clip_rect()) {
        let read = (f.read.as_ref()).is_some_and(|read| read.row == r);
        let ink = if read { p.ink } else { p.ink_2 };
        let inset = placed.insets[place];
        let (channel, right) = match r {
            Row::Held(_) | Row::Under(_) | Row::Made(_) => continue,
            Row::Trace(i) => match l.overlaid_of(i) {
                Some(o) => {
                    overlaid::paint(ui, f, (o, rect, ink), moment, (placed, names), presses);
                    continue;
                }
                None => (f.traces[i].channel, scale_left(f, placed, i)),
            },
            Row::Lane(k) => (f.lanes[k], reads_to(gutter)),
        };
        let line = l.label_row;
        // The key under the name, as far as the row has room for both.
        let room = (rect.height() / line) as usize;
        let from = rect.left() + NAME_AT + inset;
        let key = l.keys.iter().find(|k| k.channel == channel);
        let key = key.map_or(&[][..], |k| &k.roles);
        let key = Key::of(painter, f, key, reads_to(gutter) - from, room.max(1) - 1);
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
                fields: rect.left() + ROOM_AT + inset + names.fields,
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
        let id = ("tickwave row name", channel);
        names.press(ui, p, (at, id), (cell.name, &[channel]), presses);
        key.paint(painter, p, pos2(from, y + line), line);
    }
}

/// Shows `name` whole where the pointer rests on what `at` shows of it.
pub(crate) fn whole_name(ui: &Ui, at: Rect, id: impl AsIdSalt, name: &str) {
    let id = ui.make_persistent_id(id);
    ui.interact(at, id, Sense::hover()).on_hover_text(name);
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

    /// The names that the page's test reads too; and one that has no room keeps as much of its end as fits.
    #[test]
    fn a_path_keeps_its_end() {
        let table = include_str!("../../../testdata/view/names.json");
        let table: serde_json::Value = serde_json::from_str(table).unwrap();
        for (names, want) in [("paths", true), ("names", false)] {
            for name in table[names].as_array().unwrap() {
                assert_eq!(is_path(name.as_str().unwrap()), want, "{name}");
            }
        }
        for list in table["lists"].as_array().unwrap() {
            let [all, listed] = [0, 1].map(|k| {
                let names = list[k].as_array().unwrap().iter();
                names.map(|n| n.as_str().unwrap()).collect::<Vec<_>>()
            });
            let from = scopes(all.iter().copied());
            let got: Vec<&str> = all.iter().map(|n| &n[from..]).collect();
            assert_eq!(got, listed);
        }
        let ctx = egui::Context::default();
        let font = FontId::monospace(12.0);
        let out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let painter = ui.painter();
            let wide = |s: &str| {
                let galley = painter.layout_no_wrap(s.to_owned(), font.clone(), Color32::BLACK);
                galley.size().x
            };
            let cut = |name: &str, room: f32| {
                let (galley, was) = cut_name(painter, name, &font, Color32::BLACK, room);
                (galley.text().to_owned(), was)
            };
            let path = "top.board.i2c.scl";
            let room = wide("….i2c.scl") + 0.5;
            assert_eq!(cut(path, room), ("….i2c.scl".to_owned(), true));
            assert_eq!(cut(path, wide(path)), (path.to_owned(), false));
            assert_eq!(cut(path, 0.0), ("…l".to_owned(), true));
            assert_eq!(cut("a.é", 0.0), ("…é".to_owned(), true));
            assert!(cut("SWD sessions", room).1);
        });
        out.drop_without_applying_deltas();
    }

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
