//! A graph's rows: analog and digital interleaved in the host's order, each a height the reader
//! sets by the handle on its lower edge, the graph's least height, and the row of a channel this
//! version can't read.

use std::path::PathBuf;

use egui::{Key, Modifiers, Rect, vec2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};

use super::*;
use crate::Window;
use crate::draw::UNAVAILABLE;

/// The DIO lanes' channels, from DIO0.
const DIO: [usize; 4] = LANES;

/// The fixture's I trace and four lanes, drawn once its answer is in.
fn drawing() -> (Harness<'static, Host>, Arc<Gate>) {
    let (mut h, gate) = showing(fixture().write(), ViewState::default(), true);
    wait(&mut h);
    (h, gate)
}

/// The four lanes alone, no height given.
fn lanes_alone() -> (Harness<'static, Host>, Arc<Gate>) {
    let (mut h, gate) = drawing();
    (h.state_mut().trace, h.state_mut().flag) = (None, None);
    h.run_steps(2);
    (h, gate)
}

/// The rows' rects from the top.
fn rows(h: &Harness<'_, Host>) -> Vec<Rect> {
    let l = drawn(h).layout;
    l.order.iter().map(|&r| l.row(r)).collect()
}

/// The handle on the lower edge of the row whose channel is named `name`.
fn handle(h: &Harness<'_, Host>, name: &str) -> Rect {
    h.get_by_label(&format!("Height of {name}")).rect()
}

/// A drag of the handle on `name`'s row by `dy` points.
fn drag_handle(h: &mut Harness<'_, Host>, name: &str, dy: f32) {
    let at = handle(h, name).center();
    drag(h, at, vec2(0.0, dy), 4);
    h.run_steps(2);
}

fn key(h: &mut Harness<'_, Host>, modifiers: Modifiers, key: Key) {
    h.key_press_modifiers(modifiers, key);
    h.run_steps(2);
}

/// Each rect's top is the one before's bottom.
fn stacked(rects: &[Rect]) -> bool {
    rects
        .windows(2)
        .all(|p| (p[0].bottom() - p[1].top()).abs() < 0.01)
}

/// Where the text `text` was painted.
fn painted(h: &Harness<'_, Host>, text: &str) -> Vec<Rect> {
    (texts(h).into_iter())
        .filter(|(t, _)| t == text)
        .map(|(_, r)| r)
        .collect()
}

/// The rows follow the host's order, a lane above the trace and another under it, and those it
/// leaves out after; each lane's name beside it. Without an order the trace comes first.
#[test]
fn rows_interleave_in_the_order_the_host_gives() {
    let (mut h, _gate) = drawing();
    h.state_mut().order = vec![DIO[1], I, DIO[0]];
    h.run_steps(2);
    let l = drawn(&h).layout;
    let from_top = [l.lanes[1], l.traces[0], l.lanes[0], l.lanes[2], l.lanes[3]];
    assert_eq!(rows(&h), from_top);
    assert!(stacked(&from_top), "{from_top:?}");
    assert!((from_top[0].top() - l.rect.top()).abs() < 0.01);
    assert!((from_top[4].bottom() - l.axis.top()).abs() < 0.01);
    for lane in [l.lanes[0], l.lanes[1]] {
        assert!((lane.height() - 24.0).abs() < 0.01, "{lane:?}");
    }
    let name = painted(&h, "DIO1");
    assert!(
        name.iter().any(|r| r.center().y > l.lanes[1].top()
            && r.center().y < l.lanes[1].bottom()
            && r.right() <= l.plot.left()),
        "{name:?} beside {:?}",
        l.lanes[1]
    );

    h.state_mut().order.clear();
    h.run_steps(2);
    let l = drawn(&h).layout;
    let from_top = [l.traces[0], l.lanes[0], l.lanes[1], l.lanes[2], l.lanes[3]];
    assert_eq!(rows(&h), from_top);
    assert!(stacked(&from_top));
    assert!((l.traces[0].top() - l.rect.top()).abs() < 0.01);
}

/// Vertical ink lines at `x`, a marker's: the y spans they cover.
fn lines_at(h: &Harness<'_, Host>, x: f32) -> Vec<(f32, f32)> {
    let ink = palette().ink;
    (shapes(h).into_iter())
        .filter_map(|s| match s.shape {
            egui::Shape::LineSegment {
                points: [a, b],
                stroke,
            } if stroke.color == ink && (a.x - x).abs() < 1.0 && (b.x - x).abs() < 1.0 => {
                Some((a.y.min(b.y), a.y.max(b.y)))
            }
            _ => None,
        })
        .collect()
}

