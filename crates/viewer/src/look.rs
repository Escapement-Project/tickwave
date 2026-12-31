//! The viewer's own look, over the one `escapement-tickwave-desktop` installs: the parts of a sheet.

use eframe::egui::{self, FontId, Rect, RichText, Shape, Stroke, Ui, vec2};
use escapement_tickwave_desktop as desktop;
pub(crate) use escapement_tickwave_desktop::worn as face;
use escapement_tickwave_egui::Palette;

/// How tall `desktop::raise_buttons` makes a button.
pub(crate) const TALL: f32 = 28.0;

/// What the capture is drawn on at `at`: `surface`, with an edge where it meets what is round it.
pub(crate) fn sheet(palette: &Palette, at: Rect) -> Shape {
    let edge = Stroke::new(1.0, palette.hair);
    let ends = [at.left(), at.right()].map(|x| Shape::vline(x, at.y_range(), edge));
    let [top, foot] = [at.top(), at.bottom()].map(|y| Shape::hline(at.x_range(), y, edge));
    let [left, right] = ends;
    let ground = Shape::rect_filled(at, 0.0, palette.surface);
    Shape::Vec(vec![ground, top, foot, left, right])
}

/// Between the fields of a sheet.
pub(crate) const FIELDS_APART: f32 = 8.0;
/// The room for the words of one, and how tall it is.
const FIELD_WORDS: f32 = 115.0;
const FIELD: f32 = 30.0;

/// A field of a sheet: `edit` beside `words`, which say what it's for, as far as the sheet goes.
pub(crate) fn field(ui: &mut Ui, words: &str, edit: impl egui::Widget) -> egui::Response {
    let row = vec2(ui.available_width(), FIELD);
    let from_left = egui::Layout::left_to_right(egui::Align::Center);
    let laid = ui.allocate_ui_with_layout(row, from_left, |ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        cell(ui, FIELD_WORDS, |ui| ui.label(words));
        let edit = ui.add_sized(vec2(ui.available_width(), FIELD), edit);
        crate::lines::named(ui, &edit, words);
        edit
    });
    laid.inner
}

/// What `add` lays out from the left end of a row, in `width` of it and as tall as a button: what
/// follows it in the row stands in the same place whatever it holds.
pub(crate) fn cell<R>(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let (_, at) = ui.allocate_space(vec2(width, TALL));
    let from_left = egui::Layout::left_to_right(egui::Align::Center);
    add(&mut ui.new_child(egui::UiBuilder::new().max_rect(at).layout(from_left)))
}

/// `text` as a label beside a value, or what is said of a name: smaller, in the quieter ink.
pub(crate) fn quiet(ui: &Ui, text: impl Into<String>) -> egui::RichText {
    desktop::text(desktop::Role::Label, text).color(ui.visuals().weak_text_color())
}

/// What a sheet is called, as the name is set.
pub fn titled(words: &str) -> RichText {
    RichText::new(words).font(FontId::new(15.0, desktop::Role::Instruction.font().family))
}

#[cfg(test)]
mod tests {
    use escapement_tickwave_egui::modal;

    use super::desktop;

    /// The button a dialog of the renderer's gives the class has the look of it.
    #[test]
    fn a_dialogs_main_button_stands_out() {
        assert_eq!(modal::PRIMARY, desktop::PRIMARY);
    }
}
