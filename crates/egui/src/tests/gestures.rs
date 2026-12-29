//! The web view's gestures on a graph: the wheel along time, a trace's value scale under the
//! pointer and the keyboard, and the press a host in a scrolling area may ask for before the wheel
//! zooms.

use std::ops::Range;
use std::sync::Arc;

use egui::{Modifiers, Pos2, Rect, Vec2, pos2, vec2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};

use super::*;
use crate::{Wheel, Window, Y};

const SHOWN: Range<i64> = 5 * SECOND..10 * SECOND;

fn at(window: Range<i64>) -> ViewState {
    ViewState {
        window: Window::At(window),
        ..ViewState::default()
    }
}

fn close(a: f64, b: f64, within: f64) -> bool {
    (a - b).abs() <= within
}

/// The tick at `x` across the plot, over `window`.
fn tick_at(h: &Harness<'_, Host>, window: &Range<i64>, x: f32) -> f64 {
    let plot = plot(h);
    window.start as f64
        + f64::from(x - plot.left()) / f64::from(plot.width()) * (window.end - window.start) as f64
}

/// The host's window, one of its own.
fn window(h: &Harness<'_, Host>) -> Range<i64> {
    match h.state().state.window.clone() {
        Window::At(w) => w,
        w => panic!("a window of its own, not {w:?}"),
    }
}

/// The trace's value range the host holds, fixed.
fn fixed(h: &Harness<'_, Host>) -> (f64, f64) {
    match h.state().state.y {
        Y::Fixed { low, high } => (low, high),
        Y::Fit | Y::Whole => panic!("a fixed value range"),
    }
}

/// The trace's value scale, beside it in the gutter.
fn scale(h: &Harness<'_, Host>) -> Rect {
    drawn(h).scales[0]
}

/// The value at `y` across a row from `rect`'s top to its bottom that shows `range`.
fn value_at(rect: Rect, range: (f64, f64), y: f32) -> f64 {
    range.0 + f64::from(rect.bottom() - y) / f64::from(rect.height()) * (range.1 - range.0)
}

/// The I trace's scale given the focus through AccessKit, as a screen reader gives it.
fn focus_scale(h: &mut Harness<'_, Host>) {
    h.get_by_label_contains("Scale of I").focus();
    h.step();
    h.step();
}

/// Two clicks at `p`, half a second after the last click anywhere: egui makes the second a third
/// where the first came within 0.3 s of the click before it, wherever that was.
fn double_click(h: &mut Harness<'_, Host>, p: Pos2) {
    h.event(egui::Event::PointerMoved(p));
    for _ in 0..30 {
        h.step();
    }
    for _ in 0..2 {
        button(h, p, true);
        button(h, p, false);
    }
    h.step();
}

/// The wheel over the plot zooms time about the pointer at once, with no press there first, as
/// Ctrl or Cmd with the wheel does, and turned the other way zooms out. The values keep their fit,
/// and nothing is left for a scroll area around the graph.
#[test]
fn the_wheel_over_the_plot_zooms_time_about_the_pointer_with_no_press_first() {
    let (mut h, _gate) = showing(fixture().write(), at(SHOWN), true);
    wait(&mut h);
    let p = plot(&h).center() - vec2(150.0, 0.0);
    let under = tick_at(&h, &SHOWN, p.x);
    wheel(&mut h, p, vec2(0.0, 40.0), Modifiers::NONE);
    let zoomed = window(&h);
    // In by e^(40 / 200): egui's speed for Ctrl or Cmd and the wheel.
    let by = (SHOWN.end - SHOWN.start) as f64 / (zoomed.end - zoomed.start) as f64;
    assert!(close(by, 0.2f64.exp(), 1e-3), "in by {by}");
    assert!(close(tick_at(&h, &zoomed, p.x), under, 2.0), "{zoomed:?}");
    assert!(h.state().changed);
    assert_eq!(h.state().state.y, Y::Fit);
    assert_eq!(h.state().scroll_left, Vec2::ZERO);
    wheel(&mut h, p, vec2(0.0, -40.0), Modifiers::NONE);
    let out = window(&h);
    let by = (out.end - out.start) as f64 / (zoomed.end - zoomed.start) as f64;
    assert!(close(by, 0.2f64.exp(), 1e-3), "out by {by}");
}

/// Shift and the wheel, which egui turns sideways, and a sideways swipe move along time by the
/// points turned, keeping the span.
#[test]
fn shift_and_the_wheel_or_a_sideways_swipe_move_along_time() {
    let (mut h, _gate) = showing(fixture().write(), at(SHOWN), true);
    wait(&mut h);
    let p = plot(&h).center();
    let per = (SHOWN.end - SHOWN.start) as f64 / f64::from(plot(&h).width());
    let span = SHOWN.end - SHOWN.start;
    wheel(&mut h, p, vec2(0.0, -40.0), Modifiers::SHIFT);
    let later = window(&h);
    assert_eq!(later.end - later.start, span);
    let points = (later.start - SHOWN.start) as f64 / per;
    assert!(close(points, 40.0, 0.5), "{points} points");
    wheel(&mut h, p, vec2(40.0, 0.0), Modifiers::NONE);
    let back = window(&h);
    assert_eq!(back.end - back.start, span);
    let points = (back.start - SHOWN.start) as f64 / per;
    assert!(close(points, 0.0, 0.5), "{points} points");
    assert_eq!(h.state().state.y, Y::Fit);
    assert_eq!(h.state().scroll_left, Vec2::ZERO);
}

/// A right click says which row it was on, for a menu of the host's: on a lane's name or its plot,
/// or on a trace's scale; for that frame alone. The time axis is no row.
#[test]
fn a_right_click_says_which_row_it_was_on() {
    let (mut h, _gate) = showing(fixture().write(), at(SHOWN), true);
    wait(&mut h);
    let layout = drawn(&h).layout;
    let (names, middle) = (layout.gutter.center().x, layout.plot.center().x);
    let trace = h.state().trace;
    let lanes = h.state().lanes.clone();
    for (at, row) in [
        (pos2(names, layout.lanes[0].center().y), Some(lanes[0])),
        (pos2(middle, layout.lanes[1].center().y), Some(lanes[1])),
        (
            pos2(names, layout.traces[0].center().y),
            Some(trace.unwrap()),
        ),
        (pos2(middle, layout.axis.center().y), None),
    ] {
        super::right_click(&mut h, at);
        assert_eq!(drawn(&h).menu_row, row.map(|c| vec![c]), "{at:?}");
        h.step();
        assert_eq!(drawn(&h).menu_row, None);
    }
}

/// Over the names column, the scales aside, the wheel is left to the `Ui`, for a scroll area around
/// the graph: beside a lane, and beside the time axis. Over the plot, the graph takes it.
#[test]
fn the_wheel_over_the_names_column_is_left_to_the_ui() {
    let (mut h, _gate) = showing(fixture().write(), at(SHOWN), true);
    wait(&mut h);
    let layout = drawn(&h).layout;
    let names = layout.gutter.center().x;
    let beside_a_lane = pos2(names, layout.lanes[1].center().y);
    let beside_the_axis = pos2(names, layout.axis.center().y);
    for at in [beside_a_lane, beside_the_axis] {
        h.state_mut().scroll_left = Vec2::ZERO;
        wheel(&mut h, at, vec2(0.0, 40.0), Modifiers::NONE);
        assert_eq!(h.state().state.window, Window::At(SHOWN), "at {at:?}");
        assert_eq!(h.state().state.y, Y::Fit, "at {at:?}");
        let left = h.state().scroll_left;
        assert!(close(f64::from(left.y), 40.0, 1e-3), "at {at:?}: {left:?}");
    }
    h.state_mut().scroll_left = Vec2::ZERO;
    wheel(
        &mut h,
        layout.traced().center(),
        vec2(0.0, 40.0),
        Modifiers::NONE,
    );
    assert_eq!(h.state().scroll_left, Vec2::ZERO);
    assert_ne!(h.state().state.window, Window::At(SHOWN));
}

