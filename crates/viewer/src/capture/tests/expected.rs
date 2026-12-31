//! Errors that the reader expects, from the menu of one and from the list of them.

use egui::accesskit::Role;
use escapement_tickwave_egui::Expected;
use escapement_tickwave_format::annotations::Time;
use escapement_tickwave_format::edit::{Fields, Op};

use super::right_click::{says as reads, words};
use super::*;
use crate::annotation_bundle;
use crate::capture::off::Saves;
use crate::capture::sending::Added;

const BUS: &str = r#"
[[decode]]
id = "bus"
decoder = "i2c"
version = 1
inputs = { SCL = "SCL", SDA = "SDA" }
"#;
/// Lines of 8 data bits and no parity bit, read as if they had one.
const MISREAD: &str = r#"
[[decode]]
id = "tx"
decoder = "uart"
version = 1
inputs = { line = "TX" }
settings = { data = 8, parity = "even" }
"#;

/// `recording` whole, decoded by `recipe`, its errors listed: `found` of them, as the foot says.
fn listed(recording: PathBuf, recipe: &str, found: &str) -> Scene {
    let mut scene = Scene::open(recording, None, egui::vec2(1440.0, 900.0));
    decoded(&mut scene, recipe, found);
    scene
}

fn decoded(scene: &mut Scene, recipe: &str, found: &str) {
    let recipe = escapement_tickwave_decode::recipe::Recipe::parse(recipe).unwrap();
    let Scene { capture, ctx, .. } = &mut *scene;
    capture.decode(ctx, recipe);
    capture.shelf.open(Some(List::Errors));
    says(scene, found);
    scene.quiet();
}

fn bus() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/decoders/i2c.tickwave")
}

