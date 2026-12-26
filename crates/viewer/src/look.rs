//! The viewer's own look, over the one `escapement-tickwave-desktop` installs: its buttons stand up
//! off their ground, what opens a list says so, and what the pointer drags shows its grip.

use eframe::egui::{
    self, Atom, Button, Color32, Context, CornerRadius, Margin, Painter, Rect, Shadow, Shape,
    Stroke, StrokeKind, Theme, Ui, epaint::RectShape, layers::ShapeIdx, pos2, vec2,
};
use egui::class::{ClassName, HasClasses as _};
use egui::theme::{DefaultStyle, StyleProvider};
use egui::widget_style::{ButtonStyle, StyleArgs, WidgetState};
use escapement_tickwave_desktop::{DAY, Face, NIGHT};
use escapement_tickwave_egui::{Palette, grip};

/// A button that is its name alone until the pointer is on it or its menu is open: a menu's.
const PLAIN: ClassName = ClassName::from_static("tickwave::plain");

/// Sets the viewer's buttons over the look `ctx` has, `escapement-tickwave-desktop`'s: filled with
/// `raised`, a `hair` edge round them and `rule` along the foot, with less room at their sides. It
/// asks nothing of the window, so any that wears that look can take this.
pub(crate) fn install(ctx: &Context) {
    for (theme, face) in [(Theme::Light, &DAY), (Theme::Dark, &NIGHT)] {
        ctx.style_mut_of(theme, |style| {
            style.spacing.button_padding.x = 11.0;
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

/// egui's own button in its state's colours, with the edge and the foot `install` says.
struct Raised;

impl StyleProvider<ButtonStyle> for Raised {
    fn style(&mut self, args: &StyleArgs<'_>) -> ButtonStyle {
        let mut button: ButtonStyle = DefaultStyle.style(args);
        let frame = &mut button.atom_layout.frame;
        // A menu's items have no edge, nor has a row of a list until the pointer is on it.
        if frame.stroke.is_empty() {
            return button;
        }
        let face = face(args.style);
        let plain = [PLAIN, Button::CLASS_HIDE_FRAME_WHEN_INACTIVE];
        if args.classes.has_class(&Button::CLASS_SELECTED) {
            frame.stroke.color = face.ink;
        } else if plain.iter().any(|class| args.classes.has_class(class)) {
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

fn face(style: &egui::Style) -> &'static Face {
    match style.visuals.dark_mode {
        true => &NIGHT,
        false => &DAY,
    }
}

/// A menu's name on the bar, plain, its ground washed while the menu is `open`.
pub(crate) fn menu<'a>(ui: &Ui, name: &'a str, open: bool) -> Button<'a> {
    let mut button = Button::new(name).frame_when_inactive(open);
    button.add_class(PLAIN);
    match open {
        true => button.fill(ui.visuals().widgets.open.weak_bg_fill),
        false => button,
    }
}

/// The button `words` that opens a list, which the ▾ after them says. Its name is `words` alone.
pub(crate) fn opens(words: &str) -> Button<'_> {
    // As large as a dropdown's own.
    let sign = Atom::paint(vec2(9.8, 6.3), |ui, args| {
        let ink = ui.visuals().widgets.inactive.fg_stroke.color;
        let r = args.rect;
        let down = vec![r.left_top(), r.right_top(), r.center_bottom()];
        ui.painter()
            .add(Shape::convex_polygon(down, ink, Stroke::NONE));
    });
    Button::new((words, sign)).gap(9.0)
}

/// Lays out what `add` does as controls joined at their edges, on one row.
pub(crate) fn joined<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        // Two edges between them are one.
        ui.spacing_mut().item_spacing.x = -1.0;
        add(ui)
    })
    .inner
}

/// The corners of a joined control: rounded at the end it is at, the `first` or the last.
pub(crate) fn end(ui: &Ui, first: bool) -> CornerRadius {
    let r = ui.visuals().widgets.inactive.corner_radius;
    match first {
        true => CornerRadius { ne: 0, se: 0, ..r },
        false => CornerRadius { nw: 0, sw: 0, ..r },
    }
}

/// The ground of what is read between the buttons at `first` and `last`, joined to both.
pub(crate) fn between(ui: &Ui, palette: &Palette, first: Rect, last: Rect) -> Shape {
    let at = Rect::from_min_max(
        pos2(first.right() - 1.0, first.top()),
        pos2(last.left() + 1.0, last.bottom()),
    );
    let edge = Stroke::new(1.0, palette.hair);
    RectShape::new(
        at,
        0,
        ui.visuals().extreme_bg_color,
        edge,
        StrokeKind::Inside,
    )
    .into()
}

/// What the capture is drawn on at `at`: `surface`, with an edge where it meets what is round it.
pub(crate) fn sheet(palette: &Palette, at: Rect) -> Shape {
    let edge = Stroke::new(1.0, palette.hair);
    let ends = [at.left(), at.right()].map(|x| Shape::vline(x, at.y_range(), edge));
    let [top, foot] = [at.top(), at.bottom()].map(|y| Shape::hline(at.x_range(), y, edge));
    let [left, right] = ends;
    let ground = Shape::rect_filled(at, 0.0, palette.surface);
    Shape::Vec(vec![ground, top, foot, left, right])
}

