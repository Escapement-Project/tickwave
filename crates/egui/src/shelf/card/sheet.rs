//! What a card is laid out with, an item's or a note's: its two parts, side by side or in one
//! column, and what both cards have in them.

use std::ops::Range;
use std::sync::Arc;

use egui::accesskit::Live;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Align, Button, Color32, CornerRadius, FontId, Galley, Key, Label, Layout, Painter, Pos2, Rect,
    Response, RichText, Role as Is, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder,
    WidgetInfo, pos2, vec2,
};
use escapement_tickwave_decode::grouped;
use escapement_tickwave_view::format::annotations::Role;
use escapement_tickwave_words::{either_side, tr, tr_parts};

use super::{Beam, Focus, How, View, moment};
use crate::decode::about::Moment;
use crate::draw::{Pen, role_pen_of};
use crate::graph::Shown;
use crate::keyboard::keyboard_last;
use crate::keys::{self, KEYS};
use crate::palette::{Palette, in_line};
use crate::shelf::act::Act;
use crate::shelf::icons::{self, Mark};
use crate::shelf::{Did, EDGE, SHUTS, Scene, within};

/// How high the lines from the plot to the cells are, from the shelf's edge.
pub(super) const BEAM: f32 = 18.0;
/// The width from which its two parts stand side by side.
const BESIDE: f32 = 620.0;
/// How wide the part that says what it is gets: as wide as the names' column over it.
const COLUMN: Range<f32> = 200.0..300.0;
/// The room at its sides, and between what stands under one another.
pub(super) const LEFT: f32 = 14.0;
const RIGHT: f32 = 10.0;
pub(super) const UNDER: f32 = 6.0;
pub(super) const APART: f32 = 9.0;
/// The room of a place among its like, which four figures fit in: the same whatever it says, as a count
/// that comes in later would move the arrow after it.
const PLACE: f32 = 124.0;
/// How far it stays from the arrows beside it, where it is in two lines.
const CLEAR: f32 = 8.0;

/// What a card draws with.
pub(super) struct Inks<'s> {
    pub p: &'s Palette,
    pub roles: &'s [Role],
    /// A cell's value; its name, and what else is said in small beside figures; and what was read
    /// beside a trace.
    pub value: FontId,
    pub name: FontId,
    pub small: FontId,
    pub corners: CornerRadius,
    pub trace: Color32,
    pub per_point: f32,
}

impl Inks<'_> {
    /// The pen of the role called `name`.
    pub fn pen(&self, name: &str) -> Option<Pen> {
        role_pen_of(self.roles, name, self.p, (self.trace, self.per_point))
    }

    /// The pen of a wire that nobody paints.
    pub fn plain(&self) -> Pen {
        Pen::plain(self.trace, self.p.line_weight)
    }

    /// The ring of what the keyboard's focus is on.
    pub fn focused(&self, ui: &Ui, r: &Response) {
        if r.has_focus() && keyboard_last(ui.ctx()) {
            let ring = Stroke::new(2.0, self.p.ink);
            (ui.painter()).rect_stroke(r.rect.expand(1.0), 2.0, ring, StrokeKind::Outside);
        }
    }
}

/// Underlined words about `at`, as what a press goes on from.
pub(super) fn link(painter: &Painter, at: Pos2, words: &str, (font, ink): (&FontId, Color32)) {
    let mut job = LayoutJob::default();
    job.append(words, 0.0, underlined(font, ink));
    let galley = painter.layout_job(job);
    painter.galley(at - galley.size() / 2.0, galley, ink);
}

pub(super) fn underlined(font: &FontId, ink: Color32) -> TextFormat {
    TextFormat {
        underline: Stroke::new(1.0, ink),
        ..TextFormat::simple(font.clone(), ink)
    }
}