/// Whole frames until the foot says `foot` of the errors.
pub(super) fn says(scene: &mut Scene, foot: &str) {
    let t = Instant::now();
    while !entry(scene).contains(&foot.to_owned()) {
        assert!(t.elapsed() < HANGS, "{foot}: {:?}", entry(scene));
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// What the foot says of the errors.
fn entry(scene: &mut Scene) -> Vec<String> {
    let nodes = scene.seen().0.into_iter();
    let buttons = nodes.filter(|n| n.role == Role::Button).map(|n| n.label);
    let is = |l: &String| {
        l.split(", ")
            .any(|part| part.ends_with(" error") || part.ends_with(" errors"))
    };
    buttons.filter(is).collect()
}

/// Whole frames until `words` are drawn.
fn draws(scene: &mut Scene, words: &str) {
    let t = Instant::now();
    while !scene.seen().1.iter().any(|(drawn, _)| drawn == words) {
        assert!(t.elapsed() < HANGS, "{words}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The card's heading, and where it starts: what takes the errors back is at its end.
fn heading(scene: &mut Scene) -> (String, egui::Pos2) {
    let nodes = scene.seen().0;
    let heading = nodes.iter().find(|n| n.role == Role::Heading);
    let heading = heading.expect("a card");
    let at = heading.rect.left_top() + egui::vec2(8.0, 8.0);
    (heading.label.clone(), at)
}

/// The menu of an error has it expected with those that say the same, on its box, on its row in
/// the list and on its card alike: it says which, and as they are expected, that they count again.
#[test]
fn an_errors_menu_has_those_like_it_expected_and_takes_that_back() {
    let mut scene = listed(bus(), BUS, "2 errors");
    // The transfer that nobody answered, and the error itself.
    let row = scene.row_that_says("No answer from 0x2C");
    scene.click(row.rect.center());
    scene.state.window = Window::At(520_000..580_000);
    scene.quiet();
    for place in ["its box", "its row", "its card"] {
        let at = match place {
            "its box" => scene.on_track("I2C"),
            "its row" => scene.row_that_says("No answer from 0x2C").rect.center(),
            _ => heading(&mut scene).1,
        };
        let menu = scene.right_clicked(at);
        let last = words(&menu).last().map(|w| (*w).to_owned());
        assert_eq!(
            last.as_deref(),
            Some("Expect these No answer from 0x2C"),
            "{place}"
        );
        scene.chosen(&menu, "Expect these No answer from 0x2C");
        says(&mut scene, "1 error, 1 more that you expect");
        let named = Expected::Words("No answer from 0x2C".to_owned());
        assert_eq!(scene.decoding.expected(), [named], "{place}");
        // Its card is there still, and has the way back.
        let (_, at) = heading(&mut scene);
        let menu = scene.right_clicked(at);
        let again = "Count these as errors again No answer from 0x2C";
        assert_eq!(words(&menu).last(), Some(&again), "{place}");
        scene.chosen(&menu, again);
        says(&mut scene, "2 errors");
        assert_eq!(scene.decoding.expected(), []);
        scene.quiet();
    }
}

/// A scan of a bus has a hundred addresses without an answer, and beside it a line has one byte of
/// wrong parity: with the first expected, one press of N goes to the other.
#[test]
fn a_wrong_parity_among_a_hundred_expected_errors_is_one_press_away() {
    if !generated("naks.tickwave") {
        return;
    }
    let recipe = format!("{BUS}{MISREAD}");
    let mut scene = listed(fixture("naks.tickwave"), &recipe, "101 errors");
    scene.press("Expect these: No answer from 0x48");
    says(&mut scene, "1 error, 100 more that you expect");
    let nodes = scene.seen().0;
    let plot = nodes.iter().find(|n| n.label.starts_with("Plot.")).unwrap();
    scene.click(plot.rect.center_top() + egui::vec2(0.0, 4.0));
    scene.whole(vec![pressed(egui::Key::N)]);
    scene.until("the one left", |s| s.item().is_some_and(|(k, _)| k == 1));
    scene.quiet();
    assert_eq!(heading(&mut scene).0, "Parity wrong");
    let nodes = scene.seen().0;
    assert!(nodes.iter().any(|n| reads(n) == "1 of 1"));
    // Expected as well, its card says so beside a heading that is whole.
    scene.press("Expect these: Parity wrong");
    for words in [
        "None but the 101 you expect.",
        "expected",
        "Parity",
        "wrong",
    ] {
        draws(&mut scene, words);
    }
}

/// With nothing but errors that are expected, the list says that and not that there are none, and
/// a recording without any says there are none.
#[test]
fn a_list_of_none_but_expected_errors_says_how_many() {
    let mut scene = listed(bus(), BUS, "2 errors");
    for (mark, foot) in [
        ("No answer from 0x2C", "1 error, 1 more that you expect"),
        ("Byte refused", "0 errors, 2 more that you expect"),
    ] {
        scene.press(&format!("Expect these: {mark}"));
        says(&mut scene, foot);
    }
    draws(&mut scene, "None but the 2 you expect.");
    let swd = "[[decode]]\nid = \"wire\"\ndecoder = \"swd\"\nversion = 1\n\
               inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n";
    let mut none = listed(fixture("identify-swd.tickwave"), swd, "0 errors");
    draws(&mut none, "No errors.");
}

/// A capture that takes another's place expects what was expected there, as does one whose
/// decoders start anew.
#[test]
fn a_capture_in_anothers_place_expects_the_same() {
    let mut scene = listed(bus(), BUS, "2 errors");
    let named = Expected::Words("Byte refused".to_owned());
    scene.decoding.expect(vec![named.clone()]);
    let expected = "1 error, 1 more that you expect";
    says(&mut scene, expected);
    let mut next = Scene::open(bus(), None, egui::vec2(1440.0, 900.0));
    next.capture.carry_view(&scene.capture, &[]);
    for _ in 0..2 {
        decoded(&mut next, BUS, expected);
        assert_eq!(next.decoding.expected(), std::slice::from_ref(&named));
    }
}

/// The recording of `bus` in a folder of its own, and a sidecar beside it with its decoder that
/// says `view` of how it opens.
pub(super) fn beside(view: &str) -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let recording = dir.path().join("bus.tickwave");
    fs::copy(bus(), &recording).unwrap();
    let file = fs::File::open(&recording).unwrap();
    let id = annotation_bundle::footer(&file).unwrap().header.content_id;
    let sidecar = sidecar::beside(&recording);
    let text = format!(
        "format = \"tickwave-annotations/1.4\"\nrecording = \"bus.tickwave\"\nrecording_id = \
         \"{id}\"\n{view}\n# Mine.\n{BUS}"
    );
    fs::write(&sidecar, text).unwrap();
    (dir, recording, sidecar)
}

/// `recording` with the decoders it comes with, its errors listed: `found` of them.
pub(super) fn again(recording: &Path, found: &str) -> Scene {
    let mut scene = Scene::open(recording.to_owned(), None, egui::vec2(1440.0, 900.0));
    scene.capture.shelf.open(Some(List::Errors));
    says(&mut scene, found);
    scene
}

fn save(scene: &mut Scene) {
    let Scene { capture, ctx, .. } = &mut *scene;
    capture.save_notes(ctx, None, None);
    scene.until("the save", |s| !s.unsaved());
}

/// The errors a reader expects are a change to save, which goes where the notes go, a sidecar or the
/// recording. Taken back it is none, and a Discard has those saved last again.
#[test]
fn what_is_expected_is_saved_and_opened_with() {
    const WORDS: &str = "No answer from 0x2C";
    let nothing = Err(annotation_edit::NOTHING_TO_SAVE);
    for bundled in [false, true] {
        let (_dir, recording, sidecar) = beside("");
        let mut scene = again(&recording, "2 errors");
        if bundled {
            // The decoder goes into the recording, which then has the notes.
            fs::remove_file(&sidecar).unwrap();
            scene = Scene::open(recording.clone(), None, egui::vec2(1440.0, 900.0));
            decoded(&mut scene, BUS, "2 errors");
            // As one added in the dialog is.
            scene.decoding.recipe = Default::default();
            scene.until("the decoder", |s| s.to_save().is_ok());
            save(&mut scene);
            scene = again(&recording, "2 errors");
        }
        assert!(scene.to_save().is_err() && !scene.unsaved(), "{bundled}");
        scene.press(&format!("Expect these: {WORDS}"));
        says(&mut scene, "1 error, 1 more that you expect");
        scene.until("something to save", |s| s.to_save() == Ok(Saves::Notes));
        assert!(scene.unsaved());
        scene.decoding.expect(vec![]);
        scene.until("nothing to save", |s| s.to_save() == nothing);
        let kind = Expected::Kind {
            analysis: "bus".to_owned(),
            kind: "refused".to_owned(),
        };
        let all = vec![Expected::Words(WORDS.to_owned()), kind];
        scene.decoding.expect(all.clone());
        scene.until("something to save", |s| s.to_save() == Ok(Saves::Notes));
        save(&mut scene);
        assert!(!scene.decoding.expects_otherwise());
        if !bundled {
            let text = fs::read_to_string(&sidecar).unwrap();
            for says in [
                "expected = [\"No answer from 0x2C\"]\nexpected_kinds = [\"bus/refused\"]\n",
                "# Mine.\n",
            ] {
                assert!(text.contains(says), "{text}");
            }
        }
        let mut scene = again(&recording, "0 errors, 2 more that you expect");
        assert_eq!(scene.decoding.expected(), all);
        assert!(scene.to_save().is_err() && !scene.unsaved(), "{bundled}");
        scene.decoding.expect(vec![]);
        says(&mut scene, "2 errors");
        scene.until("something to save", |s| s.to_save() == Ok(Saves::Notes));
        scene.ask_discard();
        scene.press("Discard changes");
        says(&mut scene, "0 errors, 2 more that you expect");
        scene.until("nothing to save", |s| s.to_save() == nothing);
    }
}

/// A link to the window leaves them out, and says so where nothing else is left out.
#[test]
fn what_is_expected_is_said_of_a_link_after_the_decoders_and_the_notes() {
    let (_dir, recording, _) = beside("");
    let mut scene = again(&recording, "2 errors");
    assert_eq!(scene.added(), None);
    scene.press("Expect these: No answer from 0x2C");
    scene.until("something to save", |s| s.to_save() == Ok(Saves::Notes));
    assert_eq!(scene.added(), Some(Added::ExpectedErrors));
    let mut recipe = scene.decoding.recipe.clone();
    recipe.analyses[0].id = "wire".to_owned();
    let Scene { capture, ctx, .. } = &mut scene;
    capture.decode(ctx, recipe);
    // As one changed in its form is.
    capture.decoding.recipe = Default::default();
    scene.until("the decoder", |s| s.added() == Some(Added::Decoders));
    let Scene { capture, ctx, .. } = &mut scene;
    let note = Op::Insert {
        index: 0,
        fields: Fields {
            id: Some("mine".to_owned()),
            start: Some(Time::Ticks(10)),
            ..Fields::default()
        },
    };
    capture.annotating.editing.apply(ctx, note);
    scene.until("the note", |s| s.added() == Some(Added::Notes));
}

/// Left without a Save, what the reader expects is as they left it, and what the sidecar says
/// where they left it at that.
#[test]
fn what_is_expected_is_kept_where_the_sidecar_says_otherwise() {
    let (_dir, recording, _) = beside("[view]\nexpected = [\"Byte refused\"]\n");
    let scene = again(&recording, "1 error, 1 more that you expect");
    assert_eq!(scene.leaving().unwrap().now.expected, None);
    let mut scene = again(&recording, "1 error, 1 more that you expect");
    scene.decoding.expect(vec![]);
    let left = scene.leaving().unwrap().now;
    assert_eq!(left.expected, Some(vec![]));
    let mut next = again(&recording, "1 error, 1 more that you expect");
    let Scene { capture, ctx, .. } = &mut next;
    capture.open_as(ctx, left);
    assert_eq!(next.decoding.expected(), []);
    next.until("a change to save", |s| s.to_save() == Ok(Saves::Notes));
}
