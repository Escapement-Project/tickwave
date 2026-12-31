//! The time between two wires, on the recording the page's tests make (web/e2e/pairs.spec.ts): a
//! request a millisecond and its answer, so that each figure is worked out from the times below.

use egui::Key;
use egui::accesskit::Role;
use escapement_tickwave_egui::view::format::encode::{Options, encode};
use escapement_tickwave_egui::view::format::model::{
    self, Channel, ChannelData, Digital, Ratio, Shaping, Source, SourceFormat,
};

use escapement_tickwave_egui::shelf::Writes;
use escapement_tickwave_egui::view::shape::ChannelShape;
use escapement_tickwave_present::spread::Spread;

use super::*;
use crate::testing::Recorder;

pub(super) const SIZE: egui::Vec2 = egui::vec2(1440.0, 1000.0);
/// What opens them on the edges at the cursors, and what does wherever those are.
const EVERY: &str = "Every pair of edges like these two";
pub(super) const FOOT_ENTRY: &str = "time between two wires";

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
    recording(dir, &[("REQ", req), ("ACK", ack)], n * 1000 + 500)
}

/// Channels low at first with these edges, `length` µs long.
fn recording(dir: &tempfile::TempDir, wires: &[(&str, Vec<i64>)], length: i64) -> PathBuf {
    let channel = |(name, edges): &(&str, Vec<i64>)| Channel {
        name: (*name).into(),
        source_name: (*name).into(),
        source: 0,
        data: ChannelData::Digital(Digital {
            initial: false,
            end: length,
            count: edges.len() as u64,
            edges: Box::new(edges.clone().into_iter()),
            gaps: vec![],
        }),
        shaping: Shaping::default(),
    };
    let mhz = Ratio::integer(1_000_000).unwrap();
    let file = encode(
        model::Recording {
            timebase: mhz,
            length,
            channels: wires.iter().map(channel).collect(),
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

/// REQ from an instrument at 1 MHz, up at 1, 2 and 3 ms, and ACK from one at 100 MHz, 10.37 µs after each:
/// a merge, whose axis has the finer one's tick.
fn of_two_clocks(dir: &tempfile::TempDir) -> PathBuf {
    let wire = |name: &str, source: u32, m: i64, edges: [i64; 3]| Channel {
        name: name.into(),
        source_name: name.into(),
        source,
        data: ChannelData::Digital(Digital {
            initial: false,
            end: 400_000 / m,
            count: 6,
            edges: Box::new(edges.into_iter().flat_map(move |t| [t, t + 5_000 / m])),
            gaps: vec![],
        }),
        shaping: Shaping::default().with_kept(Some(model::Kept {
            from: 0,
            to: 400_000 / m,
        })),
    };
    let mhz = |f: u64| Ratio::integer(f * 1_000_000).unwrap();
    let source = |f| Source::new(SourceFormat::Other("pairs-test".into()), mhz(f));
    let recording = model::Recording {
        timebase: mhz(100),
        length: 400_000,
        channels: vec![
            wire("REQ", 0, 100, [1_000, 2_000, 3_000]),
            wire("ACK", 1, 1, [101_037, 201_037, 301_037]),
        ],
        derived: vec![],
        sources: vec![source(1), source(100)],
    };
    let path = dir.path().join("two-clocks.tickwave");
    fs::write(&path, encode(recording, &Options::default()).unwrap()).unwrap();
    path
}

/// The capture with a shelf as tall as this list wants.
pub(super) fn opened(path: PathBuf) -> Scene {
    let mut scene = Scene::open(path, None, SIZE);
    scene.tall = Some(420.0);
    scene.until("the view", |s| s.viewer_answered() && !s.viewer_busy());
    scene
}

/// The same with `at` placed, each on the channel named.
fn placed(path: PathBuf, at: [(i64, Option<usize>); 2]) -> Scene {
    let mut scene = opened(path);
    scene.cursors.place_on(at);
    scene.whole(vec![]);
    scene
}

/// Each cursor on the edge of request 1's that is its own: REQ's rise, and its answer's.
const FIRST: [(i64, Option<usize>); 2] = [(1000, Some(0)), (1010, Some(1))];

/// What the list says as it stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Says {
    /// Its sentence: a wire and which of its edges, and those of the next.
    asked: [String; 4],
    limit: String,
    /// Its chips, with an asterisk before those that are on.
    chips: Vec<String>,
    pub tally: String,
    /// The rows in sight, with an asterisk before the one selected.
    pub rows: Vec<String>,
}

const ASKED: [&str; 4] = [
    "From wire: ",
    "From which of its edges: ",
    "To wire: ",
    "To which of its edges: ",
];
const LIMIT: &str = "Limit";

pub(super) fn says(scene: &mut Scene) -> Says {
    let nodes = scene.seen().0;
    let asked = ASKED.map(|name| {
        let found = nodes.iter().find_map(|n| n.label.strip_prefix(name));
        found.unwrap_or_default().to_owned()
    });
    let Some(spread) = (nodes.iter()).find(|n| n.label.starts_with("How long the pairs are"))
    else {
        return Says {
            asked,
            ..Says::default()
        };
    };
    let list = nodes.iter().find(|n| n.role == Role::ListBox);
    let list = list.map_or(SIZE.to_pos2(), |n| n.rect.right_top());
    // Over the spread, the chip of what is over the limit; under it the others.
    let within = |n: &&Node| {
        let (top, right) = (n.rect.top(), n.rect.right());
        top > spread.rect.top() - 2.0 && n.rect.bottom() < list.y + 2.0 && right < list.x + 2.0
    };
    let marked = |n: &Node| format!("{}{}", if n.on { "*" } else { "" }, n.label);
    let field = limit_field(&nodes);
    let choice = |n: &Node| {
        ["Channel: ", "Figure: "]
            .iter()
            .any(|of| n.label.starts_with(of))
    };
    let chip = |n: &&Node| n.role == Role::Button && !choice(n);
    let tally = |n: &&Node| n.role == Role::Label && n.rect.top() > spread.rect.bottom();
    let rows = scene.rows_in_sight();
    Says {
        asked,
        limit: field.value.clone(),
        chips: (nodes.iter().filter(within).filter(chip).map(marked)).collect(),
        tally: (nodes.iter().filter(within).find(tally))
            .map_or_else(String::new, |n| n.value.clone()),
        rows: rows.iter().map(marked).collect(),
    }
}

/// Frames until the list says that it has `tally`, all that it was asked for read; what it says.
#[track_caller]
pub(super) fn until(scene: &mut Scene, tally: &str) -> Says {
    waits(scene, tally, |says| says.tally == tally)
}

/// Frames until what the list says is what is waited for.
#[track_caller]
pub(super) fn waits(scene: &mut Scene, what: &str, done: impl Fn(&Says) -> bool) -> Says {
    let t = Instant::now();
    loop {
        let says = says(scene);
        if done(&says) {
            return says;
        }
        assert!(t.elapsed() < HANGS, "{what}: {says:#?}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn asked(says: &Says) -> [&str; 4] {
    says.asked.each_ref().map(String::as_str)
}

/// The list open on REQ's rises to ACK's, which the cursors have no part in.
fn listed(path: PathBuf) -> Scene {
    let mut scene = opened(path);
    scene.press(FOOT_ENTRY);
    until(&mut scene, "all 39");
    takes(&mut scene, "To wire: REQ", "ACK");
    until(&mut scene, "all 38");
    scene
}

/// Has the dropdown `now` say `then`. Its list opens on what it says: Enter alone changes nothing.
pub(super) fn takes(scene: &mut Scene, now: &str, then: &str) {
    scene.press(now);
    scene.whole(vec![]);
    scene.whole(vec![pressed(Key::Enter)]);
    scene.press(now);
    let nodes = scene.seen().0;
    let choice = (nodes.iter()).filter(|n| n.role != Role::Label && n.role != Role::TextRun);
    let choice: Vec<_> = choice.filter(|n| n.label.ends_with(then)).collect();
    let [.., last] = &choice[..] else {
        panic!("{then} in {nodes:#?}");
    };
    scene.click(last.rect.center());
    scene.whole(vec![]);
}

/// Types `text` as the limit, without taking it.
fn writes(scene: &mut Scene, text: &str) {
    let nodes = scene.seen().0;
    scene.click(limit_field(&nodes).rect.center());
    scene.whole(vec![pressed_with(Key::A, egui::Modifiers::COMMAND)]);
    let typed = match text {
        "" => pressed(Key::Backspace),
        text => egui::Event::Text(text.into()),
    };
    scene.whole(vec![typed]);
}

fn limit_field(nodes: &[Node]) -> &Node {
    let mut fields = nodes.iter().filter(|n| n.role == Role::TextInput);
    fields.find(|n| n.label == LIMIT).unwrap()
}

/// Types `text` as the limit and takes it.
pub(super) fn limits(scene: &mut Scene, text: &str) -> Says {
    writes(scene, text);
    scene.whole(vec![pressed(Key::Enter)]);
    says_of(scene)
}

/// Wires named by their paths through a simulator's scopes go by what tells them apart, in the sentence, on
/// the chips and on the card. A screen reader and what is copied have them whole.
#[test]
fn wires_go_without_the_scopes_they_share() {
    let dir = tempfile::tempdir().unwrap();
    // The clock's third rise has no answer.
    let wires = [
        ("scl_io", vec![1000, 2000, 2500, 3000]),
        ("sda_io", vec![1010, 2010, 3010]),
    ];
    let wires = wires.map(|(name, rises)| {
        let edges: Vec<i64> = rises.into_iter().flat_map(|t| [t, t + 5]).collect();
        (format!("testbench.board.i2c_master_core.{name}"), edges)
    });
    let named: Vec<(&str, Vec<i64>)> = wires.iter().map(|(n, e)| (&**n, e.clone())).collect();
    let mut scene = opened(recording(&dir, &named, 5000));
    scene.press(FOOT_ENTRY);
    until(&mut scene, "all 3");
    takes(&mut scene, &format!("To wire: {}", wires[0].0), "sda_io");
    // There were three before too.
    let chip = format!("1 {} rise in no pair", wires[0].0);
    waits(&mut scene, "sda_io's", |says| says.chips.contains(&chip));
    // A gap, and no space, is between a chip's figure and its words.
    scene.drawn("1scl_io rise in no pair");
    let row = scene.row_that_says("2.000 ms").rect.center();
    scene.click(row);
    scene.drawn("scl_io to sda_io");
    scene.drawn("scl_io ↑");
    let whole = format!("2.000 ms, {} ↑", wires[0].0);
    assert_eq!(card(&mut scene)[0], whole);
    let [copied] = &scene.copies("Copy what it shows")[..] else {
        panic!("one text")
    };
    let head = format!("{} rise (ms)\t{} rise (ms)\t", wires[0].0, wires[1].0);
    assert!(copied.starts_with(&head), "{copied}");
}

/// A name that its line has no room for is cut before the buttons beside it.
#[test]
fn a_long_wires_name_stays_clear_of_the_buttons_beside_it() {
    let dir = tempfile::tempdir().unwrap();
    let edges: Vec<i64> = (1..9).map(|k| k * 100).collect();
    let long = ["first", "second"].map(|bench| {
        let scopes = "a_board_of_many_words.with_a_module_of_more.in_which_another_one_is.";
        format!("{bench}_testbench.{}scl", scopes.repeat(4))
    });
    let wires = [(&*long[0], edges.clone()), (&*long[1], edges)];
    let mut scene = opened(recording(&dir, &wires, 1000));
    scene.press(FOOT_ENTRY);
    until(&mut scene, "all 3");
    let nodes = scene.seen().0;
    let at = |label: &str| {
        nodes
            .iter()
            .find(|n| n.label.starts_with(label))
            .expect(label)
    };
    let (wire, kind) = (at("From wire: "), at("From which of its edges: "));
    assert!(wire.label.ends_with(&long[0]), "whole to a screen reader");
    assert!(wire.rect.right() < kind.rect.left());
    assert!(kind.rect.right() < at("Copy what it shows").rect.left());
    assert!(at("To which of its edges: ").rect.right() < SIZE.x);
}

/// An edge's time has no digit finer than its own wire's instrument, in the row, on the card and in what is
/// copied, though the other's is finer; and the time between the two none finer than the coarser one.
#[test]
fn an_edges_time_reads_to_its_own_instruments_tick() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = opened(of_two_clocks(&dir));
    scene.press(FOOT_ENTRY);
    until(&mut scene, "all 2");
    takes(&mut scene, "To wire: REQ", "ACK");
    let says = until(&mut scene, "all 3");
    assert_eq!(says.rows, [1, 2, 3].map(|ms| format!("{ms}.000 ms  10 µs")));
    let rows = [1, 2, 3].map(|ms| format!("{ms}.000\t{ms}.01037\t0.010\n"));
    let copied = format!(
        "REQ rise (ms)\tACK rise (ms)\tlength (ms)\n{}",
        rows.concat()
    );
    assert_eq!(scene.copies("Copy what it shows"), [copied]);
    let row = scene.row_that_says("2.000 ms").rect.center();
    scene.click(row);
    scene.drawn("REQ to ACK");
    let card = card(&mut scene);
    assert_eq!(
        [&card[0], card.last().unwrap()],
        ["2.000 ms, REQ ↑", "2.01037 ms, ACK ↑"]
    );
}

fn every(scene: &mut Scene) -> bool {
    let nodes = scene.seen().0;
    nodes
        .iter()
        .find(|n| n.label == EVERY)
        .is_some_and(|n| n.on)
}

/// The cells of the card at the right, each with its name under it.
fn card(scene: &mut Scene) -> Vec<String> {
    let nodes = scene.seen().0;
    let Some(cells) = nodes.iter().find(|n| n.label == "What it holds") else {
        return vec![];
    };
    let within = |n: &&Node| n.role != Role::Group && cells.rect.expand(1.0).contains_rect(n.rect);
    let cells = nodes.iter().filter(within).filter(|n| !n.label.is_empty());
    cells.map(|n| n.label.clone()).collect()
}

#[test]
fn every_pair_opens_the_list_on_the_cursors_edges_and_puts_it_away() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = placed(requests(&dir, 40), FIRST);
    assert!(!every(&mut scene));
    scene.press(EVERY);
    let says = until(&mut scene, "all 38");
    assert!(every(&mut scene));
    assert_eq!(asked(&says), ["REQ", "rises", "ACK", "rises"]);
    assert_eq!(
        says.chips,
        [
            "shortest 3 µs",
            "median 10 µs",
            "longest 300 µs",
            // Request 25's, the second answer to request 30, and request 40's, whose answer may be
            // past the end.
            "1 REQ rise in no pair",
            "1 ACK rise in no pair",
            "1 edge whose partner may not be recorded",
            // Two answers came after the request's fall.
            "39 with both edges of REQ, the shortest 3 µs",
        ]
    );
    assert_eq!(says.rows[..2], ["1.000 ms  10 µs", "2.000 ms  10 µs"]);
    scene.press(EVERY);
    assert_eq!(scene.shelf.opened(), None);
    assert!(!every(&mut scene));

    // E does the same, and the foot's entry puts it away.
    scene.whole(vec![pressed(Key::E)]);
    until(&mut scene, "all 38");
    assert!(every(&mut scene));
    scene.press(FOOT_ENTRY);
    assert_eq!(scene.shelf.opened(), None);
    assert!(!every(&mut scene));
    assert_eq!(scene.cursors.ticks(), [Some(1000), Some(1010)]);
}

#[test]
fn the_earlier_cursor_gives_the_first_edge() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = placed(requests(&dir, 40), [(1100, Some(0)), (1010, Some(1))]);
    scene.press(EVERY);
    // Request 12's answer and the second one to request 30 have another answer before the next
    // fall.
    let says = until(&mut scene, "all 37");
    assert_eq!(asked(&says), ["ACK", "rises", "REQ", "falls"]);
    assert_eq!(
        says.chips[..5],
        [
            "shortest 55 µs",
            "median 90 µs",
            "longest 97 µs",
            "2 ACK rises in no pair",
            "3 REQ falls in no pair",
        ]
    );
}

/// Where two channels have an edge at a cursor, it is the one the cursor was put on that counts, not
/// the first drawn.
#[test]
fn a_cursors_own_channel_is_the_one_paired() {
    let dir = tempfile::tempdir().unwrap();
    // ACK rises as REQ falls, and falls as REQ rises.
    let edges = [
        ("REQ", vec![1000, 1100, 1150, 1250]),
        ("ACK", vec![1100, 1150]),
    ];
    let path = recording(&dir, &edges, 2000);
    for (on, wires) in [
        (1, ["ACK", "rises", "ACK", "falls"]),
        (0, ["REQ", "falls", "REQ", "rises"]),
    ] {
        let mut scene = placed(path.clone(), [(1100, Some(on)), (1150, Some(on))]);
        scene.press(EVERY);
        assert_eq!(asked(&until(&mut scene, "all 1")), wires);
    }
}

/// Of the channel it was put on, or where that isn't known, of the first.
#[test]
fn a_cursor_on_no_edge_stands_for_rises() {
    let dir = tempfile::tempdir().unwrap();
    let path = requests(&dir, 40);
    for (on, to) in [(Some(1), "ACK"), (None, "REQ")] {
        let mut scene = placed(path.clone(), [(1100, Some(0)), (1500, on)]);
        scene.press(EVERY);
        let says = waits(&mut scene, to, |says| says.tally.starts_with("all "));
        assert_eq!(asked(&says), ["REQ", "falls", to, "rises"]);
    }
}

#[test]
fn the_foots_entry_opens_on_the_first_wires_periods_and_then_as_it_was_left() {
    let dir = tempfile::tempdir().unwrap();
    let path = requests(&dir, 40);
    let mut scene = opened(path.clone());
    scene.press(FOOT_ENTRY);
    let says = until(&mut scene, "all 39");
    assert_eq!(asked(&says), ["REQ", "rises", "REQ", "rises"]);
    let figures = ["shortest 1.000 ms", "median 1.000 ms", "longest 1.000 ms"];
    assert_eq!(says.chips[..3], figures);
    takes(&mut scene, "To which of its edges: rises", "falls");
    let says = until(&mut scene, "all 40");
    assert_eq!(says.chips[0], "shortest 100 µs");
    scene.press(FOOT_ENTRY);
    assert_eq!(scene.shelf.opened(), None);
    scene.press(FOOT_ENTRY);
    let says = until(&mut scene, "all 40");
    assert_eq!(asked(&says), ["REQ", "rises", "REQ", "falls"]);

    // The wire whose row was pressed last comes before the first.
    let mut scene = opened(path);
    let nodes = scene.whole(vec![]);
    let x = at(&nodes, "The whole capture").center().x;
    let y = at(&nodes, "Height of ACK").top() - 6.0;
    scene.click(egui::pos2(x, y));
    scene.press(FOOT_ENTRY);
    let says = waits(&mut scene, "ACK's", |says| says.tally.starts_with("all "));
    assert_eq!(asked(&says), ["ACK", "rises", "ACK", "rises"]);
}

#[test]
fn the_foots_entry_passes_over_wires_that_have_no_two_rises() {
    let dir = tempfile::tempdir().unwrap();
    let once = |name, at| (name, vec![at, at + 100]);
    let busy = ("CLK", (1..=20).map(|k| k * 100).collect());
    let wires = [once("RESET", 3000), once("READY", 100), busy];
    let path = recording(&dir, &wires, 5000);
    let mut scene = opened(path.clone());
    scene.press(FOOT_ENTRY);
    let says = until(&mut scene, "all 9");
    assert_eq!(asked(&says), ["CLK", "rises", "CLK", "rises"]);

    // But one whose row the reader pressed is what they ask for.
    let mut scene = opened(path);
    let nodes = scene.whole(vec![]);
    let x = at(&nodes, "The whole capture").center().x;
    let y = at(&nodes, "Height of RESET").top() - 6.0;
    scene.click(egui::pos2(x, y));
    scene.press(FOOT_ENTRY);
    scene.drawn("No pairs of these edges.");
    let says = waits(&mut scene, "RESET's", |says| says.asked[0] == "RESET");
    assert_eq!(asked(&says), ["RESET", "rises", "RESET", "rises"]);

    // With none anywhere it is of the first.
    let mut scene = opened(recording(&dir, &wires[..2], 5000));
    scene.press(FOOT_ENTRY);
    scene.drawn("No pairs of these edges.");
    let says = waits(&mut scene, "the first", |says| says.asked[0] == "RESET");
    assert_eq!(asked(&says), ["RESET", "rises", "RESET", "rises"]);
}

/// But what the reader has asked by hand since, or where the cursors stand otherwise, is another
/// question.
#[test]
fn pressed_again_every_pair_gives_back_what_was_asked_before() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = placed(requests(&dir, 40), FIRST);
    scene.press(FOOT_ENTRY);
    until(&mut scene, "all 39");
    takes(&mut scene, "From which of its edges: rises", "falls");
    takes(&mut scene, "From which of its edges: falls", "falls");
    let was = limits(&mut scene, "2 ms");
    assert_eq!(asked(&was), ["REQ", "falls", "REQ", "rises"]);
    assert_eq!(was.limit, "2 ms");
    assert!(!every(&mut scene));
    scene.press(EVERY);
    let says = until(&mut scene, "all 38");
    assert_eq!(asked(&says), ["REQ", "rises", "ACK", "rises"]);
    assert_eq!(says.limit, "", "of other wires");
    scene.press(EVERY);
    assert!(!every(&mut scene));
    let says = until(&mut scene, "all 39");
    assert_eq!((says.asked, says.limit), (was.asked, was.limit));

    scene.press(EVERY);
    until(&mut scene, "all 38");
    takes(&mut scene, "To which of its edges: rises", "falls");
    assert!(!every(&mut scene));
    scene.press(EVERY);
    // As many as before, so by what it asks.
    waits(&mut scene, "ACK's rises", |says| says.asked[3] == "rises");
    assert!(every(&mut scene));
    scene.cursors.place_a_at(2000);
    scene.whole(vec![]);
    assert!(!every(&mut scene));
    assert_eq!(
        asked(&says_of(&mut scene)),
        ["REQ", "rises", "ACK", "rises"]
    );
}

