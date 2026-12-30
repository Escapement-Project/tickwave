//! The place to drop a capture on, or to choose one from: what opens, what is under way, or why
//! something didn't open.

use std::sync::Arc;

use eframe::egui::epaint::RoundedRect;
use eframe::egui::epaint::tessellator::path::rounded_rectangle;
use eframe::egui::{
    Align, FontId, Galley, Label, Layout, Popup, Pos2, Rect, RichText, Shape, Stroke, Ui,
    UiBuilder, Vec2, WidgetText, vec2,
};
use escapement_tickwave_desktop::Role;
use escapement_tickwave_egui::Palette;

use crate::command::{Command, Next};
use crate::row::entry;
use crate::said::{Said, Way};
use crate::split::Size;
use crate::{keys, lines, told};

/// What it says opens: the Open page's words.
const HINT: &str = "A Logic 2 export's folder, a sigrok .sr, .vcd or .csv file, or a \
                        .tickwave recording with its sidecar. A .zip of these opens too.";
const TITLE: &str = "Drop a capture here";
/// The room inside it, and between what it holds.
const INSIDE: Vec2 = vec2(24.0, 30.0);
const APART: f32 = 13.0;
/// The most its words take across.
const WORDS: f32 = 510.0;
/// The dashes round it.
const EDGE: f32 = 2.0;
const DASH: [f32; 2] = [6.0, 4.0];
const ROUND: f32 = 12.0;
const CHOOSE: Size = Size {
    tall: 38.0,
    words: 16.0,
    pad: 18.0,
    more: 32.0,
    arrow: 14.0,
};
const FILES: &str = "Choose files";
/// A wire's levels over the words, which starts low: how long each lasts, in the room it has.
const LEVELS: [f32; 11] = [
    58.0, 30.0, 22.0, 14.0, 66.0, 52.0, 18.0, 18.0, 40.0, 26.0, 76.0,
];
const WIRE: Vec2 = vec2(420.0, 60.0);
const LOW: f32 = 48.0;
const HIGH: f32 = 14.0;

/// Lays it out across `ui`. It is as tall as what opens takes, or taller where there is more to say:
/// what is under it stays where it is as that comes and goes.
pub fn show(
    ui: &mut Ui,
    p: &Palette,
    (said, idle): (&Option<(Said, Option<Way>)>, bool),
    pressed: &mut Vec<Command>,
) {
    let ground = ui.painter().add(Shape::Noop);
    let wide = ui.available_width();
    let within = (wide - 2.0 * INSIDE.x).max(0.0);
    let opens = [title(ui, p, within), quiet(ui, p, within.min(WORDS))];
    let tall = WIRE.y + opens.iter().map(|g| g.size().y).sum::<f32>() + CHOOSE.tall;
    let tall = tall + 3.0 * APART;
    let (_, top) = ui.allocate_space(vec2(wide, INSIDE.y));
    let build = UiBuilder::new()
        .max_rect(Rect::from_min_size(
            top.left_bottom() + vec2(INSIDE.x, 0.0),
            vec2(within, f32::INFINITY),
        ))
        .layout(Layout::top_down(Align::Center));
    let held = ui.scope_builder(build, |ui| {
        ui.spacing_mut().item_spacing.y = APART;
        match said {
            None => {
                wire(ui, p);
                for words in opens {
                    ui.add(Label::new(words));
                }
                choose(ui, p, idle, pressed);
            }
            Some(said) => says(ui, p, (said, tall, idle), pressed),
        }
    });
    let held = held.response.rect.height().max(tall);
    let at = Rect::from_min_size(top.min, vec2(wide, held + 2.0 * INSIDE.y));
    ui.advance_cursor_after_rect(at);
    let over = ui.is_enabled() && ui.input(|i| !i.raw.hovered_files.is_empty());
    ui.painter().set(ground, drawn(p, at, over));
}

