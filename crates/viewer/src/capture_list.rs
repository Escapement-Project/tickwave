//! A capture converted as it opened, while it is shaped: the list under the view that describes
//! it, as the Open page's form does, and the bar under the toolbar that says what the conversion
//! found. The list's fields are what Save converts the capture with.

use eframe::egui;
use escapement_tickwave_egui::Palette;
use escapement_tickwave_import::capture::Described;
use escapement_tickwave_import::convert::{Found, Settings};

use crate::capture_words::{capture_facts, channel_about, left_out, stored, took};
use crate::files::Kind;
use crate::lines::live;

/// The list's height until the reader drags it, and the least it takes.
const LIST_HEIGHT: f32 = 260.0;
const LIST_LEAST: f32 = 120.0;
/// The widths of a row's Name and Unit fields.
const NAME_WIDTH: f32 = 160.0;
const UNIT_WIDTH: f32 = 64.0;
/// The most a block aims for, in KiB, as the command line's `--block-kib` takes, and the zstd
/// levels it takes.
const MOST_BLOCK_KIB: u32 = 2048;
const LEVELS: std::ops::RangeInclusive<i32> = 1..=22;

/// A channel the capture offers, and what the list says to do with it.
struct Row {
    /// The capture's own name for it.
    source: String,
    analog: bool,
    /// Its place in the capture: "digital, 15,286 edges".
    about: String,
    take: bool,
    name: String,
    unit: String,
}

/// A capture while it is shaped: what it offered, the list's fields, and what its conversion
/// found.
pub struct Shaping {
    /// The capture as the list's heading names it.
    name: String,
    /// What it is and offers, and which analog channels have no unit.
    facts: String,
    rows: Vec<Row>,
    /// What the reader left out, and why; empty where it left nothing.
    left_out: String,
    /// A Saleae export of version 0 records no sample rate: the list offers a field for it.
    rate_missing: bool,
    rate: String,
    title: String,
    level: i32,
    block_kib: u32,
    meta: String,
    /// The recording's size and the seconds its conversion took, and how each analog channel is
    /// stored.
    took: String,
    stored: String,
}

impl Shaping {
    /// `described` as the list shows it under `name`, every channel taken under its own name with
    /// the converter's defaults, as the first conversion took them; `codes`, `size` and `seconds`
    /// what that conversion found.
    pub fn new(
        kind: Kind,
        name: String,
        described: Described,
        codes: Found,
        size: u64,
        seconds: f64,
    ) -> Self {
        // A unit the capture gives empty, as a sigrok session's analog channels' are, is none.
        let unitless: Vec<&str> = (described.channels.iter())
            .filter(|c| c.analog && c.unit.as_deref().is_none_or(str::is_empty))
            .map(|c| c.name.as_str())
            .collect();
        let facts = capture_facts(kind, described.channels.len(), &unitless);
        let skipped: Vec<(String, String)> = (described.skipped.iter())
            .map(|s| (s.name.clone(), s.reason.clone()))
            .collect();
        let defaults = Settings::default();
        Self {
            name,
            facts,
            rows: (described.channels.iter())
                .map(|c| Row {
                    source: c.name.clone(),
                    analog: c.analog,
                    about: channel_about(c.analog, c.count),
                    take: true,
                    name: c.name.clone(),
                    unit: c.unit.clone().unwrap_or_default(),
                })
                .collect(),
            left_out: left_out(&skipped),
            rate_missing: described.rate_missing,
            rate: String::new(),
            title: String::new(),
            level: defaults.level,
            block_kib: defaults.block_kib,
            meta: String::new(),
            took: took(size, seconds, false),
            stored: stored(&codes),
        }
    }

