//! The form that makes a digital channel from an analog one (`Graph::two_levels`).

use egui::accesskit::Role;
use egui::{Key, Modifiers, pos2, vec2};
use egui_kittest::Node;
use egui_kittest::kittest::{NodeT as _, Queryable as _};

use super::*;
use crate::{LevelsAsked, TwoLevels, Window};

/// Pairs in a period of `clock`, and how many periods it has.
const PERIOD: u64 = 100;
const PERIODS: u64 = 400;

/// I at 1 mA for half of each period and at 3 mA for the rest, by way of one sample at 2 mA; no other
/// channel moves with it.
fn clock() -> Capture {
    Capture::new(10_000, PERIOD * PERIODS, |i| match i % 100 {
        0..50 => 1_000_000,
        50 => 2_000_000,
        _ => 3_000_000,
    })
}

/// The form on I, over most of the first five periods of `capture`, once its levels are there.
fn form_on(capture: &Capture, form: TwoLevels) -> (Harness<'static, Host>, Arc<Gate>) {
    let window = 0..capture.tick(5 * PERIOD - 20);
    let state = ViewState {
        window: Window::At(window),
        ..ViewState::default()
    };
    let (mut h, gate) = showing(capture.write(), state, false);
    let host = h.state_mut();
    (host.flags, host.column) = (vec![], true);
    host.two_levels = Some(form);
    wait(&mut h);
    stepped(&mut h, "its levels", |h| {
        flag(h, "high").or(flag(h, "both")).is_some()
    });
    (h, gate)
}

fn form_of(capture: &Capture) -> (Harness<'static, Host>, Arc<Gate>) {
    form_on(capture, TwoLevels::new(I, "I digital"))
}

fn flag<'h>(h: &'h Harness<'_, Host>, name: &'h str) -> Option<Node<'h>> {
    h.query_by_role_and_label(Role::Slider, name)
}

fn place(h: &Harness<'_, Host>, name: &str) -> Rect {
    flag(h, name)
        .unwrap_or_else(|| panic!("no level {name}"))
        .rect()
}

/// What level `name` says, in mA, and how it reads.
fn level(h: &Harness<'_, Host>, name: &str) -> (f64, String) {
    let node = flag(h, name).unwrap_or_else(|| panic!("no level {name}"));
    let says = node.accesskit_node().value().expect("a value");
    let figure = says
        .strip_suffix("\u{a0}mA")
        .unwrap_or_else(|| panic!("{says}"));
    (figure.parse().unwrap(), says.clone())
}

/// Where `ma` is on I's row, by the scale it was drawn on.
fn y_of(h: &Harness<'_, Host>, ma: f64) -> f32 {
    let s = drawn(h);
    let ((lo, hi), row) = (s.y, s.layout.traces[0]);
    row.bottom() - ((ma / 1e3 - lo) / (hi - lo)) as f32 * row.height()
}

fn settled(h: &mut Harness<'_, Host>) {
    stepped(h, "what the levels give", |h| {
        !h.state().two_levels.as_ref().unwrap().waits()
    });
    h.run_steps(2);
}

/// What the form says of its edges.
fn edges(h: &Harness<'_, Host>) -> String {
    let all = h.query_all_by(|n| n.role() == Role::Label);
    let mut says = all.filter_map(|n| n.accesskit_node().value());
    says.find(|says| says.ends_with(" edges") || says.ends_with(" edge"))
        .expect("a count")
}

/// Where the form's trace goes from one level to the other, across the screen.
fn goes(h: &Harness<'_, Host>) -> Vec<f32> {
    let made = drawn(h).layout.made;
    let ink = h.state().palette.trace.unwrap();
    let mut at = vec![];
    for s in flat(&shapes(h)) {
        let Shape::Mesh(mesh) = &s.shape else {
            continue;
        };
        for t in mesh.indices.as_chunks::<3>().0 {
            let v = t.map(|i| mesh.vertices[i as usize]);
            let [a, b, c] = v.map(|v| v.pos);
            let (top, foot) = (a.y.min(b.y).min(c.y), a.y.max(b.y).max(c.y));
            // The line from one to the other is most of the row; one along either is its width.
            let tall = foot - top > made.height() / 3.0;
            if tall && made.contains(a) && v.iter().all(|v| v.color == ink) {
                at.push((a.x + b.x + c.x) / 3.0);
            }
        }
    }
    at.sort_by(f32::total_cmp);
    at.dedup_by(|a, b| (*a - *b).abs() < 3.0);
    at
}

