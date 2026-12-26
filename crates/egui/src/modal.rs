//! A modal dialog as this crate and its hosts draw one: on raised ground with room round what it
//! holds, over what is behind it darkened; its title, an inset for what it says of the thing it is
//! about, a form's rows and its buttons.

use egui::class::{ClassName, HasClasses as _};
use egui::{
    Align, Align2, Button, Context, FontId, FontSelection, Frame, Id, Label, Layout, Margin, Modal,
    ModalResponse, Order, Response, RichText, ScrollArea, Stroke, Ui, WidgetText, vec2,
};

use crate::Palette;

/// The class of the button that does what a dialog is for, for a host with a look for its own.
pub const PRIMARY: ClassName = ClassName::from_static("tickwave::prime");

/// The room inside a dialog, which is less in a window narrower than `NARROW`.
const INSIDE: f32 = 24.0;
const NARROW: f32 = 560.0;
/// The least room round it, and inside it in a narrow window.
const ROOM: f32 = 16.0;
/// The room under its title, and over its buttons, besides what is between any two things.
const UNDER: f32 = 8.0;
pub(crate) const OVER: f32 = 12.0;
/// Its top's share of the window's height.
const TOP: f32 = 0.08;
/// Between a row's name and its field.
const GAP: f32 = 14.0;

/// Shows a dialog up to `width` wide, holding what `add` lays out, which scrolls where the window
/// is too low for it. Its top is fixed, so nothing in it moves as what it holds grows or shrinks.
pub fn show<R>(
    ctx: &Context,
    palette: &Palette,
    id: Id,
    width: f32,
    add: impl FnOnce(&mut Ui) -> R,
) -> ModalResponse<R> {
    parts(ctx, palette, id, width, |ui| body(ui, id, 0.0, add))
}

/// As `show`, but nothing of it scrolls: for a dialog that has its title and its buttons stay where
/// they are, over and under its `body`.
pub fn parts<R>(
    ctx: &Context,
    palette: &Palette,
    id: Id,
    width: f32,
    add: impl FnOnce(&mut Ui) -> R,
) -> ModalResponse<R> {
    let screen = ctx.content_rect();
    let inside = if screen.width() < NARROW {
        ROOM
    } else {
        INSIDE
    };
    let frame = Frame::popup(&ctx.global_style())
        .fill(palette.raised)
        .stroke(Stroke::new(1.0, palette.hair))
        .inner_margin(inside);
    let around = frame.total_margin().sum();
    let top = (screen.height() * TOP).max(ROOM);
    let room = screen.height() - top - ROOM - around.y;
    // Below its dropdowns' lists, which open in the foreground. In one order with it, a list
    // opened again by a press and release in one frame stays under the dialog.
    let area = Modal::default_area(id)
        .order(Order::Middle)
        .anchor(Align2::CENTER_TOP, vec2(0.0, top));
    Modal::new(id)
        .area(area)
        .backdrop_color(palette.backdrop)
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width((screen.width() - 2.0 * ROOM).min(width) - around.x);
            // The room under its top, not the height it last had, which an area keeps for its
            // content: else a page taller than the one before scrolls in the old one's height.
            ui.set_max_height(room);
            add(ui)
        })
}

/// The part of a dialog that scrolls where the window is too low for all of it, leaving `under`
/// points for what is under it. Each thing a dialog may hold scrolls by an `id` of its own.
pub fn body<R>(ui: &mut Ui, id: Id, under: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    ScrollArea::vertical()
        .id_salt(id)
        .max_height((ui.available_height() - under).max(0.0))
        .auto_shrink([false, true])
        .show(ui, add)
        .inner
}

/// A dialog's title.
pub fn title(ui: &mut Ui, palette: &Palette, words: impl Into<String>) -> Response {
    let words = RichText::new(words).font(palette.title.clone());
    let title = ui.add(Label::new(words.color(palette.ink)).wrap());
    ui.add_space(UNDER);
    title
}

