#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod annotation_bundle;
mod annotation_edit;
mod capture;
mod measurements;
mod navigation;
mod sidecar;
mod style;

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use annotation_edit::Editor;
use capture::{Capture, filename};
use clap::Parser;
use eframe::egui::{self, Context, Ui};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::panel::Export;
use escapement_tickwave_egui::view::time::TimeSpec;
use navigation::{OpenAt, parse_window};
use std::ops::Range;

const APP_ID: &str = "io.github.escapement_project.Tickwave";
const TITLE: &str = "tickwave";
const OPEN: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::O);

#[derive(Parser)]
#[command(version, about = "Open a tickwave capture in the native viewer")]
struct Args {
    /// A finished .tickwave capture to open.
    capture: Option<PathBuf>,
    /// Open with this annotation sidecar.
    #[arg(long, requires = "capture")]
    annotations: Option<PathBuf>,
    /// Open at an annotation ID or decoded citation.
    #[arg(long, requires = "capture", value_name = "ID")]
    at: Option<String>,
    /// Open at START..END in ticks or with time units.
    #[arg(long, requires = "capture", value_parser = parse_window, value_name = "START..END")]
    window: Option<Range<TimeSpec>>,
}

struct Opening {
    path: PathBuf,
    replace_annotations: bool,
    result: Receiver<Result<Capture, String>>,
}

struct App {
    palettes: [Palette; 2],
    capture: Option<Capture>,
    opening: Option<Opening>,
    saving: Option<Receiver<Result<(), String>>>,
    editor: Option<Editor>,
    error: Option<String>,
    notice: Option<String>,
}

impl App {
    fn new(ctx: &Context, args: Args) -> Result<Self, String> {
        let mut app = Self {
            palettes: style::install(ctx)?,
            capture: None,
            opening: None,
            saving: None,
            editor: None,
            error: None,
            notice: None,
        };
        if let Some(path) = args.capture {
            app.open(
                ctx,
                path,
                args.annotations,
                OpenAt {
                    id: args.at,
                    window: args.window,
                },
            );
        }
        Ok(app)
    }

    fn open(&mut self, ctx: &Context, path: PathBuf, annotations: Option<PathBuf>, target: OpenAt) {
        let replace_annotations = self.capture.is_some() && annotations.is_some();
        let (send, result) = mpsc::channel();
        let worker_path = path.clone();
        let worker_ctx = ctx.clone();
        self.error = None;
        self.notice = None;
        match std::thread::Builder::new()
            .name("tickwave open".into())
            .spawn(move || {
                let result =
                    Capture::open(&worker_ctx, worker_path, annotations).map(|mut capture| {
                        capture.open_at(&worker_ctx, target);
                        capture
                    });
                let _ = send.send(result);
                worker_ctx.request_repaint();
            }) {
            Ok(_) => {
                self.opening = Some(Opening {
                    path,
                    replace_annotations,
                    result,
                });
            }
            Err(error) => self.error = Some(format!("Could not open {}: {error}", filename(&path))),
        }
    }

    fn pick(&mut self, ui: &Ui, frame: &eframe::Frame) {
        let mut dialog = rfd::FileDialog::new()
            .set_parent(frame)
            .set_title("Open a tickwave capture")
            .add_filter("tickwave capture", &["tickwave"]);
        if let Some(parent) = self
            .capture
            .as_ref()
            .and_then(|capture| capture.path.parent())
        {
            dialog = dialog.set_directory(parent);
        }
        if let Some(path) = dialog.pick_file() {
            self.open(ui.ctx(), path, None, OpenAt::default());
        }
    }

    fn pick_annotations(&mut self, ui: &Ui, frame: &eframe::Frame) {
        let Some(capture) = &self.capture else { return };
        let mut dialog = rfd::FileDialog::new()
            .set_parent(frame)
            .set_title("Open annotations for this capture")
            .add_filter("Annotation sidecar", &["toml"]);
        if let Some(parent) = capture.path.parent() {
            dialog = dialog.set_directory(parent);
        }
        let path = capture.path.clone();
        if let Some(sidecar) = dialog.pick_file() {
            self.open(ui.ctx(), path, Some(sidecar), OpenAt::default());
        }
    }

