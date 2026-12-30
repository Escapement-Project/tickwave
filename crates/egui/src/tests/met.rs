//! Which two edges a drag put on each other: said beside the pointer, and of a group let go of, kept in
//! the host's `ShapeState` for as long as the two lie there.

use egui::{Modifiers, Pos2, pos2, vec2};

use super::shape::{PER, landed_moved, shape, x_of};
use super::taking::{drag, rooms, taking};
use super::*;
use crate::view::format::model::Ratio;
use crate::{Clock, EdgeOf, Met};

const DIO1: usize = 4;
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

/// On the second group's band, at `ms`.
fn on_band(h: &Harness<'_, Host>, ms: i64) -> Pos2 {
    pos2(
        x_of(h, ms * MS),
        rooms(h).heads[SECOND_GROUP].rect.center().y,
    )
}

fn met(h: &mut Harness<'_, Host>) -> Option<Met> {
    shape(h).met(SECOND_GROUP).copied()
}

/// DIO3's edge at its own `moved` ms, on under_range's at `onto` ms, each with whether it goes up.
fn two(moved: (i64, bool), onto: (i64, bool)) -> Option<Met> {
    let edge = |channel, (ms, rises)| EdgeOf {
        channel,
        tick: ms * MS,
        rises,
    };
    Some(Met {
        moved: edge(DIO3, moved),
        onto: edge(UNDER, onto),
    })
}

/// Dragged to 497 ms earlier, DIO3's rise is 3 ms from under_range's. To 560 ms earlier, its fall is
/// 30 ms from the same rise, which only the let-go reaches.
#[test]
fn a_group_let_go_of_keeps_the_two_edges_that_met() {
    for (by, kept) in [
        (103, two((1_000, true), (500, true))),
        (40, two((1_030, false), (500, true))),
    ] {
        let (mut h, _gate) = aligned(-600);
        assert_eq!(met(&mut h), None);
        let from = on_band(&h, 700);
        let dx = (by * MS) as f32 / PER as f32;
        drag(&mut h, from, vec2(dx, 0.0), Modifiers::NONE);
        // Which second it was doesn't matter, as each has the same.
        let first = |m: Met| {
            let whole = |e: EdgeOf| (e.tick.rem_euclid(SECOND), e.rises, e.channel);
            [whole(m.moved), whole(m.onto)]
        };
        assert_eq!(met(&mut h).map(first), kept.map(first), "{by}");
    }
}

#[test]
fn a_drag_with_alt_and_a_move_of_the_hosts_keep_none() {
    let (mut h, _gate) = aligned(-500);
    assert_eq!(met(&mut h), None, "though the edges lie on each other");
    let from = on_band(&h, 700);
    drag(&mut h, from, vec2(30.0, 0.0), Modifiers::ALT);
    let from = on_band(&h, 760);
    drag(&mut h, from, vec2(-30.0, 0.0), Modifiers::ALT);
    assert_eq!(shape(&mut h).align(SECOND_GROUP), -500 * MS);
    assert_eq!(met(&mut h), None);
}

/// Neither another channel's move nor a hold takes them apart. A move of either's channel or group
/// does, and they don't meet again once it's put back.
#[test]
fn they_are_kept_until_one_of_the_two_is_moved() {
    type Moves = fn(&mut crate::ShapeState, i64);
    let theirs: [(&str, Moves); 4] = [
        ("DIO3", |s, by| s.set_offset(DIO3, by)),
        ("under_range", |s, by| s.set_offset(UNDER, by)),
        ("the group", |s, by| {
            s.set_align(SECOND_GROUP, by - 500 * MS);
        }),
        ("the other group", |s, by| s.set_align(0, by)),
    ];
    for (of, moves) in theirs {
        let (mut h, _gate) = aligned(-600);
        let from = on_band(&h, 700);
        drag(&mut h, from, vec2(51.0, 0.0), Modifiers::NONE);
        shape(&mut h).set_offset(DIO1, MS);
        shape(&mut h).hold(SECOND_GROUP, 500 * MS);
        h.run_steps(2);
        assert!(met(&mut h).is_some(), "{of}");
        shape(&mut h).hold(SECOND_GROUP, 500 * MS);
        assert!(met(&mut h).is_some(), "{of}, let go again");
        moves(shape(&mut h), MS);
        assert_eq!(met(&mut h), None, "{of}");
        h.run_steps(2);
        moves(shape(&mut h), 0);
        h.run_steps(2);
        assert_eq!(met(&mut h), None, "{of}, put back");
    }
}

