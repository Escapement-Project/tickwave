#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod address;
mod annotation_bundle;
mod annotation_edit;
mod asked;
mod behind;
mod browser;
mod capture;
mod capture_list;
mod capture_words;
mod carry;
mod command;
mod convert;
mod corner;
mod dialog;
mod drawn;
mod empty;
mod examples;
mod explain;
mod export_form;
mod facts;
mod figure;
#[cfg(feature = "figures")]
mod figures;
mod files;
mod folders;
mod following;
mod handed;
mod help;
mod http;
mod jobs;
mod keys;
mod leaving;
mod left;
mod lines;
mod links;
mod look;
mod markup;
mod merge;
mod merge_settings;
mod navigation;
mod opening;
mod pick_list;
mod picture;
mod preferences;
mod question;
mod read;
mod recent;
mod reopened;
mod repairing;
mod row;
mod said;
mod save;
mod settings;
mod setup;
mod setup_stand;
mod shared;
mod sidecar;
mod sketch;
mod source;
mod spent;
mod split;
mod spool;
mod tab;
mod tabs;
#[cfg(test)]
mod testing;
mod told;
mod undo;
mod unzipping;
mod window;
mod worked_out;

use std::path::PathBuf;
use std::time::SystemTime;

use address::{AddressForm, Answer};
use asked::Asking;
use behind::Behind;
use clap::Parser;
use command::{Command, Next};
use corner::entries::Off;
use corner::{Corner, Of};
use eframe::egui::{self, Context, Ui};
use escapement_tickwave_desktop::{self as desktop, KeptFace};
use escapement_tickwave_viewing::Places;
use escapement_tickwave_viewing::open::hand_over;
use escapement_tickwave_words::Language;
use folders::dropped_set;
use handed::Handed;
use help::{Help, Page};
use left::{LEFT_OFF, Memory};
use navigation::{OpenAt, parse_cursor, parse_window};
use recent::Recent;
use reopened::{Reopened, TABS};
use settings::{Settings, settings_path, settings_problem};
use shared::{Loaded, Shared};
use tab::Tab;

#[cfg(not(test))]
use escapement_tickwave_desktop::picker;
#[cfg(test)]
use testing::{new_window, picker};

const APP_ID: &str = "io.github.escapement_project.Tickwave";
const TITLE: &str = "tickwave";

#[derive(Parser)]
#[command(
    name = "tickwave-viewer",
    version,
    about = "Open a tickwave capture in the native viewer"
)]
struct Args {
    /// What to open: a finished .tickwave recording, a file or an http:// or https:// address; or
    /// a capture to convert, a folder or a zip, as Open… takes them.
    capture: Option<PathBuf>,
    /// Open with this sidecar's hand-written TOML file: a file, or an address.
    #[arg(long, requires = "capture", value_name = "FILE")]
    sidecar: Option<PathBuf>,
    /// Open at an annotation ID or decoded citation.
    #[arg(long, requires = "capture", value_name = "ID")]
    at: Option<String>,
    /// Open at START..END, both in ticks or both with time units.
    #[arg(long, requires = "capture", value_parser = as_window, value_name = "START..END")]
    window: Option<String>,
    /// Open with a cursor at a time, in ticks or with a unit. Give it twice for A and B.
    #[arg(
        long = "cursor",
        requires = "capture",
        value_parser = as_cursor,
        allow_hyphen_values = true,
        value_name = "TIME"
    )]
    cursors: Vec<String>,
    /// Open on the persistence view the sidecar's `[[persistence]]` table of this ID gives, in
    /// place of the plot. With an ID the sidecar lacks, the plot shows, and the window says so.
    #[arg(long, requires = "capture", value_name = "ID")]
    persistence: Option<String>,
    /// A WASM module of decoders that may be named beside those built in, each as
    /// `<whose>/<decoder>`. Give it again for more modules. Its code reaches nothing but the lines
    /// and items it decodes.
    #[arg(long = "module", requires = "capture", value_name = "FILE")]
    modules: Vec<PathBuf>,
    /// Open a window of its own. Without it, the window that has the recording open comes to the
    /// front, else what's given gets a tab in a window that's there.
    #[arg(long)]
    new_window: bool,
}

