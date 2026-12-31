//! What the viewer's tests read from a frame's output, and the events they send it.

use std::cell::Cell;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::thread::ThreadId;

use eframe::egui;
use egui::accesskit;
use escapement_tickwave_egui::{NoteMoves, ShapeState, Viewer};
use escapement_tickwave_format::header::{
    AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, Exact, IntCoding, SourceFormat,
    SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};

#[path = "../../external/tests/common/build.rs"]
pub mod modules;

/// Where no server answers. A port let go of again can be another test's server a moment later.
pub const NOBODY: &str = "http://127.0.0.1:1";

/// Where a shape that moves the first of `viewer`'s channels by `by` has its notes.
pub fn moves(viewer: &Viewer, by: &[i64]) -> NoteMoves {
    let mut shape = ShapeState::default();
    for (channel, &by) in by.iter().enumerate() {
        shape.set_offset(channel, by);
    }
    viewer.recording(|r| shape.note_moves(r.channels()))
}

/// How long a test waits before it calls a wait a hang. A runner can stand still for half a minute.
pub const HANGS: std::time::Duration = std::time::Duration::from_secs(120);

/// web/fixtures.
pub fn fixtures() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fixtures"))
}

/// `name` in web/fixtures.
pub fn fixture(name: &str) -> PathBuf {
    fixtures().join(name)
}

/// The bytes of `name` in web/fixtures.
pub fn fixture_bytes(name: &str) -> Vec<u8> {
    std::fs::read(fixture(name)).unwrap()
}

/// Whether web/fixtures holds `name`, saying the test skips where it doesn't. Some of its files
/// `web/scripts/generate.ts` writes rather than commits; CI's web job writes them and runs the
/// tests that read them.
pub fn generated(name: &str) -> bool {
    let path = fixture(name);
    let there = path.exists();
    if !there {
        eprintln!(
            "skipped: {} is missing; run `npm run generate` in web/ first",
            path.display()
        );
    }
    there
}

/// AccessKit's bounds as egui's rectangle.
pub fn rect(b: accesskit::Rect) -> egui::Rect {
    egui::Rect::from_min_max(
        egui::pos2(b.x0 as f32, b.y0 as f32),
        egui::pos2(b.x1 as f32, b.y1 as f32),
    )
}

/// The AccessKit nodes `output` gave with labels, or a label's text, and their bounds.
pub fn labelled(output: &egui::FullOutput) -> Vec<(String, egui::Rect)> {
    let nodes = output.platform_output.accesskit_update.as_ref();
    let mut labelled = nodes.map_or(vec![], |update| {
        (update.nodes.iter())
            .filter_map(|(_, node)| {
                let text = (node.role() == accesskit::Role::Label)
                    .then(|| node.value())
                    .flatten();
                let label = node.label().or(text)?;
                Some((label.to_owned(), rect(node.bounds()?)))
            })
            .collect()
    });
    labelled.sort_by(|a, b| placed(a.1, b.1).then_with(|| a.0.cmp(&b.0)));
    labelled
}

/// Which of two comes first on the screen: egui gives the nodes in the order of a map, which isn't
/// the same on every processor.
fn placed(a: egui::Rect, b: egui::Rect) -> std::cmp::Ordering {
    let by = |r: egui::Rect| [r.top(), r.left(), r.bottom(), r.right()];
    by(a).partial_cmp(&by(b)).unwrap()
}

/// A node's role, words, what is said of it, whether it is off, pressed or has the focus, and where.
#[derive(Clone, Debug)]
pub struct Node {
    pub role: accesskit::Role,
    pub label: String,
    pub value: String,
    pub says: String,
    pub off: bool,
    pub on: bool,
    pub focused: bool,
    pub rect: egui::Rect,
}

pub fn nodes_of(output: &egui::FullOutput) -> Vec<Node> {
    let update = output.platform_output.accesskit_update.as_ref().unwrap();
    let mut nodes: Vec<Node> = (update.nodes.iter())
        .filter_map(|(id, n)| {
            Some(Node {
                rect: rect(n.bounds()?),
                role: n.role(),
                label: n.label().unwrap_or_default().replace('\u{a0}', " "),
                value: n.value().unwrap_or_default().replace('\u{a0}', " "),
                says: n.description().unwrap_or_default().to_owned(),
                off: n.is_disabled(),
                on: n.toggled() == Some(accesskit::Toggled::True) || n.is_selected() == Some(true),
                focused: *id == update.focus,
            })
        })
        .collect();
    nodes.sort_by(|a, b| placed(a.rect, b.rect).then_with(|| a.label.cmp(&b.label)));
    nodes
}

/// Whom the window gives what it paints after the frame of `output`, if that asked.
pub fn asks_for_picture(output: &egui::FullOutput) -> Option<egui::ScreenshotCallback> {
    let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
    commands.iter().rev().find_map(|c| match c {
        egui::ViewportCommand::Screenshot(callback) => Some(callback.clone()),
        _ => None,
    })
}

