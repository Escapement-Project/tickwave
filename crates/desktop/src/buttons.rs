//! Buttons that stand up off their ground, for a window that wears this look.

use egui::class::{ClassName, HasClasses as _};
use egui::theme::{DefaultStyle, StyleProvider};
use egui::widget_style::{ButtonStyle, StyleArgs, WidgetState};
use egui::{Button, Color32, Context, Shadow, Shape, Theme, Vec2, vec2};

use crate::style::worn;
use crate::tokens::{DAY, NIGHT};

/// The class of the button that does what a window or a dialog is for, which is filled with ink:
/// `Button::with_class`.
pub const PRIMARY: ClassName = ClassName::from_static("tickwave::prime");

/// The room inside a button, which makes it 28 points tall.
const PADDING: Vec2 = vec2(11.0, 5.0);
/// The least height of what takes the pointer.
const TARGET: f32 = 24.0;

/// Has the window's buttons, over what [`install`](crate::install) sets, stand up off their ground: filled
/// with `raised`, a `hair` edge round them and `rule` along the foot, with less room in them. One that is
/// on has an edge of ink, and [`PRIMARY`] is all ink. A field is `raised` too.
pub fn raise_buttons(ctx: &Context) {
    for (theme, face) in [(Theme::Light, &DAY), (Theme::Dark, &NIGHT)] {
        ctx.style_mut_of(theme, |style| {
            style.spacing.button_padding = PADDING;
            style.spacing.interact_size.y = TARGET;
            style.visuals.text_edit_bg_color = Some(face.raised);
            let widgets = &mut style.visuals.widgets;
            widgets.inactive.weak_bg_fill = face.raised;
            for on in [&mut widgets.hovered, &mut widgets.active, &mut widgets.open] {
                on.weak_bg_fill = face.washed(face.raised);
            }
        });
    }
    ctx.replace_widget_theme::<ButtonStyle>(Raised);
    ctx.add_plugin(OffIsFlat);
}

/// egui's own button in its state's colours, with the edge and the foot `raise_buttons` says.
struct Raised;

impl StyleProvider<ButtonStyle> for Raised {
    fn style(&mut self, args: &StyleArgs<'_>) -> ButtonStyle {
        let mut button: ButtonStyle = DefaultStyle.style(args);
        let frame = &mut button.atom_layout.frame;
        // A menu's items have no edge, nor has a row of a list until the pointer is on it.
        if frame.stroke.is_empty() {
            return button;
        }
        let face = worn(args.style);
        let plain = Button::CLASS_HIDE_FRAME_WHEN_INACTIVE;
        if args.classes.has_class(&Button::CLASS_SELECTED) {
            frame.stroke.color = face.ink;
        } else if args.classes.has_class(&PRIMARY) {
            let on = args.state == WidgetState::Inactive;
            frame.fill = if on { face.ink } else { face.ink_2 };
            frame.stroke.color = frame.fill;
            button.atom_layout.text_style.color = face.page;
        } else if args.classes.has_class(&plain) {
            frame.stroke.color = Color32::TRANSPARENT;
        } else {
            frame.stroke.color = face.hair;
            // Within the button's own room, so one that is on, all ink, is as tall.
            if args.state != WidgetState::Noninteractive && frame.inner_margin.bottom > 0 {
                frame.inner_margin.bottom -= 1;
                frame.outer_margin.bottom += 1;
                frame.shadow = Shadow {
                    offset: [0, 1],
                    blur: 0,
                    spread: 0,
                    color: face.rule,
                };
            }
        }
        button
    }
}

/// Takes the foot from the buttons that are off. egui fades one by drawing it half transparent, and
/// the foot, which lies under all of it, then shows through; a style isn't told that it is off.
struct OffIsFlat;

impl egui::Plugin for OffIsFlat {
    fn debug_name(&self) -> &'static str {
        "tickwave: a button that is off is flat"
    }

    fn output_hook(&mut self, _: &Context, output: &mut egui::FullOutput) {
        for drawn in &mut output.shapes {
            // What `egui::Frame` draws of a shadow and the frame on it.
            if let Shape::Vec(pair) = &mut drawn.shape
                && let [Shape::Rect(foot), Shape::Rect(button)] = pair.as_mut_slice()
                && foot.rect == button.rect.translate(vec2(0.0, 1.0))
                && !foot.fill.is_opaque()
            {
                foot.fill = Color32::TRANSPARENT;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use egui::Ui;
    use egui::epaint::RectShape;

    use super::*;

    /// What `button` draws by day under its words, with none of what doesn't show: its foot, and the
    /// button on it.
    fn drawn(add: impl Fn(&mut Ui)) -> Vec<RectShape> {
        let ctx = Context::default();
        crate::install(&ctx);
        raise_buttons(&ctx);
        ctx.set_theme(Theme::Light);
        // A widget's state is the last frame's.
        for _ in 0..2 {
            let out = ctx.run_ui(Default::default(), &add);
            out.drop_without_applying_deltas();
        }
        let out = ctx.run_ui(Default::default(), &add);
        let mut boxes = Vec::new();
        for clipped in &out.shapes {
            let shapes = match &clipped.shape {
                Shape::Vec(all) => all.as_slice(),
                one => std::slice::from_ref(one),
            };
            boxes.extend(shapes.iter().filter_map(|shape| match shape {
                Shape::Rect(r) if r.fill.a() > 0 || !r.stroke.is_empty() => Some(r.clone()),
                _ => None,
            }));
        }
        out.drop_without_applying_deltas();
        boxes
    }

    #[test]
    fn a_button_stands_on_its_foot() {
        let boxes = drawn(|ui| {
            ui.add(Button::new("Copy"));
        });
        let [foot, button] = &boxes[..] else {
            panic!("{boxes:?}");
        };
        assert_eq!((button.fill, button.stroke.color), (DAY.raised, DAY.hair));
        assert_eq!(foot.fill, DAY.rule);
        assert_eq!(foot.rect, button.rect.translate(vec2(0.0, 1.0)));
    }

    /// The foot of one that is off would show through it, lighter by night than one that is on.
    #[test]
    fn a_button_that_is_off_has_no_foot() {
        let boxes = drawn(|ui| {
            ui.add_enabled(false, Button::new("Copy"));
        });
        let [button] = &boxes[..] else {
            panic!("{boxes:?}");
        };
        assert_eq!(button.fill, DAY.raised.gamma_multiply(0.5));
    }

    /// Whichever way a button is drawn it is as large, so that nothing moves as it goes from one to
    /// another.
    #[test]
    fn a_button_is_as_large_on_off_and_plain() {
        let size = |button: fn(&Ui) -> (bool, Button<'static>)| {
            let took = std::cell::Cell::new(Vec2::ZERO);
            drawn(|ui| {
                let (enabled, button) = button(ui);
                took.set(ui.add_enabled(enabled, button).rect.size());
            });
            took.get()
        };
        let rest = size(|_| (true, Button::new("Copy")));
        assert_eq!(size(|_| (false, Button::new("Copy"))), rest, "off");
        assert_eq!(
            size(|_| (true, Button::selectable(true, "Copy"))),
            rest,
            "on"
        );
        let quiet = |_: &Ui| (true, Button::new("Copy").frame_when_inactive(false));
        assert_eq!(size(quiet), rest, "a row's of a list");
    }
}
