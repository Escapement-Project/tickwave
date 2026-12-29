//! A graph whose rows are the table of what is taken of a recording that isn't saved
//! (`Graph::taking`): the rooms it leaves a host's fields, the rows of what isn't taken, the ends of
//! one channel in its own row, and the band that drags a group.

use egui::{Modifiers, Vec2, vec2};
use egui_kittest::kittest::Queryable;

use super::shape::{PER, align, landed_moved, pulsed, shape, shaped};
use super::*;
use crate::{RowSays, ShapeChange};

const DIO0: usize = 3;
const DIO1: usize = 4;
const DIO2: usize = 5;

/// `pulsed`'s current and its lanes in two groups, and between them one with no row, all taken but
/// DIO2; under_range is high from 0.5 s to 0.52 s of each second.
fn taking() -> (Harness<'static, Host>, Arc<Gate>) {
    let mut cap = pulsed();
    cap.under = |i| (500..520).contains(&(i % 1000));
    let (mut h, gate) = shaped(cap.write(), true);
    let host = h.state_mut();
    host.flags = vec![];
    (host.column, host.lanes) = (true, vec![UNDER, DIO0, DIO1, DIO2, DIO3]);
    host.taking = Some(Taken {
        channels: vec![I, UNDER, DIO0, DIO1, DIO3],
        ..Taken::default()
    });
    host.shape.as_mut().unwrap().set_groups(vec![
        ("first".into(), vec![I, UNDER, DIO0]),
        ("folded".into(), vec![]),
        ("second".into(), vec![DIO1, DIO2, DIO3]),
    ]);
    align(&mut h, PER);
    (h, gate)
}

fn rooms(h: &Harness<'_, Host>) -> crate::Rooms {
    drawn(h).rooms.expect("rooms")
}

/// The words painted in `room`.
fn words_in(h: &Harness<'_, Host>, room: Rect) -> Vec<String> {
    let within = |r: &Rect| room.contains(r.center());
    let said = texts(h).into_iter().filter(|(_, r)| within(r));
    said.map(|(t, _)| t.replace('\u{a0}', " ")).collect()
}

/// A press at `from`, a move by `by` and the let-go, with `modifiers` held.
fn drag(h: &mut Harness<'_, Host>, from: Pos2, by: Vec2, modifiers: Modifiers) {
    h.event(egui::Event::PointerMoved(from));
    h.step();
    h.event(egui::Event::ModifiersChanged(modifiers));
    h.step();
    button(h, from, true);
    h.state_mut().shape_changes.clear();
    if by != Vec2::ZERO {
        h.event(egui::Event::PointerMoved(from + by));
        h.step();
    }
    button(h, from + by, false);
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(2);
}

#[test]
fn each_row_and_group_leaves_its_name_to_the_host_and_says_where() {
    let (h, _gate) = taking();
    let (rooms, layout) = (rooms(&h), drawn(&h).layout);
    let channels: Vec<usize> = rooms.rows.iter().map(|r| r.0).collect();
    assert_eq!(channels, [I, UNDER, DIO0, DIO1, DIO2, DIO3]);
    let rects = (layout.traces.iter()).chain(&layout.lanes);
    for ((c, room), row) in rooms.rows.iter().zip(rects) {
        let down = room.y_range();
        assert!(row.top() <= down.min && down.max <= row.bottom(), "{c}");
        assert!(room.left() > layout.gutter.left() && room.right() < layout.plot.left());
        assert_eq!(words_in(&h, *room), Vec::<String>::new(), "{c}");
    }
    let heads: Vec<usize> = rooms.heads.iter().map(|x| x.group).collect();
    assert_eq!(heads, [0, 1, 2], "a group with no row keeps its band");
    assert_eq!(rooms.heads[1].rect.bottom(), rooms.heads[2].rect.top());
    for name in ["first", "folded", "second"] {
        assert!(!texts(&h).iter().any(|(t, _)| t == name), "{name}");
    }
}