/// `words` in `room` in two lines, the first `short` as something stands beside it, and left empty
/// where a word would have to break for that: each with where it starts.
fn around(
    ui: &Ui,
    words: &str,
    font: &FontId,
    (room, short): (Rect, f32),
    ink: Color32,
) -> Vec<(Pos2, Arc<Galley>)> {
    let lay = |words: &str, wide: f32, max_rows| {
        let mut job = LayoutJob::simple(words.to_owned(), font.clone(), ink, 0.0);
        job.wrap = TextWrapping {
            max_width: wide,
            max_rows,
            ..TextWrapping::default()
        };
        ui.painter().layout_job(job)
    };
    if short >= room.width() {
        return vec![(room.min, lay(words, room.width(), 2))];
    }
    // Each word takes the space after it along, the last one too, and that may hang over.
    let spaced = format!("{words} ");
    let space = lay(" ", f32::INFINITY, 1).size().x;
    let rows = lay(&spaced, short + space, usize::MAX);
    let first = (rows.rows.first()).map_or(0, |row| row.char_count_including_newline().0);
    let split = (words.char_indices().nth(first)).map_or(words.len(), |(at, _)| at);
    let (first, rest) = match spaced[..split].ends_with(' ') || split == words.len() {
        true => words.split_at(split),
        false => ("", words),
    };
    let first = lay(first.trim_end(), short, 1);
    let under = pos2(room.left(), room.top() + first.size().y);
    vec![(room.min, first), (under, lay(rest, room.width(), 1))]
}

/// Where the right part of a card in `at` starts: under the plot `shown` draws, where the left one
/// has room beside it.
fn column(shown: &Shown, at: Rect) -> f32 {
    let names = shown.plot.start - at.left();
    (at.left() + names.clamp(COLUMN.start, COLUMN.end)).round()
}

/// The two parts of a card, each drawn from the cursor of its `Ui` down.
pub(super) trait Parts {
    /// What it is, when, and what can be done with it, across `room`.
    fn who(&mut self, ui: &mut Ui, room: Rect, did: &mut Did);

    /// What it holds, across `room`, of which what lies above `foot` is in sight. How tall all of
    /// it is, and what joins it to the plot.
    fn what(
        &mut self,
        ui: &mut Ui,
        room: (Rect, f32),
        view: &mut View,
        did: &mut Did,
    ) -> (f32, Option<Beam>);

    /// Whether more of it may come, across `room`: under all else, which so keeps its place as
    /// this comes and goes, and in no more than the room left.
    fn still(&self, _ui: &mut Ui, _room: Rect) {}
}

/// A card as a frame lays it out.
pub(super) struct Sheet<'s> {
    pub scene: &'s Scene<'s>,
    pub shown: &'s Shown,
    pub how: How,
    pub inks: Inks<'s>,
    /// The room its heading leaves at its right.
    clear: f32,
}

impl<'s> Sheet<'s> {
    /// For a card `wide` across.
    pub fn new(ui: &Ui, scene: &'s Scene<'s>, shown: &'s Shown, (how, wide): (How, f32)) -> Self {
        let p = scene.p;
        Self {
            scene,
            shown,
            how,
            inks: Inks {
                p,
                roles: &scene.roles,
                value: FontId::new(p.figures.size * 1.15, p.figures.family.clone()),
                name: p.small(),
                small: p.figures.clone(),
                corners: ui.visuals().widgets.inactive.corner_radius,
                trace: p.trace_colour(scene.facts.stored.as_ref()),
                per_point: ui.ctx().pixels_per_point(),
            },
            clear: if how.shuts && wide < BESIDE {
                SHUTS
            } else {
                0.0
            },
        }
    }