/// `text`, where it reads as a window: another viewer is handed it as given.
fn as_window(text: &str) -> Result<String, String> {
    parse_window(text).map(|_| text.to_owned())
}

/// `text`, where it reads as a time.
fn as_cursor(text: &str) -> Result<String, String> {
    parse_cursor(text).map(|_| text.to_owned())
}

impl Args {
    /// Where the capture given opens: `--at`, `--window`, `--cursor` and `--persistence`.
    fn target(&mut self) -> OpenAt {
        OpenAt {
            id: self.at.take(),
            window: self.window.take().and_then(|w| parse_window(&w).ok()),
            cursors: (self.cursors.drain(..))
                .filter_map(|c| parse_cursor(&c).ok())
                .collect(),
            persistence: self.persistence.take(),
        }
    }
}

struct App {
    /// The tab in front, which the window shows, and the others.
    tab: Box<Tab>,
    behind: Behind,
    shared: Shared,
    face: KeptFace,
    corner: Corner,
    help: Help,
    /// What a program asking what the viewer shows is told, and the reader of it.
    asking: Asking,
    /// The programs that have a recording for this window to open.
    handed: Handed,
    /// The tabs, kept for the next start.
    reopened: Reopened,
    spent: spent::Spent,
    /// What the window goes by.
    title: String,
    /// How large text and controls were as last looked at.
    text: f32,
    #[cfg(feature = "figures")]
    figures: Option<figures::Figures>,
}

impl App {
    fn new(ctx: &Context, mut args: Args) -> Self {
        desktop::install(ctx);
        desktop::raise_buttons(ctx);
        desktop::follow_desktop_face(ctx);
        desktop::follow_desktop_motion(ctx);
        // Spool files a run that stopped left behind, off the window's thread.
        let spools = spool::folder();
        let _ = std::thread::Builder::new()
            .name("tickwave spools".into())
            .spawn(move || spool::clean(&spools, spool::AGE, SystemTime::now()));
        let path = settings_path();
        let (settings, error) = match path.as_deref().map(|p| (p, desktop::kept(p))) {
            Some((_, Ok(settings))) => (settings, None),
            Some((p, Err(error))) => (
                Settings::default(),
                Some(settings_problem("read", p, &error)),
            ),
            None => (Settings::default(), None),
        };
        let recent = Recent::load(path.clone());
        let beside = |name| path.as_ref().map(|p| p.with_file_name(name));
        let left = Memory::new(beside(LEFT_OFF));
        let reopened = Reopened::new(beside(TABS));
        ctx.set_zoom_factor(settings.text());
        let mut app = Self {
            tab: Box::default(),
            behind: Behind::default(),
            shared: Shared::new((settings, path.clone()), recent, left, spool::folder()),
            face: KeptFace::load(path),
            corner: Corner::default(),
            help: Help::default(),
            asking: Asking::default(),
            handed: Handed::default(),
            reopened,
            spent: spent::Spent::default(),
            title: TITLE.into(),
            text: ctx.zoom_factor(),
            #[cfg(feature = "figures")]
            figures: figures::Figures::from_env(),
        };
        app.tab.error = error;
        // Without it the viewer is whole but for `tickwave viewing`, which then finds none.
        let _ = app.asking.start(ctx, Places::of_user());
        // And without it, a recording opened from outside gets a window of its own.
        let _ = app.handed.start(ctx, Places::of_user());
        let target = args.target();
        match args.capture {
            Some(capture) => {
                (app.tab).open_given(&mut app.shared, ctx, capture, args.sidecar, target);
                app.load_given(ctx, args.modules);
            }
            None if !args.new_window => app.reopen(),
            None => {}
        }
        app
    }