#[test]
fn a_row_says_what_the_host_has_for_it_until_the_pointer_reads_it() {
    let (mut h, _gate) = taking();
    let says = |channel, words: &str| RowSays {
        channel,
        words: words.into(),
        more: String::new(),
        made: false,
    };
    h.state_mut().taking.as_mut().unwrap().says = vec![says(I, "over it"), says(DIO3, "40 edges")];
    h.run_steps(2);
    let room = |h: &Harness<'_, Host>, c: usize| {
        let rows = rooms(h).rows;
        rows.iter().find(|r| r.0 == c).unwrap().1
    };
    assert_eq!(words_in(&h, room(&h, DIO3)), ["40 edges"]);
    let over = room(&h, I);
    let analog = over.translate(vec2(0.0, -over.height()));
    assert!(words_in(&h, analog).contains(&"over it".into()));
    h.hover_at(drawn(&h).layout.lanes[4].center());
    h.run_steps(2);
    assert_eq!(words_in(&h, room(&h, DIO3)), ["low"]);
}

#[test]
fn the_room_over_the_names_ends_where_their_time_starts() {
    let (mut h, _gate) = taking();
    let rest = rooms(&h).over;
    h.hover_at(drawn(&h).layout.plot.center());
    h.run_steps(2);
    let over = rooms(&h).over;
    let mut said = texts(&h).into_iter();
    let time = said
        .find(|(_, r)| rest.contains(r.center()))
        .expect("a time")
        .1;
    assert!(over.right() < time.left() && time.right() < rest.right() + 1.0);
    assert_eq!(over.left_top(), rest.left_top());
}

#[test]
fn a_row_that_isnt_taken_is_pale() {
    let (h, _gate) = taking();
    let veil = palette().surface.gamma_multiply(0.6);
    let layout = drawn(&h).layout;
    let pale = |r: &Rect| rects_of(&h, *r, veil) == [*r];
    assert!(!pale(&layout.traces[0]));
    let lanes: Vec<bool> = layout.lanes.iter().map(pale).collect();
    assert_eq!(lanes, [false, false, false, true, false]);
}

#[test]
fn only_the_channel_the_host_names_has_its_ends_in_its_row() {
    let (mut h, _gate) = taking();
    let start = |h: &Harness<'_, Host>, name: &str| {
        let label = format!("Start of what is kept of {name}");
        h.query_by_label(&label).is_some()
    };
    assert!(!start(&h, "DIO0") && !start(&h, "DIO3"));
    h.state_mut().taking.as_mut().unwrap().cut = Some(DIO3);
    h.run_steps(2);
    assert!(!start(&h, "DIO0") && start(&h, "DIO3"));
}

/// Dragged from its middle, a group's band aligns it. A press that lets go where it was leaves the
/// group alone, though one of its edges is within a let-go's reach of another group's.
#[test]
fn a_groups_band_drags_it_and_a_press_alone_leaves_it() {
    let (mut h, _gate) = taking();
    let band = rooms(&h).heads[2].rect;
    let at = band.center();
    drag(&mut h, at, vec2(50.0, 0.0), Modifiers::ALT);
    assert_eq!(shape(&mut h).align(2), 50 * PER);
    assert_eq!(h.state().shape_changes, [ShapeChange::Aligned { group: 2 }]);
    // DIO3's fall 15 points short of under_range's rise.
    shape(&mut h).set_align(2, -560 * MS);
    landed_moved(&mut h);
    drag(&mut h, at, Vec2::ZERO, Modifiers::NONE);
    assert_eq!(shape(&mut h).align(2), -560 * MS);
    drag(&mut h, at, vec2(1.0, 0.0), Modifiers::NONE);
    assert_eq!(
        shape(&mut h).align(2),
        -530 * MS,
        "one that moved lands on it"
    );
}