    fn save_export(&mut self, ctx: &Context, frame: &eframe::Frame, export: Export) {
        let mut dialog = rfd::FileDialog::new()
            .set_parent(frame)
            .set_title("Save decoded data")
            .set_file_name(export.filename);
        dialog = if export.filename.ends_with(".tsv") {
            dialog.add_filter("Tab-separated values", &["tsv"])
        } else {
            dialog.add_filter("Text", &["txt"])
        };
        if let Some(parent) = self
            .capture
            .as_ref()
            .and_then(|capture| capture.path.parent())
        {
            dialog = dialog.set_directory(parent);
        }
        let Some(path) = dialog.save_file() else {
            return;
        };
        let (send, receive) = mpsc::channel();
        let ctx = ctx.clone();
        let worker = std::thread::Builder::new()
            .name("tickwave export".into())
            .spawn(move || {
                let result = write_export(&path, &export.text)
                    .map_err(|why| format!("Could not save {}: {why}", filename(&path)));
                let _ = send.send(result);
                ctx.request_repaint();
            });
        match worker {
            Ok(_) => {
                self.error = None;
                self.saving = Some(receive);
            }
            Err(why) => self.error = Some(format!("Could not start the export: {why}")),
        }
    }

    fn poll_export(&mut self) {
        let Some(saving) = &self.saving else { return };
        match saving.try_recv() {
            Ok(Ok(())) => {}
            Ok(Err(problem)) => self.error = Some(problem),
            Err(TryRecvError::Disconnected) => {
                self.error = Some("The export writer stopped.".into())
            }
            Err(TryRecvError::Empty) => return,
        }
        self.saving = None;
    }
}

