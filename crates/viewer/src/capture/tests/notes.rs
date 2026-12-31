//! The list of notes, the one that stands beside it, and that one's measure.

use super::*;

/// A pick in the list leaves it where the reader turned it: the row picked stays where it was, and
/// the first in view stays first.
#[test]
fn a_pick_in_the_list_keeps_it_where_it_is() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let size = egui::vec2(1600.0, 900.0);
    let mut scene = Scene::open(fixture("identify-swd.tickwave"), None, size);
    scene.annotations();
    // The note that stands beside the list narrows it, so that one stands already.
    scene.press_row("attach");
    let first = scene.rows_in_sight()[0].rect;
    scene.turn(first.center(), -100.0);
    let rows = |scene: &mut Scene| -> Vec<(String, egui::Rect)> {
        let t = Instant::now();
        loop {
            let rows = scene.rows_in_sight();
            let reads = |n: &Node| ["low", "high"].iter().any(|v| n.label.ends_with(v));
            if rows.iter().all(reads) {
                return rows.into_iter().map(|n| (n.label, n.rect)).collect();
            }
            assert!(t.elapsed() < HANGS, "{rows:?}");
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    let before = rows(&mut scene);
    assert!(before.len() >= 3, "{before:?}");
    scene.click(before[2].1.center());
    let picked = scene
        .navigating
        .navigation
        .selected((scene.timebase, scene.cursor_step));
    let picked = picked.map(|s| s.title.to_string()).unwrap();
    assert!(before[2].0.contains(&picked), "{picked} of {before:?}");
    assert_eq!(rows(&mut scene), before, "the list where it was");
}

/// Once the catalog is read, the count of what reading the markers left out speaks in the
/// status line, and a menu at the head of the list has each: unavailable.tickwave's three, one
/// past the length and two naming channels this version can't read; later.bundle.tickwave's
/// note of a table a later version holds.
#[test]
fn what_reading_left_out_is_counted_and_listed() {
    let cases = [
        (
            "unavailable.tickwave",
            "3 left out ▾",
            &[
                "verge/z: starts at or past the length, 100000",
                "verge/a: names channel \"V\", which this version can't read",
                "verge/b: names channel \"E\", which this version can't read",
            ][..],
        ),
        (
            "later.bundle.tickwave",
            "1 left out ▾",
            &[
                "the TOML file: \"tickwave-annotations/1.9\" is newer than this reader, \
                 which leaves out chart",
            ][..],
        ),
    ];
    for (name, count, listed) in cases {
        if !generated(name) {
            continue;
        }
        let mut capture = Scene::open(fixture(name), None, egui::vec2(1600.0, 900.0));
        capture.catalogued();
        capture.shelf.open(Some(List::Notes));
        capture.press(count);
        let labels = heard(&capture.whole(vec![]));
        let shown: Vec<&String> = (labels.iter())
            .filter(|l| listed.contains(&l.as_str()))
            .collect();
        assert_eq!(shown, listed, "{name}: {labels:?}");
    }
}

/// After a change, the catalog read again keeps the note chosen, by id, without scrolling the list
/// back to it: the list stays turned away from its row.
#[test]
fn the_list_keeps_its_scroll_through_a_reload() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut scene = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    scene.annotations();
    scene.press_row("attach");
    let shown = scene.top_row();
    let list = scene.rows_in_sight()[0].rect.center();
    scene.turn(list, -900.0);
    let away = scene.top_row();
    assert_ne!(away, shown, "turned");
    let read = scene.navigating.navigation.generation();
    let ctx = scene.ctx.clone();
    let document = scene.annotating.editing.document_mut().unwrap();
    document.reorder(&ctx, "attach", false);
    // Closing the window asks about it before it has landed.
    assert!(scene.unsaved() && scene.editing_lost(true));
    scene.landed();
    scene.until("the catalog read again", |s| {
        let navigation = &s.navigating.navigation;
        navigation.generation() > read && !navigation.reading()
    });
    for _ in 0..10 {
        scene.whole(vec![]);
    }
    let chosen = scene.navigating.navigation.selected_id();
    assert_eq!(chosen.as_deref(), Some("attach"));
    assert_eq!(scene.top_row(), away, "not scrolled back");
}

/// While the catalog is read again after a change, the list keeps the one it has. The note written
/// is chosen as the new catalog comes, and its form waits until then.
#[test]
fn the_list_keeps_its_catalog_while_it_is_read_again() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut scene = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    scene.annotations();
    let notes = scene.navigating.navigation.notes().len();
    let held = crate::testing::hold_catalog(&scene.viewer);
    scene.place_cursors([377_000_000, 377_100_000]);
    scene.press("New…");
    scene.begun();
    scene.write_in_field(HERE, "Mine");
    scene.press("Add the note");
    scene.landed();
    let chosen = |scene: &Scene| scene.navigating.navigation.selected_id();
    for _ in 0..20 {
        scene.whole(vec![]);
        assert_eq!(scene.navigating.navigation.notes().len(), notes);
        assert!(!scene.rows_in_sight().is_empty(), "its rows");
        assert!(scene.written(HERE).off);
        assert_eq!(chosen(&scene), None);
    }
    drop(held);
    scene.catalog_holds("mine");
    scene.put_away();
    assert_eq!(scene.navigating.navigation.notes().len(), notes + 1);
    assert_eq!(chosen(&scene).as_deref(), Some("mine"));
}

