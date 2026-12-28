//! Going to an annotation or a decoded item: N and P, the find, `--at` and `--window`, a note's
//! click.

use egui::accesskit::Role;

use super::*;
use crate::navigation::Destination;

/// The id of the note chosen, which the plot focuses too.
fn chosen(scene: &Scene) -> Option<String> {
    let id = scene.navigating.navigation.selected_id();
    assert_eq!(scene.state.note, id, "in the plot");
    id
}

/// Presses `key`, and draws what it did.
fn key(scene: &mut Scene, key: egui::Key) {
    scene.whole(vec![pressed(key)]);
    scene.whole(vec![]);
}

/// N and P go through the notes of the list open in order of time, from the first the plot shows,
/// each framed and focused in the plot and shown beside the list; past an end they do nothing.
/// From a note that stands alone they go through those of its kind.
#[test]
fn n_and_p_go_through_the_notes() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let mut scene = Scene::open(
        fixture("identify-swd.tickwave"),
        None,
        egui::vec2(1600.0, 900.0),
    );
    assert_eq!(scene.annotation_failure(), None);
    scene.annotations();
    let navigation = &scene.navigating.navigation;
    let ids: Vec<String> = (0..navigation.notes().len())
        .map(|k| navigation.id_at(k).unwrap().to_owned())
        .collect();
    let at = |id: &str, scene: &Scene| scene.note_at(id).unwrap();
    assert!(ids.is_sorted_by_key(|id| at(id, &scene).start), "{ids:?}");
    for (press, k) in [
        (egui::Key::N, 0),
        (egui::Key::P, 0),
        (egui::Key::N, 1),
        (egui::Key::N, 2),
        (egui::Key::P, 1),
    ] {
        key(&mut scene, press);
        assert_eq!(chosen(&scene).as_ref(), Some(&ids[k]), "{press:?}");
        let framed = navigation::around(at(&ids[k], &scene), scene.length);
        assert_eq!(scene.state.window, Window::At(framed));
        let title = scene.navigating.navigation.notes()[k].words.clone();
        let says = scene.seen().0;
        let heading = says.iter().find(|n| n.role == Role::Heading).unwrap();
        assert_eq!(heading.label, title);
    }
    scene.press_row("swd/ack/377238979");
    scene.shelf.open(None);
    let kinds: Vec<Option<String>> = {
        let notes = scene.navigating.navigation.notes();
        notes.iter().map(|n| n.kind.clone()).collect()
    };
    let from = ids.iter().position(|id| id == "swd/ack/377238979").unwrap();
    let alike: Vec<&String> = (from + 1..ids.len())
        .filter(|&k| kinds[k] == kinds[from])
        .map(|k| &ids[k])
        .collect();
    assert_ne!(alike[0], &ids[from + 1], "one of another kind between them");
    for next in &alike[..2] {
        key(&mut scene, egui::Key::N);
        assert_eq!(chosen(&scene).as_ref(), Some(*next), "with the list shut");
    }
    key(&mut scene, egui::Key::P);
    assert_eq!(chosen(&scene).as_ref(), Some(alike[0]));
    scene.shelf.open(Some(List::Notes));
    let last = ids.last().unwrap();
    scene.press_row(last);
    key(&mut scene, egui::Key::N);
    assert_eq!(chosen(&scene).as_ref(), Some(last), "the last");
}

/// A note clicked in the lane stands in the shelf alone, and shuts by its ✕, with no list open.
#[test]
fn a_notes_click_stands_it_in_the_shelf() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let mut scene = Scene::open(
        fixture("identify-swd.tickwave"),
        None,
        egui::vec2(1600.0, 900.0),
    );
    scene.state.window = Window::At(376_600_000..377_200_000);
    scene.catalogued();
    let note = scene.drawn("Attaching");
    scene.click(note);
    scene.press("Shut what's selected");
    assert_eq!(chosen(&scene), None, "it was there, and is shut");
    assert!(!scene.shelf.shows());
    scene.click(note);
    scene.whole(vec![]);
    assert_eq!(chosen(&scene).as_deref(), Some("attach"));
    assert_eq!(scene.shelf.opened(), None);
    let says = scene.seen().0;
    assert!(says.iter().any(|n| n.label == "Change the note"));
    assert!(says.iter().all(|n| n.role != Role::ListBox));
}

