//! The tables of keys hold every key there is: each does something where its table says it works,
//! and a key no table gives a place does nothing there.
//!
//! What a key did is told by what the reader then sees and hears: every node AccessKit is given,
//! every text painted and where, the focus, the window, the cursors, a file dialog, and what the
//! app asked of its window.

use egui::accesskit::{self, Role};
use egui::{Event, Key, Modifiers};
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_egui::Progress;
use escapement_tickwave_egui::keys::{self as places, KEYS, Keys, Place, Press};

use std::sync::Mutex;

use super::adding::showing;
use super::converting::settled;
use super::merging::merging;
use super::shaping::{nodes, right_click};
use super::*;
use crate::keys::{ANYWHERE, APP, FIELDS, HELP, TABS};

/// The app with one place's keys to try, the focus there.
struct Scene {
    _dir: Option<tempfile::TempDir>,
    ctx: Context,
    app: App,
    /// What the last frame left of the events it was sent.
    left: Arc<Mutex<Vec<Event>>>,
}

/// A control by its role, where others' names start as its does, and the start of its name.
struct Control(Option<Role>, &'static str);

impl Scene {
    fn new(ctx: Context, app: App, dir: Option<tempfile::TempDir>) -> Self {
        let left = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&left);
        // Within the frame: one drawn over again is given its events the first time only.
        let read = move |ui: &mut Ui| kept.lock().unwrap().extend(ui.input(|i| i.events.clone()));
        ctx.on_end_pass("what is left", Arc::new(read));
        let mut scene = Self {
            _dir: dir,
            ctx,
            app,
            left,
        };
        scene.still();
        scene
    }

    /// `fixture` as it opens, a stretch in its middle shown.
    fn recording(fixture: &str, sidecar: Option<PathBuf>) -> Self {
        let ctx = desktop_context();
        let path = crate::testing::fixture(fixture);
        let mut app = app(Some(Capture::open(&ctx, path, sidecar).unwrap()));
        settled(&mut app, &ctx, fixture);
        let mut scene = Self::new(ctx, app, None);
        scene.middle();
        scene
    }

    /// A recording that nothing more is written of, a stretch of it shown.
    fn followed() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("growing.tickwave");
        crate::testing::Recorder::new(path.clone()).write(2_000);
        let (ctx, mut app) = (desktop_context(), app(None));
        app.shared.spools = dir.path().to_path_buf();
        app.tab
            .open(&mut app.shared, &ctx, path, None, OpenAt::default());
        run_until(&mut app, &ctx, SIZE, "the last of it", |app| {
            app.tab.to_repair().is_some()
        });
        let mut scene = Self::new(ctx, app, Some(dir));
        scene.capture().set_window(500_000..900_000);
        scene.still();
        scene
    }

    /// The form of a new note from A to B, the first of its fields with the focus.
    fn writing(&mut self) {
        annotations(&mut self.app, &self.ctx);
        self.capture().place_cursors([600_000, 700_000]);
        self.click(Control(Some(Role::Button), "New…"));
        until(&mut self.app, &self.ctx, "the form", |app| {
            app.tab.capture.as_ref().unwrap().editing()
        });
        self.still();
    }

    fn capture(&mut self) -> &mut Capture {
        self.app.tab.capture.as_mut().unwrap()
    }

    fn middle(&mut self) {
        let all = self.capture().extent().unwrap();
        let part = (all.end - all.start) / 5;
        self.capture()
            .set_window(all.start + 2 * part..all.start + 3 * part);
        self.still();
    }

    /// Two recordings merged, a channel of the first kept in part.
    fn merging() -> Self {
        let ctx = desktop_context();
        let (dir, app) = merging(&ctx);
        let mut scene = Self::new(ctx, app, Some(dir));
        let shaping = scene.capture().stage.shaping_mut().unwrap();
        shaping.shape.set_keep(1, Some(377_050_000..500_000_000));
        scene.still();
        scene
    }

    /// A persistence view, zoomed in on, with the focus.
    fn folded() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let sidecar = dir.path().join("folded.annotations.toml");
        let text = "format = \"tickwave-annotations/1.3\"\n\
                    recording_id = \"blake3:9e71183051c6054d8da817e686ce27f3ec68d9ec9e24efcfbe9535ef8fc72493\"\n\n\
                    [[persistence]]\nid = \"rails\"\nanchor = \"EN:edge\"\n\
                    around = \"-2ms..4ms\"\ntraces = [{ channel = \"V5\" }]\n";
        std::fs::write(&sidecar, text).unwrap();
        let (ctx, mut app) = (desktop_context(), app(None));
        let at = OpenAt {
            persistence: Some("rails".into()),
            ..OpenAt::default()
        };
        app.tab.open_given(
            &mut app.shared,
            &ctx,
            crate::testing::fixture("overlaid.tickwave"),
            Some(sidecar),
            at,
        );
        run_until(&mut app, &ctx, SIZE, "the view", |app| {
            app.tab.capture.is_some()
        });
        let mut scene = Self::new(ctx, app, Some(dir)).at(Control(None, "Persistence view of"));
        scene.press_key(Key::Plus);
        scene
    }

    /// Two decoders: SWD, and a UART over its data line, whose items read as text.
    fn decoding() -> Self {
        let ctx = desktop_context();
        let mut app = showing(&ctx, &crate::testing::fixture("identify-swd.tickwave"));
        let tables = "[[decode]]\nid = \"swd\"\nlabel = \"first\"\ndecoder = \"swd\"\nversion = 1\n\
                      inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n\
                      [[decode]]\nid = \"uart\"\nlabel = \"second\"\ndecoder = \"uart\"\nversion = 1\n\
                      inputs = { line = \"SWDIO\" }\nsettings = { baud = 4000000 }\n";
        let recipe = Recipe::parse(tables).unwrap();
        app.tab.capture.as_mut().unwrap().decode_with(&ctx, recipe);
        until(&mut app, &ctx, "the decode", |app| {
            let (decode, ..) = app.tab.capture.as_ref().unwrap().decoding().unwrap();
            match decode.progress() {
                Progress::Running(reached) => reached.iter().all(|r| r.finished.is_some()),
                _ => false,
            }
        });
        app.tab
            .capture
            .as_mut()
            .unwrap()
            .set_window(376_700_000..380_000_000);
        let mut scene = Self::new(ctx, app, None);
        // The list of errors says how much of the recording it has looked through, up to all of it.
        open_list(&mut scene.app, List::Errors);
        scene.find(Control(Some(Role::ListBox), "errors"));
        let share = |n: &crate::testing::Node| n.role == Role::Label && n.value.ends_with(" %");
        let started = std::time::Instant::now();
        while nodes(&mut scene.app, &scene.ctx).iter().any(share) {
            assert!(started.elapsed() < crate::testing::HANGS, "the errors");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        scene.capture().shelf_mut().open(None);
        scene.still();
        scene
    }

    /// `decoding` with the list of the decoder `id` open.
    fn listing(id: &str) -> Self {
        let mut scene = Self::decoding();
        open_list(&mut scene.app, List::Decoder(id.into()));
        scene.still();
        scene
    }

    /// A recording in the first of `count` tabs, the others empty.
    fn tabbed(count: usize) -> Self {
        let mut scene = Self::recording("identify-swd.tickwave", None);
        for _ in 1..count {
            scene.app.behind.add_behind(Box::default());
        }
        scene.still();
        scene
    }

    /// `listing` with the first row's item on its card.
    fn item() -> Self {
        let mut scene = Self::listing("swd").at(Control(Some(Role::ListBox), "first"));
        scene.press_key(Key::Enter);
        scene
    }

    /// The list of a sidecar's two notes, the pointer's row or the keys' at one of them.
    fn notes(press: Press) -> Self {
        let sidecar = crate::testing::fixture("persistence.annotations.toml");
        let mut scene = Self::recording("identify-swd.tickwave", Some(sidecar));
        annotations(&mut scene.app, &scene.ctx);
        scene.still();
        let mut scene = scene.at(Control(Some(Role::ListBox), "notes"));
        // The second of the file's two comes first, and can only go up.
        scene.press_key(Key::ArrowDown);
        if press == crate::keys::DOWN {
            scene.press_key(Key::ArrowDown);
        }
        scene
    }

    /// The list A to B, lower than its rows, and narrower than its columns beside a note's card.
    fn measuring() -> Self {
        let mut scene = Self::recording("energy.tickwave", None);
        scene.app.shared.shelf = Some(180.0);
        let length = scene.capture().extent().unwrap().end;
        scene.capture().place_cursors([0, length - 1]);
        annotations(&mut scene.app, &scene.ctx);
        scene.still();
        let mut scene = scene.at(Control(Some(Role::ListBox), "notes"));
        scene.press_key(Key::Enter);
        open_list(&mut scene.app, List::Cursors);
        scene.still();
        scene
    }

    /// The form for a digital channel from V, its edges counted.
    fn digital() -> Self {
        let mut scene = Self::recording("energy.tickwave", None);
        assert!(right_click(&mut scene.app, &scene.ctx, "V"));
        press(&mut scene.app, &scene.ctx, "Digital from V\u{2026}");
        let counted = |n: &crate::testing::Node| n.value.ends_with(" edges");
        let started = std::time::Instant::now();
        while !nodes(&mut scene.app, &scene.ctx).iter().any(counted) {
            assert!(started.elapsed() < crate::testing::HANGS, "the edges");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        scene.still();
        scene
    }

    /// What the reader sees and hears after a frame of `events`.
    fn frame(&mut self, events: Vec<Event>) -> String {
        self.left.lock().unwrap().clear();
        let out = frame(&mut self.app, &self.ctx, events, false, None);
        let update = out.platform_output.accesskit_update.as_ref().unwrap();
        let mut seen: Vec<String> = (update.nodes.iter())
            .map(|(id, node)| format!("{id:?} {node:?}"))
            .collect();
        // In no order.
        seen.sort_unstable();
        seen.push(format!("focus {:?}", update.focus));
        for shape in &out.shapes {
            painted(&shape.shape, &mut seen);
        }
        let asked = out.viewport_output.values().flat_map(|v| &v.commands);
        seen.extend(asked.map(|c| format!("asked {c:?}")));
        if let Some(capture) = &self.app.tab.capture {
            seen.push(format!("{:?} {:?}", capture.window(), capture.placed()));
        }
        seen.push(format!("dialog {}", self.app.tab.dialog.is_some()));
        seen.push(format!("zoom {}", self.ctx.zoom_factor()));
        seen.push(format!("windows {}", crate::testing::WINDOWS.get()));
        out.drop_without_applying_deltas();
        seen.join("\n")
    }

    /// Frames until what shows stands still, which it returns.
    fn still(&mut self) -> String {
        let started = std::time::Instant::now();
        let (mut was, mut same) = (String::new(), 0);
        while same < 8 {
            assert!(started.elapsed() < crate::testing::HANGS, "never still");
            let now = self.frame(vec![]);
            let busy = (self.app.tab.capture.as_ref())
                .is_some_and(|c| c.viewer_busy() || c.notes_busy() || c.reading_notes());
            same = if now == was && !busy { same + 1 } else { 0 };
            was = now;
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        was
    }

    /// The control's node, and where it is, once it's there: a list is as its rows are read.
    fn find(&mut self, Control(role, start): Control) -> (accesskit::NodeId, egui::Rect) {
        let words = |n: &accesskit::Node| {
            let shown = (n.role() == Role::Label).then(|| n.value()).flatten();
            let words = n.label().or(n.placeholder()).or(shown);
            words.map(str::to_owned)
        };
        let is = |n: &accesskit::Node| {
            words(n).is_some_and(|l| l.starts_with(start)) && role.is_none_or(|r| n.role() == r)
        };
        let started = std::time::Instant::now();
        let update = loop {
            let out = frame(&mut self.app, &self.ctx, vec![], false, None);
            let update = out.platform_output.accesskit_update.clone().unwrap();
            out.drop_without_applying_deltas();
            if update.nodes.iter().any(|(_, n)| is(n)) || started.elapsed() > crate::testing::HANGS
            {
                break update;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        };
        let found: Vec<_> = update.nodes.iter().filter(|(_, n)| is(n)).collect();
        let whole = (found.iter()).any(|(_, n)| words(n).as_deref() == Some(start));
        let found: Vec<_> = (found.into_iter())
            .filter(|(_, n)| !whole || words(n).as_deref() == Some(start))
            .collect();
        // Of two, the nodes' order picks one, which isn't the same on every machine.
        let [(id, node)] = found[..] else {
            let labels: Vec<_> = (update.nodes.iter())
                .filter_map(|(_, n)| Some(format!("{:?} {}", n.role(), words(n)?)))
                .collect();
            panic!("{} called {start} in {labels:?}", found.len());
        };
        (*id, crate::testing::rect(node.bounds().unwrap()))
    }

    /// With the focus on `control`, as a screen reader puts it there.
    fn at(mut self, control: Control) -> Self {
        let start = control.1;
        let (id, _) = self.find(control);
        self.send(Event::AccessKitActionRequest(accesskit::ActionRequest {
            action: accesskit::Action::Focus,
            target_tree: accesskit::TreeId::ROOT,
            target_node: id,
            data: None,
        }));
        // Past what a view says of its keys as the focus comes, for a few seconds.
        let later = self.ctx.input(|i| i.time) + 60.0;
        frame_at(&mut self.app, &self.ctx, later);
        self.still();
        let focused = self.ctx.memory(egui::Memory::focused);
        assert_eq!(focused.map(|f| f.accesskit_id()), Some(id), "{start}");
        self
    }

    /// The pointer pressed at `from` and moved `by`, still held.
    fn drag(&mut self, from: egui::Pos2, by: egui::Vec2) {
        let mut click = crate::testing::click(from);
        click.pop();
        click.push(vec![Event::PointerMoved(from + by)]);
        for events in click {
            self.frame(events);
        }
        self.still();
    }

    fn press_key(&mut self, key: Key) {
        self.send(held(key, Modifiers::NONE));
        self.still();
    }

    fn click(&mut self, control: Control) {
        let at = self.find(control).1.center();
        click(&mut self.app, &self.ctx, at);
        self.still();
    }

    fn send(&mut self, event: Event) {
        self.frame(vec![event]);
    }
}

/// Every text and box in `shape`, and where: what the arrows are at in a list is a box behind it.
fn painted(shape: &egui::Shape, seen: &mut Vec<String>) {
    match shape {
        egui::Shape::Text(t) => seen.push(format!("{:?} at {:?}", t.galley.text(), t.pos)),
        egui::Shape::Rect(r) => seen.push(format!("{:?} at {:?}", r.fill, r.rect)),
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| painted(s, seen)),
        _ => {}
    }
}

/// `press` as egui is given it.
fn event(press: Press) -> Event {
    let ctrl = Modifiers {
        ctrl: true,
        command: true,
        ..Modifiers::NONE
    };
    let (key, modifiers) = match press {
        Press::Key(key) => (key, Modifiers::NONE),
        Press::Shift(key) => (key, Modifiers::SHIFT),
        Press::Alt(key) => (key, Modifiers::ALT),
        Press::Command(key) => (key, ctrl),
        Press::Ctrl(key) => (key, ctrl),
        Press::CommandShift(key) | Press::CtrlShift(key) => (key, ctrl | Modifiers::SHIFT),
        Press::Typed(c) => return Event::Text(c.into()),
    };
    held(key, modifiers)
}

fn held(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

/// `place` with the focus in it, where `press` has something to do.
fn scene(place: Place, press: Press) -> Scene {
    let swd = || Scene::recording("identify-swd.tickwave", None);
    let a = |role, name| Control(Some(role), name);
    let any = |name| Control(None, name);
    match place {
        ANYWHERE if press == crate::keys::SAVE => {
            let (dir, ctx, app) = shown(true);
            Scene::new(ctx, app, Some(dir))
        }
        ANYWHERE if press == crate::keys::FOLLOW => Scene::followed(),
        ANYWHERE if [crate::keys::UNDO, crate::keys::REDO].contains(&press) => {
            let mut scene = Scene::merging().at(any("Move SWDIO,"));
            scene.press_key(Key::ArrowUp);
            if press == crate::keys::REDO {
                scene.send(event(crate::keys::UNDO));
                scene.still();
            }
            scene
        }
        ANYWHERE if matches!(press, Press::Ctrl(Key::Tab) | Press::CtrlShift(Key::Tab)) => {
            Scene::tabbed(3)
        }
        ANYWHERE if crate::keys::PICK_TAB.contains(&press) => {
            let mut scene = Scene::tabbed(9);
            if press == crate::keys::PICK_TAB[0] {
                scene.app.tabs_do(&scene.ctx, Do::Show(1));
            }
            scene
        }
        TABS => Scene::tabbed(3).at(a(Role::Tab, "identify-swd.tickwave")),
        ANYWHERE => {
            let mut scene = swd();
            if press == Press::Command(Key::Num0) {
                scene.send(event(Press::Command(Key::Plus)));
            }
            match press {
                Press::Key(Key::Enter | Key::Space) => scene.at(a(Role::Button, "identify-swd")),
                crate::keys::FORWARD => {
                    scene.press_key(Key::Backspace);
                    scene
                }
                _ => scene,
            }
        }
        places::PLOT => {
            let mut scene = swd().at(any("Plot."));
            if press == Press::Key(Key::Escape) {
                scene.press_key(Key::Enter);
            }
            scene
        }
        places::STRIP => swd().at(a(Role::Group, "The whole capture")),
        places::EDGE => {
            let mut scene = swd().at(any("Height of SWDIO"));
            if press == Press::Key(Key::Enter) {
                scene.press_key(Key::ArrowDown);
            }
            scene
        }
        places::SCALE => {
            let mut scene = Scene::recording("energy.tickwave", None).at(any("Scale of V"));
            match press {
                Press::Key(Key::Enter) => scene.press_key(Key::Plus),
                // It starts at the whole range.
                Press::Key(Key::Home) => scene.press_key(Key::Enter),
                _ => {}
            }
            scene
        }
        // The last row: one up, it has somewhere to go down to.
        places::GRIP => {
            let mut scene = Scene::merging().at(any("Move SWDIO,"));
            if press == Press::Key(Key::ArrowDown) {
                scene.press_key(Key::ArrowUp);
            }
            scene
        }
        places::HEAD => Scene::merging().at(any("Move energy.tickwave,")),
        places::BAR => {
            let mut scene = Scene::merging();
            scene.click(a(Role::Button, "SWDIO"));
            let end = match press {
                Press::Key(Key::End) => "End of what is kept of SWDIO",
                _ => "Start of what is kept of SWDIO",
            };
            scene.at(any(end))
        }
        places::KEPT => {
            let mut scene = Scene::merging();
            let shaping = scene.capture().stage.shaping_mut().unwrap();
            let all = 377_050_000..500_000_000;
            for channel in 0..7 {
                shaping.shape.set_keep(channel, Some(all.clone()));
            }
            scene.still();
            match press {
                Press::Key(Key::End) => scene.at(a(Role::Slider, "End of what is kept")),
                _ => scene.at(a(Role::Slider, "Start of what is kept")),
            }
        }
        FIELDS => {
            let mut scene = Scene::merging();
            scene.click(any("Name for SWCLK"));
            scene
        }
        places::DRAG => {
            let mut scene = Scene::merging();
            let grip = scene.find(any("Move SWDIO,")).1;
            scene.drag(grip.center(), egui::vec2(60.0, 0.0));
            scene
        }
        places::NAME => Scene::decoding().at(a(Role::Button, "first")),
        places::ROW => Scene::recording("energy.tickwave", None).at(any("Move I")),
        // What stands beside the cursors.
        places::VIEW if matches!(press, Press::Key(Key::M | Key::E)) => {
            let mut scene = swd().at(any("Plot."));
            scene.press_key(Key::Enter);
            scene.press_key(Key::ArrowRight);
            scene.send(held(Key::Enter, Modifiers::SHIFT));
            until(
                &mut scene.app,
                &scene.ctx,
                "A and B on their edges",
                |app| {
                    (app.tab.capture.as_ref())
                        .is_some_and(|c| c.placed().iter().all(Option::is_some))
                },
            );
            scene
        }
        places::VIEW => swd(),
        places::SHELF_ANY => {
            let mut scene = Scene::listing("swd").at(a(Role::Button, "identify-swd"));
            scene.press_key(Key::N);
            scene.press_key(Key::N);
            scene
        }
        places::LIST => {
            let mut scene = Scene::listing("swd").at(a(Role::ListBox, "first"));
            scene.press_key(Key::PageDown);
            scene
        }
        places::NOTES => Scene::notes(press),
        places::TEXT => {
            let mut scene = Scene::listing("uart");
            // Too low for all its lines.
            scene.app.shared.shelf = Some(160.0);
            scene.click(a(Role::Button, "As text"));
            let mut scene = scene.at(any("Lines"));
            scene.press_key(Key::ArrowDown);
            scene
        }
        places::CELLS => {
            let mut scene = Scene::item().at(a(Role::Group, "What it holds"));
            if matches!(press, Press::Key(Key::ArrowLeft | Key::Home)) {
                scene.press_key(Key::ArrowRight);
            }
            scene
        }
        places::HEADING => Scene::item().at(a(Role::Heading, "")),
        places::FIND => {
            let mut scene = Scene::decoding();
            scene.send(Event::Text("/".into()));
            scene.send(Event::Text("read".into()));
            scene.find(a(Role::ListBox, "found"));
            scene.still();
            scene
        }
        places::SHELF => Scene::listing("swd").at(a(Role::Button, "Shut the list")),
        places::SHELF_EDGE => {
            let mut scene = Scene::listing("swd").at(any("Height of the shelf"));
            if press == Press::Key(Key::Enter) {
                scene.press_key(Key::ArrowDown);
            }
            scene
        }
        places::MENU => {
            let (dir, ctx, app) = shown(true);
            let mut scene =
                Scene::new(ctx, app, Some(dir)).at(a(Role::Button, super::unsaved::WAYS));
            scene.press_key(Key::Enter);
            scene.press_key(Key::ArrowDown);
            scene
        }
        places::CHOICES => {
            let mut scene = swd();
            scene.writing();
            scene.click(a(Role::TextInput, "Kind"));
            scene
        }
        // Of its fields, the one of several lines.
        places::FORM if press == Press::Command(Key::Enter) => {
            let mut scene = swd();
            scene.writing();
            scene.send(Event::Text("words".into()));
            scene.click(a(Role::MultilineTextInput, "More"));
            scene
        }
        places::FORM => {
            let mut scene = swd();
            scene.send(event(crate::keys::ADDRESS));
            scene.send(Event::Text("nowhere".into()));
            scene
        }
        places::TIME => {
            let mut scene = swd().at(any("Plot."));
            scene.press_key(Key::Enter);
            scene.click(any("Cursor A, "));
            scene
        }
        places::TABLE => {
            let mut scene = Scene::measuring().at(a(Role::Region, "What each channel does"));
            match press {
                Press::Key(Key::ArrowUp | Key::PageUp | Key::Home) => scene.press_key(Key::End),
                Press::Key(Key::ArrowLeft) => scene.press_key(Key::ArrowRight),
                _ => {}
            }
            scene
        }
        places::LIMIT => {
            let mut scene = swd();
            scene.click(a(Role::Button, "time between two wires"));
            scene.still();
            scene.click(a(Role::TextInput, "Limit"));
            match press {
                Press::Key(Key::ArrowUp | Key::ArrowDown) => scene.press_key(Key::ArrowDown),
                _ => scene.send(Event::Text("20 ns".into())),
            }
            scene
        }
        places::LEVEL => {
            let mut scene = Scene::measuring();
            scene.click(a(Role::Button, "Rise and fall times of V"));
            scene.click(a(Role::TextInput, "Higher level of V"));
            scene.send(Event::Text("80 %".into()));
            scene
        }
        places::MADE if press == Press::Key(Key::Enter) => {
            let mut scene = Scene::digital().at(a(Role::TextInput, "High from"));
            scene.send(held(Key::A, Modifiers::COMMAND));
            scene.send(Event::Text("3300 mV".into()));
            scene
        }
        places::MADE => Scene::digital().at(a(Role::Slider, "high")),
        // Its page, not at its start nor its end.
        HELP => {
            let mut scene = swd();
            scene.send(event(crate::keys::EVERY));
            scene.still();
            scene.press_key(Key::PageDown);
            scene
        }
        place => panic!("no scene for {place:?}: a key is given there, so it needs one"),
    }
}

fn every() -> impl Iterator<Item = &'static Keys> {
    APP.0.iter().chain(KEYS.0)
}

/// What `test` says is wrong of each of `all`, several at a time.
fn wrong<T: Sync>(all: &[T], test: impl Fn(&T) -> Option<String> + Sync) -> Vec<String> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let wrong = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                while let Some(one) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let said = test(one);
                    wrong.lock().unwrap().extend(said);
                }
            });
        }
    });
    wrong.into_inner().unwrap()
}

