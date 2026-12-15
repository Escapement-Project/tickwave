//! A capture converted as it opened, while it is shaped: the list under the view that describes
//! it, as the Open page's form does, and the bar under the toolbar that says what the conversion
//! found. The list and the view edit one shape: a channel's move and trim in its Time fields, its
//! name as typed, whether it is taken, and its row's place. The list's fields are what Save
//! converts the capture with.

use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;
use escapement_tickwave_desktop::{Pending, Stopped};
use escapement_tickwave_egui::view::format::model::Ratio;
use escapement_tickwave_egui::view::shape::held_keep;
use escapement_tickwave_egui::{Palette, ShapeChange, ShapeState};
use escapement_tickwave_import::capture::Described;
use escapement_tickwave_import::convert::{Found, Settings};

use crate::capture::Capture;
use crate::capture_words::{
    SELECT_FIRST, Unreadable, bad_time, capture_facts, channel_about, left_out, meta_of, stored,
    taken_problem, ticks_of, time_of, took,
};
use crate::carry::Kept;
use crate::convert::{Converting, Progress};
use crate::files::Kind;
use crate::lines::live;
use crate::save::{Carry, Chosen, Origin, Written};
use crate::source::filename;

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
    /// The unit the capture gives it, where it gives one.
    own_unit: String,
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
    /// The recording's name, `<stem>.tickwave`, which Save offers.
    pub recording: String,
    /// The capture's reader and files, which Save converts again.
    origin: Arc<Origin>,
    /// What the first conversion took: Save with the list as it left it writes what it wrote.
    first: Chosen,
    /// Where the last Save wrote, which the next offers.
    pub last: Option<PathBuf>,
    saving: Option<Saving>,
}

/// What a capture's first conversion gives its list.
pub struct First {
    pub kind: Kind,
    /// The capture as the list's heading names it.
    pub name: String,
    /// The recording's name, `<stem>.tickwave`.
    pub recording: String,
    pub described: Described,
    /// Each analog channel's codes, the recording's size and the seconds the conversion took.
    pub found: (Found, u64, f64),
    pub origin: Arc<Origin>,
}

/// A Save under way: how far its conversion has got, and what it gives.
struct Saving {
    /// Stops the conversion when Cancel drops it.
    converting: Converting,
    /// Save copies the first conversion's recording, which has no passes to count.
    copying: bool,
    destination: PathBuf,
    result: Pending<Result<Written, String>>,
}

/// What was pressed on the capture bar: Save and Save with its sidecar ask where; Shape again
/// puts the saved recording away for the capture. The bar acts on the rest itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressed {
    Save,
    SaveWithSidecar,
    Cancel,
    Trim,
    ShapeAgain,
}

/// What Save's place on the capture bar holds.
enum Place<'a> {
    /// Save, with the recording's name.
    Save(&'a str),
    Cancel,
    ShapeAgain,
}

/// What the capture bar says after its controls.
enum Line<'a> {
    /// What the conversion found: its size and time, and how the analog channels are stored;
    /// after a Save, what it says of the notes and decoders it carried.
    Facts(&'a str, &'a str, Option<&'a str>),
    /// How far a Save has got.
    Saving(String),
}

/// How long the window's close waits for a cancelled Save's worker to stop.
const STOP_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// A recording Save wrote from a capture, while the capture it came from waits to be shaped again,
/// and what its conversion found.
pub struct Saved {
    pub again: Box<Capture>,
    pub took: String,
    pub stored: String,
    /// What Save says of the notes and decoders it carried, where it carried any.
    pub carried: Option<String>,
}

