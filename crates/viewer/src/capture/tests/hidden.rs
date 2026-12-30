//! Decoders without their rows.

use super::*;
use crate::capture::off::Saves;
use crate::left::Left;

const NOTHING: Result<Saves, &str> = Err(annotation_edit::NOTHING_TO_SAVE);
const READ: &str = "wire/transfer/377095057";
/// The rows where SWD has its own: on both channels, it is open by itself.
const OPEN: [&str; 3] = ["SWD", "SWCLK", "SWDIO"];
const HIDES_IT: &str = "[view]\nhidden_decoders = [\"wire\"]\n\n";

/// A copy of identify-swd with a sidecar beside it: SWD decoded, a note that cites its first read, and
/// `view`.
fn copy(view: &str) -> (tempfile::TempDir, PathBuf) {
    let (dir, recording) = identify_copy(false);
    let hand = format!(
        "format = \"tickwave-annotations/1.4\"\nrecording_id = \"{CONTENT}\"\n\n{view}\
         [[decode]]\nid = \"wire\"\ndecoder = \"swd\"\nversion = 1\n\
         inputs = {{ SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }}\n\n\
         [[annotation]]\nid = \"first-read\"\nref = \"{READ}\"\nlabel = \"First read\"\n"
    );
    fs::write(sidecar::beside(&recording), hand).unwrap();
    (dir, recording)
}

fn open(recording: &Path) -> Scene {
    let mut scene = Scene::open(recording.to_owned(), None, egui::vec2(1600.0, 900.0));
    scene.catalogued();
    scene.quiet();
    scene
}

/// The names of the rows drawn, from the top.
fn names(scene: &mut Scene) -> Vec<String> {
    let plot = at(&scene.whole(vec![]), "The whole capture").left();
    let nodes = scene.seen().0;
    let button = egui::accesskit::Role::Button;
    let mut names: Vec<_> = (nodes.iter())
        .filter(|n| n.role == button && n.rect.right() < plot)
        .filter(|n| ["SWD", "SWCLK", "SWDIO"].contains(&n.label.as_str()))
        .collect();
    names.sort_by(|a, b| a.rect.top().total_cmp(&b.rect.top()));
    names.iter().map(|n| n.label.clone()).collect()
}

fn hand(recording: &Path) -> String {
    fs::read_to_string(sidecar::beside(recording)).unwrap()
}

/// Saves, and gives what is said of it after the file's name.
fn save(scene: &mut Scene) -> String {
    assert_eq!(scene.to_save(), Ok(Saves::Notes));
    let Scene { capture, ctx, .. } = &mut *scene;
    capture.save_notes(ctx, None, None);
    scene.until("the save", |s| s.to_save() == NOTHING);
    let said = scene.saved().unwrap();
    let file = "Saved identify-swd.annotations.toml";
    said.strip_prefix(file).unwrap().to_owned()
}

/// Hidden, a decoder's rows are gone and its wires are the channels they are, while it is still at the
/// foot. That is something to save, no change the reader is asked about, and how it opens again.
#[test]
fn a_decoder_hidden_is_saved_as_how_the_recording_opens() {
    let (_dir, recording) = copy("");
    let mut scene = open(&recording);
    assert_eq!(scene.to_save(), NOTHING);
    assert_eq!(names(&mut scene), OPEN);
    scene.take("SWD", "Hide it");
    assert_eq!(names(&mut scene), ["SWCLK", "SWDIO"]);
    // It counts them as they are decoded.
    let t = Instant::now();
    while !scene.labels().contains_key("175 SWD") {
        assert!(t.elapsed() < HANGS, "at the foot");
    }
    assert!(!scene.unsaved() && !scene.editing_changed());
    assert_eq!(save(&mut scene), ". It opens with 1 decoder hidden.");

    let mut scene = open(&recording);
    assert_eq!(names(&mut scene), ["SWCLK", "SWDIO"]);
    assert_eq!(scene.to_save(), NOTHING);
    scene.decoding.hide(vec![]);
    assert_eq!(save(&mut scene), ". It opens on all of it.");
    assert!(!hand(&recording).contains("[view]"));
}

