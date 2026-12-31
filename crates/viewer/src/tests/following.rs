//! Following a recording that another program is still writing: what the window shows as it grows,
//! what it says of that, and the finished recording in its place.

use std::ops::Range;

use egui::accesskit::Role;
use egui::{Key, Modifiers};
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_egui::Progress;
use escapement_tickwave_format::edit::{Fields, Op};

use escapement_tickwave_viewing::open::Request;

use super::entries::{LEAST, WIDE, drawn as drawn_in, find, sent, tapped};
use super::handed::{listening, request, takes};
use super::*;
use crate::capture::{Offer, Saves, UNFINISHED, UNFINISHED_SIDECAR};
use crate::testing::{HANGS, Node, Recorder, STEP};

const REPAIR: &str = "Repair a copy";
/// How it stands: as Follow is pressed or not at the strip's end, or by what is said there.
const FOLLOWING: &str = "Following";
const GROWING: &str = "Being written";
const QUIET: &str = "Nothing more is being written";
/// CLK as a serial line: from its second edge on, a byte every ten.
pub(super) const UART: &str = r#"
[[decode]]
id = "uart"
decoder = "uart"
version = 1
inputs = { line = "CLK" }
settings = { baud = 1000000 }
"#;

/// A window on a recording being written, which its recorder has written 2 ms of.
pub(super) struct Window {
    pub(super) app: App,
    pub(super) ctx: Context,
    recorder: Option<Recorder>,
    dir: tempfile::TempDir,
}

/// The recorder's file in `dir`, with 2 ms in it.
fn recorder(dir: &Path) -> Recorder {
    let mut recorder = Recorder::new(dir.join("growing.tickwave"));
    recorder.write(2_000);
    recorder
}

