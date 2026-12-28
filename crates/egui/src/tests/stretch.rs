//! Setting both cursors by one drag, along the time axis or with Shift on the plot's rows. Coming
//! onto the axis or a click on it says how, until a drag has, and a click there places no cursor. A
//! drag that moves nothing says to Shift-drag.

use std::ops::Range;

use egui::{Modifiers, Pos2, Vec2, pos2, vec2};

use super::*;
use crate::{Cursors, Window, Y};

const SHOWN: Range<i64> = 5 * SECOND..10 * SECOND;
const SPAN: i64 = SHOWN.end - SHOWN.start;
/// What the time axis says: the web view's `AXIS_SETS`.
const AXIS_SETS: &str = "Drag along the time axis, or Shift-drag on the plot, to set A and B";
/// What a drag that moved nothing says: the web view's `SHIFT_SETS`.
const SHIFT_SETS: &str = "Shift-drag to set A and B";
/// What the axis says with `Graph::drag_sets_cursors`.
const DRAG_SETS: &str = "Drag along the time axis or on the plot to set A and B";
/// Frames past the two seconds a hint shows, at the harness's 60 a second.
const HINT_OVER: usize = 125;

/// The fixture's I trace and lanes over `SHOWN`, with cursors, drawn once its answer is in.
fn shown() -> (Harness<'static, Host>, Arc<Gate>) {
    let state = ViewState {
        window: Window::At(SHOWN),
        ..ViewState::default()
    };
    let (mut h, gate) = showing(fixture().write(), state, true);
    h.state_mut().cursors = Some(Cursors::default());
    wait(&mut h);
    (h, gate)
}

/// A drag with Shift held from the press to the release.
pub(super) fn shift_drag(h: &mut Harness<'_, Host>, from: Pos2, by: Vec2) {
    h.event(egui::Event::ModifiersChanged(Modifiers::SHIFT));
    drag(h, from, by, 4);
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.step();
}

/// Whether the graph says how to set both cursors.
pub(super) fn says_how_to_set(h: &Harness<'_, Host>) -> bool {
    texts(h).iter().any(|(t, _)| t == AXIS_SETS)
}

fn says_to_shift_drag(h: &Harness<'_, Host>) -> bool {
    texts(h).iter().any(|(t, _)| t == SHIFT_SETS)
}

/// The pointer moved to `p`, and the frames after.
pub(super) fn to(h: &mut Harness<'_, Host>, p: Pos2) {
    h.event(egui::Event::PointerMoved(p));
    h.run_steps(2);
}

fn click(h: &mut Harness<'_, Host>, p: Pos2) {
    to(h, p);
    button(h, p, true);
    button(h, p, false);
    h.step();
}

/// The point a share `at` across `row`, at its middle.
fn across(row: egui::Rect, at: f32) -> Pos2 {
    pos2(row.left() + row.width() * at, row.center().y)
}

/// The span from a quarter of the window shown to three quarters, within a tick of each.
fn the_middle_half(stretch: Option<Range<i64>>) -> bool {
    stretch.is_some_and(|s| {
        (s.start - (SHOWN.start + SPAN / 4)).abs() <= 1
            && (s.end - (SHOWN.start + SPAN * 3 / 4)).abs() <= 1
    })
}

/// A drag along the time axis sets A where it began and B where it ended, either way, and leaves
/// the window where it was: it pans nothing, and what the axis says to do goes away.
#[test]
fn a_drag_along_the_time_axis_sets_a_where_it_began_and_b_where_it_ended() {
    let (mut h, _gate) = shown();
    let axis = drawn(&h).layout.axis;
    to(&mut h, across(axis, 0.25));
    assert!(says_how_to_set(&h), "onto the axis");
    h.state_mut().changed = false;
    drag(&mut h, across(axis, 0.25), vec2(axis.width() * 0.5, 0.0), 4);
    assert_eq!(h.state().state.window, Window::At(SHOWN), "panned");
    assert!(the_middle_half(stretch(&h)), "{:?}", stretch(&h));
    assert!(h.state().changed);
    assert!(!says_how_to_set(&h), "the drag did it");

    drag(
        &mut h,
        across(axis, 0.75),
        vec2(-axis.width() * 0.5, 0.0),
        4,
    );
    assert!(the_middle_half(stretch(&h)), "{:?}", stretch(&h));
    let ticks = h.state().cursors.as_ref().unwrap().ticks();
    assert!(ticks[0] > ticks[1], "right to left: {ticks:?}");
}

