//! Undo and Redo of what Save would write of a recording.

use super::expected;
use super::persistence::{folded_whole, tabled};
use super::sharing::{by_menu, copy, drag, open, rows_are, table, tables};
use super::writing::{SIDECAR, events_copy, on_item};
use super::*;
use crate::capture::off::Saves;
use crate::left::Left;
use crate::undo::{CHANGES_DISCARDED, Changed, Cut, RowsStand};
use escapement_tickwave_words::Marked;

const NOTHING: Result<Saves, Marked> = Err(annotation_edit::NOTHING_TO_SAVE);
/// The overlaid fixture's rows.
const ROWS: [&str; 6] = ["V5", "V3", "V1", "I", "EN", "P"];

impl Scene {
    /// Undo by its key, or with `forth` Redo, until it's done.
    #[track_caller]
    pub(super) fn turns(&mut self, forth: bool) {
        assert!(self.undoes(forth).is_some(), "there is one to turn");
        self.asks_to_turn(forth);
        self.quiet();
        assert!(!self.undoing.under_way());
    }

    fn asks_to_turn(&mut self, forth: bool) {
        let shift = if forth {
            egui::Modifiers::SHIFT
        } else {
            egui::Modifiers::NONE
        };
        let with = egui::Modifiers::COMMAND | shift;
        self.whole(vec![pressed_with(egui::Key::Z, with)]);
    }

    /// What Undo would take back, and Redo make again.
    pub(super) fn ways(&self) -> [Option<&'static str>; 2] {
        [false, true].map(|forth| self.undoes(forth).map(Marked::english))
    }

    fn removes(&mut self, id: &str) {
        self.annotations();
        self.press_row(id);
        self.quiet();
        self.press("Remove the note");
        self.press("Remove it");
        self.quiet();
    }

    fn saves(&mut self) {
        assert_eq!(self.to_save(), Ok(Saves::Notes));
        let Self { capture, ctx, .. } = &mut *self;
        capture.save_notes(ctx, None, None);
        self.until("the save", |s| s.to_save() == NOTHING);
    }

    /// `later` seconds from now, in a frame of its own.
    fn waits(&mut self, later: f64) {
        let input = egui::RawInput {
            time: Some(self.ctx.input(|i| i.time) + later),
            ..Default::default()
        };
        (self.ctx.run_ui(input, |_| {})).drop_without_applying_deltas();
    }
}

/// Each change to a note is a step, by its name, and the text is what it was to the letter. A new one
/// leaves nothing to make again.
#[test]
fn a_notes_changes_go_back_and_forth() {
    let Some((_dir, mut s)) = on_item() else {
        return;
    };
    assert_eq!(s.ways(), [None, None]);
    let mut texts = vec![SIDECAR.to_owned()];
    s.note();
    s.types("Mine");
    assert_eq!(s.ways(), [None, None], "half written");
    s.press("Add the note");
    s.put_away();
    texts.push(s.file());
    s.annotations();
    s.edit("mine");
    s.write_in_field(HERE, "Ours");
    s.press("Change the note");
    s.put_away();
    texts.push(s.file());
    s.removes("first");
    texts.push(s.file());
    assert!(s.says("Taken out: The first"));
    let steps = ["note added", "note changed", "note taken out"];
    for (k, step) in steps.iter().enumerate().rev() {
        assert_eq!(s.undoes(false).map(Marked::english), Some(*step));
        s.turns(false);
        assert_eq!(
            (s.file(), s.undoes(true).map(Marked::english)),
            (texts[k].clone(), Some(*step))
        );
    }
    assert!(s.undoes(false).is_none() && !s.unsaved());
    for text in &texts[1..] {
        s.turns(true);
        assert_eq!(s.file(), *text);
    }
    assert_eq!(s.ways(), [Some("note taken out"), None]);
    s.turns(false);
    s.removes("mine");
    assert_eq!(s.ways(), [Some("note taken out"), None]);
}

/// Taken out by mistake, a note is back by the Undo beside what is said of it, and in sight. That is
/// there for eight seconds.
#[test]
fn what_took_a_note_out_says_so_with_undo_beside_it() {
    let Some((_dir, mut s)) = on_item() else {
        return;
    };
    s.removes("first");
    s.waits(7.5);
    assert!(s.says("Taken out: The first"));
    s.capture.shelf.open(None);
    s.set_window(1_000_000..1_200_000);
    s.quiet();
    s.press("Undo");
    s.until("the note in sight", |s| {
        s.window()
            .is_some_and(|w| w.start <= 10_000 && w.end >= 10_000)
    });
    assert_eq!(s.file(), SIDECAR);
    assert!(!s.says("Taken out: The first"));

    s.removes("first");
    s.waits(8.5);
    assert!(!s.says("Taken out: The first") && s.undoes(false).is_some());
}

