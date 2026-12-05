#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod capture;
mod sidecar;
mod style;

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use capture::{Capture, filename};
use clap::Parser;
use eframe::egui::{self, Context, Ui};
use escapement_tickwave_egui::Palette;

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
    error: Option<String>,
}

impl App {
    fn new(ctx: &Context, args: Args) -> Result<Self, String> {
        let mut app = Self {
            palettes: style::install(ctx)?,
            capture: None,
            opening: None,
            error: None,
        };
        if let Some(path) = args.capture {
            app.open(ctx, path, args.annotations);
        }
        Ok(app)
    }

    fn open(&mut self, ctx: &Context, path: PathBuf, annotations: Option<PathBuf>) {
        let replace_annotations = self.capture.is_some() && annotations.is_some();
        let (send, result) = mpsc::channel();
        let worker_path = path.clone();
        let worker_ctx = ctx.clone();
        self.error = None;
        match std::thread::Builder::new()
            .name("tickwave open".into())
            .spawn(move || {
                let _ = send.send(Capture::open(&worker_ctx, worker_path, annotations));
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
            self.open(ui.ctx(), path, None);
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
            self.open(ui.ctx(), path, Some(sidecar));
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &Context, _: &mut eframe::Frame) {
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
        let dropped = ui.input(|input| {
            input
                .raw
                .dropped_files
                .first()
                .map(|file| file.path().to_owned())
        });
        let shortcut = ui.input_mut(|input| input.consume_shortcut(&OPEN));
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
                ui.horizontal(|ui| {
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
                    ui.add_enabled_ui(self.capture.is_some(), |ui| {
                        if let Some(capture) = &mut self.capture {
                            capture.controls(ui);
                        } else {
                            let _ = ui.button("Channels");
                            let _ = ui.button("Decoders");
                            let _ = ui.button("Select");
                            let _ = ui.button("Fit capture");
                        }
                    });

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
                    }
                });
            });
        if self.opening.is_none() {
            if let Some(path) = dropped {
                self.open(&ctx, path, None);
            } else if pick || shortcut {
                self.pick(ui, frame);
            } else if pick_annotations {
                self.pick_annotations(ui, frame);
            }
        }

        let palette = &self.palettes[usize::from(ctx.theme() == egui::Theme::Dark)];
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(palette.surface).inner_margin(16))
            .show(ui, |ui| {
                if let Some(capture) = &mut self.capture {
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
        style::focus_ring(&ctx, palette.ink);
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