/// What is wrong where `press` does nothing in `scene`, however long that is waited for: a scene
/// changes only by what is done in it.
fn idle(scene: &mut Scene, keys: &Keys, press: Press) -> Option<String> {
    let before = scene.still();
    // What closes the window says so in the press's frame alone.
    if scene.frame(vec![event(press)]).contains("asked Close") {
        return None;
    }
    let started = std::time::Instant::now();
    while started.elapsed() < crate::testing::HANGS {
        if scene.still() != before {
            return None;
        }
    }
    Some(format!(
        "{press:?} at {:?} did nothing, which the table says does this: {}",
        keys.place.0.english(),
        keys.does.english()
    ))
}

#[test]
fn every_key_in_the_tables_does_something_where_it_says() {
    let all: Vec<_> = (every())
        .flat_map(|k| k.presses.iter().map(move |&press| (k, press)))
        .collect();
    let idle = wrong(&all, |&(keys, press)| {
        idle(&mut scene(keys.place, press), keys, press)
    });
    assert!(idle.is_empty(), "{idle:#?}");
}

/// But for the edges', which a persistence view has none of.
#[test]
fn a_persistence_view_takes_the_plots_keys() {
    let all: Vec<_> = (KEYS.of(places::PLOT))
        .flat_map(|k| k.presses.iter().map(move |&press| (k, press)))
        .filter(|(_, press)| !matches!(press, Press::Typed(_)))
        .collect();
    let mut idle = wrong(&all, |&(keys, press)| {
        let mut scene = Scene::folded();
        if press == Press::Key(Key::Escape) {
            scene.press_key(Key::Enter);
        }
        idle(&mut scene, keys, press)
    });
    idle.extend(taken(places::PLOT, Scene::folded));
    assert!(idle.is_empty(), "{idle:#?}");
}

