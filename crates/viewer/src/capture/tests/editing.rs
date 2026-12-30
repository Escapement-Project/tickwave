//! The recording's notes in their file: their list, the lane of notes as they change, and Save.

use super::*;

/// The list holds every annotation, the hand-written file's and the generator's, by time: each by
/// its label, after where it starts. What it is from, and an alias's or a named one's other, is said
/// of the one chosen. The words are identify-swd.annotations.toml's and
/// identify-swd.swd.jsonl's, read by hand.
#[test]
fn the_list_holds_the_files_annotations_and_the_generators() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    let attach = capture.show_row("attach").label;
    let says = "376.719436 ms  Attaching: line reset, select, line reset, then the first read";
    assert!(attach.starts_with(says), "{attach}");
    let reset = capture.show_row("swd/reset/376719436").label;
    assert!(
        reset.starts_with("376.719436 ms  line reset, 51 clocks"),
        "{reset}"
    );
    let at = |id| {
        let navigation = &capture.navigating.navigation;
        (0..navigation.notes().len())
            .position(|k| navigation.id_at(k) == Some(id))
            .unwrap()
    };
    assert!(at("attach") < at("reset-clock") && at("reset-clock") < at("first-wait"));
    let mut says = |id: &str| {
        capture.press_row(id);
        capture.whole(vec![]);
        let nodes = capture.seen().0;
        let of = |n: &&Node| n.role == egui::accesskit::Role::Label;
        let said = nodes.iter().filter(of).map(|n| n.value.clone());
        said.collect::<Vec<_>>().join("|")
    };
    let wait = says("first-wait");
    let figures = "idfirst-wait|kindwait|channelsSWDIO|namesswd/wait/379065159|";
    assert!(wait.contains(figures), "{wait}");
    assert!(wait.contains("|in the file1 of 8|"), "{wait}");
    let named = says("swd/reset/376719436");
    let figures = ["|written byswd|", "|named byline-reset|"];
    assert!(figures.iter().all(|of| named.contains(of)), "{named}");
    let reset = says("swd/reset/376944982");
    assert!(reset.contains("|written byswd|"), "{reset}");
    assert!(!reset.contains("|named by"), "{reset}");
}

/// Alt+↑ and Alt+↓ on a hand-written annotation's row move it in the file, and so do its menu's
/// entries, where there is one to move it past; a generated one has neither.
#[test]
fn an_annotation_is_moved_in_the_file_from_its_row_and_its_menu() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    let place = |capture: &Scene, id: &str| {
        let document = capture.annotating.editing.document().unwrap();
        let text = document.text().to_owned();
        let at = |id: &str| text.find(&format!("id = \"{id}\""));
        (document.place(id), at("first-wait") < at("attach"))
    };
    let alt = |key| pressed_with(key, egui::Modifiers::ALT);
    assert_eq!(place(&capture, "first-wait"), (Some((0, 8)), true));
    capture.press_row("first-wait");
    capture.whole(vec![alt(egui::Key::ArrowUp)]);
    capture.landed();
    assert_eq!(
        place(&capture, "first-wait"),
        (Some((0, 8)), true),
        "the first"
    );
    capture.whole(vec![alt(egui::Key::ArrowDown)]);
    capture.landed();
    assert_eq!(place(&capture, "first-wait"), (Some((1, 8)), false));
    capture.whole(vec![alt(egui::Key::ArrowUp)]);
    capture.landed();
    assert_eq!(place(&capture, "first-wait"), (Some((0, 8)), true));
    let menu = |capture: &mut Scene, id: &str| {
        let row = capture.show_row(id).rect.center();
        let entries = capture.right_click(row);
        let ways = ["Move up in the file", "Move down in the file"];
        ways.map(|way| {
            (entries.iter())
                .find(|(l, _)| l.starts_with(way))
                .map(|e| e.1.1)
        })
    };
    let shut = |capture: &mut Scene| capture.whole(vec![pressed(egui::Key::Escape)]);
    assert_eq!(menu(&mut capture, "first-wait"), [Some(true), Some(false)]);
    shut(&mut capture);
    assert_eq!(menu(&mut capture, "reset-clock"), [Some(false), Some(true)]);
    shut(&mut capture);
    assert_eq!(menu(&mut capture, "swd/reset/376719436"), [None, None]);
    shut(&mut capture);
    menu(&mut capture, "attach");
    let entries = capture.labels();
    let up = entries.iter().find(|(l, _)| l.starts_with("Move up"));
    capture.click(up.unwrap().1.0.center());
    capture.landed();
    assert_eq!(place(&capture, "attach"), (Some((0, 8)), false));
    // Moved, it is still the one its card changes.
    capture.press_row("attach");
    capture.whole(vec![alt(egui::Key::ArrowDown)]);
    capture.landed();
    assert_eq!(place(&capture, "attach"), (Some((1, 8)), true));
    capture.edit("attach");
    capture.write_in_field(HERE, "Attaching");
    capture.press("Change the note");
    capture.put_away();
    let doc = capture.annotating.editing.document().unwrap();
    assert_eq!(doc.problem(), None);
    let text = doc.text();
    let table = |id: &str| {
        let at = text.find(&format!("id = \"{id}\"")).unwrap();
        text[at..]
            .split("[[annotation]]")
            .next()
            .unwrap()
            .to_owned()
    };
    assert!(table("attach").contains("label = \"Attaching\""), "{text}");
    assert!(
        table("first-wait").contains("The target answers WAIT"),
        "{text}"
    );
}