    /// What the conversion found, under the toolbar: the recording's size and how long it took,
    /// and how each analog channel is stored.
    pub fn bar(&self, ui: &mut egui::Ui) {
        egui::Panel::top("capture bar")
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(ui.visuals().panel_fill)
                    .inner_margin(egui::Margin::symmetric(16, 6)),
            )
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    for said in [&self.took, &self.stored] {
                        if !said.is_empty() {
                            let line = ui.label(said.as_str());
                            live(ui, line.id);
                        }
                    }
                });
            });
    }

    /// The list under the view: the capture's name and what it offers, Take none or Take all, a
    /// row a channel (Take, In the capture, Name, and an analog channel's Unit), what the reader
    /// left out, the rate where the capture records none, Title, and Encoding's level, block size
    /// and metadata.
    pub fn list(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        egui::Panel::bottom("capture list")
            .default_size(LIST_HEIGHT)
            .resizable(true)
            .size_range(LIST_LEAST..=(ui.available_height() - 120.0).max(LIST_LEAST))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("capture list")
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.fields(ui, palette));
            });
    }

    fn fields(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        ui.label(egui::RichText::new(&self.name).strong());
        let facts = ui.add(egui::Label::new(&self.facts).wrap());
        live(ui, facts.id);
        self.take_all(ui);
        egui::Grid::new("capture channels")
            .num_columns(4)
            .spacing([16.0, 4.0])
            .show(ui, |ui| {
                for column in ["Take", "In the capture", "Name", "Unit"] {
                    ui.label(egui::RichText::new(column).weak());
                }
                ui.end_row();
                for row in &mut self.rows {
                    let take = ui.checkbox(&mut row.take, "");
                    let label = format!("Take {}", row.source);
                    take.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::CheckBox, true, row.take, &label)
                    });
                    ui.horizontal(|ui| {
                        ui.label(&row.source);
                        ui.label(figured(&row.about, ui, palette));
                    });
                    field(
                        ui,
                        &mut row.name,
                        NAME_WIDTH,
                        &format!("Name for {}", row.source),
                    );
                    if row.analog {
                        field(
                            ui,
                            &mut row.unit,
                            UNIT_WIDTH,
                            &format!("Unit for {}", row.source),
                        );
                    } else {
                        ui.label("");
                    }
                    ui.end_row();
                }
            });
        if !self.left_out.is_empty() {
            let left = ui.add(egui::Label::new(egui::RichText::new(&self.left_out).weak()).wrap());
            live(ui, left.id);
        }
        if self.rate_missing {
            ui.add_space(8.0);
            ui.label("Sample rate");
            let rate = ui.add(
                egui::TextEdit::singleline(&mut self.rate)
                    .hint_text("from the edges")
                    .desired_width(NAME_WIDTH),
            );
            named(ui, &rate, "Sample rate");
            ui.label(
                egui::RichText::new(
                    "This export doesn't record its digital channels' sample rate. Leave it \
                     empty to infer it from the edges, or give the rate the capture ran at, \
                     such as 50M.",
                )
                .weak(),
            );
        }
        ui.add_space(8.0);
        ui.label("Title");
        let title = ui.add(egui::TextEdit::singleline(&mut self.title).desired_width(320.0));
        named(ui, &title, "Title");
        egui::CollapsingHeader::new("Encoding")
            .id_salt("capture encoding")
            .show(ui, |ui| {
                ui.label("zstd level");
                let level = ui.add(egui::DragValue::new(&mut self.level).range(LEVELS));
                named(ui, &level, "zstd level");
                ui.label("Block size, in KiB");
                let block =
                    ui.add(egui::DragValue::new(&mut self.block_kib).range(1..=MOST_BLOCK_KIB));
                named(ui, &block, "Block size, in KiB");
                ui.label("Metadata, one key = value a line");
                let meta = ui.add(
                    egui::TextEdit::multiline(&mut self.meta)
                        .hint_text("firmware = verge")
                        .desired_rows(3)
                        .desired_width(320.0),
                );
                named(ui, &meta, "Metadata, one key = value a line");
            });
    }

    /// Take none while every channel is taken, else Take all: one button whose words swap, as
    /// wide as the wider of them so it keeps its place.
    fn take_all(&mut self, ui: &mut egui::Ui) {
        let every = self.rows.iter().all(|r| r.take);
        let words = if every { "Take none" } else { "Take all" };
        let font = egui::TextStyle::Button.resolve(ui.style());
        let width = |text: &str| {
            let color = ui.visuals().text_color();
            ui.fonts_mut(|f| f.layout_no_wrap(text.into(), font.clone(), color).size().x)
        };
        let room = width("Take none").max(width("Take all")) + 2.0 * ui.spacing().button_padding.x;
        if ui
            .add(egui::Button::new(words).min_size(egui::vec2(room, 0.0)))
            .clicked()
        {
            for row in &mut self.rows {
                row.take = !every;
            }
        }
    }
}

/// A text field `width` wide, named `label` for a screen reader.
fn field(ui: &mut egui::Ui, text: &mut String, width: f32, label: &str) {
    let size = egui::vec2(width, ui.spacing().interact_size.y);
    let edit = ui.add_sized(size, egui::TextEdit::singleline(text));
    named(ui, &edit, label);
}

/// `response`'s widget named `label` for a screen reader: the words of the label beside it, or
/// over its column.
fn named(ui: &egui::Ui, response: &egui::Response, label: &str) {
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_label(label));
}

/// `text` quiet, its figures in the figures font, so a column of counts lines up.
fn figured(text: &str, ui: &egui::Ui, palette: &Palette) -> egui::text::LayoutJob {
    let body = egui::TextStyle::Body.resolve(ui.style());
    let color = ui.visuals().weak_text_color();
    let mut job = egui::text::LayoutJob::default();
    let mut rest = text;
    while !rest.is_empty() {
        let figure = |c: char| c.is_ascii_digit() || c == ',';
        let first_figure = rest.chars().next().is_some_and(|c| c.is_ascii_digit());
        let end = match first_figure {
            true => rest.find(|c: char| !figure(c)).unwrap_or(rest.len()),
            false => rest
                .find(|c: char| c.is_ascii_digit())
                .unwrap_or(rest.len()),
        };
        let font = if first_figure {
            palette.figures.clone()
        } else {
            body.clone()
        };
        job.append(&rest[..end], 0.0, egui::TextFormat::simple(font, color));
        rest = &rest[end..];
    }
    job
}