/// A Shift-drag on the plot's rows, a trace's or a lane's, sets both too; a drag without Shift
/// pans.
#[test]
fn a_shift_drag_on_the_plot_sets_both_and_a_plain_drag_pans() {
    let (mut h, _gate) = shown();
    let layout = drawn(&h).layout;
    for (row, name) in [(layout.traces[0], "the trace"), (layout.lanes[1], "a lane")] {
        h.state_mut().cursors = Some(Cursors::default());
        shift_drag(&mut h, across(row, 0.25), vec2(row.width() * 0.5, 0.0));
        assert_eq!(h.state().state.window, Window::At(SHOWN), "{name}: panned");
        assert!(the_middle_half(stretch(&h)), "{name}: {:?}", stretch(&h));
    }
    let row = layout.traces[0];
    drag(&mut h, across(row, 0.4), vec2(row.width() * 0.5, 0.0), 4);
    assert_ne!(
        h.state().state.window,
        Window::At(SHOWN),
        "a plain drag pans"
    );
    assert!(the_middle_half(stretch(&h)), "and sets nothing");
}

/// With `Graph::drag_sets_cursors`, a drag without Shift on a trace or a lane sets both and pans
/// nothing, under the pointer a Shift-drag has; one that starts on a cursor still moves that one;
/// and nothing says to Shift-drag.
#[test]
fn with_its_drags_setting_both_a_plain_drag_does_and_one_on_a_cursor_moves_it() {
    let (mut h, _gate) = shown();
    h.state_mut().drag_sets_cursors = true;
    let icon = |h: &Harness<'_, Host>| h.output().platform_output.cursor_icon;
    let layout = drawn(&h).layout;
    to(&mut h, across(layout.axis, 0.1));
    let said = texts(&h);
    assert!(said.iter().any(|(t, _)| t == DRAG_SETS), "{said:?}");
    assert_eq!(icon(&h), egui::CursorIcon::Default, "the axis");
    let (trace, lane) = (layout.traces[0], layout.lanes[1]);
    for (row, name) in [(trace, "the trace"), (lane, "a lane")] {
        h.state_mut().cursors = Some(Cursors::default());
        to(&mut h, across(row, 0.25));
        assert_eq!(icon(&h), egui::CursorIcon::ResizeHorizontal, "{name}");
        drag(&mut h, across(row, 0.25), vec2(row.width() * 0.5, 0.0), 4);
        assert_eq!(h.state().state.window, Window::At(SHOWN), "{name}: panned");
        assert!(the_middle_half(stretch(&h)), "{name}: {:?}", stretch(&h));
    }
    // Off the snapping edges of a lane, B's line on the trace.
    drag(
        &mut h,
        across(trace, 0.75),
        vec2(trace.width() * 0.1, 0.0),
        4,
    );
    let s = stretch(&h).expect("both still set");
    assert!((s.start - (SHOWN.start + SPAN / 4)).abs() <= 1, "{s:?}");
    assert!(
        (s.end - (SHOWN.start + SPAN * 17 / 20)).abs() <= SPAN / 500,
        "{s:?}"
    );
    assert_eq!(h.state().state.window, Window::At(SHOWN), "panned");

    drag(&mut h, across(trace, 0.5), vec2(0.0, 40.0), 4);
    assert!(!says_to_shift_drag(&h), "a drag straight down");
    drag(
        &mut h,
        pos2(trace.left() - 20.0, layout.axis.top() - 5.0),
        vec2(0.0, 40.0),
        4,
    );
    assert!(
        !says_to_shift_drag(&h),
        "a drag off the rows that moved nothing"
    );
}