    /// Gives each capture open the decoders of the modules that have loaded.
    fn take_modules(&mut self) {
        while let Some(Loaded { file, given, gave }) = self.shared.poll_module() {
            if let (true, Err(why)) = (given, &gave) {
                self.tab.error = Some(format!("Couldn't load {file}: {why}"));
            }
            for tab in self.behind.row_mut(&mut self.tab) {
                if let Some(capture) = &mut tab.capture {
                    capture.take_registry(&self.shared.registry);
                    capture.module_loaded(&file, gave.clone());
                }
            }
        }
    }

    /// Does what the reader asked for.
    fn act(&mut self, ctx: &Context, frame: &eframe::Frame, command: Command) {
        let (tab, shared) = (&mut self.tab, &mut self.shared);
        match command {
            Command::Open(next) => tab.open_next(shared, ctx, frame, next),
            Command::Address => {
                if tab.busy(shared).is_none() {
                    match (tab.capture.is_none() || tab.lists()) && tab.opening.is_none() {
                        true => tab.start.focus = true,
                        false => shared.address = Some(AddressForm::default()),
                    }
                }
            }
            Command::Setup => tab.pick_setup(ctx, frame),
            Command::Save(to) => tab.save(shared, ctx, frame, to),
            Command::CancelSave => {
                if let Some(capture) = &mut tab.capture {
                    capture.cancel_save();
                }
            }
            Command::Discard => {
                if let Some(capture) = &mut tab.capture {
                    capture.ask_discard();
                }
            }
            Command::Stop => {
                tab.opening = None;
                self.stopped();
            }
            Command::Back => {
                tab.opening = None;
                if !tab.step_back() {
                    self.stopped();
                }
            }
            Command::List => tab.list(),
            Command::StopRepair => {
                if let Some(repairing) = &tab.repairing {
                    repairing.result.cancel();
                }
            }
            Command::MakeAgain => tab.make_again(shared, ctx),
            Command::Derive(adding) => tab.add_channel(shared, ctx, adding),
            Command::Forget => {
                tab.forget(shared);
                for tab in self.behind.row_mut(tab) {
                    if let Some(capture) = &mut tab.capture {
                        capture.forget();
                    }
                }
            }
            Command::Tab(what) => self.tabs_do(ctx, what),
            Command::NewWindow => {
                if let Err(why) = new_window() {
                    tab.error = Some(format!("Could not open a new window: {why}"));
                }
            }
            Command::Help(page) => {
                if ctx.memory(|m| m.top_modal_layer().is_none()) {
                    self.help.toggle(ctx, page);
                }
            }
            Command::Settings => {
                if ctx.memory(|m| m.top_modal_layer().is_none()) {
                    self.corner.settings(ctx);
                }
            }
        }
    }

    /// The recording's corner, before the recording, and what there is to say beside it.
    fn cornered(&mut self, ui: &mut Ui, pressed: &mut Vec<Command>, theme: usize) {
        let (tab, shared) = (&mut self.tab, &self.shared);
        let off = Off {
            asked: tab.asked(shared),
            busy: tab.busy(shared),
        };
        let listed = tab.set.as_ref().map(|set| set.members.len());
        let lists = tab.lists();
        let Some(capture) = tab.capture.as_mut().filter(|_| !lists) else {
            return;
        };
        let of = Of {
            tab: tab.id,
            capture,
            listed,
            read: &self.asking.read(),
            off,
        };
        let palette = &shared.palettes[theme];
        self.corner.show(ui, palette, of, pressed);
        if let Some(takes) = self.corner.takes(ui.ctx()) {
            tab.tell(shared, ui.ctx(), palette, takes, pressed);
        }
    }