fn says_of(scene: &mut Scene) -> Says {
    scene.whole(vec![]);
    says(scene)
}

fn window(scene: &Scene) -> std::ops::Range<i64> {
    match scene.state.window.clone() {
        Window::At(window) => window,
        _ => 0..scene.length,
    }
}

#[test]
fn a_figure_goes_to_its_pair_and_pressed_again_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = listed(requests(&dir, 40));
    scene.cursors.place_on(FIRST);
    let (was, stood) = (window(&scene), says_of(&mut scene).rows);
    scene.press("longest 300 µs");
    let says = says_of(&mut scene);
    assert_eq!(says.chips[2], "*longest 300 µs");
    assert!(
        says.rows.contains(&"*12.000 ms  300 µs".to_owned()),
        "{says:#?}"
    );
    assert_eq!(
        card(&mut scene),
        [
            "12.000 ms, REQ ↑",
            "to the next, 300 µs",
            "12.300 ms, ACK ↑"
        ]
    );
    let there = window(&scene);
    assert!(
        there.contains(&12_000) && there.contains(&12_300),
        "{there:?}"
    );
    // The cursors are the reader's.
    assert_eq!(scene.cursors.ticks(), [Some(1000), Some(1010)]);

    // Too short to be seen there: about it.
    scene.press("shortest 3 µs");
    let says = says_of(&mut scene);
    assert_eq!(
        says.chips[..3],
        ["*shortest 3 µs", "median 10 µs", "longest 300 µs"]
    );
    let there = window(&scene);
    assert!(
        there.contains(&7000) && there.end - there.start < 100,
        "{there:?}"
    );
    // The first of those as long as the median.
    scene.press("median 10 µs");
    assert!(
        says_of(&mut scene)
            .rows
            .contains(&"*1.000 ms  10 µs".to_owned())
    );
    scene.press("median 10 µs");
    let says = says_of(&mut scene);
    assert_eq!(says.chips[1], "median 10 µs");
    assert_eq!(says.rows, stood);
    assert_eq!(window(&scene), was);
    assert!(card(&mut scene).is_empty());

    // The list too is as it was, unless the reader has turned it since.
    scene.press("longest 300 µs");
    assert_ne!(says_of(&mut scene).rows[0], stood[0]);
    scene.press("longest 300 µs");
    assert_eq!(says_of(&mut scene).rows, stood);
    scene.press("longest 300 µs");
    let row = scene.rows_in_sight()[0].rect.center();
    scene.turn(row, -300.0);
    let turned = says_of(&mut scene).rows;
    scene.press("longest 300 µs");
    assert_eq!(says_of(&mut scene).rows, turned);
}