/// The places whose keys work in `place` too: where the focus is in one place inside another.
fn also(place: Place) -> &'static [Place] {
    match place {
        places::NOTES => &[places::LIST, places::SHELF, places::SHELF_ANY],
        places::LIST | places::TEXT | places::SHELF_EDGE | places::CELLS | places::HEADING => {
            &[places::SHELF, places::SHELF_ANY]
        }
        places::SHELF => &[places::SHELF_ANY],
        // M too: it's there with a cursor placed.
        places::TABLE => &[places::SHELF, places::SHELF_ANY, places::VIEW],
        // Of what a note has made unsaved, which stands selected where A is.
        places::MENU => &[places::SHELF_ANY, places::VIEW],
        places::FIND | places::LIMIT | places::LEVEL => &[places::SHELF],
        places::DRAG => &[places::GRIP],
        _ => &[],
    }
}

/// Whether a table gives `place` the key, by its own line or by one for wherever the focus is.
fn given(place: Place, key: Key, held: Modifiers) -> bool {
    let (ctrl, alt, shift) = (held.command, held.alt, held.shift);
    // egui's own two, which it takes whatever else is held.
    let zooms = [Key::Plus, Key::Equals, Key::Minus, Key::Num0, Key::Q];
    if ctrl && zooms.contains(&key) {
        return true;
    }
    every()
        .filter(|k| k.place == place || k.place == ANYWHERE || also(place).contains(&k.place))
        .flat_map(|k| k.presses)
        .any(|&press| match press {
            Press::Key(k) => k == key && !ctrl && !alt,
            Press::Shift(k) => k == key && !ctrl && !alt && shift,
            Press::Alt(k) => k == key && alt && !ctrl && !shift,
            Press::Command(k) | Press::Ctrl(k) => k == key && ctrl && !alt && !shift,
            Press::CommandShift(k) | Press::CtrlShift(k) => k == key && ctrl && !alt && shift,
            Press::Typed(_) => false,
        })
}

