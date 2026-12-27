//! The notes on a recording that another program is still writing, its writer's and the reader's,
//! and what becomes of them as it's finished.

use escapement_tickwave_decode::recipe::Recipe;

use super::*;
use crate::testing::Recorder;

const MARK: &str = "recorder/sync";
const UART: &str = "[[decode]]\nid = \"uart\"\ndecoder = \"uart\"\nversion = 1\n\
                    inputs = { line = \"CLK\" }\nsettings = { baud = 1000000 }\n";

/// A recording being written, 2 ms of it so far, and the window that follows it.
struct Written {
    scene: Scene,
    recorder: Option<Recorder>,
    dir: tempfile::TempDir,
}

impl std::ops::Deref for Written {
    type Target = Scene;

    fn deref(&self) -> &Scene {
        &self.scene
    }
}

impl std::ops::DerefMut for Written {
    fn deref_mut(&mut self) -> &mut Scene {
        &mut self.scene
    }
}

impl Written {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut recorder = Recorder::new(dir.path().join("growing.tickwave"));
        recorder.write(2_000);
        let ctx = context();
        let source = Source::File(recorder.path.clone());
        let capture = Capture::open_or_follow(&ctx, source, None, dir.path()).unwrap();
        let mut scene = Scene {
            capture,
            menus: Menus::default(),
            panel: Size::default(),
            ctx,
            size: egui::vec2(1600.0, 900.0),
        };
        scene.until("what there is of it", |s| s.length() == Some(2_000_000));
        Self {
            scene,
            recorder: Some(recorder),
            dir,
        }
    }

    fn mark(&mut self, id: &str, tick: i64) {
        self.recorder.as_mut().unwrap().mark(id, tick);
    }

    /// Finishes it, with a sidecar of `tables` where some are given.
    fn finish(&mut self, tables: Option<&str>) {
        let path = self.recorder.take().unwrap().finish();
        if let Some(tables) = tables {
            let copy = self.dir.path().join("copy.tickwave");
            fs::copy(&path, &copy).unwrap();
            let id = Capture::open(&self.ctx, copy, None).unwrap().id();
            let format = "format = \"tickwave-annotations/1.1\"";
            let hand = format!("{format}\nrecording_id = \"{id}\"\n\n{tables}");
            fs::write(self.sidecar(), hand).unwrap();
        }
    }

    fn finished(&mut self) {
        self.until("the finish", |s| s.follows().is_none());
        self.landed();
        self.catalogued();
    }

    fn sidecar(&self) -> PathBuf {
        self.dir.path().join("growing.annotations.toml")
    }

    /// A note from `start`, labelled `label`, written in the form.
    fn note(&mut self, label: &str, start: i64) {
        self.state.selection = Some(start..start + 40_000);
        self.press("New…");
        self.retype("Label", label);
        self.press("Add");
        self.landed();
        self.catalog_holds(&label.to_lowercase());
        self.press("Done");
        self.whole(vec![]);
    }

    /// Frames until the list has `ids`, in this order.
    fn lists(&mut self, ids: &[&str]) {
        self.until(&format!("{ids:?} listed"), |s| {
            let marks = s.navigating.navigation.marks();
            marks.is_some_and(|m| m.markers.iter().map(|m| &*m.id).eq(ids.iter().copied()))
        });
    }

    /// Frames until the list has `ids`, in this order, and the lane, the whole in view, has them too.
    fn has(&mut self, ids: &[&str]) {
        self.lists(ids);
        let mut drawn = ids.to_vec();
        drawn.sort();
        self.until(&format!("{ids:?} drawn"), |s| {
            let mut lane = lane_ids(s);
            lane.sort();
            lane == drawn
        });
    }

    fn document(&self) -> &Document {
        self.scene.annotating.editing.document().unwrap()
    }

    /// The notes written by hand, each its id and its label.
    fn labelled(&self) -> Vec<(String, String)> {
        let notes = escapement_tickwave_format::edit::fields(self.document().text()).unwrap();
        let of = |n: escapement_tickwave_format::edit::Fields| Some((n.id?, n.label?));
        notes.into_iter().filter_map(of).collect()
    }

    fn chosen(&self) -> Option<String> {
        self.navigating.navigation.selected_id()
    }

    /// Frames for long enough that the finished recording would be shown, were it to be.
    fn waits(&mut self) {
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(400) {
            self.whole(vec![]);
            assert!(self.follows().is_some(), "it waits");
        }
    }

    /// Whether the button `label` is off, and what it says of it.
    fn off(&mut self, label: &str) -> bool {
        self.labels()[label].1
    }
}

