//! The card of the item selected, at the shelf's right. At its left stands what it is, when, its
//! place among its like with the way to the next, and what can be done with it; beside that what
//! it holds as cells (`cells`), joined to the stretch of the plot they were read from (`beam`),
//! its figures, the notes on it, what it links to, and what else happened while it lasted
//! (`moment`). With less room, or with another card beside it, all of that stands in one column.
//!
//! What it says is read of the decode in `decode::about`, and none of it is made up here.

mod beam;
mod cells;
mod moment;

use std::ops::Range;
use std::sync::Arc;

use egui::accesskit::Live;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Align, Button, Color32, CornerRadius, FontId, Galley, Id, Key, Label, Layout, Painter, Pos2,
    Rect, Response, RichText, Role as Is, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder,
    WidgetInfo, pos2, vec2,
};
use escapement_tickwave_decode::{Id as ItemId, grouped};
use escapement_tickwave_present as present;
use escapement_tickwave_present::selected::span_of;
use escapement_tickwave_view::format::annotations::Role;

pub(super) use beam::Beam;

use super::act::Act;
use super::icons::{self, Mark};
use super::rows::{Key as RowKey, Told};
use super::{Did, EDGE, SHUTS, Scene, within};
use crate::decode::{Expected, Fault, KeptItem};
use crate::draw::{Pen, role_pen_of};
use crate::graph::Shown;
use crate::keyboard::keyboard_last;
use crate::keys::{self, KEYS};
use crate::palette::Palette;

/// How high the lines from the plot to the cells are, from the shelf's edge.
const BEAM: f32 = 18.0;
/// The width from which its two parts stand side by side.
const BESIDE: f32 = 620.0;
/// How wide the part that says what it is gets: as wide as the names' column over it.
const COLUMN: Range<f32> = 200.0..300.0;
/// The room at its sides, and between what stands under one another.
const LEFT: f32 = 14.0;
/// The room between the heading and what stands beside it.
const CLEAR: f32 = 8.0;
const RIGHT: f32 = 10.0;
const UNDER: f32 = 6.0;
const APART: f32 = 9.0;
/// The room of a place among its like, which four figures fit in.
const PLACE: f32 = 88.0;
/// As many notes on an item are named, and then how many more there are.
const NOTES: usize = 3;

/// What the shelf says where a change of the decoders, or of the moves the recording is read with,
/// leaves no item where the one selected was.
const GONE: &str = "The change leaves no such item here.";
const NOT_HERE: &str = "The item selected is not decoded here.";

/// How a card was last drawn.
#[derive(Default)]
pub(super) struct View {
    /// The item it is of, as it was drawn last.
    pub of: Option<(usize, ItemId)>,
    cells: cells::View,
    pub moment: moment::View,
    /// The most room a place took, so that a step moves no arrow.
    place: f32,
    /// The heading last told to a reader that doesn't see it.
    told: String,
}

/// How a card stands in the shelf.
#[derive(Clone, Copy)]
pub(super) struct How {
    /// It is the one kept beside the next, which stands still.
    pub kept: bool,
    /// What shuts the shelf's right side stands in its corner.
    pub shuts: bool,
    /// It has the place of a list, which it says the way back to.
    pub back: bool,
    /// The item is the one kept, and whether one can be.
    pub pinned: bool,
    pub pins: bool,
    /// The host has cursors to put on its ends.
    pub measures: bool,
    /// Its place in the open list, and of how many; and whether that is what it says of it, rather
    /// than its place in its row.
    pub listed: Option<(usize, usize)>,
    pub counted: bool,
    /// It had a place there until the reader expected it.
    pub left: bool,
    /// The arrows to the one before and the next.
    pub steps: [Id; 2],
}

/// What a card draws with.
struct Inks<'s> {
    p: &'s Palette,
    roles: &'s [Role],
    /// A cell's value, its name, and the words beside a trace.
    value: FontId,
    name: FontId,
    small: FontId,
    corners: CornerRadius,
    trace: Color32,
    per_point: f32,
}