impl Shaping {
    /// What `first` described as the list shows it, every channel taken under its own name with
    /// the converter's defaults, as the first conversion took them, with what that conversion
    /// found. `channels` are the recording's channels' names, `spans` where each one's data lies,
    /// and `timebase` its ticks a second.
    pub fn new(
        first: First,
        channels: &[&str],
        spans: Vec<Option<Range<i64>>>,
        timebase: Ratio,
    ) -> Self {
        let First {
            kind,
            name,
            recording,
            described,
            found,
            origin,
        } = first;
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
                own_unit: c.unit.clone().unwrap_or_default(),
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
            recording,
            origin,
            first: Chosen::first(&described),
            last: None,
            saving: None,
        }
    }

    /// What Save converts the capture with, or what is wrong with the list, as the Open page's
    /// Save checks it: the channels taken in the list's order under their names as typed, a unit
    /// typed where it isn't the capture's, the rate, the title and metadata, the encoding, and
    /// each taken channel's move and trim as its Time fields write them, in the recording's order.
    pub fn chosen(&self) -> Result<Chosen, String> {
        let taken: Vec<&Row> = self.rows.iter().filter(|r| r.take).collect();
        let channels: Vec<(String, String)> = (taken.iter())
            .map(|r| (r.source.clone(), r.name.trim().to_owned()))
            .collect();
        if let Some(problem) = taken_problem(&channels) {
            return Err(problem);
        }
        let meta = meta_of(&self.meta)?;
        let units = (taken.iter().zip(&channels))
            .filter(|(r, _)| r.analog)
            .filter_map(|(r, (_, to))| {
                let u = r.unit.trim();
                (!u.is_empty() && u != r.own_unit).then(|| (to.clone(), u.to_owned()))
            })
            .collect();
        let (mut offsets, mut keeps) = (Vec::new(), Vec::new());
        let tb = self.timebase;
        for c in 0..self.spans.len() {
            let Some(i) = taken.iter().position(|r| r.channel == c) else {
                continue;
            };
            let name = &channels[i].1;
            let d = self.shape.offset(c);
            if d != 0 {
                offsets.push((name.clone(), time_of(d, tb)));
            }
            if let Some(k) = self.shape.keep(c) {
                keeps.push((
                    name.clone(),
                    Some(time_of(k.start, tb)),
                    Some(time_of(k.end, tb)),
                ));
            }
        }
        let text = |t: &str| Some(t.trim().to_owned()).filter(|t| !t.is_empty());
        Ok(Chosen {
            channels,
            rate: self.rate_missing.then(|| text(&self.rate)).flatten(),
            title: text(&self.title),
            meta,
            level: self.level,
            block_kib: self.block_kib,
            units,
            offsets,
            keeps,
        })
    }

    /// The list or the view differs from what the first conversion took, or can't be saved as it
    /// stands: what a Save would write isn't the capture as converted.
    pub fn changed(&self) -> bool {
        self.chosen().as_ref() != Ok(&self.first)
    }

    /// Each channel `chosen` takes as Save keeps it, by its name in the capture: its new name,
    /// its move, and the part of its data kept, all in the capture's ticks.
    pub fn kept(&self, chosen: &Chosen) -> Vec<(String, Kept)> {
        (chosen.channels.iter())
            .filter_map(|(source, name)| {
                let c = self.rows.iter().find(|r| r.source == *source)?.channel;
                let span = self.spans.get(c).cloned().flatten().unwrap_or(0..0);
                let keep = self.shape.keep(c);
                Some((
                    source.clone(),
                    Kept {
                        name: name.clone(),
                        moved: self.shape.offset(c),
                        from: keep.as_ref().map_or(span.start, |k| k.start),
                        to: keep.map_or(span.end, |k| k.end),
                    },
                ))
            })
            .collect()
    }

    /// Starts a Save of `chosen` to `destination` on a worker, counting its passes with
    /// `progress`, with what `carry` carries of the capture's notes and decoders: a copy of the
    /// first conversion's recording, read from `first`, where `chosen` is what that conversion
    /// took.
    pub fn save(
        &mut self,
        ctx: &egui::Context,
        chosen: Chosen,
        carry: Option<Carry>,
        first: Option<std::fs::File>,
        destination: PathBuf,
        progress: Arc<Progress>,
    ) {
        let first = (first.filter(|_| chosen == self.first))
            .map(|f| (f, self.took.clone(), self.stored.clone()));
        let copying = first.is_some();
        let plan = crate::save::Plan {
            origin: Arc::clone(&self.origin),
            chosen,
            first,
            carry,
            destination: destination.clone(),
        };
        let (worker, worker_ctx) = (Arc::clone(&progress), ctx.clone());
        let started = Pending::cancellable(ctx, "tickwave save", move |cancelled| {
            crate::save::save(&worker_ctx, plan, &worker, cancelled)
        });
        match started {
            Ok(result) => {
                self.problem = None;
                self.saving = Some(Saving {
                    converting: Converting(progress),
                    copying,
                    destination,
                    result,
                });
            }
            Err(why) => self.problem = Some(format!("Could not start the save: {why}")),
        }
    }

    /// What the Save under way gave, once it has: the recording it wrote, opened, or why not.
    /// Where it wrote is where the next Save offers.
    pub fn poll_save(&mut self) -> Option<Result<Written, String>> {
        let done = self.saving.as_ref()?.result.poll()?;
        let saving = self.saving.take()?;
        match done {
            Ok(Ok(written)) => {
                self.last = Some(saving.destination);
                Some(Ok(written))
            }
            Ok(Err(why)) => Some(Err(why)),
            Err(Stopped) => Some(Err(format!(
                "Could not save {}: the save stopped",
                filename(&saving.destination)
            ))),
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

    /// The bar under the toolbar: Save, Cancel in its place while it runs; its ▾, which holds
    /// Save with its sidecar, enabled where Save `carries` a sidecar to bundle; Trim to the
    /// selection, which trims to the view's `selection`; then what the conversion found, the
    /// recording's size and how long it took, and how each analog channel is stored, or while
    /// Save runs, how far it has got. What was pressed.
    pub fn bar(
        &mut self,
        ui: &mut egui::Ui,
        selection: Option<Range<i64>>,
        carries: bool,
    ) -> Option<Pressed> {
        let idle = self.saving.is_none();
        let place = match idle {
            true => Place::Save(&self.recording),
            false => Place::Cancel,
        };
        let line = match &self.saving {
            None => Line::Facts(&self.took, &self.stored, None),
            Some(saving) if saving.copying => {
                Line::Saving(format!("Saving {}", filename(&saving.destination)))
            }
            Some(saving) => Line::Saving(saving.converting.0.line()),
        };
        let pressed = bar(ui, &self.recording, place, idle && carries, idle, line);
        match pressed {
            Some(Pressed::Cancel) => self.saving = None,
            Some(Pressed::Trim) => self.trim_to(selection),
            _ => {}
        }
        pressed
    }

    /// The capture as the list's heading names it.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// A Save is under way.
    pub fn saving(&self) -> bool {
        self.saving.is_some()
    }

    /// Cancels a Save under way and waits, a few seconds at most, for its worker to stop, so
    /// its partial file goes before the process does.
    pub fn stop_save(&mut self) {
        let Some(saving) = self.saving.take() else {
            return;
        };
        saving.result.cancel();
        saving.converting.0.cancel();
        let waited = std::time::Instant::now();
        while saving.result.poll().is_none() && waited.elapsed() < STOP_WAIT {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// The list under the view: the capture's name and what it offers, Take none or Take all, a
    /// row a channel (Take, In the capture, Name, an analog channel's Unit, and Time, which opens
    /// the channel's move and trim under it), what the reader left out, the rate where the capture
    /// records none, Title, and Encoding's level, block size and metadata. Each channel whose
    /// Take changed, and whether it is taken now.
    pub fn list(&mut self, ui: &mut egui::Ui, palette: &Palette) -> Vec<(usize, bool)> {
        let mut taken = Vec::new();
        let idle = self.saving.is_none();
        egui::Panel::bottom("capture list")
            .default_size(LIST_HEIGHT)
            .resizable(true)
            .size_range(LIST_LEAST..=(ui.available_height() - 120.0).max(LIST_LEAST))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("capture list")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        // While Save runs it converts what the list said when it was pressed.
                        ui.add_enabled_ui(idle, |ui| taken = self.fields(ui, palette));
                    });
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

/// The list set as a test asks, as a reader's typing and ticking would set it.
#[cfg(test)]
impl Shaping {
    /// Each `[name in the capture, name]` of `channels` taken under its name, in that order; the
    /// rest not taken, after them.
    pub fn take_as(&mut self, channels: &[(String, String)]) {
        let place = |r: &Row| channels.iter().position(|(c, _)| *c == r.source);
        self.rows.sort_by_key(|r| place(r).unwrap_or(usize::MAX));
        for row in &mut self.rows {
            row.take = place(row).is_some();
            if let Some(i) = place(row) {
                row.name = channels[i].1.clone();
            }
        }
    }

    /// The unit typed for the channel named `name`.
    pub fn unit_as(&mut self, name: &str, unit: &str) {
        if let Some(row) = self.rows.iter_mut().find(|r| r.name == name) {
            row.unit = unit.into();
        }
    }

    /// The rate, the title, the metadata field's text and the encoding, as typed.
    pub fn fields_as(&mut self, rate: &str, title: &str, meta: &str, level: i32, block_kib: u32) {
        self.rate = rate.into();
        self.title = title.into();
        self.meta = meta.into();
        self.level = level;
        self.block_kib = block_kib;
    }

    /// The recording's channel the row named `name` stands for, and where its data lies.
    pub fn channel_named(&self, name: &str) -> Option<(usize, Range<i64>)> {
        let row = self.rows.iter().find(|r| r.name == name)?;
        Some((row.channel, self.spans.get(row.channel)?.clone()?))
    }
}

impl Saved {
    /// The bar under the toolbar once Save has written the recording, laid out as the shaped
    /// capture's: Shape again in Save's place, the ▾ and Trim to the selection held there
    /// disabled, then what the Save's conversion found. Whether Shape again was pressed.
    pub fn bar(&self, ui: &mut egui::Ui) -> Option<Pressed> {
        let recording = (self.again.shaping.as_ref()).map_or("", |s| s.recording.as_str());
        let line = Line::Facts(&self.took, &self.stored, self.carried.as_deref());
        bar(ui, recording, Place::ShapeAgain, false, false, line)
    }
}

/// The capture bar under the toolbar, as wide a place for Save as its widest words, Save
/// `recording`, Cancel and Shape again need, so each stands where the others did; Save with its
/// sidecar enabled where `bundle`, and Trim to the selection where `trim`.
fn bar(
    ui: &mut egui::Ui,
    recording: &str,
    place: Place,
    bundle: bool,
    trim: bool,
    line: Line,
) -> Option<Pressed> {
    let mut pressed = None;
    let font = egui::TextStyle::Button.resolve(ui.style());
    let color = ui.visuals().text_color();
    let widest = [
        format!("Save {recording}"),
        "Cancel".into(),
        "Shape again".into(),
    ]
    .into_iter()
    .map(|w| ui.fonts_mut(|f| f.layout_no_wrap(w, font.clone(), color).size().x))
    .fold(0.0, f32::max);
    let width = widest + 2.0 * ui.spacing().button_padding.x;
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
                let (words, says) = match place {
                    Place::Save(name) => (format!("Save {name}"), Pressed::Save),
                    Place::Cancel => ("Cancel".into(), Pressed::Cancel),
                    Place::ShapeAgain => ("Shape again".into(), Pressed::ShapeAgain),
                };
                let button = egui::Button::new(words).min_size(egui::vec2(width, 0.0));
                if ui.add(button).clicked() {
                    pressed = Some(says);
                }
                // Beside Save, as the toolbar's ▾ stands beside Open….
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.x = ui.spacing().button_padding.x;
                    ui.menu_button("▾", |ui| {
                        let item = egui::Button::new("Save with its sidecar");
                        if ui.add_enabled(bundle, item).clicked() {
                            pressed = Some(Pressed::SaveWithSidecar);
                        }
                    })
                    .response
                    .on_hover_text("More ways to save");
                });
                let button = egui::Button::new("Trim to the selection");
                if ui.add_enabled(trim, button).clicked() {
                    pressed = Some(Pressed::Trim);
                }
                match line {
                    Line::Facts(took, stored, carried) => {
                        for said in [took, stored, carried.unwrap_or_default()] {
                            if !said.is_empty() {
                                let line = ui.label(said);
                                live(ui, line.id);
                            }
                        }
                    }
                    Line::Saving(said) => {
                        let line = ui.label(said);
                        live(ui, line.id);
                    }
                }
            });
        });
    pressed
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