/// With `Wheel::ZoomsAfterPress`, as for a graph in a scrolling area, the wheel is left to the `Ui`
/// until a press in the graph, then zooms until the pointer leaves it. Ctrl or Cmd with the wheel
/// zooms throughout.
#[test]
fn with_wheel_after_press_the_wheel_zooms_only_after_a_press_until_the_pointer_leaves() {
    let (mut h, _gate) = showing(fixture().write(), at(SHOWN), true);
    h.state_mut().wheel = Wheel::ZoomsAfterPress;
    wait(&mut h);
    let p = plot(&h).center();
    h.state_mut().scroll_left = Vec2::ZERO;
    wheel(&mut h, p, vec2(0.0, 40.0), Modifiers::NONE);
    assert_eq!(h.state().state.window, Window::At(SHOWN), "before a press");
    assert!(close(f64::from(h.state().scroll_left.y), 40.0, 1e-3));
    button(&mut h, p, true);
    button(&mut h, p, false);
    wheel(&mut h, p, vec2(0.0, 40.0), Modifiers::NONE);
    let zoomed = window(&h);
    assert!(
        zoomed.end - zoomed.start < SHOWN.end - SHOWN.start,
        "{zoomed:?}"
    );
    h.event(egui::Event::PointerGone);
    h.step();
    h.state_mut().scroll_left = Vec2::ZERO;
    wheel(&mut h, p, vec2(0.0, 40.0), Modifiers::NONE);
    assert_eq!(window(&h), zoomed, "once the pointer has left");
    assert!(close(f64::from(h.state().scroll_left.y), 40.0, 1e-3));
    wheel(&mut h, p, vec2(0.0, 40.0), Modifiers::COMMAND);
    let again = window(&h);
    assert!(
        again.end - again.start < zoomed.end - zoomed.start,
        "{again:?}"
    );
}

/// With `Wheel::Scrolls`, the wheel over the plot is the `Ui`'s, after a press too. With Ctrl or Cmd it
/// zooms and with Shift it moves along, and over a value scale it zooms that.
#[test]
fn a_wheel_that_scrolls_is_left_to_the_ui_over_the_plot_alone() {
    let (mut h, _gate) = showing(fixture().write(), at(SHOWN), true);
    h.state_mut().wheel = Wheel::Scrolls;
    wait(&mut h);
    let s = scale(&h);
    wheel(&mut h, s.center(), vec2(0.0, 40.0), Modifiers::NONE);
    assert!(matches!(h.state().state.y, Y::Fixed { .. }));
    assert_eq!(h.state().scroll_left, Vec2::ZERO);
    let p = plot(&h).center();
    button(&mut h, p, true);
    button(&mut h, p, false);
    h.state_mut().scroll_left = Vec2::ZERO;
    wheel(&mut h, p, vec2(0.0, 40.0), Modifiers::NONE);
    assert_eq!(h.state().state.window, Window::At(SHOWN));
    assert!(close(f64::from(h.state().scroll_left.y), 40.0, 1e-3));
    wheel(&mut h, p, vec2(40.0, 0.0), Modifiers::NONE);
    let moved = window(&h);
    assert!(moved.start < SHOWN.start && moved.end - moved.start == SHOWN.end - SHOWN.start);
    wheel(&mut h, p, vec2(0.0, 40.0), Modifiers::COMMAND);
    let zoomed = window(&h);
    assert!(zoomed.end - zoomed.start < SHOWN.end - SHOWN.start);
}

/// Over a trace's value scale, the wheel zooms its values about the value under the pointer, as
/// Ctrl or Cmd with it does, with no press first; time stays where it was, and nothing is left for
/// a scroll area around the graph. `Graph::shown` gives where the scale lay.
#[test]
fn the_wheel_over_a_scale_zooms_its_values_about_the_pointer() {
    let (mut h, _gate) = showing(fixture().write(), at(SHOWN), true);
    wait(&mut h);
    let fit = drawn(&h).y;
    let s = scale(&h);
    assert_eq!(drawn(&h).scales, [s]);
    let p = pos2(s.center().x, s.top() + s.height() * 0.3);
    let under = value_at(s, fit, p.y);
    wheel(&mut h, p, vec2(0.0, 40.0), Modifiers::NONE);
    let zoomed = fixed(&h);
    let by = (fit.1 - fit.0) / (zoomed.1 - zoomed.0);
    assert!(close(by, 0.2f64.exp(), 1e-6), "in by {by}");
    assert!(close(
        value_at(s, zoomed, p.y),
        under,
        (fit.1 - fit.0) * 1e-9
    ));
    assert_eq!(h.state().state.window, Window::At(SHOWN));
    assert_eq!(h.state().scroll_left, Vec2::ZERO);
}

/// With `Wheel::ZoomsAfterPress`, the wheel over a scale is left to the `Ui` until a press in the
/// graph, as over the plot, and then zooms the scale's values.
#[test]
fn with_wheel_after_press_the_wheel_over_a_scale_waits_for_a_press_too() {
    let (mut h, _gate) = showing(fixture().write(), at(SHOWN), true);
    h.state_mut().wheel = Wheel::ZoomsAfterPress;
    wait(&mut h);
    let s = scale(&h);
    wheel(&mut h, s.center(), vec2(0.0, 40.0), Modifiers::NONE);
    assert_eq!(h.state().state.y, Y::Fit, "before a press");
    assert!(close(f64::from(h.state().scroll_left.y), 40.0, 1e-3));
    let p = plot(&h).center();
    button(&mut h, p, true);
    button(&mut h, p, false);
    h.state_mut().scroll_left = Vec2::ZERO;
    wheel(&mut h, s.center(), vec2(0.0, 40.0), Modifiers::NONE);
    assert!(matches!(h.state().state.y, Y::Fixed { .. }));
    assert_eq!(h.state().scroll_left, Vec2::ZERO);
    assert_eq!(h.state().state.window, Window::At(SHOWN));
}

