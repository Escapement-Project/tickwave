//! Grouped channels on a graph that shapes its rows (`ShapeState::set_groups`), as each input of a
//! merge: a head band with the group's name above each run of a group's rows in the host's order,
//! counted in the least height; a channel's grip reordering its row only among its group's rows;
//! and a group's alignment moving every channel of it, on top of each one's own move.

use egui::{Modifiers, Pos2, Rect};
use egui_kittest::kittest::{NodeT as _, Queryable as _};

use super::shape::{
    EVERYWHERE, PER, asked, corners, inside, landed_moved, moved_by, pulsed, shape, shaped, x_of,
};
use super::*;
use crate::layout::{HEAD, Head};
use crate::{ShapeChange, ShapeState};

const DIO0: usize = 3;
const DIO1: usize = 4;
const DIO2: usize = 5;

/// DIO0 and DIO1 as one recording, DIO2 and DIO3 as another; I in neither.
fn two() -> Vec<(String, Vec<usize>)> {
    vec![
        ("first".into(), vec![DIO0, DIO1]),
        ("second".into(), vec![DIO2, DIO3]),
    ]
}

/// The head bands drawn last, each its group and the place of the row it heads.
fn heads(h: &Harness<'_, Host>) -> Vec<(usize, usize)> {
    (drawn(h).layout.heads.iter())
        .map(|Head { group, place, .. }| (*group, *place))
        .collect()
}

/// What the frames since the last call changed of the shape, in order.
fn changes(h: &mut Harness<'_, Host>) -> Vec<ShapeChange> {
    std::mem::take(&mut h.state_mut().shape_changes)
}

/// `key` pressed, and the frame after it drawn: what those frames changed.
fn press(h: &mut Harness<'_, Host>, key: egui::Key) -> Vec<ShapeChange> {
    changes(h);
    h.key_press_modifiers(Modifiers::NONE, key);
    h.run_steps(2);
    changes(h)
}

#[test]
fn each_group_heads_its_rows_with_its_name_in_the_hosts_order() {
    let (mut h, _gate) = shaped(pulsed().write(), true);
    let plain = drawn(&h).layout;
    let least = h.state().least;
    assert!(plain.heads.is_empty(), "no groups, no heads");

    shape(&mut h).set_groups(two());
    h.run_steps(2);
    let l = drawn(&h).layout;
    // The rows: I, then DIO0 to DIO3. I is in no group.
    assert_eq!(heads(&h), [(0, 1), (1, 3)]);
    for head in &l.heads {
        let row = l.lanes[head.place - 1];
        assert_eq!(head.rect.height(), HEAD);
        assert_eq!(
            head.rect.bottom(),
            row.top(),
            "right above the row it heads"
        );
        assert_eq!(head.rect.left(), l.gutter.left());
        assert_eq!(head.rect.right(), l.plot.right());
    }
    assert_eq!(l.lanes[0].top(), l.traces[0].bottom() + HEAD);
    assert_eq!(l.lanes[2].top(), l.lanes[1].bottom() + HEAD);
    // The graph keeps its height: the bands take their room from the trace, which fills it.
    assert_eq!(l.rect, plain.rect);
    assert_eq!(l.traces[0].height(), plain.traces[0].height() - 2.0 * HEAD);
    assert_eq!(
        h.state().least,
        least + 2.0 * HEAD,
        "the least height counts the bands"
    );
    let written = texts(&h);
    for (name, head) in ["first", "second"].iter().zip(&l.heads) {
        let (_, r) =
            (written.iter().find(|(t, _)| t == name)).unwrap_or_else(|| panic!("{name} drawn"));
        assert!(
            head.rect.contains_rect(*r),
            "{name} at {r:?} in {:?}",
            head.rect
        );
        assert!(
            r.left() >= l.gutter.left() + 14.0,
            "{name} clear of the grips"
        );
    }

    // In the host's order, a band above each row whose group differs from the row's above.
    h.state_mut().order = vec![I, DIO0, DIO2, DIO1, DIO3];
    h.run_steps(2);
    assert_eq!(heads(&h), [(0, 1), (1, 2), (0, 3), (1, 4)]);
    // A group none of whose channels has a row heads nothing.
    h.state_mut().order = Vec::new();
    h.state_mut().lanes = vec![DIO0, DIO1];
    h.run_steps(2);
    assert_eq!(heads(&h), [(0, 1)]);
}