/// What a dialog says of the thing it is about, set into its ground, line close to line.
pub fn inset<R>(ui: &mut Ui, palette: &Palette, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(ui.visuals().panel_fill)
        .stroke(Stroke::new(1.0, palette.hair))
        .corner_radius(4)
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.0;
            add(ui)
        })
        .inner
}

/// What a label and a button draw plain words in: egui passes over `TextStyle::Button`.
pub(crate) fn words_font(ui: &Ui) -> FontId {
    FontSelection::default().resolve(ui.style())
}

/// How tall a button is.
pub(crate) fn button_height(ui: &Ui) -> f32 {
    let spacing = ui.spacing();
    let font = words_font(ui);
    let words = ui.fonts_mut(|f| f.row_height(&font));
    (words + 2.0 * spacing.button_padding.y).max(spacing.interact_size.y)
}

/// The rows of a form: their names in one column, their fields in another.
pub struct Rows {
    names: f32,
}

impl Rows {
    /// For the rows of these `names`, whose column is as wide as the widest, up to two fifths.
    pub fn new<'n>(ui: &Ui, names: impl IntoIterator<Item = &'n str>) -> Self {
        let wide = (names.into_iter())
            .map(|name| words_wide(ui, name))
            .fold(0.0, f32::max);
        let most = 0.4 * ui.available_width();
        Self {
            names: wide.min(most).ceil(),
        }
    }

    /// A row: `name`, and beside it what `add` lays out from the top down, given the name's label,
    /// each control as tall as a button.
    pub fn row<R>(
        &self,
        ui: &mut Ui,
        name: impl Into<WidgetText>,
        add: impl FnOnce(&mut Ui, &Response) -> R,
    ) -> R {
        ui.horizontal_top(|ui| {
            let tall = button_height(ui);
            ui.spacing_mut().interact_size.y = tall;
            let size = vec2(self.names, tall);
            let middle = Layout::left_to_right(Align::Center);
            let name = ui.allocate_ui_with_layout(size, middle, |ui| {
                ui.set_min_size(size);
                ui.add(Label::new(name).wrap())
            });
            ui.add_space(GAP - ui.spacing().item_spacing.x);
            ui.vertical(|ui| add(ui, &name.inner)).inner
        })
        .inner
    }
}

/// How much of a dialog's height the row of its buttons takes.
pub fn buttons_height(ui: &Ui) -> f32 {
    2.0 * ui.spacing().item_spacing.y + OVER + button_height(ui)
}

/// The row of a dialog's buttons, at its right: `words` are theirs, in the order `add` lays them
/// out.
pub fn buttons<R>(ui: &mut Ui, words: &[&str], add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.add_space(OVER);
    let wide: f32 = words.iter().map(|words| button_width(ui, words)).sum();
    let gaps = words.len().saturating_sub(1) as f32 * ui.spacing().item_spacing.x;
    ui.horizontal_wrapped(|ui| {
        ui.add_space((ui.available_width() - wide - gaps).floor().max(0.0));
        add(ui)
    })
    .inner
}

/// The button of `words` that does what the dialog is for, filled with ink, where it is `on`.
pub fn primary(ui: &mut Ui, palette: &Palette, on: bool, words: &str) -> Response {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        for (state, fill) in [
            (&mut widgets.inactive, palette.ink),
            (&mut widgets.hovered, palette.ink_2),
            (&mut widgets.active, palette.ink_2),
        ] {
            state.weak_bg_fill = fill;
            state.bg_stroke.color = fill;
            state.fg_stroke.color = palette.surface;
        }
        let mut button = Button::new(words);
        button.add_class(PRIMARY);
        ui.add_enabled(on, button)
    })
    .inner
}

/// How wide a button of the `words` is.
pub fn button_width(ui: &Ui, words: &str) -> f32 {
    words_wide(ui, words).ceil() + 2.0 * ui.spacing().button_padding.x
}

fn words_wide(ui: &Ui, words: &str) -> f32 {
    let font = words_font(ui);
    let words = words.to_owned();
    (ui.painter())
        .layout_no_wrap(words, font, ui.visuals().text_color())
        .size()
        .x
}