fn owned((id, label): (&str, &str)) -> (String, String) {
    (id.into(), label.into())
}

/// The writer's notes and the reader's are in the list and the lane as they come, whichever came
/// first, and the reader's stand before the writer's, as they will in the finished recording.
#[test]
fn the_writers_notes_and_the_readers_show_as_they_come() {
    let mut w = Written::new();
    w.annotations();
    w.mark("sync", 7_000);
    w.has(&[MARK]);
    w.note("Mine", 1_000_000);
    w.has(&["mine", MARK]);
    w.mark("late", 9_000);
    w.has(&["mine", MARK, "recorder/late"]);
    w.finish(None);
    w.finished();
    w.has(&["mine", MARK, "recorder/late"]);
}

/// The form is for the reader's notes while the recording is written: one of its writer's shows in
/// its place, once what the form has is kept or dropped, and says why it has none until the
/// recording is finished.
#[test]
fn the_form_takes_a_writers_note_once_it_is_finished() {
    let mut w = Written::new();
    w.annotations();
    w.mark("sync", 7_000);
    w.has(&[MARK]);
    w.note("Mine", 1_000_000);
    w.note("Other", 1_200_000);
    w.press_row(MARK);
    assert!(w.off("Edit"));
    let row = w.show_row(MARK).rect.center();
    let menu = w.right_click(row);
    assert!(menu["Edit…"].1);
    w.whole(vec![pressed(egui::Key::Escape)]);

    w.edit("mine");
    assert_eq!(w.title(), "mine");
    w.edit("other");
    assert_eq!(w.title(), "other");
    w.retype("Label", "Another");
    w.press_row(MARK);
    w.answer("Keep editing");
    assert_eq!(w.title(), "other");
    assert_eq!(w.chosen().as_deref(), Some("other"));
    w.press_row(MARK);
    w.answer("Apply");
    w.landed();
    assert!(!w.annotating.editor_open);
    assert_eq!(w.chosen().as_deref(), Some(MARK));
    assert!(w.document().text().contains("label = \"Another\""));
    w.press_row("other");
    w.whole(vec![pressed_with(egui::Key::ArrowUp, egui::Modifiers::ALT)]);
    w.landed();
    w.lists(&["other", "mine", MARK]);

    w.press_row(MARK);
    w.finish(None);
    w.finished();
    assert_eq!(w.chosen().as_deref(), Some(MARK));
    assert!(!w.off("Edit"));
    w.press("Edit");
    w.landed();
    assert!(w.annotating.editor_open);
}

/// What the form has goes with it to the finished recording, and so do the note chosen and the place
/// in the list; what it does then is done there.
#[test]
fn the_form_goes_to_the_finished_recording_as_it_is() {
    let mut w = Written::new();
    w.annotations();
    for k in 0..40 {
        w.mark(&format!("m{k:02}"), 7_000 + k * 1_000);
    }
    w.note("Mine", 1_000);
    w.until("the marks", |s| s.capture.annotations() == 41);
    w.edit("mine");
    w.retype("Label", "Half");
    let list = w.show_row("mine").rect.center();
    w.turn(list, -300.0);
    let place = |w: &Written| {
        let tick = (w.timebase, w.cursor_step);
        w.navigating.navigation.row("mine", tick).unwrap().1
    };
    let was = place(&w);
    assert!(was > 100.0, "{was}");
    w.finish(None);
    w.finished();
    assert_eq!(place(&w), was);
    assert_eq!(w.chosen().as_deref(), Some("mine"));
    assert_eq!(w.title(), "mine");
    assert_eq!(field(&w.seen().0, "Label").value, "Half");
    w.press("Apply");
    w.landed();
    assert_eq!(w.labelled(), [("mine", "Half")].map(owned));
}

/// Where the finished recording has a note of its name, the reader's is still the one chosen, under
/// the id it has now, and the form's Apply changes that one.
#[test]
fn a_note_under_another_id_stays_chosen_and_in_the_form() {
    let mut w = Written::new();
    let its = "[[annotation]]\nid = \"mine\"\nstart = 5000\nlabel = \"Its\"\n";
    w.annotations();
    w.note("Mine", 1_000_000);
    w.press_row("mine");
    w.finish(Some(its));
    w.finished();
    assert_eq!(w.chosen().as_deref(), Some("mine-2"));

    let mut w = Written::new();
    w.annotations();
    w.note("Mine", 1_000_000);
    w.edit("mine");
    w.retype("Label", "Half");
    w.finish(Some(its));
    w.finished();
    assert_eq!(w.chosen().as_deref(), Some("mine-2"));
    assert_eq!(w.title(), "mine-2");
    assert_eq!(field(&w.seen().0, "Label").value, "Half");
    w.press("Apply");
    w.landed();
    assert_eq!(
        w.labelled(),
        [("mine", "Its"), ("mine-2", "Half")].map(owned)
    );
}