/// The shelf shows the annotation picked from the list: its title, its text, and its measure with
/// the reading the web's insets give for it (web/e2e/dev.spec.ts and site.spec.ts): dpidr-read's
/// rate and line-reset's duration, on identify-swd.
#[test]
fn the_shelf_shows_the_picked_annotations_text_and_measure() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let size = egui::vec2(1600.0, 900.0);
    let mut capture = Scene::open(fixture("identify-swd.tickwave"), None, size);
    capture.annotations();
    let dpidr = "A DP read of DPIDR. The probe drives the request; the target drives the \
                 acknowledge and the data, 0x6BA02477.";
    let cases = [
        (
            "dpidr-read",
            "Reading the debug port's ID register",
            Some(dpidr),
            "SWCLK 999.93 kHz mean of 45 periods",
        ),
        (
            "line-reset",
            "Line reset: SWDIO held high for 51 clocks",
            None,
            "SWCLK 54.644 µs first edge to last",
        ),
    ];
    for (id, title, text, reading) in cases {
        capture.press_row(id);
        let labels = capture.hears(reading);
        assert!(labels.iter().any(|l| l == title), "{title} in {labels:?}");
        if let Some(text) = text {
            assert!(labels.iter().any(|l| l == text), "{text} in {labels:?}");
        }
    }
}

/// A measure over a gap sets the gap aside, as the periods under Measure do: on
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
    capture.annotations();
    capture.press_row("clock");
    let reading = "A 100.0000 kHz mean of 27 periods";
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
    capture.place_cursors([span.start, span.end]);
    capture.list_cursors();
    let t = Instant::now();
    let swdio = loop {
        let swdio = capture.measures().pop().expect("SWDIO's row");
        if swdio.contains(" clock ") && !swdio.contains(WAITING) {
            break swdio;
        }
        assert!(t.elapsed() < HANGS, "{swdio}");
    };
    let (_, clock) = swdio.split_once(" clock ").expect("a clock");
    let reading = format!("SWDIO {}", clock.replacen(", ", " ", 1));
    capture.annotations();
    capture.press_row("dio");
    capture.hears(&reading);
}

/// Each kind of note has a chip, which leaves the others' rows out; the way back to all is the first.
#[test]
fn a_notes_kinds_narrow_the_list() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let mut scene = Scene::open(
        fixture("identify-swd.tickwave"),
        None,
        egui::vec2(1600.0, 900.0),
    );
    scene.annotations();
    let notes = scene.navigating.navigation.notes();
    let (all, waits) = (
        notes.len(),
        notes.iter().filter(|n| n.kind.as_deref() == Some("wait")),
    );
    let words: Vec<String> = waits.map(|n| n.words.clone()).collect();
    let n = words.len();
    assert!((4..all).contains(&n), "{n} of {all}");
    scene.press(&format!("wait{n}"));
    scene.whole(vec![]);
    let shown = scene.rows_in_sight();
    assert!(shown.len() > 3);
    for (row, words) in shown.iter().zip(&words) {
        assert!(row.label.contains(words), "{} is {words}", row.label);
    }
    scene.press(&format!("all{all}"));
    scene.whole(vec![]);
    let others = |label: &str| !words.iter().any(|w| label.contains(w));
    assert!(scene.rows_in_sight().iter().any(|row| others(&row.label)));
}

/// What `says` is in its unit without a prefix: "1.8 mA" is 0.0018.
fn quantity(says: &str) -> f64 {
    let (number, unit) = says.split_once(char::is_whitespace).unwrap();
    let scale = match unit.chars().next() {
        Some('m') => 1e-3,
        Some('µ') => 1e-6,
        _ => 1.0,
    };
    number.parse::<f64>().unwrap() * scale
}