/// Over a trace's value scale, Ctrl or Cmd with the wheel zooms its values about the value under
/// the pointer, and so does a pinch, by its factor; time stays where it was. The graph draws the
/// range the host then holds.
#[test]
fn ctrl_and_the_wheel_or_a_pinch_over_a_scale_zoom_its_values_about_the_pointer() {
    let (mut h, _gate) = showing(fixture().write(), at(SHOWN), true);
    wait(&mut h);
    let fit = drawn(&h).y;
    let s = scale(&h);
    let p = pos2(s.center().x, s.top() + s.height() * 0.3);
    let under = value_at(s, fit, p.y);
    let within = (fit.1 - fit.0) * 1e-9;
    wheel(&mut h, p, vec2(0.0, 40.0), Modifiers::COMMAND);
    let zoomed = fixed(&h);
    let by = (fit.1 - fit.0) / (zoomed.1 - zoomed.0);
    assert!(close(by, 0.2f64.exp(), 1e-6), "in by {by}");
    assert!(close(value_at(s, zoomed, p.y), under, within));
    assert_eq!(drawn(&h).y, zoomed);
    assert_eq!(h.state().state.window, Window::At(SHOWN));
    h.event(egui::Event::Zoom(2.0));
    h.step();
    let pinched = fixed(&h);
    let by = (zoomed.1 - zoomed.0) / (pinched.1 - pinched.0);
    assert!(close(by, 2.0, 1e-9), "in by {by}");
    assert!(close(value_at(s, pinched, p.y), under, within));
    assert_eq!(h.state().state.window, Window::At(SHOWN));
}

/// A drag on a scale moves its values with the pointer by the points dragged, keeping their span
/// and the window, and a new answer leaves them where the drag did.
#[test]
fn a_drag_on_a_scale_moves_its_values_by_the_points_dragged_and_they_stay() {
    let (mut h, _gate) = showing(fixture().write(), at(SHOWN), true);
    wait(&mut h);
    let fit = drawn(&h).y;
    let s = scale(&h);
    drag(&mut h, s.center(), vec2(0.0, 30.0), 3);
    h.step();
    let moved = fixed(&h);
    let per = (fit.1 - fit.0) / f64::from(s.height());
    // Down: the values shown rise, so the trace goes down with the pointer.
    let points = (moved.0 - fit.0) / per;
    assert!(close(points, 30.0, 1e-3), "{points} points");
    assert!(close(
        moved.1 - moved.0,
        fit.1 - fit.0,
        (fit.1 - fit.0) * 1e-9
    ));
    assert_eq!(drawn(&h).y, moved);
    assert_eq!(h.state().state.window, Window::At(SHOWN));
    let earlier = viewer(&h).answer().unwrap();
    h.state_mut().cursor_statistics = true;
    set_stretch(&mut h, 6 * SECOND..7 * SECOND);
    stepped(&mut h, "a new answer", |h| {
        !Arc::ptr_eq(&viewer(h).answer().unwrap(), &earlier)
    });
    h.step();
    assert_eq!(drawn(&h).y, moved);
}

/// A drag on the plot moves along time alone while the trace's values show their fit, by the points
/// dragged along it however it wanders across. Once they are zoomed in from the channel's whole
/// range, it moves them up and down too, by the points dragged; at the whole range, it leaves them.
#[test]
fn a_drag_on_the_plot_moves_the_values_too_once_they_are_zoomed_in() {
    let (mut h, _gate) = showing(fixture().write(), at(SHOWN), true);
    wait(&mut h);
    let p = plot(&h).center();
    let per = (SHOWN.end - SHOWN.start) as f64 / f64::from(plot(&h).width());
    drag(&mut h, p, vec2(-200.0, 60.0), 10);
    assert_eq!(h.state().state.y, Y::Fit);
    let panned = window(&h);
    let points = (panned.start - SHOWN.start) as f64 / per;
    assert!(close(points, 200.0, 1.0), "{points} points along time");

    let s = scale(&h);
    wheel(&mut h, s.center(), vec2(0.0, 40.0), Modifiers::COMMAND);
    let zoomed = fixed(&h);
    drag(&mut h, p, vec2(-100.0, 30.0), 6);
    h.step();
    let moved = fixed(&h);
    let per_value = (zoomed.1 - zoomed.0) / f64::from(plot(&h).height());
    let points = (moved.0 - zoomed.0) / per_value;
    assert!(close(points, 30.0, 1e-3), "{points} points across");
    let along = (window(&h).start - panned.start) as f64 / per;
    assert!(close(along, 100.0, 1.0), "{along} points along time");

    focus_scale(&mut h);
    h.key_press(egui::Key::Home);
    h.step();
    let whole = fixed(&h);
    drag(&mut h, p, vec2(0.0, 30.0), 3);
    h.step();
    assert_eq!(fixed(&h), whole);
}

/// A double click on a scale fits its values to what the window shows again; one on the plot
/// fits nothing.
#[test]
fn a_double_click_on_a_scale_fits_it_and_on_the_plot_fits_nothing() {
    let (mut h, _gate) = showing(fixture().write(), at(SHOWN), true);
    wait(&mut h);
    let fit = drawn(&h).y;
    let s = scale(&h);
    drag(&mut h, s.center(), vec2(0.0, 30.0), 3);
    let moved = fixed(&h);
    let p = plot(&h).center();
    double_click(&mut h, p);
    assert_eq!(fixed(&h), moved);
    double_click(&mut h, s.center());
    assert_eq!(h.state().state.y, Y::Fit);
    assert_eq!(drawn(&h).y, fit);
}

/// A focused scale: ↑ moves the trace up an eighth of its span and ↓ down, each half of it with
/// Shift; + and − zoom about its middle by 1.6; Home shows the channel's whole range, the
/// fixture's 0.35 mA to 3 mA out to round steps, 0 to 3 mA; Enter fits it to the values in view
/// again. A key held with Ctrl or Alt leaves it, and so does any key before it has the focus.
#[test]
fn a_focused_scale_moves_zooms_and_fits_by_its_keys() {
    let (mut h, _gate) = showing(fixture().write(), at(SHOWN), true);
    wait(&mut h);
    let fit = drawn(&h).y;
    let span = fit.1 - fit.0;
    let near =
        |a: (f64, f64), b: (f64, f64)| close(a.0, b.0, span * 1e-9) && close(a.1, b.1, span * 1e-9);
    h.key_press(egui::Key::ArrowUp);
    h.step();
    assert_eq!(h.state().state.y, Y::Fit, "before the focus");
    focus_scale(&mut h);
    h.key_press(egui::Key::ArrowUp);
    h.step();
    let up = (fit.0 - span / 8.0, fit.1 - span / 8.0);
    assert!(near(fixed(&h), up), "{:?} for {up:?}", fixed(&h));
    h.key_press_modifiers(Modifiers::SHIFT, egui::Key::ArrowDown);
    h.step();
    let down = (up.0 + span / 2.0, up.1 + span / 2.0);
    assert!(near(fixed(&h), down), "{:?} for {down:?}", fixed(&h));
    for held in [Modifiers::CTRL, Modifiers::ALT] {
        h.key_press_modifiers(held, egui::Key::ArrowDown);
        h.key_press_modifiers(held, egui::Key::Plus);
        h.step();
        assert!(near(fixed(&h), down), "with {held:?}");
    }
    h.key_press(egui::Key::Plus);
    h.step();
    let mid = (down.0 + down.1) / 2.0;
    let half = span / 1.6 / 2.0;
    assert!(near(fixed(&h), (mid - half, mid + half)), "{:?}", fixed(&h));
    h.key_press(egui::Key::Minus);
    h.step();
    assert!(near(fixed(&h), down), "{:?}", fixed(&h));
    h.key_press(egui::Key::Home);
    h.step();
    assert!(near(fixed(&h), (0.0, 3e-3)), "{:?}", fixed(&h));
    assert_eq!(drawn(&h).y, fixed(&h));
    h.key_press(egui::Key::Enter);
    h.step();
    assert_eq!(h.state().state.y, Y::Fit);
    assert_eq!(drawn(&h).y, fit);
    assert!(h.get_by_label_contains("Scale of I").is_focused());
    assert_eq!(h.state().state.window, Window::At(SHOWN));
}