/// With the card alone too. Measure puts the cursors on the edges of the pair, each on its wire, so
/// that Every pair asks the same, and pressed again takes them away.
#[test]
fn n_and_p_walk_the_rows_and_measure_takes_the_pair() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = listed(requests(&dir, 40));
    let row = scene.row_that_says("2.000 ms").rect.center();
    scene.click(row);
    assert_eq!(says_of(&mut scene).rows[1], "*2.000 ms  10 µs");
    scene.whole(vec![pressed(Key::N)]);
    scene.drawn("REQ to ACK");
    assert_eq!(card(&mut scene)[0], "3.000 ms, REQ ↑");
    // Shut, its rows are still what they go through.
    scene.press(FOOT_ENTRY);
    for at in ["2.000 ms", "1.000 ms", "1.000 ms"] {
        scene.whole(vec![pressed(Key::P)]);
        scene.whole(vec![]);
        assert_eq!(card(&mut scene)[0], format!("{at}, REQ ↑"));
    }
    assert_eq!(scene.cursors.ticks(), [None, None]);
    scene.press("Measure");
    assert_eq!(scene.cursors.ticks(), [Some(1000), Some(1010)]);
    assert_eq!(scene.cursors.channels(), [Some(0), Some(1)]);
    scene.press(EVERY);
    let says = until(&mut scene, "all 38");
    assert_eq!(asked(&says), ["REQ", "rises", "ACK", "rises"]);
    scene.press("Measure");
    assert_eq!(scene.cursors.ticks(), [None, None]);
}

