//! A capture converted as it opened, while it is shaped: the list under the view that describes
//! it, as the Open page's form does, and the bar under the toolbar that says what the conversion
//! found. The list and the view edit one shape: a channel's move and trim in its Time fields, its
//! name as typed, whether it is taken, and its row's place. The list's fields are what Save
//! converts the capture with.

use std::ops::Range;

use eframe::egui;
use escapement_tickwave_egui::view::format::model::Ratio;
use escapement_tickwave_egui::view::shape::held_keep;
use escapement_tickwave_egui::{Palette, ShapeChange, ShapeState};
use escapement_tickwave_import::capture::Described;
use escapement_tickwave_import::convert::{Found, Settings};

use crate::capture_words::{
    SELECT_FIRST, Unreadable, bad_time, capture_facts, channel_about, left_out, stored, ticks_of,
    time_of, took,
};
use crate::files::Kind;
use crate::lines::live;

/// The list's height until the reader drags it, and the least it takes.
const LIST_HEIGHT: f32 = 260.0;
const LIST_LEAST: f32 = 120.0;
/// The widths of a row's Name and Unit fields, and of a Time field.
const NAME_WIDTH: f32 = 160.0;
const UNIT_WIDTH: f32 = 64.0;
const TIME_WIDTH: f32 = 120.0;
/// Between the list's columns.
const GAP: f32 = 16.0;
/// The most a block aims for, in KiB, as the command line's `--block-kib` takes, and the zstd
/// levels it takes.
const MOST_BLOCK_KIB: u32 = 2048;
const LEVELS: std::ops::RangeInclusive<i32> = 1..=22;
/// A row's Time fields: what each shows, and what it is named for a screen reader before and
/// after the channel's name.
const TIMES: [(&str, &str, &str); 3] = [
    ("Moved by", "Move", "by"),
    ("Keep from", "Keep", "from"),
    ("Keep to", "Keep", "to"),
];

/// A channel the capture offers, and what the list says to do with it.
struct Row {
    /// The capture's own name for it.
    source: String,
    /// Its place among the recording's channels.
    channel: usize,
    analog: bool,
    /// Its place in the capture: "digital, 15,286 edges".
    about: String,
    take: bool,
    name: String,
    unit: String,
    /// Its Time fields are open under it.
    times_open: bool,
    /// Moved by, Keep from and Keep to as typed, and as the shape last wrote them: a field left
    /// with other text takes it.
    times: [String; 3],
    written: [String; 3],
    /// Which of them read as no time.
    unreadable: [bool; 3],
}

/// A capture while it is shaped: what it offered, the list's fields, the shape it and the view
/// edit, and what its conversion found.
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
    /// Each channel's move and kept span, which the view draws and the Time fields show.
    pub shape: ShapeState,
    /// Where each of the recording's channels' data lies, in its own ticks: what a trim keeps
    /// within. None for one this version can't read.
    spans: Vec<Option<Range<i64>>>,
    timebase: Ratio,
    /// What shaping last couldn't do, in the Open page's words, until it next does something.
    pub problem: Option<String>,
}

impl Shaping {
    /// `described` as the list shows it under `name`, every channel taken under its own name with
    /// the converter's defaults, as the first conversion took them; `found` what that conversion
    /// found: each analog channel's codes, the recording's size and the seconds it took.
    /// `channels` are the recording's channels' names, `spans` where each one's data lies, and
    /// `timebase` its ticks a second.
    pub fn new(
        kind: Kind,
        name: String,
        described: Described,
        found: (Found, u64, f64),
        channels: &[&str],
        spans: Vec<Option<Range<i64>>>,
        timebase: Ratio,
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
        let (codes, size, seconds) = found;
        // The first conversion takes every channel under its own name, in the capture's order.
        let rows = (described.channels.iter().enumerate())
            .map(|(i, c)| Row {
                source: c.name.clone(),
                channel: channels.iter().position(|&n| n == c.name).unwrap_or(i),
                analog: c.analog,
                about: channel_about(c.analog, c.count),
                take: true,
                name: c.name.clone(),
                unit: c.unit.clone().unwrap_or_default(),
                times_open: false,
                times: Default::default(),
                written: Default::default(),
                unreadable: [false; 3],
            })
            .collect();
        Self {
            name,
            facts,
            rows,
            left_out: left_out(&skipped),
            rate_missing: described.rate_missing,
            rate: String::new(),
            title: String::new(),
            level: defaults.level,
            block_kib: defaults.block_kib,
            meta: String::new(),
            took: took(size, seconds, false),
            stored: stored(&codes),
            shape: ShapeState::default(),
            spans,
            timebase,
            problem: None,
        }
    }