/// A Shift-drag on a trace whose values are zoomed in sets both, and moves neither the window nor
/// the values, which a plain drag there moves.
#[test]
fn a_shift_drag_on_a_zoomed_in_trace_leaves_its_values() {
    let (mut h, _gate) = shown();
    let layout = drawn(&h).layout;
    let scale = drawn(&h).scales[0];
    wheel(&mut h, scale.center(), vec2(0.0, 40.0), Modifiers::COMMAND);
    let zoomed = h.state().state.y;
    assert!(matches!(zoomed, Y::Fixed { .. }), "{zoomed:?}");
    let row = layout.traces[0];
    shift_drag(&mut h, across(row, 0.25), vec2(row.width() * 0.5, 30.0));
    assert_eq!(h.state().state.y, zoomed);
    assert_eq!(h.state().state.window, Window::At(SHOWN));
    assert!(the_middle_half(stretch(&h)), "{:?}", stretch(&h));
}

/// A Shift-drag from the names column, beside a lane, sets nothing: the plot's rows start at its
/// left edge.
#[test]
fn a_shift_drag_from_the_names_column_sets_nothing() {
    let (mut h, _gate) = shown();
    let layout = drawn(&h).layout;
    let lane = layout.lanes[1];
    shift_drag(
        &mut h,
        pos2(lane.left() - 8.0, lane.center().y),
        vec2(lane.width() * 0.5, 0.0),
    );
    assert_eq!(stretch(&h), None);
}

/// A click on the time axis says how to set both, and places no cursor; a click on the plot places
/// one and says nothing.
#[test]
fn a_click_on_the_time_axis_says_how_to_set_both_and_places_no_cursor() {
    let (mut h, _gate) = shown();
    let layout = drawn(&h).layout;
    let ticks = |h: &Harness<'_, Host>| h.state().cursors.as_ref().unwrap().ticks();
    // What the axis says as the pointer comes onto it, run out.
    to(&mut h, across(layout.axis, 0.5));
    h.run_steps(HINT_OVER);
    assert!(!says_how_to_set(&h));
    click(&mut h, across(layout.axis, 0.5));
    assert!(says_how_to_set(&h));
    assert_eq!(ticks(&h), [None, None]);
    h.run_steps(30);
    assert!(says_how_to_set(&h), "half a second on");

    let (mut h, _gate) = shown();
    click(&mut h, across(layout.traces[0], 0.5));
    assert!(ticks(&h)[0].is_some());
    assert!(!says_how_to_set(&h));
}

/// Coming onto the time axis says how to set both, once each time and not along it, until a drag
/// has, a Shift-drag on the plot as well as one along the axis; from then on, neither coming onto
/// the axis nor a click on it says so. Where the host gave no cursors it says nothing.
#[test]
fn coming_onto_the_time_axis_says_how_to_set_both_until_a_drag_has() {
    let (mut h, _gate) = shown();
    let layout = drawn(&h).layout;
    let (row, axis) = (layout.traces[0], layout.axis);
    to(&mut h, across(row, 0.5));
    assert!(!says_how_to_set(&h), "over the plot");
    to(&mut h, across(axis, 0.5));
    assert!(says_how_to_set(&h), "onto the axis");
    h.run_steps(HINT_OVER);
    assert!(!says_how_to_set(&h), "two seconds on");
    to(&mut h, across(axis, 0.3));
    assert!(!says_how_to_set(&h), "along the axis");
    to(&mut h, across(row, 0.5));
    to(&mut h, across(axis, 0.5));
    assert!(says_how_to_set(&h), "onto it again");
    h.run_steps(HINT_OVER);

    shift_drag(&mut h, across(row, 0.25), vec2(row.width() * 0.5, 0.0));
    assert!(stretch(&h).is_some());
    to(&mut h, across(axis, 0.5));
    assert!(!says_how_to_set(&h), "onto the axis after a drag");
    click(&mut h, across(axis, 0.5));
    assert!(!says_how_to_set(&h), "a click after a drag");

    let (mut h, _gate) = shown();
    h.state_mut().cursors = None;
    h.step();
    to(&mut h, across(axis, 0.5));
    click(&mut h, across(axis, 0.5));
    assert!(!says_how_to_set(&h), "with no cursors to set");
}

