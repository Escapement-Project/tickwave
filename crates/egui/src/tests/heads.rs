//! A group's grip on its head band (`ShapeState::set_groups`), as the web view's head grip: a drag
//! moving every channel of the group by the ticks the pointer crosses, an edge of it landing on
//! another group's within six points while it moves and within 24 once let go, unless Alt is
//! held; its alignment said beside the pointer; the window scrolled while it is held at the plot's
//! edge; its keys; its AccessKit node and its place in the focus order; and what each frame says
//! it changed.

use egui::{Modifiers, Pos2, pos2, vec2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use escapement_tickwave_view::shape::key_step;

use super::shape::{PER, asked, landed_moved, pulsed, shape, shaped};
use super::*;
use crate::layout::HEAD;
use crate::{ShapeChange, Window};

const DIO0: usize = 3;
const DIO1: usize = 4;
const DIO2: usize = 5;
/// The group DIO3 is in.
const SECOND: usize = 1;

/// Verge's pulsed fixture in lanes UNDER, DIO0 to DIO3, under_range high from 0.5 s to 0.52 s of
/// each second and DIO3 from each second to 30 ms on: UNDER and DIO0 one recording, DIO1 to DIO3
/// another.
fn grouped() -> (Harness<'static, Host>, Arc<Gate>) {
    let mut cap = pulsed();
    cap.under = |i| (500..520).contains(&(i % 1000));
    let (mut h, gate) = shaped(cap.write(), true);
    let host = h.state_mut();
    (host.flags, host.lanes) = (vec![], vec![UNDER, DIO0, DIO1, DIO2, DIO3]);
    host.shape.as_mut().unwrap().set_groups(vec![
        ("first".into(), vec![UNDER, DIO0]),
        ("second".into(), vec![DIO1, DIO2, DIO3]),
    ]);
    super::shape::align(&mut h, PER);
    (h, gate)
}

/// The middle of group `group`'s grip, on its first head band.
fn head_grip(h: &Harness<'_, Host>, group: usize) -> Pos2 {
    let l = drawn(h).layout;
    let head = (l.heads.iter().find(|x| x.group == group)).expect("a head band");
    pos2(l.gutter.left() + 7.0, head.rect.center().y)
}

fn align(h: &mut Harness<'_, Host>, group: usize) -> i64 {
    shape(h).align(group)
}

/// What the frames since the last call changed of the shape, in order.
fn changes(h: &mut Harness<'_, Host>) -> Vec<ShapeChange> {
    std::mem::take(&mut h.state_mut().shape_changes)
}

/// The words beside the pointer, where a group's grip says its alignment.
fn says(h: &Harness<'_, Host>) -> Option<String> {
    (texts(h).into_iter())
        .map(|(t, _)| t)
        .find(|t| t.starts_with("Aligned by "))
}

/// A press on group `group`'s grip, `steps` moves `dx` points along with `modifiers` held, each
/// frame's words beside the pointer, then the release: what the moves' frames changed, and the
/// words.
fn drag_head(
    h: &mut Harness<'_, Host>,
    group: usize,
    dx: f32,
    steps: u32,
    modifiers: Modifiers,
) -> (Vec<ShapeChange>, Vec<Option<String>>) {
    let from = head_grip(h, group);
    h.event(egui::Event::PointerMoved(from));
    h.step();
    h.event(egui::Event::ModifiersChanged(modifiers));
    h.step();
    button(h, from, true);
    changes(h);
    let mut said = Vec::new();
    for step in 1..=steps {
        h.event(egui::Event::PointerMoved(
            from + vec2(dx * step as f32 / steps as f32, 0.0),
        ));
        h.step();
        said.push(says(h));
    }
    let moved = changes(h);
    button(h, from + vec2(dx, 0.0), false);
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.step();
    (moved, said)
}

/// A group's grip dragged 40 points right, a point a frame: each frame aligns the group by the
/// ticks crossed, says so and says the alignment beside the pointer, and gives the viewer nothing;
/// the frame of the let-go gives it the group's moves. The press gave the grip the focus.
#[test]
fn a_groups_grip_dragged_aligns_every_channel_of_it_and_gives_the_moves_once_let_go() {
    let (mut h, _gate) = grouped();
    assert_eq!(asked(&h), []);
    let from = head_grip(&h, SECOND);
    h.event(egui::Event::PointerMoved(from));
    h.step();
    h.event(egui::Event::ModifiersChanged(Modifiers::ALT));
    h.step();
    button(&mut h, from, true);
    changes(&mut h);
    for k in 1..=40 {
        h.event(egui::Event::PointerMoved(from + vec2(k as f32, 0.0)));
        h.step();
        assert_eq!(align(&mut h, SECOND), k * PER, "frame {k}");
        assert_eq!(
            changes(&mut h),
            [ShapeChange::Aligned { group: SECOND }],
            "frame {k}"
        );
        let said = says(&h).unwrap_or_else(|| panic!("frame {k}: nothing said"));
        assert!(!said.contains(" on "), "frame {k}: {said}");
        assert_eq!(asked(&h), [], "frame {k} gave the moves");
    }
    assert_eq!(
        says(&h).as_deref(),
        Some("Aligned by 80.000\u{a0}ms"),
        "40 points of 2 ms, to the digit of a tick"
    );
    button(&mut h, from + vec2(40.0, 0.0), false);
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.step();
    let d = 40 * PER;
    assert_eq!(asked(&h), [(DIO1, d), (DIO2, d), (DIO3, d)]);
    assert_eq!(says(&h), None, "the words go with the let-go");
    assert_eq!(
        shape(&mut h).offset(DIO3),
        0,
        "each channel's own move stays"
    );
    landed_moved(&mut h);
    assert!(h.get_by_label_contains("Move second,").is_focused());
}

/// DIO3 rises at each second, under_range at each half and falls 20 ms on; a point is 2 ms. The
/// second group starts aligned 600 ms earlier.
#[test]
fn a_groups_grip_lands_an_edge_on_another_groups_within_six_points_or_24_once_let_go() {
    // Dragged to 497 ms earlier, DIO3's rise lies 3 ms, 1.5 points, past under_range's: it lands
    // on it, and says which two met, unless Alt is held. Dragged to 560 ms earlier, DIO3's fall
    // lies 30 ms, 15 points, short of under_range's rise: past six points while it moves, within
    // 24 once let go.
    for (to, alt, during, after) in [
        (-497, Modifiers::NONE, -500, -500),
        (-497, Modifiers::ALT, -497, -497),
        (-560, Modifiers::NONE, -560, -530),
        (-560, Modifiers::ALT, -560, -560),
    ] {
        let case = format!("to {to} ms, alt {}", alt.alt);
        let (mut h, _gate) = grouped();
        shape(&mut h).set_align(SECOND, -600 * MS);
        landed_moved(&mut h);
        let dx = ((to + 600) * MS) as f32 / PER as f32;
        let (moved, said) = drag_head(&mut h, SECOND, dx, 5, alt);
        assert_eq!(
            moved.last(),
            Some(&ShapeChange::Aligned { group: SECOND }),
            "{case}"
        );
        let last = said.last().cloned().flatten().unwrap_or_default();
        assert_eq!(
            last.ends_with(", DIO3 \u{2191} on under_range \u{2191}"),
            during != to,
            "{case}: {last}"
        );
        assert_eq!(align(&mut h, SECOND), after * MS, "{case}");
        assert_eq!(asked(&h).last(), Some(&(DIO3, after * MS)), "{case}");
    }
}

/// Held at the plot's right edge, a group's grip scrolls the window later a frame at a time, and
/// the alignment follows the tick under the pointer; let go, the window stops.
#[test]
fn a_groups_grip_held_at_the_plots_edge_scrolls_the_window_that_way() {
    let (mut h, _gate) = grouped();
    let from = head_grip(&h, SECOND);
    let plot = drawn(&h).layout.plot;
    let start = drawn(&h).window.start;
    let to = pos2(plot.right() - 2.0, from.y);
    h.event(egui::Event::PointerMoved(from));
    h.step();
    h.event(egui::Event::ModifiersChanged(Modifiers::ALT));
    h.step();
    button(&mut h, from, true);
    h.event(egui::Event::PointerMoved(to));
    h.step();
    let crossed = align(&mut h, SECOND);
    h.run_steps(20);
    let scrolled = drawn(&h).window.start - start;
    assert!(scrolled > 0, "the window scrolled later");
    let followed = align(&mut h, SECOND) - crossed;
    assert!(
        (followed - scrolled).abs() <= scrolled / 10,
        "the alignment followed the window: {followed} against {scrolled}"
    );
    button(&mut h, to, false);
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(2);
    let stopped = drawn(&h).window.clone();
    h.run_steps(10);
    assert_eq!(drawn(&h).window, stopped, "let go, the window stops");
}

/// The grip lies past the plot's left edge, so held where it started or left of there nothing
/// scrolls: the group moves by the points dragged, however long it's held. Once the pointer has been
/// in the plot, back at that edge it scrolls the window earlier.
#[test]
fn a_groups_grip_dragged_left_moves_by_the_points_dragged() {
    let (mut h, _gate) = grouped();
    let length = drawn(&h).window.end - drawn(&h).window.start;
    let at = drawn(&h).window.start + length;
    h.state_mut().state.window = Window::At(at..at + length);
    h.run_steps(4);
    let window = drawn(&h).window;
    let from = head_grip(&h, SECOND);
    h.event(egui::Event::PointerMoved(from));
    h.step();
    h.event(egui::Event::ModifiersChanged(Modifiers::ALT));
    h.step();
    button(&mut h, from, true);
    h.run_steps(10);
    assert_eq!(drawn(&h).window, window, "held where it started");
    h.event(egui::Event::PointerMoved(from - vec2(5.0, 0.0)));
    h.run_steps(20);
    assert_eq!(drawn(&h).window, window, "held left of there");
    assert_eq!(align(&mut h, SECOND), -5 * PER);
    let plot = drawn(&h).layout.plot;
    h.event(egui::Event::PointerMoved(pos2(plot.left() + 40.0, from.y)));
    h.step();
    h.event(egui::Event::PointerMoved(pos2(plot.left() + 2.0, from.y)));
    h.run_steps(20);
    assert!(drawn(&h).window.start < window.start, "back at the edge");
}

#[test]
fn a_groups_grips_keys_move_it_a_points_worth_ten_with_shift_and_give_the_moves_at_once() {
    let (mut h, _gate) = grouped();
    let step = key_step(PER as f64, false, Ratio::ONE);
    let node = h.get_by_label_contains("Move second,");
    assert_eq!(node.accesskit_node().role_description(), Some("move grip"));
    assert_eq!(
        node.accesskit_node().label().as_deref(),
        Some(
            "Move second, now where it was recorded. Left and right move all its channels in \
             time, with Shift further."
        )
    );
    node.focus();
    h.step();
    changes(&mut h);
    h.key_press_modifiers(Modifiers::NONE, egui::Key::ArrowRight);
    h.run_steps(2);
    assert_eq!(align(&mut h, SECOND), step);
    assert_eq!(changes(&mut h), [ShapeChange::Aligned { group: SECOND }]);
    assert_eq!(asked(&h), [(DIO1, step), (DIO2, step), (DIO3, step)]);
    h.key_press_modifiers(Modifiers::SHIFT, egui::Key::ArrowLeft);
    h.run_steps(2);
    assert_eq!(align(&mut h, SECOND), step - 10 * step);
    let label = h
        .get_by_label_contains("Move second,")
        .accesskit_node()
        .label()
        .unwrap_or_default();
    assert!(label.contains("earlier than recorded"), "{label}");
    assert!(h.get_by_label_contains("Move second,").is_focused());
}

/// Tab takes a group's grip after the rows above it and before its own rows' grips, and the grip
/// draws as a channel's does: six dots, a wash under the pointer and an ink ring with the keys'
/// focus.
#[test]
fn a_groups_grip_comes_before_its_rows_and_draws_as_a_rows_grip() {
    let (mut h, _gate) = grouped();
    h.get_by_label_contains("Move I,").focus();
    h.step();
    let mut order = Vec::new();
    for _ in 0..12 {
        h.key_press_modifiers(Modifiers::NONE, egui::Key::Tab);
        h.run_steps(2);
        let focused = (h.query_all_by_label_contains("Move ")).find(|n| n.is_focused());
        if let Some(n) = focused {
            let label = n.accesskit_node().label().unwrap_or_default();
            order.push(label.split(',').next().unwrap_or_default().to_owned());
        }
    }
    let at = |name: &str| order.iter().position(|n| n == name);
    let (first, under) = (
        at("Move first").expect("first's grip"),
        at("Move under_range"),
    );
    assert!(under.is_some_and(|u| u > first), "{order:?}");
    let (second, dio1) = (at("Move second"), at("Move DIO1"));
    assert!(
        matches!((second, dio1), (Some(s), Some(d)) if s > at("Move DIO0").unwrap_or(0) && d > s),
        "{order:?}"
    );

    let p = palette();
    let grip = head_grip(&h, SECOND);
    let dots = (shapes(&h).iter())
        .filter(|s| matches!(&s.shape, egui::Shape::Circle(c) if c.fill == p.grip && (c.center.x - grip.x).abs() < 3.0 && (c.center.y - grip.y).abs() <= 6.01))
        .count();
    assert_eq!(dots, 6);
    let band = (drawn(&h).layout.heads.iter().find(|x| x.group == SECOND))
        .map(|x| x.rect)
        .unwrap();
    assert_eq!(band.height(), HEAD);
    h.event(egui::Event::PointerMoved(grip));
    h.run_steps(2);
    let washed = shapes(&h).iter().any(|s| {
        matches!(&s.shape, egui::Shape::Rect(r) if r.fill == p.wash && r.rect.contains(grip) && r.rect.height() == HEAD)
    });
    assert!(washed, "washed under the pointer");
}

/// A press on a group's grip and its first move in one frame, past the grip into the plot, drag
/// the grip, not the plot: the graph hands the drag over.
#[test]
fn a_press_and_its_first_move_in_one_frame_drag_a_groups_grip_not_the_plot() {
    let (mut h, _gate) = grouped();
    let window = drawn(&h).window;
    let at = head_grip(&h, SECOND);
    h.event(egui::Event::PointerMoved(at));
    h.step();
    h.input_mut().events.extend([
        egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::ALT,
        },
        egui::Event::PointerMoved(at + vec2(150.0, 0.0)),
    ]);
    h.step();
    h.event(egui::Event::PointerMoved(at + vec2(160.0, 0.0)));
    h.step();
    button(&mut h, at + vec2(160.0, 0.0), false);
    h.run_steps(2);
    assert_eq!(drawn(&h).window, window, "the plot didn't pan");
    assert_ne!(align(&mut h, SECOND), 0, "the grip took the drag");
}
