//! The shelf's and the foot's drawings: strokes the painter draws, so that no font has to hold them.

use egui::{Button, Color32, Painter, Pos2, Response, Shape, Stroke, Ui, Vec2, pos2, vec2};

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
}

/// The side of the square a drawing is given in.
const SIDE: f32 = 16.0;
const WEIGHT: f32 = 1.5;

/// A drawing's strokes, each through its points.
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
        Mark::Copy => &[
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
        ],
        Mark::Save => &[
            &[[8.0, 2.0], [8.0, 10.0]],
            &[[4.5, 7.0], [8.0, 10.5], [11.5, 7.0]],
            &[[2.5, 13.5], [13.5, 13.5]],
        ],
        Mark::Stop => &[&[[5.0, 8.0], [11.0, 8.0]]],
    }
}

/// Draws `mark` about `at` in `ink`.
pub(super) fn draw(painter: &Painter, mark: Mark, at: Pos2, ink: Color32) {
    let corner = at - Vec2::splat(SIDE / 2.0);
    let stroke = Stroke::new(WEIGHT, ink);
    for points in strokes(mark) {
        let on: Vec<Pos2> = points.iter().map(|&[x, y]| corner + vec2(x, y)).collect();
        painter.add(Shape::line(on, stroke));
    }
    let round = match mark {
        Mark::Find => Some((pos2(6.8, 6.8), 4.6)),
        Mark::Time => Some((pos2(8.0, 8.0), 6.2)),
        Mark::Stop => Some((pos2(8.0, 8.0), 6.2)),
        _ => None,
    };
    if let Some((c, r)) = round {
        painter.circle_stroke(corner + c.to_vec2(), r, stroke);
    }
}

/// The room a drawing takes at the left of words.
pub(super) const ROOM: f32 = SIDE;

/// A button that is `mark` alone, called `name`.
pub(super) fn button(ui: &mut Ui, p: &Palette, mark: Mark, name: &str) -> Response {
    let tall = button_height(ui);
    let response = ui.add(Button::new("").min_size(vec2(tall, tall)));
    let ink = if ui.is_enabled() { p.ink } else { p.ink_2 };
    draw(ui.painter(), mark, response.rect.center(), ink);
    named(&response, name);
    response.on_hover_text(name)
}

/// Calls the control whose response is `response` `name`, for a reader that doesn't see it.
pub(super) fn named(response: &Response, name: &str) {
    (response.ctx).accesskit_node_builder(response.id, |n| n.set_label(name));
}