/// A new note lies on the pair selected, on its wires, as one written about it.
#[test]
fn a_new_note_begins_on_the_pair_selected() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = listed(requests(&dir, 40));
    let row = scene.row_that_says("2.000 ms").rect.center();
    scene.click(row);
    let ctx = scene.ctx.clone();
    for what in [Writes::AboutPair, Writes::New] {
        scene.write(&ctx, what);
        scene.begun();
        let note = scene.annotating.writing.as_ref().unwrap().form.note();
        assert_eq!((note.start, note.end), (Some(2000), Some(2010)));
        assert_eq!(note.channels, ["REQ", "ACK"]);
        scene.press("Cancel");
    }
}

/// Where the spread stands, and how far along it a pair of so many µs lies, of 3 to 300.
fn spread(scene: &mut Scene) -> (egui::Rect, impl Fn(f64) -> f32 + use<>) {
    let nodes = scene.seen().0;
    let bars = nodes
        .iter()
        .find(|n| n.label.starts_with("How long the pairs are"));
    let at = bars.unwrap().rect;
    let scale = Spread::of(3, 300, None);
    (at, move |ticks| {
        at.left() + scale.at(ticks) as f32 * at.width()
    })
}

/// The bars, one that the limit parts as two: what is filled down to their foot, by its ink.
fn bars(scene: &mut Scene) -> Vec<(egui::Color32, egui::Rect)> {
    let at = spread(scene).0;
    let out = scene.whole_output(vec![]);
    let filled = out.shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Rect(r) if at.contains_rect(r.rect) => Some((r.fill, r.rect)),
        _ => None,
    });
    let foot = (at.bottom() - 17.0).round();
    let filled = filled.filter(|(_, r)| r.width() > 0.0 && r.bottom() == foot);
    let filled = filled.collect();
    out.drop_without_applying_deltas();
    filled
}

