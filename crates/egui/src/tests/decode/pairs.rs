//! The time between two wires in a host's window: a reading that takes long, over a file whose
//! reads are held, and more pairs than the list holds. What it says of a short recording is held to
//! in crates/viewer/src/capture/tests/pairs.rs.

use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, pos2};
use egui_kittest::kittest::NodeT;
use escapement_tickwave_view::format::encode::{Options, encode};
use escapement_tickwave_view::format::model::{
    self, Channel, ChannelData, Digital, Ratio, Shaping, Source, SourceFormat,
};
use std::sync::OnceLock;

use super::super::{Gate, Opens, click, drag_with, gated};
use super::shelf::TIMING;
use super::*;
use crate::viewer::RETRY;
use crate::{CursorTools, Cursors, Overview};

pub(super) struct Timed {
    viewer: Viewer,
    state: ViewState,
    decode: Decode,
    decoded: DecodeState,
    pub shelf: ShelfState,
    cursors: Cursors,
}

pub(super) type H = Harness<'static, Timed>;

/// CLK, whose rises from 100 µs on are so many µs apart, as `encode` writes it: high for 5 µs.
fn clock(periods: impl Iterator<Item = i64>) -> Vec<u8> {
    let mut edges = vec![100, 105];
    for period in periods {
        let last = edges[edges.len() - 2];
        edges.extend([last + period, last + period + 5]);
    }
    let length = edges[edges.len() - 1] + 1000;
    let mhz = Ratio::integer(1_000_000).unwrap();
    let channel = Channel {
        name: "CLK".into(),
        source_name: "CLK".into(),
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
    let recording = model::Recording {
        timebase: mhz,
        length,
        channels: vec![channel],
        derived: vec![],
        sources: vec![Source::new(SourceFormat::Other("pairs-test".into()), mhz)],
    };
    encode(recording, &Options::default()).unwrap()
}

const LONG: usize = 1_200_000;

/// More periods than are read at a stretch, of 10 µs but for a few of the first and the last.
fn long() -> Vec<u8> {
    static LONG_ONE: OnceLock<Vec<u8>> = OnceLock::new();
    let period = |k: usize| match k {
        2 => 20,
        3 => 40,
        k if k == LONG - 1 => 900,
        _ => 10,
    };
    (LONG_ONE.get_or_init(|| clock((0..LONG).map(period)))).clone()
}

/// The list open on the periods of `file`'s clock, its reads through the gate.
pub(super) fn timed(file: Vec<u8>) -> (H, Opens) {
    timed_in(file, palette())
}

fn timed_in(file: Vec<u8>, palette: crate::Palette) -> (H, Opens) {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("clock.tickwave");
    std::fs::write(&path, &file).unwrap();
    let gate = Arc::new(Gate::default());
    let options = DecodeOptions::default();
    let recipe = Recipe::parse("").unwrap();
    let decode = Decode::start(&ctx, options, registry(), recipe, opening(path));
    until("the decode has the file", || finished(&decode));
    let host = Timed {
        decode,
        viewer: gated(&ctx, file, &gate, false),
        state: ViewState::default(),
        decoded: DecodeState::default(),
        shelf: ShelfState::default(),
        cursors: Cursors::default(),
    };
    let draw = move |ui: &mut egui::Ui, v: &mut Timed| {
        let graph = Graph::lanes_only(&v.viewer, &mut v.state, &palette)
            .lanes(&[0])
            .cursors(&mut v.cursors)
            .overview(Overview::default())
            .cursor_tools(CursorTools {
                pairs: Some(v.shelf.every_pair()),
                ..CursorTools::default()
            });
        ui.add(graph.decoded(&v.decode, &mut v.decoded).shelf(&mut v.shelf));
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1300.0, 900.0))
        .build_ui_state(draw, host);
    waits(&mut h, "the foot", |h| h.query_by_label(TIMING).is_some());
    (h, Opens(gate))
}

/// Steps until `done`.
#[track_caller]
pub(super) fn waits(h: &mut H, what: &str, mut done: impl FnMut(&H) -> bool) {
    let t = Instant::now();
    while !done(h) {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "{what}: {:#?}",
            heard(h)
        );
        h.step();
        std::thread::sleep(Duration::from_millis(1));
    }
}