/// The line saying what the navigation couldn't do, as `--at` with no such annotation
/// leaves it.
fn stale_problem(capture: &mut Capture) {
    jump(capture, "nope", None);
    let said = Some("No annotation named \"nope\".");
    assert_eq!(
        capture.navigating.problem.as_deref(),
        said,
        "the stale line"
    );
}

/// A note picked in the list is focused in the plot, and so is one whose id the find is given.
#[test]
fn a_pick_in_a_list_focuses_its_note() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let mut scene = Scene::open(
        fixture("identify-swd.tickwave"),
        None,
        egui::vec2(1600.0, 900.0),
    );
    scene.annotations();
    scene.press_row("attach");
    assert_eq!(chosen(&scene).as_deref(), Some("attach"), "picked");
    scene.whole(vec![egui::Event::Text("/".into())]);
    scene.whole(vec![]);
    scene.whole(vec![egui::Event::Text("reset-clock".into())]);
    scene.until("found", |s| s.shelf.opened() == Some(&List::Find));
    scene.whole(vec![]);
    assert_eq!(scene.rows_in_sight().len(), 1);
    key(&mut scene, egui::Key::Enter);
    assert_eq!(
        chosen(&scene).as_deref(),
        Some("reset-clock"),
        "by the find"
    );
}

/// `--at` focuses its note and frames it; with `--window` it opens in that window. A window
/// it can't take is said, and stays said once the annotation shows, framed as without one.
#[test]
fn at_focuses_its_note_and_opens_in_a_given_window() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let open = || Capture::open(&context(), fixture("identify-swd.tickwave"), None);
    let attach = 376_719_436..377_140_560;
    let mut capture = open().unwrap();
    jump(&mut capture, "attach", None);
    assert_eq!(capture.state.note.as_deref(), Some("attach"));
    let framed = Window::At(navigation::around(attach, capture.length));
    assert_eq!(capture.state.window, framed);
    let mut capture = open().unwrap();
    jump(&mut capture, "attach", Some("376ms..378ms"));
    assert_eq!(capture.state.note.as_deref(), Some("attach"));
    assert_eq!(capture.state.window, Window::At(376_000_000..378_000_000));
    let mut capture = open().unwrap();
    jump(&mut capture, "attach", Some("378ms..376ms"));
    assert_eq!(capture.state.note.as_deref(), Some("attach"));
    assert_eq!(capture.state.window, framed);
    let said = "The requested window must increase and stay within the tick range.";
    assert_eq!(capture.navigating.problem.as_deref(), Some(said));
}

/// A step by N clears the line saying what the navigation couldn't do before.
#[test]
fn a_step_clears_a_stale_problem_line() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let mut capture = Scene::open(
        fixture("identify-swd.tickwave"),
        None,
        egui::vec2(1600.0, 900.0),
    );
    capture.annotations();
    stale_problem(&mut capture);
    key(&mut capture, egui::Key::N);
    assert!(chosen(&capture).is_some(), "stepped");
    assert_eq!(capture.navigating.problem, None);
}

/// `--window` with no `--at` holds the window for nothing after: the first step frames the first
/// annotation in it.
#[test]
fn a_window_with_no_target_holds_for_no_step() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let mut capture = Scene::open(
        fixture("identify-swd.tickwave"),
        None,
        egui::vec2(1600.0, 900.0),
    );
    capture.open_at(OpenAt {
        id: None,
        window: Some(navigation::parse_window("376ms..378ms").unwrap()),
        persistence: None,
    });
    assert_eq!(capture.state.window, Window::At(376_000_000..378_000_000));
    capture.annotations();
    key(&mut capture, egui::Key::N);
    assert_eq!(chosen(&capture).as_deref(), Some("attach"));
    let attach = navigation::around(376_719_436..377_140_560, capture.length);
    assert_eq!(capture.state.window, Window::At(attach));
}