/// Home on a second trace's scale shows that trace's channel's whole range, 0 to 3 mA for the
/// fixture's I, as the first trace's does, and leaves the other trace's values as they were.
#[test]
fn home_on_any_traces_scale_shows_its_own_channels_whole_range() {
    let (mut h, _gate) = showing(fixture().write(), at(SHOWN), true);
    h.state_mut().traces = [0, I].map(TraceState::new).into();
    wait(&mut h);
    h.get_by_label_contains("Scale of I").focus();
    h.step();
    h.step();
    h.key_press(egui::Key::Home);
    h.step();
    let [voltage, current] = h.state().traces[..] else {
        panic!("two traces");
    };
    assert_eq!(voltage.y, Y::Fit);
    let Y::Fixed { low, high } = current.y else {
        panic!("I's whole range, not {:?}", current.y);
    };
    assert!(
        close(low, 0.0, 1e-12) && close(high, 3e-3, 1e-12),
        "{low}..{high}"
    );
}

/// An arrow on a focused scale is the scale's, from the first frame it has the focus, though a
/// control above the graph is where egui would move the focus.
#[test]
fn an_arrow_on_a_focused_scale_keeps_the_focus_there() {
    struct Above {
        viewer: Option<Viewer>,
        state: ViewState,
        palette: Palette,
    }
    let mut h = Harness::builder()
        .with_size(vec2(1080.0, 700.0))
        .build_ui_state(
            |ui, s: &mut Above| {
                let _ = ui.button("Above");
                if let Some(viewer) = &s.viewer {
                    ui.add(Graph::new(viewer, &mut s.state, &s.palette, I));
                }
            },
            Above {
                viewer: None,
                state: at(SHOWN),
                palette: palette(),
            },
        );
    let gate = Arc::new(Gate::default());
    h.state_mut().viewer = Some(gated(&h.ctx, fixture().write(), &gate, true));
    for _ in 0..400 {
        h.step();
        if h.state()
            .viewer
            .as_ref()
            .is_some_and(|v| v.answer().is_some())
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    h.step();
    let scale = || "Scale of I";
    h.get_by_label_contains(scale()).focus();
    h.step();
    h.key_press(egui::Key::ArrowUp);
    h.step();
    assert!(h.get_by_label_contains(scale()).is_focused());
    let up = h.state().state.y;
    h.key_press(egui::Key::ArrowDown);
    h.step();
    assert!(h.get_by_label_contains(scale()).is_focused());
    assert!(matches!(up, Y::Fixed { .. }) && h.state().state.y != up);
}

/// However far its keys or Ctrl or Cmd with the wheel zoom it in, a scale shows four steps of the
/// instrument's resolution at the least: the fixture codes I in nA, so 4 nA.
#[test]
fn a_scale_zooms_in_no_further_than_four_steps_of_the_instruments_resolution() {
    let (mut h, _gate) = showing(fixture().write(), at(SHOWN), true);
    wait(&mut h);
    focus_scale(&mut h);
    for _ in 0..60 {
        h.key_press(egui::Key::Plus);
    }
    h.step();
    let (low, high) = fixed(&h);
    assert!(close(high - low, 4e-9, 1e-18), "{} A", high - low);
    let s = scale(&h);
    wheel(&mut h, s.center(), vec2(0.0, 400.0), Modifiers::COMMAND);
    let (low, high) = fixed(&h);
    assert!(close(high - low, 4e-9, 1e-18), "{} A", high - low);
}

/// Each trace's scale is a Tab stop, after the plot, in the traces' order.
#[test]
fn each_scale_is_a_tab_stop_after_the_plot() {
    let (mut h, _gate) = showing(fixture().write(), at(SHOWN), true);
    h.state_mut().traces = [0, I].map(TraceState::new).into();
    wait(&mut h);
    let focused = |h: &Harness<'_, Host>, name: &str| {
        h.get_by_label_contains(&format!("Scale of {name}"))
            .is_focused()
    };
    h.key_press(egui::Key::Tab);
    h.step();
    assert!(!focused(&h, "V") && !focused(&h, "I"), "the plot first");
    h.key_press(egui::Key::Tab);
    h.step();
    assert!(focused(&h, "V") && !focused(&h, "I"));
    h.key_press(egui::Key::Tab);
    h.step();
    assert!(focused(&h, "I") && !focused(&h, "V"));
}

/// The pointer on a scale shows a grab, and a grabbing hand while it drags; on the plot, the
/// default.
#[test]
fn a_scale_shows_a_hand_to_grab_it_by() {
    let (mut h, _gate) = showing(fixture().write(), at(SHOWN), true);
    wait(&mut h);
    let s = scale(&h);
    let cursor = |h: &Harness<'_, Host>| h.output().platform_output.cursor_icon;
    h.event(egui::Event::PointerMoved(s.center()));
    h.step();
    assert_eq!(cursor(&h), egui::CursorIcon::Grab);
    drag_with(&mut h, s.center(), vec2(0.0, 20.0), 2, |h| {
        assert_eq!(cursor(h), egui::CursorIcon::Grabbing);
    });
    h.event(egui::Event::PointerMoved(plot(&h).center()));
    h.step();
    assert_eq!(cursor(&h), egui::CursorIcon::Default);
}

/// The wheel over a decode's tracks, drawn under the graph, as over the plot.
#[cfg(feature = "decode")]
mod tracks {
    use super::*;
    use crate::decode::{Decode, DecodeState};
    use crate::tests::decode::{SWD, decoding};
    use crate::tests::finished;

    struct Tracked {
        viewer: Viewer,
        state: ViewState,
        decode: Decode,
        decoded: DecodeState,
        lanes: Vec<usize>,
        wheel: Wheel,
        cursors: crate::Cursors,
        /// The graph's rect, its plot's span across it, and the decoders' rows in it, as the last
        /// frame drew them.
        graph: Rect,
        plot: Range<f32>,
        tracks: Rect,
        scroll_left: Vec2,
    }

    /// SWCLK and SWDIO of tickwave's SWD capture over `window`, with SWD and ADIv5 open
    /// among them, drawn once the decode has drawn them.
    fn tracked(window: Window, wheel: Wheel) -> Harness<'static, Tracked> {
        let ctx = egui::Context::default();
        let viewer = Viewer::open(&ctx, &crate::tests::decode::fixture()).unwrap();
        let lanes = viewer.recording(|r| ["SWCLK", "SWDIO"].map(|c| r.channel(c).unwrap()));
        let mut h = Harness::builder()
            .with_size(vec2(1000.0, 600.0))
            .build_ui_state(
                |ui, v: &mut Tracked| {
                    let palette = palette();
                    let mut graph = Graph::lanes_only(&v.viewer, &mut v.state, &palette)
                        .cursors(&mut v.cursors);
                    graph = graph.wheel(v.wheel);
                    let r = ui.add((graph.lanes(&v.lanes)).decoded(&v.decode, &mut v.decoded));
                    v.scroll_left += ui.input(|i| i.smooth_scroll_delta);
                    if let Some(s) = Graph::shown(&r) {
                        (v.graph, v.plot) = (r.rect, s.plot);
                        v.tracks = (s.layout.held.iter()).fold(Rect::NOTHING, |a, &r| a | r);
                    }
                },
                Tracked {
                    viewer,
                    state: ViewState {
                        window,
                        ..ViewState::default()
                    },
                    decode: decoding(&ctx, SWD),
                    decoded: crate::tests::decode::opened(SWD),
                    lanes: lanes.into(),
                    wheel,
                    cursors: crate::Cursors::default(),
                    graph: Rect::NOTHING,
                    plot: 0.0..0.0,
                    tracks: Rect::NOTHING,
                    scroll_left: Vec2::ZERO,
                },
            );
        let t = std::time::Instant::now();
        while !finished(&h.state().decode) {
            h.step();
            assert!(t.elapsed().as_secs() < 20, "the decode's pass finished");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        h.run_steps(3);
        let v = h.state();
        assert!(v.tracks.height() > 40.0, "the decoder's rows in the graph");
        h
    }

