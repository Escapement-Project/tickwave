#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod annotation_bundle;
mod annotation_edit;
mod capture;
#[cfg(feature = "figures")]
mod figures;
mod lines;
mod measurements;
mod navigation;
mod settings;
mod sidecar;
mod stepper;
mod steps;

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use annotation_edit::Editor;
use capture::{Capture, filename};
use clap::Parser;
use eframe::egui::{self, Context, Ui};
use escapement_tickwave_desktop::rfd::AsyncFileDialog;
use escapement_tickwave_desktop::{
    self as desktop, FaceChoice, KeptFace, Pending, Role, Stopped, picker,
};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::panel::Export;
use escapement_tickwave_egui::view::time::TimeSpec;
use navigation::{OpenAt, parse_window};
use settings::Settings;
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
    result: Pending<Result<Capture, String>>,
}

/// A file dialog that is open, and what its answer is for.
enum Dialog {
    Open(Pending<Option<PathBuf>>),
    Annotations {
        capture: PathBuf,
        picked: Pending<Option<PathBuf>>,
    },
    Export {
        export: Export,
        picked: Pending<Option<PathBuf>>,
    },
}

impl Dialog {
    fn picked(&self) -> &Pending<Option<PathBuf>> {
        match self {
            Dialog::Open(picked)
            | Dialog::Annotations { picked, .. }
            | Dialog::Export { picked, .. } => picked,
        }
    }
}

struct App {
    /// The day's palette and the night's.
    palettes: [Palette; 2],
    face: KeptFace,
    /// The viewer's own settings, kept beside the face.
    settings: Settings,
    capture: Option<Capture>,
    opening: Option<Opening>,
    dialog: Option<Dialog>,
    saving: Option<Pending<Result<(), String>>>,
    editor: Option<Editor>,
    error: Option<String>,
    notice: Option<String>,
    #[cfg(feature = "figures")]
    figures: Option<figures::Figures>,
}