/// With markers, labels sit at the top of a first trace, which keeps room for them, or over a
/// first lane in a band of their own, where a lane leaves the trace no label room. Marker lines
/// cross the band and the trace, not the lanes.
#[test]
fn a_first_lane_takes_the_marker_labels_band_and_a_first_trace_keeps_their_room() {
    let mut cap = fixture();
    cap.markers = vec![(2 * SECOND, 1, "one".into())];
    let (mut h, _gate) = showing(cap.write(), ViewState::default(), true);
    wait(&mut h);
    h.step();
    let l = drawn(&h).layout;
    assert!(
        (l.traces[0].top() - l.rect.top()).abs() < 0.01,
        "first trace"
    );
    let headroom = drawn(&h).y;
    h.state_mut().order = vec![DIO[0]];
    h.run_steps(2);
    assert!(
        drawn(&h).y.1 < headroom.1,
        "{:?} with no label room under {headroom:?}",
        drawn(&h).y
    );
    let l = drawn(&h).layout;
    let x = {
        let w = drawn(&h).window;
        l.plot.left() + (2 * SECOND - w.start) as f32 / (w.end - w.start) as f32 * l.plot.width()
    };
    let lines = lines_at(&h, x);
    assert!(!lines.is_empty(), "the marker's line at {x}");
    for (a, b) in &lines {
        for lane in &l.lanes {
            assert!(
                *b <= lane.top() + 0.01 || *a >= lane.bottom() - 0.01,
                "{a}..{b} over {lane:?}"
            );
        }
    }
    assert!(
        lines
            .iter()
            .any(|(a, b)| *a <= l.traces[0].top() + 0.01 && *b >= l.traces[0].bottom() - 0.01)
    );
    let band = crate::graph::LABEL_TOP + 3.0 * l.label_row;
    assert!(
        (l.lanes[0].top() - l.rect.top() - band).abs() < 0.01,
        "{:?} under a band of {band}",
        l.lanes[0]
    );
    let label = painted(&h, "one");
    assert!(
        label.iter().all(|r| r.bottom() <= l.lanes[0].top()),
        "{label:?} over {:?}",
        l.lanes[0]
    );
}

/// Lanes alone and no height given: a drag on a lane's handle sets its height, the graph growing
/// with it, held to 24 to 400; the reader's height lands in `ViewState::heights`.
#[test]
fn a_drag_on_a_lanes_handle_sets_its_height() {
    let (mut h, _gate) = lanes_alone();
    let tall = drawn(&h).layout.rect.height();
    drag_handle(&mut h, "DIO0", 30.0);
    let l = drawn(&h).layout;
    assert!(
        (l.lanes[0].height() - 54.0).abs() < 0.01,
        "{:?}",
        l.lanes[0]
    );
    assert_eq!(h.state().state.heights.get(&DIO[0]), Some(&54.0));
    assert!(
        (l.rect.height() - tall - 30.0).abs() < 0.01,
        "the graph grows"
    );
    assert!(stacked(&rows(&h)));
    assert!((l.lanes[1].height() - 24.0).abs() < 0.01);
    drag_handle(&mut h, "DIO0", 500.0);
    assert_eq!(h.state().state.heights.get(&DIO[0]), Some(&400.0));
    drag_handle(&mut h, "DIO0", -600.0);
    assert_eq!(h.state().state.heights.get(&DIO[0]), Some(&24.0));
}