/// An annotation added shows in the graph's answer, the lane's page holding it, with no save:
/// the file stays as it was. Discarding takes it out again.
#[test]
fn an_applied_change_shows_in_the_lane_without_a_save() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (dir, recording) = identify_copy(true);
    let sidecar = dir.path().join("identify-swd.annotations.toml");
    let before = fs::read_to_string(&sidecar).unwrap();
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    // A window where the lane lays the new note out among the generated ones.
    capture.state.window = Window::At(376_990_000..377_110_000);
    capture.place_cursors([377_000_000, 377_100_000]);
    capture.add_note("Mine");
    capture.lane_holds("mine", true);
    capture.catalog_holds("mine");
    assert_eq!(fs::read_to_string(&sidecar).unwrap(), before, "no save");
    assert!(capture.unsaved());
    capture.discard();
    capture.landed();
    capture.lane_holds("mine", false);
    assert!(!capture.unsaved());
}

/// The viewer reads a change on a worker: with the worker held, frames go on, the lane keeps what it
/// had and the form waits; let go, the lane takes the change. One reached on the frame's thread
/// panics in the hold.
#[test]
fn annotate_runs_off_the_frame() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    // A window where the lane lays the new note out among the generated ones.
    capture.state.window = Window::At(376_990_000..377_110_000);
    capture.place_cursors([377_000_000, 377_100_000]);
    let held = crate::testing::hold(&capture.viewer);
    capture.press("New…");
    capture.begun();
    capture.write_in_field(HERE, "Mine");
    capture.press("Add the note");
    for _ in 0..20 {
        let nodes = capture.seen().0;
        let put = nodes.iter().find(|n| n.label == "Add the note").unwrap();
        assert!(put.off && form_field(&nodes, HERE).off, "held");
        assert!(!lane_ids(&capture).iter().any(|i| i == "mine"));
    }
    drop(held);
    capture.put_away();
    capture.lane_holds("mine", true);
}

/// Save writes the file and opens nothing again: the window, the cursors and the viewer
/// stay as they are.
#[test]
fn save_keeps_the_view_and_reopens_nothing() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (dir, recording) = identify_copy(true);
    let sidecar = dir.path().join("identify-swd.annotations.toml");
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    capture.place_cursors([377_000_000, 377_100_000]);
    capture.add_note("Mine");
    let window = Window::At(376_900_000..377_300_000);
    capture.state.window = window.clone();
    capture.place_cursors([377_030_000, 377_040_000]);
    let viewer = Arc::clone(&capture.viewer);
    capture.press("Save");
    capture.landed();
    assert!(!capture.unsaved());
    let saved = fs::read_to_string(&sidecar).unwrap();
    assert!(saved.contains("id = \"mine\""), "{saved}");
    assert_eq!(capture.state.window, window);
    assert_eq!(
        capture.cursors.ticks(),
        [Some(377_030_000), Some(377_040_000)]
    );
    assert!(Arc::ptr_eq(&viewer, &capture.viewer), "the same viewer");
    assert_eq!(capture.sidecar_path(), Some(sidecar.as_path()));
    assert_eq!(
        capture.saved().as_deref(),
        Some("Saved identify-swd.annotations.toml. It opens on the window shown.")
    );
}

/// A copy of the recording with its notes opens as the view stands.
#[test]
fn a_copy_saved_with_the_notes_opens_as_the_view_stands() {
    let (dir, recording) = identify_copy(false);
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    capture.rows.lanes.remove(0);
    let window = Window::At(376_900_000..377_300_000);
    capture.state.window = window.clone();
    let to = dir.path().join("copy.tickwave");
    crate::testing::set_save_to(&capture.ctx, to.clone());
    capture.choose("Send it", "Save the file");
    capture.landed();
    let copy = Capture::open(&capture.ctx, to, None).ok().unwrap();
    assert_eq!(copy.rows(), [1]);
    assert_eq!(copy.state.window, window);
}

