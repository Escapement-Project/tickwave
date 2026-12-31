//! Analog channels in one row, as the reader puts them there and takes them out: V5, V3 and V1 are in
//! volts, I in amps, P in watts, and EN is digital.

use super::*;
use crate::annotation_edit::Sharing;
use crate::capture::off::Saves;
use crate::left::{From, Memory};
use escapement_tickwave_egui::Progress;

const NOTHING: Result<Saves, &str> = Err(annotation_edit::NOTHING_TO_SAVE);
const ALL: [&str; 6] = ["V5", "V3", "V1", "I", "EN", "P"];
const RAILS: &str = "[[overlay]]\nscale = \"shared\"\n\
                     traces = [{ channel = \"V5\" }, { channel = \"V3\" }, { channel = \"V1\" }]\n";

/// A copy of the overlaid fixture without its sidecar, or with one of `tables`.
fn copy(tables: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let recording = dir.path().join("overlaid.tickwave");
    fs::copy(fixture("overlaid.tickwave"), &recording).unwrap();
    if !tables.is_empty() {
        let all = fs::read_to_string(fixture("overlaid.annotations.toml")).unwrap();
        let id = all.lines().find(|l| l.starts_with("recording_id")).unwrap();
        let hand = format!("format = \"tickwave-annotations/1.2\"\n{id}\n\n{tables}");
        fs::write(sidecar::beside(&recording), hand).unwrap();
    }
    (dir, recording)
}

fn open(recording: &Path) -> Scene {
    let mut scene = Scene::open(recording.to_owned(), None, egui::vec2(1400.0, 900.0));
    scene.catalogued();
    scene.quiet();
    scene
}

/// The names of the rows, from the top, by their grips.
fn rows(scene: &mut Scene) -> Vec<String> {
    let mut rows = scene.eased(vec![]);
    rows.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
    let name = |(label, _): &(String, _)| Some(label.strip_prefix("Move ")?.to_owned());
    rows.iter().filter_map(name).collect()
}

/// Frames until the rows are those of `names`.
#[track_caller]
fn rows_are(scene: &mut Scene, names: &[&str]) {
    let t = Instant::now();
    loop {
        let now = rows(scene);
        if now == names {
            return;
        }
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "{now:?} for {names:?}"
        );
    }
}

/// The tables of channels in one row, as the notes' text has them, each on one line.
fn tables(scene: &Scene) -> Vec<String> {
    let text = scene.annotating.editing.document().map(|d| d.text());
    let tables = text.unwrap_or_default().split("\n[");
    let tables = tables.filter_map(|t| t.strip_prefix("[overlay]]\n"));
    tables.map(|t| t.trim().replace('\n', " ")).collect()
}

fn table(scale: &str, channels: &[&str]) -> String {
    let traces: Vec<_> = (channels.iter())
        .map(|c| format!("{{ channel = \"{c}\" }}"))
        .collect();
    format!("scale = \"{scale}\" traces = [{}]", traces.join(", "))
}

/// Takes row `name` by its grip to `over` points over the middle of row `onto`, and lets it go there.
fn drag(scene: &mut Scene, name: &str, onto: &str, over: f32) {
    let nodes = scene.eased(vec![]);
    let [grip, to] = [name, onto].map(|n| at(&nodes, &format!("Move {n}")).center());
    let to = to - egui::vec2(0.0, over);
    let mut press = click(grip);
    let release = egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    };
    press.pop();
    for events in press {
        scene.whole(events);
    }
    for step in 1..=6 {
        let at = grip + (to - grip) * (step as f32 / 6.0);
        scene.whole(vec![egui::Event::PointerMoved(at)]);
    }
    scene.whole(vec![release]);
}

/// Has the channels of `from`'s row share that of `onto`, by its sheet.
fn put(scene: &mut Scene, from: &str, onto: &str) {
    scene.eased(vec![]);
    scene.press_name(from);
    scene.press(&format!("Put it in one row with {onto}"));
    scene.landed();
    scene.whole(vec![pressed(egui::Key::Escape)]);
}

/// Takes `entry` from the menu of the row that has `name`.
fn by_menu(scene: &mut Scene, name: &str, entry: &str) {
    scene.eased(vec![]);
    let at = scene.name_at(name).rect.center();
    let menu = scene.right_clicked(at);
    scene.chosen(&menu, entry);
    scene.landed();
}

fn take_out(scene: &mut Scene, channel: &str) {
    scene.eased(vec![]);
    scene.press(&format!("Give {channel} a row of its own"));
    scene.landed();
}