/// Where pair `i` is across the screen.
fn x_of(h: &Harness<'_, Host>, i: u64) -> f32 {
    let s = drawn(h);
    let along = (clock().tick(i) - s.window.start) as f64 / (s.window.end - s.window.start) as f64;
    s.layout.plot.left() + along as f32 * s.layout.plot.width()
}

fn near(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 2.0)
}

fn asked(h: &mut Harness<'_, Host>) -> Option<LevelsAsked> {
    h.state_mut().two_levels.as_mut().unwrap().asked()
}

fn field<'h>(h: &'h Harness<'_, Host>, name: &'h str) -> Node<'h> {
    h.get_by_role_and_label(Role::TextInput, name)
}

fn types(h: &mut Harness<'_, Host>, name: &str, text: &str) {
    field(h, name).focus();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    field(h, name).type_text(text);
    h.run_steps(2);
}

#[test]
fn the_levels_start_at_thirds_and_their_row_is_under_the_trace() {
    let (mut h, _gate) = form_of(&clock());
    for (name, third) in [("high", 7.0 / 3.0), ("low", 5.0 / 3.0)] {
        let (at, says) = level(&h, name);
        assert!((at - third).abs() < 0.02, "{name} {says}");
        assert!((place(&h, name).center().y - y_of(&h, at)).abs() < 1.0);
    }
    let l = drawn(&h).layout;
    assert!(l.made.top() >= l.traces[0].bottom());
    assert!(l.lanes.iter().all(|lane| lane.top() >= l.made.bottom()));
    settled(&mut h);
    assert_eq!(
        edges(&h),
        format!("{} edges", format_count(2 * PERIODS - 1))
    );
    let falls = (1..5).map(|k| k * PERIOD);
    let mut at: Vec<u64> = (0..5).map(|k| k * PERIOD + 51).chain(falls).collect();
    at.sort();
    let at: Vec<f32> = at.into_iter().map(|i| x_of(&h, i)).collect();
    assert!(near(&goes(&h), &at), "{:?} {at:?}", goes(&h));
}

fn format_count(n: u64) -> String {
    escapement_tickwave_view::readouts::format_count(n as i64)
}

#[test]
fn a_dragged_level_stops_at_the_other_and_one_level_goes_the_way_a_drag_sets_off() {
    let (mut h, _gate) = form_of(&clock());
    let (high, low) = (place(&h, "high"), place(&h, "low"));
    let (was, _) = level(&h, "low");
    let by = vec2(0.0, 7.0);
    drag_with(&mut h, high.center(), by, 7, |h| {
        h.step();
        let now = place(h, "high");
        assert!(
            (now.center().y - high.center().y - 7.0).abs() < 1.0,
            "{now:?}"
        );
        assert_eq!(now.x_range(), high.x_range());
    });
    assert_ne!(level(&h, "high").0, was);
    // Well past the low one.
    let from = place(&h, "high").center();
    drag(&mut h, from, low.center() - from + vec2(0.0, 40.0), 20);
    assert_eq!(level(&h, "both").0, was);
    assert!(flag(&h, "low").is_none() && flag(&h, "high").is_none());
    for (up, goes, stays) in [(-30.0, "high", "low"), (30.0, "low", "high")] {
        let from = place(&h, "both").center();
        drag(&mut h, from, vec2(0.0, up), 10);
        assert_eq!(level(&h, stays).0, was);
        let to = place(&h, goes).center();
        assert!((to.y - from.y - up).abs() < 1.0, "{goes} {to:?} {from:?}");
        // And back on the other.
        drag(&mut h, to, vec2(0.0, -2.0 * up), 10);
        assert_eq!(level(&h, "both").0, was);
    }
}

/// The flags of two close levels keep off each other, and each still takes its own.
#[test]
fn two_close_levels_can_both_be_read_and_dragged() {
    let (mut h, _) = form_of(&clock());
    settled(&mut h);
    let (high, _) = level(&h, "high");
    let near = y_of(&h, high) + 3.0;
    let from = place(&h, "low").center();
    drag(&mut h, from, vec2(0.0, near - from.y), 10);
    h.run_steps(2);
    let (low, _) = level(&h, "low");
    assert!(low < high && (y_of(&h, low) - near).abs() < 2.0, "{low}");
    let [above, under] = ["high", "low"].map(|name| place(&h, name));
    assert!(above.bottom() <= under.top(), "{above:?} {under:?}");
    drag(&mut h, above.center(), vec2(0.0, -40.0), 10);
    h.run_steps(2);
    assert!(level(&h, "high").0 > high);
    assert_eq!(level(&h, "low").0, low);
}

