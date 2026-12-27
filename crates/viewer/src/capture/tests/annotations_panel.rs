//! The Annotations panel: its list, the annotation it shows, and that one's measure.

use super::*;

/// A pick in the Annotations panel leaves its list where the reader turned it: the row picked
/// stays where it was, and the first in view stays first.
#[test]
fn a_pick_in_the_panel_keeps_its_list_where_it_is() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let size = egui::vec2(1600.0, 900.0);
    let mut capture = Scene::open(fixture("identify-swd.tickwave"), None, size);
    capture.catalogued();
    capture.tabs.show(Tab::Annotations);
    // The panel's rows in view, top first: the buttons under its search field.
    let rows = |capture: &mut Scene| {
        use egui::accesskit::Role;
        let nodes = capture.seen().0;
        let in_panel = |n: &&Node| n.rect.left() > 800.0;
        let search = (nodes.iter())
            .filter(|n| n.role == Role::TextInput)
            .filter(in_panel)
            .max_by(|a, b| a.rect.top().total_cmp(&b.rect.top()))
            .expect("the panel's search")
            .rect;
        let mut rows: Vec<(String, egui::Rect)> = (nodes.iter())
            .filter(|n| n.role == Role::Button && !n.label.is_empty())
            .filter(in_panel)
            .filter(|n| n.rect.top() > search.bottom() && n.rect.bottom() <= size.y)
            .map(|n| (n.label.clone(), n.rect))
            .collect();
        rows.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
        rows
    };
    capture.turn(egui::pos2(1200.0, 500.0), -100.0);
    let before = rows(&mut capture);
    assert!(before.len() >= 3, "{before:?}");
    capture.click(before[2].1.center());
    let tick = (capture.timebase, capture.cursor_step);
    let picked = capture.navigating.navigation.selected(tick);
    let picked = picked.map(|s| s.title.to_string());
    assert_eq!(picked.as_ref(), Some(&before[2].0), "picked");
    let after = rows(&mut capture);
    assert_eq!(after[..3], before[..3], "the list where it was");
}

/// Once the catalog is read, the count of what reading the markers left out speaks in the
/// status line, and the list heads the Annotations panel: unavailable.tickwave's three, one
/// past the length and two naming channels this version can't read; later.bundle.tickwave's
/// note of a table a later version holds.
#[test]
fn what_reading_left_out_is_counted_and_listed() {
    let cases = [
        (
            "unavailable.tickwave",
            "3 left out of the annotations",
            &[
                "verge/z: starts at or past the length, 100000",
                "verge/a: names channel \"V\", which this version can't read",
                "verge/b: names channel \"E\", which this version can't read",
            ][..],
        ),
        (
            "later.bundle.tickwave",
            "1 left out of the annotations",
            &[
                "the TOML file: \"tickwave-annotations/1.9\" is newer than this reader, \
                 which leaves out chart",
            ][..],
        ),
    ];
    for (name, line, listed) in cases {
        if !generated(name) {
            continue;
        }
        let mut capture = Scene::open(fixture(name), None, egui::vec2(1600.0, 900.0));
        assert_eq!(
            capture.navigating.left_out_line(),
            None,
            "{name} before the catalog"
        );
        capture.catalogued();
        assert_eq!(
            capture.navigating.left_out_line().as_deref(),
            Some(line),
            "{name}"
        );
        capture.tabs.show(Tab::Annotations);
        capture.whole(vec![]);
        let labels = heard(&capture.whole(vec![]));
        let head = labels.iter().position(|l| *l == format!("{line}:"));
        let head = head.unwrap_or_else(|| panic!("{name}: no head in {labels:?}"));
        let shown: Vec<&String> = (labels.iter())
            .filter(|l| listed.contains(&l.as_str()))
            .collect();
        assert_eq!(shown, listed, "{name}: {labels:?}");
        let search = labels.iter().position(|l| l == "Search or enter an ID");
        assert!(
            search.is_none_or(|s| s > head),
            "{name}: the list heads the panel"
        );
    }
}