    /// The middle of the tracks, at `x`.
    fn on_tracks(h: &Harness<'_, Tracked>, x: f32) -> Pos2 {
        let v = h.state();
        pos2(x, v.tracks.center().y)
    }

    fn shown(h: &Harness<'_, Tracked>) -> Range<i64> {
        match h.state().state.window.clone() {
            Window::At(w) => w,
            w => panic!("a window of its own, not {w:?}"),
        }
    }

    fn width(w: &Range<i64>) -> f64 {
        (w.end - w.start) as f64
    }

    /// Over the tracks, the wheel zooms time about the pointer, as Ctrl or Cmd with the wheel and a
    /// pinch do, and Shift with it or a sideways swipe moves along time, as over the plot. Over
    /// the tracks' names, the wheel is left to the `Ui`.
    #[test]
    fn the_wheel_over_the_tracks_moves_time_as_over_the_plot() {
        const WINDOW: Range<i64> = 300_000_000..400_000_000;
        let mut h = tracked(Window::At(WINDOW), Wheel::Zooms);
        let plot = h.state().plot.clone();
        let p = on_tracks(&h, plot.start + (plot.end - plot.start) * 0.25);
        let per = |w: &Range<i64>| width(w) / f64::from(plot.end - plot.start);
        let tick_at = |w: &Range<i64>| w.start as f64 + f64::from(p.x - plot.start) * per(w);
        let under = tick_at(&WINDOW);
        wheel(&mut h, p, vec2(0.0, 40.0), Modifiers::NONE);
        let zoomed = shown(&h);
        let by = width(&WINDOW) / width(&zoomed);
        assert!(close(by, 0.2f64.exp(), 1e-3), "the wheel: in by {by}");
        assert!(close(tick_at(&zoomed), under, 2.0), "{zoomed:?}");
        wheel(&mut h, p, vec2(0.0, 40.0), Modifiers::COMMAND);
        let again = shown(&h);
        let by = width(&zoomed) / width(&again);
        assert!(
            close(by, 0.2f64.exp(), 1e-3),
            "Ctrl and the wheel: in by {by}"
        );
        h.event(egui::Event::Zoom(2.0));
        h.step();
        let pinched = shown(&h);
        let by = width(&again) / width(&pinched);
        assert!(close(by, 2.0, 1e-3), "a pinch: in by {by}");
        wheel(&mut h, p, vec2(0.0, -40.0), Modifiers::SHIFT);
        let later = shown(&h);
        let points = (later.start - pinched.start) as f64 / per(&pinched);
        assert!(
            close(points, 40.0, 0.5),
            "Shift and the wheel: {points} points"
        );
        wheel(&mut h, p, vec2(40.0, 0.0), Modifiers::NONE);
        let back = shown(&h);
        let points = (back.start - later.start) as f64 / per(&later);
        assert!(
            close(points, -40.0, 0.5),
            "a sideways swipe: {points} points"
        );
        assert_eq!(h.state().scroll_left, Vec2::ZERO);
        let names = on_tracks(&h, (h.state().graph.left() + plot.start) / 2.0);
        wheel(&mut h, names, vec2(0.0, 40.0), Modifiers::NONE);
        assert_eq!(shown(&h), back, "over the tracks' names");
        assert!(close(f64::from(h.state().scroll_left.y), 40.0, 1e-3));
    }