/// Let go over the middle of another, a row is in one with it, which the plot says and takes back;
/// nearer its edge it only goes there. A digital one takes none.
#[test]
fn a_row_let_go_over_another_is_in_one_with_it_until_undo() {
    let (_dir, recording) = copy("");
    let mut scene = open(&recording);
    rows_are(&mut scene, &ALL);
    drag(&mut scene, "I", "V1", 0.0);
    rows_are(&mut scene, &["V5", "V3", "V1 / I", "EN", "P"]);
    assert_eq!(tables(&scene), [table("own", &["V1", "I"])]);
    assert!(scene.says("I is in one row with V1"));
    assert_eq!(scene.to_save(), Ok(Saves::Notes));
    scene.press("Undo");
    rows_are(&mut scene, &ALL);
    assert_eq!((tables(&scene), scene.to_save()), (vec![], NOTHING));
    assert!(!scene.says("I is in one row with V1"));

    drag(&mut scene, "P", "EN", 0.0);
    scene.landed();
    assert!(tables(&scene).is_empty());
    let mut scene = open(&recording);
    drag(&mut scene, "I", "V1", 50.0);
    rows_are(&mut scene, &["V5", "V3", "I", "V1", "EN", "P"]);
    assert!(tables(&scene).is_empty());
}

/// By a row's sheet and its menu any number of channels share it. Saved, the recording opens so, and
/// each but the first has a × that gives it its row back, where it was.
#[test]
fn channels_put_in_one_row_are_saved_and_taken_apart() {
    let (_dir, recording) = copy("");
    let mut scene = open(&recording);
    put(&mut scene, "V3", "V5");
    rows_are(&mut scene, &["V5 / V3", "V1", "I", "EN", "P"]);
    by_menu(&mut scene, "V1", "Put it in one row with V5 / V3");
    let shared = ["V5 / V3 / V1", "I", "EN", "P"];
    rows_are(&mut scene, &shared);
    let Scene { capture, ctx, .. } = &mut scene;
    capture.save_notes(ctx, None, None);
    scene.until("the save", |s| s.to_save() == NOTHING);
    assert_eq!(scene.leaving().unwrap().now.shared, None);

    let mut scene = open(&recording);
    rows_are(&mut scene, &shared);
    assert_eq!(scene.to_save(), NOTHING);
    scene.annotations();
    scene.shelf.open(None);
    assert_eq!(tables(&scene), [table("shared", &["V5", "V3", "V1"])]);
    take_out(&mut scene, "V3");
    assert!(scene.says("V3 has a row of its own"));
    rows_are(&mut scene, &["V5 / V1", "V3", "I", "EN", "P"]);
    take_out(&mut scene, "V1");
    rows_are(&mut scene, &ALL);
    assert!(tables(&scene).is_empty());
    assert_eq!(scene.to_save(), Ok(Saves::Notes));
    scene.discard();
    rows_are(&mut scene, &shared);
    assert_eq!(scene.to_save(), NOTHING);
    assert_eq!(scene.leaving().unwrap().now.shared, None);
}

/// Changes asked for while the sidecar is being read are all made, each on the last. A row taken apart
/// again leaves nothing to save.
#[test]
fn changes_that_wait_are_all_made() {
    let (_dir, recording) = copy("");
    let mut scene = open(&recording);
    let ctx = scene.ctx.clone();
    let join = |from: &str, onto: &str| Sharing::Join {
        from: from.into(),
        onto: onto.into(),
    };
    for sharing in [join("V3", "V5"), join("V1", "V5")] {
        scene.change_rows(&ctx, sharing);
    }
    rows_are(&mut scene, &["V5 / V3 / V1", "I", "EN", "P"]);
    take_out(&mut scene, "V3");
    take_out(&mut scene, "V1");
    rows_are(&mut scene, &ALL);
    assert_eq!(scene.to_save(), NOTHING);
}

/// A row moved takes those that share it along, one that is hidden too: it comes out again after it.
/// Another put before such a row goes before all of it.
#[test]
fn a_row_moved_takes_those_that_share_it_along() {
    let (_dir, recording) = copy("");
    let mut scene = open(&recording);
    put(&mut scene, "V3", "V5");
    let v3 = scene.channels.iter().position(|c| c.name == "V3").unwrap();
    for hidden in [false, true] {
        scene.rows.set(v3, !hidden);
        for _ in 0..2 {
            by_menu(&mut scene, "V5", "Move down");
        }
        scene.rows.set(v3, true);
        rows_are(
            &mut scene,
            match hidden {
                false => &["V1", "I", "V5 / V3", "EN", "P"],
                true => &["V1", "I", "EN", "P", "V5 / V3"],
            },
        );
    }
    by_menu(&mut scene, "P", "Move down");
    take_out(&mut scene, "V3");
    rows_are(&mut scene, &["V1", "I", "EN", "V5", "V3", "P"]);
    // Such a row stands where the first of its channels does.
    by_menu(&mut scene, "P", "Move up");
    drag(&mut scene, "V5", "V3", 0.0);
    rows_are(&mut scene, &["V1", "I", "EN", "V3 / V5", "P"]);
    by_menu(&mut scene, "I", "Move down");
    rows_are(&mut scene, &["V1", "EN", "I", "V3 / V5", "P"]);
}

