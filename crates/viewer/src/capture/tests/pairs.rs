//! "Every pair like this", on the recording the page's tests make (web/e2e/pairs.spec.ts): a request
//! a millisecond and its answer, so each figure is worked out from the times below.

use escapement_tickwave_egui::view::format::encode::{Options, encode};
use escapement_tickwave_egui::view::format::model::{
    self, Channel, ChannelData, Digital, Ratio, Shaping, Source, SourceFormat,
};
use escapement_tickwave_egui::view::shape::ChannelShape;

use super::*;

const SIZE: egui::Vec2 = egui::vec2(1400.0, 900.0);

/// µs from a request's rise to its answer's, 10 but for these; None for none.
fn delay(request: i64) -> Option<i64> {
    match request {
        7 => Some(3),
        12 => Some(300),
        20 => Some(45),
        25 | 40 => None,
        _ => Some(10),
    }
}

/// `n` requests: REQ, 100 µs high each millisecond, and ACK, 50 µs high after it, twice for request
/// 30.
fn requests(dir: &tempfile::TempDir, n: i64) -> PathBuf {
    let req = (1..=n).flat_map(|k| [k * 1000, k * 1000 + 100]).collect();
    let ack = (1..=n)
        .flat_map(|k| {
            (delay(k).into_iter().chain((k == 30).then_some(500))).map(move |d| k * 1000 + d)
        })
        .flat_map(|t| [t, t + 50])
        .collect();
    recording(dir, req, ack, n * 1000 + 500)
}

/// REQ and ACK, each low at first with these edges, `length` µs long.
fn recording(dir: &tempfile::TempDir, req: Vec<i64>, ack: Vec<i64>, length: i64) -> PathBuf {
    let channel = |name: &str, edges: Vec<i64>| Channel {
        name: name.into(),
        source_name: name.into(),
        source: 0,
        data: ChannelData::Digital(Digital {
            initial: false,
            end: length,
            count: edges.len() as u64,
            edges: Box::new(edges.into_iter()),
            gaps: vec![],
        }),
        shaping: Shaping::default(),
    };
    let mhz = Ratio::integer(1_000_000).unwrap();
    let file = encode(
        model::Recording {
            timebase: mhz,
            length,
            channels: vec![channel("REQ", req), channel("ACK", ack)],
            derived: vec![],
            sources: vec![Source::new(SourceFormat::Other("pairs-test".into()), mhz)],
        },
        &Options::default(),
    )
    .unwrap();
    let path = dir.path().join("requests.tickwave");
    fs::write(&path, file).unwrap();
    path
}

const BUTTON: &str = "Every pair like this";

/// The capture with `a` and `b` placed, `size` points.
fn placed(dir: &tempfile::TempDir, [a, b]: [i64; 2], size: egui::Vec2) -> Scene {
    let mut scene = Scene::open(requests(dir, 40), None, size);
    scene.cursors.place_at(a);
    scene.cursors.place_at(b);
    scene.settled();
    scene
}

/// The answer's lines, its spaces single.
fn answer(scene: &mut Scene) -> Vec<String> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        scene.whole(vec![]);
        let shown = scene.readout(None);
        let lines = scene.measurements.pairs_text(&shown);
        if !lines.is_empty() && !lines.iter().any(|l| l.contains(WAITING)) {
            return lines.iter().map(|l| l.replace('\u{a0}', " ")).collect();
        }
        assert!(Instant::now() < deadline, "still reading: {lines:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn steps(scene: &Scene) -> Option<(String, Option<usize>, usize)> {
    let steps = scene.readout(None).steps(&scene.measurements)?;
    Some((steps.words, steps.at, steps.count))
}

/// Presses the figure that reads `text`, held as wide as it has been.
fn press_figure(scene: &mut Scene, text: &str) {
    let nodes = scene.whole(vec![]);
    let (_, at) = (nodes.iter())
        .find(|(l, _)| l.replace('\u{a0}', " ") == text)
        .unwrap_or_else(|| panic!("{text} in {nodes:?}"));
    scene.click(at.center());
}