/// A pan holds the window inside the recording where it fits: a drag over the whole recording
/// moves nothing, keeps it followed, and says to Shift-drag; a drag or the wheel sideways past
/// either end stops there.
#[test]
fn a_pan_holds_the_window_inside_the_recording() {
    let (mut h, _gate) = showing(fixture().write(), ViewState::default(), true);
    h.state_mut().cursors = Some(Cursors::default());
    let extent = wait(&mut h).extent.clone().unwrap();
    h.step();
    let row = drawn(&h).layout.traces[0];
    drag(&mut h, across(row, 0.5), vec2(-200.0, 0.0), 4);
    assert_eq!(h.state().state.window, ViewState::default().window);
    assert!(says_to_shift_drag(&h));

    // A window ending 3 s before the recording's end, dragged 4.6 s later.
    h.state_mut().state.window = Window::At(extent.end - 8 * SECOND..extent.end - 3 * SECOND);
    h.run_steps(2);
    drag(&mut h, across(row, 0.95), vec2(-900.0, 0.0), 8);
    assert_eq!(
        h.state().state.window,
        Window::At(extent.end - SPAN..extent.end)
    );
    // One starting 3 s after its start, swiped back past it.
    h.state_mut().state.window = Window::At(3 * SECOND..8 * SECOND);
    h.run_steps(2);
    wheel(&mut h, across(row, 0.5), vec2(4000.0, 0.0), Modifiers::NONE);
    assert_eq!(
        h.state().state.window,
        Window::At(extent.start..extent.start + SPAN)
    );
}

/// A drag that moves neither the window nor a trace's values says to Shift-drag, as one straight
/// down a trace whose values fit does. One that pans, one that sets both cursors, or one that moves
/// only a zoomed-in trace's values says nothing.
#[test]
fn a_drag_that_moves_nothing_says_to_shift_drag() {
    let (mut h, _gate) = shown();
    let layout = drawn(&h).layout;
    let row = layout.traces[0];
    drag(&mut h, across(row, 0.5), vec2(0.0, 40.0), 4);
    assert_eq!(h.state().state.window, Window::At(SHOWN));
    assert!(says_to_shift_drag(&h), "a drag that moved nothing");
    h.run_steps(HINT_OVER);
    assert!(!says_to_shift_drag(&h), "two seconds on");

    drag(&mut h, across(row, 0.5), vec2(-100.0, 0.0), 4);
    assert_ne!(h.state().state.window, Window::At(SHOWN));
    assert!(!says_to_shift_drag(&h), "a pan");
    shift_drag(&mut h, across(row, 0.25), vec2(row.width() * 0.5, 0.0));
    assert!(stretch(&h).is_some());
    assert!(!says_to_shift_drag(&h), "both cursors set");

    let scale = drawn(&h).scales[0];
    wheel(&mut h, scale.center(), vec2(0.0, 40.0), Modifiers::COMMAND);
    let (zoomed, window) = (h.state().state.y, h.state().state.window.clone());
    assert!(matches!(zoomed, Y::Fixed { .. }), "{zoomed:?}");
    drag(&mut h, across(row, 0.5), vec2(0.0, 40.0), 4);
    assert_ne!(h.state().state.y, zoomed, "the values moved");
    assert_eq!(h.state().state.window, window);
    assert!(
        !says_to_shift_drag(&h),
        "a drag that moved the values alone"
    );
}