#[test]
fn a_level_is_dragged_by_its_line_too() {
    let (mut h, _gate) = form_of(&clock());
    let (at, _) = level(&h, "high");
    let window = drawn(&h).window;
    let on_line = pos2(
        drawn(&h).layout.plot.center().x,
        place(&h, "high").center().y,
    );
    drag(&mut h, on_line, vec2(5.0, -20.0), 10);
    assert!(level(&h, "high").0 > at);
    assert_eq!(drawn(&h).window, window);
}

#[test]
fn arrows_move_a_level_by_a_step_and_pages_by_ten() {
    let (mut h, _gate) = form_of(&clock());
    let (from, says) = level(&h, "high");
    let decimals = says.split_once('.').unwrap().1.find('\u{a0}').unwrap();
    // As the form opens, the high level has the focus.
    h.key_press(Key::ArrowUp);
    h.run_steps(2);
    let step = level(&h, "high").0 - from;
    let least = 0.1_f64.powi(decimals as i32);
    assert!(step > least / 2.0, "{step}");
    h.key_press(Key::PageDown);
    h.run_steps(2);
    let (to, says) = level(&h, "high");
    assert!(
        (to - (from - 9.0 * step)).abs() < least / 2.0,
        "{to} {from} {step}"
    );
    assert_eq!(
        says.split_once('.').unwrap().1.find('\u{a0}'),
        Some(decimals)
    );
    h.key_press(Key::Tab);
    h.run_steps(2);
    assert!(flag(&h, "low").unwrap().accesskit_node().is_focused());
    h.key_press(Key::ArrowDown);
    h.run_steps(2);
    assert_eq!(level(&h, "high").0, to);
}

#[test]
fn assistive_technology_moves_a_level() {
    let (mut h, _gate) = form_of(&clock());
    let (from, _) = level(&h, "low");
    let ask = |h: &mut Harness<'_, Host>, action, data| {
        let id = flag(h, "low").unwrap().accesskit_node().locate().0;
        h.event(egui::Event::AccessKitActionRequest(
            egui::accesskit::ActionRequest {
                action,
                target_tree: egui::accesskit::TreeId::ROOT,
                target_node: id,
                data,
            },
        ));
        h.run_steps(2);
    };
    ask(&mut h, egui::accesskit::Action::Decrement, None);
    assert!(level(&h, "low").0 < from);
    let to = egui::accesskit::ActionData::NumericValue(0.001_5);
    ask(&mut h, egui::accesskit::Action::SetValue, Some(to));
    assert_eq!(level(&h, "low").0, 1.5);
}

#[test]
fn a_level_typed_is_taken_as_it_is_typed_and_waits_at_the_end_of_the_scale() {
    let (mut h, _gate) = form_of(&clock());
    types(&mut h, "High from", "2.2221 mA");
    assert_eq!(level(&h, "high").1, "2.2221\u{a0}mA");
    types(&mut h, "High from", "900 mA");
    let row = drawn(&h).layout.traces[0];
    assert!((place(&h, "high").center().y - row.top()).abs() < 1.0);
    // Never past the other, whichever way it's typed.
    types(&mut h, "High from", "0.5 mA");
    assert_eq!(level(&h, "both").0, 1.67);
}

#[test]
fn what_is_no_level_says_so_and_escape_puts_back_the_one_before() {
    let (mut h, _gate) = form_of(&clock());
    let (was, _) = level(&h, "low");
    types(&mut h, "Low from", "1.2 mA");
    assert_eq!(level(&h, "low").0, 1.2);
    types(&mut h, "Low from", "a third");
    let invalid = |h: &Harness<'_, Host>| field(h, "Low from").accesskit_node().data().invalid();
    assert!(invalid(&h).is_some());
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(invalid(&h).is_none());
    assert_eq!((level(&h, "low").0, asked(&mut h)), (was, None));
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert_eq!(asked(&mut h), Some(LevelsAsked::Shut));
}