/// The place at `at`, with files held `over` the window or not.
fn drawn(p: &Palette, at: Rect, over: bool) -> Shape {
    let (fill, edge) = match over {
        true => (p.raised, p.ink),
        false => (p.surface, p.rule),
    };
    let mut line = Vec::new();
    let middle = RoundedRect::new(at.shrink(EDGE / 2.0), ROUND);
    rounded_rectangle(&mut line, middle);
    line.extend(line.first().copied());
    let mut shapes = vec![Shape::rect_filled(at, ROUND, fill)];
    shapes.extend(Shape::dashed_line(
        &line,
        Stroke::new(EDGE, edge),
        DASH[0],
        DASH[1],
    ));
    Shape::Vec(shapes)
}

fn title(ui: &Ui, p: &Palette, wide: f32) -> Arc<Galley> {
    let font = FontId::new(28.0, Role::Title.font().family);
    set(ui, RichText::new(TITLE).font(font).color(p.ink), wide)
}

fn quiet(ui: &Ui, p: &Palette, wide: f32) -> Arc<Galley> {
    set(ui, RichText::new(HINT).size(15.0).color(p.ink_2), wide)
}

/// `text` about the middle of `wide`.
fn set(ui: &Ui, text: RichText, wide: f32) -> Arc<Galley> {
    let text = WidgetText::from(text);
    let job = text.into_layout_job(ui.style(), Role::Body.font().into(), Align::Center);
    let mut job = Arc::unwrap_or_clone(job);
    job.halign = Align::Center;
    job.wrap.max_width = wide;
    ui.fonts_mut(|f| f.layout_job(job))
}

/// The wire drawn over the words, smaller where there is less room.
fn wire(ui: &mut Ui, p: &Palette) {
    let wide = WIRE.x.min(ui.available_width());
    let (_, at) = ui.allocate_space(vec2(wide, WIRE.y));
    let mut line: Vec<Pos2> = Vec::new();
    let mut x = 0.0;
    for (k, long) in LEVELS.into_iter().enumerate() {
        let y = if k % 2 == 0 { LOW } else { HIGH };
        for x in [x, x + long] {
            line.push(at.min + vec2(x * wide / WIRE.x, y));
        }
        x += long;
    }
    ui.painter().add(Shape::line(line, Stroke::new(2.0, p.ink)));
}

/// What is `said` in the middle of `tall`, with what the reader can do about it and, once nothing
/// is under way, the ways to choose something else.
fn says(
    ui: &mut Ui,
    p: &Palette,
    ((said, way), tall, idle): (&(Said, Option<Way>), f32, bool),
    pressed: &mut Vec<Command>,
) {
    let ink = match said {
        Said::Problem(_) => ui.visuals().error_fg_color,
        _ => p.ink,
    };
    let words = RichText::new(said.words()).size(15.0).color(ink);
    let words = set(ui, words, WORDS.min(ui.available_width()));
    let waits = matches!(said, Said::UnderWay(_));
    let buttons = way.is_some() || !waits;
    let takes = words.size().y + if buttons { APART + CHOOSE.tall } else { 0.0 };
    ui.add_space(((tall - takes) / 2.0).max(0.0));
    let line = ui.add(Label::new(words));
    lines::live(ui, line.id);
    if let &Some(way) = way {
        pressed.extend(told::offered(ui, way));
    }
    if !waits {
        choose(ui, p, idle, pressed);
    }
}

/// The button that chooses files, and behind its ▾ the one for a folder.
fn choose(ui: &mut Ui, p: &Palette, idle: bool, pressed: &mut Vec<Command>) {
    let wide = CHOOSE.wide(ui, FILES);
    let (id, at) = ui.allocate_space(vec2(wide + CHOOSE.more, CHOOSE.tall));
    let (files, more) = at.split_left_right_at_x(at.left() + wide);
    let ui = &mut ui.new_child(UiBuilder::new().id_salt(id).max_rect(at));
    if !idle {
        ui.disable();
    }
    let button = CHOOSE.button(ui, p, (id.with("files"), files), FILES, true);
    let button = button.on_hover_text(keys::OPEN.text(ui.ctx()));
    if button.clicked() {
        pressed.push(Command::Open(Next::Pick));
    }
    let more = CHOOSE.arrow(ui, p, (id.with("more"), more), "More ways to choose");
    let menu = Popup::menu(&more).show(|ui| entry(ui, "Choose a folder", None, None, None));
    if menu.is_some_and(|chosen| chosen.inner) {
        more.request_focus();
        pressed.push(Command::Open(Next::Folder));
    }
}