impl App {
    fn new(ctx: &Context, args: Args) -> Self {
        desktop::install(ctx);
        desktop::follow_desktop_face(ctx);
        desktop::follow_desktop_motion(ctx);
        let path = settings_path();
        let (settings, error) = match path.as_deref().map(|p| (p, desktop::kept(p))) {
            Some((_, Ok(settings))) => (settings, None),
            Some((p, Err(error))) => (
                Settings::default(),
                Some(settings_problem("read", p, &error)),
            ),
            None => (Settings::default(), None),
        };
        let mut app = Self {
            palettes: [Palette::from(&desktop::DAY), Palette::from(&desktop::NIGHT)],
            face: KeptFace::load(path),
            settings,
            capture: None,
            opening: None,
            dialog: None,
            saving: None,
            editor: None,
            error,
            notice: None,
            #[cfg(feature = "figures")]
            figures: figures::Figures::from_env(),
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
        app
    }

    /// Keeps the settings in their file; where it can't, they last until the window closes.
    fn keep_settings(&mut self) {
        if let Some(path) = settings_path()
            && let Err(error) = desktop::keep(&path, &self.settings)
        {
            self.error = Some(settings_problem("keep", &path, &error));
        }
    }

    fn open(&mut self, ctx: &Context, path: PathBuf, annotations: Option<PathBuf>, target: OpenAt) {
        let replace_annotations = self.capture.is_some() && annotations.is_some();
        let worker_path = path.clone();
        let worker_ctx = ctx.clone();
        self.error = None;
        self.notice = None;
        match Pending::spawn(ctx, "tickwave open", move || {
            Capture::open(&worker_ctx, worker_path, annotations).map(|mut capture| {
                capture.open_at(target);
                capture
            })
        }) {
            Ok(result) => {
                self.opening = Some(Opening {
                    path,
                    replace_annotations,
                    result,
                });
            }
            Err(error) => self.error = Some(format!("Could not open {}: {error}", filename(&path))),
        }
    }

    /// Day, night, or the desktop's: one dropdown, kept across launches.
    fn face_choice(&mut self, ui: &mut Ui) {
        let mut chosen = self.face.choice();
        let words = |choice| {
            FaceChoice::ALL
                .iter()
                .find(|(c, _)| *c == choice)
                .map_or("", |(_, words)| *words)
        };
        egui::ComboBox::from_id_salt("face")
            .selected_text(words(chosen))
            .show_ui(ui, |ui| {
                for (choice, words) in FaceChoice::ALL {
                    ui.selectable_value(&mut chosen, choice, words);
                }
            })
            .response
            .on_hover_text("Day or night: as the desktop is set, or always one of them");
        if chosen != self.face.choice() {
            self.face.choose(chosen);
        }
    }

    /// The folder a dialog starts in: the open capture's.
    fn folder(&self, dialog: AsyncFileDialog) -> AsyncFileDialog {
        match self
            .capture
            .as_ref()
            .and_then(|capture| capture.path.parent())
        {
            Some(parent) => dialog.set_directory(parent),
            None => dialog,
        }
    }

    fn ask(&mut self, dialog: io::Result<Dialog>) {
        match dialog {
            Ok(dialog) => self.dialog = Some(dialog),
            Err(why) => self.error = Some(format!("Could not show the file dialog: {why}")),
        }
    }

    fn pick(&mut self, ctx: &Context, frame: &eframe::Frame) {
        let dialog = AsyncFileDialog::new()
            .set_parent(frame)
            .set_title("Open a tickwave capture")
            .add_filter("tickwave capture", &["tickwave"]);
        let picked = picker::pick_file(ctx, self.folder(dialog));
        self.ask(picked.map(Dialog::Open));
    }

    fn pick_annotations(&mut self, ctx: &Context, frame: &eframe::Frame) {
        let Some(capture) = self.capture.as_ref().map(|capture| capture.path.clone()) else {
            return;
        };
        let dialog = AsyncFileDialog::new()
            .set_parent(frame)
            .set_title("Open annotations for this capture")
            .add_filter("Annotation sidecar", &["toml"]);
        let picked = picker::pick_file(ctx, self.folder(dialog));
        self.ask(picked.map(|picked| Dialog::Annotations { capture, picked }));
    }

    fn save_export(&mut self, ctx: &Context, frame: &eframe::Frame, export: Export) {
        let mut dialog = AsyncFileDialog::new()
            .set_parent(frame)
            .set_title("Save decoded data")
            .set_file_name(&export.filename);
        dialog = if export.filename.ends_with(".tsv") {
            dialog.add_filter("Tab-separated values", &["tsv"])
        } else {
            dialog.add_filter("Text", &["txt"])
        };
        let picked = picker::save_file(ctx, self.folder(dialog));
        self.ask(picked.map(|picked| Dialog::Export { export, picked }));
    }

    fn poll_dialog(&mut self, ctx: &Context) {
        let Some(picked) = self.dialog.as_ref().and_then(|d| d.picked().poll()) else {
            return;
        };
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        let path = match picked {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(Stopped) => {
                self.error = Some("The file dialog stopped.".into());
                return;
            }
        };
        match dialog {
            Dialog::Open(_) => self.open(ctx, path, None, OpenAt::default()),
            Dialog::Annotations { capture, .. } => {
                self.open(ctx, capture, Some(path), OpenAt::default())
            }
            Dialog::Export { export, .. } => self.export(ctx, path, export),
        }
    }

    fn export(&mut self, ctx: &Context, path: PathBuf, export: Export) {
        match Pending::spawn(ctx, "tickwave export", move || {
            write_export(&path, &export.text)
                .map_err(|why| format!("Could not save {}: {why}", filename(&path)))
        }) {
            Ok(saving) => {
                self.error = None;
                self.saving = Some(saving);
            }
            Err(why) => self.error = Some(format!("Could not start the export: {why}")),
        }
    }

    fn poll_export(&mut self) {
        let Some(saved) = self.saving.as_ref().and_then(Pending::poll) else {
            return;
        };
        match saved {
            Ok(Ok(())) => {}
            Ok(Err(problem)) => self.error = Some(problem),
            Err(Stopped) => self.error = Some("The export writer stopped.".into()),
        }
        self.saving = None;
    }
}

/// Whether a capture that finished opening takes the shown one's place. One read `over` the
/// shown capture with a sidecar Open annotations chose doesn't where the sidecar has problems:
/// the shown capture keeps its annotations and lists them (`Capture::refuse_sidecar`).
fn takes_place(shown: Option<&mut Capture>, opened: &mut Capture, over: bool) -> bool {
    !(over && shown.is_some_and(|shown| shown.refuse_sidecar(opened)))
}

fn write_export(path: &Path, text: &str) -> io::Result<()> {
    stage(path, text)?.persist(path)?;
    Ok(())
}

/// The viewer's settings, in the user's config directory: `~/.config/tickwave` on Linux.
fn settings_path() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join("tickwave").join("tickwave-viewer.json"))
}