#[test]
fn the_button_finds_every_pair_like_the_cursors_and_closes_what_it_opened() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = placed(&dir, [1000, 1010], SIZE);
    let button = *at(&scene.whole(vec![]), BUTTON);
    assert!(!scene.measurements.open);
    scene.press(BUTTON);
    assert_eq!(
        answer(&mut scene),
        [
            "From each rise of REQ to the next rise of ACK in the whole capture",
            "count 38 min 3 µs median 10 µs max 300 µs",
            // Request 25's, the second answer to request 30, and request 40's, whose answer may be
            // past the end.
            "Left out 1 rise of REQ with no ACK before the next 1 rise of ACK with no REQ since the last 1 edge cut off by a gap or an end",
            // Two answers came after the request's fall.
            "With each edge of REQ: count 39, min 3 µs",
        ]
    );
    assert!(scene.measurements.open, "the answer opens the panel");
    assert_eq!(
        *at(&scene.whole(vec![]), BUTTON),
        button,
        "the button stays"
    );
    // Copy takes the answer with the panel's lines.
    assert!(
        copied(&scene)[1].starts_with("From each rise of REQ"),
        "{:?}",
        copied(&scene)
    );
    scene.press(BUTTON);
    assert!(!scene.measurements.pairs.open());
    assert!(!scene.measurements.open, "it closes the panel it opened");
    // A panel the reader opened stays.
    scene.press("Measurements");
    scene.press(BUTTON);
    answer(&mut scene);
    scene.press(BUTTON);
    assert!(scene.measurements.open && !scene.measurements.pairs.open());
}

/// The first edge is the earlier cursor's, on the channel it was put on where both have one there.
#[test]
fn the_earlier_cursor_gives_the_first_edge() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = placed(&dir, [1100, 1010], SIZE);
    scene.press(BUTTON);
    let lines = answer(&mut scene);
    assert_eq!(
        lines[0],
        "From each rise of ACK to the next fall of REQ in the whole capture"
    );
    assert_eq!(lines[1], "count 37 min 55 µs median 90 µs max 97 µs");
    assert!(
        lines[2].starts_with("Left out 2 rises of ACK with no REQ before the next 3 falls of REQ with no ACK since the last"),
        "{lines:?}"
    );
}

/// A step takes the cursor to an edge of a channel, and the cursor keeps which.
#[test]
fn a_cursor_knows_the_channel_it_was_stepped_along() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = placed(&dir, [900, 1300], SIZE);
    assert_eq!(
        scene.cursors.channels(),
        [None, None],
        "put by its tick alone"
    );
    scene.cursors.clear();
    scene.state.window = Window::At(800..1400);
    scene.click_plot();
    scene.whole(vec![egui::Event::Text(".".into())]);
    scene.until("the step", |s| s.cursors.channels()[0].is_some());
    let (at, on) = (scene.cursors.ticks()[0], scene.cursors.channels()[0]);
    let edges: &[i64] = if on == Some(0) { &[0, 100] } else { &[10, 60] };
    let into = at.map(|t| t % 1000);
    assert!(into.is_some_and(|t| edges.contains(&t)), "{at:?} on {on:?}");
}

/// Where two channels have an edge at a cursor, it is the one the cursor was put on that counts, not
/// the first drawn.
#[test]
fn a_cursors_own_channel_is_the_one_paired() {
    let dir = tempfile::tempdir().unwrap();
    // ACK rises as REQ falls, and falls as REQ rises.
    let path = recording(&dir, vec![1000, 1100, 1150, 1250], vec![1100, 1150], 2000);
    let mut scene = Scene::open(path, None, SIZE);
    scene.state.window = Window::At(800..1300);
    scene.settled();
    // ACK is the lowest row: a click over its foot, before its rise, has the keys go along it.
    let nodes = scene.whole(vec![]);
    let (foot, plot) = (*at(&nodes, "Height of ACK"), foot(&nodes));
    scene.click(egui::pos2(foot.center().x.max(300.0), plot - 10.0));
    for key in [".", ">"] {
        scene.whole(vec![egui::Event::Text(key.into())]);
        let i = usize::from(key == ">");
        scene.until("the step", |s| s.cursors.channels()[i].is_some());
    }
    assert_eq!(scene.cursors.ticks(), [Some(1100), Some(1150)]);
    assert_eq!(scene.cursors.channels(), [Some(1), Some(1)]);
    scene.settled();
    scene.press(BUTTON);
    let lines = answer(&mut scene);
    assert!(
        lines[0].starts_with("From each rise of ACK to the next fall of ACK"),
        "{lines:?}"
    );
}

#[test]
fn a_cursor_on_no_edge_is_named_and_nothing_opens() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = placed(&dir, [1000, 1500], SIZE);
    scene.press(BUTTON);
    let deadline = Instant::now() + Duration::from_secs(10);
    while !(scene.seen().1.iter()).any(|(t, _)| t == "Put cursor B on an edge first") {
        assert!(Instant::now() < deadline, "no refusal");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!scene.measurements.pairs.open() && !scene.measurements.open);
}