/// An id no decoder has stays in the file as others are hidden and shown.
#[test]
fn a_hidden_id_no_decoder_has_stays_in_the_file() {
    let (_dir, recording) = copy("[view]\nhidden_decoders = [\"gone\"]\n\n");
    let mut scene = open(&recording);
    assert_eq!(scene.to_save(), NOTHING);
    for (way, stored) in [(true, "[\"gone\", \"wire\"]"), (false, "[\"gone\"]")] {
        let state = &mut scene.decoding.decode.as_mut().unwrap().1;
        state.hide_rows("wire", way);
        save(&mut scene);
        let hand = hand(&recording);
        let view = format!("[view]\nhidden_decoders = {stored}\n");
        assert!(hand.contains(&view), "{hand}");
    }
}

/// Hidden from its sheet, which shuts, a decoder stays so as the changes are discarded, as a channel
/// does.
#[test]
fn a_hidden_decoder_stays_so_through_a_discard() {
    let (_dir, recording) = copy("");
    let mut scene = open(&recording);
    scene.press_name("SWD");
    scene.press("Hide it");
    scene.quiet();
    assert!(!scene.has_sheet("SWD"));
    scene.place_cursors([377_110_000, 377_118_000]);
    scene.annotations();
    scene.add_note("Dropped");
    scene.shelf.open(None);
    scene.discard();
    scene.until("the note gone", |s| !s.unsaved());
    assert_eq!(scene.decoding.hidden(), ["wire"]);
    save(&mut scene);
    assert!(hand(&recording).contains("hidden_decoders"));
}

/// Taken off, with the one it stands on, it isn't hidden any more, for the file either.
#[test]
fn a_decoder_taken_off_is_hidden_no_more() {
    let adi = "[view]\nhidden_decoders = [\"adi\"]\n\n\
               [[decode]]\nid = \"adi\"\ndecoder = \"adiv5\"\nversion = 1\n\
               inputs = { transfers = { analysis = \"wire\" } }\n\n";
    let (_dir, recording) = copy(adi);
    // Without the note, which holds the decoder it cites in the file.
    let decoders = hand(&recording);
    let decoders = decoders.split("[[annotation]]").next().unwrap();
    fs::write(sidecar::beside(&recording), decoders).unwrap();
    let mut scene = open(&recording);
    assert_eq!(scene.decoding.hidden(), ["adi"]);
    scene.take("SWD", "Take it off");
    scene.until("the change landed", |s| {
        let document = s.annotating.editing.document();
        document.is_some_and(annotation_edit::Document::idle)
    });
    save(&mut scene);
    let hand = hand(&recording);
    let gone = !hand.contains("hidden_decoders") && !hand.contains("[[decode]]");
    assert!(gone, "{hand}");
}

/// What the reader finds in its list, or steps to from there, is gone to and has its card, and brings
/// no row back.
#[test]
fn an_item_from_the_list_of_a_hidden_decoder_brings_no_row_back() {
    let (_dir, recording) = copy(HIDES_IT);
    let mut scene = open(&recording);
    scene.shelf.open(Some(List::Decoder("wire".into())));
    let row = scene.row_that_says("Read DP 0x00");
    scene.click(row.rect.center());
    scene.quiet();
    let first = scene.item();
    assert!(first.is_some() && scene.shelf.shows());
    scene.whole(vec![pressed(egui::Key::N)]);
    scene.quiet();
    assert!(scene.item().is_some() && scene.item() != first);
    assert_eq!(scene.decoding.hidden(), ["wire"]);
    assert_eq!(names(&mut scene), ["SWCLK", "SWDIO"]);
}