impl Window {
    pub(super) fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let recorder = recorder(dir.path());
        let mut window = Self {
            app: app(None),
            ctx: desktop_context(),
            recorder: Some(recorder),
            dir,
        };
        window.app.shared.spools = window.dir.path().join("spools");
        std::fs::create_dir(&window.app.shared.spools).unwrap();
        window.open(None);
        window
    }

    fn path(&self) -> PathBuf {
        self.dir.path().join("growing.tickwave")
    }

    fn open(&mut self, sidecar: Option<PathBuf>) {
        let (path, ctx) = (self.path(), self.ctx.clone());
        self.app
            .tab
            .open(&mut self.app.shared, &ctx, path, sidecar, OpenAt::default());
        self.until("the open", |app| app.tab.opening.is_none());
        let at = self.at();
        self.until("what there is of it", |app| {
            capture(app).length() == Some(at)
        });
    }

    /// Where the recorder has written to.
    fn at(&self) -> i64 {
        self.recorder.as_ref().map_or(0, |r| r.at)
    }

    fn write(&mut self, n: i64) {
        self.recorder.as_mut().unwrap().write(n);
        let at = self.at();
        self.until("more of it", |app| capture(app).length() == Some(at));
    }

    pub(super) fn finish(&mut self) {
        self.recorder.take().unwrap().finish();
        self.until("the finish", |app| capture(app).follows().is_none());
    }

    /// Finishes it, a sidecar of `tables` beside it.
    fn finish_with(&mut self, tables: &str) {
        // What the recording is called once it's finished isn't known until then.
        let copy = self.dir.path().join("copy.tickwave");
        self.recorder.take().unwrap().finish();
        std::fs::copy(self.path(), &copy).unwrap();
        let id = Capture::open(&self.ctx, copy, None).unwrap().id();
        let format = "format = \"tickwave-annotations/1.1\"";
        let hand = format!("{format}\nrecording_id = \"{id}\"\n\n{tables}");
        std::fs::write(self.dir.path().join("growing.annotations.toml"), hand).unwrap();
        self.until("the finish", |app| capture(app).follows().is_none());
    }

    fn until(&mut self, what: &str, done: impl Fn(&App) -> bool) -> Vec<Node> {
        let t = std::time::Instant::now();
        loop {
            let nodes = self.frame(vec![]);
            if done(&self.app) {
                return nodes;
            }
            let has = (told(&nodes), drawn(&self.app));
            assert!(t.elapsed() < HANGS, "{what}: {has:?}");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    /// Frames until the window says `words`, or it stands so.
    fn says(&mut self, words: &str) -> Vec<Node> {
        let t = std::time::Instant::now();
        loop {
            let nodes = self.frame(vec![]);
            if told(&nodes).contains(&words) || stands(&nodes) == Some(words) {
                return nodes;
            }
            let has = (told(&nodes), stands(&nodes));
            assert!(t.elapsed() < HANGS, "{words}: {has:?}");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> Vec<Node> {
        sent(&mut self.app, &self.ctx, WIDE, events)
    }

    fn tap(&mut self, key: Key) {
        self.frame(tapped(key, Modifiers::NONE));
        self.frame(vec![]);
    }

    fn capture(&mut self) -> &mut Capture {
        self.app.tab.capture.as_mut().unwrap()
    }

    /// The stretch in view, once it's drawn.
    fn seen(&mut self) -> Range<i64> {
        self.frame(vec![]);
        self.until("the view", |app| capture(app).seen().is_some());
        capture(&self.app).seen().unwrap()
    }

    /// Whether the folder for scratch files has any.
    fn spools(&self) -> usize {
        std::fs::read_dir(&self.app.shared.spools).unwrap().count()
    }
}

fn capture(app: &App) -> &Capture {
    app.tab.capture.as_ref().expect("a recording open")
}

/// The words the window shows.
fn told(nodes: &[Node]) -> Vec<&str> {
    let words = nodes.iter().filter(|n| n.role == Role::Label);
    words.map(|n| &*n.value).collect()
}

/// How the recording stands, by the strip's end.
fn stands(nodes: &[Node]) -> Option<&'static str> {
    let follow = nodes.iter().find(|n| n.label == "Follow");
    let quiet = nodes.iter().any(|n| n.label == QUIET || n.value == QUIET);
    assert!(!(quiet && follow.is_some()), "one or the other");
    match follow {
        Some(n) if n.on => Some(FOLLOWING),
        Some(_) => Some(GROWING),
        None => quiet.then_some(QUIET),
    }
}

/// The end moves in as it's written, the whole recording in view; a stretch the reader goes to
/// holds still. End follows the end again, the stretch as wide, and Home the whole recording.
#[test]
fn the_end_moves_in_until_the_reader_moves_the_view() {
    let mut w = Window::new();
    w.says(FOLLOWING);
    assert_eq!(w.seen(), 0..2_000 * STEP);
    w.write(1_000);
    assert_eq!(w.seen(), 0..3_000 * STEP);
    let size = |w: &mut Window| {
        let rows = w.capture().details();
        let of = |label: &str| rows.iter().find(|(l, _)| l == label).unwrap().1.clone();
        (of("Length"), of("Size"))
    };
    let was = size(&mut w);
    assert_eq!(was.0.replace('\u{a0}', " "), "3.000000 ms");
    w.capture().set_window(500_000..900_000);
    w.says(GROWING);
    w.write(1_000);
    assert_eq!(w.seen(), 500_000..900_000, "it holds still");
    let now = size(&mut w);
    assert_eq!(now.0.replace('\u{a0}', " "), "4.000000 ms");
    assert_ne!(now.1, was.1);
    w.tap(Key::End);
    w.says(FOLLOWING);
    assert_eq!(w.seen(), 3_600_000..4_000_000);
    w.write(1_000);
    assert_eq!(w.seen(), 4_600_000..5_000_000);
    w.tap(Key::Home);
    w.write(1_000);
    assert_eq!(w.seen(), 0..6_000_000);
}

/// Following leaves nothing to go back to but where it was let go at. Back from there on follows
/// nothing.
#[test]
fn back_goes_to_where_following_was_let_go_at() {
    let mut w = Window::new();
    let back = |w: &mut Window| !find(&w.frame(vec![]), "Back to what was shown before").off;
    w.seen();
    for _ in 0..3 {
        w.write(1_000);
        w.seen();
        (0..30).for_each(|_| _ = w.frame(vec![]));
    }
    assert!(!back(&mut w));
    w.capture().set_window(500_000..900_000);
    w.seen();
    assert!(back(&mut w));
    w.write(1_000);
    w.tap(Key::Backspace);
    assert_eq!(w.capture().window(), Some(0..5_000 * STEP));
    w.write(1_000);
    assert_eq!(
        w.capture().window(),
        Some(0..5_000 * STEP),
        "it holds still"
    );
}

/// In a field, End is the caret's.
#[test]
fn end_in_a_field_leaves_the_view() {
    let mut w = Window::new();
    w.capture().set_window(500_000..900_000);
    w.recorder.as_mut().unwrap().mark("sync", 7_000);
    w.frame(vec![egui::Event::Text("/".into())]);
    let nodes = w.frame(vec![]);
    let field = find(&nodes, "Find");
    assert_eq!((field.role, field.focused), (Role::TextInput, true));
    w.tap(Key::End);
    assert_eq!(w.seen(), 500_000..900_000);
}

/// Once its writer finishes it, the recording is one like any other, as the reader has it: the
/// window, the cursors and the rows; and its copy goes. A followed stretch stays where it
/// was as the end came.
#[test]
fn the_finished_recording_takes_its_place() {
    let mut w = Window::new();
    w.capture().place_cursors([100_000, 700_000]);
    w.capture().set_window(500_000..900_000);
    super::shaping::tick(&mut w.app, &w.ctx, &["V"]);
    let rows = w.capture().rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        w.spools(),
        2,
        "its copy, and what the row's menu read the notes over"
    );
    w.tap(Key::End);
    w.write(1_000);
    assert_eq!(w.seen(), 2_600_000..3_000_000);
    w.recorder.as_mut().unwrap().write(1_000);
    w.finish();
    assert_eq!(w.seen(), 3_600_000..4_000_000);
    let capture = w.capture();
    assert_eq!(capture.window(), Some(3_600_000..4_000_000));
    assert_eq!(capture.placed(), [Some(100_000), Some(700_000)]);
    assert_eq!(capture.rows(), rows);
    assert!(matches!(capture.stage, Stage::Recording));
    assert_eq!(capture.failure(), None);
    assert_eq!(stands(&w.frame(vec![])), None);
    w.until("both gone", |app| {
        std::fs::read_dir(&app.shared.spools).unwrap().count() == 0
    });
    let whole = Capture::open(&w.ctx, w.path(), None).unwrap();
    assert_eq!(w.capture().details(), whole.details());
}

/// What a question on the screen is about stays: the finished recording waits for its answer.
#[test]
fn a_question_keeps_the_finished_recording_waiting() {
    let mut w = Window::new();
    w.app.tab.leaving = Some(Leave::Close);
    w.recorder.take().unwrap().finish();
    let t = std::time::Instant::now();
    while t.elapsed() < std::time::Duration::from_millis(400) {
        w.frame(vec![]);
        assert!(capture(&w.app).follows().is_some());
    }
    w.app.tab.leaving = None;
    w.until("the finish", |app| capture(app).follows().is_none());
}

/// What was drawn shows until the finished recording has been read: no frame between is empty.
#[test]
fn no_frame_is_empty_as_the_finished_recording_comes() {
    let mut w = Window::new();
    w.seen();
    w.recorder.take().unwrap().finish();
    let (ctx, t) = (w.ctx.clone(), std::time::Instant::now());
    while !w.capture().keep_following(&ctx, false) {
        assert!(t.elapsed() < HANGS, "the finish");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    // Nothing has asked the finished one yet.
    assert!(w.capture().viewer().answer().is_some());
}

/// Ten seconds without a byte are said at the strip's end, with the repair under them and no box by its
/// name; and it follows again where more comes.
#[test]
fn quiet_is_said_at_the_strips_end_with_the_repair() {
    let mut w = Window::new();
    let repairs = |nodes: &[Node]| nodes.iter().filter(|n| n.label == REPAIR).count();
    let nodes = w.says(FOLLOWING);
    assert_eq!(repairs(&nodes), 0);
    w.says(QUIET);
    let nodes = w.frame(vec![]);
    let strip = find(&nodes, "The whole capture").rect;
    let repair = find(&nodes, REPAIR);
    assert!(!repair.off && strip.contains_rect(repair.rect));
    assert_eq!(repairs(&nodes), 1);
    assert!(!nodes.iter().any(|n| n.label == "Shut"), "no box");
    assert!(capture(&w.app).quiet().unwrap() >= std::time::Duration::from_secs(3));
    w.recorder.as_mut().unwrap().write(1_000);
    let nodes = w.says(FOLLOWING);
    assert_eq!(repairs(&nodes), 0);
    assert_eq!(capture(&w.app).quiet(), None);
    w.capture().set_window(500_000..900_000);
    w.says(GROWING);
}

/// The repair is whole in the strip in a window of any width, and leaves in sight the recording's name,
/// and Save where there is a note to save.
#[test]
fn it_fits_a_window_of_any_width() {
    let mut w = Window::new();
    for noted in [false, true] {
        if noted {
            note(&mut w, "mine", 1_000_000);
        }
        w.says(QUIET);
        for width in (LEAST.x as usize..=WIDE.x as usize).step_by(20) {
            let size = egui::vec2(width as f32, LEAST.y);
            let nodes = super::entries::after(&mut w.app, &w.ctx, size, vec![]);
            let of = |label: &str| find(&nodes, label).rect;
            let (strip, repair) = (of("The whole capture"), of(REPAIR));
            assert!(strip.contains_rect(repair), "{width}: {repair:?}");
            let mut name: Vec<&Node> = (nodes.iter())
                .filter(|n| n.label == "growing" && n.rect.top() > 40.0)
                .collect();
            name.extend(nodes.iter().filter(|n| n.label == "Save"));
            assert_eq!(name.len(), 1 + usize::from(noted), "{width}");
            for name in name {
                let at = name.rect;
                assert!(!strip.intersects(at), "{width}: {strip:?} over {at:?}");
            }
        }
    }
}

/// The repair is of the recording shown, whatever didn't open over it, asks first where a note isn't
/// saved, and is off while another is made.
#[test]
fn the_repair_is_of_the_recording_shown() {
    let mut w = Window::new();
    note(&mut w, "mine", 1_000_000);
    w.says(QUIET);
    let ctx = w.ctx.clone();
    let cut = w.dir.path().join("cut.tickwave");
    (w.app.tab.error, w.app.tab.repairable) = (Some("It is cut off.".into()), Some(cut));
    w.frame(vec![]);
    let nodes = w.frame(vec![]);
    let ways: Vec<&Node> = nodes.iter().filter(|n| n.label == REPAIR).collect();
    let strip = find(&nodes, "The whole capture").rect;
    let (here, over): (Vec<&Node>, Vec<&Node>) =
        (ways.iter()).partition(|n| strip.contains_rect(n.rect));
    assert_eq!((here.len(), over.len()), (1, 1), "each has its own");
    let press = crate::testing::click(here[0].rect.center());
    super::entries::after(&mut w.app, &ctx, WIDE, press);
    assert!(matches!(w.app.tab.leaving, Some(Leave::Open(Next::Repair))));
    assert_eq!(w.app.tab.to_repair(), Some(w.path()));
    super::press(&mut w.app, &ctx, "Keep editing");
    let held = Pending::cancellable(&ctx, "held", |stop| {
        while !stop.load(std::sync::atomic::Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        Ok(())
    });
    let (from, to) = (w.path(), w.dir.path().join("copy.tickwave"));
    w.app.tab.repairing = Some(crate::repairing::Repairing {
        from,
        to,
        size: 100,
        read: Arc::default(),
        result: held.unwrap(),
    });
    let nodes = w.frame(vec![]);
    let off = find(&nodes, REPAIR);
    assert!(
        off.off && off.says == "A copy is still being repaired",
        "{off:?}"
    );
}

/// One whose writer stopped long ago opens on what it has, and a repaired copy of it opens in its
/// place as it stands.
#[test]
fn a_crashed_one_opens_and_its_repaired_copy_takes_its_place() {
    let dir = tempfile::tempdir().unwrap();
    let mut crashed = recorder(dir.path());
    crashed.tear();
    drop(crashed);
    let ctx = desktop_context();
    let mut app = app(None);
    app.shared.spools = dir.path().join("spools");
    std::fs::create_dir(&app.shared.spools).unwrap();
    let mut w = Window {
        app,
        ctx,
        recorder: None,
        dir,
    };
    let (path, ctx) = (w.path(), w.ctx.clone());
    w.app.tab.open(
        &mut w.app.shared,
        &ctx,
        path.clone(),
        None,
        OpenAt::default(),
    );
    w.until("the open", |app| app.tab.opening.is_none());
    assert_eq!(w.app.tab.error, None);
    w.says(QUIET);
    assert_eq!(w.seen(), 0..2_000 * STEP);
    w.capture().place_cursors([100_000, 700_000]);
    let to = w.dir.path().join("growing-repaired.tickwave");
    w.app.tab.repair(&ctx, path, to.clone());
    w.until("the copy on its way", |app| capture(app).finishing());
    assert_eq!(capture(&w.app).repairable(), None);
    let title = egui::ViewportCommand::Title(format!("growing-repaired.tickwave · {TITLE}"));
    let t = std::time::Instant::now();
    loop {
        let out = ctx.run_ui(egui::RawInput::default(), |ui| {
            eframe::App::logic(&mut w.app, ui.ctx(), &mut eframe::Frame::_new_kittest())
        });
        let titled = commands(out).contains(&title);
        if capture(&w.app).follows().is_none() {
            assert!(titled);
            break;
        }
        assert!(t.elapsed() < HANGS, "the copy");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(w.app.tab.error, None);
    let capture = w.capture();
    assert_eq!(capture.path(), to);
    assert_eq!(capture.title(), "growing-repaired.tickwave");
    assert_eq!(capture.placed(), [Some(100_000), Some(700_000)]);
}

/// What ends it is said, what was drawn stays, and the repair is offered only of a file that can be
/// repaired.
#[test]
fn a_file_that_goes_wrong_is_said_and_what_was_drawn_stays() {
    type Wrong = fn(&mut Window);
    let cases: [(&str, bool, Wrong); 4] = [
        ("Stopped: it was cut short.", false, |w| {
            let file = std::fs::OpenOptions::new().write(true).open(w.path());
            file.unwrap().set_len(40).unwrap();
        }),
        ("Stopped: it isn't there any more.", false, |w| {
            std::fs::remove_file(w.path()).unwrap();
        }),
        ("Stopped: another file took its place.", false, |w| {
            let other = w.dir.path().join("other.tickwave");
            drop(Recorder::new(other.clone()));
            std::fs::rename(other, w.path()).unwrap();
        }),
        ("Stopped: it's damaged from byte", true, |w| {
            let mut file = std::fs::OpenOptions::new()
                .append(true)
                .open(w.path())
                .unwrap();
            std::io::Write::write_all(&mut file, &[0; 64]).unwrap();
        }),
    ];
    for (words, repairs, wrong) in cases {
        let mut w = Window::new();
        w.write(1_000);
        wrong(&mut w);
        w.until(words, |app| {
            capture(app)
                .failure()
                .is_some_and(|said| said.starts_with(words))
        });
        w.frame(vec![]);
        let nodes = w.frame(vec![]);
        let says = told(&nodes).iter().any(|said| said.starts_with(words));
        assert!(says, "{:?}", told(&nodes));
        assert_eq!(stands(&nodes), Some(QUIET), "{words}");
        let ways = |nodes: &[Node]| nodes.iter().filter(|n| n.label == REPAIR).count();
        assert_eq!(ways(&nodes), usize::from(repairs), "{words}");
        // Nor by what is said of this one, where another didn't open before.
        w.app.tab.repairable = Some(PathBuf::from("another.tickwave"));
        assert_eq!(ways(&w.frame(vec![])), usize::from(repairs), "{words}");
        assert_eq!(w.seen(), 0..3_000 * STEP, "{words}");
        w.capture().set_window(500_000..900_000);
        assert_eq!(w.seen(), 500_000..900_000, "{words}");
    }
}

/// A finished recording put in place of one being written, which has other channels, isn't shown
/// for it.
#[test]
fn another_recording_in_its_place_is_said() {
    let mut w = Window::new();
    let other = w.dir.path().join("other.tickwave");
    std::fs::copy(crate::testing::fixture("energy.tickwave"), &other).unwrap();
    std::fs::rename(other, w.path()).unwrap();
    let words = "Could not open growing.tickwave: another recording took its place";
    w.until(words, |app| {
        capture(app).failure().as_deref() == Some(words)
    });
    assert_eq!(w.seen(), 0..2_000 * STEP);
    assert_eq!(w.capture().rows().len(), 2);
}

/// What reads a finished recording is off, and says why: Save, a merge, its annotations, the
/// browser. Where the reader left off isn't kept.
#[test]
fn what_needs_it_finished_says_so() {
    let mut w = Window::new();
    let capture = w.capture();
    assert_eq!(capture.off(Offer::Add), Some(UNFINISHED));
    assert_eq!(capture.off(Offer::CopyNotes), Some(UNFINISHED));
    assert!(capture.leaving().is_none());
    let sidecar = w.dir.path().join("growing.annotations.toml");
    let refused = w.app.tab.refused(&[sidecar], None);
    let (_, why) = refused.expect("it's refused");
    assert_eq!(why.says, UNFINISHED_SIDECAR.english());
    let nodes = w.frame(vec![]);
    assert!(!nodes.iter().any(|n| n.label == "Save"));
}

/// The list A to B is read again as it grows: from A to a B past its end so far there are more
/// edges once more is written.
#[test]
fn the_list_a_to_b_is_read_again_as_it_grows() {
    let mut w = Window::new();
    w.capture().place_cursors([0, 10_000 * STEP]);
    w.frame(vec![]);
    open_list(&mut w.app, List::Cursors);
    let edges = |w: &mut Window, n: &str| {
        let t = std::time::Instant::now();
        loop {
            let nodes = w.frame(vec![]);
            if nodes
                .iter()
                .any(|x| x.value.contains(n) || x.label.contains(n))
            {
                return;
            }
            let said: Vec<&str> = nodes.iter().map(|n| &*n.value).collect();
            assert!(t.elapsed() < HANGS, "{n} in {said:?}");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    edges(&mut w, "edges 2,000");
    w.write(2_000);
    edges(&mut w, "edges 4,000");
}

/// How far the decoders shown have read.
fn decoded(app: &App) -> Option<i64> {
    let (decode, ..) = capture(app).decoding()?;
    match decode.progress() {
        Progress::Running(reached) => Some(reached[0].finished?),
        _ => None,
    }
}

/// Decoders read on as it grows, and in the finished recording, what the reader selected of them
/// still selected; and go into its sidecar, to be saved.
#[test]
fn decoders_read_on_and_into_the_finished_recording() {
    let mut w = Window::new();
    let (ctx, recipe) = (w.ctx.clone(), Recipe::parse(UART).unwrap());
    w.capture().decode_with(&ctx, recipe.clone());
    w.until("the first", |app| decoded(app) == Some(2_000 * STEP));
    let byte = "uart/byte/21000";
    let t = std::time::Instant::now();
    while w.capture().decoded_span(byte).unwrap().is_none() {
        assert!(t.elapsed() < HANGS, "{byte}");
        w.frame(vec![]);
    }
    w.write(2_000);
    w.until("the rest", |app| decoded(app) == Some(4_000 * STEP));
    let selected = |w: &mut Window| {
        let (decode, state, _) = w.capture().decoding().unwrap();
        decode.cited(state)
    };
    w.until("still selected", |app| {
        let (decode, state, _) = capture(app).decoding().unwrap();
        decode.cited(state).as_deref() == Some(byte)
    });
    assert_eq!(w.capture().to_save(), Err(UNFINISHED));
    let nodes = w.frame(vec![]);
    assert!(find(&nodes, "Save").off);
    assert!(w.capture().unsaved(), "a close asks");
    w.recorder.as_mut().unwrap().write(1_000);
    w.finish();
    w.until("the finished one", |app| decoded(app) == Some(5_000 * STEP));
    w.frame(vec![]);
    assert_eq!(selected(&mut w).as_deref(), Some(byte));
    w.until("the sidecar", |app| {
        capture(app).to_save() == Ok(Saves::Notes)
    });
    let text = w.capture().document().unwrap().text().to_owned();
    assert!(text.contains("id = \"uart\""), "{text}");
}

/// The words `shape` draws.
fn said_in(shape: &egui::Shape, words: &mut Vec<String>) {
    match shape {
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| said_in(s, words)),
        egui::Shape::Text(t) => words.push(t.galley.text().to_owned()),
        _ => {}
    }
}

/// Each time the decoders have read it again, what they read is drawn as what was: a row of boxes
/// goes on as boxes, with no counts between, also over a window too long to decode ahead of a pass.
#[test]
fn rows_stay_boxes_as_the_decoders_read_it_again() {
    let mut w = Window::new();
    w.write(4_000);
    let ctx = w.ctx.clone();
    // 25 steps to a bit, of a line that turns every step: bytes wide enough to say what they are.
    let slow = UART.replace("1000000", "40000");
    w.capture().decode_with(&ctx, Recipe::parse(&slow).unwrap());
    let counted = |w: &mut Window| {
        let out = drawn_in(&mut w.app, &w.ctx, WIDE, vec![]);
        let mut words = Vec::new();
        out.shapes
            .iter()
            .for_each(|s| said_in(&s.shape, &mut words));
        out.drop_without_applying_deltas();
        (!words.iter().any(|w| w == "U")).then_some(words)
    };
    let t = std::time::Instant::now();
    while let Some(words) = counted(&mut w) {
        assert!(t.elapsed() < HANGS, "the first: {words:?}");
    }
    w.until("all of it", |app| decoded(app) == Some(6_000 * STEP));
    for to in [6_500, 7_000] {
        w.recorder.as_mut().unwrap().write(500);
        let t = std::time::Instant::now();
        while decoded(&w.app) != Some(to * STEP) {
            let counts = counted(&mut w);
            assert_eq!(counts, None, "at {:?}, to {to}", decoded(&w.app));
            assert!(t.elapsed() < HANGS, "{to}");
        }
        assert_eq!(counted(&mut w), None, "once {to} is read");
    }
}

/// Where the finished recording has decoders of its own, the reader's come beside them.
#[test]
fn decoders_go_beside_those_of_its_sidecar() {
    let mut w = Window::new();
    let ctx = w.ctx.clone();
    w.capture().decode_with(&ctx, Recipe::parse(UART).unwrap());
    w.finish_with(&UART.replace("\"uart\"\ndecoder", "\"theirs\"\ndecoder"));
    w.until("both", |app| {
        let running = capture(app)
            .decoding()
            .map(|(d, ..)| d.recipe().to_tables());
        let ids: Vec<String> = (running.iter().flatten()).map(|a| a.id.clone()).collect();
        ids == ["uart", "theirs"]
    });
}

/// A note on the recording, put in as the editor's Add does.
fn note(w: &mut Window, id: &str, start: i64) {
    let ctx = w.ctx.clone();
    let time = |ticks| Some(escapement_tickwave_format::annotations::Time::Ticks(ticks));
    let fields = Fields {
        id: Some(id.into()),
        start: time(start),
        end: time(start + 40_000),
        label: Some(id.into()),
        ..Fields::default()
    };
    let t = std::time::Instant::now();
    loop {
        let index = w.capture().document().map_or(0, |d| d.notes());
        let op = Op::Insert {
            index,
            fields: fields.clone(),
        };
        if w.capture().edit(&ctx, op) {
            break;
        }
        assert!(t.elapsed() < HANGS, "the document");
        w.frame(vec![]);
    }
    w.until("the note", |app| {
        (capture(app).document())
            .is_some_and(|d| d.idle() && ids(d.text()).contains(&id.to_owned()))
    });
}

/// The ids of the notes in a sidecar's `text`, in order.
fn ids(text: &str) -> Vec<String> {
    let notes = escapement_tickwave_format::edit::fields(text).unwrap();
    notes.into_iter().filter_map(|n| n.id).collect()
}

/// The ids of the notes drawn.
fn drawn(app: &App) -> Vec<String> {
    let answer = (app.tab.capture.as_ref()).and_then(|c| c.viewer().answer());
    let markers = answer.map(|a| a.markers.clone()).unwrap_or_default();
    let mut ids: Vec<String> = (markers.window.entries.iter())
        .map(|m| m.annotation.id.clone())
        .collect();
    ids.sort();
    ids
}

/// The reader's notes show beside the recorder's own marks; they can't be saved until the recording
/// is finished, and then can, into it: nothing is written before.
#[test]
fn notes_are_edited_and_carried_to_the_finished_recording() {
    let mut w = Window::new();
    w.recorder.as_mut().unwrap().mark("sync", 7_000);
    w.until("the recorder's", |app| drawn(app) == ["recorder/sync"]);
    note(&mut w, "mine", 1_000_000);
    w.until("both", |app| drawn(app) == ["mine", "recorder/sync"]);
    // The list is read by itself.
    w.until("both listed", |app| capture(app).annotations() == 2);
    assert_eq!(w.capture().to_save(), Err(UNFINISHED));
    assert!(w.capture().unsaved(), "a close asks");
    let nodes = w.frame(vec![]);
    assert!(find(&nodes, "Save").off);
    w.write(1_000);
    assert_eq!(drawn(&w.app), ["mine", "recorder/sync"], "as it grows");
    w.recorder.as_mut().unwrap().mark("late", 9_000);
    w.finish();
    w.until("all of them", |app| {
        drawn(app) == ["mine", "recorder/late", "recorder/sync"]
    });
    w.until("the document", |app| capture(app).document().is_some());
    assert_eq!(w.capture().to_save(), Ok(Saves::Notes));
    assert!(w.capture().unsaved());
    assert!(w.capture().editing_lost(true));
    let beside = w.dir.path().join("growing.annotations.toml");
    assert!(!beside.exists(), "nothing written unasked");
    let nodes = w.frame(vec![]);
    let save = "Save the notes, the decoders and how it opens in growing.tickwave";
    assert_eq!(find(&nodes, "Save").says, save);
}

/// A note made while the finished recording is on its way goes with it.
#[test]
fn a_note_made_as_the_finished_recording_opens_goes_with_it() {
    let mut w = Window::new();
    note(&mut w, "first", 1_000_000);
    w.recorder.take().unwrap().finish();
    w.until("it opens", |app| capture(app).finishing());
    note(&mut w, "second", 1_200_000);
    w.until("the finish", |app| capture(app).follows().is_none());
    w.until("the document", |app| capture(app).document().is_some());
    let text = w.capture().document().unwrap().text().to_owned();
    assert_eq!(ids(&text), ["first", "second"]);
}

/// Those of the sidecar it has are kept, and come first, one of the reader's with an id it has under
/// another.
#[test]
fn notes_go_after_those_of_its_sidecar() {
    let mut w = Window::new();
    note(&mut w, "mine", 1_000_000);
    note(&mut w, "kept", 1_200_000);
    w.finish_with("# As it was.\n[[annotation]]\nid = \"kept\"\nstart = 5000\n");
    w.until("the document", |app| capture(app).document().is_some());
    let text = w.capture().document().unwrap().text().to_owned();
    assert_eq!(ids(&text), ["kept", "mine", "kept-2"]);
    assert!(text.contains("# As it was."), "{text}");
}

/// A second start on the file goes to the window that follows it, though it was written since, with
/// the sidecar it was opened with or none named; not once something else took the file's place.
#[test]
fn a_second_start_goes_to_the_window_that_follows() {
    let mut w = Window::new();
    let (path, ctx) = (w.path(), w.ctx.clone());
    let mine = w.dir.path().join("mine.toml");
    std::fs::write(&mine, "").unwrap();
    w.open(Some(mine.clone()));
    let (_places, places) = listening(&ctx, &mut w.app);
    std::thread::sleep(std::time::Duration::from_millis(20));
    w.write(1_000);
    let there = Request {
        window: Some("500000..900000".into()),
        ..request(&path)
    };
    assert!(takes(&mut w.app, &ctx, &places, there));
    assert_eq!(w.seen(), 500_000..900_000);
    let with = |sidecar: &Path| Request {
        sidecar: Some(sidecar.to_str().unwrap().into()),
        ..request(&path)
    };
    std::fs::write(&mine, " ").unwrap();
    assert!(takes(&mut w.app, &ctx, &places, with(&mine)));
    let other = w.dir.path().join("growing.annotations.toml");
    std::fs::write(&other, "").unwrap();
    assert!(!takes(&mut w.app, &ctx, &places, with(&other)));
    assert!(capture(&w.app).follows().is_some());

    let another = w.dir.path().join("other.tickwave");
    drop(Recorder::new(another.clone()));
    std::fs::rename(another, &path).unwrap();
    w.until("the stop", |app| capture(app).failure().is_some());
    assert!(!takes(&mut w.app, &ctx, &places, request(&path)));
}

/// So does one that names the address its sidecar was read at, and it does once it's finished.
#[test]
fn a_second_start_with_its_sidecars_address_goes_there_too() {
    let mut w = Window::new();
    let (path, ctx) = (w.path(), w.ctx.clone());
    let url = "http://127.0.0.1:9/growing.annotations.toml";
    w.capture().sidecar_from(Some(url.into()));
    let (_places, places) = listening(&ctx, &mut w.app);
    let there = || Request {
        sidecar: Some(url.into()),
        ..request(&path)
    };
    assert!(takes(&mut w.app, &ctx, &places, there()));
    w.finish();
    assert!(takes(&mut w.app, &ctx, &places, there()));
}

/// As the process ends, what it wrote for itself goes.
#[test]
fn its_copies_go_as_the_app_ends() {
    let mut w = Window::new();
    note(&mut w, "mine", 1_000_000);
    assert_eq!(w.spools(), 2);
    w.capture().remove_spools();
    assert_eq!(w.spools(), 0);
}

/// A finished recording cut short in place while it's shown: it's said, and what was drawn stays.
#[test]
fn a_finished_one_cut_short_is_said() {
    let mut w = Window::new();
    for _ in 0..30 {
        w.recorder.as_mut().unwrap().write(1_000);
    }
    w.finish();
    assert_eq!(w.seen(), 0..32_000 * STEP);
    let file = std::fs::OpenOptions::new().write(true).open(w.path());
    file.unwrap().set_len(40).unwrap();
    let drawn = w.capture().viewer().answer().unwrap();
    w.capture().set_window(20_500_000..20_510_000);
    w.until("what went wrong", |app| {
        capture(app)
            .failure()
            .is_some_and(|said| said.starts_with("Data did not load"))
    });
    let still = w.capture().viewer().answer().unwrap();
    assert_eq!(still.window, drawn.window);
}
