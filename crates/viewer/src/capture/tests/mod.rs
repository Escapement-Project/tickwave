//! The capture's tests, by what they cover, and what more than one of them uses: a capture on a
//! screen, driven a frame at a time.

mod annotations_panel;
mod decoding;
mod editing;
mod grounds;
mod navigating;
mod opening;
mod pairs;
mod persistence;
mod picture;
mod readout;
mod right_click;
mod showing;
mod viewing;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use escapement_tickwave_desktop::KeptFace;
use escapement_tickwave_import::sidecar;

use super::*;
use crate::files::Shown;
use crate::lines::WAITING;
use crate::menus::{Menus, On, Pressed};
use crate::testing::{self, HANGS, Node, click, fixture, generated, labelled, nodes_of};
use crate::toolbar::at_the_end;

const CONTENT: &str = "blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697";

/// The hand-written text each decode's opener opened the recording with, by the capture's
/// path: None for the recording's bundled sidecar.
static OPENED: std::sync::Mutex<Vec<(PathBuf, Option<String>)>> = std::sync::Mutex::new(Vec::new());

pub(super) fn opened(path: &Path, sidecar: Option<&Sidecar>) {
    let mut opened = OPENED.lock().unwrap_or_else(|e| e.into_inner());
    opened.push((path.to_owned(), sidecar.map(|s| s.hand.clone())));
}

/// What each decode's opener opened `path` with, in order.
fn opened_with(path: &Path) -> Vec<Option<String>> {
    let opened = OPENED.lock().unwrap_or_else(|e| e.into_inner());
    (opened.iter())
        .filter(|(p, _)| p == path)
        .map(|(_, hand)| hand.clone())
        .collect()
}

/// A capture on a screen `size` points, and the context it draws in: what a test drives. It
/// reads as the capture.
struct Scene {
    capture: Capture,
    menus: Menus,
    ctx: egui::Context,
    size: egui::Vec2,
}

impl std::ops::Deref for Scene {
    type Target = Capture;

    fn deref(&self) -> &Capture {
        &self.capture
    }
}

impl std::ops::DerefMut for Scene {
    fn deref_mut(&mut self) -> &mut Capture {
        &mut self.capture
    }
}

/// The toolbar's row as the app draws it, but for what the app itself is under way with. Of what it
/// is pressed for, only what saves the notes is done.
fn row(menus: &mut Menus, capture: &mut Capture, ui: &mut egui::Ui, palette: &Palette) {
    let mut pressed = Pressed::default();
    ui.horizontal_wrapped(|ui| {
        let on = On {
            capture: Some(&mut *capture),
            shown: Shown::Recording,
            face: &mut KeptFace::load(None),
            recent: &mut crate::recent::Recent::default(),
            asked: None,
            busy: None,
            opening: false,
        };
        menus.show(ui, on, &mut pressed);
        ui.separator();
        capture.controls(ui, palette);
        let save = capture.notes_changed().then(|| capture.to_save().err());
        pressed.save |= at_the_end(ui, save, |_| {});
    });
    if pressed.save || pressed.save_to.is_some() {
        capture.save_notes(ui.ctx(), None, pressed.save_to);
    }
}

/// A context with AccessKit on, in the desktop face the app wears where `desktop`.
fn context(desktop: bool) -> egui::Context {
    let ctx = egui::Context::default();
    if desktop {
        escapement_tickwave_desktop::install(&ctx);
        crate::look::install(&ctx);
    }
    ctx.enable_accesskit();
    ctx
}

impl Scene {
    /// `recording` opened in `ctx` with `sidecar`, on a screen `size` points.
    fn new(
        ctx: &egui::Context,
        recording: PathBuf,
        sidecar: Option<PathBuf>,
        size: egui::Vec2,
    ) -> Self {
        let capture = Capture::open(ctx, recording, sidecar).unwrap();
        let ctx = ctx.clone();
        Self {
            capture,
            menus: Menus::default(),
            ctx,
            size,
        }
    }

    /// `recording` opened in a context of its own, in egui's face.
    fn open(recording: PathBuf, sidecar: Option<PathBuf>, size: egui::Vec2) -> Self {
        Self::new(&context(false), recording, sidecar, size)
    }

    /// `recording` opened in a context of its own, in the desktop face.
    fn desktop(recording: PathBuf, sidecar: Option<PathBuf>, size: egui::Vec2) -> Self {
        Self::new(&context(true), recording, sidecar, size)
    }