    /// With `Wheel::ZoomsAfterPress`, the wheel over the tracks is left to the `Ui` until a press, and a
    /// press on the tracks counts as one in the graph; then it zooms until the pointer leaves.
    #[test]
    fn with_wheel_after_press_a_press_on_the_tracks_lets_the_wheel_zoom_there() {
        const WINDOW: Range<i64> = 300_000_000..400_000_000;
        let mut h = tracked(Window::At(WINDOW), Wheel::ZoomsAfterPress);
        let plot = h.state().plot.clone();
        let p = on_tracks(&h, (plot.start + plot.end) / 2.0);
        wheel(&mut h, p, vec2(0.0, 40.0), Modifiers::NONE);
        assert_eq!(shown(&h), WINDOW, "before a press");
        assert!(close(f64::from(h.state().scroll_left.y), 40.0, 1e-3));
        // Pressed on the tracks and let go a little way off, so it's no click on a track.
        let button = |h: &mut Harness<'_, Tracked>, pos, pressed| {
            h.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
            h.step();
        };
        button(&mut h, p, true);
        let off = p + vec2(0.0, 12.0);
        h.event(egui::Event::PointerMoved(off));
        h.step();
        button(&mut h, off, false);
        assert_eq!(shown(&h), WINDOW, "the press moved nothing");
        wheel(&mut h, p, vec2(0.0, 40.0), Modifiers::NONE);
        let zoomed = shown(&h);
        assert!(width(&zoomed) < width(&WINDOW), "{zoomed:?}");
        h.event(egui::Event::PointerGone);
        h.step();
        wheel(&mut h, p, vec2(0.0, 40.0), Modifiers::NONE);
        assert_eq!(shown(&h), zoomed, "once the pointer has left");
    }

    /// The SWD analysis's item that a test reads around: the first a few microseconds long, every
    /// item of both analyses kept, and the tick in its middle.
    fn an_item() -> (escapement_tickwave_decode::Host, i64) {
        let all = crate::tests::decode::kept();
        let item = (all.store(all.index("swd").unwrap()).items().values())
            .find(|i| i.end.is_some_and(|e| e - i.start > 2_000))
            .expect("an item");
        let middle = (item.start + item.end.unwrap()) / 2;
        (all, middle)
    }

    /// Enter on the plot, given the focus through AccessKit, and the frames after.
    fn enter(h: &mut Harness<'_, Tracked>, frames: usize) {
        h.get_by_label_contains("Plot.").focus();
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(frames);
    }

    /// Whether the item `id` of analysis `k` in `all` spans `tick`, and the lane its kind's row
    /// starts at on its track.
    fn spans(
        h: &Harness<'_, Tracked>,
        all: &escapement_tickwave_decode::Host,
        (k, id): (usize, escapement_tickwave_decode::Id),
        tick: i64,
    ) -> (bool, usize) {
        let g = h.state().decode.lock();
        let crate::decode::Phase::Running(r) = &g.phase else {
            panic!("running");
        };
        let (_, rows) = r.lanes[k].schema.layout();
        let store = all.store(all.index(r.host.name(r.lanes[k].id)).unwrap());
        let item = &store.items()[&id];
        let over = item.start <= tick && item.end.is_some_and(|e| tick < e);
        (over, rows[usize::from(id.kind.0)].start)
    }

    /// Enter selects the decoded item whose box lies under cursor A, on the topmost track and the
    /// topmost row of it holding one there.
    #[test]
    fn enter_selects_the_topmost_decoded_item_under_cursor_a() {
        let (all, a) = an_item();
        let mut h = tracked(Window::At(a - 50_000..a + 50_000), Wheel::Zooms);
        h.state_mut().cursors.place_at(a);
        h.step();
        enter(&mut h, 3);
        let picked = h.state().decoded.chosen.selected.expect("an item selected");
        assert_eq!(picked.0, 0, "the topmost track's");
        let (over, row) = spans(&h, &all, picked, a);
        assert!(over, "{picked:?} under {a}");
        let swd = all.store(all.index("swd").unwrap());
        let topmost = (swd.items().values())
            .filter(|i| i.start <= a && i.end.is_some_and(|e| a < e))
            .map(|i| spans(&h, &all, (0, i.id), a).1)
            .min();
        assert_eq!(Some(row), topmost, "the topmost row holding one");
        assert_eq!(h.state().cursors.ticks(), [Some(a), None], "A kept");
    }

    /// Zoomed out, where the track counts items under cursor A, Enter zooms in on them as a click
    /// on the column does, and selects the item under A once one is drawn there.
    #[test]
    fn enter_over_counted_items_zooms_in_and_then_selects() {
        let (all, a) = an_item();
        let mut h = tracked(Window::Follow { span: i64::MAX }, Wheel::Zooms);
        h.state_mut().cursors.place_at(a);
        h.step();
        let before = h.state().state.window.clone();
        enter(&mut h, 1);
        // The zoom waits on the worker as it decodes each window it goes to.
        let t = std::time::Instant::now();
        while h.state().decoded.chosen.selected.is_none() && t.elapsed().as_secs() < 10 {
            h.step();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let Window::At(w) = h.state().state.window.clone() else {
            panic!("zoomed in from {before:?}");
        };
        assert!(w.start <= a && a < w.end, "{w:?}");
        let picked = h.state().decoded.chosen.selected.expect("an item selected");
        assert!(spans(&h, &all, picked, a).0, "{picked:?} under {a}");
    }

    /// Where no item lies under cursor A, here off the window, Enter selects nothing, and the plot
    /// says so.
    #[test]
    fn enter_with_no_item_under_cursor_a_says_so() {
        let (_, a) = an_item();
        let mut h = tracked(Window::At(a - 50_000..a + 50_000), Wheel::Zooms);
        h.state_mut().cursors.place_at(a - 200_000);
        h.step();
        enter(&mut h, 3);
        assert_eq!(h.state().decoded.chosen.selected, None);
        let said = (crate::tests::flat(&h.output().shapes).iter()).any(|s| match &s.shape {
            egui::Shape::Text(t) => t.galley.text() == "No decoded item at cursor A",
            _ => false,
        });
        assert!(said, "the plot says why");
    }
}

/// The trace's value scale where the graph lays it out, beside its row in the names column: with
/// `value_gestures` off, `Shown::scales` lists none.
fn scale_place(h: &Harness<'_, Host>) -> Rect {
    let layout = drawn(h).layout;
    let row = layout.traces[0];
    Rect::from_min_max(
        pos2(layout.gutter.left(), row.top()),
        pos2(layout.gutter.right(), row.bottom()),
    )
}

/// With `value_gestures` off, no gesture on a scale moves or zooms its values: the wheel, Ctrl or
/// Cmd with it, a pinch, a drag and a double click each leave `Y::Fit`. The plain wheel over it is
/// left to the `Ui`, as over the names column, and `Shown::scales` lists no scale. With it on, the
/// wheel there zooms the values.
#[test]
fn with_value_gestures_off_a_scale_takes_no_gesture() {
    let (mut h, _gate) = showing(fixture().write(), at(SHOWN), true);
    h.state_mut().value_gestures = false;
    wait(&mut h);
    let s = scale_place(&h);
    assert_eq!(drawn(&h).scales, []);
    h.state_mut().scroll_left = Vec2::ZERO;
    wheel(&mut h, s.center(), vec2(0.0, 40.0), Modifiers::NONE);
    assert_eq!(h.state().state.y, Y::Fit, "the wheel");
    assert_eq!(h.state().state.window, Window::At(SHOWN));
    assert!(close(f64::from(h.state().scroll_left.y), 40.0, 1e-3));
    wheel(&mut h, s.center(), vec2(0.0, 40.0), Modifiers::COMMAND);
    assert_eq!(h.state().state.y, Y::Fit, "Ctrl or Cmd and the wheel");
    // A pinch there zooms time, as beside a lane in the names column.
    let before = window(&h);
    h.event(egui::Event::PointerMoved(s.center()));
    h.event(egui::Event::Zoom(2.0));
    h.step();
    assert_eq!(h.state().state.y, Y::Fit, "a pinch");
    let after = window(&h);
    let by = (before.end - before.start) as f64 / (after.end - after.start) as f64;
    assert!(close(by, 2.0, 1e-3), "time in by {by}");
    drag(&mut h, s.center(), vec2(0.0, 30.0), 3);
    h.step();
    assert_eq!(h.state().state.y, Y::Fit, "a drag");
    double_click(&mut h, s.center());
    assert_eq!(h.state().state.y, Y::Fit, "a double click");
    h.state_mut().value_gestures = true;
    h.step();
    wheel(&mut h, s.center(), vec2(0.0, 40.0), Modifiers::NONE);
    assert!(matches!(h.state().state.y, Y::Fixed { .. }), "turned on");
}

/// With `value_gestures` off, a drag on the plot moves time alone, even where the trace's values
/// are zoomed in from its channel's whole range, as a drag with it on moves them: they stay where
/// the host set them. A trace left to fit stays so.
#[test]
fn with_value_gestures_off_a_drag_on_the_plot_moves_time_alone() {
    let (mut h, _gate) = showing(fixture().write(), at(SHOWN), true);
    wait(&mut h);
    // Narrower than I's whole range, 0 to 3 mA.
    let narrow = Y::Fixed {
        low: 1e-3,
        high: 2e-3,
    };
    let p = plot(&h).center();
    let per = (SHOWN.end - SHOWN.start) as f64 / f64::from(plot(&h).width());
    h.state_mut().state.y = narrow;
    drag(&mut h, p, vec2(-100.0, 30.0), 6);
    h.step();
    assert_ne!(h.state().state.y, narrow, "with the gestures on");
    h.state_mut().value_gestures = false;
    for y in [narrow, Y::Fit] {
        h.state_mut().state.window = Window::At(SHOWN);
        h.state_mut().state.y = y;
        h.step();
        drag(&mut h, p, vec2(-100.0, 30.0), 6);
        h.step();
        assert_eq!(h.state().state.y, y);
        let along = (window(&h).start - SHOWN.start) as f64 / per;
        assert!(close(along, 100.0, 1.0), "{along} points along time");
    }
}

