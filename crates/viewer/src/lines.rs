//! What words take across, what a screen reader reads of them, and what the keys bring in sight.

use eframe::egui;

/// What a figure reads where there is none.
pub const NONE: &str = "\u{2013}";

/// `response`'s widget named `label` for a screen reader: the words of the label beside it, or
/// over its column.
pub fn named(ui: &egui::Ui, response: &egui::Response, label: &str) {
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_label(label));
}

/// `text`'s width in `font`.
pub fn text_width(ui: &egui::Ui, text: &str, font: &egui::FontId) -> f32 {
    let color = ui.visuals().text_color();
    ui.fonts_mut(|f| f.layout_no_wrap(text.into(), font.clone(), color).size().x)
}

/// A screen reader reads `id`'s widget out as it changes.
pub fn live(ui: &egui::Ui, id: egui::Id) {
    ui.ctx().accesskit_node_builder(id, |node| {
        node.set_live(egui::accesskit::Live::Polite);
    });
}

/// `response`'s widget, scrolled into sight as the keys come to it.
pub fn in_sight(response: egui::Response) -> egui::Response {
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    response
}