/// Held at 0.5 s, and stretched until DIO3's fall 1.03 s on lies on under_range's, 1.02 s on: the two
/// are by their own clocks' ticks, so they stand once a recording has the stretch.
#[test]
fn a_group_stretched_keeps_them_by_its_own_clock() {
    let (mut h, _gate) = aligned(-500);
    let pins = vec![1_000 * MS, 2_000 * MS];
    let stretch = Ratio::new(49, 50).unwrap();
    let held = Clock { stretch, pins };
    shape(&mut h).set_clock(SECOND_GROUP, Some(held));
    shape(&mut h).set_align(SECOND_GROUP, -480 * MS);
    h.run_steps(2);
    // DIO3's rise at 1 s of its own lies at 0.5 s, and its fall at 2.03 s at 1.5094 s.
    let from = on_band(&h, 1_509);
    drag(&mut h, from, vec2(5.5, 0.0), Modifiers::NONE);
    let kept = two((2_030, false), (1_520, false));
    assert_eq!(met(&mut h), kept);
    let stretch = shape(&mut h).lie(SECOND_GROUP).stretch;
    shape(&mut h).set_read(SECOND_GROUP, stretch);
    assert_eq!(met(&mut h), kept);
    shape(&mut h).hold(SECOND_GROUP, 0);
    assert_eq!(
        met(&mut h),
        None,
        "alike again, held where the first two are"
    );
}

/// A channel's own drag says them, by the names the graph shows, and keeps nothing.
#[test]
fn a_channels_own_grip_says_them_beside_the_pointer_alone() {
    let (mut h, _gate) = taking();
    h.state_mut().names = vec![(UNDER, "nRESET")];
    h.run_steps(2);
    let layout = drawn(&h).layout;
    let row = *layout.lanes.last().unwrap();
    let from = pos2(layout.gutter.left() + 7.0, row.center().y);
    h.event(egui::Event::PointerMoved(from));
    h.step();
    button(&mut h, from, true);
    // 497 ms earlier, DIO3's rise is 1.5 points from under_range's.
    let by = -((497 * MS) as f32 / PER as f32);
    for part in [0.5, 1.0] {
        h.event(egui::Event::PointerMoved(from + vec2(by * part, 0.0)));
        h.step();
    }
    let said = texts(&h).into_iter().map(|(t, _)| t);
    let said = { said }.find(|t| t.starts_with("Moved by"));
    let words = "Moved by \u{2212}500.000\u{a0}ms, DIO3 \u{2191} on nRESET \u{2191}";
    assert_eq!(said.as_deref(), Some(words));
    button(&mut h, from + vec2(by, 0.0), false);
    h.run_steps(2);
    assert_eq!(shape(&mut h).offset(DIO3), -500 * MS);
    assert_eq!(met(&mut h), None);
}

/// A band is as tall as the host asks, and no less than a line of fields.
#[test]
fn a_host_has_a_band_taller_for_more_in_it() {
    let (mut h, _gate) = taking();
    for (asked, tall) in [(0.0, 32.0), (48.0, 48.0)] {
        h.state_mut().taking.as_mut().unwrap().band = asked;
        h.run_steps(2);
        let rooms = rooms(&h);
        assert!(
            rooms.heads.iter().all(|r| r.rect.height() == tall),
            "{asked}"
        );
    }
}