    /// Each channel under the name typed for it, where one is typed, as the view shows it.
    pub fn names(&self) -> Vec<(usize, String)> {
        (self.rows.iter())
            .filter(|r| !r.name.trim().is_empty())
            .map(|r| (r.channel, r.name.trim().to_owned()))
            .collect()
    }

    /// What the view changed of the shape: the Time fields show it, and the rows follow `order`,
    /// the recording's channels as the view orders them.
    pub fn follow(&mut self, change: ShapeChange, order: &[usize]) {
        if let ShapeChange::Reordered { .. } = change {
            let place = |c: usize| order.iter().position(|&o| o == c).unwrap_or(usize::MAX);
            // Each channel has one place, so no two rows tie.
            self.rows.sort_unstable_by_key(|r| place(r.channel));
        }
        self.write_times();
    }

    /// Every row's Time fields as the shape has it: a move of none and a kept span of all of it
    /// empty.
    fn write_times(&mut self) {
        let tb = self.timebase;
        for row in &mut self.rows {
            let d = self.shape.offset(row.channel);
            let keep = self.shape.keep(row.channel);
            row.written = [
                if d == 0 {
                    String::new()
                } else {
                    time_of(d, tb)
                },
                keep.as_ref()
                    .map_or_else(String::new, |k| time_of(k.start, tb)),
                keep.as_ref()
                    .map_or_else(String::new, |k| time_of(k.end, tb)),
            ];
            row.times = row.written.clone();
            row.unreadable = [false; 3];
        }
    }

    /// Row `r`'s Time fields into the shape: its move, and its kept span held inside its data and
    /// a tick long at least, an empty end its data's own. Where one reads as no time, the shape
    /// stays and the list says so.
    fn take_times(&mut self, r: usize) {
        let row = &mut self.rows[r];
        let read = row.times.each_ref().map(|t| ticks_of(t, self.timebase));
        row.unreadable = read.map(|t| t == Err(Unreadable));
        let [Ok(offset), Ok(from), Ok(to)] = read else {
            self.problem = Some(bad_time(&row.source));
            return;
        };
        self.problem = None;
        let c = row.channel;
        self.shape.set_offset(c, offset.unwrap_or(0));
        if let Some(span) = self.spans.get(c).cloned().flatten() {
            let keep = (from.is_some() || to.is_some())
                .then(|| from.unwrap_or(i64::MIN)..to.unwrap_or(i64::MAX));
            self.shape
                .set_keep(c, keep.and_then(|k| held_keep(k, span)));
        }
        self.write_times();
    }

    /// Trim to the selection: every channel keeps the span `selection` covers where the view draws
    /// it, held inside its data.
    pub fn trim_to(&mut self, selection: Option<Range<i64>>) {
        let Some(selection) = selection else {
            self.problem = Some(SELECT_FIRST.into());
            return;
        };
        self.problem = None;
        for (c, span) in self.spans.iter().enumerate() {
            let Some(span) = span.clone() else { continue };
            let d = self.shape.offset(c);
            let keep = selection.start.saturating_sub(d)..selection.end.saturating_sub(d);
            self.shape.set_keep(c, held_keep(keep, span));
        }
        self.write_times();
    }