/// A click at `at`, a frame's events each: the move there, the press, the release.
pub fn click(at: egui::Pos2) -> Vec<Vec<egui::Event>> {
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    vec![
        vec![egui::Event::PointerMoved(at)],
        vec![button(true)],
        vec![button(false)],
    ]
}

/// A right click at `at`, a frame for each of its events.
pub fn right_click(at: egui::Pos2) -> Vec<Vec<egui::Event>> {
    let mut events = click(at);
    for event in events.iter_mut().flatten() {
        if let egui::Event::PointerButton { button, .. } = event {
            *button = egui::PointerButton::Secondary;
        }
    }
    events
}

/// In place of the desktop's file dialogs, which would open on the screen of whoever runs the
/// tests: each stays unanswered until the app lets go of it.
pub mod picker {
    use std::io;
    use std::path::PathBuf;
    use std::sync::atomic::Ordering;

    use eframe::egui::Context;
    use escapement_tickwave_desktop::Pending;
    use escapement_tickwave_desktop::rfd::AsyncFileDialog;

    fn unanswered<T: Send + 'static>(ctx: &Context) -> io::Result<Pending<Option<T>>> {
        Pending::cancellable(ctx, "file dialog", |dropped| {
            while !dropped.load(Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            None
        })
    }

    pub fn pick_file(ctx: &Context, _: AsyncFileDialog) -> io::Result<Pending<Option<PathBuf>>> {
        unanswered(ctx)
    }

    pub fn save_file(ctx: &Context, _: AsyncFileDialog) -> io::Result<Pending<Option<PathBuf>>> {
        unanswered(ctx)
    }

    pub fn pick_files(
        ctx: &Context,
        _: AsyncFileDialog,
    ) -> io::Result<Pending<Option<Vec<PathBuf>>>> {
        unanswered(ctx)
    }

    pub fn pick_folder(ctx: &Context, _: AsyncFileDialog) -> io::Result<Pending<Option<PathBuf>>> {
        unanswered(ctx)
    }
}