/// A focused handle: ↓ and ↑ move its edge four points, sixteen with Shift; Home and End give the
/// row its least and greatest height; Enter its default, as a double click does.
#[test]
fn a_focused_handle_takes_the_arrows_home_end_and_enter() {
    let (mut h, _gate) = lanes_alone();
    let height = |h: &Harness<'_, Host>| drawn(h).layout.lanes[1].height();
    h.get_by_label("Height of DIO1").focus();
    h.run_steps(2);
    // The press alone, so a single frame takes it.
    let down = |pressed| egui::Event::Key {
        key: Key::ArrowDown,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    h.event(down(true));
    h.step();
    assert!(
        (height(&h) - 28.0).abs() < 0.01,
        "drawn in the frame of the key: {}",
        height(&h)
    );
    h.event(down(false));
    h.step();
    key(&mut h, Modifiers::SHIFT, Key::ArrowDown);
    assert!((height(&h) - 44.0).abs() < 0.01, "{}", height(&h));
    key(&mut h, Modifiers::NONE, Key::ArrowUp);
    assert!((height(&h) - 40.0).abs() < 0.01, "{}", height(&h));
    assert_eq!(
        h.get_by_label("Height of DIO1")
            .accesskit_node()
            .numeric_value(),
        Some(40.0)
    );
    key(&mut h, Modifiers::NONE, Key::End);
    assert!((height(&h) - 400.0).abs() < 0.01, "{}", height(&h));
    key(&mut h, Modifiers::NONE, Key::Home);
    assert!((height(&h) - 24.0).abs() < 0.01, "{}", height(&h));
    key(&mut h, Modifiers::NONE, Key::End);
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert!((height(&h) - 24.0).abs() < 0.01, "{}", height(&h));
    assert_eq!(h.state().state.heights.get(&DIO[1]), None, "the default");
    assert!(h.get_by_label("Height of DIO1").is_focused());

    h.state_mut().state.heights.insert(DIO[1], 100.0);
    h.run_steps(2);
    let at = handle(&h, "DIO1").center();
    for _ in 0..2 {
        button(&mut h, at, true);
        button(&mut h, at, false);
    }
    h.run_steps(2);
    assert_eq!(h.state().state.heights.get(&DIO[1]), None, "a double click");
}

/// In a graph of a fixed height, the trace taking what the lanes leave, a handle trades height
/// with the row below, so the total holds; the last row has no handle. Enter gives a lane its
/// default from the row below too.
#[test]
fn in_a_graph_of_a_fixed_height_a_handle_trades_with_the_row_below() {
    let (mut h, _gate) = drawing();
    let before = drawn(&h).layout;
    assert!(h.query_by_label("Height of DIO3").is_none(), "the last row");
    drag_handle(&mut h, "I", -30.0);
    let l = drawn(&h).layout;
    assert_eq!(l.rect, before.rect, "the total holds");
    let trace = before.traces[0].height() - 30.0;
    assert!(
        (l.traces[0].height() - trace).abs() < 0.01,
        "{:?}",
        l.traces[0]
    );
    assert!(
        (l.lanes[0].height() - 54.0).abs() < 0.01,
        "{:?}",
        l.lanes[0]
    );
    assert!((l.lanes[1].height() - 24.0).abs() < 0.01);
    assert!(stacked(&rows(&h)));
    // DIO0 can give no more than its 24.
    drag_handle(&mut h, "I", 100.0);
    let l = drawn(&h).layout;
    assert!(
        (l.lanes[0].height() - 24.0).abs() < 0.01,
        "{:?}",
        l.lanes[0]
    );
    assert!((l.traces[0].height() - before.traces[0].height()).abs() < 0.01);

    drag_handle(&mut h, "DIO0", 30.0);
    let l = drawn(&h).layout;
    assert!(
        (l.lanes[0].height() - 24.0).abs() < 0.01,
        "DIO1 under it can't give"
    );
    drag_handle(&mut h, "I", -30.0);
    h.get_by_label("Height of DIO0").focus();
    h.run_steps(2);
    key(&mut h, Modifiers::NONE, Key::Enter);
    let l = drawn(&h).layout;
    assert!(
        (l.lanes[0].height() - 24.0).abs() < 0.01,
        "{:?}",
        l.lanes[0]
    );
    assert!(
        (l.lanes[1].height() - 54.0).abs() < 0.01,
        "{:?}",
        l.lanes[1]
    );
    assert_eq!(l.rect, before.rect);
}

/// A height for a channel the graph draws no row for changes nothing; one past a row's limits
/// draws at the limit; and without handles the rows have none.
#[test]
fn a_height_for_a_channel_not_drawn_is_passed_over_and_handles_can_be_off() {
    let (mut h, _gate) = lanes_alone();
    let before = drawn(&h).layout;
    h.state_mut().state.heights.insert(UNDER, 300.0);
    h.state_mut().state.heights.insert(I, 300.0);
    h.run_steps(2);
    let l = drawn(&h).layout;
    assert_eq!((l.rect, l.lanes.clone()), (before.rect, before.lanes));
    h.state_mut().state.heights.insert(DIO[3], 900.0);
    h.run_steps(2);
    assert!((drawn(&h).layout.lanes[3].height() - 400.0).abs() < 0.01);
    assert!(h.query_by_label("Height of DIO0").is_some());
    h.state_mut().handles = false;
    h.run_steps(2);
    assert!(h.query_by_label_contains("Height of").is_none());
}

/// Three traces the graph has scaled from the heights set to fill it: a drag on a handle still
/// moves the edge between two of them by the points dragged, and leaves the third.
#[test]
fn a_handle_between_traces_scaled_to_fill_moves_its_edge_by_the_drag() {
    let (mut h, _gate) = drawing();
    let host = h.state_mut();
    host.traces = [0, I, 7].map(crate::TraceState::new).to_vec();
    host.lanes.clear();
    host.order.clear();
    for c in [0, I, 7] {
        host.state.heights.insert(c, 100.0);
    }
    h.run_steps(2);
    let before: Vec<f32> = drawn(&h).layout.traces.iter().map(Rect::height).collect();
    assert!(before[0] > 150.0, "scaled to fill: {before:?}");
    drag_handle(&mut h, "V", 30.0);
    let after: Vec<f32> = drawn(&h).layout.traces.iter().map(Rect::height).collect();
    assert!(
        (after[0] - before[0] - 30.0).abs() < 0.01,
        "{before:?} to {after:?}"
    );
    assert!(
        (after[1] - before[1] + 30.0).abs() < 0.01,
        "{before:?} to {after:?}"
    );
    assert!(
        (after[2] - before[2]).abs() < 0.01,
        "{before:?} to {after:?}"
    );
    // Enter gives V its default, an equal share of what the traces take, from I under it.
    h.get_by_label("Height of V").focus();
    h.run_steps(2);
    key(&mut h, Modifiers::NONE, Key::Enter);
    let reset: Vec<f32> = drawn(&h).layout.traces.iter().map(Rect::height).collect();
    let share = before.iter().sum::<f32>() / 3.0;
    assert!((reset[0] - share).abs() < 0.01, "{reset:?}");
    assert!(
        (reset[1] - (after[1] + after[0] - share)).abs() < 0.01,
        "{reset:?}"
    );
}

/// A handle's line shows while the pointer is on it, and not after.
#[test]
fn a_handles_line_shows_under_the_pointer() {
    let (mut h, _gate) = lanes_alone();
    let at = handle(&h, "DIO0");
    let line = |h: &Harness<'_, Host>| {
        shapes(h).iter().any(|s| {
            matches!(s.shape, egui::Shape::LineSegment { points: [a, b], stroke }
                if stroke.width == 2.0 && stroke.color == palette().ink
                    && (a.y - at.center().y).abs() < 0.01 && (b.y - a.y).abs() < 0.01
                    && a.x >= at.left() && b.x <= at.right())
        })
    };
    assert!(!line(&h));
    h.event(egui::Event::PointerMoved(at.center()));
    h.run_steps(2);
    assert!(line(&h), "under the pointer");
    h.event(egui::Event::PointerMoved(drawn(&h).layout.plot.center()));
    h.run_steps(2);
    assert!(!line(&h), "the pointer gone");
}

