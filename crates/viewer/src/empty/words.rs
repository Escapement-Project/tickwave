//! How the words of the place to drop a capture on are set: each line about its middle.

use std::sync::Arc;

use eframe::egui::accesskit;
use eframe::egui::{Align, FontId, Galley, Label, RichText, Ui, WidgetInfo, WidgetText};
use escapement_tickwave_desktop::Role;
use escapement_tickwave_egui::Palette;

/// The most they take across.
pub const WIDE: f32 = 510.0;

pub fn title(ui: &Ui, p: &Palette, words: &str, wide: f32) -> Arc<Galley> {
    let font = FontId::new(28.0, Role::Title.font().family);
    set(ui, RichText::new(words).font(font).color(p.ink), wide)
}

/// What asks the reader for something.
pub fn asks(ui: &Ui, p: &Palette, words: &str, wide: f32) -> Arc<Galley> {
    let font = FontId::new(20.0, Role::Title.font().family);
    set(ui, RichText::new(words).font(font).color(p.ink), wide)
}

/// Adds a `title` as what heads the rest.
pub fn heads(ui: &mut Ui, title: Arc<Galley>) {
    let words = title.text().to_owned();
    ui.add(Label::new(title))
        .widget_info(|| WidgetInfo::labeled(accesskit::Role::Heading, true, &words));
}

pub fn quiet(ui: &Ui, p: &Palette, words: &str, wide: f32) -> Arc<Galley> {
    set(ui, RichText::new(words).size(15.0).color(p.ink_2), wide)
}

/// `text` about the middle of `wide`.
pub fn set(ui: &Ui, text: RichText, wide: f32) -> Arc<Galley> {
    let text = WidgetText::from(text);
    let job = text.into_layout_job(ui.style(), Role::Body.font().into(), Align::Center);
    let mut job = Arc::unwrap_or_clone(job);
    job.halign = Align::Center;
    job.wrap.max_width = wide;
    ui.fonts_mut(|f| f.layout_job(job))
}