/// A field has the keys for what is typed there.
#[test]
fn a_field_keeps_its_own_undo() {
    let Some((_dir, mut s)) = on_item() else {
        return;
    };
    s.removes("first");
    let without = s.file();
    s.capture.shelf.open(None);
    s.quiet();
    s.set_window(0..400_000);
    s.place_cursors([100_000, 200_000]);
    s.annotations();
    s.press("New…");
    s.begun();
    s.types("Half written");
    s.asks_to_turn(false);
    s.quiet();
    assert_eq!(
        (s.file(), s.undoes(false).map(Marked::english)),
        (without, Some("note taken out"))
    );
}

/// Taken out of the file that an agent writes, a note is back in it, past a Save too, which the next
/// one writes.
#[test]
fn an_agents_note_is_back_in_its_file() {
    let (dir, recording) = events_copy();
    let agents = dir.path().join("identify-swd.events.jsonl");
    let was = fs::read_to_string(&agents).unwrap();
    let was = was.replace("\"source\":\"events\"", "\"source\":\"agent\"");
    fs::write(&agents, &was).unwrap();
    let mut s = Scene::open(recording, None, egui::vec2(1400.0, 900.0));
    s.removes("agent/ready");
    assert!(s.says("Taken out: Target ready"));
    s.turns(false);
    s.catalog_holds("agent/ready");
    assert!(!s.unsaved());
    s.turns(true);
    s.saves();
    assert!(!fs::read_to_string(&agents).unwrap().contains("ready"));
    s.turns(false);
    s.catalog_holds("agent/ready");
    s.saves();
    assert_eq!(fs::read_to_string(&agents).unwrap(), was);
}

/// A decoder that comes, is another or goes is a step, and the decode takes what it was.
#[test]
fn a_decoders_changes_go_back_and_forth() {
    let (_dir, recording) = identify_copy(false);
    let mut s = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    s.quiet();
    s.add_swd();
    s.quiet();
    let added = s.decoding.running();
    assert_eq!(added.analyses.len(), 1);
    assert_eq!(s.ways(), [Some("decoder added"), None]);
    let with = s.file();
    s.take("SWD", "Take it off");
    s.quiet();
    assert_eq!(
        s.undoes(false).map(Marked::english),
        Some("decoder taken off")
    );
    s.press("Undo");
    s.until("it back", |s| s.decoding.running() == added);
    s.quiet();
    assert_eq!(s.file(), with);
    assert_eq!(s.ways(), [Some("decoder added"), Some("decoder taken off")]);
    s.turns(false);
    assert_eq!(s.decoding.running(), Recipe::default());
    assert_eq!(s.to_save(), NOTHING);
    s.turns(true);
    assert_eq!(s.decoding.running(), added);
    assert_eq!(s.file(), with);
}

/// The errors that the reader expects are a step, and the foot counts them as it did.
#[test]
fn the_errors_expected_go_back_and_forth() {
    let (_dir, recording, _) = expected::beside("");
    let mut s = expected::again(&recording, "2 errors");
    s.press("Expect these: No answer from 0x2C");
    let expected = "1 error, 1 more that you expect";
    expected::says(&mut s, expected);
    s.quiet();
    assert_eq!(s.ways(), [Some("expected errors changed"), None]);
    let named = s.decoding.expected().to_vec();
    let with = s.file();
    s.turns(false);
    expected::says(&mut s, "2 errors");
    assert_eq!((s.decoding.expected(), s.ways()[0]), (&[][..], None));
    s.turns(true);
    expected::says(&mut s, expected);
    assert_eq!((s.decoding.expected(), s.file()), (&*named, with));
}