pub(super) fn steps_for(h: &mut H, time: Duration) {
    let t = Instant::now();
    while t.elapsed() < time {
        h.step();
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// What the nodes over the list's rows say, and those in sight.
pub(super) fn heard(h: &H) -> Vec<String> {
    let nodes = h.query_all(egui_kittest::kittest::by().recursive(true));
    let says = |n: egui_kittest::Node<'_>| {
        let node = n.accesskit_node();
        let says = node.label().or_else(|| node.value());
        says.map(|says| says.replace('\u{a0}', " "))
    };
    nodes.filter_map(says).collect()
}

/// Lets a read at a time through until some of the pairs are counted.
fn some(h: &mut H, gate: &Gate) {
    waits(h, "some of them", |h| {
        gate.pass(1);
        tally(h).ends_with(" so far")
    });
}

/// How many there are, as it says.
pub(super) fn tally(h: &H) -> String {
    let tallies = ["all ", "the first ", "the longest ", "the shortest "];
    let of = |says: &String| {
        let known = tallies.iter().any(|t| says.starts_with(t));
        let figure = says.starts_with(|c: char| c.is_ascii_digit());
        known || figure && (says.ends_with(" so far") || says.contains(" of "))
    };
    heard(h).into_iter().find(of).unwrap_or_default()
}

pub(super) fn rows(h: &H) -> Vec<String> {
    let rows = h.query_all_by_role(Role::ListBoxOption);
    let says = rows.filter_map(|n| n.accesskit_node().label());
    says.map(|l| l.replace('\u{a0}', " ")).collect()
}

/// While they are read they are counted and listed so far. Escape stops it there, and Read on takes
/// it to its end.
#[test]
fn a_long_reading_counts_so_far_and_can_be_stopped() {
    let (mut h, gate) = timed(long());
    gate.0.close();
    h.get_by_label(TIMING).click();
    some(&mut h, &gate.0);
    assert!(rows(&h)[0].starts_with("100 µs  10 µs"), "{:?}", rows(&h));
    // It is said how far it has come once it has taken a while.
    waits(&mut h, "Stop", |h| h.query_by_label("Stop").is_some());
    assert!(h.state().shelf.focused(), "in the list");
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.query_by_label("Read on").is_some());
    assert!(h.state().shelf.focused(), "in the list still");
    // With nothing to stop it goes back to the plot.
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(!h.state().shelf.focused());
    assert!(h.query_by_label("Read on").is_some());

    // What it was at is read to its end, and no more.
    gate.0.open();
    steps_for(&mut h, Duration::from_millis(600));
    assert!(tally(&h).ends_with(" so far"), "{}", tally(&h));
    h.get_by_label("Read on").click();
    waits(&mut h, "the rest", |h| {
        tally(h) == "the first 10,000 of 1,200,000"
    });
    assert!(h.query_by_label("Read on").is_none() && h.query_by_label("Stop").is_none());
}

/// Escape on the plot too stops it first, and takes the cursors once there is nothing to stop.
#[test]
fn escape_on_the_plot_stops_the_reading_before_it_takes_the_cursors() {
    let (mut h, gate) = timed(long());
    h.state_mut().cursors.place_at(1000);
    gate.0.close();
    h.get_by_label(TIMING).click();
    some(&mut h, &gate.0);
    let plot = h.get_by_label_contains("Plot.").rect();
    click(&mut h, plot.center());
    h.run_steps(2);
    assert!(!h.state().shelf.focused());
    let placed = h.state().cursors.ticks();
    assert!(placed[0].is_some());
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.query_by_label("Read on").is_some());
    assert_eq!(h.state().cursors.ticks(), placed);
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert_eq!(h.state().cursors.ticks(), [None, None]);
}

/// Where the spread stands.
fn spread(h: &H) -> Rect {
    h.get_by_label_contains("How long the pairs are").rect()
}

/// Every text drawn, and the middle of each.
fn texts(h: &H) -> Vec<(String, Pos2)> {
    let texts = super::super::flat(&h.output().shapes);
    let texts = texts.iter().filter_map(|s| match &s.shape {
        egui::Shape::Text(t) => {
            let says = t.galley.text().to_owned();
            Some((says, t.visual_bounding_rect().center()))
        }
        _ => None,
    });
    texts.collect()
}

/// The times along the spread, and where.
fn scale(h: &H) -> Vec<(String, i32)> {
    let mut under = spread(h);
    under.min.y = under.max.y - 17.0;
    let texts = texts(h).into_iter().filter(|(_, at)| under.contains(*at));
    texts
        .map(|(says, at)| (says, at.x.round() as i32))
        .collect()
}

fn button(h: &mut H, pos: Pos2, pressed: bool) {
    h.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
    h.step();
}

