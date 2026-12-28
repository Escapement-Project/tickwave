//! A line of words, and figures in the figures font, read out as one text.

use eframe::egui::{self, TextFormat, text::LayoutJob};
use escapement_tickwave_egui::Palette;

/// What a figure reads before it is read.
pub const WAITING: &str = "…";
/// What a figure reads where there is none.
pub const NONE: &str = "\u{2013}";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    Words(String),
    Figures(String),
}

impl Part {
    pub fn text(&self) -> &str {
        match self {
            Part::Words(t) | Part::Figures(t) => t,
        }
    }
}

pub fn words(text: impl Into<String>) -> Part {
    Part::Words(text.into())
}

pub fn figures(text: impl Into<String>) -> Part {
    Part::Figures(text.into())
}

/// A line of parts, a space between each.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line(pub Vec<Part>);

impl Line {
    /// As plain text.
    pub fn text(&self) -> String {
        let parts: Vec<&str> = self.0.iter().map(Part::text).collect();
        parts.join(" ")
    }

    fn job(&self, ui: &egui::Ui, palette: &Palette) -> LayoutJob {
        let color = ui.visuals().text_color();
        let body = egui::TextStyle::Body.resolve(ui.style());
        let format = |font| TextFormat {
            valign: egui::Align::Center,
            ..TextFormat::simple(font, color)
        };
        let mut job = LayoutJob::default();
        for (i, part) in self.0.iter().enumerate() {
            if i > 0 {
                job.append(" ", 0.0, format(body.clone()));
            }
            let font = match part {
                Part::Words(_) => &body,
                Part::Figures(_) => &palette.figures,
            };
            job.append(part.text(), 0.0, format(font.clone()));
        }
        job
    }

    /// Shows it as one label on one row, a polite live region.
    pub fn show(&self, ui: &mut egui::Ui, palette: &Palette) -> egui::Response {
        let label = egui::Label::new(self.job(ui, palette)).extend();
        let response = ui.add(label);
        live(ui, response.id);
        response
    }
}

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
