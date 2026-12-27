//! The viewer's own look, over the one `escapement-tickwave-desktop` installs: its buttons stand up
//! off their ground, and the parts of a panel.

use eframe::egui::{
    self, Button, Color32, Context, Margin, Rect, Shadow, Shape, Stroke, StrokeKind, Theme, Ui,
    Vec2, epaint::RectShape, pos2, vec2,
};
use egui::class::{ClassName, HasClasses as _};
use egui::theme::{DefaultStyle, StyleProvider};
use egui::widget_style::{ButtonStyle, StyleArgs, WidgetState};
use escapement_tickwave_desktop::{self as desktop, DAY, Face, NIGHT};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::modal::PRIMARY;

/// A button that is its name alone until the pointer is on it or its menu is open: a menu's.
const PLAIN: ClassName = ClassName::from_static("tickwave::plain");

/// The room inside a button, which makes it `TALL`.
const PADDING: Vec2 = vec2(11.0, 5.0);
pub(crate) const TALL: f32 = 28.0;
/// The least height of what takes the pointer.
const TARGET: f32 = 24.0;
/// The room at the sides of what a panel holds, and over and under a band of it.
pub(crate) const SIDES: i8 = 12;
const BAND: i8 = 10;
pub(crate) const BAND_ROOM: Margin = Margin::symmetric(SIDES, BAND);
/// The width of the button of a row's menu.
pub(crate) const MORE: f32 = 34.0;

/// Sets the viewer's buttons over the look `ctx` has, `escapement-tickwave-desktop`'s: filled with
/// `raised`, a `hair` edge round them and `rule` along the foot, with less room in them. It asks
/// nothing of the window, so any that wears that look can take this.
pub(crate) fn install(ctx: &Context) {
    for (theme, face) in [(Theme::Light, &DAY), (Theme::Dark, &NIGHT)] {
        ctx.style_mut_of(theme, |style| {
            style.spacing.button_padding = PADDING;
            style.spacing.interact_size.y = TARGET;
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
        } else if args.classes.has_class(&PRIMARY) {
            let on = args.state == WidgetState::Inactive;
            frame.fill = if on { face.ink } else { face.ink_2 };
            frame.stroke.color = frame.fill;
            button.atom_layout.text_style.color = face.page;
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

/// The button of the `words` that does what it stands among is for, filled with ink: Save, or what
/// stands in its place, and a note's Add or Apply.
pub(crate) fn prime(words: &str) -> Button<'_> {
    let mut button = Button::new(words);
    button.add_class(PRIMARY);
    button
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

/// A part of a panel from side to side of it, on `raised` as its ground is, with room round what
/// `add` lays out.
pub(crate) fn band<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    part(ui, egui::Frame::new().inner_margin(BAND_ROOM), add)
}

/// Rows from side to side of a panel, on the page, with an edge over and under them.
pub(crate) fn rows<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let page = ui.visuals().panel_fill;
    part(ui, egui::Frame::new().fill(page), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        rule(ui);
        let shown = add(ui);
        rule(ui);
        shown
    })
}

/// Puts what is left of a panel on the page.
pub(crate) fn page(ui: &Ui) {
    let under = ui.available_rect_before_wrap();
    (ui.painter()).rect_filled(under, 0.0, ui.visuals().panel_fill);
}

/// One of `rows`: what `add` lays out, with a rule under it.
pub(crate) fn entry<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let frame = egui::Frame::new().inner_margin(Margin::symmetric(SIDES, 5));
    let shown = part(ui, frame, add);
    let at = ui.cursor().top() - 0.5;
    let edge = ui.visuals().widgets.noninteractive.bg_stroke;
    let faint = Stroke::new(edge.width, edge.color.gamma_multiply(0.6));
    ui.painter().hline(ui.max_rect().x_range(), at, faint);
    shown
}

/// The button of `name`'s menu, and where the menu goes once it is pressed: the same one a right
/// click on `name` opens.
pub(crate) fn more(ui: &mut Ui, name: &str) -> Option<egui::Pos2> {
    let button = ui.scope(|ui| {
        ui.spacing_mut().button_padding.x = 0.0;
        ui.add(Button::new("⋯").min_size(vec2(MORE, TALL)))
    });
    let button = button.inner;
    crate::lines::named(ui, &button, &format!("More for {name}"));
    button.clicked().then(|| button.rect.left_bottom())
}

/// A box on the page in a panel, for what is of one thing.
pub(crate) fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    part(ui, boxed(ui).inner_margin(Margin::symmetric(11, 9)), add)
}

/// Such a box for rows from edge to edge of it, with room under it as over it.
pub(crate) fn boxed_rows<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let mut frame = boxed(ui);
    frame.outer_margin.bottom = BAND;
    part(ui, frame, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        add(ui)
    })
}

fn boxed(ui: &Ui) -> egui::Frame {
    egui::Frame::new()
        .fill(ui.visuals().panel_fill)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .corner_radius(4)
        .outer_margin(Margin {
            left: SIDES,
            right: SIDES,
            top: BAND,
            bottom: 0,
        })
}

/// A card's first row: its `name`, what it `says` after that in the quieter ink, and what `add`
/// lays out from its right end. The words are cut to what that leaves.
pub(crate) fn titled(
    ui: &mut Ui,
    palette: &Palette,
    name: &str,
    says: &str,
    add: impl FnOnce(&mut Ui),
) {
    let name = egui::RichText::new(name).font(palette.labels.clone());
    ends(ui, name.strong(), Some(says), add);
}