/// A step takes back only what it changed: the rows joined, a note added since, a row hidden after it.
#[test]
fn each_step_takes_back_its_own_part() {
    let (_dir, recording) = copy("");
    let mut s = open(&recording);
    drag(&mut s, "I", "V1", 0.0);
    let joined = ["V5", "V3", "V1 / I", "EN", "P"];
    rows_are(&mut s, &joined);
    s.landed();
    s.place_cursors([3_000, 9_000]);
    s.annotations();
    s.add_note("Mine");
    s.shelf.open(None);
    s.shuts();
    by_menu(&mut s, "EN", "Hide it");
    rows_are(&mut s, &["V5", "V3", "V1 / I", "P"]);
    assert!(s.says("Hidden: EN"));

    s.turns(false);
    rows_are(&mut s, &joined);
    assert!(s.file().contains("\"mine\""));
    s.turns(false);
    assert!(!s.file().contains("\"mine\""));
    assert_eq!(tables(&s), [table("own", &["V1", "I"])]);
    s.turns(false);
    rows_are(&mut s, &ROWS);
    assert_eq!(s.ways(), [None, Some("rows joined")]);
    for _ in 0..3 {
        s.turns(true);
    }
    rows_are(&mut s, &["V5", "V3", "V1 / I", "P"]);
    assert!(s.file().contains("\"mine\""));
}

/// The rows' order, those kept and those hidden, a decoder's too.
#[test]
fn the_rows_go_back_and_forth() {
    let (_dir, recording) = copy("");
    let mut s = open(&recording);
    drag(&mut s, "P", "V5", 50.0);
    rows_are(&mut s, &["P", "V5", "V3", "V1", "I", "EN"]);
    assert_eq!(s.undoes(false).map(Marked::english), Some("row moved"));
    by_menu(&mut s, "V1", "Keep it at the top");
    let kept = ["V1", "P", "V5", "V3", "I", "EN"];
    rows_are(&mut s, &kept);
    assert_eq!(
        s.undoes(false).map(Marked::english),
        Some("row kept at the top")
    );
    s.turns(false);
    rows_are(&mut s, &["P", "V5", "V3", "V1", "I", "EN"]);
    s.turns(false);
    rows_are(&mut s, &ROWS);
    s.turns(true);
    s.turns(true);
    rows_are(&mut s, &kept);

    let (_dir, mut s) = super::right_click::decoded();
    s.take("SWD", "Hide it");
    assert!(s.says("Hidden: SWD"));
    s.turns(false);
    assert!(s.decoding.hidden().is_empty());
    s.turns(true);
    assert_eq!(s.decoding.hidden(), ["wire"]);
}

/// Two turns of the wheel over a view are one step. The view shows it, and stays as another part is undone.
#[test]
fn a_views_changes_go_back_and_forth() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = tabled(dir.path());
    s.catalogued();
    s.folding.show_table(Some("en".into()));
    let was = folded_whole(&mut s).window;
    s.quiet();
    for _ in 0..2 {
        s.turn(egui::pos2(700.0, 400.0), 60.0);
    }
    let zoomed = folded_whole(&mut s).window;
    assert_ne!(zoomed, was);
    assert_eq!(s.ways(), [Some("persistence view changed"), None]);
    s.turns(false);
    assert_eq!(folded_whole(&mut s).window, was);
    assert_eq!((s.ways()[0], s.to_save()), (None, NOTHING));
    s.turns(true);
    assert_eq!(folded_whole(&mut s).window, zoomed);
    assert_eq!(s.folding.shown(), Some("en"));
}

/// Discard is one step, whatever it took: the note, the decoder and the view are all back.
#[test]
fn a_discard_is_one_step() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = tabled(dir.path());
    s.catalogued();
    s.folding.show_table(Some("en".into()));
    s.plot_key(egui::Key::ArrowUp);
    let zoomed = folded_whole(&mut s).window;
    s.folding.show_table(None);
    s.place_cursors([3_000, 9_000]);
    s.annotations();
    s.add_note("Mine");
    s.shelf.open(None);
    s.shuts();
    let with = s.file();
    s.discard();
    s.quiet();
    assert_eq!(s.to_save(), NOTHING);
    assert_eq!(
        s.undoes(false).map(Marked::english),
        Some("changes discarded")
    );
    s.turns(false);
    assert_eq!(s.file(), with);
    s.folding.show_table(Some("en".into()));
    assert_eq!(folded_whole(&mut s).window, zoomed);
    s.turns(true);
    assert_eq!(s.to_save(), NOTHING);
}