#[test]
fn escape_puts_back_a_level_that_is_dragged() {
    let (mut h, _gate) = form_of(&clock());
    let (was, at) = (level(&h, "high").0, place(&h, "high").center());
    drag_with(&mut h, at, vec2(0.0, -30.0), 10, |h| {
        assert_ne!(level(h, "high").0, was);
        h.key_press(Key::Escape);
        h.run_steps(2);
        assert_eq!(level(h, "high").0, was);
    });
    assert_eq!((level(&h, "high").0, asked(&mut h)), (was, None));
}

#[test]
fn a_cursors_line_goes_behind_the_buttons() {
    let (mut h, _gate) = form_of(&clock());
    settled(&mut h);
    let make = h.get_by_role_and_label(Role::Button, "Add the row").rect();
    let s = drawn(&h);
    let along = (make.center().x - s.layout.plot.left()) / s.layout.plot.width();
    let long = (s.window.end - s.window.start) as f32;
    let at = s.window.start + (along * long) as i64;
    set_stretch(&mut h, at..at + 1);
    h.run_steps(2);
    let shapes = flat(&shapes(&h));
    let crosses = |s: &ClippedShape| match &s.shape {
        Shape::LineSegment { points: [a, b], .. } => {
            a.x == b.x && make.x_range().contains(a.x) && a.y.max(b.y) >= make.center().y
        }
        _ => false,
    };
    let words =
        |s: &ClippedShape| matches!(&s.shape, Shape::Text(t) if t.galley.text() == "Add the row");
    let line = shapes.iter().rposition(crosses).expect("a cursor's line");
    let button = shapes.iter().rposition(words).expect("the button's words");
    assert!(line < button, "{line} over {button}");
}

#[test]
fn a_levels_line_shows_over_a_trace_of_its_own_ink() {
    let (h, _gate) = form_of(&clock());
    let p = h.state().palette.clone();
    let across = drawn(&h).layout.plot.x_range();
    let shapes = flat(&shapes(&h));
    let lines = shapes.iter().filter_map(|s| match &s.shape {
        Shape::LineSegment {
            points: [a, b],
            stroke,
        } if a.y == b.y && a.x <= across.min && b.x >= across.max => Some((a.y, *stroke)),
        _ => None,
    });
    let lines: Vec<_> = lines.collect();
    let last = |ink, name| {
        let y = place(&h, name).center().y;
        let at = lines.iter().rposition(|l| l.1.color == ink && l.0 == y);
        at.unwrap_or_else(|| panic!("{name} {lines:?}"))
    };
    for name in ["high", "low"] {
        let (halo, line) = (last(p.surface, name), last(p.ink, name));
        assert!(lines[halo].1.width >= lines[line].1.width + 2.0);
        // Nor does the other's halo go over it.
        assert!(last(p.surface, "high").max(last(p.surface, "low")) < line);
    }
}

#[test]
fn escape_is_left_to_a_dragged_cursor() {
    let (mut h, _gate) = form_of(&clock());
    set_stretch(&mut h, 1_000..20_000);
    h.run_steps(2);
    let plot = drawn(&h).layout.plot;
    let at = pos2(x_of(&h, 200), plot.bottom() - 2.0);
    drag_with(&mut h, at, vec2(30.0, 0.0), 5, |h| {
        assert!(h.state().cursors.as_ref().unwrap().dragged().is_some());
        h.key_press(Key::Escape);
        h.run_steps(2);
    });
    assert_eq!(asked(&mut h), None);
}

#[test]
fn the_trace_is_there_before_the_count_and_the_last_one_until_the_next() {
    let (mut h, gate) = form_of(&clock());
    let _opens = Opens(Arc::clone(&gate));
    settled(&mut h);
    let all = goes(&h);
    gate.close();
    // Over all that the signal reaches, so no edge is left.
    let at = place(&h, "high").center();
    let up = y_of(&h, 3.05) - at.y;
    drag_with(&mut h, at, vec2(0.0, up), 10, |h| {
        h.step();
        assert!(level(h, "high").0 > 3.0);
        assert_eq!(goes(h), all);
        assert_eq!(edges(h), "\u{2026} edges");
        gate.open();
        stepped(h, "the next trace", |h| goes(h).is_empty());
    });
    settled(&mut h);
    assert_eq!(edges(&h), "0 edges");
}

#[test]
fn a_channel_that_rests_at_one_value_has_one_level_and_no_edge() {
    let (mut h, _gate) = form_of(&Capture::new(10_000, 40_000, |_| 2_000_000));
    let row = drawn(&h).layout.traces[0];
    assert!((place(&h, "both").center().y - row.center().y).abs() < 1.0);
    settled(&mut h);
    assert_eq!(edges(&h), "0 edges");
}