/// The first of its pairs. It is lit while one of them is selected, and none is while none is.
#[test]
fn a_bar_goes_to_the_first_of_its_pairs() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = listed(requests(&dir, 40));
    let (at, along) = spread(&mut scene);
    let unlit = bars(&mut scene);
    assert_eq!(unlit.len(), 4, "3, 10, 45 and 300 µs");
    let last = egui::pos2(along(300.0) + 1.0, at.bottom() - 20.0);
    scene.click(last);
    assert!(
        says_of(&mut scene)
            .rows
            .contains(&"*12.000 ms  300 µs".to_owned())
    );
    let lit = |scene: &mut Scene| {
        let mut now = bars(scene);
        now.retain(|bar| !unlit.contains(bar));
        now
    };
    let one = lit(&mut scene);
    let [(ink, bar)] = one[..] else {
        panic!("{one:?}")
    };
    assert!(bar.x_range().expand(1.0).contains(last.x), "{bar:?}");
    // N goes on to one of the others.
    scene.whole(vec![pressed(Key::N)]);
    let one = lit(&mut scene);
    let [(now, bar)] = one[..] else {
        panic!("{one:?}")
    };
    assert!(bar.right() < last.x - 20.0 && now == ink, "{one:?}");
    // Pressed twice it goes there and back.
    scene.click(last);
    scene.click(last);
    scene.whole(vec![]);
    assert!(card(&mut scene).is_empty());
    assert_eq!(lit(&mut scene), []);
}

/// In the desktop face, where a chip's words are taller than its figures.
#[test]
fn the_counts_past_a_limit_are_as_tall_as_its_field() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = listed(requests(&dir, 40));
    limits(&mut scene, "10");
    let palette = Palette::from(&escapement_tickwave_desktop::DAY);
    let out = scene.whole_in(&palette, vec![]);
    let nodes = nodes_of(&out);
    let within = limit_field(&nodes).rect.center();
    let boxes = (out.shapes.iter()).filter_map(|s| match &s.shape {
        egui::Shape::Rect(r) if r.fill == palette.surface => Some(r.rect),
        _ => None,
    });
    let field = boxes
        .filter(|r| r.contains(within))
        .min_by(|a, b| a.area().total_cmp(&b.area()));
    let field = field.expect("the field's box").y_range();
    out.drop_without_applying_deltas();
    for chip in ["1 under 10 µs", "2 over 10 µs"] {
        let chip = nodes.iter().find(|n| n.label == chip).expect(chip);
        assert_eq!(chip.rect.y_range(), field, "{}", chip.label);
    }
}

#[test]
fn a_limit_parts_the_pairs_as_it_is_typed() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = listed(requests(&dir, 40));
    // A number alone is in the unit shown. 35 are at it, neither under it nor over.
    let says = limits(&mut scene, "10");
    assert_eq!(says.limit, "10 µs");
    assert_eq!(says.chips[..2], ["1 under 10 µs", "2 over 10 µs"]);
    let wider = "39 with both edges of REQ, the shortest 3 µs, 1 under 10 µs";
    assert_eq!(says.chips.last().unwrap(), wider);
    scene.press("2 over 10 µs");
    let says = until(&mut scene, "2 of 38");
    assert_eq!(says.chips[..2], ["1 under 10 µs", "*2 over 10 µs"]);
    let late = [
        "12.000 ms  300 µs, over 10 µs",
        "20.000 ms  45 µs, over 10 µs",
    ];
    assert_eq!(says.rows, late);
    let row = scene.rows_in_sight()[0].rect.center();
    scene.click(row);
    scene.whole(vec![]);
    assert_eq!(card(&mut scene)[1], "over 10 µs, 300 µs");
    // How many are under it, its line says.
    let (at, along) = spread(&mut scene);
    let line = egui::pos2(along(10.0), at.bottom() - 24.0);
    scene.whole(vec![egui::Event::PointerMoved(line)]);
    scene.drawn("2 pairs over 10\u{a0}µs, 1 under it");
    // Pressed, those take the look of a fault, and one at the limit is on neither side.
    scene.press("1 under 10 µs");
    let says = until(&mut scene, "1 of 38");
    assert_eq!(says.rows, ["7.000 ms  3 µs, under 10 µs"]);
    scene.press("2 over 10 µs");
    until(&mut scene, "2 of 38");

    // What isn't a time isn't taken, and Escape puts back what stood there.
    let says = limits(&mut scene, "soon");
    assert_eq!(says.limit, "soon");
    scene.drawn("Write a time as \"10 us\"");
    scene.whole(vec![pressed(Key::Escape)]);
    assert_eq!(says_of(&mut scene).limit, "10 µs");
    assert!(!scene.says("Write a time as \"10 us\""));

    // Another limit lists others, and the pair on the card is past it no more.
    let says = limits(&mut scene, "0.3 ms");
    assert_eq!(says.rows, Vec::<String>::new());
    // Still there to press, which lists them all again.
    assert_eq!(says.chips[..2], ["37 under 0.3 ms", "*0 over 0.3 ms"]);
    scene.drawn("None over 0.3\u{a0}ms.");
    assert_eq!(card(&mut scene)[1], "to the next, 300 µs");
    let says = limits(&mut scene, "");
    assert_eq!((says.limit.as_str(), says.tally.as_str()), ("", "all 38"));

    // It stays with another kind of edge. Of other wires it says nothing.
    limits(&mut scene, "20");
    for _ in 0..2 {
        scene.press("36 under 20 µs");
    }
    takes(&mut scene, "From which of its edges: rises", "edges");
    assert_eq!(until(&mut scene, "all 39").limit, "20 µs");
    takes(&mut scene, "From wire: REQ", "ACK");
    let says = until(&mut scene, "all 38");
    assert_eq!(says.limit, "");
    // Nor is it known which side of the next is wrong: a time is too long until the reader says.
    let says = limits(&mut scene, "1");
    assert!(says.rows[0].ends_with(", over 1 µs"), "{says:#?}");
}