/// Though more is read, which has a longer one, the scale stands while the limit is in hand, and is
/// another once it's let go, though that be where it was.
#[test]
fn the_scale_stands_while_the_limit_is_in_hand() {
    let (mut h, gate) = timed(long());
    gate.0.close();
    h.get_by_label(TIMING).click();
    some(&mut h, &gate.0);
    h.run_steps(3);
    let (at, was) = (spread(&h), scale(&h));
    assert!(was.len() > 1, "{was:?}");
    let low = at.bottom() - 24.0;
    let rest = pos2(at.right() - 8.0, low);
    let to = pos2(at.center().x, low);
    h.hover_at(rest);
    h.step();
    button(&mut h, rest, true);
    h.hover_at(to);
    h.run_steps(2);
    let over = |h: &H, n: &str| heard(h).iter().any(|l| l.starts_with(n));
    // Of 10, 20 and 40 µs, between the last two.
    waits(&mut h, "one over", |h| over(h, "1 over "));
    gate.0.open();
    waits(&mut h, "all of them", |h| {
        tally(h) == "the first 10,000 of 1,200,000"
    });
    assert!(over(&h, "2 over "), "{:#?}", heard(&h));
    assert_eq!(scale(&h), was);
    let off = pos2(at.right() + 40.0, low);
    h.hover_at(off);
    h.step();
    button(&mut h, off, false);
    h.run_steps(2);
    assert!(!over(&h, "2 over "), "none again");
    assert_ne!(scale(&h), was);
}

/// What was read before stands, and is said to be only that. One that fails at once says why too.
/// Either goes on by itself once the file can be read again, each pair counted once.
#[test]
fn a_reading_that_fails_says_why_and_goes_on() {
    let (mut h, gate) = timed(long());
    gate.0.close();
    h.get_by_label(TIMING).click();
    some(&mut h, &gate.0);
    let why = |h: &H| heard(h).into_iter().find(|says| says == "unreadable");
    assert_eq!(why(&h), None);
    gate.0.fail(true);
    gate.0.open();
    waits(&mut h, "why", |h| why(h).is_some());
    h.run_steps(3);
    assert!(tally(&h).ends_with(" so far"), "{:#?}", heard(&h));
    assert!(!rows(&h).is_empty());
    for name in ["Stop", "Read on"] {
        assert!(h.query_by_label(name).is_none(), "{name}");
    }
    gate.0.fail(false);
    let all = |h: &H| tally(h) == "the first 10,000 of 1,200,000";
    waits(&mut h, "all of them", all);
    assert_eq!(why(&h), None);

    gate.0.fail(true);
    let takes = |h: &mut H, now: &str, then: &str| {
        h.get_by_label(&format!("To which of its edges: {now}"))
            .click();
        h.run_steps(3);
        h.get_by_role_and_label(Role::Button, then).click();
        h.run_steps(3);
    };
    takes(&mut h, "rises", "falls");
    waits(&mut h, "why once more", |h| {
        why(h).is_some() && tally(h).is_empty()
    });
    let (tries, since) = (gate.0.failed(), Instant::now());
    steps_for(&mut h, Duration::from_millis(500));
    // A few reads each time it goes again, which can be once while these frames are drawn.
    let times = 1.0 + since.elapsed().as_secs_f64() / RETRY;
    let more = gate.0.failed() - tries;
    assert!(
        more as f64 <= 8.0 * times,
        "{more} reads, one after the other"
    );
    gate.0.fail(false);
    waits(&mut h, "all of them", |h| {
        tally(h) == "the first 10,000 of 1,200,001"
    });
    assert_eq!(why(&h), None);
}

/// The reader can stop one that fails too, and it stands stopped.
#[test]
fn a_reading_that_fails_can_be_stopped() {
    let (mut h, gate) = timed(long());
    gate.0.close();
    h.get_by_label(TIMING).click();
    some(&mut h, &gate.0);
    gate.0.fail(true);
    gate.0.open();
    let why = |h: &H| heard(h).iter().any(|says| says == "unreadable");
    waits(&mut h, "why", why);
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.query_by_label("Read on").is_some() && !why(&h));
    gate.0.fail(false);
    h.get_by_label("Read on").click();
    waits(&mut h, "all of them", |h| {
        tally(h) == "the first 10,000 of 1,200,000"
    });
}