impl Inks<'_> {
    /// The pen of the role called `name`.
    fn pen(&self, name: &str) -> Option<Pen> {
        role_pen_of(self.roles, name, self.p, (self.trace, self.per_point))
    }

    /// The pen of a wire that nobody paints.
    fn plain(&self) -> Pen {
        Pen::plain(self.trace, self.p.line_weight)
    }

    /// The ring of what the keyboard's focus is on.
    fn focused(&self, ui: &Ui, r: &Response) {
        if r.has_focus() && keyboard_last(ui.ctx()) {
            let ring = Stroke::new(2.0, self.p.ink);
            (ui.painter()).rect_stroke(r.rect.expand(1.0), 2.0, ring, StrokeKind::Outside);
        }
    }
}

/// Underlined words about `at`, as what a press goes on from.
fn link(painter: &Painter, at: Pos2, words: &str, (font, ink): (&FontId, Color32)) {
    let mut job = LayoutJob::default();
    job.append(words, 0.0, underlined(font, ink));
    let galley = painter.layout_job(job);
    painter.galley(at - galley.size() / 2.0, galley, ink);
}

fn underlined(font: &FontId, ink: Color32) -> TextFormat {
    TextFormat {
        underline: Stroke::new(1.0, ink),
        ..TextFormat::simple(font.clone(), ink)
    }
}

/// What the card of a selected item that isn't there says; how tall that is.
pub(super) fn empty(ui: &mut Ui, at: Rect, scene: &Scene<'_>) -> f32 {
    let says = if scene.chosen.gone { GONE } else { NOT_HERE };
    let ui = &mut within(ui, at, "item");
    ui.add_space(BEAM - EDGE + 4.0);
    ui.horizontal(|ui| {
        ui.add_space(LEFT);
        ui.label(RichText::new(says).color(scene.p.ink_2));
    });
    60.0
}

/// The card of the item `kept`.
pub(super) struct Card<'s> {
    pub scene: &'s Scene<'s>,
    pub shown: &'s Shown,
    pub kept: &'s KeptItem,
    pub how: How,
}