/// Dragged over the bars it is as round as its place on the screen, and no bar moves while it is in
/// hand. The arrow keys take it a step on and back, and dragged off the end it is gone.
#[test]
fn the_limit_is_dragged_over_the_bars() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = listed(requests(&dir, 40));
    let (at, along) = spread(&mut scene);
    let stood: Vec<_> = bars(&mut scene).iter().map(|b| b.1).collect();
    let low = at.bottom() - 24.0;
    // Its line, while there is none, stands before the end.
    let rest = egui::pos2(at.right() - 8.0, low);
    let button = |pos, down| {
        let mut events = click(pos);
        events.swap_remove(if down { 1 } else { 2 })
    };
    scene.whole(vec![egui::Event::PointerMoved(rest)]);
    scene.whole(button(rest, true));
    let to = |part: f32| egui::pos2(at.left() + part * at.width(), low);
    for part in [0.9, 0.5, 0.2, 0.6] {
        scene.whole(vec![egui::Event::PointerMoved(to(part))]);
        let now = bars(&mut scene);
        // One that the limit parts is drawn in two.
        for bar in &stood {
            let within = |r: &egui::Rect| r.left() >= bar.left() && r.right() <= bar.right();
            assert!(
                now.iter().any(|(_, r)| within(r)),
                "{bar:?} at {part}: {now:?}"
            );
        }
        let [first, last] = [&now[0].1, &now[now.len() - 1].1];
        assert_eq!(
            [first.left(), last.right()],
            [stood[0].left(), stood[3].right()]
        );
        assert!(!says_of(&mut scene).limit.is_empty());
    }
    scene.whole(button(to(0.6), false));
    let says = says_of(&mut scene);
    let read = |says: &Says| {
        says.limit
            .strip_suffix(" µs")
            .unwrap()
            .parse::<i64>()
            .unwrap()
    };
    let limit = read(&says);
    // Between request 20's and request 12's.
    let sides = ["37 under", "1 over"].map(|n| format!("{n} {limit} µs"));
    assert_eq!(says.chips[..2], sides);
    assert_eq!(limit % 5, 0);
    assert!((along(limit as f64) - to(0.6).x).abs() < 6.0, "{limit}");

    // A press alone types: the keys step it from there.
    let nodes = scene.seen().0;
    scene.click(limit_field(&nodes).rect.center());
    scene.whole(vec![pressed(Key::ArrowUp)]);
    assert!(read(&says_of(&mut scene)) > limit);
    scene.whole(vec![pressed(Key::ArrowDown)]);
    assert_eq!(read(&says_of(&mut scene)), limit);

    let line = egui::pos2(along(limit as f64), low);
    scene.whole(vec![egui::Event::PointerMoved(line)]);
    scene.whole(button(line, true));
    let off = egui::pos2(at.right() + 40.0, low);
    scene.whole(vec![egui::Event::PointerMoved(off)]);
    scene.whole(button(off, false));
    let says = says_of(&mut scene);
    assert_eq!(
        (says.limit.as_str(), says.chips[0].as_str()),
        ("", "shortest 3 µs")
    );
}

#[test]
fn the_edges_in_no_pair_and_the_wider_question_are_a_press_away() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = listed(requests(&dir, 40));
    for (chip, row) in [
        ("1 REQ rise in no pair", "25.000 ms  REQ rise, in no pair"),
        ("1 ACK rise in no pair", "30.500 ms  ACK rise, in no pair"),
        // Request 40's answer may be past the end.
        (
            "1 edge whose partner may not be recorded",
            "40.000 ms  REQ rise",
        ),
    ] {
        scene.press(chip);
        let says = says_of(&mut scene);
        assert_eq!(says.rows, [row]);
        assert!(says.chips.contains(&format!("*{chip}")));
    }
    let was = window(&scene);
    let row = scene.rows_in_sight()[0].rect.center();
    scene.click(row);
    scene.whole(vec![]);
    assert_eq!(card(&mut scene), ["40.000 ms, REQ ↑"]);
    // As near as a pair of the usual length would be: a line among all the others says nothing.
    let there = window(&scene);
    assert!(there.contains(&40_000), "{there:?}");
    assert!(
        (there.end - there.start) * 100 < was.end - was.start,
        "{there:?}"
    );
    scene.press("1 edge whose partner may not be recorded");
    assert_eq!(says_of(&mut scene).tally, "all 38");

    scene.press("39 with both edges of REQ, the shortest 3 µs");
    let says = until(&mut scene, "all 39");
    assert_eq!(asked(&says), ["REQ", "edges", "ACK", "rises"]);
    assert_eq!(says.chips.last().unwrap(), "*39 with both edges of REQ");
    scene.press("39 with both edges of REQ");
    let says = until(&mut scene, "all 38");
    assert_eq!(asked(&says), ["REQ", "rises", "ACK", "rises"]);
}

#[test]
fn the_rows_go_by_length_and_are_copied_as_they_stand() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = listed(requests(&dir, 40));
    scene.press("Order: In order of time");
    scene.press("Longest first");
    let first = ["12.000 ms  300 µs", "20.000 ms  45 µs", "1.000 ms  10 µs"];
    assert_eq!(says_of(&mut scene).rows[..3], first);
    scene.press("Order: Longest first");
    scene.press("Shortest first");
    assert_eq!(says_of(&mut scene).rows[0], "7.000 ms  3 µs");
    limits(&mut scene, "10");
    scene.press("2 over 10 µs");
    until(&mut scene, "2 of 38");
    let copied = "REQ rise (ms)\tACK rise (ms)\tlength (ms)\tover 10 µs\n\
                  20.000\t20.045\t0.045\tyes\n12.000\t12.300\t0.300\tyes\n";
    assert_eq!(scene.copies("Copy what it shows"), [copied]);
}