/// So does a new note's form, with an id that is still free where the reader typed none, and it
/// asks no more than it did.
#[test]
fn a_new_note_goes_to_the_finished_recording_in_the_form() {
    for typed in [true, false] {
        let mut w = Written::new();
        w.annotations();
        w.state.selection = Some(1_000_000..1_040_000);
        w.press("New…");
        if typed {
            w.retype("Label", "Mine");
        }
        w.finish(Some("[[annotation]]\nid = \"mine\"\nstart = 5000\n"));
        w.finished();
        assert!(w.annotating.editor_open);
        assert_eq!(w.document().occupied().is_some(), typed, "its changes");
        if !typed {
            w.press("Done");
            w.whole(vec![]);
            assert!(!w.annotating.editor_open && !w.document().asking());
            continue;
        }
        w.press("Add");
        w.landed();
        assert_eq!(w.document().problem(), None);
        let text = w.document().text().to_owned();
        assert!(text.contains("id = \"mine-2\"\n"), "{text}");
    }
}

/// A question about the notes is answered over the recording it was asked of: the finished one waits.
#[test]
fn the_finished_recording_waits_for_a_questions_answer() {
    let mut w = Written::new();
    w.annotations();
    w.note("Mine", 1_000_000);
    w.edit("mine");
    w.retype("Label", "Half");
    w.press("Done");
    assert!(w.document().asking());
    w.finish(None);
    w.waits();
    w.answer("Apply");
    w.finished();
    assert!(w.document().text().contains("label = \"Half\""));
}

/// Discard changes… takes back the reader's notes and decoders, and leaves the writer's: while the
/// recording is written, and once it's finished.
#[test]
fn discard_takes_back_what_the_reader_put_on_it() {
    let running = |s: &Scene| s.decoding.running().analyses.len();
    for finished in [false, true] {
        let mut w = Written::new();
        w.annotations();
        w.mark("sync", 7_000);
        w.note("Mine", 1_000_000);
        let ctx = w.ctx.clone();
        w.decode_with(&ctx, Recipe::parse(UART).unwrap());
        w.has(&["mine", MARK]);
        w.landed();
        assert!(w.document().text().contains("id = \"uart\""));
        if finished {
            w.finish(None);
            w.finished();
        }
        w.press("Discard changes…");
        w.press("Discard changes");
        w.has(&[MARK]);
        w.until("the decoders gone", |s| running(s) == 0);
        w.landed();
        assert!(!w.unsaved(), "{finished}");
        if !finished {
            w.finish(None);
            w.finished();
            w.has(&[MARK]);
            assert!(!w.unsaved() && running(&w) == 0);
        }
    }
}

/// Save puts what the reader wrote where any other's goes, unasked: into the recording, or the
/// sidecar beside it where it has one, which shows in place of what the recording has.
#[test]
fn save_puts_them_in_the_finished_recording_or_its_sidecar() {
    let its = "# Its own.\n[[annotation]]\nid = \"its\"\nstart = 5000\n";
    for (tables, ids) in [(None, ["mine", MARK]), (Some(its), ["its", "mine"])] {
        let mut w = Written::new();
        w.annotations();
        w.mark("sync", 7_000);
        w.note("Mine", 1_000_000);
        assert_eq!(w.to_save(), Err(UNFINISHED));
        w.finish(tables);
        w.finished();
        w.lists(&ids);
        w.press("Save");
        w.until("the save", |s| !s.unsaved());
        assert_eq!(w.sidecar().exists(), tables.is_some());
        if tables.is_some() {
            let text = fs::read_to_string(w.sidecar()).unwrap();
            assert!(
                text.contains("# Its own.") && text.contains("id = \"mine\""),
                "{text}"
            );
        }
        w.recorder = None;
        w.scene = Scene::open(w.dir.path().join("growing.tickwave"), None, w.size);
        w.annotations();
        w.lists(&ids);
    }
}
