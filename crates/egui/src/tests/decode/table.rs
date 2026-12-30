//! The list A to B in a host's window: reading that takes long, over a file whose reads are held.

use egui::Key;
use egui::accesskit::Role;
use egui_kittest::kittest::NodeT;

use super::super::{Gate, Opens, gated};
use super::*;
use crate::Cursors;

struct Listing {
    viewer: Viewer,
    state: ViewState,
    decode: Decode,
    decoded: DecodeState,
    shelf: ShelfState,
    cursors: Cursors,
}

const A: i64 = 48_000;
const WIRES: [usize; 2] = [3, 4];

/// The list open over the energy fixture with A placed and B at `b`, nothing kept of what is read.
fn listing(b: i64) -> (Harness<'static, Listing>, Opens) {
    let ctx = egui::Context::default();
    let path = fixture().with_file_name("energy.tickwave");
    let gate = Arc::new(Gate::default());
    let viewer = gated(&ctx, std::fs::read(&path).unwrap(), &gate, false);
    let recipe = Recipe::parse("").unwrap();
    let options = DecodeOptions::default();
    let host = Listing {
        decode: Decode::start(&ctx, options, registry(), recipe, opening(path)),
        viewer,
        state: ViewState::default(),
        decoded: DecodeState::default(),
        shelf: ShelfState::default(),
        cursors: Cursors::default(),
    };
    let draw = |ui: &mut egui::Ui, v: &mut Listing| {
        let palette = palette();
        let graph = Graph::new(&v.viewer, &mut v.state, &palette, 0)
            .lanes(&WIRES)
            .cursors(&mut v.cursors);
        ui.add(graph.decoded(&v.decode, &mut v.decoded).shelf(&mut v.shelf));
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1300.0, 900.0))
        .build_ui_state(draw, host);
    for tick in [A, b] {
        h.state_mut().cursors.place_at(tick);
    }
    // With no cursor on the plot it would shut again.
    h.run_steps(2);
    h.state_mut().shelf.open(Some(List::Cursors));
    (h, Opens(gate))
}

fn rows(h: &Harness<'_, Listing>) -> Vec<String> {
    let rows = h.query_all_by_role(Role::Row);
    let says = rows.filter_map(|n| n.accesskit_node().label());
    says.map(|l| l.replace('\u{a0}', " ")).collect()
}

