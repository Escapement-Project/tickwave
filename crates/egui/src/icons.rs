//! The drawings on the shelf, the foot and beside the cursors' flags: strokes the painter draws, so
//! that no font has to hold them.

use egui::{
    Align2, Button, Color32, Id, Painter, Pos2, Response, Role, Sense, Shape, Stroke, StrokeKind,
    Ui, Vec2, WidgetInfo, vec2,
};

use crate::modal::button_height;
use crate::palette::Palette;

/// What a drawing stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mark {
    Find,
    Error,
    /// What a decoder reads.
    Decoder,
    /// Lines of text.
    Text,
    Note,
    Channel,
    Time,
    Copy,
    Save,
    Shut,
    /// A decoder that stopped.
    Stop,
    /// To the one before, and the next.
    Before,
    After,
    /// To what an item is part of.
    Up,
    /// From fall to fall, as `Up` is from rise to rise.
    Fall,
    /// Kept beside the next.
    Pin,
    /// An error that the reader expects.
    Expected,
    /// To write a note otherwise, and to do away with it.
    Pencil,
    Bin,
    /// What is under it shows.
    Down,
    /// What the channels do from A to B.
    Ruler,
    /// How long from edge to edge.
    Stopwatch,
    /// How long a rise or a fall takes.
    Slope,
    Scissors,
    /// What had no room.
    More,
    /// What comes first in a list.
    Order,
    /// Every occurrence laid over the others.
    Laid,
    /// How long each pulse lasts, one unlike the rest.
    Lasts,
}

/// The side of the square a drawing is given in.
const SIDE: f32 = 16.0;
const WEIGHT: f32 = 1.5;

/// Two sheets, the one behind as far as it shows.
const COPY: &[&[[f32; 2]]] = &[
    &[
        [5.5, 5.5],
        [13.5, 5.5],
        [13.5, 13.5],
        [5.5, 13.5],
        [5.5, 5.5],
    ],
    &[
        [3.5, 10.5],
        [2.5, 10.5],
        [2.5, 2.5],
        [10.5, 2.5],
        [10.5, 3.5],
    ],
];

/// Its lead at the lower left, and where it's held.
const PENCIL: &[&[[f32; 2]]] = &[
    &[
        [2.8, 13.2],
        [3.6, 9.9],
        [10.9, 2.6],
        [13.4, 5.1],
        [6.1, 12.4],
        [2.8, 13.2],
    ],
    &[[9.2, 4.3], [11.7, 6.8]],
];

const BIN: &[&[[f32; 2]]] = &[
    &[[2.8, 4.3], [13.2, 4.3]],
    &[[6.2, 4.3], [6.2, 2.5], [9.8, 2.5], [9.8, 4.3]],
    &[[4.2, 4.3], [4.8, 13.5], [11.2, 13.5], [11.8, 4.3]],
    &[[6.8, 7.0], [6.8, 11.0]],
    &[[9.2, 7.0], [9.2, 11.0]],
];

/// Its marks, of two lengths, along one edge.
const RULER: &[&[[f32; 2]]] = &[
    &[
        [1.8, 5.5],
        [14.2, 5.5],
        [14.2, 10.5],
        [1.8, 10.5],
        [1.8, 5.5],
    ],
    &[[4.9, 5.5], [4.9, 7.5]],
    &[[8.0, 5.5], [8.0, 8.3]],
    &[[11.1, 5.5], [11.1, 7.5]],
];

const STOPWATCH: &[&[[f32; 2]]] = &[
    &[[6.2, 1.8], [9.8, 1.8]],
    &[[8.0, 1.8], [8.0, 4.4]],
    &[[8.0, 6.8], [8.0, 9.4], [9.7, 10.5]],
    &[[12.3, 3.9], [13.2, 4.8]],
];

const PIN: &[&[[f32; 2]]] = &[
    &[[5.0, 2.5], [11.0, 2.5]],
    &[
        [6.3, 2.5],
        [6.3, 6.5],
        [4.0, 9.5],
        [12.0, 9.5],
        [9.7, 6.5],
        [9.7, 2.5],
    ],
    &[[8.0, 9.5], [8.0, 14.0]],
];

/// A drawing's strokes, each through its points.
const FALL: &[&[[f32; 2]]] = &[
    &[[8.0, 2.5], [8.0, 13.0]],
    &[[4.0, 9.0], [8.0, 13.0], [12.0, 9.0]],
];