/// A citation gone to, and a note that cites one, give its decoder its rows again.
#[test]
fn a_citation_gone_to_brings_a_hidden_decoder_back() {
    for to in [READ, "first-read"] {
        let (_dir, recording) = copy(HIDES_IT);
        let mut scene = open(&recording);
        assert_eq!(scene.decoding.hidden(), ["wire"]);
        jump(&mut scene, to, None);
        scene.quiet();
        assert!(scene.item().is_some(), "{to}");
        assert_eq!(names(&mut scene), OPEN, "{to}");
    }
}

/// By keys alone: the menu at its name hides it, and what `+ Row` lists as hidden brings it back.
#[test]
fn a_decoder_is_hidden_and_brought_back_by_keys() {
    let (_dir, recording) = copy("");
    let mut scene = open(&recording);
    scene.press_name("SWD");
    for key in [egui::Key::Escape, egui::Key::Menu] {
        scene.whole(vec![pressed(key)]);
        scene.quiet();
    }
    scene.focus_on(pressed(egui::Key::ArrowDown), "Hide it");
    scene.whole(vec![pressed(egui::Key::Enter)]);
    scene.quiet();
    assert_eq!(names(&mut scene), ["SWCLK", "SWDIO"]);
    scene.focus_on(pressed(egui::Key::Tab), "+ Row");
    scene.whole(vec![pressed(egui::Key::Enter)]);
    scene.quiet();
    scene.whole(vec![egui::Event::Text("hidden".into())]);
    scene.quiet();
    scene.whole(vec![pressed(egui::Key::Enter)]);
    scene.quiet();
    assert_eq!(names(&mut scene), OPEN);
}

/// It is kept as the recording is left, and put back with the rest of how it was saved, and again.
#[test]
fn a_hidden_decoder_is_as_it_was_left() {
    let (_dir, recording) = copy("");
    let mut scene = open(&recording);
    scene.take("SWD", "Hide it");
    let left: Left = scene.leaving().unwrap().now;

    let mut again = open(&recording);
    again.capture.open_as(&scene.ctx, left);
    again.quiet();
    assert_eq!(names(&mut again), ["SWCLK", "SWDIO"]);
    for hidden in [&[][..], &["wire"]] {
        again.capture.go_back(&scene.ctx);
        assert_eq!(again.decoding.hidden(), hidden);
    }
}

/// A capture in the place of one the reader hid a decoder in, or gave one its rows, has it so too.
#[test]
fn a_capture_in_anothers_place_hides_the_same() {
    for (view, hidden) in [("", &["wire"][..]), (HIDES_IT, &[])] {
        let (_dir, recording) = copy(view);
        let mut scene = open(&recording);
        let state = &mut scene.decoding.decode.as_mut().unwrap().1;
        state.hide_rows("wire", view.is_empty());
        let mut next = open(&recording);
        next.capture.carry_view(&scene.capture, &[]);
        assert_eq!(next.decoding.hidden(), hidden);
    }
}

/// A picture has no rows of it, and the page isn't asked for its item, which would give it them.
#[test]
fn a_picture_and_the_page_leave_a_hidden_decoder_out() {
    let (_dir, recording) = copy("");
    let mut scene = open(&recording);
    let drawn = |scene: &mut Scene| -> Vec<String> {
        let names = picture::names(&picture::taken(scene).svg());
        names.into_iter().map(|(name, _)| name).collect()
    };
    assert!(drawn(&mut scene).contains(&"SWD".to_owned()));
    jump(&mut scene, READ, None);
    let asks = |scene: &Scene| match scene.to_browser().unwrap().way {
        crate::browser::Way::Command(serve) => format!("{:?}", serve.args).contains(READ),
        crate::browser::Way::Link(link) => panic!("{link}"),
    };
    testing::COMMAND.set(Some("tickwave".into()));
    assert!(asks(&scene));
    scene.take("SWD", "Hide it");
    assert!(!asks(&scene));
    assert_eq!(drawn(&mut scene), ["SWCLK", "SWDIO"]);
}
