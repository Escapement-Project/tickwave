//! What the capture says it shows, to a program that asks: each thing said, as the reader has it.

use std::time::SystemTime;

use escapement_tickwave_format::edit::{Fields, Op};
use escapement_tickwave_format::times::Time;
use escapement_tickwave_format::writer::generator_file;
use escapement_tickwave_viewing::{At, Viewing};
use serde_json::json;

use super::*;

fn viewing(scene: &Scene) -> Viewing {
    scene.showing(SystemTime::now(), None, false).viewing()
}

/// Its tick and its time.
fn said(at: &At) -> (i64, String) {
    (at.tick, at.time.clone())
}

fn time(tick: i64, time: &str) -> (i64, String) {
    (tick, time.to_owned())
}

/// testdata/decoders/uart.tickwave in a folder of its own, its sidecar with two notes and a
/// decoder that reads TX at 115,200 baud.
fn uart() -> (tempfile::TempDir, Scene) {
    let dir = tempfile::tempdir().unwrap();
    let recording = dir.path().join("uart.tickwave");
    let kept = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../testdata/decoders/uart.tickwave"
    );
    fs::copy(kept, &recording).unwrap();
    let id = "blake3:489cbd8318126d5ddd84b07b238e00850ad88899ff18fb5f0b9dd188968dc5d9";
    let text = format!(
        "format = \"tickwave-annotations/1.1\"\nrecording_id = \"{id}\"\n\n\
         [[annotation]]\nid = \"kept\"\nstart = 10\n\n\
         [[annotation]]\nid = \"changed\"\nstart = 20\n\n\
         [[decode]]\nid = \"tx\"\ndecoder = \"uart\"\nversion = 1\ninputs = {{ line = \"TX\" }}\n\
         settings = {{ baud = 115200 }}\n"
    );
    fs::write(sidecar::beside(&recording), text).unwrap();
    let scene = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    (dir, scene)
}

/// `op` on the sidecar's document, read first where it isn't, and landed.
fn edit(scene: &mut Scene, op: Op) {
    let idle = |s: &Scene| s.document().is_some_and(|d| d.idle());
    let ctx = scene.ctx.clone();
    if !scene.capture.edit(&ctx, op.clone()) {
        scene.until("the document", idle);
        assert!(scene.capture.edit(&ctx, op), "applied");
    }
    scene.until("the change", idle);
}

#[test]
fn the_recording_is_told_by_its_path_and_its_content_id() {
    let (dir, scene) = uart();
    let recording = viewing(&scene).recording;
    assert_eq!(recording.name, "uart.tickwave");
    let path = dir.path().join("uart.tickwave");
    assert_eq!(recording.path.as_deref(), path.to_str());
    assert_eq!(
        recording.id.as_deref(),
        Some("blake3:489cbd8318126d5ddd84b07b238e00850ad88899ff18fb5f0b9dd188968dc5d9")
    );
    assert!(recording.saved);
    assert_eq!(recording.from, None);
    assert!(recording.made_of.is_empty());
}

#[test]
fn the_window_is_the_one_on_screen() {
    let (_dir, mut scene) = uart();
    let window = viewing(&scene).window;
    assert_eq!(said(&window.start), time(0, "0 ns"));
    assert_eq!(said(&window.end), time(24_329_862, "24.329862 ms"));
    scene.state.window = Window::At(2_100_000..3_400_000);
    let window = viewing(&scene).window;
    assert_eq!(said(&window.start), time(2_100_000, "2.100000 ms"));
    assert_eq!(said(&window.end), time(3_400_000, "3.400000 ms"));
    assert_eq!(said(&window.length), time(1_300_000, "1.300000 ms"));
    scene.state.window = Window::Follow { span: 1_000 };
    assert_eq!(viewing(&scene).window.start.tick, 24_328_862);
}

