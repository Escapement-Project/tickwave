//! A group held at a place and stretched about it from another (`ShapeState::hold`): what holds it,
//! where a drag and the keys take it, and what its rows draw meanwhile.

use egui::{Modifiers, vec2};
use egui_kittest::kittest::Queryable as _;

use super::shape::{PER, asked, landed_moved, shape, x_of};
use super::taking::{drag, rooms, taking};
use super::*;
use crate::view::format::model::Ratio;
use crate::{Clock, ShapeChange};

/// The group DIO3 is in: it is high for 30 ms from each second, and in the first group under_range is
/// for 20 ms from each half.
const SECOND_GROUP: usize = 2;

/// `taking`, the second group moved by `ms`.
fn aligned(ms: i64) -> (Harness<'static, Host>, Arc<Gate>) {
    let (mut h, gate) = taking();
    shape(&mut h).set_align(SECOND_GROUP, ms * MS);
    landed_moved(&mut h);
    (h, gate)
}

fn hold(h: &mut Harness<'_, Host>) {
    h.state_mut().taking.as_mut().unwrap().hold = Some(SECOND_GROUP);
    h.state_mut().shape_changes.clear();
    h.run_steps(2);
    let changes = std::mem::take(&mut h.state_mut().shape_changes);
    assert_eq!(
        changes,
        [ShapeChange::Aligned {
            group: SECOND_GROUP
        }]
    );
}

/// Where the group is held and was stretched to, on the axis, and its stretch.
fn clock(h: &mut Harness<'_, Host>) -> Option<(Vec<i64>, Ratio)> {
    let shape = shape(h);
    let (lie, clock) = (shape.lie(SECOND_GROUP), shape.clock(SECOND_GROUP)?);
    let pins = clock.pins.iter().map(|&t| lie.place(t));
    Some((pins.collect(), clock.stretch))
}

/// The xs at which DIO3's row draws an edge, clear of the row's ends.
fn edges(h: &Harness<'_, Host>) -> Vec<f32> {
    let row = *drawn(h).layout.lanes.last().unwrap();
    let corners = super::shape::corners(h, row).into_iter().map(|p| p.x);
    let within = row.shrink2(vec2(40.0, 0.0)).x_range();
    let mut xs: Vec<f32> = corners.filter(|&x| within.contains(x)).collect();
    xs.dedup_by(|a, b| (*a - *b).abs() < 2.0);
    xs
}

fn middle(h: &Harness<'_, Host>) -> i64 {
    let window = drawn(h).window.clone();
    i64::midpoint(window.start, window.end)
}

#[test]
fn a_group_is_held_at_the_edge_it_shares_nearest_the_middle_and_let_go_of_where_it_was() {
    // DIO3's rises on under_range's.
    let (mut h, _gate) = aligned(-500);
    let middle = middle(&h);
    let shared = [500 * MS, 1_500 * MS].into_iter();
    let nearest = shared.min_by_key(|t| t.abs_diff(middle)).unwrap();
    hold(&mut h);
    assert_eq!(clock(&mut h), Some((vec![nearest], Ratio::ONE)));
    assert_eq!(shape(&mut h).align(SECOND_GROUP), -500 * MS);
    hold(&mut h);
    assert_eq!(clock(&mut h), None);
    assert_eq!(shape(&mut h).align(SECOND_GROUP), -500 * MS);
}

#[test]
fn with_no_edge_shared_it_is_held_at_the_middle() {
    let (mut h, _gate) = aligned(-300);
    let middle = middle(&h);
    hold(&mut h);
    assert_eq!(clock(&mut h), Some((vec![middle], Ratio::ONE)));
}

/// `aligned(-500)`, held where DIO3 and under_range both rise at 0.5 s.
fn held() -> (Harness<'static, Host>, Arc<Gate>) {
    let (mut h, gate) = aligned(-500);
    let pins = vec![1_000 * MS];
    let stretch = Ratio::ONE;
    shape(&mut h).set_clock(SECOND_GROUP, Some(Clock { stretch, pins }));
    h.run_steps(2);
    (h, gate)
}

/// Dragged 1 s after where it is held, by 20 ms: its ticks are 2 % longer, the place held stays, the
/// place dragged is under the pointer, and the rows draw both. The viewer reads it as before, until a
/// recording has that stretch.
#[test]
fn a_drag_stretches_it_about_where_it_is_held() {
    let (mut h, _gate) = held();
    let before = edges(&h);
    let given = asked(&h);
    let band = rooms(&h).heads[SECOND_GROUP].rect;
    let from = egui::pos2(x_of(&h, 1_500 * MS), band.center().y);
    drag(&mut h, from, vec2(10.0, 0.0), Modifiers::ALT);
    let stretch = Ratio::new(51, 50).unwrap();
    assert_eq!(clock(&mut h), Some((vec![500 * MS, 1_520 * MS], stretch)));
    assert_eq!(
        h.state().shape_changes,
        [ShapeChange::Aligned {
            group: SECOND_GROUP
        }]
    );
    let after = edges(&h);
    assert_eq!(before.len(), after.len(), "{before:?} {after:?}");
    let pin = x_of(&h, 500 * MS);
    for (was, is) in before.iter().zip(&after) {
        let to = pin + (was - pin) * 1.02;
        assert!((is - to).abs() < 0.6, "{was} came to {is}, not {to}");
    }
    assert!((x_of(&h, 1_520 * MS) - (from.x + 10.0)).abs() < 0.1);
    assert!(!shape(&mut h).is_read());
    assert_eq!(asked(&h), given, "read as it was");
}