/// Which channel the rows' small traces show. A wire paired with itself is there once.
#[test]
fn the_small_traces_are_of_both_wires_or_of_a_channel_chosen() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = listed(requests(&dir, 40));
    let choices = |scene: &mut Scene, now: &str| {
        scene.press(&format!("Channel: {now}"));
        let nodes = scene.seen().0;
        // The rows' names lie at the window's left.
        let list = |n: &&Node| n.role == Role::Button && n.rect.left() > 232.0;
        let ours = ["both wires", "REQ", "ACK"];
        let of = nodes
            .iter()
            .filter(list)
            .filter(|n| ours.contains(&n.label.as_str()));
        let of: Vec<String> = of.map(|n| n.label.clone()).collect();
        scene.whole(vec![pressed(Key::Escape)]);
        of
    };
    assert_eq!(
        choices(&mut scene, "both wires"),
        ["both wires", "REQ", "ACK"]
    );
    // Those drawn in the first row, each on a place of its own.
    let traced = |scene: &mut Scene, n: usize| {
        let row = scene.rows_in_sight()[0].rect;
        let t = Instant::now();
        loop {
            let out = scene.whole_output(vec![]);
            let traces = out.shapes.iter().filter(|s| {
                let within = row.contains_rect(s.clip_rect) && s.clip_rect.height() > 4.0;
                within && matches!(s.shape, egui::Shape::Mesh(_))
            });
            let mut tops: Vec<f32> = traces.map(|s| s.clip_rect.top()).collect();
            tops.dedup();
            out.drop_without_applying_deltas();
            if tops.len() == n {
                return;
            }
            assert!(t.elapsed() < HANGS, "{tops:?} for {n}");
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    traced(&mut scene, 2);
    takes(&mut scene, "Channel: both wires", "ACK");
    takes(&mut scene, "Channel: ACK", "ACK");
    traced(&mut scene, 1);
    takes(&mut scene, "To wire: ACK", "REQ");
    until(&mut scene, "all 39");
    assert_eq!(choices(&mut scene, "ACK"), ["REQ", "ACK"]);
}

/// The list in a window `wide`, open on the pairs of three wires, the third named `third`.
fn asked_of(dir: &tempfile::TempDir, wide: f32, third: &str) -> Scene {
    let edges = |from: i64| (0..20).map(|k| k * 1000 + from).collect();
    let wires = [("CS", edges(10)), ("MOSI", edges(20)), (third, edges(30))];
    let path = recording(dir, &wires, 20_000);
    let mut scene = Scene::open(path, None, egui::vec2(wide, 1000.0));
    scene.tall = Some(420.0);
    scene.until("the view", |s| s.viewer_answered() && !s.viewer_busy());
    scene.press(FOOT_ENTRY);
    until(&mut scene, "all 9");
    scene
}

/// Where the sentence's four dropdowns are, and what there is to do with the list.
fn places(scene: &mut Scene) -> [egui::Rect; 5] {
    scene.quiet();
    let nodes = scene.seen().0;
    let at = |name| nodes.iter().find(|n| n.label.starts_with(name));
    let [a, b, c, d] = ASKED;
    [a, b, c, d, "Order: "].map(|name| at(name).expect(name).rect)
}

/// Over the figures beside the traces, right over the rows and clear of how long the pairs last, stands
/// what they are. Both wires' traces have none, and the rows stay where they are.
#[test]
fn what_the_figures_beside_the_traces_are_stands_over_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = listed(requests(&dir, 40));
    let list = |scene: &mut Scene| {
        let nodes = scene.seen().0;
        nodes.iter().find(|n| n.role == Role::ListBox).unwrap().rect
    };
    let rows = list(&mut scene);
    let find = |texts: &[(String, egui::Rect)], says: &str| -> Vec<egui::Rect> {
        let is = |(text, at): &&(String, egui::Rect)| {
            text.replace('\u{a0}', " ") == says && at.top() > SIZE.y / 2.0
        };
        texts.iter().filter(is).map(|(_, at)| *at).collect()
    };
    let texts = scene.seen().1;
    assert_eq!(find(&texts, "as it starts"), [], "both wires");
    takes(&mut scene, "Channel: both wires", "ACK");
    scene.quiet();
    assert_eq!(list(&mut scene), rows, "the rows stay");
    let t = Instant::now();
    let (texts, reads) = loop {
        let texts = scene.seen().1;
        let reads = find(&texts, "low");
        if reads.len() > 3 {
            break (texts, reads);
        }
        assert!(t.elapsed() < HANGS, "{texts:#?}");
        std::thread::sleep(Duration::from_millis(2));
    };
    let head = find(&texts, "as it starts");
    let [head] = head[..] else { panic!("{head:?}") };
    let mut lasts = find(&texts, "10 µs");
    // Not the spread's or the median's.
    lasts.retain(|at| rows.contains(at.center()));
    assert!(lasts.len() > 3, "{texts:#?}");
    for at in reads {
        assert!((at.right() - head.right()).abs() < 1.0, "{at:?}, {head:?}");
    }
    assert!(lasts.iter().all(|at| at.right() < head.left()), "{head:?}");
    let (over, row) = (rows.top() - head.bottom(), lasts[1].top() - lasts[0].top());
    assert!((0.0..row).contains(&over), "{head:?}, {rows:?}");
}

/// Another wire in the sentence, or other edges of it, moves nothing: not on, and not to a second line.
#[test]
fn the_sentence_holds_its_places() {
    let dir = tempfile::tempdir().unwrap();
    for (wide, third, lines) in [
        (1440.0, "SCLK_2", 1),
        (640.0, "SCLK_2", 2),
        (480.0, "flash.write_protect", 2),
    ] {
        let mut scene = asked_of(&dir, wide, third);
        let was = places(&mut scene);
        let second = was[2].top() > was[0].bottom();
        assert_eq!(1 + usize::from(second), lines, "{wide}: {was:?}");
        for (now, then) in [
            ("From wire: CS", third),
            ("To wire: CS", "MOSI"),
            ("To which of its edges: rises", "falls"),
            ("To wire: MOSI", third),
        ] {
            takes(&mut scene, now, then);
            assert_eq!(places(&mut scene), was, "{wide}: {then}");
        }
    }
}

/// The room held for a name that has none in its line leaves the rest of the line its own.
#[test]
fn a_wires_name_too_long_for_the_sentence_covers_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let long = "top.board.power.sequencer.flash_write_protect_released";
    let mut scene = asked_of(&dir, 480.0, long);
    let [from, its, to, of, order] = places(&mut scene);
    assert!(from.right() < its.left() && its.right() < order.left());
    assert!(to.right() < of.left() && of.right() < 480.0, "{of:?}");
}

/// The sentence, what there is to do with the list, the limit, the figures, and its rows last.
#[test]
fn tab_goes_through_the_list_as_it_reads() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = listed(requests(&dir, 40));
    limits(&mut scene, "20");
    let named = |scene: &mut Scene| {
        scene.whole(vec![pressed(Key::Tab)]);
        let nodes = scene.seen().0;
        nodes.iter().find(|n| n.focused).map(|n| n.label.clone())
    };
    scene.focus_on(pressed(Key::Tab), "From wire: REQ");
    let stops: Vec<_> = (0..17).map_while(|_| named(&mut scene)).collect();
    assert_eq!(
        stops,
        [
            "From which of its edges: rises",
            "To wire: ACK",
            "To which of its edges: rises",
            "Order: In order of time",
            "Copy what it shows",
            "Shut the list",
            "36 under 20 µs",
            "2 over 20 µs",
            LIMIT,
            "shortest 3 µs",
            "median 10 µs",
            "longest 300 µs",
            "Channel: both wires",
            "1 REQ rise in no pair",
            "1 ACK rise in no pair",
            "1 edge whose partner may not be recorded",
            "39 with both edges of REQ, the shortest 3 µs, 36 under 20 µs",
        ]
    );
    assert_eq!(named(&mut scene).as_deref(), Some("pairs"));
}

/// A recording of CLK still being written, `edges` of it so far, and followed.
pub(super) fn still_written(dir: &tempfile::TempDir, edges: i64) -> (Recorder, Scene) {
    let mut recorder = Recorder::new(dir.path().join("growing.tickwave"));
    recorder.write(edges);
    let ctx = context();
    let source = super::Source::File(recorder.path.clone());
    let mut scene = Scene {
        capture: Capture::open_or_follow(&ctx, source, None, dir.path()).unwrap(),
        over: Over::default(),
        tall: None,
        ctx,
        size: SIZE,
    };
    let length = recorder.at;
    scene.until("what there is of it", |s| s.length() == Some(length));
    (recorder, scene)
}

