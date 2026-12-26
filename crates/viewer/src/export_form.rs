//! View → Export…'s form, which writes what the view shows as a VCD or a sigrok session file: the
//! web view's form, in its words (web/src/elements/export.ts).

use std::io::{self, BufWriter, Write};
use std::ops::{ControlFlow, Range};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use eframe::egui;
use escapement_tickwave_desktop::{self as desktop, Pending, Role, Stopped};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::view::Bytes;
use escapement_tickwave_egui::view::readouts::format_bytes;
use escapement_tickwave_files::{Staged, same_file};
use escapement_tickwave_import::export_vcd::{self, Error, Wrote};
use escapement_tickwave_import::input::Input;
use escapement_tickwave_import::{export_sr, saleae::SampleRate};

use crate::capture_list::{STOP_WAIT, named, text_width};
use crate::lines;
use crate::source::{Source, filename};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Vcd,
    Sr,
}

impl Format {
    fn words(self) -> &'static str {
        match self {
            Self::Vcd => "VCD",
            Self::Sr => "sigrok session (.sr)",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Vcd => "vcd",
            Self::Sr => "sr",
        }
    }
}

/// What to write.
#[derive(Clone)]
struct Asked {
    source: Source,
    format: Format,
    /// By the recording's names, from the top.
    channels: Vec<String>,
    /// None for the whole recording.
    window: Option<Range<i64>>,
    rate: Option<SampleRate>,
}

/// Why nothing was written, and where the exact rate took too much, one that would do.
struct Refused {
    why: String,
    rate: Option<String>,
}

impl Refused {
    fn of(why: impl std::fmt::Display) -> Self {
        Self {
            why: why.to_string(),
            rate: None,
        }
    }
}

/// An export under way, stopped once this is dropped.
struct Writing {
    percent: Arc<AtomicU8>,
    /// What to say of the file.
    result: Pending<Result<Vec<String>, Refused>>,
}