/// Undo goes back past a Save, which leaves the steps as they are, though it wrote more into the text: in
/// a sidecar beside the recording, and in the recording itself.
#[test]
fn undo_goes_back_past_a_save() {
    for beside in ["# By hand.\n", ""] {
        let (_dir, recording) = copy(beside);
        let mut s = open(&recording);
        s.place_cursors([3_000, 9_000]);
        s.annotations();
        s.add_note("Mine");
        s.shelf.open(None);
        s.shuts();
        by_menu(&mut s, "EN", "Hide it");
        s.saves();
        let hidden = ["V5", "V3", "V1", "I", "P"];
        let saved = |rows: &[&str], note: bool| {
            let mut again = open(&recording);
            rows_are(&mut again, rows);
            again.annotations();
            assert_eq!(again.file().contains("\"mine\""), note);
        };
        saved(&hidden, true);
        s.turns(false);
        assert_eq!(s.to_save(), Ok(Saves::Notes));
        s.turns(false);
        assert!(!s.file().contains("\"mine\""));
        rows_are(&mut s, &ROWS);
        s.saves();
        saved(&ROWS, false);
        s.turns(true);
        s.turns(true);
        rows_are(&mut s, &hidden);
        assert!(s.file().contains("\"mine\""));
    }
}

/// Asked for while a change is on its way, Undo waits for it, one after the other, and closing asks
/// meanwhile.
#[test]
fn an_undo_under_way_is_not_saved_yet() {
    let Some((_dir, mut s)) = on_item() else {
        return;
    };
    s.removes("first");
    s.set_window(0..400_000);
    s.saves();
    let saved = s.file();
    s.go_to_byte();
    s.note();
    s.types("Mine");
    s.press("Add the note");
    s.put_away();
    s.turns(false);
    assert!(!s.unsaved() && !s.editing_lost(true));
    let held = testing::hold(&s.viewer);
    s.asks_to_turn(true);
    s.asks_to_turn(false);
    s.asks_to_turn(false);
    for _ in 0..3 {
        s.whole(vec![]);
        assert!(s.unsaved() && s.editing_lost(true));
    }
    drop(held);
    s.quiet();
    assert_ne!(s.file(), saved);
    assert_eq!(s.ways(), [None, Some("note taken out")]);
    s.turns(true);
    assert_eq!(s.file(), saved);
}

/// The name's sheet has both, each saying what it would do.
#[test]
fn the_names_sheet_has_undo_and_redo() {
    let Some((_dir, mut s)) = on_item() else {
        return;
    };
    s.removes("first");
    let without = s.file();
    s.capture.shelf.open(None);
    s.quiet();
    s.press("uart");
    let sheet = s.labels();
    assert!(sheet["Redo"].1, "nothing to make again");
    s.press("Undo: note taken out");
    s.quiet();
    assert_eq!(s.file(), SIDECAR);
    s.press("uart");
    assert!(s.labels()["Undo"].1);
    s.press("Redo: note taken out");
    s.quiet();
    assert_eq!(s.file(), without);
}

/// What a recording opens with as it was left is no step, though its decoders go into the notes' text.
#[test]
fn a_recording_opened_as_it_was_left_has_nothing_to_undo() {
    let (_dir, recording) = identify_copy(false);
    let size = egui::vec2(1600.0, 900.0);
    let mut s = Scene::open(recording.clone(), None, size);
    s.quiet();
    s.add_swd();
    s.quiet();
    let left: Left = s.leaving().unwrap().now;
    let decoders = s.decoding.running();
    let mut again = Scene::open(recording, None, size);
    let ctx = again.ctx.clone();
    again.open_as(&ctx, left);
    again.quiet();
    assert_eq!(again.decoding.running(), decoders);
    assert!(again.file().contains("[[decode]]"));
    assert_eq!(again.ways(), [None, None]);
}

/// A step that the text won't take says why, and is still to undo.
#[test]
fn an_undo_that_cant_be_says_why() {
    let Some((_dir, mut s)) = on_item() else {
        return;
    };
    s.annotations();
    let stood = s.rows_stand();
    let hides = RowsStand {
        hidden: vec![0],
        ..stood.clone()
    };
    let changed = Changed {
        file: Cut::of("one text", "one word"),
        rows: Some([hides, stood.clone()].map(std::sync::Arc::new)),
        ..Changed::default()
    };
    let said = CHANGES_DISCARDED.said();
    s.undoing.steps.note(1, said, changed, "one word");
    s.turns(false);
    assert!(s.says("That can't be undone: the sidecar has changed since"));
    assert_eq!(s.ways(), [Some("changes discarded"), None]);
    assert_eq!((s.file(), s.rows_stand()), (SIDECAR.to_owned(), stood));
}