    /// Draws `parts` in `at`, a card whose heading is `heading`. How tall what it holds is, and
    /// what joins it to the plot.
    pub fn show(
        &self,
        ui: &mut Ui,
        (at, heading): (Rect, &str),
        parts: &mut dyn Parts,
        view: &mut View,
        did: &mut Did,
    ) -> (f32, Option<Beam>) {
        let (salt, role) = match self.how.kept {
            true => ("kept", tr!("Kept beside")),
            false => ("item", tr!("Selected")),
        };
        let ui = &mut within(ui, at, salt);
        let node = ui.unique_id();
        ui.ctx().accesskit_node_builder(node, |n| {
            n.set_role(Is::Group);
            n.set_label(role);
        });
        if self.how.kept {
            let ground = self.inks.p.hair.gamma_multiply(0.15);
            ui.painter().rect_filled(at, 0.0, ground);
        } else {
            tell(ui, heading, view);
        }
        if at.width() >= BESIDE {
            let clear = if self.how.shuts { SHUTS } else { 0.0 };
            let (needs, beam) = self.beside(ui, (at, clear), parts, view, did);
            return (needs, beam.filter(|_| !self.how.kept));
        }
        let scroll = ScrollArea::vertical().auto_shrink(false).id_salt("card");
        let out = scroll.show(ui, |ui| {
            let from = ui.cursor().min;
            let room = Rect::from_min_size(from, vec2(at.width(), f32::INFINITY));
            ui.add_space(BEAM - EDGE + 2.0);
            // Clear of what shuts it.
            parts.who(ui, room.shrink2(vec2(LEFT, 0.0)), did);
            ui.add_space(APART);
            let room = room.with_min_x(from.x + LEFT).with_max_x(at.right() - LEFT);
            let (needs, _) = parts.what(ui, (room, from.y + at.height()), view, did);
            parts.still(ui, room);
            needs
        });
        (out.inner + 8.0, None)
    }

    /// `parts` side by side in `at`, the right one joined to the plot.
    fn beside(
        &self,
        ui: &mut Ui,
        (at, clear): (Rect, f32),
        parts: &mut dyn Parts,
        view: &mut View,
        did: &mut Did,
    ) -> (f32, Option<Beam>) {
        let x = column(self.shown, at);
        let part = |ui: &mut Ui, at: Rect, salt, add: &mut dyn FnMut(&mut Ui) -> f32| {
            let scroll = ScrollArea::vertical().auto_shrink(false).id_salt(salt);
            let out = scroll.show(&mut within(ui, at, salt), add);
            (out.inner, out.state.clamped_offset().y)
        };
        let who = at.with_max_x(x);
        let (left, _) = part(ui, who, "who", &mut |ui| {
            let from = ui.cursor().min;
            ui.add_space(BEAM - EDGE + 2.0);
            let room = Rect::from_min_max(from + vec2(LEFT, 0.0), pos2(x - RIGHT, f32::INFINITY));
            parts.who(ui, room, did);
            let needs = ui.cursor().top() - from.y;
            parts.still(ui, room);
            needs
        });
        let what = at.with_min_x(x).with_min_y(at.top() + BEAM - EDGE);
        let mut beam = None;
        let (right, down) = part(ui, what, "what", &mut |ui| {
            let from = ui.cursor().min;
            let room = Rect::from_min_max(from, pos2(at.right() - clear - 8.0, f32::INFINITY));
            let (needs, to) = parts.what(ui, (room, from.y + what.height()), view, did);
            beam = to;
            needs
        });
        if let Some(beam) = beam.as_mut().filter(|_| down > 0.5) {
            beam.cells = None;
        }
        (left.max(right + BEAM - EDGE) + 8.0, beam)
    }

    /// Adds a line of the left part, across `room` from the cursor of `ui` down.
    pub fn row(&self, ui: &mut Ui, room: Rect, add: &mut dyn FnMut(&mut Ui)) {
        let at = room.with_min_y(ui.cursor().top());
        let layout = Layout::top_down(Align::Min);
        ui.scope_builder(UiBuilder::new().max_rect(at).layout(layout), |ui| {
            ui.set_max_width(room.width());
            add(ui);
        });
        ui.add_space(UNDER);
    }

    /// Adds a block of the right part, the same way.
    pub fn part(&self, ui: &mut Ui, room: Rect, add: &mut dyn FnMut(&mut Ui)) {
        let at = UiBuilder::new().max_rect(room.with_min_y(ui.cursor().top()));
        ui.scope_builder(at, |ui| {
            ui.set_max_width(room.width());
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.spacing_mut().interact_size.y = 0.0;
            add(ui);
        });
        ui.add_space(APART);
    }