thread_local! {
    /// How many windows a test's app has opened.
    pub static WINDOWS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// The `tickwave` command a test's app finds: none, until the test puts a stand-in there.
    pub static COMMAND: std::cell::RefCell<Option<PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

/// In place of the program started again.
#[expect(clippy::unnecessary_wraps, reason = "as the program's own")]
pub fn new_window() -> std::io::Result<()> {
    WINDOWS.set(WINDOWS.get() + 1);
    Ok(())
}

/// A gate a worker waits at while it is shut, for a test to catch it part way.
#[derive(Default)]
pub struct Gate {
    shut: std::sync::Mutex<bool>,
    opened: std::sync::Condvar,
    /// How many have reached it while it was shut.
    pub reached: std::sync::atomic::AtomicUsize,
    /// How many have reached it at all.
    pub arrived: std::sync::atomic::AtomicUsize,
}

impl Gate {
    pub fn shut() -> std::sync::Arc<Self> {
        let gate = Self::default();
        *gate.shut.lock().unwrap() = true;
        std::sync::Arc::new(gate)
    }

    pub fn open(&self) {
        *self.shut.lock().unwrap() = false;
        self.opened.notify_all();
    }

    /// Waits while it is shut.
    pub fn pass(&self) {
        self.arrived
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut shut = self.shut.lock().unwrap();
        if *shut {
            self.reached
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        while *shut {
            shut = self.opened.wait(shut).unwrap();
        }
    }
}

/// Where `ctx`'s gate for conversion and merge passes is kept.
fn gate_id() -> egui::Id {
    egui::Id::unique("tickwave test pass gate")
}

/// Holds every conversion or merge pass started on `ctx` at `gate` once the pass has said what
/// it is; none where `gate` is None.
pub fn hold_passes(ctx: &egui::Context, gate: Option<std::sync::Arc<Gate>>) {
    ctx.data_mut(|d| match gate {
        Some(gate) => {
            d.insert_temp(gate_id(), gate);
        }
        None => d.remove::<std::sync::Arc<Gate>>(gate_id()),
    });
}

/// Waits at `ctx`'s gate, where `hold_passes` set one.
pub fn pass_gate(ctx: &egui::Context) {
    if let Some(gate) = ctx.data(|d| d.get_temp::<std::sync::Arc<Gate>>(gate_id())) {
        gate.pass();
    }
}

/// Where `ctx`'s Saves write in place of asking, for a test.
fn save_id() -> egui::Id {
    egui::Id::unique("tickwave test save to")
}

/// Every Save on `ctx` writes to `to`, with no file dialog.
pub fn set_save_to(ctx: &egui::Context, to: PathBuf) {
    ctx.data_mut(|d| d.insert_temp(save_id(), to));
}

/// Where a Save on `ctx` writes, where `set_save_to` said.
pub fn save_to(ctx: &egui::Context) -> Option<PathBuf> {
    ctx.data(|d| d.get_temp::<PathBuf>(save_id()))
}

/// A recording being written, as a recorder writes one: CLK's edges 1 µs apart, and V at 1 MS/s.
pub struct Recorder {
    pub path: PathBuf,
    file: std::fs::File,
    writer: Writer,
    /// Everything before this is written, in ticks of 1 ns.
    pub at: i64,
}

/// How far apart the recorder's edges and samples are.
pub const STEP: i64 = 1_000;

impl Recorder {
    /// Starts one at `path`, over what is there.
    pub fn new(path: PathBuf) -> Self {
        let timebase = Ratio::integer(1_000_000_000).unwrap();
        let volts = AnalogCoding::Int(IntCoding::new(16, false).with_scale(Exact::new(1, 1000)));
        let volts = DeclaredKind::analog("V".into(), Ratio::integer(STEP as u64).unwrap(), volts);
        let channels = vec![
            DeclaredChannel::new("CLK".into(), DeclaredKind::digital(false)),
            DeclaredChannel::new("V".into(), volts),
        ];
        let source = SourceHeader::new(SourceFormat::Other("made".into()), timebase);
        let declared = Declaration::new(timebase, channels, vec![source]);
        let mut writer = Writer::new(declared, WriteOptions::default().with_level(1)).unwrap();
        writer.run(1, 0, 0).unwrap();
        let file = std::fs::File::create(&path).unwrap();
        let mut recorder = Self {
            path,
            file,
            writer,
            at: 0,
        };
        recorder.put();
        recorder
    }

    /// Writes `n` more edges and as many samples.
    pub fn write(&mut self, n: i64) {
        for k in 0..n {
            self.writer.edge(0, self.at + k * STEP).unwrap();
            self.writer.sample(1, (k % 100) as u64).unwrap();
        }
        self.at += n * STEP;
        self.writer.flush(self.at).unwrap();
        self.put();
    }

    /// Writes an annotation of the recorder's own, `id` at `tick`.
    pub fn mark(&mut self, id: &str, tick: i64) {
        let line = serde_json::json!({"id": id, "start": tick, "label": id});
        let serde_json::Value::Object(line) = line else {
            unreachable!()
        };
        self.writer.annotation("recorder", line).unwrap();
        self.put();
    }

    /// Writes the start of a record alone, as a crash leaves one.
    pub fn tear(&mut self) {
        self.writer.edge(0, self.at).unwrap();
        self.writer.flush(self.at + STEP).unwrap();
        let mut out = Vec::new();
        while self.writer.pending() {
            out.extend(self.writer.take_output());
        }
        self.file.write_all(&out[..out.len() / 2]).unwrap();
    }

    /// Finishes it, and gives its path.
    pub fn finish(mut self) -> PathBuf {
        let done = (self.writer).finish(self.at, &[self.at], Finish::default());
        self.file.write_all(&done.unwrap().tail).unwrap();
        self.path
    }

    fn put(&mut self) {
        while self.writer.pending() {
            self.file.write_all(&self.writer.take_output()).unwrap();
        }
        self.file.write_all(&self.writer.take_output()).unwrap();
    }
}

/// What waits, by the viewer's address and the gate's name ("preview", "catalog"), each with
/// the thread that holds it: the frame's.
static HELD: Mutex<Vec<(usize, &'static str, ThreadId)>> = Mutex::new(Vec::new());
static TURN: Condvar = Condvar::new();

/// Holds `viewer`'s previews on their workers until the guard drops; one reached on the
/// calling thread, the frame's, panics.
pub fn hold(viewer: &Viewer) -> Held {
    hold_at(viewer, "preview")
}

/// Holds `viewer`'s catalog reads the same way.
pub fn hold_catalog(viewer: &Viewer) -> Held {
    hold_at(viewer, "catalog")
}

fn hold_at(viewer: &Viewer, what: &'static str) -> Held {
    let at = viewer as *const Viewer as usize;
    held().push((at, what, std::thread::current().id()));
    Held(at, what)
}

/// The held viewers, whatever a test that panicked holding them left.
fn held() -> MutexGuard<'static, Vec<(usize, &'static str, ThreadId)>> {
    HELD.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Held(usize, &'static str);

impl Drop for Held {
    fn drop(&mut self) {
        held().retain(|(at, what, _)| (*at, *what) != (self.0, self.1));
        TURN.notify_all();
    }
}

thread_local! {
    /// The thread draws a test's frame: nothing that waits or builds the list may run there.
    static ON_FRAME: Cell<bool> = const { Cell::new(false) };
}

/// `run` on the frame's thread, as a frame: `on_frame` says so while it runs.
pub fn as_frame<T>(run: impl FnOnce() -> T) -> T {
    ON_FRAME.set(true);
    let out = run();
    ON_FRAME.set(false);
    out
}

pub fn on_frame() -> bool {
    ON_FRAME.get()
}

pub fn gate(viewer: &Viewer, what: &'static str) {
    let at = viewer as *const Viewer as usize;
    let me = std::thread::current().id();
    let mut guard = held();
    while let Some(&(_, _, frame)) = guard.iter().find(|(a, w, _)| (*a, *w) == (at, what)) {
        // Let go first: the hold's guard drops as the panic unwinds, and takes the lock.
        if frame == me {
            drop(guard);
            panic!("the frame's thread reached the held {what}");
        }
        guard = TURN.wait(guard).unwrap_or_else(|e| e.into_inner());
    }
}