#[test]
fn add_the_row_asks_for_the_channel_and_says_why_there_is_none() {
    let (mut h, _gate) = form_of(&clock());
    types(&mut h, "Low from", "1.2 mA");
    types(&mut h, "Name", "  load on ");
    h.get_by_role_and_label(Role::Button, "Add the row").click();
    h.run_steps(2);
    let make = |name: &str| LevelsAsked::Make {
        name: name.into(),
        low: 0.001_2,
        high: 0.002_33,
    };
    assert_eq!(asked(&mut h), Some(make("load on")));

    let form = h.state_mut().two_levels.as_mut().unwrap();
    form.works(true);
    let (was, at) = (level(&h, "high").0, place(&h, "high").center());
    drag(&mut h, at, vec2(0.0, -30.0), 5);
    h.key_press(Key::ArrowUp);
    h.get_by_role_and_label(Role::Button, "Add the row").click();
    h.run_steps(2);
    assert_eq!((level(&h, "high").0, asked(&mut h)), (was, None));

    let form = h.state_mut().two_levels.as_mut().unwrap();
    form.works(false);
    form.refused("The disk is full");
    h.run_steps(2);
    h.get_by_role_and_label(Role::Label, "The disk is full");
    // Enter in its name does what the button does; with none it has the one it came with.
    types(&mut h, "Name", " ");
    assert!(h.query_by_label("The disk is full").is_none());
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(asked(&mut h), Some(make("I digital")));
}

#[test]
fn the_pointer_by_an_edge_shows_the_sample_that_made_it() {
    let (mut h, _gate) = form_of(&clock());
    settled(&mut h);
    let made = drawn(&h).layout.made;
    let on_trace = |h: &Harness<'_, Host>| {
        let row = drawn(h).layout.traces[0];
        let mut reads = texts(h);
        reads.retain(|t| row.contains(t.1.center()));
        reads.into_iter().map(|t| t.0).collect::<Vec<_>>()
    };
    // Pair 51 is the first over the high level, pair 100 the first under the low one.
    for (pair, says) in [
        (51, "5.100\u{a0}ms, 3.000\u{a0}mA"),
        (100, "10.000\u{a0}ms, 1.000\u{a0}mA"),
    ] {
        let x = x_of(&h, pair);
        for y in [
            drawn(&h).layout.traces[0].bottom() - 4.0,
            made.bottom() - 10.0,
        ] {
            h.event(egui::Event::PointerMoved(pos2(x + 5.0, y)));
            stepped(&mut h, says, |h| texts(h).iter().any(|t| t.0 == says));
            let dots = flat(&shapes(&h)).into_iter().filter_map(|s| match s.shape {
                Shape::Circle(c) if (c.center.x - x).abs() < 1.0 => Some(c.center.y),
                _ => None,
            });
            let ma = if pair == 51 { 3.0 } else { 1.0 };
            let at = y_of(&h, ma);
            assert!(dots.into_iter().any(|y| (y - at).abs() < 1.0));
            // In place of what the trace reads there.
            assert_eq!(on_trace(&h), [says]);
        }
    }
    let between = (x_of(&h, 51) + x_of(&h, 100)) / 2.0;
    let row = drawn(&h).layout.traces[0];
    h.event(egui::Event::PointerMoved(pos2(between, row.center().y)));
    h.run_steps(3);
    assert_eq!(on_trace(&h), ["3.000\u{a0}mA"]);
    let on_made = pos2(between, made.bottom() - 10.0);
    h.event(egui::Event::PointerMoved(on_made));
    h.run_steps(3);
    assert_eq!(on_trace(&h), [""; 0]);
}

#[test]
fn an_edge_asked_for_before_a_drag_leaves_those_after_it_to_be_read() {
    let (mut h, gate) = form_of(&clock());
    let _opens = Opens(Arc::clone(&gate));
    settled(&mut h);
    gate.close();
    let by_edge = pos2(x_of(&h, 51), drawn(&h).layout.traces[0].bottom() - 4.0);
    h.event(egui::Event::PointerMoved(by_edge));
    h.run_steps(2);
    let line = pos2(by_edge.x, place(&h, "high").center().y);
    drag_with(&mut h, line, vec2(0.0, -20.0), 5, |h| {
        gate.open();
        settled(h);
    });
    h.event(egui::Event::PointerMoved(by_edge));
    let says = "5.100\u{a0}ms, 3.000\u{a0}mA";
    stepped(&mut h, says, |h| texts(h).iter().any(|t| t.0 == says));
}