    /// What else happened while it lasted, across `room` as far down as `foot` shows, a press on
    /// what is its own doing what `zoom` says. How tall that is with all its rows.
    pub fn moment(
        &self,
        ui: &mut Ui,
        (room, foot): (Rect, f32),
        (m, zoom): (Option<&Moment>, &dyn Fn() -> Act),
        view: &mut View,
        did: &mut Did,
    ) -> f32 {
        let Some(m) = m else {
            view.moment.let_go();
            return 0.0;
        };
        let at = pos2(room.left(), ui.cursor().top());
        let drawing = moment::Drawing {
            inks: &self.inks,
            scene: self.scene,
            shown: self.shown,
            m,
            zoom,
        };
        let space = (at, room.width(), foot - at.y - 8.0);
        let (tall, whole) = drawing.show(ui, space, &mut view.moment, did);
        ui.advance_cursor_after_rect(Rect::from_min_size(at, vec2(room.width(), tall)));
        whole
    }

    pub fn text(&self, words: impl Into<String>, font: &FontId, ink: Color32) -> RichText {
        RichText::new(words).font(font.clone()).color(ink)
    }

    /// The way back to the list whose place it has, and the room of a heading in `font`, two lines
    /// however long it is, its mark before them. Its response, and where the words go.
    pub fn heading(
        &self,
        ui: &mut Ui,
        (mark, ink): (Mark, Color32),
        font: &FontId,
        did: &mut Did,
    ) -> (Response, Rect) {
        if self.how.back {
            let back = icons::button(ui, self.inks.p, Mark::Before, tr!("Back to the list"));
            if back.clicked() {
                did.acts.push(Act::Back);
            }
            ui.add_space(UNDER);
        }
        let line = ui.fonts_mut(|f| f.row_height(font)).ceil();
        let size = vec2(ui.available_width() - self.clear, 2.0 * line);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let id = ui.unique_id().with("the heading");
        let r = ui.interact(rect, id, Sense::click());
        if self.how.focus == Some(Focus::Heading) {
            r.request_focus();
        }
        let at = rect.left_top() + vec2(icons::ROOM / 2.0, line / 2.0);
        icons::draw(ui.painter(), mark, at, ink);
        (r, rect.with_min_x(rect.left() + icons::ROOM + 7.0))
    }

    /// The `words` of the heading `r`, in the `room` that `heading` gave, its first line `short` as
    /// something stands beside it. Where its menu goes, where the reader asks for that.
    pub fn headed(
        &self,
        ui: &Ui,
        (r, words): (&Response, &str),
        room: (Rect, f32),
        font: &FontId,
    ) -> Option<Pos2> {
        let ink = self.inks.p.ink;
        for (at, galley) in around(ui, words, font, room, ink) {
            ui.painter().galley(at, galley, ink);
        }
        r.widget_info(|| WidgetInfo::labeled(Is::Heading, true, words));
        self.inks.focused(ui, r);
        if r.has_focus() && !KEYS.taken(ui.ctx(), keys::HEADING).is_empty() {
            return Some(r.rect.left_bottom());
        }
        r.secondary_clicked().then(|| r.interact_pointer_pos())?
    }