/// The room of the small trace in the row at `row`, and what its line covers of its height where the
/// row's item starts.
fn line_at_start(out: &egui::FullOutput, row: egui::Rect) -> (egui::Rect, egui::Rangef) {
    let beside = |s: &&egui::epaint::ClippedShape| {
        row.contains_rect(s.clip_rect) && s.clip_rect.left() > row.width() / 3.0
    };
    let mut start = None;
    let mut edges = Vec::new();
    for s in out.shapes.iter().filter(beside) {
        match &s.shape {
            egui::Shape::Rect(r) if r.rect.width() < s.clip_rect.width() => {
                // The item's place is under all of the trace, what is lost of it too.
                start.get_or_insert((r.rect.left(), s.clip_rect));
            }
            egui::Shape::Mesh(m) => {
                let at = |k: u32| m.vertices[k as usize].pos;
                for t in m.indices.chunks(3) {
                    let [a, b, c] = [at(t[0]), at(t[1]), at(t[2])];
                    edges.extend([(a, b), (b, c), (c, a)]);
                }
            }
            _ => (),
        }
    }
    let (x, room) = start.expect("the item's place in its trace");
    let across = (edges.into_iter()).filter(|(a, b)| (a.x - x) * (b.x - x) < 0.0);
    let covers = across.fold(egui::Rangef::NOTHING, |r, (a, b)| {
        let y = egui::lerp(a.y..=b.y, (x - a.x) / (b.x - a.x));
        egui::Rangef::new(r.min.min(y), r.max.max(y))
    });
    (room, covers)
}

/// The small traces have the scale that the channel's own row has: the list's head says its ends
/// as the row does, their unit once, and each row's line stands as high between them as the value
/// it says, clear of the frame round it.
#[test]
fn the_small_traces_stand_on_their_channels_own_scale() {
    let mut scene = Scene::open(fixture("energy.tickwave"), None, egui::vec2(1440.0, 900.0));
    scene.annotations();
    let said = |scene: &mut Scene| scene.whole(vec![]).into_iter().map(|n| n.0);
    let palette = Palette::from_visuals(&egui::Visuals::light());
    for (channel, unit) in [("V", "V"), ("I", "A"), ("P", "W")] {
        let now = said(&mut scene).find(|l| l.starts_with("Channel: "));
        let now = now.expect("what the traces are of");
        if now != format!("Channel: {channel}") {
            // Its list opens on that one: Enter alone changes nothing.
            scene.press(&now);
            scene.whole(vec![]);
            scene.whole(vec![pressed(egui::Key::Enter)]);
            scene.choose(&now, channel);
        }
        let t = Instant::now();
        let (head, rows) = loop {
            let head = said(&mut scene).find(|l| l.contains('–') && l.ends_with(unit));
            let rows = scene.rows_in_sight();
            if let (Some(head), true) = (head, rows.iter().all(|r| r.label.ends_with(unit))) {
                break (head, rows);
            }
            assert!(t.elapsed() < HANGS, "{channel}: {rows:?}");
        };
        let of = format!("Scale of {channel}, ");
        let scale = said(&mut scene).find(|l| l.starts_with(&of)).unwrap();
        let ends = scale[of.len()..].split_once(". ").unwrap().0;
        let (lo, hi) = ends.split_once(" to ").unwrap();
        let least = lo.split_once(char::is_whitespace).unwrap().0;
        assert_eq!(head, format!("{least}–{hi}"));

        let (lo, hi) = (quantity(lo), quantity(hi));
        assert_eq!(rows.len(), 5);
        let out = scene.whole_in(&palette, vec![]);
        for row in rows {
            let (room, covers) = line_at_start(&out, row.rect);
            let room = room.shrink(1.0 + palette.line_weight / 2.0);
            let value = quantity(row.label.rsplit("  ").next().unwrap());
            let y = room.bottom() - ((value - lo) / (hi - lo)) as f32 * room.height();
            let off = (covers.center() - y).abs();
            assert!(off < 0.25, "{}: {covers:?}, not {y}", row.label);
        }
        out.drop_without_applying_deltas();
    }
}

/// In a list whose head has the channel of the small traces, what the figure beside each is stands in
/// that line, over the figures.
#[test]
fn what_the_figure_beside_a_trace_is_stands_by_its_channel() {
    for size in [egui::vec2(1440.0, 900.0), egui::vec2(640.0, 900.0)] {
        let notes = fixture("identify-swd.annotations.toml");
        let mut scene = Scene::open(fixture("identify-swd.tickwave"), Some(notes), size);
        scene.until("the view", |s| s.viewer_answered() && !s.viewer_busy());
        scene.shelf.open(Some(List::Notes));
        scene.row_that_says("  low");
        let (nodes, texts) = scene.seen();
        let chooser = nodes.iter().find(|n| n.label.starts_with("Channel: "));
        let chooser = chooser.unwrap().rect;
        let at = |says: &str| texts.iter().find(|(text, _)| text == says).unwrap().1;
        let (head, reads) = (at("as it starts"), at("low"));
        assert!(
            (head.right() - reads.right()).abs() < 1.0,
            "{head:?} {reads:?}"
        );
        assert!((head.center().y - chooser.center().y).abs() < 1.0);
        assert!(head.right() < chooser.left() && chooser.bottom() < reads.top());
    }
}