/// The least height: each lane's height and the time axis, a trace's least with a trace, no
/// less however little room is given, and more for a lane set taller.
#[test]
fn the_least_height_holds_the_rows_and_the_axis() {
    let (mut h, _gate) = lanes_alone();
    assert!(
        (h.state().least - (4.0 * 24.0 + 24.0)).abs() < 0.01,
        "{}",
        h.state().least
    );
    assert!((drawn(&h).layout.rect.height() - h.state().least).abs() < 0.01);
    h.state_mut().state.heights.insert(DIO[2], 100.0);
    h.run_steps(2);
    assert!((h.state().least - (3.0 * 24.0 + 100.0 + 24.0)).abs() < 0.01);

    let (mut h, _gate) = drawing();
    h.state_mut().height = Some(50.0);
    h.run_steps(2);
    let least = 40.0 + 4.0 * 24.0 + 24.0;
    assert!(
        (h.state().least - least).abs() < 0.01,
        "{}",
        h.state().least
    );
    assert!((drawn(&h).layout.rect.height() - least).abs() < 0.01);
}

fn unavailable() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures/unavailable.tickwave")
}

/// Channels this version can't read, V an analog one and E a digital one, passed as lanes: each
/// row holds its place with its name and the note, and draws nothing; D between them draws, and
/// the query answers.
#[test]
fn an_unavailable_channels_row_keeps_its_place_and_says_so() {
    let mut h = harness(ViewState {
        window: Window::At(0..100_000),
        ..ViewState::default()
    });
    let opened = Viewer::open(&h.ctx, &unavailable()).unwrap();
    let names: Vec<String> =
        opened.recording(|r| r.channels().iter().map(|c| c.name.clone()).collect());
    let at = |n: &str| names.iter().position(|c| c == n).unwrap();
    let host = h.state_mut();
    host.viewer = Some(opened);
    (host.trace, host.flag) = (Some(at("I")), None);
    host.lanes = vec![at("V"), at("D"), at("E")];
    wait(&mut h);
    h.run_steps(2);
    assert_eq!(viewer(&h).failure(), None);
    let l = drawn(&h).layout;
    assert!(stacked(&rows(&h)));
    let notes = painted(&h, UNAVAILABLE);
    for k in [0, 2] {
        let lane = l.lanes[k];
        assert!((lane.height() - 24.0).abs() < 0.01);
        assert!(
            notes.iter().any(|r| lane.contains(r.center())),
            "{notes:?} in {lane:?}"
        );
    }
    assert!(
        !notes.iter().any(|r| l.lanes[1].contains(r.center())),
        "D draws"
    );
    for name in ["V", "E"] {
        let at = painted(&h, name);
        assert!(
            at.iter().any(|r| r.right() <= l.plot.left()),
            "{name}: {at:?}"
        );
    }
    h.event(egui::Event::PointerMoved(l.lanes[0].center()));
    h.run_steps(2);
    assert_eq!(drawn(&h).reading, None, "nothing to read");
}