/// All of it is read again now and then, and until that is done what was read before stands, the
/// pair selected with it.
#[test]
fn a_recording_still_written_has_its_pairs_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let (mut recorder, mut scene) = still_written(&dir, 2000);
    scene.tall = Some(420.0);
    scene.press(FOOT_ENTRY);
    until(&mut scene, "all 999");
    let row = scene.rows_in_sight()[1].rect.center();
    scene.click(row);
    recorder.write(1000);
    let says = waits(&mut scene, "what is new", |says| {
        assert!(
            ["all 999", "all 1,499"].contains(&says.tally.as_str()),
            "{says:#?}"
        );
        assert!(says.rows[1].starts_with('*'), "{says:#?}");
        says.tally == "all 1,499"
    });
    assert_eq!(says.chips[0], "shortest 2.000 µs");
}

/// The list is at once as tall as it gets: what is over its rows stays where it is as they come.
#[test]
fn nothing_over_the_list_moves_as_pairs_come() {
    let dir = tempfile::tempdir().unwrap();
    let (mut recorder, mut scene) = still_written(&dir, 6);
    scene.press(FOOT_ENTRY);
    until(&mut scene, "all 2");
    let at = |scene: &mut Scene| {
        let nodes = scene.seen().0;
        let is = |n: &&Node| n.label == "From which of its edges: rises";
        nodes.iter().rfind(is).expect("the kind of edge").rect
    };
    let was = at(&mut scene);
    recorder.write(1000);
    let all = "How long the pairs are: 502 pairs";
    scene.heard_until(all, |says| says.iter().any(|said| said == all));
    scene.whole(vec![]);
    assert_eq!(at(&mut scene), was);
}

/// The pair selected was an answer to the question before. The list stays as the cursors go.
#[test]
fn another_kind_of_edge_asks_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = placed(requests(&dir, 40), FIRST);
    scene.press(EVERY);
    until(&mut scene, "all 38");
    scene.press("longest 300 µs");
    scene.whole(vec![]);
    assert!(!card(&mut scene).is_empty());
    takes(&mut scene, "From which of its edges: rises", "edges");
    let says = until(&mut scene, "all 39");
    // Request 7's answer, and the second to request 30, from its fall.
    assert_eq!(
        says.chips[..3],
        ["shortest 3 µs", "median 10 µs", "longest 400 µs"]
    );
    assert!(card(&mut scene).is_empty());
    scene.cursors.clear();
    let now = says_of(&mut scene);
    assert_eq!((now.tally.as_str(), asked(&now)), ("all 39", asked(&says)));
}

/// As the plot draws it.
#[test]
fn a_moved_channel_has_its_pairs_moved_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = listed(requests(&dir, 40));
    scene.decoding.set_shape(vec![ChannelShape {
        channel: 1,
        by: 5,
        keep: None,
    }]);
    let moved = |says: &Says| says.chips.first().is_some_and(|c| c == "shortest 8 µs");
    let says = waits(&mut scene, "ACK moved", moved);
    assert_eq!(says.chips[1..3], ["median 15 µs", "longest 305 µs"]);
}

/// Those over a limit alone where they are listed alone.
#[test]
fn the_pairs_listed_are_marked_along_the_strip() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = listed(requests(&dir, 40));
    let marks = |scene: &Scene| scene.shelf.marks().len();
    assert_eq!(marks(&scene), 38);
    limits(&mut scene, "10");
    scene.press("2 over 10 µs");
    until(&mut scene, "2 of 38");
    assert_eq!(marks(&scene), 2);
    scene.press("Shut the list");
    scene.whole(vec![]);
    assert_eq!(marks(&scene), 0);
}

/// What there is over the list's rows, but for what is said of the limit.
fn stands(scene: &mut Scene) -> Vec<(String, egui::Rect)> {
    let nodes = scene.seen().0;
    let split = nodes.iter().find(|n| n.label == "Height of the shelf");
    let top = split.unwrap().rect.top();
    let list = nodes.iter().find(|n| n.role == Role::ListBox).unwrap().rect;
    let within = |r: egui::Rect| {
        r.top() > top && r.bottom() <= list.top() + 2.0 && r.right() <= list.right()
    };
    let named = nodes.into_iter().filter(|n| {
        let limits = n.label == LIMIT || n.label.contains(" over ");
        within(n.rect) && !limits && !n.label.is_empty() && n.role != Role::ListBox
    });
    named.map(|n| (n.label, n.rect)).collect()
}

/// Nor does anything lie past the window, or the limit's field on what is over it, however long the
/// reader's own words for it are.
#[test]
fn nothing_moves_as_a_figure_is_pressed_or_a_limit_set() {
    let dir = tempfile::tempdir().unwrap();
    let path = requests(&dir, 40);
    for wide in [640.0, 900.0, 1440.0] {
        let mut scene = placed(path.clone(), FIRST);
        scene.size.x = wide;
        scene.whole(vec![]);
        scene.whole(vec![pressed(Key::E)]);
        until(&mut scene, "all 38");
        scene.quiet();
        let mut was = stands(&mut scene);
        assert!(was.len() > 14, "{was:#?}");
        let same = |scene: &mut Scene, was: &[(String, egui::Rect)], what: &str| {
            let now = stands(scene);
            for (name, at) in was {
                // What the wider question says goes on, to what is under the limit.
                let there = now.iter().find(|n| n.0.starts_with(name.as_str()));
                let there = there.unwrap_or_else(|| panic!("{name} after {what}: {now:#?}"));
                assert_eq!(there.1.min, at.min, "{name} after {what} at {wide}");
            }
        };
        let long = "40.000000001";
        let spread = spread(&mut scene).0.x_range().expand(1.0);
        for typed in ["20", "95", "3.0001", "10.0001", "40.0001", "299.9999", long] {
            limits(&mut scene, typed);
            let nodes = scene.seen().0;
            let field = limit_field(&nodes).rect;
            let over = format!("over {typed}");
            let chip = nodes.iter().find(|n| n.label.contains(&over));
            let chip = chip.unwrap_or_else(|| panic!("{over}: {nodes:#?}")).rect;
            assert!(!field.intersects(chip), "{typed} at {wide}: {field} {chip}");
            let within = |r: egui::Rect| spread.contains(r.left()) && spread.contains(r.right());
            let both = within(field) && within(chip);
            assert!(both, "{typed} at {wide}: {field} {chip}");
            same(&mut scene, &was, typed);
        }
        limits(&mut scene, "20");
        scene.press("2 over 20 µs");
        until(&mut scene, "2 of 38");
        same(&mut scene, &was, "those over 20 µs alone");
        scene.press("2 over 20 µs");
        if wide == 1440.0 {
            scene.press("longest 300 µs");
            scene.whole(vec![]);
            assert!(!card(&mut scene).is_empty());
            // The marks at the list's right end go with it, as the card takes some of its width.
            let end = was.iter().find(|n| n.0.starts_with("Order: ")).unwrap().1;
            was.retain(|(_, at)| at.left() < end.left() || at.top() > end.bottom());
            same(&mut scene, &was, "longest");
        }
    }
}