/// `--at` with a decoded item's citation that no annotation names finds the item, and
/// focuses no note: there is none.
#[test]
fn a_citation_no_annotation_names_focuses_no_note() {
    if !generated("decoding.bundle.tickwave") {
        return;
    }
    let open = Capture::open(&context(), fixture("decoding.bundle.tickwave"), None);
    let mut capture = open.unwrap();
    jump(&mut capture, "wire/transfer/377095057", None);
    assert_eq!(capture.navigating.problem, None);
    let item = capture.decoding.decode.as_ref().unwrap().1.chosen.selected;
    assert!(item.is_some(), "found");
    assert_eq!(capture.state.note, None);
}

/// Showing an annotation drops a citation still being looked for: the window stays on what
/// was shown last, and the line says nothing of the other.
#[test]
fn showing_drops_a_citation_still_looked_for() {
    let open = Capture::open(&context(), fixture("identify-swd.tickwave"), None);
    let mut capture = open.unwrap();
    let attach = 376_719_436..377_140_560;
    capture.navigating.citation = Some("wire/transfer/1".into());
    capture.navigating.show(
        &mut capture.state,
        "attach",
        Some(Destination::Marker(attach.clone())),
        capture.length,
    );
    capture.poll_navigation();
    assert_eq!(capture.navigating.problem, None);
    let framed = Window::At(navigation::around(attach, capture.length));
    assert_eq!(capture.state.window, framed);
}

/// A note's click in the lane clears the line saying what the navigation couldn't do before,
/// and the window is the one the graph framed the note in: for a point, the larger of ten
/// closest spans and a 2000th of the capture either side, rounded out, where the
/// navigation's own framing rounds in.
#[test]
fn a_notes_click_clears_a_stale_problem_line_and_keeps_the_graphs_window() {
    let (_dir, recording) = identify_copy(false);
    let here = 377_100_000;
    fs::write(
        sidecar::beside(&recording),
        format!(
            "format = \"tickwave-annotations/1\"\nrecording_id = \"{CONTENT}\"\n\n\
             [[annotation]]\nid = \"here\"\nstart = {here}\nlabel = \"Here\"\n"
        ),
    )
    .unwrap();
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.state.window = Window::At(377_000_000..377_200_000);
    capture.catalogued();
    stale_problem(&mut capture);
    let note = capture.drawn("Here");
    capture.click(note);
    capture.whole(vec![]);
    assert_eq!(capture.navigating.problem, None);
    assert_eq!(capture.state.note.as_deref(), Some("here"));
    let selected = capture.navigating.navigation.selected_id();
    assert_eq!(selected.as_deref(), Some("here"), "in the list");
    let length = capture.length;
    let graphs = escapement_tickwave_egui::view::notes::around(here, Some(here), length, 2);
    assert_eq!(capture.state.window, Window::At(graphs.clone()));
    assert_ne!(graphs, navigation::around(here..here, length));
}

/// A decoded item gone to with no list open stands in the shelf alone, and N goes to the next of its
/// kind, wherever the decode has it.
#[test]
fn n_goes_from_an_item_that_stands_alone_to_the_next_of_its_kind() {
    if !generated("decoding.bundle.tickwave") {
        return;
    }
    let mut scene = Scene::open(
        fixture("decoding.bundle.tickwave"),
        None,
        egui::vec2(1600.0, 900.0),
    );
    scene.state.window = Window::At(377_000_000..377_600_000);
    scene.navigating.target = Some("wire/transfer/377095057".into());
    let cited = |scene: &Scene| {
        let (decode, state) = scene.decoding.decode.as_ref()?;
        decode.selected(state).map(|s| s.citation)
    };
    let is = |to: &'static str| move |s: &Scene| cited(s).as_deref() == Some(to);
    scene.until("the transfer shown", is("wire/transfer/377095057"));
    assert_eq!(scene.shelf.opened(), None);
    assert!(scene.shelf.shows());
    key(&mut scene, egui::Key::N);
    scene.until("the next transfer", is("wire/transfer/377230978"));
}