    /// The window over the recording, and the settings, with what the reader sets there.
    fn over(&mut self, ctx: &Context, theme: usize) {
        self.help.show(ctx);
        let was = self.shared.settings.clone();
        let shown = self.tab.capture.as_ref();
        let shown = shown.filter(|_| self.corner.has_settings());
        let mut on = preferences::On {
            held: shown.and_then(|c| c.held(preferences::BARS)),
            settings: &mut self.shared.settings,
            face: &mut self.face,
        };
        let palette = &self.shared.palettes[theme];
        self.corner.show_settings(ctx, palette, &mut on);
        if self.shared.settings == was {
            return;
        }
        if self.shared.settings.text_percent != was.text_percent {
            ctx.set_zoom_factor(self.shared.settings.text());
        }
        if let Some(problem) = self.shared.keep_settings() {
            self.tab.error = Some(problem);
        }
        ctx.request_repaint();
    }

    /// Keeps how large text and controls are, where a key has changed it.
    fn sized(&mut self, ctx: &Context) {
        let now = ctx.zoom_factor();
        if std::mem::replace(&mut self.text, now) == now || now == self.shared.settings.text() {
            return;
        }
        self.shared.settings.text_percent = (now * 100.0).round() as u32;
        if let Some(problem) = self.shared.keep_settings() {
            self.tab.error = Some(problem);
        }
    }

    /// What files dropped on the window ask for, and the window's own keys.
    fn dropped_or_keyed(&mut self, ctx: &Context) -> Vec<Command> {
        let mut asked = Vec::new();
        let dropped: Vec<PathBuf> = ctx.input(|input| {
            (input.raw.dropped_files.iter())
                .map(|file| file.path().to_owned())
                .collect()
        });
        if !dropped.is_empty() {
            match dropped_set(dropped) {
                Ok((paths, folder)) => {
                    asked.push(Command::Open(Next::Dropped(paths, folder)));
                }
                Err(why) => {
                    self.tab.error = Some(format!("Could not read the folder dropped: {why}"));
                }
            }
        }
        let keyed = [
            (keys::OPEN, Command::Open(Next::Pick)),
            (keys::ADDRESS, Command::Address),
            (keys::SAVE, Command::Save(None)),
            (keys::NEW, Command::NewWindow),
            (keys::EVERY, Command::Help(Page::Keys)),
            (keys::SETTINGS, Command::Settings),
        ];
        let tabs = tabs::keyed(ctx, self.behind.place(), self.behind.count());
        asked.extend(tabs.into_iter().map(Command::Tab));
        asked.extend(
            (keyed.into_iter())
                .filter(|&(key, _)| keys::APP.take_once(ctx, keys::ANYWHERE, key))
                .map(|(_, command)| command),
        );
        asked
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.reopened.close(self.as_kept());
        for tab in self.behind.row_mut(&mut self.tab) {
            tab.stop(&mut self.shared);
        }
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &Context, raw: &mut egui::RawInput) {
        if let Some(capture) = &mut self.tab.capture {
            capture.picture.before(ctx, raw);
        }
        self.spent.before(ctx, raw, &self.tab);
    }