/// Why the settings in `path` could not be read or kept: `what` is "read" or "keep".
fn settings_problem(what: &str, path: &Path, error: &io::Error) -> String {
    format!(
        "Could not {what} the settings in {}: {error}",
        path.display()
    )
}

fn temporary_at(path: &Path) -> io::Result<tempfile::NamedTempFile> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    tempfile::NamedTempFile::new_in(parent.unwrap_or(Path::new(".")))
}

fn stage(path: &Path, text: &str) -> io::Result<tempfile::NamedTempFile> {
    let mut out = temporary_at(path)?;
    out.write_all(text.as_bytes())?;
    out.as_file().sync_all()?;
    Ok(out)
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.face.wear(ctx);
        self.poll_export();
        self.poll_dialog(ctx);
        let Some(opening) = &self.opening else { return };
        let result = match opening.result.poll() {
            Some(Ok(result)) => result,
            None => return,
            Some(Err(Stopped)) => Err("The file reader stopped".into()),
        };
        match result {
            Ok(mut capture) => {
                if !takes_place(
                    self.capture.as_mut(),
                    &mut capture,
                    opening.replace_annotations,
                ) {
                    self.opening = None;
                    return;
                }
                let name = filename(&capture.path);
                ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("{name} · {TITLE}")));
                capture.keep_fitted(self.settings.keep_values_fitted);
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
        #[cfg(feature = "figures")]
        let began = figures::now();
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
        // No other file can open while one is opening or a dialog is open.
        let idle = self.opening.is_none() && self.dialog.is_none();
        let shortcut = editor_closed && ui.input_mut(|input| input.consume_shortcut(&OPEN));
        let ctx = ui.ctx().clone();
        let theme = usize::from(ctx.theme() == egui::Theme::Dark);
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
                        .add_enabled(idle, egui::Button::new("Open…"))
                        .on_hover_text(shortcut_text)
                        .clicked();
                    pick_annotations = ui
                        .add_enabled(
                            self.capture.is_some() && idle,
                            egui::Button::new("Open annotations…"),
                        )
                        .clicked();
                    ui.separator();
                    if let Some(capture) = &mut self.capture {
                        ui.add_enabled_ui(editor_closed, |ui| {
                            capture.controls(ui, &self.palettes[theme])
                        });
                        if capture.fitted() != self.settings.keep_values_fitted {
                            self.settings.keep_values_fitted = capture.fitted();
                            self.keep_settings();
                        }
                    } else {
                        ui.add_enabled_ui(false, |ui| {
                            let _ = ui.button("Channels");
                            let _ = ui.button("Decoders");
                            let _ = ui.button("Annotations");
                            let _ = ui.button("Select");
                            let _ = ui.button("View");
                        });
                    }

                    ui.separator();
                    self.face_choice(ui);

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
                    } else if let Some(left) =
                        self.capture.as_ref().and_then(Capture::left_out_line)
                    {
                        ui.add(egui::Label::new(left).truncate());
                    }
                });
            });
        if let Some(capture) = &mut self.capture {
            capture.sidecar_problems(ui);
        }
        if idle && self.editor.is_none() {
            if let Some(path) = dropped {
                self.open(&ctx, path, None, OpenAt::default());
            } else if pick || shortcut {
                self.pick(&ctx, frame);
            } else if pick_annotations {
                self.pick_annotations(&ctx, frame);
            }
        }
        let idle = self.opening.is_none() && self.dialog.is_none();

        if let Some(capture) = &mut self.capture
            && capture.annotation_panel(ui, &self.palettes[theme], idle && self.editor.is_none())
        {
            self.editor = Some(capture.edit_annotations(&ctx));
            self.notice = None;
        }
        let palette = &self.palettes[theme];
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(palette.surface).inner_margin(16))
            .show(ui, |ui| {
                if let Some(capture) = &mut self.capture {
                    capture.enable_export(self.saving.is_none() && idle && self.editor.is_none());
                    capture.show(ui, palette);
                    if editor_closed {
                        capture.home(&ctx);
                    }
                } else {
                    ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                        ui.add_space((ui.available_height() - 50.0).max(0.0) / 2.0);
                        if self.opening.is_none() {
                            ui.label(desktop::text(Role::Title, "Open a capture"));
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
        desktop::focus_ring(&ctx);
        if self.saving.is_none()
            && self.dialog.is_none()
            && let Some(export) = self.capture.as_mut().and_then(Capture::take_export)
        {
            self.save_export(&ctx, frame, export);
        }
        #[cfg(feature = "figures")]
        if let Some(figures) = &mut self.figures {
            let drawn = self.capture.as_ref().map(Capture::figures_line);
            figures.frame(
                began,
                frame.info().cpu_usage,
                drawn.as_deref().unwrap_or(""),
            );
        }
    }
}

/// tickwave's app icon, the design tokens' 128 px rendering.
fn icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../icons/tickwave-128.png"))
        .expect("the icon is a PNG; tests::the_icon_decodes checks it")
}

fn main() -> eframe::Result {
    let args = Args::parse();
    let icon = icon();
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
        Box::new(move |cc| Ok(Box::new(App::new(&cc.egui_ctx, args)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A capture read with a sidecar Open annotations chose over the shown one takes its place
    /// where the sidecar opened, and not where it has problems; a capture opened afresh always
    /// does.
    #[test]
    fn a_sidecar_with_problems_opened_over_a_capture_leaves_it_shown() {
        let fixtures = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fixtures"));
        let recording = fixtures.join("identify-swd.tickwave");
        let dir = tempfile::tempdir().unwrap();
        let problems = dir.path().join("problems.annotations.toml");
        std::fs::write(
            &problems,
            "format = \"tickwave-annotations/1\"\n\n[[annotation]]\nid = \"late\"\nstart = 999999999999\n",
        )
        .unwrap();
        let ctx = Context::default();
        let open =
            |sidecar: Option<PathBuf>| Capture::open(&ctx, recording.clone(), sidecar).unwrap();
        let mut shown = open(None);
        let mut good = open(Some(fixtures.join("identify-swd.annotations.toml")));
        assert!(takes_place(Some(&mut shown), &mut good, true));
        let mut bad = open(Some(problems.clone()));
        assert!(
            takes_place(Some(&mut shown), &mut bad, false),
            "opened afresh"
        );
        let mut bad = open(Some(problems));
        assert!(takes_place(None, &mut bad, true), "nothing shown");
        assert!(!takes_place(Some(&mut shown), &mut bad, true));
    }

    #[test]
    fn the_icon_decodes() {
        let icon = icon();
        assert_eq!((icon.width, icon.height), (128, 128));
        assert_eq!(icon.rgba.len(), 128 * 128 * 4);
    }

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