/// A drag's words, beside the pointer.
fn said(h: &Harness<'_, Host>) -> Option<String> {
    let words = texts(h).into_iter().map(|(t, _)| t);
    { words }.find(|t| t.contains("ppm") || t.contains('%') || t.starts_with("Both clocks"))
}

/// DIO3 rises at 0.5 s, where it is held, and at 1.5 s, on under_range's rises, and falls 10 ms, 5
/// points, past under_range's falls.
#[test]
fn it_lands_on_another_groups_edge_but_on_none_near_where_it_is_held() {
    let (mut h, _gate) = held();
    let at = |h: &Harness<'_, Host>, ms: i64| {
        let band = rooms(h).heads[SECOND_GROUP].rect;
        egui::pos2(x_of(h, ms * MS), band.center().y)
    };
    let from = at(&h, 1_500);
    drag(&mut h, from, vec2(-40.0, 0.0), Modifiers::ALT);
    let short = (vec![500 * MS, 1_420 * MS], Ratio::new(23, 25).unwrap());
    assert_eq!(clock(&mut h), Some(short));
    let from = at(&h, 1_420);
    drag(&mut h, from, vec2(39.0, 0.0), Modifiers::NONE);
    let on_it = (vec![500 * MS, 1_500 * MS], Ratio::ONE);
    assert_eq!(clock(&mut h), Some(on_it), "a point short");
    // Its second pulse comes 32 points short, and the fall at 0.53 s is still within reach.
    let from = at(&h, 1_600);
    drag(&mut h, from, vec2(-50.0, 0.0), Modifiers::NONE);
    let free = (vec![500 * MS, 1_500 * MS], Ratio::new(10, 11).unwrap());
    assert_eq!(clock(&mut h), Some(free));
}

#[test]
fn a_drag_says_how_far_its_clock_is_off_and_whether_it_landed() {
    let (mut h, _gate) = held();
    let band = rooms(&h).heads[SECOND_GROUP].rect;
    let from = egui::pos2(x_of(&h, 1_500 * MS), band.center().y);
    h.event(egui::Event::PointerMoved(from));
    h.step();
    button(&mut h, from, true);
    for (dx, words) in [
        (
            3.0,
            "Both clocks alike, DIO3 \u{2191} on under_range \u{2191}",
        ),
        (20.0, "4.00 % slow"),
        (-30.0, "6.00 % fast"),
        (-200.0, "10.00 % fast"),
    ] {
        h.event(egui::Event::PointerMoved(from + vec2(dx, 0.0)));
        h.step();
        assert_eq!(said(&h).as_deref(), Some(words), "{dx}");
    }
    button(&mut h, from, false);
    h.run_steps(2);
    assert_eq!(said(&h), None);
}

#[test]
fn its_keys_stretch_it_at_the_place_it_was_stretched_at_last() {
    let (mut h, _gate) = held();
    let middle = middle(&h);
    let press = |h: &mut Harness<'_, Host>| {
        let band = h.get_by_label_contains("Stretch second, held where it's pinned");
        band.focus();
        h.run_steps(2);
        h.key_press(egui::Key::ArrowRight);
        h.run_steps(2);
        clock(h).unwrap().0
    };
    assert_eq!(press(&mut h), [500 * MS, middle + PER]);
    assert_eq!(press(&mut h), [500 * MS, middle + 2 * PER]);
}

#[test]
fn a_pin_is_a_line_down_to_its_groups_last_row_with_a_dot_on_its_band_and_one_on_the_strip() {
    let (mut h, _gate) = held();
    h.state_mut().over = Some(Over::default());
    h.run_steps(3);
    let (x, ink) = (x_of(&h, 500 * MS), palette().ink);
    let band = rooms(&h).heads[SECOND_GROUP].rect;
    let dots: Vec<_> = (shapes(&h).iter())
        .filter_map(|s| match &s.shape {
            egui::Shape::Circle(c) if c.fill == ink => Some((c.center, c.radius)),
            _ => None,
        })
        .collect();
    let on_band = dots.iter().filter(|(at, _)| band.contains(*at));
    assert!(on_band.clone().all(|(at, _)| (at.x - x).abs() < 0.1) && on_band.count() == 1);
    let strip = dots.iter().filter(|(_, r)| *r == 4.0);
    assert_eq!(strip.count(), 1);
}
