//! The rows the shelf lies over, and what can have a row and has none.

use super::*;
use egui::vec2;

/// The button that says how many rows the shelf covers.
fn covered(scene: &mut Scene) -> Option<Node> {
    let nodes = scene.seen().0;
    nodes.into_iter().find(|n| n.label.contains(" more row"))
}

fn node(scene: &mut Scene, label: &str) -> egui::Rect {
    let nodes = scene.seen().0;
    let found = nodes.iter().find(|n| n.label == label);
    found.unwrap_or_else(|| panic!("no {label}")).rect
}

/// Opens `list` on a shelf whose top is at `y`.
fn shelf_from(scene: &mut Scene, list: List, y: f32) {
    let tall = 260.0;
    scene.tall = Some(tall);
    scene.shelf.open(Some(list));
    scene.quiet();
    scene.tall = Some(tall + node(scene, "Height of the shelf").top() - y);
    scene.quiet();
}

/// Opening the shelf leaves the rows where they stand and says how many it covers. Pressed, that
/// brings them over it, and shut, the shelf leaves nothing said.
#[test]
fn the_rows_a_shelf_covers_come_over_it_when_asked_for() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let mut scene = Scene::open(fixture("identify-swd.tickwave"), None, vec2(1440.0, 612.0));
    scene.catalogued();
    scene.quiet();
    assert!(covered(&mut scene).is_none());
    let (clock, data) = ("Height of SWCLK", "Height of SWDIO");
    let was = (node(&mut scene, clock), node(&mut scene, data));
    let half = (was.0.bottom() + was.1.bottom()) / 2.0;
    shelf_from(&mut scene, List::Notes, half);
    assert_eq!((node(&mut scene, clock), node(&mut scene, data)), was);
    let says = covered(&mut scene).expect("a row covered");
    let shelf = node(&mut scene, "Height of the shelf");
    assert!(was.1.bottom() > shelf.top(), "{:?} {shelf:?}", was.1);
    assert_eq!(says.label, "1 more row");
    scene.click(says.rect.center());
    scene.quiet();
    assert!(covered(&mut scene).is_none());
    let now = node(&mut scene, data);
    assert!(now.bottom() <= shelf.top() + 1.0, "{now:?} {shelf:?}");
    scene.press("Shut the list");
    scene.quiet();
    assert!(covered(&mut scene).is_none());
    assert_eq!((node(&mut scene, clock), node(&mut scene, data)), was);
}

/// Once there are A and B, a list can be kept to what lies between them: here a note, or none.
#[test]
fn a_list_is_kept_to_what_lies_from_a_to_b() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, mut scene) = super::right_click::decoded();
    scene.shelf.open(Some(List::Notes));
    scene.quiet();
    assert_eq!(scene.rows_in_sight().len(), 1);
    let spans = "Other spans";
    assert!(!scene.seen().0.iter().any(|n| n.label == spans));
    scene.place_cursors([377_120_000, 377_130_000]);
    scene.quiet();
    scene.press(spans);
    scene.press("from A to B");
    scene.quiet();
    assert_eq!(scene.rows_in_sight().len(), 0, "past the note");
    scene.place_cursors([377_130_000, 377_115_000]);
    scene.quiet();
    assert_eq!(scene.rows_in_sight().len(), 1, "over its end");
}

/// An item picked in the list has its row come over the shelf that covers it, and one after it on the
/// same row moves nothing.
#[test]
fn an_item_picked_in_the_list_has_its_row_come_over_the_shelf() {
    let (_dir, mut scene) = super::right_click::decoded();
    scene.size.y = 858.0;
    let decoded = &mut scene.decoding.decode.as_mut().unwrap().1;
    decoded.open(Some(vec!["wire".to_owned()]));
    scene.quiet();
    let on = scene.on_track("SWD").y;
    shelf_from(&mut scene, List::Decoder("wire".to_owned()), on);
    while scene.rows_in_sight().len() < 5 {
        scene.quiet();
    }
    let shelf = node(&mut scene, "Height of the shelf").top();
    let clock = node(&mut scene, "Height of SWCLK");
    let row = |scene: &Scene| {
        let row = scene.decoding.decode.as_ref().unwrap().1.chosen.row;
        row.map(|row| row.at)
    };
    assert_eq!(row(&scene), None);
    let rows = scene.rows_in_sight();
    scene.click(rows[1].rect.center());
    scene.quiet();
    let at = row(&scene).expect("its row");
    assert!(at.max <= shelf + 1.0 && at.min > 0.0, "{at:?} over {shelf}");
    let moved = node(&mut scene, "Height of SWCLK");
    assert!(moved.top() < clock.top(), "{moved:?} was {clock:?}");
    let rows = scene.rows_in_sight();
    scene.click(rows[3].rect.center());
    scene.quiet();
    assert_eq!(row(&scene), Some(at));
    assert_eq!(node(&mut scene, "Height of SWCLK"), moved);
}