/// With one cursor placed there is no pair to look for: the button stands, and does nothing.
#[test]
fn the_button_waits_for_both_cursors() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = Scene::open(requests(&dir, 40), None, SIZE);
    let before = *at(&scene.whole(vec![]), BUTTON);
    scene.cursors.place_at(1000);
    scene.settled();
    let enabled = |scene: &mut Scene| {
        let nodes = scene.seen().0;
        !nodes.iter().find(|n| n.label == BUTTON).unwrap().off
    };
    assert!(!enabled(&mut scene));
    scene.cursors.place_at(1010);
    scene.settled();
    assert_eq!(*at(&scene.whole(vec![]), BUTTON), before);
    assert!(enabled(&mut scene));
}

#[test]
fn a_figure_takes_the_cursors_to_its_pair_and_the_stepper_walks_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = placed(&dir, [1000, 1010], SIZE);
    scene.press(BUTTON);
    answer(&mut scene);
    assert_eq!(steps(&scene), None);
    let top = *at(&scene.whole(vec![]), "Which edges of REQ");
    press_figure(&mut scene, "300 µs");
    assert_eq!(scene.cursors.ticks(), [Some(12_000), Some(12_300)]);
    let Window::At(window) = scene.state.window.clone() else {
        panic!("no window")
    };
    assert!(
        window.start < 12_000 && window.end > 12_300 && window.end - window.start < 2_000,
        "{window:?}"
    );
    assert_eq!(steps(&scene), Some(("longest pairs".into(), Some(0), 38)));
    assert_eq!(
        *at(&scene.whole(vec![]), "Which edges of REQ"),
        top,
        "the answer stays in place"
    );
    // The second longest is request 20's.
    scene.press("›");
    assert_eq!(scene.cursors.ticks(), [Some(20_000), Some(20_045)]);
    assert_eq!(steps(&scene), Some(("longest pairs".into(), Some(1), 38)));
    scene.press("‹");
    assert_eq!(scene.cursors.ticks(), [Some(12_000), Some(12_300)]);
    // An edge in no pair takes A alone.
    press_figure(&mut scene, "1 rise of REQ");
    assert_eq!(scene.cursors.ticks(), [Some(25_000), None]);
    assert_eq!(
        steps(&scene),
        Some(("rises of REQ left out".into(), Some(0), 1))
    );
}

/// A list with no room to count in the toolbar gives the place alone, and nothing there moves.
#[test]
fn a_long_lists_count_keeps_the_toolbar_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = Scene::open(requests(&dir, 1500), None, SIZE);
    scene.cursors.place_at(1000);
    scene.cursors.place_at(1010);
    scene.settled();
    scene.press(BUTTON);
    answer(&mut scene);
    let next = *at(&scene.whole(vec![]), "›");
    press_figure(&mut scene, "300 µs");
    assert_eq!(steps(&scene), Some(("longest pairs".into(), Some(0), 1498)));
    scene.press("›");
    assert_eq!(scene.cursors.ticks(), [Some(20_000), Some(20_045)]);
    let nodes = scene.whole(vec![]);
    assert_eq!(*at(&nodes, "›"), next);
    assert!(
        !nodes.iter().any(|(l, _)| l.contains(" of 1,")),
        "{nodes:?}"
    );
}