    /// The bar under the toolbar: Trim to the selection, which trims to the view's `selection`,
    /// then what the conversion found, the recording's size and how long it took, and how each
    /// analog channel is stored.
    pub fn bar(&mut self, ui: &mut egui::Ui, selection: Option<Range<i64>>) {
        egui::Panel::top("capture bar")
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(ui.visuals().panel_fill)
                    .inner_margin(egui::Margin::symmetric(16, 6)),
            )
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    if ui.button("Trim to the selection").clicked() {
                        self.trim_to(selection);
                    }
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
    /// row a channel (Take, In the capture, Name, an analog channel's Unit, and Time, which opens
    /// the channel's move and trim under it), what the reader left out, the rate where the capture
    /// records none, Title, and Encoding's level, block size and metadata. Each channel whose
    /// Take changed, and whether it is taken now.
    pub fn list(&mut self, ui: &mut egui::Ui, palette: &Palette) -> Vec<(usize, bool)> {
        let mut taken = Vec::new();
        egui::Panel::bottom("capture list")
            .default_size(LIST_HEIGHT)
            .resizable(true)
            .size_range(LIST_LEAST..=(ui.available_height() - 120.0).max(LIST_LEAST))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("capture list")
                    .auto_shrink([false, false])
                    .show(ui, |ui| taken = self.fields(ui, palette));
            });
        taken
    }

    fn fields(&mut self, ui: &mut egui::Ui, palette: &Palette) -> Vec<(usize, bool)> {
        ui.label(egui::RichText::new(&self.name).strong());
        let facts = ui.add(egui::Label::new(&self.facts).wrap());
        live(ui, facts.id);
        let mut taken = self.take_all(ui);
        let widths = self.widths(ui, palette);
        // Every cell of a row as tall as a button, so each control sits on the row's middle and
        // a field fills its cell.
        let body = ui.text_style_height(&egui::TextStyle::Body);
        let height = (ui.spacing().interact_size.y).max(
            ui.text_style_height(&egui::TextStyle::Button) + 2.0 * ui.spacing().button_padding.y,
        );
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for (column, width) in ["Take", "In the capture", "Name", "Unit", "Time"]
                .into_iter()
                .zip(widths)
            {
                cell(ui, width, body, |ui| {
                    ui.label(egui::RichText::new(column).weak());
                });
            }
        });
        let mut take_times = None;
        for (r, row) in self.rows.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                cell(ui, widths[0], height, |ui| {
                    let take = ui.checkbox(&mut row.take, "");
                    let label = format!("Take {}", row.source);
                    take.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::CheckBox, true, row.take, &label)
                    });
                    if take.changed() {
                        taken.push((row.channel, row.take));
                    }
                });
                cell(ui, widths[1], height, |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(&row.source);
                    ui.label(figured(&row.about, ui, palette));
                });
                cell(ui, widths[2], height, |ui| {
                    let label = format!("Name for {}", row.source);
                    field(ui, &mut row.name, egui::vec2(widths[2], height), &label);
                });
                cell(ui, widths[3], height, |ui| {
                    if row.analog {
                        let label = format!("Unit for {}", row.source);
                        field(ui, &mut row.unit, egui::vec2(widths[3], height), &label);
                    }
                });
                cell(ui, widths[4], height, |ui| {
                    let words = if row.times_open {
                        "Time ▾"
                    } else {
                        "Time ▸"
                    };
                    let size = egui::vec2(widths[4], height);
                    let button = egui::Button::new(words).min_size(size);
                    let time = ui.add(button);
                    let label = format!("Time of {}", row.source);
                    let open = row.times_open;
                    ui.ctx().accesskit_node_builder(time.id, |node| {
                        node.set_label(label);
                        node.set_expanded(open);
                    });
                    if time.clicked() {
                        row.times_open = !row.times_open;
                    }
                });
            });
            if row.times_open {
                // In a line of its own under the row, so the columns keep their widths, as tall as
                // a row so each label sits beside its field's middle.
                let line = egui::vec2(ui.available_width(), height);
                let layout = egui::Layout::left_to_right(egui::Align::Center);
                ui.allocate_ui_with_layout(line, layout, |ui| {
                    ui.add_space(widths[0] + GAP);
                    for (k, (shown, before, after)) in TIMES.into_iter().enumerate() {
                        ui.label(shown);
                        let size = egui::vec2(TIME_WIDTH, height);
                        let edit =
                            ui.add_sized(size, egui::TextEdit::singleline(&mut row.times[k]));
                        let (label, unreadable) = (
                            format!("{before} {} {after}", row.source),
                            row.unreadable[k],
                        );
                        ui.ctx().accesskit_node_builder(edit.id, |node| {
                            node.set_label(label);
                            if unreadable {
                                node.set_invalid(egui::accesskit::Invalid::True);
                            }
                        });
                        if edit.lost_focus() && row.times != row.written {
                            take_times = Some(r);
                        }
                        ui.add_space(GAP - ui.spacing().item_spacing.x);
                    }
                });
            }
        }
        if let Some(r) = take_times {
            self.take_times(r);
        }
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
        taken
    }

    /// The columns' widths: Take's, In the capture's widest, Name's and Unit's fields', and Time's
    /// button as wide as its wider words.
    fn widths(&self, ui: &egui::Ui, palette: &Palette) -> [f32; 5] {
        let width = |job: egui::text::LayoutJob| ui.fonts_mut(|f| f.layout_job(job).size().x);
        let body = egui::TextStyle::Body.resolve(ui.style());
        let button = egui::TextStyle::Button.resolve(ui.style());
        let color = ui.visuals().text_color();
        let plain = |text: &str, font: &egui::FontId| {
            egui::text::LayoutJob::simple_singleline(text.into(), font.clone(), color)
        };
        let take = width(plain("Take", &body)).max(ui.spacing().icon_width);
        let capture = (self.rows.iter())
            .map(|r| width(plain(&r.source, &body)) + 6.0 + width(figured(&r.about, ui, palette)))
            .fold(width(plain("In the capture", &body)), f32::max);
        let time = width(plain("Time ▸", &button)).max(width(plain("Time ▾", &button)))
            + 2.0 * ui.spacing().button_padding.x;
        [take, capture, NAME_WIDTH, UNIT_WIDTH, time]
    }

    /// Take none while every channel is taken, else Take all: one button whose words swap, as
    /// wide as the wider of them so it keeps its place. The channels whose Take it changed.
    fn take_all(&mut self, ui: &mut egui::Ui) -> Vec<(usize, bool)> {
        let every = self.rows.iter().all(|r| r.take);
        let words = if every { "Take none" } else { "Take all" };
        let font = egui::TextStyle::Button.resolve(ui.style());
        let width = |text: &str| {
            let color = ui.visuals().text_color();
            ui.fonts_mut(|f| f.layout_no_wrap(text.into(), font.clone(), color).size().x)
        };
        let room = width("Take none").max(width("Take all")) + 2.0 * ui.spacing().button_padding.x;
        let mut changed = Vec::new();
        if ui
            .add(egui::Button::new(words).min_size(egui::vec2(room, 0.0)))
            .clicked()
        {
            for row in &mut self.rows {
                if row.take == every {
                    row.take = !every;
                    changed.push((row.channel, row.take));
                }
            }
        }
        changed
    }
}

