//! What the pointer drags, drawn so that a reader sees it can be: a bar on an edge that moves, six
//! dots at the left of a name whose row does. Each is in `Palette::grip` at rest, and in ink, a bar
//! longer, while it is lit: the pointer on it, a drag holding it, or the keys' focus on it. And the
//! edge of a panel as assistive technology has it, which it reads and moves.

use std::ops::RangeInclusive;

use egui::accesskit::{Action, ActionData};
use egui::{Context, Id, Painter, Pos2, Rect, Response, Role, Vec2, WidgetInfo, vec2};

use crate::palette::Palette;

/// How long a bar is at rest and lit, in points, by the edge it is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar(pub(crate) f32, pub(crate) f32);

/// On a row's lower edge, in the names column.
pub const ROW: Bar = Bar(26.0, 44.0);
/// On an end of the overview's window.
pub const END: Bar = Bar(18.0, 30.0);
/// On a panel's edge.
pub const EDGE: Bar = Bar(44.0, 72.0);

/// A bar's thickness, in points.
pub const THICK: f32 = 4.0;
/// The room the dots take at the left of a name, in points.
pub(crate) const DOTS: f32 = 14.0;
/// What assistive technology moves an edge by at a time, in points.
const STEP: f32 = 24.0;
/// How far a dot is from the dots' middle, across and down, and its radius, in points.
const DOT: (Vec2, f32) = (vec2(2.0, 5.0), 1.1);

/// Draws `bar` with its middle at `at`, along an edge that runs down the screen where `down`, no
/// longer than `room`.
pub fn bar(p: &Palette, painter: &Painter, bar: Bar, at: Pos2, down: bool, room: f32, lit: bool) {
    let (long, ink) = match lit {
        true => (bar.1, p.ink),
        false => (bar.0, p.grip),
    };
    let size = vec2(long.min(room), THICK);
    let size = if down { size.yx() } else { size };
    painter.rect_filled(Rect::from_center_size(at, size), THICK / 2.0, ink);
}

/// Draws the six dots about `at`.
pub(crate) fn dots(p: &Palette, painter: &Painter, at: Pos2, lit: bool) {
    let ink = if lit { p.ink } else { p.grip };
    for y in [-1.0, 0.0, 1.0] {
        for x in [-1.0, 1.0] {
            painter.circle_filled(at + DOT.0 * vec2(x, y), DOT.1, ink);
        }
    }
}

/// Has assistive technology read the edge that answers as `response`: its `name`, and that it is at
/// `now` of `range`. What it asks of it, `asked` gives.
pub fn splitter(response: &Response, name: &str, now: f32, range: RangeInclusive<f32>) {
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::Splitter, true, name);
        info.value = Some(now.into());
        info
    });
    (response.ctx).accesskit_node_builder(response.id, |node| {
        node.set_min_numeric_value((*range.start()).into());
        node.set_max_numeric_value((*range.end()).into());
        node.set_numeric_value_step(STEP.into());
        for action in [Action::Increment, Action::Decrement, Action::SetValue] {
            node.add_action(action);
        }
    });
}

/// Where assistive technology asks this frame that the edge `id` go, now at `now`.
pub fn asked(ctx: &Context, id: Id, now: f32) -> Option<f32> {
    ctx.input(|i| {
        let times = |action| i.num_accesskit_action_requests(id, action) as f32;
        let steps = times(Action::Increment) - times(Action::Decrement);
        let set = i.accesskit_action_requests(id, Action::SetValue).last();
        match set.and_then(|r| r.data.as_ref()) {
            Some(ActionData::NumericValue(to)) => Some(*to as f32),
            _ => (steps != 0.0).then_some(now + steps * STEP),
        }
    })
}