/// E pressed with B in hand is of the edge that B is let go on.
#[test]
fn every_pair_waits_for_the_cursor_to_land() {
    let (mut h, _gate) = timed(clock([50, 50, 50, 50].into_iter()));
    h.state_mut()
        .cursors
        .place_on([(100, Some(0)), (150, Some(0))]);
    h.run_steps(5);
    let drawn = |word: &str| {
        let mut all = texts(&h).into_iter();
        all.find(|(says, _)| says.starts_with(word)).unwrap().1
    };
    let from = drawn("B ");
    // From a rise to the fall after the next.
    let by = (drawn("1.1") - drawn("0.1")) * (205.0 - 150.0) / 1000.0;
    drag_with(&mut h, from, by, 6, |h| {
        h.key_press(Key::E);
        h.run_steps(5);
        assert_eq!(h.state().shelf.opened(), None);
    });
    waits(&mut h, "the pairs", |h| tally(h) == "all 5");
    assert_eq!(h.state().cursors.ticks(), [Some(100), Some(205)]);
    for says in [
        "From which of its edges: rises",
        "To which of its edges: falls",
    ] {
        assert!(h.query_by_label(says).is_some(), "{says}: {:#?}", heard(&h));
    }
}

/// What is opened while the edges at the cursors are looked for stays open.
#[test]
fn what_is_opened_after_every_pair_stays() {
    let (mut h, gate) = timed(clock([50, 50, 50, 50].into_iter()));
    h.state_mut()
        .cursors
        .place_on([(100, Some(0)), (150, Some(0))]);
    h.run_steps(5);
    gate.0.close();
    h.key_press(Key::E);
    waits(&mut h, "the edges looked for", |_| gate.0.holding() > 0);
    h.state_mut().shelf.open(Some(List::Find));
    h.run_steps(2);
    gate.0.open();
    steps_for(&mut h, Duration::from_millis(200));
    assert_eq!(h.state().shelf.opened(), Some(&List::Find));
}

/// Shut while it is read the list reads no further, and goes on where it stood once it's opened.
#[test]
fn shut_while_it_reads_it_goes_on_from_there() {
    let (mut h, gate) = timed(long());
    gate.0.close();
    h.get_by_label(TIMING).click();
    some(&mut h, &gate.0);
    h.get_by_label(TIMING).click();
    h.run_steps(3);
    gate.0.open();
    steps_for(&mut h, Duration::from_millis(300));
    // Were it read from the start again, no pair would be counted while the reads are held.
    gate.0.close();
    h.get_by_label(TIMING).click();
    h.run_steps(3);
    assert!(tally(&h).ends_with(" so far"), "{:#?}", heard(&h));
    gate.0.open();
    waits(&mut h, "the rest", |h| {
        tally(h) == "the first 10,000 of 1,200,000"
    });
}

/// Chooses `then` for the order that `now` says.
fn order(h: &mut H, now: &str, then: &str) {
    h.get_by_label(&format!("Order: {now}")).click();
    h.run_steps(3);
    h.get_by_label(then).click();
    h.run_steps(3);
}

/// Types `text` as the limit and takes it.
fn limit(h: &mut H, text: &str) {
    let field = h.get_by_role_and_label(Role::TextInput, "Limit").rect();
    click(h, field.center());
    h.run_steps(2);
    h.event(Event::Text(text.into()));
    h.step();
    h.key_press(Key::Enter);
    h.run_steps(3);
}

/// 10,500 periods of 10 µs, then 1,500 of 20, one of 45 and another of 10.
#[test]
fn of_more_pairs_than_are_listed_each_can_be_gone_to() {
    let some = [(10, 10_500), (20, 1500), (45, 1), (10, 1)];
    let periods = some
        .into_iter()
        .flat_map(|(t, n)| std::iter::repeat_n(t, n));
    let (mut h, gate) = timed(clock(periods));
    h.get_by_label(TIMING).click();
    waits(&mut h, "all of them", |h| {
        tally(h) == "the first 10,000 of 12,002"
    });
    order(&mut h, "In order of time", "Longest first");
    assert_eq!(tally(&h), "the longest 1,000 of 12,002");
    assert!(
        rows(&h)[0].starts_with("135.100 ms  45 µs"),
        "{:?}",
        rows(&h)
    );
    order(&mut h, "Longest first", "Shortest first");
    assert_eq!(tally(&h), "the shortest 1,000 of 12,002");
    order(&mut h, "Shortest first", "In order of time");

    // The longest, by its bar: it lies in none of the rows.
    let at = spread(&h);
    let scale = escapement_tickwave_present::spread::Spread::of(10, 45, None);
    let bar = pos2(
        at.left() + scale.at(45.0) as f32 * at.width() + 1.0,
        at.bottom() - 20.0,
    );
    click(&mut h, bar);
    waits(&mut h, "its card", |h| {
        h.query_by_label("What it holds").is_some()
    });
    assert!(
        heard(&h).contains(&"to the next, 45 µs".to_owned()),
        "{:#?}",
        heard(&h)
    );
    let places = |h: &H| {
        heard(h)
            .into_iter()
            .filter(|l| l.ends_with(" of 10,000"))
            .count()
    };
    assert_eq!(places(&h), 0);

    // Neither the first nor the longest hold all of those over a limit, so they are read for, and
    // till then the rows stay.
    limit(&mut h, "15");
    gate.0.close();
    h.get_by_label_contains("1,501 over 15").click();
    h.run_steps(5);
    assert!(!rows(&h).is_empty());
    gate.0.open();
    waits(&mut h, "those over it", |h| {
        heard(h).contains(&"1,501 of 1,501".to_owned())
    });
    assert_eq!(tally(&h), "1,501 of 12,002");
    h.get_by_role(Role::ListBox).focus();
    h.run_steps(2);
    h.key_press(Key::Home);
    h.run_steps(3);
    let first = rows(&h).remove(0);
    assert!(first.starts_with("105.100 ms  20 µs"), "{first}");
}