#[test]
fn a_limit_parts_the_pairs() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = placed(&dir, [1000, 1010], SIZE);
    scene.press(BUTTON);
    answer(&mut scene);
    let limit = |scene: &mut Scene, text: &str| {
        scene.retype("Limit", text);
        scene.whole(vec![pressed(egui::Key::Enter)]);
        answer(scene)
    };
    // A number alone is in the unit shown, and a pair exactly at it is neither under nor over.
    assert_eq!(
        limit(&mut scene, "10")[1],
        "count 38 min 3 µs median 10 µs max 300 µs Limit 10 µs 1 under 2 over"
    );
    press_figure(&mut scene, "2 over");
    assert_eq!(steps(&scene), Some(("over 10 µs".into(), Some(0), 2)));
    // The list ends with the last pair past the limit: those at it aren't stepped to.
    scene.press("›");
    assert_eq!(scene.cursors.ticks(), [Some(20_000), Some(20_045)]);
    scene.press("›");
    assert_eq!(scene.cursors.ticks(), [Some(20_000), Some(20_045)]);
    press_figure(&mut scene, "1 under");
    assert_eq!(scene.cursors.ticks(), [Some(7_000), Some(7_003)]);
    scene.press("›");
    assert_eq!(scene.cursors.ticks(), [Some(7_000), Some(7_003)]);
    assert_eq!(steps(&scene), Some(("under 10 µs".into(), Some(0), 1)));
    // Another limit parts them otherwise, and those under the last aren't stepped any more.
    let lines = limit(&mut scene, "0.25 ms");
    assert!(
        lines[1].ends_with("Limit 0.25 ms 37 under 1 over"),
        "{lines:?}"
    );
    assert_eq!(
        lines[3],
        "With each edge of REQ: count 39, min 3 µs, 38 under"
    );
    assert_eq!(steps(&scene), None);
    // Text that is no time leaves the limit as it was.
    let lines = limit(&mut scene, "soon");
    assert!(lines[1].contains("Limit 0.25 ms"), "{lines:?}");
    scene.retype("Limit", "x");
    scene.whole(vec![pressed(egui::Key::Backspace)]);
    scene.whole(vec![pressed(egui::Key::Enter)]);
    let lines = answer(&mut scene);
    assert!(lines[1].ends_with("max 300 µs"), "{lines:?}");
}

/// Another kind of edge, or a selection, has the pairs read again.
#[test]
fn a_selection_and_another_kind_read_the_pairs_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = placed(&dir, [1000, 1010], SIZE);
    scene.press(BUTTON);
    answer(&mut scene);
    press_figure(&mut scene, "300 µs");
    assert!(steps(&scene).is_some());
    scene.state.selection = Some(10_000..20_500);
    let lines = answer(&mut scene);
    assert_eq!(
        steps(&scene),
        None,
        "another answer's list isn't walked yet"
    );
    assert!(lines[0].ends_with("in the selection"), "{lines:?}");
    assert_eq!(lines[1], "count 11 min 10 µs median 10 µs max 300 µs");
    scene.state.selection = None;
    let next = "Which edges of ACK";
    let shut = scene.whole(vec![]);
    scene.click(at(&shut, next).center());
    let open = scene.whole(vec![]);
    let (_, fall) = (open.iter())
        .find(|node| node.0 == "fall" && !shut.contains(node))
        .expect("fall in the menu");
    scene.click(fall.center());
    let count = |scene: &mut Scene| *at(&scene.whole(vec![]), "in the whole capture");
    let was = count(&mut scene);
    let lines = answer(&mut scene);
    assert_eq!(
        lines[0],
        "From each rise of REQ to the next fall of ACK in the whole capture"
    );
    assert!(
        lines[1].starts_with("count 38 min 53 µs median 60 µs max 350 µs"),
        "{lines:?}"
    );
    let open = scene.whole(vec![]);
    scene.click(at(&open, next).center());
    let nodes = scene.whole(vec![]);
    let (_, edge) = nodes.iter().find(|n| n.0 == "edge").expect("edge");
    scene.click(edge.center());
    assert!(answer(&mut scene)[0].contains("next edge of ACK"));
    assert_eq!(count(&mut scene), was, "a menu keeps its width");
}

/// A channel moved while the capture is shaped has its pairs moved with it.
#[test]
fn a_moved_channel_has_its_pairs_moved() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = placed(&dir, [1000, 1010], SIZE);
    scene.press(BUTTON);
    answer(&mut scene);
    let shape = ChannelShape {
        channel: 1,
        by: 5,
        keep: None,
    };
    scene.decoding.set_shape(vec![shape]);
    let lines = answer(&mut scene);
    assert_eq!(lines[1], "count 38 min 8 µs median 15 µs max 305 µs");
}

/// In the least window the footer takes a second line, and every button is inside it.
#[test]
fn the_buttons_fit_a_narrow_window() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = placed(&dir, [1000, 1010], egui::vec2(480.0, 600.0));
    // Past the width at which the two lines become one, whichever that is in this face.
    for width in (480..1200).step_by(7).map(|w| w as f32) {
        scene.size = egui::vec2(width, 600.0);
        let nodes = scene.whole(vec![]);
        for label in ["Clear", "Copy", "Measurements", BUTTON] {
            let rect = at(&nodes, label);
            assert!(
                rect.right() <= width && rect.bottom() <= 600.0,
                "{label} {rect:?} in {width}"
            );
            assert_eq!(rect.top(), at(&nodes, BUTTON).top(), "{label} in {width}");
        }
    }
}