/// What stands beside the name for what isn't saved: nothing until there is a note, then Save, that
/// says where it puts them, then what it wrote until the next change.
#[test]
fn save_comes_with_a_note_and_then_what_it_wrote() {
    let (_dir, recording) = identify_copy(false);
    let mut capture = Scene::open(recording.clone(), None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    let stands = |capture: &mut Scene| {
        let nodes = capture.seen().0;
        let mut there = nodes.iter().filter(|n| {
            let words = [&n.label, &n.value];
            words.iter().any(|w| *w == "Save" || *w == "Saved") && n.rect.top() < 100.0
        });
        there
            .next()
            .map(|n| format!("{}{}: {}", n.label, n.value, n.says))
    };
    assert_eq!(stands(&mut capture), None);
    let save = "Save: Save the notes, the decoders and how it opens in identify-swd.tickwave";
    capture.place_cursors([377_000_000, 377_100_000]);
    capture.add_note("Mine");
    assert_eq!(stands(&mut capture).as_deref(), Some(save));
    assert_eq!(capture.saved(), None);
    capture.press("Save");
    capture.landed();
    assert_eq!(stands(&mut capture).as_deref(), Some("Saved: "));
    let wrote = "Saved identify-swd.tickwave";
    assert_eq!(capture.saved().as_deref(), Some(wrote));
    capture.add_note("Mine");
    assert_eq!(stands(&mut capture).as_deref(), Some(save));
    // The recording on its own has the notes saved, and not the one since.
    let mut again = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    again.annotations();
    assert_eq!(again.annotating.editing.document().unwrap().notes(), 1);
}

/// A capture opened with no note, given one: the lane stays and shows it, as it would for a
/// capture opened with it.
#[test]
fn a_lane_given_its_first_note_stays() {
    let (_dir, recording) = identify_copy(false);
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.state.window = Window::At(376_990_000..377_110_000);
    let bare = capture.first_row();
    capture.annotations();
    capture.place_cursors([377_000_000, 377_100_000]);
    capture.add_note("Idle before the read");
    capture.catalog_holds("idle-before-the-read");
    capture.drawn("Idle before the read");
    assert!(
        capture.first_row().top() > bare.top(),
        "the lane over the rows"
    );
}

/// The list alone brings no lane. One that comes with a note being written shows it as it is so
/// far, and goes with the form where nothing was added.
#[test]
fn a_lane_never_given_a_note_goes_with_the_form() {
    let (_dir, recording) = identify_copy(false);
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.catalogued();
    let bare = capture.first_row();
    capture.annotations();
    capture.press("New…");
    capture.begun();
    for _ in 0..10 {
        assert_eq!(
            capture.first_row(),
            bare,
            "no lane for a note with no place"
        );
    }
    capture.press("Cancel");
    capture.place_cursors([377_000_000, 377_100_000]);
    assert_eq!(capture.first_row(), bare, "no lane, no form");
    capture.press("New…");
    capture.begun();
    assert!(
        capture.first_row().top() > bare.top(),
        "the lane while writing"
    );
    capture.press("Cancel");
    for _ in 0..10 {
        assert_eq!(capture.first_row(), bare, "no lane");
    }
}

/// The lane comes for a note that had no place once the drag that gives it one is over: rows moving
/// under the pointer would have B go to another channel's edges.
#[test]
fn a_lane_waits_for_the_drag_that_places_the_note() {
    let (_dir, recording) = identify_copy(false);
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.catalogued();
    capture.state.window = Window::At(377_100_000..377_110_000);
    capture.annotations();
    capture.quiet();
    let bare = capture.first_row();
    capture.press("New…");
    capture.begun();
    let nodes = capture.whole(vec![]);
    let across = at(&nodes, "The whole capture").x_range();
    let row = at(&nodes, "Move SWDIO").y_range();
    let ends = [0.3, 0.6].map(|part| egui::pos2(across.min + across.span() * part, row.min + 4.0));
    capture.sets_by_drag(ends, |s| assert_eq!(s.first_row(), bare));
    assert!(capture.first_row().top() > bare.top(), "the lane");
    let [Some(_), Some(_)] = capture.cursors.resolved_ticks() else {
        panic!("a stretch")
    };
    let laned = capture.first_row();
    let stays = |s: &mut Scene| assert_eq!(s.first_row(), laned, "it stays once it is there");
    capture.sets_by_drag(ends, stays);
    capture.press("Cancel");
    // One that began at A lies there again with the cursors taken away.
    capture.cursors.place_a_at(377_105_000);
    capture.press("New…");
    capture.begun();
    capture.cursors.clear();
    stays(&mut capture);
    capture.sets_by_drag(ends, stays);
}

/// What went wrong is said before what is under way, and what a note is looked for by after both.
#[test]
fn what_went_wrong_is_said_first() {
    let mut capture = Scene::open(
        fixture("unavailable.tickwave"),
        None,
        egui::vec2(1600.0, 900.0),
    );
    capture.catalogued();
    assert_eq!(capture.line(), None, "what reading left out is in the list");
    capture.navigating.target = Some("mine".into());
    assert_eq!(capture.line().as_deref(), Some("Reading annotations…"));
    capture.navigating.problem = Some("no such note".into());
    assert_eq!(capture.line().as_deref(), Some("no such note"));
}