fn write_export(path: &Path, text: &str) -> io::Result<()> {
    let mut file = temporary_at(path)?;
    file.write_all(text.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

fn temporary_at(path: &Path) -> io::Result<tempfile::NamedTempFile> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    tempfile::NamedTempFile::new_in(parent.unwrap_or(Path::new(".")))
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.poll_export();
        let Some(opening) = &self.opening else { return };
        let result = match opening.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("The file reader stopped".into()),
        };
        match result {
            Ok(capture) => {
                if opening.replace_annotations
                    && let Some(error) = capture.annotation_failure()
                {
                    self.error = Some(error);
                    self.opening = None;
                    return;
                }
                let name = filename(&capture.path);
                ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("{name} · {TITLE}")));
                self.capture = Some(capture);
            }
            Err(error) => {
                self.error = Some(format!(
                    "Could not open {}: {error}",
                    filename(&opening.path)
                ))
            }
        }
        self.opening = None;
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        if let Some(capture) = &mut self.capture {
            capture.poll_navigation();
        }
        let dropped = ui.input(|input| {
            input
                .raw
                .dropped_files
                .first()
                .map(|file| file.path().to_owned())
        });
        let editor_closed = self.editor.is_none();
        let shortcut = editor_closed && ui.input_mut(|input| input.consume_shortcut(&OPEN));
        let ctx = ui.ctx().clone();
        let mut pick = false;
        let mut pick_annotations = false;
        egui::Panel::top("capture controls")
            .frame(
                egui::Frame::new()
                    .fill(ui.visuals().panel_fill)
                    .inner_margin(egui::Margin::symmetric(16, 8)),
            )
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let shortcut_text = ctx.format_shortcut(&OPEN);
                    pick = ui
                        .add_enabled(self.opening.is_none(), egui::Button::new("Open…"))
                        .on_hover_text(shortcut_text)
                        .clicked();
                    pick_annotations = ui
                        .add_enabled(
                            self.capture.is_some() && self.opening.is_none(),
                            egui::Button::new("Open annotations…"),
                        )
                        .clicked();
                    ui.separator();
                    if let Some(capture) = &mut self.capture {
                        ui.add_enabled_ui(editor_closed, |ui| capture.controls(ui));
                    } else {
                        ui.add_enabled_ui(false, |ui| {
                            let _ = ui.button("Channels");
                            let _ = ui.button("Decoders");
                            let _ = ui.button("Annotations");
                            let _ = ui.button("Select");
                            let _ = ui.button("Fit capture");
                        });
                    }

                    if let Some(opening) = &self.opening {
                        ui.add(
                            egui::Label::new(format!("Opening {}", filename(&opening.path)))
                                .truncate(),
                        );
                    } else if let Some(error) = self
                        .error
                        .clone()
                        .or_else(|| self.capture.as_ref().and_then(Capture::failure))
                    {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&error).color(ui.visuals().error_fg_color),
                            )
                            .truncate(),
                        )
                        .on_hover_text(error);
                    } else if let Some(status) =
                        self.capture.as_ref().and_then(Capture::navigation_status)
                    {
                        ui.add(egui::Label::new(status).truncate());
                    } else if let Some(notice) = &self.notice {
                        ui.add(egui::Label::new(notice).truncate())
                            .on_hover_text(notice);
                    }
                });
            });
        if self.opening.is_none() && self.editor.is_none() {
            if let Some(path) = dropped {
                self.open(&ctx, path, None, OpenAt::default());
            } else if pick || shortcut {
                self.pick(ui, frame);
            } else if pick_annotations {
                self.pick_annotations(ui, frame);
            }
        }

        if let Some(capture) = &mut self.capture
            && capture.annotation_panel(ui, self.opening.is_none() && self.editor.is_none())
        {
            self.editor = Some(capture.edit_annotations(&ctx));
            self.notice = None;
        }
        let palette = &self.palettes[usize::from(ctx.theme() == egui::Theme::Dark)];
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(palette.surface).inner_margin(16))
            .show(ui, |ui| {
                if let Some(capture) = &mut self.capture {
                    capture.enable_export(
                        self.saving.is_none() && self.opening.is_none() && self.editor.is_none(),
                    );
                    capture.show(ui, palette);
                } else {
                    ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                        ui.add_space((ui.available_height() - 50.0).max(0.0) / 2.0);
                        if self.opening.is_none() {
                            ui.heading("Open a capture");
                            ui.label("Drop a .tickwave file here or choose Open.");
                        }
                    });
                }
            });
        if let Some(editor) = &mut self.editor {
            let mut close = false;
            if let Some(mut updated) = editor.show(&ctx, frame, &mut close) {
                if let Some(previous) = &mut self.capture {
                    updated.restore_view(&ctx, previous);
                }
                self.notice = updated
                    .sidecar_path()
                    .map(|path| format!("Saved {}", filename(path)));
                self.capture = Some(updated);
                self.error = None;
            }
            if close {
                self.editor = None;
            }
        }
        style::focus_ring(&ctx, palette.ink);
        if self.saving.is_none()
            && let Some(export) = self.capture.as_mut().and_then(Capture::take_export)
        {
            self.save_export(&ctx, frame, export);
        }
    }
}

fn main() -> eframe::Result {
    let args = Args::parse();
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../icons/tickwave-128.png"))
        .expect("the bundled icon is a PNG");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id(APP_ID)
            .with_title(TITLE)
            .with_inner_size([1120.0, 680.0])
            .with_min_inner_size([480.0, 320.0])
            .with_drag_and_drop(true)
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native(
        TITLE,
        options,
        Box::new(move |cc| Ok(Box::new(App::new(&cc.egui_ctx, args)?))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_replaces_a_file_and_cleans_up_if_the_rename_fails() {
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("decode.tsv");
        write_export(&destination, "time\tlabel\n").unwrap();
        write_export(&destination, "1 µs\tread\n").unwrap();
        assert_eq!(
            std::fs::read_to_string(destination).unwrap(),
            "1 µs\tread\n"
        );
        let directory = dir.path().join("directory");
        std::fs::create_dir(&directory).unwrap();
        assert!(write_export(&directory, "ignored").is_err());
        assert!(directory.is_dir());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }
}