/// A cell of the list's table, `width` wide whatever it holds.
fn cell(ui: &mut egui::Ui, width: f32, height: f32, add: impl FnOnce(&mut egui::Ui)) {
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(egui::vec2(width, height), layout, |ui| {
        ui.set_min_size(egui::vec2(width, height));
        add(ui);
    });
}

/// A text field `size` large, named `label` for a screen reader.
fn field(ui: &mut egui::Ui, text: &mut String, size: egui::Vec2, label: &str) {
    let edit = ui.add_sized(size, egui::TextEdit::singleline(text));
    named(ui, &edit, label);
}

/// `response`'s widget named `label` for a screen reader: the words of the label beside it, or
/// over its column.
fn named(ui: &egui::Ui, response: &egui::Response, label: &str) {
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_label(label));
}

/// `text` quiet, its figures in the figures font, so a column of counts lines up. Each part sits
/// on the line's middle: the figures font stands taller than the words', and at the line's foot
/// its figures would sit below them.
pub(crate) fn figured(text: &str, ui: &egui::Ui, palette: &Palette) -> egui::text::LayoutJob {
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
        let format = egui::TextFormat {
            valign: egui::Align::Center,
            ..egui::TextFormat::simple(font, color)
        };
        job.append(&rest[..end], 0.0, format);
        rest = &rest[end..];
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A channel's place in the capture: its figures stand on the line its words stand on, in the
    /// desktop face's fonts.
    #[test]
    fn the_figures_stand_on_the_words_line() {
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        let palette = Palette::from(&escapement_tickwave_desktop::DAY);
        let out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let job = figured("digital, 15,286 edges", ui, &palette);
            let galley = ui.fonts_mut(|f| f.layout_job(job));
            let glyphs = galley.rows[0]
                .glyphs
                .iter()
                .filter(|g| g.chr.is_alphanumeric());
            let (figures, words): (Vec<&egui::epaint::text::Glyph>, Vec<_>) =
                glyphs.partition(|g| g.chr.is_ascii_digit());
            assert_eq!((figures.len(), words.len()), (5, 12));
            let line = words[0].pos.y;
            for g in figures.iter().chain(&words) {
                assert!(
                    (g.pos.y - line).abs() <= 0.5,
                    "{:?} at {} on {line}",
                    g.chr,
                    g.pos.y
                );
            }
        });
        out.drop_without_applying_deltas();
    }
}
