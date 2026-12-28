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
    capture.state.selection = Some(377_000_000..377_100_000);
    capture.add_note("Mine");
    capture.lane_holds("mine", true);
    capture.catalog_holds("mine");
    assert_eq!(fs::read_to_string(&sidecar).unwrap(), before, "no save");
    assert!(capture.unsaved());
    capture.press("Discard changes…");
    capture.press("Discard changes");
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
    capture.state.selection = Some(377_000_000..377_100_000);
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

/// Save writes the file and opens nothing again: the window, the cursors, the selection and
/// the viewer stay as they are.
#[test]
fn save_keeps_the_view_and_reopens_nothing() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (dir, recording) = identify_copy(true);
    let sidecar = dir.path().join("identify-swd.annotations.toml");
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    capture.state.selection = Some(377_000_000..377_100_000);
    capture.add_note("Mine");
    let window = Window::At(376_900_000..377_300_000);
    capture.state.window = window.clone();
    capture.cursors.place_at(377_010_000);
    capture.cursors.place_at(377_020_000);
    capture.state.selection = Some(377_030_000..377_040_000);
    let viewer = Arc::clone(&capture.viewer);
    capture.press("Save");
    capture.landed();
    assert!(!capture.unsaved());
    let saved = fs::read_to_string(&sidecar).unwrap();
    assert!(saved.contains("id = \"mine\""), "{saved}");
    assert_eq!(capture.state.window, window);
    assert_eq!(
        capture.cursors.ticks(),
        [Some(377_010_000), Some(377_020_000)]
    );
    assert_eq!(capture.state.selection, Some(377_030_000..377_040_000));
    assert!(Arc::ptr_eq(&viewer, &capture.viewer), "the same viewer");
    assert_eq!(capture.sidecar_path(), Some(sidecar.as_path()));
    assert_eq!(
        capture.save_state().as_deref(),
        Some("Saved identify-swd.annotations.toml")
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
    capture.press("File");
    capture.press("Save a copy of the recording with the notes…");
    capture.landed();
    let copy = Capture::open(&capture.ctx, to, None).ok().unwrap();
    assert_eq!(copy.rows(), [1]);
    assert_eq!(copy.state.window, window);
}

/// The save state at the foot while the list of notes is open, in the web's words: nothing until
/// there is a note, then that it's not saved and where Save puts it, then "Saved" and the
/// recording's file until the next change.
#[test]
fn the_save_state_reads_changed_then_saved() {
    let (_dir, recording) = identify_copy(false);
    let mut capture = Scene::open(recording.clone(), None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    let state = |capture: &mut Scene| {
        let says = heard(&capture.whole(vec![]));
        (says.into_iter()).find(|l| l.starts_with("Saved ") || l.starts_with("Changes not saved"))
    };
    assert_eq!(state(&mut capture), None);
    let changed = Some("Changes not saved: Save puts them in the recording");
    capture.state.selection = Some(377_000_000..377_100_000);
    capture.add_note("Mine");
    assert_eq!(state(&mut capture).as_deref(), changed);
    capture.press("Save");
    capture.landed();
    assert_eq!(
        state(&mut capture).as_deref(),
        Some("Saved identify-swd.tickwave")
    );
    assert!(!capture.unsaved());
    capture.add_note("Mine");
    assert_eq!(state(&mut capture).as_deref(), changed);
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
    capture.state.selection = Some(377_000_000..377_100_000);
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
    capture.state.selection = Some(377_000_000..377_100_000);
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

/// The status at the foot where no problem shows: what the navigation is under way with, else the
/// save state while there are changes not saved, else what reading the
/// annotations left out. The capture
/// is unavailable.tickwave with a sidecar of its own holding a note on V, a channel this
/// version can't read: left out by the sidecar given at open and by the previewed one alike.
#[test]
fn the_foot_says_the_state_only_while_unsaved() {
    let dir = tempfile::tempdir().unwrap();
    let recording = dir.path().join("unavailable.tickwave");
    fs::copy(fixture("unavailable.tickwave"), &recording).unwrap();
    let ctx = context();
    let id = Viewer::open(&ctx, &recording)
        .unwrap()
        .recording(|r| r.content_id())
        .unwrap();
    fs::write(
        sidecar::beside(&recording),
        format!(
            "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\n\
             [[annotation]]\nid = \"on-v\"\nstart = 1000\nchannels = [\"V\"]\n"
        ),
    )
    .unwrap();
    let mut capture = Scene::new(&ctx, recording, None, egui::vec2(1600.0, 900.0));
    assert_eq!(capture.failure(), None);
    capture.catalogued();
    let left = Some("1 left out of the annotations".to_owned());
    assert_eq!(capture.status_line(), left);
    capture.annotations();
    capture.state.selection = Some(10_000..20_000);
    capture.add_note("Mine");
    capture.catalog_holds("mine");
    let unsaved = Some("Changes not saved");
    assert_eq!(capture.status_line().as_deref(), unsaved);
    capture.navigating.target = Some("mine".into());
    assert_eq!(
        capture.status_line().as_deref(),
        Some("Reading annotations…")
    );
    capture.navigating.target = None;
    capture.press("Save");
    capture.landed();
    assert!(!capture.unsaved());
    let saved = Some("Saved unavailable.annotations.toml");
    assert_eq!(capture.status_line().as_deref(), saved);
    capture.shelf.open(None);
    assert_eq!(capture.status_line(), left, "saved: no state words");
}

/// New… keeps its place as the state line goes from saying nothing to "Changes
/// not saved".
#[test]
fn new_holds_its_place_as_the_state_line_fills() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    let nodes = capture.whole(vec![]);
    assert_eq!(capture.save_state(), None, "says nothing");
    let before = *at(&nodes, "New…");
    capture.state.selection = Some(377_000_000..377_100_000);
    capture.add_note("Mine");
    let nodes = capture.whole(vec![]);
    assert_eq!(capture.save_state().as_deref(), Some("Changes not saved"));
    assert_eq!(*at(&nodes, "New…"), before);
}