/// Whether a table gives `place` the character: `/` works wherever the focus is but in a field, or
/// on what takes every key there is.
fn typed_in(place: Place, c: char) -> bool {
    let gives = |place| KEYS.of(place).any(|k| k.presses.contains(&Press::Typed(c)));
    gives(place) || (!TYPED.contains(&place) && gives(places::VIEW))
}

/// The places that are fields, which take what is typed in them.
const TYPED: [Place; 7] = [
    FIELDS,
    places::FIND,
    places::CHOICES,
    places::FORM,
    places::TIME,
    places::LIMIT,
    places::LEVEL,
];

/// Every key and character no table gives `place`.
fn lacking(place: Place) -> Vec<Event> {
    let command = Modifiers {
        ctrl: true,
        command: true,
        ..Modifiers::NONE
    };
    let holds = [Modifiers::NONE, command, Modifiers::ALT];
    let keys = (Key::ALL.iter().copied())
        .flat_map(|key| holds.map(|h| [(key, h), (key, h | Modifiers::SHIFT)]))
        .flatten()
        .filter(|&(key, h)| !given(place, key, h))
        .map(|(key, h)| held(key, h));
    let typed = ('!'..='~')
        .filter(|&c| !typed_in(place, c))
        .map(|c| Event::Text(c.into()));
    keys.chain(typed).collect()
}