/// An item cited as its recording opens has its row over the shelf, which grows as the item is read.
#[test]
fn an_item_cited_has_its_row_over_the_shelf() {
    let (dir, _) = super::right_click::decoded();
    let sidecar = dir.path().join("swd.annotations.toml");
    let recording = fixture("identify-swd.tickwave");
    let mut scene = Scene::open(recording, Some(sidecar), vec2(1440.0, 520.0));
    jump(&mut scene, "wire/transfer/377095057", None);
    scene.until("the item", |s| s.shelf.shows());
    scene.catalogued();
    scene.quiet();
    let shelf = node(&mut scene, "Height of the shelf").top();
    let state = &scene.decoding.decode.as_ref().unwrap().1;
    let at = state.chosen.row.expect("its row").at;
    assert!(at.max <= shelf + 1.0, "{at:?} over {shelf}");
}

/// An item clicked on the plot where the shelf then opens over it has its row over the shelf, and one
/// clicked higher up stays under the pointer.
#[test]
fn an_item_clicked_where_the_shelf_opens_has_its_row_over_it() {
    let (dir, _) = super::right_click::decoded();
    let sidecar = dir.path().join("swd.annotations.toml");
    let shown = |height: f32| {
        let (recording, size) = (fixture("identify-swd.tickwave"), vec2(1440.0, height));
        let mut scene = Scene::open(recording, Some(sidecar.clone()), size);
        scene.state.window = Window::At(377_100_000..377_135_000);
        scene.catalogued();
        scene.quiet();
        let at = scene.on_track("SWD");
        (scene, at)
    };
    let stands = |scene: &mut Scene, at| {
        scene.click(at);
        scene.until("the item stands", |s| s.item().is_some() && s.shelf.shows());
        scene.quiet();
        node(scene, "Height of the shelf").top()
    };
    let (tall, mut short) = (900.0, 900.0);
    let (mut scene, at) = shown(tall);
    let mut shelf = stands(&mut scene, at);
    while shelf >= at.y {
        short -= 4.0;
        scene.size.y = short;
        scene.quiet();
        shelf = node(&mut scene, "Height of the shelf").top();
    }
    for (height, moves) in [(short, true), (tall, false)] {
        let (mut scene, at) = shown(height);
        let shelf = stands(&mut scene, at);
        assert_eq!(at.y > shelf, moves, "{at:?} {shelf}");
        let state = &scene.decoding.decode.as_ref().unwrap().1;
        let row = state.chosen.row.expect("its row").at;
        assert!(
            row.max <= shelf + 1.0 && row.min > 0.0,
            "{row:?} over {shelf}"
        );
        let now = scene.on_track("SWD");
        assert_eq!(now != at, moves, "{now:?} was {at:?}");
    }
}

/// `+ Row` has the channels that have none, by name, and brings back the one pressed.
#[test]
fn a_hidden_channel_comes_back_from_the_rows_end() {
    let mut scene = Scene::open(fixture("identify-swd.tickwave"), None, vec2(1440.0, 900.0));
    scene.quiet();
    let had = |scene: &mut Scene| {
        let shut = scene.whole(vec![]);
        scene.press("+ Row");
        let open = scene.whole(vec![]);
        let new = |n: &&(String, egui::Rect)| n.0.ends_with(", hidden now") && !shut.contains(n);
        open.iter().filter(new).cloned().collect::<Vec<_>>()
    };
    assert_eq!(had(&mut scene), [], "both have a row");
    scene.whole(vec![pressed(egui::Key::Escape)]);
    let channel = scene
        .channels
        .iter()
        .position(|c| c.name == "SWDIO")
        .unwrap();
    scene.rows.set(channel, false);
    scene.quiet();
    let offered = had(&mut scene);
    let [(name, at)] = &offered[..] else {
        panic!("{offered:?}")
    };
    assert_eq!(name, "SWDIO, hidden now");
    assert!(!scene.rows.shows(channel));
    scene.click(at.center());
    assert!(scene.rows.shows(channel));
    scene.quiet();
    assert!(node(&mut scene, "Height of SWDIO").height() >= 0.0);
}