const LAID: &[&[[f32; 2]]] = &[
    &[
        [1.5, 12.0],
        [5.5, 12.0],
        [5.5, 4.0],
        [10.5, 4.0],
        [10.5, 12.0],
        [14.5, 12.0],
    ],
    &[[7.1, 12.0], [7.1, 4.0], [8.9, 4.0], [8.9, 12.0]],
];

fn strokes(mark: Mark) -> &'static [&'static [[f32; 2]]] {
    match mark {
        Mark::Error | Mark::Shut => &[&[[3.5, 3.5], [12.5, 12.5]], &[[12.5, 3.5], [3.5, 12.5]]],
        Mark::Find => &[&[[10.2, 10.2], [14.0, 14.0]]],
        Mark::Decoder => &[
            &[
                [1.0, 12.5],
                [4.0, 12.5],
                [4.0, 3.5],
                [8.0, 3.5],
                [8.0, 12.5],
            ],
            &[[8.0, 12.5], [12.0, 12.5], [12.0, 3.5], [15.0, 3.5]],
            &[[1.0, 3.5], [2.0, 3.5]],
        ],
        Mark::Text => &[
            &[[2.0, 4.0], [6.0, 8.0], [2.0, 12.0]],
            &[[8.5, 12.0], [14.0, 12.0]],
        ],
        Mark::Note => &[&[
            [2.0, 3.0],
            [14.0, 3.0],
            [14.0, 11.5],
            [6.5, 11.5],
            [3.5, 14.0],
            [3.5, 11.5],
            [2.0, 11.5],
            [2.0, 3.0],
        ]],
        Mark::Channel => &[&[
            [1.0, 11.0],
            [5.0, 11.0],
            [5.0, 5.0],
            [11.0, 5.0],
            [11.0, 11.0],
            [15.0, 11.0],
        ]],
        Mark::Time => &[&[[8.0, 5.0], [8.0, 8.5], [10.5, 10.0]]],
        Mark::Copy => COPY,
        Mark::Save => &[
            &[[8.0, 2.0], [8.0, 10.0]],
            &[[4.5, 7.0], [8.0, 10.5], [11.5, 7.0]],
            &[[2.5, 13.5], [13.5, 13.5]],
        ],
        Mark::Stop => &[&[[5.0, 8.0], [11.0, 8.0]]],
        Mark::Before => &[&[[10.0, 3.5], [5.5, 8.0], [10.0, 12.5]]],
        Mark::After => &[&[[6.0, 3.5], [10.5, 8.0], [6.0, 12.5]]],
        Mark::Down => &[&[[3.5, 6.0], [8.0, 10.5], [12.5, 6.0]]],
        Mark::Fall => FALL,
        Mark::Up => &[
            &[[8.0, 13.5], [8.0, 3.0]],
            &[[4.0, 7.0], [8.0, 3.0], [12.0, 7.0]],
        ],
        Mark::Pin => PIN,
        Mark::Expected => &[
            &[[4.8, 4.8], [11.2, 11.2]],
            &[[11.2, 4.8], [4.8, 11.2]],
            &[[1.8, 8.0], [14.2, 8.0]],
        ],
        Mark::Pencil => PENCIL,
        Mark::Bin => BIN,
        Mark::Ruler => RULER,
        Mark::Stopwatch => STOPWATCH,
        Mark::Slope => &[&[[1.0, 13.0], [4.5, 13.0], [11.5, 3.0], [15.0, 3.0]]],
        Mark::Scissors => &[&[[5.4, 5.2], [13.0, 12.6]], &[[5.4, 10.8], [13.0, 3.4]]],
        Mark::More => &[],
        Mark::Order => &[
            &[[2.5, 4.0], [13.5, 4.0]],
            &[[2.5, 8.0], [10.0, 8.0]],
            &[[2.5, 12.0], [6.5, 12.0]],
        ],
        Mark::Laid => LAID,
        Mark::Lasts => &[&[[2.0, 13.5], [14.0, 13.5]]],
    }
}

/// Draws `mark` about `at` in `ink`.
pub(super) fn draw(painter: &Painter, mark: Mark, at: Pos2, ink: Color32) {
    sized(painter, (mark, SIDE), at, ink);
}