/// A row keeps the height it was given as another is taken apart.
#[test]
fn a_rows_height_stays_as_another_is_taken_apart() {
    let (_dir, recording) = copy("");
    let mut scene = open(&recording);
    put(&mut scene, "V3", "V5");
    put(&mut scene, "P", "I");
    rows_are(&mut scene, &["V5 / V3", "V1", "I / P", "EN"]);
    let height = |scene: &mut Scene| {
        let nodes = scene.eased(vec![]);
        let [i, v1] = ["I / P", "V1"].map(|n| at(&nodes, &format!("Height of {n}")).top());
        i - v1
    };
    scene.focus_on(pressed(egui::Key::Tab), "Height of I / P");
    scene.whole(vec![pressed(egui::Key::Home)]);
    let was = height(&mut scene);
    take_out(&mut scene, "V3");
    rows_are(&mut scene, &["V5", "V3", "V1", "I / P", "EN"]);
    assert_eq!(height(&mut scene), was);
}

/// Undo leaves the sidecar as it is where something else in it has changed since, and says so.
#[test]
fn undo_leaves_what_has_changed_since() {
    let (_dir, recording) = copy("");
    let mut scene = open(&recording);
    put(&mut scene, "V3", "V5");
    rows_are(&mut scene, &["V5 / V3", "V1", "I", "EN", "P"]);
    scene.annotations();
    scene.cursors.place_a_at(1_000);
    scene.add_note("The load comes on");
    scene.press("Undo");
    let says = "That can't be undone: the sidecar has changed since.";
    scene.until("refused", |s| s.line().as_deref() == Some(says));
    let text = scene
        .annotating
        .editing
        .document()
        .unwrap()
        .text()
        .to_owned();
    assert!(text.contains("The load comes on"), "{text}");
    assert_eq!(tables(&scene), [table("shared", &["V5", "V3"])]);
}

/// A table that can't be read keeps the sidecar as it is, and the plot says why.
#[test]
fn a_sidecar_that_breaks_the_rules_takes_no_change() {
    let broken =
        "[[overlay]]\nscale = \"own\"\ntraces = [{ channel = \"I\" }, { channel = \"NOPE\" }]\n";
    let (_dir, recording) = copy(broken);
    let mut scene = open(&recording);
    put(&mut scene, "V3", "V5");
    let line = scene.line().unwrap();
    let lead = "Which channels share a row can't go into the sidecar: ";
    assert!(line.starts_with(lead) && line.contains("NOPE"), "{line}");
    rows_are(&mut scene, &ALL);
}

/// They share rows as the recording was left, before anything is drawn, and also where it is to open as
/// it was saved. Going back to how the view was saved leaves them so. A sidecar that says otherwise
/// since wins.
#[test]
fn rows_are_shared_as_the_recording_was_left() {
    let (dir, recording) = copy("");
    let mut scene = open(&recording);
    assert_eq!(scene.leaving().unwrap().now.shared, None);
    put(&mut scene, "I", "V1");
    let shared = ["V5", "V3", "V1 / I", "EN", "P"];
    rows_are(&mut scene, &shared);
    assert!(!scene.editing_lost(true) && scene.editing_lost(false));
    let leaving = scene.leaving().unwrap();
    let file = dir.path().join("left.json");
    Memory::new(Some(file.clone())).keep(&leaving).unwrap();
    let left = |whole| {
        let from = From {
            file: file.clone(),
            whole,
        };
        from.open(&leaving.id).unwrap()
    };

    for whole in [true, false] {
        let mut again = Scene::open(recording.clone(), None, scene.size);
        again.capture.open_as(&scene.ctx, left(whole));
        assert_eq!(tables(&again), [table("own", &["V1", "I"])]);
        rows_are(&mut again, &shared);
        assert_eq!(again.leaving().unwrap().now.shared, leaving.now.shared);
        assert_eq!(again.to_save(), Ok(Saves::Notes));
        assert!(again.unchanged(), "nothing to go back from");
    }

    let (_dir, since) = copy(RAILS);
    let mut again = Scene::open(since, None, scene.size);
    again.capture.open_as(&scene.ctx, left(true));
    rows_are(&mut again, &["V5 / V3 / V1", "I", "EN", "P"]);
    assert_eq!(again.to_save(), NOTHING);
}

/// A persistence view has no rows to share.
#[test]
fn a_persistence_view_has_no_rows_to_share() {
    let (_dir, recording) = copy("");
    let mut scene = open(&recording);
    assert!(scene.shares_rows());
    let foot = scene.foot_entry().rect.center();
    scene.click(foot);
    assert!(scene.folding.shown().is_some() && !scene.shares_rows());
}

/// Its grip is named for all of them, over a decode too, which the list under + Row begins.
#[test]
fn a_shared_rows_grip_is_named_for_the_row_with_a_decode_on() {
    let (_dir, recording) = copy(RAILS);
    let mut scene = open(&recording);
    let before = rows(&mut scene);
    assert_eq!(before[0], "V5 / V3 / V1");
    scene.press("+ Row");
    scene.until("a decode of none", |s| {
        let decode = s.decoding.decode.as_ref();
        decode.is_some_and(|(decode, _)| matches!(decode.progress(), Progress::Running(_)))
    });
    assert_eq!(rows(&mut scene), before);
}