/// After a change, the catalog read again keeps the Annotations panel's selection, by id,
/// without scrolling its list back to it: the list stays turned away from the selected row.
#[test]
fn the_annotations_panel_keeps_its_scroll_through_a_reload() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let size = egui::vec2(1600.0, 900.0);
    let mut capture = Scene::open(recording, None, size);
    capture.catalogued();
    capture.tabs.show(Tab::Annotations);
    capture.until("the sidecar read", |c| {
        c.annotating.editing.document().is_some()
    });
    capture.navigating.navigation.select_id("first-wait");
    // The panel's first row in view: the topmost button under its search field.
    let first = |capture: &mut Scene| {
        use egui::accesskit::Role;
        let nodes = capture.seen().0;
        let in_panel = |n: &&Node| n.rect.left() > 800.0;
        let search = (nodes.iter())
            .filter(|n| n.role == Role::TextInput)
            .filter(in_panel)
            .max_by(|a, b| a.rect.top().total_cmp(&b.rect.top()))
            .expect("the panel's search")
            .rect;
        (nodes.iter())
            .filter(|n| n.role == Role::Button && !n.label.is_empty())
            .filter(in_panel)
            .filter(|n| n.rect.top() > search.bottom())
            .min_by(|a, b| a.rect.top().total_cmp(&b.rect.top()))
            .map(|n| (n.label.clone(), n.says.clone()))
    };
    let shown = first(&mut capture);
    // The panel's list turned well away from the selected row.
    let list = egui::pos2(1200.0, 500.0);
    for _ in 0..4 {
        capture.turn(list, -400.0);
    }
    let away = first(&mut capture);
    assert_ne!(away, shown, "turned");
    let read = capture.navigating.navigation.generation();
    let ctx = capture.ctx.clone();
    let document = capture.annotating.editing.document_mut().unwrap();
    document.reorder(&ctx, "attach", false);
    capture.landed();
    capture.until("the catalog read again", |c| {
        c.navigating.navigation.generation() > read
    });
    for _ in 0..10 {
        capture.whole(vec![]);
    }
    assert_eq!(
        capture.navigating.navigation.selected_id().as_deref(),
        Some("first-wait")
    );
    assert_eq!(first(&mut capture), away, "not scrolled back");
}

/// While the catalog is read again after a change, the Annotations panel keeps the one it
/// has. The one written is chosen as the new catalog swaps in, and its part says until then that
/// it's read.
#[test]
fn the_annotations_panel_keeps_its_catalog_while_it_is_read_again() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.state.window = Window::At(376_990_000..377_110_000);
    capture.catalogued();
    capture.tabs.show(Tab::Annotations);
    capture.navigating.navigation.select_id("attach");
    let title = "Attaching: line reset, select, line reset, then the first read";
    let shown = |capture: &mut Scene| {
        let labels = heard(&capture.whole(vec![]));
        assert!(
            !labels.iter().any(|l| l == "Reading annotations…"),
            "{labels:?}"
        );
        labels.iter().filter(|l| *l == title).count()
    };
    let rows = shown(&mut capture);
    assert!(rows >= 2, "the row and the details");
    capture.annotations();
    let held = annotation_edit::tests::hold_catalog(&capture.viewer);
    capture.state.selection = Some(377_000_000..377_100_000);
    capture.press("New…");
    capture.press("Add");
    capture.landed();
    capture.press("Done");
    let chosen = |capture: &Capture| capture.navigating.navigation.selected_id();
    for _ in 0..20 {
        let says = heard(&capture.whole(vec![]));
        assert_eq!(says.iter().filter(|l| *l == title).count(), 1, "its row");
        assert!(
            says.iter().any(|l| l == navigation::READING),
            "the new one's part"
        );
        assert_eq!(chosen(&capture), None);
    }
    drop(held);
    capture.catalog_holds("annotation");
    assert_eq!(chosen(&capture).as_deref(), Some("annotation"));
    capture.press_row("attach");
    assert_eq!(shown(&mut capture), rows);
}

