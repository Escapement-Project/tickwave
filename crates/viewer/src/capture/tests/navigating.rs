//! Going to an annotation or a decoded item: the stepper, `--at` and `--window`, a note's click.

use super::*;

/// The stepper on identify-swd with its sidecar starts on the first annotation's kind, `wait`,
/// from no place: "– of 16". Its › goes to the first WAIT, "1 of 16", the window round it and
/// its note focused.
#[test]
fn the_stepper_starts_on_the_first_kind_and_steps_from_no_place() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let mut capture = Scene::open(
        fixture("identify-swd.tickwave"),
        None,
        egui::vec2(1600.0, 900.0),
    );
    assert_eq!(capture.annotation_failure(), None);
    let nodes = capture.catalogued();
    assert_eq!(capture.navigating.stepper.kind(), (Some("wait"), false));
    assert_eq!(count(&nodes), "\u{2013} of 16");
    capture.click(at(&nodes, "\u{203a}").center());
    let nodes = capture.whole(vec![]);
    assert_eq!(count(&nodes), "1 of 16");
    assert!(capture.state.note.is_some(), "its note focused");
    let Window::At(window) = capture.state.window.clone() else {
        panic!("a window round it: {:?}", capture.state.window);
    };
    assert!(window.end - window.start < 1_000_000, "{window:?}");
}

/// A note's click in the lane sets the stepper's kind and place, as the web view's `show`: the
/// attach note, the only one of its kind, "1 of 1".
#[test]
fn a_notes_click_sets_the_steppers_kind_and_place() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let mut capture = Scene::open(
        fixture("identify-swd.tickwave"),
        None,
        egui::vec2(1600.0, 900.0),
    );
    capture.state.window = Window::At(376_600_000..377_200_000);
    capture.catalogued();
    let out = capture.whole_output(vec![]);
    let note = text_at(&out, "Attaching");
    out.drop_without_applying_deltas();
    let note = note.expect("the attach note drawn");
    capture.click(note);
    let nodes = capture.whole(vec![]);
    assert_eq!(capture.navigating.stepper.kind(), (Some("attach"), false));
    assert_eq!(count(&nodes), "1 of 1");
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

/// A pick in the Annotations panel focuses its note in the plot, as the web view's `show`
/// does, and so does Go with an annotation's ID: attach picked from its row, reset-clock by
/// Go.
#[test]
fn a_pick_in_the_panel_focuses_its_note() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let size = egui::vec2(1600.0, 900.0);
    let mut capture = Scene::open(fixture("identify-swd.tickwave"), None, size);
    capture.catalogued();
    capture.tabs.show(Tab::Annotations);
    capture.whole(vec![]);
    let search = |capture: &mut Scene, id: &str| {
        let go = *at(&capture.whole(vec![]), "Go");
        capture.click(egui::pos2(go.left() - 40.0, go.center().y));
        capture.whole(vec![pressed_with(egui::Key::A, egui::Modifiers::COMMAND)]);
        capture.whole(vec![egui::Event::Text(id.into())]);
    };
    search(&mut capture, "attach");
    let title = "Attaching: line reset, select, line reset, then the first read";
    let nodes = capture.whole(vec![]);
    let row = (nodes.iter())
        .filter(|(l, r)| l == title && r.bottom() <= size.y)
        .min_by(|a, b| a.1.left().total_cmp(&b.1.left()))
        .map(|(_, r)| r.center())
        .unwrap_or_else(|| panic!("no row {title} in {nodes:?}"));
    capture.click(row);
    assert_eq!(capture.state.note.as_deref(), Some("attach"), "picked");
    search(&mut capture, "reset-clock");
    capture.press("Go");
    assert_eq!(capture.state.note.as_deref(), Some("reset-clock"), "by Go");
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

/// A step by › clears the line saying what the navigation couldn't do before.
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
    let nodes = capture.catalogued();
    stale_problem(&mut capture);
    capture.click(at(&nodes, "\u{203a}").center());
    let nodes = capture.whole(vec![]);
    assert_eq!(count(&nodes), "1 of 16", "stepped");
    assert_eq!(capture.navigating.problem, None);
    let selected = capture.navigating.navigation.selected_id();
    assert_eq!(selected.as_deref(), Some("first-wait"), "in the panel");
}

/// `--window` with no `--at` holds the window for nothing after: the first step frames its
/// annotation, first-wait.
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
    let nodes = capture.catalogued();
    capture.click(at(&nodes, "\u{203a}").center());
    let first_wait = navigation::around(379_065_159..379_068_159, capture.length);
    assert_eq!(capture.state.window, Window::At(first_wait));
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
    assert!(
        capture
            .decoding
            .decode
            .as_ref()
            .unwrap()
            .1
            .panel
            .selected
            .is_some(),
        "found"
    );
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
    let out = capture.whole_output(vec![]);
    let note = text_at(&out, "Here");
    out.drop_without_applying_deltas();
    capture.click(note.expect("the note drawn"));
    capture.whole(vec![]);
    assert_eq!(capture.navigating.problem, None);
    assert_eq!(capture.state.note.as_deref(), Some("here"));
    let selected = capture.navigating.navigation.selected_id();
    assert_eq!(selected.as_deref(), Some("here"), "in the panel");
    let length = capture.length;
    let graphs = escapement_tickwave_egui::view::notes::around(here, Some(here), length, 2);
    assert_eq!(capture.state.window, Window::At(graphs.clone()));
    assert_ne!(graphs, navigation::around(here..here, length));
}