/// With no row left, `+ Row` stands where the rows were, and what it lists brings them all back.
#[test]
fn with_no_row_left_they_all_come_back_at_once() {
    let mut scene = Scene::open(fixture("identify-swd.tickwave"), None, vec2(1440.0, 900.0));
    scene.quiet();
    for channel in 0..2 {
        scene.rows.set(channel, false);
    }
    scene.press("+ Row");
    scene.press("All 2 hidden channels");
    assert!((0..2).all(|channel| scene.rows.shows(channel)));
}

/// The foot says one note as one, in the room that more of them take.
#[test]
fn the_foot_says_a_single_note_as_one() {
    let with = |notes: u32| {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("capture.tickwave");
        std::fs::copy(fixture("identify-swd.tickwave"), &recording).unwrap();
        let head = format!("format = \"tickwave-annotations/1\"\nrecording_id = \"{CONTENT}\"\n");
        let note = |n| format!("[[annotation]]\nid = \"n{n}\"\nstart = {n}\n");
        let all: String = (1..=notes).map(note).collect();
        std::fs::write(sidecar::beside(&recording), head + &all).unwrap();
        let mut scene = Scene::open(recording, None, vec2(1440.0, 900.0));
        scene.catalogued();
        scene.quiet();
        let nodes = scene.seen().0;
        let entry = (nodes.iter()).find(|n| {
            n.label.starts_with(|c: char| c.is_ascii_digit()) && n.label.contains(" note")
        });
        let entry = entry.expect("an entry for the notes");
        (entry.label.clone(), entry.rect)
    };
    let (one, two) = (with(1), with(2));
    assert_eq!([&*one.0, &*two.0], ["1 note", "2 notes"]);
    assert_eq!(one.1, two.1);
}

/// Merged from a probe at 96 MHz and an analyser at 100 MHz, a recording ticks at 2.4 GHz. A note's time
/// reads to the analyser's 10 ns, as on its card, and so does a time typed.
#[test]
fn a_time_in_a_list_has_no_digit_finer_than_any_source() {
    use escapement_tickwave_format::encode::{Options, encode};
    use escapement_tickwave_format::model::{
        Channel, ChannelData, Digital, Kept, Recording, Shaping, Source, SourceFormat,
    };
    let mhz = |f: u64| Ratio::integer(f * 1_000_000).unwrap();
    let wire = |(source, m): (u32, i64)| Channel {
        name: format!("D{source}"),
        source_name: format!("D{source}"),
        source,
        data: ChannelData::Digital(Digital {
            initial: false,
            end: 12_000_000 / m,
            count: 1,
            edges: Box::new([1_000].into_iter()),
            gaps: vec![],
        }),
        shaping: Shaping::default().with_kept(Some(Kept {
            from: 0,
            to: 12_000_000 / m,
        })),
    };
    let source = |f| Source::new(SourceFormat::Other("test".into()), mhz(f));
    let recording = Recording {
        timebase: mhz(2_400),
        length: 12_000_000,
        channels: [(0, 25), (1, 24)].map(wire).into(),
        derived: vec![],
        sources: vec![source(96), source(100)],
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("two.tickwave");
    std::fs::write(&path, encode(recording, &Options::default()).unwrap()).unwrap();
    let id = Capture::open(&context(), path.clone(), None).unwrap();
    let id = id.viewer.recording(|r| r.content_id().unwrap().to_string());
    // The note is at 1.5565208 ms.
    let note = format!(
        "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\
         [[annotation]]\nid = \"n\"\nstart = 3735650\n"
    );
    let sidecar = dir.path().join("two.annotations.toml");
    std::fs::write(&sidecar, note).unwrap();
    let mut scene = Scene::open(path, Some(sidecar), vec2(1440.0, 900.0));
    scene.annotations();
    scene.quiet();
    assert_eq!(scene.top_row()[0], "1.55652 ms");
    scene.whole(vec![egui::Event::Text("/".into())]);
    scene.whole(vec![]);
    scene.whole(vec![egui::Event::Text("1.55652083 ms".into())]);
    scene.until("found", |s| s.shelf.opened() == Some(&List::Find));
    scene.quiet();
    assert_eq!(scene.top_row()[0], "1.55652 ms");
}