/// The Annotations panel shows the annotation picked from its list: its title, its text, and
/// its measure with the reading the web's insets give for it (web/e2e/dev.spec.ts and
/// site.spec.ts): dpidr-read's rate and line-reset's duration, on identify-swd.
#[test]
fn the_panel_shows_the_picked_annotations_text_and_measure() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let size = egui::vec2(1600.0, 900.0);
    let mut capture = Scene::open(fixture("identify-swd.tickwave"), None, size);
    capture.catalogued();
    capture.tabs.show(Tab::Annotations);
    capture.whole(vec![]);
    let dpidr = "A DP read of DPIDR. The probe drives the request; the target drives the \
                 acknowledge and the data, 0x6BA02477.";
    let cases = [
        (
            "dpidr-read",
            "Reading the debug port's ID register",
            Some(dpidr),
            "rate of SWCLK: 999.93 kHz mean of 45 periods",
        ),
        (
            "line-reset",
            "Line reset: SWDIO held high for 51 clocks",
            None,
            "duration of SWCLK: 54.644 µs first edge to last",
        ),
    ];
    let select_all = pressed_with(egui::Key::A, egui::Modifiers::COMMAND);
    for (id, title, text, reading) in cases {
        // The search field, left of Go: the id typed there leaves the row first in the list.
        let nodes = capture.whole(vec![]);
        let go = at(&nodes, "Go");
        capture.click(egui::pos2(go.left() - 40.0, go.center().y));
        capture.whole(vec![select_all.clone()]);
        capture.whole(vec![egui::Event::Text(id.into())]);
        let nodes = capture.whole(vec![]);
        let row = (nodes.iter())
            .filter(|(l, r)| l == title && r.bottom() <= size.y)
            .min_by(|a, b| a.1.left().total_cmp(&b.1.left()))
            .map(|(_, r)| r.center())
            .unwrap_or_else(|| panic!("no row {title} in {nodes:?}"));
        capture.click(row);
        let labels = capture.hears(reading);
        assert_eq!(
            labels.iter().filter(|l| *l == title).count(),
            2,
            "row and title"
        );
        if let Some(text) = text {
            assert!(labels.iter().any(|l| l == text), "{text} in {labels:?}");
        }
    }
}

/// A measure over a gap sets the gap aside, as the Measurements panel's periods do: on
/// middle-gap.tickwave, A's rate from 500 µs to 900 µs, 59 edges and a gap, reads the clock
/// `a_gap_in_the_span_is_said` gives the same span.
#[test]
fn a_measure_over_a_gap_sets_the_gap_aside() {
    let ctx = context();
    let bare = Capture::open(&ctx, fixture("middle-gap.tickwave"), None).unwrap();
    let id = bare.viewer.recording(|r| r.content_id()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let recording = dir.path().join("capture.tickwave");
    fs::copy(fixture("middle-gap.tickwave"), &recording).unwrap();
    fs::write(
        sidecar::beside(&recording),
        format!(
            r#"format = "tickwave-annotations/1"
recording_id = "{id}"

[[annotation]]
id = "clock"
start = 500000
end = 900000
label = "A's clock"
measure = {{ channel = "A", what = "rate" }}
"#
        ),
    )
    .unwrap();
    let mut capture = Scene::new(&ctx, recording, None, egui::vec2(1600.0, 900.0));
    assert_eq!(capture.failure(), None);
    capture.catalogued();
    capture.tabs.show(Tab::Annotations);
    capture.navigating.navigation.select_id("clock");
    let reading = "rate of A: 100.0000 kHz mean of 27 periods";
    capture.hears(reading);
}

/// A measure takes its rising edges from the channel's level at the span's start. SWDIO's
/// edges are irregular, so its rising edges' periods are not its falling edges': a rate of
/// SWDIO over dpidr-read's span reads the clock the cursor readout gives SWDIO between cursors
/// at the span's ends.
#[test]
fn a_measure_reads_its_rising_edges_from_the_level_at_its_start() {
    let span = 377_094_557..377_140_560;
    let dir = tempfile::tempdir().unwrap();
    let recording = dir.path().join("capture.tickwave");
    fs::copy(fixture("identify-swd.tickwave"), &recording).unwrap();
    fs::write(
        sidecar::beside(&recording),
        format!(
            r#"format = "tickwave-annotations/1"
recording_id = "{CONTENT}"

[[annotation]]
id = "dio"
start = {}
end = {}
label = "SWDIO's edges"
measure = {{ channel = "SWDIO", what = "rate" }}
"#,
            span.start, span.end
        ),
    )
    .unwrap();
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.tabs.show(Tab::Measure);
    capture.cursors.place_at(span.start);
    capture.cursors.place_at(span.end);
    let lines = capture.settled();
    let swdio = (lines.iter())
        .find(|l| l.starts_with("SWDIO from A to B"))
        .unwrap_or_else(|| panic!("no SWDIO periods in {lines:?}"));
    let (_, clock) = swdio.split_once(" clock ").expect("a clock");
    let reading = format!("rate of SWDIO: {}", clock.replace('\u{a0}', " "));
    capture.tabs.open = None;
    capture.catalogued();
    capture.tabs.show(Tab::Annotations);
    capture.navigating.navigation.select_id("dio");
    capture.hears(&reading);
}