/// Nothing in the stepper moves, in the desktop face: the dropdown, ‹, the count and › hold
/// their places from the first frame through "– of 16", "16 of 16" and another kind's
/// "1 of 1".
#[test]
fn the_stepper_holds_its_places() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let mut capture = Scene::open(
        fixture("identify-swd.tickwave"),
        None,
        egui::vec2(1600.0, 900.0),
    );
    let places = |nodes: &[(String, egui::Rect)]| -> Vec<(f32, f32)> {
        let (before, after) = (at(nodes, "\u{2039}"), at(nodes, "\u{203a}"));
        let count = (nodes.iter())
            .find(|(_, r)| {
                r.center().x > before.right()
                    && r.center().x < after.left()
                    && (r.center().y - before.center().y).abs() < before.height()
            })
            .map(|(_, r)| *r)
            .unwrap_or_else(|| panic!("no count in {nodes:?}"));
        let kind = *at(nodes, "Step through");
        [kind, *before, count, *after]
            .iter()
            .map(|r| (r.left(), r.right()))
            .collect()
    };
    let (first, _) = capture.ringed(vec![]);
    let held = places(&first);
    let mut counts = vec![];
    let seen = |nodes: &[(String, egui::Rect)], counts: &mut Vec<String>| {
        assert_eq!(places(nodes), held, "at {}", count(nodes));
        counts.push(count(nodes));
    };
    seen(&first, &mut counts);
    capture.ringed_catalogued();
    let (nodes, _) = capture.ringed(vec![]);
    seen(&nodes, &mut counts);
    for events in click(at(&nodes, "\u{2039}").center()) {
        capture.ringed(events);
    }
    let (nodes, _) = capture.ringed(vec![]);
    seen(&nodes, &mut counts);
    capture
        .capture
        .navigating
        .stepper
        .show(&capture.capture.navigating.navigation, "attach");
    let (nodes, _) = capture.ringed(vec![]);
    seen(&nodes, &mut counts);
    assert_eq!(
        counts[counts.len() - 3..],
        ["\u{2013} of 16", "16 of 16", "1 of 1"]
    );
}

/// A kind longer than the dropdown is cut short in it, the stepper holding its places, and
/// read whole as the dropdown's value.
#[test]
fn a_long_kind_is_cut_short_and_nothing_moves() {
    let long = "a-kind-whose-name-is-far-longer-than-the-dropdown-is-wide";
    let dir = tempfile::tempdir().unwrap();
    let recording = dir.path().join("capture.tickwave");
    fs::copy(fixture("identify-swd.tickwave"), &recording).unwrap();
    fs::write(
        sidecar::beside(&recording),
        format!(
            r#"format = "tickwave-annotations/1"
recording_id = "{CONTENT}"

[[annotation]]
id = "short"
start = 376800000
kind = "a"
label = "Short"

[[annotation]]
id = "long"
start = 376900000
kind = "{long}"
label = "Long"
"#
        ),
    )
    .unwrap();
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.ringed_catalogued();
    let places = |nodes: &[(String, egui::Rect)]| -> Vec<(f32, f32)> {
        ["Step through", "\u{2039}", "\u{203a}"]
            .iter()
            .map(|l| at(nodes, l))
            .map(|r| (r.left(), r.right()))
            .collect()
    };
    let (nodes, _) = capture.ringed(vec![]);
    assert_eq!(capture.navigating.stepper.kind(), (Some("a"), false));
    let short = places(&nodes);
    capture
        .capture
        .navigating
        .stepper
        .show(&capture.capture.navigating.navigation, "long");
    let (nodes, _) = capture.ringed(vec![]);
    assert_eq!(capture.navigating.stepper.kind(), (Some(long), false));
    assert_eq!(
        places(&nodes),
        short,
        "the dropdown and the steps hold their places"
    );
    at(&nodes, &format!("Step through: {long}"));
}

/// A step button the step turns off hands its focus to the kind dropdown, as the web view's:
/// › twice by its key, then ‹ to the first, where ‹ goes off.
#[test]
fn a_step_button_turned_off_hands_its_focus_to_the_dropdown() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let mut capture = Scene::open(
        fixture("identify-swd.tickwave"),
        None,
        egui::vec2(1600.0, 900.0),
    );
    capture.ringed_catalogued();
    capture.focus_on(pressed(egui::Key::Tab), "\u{203a}");
    for _ in 0..2 {
        capture.ringed(vec![pressed(egui::Key::Enter)]);
        capture.ringed(vec![]);
    }
    let (nodes, _) = capture.ringed(vec![]);
    assert_eq!(count(&nodes), "2 of 16");
    let back = pressed_with(egui::Key::Tab, egui::Modifiers::SHIFT);
    capture.focus_on(back, "\u{2039}");
    capture.ringed(vec![pressed(egui::Key::Enter)]);
    capture.ringed(vec![]);
    let (nodes, focused) = capture.ringed(vec![]);
    assert_eq!(count(&nodes), "1 of 16");
    assert_eq!(focused.as_deref(), Some("Step through"));
}