    /// The energy fixture opened over 0.48 s to 1.92 s and drawn until its answer has landed.
    fn energy(size: egui::Vec2) -> Self {
        let mut scene = Self::open(fixture("energy.tickwave"), None, size);
        scene.state.window = Window::At(480000..1920000);
        let deadline = Instant::now() + Duration::from_secs(60);
        while scene.viewer.answer().is_none() || scene.viewer.busy() {
            assert!(Instant::now() < deadline, "no answer");
            scene.drawn(vec![]);
            std::thread::sleep(Duration::from_millis(10));
        }
        scene
    }

    /// Fixture `name` with the Measurements panel open, A and B placed at `cursors` and
    /// `selected` selected.
    fn measured(name: &str, cursors: [i64; 2], selected: Range<i64>, size: egui::Vec2) -> Self {
        let mut scene = Self::open(fixture(name), None, size);
        scene.measurements.open = true;
        for tick in cursors {
            scene.cursors.place_at(tick);
        }
        scene.state.selection = Some(selected);
        scene
    }

    /// A frame as the app draws one: the annotations' reading taken in, the toolbar, the
    /// capture, then Home.
    fn frame(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
        let palette = Palette::from_visuals(&self.ctx.style_of(egui::Theme::Light).visuals);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)),
            events,
            ..Default::default()
        };
        let (capture, menus) = (&mut self.capture, &mut self.menus);
        capture.poll_navigation();
        self.ctx.run_ui(input, |ui| {
            row(menus, capture, ui, &palette);
            capture.show(ui, &palette);
            capture.home(ui.ctx());
        })
    }

    /// A frame as `frame` draws one. Returns the AccessKit nodes it gave with labels, and
    /// their bounds.
    fn drawn(&mut self, events: Vec<egui::Event>) -> Vec<(String, egui::Rect)> {
        let output = self.frame(events);
        let labelled = labelled(&output);
        output.drop_without_applying_deltas();
        labelled
    }

    /// A frame as the app draws one: the toolbar, the sidecar's problems, the editor, the
    /// Annotations panel, the capture.
    fn whole_output(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
        let palette = Palette::from_visuals(&self.ctx.style_of(egui::Theme::Light).visuals);
        self.whole_in(&palette, events)
    }

    /// A frame as `whole_output` draws one, in `palette`.
    fn whole_in(&mut self, palette: &Palette, events: Vec<egui::Event>) -> egui::FullOutput {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)),
            events,
            ..Default::default()
        };
        let (capture, menus, ctx) = (&mut self.capture, &mut self.menus, &self.ctx);
        capture.picture.before(&mut input);
        annotation_edit::tests::as_frame(|| {
            capture.poll_navigation();
            ctx.run_ui(input, |ui| {
                row(menus, capture, ui, palette);
                capture.sidecar_problems(ui);
                capture.editor_panel(ui, palette);
                capture.annotation_panel(ui, palette);
                capture.details_panel(ui, palette, "");
                capture.show(ui, palette);
            })
        })
    }

    /// A frame as `whole_output` draws one. Returns the labelled nodes.
    fn whole(&mut self, events: Vec<egui::Event>) -> Vec<(String, egui::Rect)> {
        let output = self.whole_output(events);
        let nodes = labelled(&output);
        output.drop_without_applying_deltas();
        nodes
    }

    /// A whole frame's nodes and the text it drew, each with where, the frame's output
    /// dropped first: dropped as a failing assertion unwinds, an output that carries texture
    /// changes panics and aborts the run.
    fn seen(&mut self) -> (Vec<Node>, Vec<(String, egui::Rect)>) {
        let out = self.whole_output(vec![]);
        let nodes = nodes_of(&out);
        let texts = (out.shapes.iter())
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => {
                    Some((t.galley.text().to_owned(), t.visual_bounding_rect()))
                }
                _ => None,
            })
            .collect();
        out.drop_without_applying_deltas();
        (nodes, texts)
    }

    /// The desktop face's frame, as the app draws one: the annotations' reading taken in,
    /// the toolbar, the capture, Home and the focus ring. Gives the labelled nodes, a
    /// dropdown's value as a node of its own labelled "{label}: {value}", and the focused
    /// node's label.
    fn ringed(&mut self, events: Vec<egui::Event>) -> Seen {
        let palette = Palette::from(&escapement_tickwave_desktop::DAY);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)),
            events,
            ..Default::default()
        };
        let (capture, menus) = (&mut self.capture, &mut self.menus);
        capture.poll_navigation();
        let out = self.ctx.run_ui(input, |ui| {
            row(menus, capture, ui, &palette);
            capture.show(ui, &palette);
            capture.home(ui.ctx());
            escapement_tickwave_desktop::focus_ring(ui.ctx());
        });
        let mut nodes = labelled(&out);
        let update = out.platform_output.accesskit_update.as_ref().unwrap();
        for (_, n) in &update.nodes {
            if n.role() == egui::accesskit::Role::ComboBox
                && let (Some(label), Some(value), Some(b)) = (n.label(), n.value(), n.bounds())
            {
                nodes.push((format!("{label}: {value}"), testing::rect(b)));
            }
        }
        let focused = (update.nodes.iter())
            .find(|(id, _)| *id == update.focus)
            .and_then(|(_, n)| n.label().map(str::to_owned));
        out.drop_without_applying_deltas();
        (nodes, focused)
    }

    /// Whole frames until `done`, each with a moment for the workers.
    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let t = Instant::now();
        while !done(self) {
            assert!(t.elapsed() < HANGS, "{what}");
            self.whole(vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Whole frames until what one says, as `heard` gives it, is `done`.
    fn heard_until(&mut self, what: &str, done: impl Fn(&[String]) -> bool) {
        let t = Instant::now();
        while !done(&heard(&self.whole(vec![]))) {
            assert!(t.elapsed() < HANGS, "{what}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Whole frames until one says `reading`, as `heard` gives it; what that one says.
    fn hears(&mut self, reading: &str) -> Vec<String> {
        let t = Instant::now();
        loop {
            let labels = heard(&self.whole(vec![]));
            if labels.iter().any(|l| l == reading) {
                return labels;
            }
            assert!(t.elapsed() < HANGS, "{reading} in {labels:?}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Frames until the stepper has read the catalog as it stands; the nodes the last gave.
    fn catalogued(&mut self) -> Vec<(String, egui::Rect)> {
        let t = Instant::now();
        while !self.navigating.stepper.ready(&self.navigating.navigation) {
            assert!(t.elapsed() < HANGS, "the catalog read");
            self.drawn(vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        self.drawn(vec![]);
        self.drawn(vec![])
    }

    /// Ringed frames until the stepper has read the catalog as it stands.
    fn ringed_catalogued(&mut self) {
        let t = Instant::now();
        while !self.navigating.stepper.ready(&self.navigating.navigation) {
            assert!(t.elapsed() < HANGS, "the catalog read");
            self.ringed(vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Presses `key` until the focus is on the node labelled `on`, in ringed frames.
    fn focus_on(&mut self, key: egui::Event, on: &str) {
        for _ in 0..40 {
            self.ringed(vec![key.clone()]);
            if self.ringed(vec![]).1.as_deref() == Some(on) {
                return;
            }
        }
        panic!("{on} never focused");
    }

    /// Clicks `at`, a whole frame for each of the click's events.
    fn click(&mut self, at: egui::Pos2) {
        for events in click(at) {
            self.whole(events);
        }
    }

    /// Clicks `at`, a frame as `frame` draws one for each of the click's events.
    fn click_drawn(&mut self, at: egui::Pos2) {
        for events in click(at) {
            self.drawn(events);
        }
    }

    /// Right clicks `at`, and what is labelled in the frame after: its place, and whether it's off.
    fn right_click(&mut self, at: egui::Pos2) -> BTreeMap<String, (egui::Rect, bool)> {
        for events in testing::right_click(at) {
            self.drawn(events);
        }
        self.labels()
    }

    /// Clicks an item that opens a menu of its own, and what is labelled once it has.
    fn open_item(&mut self, at: egui::Pos2) -> BTreeMap<String, (egui::Rect, bool)> {
        self.click_drawn(at);
        self.labels()
    }

    fn labels(&mut self) -> BTreeMap<String, (egui::Rect, bool)> {
        // The first frame measures a menu, the next places it.
        self.drawn(vec![]);
        let output = self.frame(vec![]);
        let nodes = nodes_of(&output);
        output.drop_without_applying_deltas();
        (nodes.into_iter().map(|n| (n.label, (n.rect, n.off)))).collect()
    }

    /// Clicks the node labelled `label`, a frame for each of the click's events. Of several, the
    /// one that is on: a dialog's Save is labelled as the toolbar's behind it, which is off, and the
    /// nodes come in no order.
    fn press(&mut self, label: &str) {
        let out = self.whole_output(vec![]);
        let mut nodes = nodes_of(&out);
        out.drop_without_applying_deltas();
        nodes.retain(|n| n.label == label);
        if nodes.len() > 1 {
            nodes.retain(|n| !n.off);
        }
        let [node] = &nodes[..] else {
            panic!("{} to press are labelled {label}", nodes.len());
        };
        self.click(node.rect.center());
    }

    /// Edit pressed, and frames until the editor has read the sidecar.
    fn edit(&mut self) {
        self.press("Edit");
        self.until("the sidecar read", |s| {
            s.annotating.editing.document().is_some()
        });
        self.whole(vec![]);
    }

    fn view_item(&mut self, item: &str) {
        self.choose("View", item);
    }

    /// `entry` of `menu` chosen, in frames as `frame` draws them.
    fn choose(&mut self, menu: &str, entry: &str) {
        for label in [menu, entry] {
            let nodes = self.drawn(vec![]);
            let (_, at) = (nodes.iter())
                .find(|(l, _)| l.starts_with(label))
                .unwrap_or_else(|| panic!("{label} in {nodes:?}"));
            self.click_drawn(at.center());
        }
        self.drawn(vec![]);
    }

    /// The editor list's row of `id`, brought into the window: the editor's body turned to
    /// its foot first, so the whole list is in the window, then the list to its top and down
    /// a row at a time until the row is. The nodes of the frame it shows in.
    fn show_row(&mut self, id: &str) -> (egui::Rect, Vec<(String, egui::Rect)>) {
        let size = self.size;
        let body = egui::pos2(size.x - EDITOR_WIDTH / 2.0, 150.0);
        self.turn(body, -10_000.0);
        let list = egui::pos2(size.x - 200.0, size.y - 30.0);
        self.turn(list, 100_000.0);
        // What the list, at its top, left of the wheel turned the body.
        self.turn(body, -10_000.0);
        for _ in 0..200 {
            let nodes = self.whole(vec![]);
            if let Some(r) = row_of(&nodes, id).filter(|r| r.bottom() <= size.y) {
                return (r, nodes);
            }
            self.turn(list, -30.0);
        }
        let nodes = self.whole(vec![]);
        panic!("{id}'s row never in the window: {nodes:?}");
    }

    /// Clicks the editor list's row of `id`, brought into the window first.
    fn press_row(&mut self, id: &str) {
        let (r, _) = self.show_row(id);
        self.click(r.center());
    }

    /// The wheel turned `by` points over `at`, and the frames that ease it.
    fn turn(&mut self, at: egui::Pos2, by: f32) {
        self.whole(wheel(at, egui::vec2(0.0, by)));
        for _ in 0..30 {
            self.whole(vec![]);
        }
    }

    /// A frame as `frame` draws one with `events`, then 30 for what they start to ease: the
    /// nodes the last gave.
    fn eased(&mut self, events: Vec<egui::Event>) -> Vec<(String, egui::Rect)> {
        self.drawn(events);
        (0..30).map(|_| self.drawn(vec![])).last().unwrap()
    }

    /// Frames until the document has taken in what its worker did.
    fn landed(&mut self) {
        self.heard_until("the change landed", |said| {
            !said.iter().any(|l| l == "Working…")
        });
    }

    /// Frames until the lane's page holds `id`, or no longer does.
    fn lane_holds(&mut self, id: &str, holds: bool) {
        let t = Instant::now();
        while lane_ids(self).iter().any(|i| i == id) != holds {
            assert!(
                t.elapsed() < Duration::from_secs(20),
                "{id} in the lane {holds}: {:?}",
                lane_ids(self)
            );
            self.whole(vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Frames until the catalog the stepper and the Annotations panel read holds `id`: read
    /// again after the change, a decoded alias resolved.
    fn catalog_holds(&mut self, id: &str) {
        self.until(&format!("{id} in the catalog"), |s| {
            s.navigating.navigation.marks().is_some_and(|m| {
                m.markers.iter().any(|m| m.id == id)
                    || m.aliases.iter().any(|(_, a)| a.id == id && a.end.is_some())
            })
        });
    }

    /// The form's title: the strong label over its Add or Apply.
    fn title(&mut self) -> String {
        let nodes = self.seen().0;
        let button = (nodes.iter())
            .filter(|n| n.role == egui::accesskit::Role::Button)
            .find(|n| n.label == "Add" || n.label == "Apply")
            .expect("Add or Apply")
            .rect;
        (nodes.iter())
            .filter(|n| n.role == egui::accesskit::Role::Label)
            .filter(|n| {
                n.rect.bottom() <= button.top() + 1.0 && n.rect.left() >= button.left() - 1.0
            })
            .max_by(|a, b| a.rect.top().total_cmp(&b.rect.top()))
            .map(|n| {
                if n.label.is_empty() {
                    n.value.clone()
                } else {
                    n.label.clone()
                }
            })
            .expect("the form's title")
    }

    /// Clicks the button `label` names in the ask about the form's changes, not the form's
    /// of the same words.
    fn answer(&mut self, label: &str) {
        let nodes = self.whole(vec![]);
        let ask = *at(&nodes, annotation_edit::ASK);
        let button = (nodes.iter())
            .filter(|(l, r)| l == label && r.top() >= ask.bottom() - 1.0)
            .map(|(_, r)| *r)
            .min_by(|a, b| a.top().total_cmp(&b.top()))
            .unwrap_or_else(|| panic!("{label} in the ask"));
        self.click(button.center());
    }

    /// Types `text` into the form's field that `label` names, in place of what it holds.
    fn retype(&mut self, label: &str, text: &str) {
        let at = field(&self.seen().0, label).rect.center();
        self.click(at);
        self.whole(vec![pressed_with(egui::Key::A, egui::Modifiers::COMMAND)]);
        self.whole(vec![egui::Event::Text(text.into())]);
    }

    /// The decode of none, its dialog's SWD added and saved: a decoder change the sidecar
    /// takes.
    fn add_swd(&mut self) {
        self.press("Decoders");
        self.press("Add decoder…");
        self.heard_until("the dialog", |said| said.iter().any(|l| l == "SWD"));
        self.press("SWD");
        self.press("Save");
    }

    /// Where the first row's handle lies: lower while the lane of notes is laid out over the
    /// rows.
    fn first_row(&mut self) -> egui::Rect {
        *at(&self.whole(vec![]), "Height of SWCLK")
    }

    /// Draws frames until every figure of the readout is read: Copy's text holds no "…", and
    /// the viewer has answered. Gives that text's lines.
    fn settled(&mut self) -> Vec<String> {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            self.drawn(vec![]);
            let lines = copied(self);
            if !lines.iter().any(|l| l.contains(WAITING)) && !self.viewer.busy() {
                return lines;
            }
            assert!(Instant::now() < deadline, "still reading: {lines:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Clicks the middle of the plot, which places A and gives the plot the keys, and draws
    /// until every figure is read.
    fn click_plot(&mut self) {
        let nodes = self.drawn(vec![]);
        let (_, plot) = (nodes.iter())
            .find(|(l, _)| l.starts_with("Plot."))
            .expect("the plot");
        self.click_drawn(plot.center());
        assert!(self.cursors.ticks()[0].is_some(), "the click placed A");
        self.settled();
    }
}

/// The wheel turned by `delta` points over `at`: a frame's events.
fn wheel(at: egui::Pos2, delta: egui::Vec2) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(at),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        },
    ]
}

/// The stepper's count in `nodes`, between its ‹ and ›, without the room it holds.
fn count(nodes: &[(String, egui::Rect)]) -> String {
    let (before, after) = (at(nodes, "\u{2039}"), at(nodes, "\u{203a}"));
    (nodes.iter())
        .find(|(_, r)| {
            r.center().x > before.right()
                && r.center().x < after.left()
                && (r.center().y - before.center().y).abs() < before.height()
        })
        .map(|(l, _)| l.trim_end_matches('\u{a0}').to_owned())
        .unwrap_or_else(|| panic!("no count in {nodes:?}"))
}

/// Where the text `starts` begins a galley of in `output`'s shapes.
fn text_at(output: &egui::FullOutput, starts: &str) -> Option<egui::Pos2> {
    (output.shapes.iter()).find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text().starts_with(starts) => {
            Some(t.visual_bounding_rect().center())
        }
        _ => None,
    })
}

/// A frame's labelled nodes and the focused node's label.
type Seen = (Vec<(String, egui::Rect)>, Option<String>);

/// `nodes`' labels from the top of the screen, each no-break space a space, as a reader
/// hears them.
fn heard(nodes: &[(String, egui::Rect)]) -> Vec<String> {
    let mut nodes = nodes.to_vec();
    nodes.sort_by(|a, b| {
        (a.1.top(), a.1.left())
            .partial_cmp(&(b.1.top(), b.1.left()))
            .unwrap()
    });
    nodes
        .iter()
        .map(|(l, _)| l.replace('\u{a0}', " "))
        .collect()
}

/// A copy of identify-swd, with its sidecar and the file it includes where `sidecar`, in a
/// folder of its own, so a save writes nothing of the fixtures.
fn identify_copy(sidecar: bool) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let recording = dir.path().join("identify-swd.tickwave");
    fs::copy(fixture("identify-swd.tickwave"), &recording).unwrap();
    if sidecar {
        for name in ["identify-swd.annotations.toml", "identify-swd.swd.jsonl"] {
            fs::copy(fixture(name), dir.path().join(name)).unwrap();
        }
    }
    (dir, recording)
}

/// The editor list's row of annotation `id`: its words start with the id.
fn row_of(nodes: &[(String, egui::Rect)], id: &str) -> Option<egui::Rect> {
    let (dot, comma) = (format!("{id} · "), format!("{id}, "));
    (nodes.iter())
        .find(|(l, _)| l == id || l.starts_with(&dot) || l.starts_with(&comma))
        .map(|(_, r)| *r)
}

/// The ids of the notes the graph's answer holds in its window: the lane's page.
fn lane_ids(capture: &Capture) -> Vec<String> {
    let answer = capture.viewer.answer();
    (answer.iter())
        .flat_map(|a| a.markers.window.entries.iter())
        .map(|m| m.annotation.id.clone())
        .collect()
}

/// The field or button in the form's row that `label` names: the first control right of it.
fn field<'a>(nodes: &'a [Node], label: &str) -> &'a Node {
    use egui::accesskit::Role;
    let name = (nodes.iter())
        .find(|n| n.role == Role::Label && (n.label == label || n.value == label))
        .unwrap_or_else(|| panic!("{label}'s label"));
    let y = name.rect.center().y;
    (nodes.iter())
        .filter(|n| {
            matches!(
                n.role,
                Role::TextInput | Role::MultilineTextInput | Role::Button | Role::ComboBox
            ) && n.rect.left() > name.rect.right()
                && n.rect.top() <= y + 12.0
                && n.rect.bottom() >= y - 12.0
        })
        .min_by(|a, b| a.rect.left().total_cmp(&b.rect.left()))
        .unwrap_or_else(|| panic!("{label}'s field"))
}

fn pressed(key: egui::Key) -> egui::Event {
    pressed_with(key, egui::Modifiers::NONE)
}

fn pressed_with(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

/// The text of what `frame` copies, one line each, as it stands after the last frame.
fn copied(capture: &Capture) -> Vec<String> {
    let answer = capture.viewer.answer();
    let shown = capture.readout(answer.as_deref());
    let text = capture.copied(&capture.measurements, &shown);
    text.lines().map(str::to_owned).collect()
}

/// The lowest row's height handle: where the graph's foot is.
fn foot(nodes: &[(String, egui::Rect)]) -> f32 {
    (nodes.iter())
        .filter(|(l, _)| l.starts_with("Height of"))
        .map(|(_, r)| r.center().y)
        .fold(f32::NEG_INFINITY, f32::max)
}

fn at<'a>(nodes: &'a [(String, egui::Rect)], label: &str) -> &'a egui::Rect {
    (nodes.iter())
        .find(|(l, _)| l == label)
        .map(|(_, r)| r)
        .unwrap_or_else(|| panic!("{label} in {nodes:?}"))
}

/// What `output` put on the clipboard.
fn copy_texts(output: &egui::FullOutput) -> Vec<String> {
    (output.platform_output.commands.iter())
        .filter_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn jump(capture: &mut Capture, id: &str, window: Option<&str>) {
    capture.open_at(OpenAt {
        id: Some(id.to_owned()),
        window: window.map(|span| navigation::parse_window(span).unwrap()),
        persistence: None,
    });
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        capture.poll_navigation();
        if capture.navigating.status().is_none() {
            return;
        }
        assert!(Instant::now() < deadline, "still finding {id}");
        std::thread::sleep(Duration::from_millis(10));
    }
}