    fn logic(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        self.asking.hear(ctx, &mut self.tab);
        self.asking.answer(&self.behind, &self.tab);
        self.take_handed(ctx, frame);
        self.face.wear(ctx);
        self.sized(ctx);
        self.take_modules();
        if let Some(problem) = self.shared.poll_served() {
            self.tab.error = Some(problem);
        }
        self.tab.wake(&mut self.shared, ctx);
        for tab in self.behind.row_mut(&mut self.tab) {
            tab.go_on(&mut self.shared, ctx);
        }
        self.open_asked(ctx);
        self.keep_up(ctx);
        self.give_room();
        self.name_window(ctx);
        self.reopened.keep(self.as_kept());
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        #[cfg(feature = "figures")]
        let began = figures::now();
        if let Some(capture) = &mut self.tab.capture {
            capture.take_registry(&self.shared.registry);
            // What it is to go to may be an item of a decoder that is still loading.
            if !self.shared.loading() {
                capture.poll_navigation();
            }
        }
        let ctx = ui.ctx().clone();
        let mut pressed = self.dropped_or_keyed(&ctx);
        // The window's close asks first where it would lose the annotations' changes.
        let closing = ctx.input(|i| i.viewport().close_requested()) && !self.shared.closing;
        if closing && self.asks_to_close() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        let theme = usize::from(ctx.theme() == egui::Theme::Dark);
        let off = self.tab.asked(&self.shared);
        let tabs = self.behind.shown(&self.tab);
        let does = tabs::row(ui, &tabs, self.behind.place(), off);
        pressed.extend(does.into_iter().map(Command::Tab));
        self.spent.tabs = ui.available_rect_before_wrap().top();
        // Each tab's controls are its own: what one had the focus on, or scrolled, isn't another's.
        let under = egui::UiBuilder::new()
            .id_salt(self.tab.id)
            .max_rect(ui.available_rect_before_wrap());
        let ui = &mut ui.new_child(under);
        if let Some(capture) = &mut self.tab.capture {
            capture.heed(&self.shared.settings);
        }
        self.cornered(ui, &mut pressed, theme);
        self.tab.start.back = self.tab.step().or_else(|| self.asker());
        let (tab, shared) = (&mut self.tab, &mut self.shared);
        if let Some((by, at)) = tab.under_the_tabs(shared, ui, &mut pressed, theme) {
            self.corner.drops_from(by, at);
        }
        for command in pressed {
            self.act(&ctx, frame, command);
        }
        let (tab, shared) = (&mut self.tab, &mut self.shared);
        let form = shared.address.as_mut();
        if let Some(answer) = form.and_then(|form| form.show(&ctx, &shared.palettes[theme])) {
            shared.address = None;
            if let Answer::Open(next) = answer {
                tab.open_next(shared, &ctx, frame, next);
            }
        }
        tab.ask_to_leave(shared, &ctx, frame, theme);
        tab.export_form(shared, &ctx, frame, theme);
        tab.hand_on(shared, &ctx, frame);
        self.ask_over_all(&ctx, theme);
        self.let_go();
        self.open_asked(&ctx);
        self.over(&ctx, theme);
        desktop::focus_ring(&ctx);
        #[cfg(feature = "figures")]
        if let Some(figures) = &mut self.figures {
            let drawn = self
                .tab
                .capture
                .as_ref()
                .map(capture::Capture::figures_line);
            figures.frame(
                began,
                frame.info().cpu_usage,
                drawn.as_deref().unwrap_or(""),
            );
        }
    }
}

/// The program started again, with nothing open.
#[cfg(not(test))]
fn new_window() -> std::io::Result<()> {
    let mut window = std::process::Command::new(std::env::current_exe()?)
        .arg("--new-window")
        .spawn()?;
    // Waited for, as Unix keeps a process that ended until its parent asks.
    std::thread::Builder::new()
        .name("tickwave window".into())
        .spawn(move || window.wait())?;
    Ok(())
}

/// tickwave's app icon, the design tokens' 128 px rendering.
fn icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../icons/tickwave-128.png"))
        .expect("the icon is a PNG; tests::the_icon_decodes checks it")
}

/// Says the texts in the language whose file `TICKWAVE_LANGUAGE` names, for its translator to try.
fn speak() {
    let Some(file) = std::env::var_os("TICKWAVE_LANGUAGE") else {
        return;
    };
    let read = std::fs::read_to_string(&file).map_err(|e| e.to_string());
    match read.and_then(|json| Language::read(&json)) {
        Ok(language) => escapement_tickwave_words::speak(Some(language)),
        Err(why) => eprintln!("tickwave-viewer: {}: {why}", file.display()),
    }
}

fn main() -> eframe::Result {
    let args = Args::parse();
    speak();
    if handed::request(&args).is_some_and(|request| hand_over(&request)) {
        return Ok(());
    }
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
mod tests;
