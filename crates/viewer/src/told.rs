//! What there is to say of what is open, in boxes beside the recording's name. They lie over the
//! recording, so nothing moves as they come and go.

use eframe::egui::{
    Align2, Area, Button, Color32, Context, FontId, Frame, Id, Label, Margin, Order, Pos2, Rect,
    RichText, ScrollArea, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2,
};
use escapement_tickwave_desktop::Role;
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::icons::{self, Mark, SQUARE};
use escapement_tickwave_words::{of, tr, tr_n};

use crate::command::Command;
use crate::lines;
use crate::links;
use crate::said::{Listed, Said, Way};

/// How wide a box is, and the least of that it takes beside what stands there: with less room it
/// stands at the window's foot, clear of the shelf's.
const WIDE: f32 = 420.0;
const LEAST: f32 = 220.0;
const APART: f32 = 8.0;
const CLEAR: f32 = 56.0;
/// The room in a box, and right of its words where the cross stands.
const INSIDE: Margin = Margin::symmetric(14, 10);
const CROSS: i8 = 40;
const ROUND: f32 = 8.0;
/// The bar at the left of what went wrong.
const BAR: f32 = 4.0;
const WORDS: f32 = 14.0;
const LINK: f32 = 13.0;
/// The most lines of a sidecar's problems it has.
const LISTED: usize = 100;

pub struct Told<'a> {
    pub said: Option<&'a Said>,
    /// What the reader can do about that.
    pub way: Option<Way>,
    pub listed: Option<Listed<'a>>,
}

/// What the reader did there.
#[derive(Default)]
pub struct Does {
    pub pressed: Vec<Command>,
    /// Put away what was said, and the sidecar's problems.
    pub shut: bool,
    pub shut_listed: bool,
}

/// Shows `told` right of what `takes` that much of the window. A cross that had the focus gives it to
/// `back`.
pub fn show(ctx: &Context, p: &Palette, takes: Rect, back: Id, told: &Told<'_>) -> Does {
    let mut does = Does::default();
    if told.said.is_none() && told.listed.is_none() {
        return does;
    }
    let (corner, at, room) = place(ctx.content_rect(), takes);
    let area = Area::new(Id::unique("what there is to say"))
        .order(Order::Foreground)
        .pivot(corner)
        .fixed_pos(at)
        .constrain(false);
    area.show(ctx, |ui| {
        ui.set_width(room.x);
        ui.set_max_height(room.y);
        let shown = ScrollArea::vertical()
            .max_height(room.y)
            .auto_shrink([false, true]);
        shown.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = APART;
            if let Some(said) = told.said {
                does.shut = one(ui, p, (said, told.way), &mut does.pressed);
            }
            if let Some(listed) = &told.listed {
                does.shut_listed = boxed(ui, p, (true, true), |ui| lay_listed(ui, p, listed));
            }
        });
        if (does.shut || does.shut_listed) && ui.memory(|m| m.focused().is_some()) {
            ui.memory_mut(|m| m.request_focus(back));
        }
    });
    does
}

/// Which corner of the boxes stands where in `window`, and the room they have there.
fn place(window: Rect, takes: Rect) -> (Align2, Pos2, Vec2) {
    let at = takes.right_top() + vec2(APART, 0.0);
    let room = window.right_bottom() - at - Vec2::splat(APART);
    if room.x >= LEAST {
        return (Align2::LEFT_TOP, at, vec2(room.x.min(WIDE), room.y));
    }
    let at = window.left_bottom() + vec2(APART, -CLEAR);
    let room = vec2(window.width() - 2.0 * APART, at.y - window.top() - APART);
    (Align2::LEFT_BOTTOM, at, vec2(room.x.min(WIDE), room.y))
}