impl Card<'_> {
    /// Draws it in `at`. How tall what it holds is, and what joins it to the plot.
    pub fn show(
        &self,
        ui: &mut Ui,
        at: Rect,
        view: &mut View,
        did: &mut Did,
    ) -> (f32, Option<Beam>) {
        let salt = if self.how.kept { "kept" } else { "item" };
        let ui = &mut within(ui, at, salt);
        let role = if self.how.kept {
            "Kept beside"
        } else {
            "Selected"
        };
        view.of = Some(self.kept.at);
        let node = ui.unique_id();
        ui.ctx().accesskit_node_builder(node, |n| {
            n.set_role(Is::Group);
            n.set_label(role);
        });
        let p = self.scene.p;
        let inks = Inks {
            p,
            roles: &self.scene.roles,
            value: FontId::new(p.figures.size * 1.15, p.figures.family.clone()),
            name: p.labels.clone(),
            small: p.figures.clone(),
            corners: ui.visuals().widgets.inactive.corner_radius,
            trace: p.trace_colour(self.scene.facts.stored.as_ref()),
            per_point: ui.ctx().pixels_per_point(),
        };
        if self.how.kept {
            ui.painter()
                .rect_filled(at, 0.0, p.hair.gamma_multiply(0.15));
        } else {
            self.tell(ui, view);
        }
        let beside = at.width() >= BESIDE;
        let clear = if self.how.shuts { SHUTS } else { 0.0 };
        let one = One {
            card: self,
            inks,
            clear,
        };
        if beside {
            let (needs, beam) = One { clear: 0.0, ..one }.beside(ui, (at, clear), view, did);
            return (needs, beam.filter(|_| !self.how.kept));
        }
        let scroll = ScrollArea::vertical().auto_shrink(false).id_salt("card");
        let out = scroll.show(ui, |ui| {
            let from = ui.cursor().min;
            let room = Rect::from_min_size(from, vec2(at.width(), f32::INFINITY));
            ui.add_space(BEAM - EDGE + 2.0);
            // Clear of what shuts it.
            one.who(ui, room.shrink2(vec2(LEFT, 0.0)), view, did);
            ui.add_space(APART);
            let room = room.with_min_x(from.x + LEFT).with_max_x(at.right() - LEFT);
            let (needs, _) = one.what(ui, (room, from.y + at.height()), view, did);
            one.still(ui, room);
            needs
        });
        (out.inner + 8.0, None)
    }

    /// Tells a reader that doesn't see it what is selected, once it stands: not at each step of a
    /// key or a button held down.
    fn tell(&self, ui: &Ui, view: &mut View) {
        let held = ui.input(|i| {
            i.key_down(Key::N)
                || i.key_down(Key::P)
                || i.key_down(Key::Enter)
                || i.pointer.any_down()
        });
        let mut heading = self.kept.sel.heading.clone();
        if self.kept.about.expects() {
            heading += ", expected";
        }
        if !held {
            view.told = heading;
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

/// A card as a frame draws it.
struct One<'s> {
    card: &'s Card<'s>,
    inks: Inks<'s>,
    /// The room its heading leaves at its right.
    clear: f32,
}

impl One<'_> {
    fn scene(&self) -> &Scene<'_> {
        self.card.scene
    }

    fn text(&self, words: impl Into<String>, font: &FontId, ink: Color32) -> RichText {
        RichText::new(words).font(font.clone()).color(ink)
    }

    /// Its two parts side by side, the right one joined to the plot.
    fn beside(
        &self,
        ui: &mut Ui,
        (at, clear): (Rect, f32),
        view: &mut View,
        did: &mut Did,
    ) -> (f32, Option<Beam>) {
        let column = self.card.shown.plot.start - at.left();
        let x = (at.left() + column.clamp(COLUMN.start, COLUMN.end)).round();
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
            self.who(ui, room, view, did);
            let needs = ui.cursor().top() - from.y;
            self.still(ui, room);
            needs
        });
        let what = at.with_min_x(x).with_min_y(at.top() + BEAM - EDGE);
        let mut beam = None;
        let (right, down) = part(ui, what, "what", &mut |ui| {
            let from = ui.cursor().min;
            let room = Rect::from_min_max(from, pos2(at.right() - clear - 8.0, f32::INFINITY));
            let (needs, to) = self.what(ui, (room, from.y + what.height()), view, did);
            beam = to;
            needs
        });
        if let Some(beam) = beam.as_mut().filter(|_| down > 0.5) {
            beam.cells = None;
        }
        (left.max(right + BEAM - EDGE) + 8.0, beam)
    }

    /// What it is, when, its steps, what can be done with it, and what it is part of, from the
    /// cursor of `ui` down, across `room`.
    fn who(&self, ui: &mut Ui, room: Rect, view: &mut View, did: &mut Did) {
        let row = |ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)| {
            let at = room.with_min_y(ui.cursor().top());
            let layout = Layout::top_down(Align::Min);
            let out = ui.scope_builder(UiBuilder::new().max_rect(at).layout(layout), |ui| {
                ui.set_max_width(room.width());
                add(ui);
            });
            ui.add_space(UNDER);
            out.response.rect
        };
        row(ui, &mut |ui| self.heading(ui, did));
        row(ui, &mut |ui| self.when(ui, did));
        if !self.card.how.kept {
            row(ui, &mut |ui| self.steps(ui, view));
        }
        row(ui, &mut |ui| self.acts(ui, did));
        if self.card.kept.about.parent.is_some() {
            row(ui, &mut |ui| self.parent(ui, did));
        }
    }

    /// Its mark and its heading, in the room of two lines however long it is, and whole under the
    /// pointer. Its menu is its box's on the plot.
    fn heading(&self, ui: &mut Ui, did: &mut Did) {
        let (p, scene, kept) = (self.inks.p, self.scene(), self.card.kept);
        let an = &scene.analyses[kept.at.0];
        if self.card.how.back {
            let back = icons::button(ui, p, Mark::Before, "Back to the list");
            if back.clicked() {
                did.acts.push(Act::Back);
            }
            ui.add_space(UNDER);
        }
        let font = FontId::new(p.figures.size * 1.25, p.figures.family.clone());
        let line = ui.fonts_mut(|f| f.row_height(&font)).ceil();
        let size = vec2(ui.available_width() - self.clear, 2.0 * line);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let id = ui.unique_id().with("the heading");
        let r = ui.interact(rect, id, Sense::click());
        let (mark, ink) = match kept.about.wrong() {
            true => (Mark::Error, p.fault_ink),
            false => (scene.marks[kept.at.0], p.ink_2),
        };
        let at = rect.left_top() + vec2(icons::ROOM / 2.0, line / 2.0);
        icons::draw(ui.painter(), mark, at, ink);
        let words = rect.with_min_x(rect.left() + icons::ROOM + 7.0);
        let expects = kept
            .about
            .expects()
            .then(|| self.expected(ui, (words, &font), id, did));
        let short = expects.map_or(words.width(), |pill| pill.left() - CLEAR - words.left());
        for (at, galley) in around(ui, &kept.sel.heading, &font, (words, short), p.ink) {
            ui.painter().galley(at, galley, p.ink);
        }
        r.widget_info(|| WidgetInfo::labeled(Is::Heading, true, &kept.sel.heading));
        self.inks.focused(ui, &r);
        if r.hovered() {
            did.lit = Some(span_of(&kept.item));
        }
        let key = r.has_focus() && !KEYS.taken(ui.ctx(), keys::HEADING).is_empty();
        let menu = match key {
            true => Some(rect.left_bottom()),
            false => (r.secondary_clicked().then(|| r.interact_pointer_pos())).flatten(),
        };
        if let Some(at) = menu {
            let i = &kept.item;
            let told = Told {
                says: kept.sel.heading.clone(),
                start: i.start,
                end: i.recorded_end(),
                faults: kept.about.faults.clone(),
            };
            let key = RowKey::Item(kept.at.0, kept.at.1);
            did.acts.push(Act::Menu(at, key, Some(told)));
        }
        let whole = format!("{}\n{}\n{}", kept.sel.heading, an.name, kept.sel.citation);
        r.on_hover_text(whole);
    }

    /// At the right of `words`, the heading's room, what says that the reader expects what went
    /// wrong, and takes it back where it's pressed: without its mark where only so the heading's
    /// first word has room beside it. The focus it had is `heading`'s then. Where it lies.
    fn expected(
        &self,
        ui: &mut Ui,
        (words, font): (Rect, &FontId),
        heading: Id,
        did: &mut Did,
    ) -> Rect {
        let (p, kept) = (self.inks.p, self.card.kept);
        let ground = ui.visuals().panel_fill;
        let galley = (ui.painter()).layout_no_wrap("expected".to_owned(), p.labels.clone(), ground);
        let first = kept.sel.heading.split(' ').next().unwrap_or_default();
        let first = (ui.painter()).layout_no_wrap(first.to_owned(), font.clone(), p.ink);
        let room = words.width() - first.size().x - CLEAR - galley.size().x - 8.0;
        let marked = room >= 5.0 + 13.0 + 4.0;
        let before = if marked { 5.0 + 13.0 + 4.0 } else { 8.0 };
        let size = vec2(before + galley.size().x + 8.0, 22.0);
        let at = Rect::from_min_size(words.right_top() - vec2(size.x, 1.0), size);
        let r = ui.interact(at, heading.with("expected"), Sense::click());
        let painter = ui.painter();
        painter.rect_filled(at, 11.0, p.ink);
        if marked {
            let mark = pos2(at.left() + 5.0 + 13.0 / 2.0, at.center().y);
            icons::sized(painter, (Mark::Expected, 13.0), mark, ground);
        }
        let left = pos2(at.left() + before, at.center().y - galley.size().y / 2.0);
        painter.galley(left, galley, ground);
        r.widget_info(|| WidgetInfo::selected(Is::Button, true, true, "expected"));
        self.inks.focused(ui, &r);
        let of = (self.scene().r).and_then(|r| {
            let of = Fault::common(r, kept.at.0, &kept.about.faults)?;
            Some((Expected::named(r, &of)?.says().to_owned(), of))
        });
        if let Some((says, of)) = of {
            if r.clicked() {
                did.acts.push(Act::Expect(of, false));
                if r.has_focus() {
                    ui.memory_mut(|m| m.request_focus(heading));
                }
            }
            r.on_hover_text(format!(
                "You expect these: {says}. Press to count them as errors again."
            ));
        }
        at
    }

    /// Zooms to the item, or goes to one that was kept.
    fn zoom(&self) -> Act {
        let kept = self.card.kept;
        match self.card.how.kept {
            true => Act::Go(RowKey::Item(kept.at.0, kept.at.1), kept.about.at.clone()),
            false => Act::Frame,
        }
    }

    /// When it starts, a press on which zooms to it, and how long it is.
    fn when(&self, ui: &mut Ui, did: &mut Did) {
        let (p, kept) = (self.inks.p, self.card.kept);
        // `present::when` writes both, a no-break space inside each figure.
        let when = &kept.sel.when;
        let (start, long) = when.split_once(" for ").unwrap_or((when, ""));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let room = ui.available_width();
            let (start, _) = self.pressed_words(ui, start, room);
            let tip = if self.card.how.kept {
                "Go to it"
            } else {
                "Zoom to it"
            };
            if start.on_hover_text(tip).clicked() {
                did.acts.push(self.zoom());
            }
            ui.add(Label::new(self.text(long, &p.figures, p.ink_2)).extend());
        });
    }

    /// Underlined words that a press goes on from, and whether they are cut.
    fn pressed_words(&self, ui: &mut Ui, words: &str, room: f32) -> (Response, bool) {
        let p = self.inks.p;
        let mut job = LayoutJob::default();
        job.append(words, 0.0, underlined(&p.figures, p.ink));
        self.pressed_job(ui, (job, room), words)
    }

    /// `job`, called `name`, as what a press goes on from: cut where it is wider than `room`, and
    /// whether it is.
    fn pressed_job(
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

    /// The one before, its place, and the next: the arrows stand still whatever the place says.
    fn steps(&self, ui: &mut Ui, view: &mut View) {
        let (p, scene, how) = (self.inks.p, self.scene(), &self.card.how);
        let kept = self.card.kept;
        let listed = how.listed.filter(|_| how.counted);
        let place = (listed.map(|(k, n)| (k as u64 + 1, n as u64))).or(kept.about.nth);
        let can = match how.listed {
            Some((k, n)) => [k > 0, k + 1 < n],
            None if how.left => [true; 2],
            None => [
                kept.sel.previous.is_some() || scene.beyond[0],
                kept.sel.next.is_some() || scene.beyond[1],
            ],
        };
        let says = place.map(|(k, n)| (grouped(k), format!(" of {}", grouped(n))));
        let font = &p.figures;
        let wide = |t: &str| {
            let galley = (ui.painter()).layout_no_wrap(t.to_owned(), font.clone(), p.ink);
            galley.size().x.ceil()
        };
        if let Some((_, n)) = place {
            let n = grouped(n);
            view.place = view.place.max(wide(&format!("{n} of {n}")) + 12.0);
        }
        view.place = view.place.max(PLACE);
        let kind = &kept.sel.kind;
        let names = [format!("Previous {kind}"), format!("Next {kind}")];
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
            let room = view.place.min(ui.available_width() - icons::KEYED);
            let (at, r) = ui.allocate_exact_size(vec2(room, tall), Sense::hover());
            if let Some((k, n)) = says {
                self.place(ui, at, (&k, &n), view.place > room);
                r.widget_info(|| WidgetInfo::labeled(Is::Label, true, format!("{k}{n}")));
            }
            button(ui, 1);
        });
    }

    /// Which it is and of how many, in `at` between the arrows: in two lines where the longest it
    /// can come to is `wide`.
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
            let small = &self.inks.small;
            vec![
                line(&[(k, small, p.ink)]),
                line(&[(n.trim_start(), small, p.ink_2)]),
            ]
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

    /// A note about it, the cursors on its ends, and keeping it beside the next one.
    fn acts(&self, ui: &mut Ui, did: &mut Did) {
        let (p, how, about) = (self.inks.p, &self.card.how, &self.card.kept.about);
        ui.horizontal(|ui| {
            if let Some(may) = self.scene().notes.may_write.filter(|_| !how.kept) {
                let note = ui.add_enabled(may.is_ok(), Button::new("Note"));
                if note.clicked() {
                    did.acts.push(Act::NoteOn);
                }
                match may {
                    Ok(()) => note.on_hover_text("Write a note about it"),
                    Err(why) => note.on_disabled_hover_text(why),
                };
            }
            if how.measures && self.card.kept.item.recorded_end().is_some() && !about.at.is_empty()
            {
                let on = self.card.shown.marks == [Some(about.at.start), Some(about.at.end)];
                let button = Button::selectable(on, "Measure").frame_when_inactive(true);
                if (ui.add(button))
                    .on_hover_text("Put A and B on its ends")
                    .clicked()
                {
                    did.acts.push(Act::Measure(about.at.clone()));
                }
            }
            if how.pins || how.pinned {
                let tip = match how.pinned {
                    true => "Let it go",
                    false => "Keep it beside the next one",
                };
                if icons::pressed(ui, p, Mark::Pin, tip, how.pinned).clicked() {
                    did.acts.push(Act::Pin(!how.pinned));
                }
            }
        });
    }

    fn parent(&self, ui: &mut Ui, did: &mut Did) {
        let (p, kept) = (self.inks.p, self.card.kept);
        let Some((id, says)) = &kept.about.parent else {
            return;
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let (_, at) = ui.allocate_space(vec2(icons::ROOM, crate::modal::button_height(ui)));
            icons::draw(ui.painter(), Mark::Up, at.center(), p.ink_2);
            let room = ui.available_width();
            let (up, _) = self.pressed_words(ui, says, room);
            if up.on_hover_text(format!("Part of {says}")).clicked() {
                did.acts.push(Act::Link(kept.at.0, *id));
            }
        });
    }

    /// What it holds, across `room` from the cursor of `ui` down, of which what lies above `foot`
    /// is in sight. How tall all of it is, and what joins its cells to the plot.
    fn what(
        &self,
        ui: &mut Ui,
        (room, foot): (Rect, f32),
        view: &mut View,
        did: &mut Did,
    ) -> (f32, Option<Beam>) {
        let (kept, about) = (self.card.kept, &self.card.kept.about);
        let from = room.top();
        let wide = room.width();
        let mut lit = None;
        let mut cells = None;
        let mut opened = 0.0;
        // A cell that says only what the heading does gives way to the figures.
        if !(about.says_itself(&kept.sel.kind) && !about.figures.is_empty()) {
            let at = pos2(room.left(), ui.cursor().top());
            let of = cells::Cells {
                inks: &self.inks,
                about,
                of: kept.at,
            };
            let drawn = of.show(ui, (at, wide), &mut view.cells, did);
            let rect = Rect::from_min_size(at, vec2(wide, drawn.tall));
            ui.advance_cursor_after_rect(rect);
            ui.add_space(APART);
            lit = (drawn.lit).and_then(|k| drawn.edges.into_iter().find(|e| e.cell == k));
            cells = Some(rect);
            opened = drawn.opened;
        }
        let part = |ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)| {
            let at = UiBuilder::new().max_rect(room.with_min_y(ui.cursor().top()));
            ui.scope_builder(at, |ui| {
                ui.set_max_width(wide);
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.spacing_mut().interact_size.y = 0.0;
                add(ui);
            });
            ui.add_space(APART);
        };
        if !about.figures.is_empty() {
            part(ui, &mut |ui| self.figures(ui));
        }
        let notes = self.notes();
        if !notes.is_empty() {
            part(ui, &mut |ui| self.notes_on(ui, &notes, did));
        }
        if self.says().next().is_some() {
            let say = |ui: &mut Ui, words| _ = ui.add(Label::new(words).wrap());
            part(ui, &mut |ui| self.says().for_each(|words| say(ui, words)));
        }
        let sel = &kept.sel;
        if !sel.links.is_empty() || !sel.readers.is_empty() {
            part(ui, &mut |ui| self.links(ui, did));
        }
        // The shelf doesn't grow for what a cell opens to: the press that shuts it again would be
        // elsewhere.
        let mut needs = ui.cursor().top() - from - opened;
        if let Some(m) = &about.moment {
            let at = pos2(room.left(), ui.cursor().top());
            let drawing = moment::Drawing {
                inks: &self.inks,
                scene: self.scene(),
                shown: self.card.shown,
                m,
                zoom: &|| self.zoom(),
            };
            let left = foot - at.y - 8.0;
            let (tall, whole) = drawing.show(ui, (at, wide, left), &mut view.moment, did);
            let rect = Rect::from_min_size(at, vec2(wide, tall));
            ui.advance_cursor_after_rect(rect);
            needs += whole;
        } else {
            view.moment.let_go();
        }
        let beam = Beam {
            item: about.at.clone(),
            cells,
            lit,
        };
        (needs, Some(beam))
    }

    /// Each figure's name and its value, which stay together.
    fn figures(&self, ui: &mut Ui) {
        let p = self.inks.p;
        let full = ui.available_width();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            for (name, value) in &self.card.kept.about.figures {
                let mut job = LayoutJob::default();
                job.append(name, 0.0, TextFormat::simple(p.labels.clone(), p.ink_2));
                job.append(value, 6.0, TextFormat::simple(p.figures.clone(), p.ink));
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

    /// The host's notes that lie within the item, by their places.
    fn notes(&self) -> Vec<usize> {
        let at = &self.card.kept.about.at;
        let within = |n: &Range<i64>| n.start >= at.start && n.end <= at.end;
        (self.scene().notes.rows.iter().enumerate())
            .filter(|(_, note)| note.at.as_ref().is_some_and(within))
            .map(|(n, _)| n)
            .collect()
    }

    fn notes_on(&self, ui: &mut Ui, notes: &[usize], did: &mut Did) {
        let (p, rows) = (self.inks.p, self.scene().notes.rows);
        let line = |ui: &mut Ui, words: &str| {
            let row = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let tall = ui.fonts_mut(|f| f.row_height(&p.labels)).ceil() + 2.0;
                let (_, at) = ui.allocate_space(vec2(icons::ROOM, tall));
                icons::draw(ui.painter(), Mark::Note, at.center(), p.ink_2);
                let room = ui.available_width();
                let (r, short) = self.pressed_words(ui, words, room);
                if short { r.on_hover_text(words) } else { r }
            });
            row.inner
        };
        for &n in notes.iter().take(NOTES) {
            let note = &rows[n];
            if line(ui, &note.words).clicked() {
                let at = note.at.clone().unwrap_or_default();
                did.acts.push(Act::Go(RowKey::Note(n), at));
            }
        }
        let more = notes.len().saturating_sub(NOTES);
        if more > 0 && line(ui, &format!("and {} more", grouped(more as u64))).clicked() {
            did.acts.push(Act::Open(super::List::Notes));
        }
    }

    /// What isn't as it should be with it, a line each: what cut it short, why its row marks it,
    /// and what it doesn't know.
    fn says(&self) -> impl Iterator<Item = RichText> {
        let (p, kept) = (self.inks.p, self.card.kept);
        let (sel, quiet) = (&kept.sel, p.ink_2);
        let cut = match kept.item.cut {
            Some(cut) => Some(present::cut_label(cut).to_owned()),
            None => (sel.status != "complete").then(|| sel.status.clone()),
        };
        let lines = (cut.into_iter().map(move |t| (t, quiet)))
            .chain((sel.marked.clone().into_iter()).map(|t| (t, p.attention_ink)))
            .chain((sel.unknowns.iter().cloned()).map(move |t| (t, quiet)));
        lines.map(|(t, ink)| RichText::new(t).color(ink))
    }

    /// Whether more of it may come, across `room`: under all else, which so keeps its place as
    /// this comes and goes, and in no more than the room left.
    fn still(&self, ui: &mut Ui, room: Rect) {
        if self.card.kept.sel.reading {
            let at = room.with_min_y(ui.cursor().top());
            let says = "Still reading the decode: its neighbours and readers may be missing.";
            let says = self.text(says, &self.inks.p.labels, self.inks.p.ink_2);
            ui.scope_builder(UiBuilder::new().max_rect(at), |ui| {
                ui.set_max_width(room.width());
                ui.add(Label::new(says).wrap());
            });
        }
    }

    /// What it links to, each after how, and what reads it.
    fn links(&self, ui: &mut Ui, did: &mut Did) {
        let (p, sel) = (self.inks.p, &self.card.kept.sel);
        let held = |(b, id)| {
            let items = self.scene().analyses.get::<usize>(b)?.store.items();
            items.get(&id).map(span_of)
        };
        let format = |ink| TextFormat::simple(p.labels.clone(), ink);
        let room = ui.available_width();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            for l in &sel.links {
                let says = l.name.as_ref().unwrap_or(&l.citation);
                let mut job = LayoutJob::default();
                job.append(&l.role, 0.0, format(p.ink_2));
                let Some((b, id)) = l.target else {
                    job.append(says, 5.0, format(p.ink));
                    ui.add(Label::new(job).truncate());
                    continue;
                };
                job.append(says, 5.0, underlined(&p.labels, p.ink));
                let name = format!("{} {says}", l.role);
                let (link, short) = self.pressed_job(ui, (job, room), &name);
                if link.hovered() {
                    did.lit = held((b, id)).or(did.lit);
                }
                let whole = if short {
                    format!("{says}\n")
                } else {
                    String::new()
                };
                if (link.on_hover_text(whole + &l.citation)).clicked() {
                    did.acts.push(Act::Link(b, id));
                }
            }
            for r in &sel.readers {
                let fields = r.fields.iter().map(|(n, v)| format!("{n}: {v}"));
                let fields: Vec<String> = fields.collect();
                let mut job = LayoutJob::default();
                job.append(&r.title, 0.0, underlined(&p.labels, p.ink));
                let (link, short) = self.pressed_job(ui, (job, room), &r.title);
                if link.hovered() {
                    did.lit = Some(r.span);
                }
                let whole = if short {
                    format!("{}\n", r.title)
                } else {
                    String::new()
                };
                if (link.on_hover_text(whole + &fields.join("\n"))).clicked() {
                    did.acts.push(Act::Link(r.analysis, r.id));
                }
            }
            if let Some(more) = &sel.more_readers {
                ui.label(self.text(more, &p.labels, p.ink_2));
            }
        });
    }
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