/// `draw`, with the side of its square.
pub(super) fn sized(painter: &Painter, (mark, side): (Mark, f32), at: Pos2, ink: Color32) {
    let (corner, scale) = (at - Vec2::splat(side / 2.0), side / SIDE);
    let stroke = Stroke::new(WEIGHT * scale, ink);
    for points in strokes(mark) {
        let on = points.iter().map(|&[x, y]| corner + scale * vec2(x, y));
        let on: Vec<Pos2> = on.collect();
        painter.add(Shape::line(on, stroke));
    }
    let at = |[x, y]: [f32; 2]| corner + scale * vec2(x, y);
    let dots: &[[f32; 2]] = match mark {
        Mark::More => &[[3.5, 8.0], [8.0, 8.0], [12.5, 8.0]],
        Mark::Lasts => &[
            [3.2, 10.0],
            [6.0, 9.6],
            [8.6, 10.2],
            [10.6, 4.0],
            [13.0, 9.8],
        ],
        _ => &[],
    };
    for &dot in dots {
        painter.circle_filled(at(dot), scale * 1.3, ink);
    }
    let round: &[([f32; 2], f32)] = match mark {
        Mark::Find => &[([6.8, 6.8], 4.6)],
        Mark::Time | Mark::Stop => &[([8.0, 8.0], 6.2)],
        Mark::Stopwatch => &[([8.0, 9.3], 4.9)],
        Mark::Scissors => &[([4.0, 4.1], 1.9), ([4.0, 11.9], 1.9)],
        _ => &[],
    };
    for &(c, r) in round {
        painter.circle_stroke(at(c), scale * r, stroke);
    }
}

/// The room a drawing takes at the left of words.
pub(super) const ROOM: f32 = SIDE;

/// A button that is `mark` alone, called `name`.
pub(super) fn button(ui: &mut Ui, p: &Palette, mark: Mark, name: &str) -> Response {
    pressed(ui, p, mark, name, false)
}

/// `button`, which looks pressed where it is `on`.
pub(super) fn pressed(ui: &mut Ui, p: &Palette, mark: Mark, name: &str, on: bool) -> Response {
    let tall = button_height(ui);
    let button = Button::selectable(on, "").frame_when_inactive(true);
    let response = ui.add(button.min_size(vec2(tall, tall)));
    let ink = match on {
        true => ui.visuals().selection.stroke.color,
        false => ink(ui, p),
    };
    draw(ui.painter(), mark, response.rect.center(), ink);
    named(&response, name);
    response.on_hover_text(name)
}

/// How wide a button of `keyed` is.
pub(super) const KEYED: f32 = 46.0;

/// A button that is `mark` with the key that does the same beside it, before it where `before`:
/// called `name`, of this `id`, and there to press where it `can` be.
pub(super) fn keyed(
    ui: &mut Ui,
    p: &Palette,
    (mark, key, before): (Mark, &str, bool),
    (id, name, can): (Id, &str, bool),
) {
    let size = vec2(KEYED, button_height(ui));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let sense = if can { Sense::click() } else { Sense::hover() };
    let r = ui.interact(rect, id, sense);
    let look = match can {
        true => *ui.style().interact(&r),
        false => ui.visuals().widgets.inactive,
    };
    let ink = if can {
        p.ink
    } else {
        p.ink.gamma_multiply(0.35)
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        look.corner_radius,
        look.weak_bg_fill,
        look.bg_stroke,
        StrokeKind::Inside,
    );
    let side = if before { 1.0 } else { -1.0 };
    let at = |dx: f32| rect.center() + vec2(dx * side, 0.0);
    draw(painter, mark, at(9.0), ink);
    let quiet = if can { p.ink_2 } else { ink };
    painter.text(
        at(-10.0),
        Align2::CENTER_CENTER,
        key,
        p.figures.clone(),
        quiet,
    );
    r.widget_info(|| WidgetInfo::labeled(Role::Button, can, name));
    r.on_hover_text(format!("{name} ({key})"));
}

fn ink(ui: &Ui, p: &Palette) -> Color32 {
    if ui.is_enabled() { p.ink } else { p.ink_2 }
}

/// Calls the control whose response is `response` `name`, for a reader that doesn't see it.
pub(super) fn named(response: &Response, name: &str) {
    (response.ctx).accesskit_node_builder(response.id, |n| n.set_label(name));
}