/// With `value_gestures` off, no scale is a Tab stop, its AccessKit node names its range and no
/// keys, and a scale given the focus through AccessKit takes none. Home on the plot, and pressed by
/// the host, shows the whole recording and leaves the trace's values as the host set them.
#[test]
fn with_value_gestures_off_no_scale_takes_keys_and_home_shows_the_whole_recording_alone() {
    let (mut h, _gate) = showing(fixture().write(), at(SHOWN), true);
    h.state_mut().traces = [0, I].map(TraceState::new).into();
    h.state_mut().value_gestures = false;
    wait(&mut h);
    let node = h.get_by_label_contains("Scale of I");
    let label = node.accesskit_node().label().unwrap_or_default().to_owned();
    assert!(label.ends_with("mA."), "{label}");
    assert!(!label.contains("Up and down"), "{label}");
    let scale_focused = |h: &Harness<'_, Host>| {
        ["Scale of V", "Scale of I"]
            .iter()
            .any(|l| h.get_by_label_contains(l).is_focused())
    };
    for _ in 0..8 {
        h.key_press(egui::Key::Tab);
        h.step();
        assert!(!scale_focused(&h), "a scale took the focus by Tab");
    }
    h.get_by_label_contains("Scale of I").focus();
    h.run_steps(2);
    assert!(
        !scale_focused(&h),
        "a scale kept the focus AccessKit gave it"
    );
    for key in [
        egui::Key::ArrowUp,
        egui::Key::Plus,
        egui::Key::Minus,
        egui::Key::Home,
        egui::Key::Enter,
    ] {
        h.key_press(key);
        h.step();
    }
    assert!(
        h.state().traces.iter().all(|t| t.y == Y::Fit),
        "a focused scale's keys"
    );
    let fixed = Y::Fixed {
        low: 1e-3,
        high: 2e-3,
    };
    h.state_mut().traces[1].y = fixed;
    h.get_by_label_contains("Plot.").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Home);
    h.step();
    assert_eq!(h.state().state.window, Window::Follow { span: i64::MAX });
    assert_eq!(
        [h.state().traces[0].y, h.state().traces[1].y],
        [Y::Fit, fixed]
    );
    h.state_mut().state.window = Window::At(SHOWN);
    h.state_mut().press = Some(egui::Key::Home);
    h.step();
    assert_eq!(h.state().state.window, Window::Follow { span: i64::MAX });
    assert_eq!(
        [h.state().traces[0].y, h.state().traces[1].y],
        [Y::Fit, fixed]
    );
}

// Overlaid rows (ANNOTATIONS.md, "Overlays"): a shared scale's gestures as one trace's, each own
// scale's through `overlay::zoom_each` and `move_each`.

/// The overlaid fixture with its rails in one row on a shared scale and the load's two on their
/// own, the scales in the traces' order: the rails' then the load's.
fn overlays() -> Harness<'static, Host> {
    let sidecar = overlaid_sidecar(RAILS);
    overlaid(
        Some(&sidecar),
        &[V5, V3, V1, LOAD, POWER],
        0..OVERLAID_LENGTH,
    )
}

/// The range trace `channel` drew last.
fn drawn_y(h: &Harness<'_, Host>, channel: usize) -> (f64, f64) {
    (drawn(h).traces.iter())
        .find(|(c, _)| *c == channel)
        .unwrap()
        .1
}

fn span(r: (f64, f64)) -> f64 {
    r.1 - r.0
}

/// The `Y` the host holds for trace `channel`.
fn y_of(h: &Harness<'_, Host>, channel: usize) -> Y {
    h.state()
        .traces
        .iter()
        .find(|t| t.channel == channel)
        .unwrap()
        .y
}

/// Whether the rails share one range, fixed where `fixed`.
fn rails_as_one(h: &Harness<'_, Host>, fixed: bool) -> bool {
    let ys = [V5, V3, V1].map(|c| y_of(h, c));
    let shown = [V5, V3, V1].map(|c| drawn_y(h, c));
    shown[1] == shown[0]
        && shown[2] == shown[0]
        && ys.iter().all(|y| matches!(y, Y::Fixed { .. }) == fixed)
}

#[test]
fn a_shared_scale_zooms_its_traces_as_one_out_to_four_times_the_whole_of_them_all() {
    let mut h = overlays();
    let s = drawn(&h).scales[0];
    let fit = drawn_y(&h, V5);
    wheel(&mut h, s.center(), vec2(0.0, 40.0), Modifiers::NONE);
    assert!(rails_as_one(&h, true));
    assert!(span(drawn_y(&h, V5)) < span(fit));
    // Out as far as it goes: four times the rails' whole range together, 1.8 V to 5 V or so, far
    // past four times V5's own.
    for _ in 0..12 {
        wheel(&mut h, s.center(), vec2(0.0, -400.0), Modifiers::NONE);
    }
    assert!(rails_as_one(&h, true));
    let out = span(drawn_y(&h, V5));
    assert!(out > 4.0 * 3.2 && out <= 4.0 * 5.0, "{out}");
}

#[test]
fn own_scales_zoom_and_move_each_trace_by_its_own_span() {
    let mut h = overlays();
    let s = drawn(&h).scales[1];
    let before = [LOAD, POWER].map(|c| drawn_y(&h, c));
    let p = pos2(s.center().x, s.top() + s.height() * 0.25);
    wheel(&mut h, p, vec2(0.0, 40.0), Modifiers::NONE);
    let after = [LOAD, POWER].map(|c| drawn_y(&h, c));
    let k = [0, 1].map(|i| span(after[i]) / span(before[i]));
    assert!(k[0] < 1.0 && close(k[0], k[1], 1e-6), "{k:?}");
    // About the pointer's place in each: a quarter down from the top.
    let held = [0, 1].map(|i| {
        let at = |r: (f64, f64)| r.0 + 0.75 * span(r);
        at(after[i]) - at(before[i])
    });
    assert!(
        held.iter()
            .zip(&before)
            .all(|(d, b)| d.abs() < span(*b) * 1e-3),
        "{held:?}"
    );
    assert!(
        matches!(y_of(&h, LOAD), Y::Fixed { .. }) && matches!(y_of(&h, POWER), Y::Fixed { .. })
    );
    // A drag moves each by the same share of its span.
    drag(&mut h, s.center(), vec2(0.0, 30.0), 3);
    let moved = [LOAD, POWER].map(|c| drawn_y(&h, c));
    let share = [0, 1].map(|i| (moved[i].0 - after[i].0) / span(after[i]));
    assert!(
        share[0] > 0.0 && close(share[0], share[1], 1e-6),
        "{share:?}"
    );
}

#[test]
fn an_overlaid_scales_keys_and_a_double_click_take_each_of_its_traces() {
    let mut h = overlays();
    let fit = drawn_y(&h, V5);
    h.get_by_label_contains("Scale of Rails").focus();
    h.step();
    h.step();
    h.key_press(egui::Key::Plus);
    h.step();
    assert!(rails_as_one(&h, true) && span(drawn_y(&h, V5)) < span(fit));
    h.key_press(egui::Key::ArrowUp);
    h.step();
    assert!(rails_as_one(&h, true));
    // Home: the whole of the three together.
    h.key_press(egui::Key::Home);
    h.step();
    let whole = drawn_y(&h, V5);
    assert!(
        rails_as_one(&h, true) && whole.0 <= 1.8 && whole.1 >= 5.0,
        "{whole:?}"
    );
    h.key_press(egui::Key::Enter);
    h.step();
    assert!(rails_as_one(&h, false));
    h.key_press(egui::Key::Plus);
    h.step();
    assert!(rails_as_one(&h, true));
    let s = drawn(&h).scales[0];
    double_click(&mut h, s.center());
    assert!(rails_as_one(&h, false));
    assert_eq!(drawn_y(&h, V5), fit);
}

