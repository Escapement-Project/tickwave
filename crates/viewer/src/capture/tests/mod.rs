//! The capture's tests, by what they cover, and what more than one of them uses: a capture on a
//! screen, driven a frame at a time.

mod decoding;
mod editing;
mod expected;
mod following;
mod going;
mod grounds;
mod lengths;
mod measuring;
mod navigating;
mod notes;
mod opening;
mod opens;
mod pairs;
mod panel;
mod persistence;
mod picture;
mod right_click;
mod rising;
mod shelved;
mod showing;
mod viewing;
mod writing;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use escapement_tickwave_egui::shelf::List;
use escapement_tickwave_import::sidecar;

use super::*;
use crate::asked::Read;
use crate::command::Command;
use crate::corner::entries::Off;
use crate::corner::{Corner, Of};
use crate::said::Heard;
use crate::side::Size;
use crate::tabs::TabId;
use crate::testing::{self, HANGS, Node, click, fixture, generated, labelled, nodes_of};
use crate::told::{self, Told};

/// What a figure reads before it is read.
const WAITING: &str = "…";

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
    over: Over,
    panel: Size,
    ctx: egui::Context,
    size: egui::Vec2,
}

/// What the window has over the capture.
#[derive(Default)]
struct Over {
    corner: Corner,
    heard: Heard,
    tab: TabId,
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

/// The window as the app draws it, but for what the app itself is under way with: the corner, what
/// there is to say beside it, and the capture with its panel. Of what is pressed, only what saves
/// the notes or takes them back is done.
fn window(
    over: &mut Over,
    capture: &mut Capture,
    panel: &mut Size,
    ui: &mut egui::Ui,
    palette: &Palette,
) {
    let ctx = ui.ctx().clone();
    let mut pressed = Vec::new();
    let of = Of {
        tab: over.tab,
        capture: &mut *capture,
        read: &Read::default(),
        off: Off::default(),
    };
    over.corner.show(ui, palette, of, &mut pressed);
    if let Some((takes, name)) = over.corner.takes(&ctx) {
        let now = ctx.input(|i| i.time);
        let said = over.heard.first(&ctx, capture.says(now));
        let told = Told {
            said: said.as_ref(),
            way: None,
            listed: capture.sidecar_problems(),
        };
        let does = told::show(&ctx, palette, takes, name, &told);
        if does.shut_listed {
            capture.put_problems_away();
        }
        if let Some(said) = said.filter(|_| does.shut) {
            over.heard.put_away(said.words().to_owned());
        }
    }
    capture.body(ui, palette, panel, false);
    capture.home(&ctx);
    capture.back(&ctx);
    for command in pressed {
        match command {
            Command::Save(to) => capture.save_notes(&ctx, None, to),
            Command::Discard => capture.ask_discard(),
            _ => {}
        }
    }
}

/// A context with AccessKit on, in the face the app wears.
fn context() -> egui::Context {
    let ctx = egui::Context::default();
    escapement_tickwave_desktop::install(&ctx);
    crate::look::install(&ctx);
    ctx.enable_accesskit();
    // The keys have other names on a Mac.
    ctx.set_os(egui::os::OperatingSystem::Nix);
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
            over: Over::default(),
            panel: Size::default(),
            ctx,
            size,
        }
    }

    /// `recording` opened in a context of its own.
    fn open(recording: PathBuf, sidecar: Option<PathBuf>, size: egui::Vec2) -> Self {
        Self::new(&context(), recording, sidecar, size)
    }

    /// The energy fixture opened over 0.48 s to 1.92 s and drawn until its answer has landed.
    fn energy(size: egui::Vec2) -> Self {
        let mut scene = Self::open(fixture("energy.tickwave"), None, size);
        scene.state.window = Window::At(480000..1920000);
        let deadline = Instant::now() + Duration::from_secs(60);
        while scene.viewer.answer().is_none() || scene.viewer.busy() {
            assert!(Instant::now() < deadline, "no answer");
            scene.whole(vec![]);
            std::thread::sleep(Duration::from_millis(10));
        }
        scene
    }

    /// Fixture `name` with A and B placed at `cursors`, and the list of what is between them open.
    fn measured(name: &str, cursors: [i64; 2], size: egui::Vec2) -> Self {
        let mut scene = Self::open(fixture(name), None, size);
        scene.place_cursors(cursors);
        scene.list_cursors();
        scene
    }

    /// Opens the list A to B, once the graph shows its cursors.
    fn list_cursors(&mut self) {
        self.until("the view", |s| s.viewer_answered() && !s.viewer_busy());
        self.shelf.open(Some(List::Cursors));
        self.whole(vec![]);
    }

    /// The rows of the list A to B, as a reader hears them, no-break spaces as spaces.
    fn measures(&mut self) -> Vec<String> {
        let rows = self.seen().0.into_iter();
        rows.filter(|n| n.role == egui::accesskit::Role::Row)
            .map(|n| n.label.replace('\u{a0}', " "))
            .collect()
    }

    /// Frames until the rows of the list A to B are `rows`.
    #[track_caller]
    fn measures_are(&mut self, rows: &[&str]) {
        let t = Instant::now();
        loop {
            let now = self.measures();
            if now == rows {
                return;
            }
            assert!(t.elapsed() < HANGS, "{now:#?} for {rows:#?}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// A frame as the app draws one: what was written of a recording followed and the annotations'
    /// reading taken in, then the window.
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
        let (capture, over, ctx) = (&mut self.capture, &mut self.over, &self.ctx);
        let panel = &mut self.panel;
        capture.picture.before(&mut input);
        crate::testing::as_frame(|| {
            capture.keep_following(ctx, false);
            capture.poll_navigation();
            ctx.run_ui(input, |ui| {
                window(over, capture, panel, ui, palette);
            })
        })
    }

    /// A frame as `whole_output` draws one. Returns the AccessKit nodes it gave with labels, and
    /// their bounds.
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

    /// The desktop face's frame, as the app draws one, with the focus ring. Gives the labelled
    /// nodes, a dropdown's value as a node of its own labelled "{label}: {value}", and the focused
    /// node's label.
    fn ringed(&mut self, events: Vec<egui::Event>) -> Seen {
        let palette = Palette::from(&escapement_tickwave_desktop::DAY);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)),
            events,
            ..Default::default()
        };
        let (capture, over) = (&mut self.capture, &mut self.over);
        let panel = &mut self.panel;
        capture.poll_navigation();
        let out = self.ctx.run_ui(input, |ui| {
            window(over, capture, panel, ui, &palette);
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

    /// Whole frames until one draws a text that `starts` so; where.
    fn drawn(&mut self, starts: &str) -> egui::Pos2 {
        let t = Instant::now();
        loop {
            let out = self.whole_output(vec![]);
            let at = text_at(&out, starts);
            out.drop_without_applying_deltas();
            if let Some(at) = at {
                return at;
            }
            assert!(t.elapsed() < HANGS, "{starts} drawn");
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

    /// Frames until the catalog is read as it stands; the nodes the last gave.
    fn catalogued(&mut self) -> Vec<(String, egui::Rect)> {
        self.until("the catalog read", |s| !s.navigating.navigation.reading());
        self.whole(vec![]);
        self.whole(vec![])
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

    /// Right clicks `at`, and what is labelled in the frame after: its place, and whether it's off.
    fn right_click(&mut self, at: egui::Pos2) -> BTreeMap<String, (egui::Rect, bool)> {
        for events in testing::right_click(at) {
            self.whole(events);
        }
        self.labels()
    }

    /// Clicks an item that opens a menu of its own, and what is labelled once it has.
    fn open_item(&mut self, at: egui::Pos2) -> BTreeMap<String, (egui::Rect, bool)> {
        self.click(at);
        self.labels()
    }

    fn labels(&mut self) -> BTreeMap<String, (egui::Rect, bool)> {
        // The first frame measures a menu, the next places it.
        self.whole(vec![]);
        let output = self.whole_output(vec![]);
        let nodes = nodes_of(&output);
        output.drop_without_applying_deltas();
        (nodes.into_iter().map(|n| (n.label, (n.rect, n.off)))).collect()
    }

    /// Clicks the node labelled `label`, a frame for each of the click's events. Of several, the
    /// one that is on: a dialog's Save is labelled as the one by the name behind it, which is off, and the
    /// nodes come in no order.
    fn press(&mut self, label: &str) {
        // A dialog's first frame measures it and shows none of it.
        self.whole(vec![]);
        let out = self.whole_output(vec![]);
        let mut nodes = nodes_of(&out);
        out.drop_without_applying_deltas();
        nodes.retain(|n| n.label == label && n.role != egui::accesskit::Role::Label);
        if nodes.len() > 1 {
            nodes.retain(|n| !n.off);
        }
        let [node] = &nodes[..] else {
            panic!("{} to press are labelled {label}", nodes.len());
        };
        self.click(node.rect.center());
    }

    /// The list of notes open, in a shelf with room for the whole form, and frames until its
    /// document has read the sidecar and the list the recording's annotations.
    fn annotations(&mut self) {
        self.shelf.open(Some(List::Notes));
        self.panel.shelf = Some(560.0);
        self.until("the sidecar read", |s| {
            s.annotating.editing.document().is_some()
        });
        self.catalogued();
    }

    /// `key` pressed on the plot.
    fn plot_key(&mut self, key: egui::Key) {
        self.capture.press = Some(key);
        self.whole(vec![]);
        self.whole(vec![]);
    }

    /// `entry` of what the recording's name drops down.
    fn in_sheet(&mut self, entry: &str) {
        // The name is drawn a frame after the strip beside it.
        self.whole(vec![]);
        let name = self.capture.name();
        let name = name.strip_suffix(".tickwave").unwrap_or(&name);
        self.choose(name, entry);
    }

    /// Puts the notes, the decoders and the persistence views back as they were last saved.
    fn discard(&mut self) {
        let shut = self.whole(vec![]);
        self.click(at(&shut, "More ways to save, and to discard").center());
        // The menu has the notes read, and what discards them is off until they are.
        let (t, discards) = (Instant::now(), "Discard the changes");
        while self.labels().get(discards).is_none_or(|(_, off)| *off) {
            assert!(t.elapsed() < HANGS, "the notes read");
            std::thread::sleep(Duration::from_millis(2));
        }
        self.press(discards);
        self.press("Discard changes");
    }

    /// What there is to say of the capture first, whether its box shows it yet or not.
    fn line(&self) -> Option<String> {
        let said = self.capture.says(self.ctx.input(|i| i.time));
        said.first().map(|said| said.words().to_owned())
    }

    /// `entry` of `menu` chosen: what opening the menu brings, and not what else has that name.
    fn choose(&mut self, menu: &str, entry: &str) {
        let shut = self.whole(vec![]);
        self.click(at(&shut, menu).center());
        let open = self.whole(vec![]);
        let (_, at) = (open.iter())
            .rfind(|n| n.0.starts_with(entry) && !shut.contains(n))
            .unwrap_or_else(|| panic!("{entry} in {open:?}"));
        self.click(at.center());
        self.whole(vec![]);
    }

    /// The rows of the list open that are in sight, in order.
    fn rows_in_sight(&mut self) -> Vec<Node> {
        use egui::accesskit::Role;
        let mut nodes = self.seen().0;
        let Some(list) = nodes.iter().find(|n| n.role == Role::ListBox) else {
            return vec![];
        };
        let list = list.rect.expand(0.5);
        nodes.retain(|n| n.role == Role::ListBoxOption && list.contains_rect(n.rect));
        nodes
    }

    /// The first row in sight: its time and its label, for the value there is read after the row.
    fn top_row(&mut self) -> Vec<String> {
        let row = self.rows_in_sight().remove(0).label;
        row.split("  ").take(2).map(str::to_owned).collect()
    }

    /// The row of the list open that says `words`, once it's in sight.
    fn row_that_says(&mut self, words: &str) -> Node {
        let t = Instant::now();
        loop {
            let mut rows = self.rows_in_sight();
            if let Some(at) = rows.iter().position(|n| n.label.contains(words)) {
                return rows.swap_remove(at);
            }
            assert!(t.elapsed() < HANGS, "{words} in {rows:?}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// The row of annotation `id` in the list of all the notes, turned into sight.
    fn show_row(&mut self, id: &str) -> Node {
        let navigation = &self.navigating.navigation;
        let row = (0..navigation.notes().len()).find(|&k| navigation.id_at(k) == Some(id));
        let row = row.unwrap_or_else(|| panic!("{id} in the list"));
        let words = navigation.notes()[row].words.clone();
        let first = self.rows_in_sight()[0].rect;
        self.turn(first.center(), 1e6);
        let top = self.rows_in_sight()[0].rect;
        let down = row as f32 * top.height();
        self.turn(first.center(), -(down - 60.0).max(0.0));
        // How far that went, which the end of the list may have stopped short of there.
        let nodes = self.seen().0;
        let list = nodes
            .iter()
            .find(|n| n.role == egui::accesskit::Role::ListBox);
        let list = list.unwrap().rect.height();
        let all = self.navigating.navigation.notes().len() as f32 * top.height();
        let turned = (down - 60.0).min(all - list).max(0.0);
        let at = top.top() + down - turned;
        let row = (self.rows_in_sight().into_iter())
            .min_by_key(|n| (n.rect.top() - at).abs() as i32)
            .unwrap();
        assert!(
            row.label.contains(&words),
            "{id}'s row {} says {words:?}",
            row.label
        );
        row
    }

    /// Clicks the list's row of annotation `id`.
    fn press_row(&mut self, id: &str) {
        let row = self.show_row(id);
        self.click(row.rect.center());
    }

    /// The note `id` in the form: its row clicked, and the pencil on its card.
    fn edit(&mut self, id: &str) {
        self.press_row(id);
        self.press("Change the note");
        self.begun();
    }

    /// Frames until the form is there.
    fn begun(&mut self) {
        self.until("the form", |s| s.annotating.writing.is_some());
        self.whole(vec![]);
    }

    /// A new note with `words`, added.
    fn add_note(&mut self, words: &str) {
        self.press("New…");
        self.begun();
        self.write_in_field(HERE, words);
        self.press("Add the note");
        self.put_away();
    }

    /// Frames until the note is in the file, and its form is gone.
    fn put_away(&mut self) {
        self.until("the note in the file", |s| s.annotating.writing.is_none());
        self.landed();
    }

    /// The field of the form called `name`, as it stands.
    fn written(&mut self, name: &str) -> Node {
        form_field(&self.seen().0, name).clone()
    }

    /// Types `text` into the form's field called `name`, in place of what it holds.
    fn write_in_field(&mut self, name: &str, text: &str) {
        let at = self.written(name).rect.center();
        self.click(at);
        self.whole(vec![pressed_with(egui::Key::A, egui::Modifiers::COMMAND)]);
        let types = match text {
            "" => pressed(egui::Key::Backspace),
            text => egui::Event::Text(text.into()),
        };
        self.whole(vec![types]);
    }

    /// The wheel turned `by` points over `at`, and the frames that ease it.
    fn turn(&mut self, at: egui::Pos2, by: f32) {
        self.whole(wheel(at, egui::vec2(0.0, by)));
        for _ in 0..30 {
            self.whole(vec![]);
        }
    }

    /// A frame with `events`, then 30 for what they start to ease: the
    /// nodes the last gave.
    fn eased(&mut self, events: Vec<egui::Event>) -> Vec<(String, egui::Rect)> {
        self.whole(events);
        (0..30).map(|_| self.whole(vec![])).last().unwrap()
    }

    /// Frames until the document has taken in what its worker did.
    fn landed(&mut self) {
        self.whole(vec![]);
        self.until("the change landed", |s| {
            let document = s.annotating.editing.document();
            document.is_none_or(annotation_edit::Document::idle)
        });
        self.whole(vec![]);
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

    /// Frames until the catalog of notes holds `id` with a place of its own: read again after the
    /// change, a decoded alias resolved.
    fn catalog_holds(&mut self, id: &str) {
        self.until(&format!("{id} in the catalog"), |s| s.note_at(id).is_some());
    }

    /// Where the catalog has the note `id`, once it has a place.
    fn note_at(&self, id: &str) -> Option<Range<i64>> {
        let navigation = &self.navigating.navigation;
        let mut notes = navigation.notes().iter().enumerate();
        let (_, note) = notes.find(|(k, _)| navigation.id_at(*k) == Some(id))?;
        note.at.clone()
    }

    /// The decoded item selected.
    fn item(&self) -> Option<(usize, escapement_tickwave_decode::Id)> {
        self.decoding.decode.as_ref()?.1.chosen.selected
    }

    /// Whether anything on the screen says `words`.
    fn says(&mut self, words: &str) -> bool {
        let nodes = self.seen().0;
        nodes.iter().any(|n| n.label == words || n.value == words)
    }

    /// Types `text` into the dialog's field that `label` names, in place of what it holds.
    fn retype(&mut self, label: &str, text: &str) {
        let at = field(&self.seen().0, label).rect.center();
        self.click(at);
        self.whole(vec![pressed_with(egui::Key::A, egui::Modifiers::COMMAND)]);
        self.whole(vec![egui::Event::Text(text.into())]);
    }

    /// The decode of none, its dialog's SWD added and saved: a decoder change the sidecar
    /// takes.
    fn add_swd(&mut self) {
        self.add_decoder("SWD, SWCLK SWDIO");
    }

    /// The decoder the list calls `named` added through the rows' own menu, and the dialog saved.
    fn add_decoder(&mut self, named: &str) {
        // The rows move as the lane of notes comes over them.
        self.catalogued();
        self.until("the view", |s| s.viewer_answered() && !s.viewer_busy());
        self.choose("+ Row", "Decoder…");
        self.heard_until("the dialog", |said| said.iter().any(|l| l == named));
        self.press(named);
        self.press("Save");
    }

    /// Where the first row's handle lies: lower while the lane of notes is laid out over the
    /// rows.
    fn first_row(&mut self) -> egui::Rect {
        *at(&self.whole(vec![]), "Height of SWCLK")
    }

    /// Clicks `label`, and gives what that copied.
    fn copies(&mut self, label: &str) -> Vec<String> {
        let nodes = self.whole(vec![]);
        let mut texts = vec![];
        for events in click(at(&nodes, label).center()) {
            let output = self.whole_output(events);
            texts.extend(copy_texts(&output));
            output.drop_without_applying_deltas();
        }
        texts
    }

    /// Clicks the middle of the plot, which places A and gives the plot the keys.
    fn click_plot(&mut self) {
        let nodes = self.whole(vec![]);
        let (_, plot) = (nodes.iter())
            .find(|(l, _)| l.starts_with("Plot."))
            .expect("the plot");
        self.click(plot.center());
        assert!(self.cursors.ticks()[0].is_some(), "the click placed A");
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

/// The ids of the notes the graph's answer holds in its window: the lane's page.
fn lane_ids(capture: &Capture) -> Vec<String> {
    let answer = capture.viewer.answer();
    (answer.iter())
        .flat_map(|a| a.markers.window.entries.iter())
        .map(|m| m.annotation.id.clone())
        .collect()
}

/// The fields of the form a note is written in, as a reader hears them.
const HERE: &str = "What happens here";
const MORE: &str = "More, if it needs more";
const KIND: &str = "Kind";
/// Under these words.
const ID: &str = "id, for a link to it";

fn form_field<'a>(nodes: &'a [Node], name: &str) -> &'a Node {
    use egui::accesskit::Role;
    let mut fields =
        (nodes.iter()).filter(|n| matches!(n.role, Role::TextInput | Role::MultilineTextInput));
    let found = if name == ID {
        let under = nodes.iter().find(|n| n.value == ID).expect("More is open");
        fields.find(|n| {
            n.rect.top() >= under.rect.bottom() - 1.0 && n.rect.left() <= under.rect.right()
        })
    } else {
        fields.find(|n| n.label == name)
    };
    found.unwrap_or_else(|| panic!("{name} in the form"))
}

/// The field or button in the dialog's row that `label` names: the first control right of it.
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
        // One on the label's own line before one near it: a list's chips go on under the form.
        .min_by_key(|n| ((n.rect.center().y - y).abs() > 3.0, n.rect.left() as i32))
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