fn until(h: &mut Harness<'_, Listing>, what: &str, done: impl Fn(&Harness<'_, Listing>) -> bool) {
    let t = Instant::now();
    while !done(h) {
        let rows = rows(h);
        assert!(t.elapsed() < Duration::from_secs(20), "{what}: {rows:#?}");
        h.step();
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Figures that fail to read say why, and are read again, though not in every frame, once the file
/// can be.
#[test]
fn figures_that_fail_come_once_the_file_can_be_read() {
    let (mut h, gate) = listing(96_000);
    until(&mut h, "the figures", |h| whole(h, "50"));
    gate.0.fail(true);
    h.state_mut().cursors.put_at(1, 192_000);
    let why = |h: &Harness<'_, Listing>| rows(h).iter().any(|row| row.contains("unreadable"));
    until(&mut h, "why", |h| why(h) && !h.state().shelf.reading().0);
    let tries = gate.0.failed();
    // Each a quarter of a second by egui's time.
    for _ in 0..6 {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(why(&h) && !whole(&h, "150"));
    assert_eq!(gate.0.failed(), tries);
    gate.0.fail(false);
    until(&mut h, "the figures", |h| whole(h, "150") && !why(h));
}

/// The channel's statistics are in, over `samples`.
fn whole(h: &Harness<'_, Listing>, samples: &str) -> bool {
    let of = format!("of {samples} samples");
    rows(h).iter().any(|row| row.contains(&of))
}

/// Escape stops a reading that takes long, and only then goes back to the plot. The cursors stay,
/// and Read on, which stands there once it is stopped, reads the rest.
#[test]
fn escape_stops_a_long_reading_and_read_on_goes_on() {
    let (mut h, gate) = listing(96_000);
    until(&mut h, "the figures", |h| whole(h, "50"));
    assert!(h.query_by_label("Read on").is_none());

    gate.0.close();
    h.state_mut().cursors.put_at(1, 192_000);
    let held = |h: &Harness<'_, Listing>| {
        gate.0.holding() > 0 && !rows(h).iter().any(|row| row.contains("samples"))
    };
    until(&mut h, "the old figures gone", held);
    assert!(h.state().shelf.focused(), "in the list");
    let cursors = h.state().cursors.ticks();
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.query_by_label("Read on").is_some());
    assert!(h.state().shelf.focused(), "in the list still");
    assert_eq!(h.state().cursors.ticks(), cursors);

    // Nothing is read until it is asked for.
    gate.0.open();
    h.run_steps(20);
    assert!(!whole(&h, "150"), "{:#?}", rows(&h));
    h.get_by_label("Read on").click();
    until(&mut h, "the rest", |h| whole(h, "150"));
    assert!(h.query_by_label("Read on").is_none());
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(!h.state().shelf.focused(), "with nothing to stop");
    assert_eq!(h.state().cursors.ticks(), cursors);
}

/// Turned to count from falls, a wire's figures from rises are gone at once, however long the
/// others take.
#[test]
fn figures_counted_from_rises_dont_stand_under_falls() {
    let (mut h, gate) = listing(960_000);
    until(&mut h, "the figures", |h| whole(h, "950"));
    let wires = |h: &Harness<'_, Listing>, what: &str| {
        let rows = rows(h);
        rows.iter().filter(|row| row.contains(what)).count()
    };
    let counted = wires(&h, ", rises ");
    assert!(counted > 0, "{:#?}", rows(&h));

    gate.0.close();
    h.get_by_label_contains("rises, the periods").click();
    h.run_steps(2);
    let now = rows(&h);
    assert_eq!(wires(&h, ", falls \u{2026}"), counted, "{now:#?}");
    gate.0.open();
    until(&mut h, "the falls", |h| wires(h, "\u{2026}") == 0);
}

/// Rises and falls take every sample, so none is read for them before the reader asks. Escape stops
/// the reading as it does any other.
#[test]
fn rises_and_falls_are_read_while_they_are_asked_for() {
    const OPENS: &str = "Rise and fall times of V";
    let (mut h, gate) = listing(960_000);
    until(&mut h, "the figures and the small traces", |h| {
        whole(h, "950") && !h.state().shelf.reading().0
    });
    let timed = |h: &Harness<'_, Listing>| {
        let rows = rows(h).into_iter();
        rows.filter(|row| row.contains(" of V, "))
            .collect::<Vec<_>>()
    };
    gate.0.close();
    h.run_steps(20);
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(gate.0.holding(), 0, "nothing is read");
    assert!(!h.state().shelf.reading().1, "nor was it");
    assert!(timed(&h).is_empty());

    h.get_by_label(OPENS).click();
    until(&mut h, "the reading", |_| gate.0.holding() > 0);
    let waits = "\u{2026} of V, shortest \u{2026}, median \u{2026}, longest \u{2026}";
    assert_eq!(timed(&h), [waits; 2]);
    h.run_steps(3);
    std::thread::sleep(Duration::from_millis(150));
    h.get_by_role(Role::Region).focus();
    h.run_steps(3);
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.query_by_label("Read on").is_some());
    gate.0.open();
    h.run_steps(20);
    assert_eq!(timed(&h), [waits; 2], "stopped");
    h.get_by_label("Read on").click();
    until(&mut h, "the times", |h| {
        !timed(h).concat().contains('\u{2026}')
    });
    assert_eq!(timed(&h).len(), 2);
}