#[test]
fn home_on_the_plot_gives_a_shared_row_the_whole_of_its_traces_and_own_ones_each_theirs() {
    let mut h = overlays();
    h.state_mut().press = Some(egui::Key::Home);
    h.step();
    h.step();
    let rails = drawn_y(&h, V5);
    assert!(
        rails_as_one(&h, true) && rails.0 <= 1.8 && rails.1 >= 5.0,
        "{rails:?}"
    );
    let (load, power) = (y_of(&h, LOAD), y_of(&h, POWER));
    assert!(matches!(load, Y::Fixed { .. }) && matches!(power, Y::Fixed { .. }));
    assert_ne!(load, power);
}

#[test]
fn a_drag_on_an_overlaid_row_zoomed_in_moves_each_of_its_traces() {
    let mut h = overlays();
    let s = drawn(&h).scales[1];
    wheel(&mut h, s.center(), vec2(0.0, 40.0), Modifiers::NONE);
    let before = [LOAD, POWER].map(|c| drawn_y(&h, c));
    let row = drawn(&h).layout.traces[3];
    drag(&mut h, row.center(), vec2(0.0, 30.0), 3);
    let after = [LOAD, POWER].map(|c| drawn_y(&h, c));
    let share = [0, 1].map(|i| (after[i].0 - before[i].0) / span(before[i]));
    assert!(
        share[0] > 0.0 && close(share[0], share[1], 1e-6),
        "{share:?}"
    );
}

#[test]
fn a_range_set_on_a_shared_row_holds_whichever_of_its_traces_shows() {
    let mut h = overlays();
    let s = drawn(&h).scales[0];
    wheel(&mut h, s.center(), vec2(0.0, 40.0), Modifiers::NONE);
    let set = drawn_y(&h, V5);
    // The host stops showing V5 and keeps the rest as they are.
    h.state_mut().traces.retain(|t| t.channel != V5);
    h.step();
    h.step();
    assert_eq!(drawn_y(&h, V3), set);
    assert_eq!(drawn_y(&h, V1), set);
}

#[test]
fn the_value_lock_fits_an_overlaid_rows_traces_each_as_its_scale_says() {
    let mut h = overlays();
    let fit = [V5, LOAD, POWER].map(|c| drawn_y(&h, c));
    for s in drawn(&h).scales {
        wheel(&mut h, s.center(), vec2(0.0, 40.0), Modifiers::NONE);
    }
    // The viewer's lock: every trace fitted, and no scale takes a gesture.
    let host = h.state_mut();
    host.traces.iter_mut().for_each(|t| t.y = Y::Fit);
    host.value_gestures = false;
    h.step();
    h.step();
    assert!(rails_as_one(&h, false));
    assert_eq!([V5, LOAD, POWER].map(|c| drawn_y(&h, c)), fit);
    let s = drawn(&h).layout.traces[0];
    let gutter = drawn(&h).layout.gutter;
    wheel(
        &mut h,
        pos2(gutter.center().x, s.center().y),
        vec2(0.0, 40.0),
        Modifiers::NONE,
    );
    assert!(rails_as_one(&h, false));
}

/// The plot keeps its left edge as a scale's zoom and moves change its marks' labels, wider and
/// narrower than its whole range's: the names column holds room for the widest label the unit
/// can take.
#[test]
fn the_plot_keeps_its_left_edge_as_the_scales_marks_change() {
    let (mut h, _gate) = showing(fixture().write(), at(SHOWN), true);
    wait(&mut h);
    let marks = |h: &Harness<'_, Host>| -> Vec<(String, f32)> {
        let gutter = drawn(h).layout.gutter;
        (crate::tests::flat(&h.output().shapes).iter())
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t)
                    if t.galley.text().ends_with('A') && gutter.contains(t.pos) =>
                {
                    Some((t.galley.text().to_owned(), t.galley.size().x))
                }
                _ => None,
            })
            .collect()
    };
    let left = plot(&h).left();
    let whole = marks(&h);
    let mut seen = vec![(whole.clone(), left)];
    for (low, high) in [(1.34e-3, 1.46e-3), (-0.5e-3, 2.5e-3), (-0.3, 0.3)] {
        h.state_mut().state.y = Y::Fixed { low, high };
        h.step();
        h.step();
        seen.push((marks(&h), plot(&h).left()));
    }
    let widest = |m: &[(String, f32)]| m.iter().map(|(_, w)| *w).fold(0.0, f32::max);
    assert!(
        seen.iter().any(|(m, _)| widest(m) > widest(&whole)),
        "some marks wider than the whole range's: {seen:?}"
    );
    assert!(seen.iter().all(|(_, l)| *l == left), "{seen:?}");
}

/// In the room under the rows that a host says is the graph's (`Graph::reaches`), the wheel zooms,
/// a drag pans and with Shift selects, and a click places a cursor, as on the rows. Past that room,
/// and with none said, nothing does.
#[test]
fn the_room_under_the_rows_works_as_the_plot() {
    let (mut h, _gate) = showing(fixture().write(), at(SHOWN), true);
    let host = h.state_mut();
    host.cursors = Some(crate::Cursors::default());
    host.height = Some(200.0);
    wait(&mut h);
    let rect = drawn(&h).layout.rect;
    let under = pos2(plot(&h).center().x, rect.bottom() + 60.0);
    let notch = vec2(0.0, 120.0);
    let still = |h: &mut Harness<'_, Host>, at: Pos2| {
        wheel(h, at, notch, Modifiers::NONE);
        drag(h, at, vec2(-80.0, 0.0), 4);
        double_click(h, at);
        assert_eq!(window(h), SHOWN, "at {at}");
        assert_eq!(h.state().cursors.as_ref().unwrap().ticks(), [None, None]);
    };
    still(&mut h, under);

    h.state_mut().reaches = Some(rect.height() + 100.0);
    wait(&mut h);
    still(&mut h, under + vec2(0.0, 50.0));
    let pointed = tick_at(&h, &SHOWN, under.x);
    wheel(&mut h, under, notch, Modifiers::NONE);
    let zoomed = window(&h);
    assert!(zoomed.end - zoomed.start < SHOWN.end - SHOWN.start);
    let tick = tick_at(&h, &zoomed, under.x);
    assert!(close(tick, pointed, 1e4), "{tick} under it, not {pointed}");
    drag(&mut h, under, vec2(-80.0, 0.0), 4);
    let moved = window(&h);
    assert!(moved.start > zoomed.start, "{moved:?} from {zoomed:?}");
    super::stretch::shift_drag(&mut h, under, vec2(-80.0, 0.0));
    assert_eq!(window(&h), moved, "Shift sets both");
    assert!(stretch(&h).is_some());
    button(&mut h, under, true);
    button(&mut h, under, false);
    h.step();
    let a = h.state().cursors.as_ref().unwrap().ticks()[0].expect("a cursor");
    let pointed = tick_at(&h, &moved, under.x);
    assert!(close(a as f64, pointed, 1e6), "{a}, not {pointed}");
}
