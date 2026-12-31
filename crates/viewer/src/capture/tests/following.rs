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
            over: Over::default(),
            tall: None,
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
            let format = "format = \"tickwave-annotations/1.4\"";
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
        self.place_cursors([start, start + 40_000]);
        self.add_note(label);
        self.catalog_holds(&label.to_lowercase());
        self.whole(vec![]);
    }

    /// Changes the note in the form as it stands there.
    fn changes(&mut self) {
        self.press("Change the note");
        self.put_away();
    }

    /// Frames until the list has `ids`, in this order.
    fn lists(&mut self, ids: &[&str]) {
        self.until(&format!("{ids:?} listed"), |s| {
            let navigation = &s.navigating.navigation;
            let listed = (0..navigation.notes().len()).map_while(|k| navigation.id_at(k));
            listed.eq(ids.iter().copied())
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

/// The writer's notes and the reader's are in the list and the lane as they come, by time whichever
/// came first.
#[test]
fn the_writers_notes_and_the_readers_show_as_they_come() {
    let mut w = Written::new();
    w.annotations();
    w.mark("sync", 7_000);
    w.has(&[MARK]);
    w.note("Mine", 1_000_000);
    w.has(&[MARK, "mine"]);
    w.mark("late", 9_000);
    w.has(&[MARK, "recorder/late", "mine"]);
    w.finish(None);
    w.finished();
    w.has(&[MARK, "recorder/late", "mine"]);
}

/// The form is for the reader's notes while the recording is written: the card of one of its
/// writer's says why none can be written about it until the recording is finished.
#[test]
fn the_form_takes_a_writers_note_once_it_is_finished() {
    let mut w = Written::new();
    w.annotations();
    w.mark("sync", 7_000);
    w.has(&[MARK]);
    w.note("Mine", 1_000_000);
    w.note("Other", 1_200_000);
    w.press_row(MARK);
    assert!(w.off("Note"));
    let row = w.show_row(MARK).rect.center();
    let menu = w.right_click(row);
    assert!(menu["Note this…"].1);
    w.whole(vec![pressed(egui::Key::Escape)]);

    w.edit("other");
    w.write_in_field(HERE, "Another");
    w.press_row(MARK);
    w.press("Keep writing");
    assert_eq!(w.written(HERE).value, "Another");
    assert_eq!(w.chosen().as_deref(), Some("other"));
    w.changes();
    assert!(w.document().text().contains("label = \"Another\""));
    w.press_row(MARK);
    assert_eq!(w.chosen().as_deref(), Some(MARK));
    w.press_row("other");
    w.whole(vec![pressed_with(egui::Key::ArrowUp, egui::Modifiers::ALT)]);
    w.landed();
    let ids: Vec<String> = w.labelled().into_iter().map(|(id, _)| id).collect();
    assert_eq!(ids, ["other", "mine"], "in their file");

    w.press_row(MARK);
    w.finish(None);
    w.finished();
    assert_eq!(w.chosen().as_deref(), Some(MARK));
    assert!(!w.off("Note"));
    w.press("Note");
    w.begun();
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
    w.write_in_field(HERE, "Half");
    let list = w.show_row("mine").rect.center();
    w.turn(list, -300.0);
    let was = w.top_row();
    assert_ne!(was[1], "Mine");
    w.finish(None);
    w.finished();
    assert_eq!(w.top_row(), was);
    assert_eq!(w.chosen().as_deref(), Some("mine"));
    assert_eq!(w.written(HERE).value, "Half");
    w.changes();
    assert_eq!(w.labelled(), [("mine", "Half")].map(owned));
}

/// Where the finished recording has a note of its name, the reader's is still the one chosen, under
/// the id it has now, and the form changes that one.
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
    w.write_in_field(HERE, "Half");
    w.finish(Some(its));
    w.finished();
    assert_eq!(w.chosen().as_deref(), Some("mine-2"));
    assert_eq!(w.written(HERE).value, "Half");
    w.changes();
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
        w.place_cursors([1_000_000, 1_040_000]);
        w.press("New…");
        w.begun();
        if typed {
            w.write_in_field(HERE, "Mine");
        }
        w.finish(Some("[[annotation]]\nid = \"mine\"\nstart = 5000\n"));
        w.finished();
        assert!(w.annotating.writing.is_some());
        assert_eq!(w.unfinished(), typed);
        if !typed {
            w.whole(vec![pressed(egui::Key::Escape)]);
            w.whole(vec![]);
            assert!(w.annotating.writing.is_none() && w.annotating.asking.is_none());
            continue;
        }
        w.press("Add the note");
        w.put_away();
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
    w.write_in_field(HERE, "Half");
    w.whole(vec![pressed(egui::Key::Escape)]);
    w.whole(vec![]);
    assert!(w.annotating.asking.is_some());
    w.finish(None);
    w.waits();
    w.press("Keep writing");
    w.finished();
    assert_eq!(w.written(HERE).value, "Half");
    w.changes();
    assert!(w.document().text().contains("label = \"Half\""));
}

/// Discarding takes back the reader's notes and decoders, and leaves the writer's: while the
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
        w.has(&[MARK, "mine"]);
        w.landed();
        assert!(w.document().text().contains("id = \"uart\""));
        if finished {
            w.finish(None);
            w.finished();
        }
        w.discard();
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

/// Each change is a step while it's written, as on any recording. Finished, its notes are in another
/// text, so of the steps the rows' are left.
#[test]
fn steps_go_back_and_forth_while_it_is_written() {
    let mut w = Written::new();
    w.annotations();
    w.mark("sync", 7_000);
    w.note("Mine", 1_000_000);
    assert_eq!(w.ways(), [Some("note added"), None]);
    let ctx = w.ctx.clone();
    // What is pressed to add one.
    w.whole(vec![pressed_with(egui::Key::F30, egui::Modifiers::NONE)]);
    w.decode_with(&ctx, Recipe::parse(UART).unwrap());
    w.quiet();
    assert_eq!(w.ways(), [Some("decoder added"), None]);
    let rows = w.rows();
    w.shelf.open(None);
    w.shuts();
    super::sharing::by_menu(&mut w, "V", "Hide it");
    let hidden = w.rows();
    assert_ne!(hidden, rows);
    w.recorder.as_mut().unwrap().write(2_000);
    w.mark("more", 9_000);
    w.has(&[MARK, "recorder/more", "mine"]);
    assert_eq!(w.ways(), [Some("row hidden"), None], "not what came");

    w.turns(false);
    assert_eq!(w.rows(), rows);
    w.turns(false);
    assert!(w.decoding.running().analyses.is_empty());
    w.turns(false);
    w.has(&[MARK, "recorder/more"]);
    assert_eq!(w.ways(), [None, Some("note added")]);
    for _ in 0..3 {
        w.turns(true);
    }
    w.has(&[MARK, "recorder/more", "mine"]);
    assert_eq!(w.decoding.running().analyses.len(), 1);
    assert_eq!(w.rows(), hidden);

    w.finish(None);
    w.finished();
    w.quiet();
    assert_eq!(w.ways(), [Some("row hidden"), None]);
    w.turns(false);
    assert_eq!((w.rows(), w.ways()[0]), (rows, None));
    w.has(&[MARK, "recorder/more", "mine"]);
    assert_eq!(w.decoding.running().analyses.len(), 1);
}

/// The decoder the reader hid is hidden in the finished recording, one with decoders of its own too,
/// and so is what that hides.
#[test]
fn a_decoder_hidden_stays_so_once_it_is_finished() {
    let its = UART.replace("id = \"uart\"", "id = \"its\"");
    let hides = format!("[view]\nhidden_decoders = [\"its\"]\n\n{its}");
    let cases = [
        (true, None, vec!["uart"]),
        (true, Some(&its), vec!["uart"]),
        (true, Some(&hides), vec!["its", "uart"]),
        (false, Some(&hides), vec!["its"]),
    ];
    for (mine, tables, hidden) in cases {
        let mut w = Written::new();
        if mine {
            let ctx = w.ctx.clone();
            w.decode_with(&ctx, Recipe::parse(UART).unwrap());
            w.decoding.hide(vec!["uart".into()]);
        }
        w.finish(tables.map(String::as_str));
        w.finished();
        let decoders = usize::from(mine) + usize::from(tables.is_some());
        assert_eq!(w.decoding.running().analyses.len(), decoders);
        assert_eq!(w.decoding.hidden(), hidden, "{tables:?}");
    }
}

/// Save puts what the reader wrote where any other's goes, unasked: into the recording, or the
/// sidecar beside it where it has one, which shows in place of what the recording has.
#[test]
fn save_puts_them_in_the_finished_recording_or_its_sidecar() {
    let its = "# Its own.\n[[annotation]]\nid = \"its\"\nstart = 5000\n";
    for (tables, ids) in [(None, [MARK, "mine"]), (Some(its), ["its", "mine"])] {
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

/// A view set up over a recording still being written takes in what is written after it, and goes on
/// over the finished one as the reader left it.
#[test]
fn a_view_grows_with_the_recording_and_stays_once_it_is_finished() {
    let mut w = Written::new();
    assert!(!w.shares_rows(), "there is no file for that yet");
    w.press("persistence");
    let counted = |s: &Scene| {
        let folded = s.folding.folded.as_ref()?;
        Some((folded.complete, folded.anchors[0].folded))
    };
    w.until("a view", |s| {
        counted(s).is_some_and(|(all, n)| all && n > 0)
    });
    let (id, first) = (
        w.folding.shown().unwrap().to_owned(),
        counted(&w).unwrap().1,
    );
    w.plot_key(egui::Key::ArrowUp);
    let zoomed = super::persistence::folded_whole(&mut w).window;
    assert_eq!(
        w.to_save(),
        Err(UNFINISHED),
        "changed, with no file to take it"
    );
    w.recorder.as_mut().unwrap().write(2_000);
    w.until("more of it", |s| {
        counted(s).is_some_and(|(all, n)| all && n > first)
    });
    let more = counted(&w).unwrap().1;
    w.finish(None);
    w.finished();
    w.until("the finished one", |s| {
        counted(s).is_some_and(|(all, n)| all && n >= more)
    });
    assert_eq!(w.folding.shown(), Some(&*id));
    assert_eq!(super::persistence::folded_whole(&mut w).window, zoomed);
    w.press("Take this view away");
    w.press("Undo");
    w.until("it back", |s| s.folding.shown() == Some(&*id));
    w.until("the sidecar", |s| s.to_save() == Ok(Saves::Notes));
    w.press("Save");
    w.until("the save", |s| {
        s.to_save() == Err(annotation_edit::NOTHING_TO_SAVE)
    });
    w.recorder = None;
    w.scene = Scene::open(w.dir.path().join("growing.tickwave"), None, w.size);
    w.folding.show_table(Some(id));
    assert_eq!(super::persistence::folded_whole(&mut w).window, zoomed);
}