#[test]
fn a_to_b_is_given_as_the_selection_and_none_is_none() {
    let (_dir, mut scene) = uart();
    let shown = viewing(&scene);
    assert_eq!((shown.selection.as_ref(), shown.selected()), (None, false));
    scene.place_cursors([1_000, 3_500]);
    let shown = viewing(&scene);
    assert!(shown.selected());
    let selection = shown.selection.unwrap();
    assert_eq!(said(&selection.start), time(1_000, "1.000 µs"));
    assert_eq!(said(&selection.end), time(3_500, "3.500 µs"));
    assert_eq!(said(&selection.length), time(2_500, "2.500 µs"));
}

#[test]
fn the_cursors_are_where_they_stand() {
    let (_dir, mut scene) = uart();
    let cursors = viewing(&scene).cursors;
    assert_eq!((cursors.a, cursors.b), (None, None));
    scene.cursors.place_at(1_234);
    let cursors = viewing(&scene).cursors;
    assert_eq!(cursors.a.as_ref().map(said), Some(time(1_234, "1.234 µs")));
    assert_eq!(cursors.b, None);
    scene.cursors.place_at(5);
    let cursors = viewing(&scene).cursors;
    assert_eq!(cursors.b.as_ref().map(said), Some(time(5, "5 ns")));
}

/// The rows as the reader has them: in their order, without one hidden.
#[test]
fn the_channels_are_the_rows_from_the_top() {
    let names = |scene: &Scene| -> Vec<String> {
        let channels = viewing(scene).channels;
        assert!(channels.iter().all(|c| c.shown_as.is_none()));
        channels.into_iter().map(|c| c.name).collect()
    };
    let (_dir, mut scene) = uart();
    assert_eq!(names(&scene), ["TX", "RX"]);
    scene.rows.order.reverse();
    assert_eq!(names(&scene), ["RX", "TX"]);
    let tx = scene.channels.iter().position(|c| c.name == "TX").unwrap();
    scene.rows.lanes.retain(|&c| c != tx);
    assert_eq!(names(&scene), ["RX"]);
}

