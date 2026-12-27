//! A graph's rows: analog and digital interleaved in the host's order, each a height the reader
//! sets by the handle on its lower edge, the graph's least height, and the row of a channel this
//! version can't read.

use std::path::PathBuf;

use egui::{Key, Modifiers, Rangef, Rect, pos2, vec2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};

use super::*;
use crate::draw::UNAVAILABLE;
use crate::layout::AXIS_HEIGHT;
use crate::{Cursors, Window, grip};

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
    (h.state_mut().trace, h.state_mut().flags) = (None, vec![]);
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

/// With markers, the notes take a band of their own over the first row, a trace or a lane alike,
/// and the graph's least height counts it; a first trace keeps its whole height for its values,
/// fitted as under a lane.
#[test]
fn the_notes_take_a_band_over_the_first_row_whichever_it_is() {
    let mut cap = fixture();
    cap.markers = vec![(2 * SECOND, 1, "one".into())];
    let (mut h, _gate) = showing(cap.write(), ViewState::default(), true);
    wait(&mut h);
    h.step();
    let l = drawn(&h).layout;
    let band = l.traces[0].top() - l.rect.top();
    assert!(
        band > 3.0 * l.label_row,
        "a band of {band} over the first trace"
    );
    let fit = drawn(&h).y;
    let least = h.state().least;
    h.state_mut().order = vec![DIO[0]];
    h.run_steps(2);
    let l = drawn(&h).layout;
    assert!(
        (l.lanes[0].top() - l.rect.top() - band).abs() < 0.01,
        "{:?} under a band of {band}",
        l.lanes[0]
    );
    assert_eq!(drawn(&h).y, fit, "the trace's values fitted alike");
    let label: Vec<Rect> = (texts(&h).into_iter())
        .filter(|(t, _)| t.contains("one"))
        .map(|(_, r)| r)
        .collect();
    assert!(
        !label.is_empty() && label.iter().all(|r| r.bottom() <= l.lanes[0].top()),
        "{label:?} over {:?}",
        l.lanes[0]
    );
    let (mut bare, _gate) = showing(fixture().write(), ViewState::default(), true);
    wait(&mut bare);
    bare.step();
    let less = bare.state().least;
    assert!(
        (least - less - band).abs() < 0.01,
        "least {least} with the band, {less} without"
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

/// Lanes that fill a height share it, up to 84 points each. A drag on one's handle moves its edge by
/// the drag, the lanes over it staying and those under it sharing what is left; the least height
/// counts them unfilled.
#[test]
fn lanes_fill_a_height_and_a_drag_holds_those_over_it() {
    let (mut h, _gate) = lanes_alone();
    let least = h.state().least;
    let heights = |h: &Harness<'_, Host>| -> Vec<f32> {
        (rows(h).iter())
            .map(|r| (r.height() * 100.0).round() / 100.0)
            .collect()
    };
    h.state_mut().lanes_fill = Some(least + 400.0);
    h.run_steps(2);
    assert_eq!(heights(&h), [84.0; 4]);
    // The wave grows with its lane, and the name keeps to its middle.
    let (name, lane) = (painted(&h, "DIO0")[0], rows(&h)[0]);
    assert!(
        (name.center().y - lane.center().y).abs() < 4.0,
        "{name:?} in {lane:?}"
    );
    h.state_mut().lanes_fill = Some(least + 80.0);
    h.run_steps(2);
    assert_eq!(heights(&h), [44.0; 4]);
    assert_eq!(h.state().least, least);
    drag_handle(&mut h, "DIO1", 20.0);
    assert_eq!(heights(&h), [44.0, 64.0, 34.0, 34.0]);
    assert!(stacked(&rows(&h)));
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
    assert_eq!(range(&h, "DIO1"), (Some(24.0), Some(400.0)));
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

/// Verge's layout: the I trace over three lanes, in a graph `room` tall for its rows over the time
/// axis, in a window that holds it; drawn once its answer is in.
fn verge(room: f32) -> (Harness<'static, Host>, Arc<Gate>) {
    let mut h = harness_sized(ViewState::default(), vec2(1080.0, room + 100.0), 1.0, false);
    let gate = Arc::new(Gate::default());
    let viewer = gated(&h.ctx, fixture().write(), &gate, true);
    let host = h.state_mut();
    host.viewer = Some(viewer);
    host.lanes = DIO[..3].to_vec();
    host.height = Some(room + AXIS_HEIGHT);
    wait(&mut h);
    h.run_steps(2);
    (h, gate)
}

/// The trace's height, then the three lanes'.
fn verges(h: &Harness<'_, Host>) -> [f32; 4] {
    let l = drawn(h).layout;
    [l.traces[0], l.lanes[0], l.lanes[1], l.lanes[2]].map(|r| r.height())
}

/// The least and greatest height a handle says AccessKit it can take.
fn range(h: &Harness<'_, Host>, name: &str) -> (Option<f64>, Option<f64>) {
    let label = format!("Height of {name}");
    let node = h.get_by_label(&label);
    let node = node.accesskit_node();
    (node.min_numeric_value(), node.max_numeric_value())
}

/// In Verge's layout, 900 points of rows, the trace 828 tall trades with DIO0 under it: a drag
/// that ends a point down, or End, leaves it, since DIO0 can give nothing, rather than snapping it
/// to 600; up 30 points it gives DIO0 30, and back down it takes them again. The total holds.
#[test]
fn in_verges_layout_the_traces_handle_trades_with_the_lane_below_and_never_snaps() {
    let (mut h, _gate) = verge(900.0);
    let rect = drawn(&h).layout.rect;
    assert_eq!(verges(&h), [828.0, 24.0, 24.0, 24.0]);
    assert_eq!(range(&h, "I"), (Some(452.0), Some(828.0)));
    // Down past egui's drag threshold, and back to a point down.
    let at = handle(&h, "I").center();
    button(&mut h, at, true);
    for dy in [12.0, 6.0, 1.0] {
        h.event(egui::Event::PointerMoved(at + vec2(0.0, dy)));
        h.step();
    }
    button(&mut h, at + vec2(0.0, 1.0), false);
    h.run_steps(2);
    assert_eq!(verges(&h), [828.0, 24.0, 24.0, 24.0], "a point down");
    h.get_by_label("Height of I").focus();
    h.run_steps(2);
    key(&mut h, Modifiers::NONE, Key::End);
    assert_eq!(verges(&h), [828.0, 24.0, 24.0, 24.0], "End");
    drag_handle(&mut h, "I", -30.0);
    assert_eq!(verges(&h), [798.0, 54.0, 24.0, 24.0]);
    drag_handle(&mut h, "I", 30.0);
    assert_eq!(verges(&h), [828.0, 24.0, 24.0, 24.0], "back");
    assert_eq!(drawn(&h).layout.rect, rect);
}

/// In Verge's layout, a lane's handle sets that lane's height, the last lane's too, and the
/// trace takes up the difference; End gives a lane 400, and Enter its 24 again. Only the lane's
/// height is kept. The total holds.
#[test]
fn in_verges_layout_a_lanes_handle_sets_its_height_and_the_trace_takes_it_up() {
    let (mut h, _gate) = verge(900.0);
    let rect = drawn(&h).layout.rect;
    drag_handle(&mut h, "DIO0", 20.0);
    assert_eq!(verges(&h), [808.0, 44.0, 24.0, 24.0]);
    assert_eq!(h.state().state.heights.get(&I), None);
    drag_handle(&mut h, "DIO2", 20.0);
    assert_eq!(verges(&h), [788.0, 44.0, 24.0, 44.0], "the last row");
    assert_eq!(range(&h, "DIO1"), (Some(24.0), Some(400.0)));
    h.get_by_label("Height of DIO1").focus();
    h.run_steps(2);
    key(&mut h, Modifiers::NONE, Key::End);
    assert_eq!(verges(&h), [412.0, 44.0, 400.0, 44.0], "End");
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(verges(&h), [788.0, 44.0, 24.0, 44.0], "Enter");
    assert_eq!(drawn(&h).layout.rect, rect);
}

/// In a short graph of Verge's layout a lane grows only as far as the trace can give, down to its
/// least, 40.
#[test]
fn in_a_short_graph_a_lane_grows_as_far_as_the_trace_can_give() {
    let (mut h, _gate) = verge(200.0);
    assert_eq!(verges(&h), [128.0, 24.0, 24.0, 24.0]);
    assert_eq!(range(&h, "DIO0"), (Some(24.0), Some(112.0)));
    h.get_by_label("Height of DIO0").focus();
    h.run_steps(2);
    key(&mut h, Modifiers::NONE, Key::End);
    assert_eq!(verges(&h), [40.0, 112.0, 24.0, 24.0]);
}

/// In Verge's layout, the three lanes grown to 400 in 1,400 points of rows give way as the graph
/// shrinks to 900 and to 600, the trace at its least, 40: the rows fill the graph exactly, and its
/// least height counts each lane at 24. Grown back, the lanes are 400 again, their heights kept
/// throughout.
#[test]
fn in_verges_layout_lanes_give_way_as_the_graph_shrinks_and_come_back_as_it_grows() {
    let (mut h, _gate) = grown(1400.0);
    assert_eq!(verges(&h), [200.0, 400.0, 400.0, 400.0]);
    for room in [900.0, 600.0] {
        h.state_mut().height = Some(room + AXIS_HEIGHT);
        h.run_steps(2);
        let v = verges(&h);
        assert!((v.iter().sum::<f32>() - room).abs() < 0.01, "{room}: {v:?}");
        assert!((v[0] - 40.0).abs() < 0.01, "{room}: {v:?}");
        let rect = drawn(&h).layout.rect;
        assert!(
            (rect.height() - room - AXIS_HEIGHT).abs() < 0.01,
            "{room}: {rect:?}"
        );
        assert_eq!(h.state().least, 40.0 + 3.0 * 24.0 + AXIS_HEIGHT, "{room}");
    }
    h.state_mut().height = Some(1400.0 + AXIS_HEIGHT);
    h.run_steps(2);
    assert_eq!(verges(&h), [200.0, 400.0, 400.0, 400.0]);
    for c in &DIO[..3] {
        assert_eq!(h.state().state.heights.get(c), Some(&400.0));
    }
}

/// Verge's layout in a graph `room` tall for its rows, its lanes set to 400.
fn grown(room: f32) -> (Harness<'static, Host>, Arc<Gate>) {
    let (mut h, gate) = verge(room);
    for c in &DIO[..3] {
        h.state_mut().state.heights.insert(*c, 400.0);
    }
    h.run_steps(2);
    (h, gate)
}

/// Between `before` and `after` the trace grew 30 points, DIO0 gave them, and the other lanes
/// held.
fn traded_30(before: [f32; 4], after: [f32; 4]) {
    let want = [30.0, -30.0, 0.0, 0.0];
    assert!(
        (0..4).all(|i| (after[i] - before[i] - want[i]).abs() < 0.01),
        "{before:?} to {after:?}"
    );
}

/// In Verge's layout with its lanes giving way, a drag on DIO0's handle moves it by the points
/// dragged, the trace taking them, and ↑ by its step; the other lanes hold where they are drawn.
#[test]
fn in_verges_layout_with_the_lanes_giving_way_a_lanes_handle_moves_it_by_the_drag() {
    let (mut h, _gate) = grown(900.0);
    let before = verges(&h);
    assert!((before[0] - 40.0).abs() < 0.01, "giving way: {before:?}");
    drag_handle(&mut h, "DIO0", -30.0);
    traded_30(before, verges(&h));

    let (mut h, _gate) = grown(900.0);
    h.get_by_label("Height of DIO0").focus();
    h.run_steps(2);
    key(&mut h, Modifiers::NONE, Key::ArrowUp);
    let after = verges(&h);
    let step = crate::rows::ROW_STEP[0];
    let want = [step, -step, 0.0, 0.0];
    assert!(
        (0..4).all(|i| (after[i] - before[i] - want[i]).abs() < 0.01),
        "{before:?} to {after:?}"
    );
}

/// In Verge's layout with its lanes giving way, a drag on the trace's handle moves it by the
/// points dragged, DIO0 giving them, and the other lanes hold where they are drawn.
#[test]
fn in_verges_layout_with_the_lanes_giving_way_the_traces_handle_moves_it_by_the_drag() {
    let (mut h, _gate) = grown(900.0);
    let before = verges(&h);
    drag_handle(&mut h, "I", 30.0);
    traded_30(before, verges(&h));
}

/// A press on `name`'s handle with the first move `by` points away in the same frame, as a
/// flick lands, then on to `to` points and released there.
fn flick(h: &mut Harness<'_, Host>, name: &str, by: f32, to: f32) {
    let at = handle(h, name).center();
    h.event(egui::Event::PointerMoved(at));
    h.step();
    // In one frame: kittest's own queue gives each event a frame of its own.
    h.input_mut().events.extend([
        egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        },
        egui::Event::PointerMoved(at + vec2(0.0, by)),
    ]);
    h.step();
    h.event(egui::Event::PointerMoved(at + vec2(0.0, to)));
    h.step();
    button(h, at + vec2(0.0, to), false);
    h.run_steps(2);
}

/// Flicks in Verge's layout, the first move landing past the handle, where egui gives the drag
/// to what lies under it: from DIO0's handle down onto DIO1's row, the plot's, and from the
/// trace's up onto its value scale. The handle takes the drag each time and moves its edge by the
/// points dragged, and the trace's values stay.
#[test]
fn a_flick_from_a_handle_moves_its_edge() {
    let (mut h, _gate) = verge(900.0);
    flick(&mut h, "DIO0", 12.0, 30.0);
    assert_eq!(verges(&h), [798.0, 54.0, 24.0, 24.0], "DIO0");
    let y = h.state().state.y;
    flick(&mut h, "I", -12.0, -30.0);
    assert_eq!(h.state().state.y, y, "I's values");
    assert_eq!(verges(&h), [768.0, 84.0, 24.0, 24.0], "I");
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

/// Every row's handle shows at rest as a bar on its lower edge; the one under the pointer in ink and
/// longer, about the same middle, its edge a line across the names column and the plot. A host that
/// takes a picture has none of it, and the handles still take the pointer.
#[test]
fn a_handles_bar_shows_at_rest_and_its_whole_edge_under_the_pointer() {
    let (mut h, _gate) = lanes_alone();
    let p = palette();
    let bars = |h: &Harness<'_, Host>| -> Vec<(Rect, egui::Color32)> {
        let gutter = drawn(h).layout.gutter;
        (shapes(h).iter())
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.rect.height() == grip::THICK => Some((r.rect, r.fill)),
                _ => None,
            })
            .filter(|(r, _)| gutter.x_range().contains(r.center().x))
            .collect()
    };
    let lines = |h: &Harness<'_, Host>, y: f32| {
        let l = drawn(h).layout;
        let whole = [pos2(l.rect.left(), y), pos2(l.plot.right(), y)];
        (shapes(h).iter())
            .filter(|s| {
                matches!(&s.shape, egui::Shape::LineSegment { points, stroke }
                if stroke.color == p.ink && *points == whole)
            })
            .count()
    };
    let rest = bars(&h);
    let edges: Vec<f32> = rows(&h).iter().map(Rect::bottom).collect();
    let at: Vec<f32> = rest.iter().map(|(r, _)| r.center().y).collect();
    assert_eq!(at, edges);
    assert!(
        rest.iter()
            .all(|&(r, ink)| r.width() == 26.0 && ink == p.grip)
    );
    let edge = handle(&h, "DIO0").center();
    assert_eq!(lines(&h, edge.y), 0);
    h.event(egui::Event::PointerMoved(edge));
    h.run_steps(2);
    let lit = bars(&h);
    // As long as this narrow column leaves room for.
    let long = drawn(&h).layout.gutter.width() - 4.0;
    assert!(long < 44.0);
    assert_eq!((lit[0].0.width(), lit[0].1), (long, p.ink));
    assert_eq!(lit[0].0.center(), rest[0].0.center());
    assert_eq!(lit[1..], rest[1..], "the others stay as they were");
    assert_eq!(lines(&h, edge.y), 1);
    h.state_mut().grips = false;
    h.run_steps(2);
    assert_eq!((bars(&h).len(), lines(&h, edge.y)), (0, 0));
    let icon = h.output().platform_output.cursor_icon;
    assert_eq!(icon, egui::CursorIcon::ResizeVertical);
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