    /// When it starts, a press on which goes to it as `tip` says, and how long it is. Whether it
    /// was pressed.
    pub fn when(&self, ui: &mut Ui, (start, long): (&str, &str), tip: &str) -> bool {
        let p = self.inks.p;
        let line = ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let room = ui.available_width();
            let (start, _) = self.pressed_words(ui, (start, &p.figures), room);
            ui.add(Label::new(self.text(long, &p.figures, p.ink_2)).extend());
            start.on_hover_text(tip).clicked()
        });
        line.inner
    }

    /// Puts the host's cursors on the ends of `at`, or away where they are there.
    pub fn measure(&self, ui: &mut Ui, at: &Range<i64>, did: &mut Did) {
        if !self.how.measures || at.is_empty() {
            return;
        }
        let on = self.shown.marks == [Some(at.start), Some(at.end)];
        let button = Button::selectable(on, tr!("Measure")).frame_when_inactive(true);
        if (ui.add(button))
            .on_hover_text(tr!("Put A and B on its ends"))
            .clicked()
        {
            did.acts.push(Act::Measure(at.clone()));
        }
    }

    /// Underlined words in `font` that a press goes on from, and whether they are cut.
    pub fn pressed_words(
        &self,
        ui: &mut Ui,
        (words, font): (&str, &FontId),
        room: f32,
    ) -> (Response, bool) {
        let mut job = LayoutJob::default();
        job.append(words, 0.0, underlined(font, self.inks.p.ink));
        self.pressed_job(ui, (job, room), words)
    }

    /// `job`, called `name`, as what a press goes on from: cut where it is wider than `room`, and
    /// whether it is.
    pub fn pressed_job(
        &self,
        ui: &mut Ui,
        (mut job, room): (LayoutJob, f32),
        name: &str,
    ) -> (Response, bool) {
        job.wrap = TextWrapping::truncate_at_width(room);
        let galley = ui.painter().layout_job(job);
        let short = galley.elided;
        let (rect, r) = ui.allocate_exact_size(galley.size(), Sense::click());
        if r.hovered() {
            ui.painter()
                .rect_filled(rect.expand(1.0), 2.0, self.inks.p.wash);
        }
        ui.painter().galley(rect.min, galley, self.inks.p.ink);
        r.widget_info(|| WidgetInfo::labeled(Is::Button, true, name));
        self.inks.focused(ui, &r);
        (r, short)
    }

    /// The one before, its place, and the next, what each is `called`: the arrows stand still
    /// whatever the place says. They go through the open list where it has a place there, and else
    /// as `can` says.
    pub fn steps(&self, ui: &mut Ui, (place, can, called): (Option<(u64, u64)>, [bool; 2], &str)) {
        let (p, how) = (self.inks.p, &self.how);
        let can = match how.listed {
            Some((k, n)) => [k > 0, k + 1 < n],
            None if how.left => [true; 2],
            None => can,
        };
        // The place, and what follows it, which the arrows keep apart.
        let says = place.map(|(k, n)| {
            let parts = tr_parts!("{n} of {all}");
            let (before, after) = either_side(parts, "n", &[("all", &grouped(n))]);
            (before + &grouped(k), after)
        });
        let font = &p.figures;
        let wide = |t: &str| {
            let galley = (ui.painter()).layout_no_wrap(t.to_owned(), font.clone(), p.ink);
            galley.size().x.ceil()
        };
        let most = place.map_or(0.0, |(_, n)| {
            let n = grouped(n);
            wide(&tr!("{n} of {all}", n, all = n)) + 12.0
        });
        let names = [
            tr!("Previous {kind}", kind = called),
            tr!("Next {kind}", kind = called),
        ];
        let tall = crate::modal::button_height(ui);
        let button = |ui: &mut Ui, k: usize| {
            let (mark, key) = [(Mark::Before, "P"), (Mark::After, "N")][k];
            icons::keyed(
                ui,
                p,
                (mark, key, k == 0),
                (how.steps[k], &names[k], can[k]),
            );
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            button(ui, 0);
            let room = PLACE.min(ui.available_width() - icons::KEYED);
            let (at, r) = ui.allocate_exact_size(vec2(room, tall), Sense::hover());
            if let Some((k, n)) = says {
                self.place(ui, at, (&k, &n), most > room);
                r.widget_info(|| WidgetInfo::labeled(Is::Label, true, format!("{k}{n}")));
            }
            button(ui, 1);
        });
    }

    /// Which it is and of how many, in `at` between the arrows: in two lines where the longest it
    /// can come to is `wide`, as small as keeps the second off the arrows.
    fn place(&self, ui: &Ui, at: Rect, (k, n): (&str, &str), wide: bool) {
        let (p, painter) = (self.inks.p, ui.painter());
        let line = |parts: &[(&str, &FontId, Color32)]| {
            let mut job = LayoutJob::default();
            for (text, font, ink) in parts {
                job.append(text, 0.0, TextFormat::simple((*font).clone(), *ink));
            }
            painter.layout_job(job)
        };
        let lines = if wide {
            let (n, small) = (n.trim_start(), &self.inks.small);
            let whole = line(&[(n, small, p.ink_2)]).size().x;
            let fits = ((at.width() - 2.0 * CLEAR) / whole).min(1.0);
            let small = &FontId::new(small.size * fits, small.family.clone());
            vec![line(&[(k, small, p.ink)]), line(&[(n, small, p.ink_2)])]
        } else {
            vec![line(&[(k, &p.figures, p.ink), (n, &p.figures, p.ink_2)])]
        };
        let tall: f32 = lines.iter().map(|l| l.size().y).sum();
        let mut top = at.center().y - tall / 2.0;
        for galley in lines {
            let size = galley.size();
            let left = at.center().x - size.x / 2.0;
            painter.galley(pos2(left, top), galley, p.ink);
            top += size.y;
        }
    }

    /// Each of `figures`' name and its value, which stay together.
    pub fn figures(&self, ui: &mut Ui, figures: &[(String, String)]) {
        let p = self.inks.p;
        let full = ui.available_width();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            for (name, value) in figures {
                let mut job = LayoutJob::default();
                job.append(name, 0.0, in_line(&p.labels, p.ink_2));
                job.append(value, 6.0, in_line(&p.figures, p.ink));
                let wide = ui.painter().layout_job(job.clone()).size().x;
                let label = Label::new(job);
                if wide <= full {
                    ui.add(label.extend());
                } else {
                    ui.end_row();
                    ui.add(label.wrap());
                    ui.end_row();
                }
            }
        });
    }
}

