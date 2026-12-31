//! The place to drop a capture on, or to choose one from: what opens, what is under way, or why
//! something didn't open.

use eframe::egui::epaint::RoundedRect;
use eframe::egui::epaint::tessellator::path::rounded_rectangle;
use eframe::egui::{
    Align, Label, Layout, Pos2, Rect, RichText, Shape, Stroke, Ui, UiBuilder, Vec2, vec2,
};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_words::{Marked, of, tr_mark};

use super::refused::{self, Refused};
use super::several::{self, Several};
use super::words::{self, WIDE};
use super::{Unopened, ways};
use crate::command::Command;
use crate::said::{Said, Way};
use crate::{lines, told};

/// What it says opens: the Open page's words.
const HINT: Marked = tr_mark!(
    "A Logic 2 export's folder, a sigrok .sr, .vcd or .csv file, or a \
     .tickwave recording with its sidecar. A .zip of these opens too."
);
const TITLE: Marked = tr_mark!("Drop a capture here");
/// The room inside it, and between what it holds.
const INSIDE: Vec2 = vec2(24.0, 30.0);
const APART: f32 = 13.0;
/// The dashes round it.
const EDGE: f32 = 2.0;
const DASH: [f32; 2] = [6.0, 4.0];
const ROUND: f32 = 12.0;
/// A wire's levels over the words, which starts low: how long each lasts, in the room it has.
const LEVELS: [f32; 11] = [
    58.0, 30.0, 22.0, 14.0, 66.0, 52.0, 18.0, 18.0, 40.0, 26.0, 76.0,
];
const WIRE: Vec2 = vec2(420.0, 60.0);
const LOW: f32 = 48.0;
const HIGH: f32 = 14.0;

pub struct Place<'a> {
    /// What it says in place of what opens, and what the reader can do about it.
    pub said: Option<&'a (Said, Option<Way>)>,
    /// What didn't open, where that is what is wrong.
    pub unopened: Option<&'a Unopened>,
    /// It takes a press.
    pub idle: bool,
    /// What it lists while nothing is wrong.
    pub several: Option<Several<'a>>,
}

/// Lays it out across `ui`, as tall as what opens takes, or taller where there is more to say: what is
/// under it stays where it is as that comes and goes.
pub fn show(
    ui: &mut Ui,
    p: &Palette,
    Place {
        said,
        unopened,
        idle,
        several,
    }: Place<'_>,
    pressed: &mut Vec<Command>,
) {
    let ground = ui.painter().add(Shape::Noop);
    let wide = ui.available_width();
    let within = (wide - 2.0 * INSIDE.x).max(0.0);
    let opens = [
        words::title(ui, p, of(TITLE), within),
        words::quiet(ui, p, of(HINT), within.min(WIDE)),
    ];
    let tall = WIRE.y + opens.iter().map(|g| g.size().y).sum::<f32>() + ways::TALL;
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
        match (said, several) {
            (None, None) => {
                wire(ui, p);
                let [title, hint] = opens;
                words::heads(ui, title);
                ui.add(Label::new(hint));
                ways::show(ui, p, (None, idle), pressed);
            }
            (Some((Said::Problem(why), way)), _) => {
                let name = unopened.map(|it| it.name.as_str());
                let logic2 = unopened.is_some_and(|it| it.logic2);
                let way = *way;
                let refused = Refused {
                    name,
                    why,
                    logic2,
                    way,
                };
                refused::show(ui, p, &refused, (tall, idle), pressed);
            }
            (said, Some(several)) => {
                let under_way = said.map(|(said, way)| (said.words(), *way));
                several::show(ui, p, several, (under_way, idle), pressed);
            }
            (Some((said, way)), None) => {
                under_way(ui, p, (said.words(), *way, tall), pressed);
            }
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

/// What is under way, `said` in the middle of `tall`, with what the reader can do about it.
fn under_way(
    ui: &mut Ui,
    p: &Palette,
    (said, way, tall): (&str, Option<Way>, f32),
    pressed: &mut Vec<Command>,
) {
    let line = RichText::new(said).size(15.0).color(p.ink);
    let line = words::set(ui, line, WIDE.min(ui.available_width()));
    let button = way.map_or(0.0, |_| APART + ways::TALL);
    ui.add_space(((tall - line.size().y - button) / 2.0).max(0.0));
    let line = ui.add(Label::new(line));
    lines::live(ui, line.id);
    if let Some(way) = way {
        pressed.extend(told::offered(ui, way));
    }
}