/// Whether egui acts on it at any control that has the focus, whatever else is held: Enter and
/// Space press the control, an arrow goes to the next one that way, and Escape lets go of it.
fn eguis(event: &Event) -> bool {
    let keys = [
        Key::Enter,
        Key::Space,
        Key::Escape,
        Key::ArrowUp,
        Key::ArrowDown,
        Key::ArrowLeft,
        Key::ArrowRight,
    ];
    matches!(event, Event::Key { key, .. } if keys.contains(key))
}

/// What is wrong where `scene` takes a key no table gives `place`, or acts on one.
fn taken(place: Place, scene: impl Fn() -> Scene) -> Option<String> {
    let mut sent = lacking(place);
    // egui's own, whatever is held with them: Escape closes a sheet, and leaves a field, as Enter does.
    let closes: &[Key] = match place {
        places::FORM | places::BAR => &[Key::Escape],
        places::TIME => &[Key::Enter],
        FIELDS => &[Key::Enter, Key::Escape],
        _ => &[],
    };
    sent.retain(|e| !matches!(e, Event::Key { key, .. } if closes.contains(key)));
    let mut at = scene();
    at.frame(sent.clone());
    let mut left = at.left.lock().unwrap().clone();
    for event in &mut left {
        // egui's say, of a key pressed twice in a frame.
        if let Event::Key { repeat, .. } = event {
            *repeat = false;
        }
    }
    let gone: Vec<_> = sent.iter().filter(|e| !left.contains(e)).collect();
    if !gone.is_empty() {
        return Some(format!("{:?} takes {gone:?}", place.0));
    }
    if TYPED.contains(&place) {
        return None;
    }
    // Any key shows where the focus is, after the pointer.
    let shown = || {
        let mut at = scene();
        at.press_key(Key::F35);
        at
    };
    let quiet: Vec<_> = sent.into_iter().filter(|e| !eguis(e)).collect();
    // What is read late changes the scene too, but not every time.
    for _ in 0..3 {
        let mut at = shown();
        let before = at.still();
        at.frame(quiet.clone());
        if at.still() == before {
            return None;
        }
    }
    let mut at = shown();
    let mut before = at.still();
    let acts = quiet.into_iter().find(|e| {
        at.frame(vec![e.clone()]);
        let now = at.still();
        std::mem::replace(&mut before, now.clone()) != now
    });
    Some(format!("{:?} acts on {acts:?}", place.0))
}

#[test]
fn no_key_the_tables_lack_is_taken() {
    let mut all: Vec<Place> = Vec::new();
    for keys in every() {
        if !all.contains(&keys.place) {
            all.push(keys.place);
        }
    }
    let taken = wrong(&all, |&place| {
        taken(place, || scene(place, Press::Key(Key::F35)))
    });
    assert!(taken.is_empty(), "{taken:#?}");
}