/// The texts in the names column beside the first trace's row.
fn beside(h: &Harness<'_, Host>) -> Vec<(String, Rect)> {
    let l = drawn(h).layout;
    let cell = Rect::from_x_y_ranges(l.gutter.x_range(), l.traces[0].y_range());
    let mut texts = texts(h);
    texts.retain(|t| cell.contains(t.1.center()));
    texts
}

#[test]
fn what_an_edge_says_stays_in_the_row_of_the_trace() {
    // Its values are the ends of the scale, so that neither has room on both sides.
    let ends = Capture::new(10_000, PERIOD * PERIODS, |i| match i % 100 {
        0..50 => 0,
        _ => 3_000_000,
    });
    let (mut h, _gate) = form_of(&ends);
    settled(&mut h);
    for (pair, says) in [(50, "5.000\u{a0}ms, "), (100, "10.000\u{a0}ms, ")] {
        let row = drawn(&h).layout.traces[0];
        h.event(egui::Event::PointerMoved(pos2(
            x_of(&h, pair),
            row.center().y,
        )));
        let tip = |h: &Harness<'_, Host>| texts(h).into_iter().find(|t| t.0.starts_with(says));
        stepped(&mut h, says, |h| tip(h).is_some());
        let at = tip(&h).unwrap().1;
        assert!(
            row.top() <= at.top() && at.bottom() <= row.bottom(),
            "{at:?} in {row:?}"
        );
    }
}

/// So that a name has the room it has without a form: the pointer on the trace reads it there.
#[test]
fn the_flags_stand_in_the_place_of_what_the_row_reads() {
    let rails = overlaid_sidecar(RAILS);
    let shared = || {
        let mut h = overlaid(Some(&rails), &[V5, V3, V1], 4_000..6_000);
        h.state_mut().column = true;
        h.state_mut().two_levels = Some(TwoLevels::new(V3, "V3 digital"));
        h
    };
    for mut h in [form_of(&clock()).0, shared()] {
        stepped(&mut h, "its flags", |h| flag(h, "low").is_some());
        settled(&mut h);
        let still = beside(&h);
        let s = drawn(&h);
        let on = pos2(s.layout.plot.center().x, s.layout.traces[0].bottom() - 4.0);
        h.event(egui::Event::PointerMoved(on));
        h.run_steps(3);
        assert_eq!(beside(&h), still);
        h.state_mut().two_levels = None;
        h.run_steps(3);
        assert_ne!(beside(&h), still, "without them it reads");
    }
}

#[test]
fn other_levels_of_a_channel_stand_in_its_place() {
    let form = TwoLevels::new(I, "DIO1").changes(LANES[1], [0.001_2, 0.002_8]);
    let (mut h, _gate) = form_on(&clock(), form);
    assert_eq!([level(&h, "low").0, level(&h, "high").0], [1.2, 2.8]);
    let l = drawn(&h).layout;
    assert!(l.made.top() >= l.lanes[0].bottom() && l.made.bottom() <= l.lanes[2].top());
    assert!(!l.lanes[1].is_positive(), "{:?}", l.lanes[1]);
    let grip = h.get_by_label_contains("Move DIO1").rect();
    let name = field(&h, "Name").rect();
    assert!(
        (grip.center().y - name.center().y).abs() < 1.0,
        "{grip:?} beside {name:?}"
    );
    let change = |h: &mut Harness<'_, Host>| {
        h.get_by_role_and_label(Role::Button, "Change the row")
            .click();
        h.run_steps(2);
        asked(h)
    };
    // As it is there is nothing to change.
    assert_eq!(change(&mut h), Some(LevelsAsked::Shut));
    types(&mut h, "High from", "2.5 mA");
    let make = LevelsAsked::Make {
        name: "DIO1".into(),
        low: 0.001_2,
        high: 0.002_5,
    };
    assert_eq!(change(&mut h), Some(make));
}

#[test]
fn a_channel_with_no_row_has_no_form() {
    let (mut h, _gate) = form_of(&clock());
    h.state_mut().trace = None;
    h.run_steps(3);
    assert!(flag(&h, "high").is_none());
    assert!(!drawn(&h).layout.made.is_positive());
}
