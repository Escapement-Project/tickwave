#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod annotation_bundle;
mod annotation_edit;
mod capture;
mod explain;
mod facts;
#[cfg(feature = "figures")]
mod figures;
mod lines;
mod measurements;
mod navigation;
mod settings;
mod sidecar;
mod stepper;
mod steps;
#[cfg(test)]
mod testing;

use std::io::{self, Write};
use std::path::{Path, PathBuf};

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
/// The most an error in the empty window takes across.
const EMPTY_WIDTH: f32 = 560.0;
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

/// What the reader asked for that loses the annotations' unsaved changes: the ask waits on them.
enum Leave {
    /// The window's close, cancelled while the ask waits.
    Close,
    /// Another capture: by Open… or its shortcut, Open annotations…, or a drop.
    Open(Next),
}

enum Next {
    Pick,
    Annotations,
    Dropped(PathBuf),
}

/// The asks' words: the web's before another recording opens (site/site.ts `leaveEdits`), and the
/// same for the window's close.
const LOSE_ON_CLOSE: &str =
    "The annotations have changes that aren't saved. Close the window and lose them?";
const LOSE_ON_OPEN: &str =
    "The annotations have changes that aren't saved. Open another recording and lose them?";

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
    error: Option<String>,
    /// What waits on the reader's answer to losing the annotations' unsaved changes.
    leaving: Option<Leave>,
    /// The reader chose to close without saving: the next close goes through.
    closing: bool,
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
            error,
            leaving: None,
            closing: false,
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

    /// Asks before what loses the annotations' unsaved changes: the window's close, cancelled
    /// meanwhile, or another capture. Close without saving or Open without saving goes on;
    /// Keep editing, Escape or a click off the ask stays.
    fn ask_to_leave(&mut self, ctx: &Context, frame: &eframe::Frame) {
        let Some(leave) = &self.leaving else {
            return;
        };
        let (words, go) = match leave {
            Leave::Close => (LOSE_ON_CLOSE, "Close without saving"),
            Leave::Open(_) => (LOSE_ON_OPEN, "Open without saving"),
        };
        let mut answer = None;
        let modal =
            egui::Modal::new(egui::Id::unique("lose unsaved annotations")).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(words);
                ui.horizontal(|ui| {
                    if ui.button(go).clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Keep editing").clicked() {
                        answer = Some(false);
                    }
                });
            });
        if modal.should_close() && answer.is_none() {
            answer = Some(false);
        }
        let Some(go) = answer else { return };
        let Some(leave) = self.leaving.take() else {
            return;
        };
        if !go {
            return;
        }
        match leave {
            Leave::Close => {
                self.closing = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Leave::Open(next) => self.go(ctx, frame, next),
        }
    }

    /// Opens what the reader asked for: a dropped capture, or a file dialog for one or for
    /// annotations.
    fn go(&mut self, ctx: &Context, frame: &eframe::Frame, next: Next) {
        match next {
            Next::Dropped(path) => self.open(ctx, path, None, OpenAt::default()),
            Next::Pick => self.pick(ctx, frame),
            Next::Annotations => self.pick_annotations(ctx, frame),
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

/// `text` in the room left on the toolbar's row, cut to fit, the whole of it on hover: a line
/// never starts a row of its own, so the toolbar keeps its height as lines come and go.
fn rest_of_row(ui: &mut Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    let room = egui::vec2(
        ui.available_size_before_wrap().x.max(0.0),
        ui.spacing().interact_size.y,
    );
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    let label = |ui: &mut Ui| ui.add(egui::Label::new(text).truncate());
    ui.allocate_ui_with_layout(room, layout, label).inner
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
            Some(Err(Stopped)) => Err(format!(
                "Could not open {}: The file reader stopped",
                filename(&opening.path)
            )),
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
                let title = capture.title();
                ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("{title} · {TITLE}")));
                capture.keep_fitted(self.settings.keep_values_fitted);
                if let Some(shown) = &self.capture {
                    capture.carry_view(shown);
                }
                self.capture = Some(capture);
            }
            Err(error) => self.error = Some(error),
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
        // No other file can open while one is opening, a dialog is open or an ask waits.
        let idle = self.opening.is_none() && self.dialog.is_none() && self.leaving.is_none();
        let unsaved = self.capture.as_ref().is_some_and(Capture::unsaved);
        let shortcut = ui.input_mut(|input| input.consume_shortcut(&OPEN));
        let ctx = ui.ctx().clone();
        // The window's close asks first where it would lose the annotations' changes.
        if ctx.input(|i| i.viewport().close_requested()) && unsaved && !self.closing {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.leaving = Some(Leave::Close);
        }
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
                        capture.controls(ui, &self.palettes[theme]);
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
                        rest_of_row(ui, format!("Opening {}", filename(&opening.path)));
                    } else if let Some(error) = self
                        .error
                        .clone()
                        .or_else(|| self.capture.as_ref().and_then(Capture::failure))
                    {
                        let text = egui::RichText::new(&error).color(ui.visuals().error_fg_color);
                        let said = rest_of_row(ui, text);
                        lines::live(ui, said.id);
                        said.on_hover_text(error);
                    } else if let Some(status) =
                        self.capture.as_ref().and_then(Capture::status_line)
                    {
                        rest_of_row(ui, status);
                    }
                });
            });
        if let Some(capture) = &mut self.capture {
            capture.sidecar_problems(ui);
        }
        let next = if let Some(path) = dropped {
            Some(Next::Dropped(path))
        } else if pick || shortcut {
            Some(Next::Pick)
        } else if pick_annotations {
            Some(Next::Annotations)
        } else {
            None
        };
        if idle && let Some(next) = next {
            // Another capture, or annotations in place of these, asks first where it would lose
            // their changes.
            match unsaved {
                true => self.leaving = Some(Leave::Open(next)),
                false => self.go(&ctx, frame, next),
            }
        }
        self.ask_to_leave(&ctx, frame);
        let idle = self.opening.is_none() && self.dialog.is_none();

        if let Some(capture) = &mut self.capture {
            capture.editor_panel(ui, Some(frame), &self.palettes[theme]);
            capture.annotation_panel(ui, &self.palettes[theme]);
            capture.details_panel(ui, &self.palettes[theme]);
        }
        let palette = &self.palettes[theme];
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(palette.surface).inner_margin(16))
            .show(ui, |ui| {
                if let Some(capture) = &mut self.capture {
                    capture.enable_export(self.saving.is_none() && idle);
                    capture.show(ui, palette);
                    capture.home(&ctx);
                } else {
                    ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                        ui.add_space((ui.available_height() - 50.0).max(0.0) / 2.0);
                        if self.opening.is_none() {
                            ui.label(desktop::text(Role::Title, "Open a capture"));
                            ui.label("Drop a .tickwave file here or choose Open.");
                            // In full, under what the window says, which keeps its place; the
                            // toolbar's line is the one read out.
                            if let Some(error) = &self.error {
                                ui.add_space(12.0);
                                let text =
                                    egui::RichText::new(error).color(ui.visuals().error_fg_color);
                                ui.allocate_ui_with_layout(
                                    egui::vec2(EMPTY_WIDTH, 0.0),
                                    egui::Layout::top_down(egui::Align::Center),
                                    |ui| ui.add(egui::Label::new(text).wrap()),
                                );
                            }
                        }
                    });
                }
            });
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
    use crate::testing::{generated, labelled};

    /// A capture read with a sidecar Open annotations chose over the shown one takes its place
    /// where the sidecar opened, and not where it has problems; a capture opened afresh always
    /// does.
    #[test]
    fn a_sidecar_with_problems_opened_over_a_capture_leaves_it_shown() {
        if !generated("identify-swd.swd.jsonl") {
            return;
        }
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

    /// A file dropped on the window, in a test.
    #[derive(Debug)]
    struct Dropped(PathBuf);

    impl egui::DroppedFile for Dropped {
        fn path(&self) -> &Path {
            &self.0
        }

        fn bytes(&self) -> Result<Vec<u8>, String> {
            std::fs::read(&self.0).map_err(|e| e.to_string())
        }
    }

    const SIZE: egui::Vec2 = egui::vec2(1600.0, 900.0);

    /// The app showing `capture`, with no settings file read or kept.
    fn app(capture: Option<Capture>) -> App {
        App {
            palettes: [Palette::from(&desktop::DAY), Palette::from(&desktop::NIGHT)],
            face: KeptFace::load(None),
            settings: Settings::default(),
            capture,
            opening: None,
            dialog: None,
            saving: None,
            error: None,
            leaving: None,
            closing: false,
            #[cfg(feature = "figures")]
            figures: None,
        }
    }

    /// One of the app's frames: `events`, the window's close asked for where `close`, and a file
    /// dropped where `dropped`.
    fn frame(
        app: &mut App,
        ctx: &Context,
        events: Vec<egui::Event>,
        close: bool,
        dropped: Option<&Path>,
    ) -> egui::FullOutput {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SIZE)),
            events,
            ..Default::default()
        };
        if close {
            let root = input.viewports.entry(egui::ViewportId::ROOT).or_default();
            root.events.push(egui::ViewportEvent::Close);
        }
        if let Some(path) = dropped {
            input
                .dropped_files
                .push(std::sync::Arc::new(Dropped(path.to_owned())));
        }
        let mut eframe = eframe::Frame::_new_kittest();
        annotation_edit::tests::as_frame(|| {
            if let Some(capture) = &mut app.capture {
                capture.poll_navigation();
            }
            ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut eframe))
        })
    }

    fn quiet(app: &mut App, ctx: &Context) -> Vec<(String, egui::Rect)> {
        let out = frame(app, ctx, vec![], false, None);
        let nodes = labelled(&out);
        out.drop_without_applying_deltas();
        nodes
    }

    /// Clicks `at`, a frame for each of the click's events.
    fn click(app: &mut App, ctx: &Context, at: egui::Pos2) {
        for events in crate::testing::click(at) {
            frame(app, ctx, events, false, None).drop_without_applying_deltas();
        }
    }

    fn press(app: &mut App, ctx: &Context, label: &str) {
        let nodes = quiet(app, ctx);
        let at = (nodes.iter())
            .find(|(l, _)| l == label)
            .unwrap_or_else(|| panic!("{label} in {nodes:?}"))
            .1
            .center();
        click(app, ctx, at);
    }

    /// Frames until `done`, each with a moment for the workers.
    fn until(app: &mut App, ctx: &Context, what: &str, done: impl Fn(&App) -> bool) {
        let t = std::time::Instant::now();
        while !done(app) {
            assert!(t.elapsed() < std::time::Duration::from_secs(20), "{what}");
            quiet(app, ctx);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    /// The app showing a copy of identify-swd, a capture with no sidecar, with one annotation
    /// added in the editor and not saved, or none where not `changed`.
    fn shown(changed: bool) -> (tempfile::TempDir, Context, App) {
        let fixtures = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fixtures"));
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("identify-swd.tickwave");
        std::fs::copy(fixtures.join("identify-swd.tickwave"), &recording).unwrap();
        let ctx = Context::default();
        desktop::install(&ctx);
        ctx.enable_accesskit();
        let capture = Capture::open(&ctx, recording, None).unwrap();
        let mut app = app(Some(capture));
        if changed {
            press(&mut app, &ctx, "Edit");
            let t = std::time::Instant::now();
            while !quiet(&mut app, &ctx)
                .iter()
                .any(|(l, _)| l == "New annotation")
            {
                assert!(
                    t.elapsed() < std::time::Duration::from_secs(20),
                    "the editor"
                );
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            // Cursor A placed with a click in the plot, then a note there.
            let plot = (quiet(&mut app, &ctx).into_iter())
                .find(|(l, _)| l.starts_with("Plot."))
                .unwrap()
                .1;
            click(&mut app, &ctx, plot.center());
            let nodes = quiet(&mut app, &ctx);
            let button = (nodes.iter())
                .filter(|(l, _)| l == "New annotation")
                .map(|(_, r)| *r)
                .min_by(|a, b| a.top().total_cmp(&b.top()))
                .unwrap();
            click(&mut app, &ctx, button.center());
            press(&mut app, &ctx, "Add");
            until(&mut app, &ctx, "the change", |app| {
                app.capture.as_ref().is_some_and(Capture::unsaved)
            });
        }
        // Frames as a window draws before the reader can close it.
        for _ in 0..5 {
            quiet(&mut app, &ctx);
        }
        (dir, ctx, app)
    }

    /// The commands `output` gives the window, the output dropped first: dropped as a failing
    /// assertion unwinds, an output that carries texture changes panics and aborts the run.
    fn commands(output: egui::FullOutput) -> Vec<egui::ViewportCommand> {
        let commands = (output.viewport_output.get(&egui::ViewportId::ROOT))
            .map(|v| v.commands.clone())
            .unwrap_or_default();
        output.drop_without_applying_deltas();
        commands
    }

    /// The window's close with changes not saved is cancelled, and asks in the web's words:
    /// Keep editing stays; Close without saving closes, and lets the next close through. With
    /// nothing unsaved, the close goes through at once.
    #[test]
    fn closing_with_unsaved_changes_asks_first() {
        let (_dir, ctx, mut app) = shown(true);
        let out = frame(&mut app, &ctx, vec![], true, None);
        assert!(commands(out).contains(&egui::ViewportCommand::CancelClose));
        let said = quiet(&mut app, &ctx);
        assert!(said.iter().any(|(l, _)| l == LOSE_ON_CLOSE), "{said:?}");
        press(&mut app, &ctx, "Keep editing");
        assert!(app.leaving.is_none());
        let out = frame(&mut app, &ctx, vec![], true, None);
        assert!(commands(out).contains(&egui::ViewportCommand::CancelClose));
        let nodes = quiet(&mut app, &ctx);
        let at = (nodes.iter())
            .find(|(l, _)| l == "Close without saving")
            .unwrap()
            .1
            .center();
        let mut events = crate::testing::click(at);
        let release = events.pop().unwrap();
        for events in events {
            frame(&mut app, &ctx, events, false, None).drop_without_applying_deltas();
        }
        let out = frame(&mut app, &ctx, release, false, None);
        assert!(commands(out).contains(&egui::ViewportCommand::Close));
        let out = frame(&mut app, &ctx, vec![], true, None);
        assert!(!commands(out).contains(&egui::ViewportCommand::CancelClose));

        let (_dir, ctx, mut app) = shown(false);
        let out = frame(&mut app, &ctx, vec![], true, None);
        assert!(!commands(out).contains(&egui::ViewportCommand::CancelClose));
        assert!(app.leaving.is_none());
    }

    /// Another capture dropped, or Open annotations…, with changes not saved asks first, in the
    /// web's words: Keep editing opens nothing; Open without saving opens the dropped one. With
    /// nothing unsaved, a drop opens at once. No file dialog is opened.
    #[test]
    fn opening_another_with_unsaved_changes_asks_first() {
        let fixtures = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fixtures"));
        let other = fixtures.join("energy.tickwave");
        let (_dir, ctx, mut app) = shown(true);
        frame(&mut app, &ctx, vec![], false, Some(&other)).drop_without_applying_deltas();
        assert!(app.opening.is_none());
        let said = quiet(&mut app, &ctx);
        assert!(said.iter().any(|(l, _)| l == LOSE_ON_OPEN), "{said:?}");
        press(&mut app, &ctx, "Keep editing");
        assert!(app.leaving.is_none() && app.opening.is_none());
        press(&mut app, &ctx, "Open annotations…");
        assert!(matches!(app.leaving, Some(Leave::Open(Next::Annotations))));
        assert!(app.dialog.is_none(), "no file dialog");
        press(&mut app, &ctx, "Keep editing");
        assert!(app.dialog.is_none() && app.leaving.is_none());
        frame(&mut app, &ctx, vec![], false, Some(&other)).drop_without_applying_deltas();
        press(&mut app, &ctx, "Open without saving");
        assert_eq!(
            app.opening.as_ref().map(|o| o.path.clone()),
            Some(other.clone())
        );

        let (_dir, ctx, mut app) = shown(false);
        frame(&mut app, &ctx, vec![], false, Some(&other)).drop_without_applying_deltas();
        assert!(app.leaving.is_none());
        assert_eq!(app.opening.as_ref().map(|o| o.path.clone()), Some(other));
    }

    /// A line on the toolbar takes the room left on the controls' row, cut to fit: with a
    /// capture shown in a window too narrow for the words, a failed open of another file leaves
    /// the toolbar one row high and the plot where it was.
    #[test]
    fn a_long_line_leaves_the_toolbar_and_the_plot_in_place() {
        let fixtures = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fixtures"));
        let ctx = Context::default();
        desktop::install(&ctx);
        ctx.enable_accesskit();
        let shown = Capture::open(&ctx, fixtures.join("energy.tickwave"), None).unwrap();
        let mut app = app(Some(shown));
        let size = egui::vec2(1400.0, 700.0);
        let drawn = |app: &mut App| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            let mut eframe = eframe::Frame::_new_kittest();
            let out = annotation_edit::tests::as_frame(|| {
                ctx.run_ui(input, |ui| {
                    eframe::App::logic(app, ui.ctx(), &mut eframe);
                    eframe::App::ui(app, ui, &mut eframe)
                })
            });
            let nodes = labelled(&out);
            out.drop_without_applying_deltas();
            nodes
        };
        let at = |nodes: &[(String, egui::Rect)], label: &str| {
            (nodes.iter())
                .find(|(l, _)| l.starts_with(label))
                .unwrap_or_else(|| panic!("{label} in {nodes:?}"))
                .1
        };
        for _ in 0..5 {
            drawn(&mut app);
        }
        let before = drawn(&mut app);
        let dir = tempfile::tempdir().unwrap();
        let missing = dir
            .path()
            .join("a-recording-whose-name-is-long-enough-not-to-fit.tickwave");
        app.open(&ctx, missing, None, OpenAt::default());
        let t = std::time::Instant::now();
        let after = loop {
            let nodes = drawn(&mut app);
            if app.opening.is_none() {
                break drawn(&mut app);
            }
            assert!(
                t.elapsed() < std::time::Duration::from_secs(20),
                "{nodes:?}"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
        };
        let error = app.error.clone().expect("the open failed");
        let line = at(&after, &error);
        let open = at(&after, "Open…");
        assert_eq!(line.center().y, open.center().y, "on the controls' row");
        assert!(line.right() <= size.x, "cut to the window: {line:?}");
        assert_eq!(at(&after, "Plot."), at(&before, "Plot."), "the plot stays");
    }

    /// An open that fails says why in the Open page's words: on the toolbar's line, read out as
    /// it changes, and with nothing shown, in full in the empty window too, under what it says,
    /// which keeps its place.
    #[test]
    fn a_failed_open_says_why_on_the_toolbar_and_in_the_empty_window() {
        let dir = tempfile::tempdir().unwrap();
        let notes = dir.path().join("notes.tickwave");
        std::fs::write(&notes, "not a recording\n".repeat(4000)).unwrap();
        let said = "notes.tickwave isn't a tickwave recording. The viewer reads .tickwave files, \
                    and converts a capture into one first.";
        let ctx = Context::default();
        desktop::install(&ctx);
        ctx.enable_accesskit();
        let mut app = app(None);
        let hint = "Drop a .tickwave file here or choose Open.";
        let place = |app: &mut App| {
            let nodes = quiet(app, &ctx);
            (nodes.iter()).find(|(l, _)| l == hint).unwrap().1
        };
        let before = place(&mut app);
        app.open(&ctx, notes, None, OpenAt::default());
        let t = std::time::Instant::now();
        while app.opening.is_some() {
            assert!(t.elapsed() < std::time::Duration::from_secs(20), "the open");
            ctx.run_ui(egui::RawInput::default(), |ui| {
                eframe::App::logic(&mut app, ui.ctx(), &mut eframe::Frame::_new_kittest())
            })
            .drop_without_applying_deltas();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(app.error.as_deref(), Some(said));
        let out = frame(&mut app, &ctx, vec![], false, None);
        let update = out.platform_output.accesskit_update.as_ref().unwrap();
        let shown: Vec<(String, bool)> = (update.nodes.iter())
            .filter(|(_, n)| n.role() == egui::accesskit::Role::Label)
            .filter_map(|(_, n)| {
                let text = n.label().or(n.value())?;
                (text == said).then(|| {
                    (
                        text.to_owned(),
                        n.live() == Some(egui::accesskit::Live::Polite),
                    )
                })
            })
            .collect();
        out.drop_without_applying_deltas();
        assert_eq!(
            shown.iter().filter(|(_, live)| *live).count(),
            1,
            "the toolbar's line, read out: {shown:?}"
        );
        assert_eq!(shown.len(), 2, "and in the window: {shown:?}");
        let nodes = quiet(&mut app, &ctx);
        let widest = (nodes.iter())
            .filter(|(l, _)| l == said)
            .map(|(_, r)| r.width())
            .fold(f32::INFINITY, f32::min);
        assert!(widest <= EMPTY_WIDTH, "the window's, wrapped: {widest}");
        assert_eq!(
            place(&mut app),
            before,
            "what the window says keeps its place"
        );
    }

    /// View → Recording details stays as the reader set it when another recording opens: the
    /// panel shows the new recording's details.
    #[test]
    fn recording_details_stay_shown_across_an_open() {
        let fixtures = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fixtures"));
        let ctx = Context::default();
        desktop::install(&ctx);
        ctx.enable_accesskit();
        let shown = Capture::open(&ctx, fixtures.join("identify-swd.tickwave"), None).unwrap();
        let mut app = app(Some(shown));
        press(&mut app, &ctx, "View");
        press(&mut app, &ctx, "Recording details");
        let said = |app: &mut App, words: &str| quiet(app, &ctx).iter().any(|(l, _)| l == words);
        assert!(said(&mut app, "identify-swd.tickwave"), "the panel is on");
        app.open(
            &ctx,
            fixtures.join("energy.tickwave"),
            None,
            OpenAt::default(),
        );
        let t = std::time::Instant::now();
        while app.opening.is_some() {
            assert!(
                t.elapsed() < std::time::Duration::from_secs(20),
                "energy opens"
            );
            ctx.run_ui(egui::RawInput::default(), |ui| {
                eframe::App::logic(&mut app, ui.ctx(), &mut eframe::Frame::_new_kittest())
            })
            .drop_without_applying_deltas();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(said(&mut app, "Recording details"), "still shown");
        assert!(
            said(&mut app, "A synthetic energy capture"),
            "the new recording's"
        );
    }

    /// The window takes the recording's title once it opens, its file's name where it states
    /// none.
    #[test]
    fn the_window_is_titled_by_the_recording() {
        let fixtures = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fixtures"));
        for (name, title) in [
            ("energy.tickwave", "A synthetic energy capture · tickwave"),
            ("identify-swd.tickwave", "identify-swd.tickwave · tickwave"),
        ] {
            let ctx = Context::default();
            let mut app = app(None);
            app.open(&ctx, fixtures.join(name), None, OpenAt::default());
            let t = std::time::Instant::now();
            loop {
                let out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    eframe::App::logic(&mut app, ui.ctx(), &mut eframe::Frame::_new_kittest())
                });
                let titled = commands(out).contains(&egui::ViewportCommand::Title(title.into()));
                if titled {
                    break;
                }
                assert!(app.opening.is_some(), "{name} opened without the title");
                assert!(t.elapsed() < std::time::Duration::from_secs(20), "{name}");
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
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