/// A decoded item an annotation of the stepper's kind names moves its place there, the kind
/// kept, as the web view's `namedSelection`: on the decoding bundle, the transfer its
/// first-read alias names, the alias's kind chosen in the dropdown.
#[test]
fn a_named_item_moves_the_steppers_place() {
    if !generated("decoding.bundle.tickwave") {
        return;
    }
    let mut capture = Scene::open(
        fixture("decoding.bundle.tickwave"),
        None,
        egui::vec2(1600.0, 900.0),
    );
    capture.state.window = Window::At(377_000_000..377_600_000);
    capture.catalogued();
    let t = Instant::now();
    let kind = loop {
        let marks = capture.navigating.navigation.marks().unwrap();
        let resolved = (marks.aliases.iter())
            .find(|(_, a)| a.id == "first-read" && a.end.is_some())
            .and_then(|(_, a)| a.kind.clone());
        if let Some(kind) = resolved
            && capture
                .navigating
                .stepper
                .ready(&capture.navigating.navigation)
        {
            break kind;
        }
        assert!(t.elapsed() < Duration::from_secs(20), "first-read resolved");
        capture.whole(vec![]);
        std::thread::sleep(Duration::from_millis(2));
    };
    // The Decoders tab says the kind too.
    capture.tabs.close();
    let nodes = capture.whole(vec![]);
    capture.click(at(&nodes, "Step through").center());
    let nodes = capture.whole(vec![]);
    // The list scrolls: its foot, where the kind is.
    capture.whole(wheel(at(&nodes, "wait").center(), egui::vec2(0.0, -900.0)));
    for _ in 0..20 {
        capture.whole(vec![]);
    }
    let nodes = capture.whole(vec![]);
    capture.click(at(&nodes, &kind).center());
    let nodes = capture.whole(vec![]);
    assert_eq!(
        capture.navigating.stepper.kind(),
        (Some(kind.as_str()), false)
    );
    assert_eq!(count(&nodes), "\u{2013} of 1");
    loop {
        let (decode, state) = capture.decoding.decode.as_mut().expect("a decode");
        if let Ok(Some(_)) = decode.select_citation(state, "wire/transfer/377095057") {
            break;
        }
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "the transfer selected"
        );
        capture.whole(vec![]);
    }
    let mut nodes = capture.whole(vec![]);
    while count(&nodes) != "1 of 1" {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "the place: {}",
            count(&nodes)
        );
        std::thread::sleep(Duration::from_millis(2));
        nodes = capture.whole(vec![]);
    }
    assert_eq!(
        capture.navigating.stepper.kind(),
        (Some(kind.as_str()), false)
    );
}

/// A decoded item selected that no annotation of the stepper's kind names takes the dropdown to
/// the item's kind, its count "–": › steps through the decode (`Decode::step`) to the next
/// transfer.
#[test]
fn a_decoded_items_kind_steps_through_the_decode() {
    if !generated("decoding.bundle.tickwave") {
        return;
    }
    let mut capture = Scene::open(
        fixture("decoding.bundle.tickwave"),
        None,
        egui::vec2(1600.0, 900.0),
    );
    capture.state.window = Window::At(377_000_000..377_600_000);
    capture.catalogued();
    let selected = |capture: &Capture| {
        let (decode, state) = capture.decoding.decode.as_ref().unwrap();
        decode.selected(state).map(|s| s.citation)
    };
    let t = Instant::now();
    loop {
        let (decode, state) = capture.decoding.decode.as_mut().expect("a decode");
        if let Ok(Some(_)) = decode.select_citation(state, "wire/transfer/377095057") {
            break;
        }
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "the transfer selected"
        );
        capture.whole(vec![]);
        std::thread::sleep(Duration::from_millis(2));
    }
    while selected(&capture).is_none() {
        assert!(t.elapsed() < Duration::from_secs(20), "the transfer shown");
        capture.whole(vec![]);
        std::thread::sleep(Duration::from_millis(2));
    }
    let nodes = capture.whole(vec![]);
    assert!(capture.navigating.stepper.kind().1, "on the item's kind");
    assert_eq!(count(&nodes), "\u{2013}");
    capture.click(at(&nodes, "\u{203a}").center());
    while selected(&capture).as_deref() == Some("wire/transfer/377095057") {
        assert!(t.elapsed() < Duration::from_secs(20), "the next transfer");
        capture.whole(vec![]);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(
        selected(&capture).as_deref(),
        Some("wire/transfer/377230978")
    );
}