/// A card's count between its arrows stays clear of them, however many there are.
#[test]
fn a_long_count_keeps_off_the_arrows_beside_it() {
    let mut large = palette();
    large.figures.size *= 1.5;
    let (mut h, _gate) = timed_in(long(), large);
    h.get_by_label(TIMING).click();
    waits(&mut h, "all of them", |h| {
        tally(h) == "the first 10,000 of 1,200,000"
    });
    let list = h.get_by_role(Role::ListBox).rect();
    click(&mut h, list.left_top() + egui::vec2(60.0, 40.0));
    waits(&mut h, "its card", |h| {
        h.query_by_label("Next pair").is_some()
    });
    let texts = super::super::flat(&h.output().shapes);
    let counted = (texts.iter()).find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == "of 10,000" => Some(t.visual_bounding_rect()),
        _ => None,
    });
    let counted = counted.expect("in two lines").x_range();
    let arrow = |name| h.get_by_role_and_label(Role::Button, name).rect();
    let clear = [
        counted.min - arrow("Previous pair").right(),
        arrow("Next pair").left() - counted.max,
    ];
    assert!(clear.iter().all(|&by| by > 7.0), "{clear:?}");
}

/// How many are on either side of the limit stand by it, and a press on one lists those alone and has that
/// side be the wrong one, till the other is pressed: a time can be too short as well as too long.
#[test]
fn a_limit_has_two_sides_and_the_one_pressed_is_wrong() {
    let some = [(10, 10_500), (5, 3), (20, 1500)];
    let periods = some
        .into_iter()
        .flat_map(|(t, n)| std::iter::repeat_n(t, n));
    let (mut h, gate) = timed(clock(periods));
    h.get_by_label(TIMING).click();
    waits(&mut h, "all of them", |h| {
        tally(h) == "the first 10,000 of 12,003"
    });
    limit(&mut h, "8");
    let wrong = |h: &H, side: &str| rows(h).iter().filter(|r| r.contains(side)).count();
    assert_eq!(wrong(&h, "over 8"), rows(&h).len());
    let press = |h: &mut H, chip: &str| {
        h.get_by_label_contains(chip).click();
        h.run_steps(3);
    };
    press(&mut h, "3 under 8");
    assert_eq!(tally(&h), "3 of 12,003");
    let three = rows(&h);
    assert_eq!((three.len(), wrong(&h, "under 8")), (3, 3), "{three:?}");
    press(&mut h, "3 under 8");
    assert_eq!(tally(&h), "the first 10,000 of 12,003");
    assert_eq!((wrong(&h, "over 8"), wrong(&h, "under 8")), (0, 0));

    // More than the shortest that are held are under it: they are read for.
    limit(&mut h, "15");
    gate.0.close();
    press(&mut h, "10,503 under 15");
    gate.0.open();
    waits(&mut h, "those under it", |h| {
        tally(h) == "the first 10,000 of 10,503"
    });
    order(&mut h, "In order of time", "Shortest first");
    assert_eq!(wrong(&h, "under 15"), rows(&h).len());
    assert!(rows(&h)[0].contains("5 µs"), "{:?}", rows(&h));
    press(&mut h, "1,500 over 15");
    waits(&mut h, "those over it", |h| tally(h).ends_with(" of 1,500"));
    assert_eq!(wrong(&h, "over 15"), rows(&h).len());
}
