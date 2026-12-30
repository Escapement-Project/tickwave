//! A recording to open, by its traces in small: a row of the list of those opened before, or a card.

use std::sync::Arc;

use eframe::egui::epaint::CornerRadius;
use eframe::egui::{
    Color32, Galley, Id, Rect, Response, RichText, Role, Sense, Stroke, StrokeKind, TextWrapMode,
    Ui, Vec2, WidgetInfo, WidgetText, pos2, vec2,
};
use escapement_tickwave_desktop as desktop;
use escapement_tickwave_egui::Palette;

use crate::sketch::Sketch;
use crate::{lines, look};

/// A row, and in it the room round its picture and its words.
pub const ROW: f32 = 60.0;
pub const INSIDE: f32 = 8.0;
const PICTURE: f32 = 44.0;
const APART: f32 = 12.0;
/// How tall a card's picture is, and the room round its words.
const CARD: f32 = 104.0;
const AROUND: Vec2 = vec2(12.0, 10.0);
const ROUND: f32 = 8.0;
/// Between a name and the line under it.
const UNDER: f32 = 2.0;

/// A recording as the list has it: what it is called, and what it looks like once that is known.
pub struct One<'a> {
    pub name: &'a str,
    pub sketch: Option<&'a mut Sketch>,
    /// It is the one the tab has open.
    pub open: bool,
}

/// `one` as a row across `at`, its picture `wide`.
pub fn row(ui: &Ui, p: &Palette, (at, id, wide): (Rect, Id, f32), one: One<'_>) -> Response {
    let r = pressed(ui, p, (at, id), &one);
    let facts = facts(ui, p, &one);
    let known = one.sketch.is_some();
    let picture = Rect::from_center_size(at.left_center(), vec2(wide, PICTURE));
    let picture = picture.translate(vec2(INSIDE + wide / 2.0, 0.0));
    ui.painter().rect_filled(picture, 4.0, p.surface);
    if let Some(Sketch { small, .. }) = one.sketch
        && let Some(small) = small
    {
        small.paint(ui, picture, p);
    }
    let left = picture.right() + APART;
    let name = words(ui, look::titled(one.name), at.right() - INSIDE - left);
    let tall = name.size().y + if known { UNDER + facts.size().y } else { 0.0 };
    let top = at.center().y - tall / 2.0;
    let under = top + name.size().y + UNDER;
    ui.painter().galley(pos2(left, top), name, p.ink);
    ui.painter().galley(pos2(left, under), facts, p.ink_2);
    r
}

/// How tall the cards of recordings called `names` are, side by side and `wide` each.
pub fn card_height(ui: &Ui, names: &[&str], wide: f32) -> f32 {
    let name = |name: &&str| wrapped(ui, name, wide).size().y;
    let tallest = names.iter().map(name).fold(0.0, f32::max);
    let facts = ui.text_style_height(&desktop::Role::Body.style());
    CARD + 2.0 * AROUND.y + tallest + UNDER + facts
}

/// `one` as a card at `at`.
pub fn card(ui: &Ui, p: &Palette, (at, id): (Rect, Id), one: One<'_>) -> Response {
    let r = pressed(ui, p, (at, id), &one);
    let facts = facts(ui, p, &one);
    let (picture, _) = at.split_top_bottom_at_y(at.top() + CARD);
    let top = CornerRadius {
        sw: 0,
        se: 0,
        ..CornerRadius::same(ROUND as u8)
    };
    ui.painter().rect_filled(picture, top, p.surface);
    if let Some(Sketch { small, .. }) = one.sketch
        && let Some(small) = small
    {
        small.paint(ui, picture.shrink2(vec2(1.0, 6.0)), p);
    }
    let hair = Stroke::new(1.0, p.hair);
    ui.painter().hline(at.x_range(), picture.bottom(), hair);
    let edge = Stroke::new(1.0, p.rule);
    ui.painter()
        .rect_stroke(at, ROUND, edge, StrokeKind::Inside);
    let name = wrapped(ui, one.name, at.width());
    let corner = picture.left_bottom() + AROUND;
    ui.painter().galley(corner, name, p.ink);
    let foot = at.left_bottom() + vec2(AROUND.x, -AROUND.y - facts.size().y);
    ui.painter().galley(foot, facts, p.ink_2);
    r
}

/// What presses `one` at `at`, washed under the pointer.
fn pressed(ui: &Ui, p: &Palette, (at, id): (Rect, Id), one: &One<'_>) -> Response {
    let r = lines::in_sight(ui.interact(at, id, Sense::click()));
    let says = match &one.sketch {
        Some(sketch) if !sketch.facts.is_empty() => format!("{}, {}", one.name, sketch.facts),
        _ => one.name.to_owned(),
    };
    r.widget_info(|| match one.open {
        true => WidgetInfo::selected(Role::Button, ui.is_enabled(), true, &says),
        false => WidgetInfo::labeled(Role::Button, ui.is_enabled(), &says),
    });
    if ui.is_enabled() && (r.hovered() || r.is_pointer_button_down_on()) {
        ui.painter().rect_filled(at, ROUND, p.wash);
    }
    if one.open {
        let edge = Stroke::new(1.0, p.ink);
        ui.painter()
            .rect_stroke(at, ROUND, edge, StrokeKind::Inside);
    }
    r
}

fn facts(ui: &Ui, p: &Palette, one: &One<'_>) -> Arc<Galley> {
    let facts = one.sketch.as_ref().map_or("", |sketch| &sketch.facts);
    words(ui, RichText::new(facts).color(p.ink_2), f32::INFINITY)
}

/// `text` in one line of at most `wide`.
fn words(ui: &Ui, text: RichText, wide: f32) -> Arc<Galley> {
    let (wrap, font) = (Some(TextWrapMode::Truncate), desktop::Role::Body.font());
    WidgetText::from(text).into_galley(ui, wrap, wide, font)
}

/// A card's `name`, in as many lines as it takes in one that is `wide`.
fn wrapped(ui: &Ui, name: &str, wide: f32) -> Arc<Galley> {
    let wide = wide - 2.0 * AROUND.x;
    let name = WidgetText::from(look::titled(name).color(Color32::PLACEHOLDER));
    let font = desktop::Role::Body.font();
    name.into_galley(ui, Some(TextWrapMode::Wrap), wide, font)
}