#[test]
fn a_grip_reorders_its_row_only_among_its_groups_rows() {
    let (mut h, _gate) = shaped(pulsed().write(), true);
    h.get_by_label_contains("Move DIO1,").focus();
    h.step();
    // Ungrouped, DIO1 goes down past DIO2.
    assert_eq!(
        press(&mut h, egui::Key::ArrowDown),
        [ShapeChange::Reordered {
            channel: DIO1,
            before: Some(DIO3)
        }]
    );

    shape(&mut h).set_groups(two());
    h.run_steps(2);
    assert_eq!(
        press(&mut h, egui::Key::ArrowDown),
        [],
        "DIO2 is another group's"
    );
    assert_eq!(
        press(&mut h, egui::Key::ArrowUp),
        [ShapeChange::Reordered {
            channel: DIO1,
            before: Some(DIO0)
        }]
    );
    h.get_by_label_contains("Move DIO0,").focus();
    h.step();
    assert_eq!(
        press(&mut h, egui::Key::ArrowUp),
        [],
        "I is in no group: DIO0 stays below it"
    );

    // Dragged down over DIO3's row, DIO0 goes as far as its group reaches: after DIO1.
    let l = drawn(&h).layout;
    let from = Pos2::new(l.gutter.left() + 7.0, l.lanes[0].center().y);
    let over = l.lanes[3].center().y;
    h.event(egui::Event::PointerMoved(from));
    h.step();
    button(&mut h, from, true);
    changes(&mut h);
    for k in 1..=4 {
        let y = from.y + (over - from.y) * k as f32 / 4.0;
        h.event(egui::Event::PointerMoved(Pos2::new(from.x, y)));
        h.step();
    }
    let seen = changes(&mut h);
    button(&mut h, Pos2::new(from.x, over), false);
    assert!(!seen.is_empty(), "the drag reordered");
    for c in seen {
        assert_eq!(
            c,
            ShapeChange::Reordered {
                channel: DIO0,
                before: Some(DIO2)
            }
        );
    }
}

#[test]
fn a_groups_alignment_moves_every_channel_of_it_on_top_of_each_ones_own_move() {
    let (mut h, _gate) = shaped(pulsed().write(), true);
    shape(&mut h).set_groups(two());
    h.run_steps(2);
    let l = drawn(&h).layout;
    let rows = [l.traces[0], l.lanes[0], l.lanes[3]];
    let before: Vec<Vec<Pos2>> = rows.iter().map(|&r| corners(&h, r)).collect();
    let (own, align) = (20 * PER, 50 * PER);
    shape(&mut h).set_offset(DIO3, own);
    shape(&mut h).set_align(1, align);
    h.run_steps(2);
    assert_eq!(asked(&h), [(DIO2, align), (DIO3, own + align)]);
    landed_moved(&mut h);
    let dx = |d: i64| x_of(&h, d) - x_of(&h, 0);
    // I in no group and DIO0 in the other stay; DIO3 moves by both.
    for (k, d) in [(0, 0), (1, 0), (2, own + align)] {
        let now = corners(&h, rows[k]);
        let within = if d == 0 {
            EVERYWHERE
        } else {
            inside(&h, dx(d))
        };
        moved_by(&before[k], &now, dx(d), within).unwrap_or_else(|e| panic!("row {k}: {e}"));
    }
    // A channel's grip says its own move; the alignment is its group's.
    let label = |h: &Harness<'_, Host>, name: &str| {
        (h.get_by_label_contains(&format!("Move {name},"))
            .accesskit_node())
        .label()
        .unwrap_or_default()
    };
    assert!(
        label(&h, "DIO2").contains("where it was recorded"),
        "{}",
        label(&h, "DIO2")
    );
    assert!(
        label(&h, "DIO3").contains("later than recorded"),
        "{}",
        label(&h, "DIO3")
    );

    // Cleared, every channel and group is where the recording has it, and the groups stay.
    shape(&mut h).clear();
    h.run_steps(2);
    assert_eq!(asked(&h), []);
    assert_eq!(heads(&h), [(0, 1), (1, 3)]);
}