/// The box of what is `said`, with the button of its `way`. Whether its cross was pressed: what is
/// under way goes by itself.
fn one(
    ui: &mut Ui,
    p: &Palette,
    (said, way): (&Said, Option<Way>),
    pressed: &mut Vec<Command>,
) -> bool {
    let wrong = matches!(said, Said::Problem(_));
    let shuts = !matches!(said, Said::UnderWay(_));
    boxed(ui, p, (wrong, shuts), |ui| {
        let words = ui.add(worded(p, of(said.words())));
        lines::live(ui, words.id);
        if let Some(way) = way {
            ui.add_space(4.0);
            pressed.extend(offered(ui, way));
        }
    })
}

/// The button of `way`, and what it does once pressed.
pub fn offered(ui: &mut Ui, way: Way) -> Option<Command> {
    let off = way.off();
    let mut button = ui.add_enabled(off.is_none(), Button::new(way.words()));
    if let Some(says) = off.map(of).or(way.says()) {
        button = button.on_hover_text(says).on_disabled_hover_text(says);
    }
    button.clicked().then(|| way.does())
}

/// `way` as a link at `at`, and what it does once pressed.
pub fn linked(ui: &mut Ui, p: &Palette, at: Rect, way: Way) -> Option<Command> {
    let line = UiBuilder::new().id_salt("way").max_rect(at);
    let ui = &mut ui.new_child(line);
    let off = way.off();
    if off.is_some() {
        ui.disable();
    }
    let words = RichText::new(way.words()).size(LINK);
    let link = links::link(ui, p, words);
    let link = match off.map(of).or(way.says()) {
        Some(says) => link.on_hover_text(says).on_disabled_hover_text(says),
        None => link,
    };
    link.clicked().then(|| way.does())
}

/// What a sidecar's problems come to, and each of them.
fn lay_listed(ui: &mut Ui, p: &Palette, listed: &Listed<'_>) {
    let lead = ui.add(worded(p, of(listed.lead)));
    lines::live(ui, lead.id);
    lead.on_hover_text(&listed.at);
    ui.spacing_mut().item_spacing.y = 4.0;
    for line in listed.lines.iter().take(LISTED) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 7.0;
            ui.add(worded(p, "•").selectable(false));
            ui.add(worded(p, line));
        });
    }
    let more = listed.lines.len().saturating_sub(LISTED);
    if more > 0 {
        ui.add(worded(p, &tr_n!(more, "And {n} more.", n = more)));
    }
}

fn worded(p: &Palette, words: &str) -> Label {
    let font = FontId::new(WORDS, Role::Body.font().family);
    Label::new(RichText::new(words).font(font).color(p.ink)).wrap()
}

/// A box across `ui` round what `add` lays out, with a bar at its left where something went `wrong`,
/// and a cross where it `shuts`. Whether that was pressed.
fn boxed(
    ui: &mut Ui,
    p: &Palette,
    (wrong, shuts): (bool, bool),
    add: impl FnOnce(&mut Ui),
) -> bool {
    let ground = ui.painter().add(Shape::Noop);
    let inside = match shuts {
        true => Margin {
            right: CROSS,
            ..INSIDE
        },
        false => INSIDE,
    };
    let laid = Frame::new().inner_margin(inside).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if shuts {
            ui.set_min_height(SQUARE + 8.0 - f32::from(INSIDE.top + INSIDE.bottom));
        }
        add(ui);
    });
    let at = laid.response.rect;
    let edge = Stroke::new(1.0, p.rule);
    let filled = |at, color: Color32| Shape::rect_filled(at, ROUND, color);
    let mut drawn = vec![filled(at, p.raised)];
    if wrong {
        let rest = at.with_min_x(at.left() + BAR);
        drawn = vec![filled(at, p.attention_ink), filled(rest, p.raised)];
    }
    drawn.push(Shape::rect_stroke(at, ROUND, edge, StrokeKind::Inside));
    ui.painter().set(ground, Shape::Vec(drawn));
    if !shuts {
        return false;
    }
    let corner = pos2(at.right() - 4.0 - SQUARE, at.top() + 4.0);
    let cross = Rect::from_min_size(corner, Vec2::splat(SQUARE));
    let cross = UiBuilder::new().id_salt("shut").max_rect(cross);
    icons::plain(&mut ui.new_child(cross), p, Mark::Shut, tr!("Shut")).clicked()
}