/// Tells a reader that doesn't see it what is selected, once it stands: not at each step of a key
/// or a button held down.
fn tell(ui: &Ui, heading: &str, view: &mut View) {
    let held = ui.input(|i| {
        i.key_down(Key::N) || i.key_down(Key::P) || i.key_down(Key::Enter) || i.pointer.any_down()
    });
    if !held {
        view.told = heading.to_owned();
    }
    let id = ui.unique_id().with("told");
    let r = ui.interact(
        Rect::from_min_size(ui.max_rect().min, vec2(1.0, 1.0)),
        id,
        Sense::hover(),
    );
    r.widget_info(|| WidgetInfo::labeled(Is::Status, true, &view.told));
    ui.ctx()
        .accesskit_node_builder(id, |n| n.set_live(Live::Polite));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Beside something, the first line has the whole words that there is room for, and none where
    /// one would break.
    #[test]
    fn a_heading_beside_something_breaks_between_words() {
        egui_kittest::Harness::new_ui(|ui| {
            let font = FontId::monospace(14.0);
            let wide = |words: &str| {
                let galley =
                    (ui.painter()).layout_no_wrap(words.into(), font.clone(), Color32::RED);
                galley.size().x
            };
            let words = "Write 0x48, 0 bytes";
            let room = Rect::from_min_size(Pos2::ZERO, vec2(wide(words) + 1.0, 40.0));
            for (short, first, rest) in [
                ("Write 0x48, 0", "Write 0x48, 0", "bytes"),
                ("Write 0x4", "Write", "0x48, 0 bytes"),
                ("Write", "Write", "0x48, 0 bytes"),
                ("Wri", "", words),
            ] {
                let beside = (room, wide(short) + 1.0);
                let rows = around(ui, words, &font, beside, Color32::RED);
                let said: Vec<_> = rows.iter().map(|(_, g)| g.text()).collect();
                assert_eq!(said, [first, rest], "room for {short:?}");
                assert!(rows.iter().all(|(_, g)| !g.elided));
                assert!(rows[0].1.size().x <= beside.1 && rows[1].0.y > rows[0].0.y);
            }
        })
        .run();
    }
}