#[test]
fn groups_and_alignments_keep_to_the_groups_the_host_gives() {
    let mut s = ShapeState::default();
    s.set_groups(two());
    s.set_align(0, 7);
    s.set_align(1, -3);
    s.set_align(2, 99);
    assert_eq!(s.align(2), 0, "no group 2");
    assert_eq!(s.moves(), [(DIO0, 7), (DIO1, 7), (DIO2, -3), (DIO3, -3)]);
    s.set_offset(DIO0, -7);
    assert_eq!(
        s.moves(),
        [(DIO1, 7), (DIO2, -3), (DIO3, -3)],
        "a whole move of 0 is none"
    );
    assert_eq!(s.offset(DIO0), -7, "offset stays the channel's own");
    s.set_groups(vec![("first".into(), vec![DIO0, DIO1])]);
    assert_eq!((s.align(0), s.align(1)), (7, 0), "one past the last goes");
    s.set_align(0, 0);
    assert_eq!(s.moves(), [(DIO0, -7)]);
    // A channel two groups list moves with the first.
    s.set_groups(vec![("a".into(), vec![DIO0]), ("b".into(), vec![DIO0])]);
    s.set_align(1, 5);
    assert_eq!(s.moves(), [(DIO0, -7)]);
    // A group that lists a channel twice moves it once, as its row draws it.
    s.set_offset(DIO0, 0);
    s.set_groups(vec![("twice".into(), vec![DIO0, DIO0])]);
    s.set_align(0, 5);
    assert_eq!(s.moves(), [(DIO0, 5)]);
    assert_eq!(s.moved(DIO0), 5);
}

/// A row of an aligned group draws, says and snaps at its whole move: its group's alignment with
/// its own. under_range is high from 0.5 s to 0.52 s of each second, DIO3 from each second to 30
/// ms on, and a point is 2 ms; DIO3's group is aligned 600 ms earlier.
#[test]
fn an_aligned_rows_bars_and_grip_count_its_groups_alignment() {
    let mut cap = pulsed();
    cap.under = |i| (500..520).contains(&(i % 1000));
    let (mut h, _gate) = shaped(cap.write(), true);
    let host = h.state_mut();
    (host.flags, host.lanes) = (vec![], vec![UNDER, DIO0, DIO1, DIO2, DIO3]);
    let s = host.shape.as_mut().unwrap();
    s.set_groups(vec![
        ("first".into(), vec![UNDER, DIO0]),
        ("second".into(), vec![DIO1, DIO2, DIO3]),
    ]);
    s.set_align(1, -600 * MS);
    super::shape::align(&mut h, PER);
    landed_moved(&mut h);
    // DIO3's grip dragged 51.5 points, 103 ms: its rise at 1 s, drawn at 0.4 s, comes to 0.503 s,
    // 1.5 points past under_range's rise. It lands there, its own move 100 ms.
    let l = drawn(&h).layout;
    let from = Pos2::new(l.gutter.left() + 7.0, l.lanes[4].center().y);
    h.event(egui::Event::PointerMoved(from));
    h.step();
    button(&mut h, from, true);
    for k in 1..=5 {
        let x = from.x + 51.5 * k as f32 / 5.0;
        h.event(egui::Event::PointerMoved(Pos2::new(x, from.y)));
        h.step();
    }
    button(&mut h, Pos2::new(from.x + 51.5, from.y), false);
    h.run_steps(2);
    assert_eq!(shape(&mut h).offset(DIO3), 100 * MS);
    landed_moved(&mut h);
    // Kept from 1 s of its own, DIO3's start bar lies at 0.5 s: both moves.
    shape(&mut h).set_keep(DIO3, Some(SECOND..2 * SECOND));
    h.run_steps(2);
    let value = (h
        .get_by_label("Start of what is kept of DIO3")
        .accesskit_node())
    .value();
    assert_eq!(value.as_deref(), Some("500.000\u{a0}ms"));
}

/// A kept span fades where its row draws it: moved by its group's alignment with its own move.
#[test]
fn an_aligned_rows_kept_span_fades_at_its_whole_move() {
    let (mut h, _gate) = shaped(pulsed().write(), true);
    {
        let s = shape(&mut h);
        s.set_groups(two());
        s.set_offset(DIO3, 100 * PER);
        s.set_align(1, 50 * PER);
        s.set_keep(DIO3, Some(200 * PER..500 * PER));
    }
    landed_moved(&mut h);
    let l = drawn(&h).layout;
    let veil = palette().surface.gamma_multiply(0.7);
    let lane = l.lanes[3];
    let span = |a: f32, b: f32| Rect::from_x_y_ranges(a..=b, lane.y_range());
    let kept = (x_of(&h, 350 * PER), x_of(&h, 650 * PER));
    let wanted = [span(lane.left(), kept.0), span(kept.1, lane.right())];
    let faded = rects_of(&h, lane, veil);
    assert!(
        super::shape::rects_moved(&wanted, &faded, 0.0),
        "{faded:?} against {wanted:?}"
    );
}