/// What a graph draws besides its rows: the cursors' strip, the lane of notes and the axis.
#[test]
fn a_host_is_told_what_isnt_the_rows() {
    let (mut h, _gate) = drawing();
    assert!((h.state().round - 24.0).abs() < 0.01, "the axis alone");
    h.state_mut().cursors = Some(Default::default());
    h.state_mut().notes = Some(crate::Notes::Always);
    h.state_mut().height = Some(400.0);
    h.run_steps(2);
    let layout = drawn(&h).layout;
    let rows: f32 = rows(&h).iter().map(|r| r.height()).sum();
    assert!(layout.strip.is_some() && layout.notes.is_some());
    assert!((h.state().round + rows - layout.rect.height()).abs() < 0.01);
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
    (host.trace, host.flags) = (Some(at("I")), vec![]);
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

/// A graph taller than what shows of it keeps the cursors' flags at the top and the time axis at
/// the foot, its labels whole; the rows scroll between them, each as tall as before.
#[test]
fn the_strip_and_the_time_axis_stay_in_sight_as_the_rows_scroll() {
    let (mut h, _gate) = drawing();
    h.state_mut().cursors = Some(Cursors::default());
    h.state_mut().height = Some(600.0);
    h.run_steps(2);
    let whole = drawn(&h).layout;
    let heights = |h: &Harness<'_, Host>| -> Vec<Rect> { rows(h) };
    let (laid, top) = (heights(&h), whole.rect.top());
    assert_eq!(whole.strip.unwrap().top(), top);
    assert_eq!(whole.axis.bottom(), whole.rect.bottom());
    // Scrolled by 40, the last lanes out of sight; then with the top alone showing.
    for seen in [
        Rangef::new(top + 40.0, top + 440.0),
        Rangef::new(0.0, 420.0),
    ] {
        h.state_mut().seen = Some(seen);
        h.run_steps(2);
        let l = drawn(&h).layout;
        assert_eq!(l.rect, whole.rect, "the graph itself stays");
        assert_eq!(heights(&h), laid, "and its rows");
        assert_eq!(l.strip.unwrap().top(), seen.min.max(top), "{seen:?}");
        assert_eq!(l.axis.bottom(), seen.max, "{seen:?}");
        let times = |r: &Rect| l.axis.contains_rect(*r);
        let labels = texts(&h).into_iter().filter(|(_, r)| times(r)).count();
        assert!(
            labels > 2,
            "{labels} whole labels on the axis over {seen:?}"
        );
        // Nothing else is painted over the axis, a name or a trace that scrolls under it.
        let host = |s: &ClippedShape| s.shape.visual_bounding_rect().contains_rect(l.rect);
        for s in shapes(&h).iter().filter(|s| !host(s)) {
            let at = s.shape.visual_bounding_rect().intersect(s.clip_rect);
            let over = at.is_positive() && at.top() < l.axis.top() - 1.0;
            let into = at.bottom() - l.axis.top();
            assert!(!over || into <= 4.0, "{into} into the axis: {:?}", s.shape);
        }
    }
}

/// The pointer on the axis, or on the strip, is on no row that runs on under it.
#[test]
fn what_scrolls_under_the_axis_takes_no_pointer_there() {
    let (mut h, _gate) = drawing();
    h.state_mut().cursors = Some(Cursors::default());
    h.state_mut().height = Some(600.0);
    h.run_steps(2);
    let l = drawn(&h).layout;
    let lane = l.lanes[1];
    // The axis over DIO1's row, DIO0's foot under the axis's top.
    let foot = lane.top() + AXIS_HEIGHT - 2.0;
    h.state_mut().seen = Some(Rangef::new(0.0, foot));
    h.run_steps(2);
    let axis = drawn(&h).layout.axis;
    let at = pos2(l.plot.center().x, lane.center().y);
    assert!(axis.contains(at) && lane.contains(at));
    h.event(egui::Event::PointerMoved(at));
    h.run_steps(2);
    assert_eq!(drawn(&h).reading, None, "DIO1 read through the axis");
    button(&mut h, at, true);
    button(&mut h, at, false);
    h.run_steps(2);
    assert_eq!(h.state().cursors.as_ref().unwrap().ticks(), [None, None]);
    // The edge between DIO0 and DIO1, a point under the axis's top.
    let before = rows(&h);
    let edge = pos2(l.gutter.center().x, lane.top());
    assert!(edge.y > axis.top());
    drag(&mut h, edge, vec2(0.0, 40.0), 4);
    h.run_steps(2);
    assert_eq!(rows(&h), before, "a height dragged through the axis");
    // In sight, the same drag moves it.
    h.state_mut().seen = None;
    h.run_steps(2);
    drag(&mut h, edge, vec2(0.0, 40.0), 4);
    h.run_steps(2);
    assert_ne!(rows(&h), before, "the edge in sight");
}