/// One of `boxed_rows`, `height` points tall, as `titled` has a card's.
pub(crate) fn titled_row<R>(
    ui: &mut Ui,
    palette: &Palette,
    height: f32,
    (name, says): (&str, &str),
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let (_, at) = ui.allocate_space(vec2(ui.available_width(), height));
    let inside = at.shrink2(vec2(f32::from(SIDES) - 1.0, (height - TALL) / 2.0));
    let row = &mut ui.new_child(egui::UiBuilder::new().max_rect(inside));
    let name = egui::RichText::new(name).font(palette.labels.clone());
    ends(row, name.strong(), Some(says), add)
}

/// A row as tall as a button: `title` and what is `said` after it, cut to the room `add` leaves,
/// which lays out from the right end.
pub(crate) fn ends<R>(
    ui: &mut Ui,
    title: egui::RichText,
    says: Option<&str>,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let size = vec2(ui.available_width(), TALL);
    let from_right = egui::Layout::right_to_left(egui::Align::Center);
    let laid = ui.allocate_ui_with_layout(size, from_right, |ui| {
        let added = add(ui);
        let from_left = egui::Layout::left_to_right(egui::Align::Center);
        ui.with_layout(from_left, |ui| {
            ui.add(egui::Label::new(title).truncate());
            if let Some(says) = says {
                ui.add(egui::Label::new(quiet(ui, says)).truncate());
            }
        });
        added
    });
    laid.inner
}

/// `at` as the part of a panel under its list: what `foot` lays out from the left in a row at its
/// foot, where that stays, and over it what `add` does, which scrolls under the id `name`. The room
/// it was to `keep` clear between them, `keep` points tall.
pub(crate) fn footed(
    ui: &mut Ui,
    (at, keep): (Rect, f32),
    name: &str,
    foot: impl FnOnce(&mut Ui),
    add: impl FnOnce(&mut Ui),
) -> Rect {
    let row = at.with_min_y(at.bottom() - 2.0 * f32::from(BAND) - TALL);
    let kept = at.with_min_y(row.top() - keep).with_max_y(row.top());
    let over = at.with_max_y(kept.top());
    let build = egui::UiBuilder::new().id_salt(name).max_rect(over);
    let ui_over = &mut ui.new_child(build);
    ui_over.shrink_clip_rect(over);
    ui_over.spacing_mut().item_spacing.y = 0.0;
    egui::ScrollArea::vertical()
        .id_salt(name)
        .auto_shrink([false, false])
        .show(ui_over, add);
    let edge = ui.visuals().widgets.noninteractive.bg_stroke;
    ui.painter().hline(row.x_range(), row.top() + 0.5, edge);
    let build = egui::UiBuilder::new()
        .id_salt((name, "foot"))
        .max_rect(row.shrink2(vec2(f32::from(SIDES), f32::from(BAND))))
        .layout(egui::Layout::left_to_right(egui::Align::Center));
    let row = &mut ui.new_child(build);
    row.spacing_mut().item_spacing = ui.ctx().global_style().spacing.item_spacing;
    foot(row);
    kept.shrink2(vec2(f32::from(SIDES), 0.0))
}

/// The room a figure's name has before it.
pub(crate) const NAME: f32 = 58.0;

/// What `add` lays out from the left end of a row, in `width` of it and as tall as a button: what
/// follows it in the row stands in the same place whatever it holds.
pub(crate) fn cell<R>(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let (_, at) = ui.allocate_space(vec2(width, TALL));
    let from_left = egui::Layout::left_to_right(egui::Align::Center);
    add(&mut ui.new_child(egui::UiBuilder::new().max_rect(at).layout(from_left)))
}

/// `add` in `frame`, across `ui`, whose own spacing is none between a panel's parts.
fn part<R>(ui: &mut Ui, frame: egui::Frame, add: impl FnOnce(&mut Ui) -> R) -> R {
    let spacing = ui.ctx().global_style().spacing.item_spacing;
    let laid = frame.show(ui, |ui| {
        ui.spacing_mut().item_spacing = spacing;
        ui.set_width(ui.available_width());
        add(ui)
    });
    laid.inner
}

/// A rule from side to side of `ui`, a point high.
pub(crate) fn rule(ui: &mut Ui) {
    let edge = ui.visuals().widgets.noninteractive.bg_stroke;
    let (_, at) = ui.allocate_space(vec2(ui.available_width(), 1.0));
    ui.painter().hline(at.x_range(), at.center().y, edge);
}

/// A panel's head: its `title`, what it `says` after that in the quieter ink, and what `add` lays
/// out from its right end, over a rule. The title is cut to what they leave.
pub(crate) fn head(ui: &mut Ui, title: &str, says: Option<&str>, add: impl FnOnce(&mut Ui)) {
    band(ui, |ui| {
        ends(ui, desktop::text(desktop::Role::Action, title), says, add);
    });
    rule(ui);
}

/// `text` as a label beside a value, or what is said of a name: smaller, in the quieter ink.
pub(crate) fn quiet(ui: &Ui, text: impl Into<String>) -> egui::RichText {
    desktop::text(desktop::Role::Label, text).color(ui.visuals().weak_text_color())
}

/// The heading of some of a panel's rows.
pub(crate) fn heading(ui: &mut Ui, words: &str) {
    let frame = egui::Frame::new().inner_margin(Margin {
        left: SIDES,
        right: SIDES,
        top: 12,
        bottom: 5,
    });
    part(ui, frame, |ui| ui.label(quiet(ui, words)));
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