/// The room inside a panel's edges, its top's enough for `panel_grip`.
fn room() -> Margin {
    Margin {
        left: 10,
        right: 10,
        top: 8,
        bottom: 4,
    }
}

/// The frame of a panel beside or under the capture: on `raised`, as its head and its foot are, its
/// lists on the page (`list`).
pub(crate) fn panel(ui: &Ui) -> egui::Frame {
    paged(ui).fill(face(ui.style()).raised)
}

/// The frame of a panel on the page, its rows, with its head and its foot raised by `Bands`.
pub(crate) fn paged(ui: &Ui) -> egui::Frame {
    egui::Frame::new()
        .inner_margin(room())
        .fill(ui.visuals().panel_fill)
}

/// Lays out what `add` does as a list in a panel, on the page, with an edge round it.
pub(crate) fn list<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let edge = ui.visuals().widgets.noninteractive.bg_stroke;
    let frame = egui::Frame::new()
        .fill(ui.visuals().panel_fill)
        .stroke(edge);
    frame.show(ui, add).inner
}

/// The head and the foot of a panel whose rows are among other things, on `raised` over the page:
/// from side to side of the panel, and scrolling with what is on them. Made before anything is
/// drawn in the panel, in its own Ui, whose frame is `paged`.
pub(crate) struct Bands {
    under: Painter,
    head: ShapeIdx,
    foot: ShapeIdx,
}

impl Bands {
    pub(crate) fn new(ui: &Ui) -> Self {
        let panel = ui.max_rect() + room();
        let under = ui.painter().clone().with_clip_rect(panel);
        Bands {
            head: under.add(Shape::Noop),
            foot: under.add(Shape::Noop),
            under,
        }
    }

    /// The head ends here, `ui`'s cursor, and the rows start.
    pub(crate) fn head_ends(&self, ui: &Ui) {
        self.band(ui, self.head, |panel, y| panel.with_max_y(y));
    }

    /// The rows end here, `ui`'s cursor, and the foot starts.
    pub(crate) fn foot_starts(&self, ui: &Ui) {
        self.band(ui, self.foot, |panel, y| panel.with_min_y(y));
    }

    fn band(&self, ui: &Ui, shape: ShapeIdx, of: impl FnOnce(Rect, f32) -> Rect) {
        let panel = self.under.clip_rect();
        let y = ui.cursor().top() - ui.spacing().item_spacing.y / 2.0;
        // Scrolled out of the panel, a band has no height left.
        let at = of(panel, y.clamp(panel.top() - 1.0, panel.bottom() + 1.0));
        let edge = ui.visuals().widgets.noninteractive.bg_stroke;
        let ground = Shape::rect_filled(at, 0.0, face(ui.style()).raised);
        let shapes = vec![ground, Shape::hline(at.x_range(), y, edge)];
        self.under.set(shape, Shape::Vec(shapes));
    }
}

/// Draws the grip on the top edge of the panel under the capture named `name`, which `ui` showed at
/// `rect`: where the pointer resizes it, in the panel, as what is over it is drawn after it.
pub(crate) fn panel_grip(ui: &Ui, palette: &Palette, name: &str, rect: Rect) {
    let panel = ui.scope_id().with_salt(egui::IdSalt::new(name));
    let edge = ui.ctx().read_response(panel.with("__resize"));
    let lit = edge.is_some_and(|edge| edge.hovered() || edge.dragged());
    let at = pos2(rect.center().x, rect.top() + 1.0 + grip::THICK / 2.0);
    let room = rect.width();
    grip::bar(palette, ui.painter(), grip::EDGE, at, false, room, lit);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `button` draws by day under its words, with none of what doesn't show: its foot, and the
    /// button on it.
    fn drawn(add: impl Fn(&mut Ui)) -> Vec<RectShape> {
        let ctx = Context::default();
        escapement_tickwave_desktop::install(&ctx);
        install(&ctx);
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
            let took = std::cell::Cell::new(egui::Vec2::ZERO);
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
        assert_eq!(size(|ui| (true, menu(ui, "Copy", false))), rest, "a menu's");
        assert_eq!(
            size(|ui| (true, menu(ui, "Copy", true))),
            rest,
            "its menu open"
        );
    }

    #[test]
    fn a_menus_name_is_plain_until_it_is_open() {
        let shut = drawn(|ui| {
            ui.add(menu(ui, "File", false));
        });
        assert_eq!(shut, [], "shut");
        let open = drawn(|ui| {
            ui.add(menu(ui, "File", true));
        });
        let [ground] = &open[..] else {
            panic!("{open:?}");
        };
        assert_eq!(ground.fill, DAY.washed(DAY.raised));
    }
}