/// An item selected, by its citation and the words it shows; and still selected, by its citation,
/// where the window has left it.
#[test]
fn a_decoded_item_selected_is_cited_with_its_label() {
    let (_dir, mut scene) = uart();
    scene.state.window = Window::At(500_000..900_000);
    let t = Instant::now();
    let item = loop {
        assert!(t.elapsed() < Duration::from_secs(20), "an item selected");
        scene.whole(vec![]);
        let shown = viewing(&scene);
        if let Some(item) = shown.item.clone().filter(|item| item.label.is_some()) {
            assert!(shown.selected());
            break item;
        }
        assert!(shown.item.is_none() || shown.selected());
        let (decode, state) = scene.decoding.decode.as_mut().unwrap();
        if state.chosen.selected.is_none() {
            let _ = decode.select_citation(state, "tx/byte/655383");
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    assert_eq!(item.citation.as_deref(), Some("tx/byte/655383"));
    assert_eq!(item.label.as_deref(), Some("0x73 's'"));
    assert_eq!(
        item.start.as_ref().map(said),
        Some(time(655_383, "655.383 µs"))
    );
    assert_eq!(
        item.end.as_ref().map(said),
        Some(time(742_188, "742.188 µs"))
    );
}

/// A setting the reader changed and hasn't saved is in the tables a command takes, and told from
/// the one the sidecar has. Saved, it's told as saved.
#[test]
fn a_decoders_unsaved_setting_is_told_from_the_saved_one() {
    let (_dir, mut scene) = uart();
    let shown = viewing(&scene);
    assert_eq!(shown.decoders.len(), 1);
    let decoder = &shown.decoders[0];
    assert_eq!((&*decoder.id, &*decoder.decoder), ("tx", "uart"));
    assert!(decoder.saved && decoder.changed.is_empty());
    assert!(shown.recipe.unwrap().contains("baud = 115200"));

    // Its name in the column, over its entry in the foot, which has the same.
    let named = |said: &[String]| said.iter().filter(|l| *l == "UART").count();
    scene.heard_until("bound", |said| named(said) == 2);
    let named = scene.whole(vec![]).into_iter().filter(|n| n.0 == "UART");
    let name = named.min_by(|a, b| a.1.top().total_cmp(&b.1.top()));
    scene.click(name.unwrap().1.center());
    scene.heard_until("the dialog", |said| said.iter().any(|l| l == "Baud rate"));
    scene.retype("Baud rate", "57600");
    scene.press("Save");
    scene.until("the change", |s| s.unsaved());
    let shown = viewing(&scene);
    let decoder = &shown.decoders[0];
    assert!(!decoder.saved);
    let keys: Vec<&String> = decoder.changed.keys().collect();
    assert_eq!(keys, ["settings.baud"]);
    let baud = &decoder.changed["settings.baud"];
    assert_eq!(
        (baud.shown.clone(), baud.saved.clone()),
        (Some(json!(57600)), Some(json!(115200)))
    );
    let recipe = shown.recipe.unwrap();
    assert!(recipe.contains("baud = 57600"), "{recipe}");
    // The tables are a recipe a command takes, and what the decode runs.
    let tables = annotations::recipe(&recipe).unwrap();
    let (decode, _) = scene.decoding.decode.as_ref().unwrap();
    assert_eq!(tables, decode.recipe().to_tables());

    save(&mut scene);
    let decoder = &viewing(&scene).decoders[0];
    assert!(decoder.saved && decoder.changed.is_empty(), "{decoder:?}");
}

/// The document saved to its file, by the editor's Save.
fn save(scene: &mut Scene) {
    scene.annotations();
    scene.press("Save");
    scene.until("the save", |s| !s.unsaved());
}

/// A decoder the reader added isn't in the sidecar at all, which is told from one it has otherwise.
#[test]
fn a_decoder_added_is_unsaved_with_nothing_changed() {
    let (_dir, recording) = identify_copy(false);
    let mut scene = Scene::open(recording, None, egui::vec2(1400.0, 900.0));
    assert_eq!(viewing(&scene).decoders, []);
    assert_eq!(viewing(&scene).recipe, None);
    scene.add_swd();
    scene.until("the change", |s| s.unsaved());
    let shown = viewing(&scene);
    assert_eq!(shown.decoders.len(), 1);
    assert!(!shown.decoders[0].saved && shown.decoders[0].changed.is_empty());
}

/// A decoder that doesn't run says why, and keeps its place in the tables.
#[test]
fn a_decoder_left_out_says_why() {
    let (_dir, recording) = identify_copy(false);
    let text = format!(
        "format = \"tickwave-annotations/1.1\"\nrecording_id = \"{CONTENT}\"\n\
         [[decode]]\nid = \"swo\"\ndecoder = \"itm\"\nversion = 3\n\
         inputs = {{ line = \"SWDIO\" }}\n"
    );
    fs::write(sidecar::beside(&recording), text).unwrap();
    let mut scene = Scene::open(recording, None, egui::vec2(1400.0, 900.0));
    scene.until("bound", |s| {
        viewing(s).decoders.iter().any(|d| d.stopped.is_some())
    });
    let shown = viewing(&scene);
    let why = shown.decoders[0].stopped.as_deref().unwrap();
    assert!(why.contains("no decoder itm"), "{why}");
    assert!(shown.recipe.unwrap().contains("itm"));
}

/// Notes added and changed since the last save are counted, and those removed.
#[test]
fn the_notes_not_saved_are_counted() {
    let (_dir, mut scene) = uart();
    let counts = |scene: &Scene| {
        let shown = viewing(scene);
        (shown.unsaved_notes, shown.removed_notes)
    };
    assert_eq!(counts(&scene), (0, 0));
    let fields = |id: &str, start| Fields {
        id: Some(id.into()),
        start: Some(Time::Ticks(start)),
        ..Fields::default()
    };
    let insert = |index, id: &str| Op::Insert {
        index,
        fields: fields(id, 30),
    };
    edit(&mut scene, insert(0, "added"));
    assert_eq!(counts(&scene), (1, 0));
    edit(
        &mut scene,
        Op::Change {
            index: 2,
            fields: fields("changed", 25),
            remove: vec![],
        },
    );
    assert_eq!(counts(&scene), (2, 0));
    edit(&mut scene, Op::Remove { index: 1 });
    assert_eq!(counts(&scene), (2, 1));
    save(&mut scene);
    assert_eq!(counts(&scene), (0, 0));
}

/// An agent's note goes with the bin on its card once the reader has said so, and is counted until
/// Save takes it out of the agent's file. A program's has no bin.
#[test]
fn an_agents_note_is_taken_out_on_its_card() {
    let (dir, recording) = identify_copy(false);
    let text = format!(
        "format = \"tickwave-annotations/1\"\nrecording_id = \"{CONTENT}\"\n\
         include = [\"identify-swd.agent.jsonl\", \"identify-swd.events.jsonl\"]\n"
    );
    fs::write(sidecar::beside(&recording), text).unwrap();
    let of = |source: &str, ids: &[&str]| {
        let line = |id: &&str| format!("{{\"id\":\"{id}\",\"start\":377200000}}");
        let lines: Vec<String> = ids.iter().map(line).collect();
        generator_file(source, None, CONTENT.parse().unwrap(), &lines)
    };
    let agent = dir.path().join("identify-swd.agent.jsonl");
    fs::write(&agent, of("agent", &["one", "two"])).unwrap();
    let events = dir.path().join("identify-swd.events.jsonl");
    fs::write(events, of("events", &["ready"])).unwrap();
    let mut scene = Scene::open(recording, None, egui::vec2(1400.0, 900.0));
    scene.annotations();
    scene.press_row("events/ready");
    scene.quiet();
    assert!(scene.says("Note") && !scene.says("Remove the note"));

    scene.press_row("agent/one");
    scene.quiet();
    scene.press("Remove the note");
    scene.press("Remove it");
    scene.landed();
    assert_eq!(viewing(&scene).removed_notes, 1);
    assert_eq!(
        fs::read_to_string(&agent).unwrap(),
        of("agent", &["one", "two"])
    );
    save(&mut scene);
    assert_eq!(viewing(&scene).removed_notes, 0);
    assert_eq!(fs::read_to_string(&agent).unwrap(), of("agent", &["two"]));
}

/// A persistence view is given with its own window, span and cursors, which count from the anchor.
/// The timeline's own cursors are out of sight, so A to B is no selection while the view shows.
#[test]
fn a_persistence_view_is_given_with_its_own_marks() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = super::persistence::tabled(dir.path());
    assert_eq!(viewing(&scene).persistence, None);
    scene.place_cursors([0, 100]);
    assert!(viewing(&scene).selected());
    scene.folding.show_table(Some("rails".into()));
    let folded = super::persistence::folded_whole(&mut scene);
    let shown = viewing(&scene);
    assert!(!shown.selected());
    let view = shown.persistence.unwrap();
    assert_eq!((&*view.id, view.label.as_deref()), ("rails", Some("Rails")));
    let window = view.window.unwrap();
    assert_eq!(window.start.tick..window.end.tick, folded.window);
    assert_eq!(window.start.time, "−2.000 ms");
    assert_eq!((view.selection, view.cursors.a), (None, None));

    let folded = scene.folding.folded.as_mut().unwrap();
    folded.cursors = [Some(8), Some(-7)];
    let shown = viewing(&scene);
    assert!(shown.selected());
    let view = shown.persistence.unwrap();
    let selection = view.selection.unwrap();
    assert_eq!((selection.start.tick, selection.end.tick), (-7, 8));
    assert_eq!(view.cursors.a.unwrap().tick, 8);
    assert_eq!(view.cursors.b.unwrap().tick, -7);
}

/// A view nobody has moved is told as the plot draws it: over the analog samples, where the
/// recording's length goes on for as long as its digital channels do.
#[test]
fn an_untouched_view_is_told_as_it_is_drawn() {
    let recording = crate::testing::fixtures().join("swd50-cut.tickwave");
    let mut scene = Scene::open(recording, None, egui::vec2(1200.0, 700.0));
    let told = |scene: &Scene| {
        let window = viewing(scene).window;
        window.start.tick..window.end.tick
    };
    let untouched = told(&scene);
    assert_eq!(untouched, 0..50_000);
    // The same stretch, once it's the reader's own.
    scene.capture.state.window = Window::At(untouched.clone());
    assert_eq!(told(&scene), untouched);
}