pub struct Form {
    asked: Asked,
    hidden: usize,
    spans: Vec<(&'static str, Option<Range<i64>>)>,
    span: usize,
    rate: String,
    writing: Option<Writing>,
    /// What came of the last export, a line each, and whether it wrote its file.
    said: Vec<String>,
    saved: bool,
    /// The control that takes the focus as the form is next drawn.
    focus: Option<Control>,
    /// The menu's button, which takes the focus once the form has closed.
    opener: egui::Id,
    closed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Control {
    Format,
    Cancel,
    Export,
}

/// The form's widest, its room at the window's sides, and how far down its top is, as the decoder
/// dialog's are.
const WIDTH: f32 = 480.0;
const GUTTER: f32 = 16.0;
const TOP: f32 = 0.08;
const CONTROL_WIDTH: f32 = 280.0;

impl Form {
    pub fn new(
        source: Source,
        channels: Vec<String>,
        hidden: usize,
        screen: Option<Range<i64>>,
        selection: Option<Range<i64>>,
        opener: egui::Id,
    ) -> Self {
        let selected = selection.is_some();
        let mut spans = vec![("The whole recording", None)];
        spans.extend(screen.map(|s| ("What's on screen", Some(s))));
        spans.extend(selection.map(|s| ("The selection", Some(s))));
        Self {
            span: if selected { spans.len() - 1 } else { 0 },
            asked: Asked {
                source,
                format: Format::Vcd,
                channels,
                window: None,
                rate: None,
            },
            hidden,
            spans,
            rate: String::new(),
            writing: None,
            said: vec![],
            saved: false,
            focus: Some(Control::Format),
            opener,
            closed: false,
        }
    }

    /// The recording's name without its extension.
    fn stem(&self) -> String {
        let name = self.asked.source.name();
        name.strip_suffix(".tickwave").unwrap_or(&name).to_owned()
    }

    /// The file to offer, and what it is.
    pub fn offers(&self) -> (String, Format) {
        let format = self.asked.format;
        (format!("{}.{}", self.stem(), format.extension()), format)
    }

    /// The form over the window: whether Export was pressed, which then needs a file to write.
    /// Choosing one, not `idle`, it takes no other choice.
    pub fn show(&mut self, ctx: &egui::Context, palette: &Palette, idle: bool) -> bool {
        self.poll();
        if self.closed {
            return false;
        }
        let screen = ctx.content_rect();
        let frame = egui::Frame::popup(&ctx.global_style())
            .fill(palette.surface)
            .stroke(egui::Stroke::new(1.0, palette.hair));
        let margin = frame.total_margin().sum();
        // Its top stays where it is as lines come under the buttons.
        let top = (screen.height() * TOP).max(GUTTER);
        let room = screen.height() - top - GUTTER - margin.y;
        let id = egui::Id::unique("tickwave export form");
        // Under its dropdowns' lists.
        let area = egui::Modal::default_area(id)
            .order(egui::Order::Middle)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, top));
        let shown = egui::Modal::new(id)
            .area(area)
            .backdrop_color(palette.ink.gamma_multiply(0.3))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width((screen.width() - 2.0 * GUTTER).min(WIDTH) - margin.x);
                ui.set_max_height(room);
                egui::ScrollArea::vertical()
                    .max_height(room)
                    .auto_shrink([false, true])
                    .show(ui, |ui| self.controls(ui, palette, idle))
                    .inner
            });
        // A dropdown open as the frame began takes Escape itself.
        let escaped = shown.is_top_modal
            && !shown.any_popup_open
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        match shown.inner {
            Pressed::Cancel if self.writing.is_none() => self.close(ctx),
            Pressed::Cancel => {
                self.writing = None;
                self.focus = Some(Control::Export);
                ctx.request_repaint();
            }
            _ if escaped => self.close(ctx),
            Pressed::Export => return self.check(),
            Pressed::Nothing => {}
        }
        false
    }

    fn close(&mut self, ctx: &egui::Context) {
        self.writing = None;
        self.closed = true;
        ctx.request_repaint();
    }

    /// Whether the form is done with: it has closed and the focus is back on what opened it, which
    /// egui gives nothing under a modal, for a frame after its last.
    pub fn gone(&self, ctx: &egui::Context) -> bool {
        let gone = self.closed && ctx.memory(|m| m.top_modal_layer()).is_none();
        if gone {
            ctx.memory_mut(|m| m.request_focus(self.opener));
        }
        gone
    }

    fn controls(&mut self, ui: &mut egui::Ui, palette: &Palette, idle: bool) -> Pressed {
        let choosing = idle && self.writing.is_none();
        // A pass that only measures the form gives nothing the focus, and a control that is off
        // can't keep it.
        let focus = match ui.is_sizing_pass() || !idle {
            true => None,
            false => self.focus.take(),
        };
        let title = format!("Export {}", self.stem());
        ui.add(egui::Label::new(desktop::text(Role::Title, title)).wrap());
        let entered = self.choices(ui, choosing, focus);
        if self.hidden > 0 {
            let s = if self.hidden == 1 { " is" } else { "s are" };
            ui.weak(format!("{} hidden channel{s} left out", self.hidden));
        }
        let pressed = ui.horizontal(|ui| {
            // As wide as "Cancel" either way.
            let font = egui::TextStyle::Button.resolve(ui.style());
            let width = text_width(ui, "Cancel", &font) + 2.0 * ui.spacing().button_padding.x;
            let word = if self.saved { "Close" } else { "Cancel" };
            let cancel = ui.add(egui::Button::new(word).min_size(egui::vec2(width, 0.0)));
            let export = ui.add_enabled(choosing, egui::Button::new("Export"));
            match focus {
                Some(Control::Cancel) => cancel.request_focus(),
                Some(Control::Export) => export.request_focus(),
                _ => {}
            }
            match cancel.clicked() {
                true => Pressed::Cancel,
                false if export.clicked() || (entered && choosing) => Pressed::Export,
                false => Pressed::Nothing,
            }
        });
        self.outcome(ui, palette);
        pressed.inner
    }

    /// The form's fields: whether Enter was pressed in the rate's.
    fn choices(&mut self, ui: &mut egui::Ui, choosing: bool, focus: Option<Control>) -> bool {
        let sr = self.asked.format == Format::Sr;
        let mut entered = false;
        let body = egui::TextStyle::Body.resolve(ui.style());
        let labels = text_width(ui, "Sample rate", &body) + ui.spacing().item_spacing.x;
        let width = (ui.available_width() - labels).min(CONTROL_WIDTH);
        egui::Grid::new("export form")
            .num_columns(2)
            .show(ui, |ui| {
                ui.label("Format");
                ui.add_enabled_ui(choosing, |ui| {
                    let format = &mut self.asked.format;
                    let menu = egui::ComboBox::from_id_salt("export format")
                        .width(width)
                        .selected_text(format.words())
                        .show_ui(ui, |ui| {
                            for f in [Format::Vcd, Format::Sr] {
                                ui.selectable_value(format, f, f.words());
                            }
                        });
                    named(ui, &menu.response, "Format");
                    if focus == Some(Control::Format) {
                        menu.response.request_focus();
                    }
                });
                ui.end_row();
                ui.label("Time");
                ui.add_enabled_ui(choosing, |ui| {
                    let menu = egui::ComboBox::from_id_salt("export time")
                        .width(width)
                        .selected_text(self.spans[self.span].0)
                        .show_ui(ui, |ui| {
                            for (k, (words, _)) in self.spans.iter().enumerate() {
                                ui.selectable_value(&mut self.span, k, *words);
                            }
                        });
                    named(ui, &menu.response, "Time");
                });
                ui.end_row();
                ui.label("Sample rate");
                let hint = match sr {
                    true => "the lowest that keeps every edge",
                    false => "not for a VCD",
                };
                let rate = egui::TextEdit::singleline(&mut self.rate)
                    .hint_text(hint)
                    .desired_width(width);
                let rate = ui.add_enabled(choosing && sr, rate);
                named(ui, &rate, "Sample rate");
                entered = rate.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.end_row();
            });
        entered
    }

    /// Under the buttons: how far the export is, or what came of the last.
    fn outcome(&self, ui: &mut egui::Ui, palette: &Palette) {
        let line = ui.text_style_height(&egui::TextStyle::Body);
        if let Some(writing) = &self.writing {
            let percent = writing.percent.load(Ordering::Relaxed);
            ui.horizontal(|ui| {
                ui.set_height(line);
                ui.label("Writing");
                let figures = format!("{percent:>3}%").replace(' ', "\u{a0}");
                let room = text_width(ui, &figures, &palette.figures) + ui.spacing().item_spacing.x;
                let bar = egui::ProgressBar::new(f32::from(percent) / 100.0)
                    .desired_width(ui.available_width() - room)
                    .desired_height(10.0)
                    .fill(palette.ink);
                let bar = ui.add(bar);
                named(ui, &bar, "Writing");
                ui.label(egui::RichText::new(figures).font(palette.figures.clone()));
            });
        } else if self.said.is_empty() {
            ui.allocate_space(egui::vec2(0.0, line));
        }
        for said in &self.said {
            let said = ui.add(egui::Label::new(said).wrap());
            lines::live(ui, said.id);
        }
    }

    /// Takes the choices as they are for the export: whether they hold.
    fn check(&mut self) -> bool {
        self.said.clear();
        self.saved = false;
        // For once the file dialog is cancelled.
        self.focus = Some(Control::Export);
        let rate = match self.rate.trim() {
            "" => Ok(None),
            _ if self.asked.format == Format::Vcd => Ok(None),
            rate => rate.parse().map(Some),
        };
        self.asked.window = self.spans[self.span].1.clone();
        match rate {
            Ok(rate) => self.asked.rate = rate,
            Err(why) => {
                self.refuse(Refused::of(why));
                return false;
            }
        }
        true
    }

    fn refuse(&mut self, refused: Refused) {
        self.said = vec![format!("Not done: {}", refused.why)];
        self.rate = refused.rate.unwrap_or(std::mem::take(&mut self.rate));
        self.focus = Some(Control::Export);
    }

    /// Writes what `check` took to `to`.
    pub fn start(&mut self, ctx: &egui::Context, to: PathBuf) {
        let from = self.asked.source.read_from();
        if from.is_some_and(|from| same_file(from, &to)) {
            let name = filename(&to);
            return self.refuse(Refused::of(format!(
                "the recording is read from {name}. Choose another file"
            )));
        }
        let percent = Arc::new(AtomicU8::new(0));
        let (asked, shown, repaint) = (self.asked.clone(), Arc::clone(&percent), ctx.clone());
        let result = Pending::cancellable(ctx, "tickwave export", move |stop| {
            let mut progress = |done: i64, total: i64| {
                #[cfg(test)]
                crate::testing::pass_gate(&repaint);
                let share = 100 * i128::from(done) / i128::from(total.max(1));
                let share = share.clamp(0, 100) as u8;
                if shown.swap(share, Ordering::Relaxed) != share {
                    repaint.request_repaint();
                }
                match stop.load(Ordering::Relaxed) {
                    true => ControlFlow::Break(()),
                    false => ControlFlow::Continue(()),
                }
            };
            write(&asked, &to, stop, &mut progress)
        });
        match result {
            Ok(result) => {
                self.writing = Some(Writing { percent, result });
                self.focus = Some(Control::Cancel);
            }
            Err(why) => self.refuse(Refused::of(why)),
        }
    }

    fn poll(&mut self) {
        let Some(done) = self.writing.as_ref().and_then(|w| w.result.poll()) else {
            return;
        };
        self.writing = None;
        self.focus = Some(Control::Export);
        match done {
            Ok(Ok(said)) => (self.said, self.saved) = (said, true),
            Ok(Err(refused)) => self.refuse(refused),
            Err(Stopped) => self.refuse(Refused::of("the export stopped")),
        }
    }

    /// Stops an export under way and waits, a few seconds at most, for its worker, so its partial
    /// file goes before the process does.
    pub fn stop(&mut self) {
        let Some(writing) = self.writing.take() else {
            return;
        };
        writing.result.cancel();
        let waited = std::time::Instant::now();
        while writing.result.poll().is_none() && waited.elapsed() < STOP_WAIT {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}

enum Pressed {
    Nothing,
    Cancel,
    Export,
}

/// The recording as the import crate reads one, whose reads can't fail: the first that did is kept,
/// and the export is then worth nothing.
struct Reading {
    bytes: Arc<dyn Bytes>,
    size: u64,
    failed: Mutex<Option<io::Error>>,
}

impl Input for Reading {
    fn size(&self) -> u64 {
        self.size
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) {
        if let Err(why) = self.bytes.read_at(offset, buf) {
            buf.fill(0);
            let mut failed = self.failed.lock().unwrap_or_else(PoisonError::into_inner);
            failed.get_or_insert(why);
        }
    }
}

/// Writes `asked` to `to`, there whole or not at all: what to say of it.
fn write(
    asked: &Asked,
    to: &Path,
    stop: &AtomicBool,
    progress: &mut dyn FnMut(i64, i64) -> ControlFlow<()>,
) -> Result<Vec<String>, Refused> {
    let unread = |why: io::Error| Refused::of(format!("{}: {why}", asked.source.name()));
    let bytes = asked.source.bytes().map_err(unread)?;
    let input = Reading {
        size: bytes.size().map_err(unread)?,
        bytes,
        failed: Mutex::default(),
    };
    let name = filename(to);
    let unwritten = |why: io::Error| Refused::of(format!("{name}: {why}"));
    let mut staged = Staged::replacing(to).map_err(unwritten)?;
    let (channels, window) = (&asked.channels, asked.window.clone());
    let mut out = BufWriter::new(staged.file());
    let wrote = match asked.format {
        Format::Vcd => {
            export_vcd::write(&input, channels, window, &mut out, progress).map(Wrote::from)
        }
        Format::Sr => export_sr::write(&input, channels, window, asked.rate, &mut out, progress)
            .map(Wrote::from),
    };
    let flushed = out.flush();
    drop(out);
    if let Some(why) = (input.failed.into_inner()).unwrap_or_else(PoisonError::into_inner) {
        return Err(unread(why));
    }
    let wrote = wrote.map_err(|e| match e.too_large("sample rate") {
        Some((why, rate)) if asked.rate.is_none() => Refused {
            why,
            rate: Some(rate),
        },
        _ => Refused::of(e),
    })?;
    flushed.map_err(unwritten)?;
    let size = staged.file().metadata().map_err(unwritten)?.len();
    if stop.load(Ordering::Relaxed) {
        return Err(Refused::of(Error::Stopped));
    }
    staged.place().map_err(unwritten)?;
    let mut said = vec![format!("Saved {name}, {}", format_bytes(size))];
    said.extend(wrote.missing());
    Ok(said)
}
