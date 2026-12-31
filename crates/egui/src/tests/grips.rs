//! The grips and bars of a graph that shapes its rows (`Graph::shaping`): a grip's drag moving its
//! channel, landing an edge on another row's within six points unless Alt is held, and moving its
//! row up or down; a bar's drag trimming the channel to whole ticks or onto its own edge; their
//! keys; the moves given to the viewer once a drag lets go of them; what each frame says it
//! changed; which rows have none; their focus, their AccessKit nodes and their look.

use std::path::PathBuf;

use egui::{Modifiers, Pos2, Rect, Shape, pos2, vec2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use escapement_tickwave_view::shape::key_step;

use super::shape::{PER, asked, corners, inside, landed_moved, moved_by, pulsed, shape, shaped};
use super::*;
use crate::{ShapeChange, ShapeState, TraceState, Window};

/// A grip's width, at the names column's left, as the web view's `GRIP_PX`.
const GRIP: f32 = 14.0;
const DIO1: usize = 4;
const DIO2: usize = 5;

/// Lane `k`'s grip: the names column's left, the row's middle.
fn grip(h: &Harness<'_, Host>, k: usize) -> Pos2 {
    let l = drawn(h).layout;
    pos2(l.gutter.left() + GRIP / 2.0, l.lanes[k].center().y)
}

/// Ticks a point across the plot as last drawn.
fn per(h: &Harness<'_, Host>) -> f64 {
    let s = drawn(h);
    (s.window.end - s.window.start) as f64 / f64::from(s.layout.plot.width())
}

/// Where tick `t` lies across the plot as last drawn.
fn x_at(h: &Harness<'_, Host>, t: f64) -> f32 {
    let s = drawn(h);
    s.layout.plot.left() + ((t - s.window.start as f64) / per(h)) as f32
}

/// What the last frame changed of the shape.
fn change(h: &Harness<'_, Host>) -> Option<ShapeChange> {
    drawn(h).shape_change
}

/// What the frames since the last call changed of the shape, in order.
fn changes(h: &mut Harness<'_, Host>) -> Vec<ShapeChange> {
    std::mem::take(&mut h.state_mut().shape_changes)
}

/// A press at `from`, `steps` moves to `from + by` with `modifiers` held, `during` called with
/// the button still down, and the release: what the moves' frames changed, in order.
fn drag_held(
    h: &mut Harness<'_, Host>,
    from: Pos2,
    by: egui::Vec2,
    steps: u32,
    modifiers: Modifiers,
    during: impl FnOnce(&mut Harness<'_, Host>),
) -> Vec<ShapeChange> {
    h.event(egui::Event::PointerMoved(from));
    h.step();
    h.event(egui::Event::ModifiersChanged(modifiers));
    h.step();
    button(h, from, true);
    changes(h);
    for step in 1..=steps {
        h.event(egui::Event::PointerMoved(
            from + by * step as f32 / steps as f32,
        ));
        h.step();
    }
    let moved = changes(h);
    during(h);
    button(h, from + by, false);
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.step();
    moved
}

/// `key` pressed with `modifiers`, and the frame after it drawn.
fn press(h: &mut Harness<'_, Host>, modifiers: Modifiers, key: egui::Key) {
    h.key_press_modifiers(modifiers, key);
    h.run_steps(2);
}

/// Two presses of `key` in one frame.
fn twice(h: &mut Harness<'_, Host>, key: egui::Key) {
    let press = egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    // In one frame: kittest's own queue gives each event a frame of its own.
    h.input_mut().events.extend([press.clone(), press]);
    h.run_steps(2);
}

/// The channel's move in the host's shape.
fn offset(h: &mut Harness<'_, Host>, c: usize) -> i64 {
    shape(h).offset(c)
}

/// A picture of the graph starts past the grips and ends with the plot, before the bars.
#[test]
fn a_picture_leaves_out_the_grips_and_the_bars() {
    let (h, _gate) = shaped(pulsed().write(), true);
    let Shown {
        picture, layout, ..
    } = drawn(&h);
    assert_eq!(picture.left(), layout.rect.left() + GRIP);
    assert_eq!(picture.right(), layout.plot.right());
    assert!(picture.right() < layout.rect.right(), "{layout:?}");
}

/// A grip dragged 40 points right, a point a frame: from the fourth point on, which says that it goes
/// sideways, each frame moves the channel by all of them, says so and draws its row under the pointer
/// from the answer held, and none asks the viewer anything. The frame of the let-go gives it the move.
#[test]
fn a_grip_dragged_sideways_moves_its_channel_and_gives_the_move_once_let_go() {
    let (mut h, _gate) = shaped(pulsed().write(), true);
    let lane = drawn(&h).layout.lanes[3];
    let rest = corners(&h, lane);
    let issued = viewer(&h).issued();
    let from = grip(&h, 3);
    h.event(egui::Event::PointerMoved(from));
    h.step();
    button(&mut h, from, true);
    changes(&mut h);
    for k in 1..=40 {
        let dx = k as f32;
        h.event(egui::Event::PointerMoved(from + vec2(dx, 0.0)));
        h.step();
        if k < 4 {
            assert_eq!((offset(&mut h, DIO3), changes(&mut h)), (0, vec![]));
            continue;
        }
        assert_eq!(offset(&mut h, DIO3), k * PER, "frame {k}");
        assert_eq!(
            changes(&mut h),
            [ShapeChange::Moved { channel: DIO3 }],
            "frame {k}"
        );
        let now = corners(&h, lane);
        moved_by(&rest, &now, dx, inside(&h, dx)).unwrap_or_else(|e| panic!("frame {k}: {e}"));
        assert_eq!(viewer(&h).issued(), issued, "frame {k} asked");
        assert_eq!(asked(&h), [], "frame {k} gave the move");
    }
    button(&mut h, from + vec2(40.0, 0.0), false);
    assert_eq!(asked(&h), [(DIO3, 40 * PER)]);
    assert_eq!(changes(&mut h), [], "nothing changed since");
    landed_moved(&mut h);
    assert!(viewer(&h).issued() > issued);
    // The press gave the grip the focus, as a browser does, so its keys work after the drag.
    assert!(h.get_by_label_contains("Move DIO3,").is_focused());
    press(&mut h, Modifiers::NONE, egui::Key::ArrowRight);
    assert_eq!(
        offset(&mut h, DIO3),
        40 * PER + key_step(per(&h), false, Ratio::ONE)
    );
}

/// In a merge a channel's own move lands on whole ticks of its source, as Save writes it: DIO3's
/// source given a tick of 3 points' worth, its grip dragged 5 points lands on two of its ticks, a half
/// going later, 4 on one, 2 still on one, which changes nothing, and a point nowhere; the let-go gives
/// the move landed, and the grip's arrow moves it by one of its ticks.
#[test]
fn a_grip_lands_its_channels_move_on_whole_ticks_of_its_source() {
    let (mut h, _gate) = shaped(pulsed().write(), true);
    let tick = 3 * PER;
    let mut steps = vec![Ratio::ONE; DIO3 + 1];
    steps[DIO3] = Ratio::integer(tick as u64).unwrap();
    shape(&mut h).set_steps(steps);
    let from = grip(&h, 3);
    h.event(egui::Event::PointerMoved(from));
    h.step();
    button(&mut h, from, true);
    changes(&mut h);
    let moved = || vec![ShapeChange::Moved { channel: DIO3 }];
    for (dx, want, change) in [
        (5.0, 2 * tick, moved()),
        (4.0, tick, moved()),
        (2.0, tick, vec![]),
        (1.0, 0, moved()),
        (5.0, 2 * tick, moved()),
    ] {
        h.event(egui::Event::PointerMoved(from + vec2(dx, 0.0)));
        h.step();
        assert_eq!(offset(&mut h, DIO3), want, "{dx} points");
        assert_eq!(
            changes(&mut h),
            change,
            "{dx} points: a move within a tick changes nothing"
        );
    }
    button(&mut h, from + vec2(5.0, 0.0), false);
    assert_eq!(asked(&h), [(DIO3, 2 * tick)]);
    landed_moved(&mut h);
    press(&mut h, Modifiers::NONE, egui::Key::ArrowRight);
    assert_eq!(
        offset(&mut h, DIO3),
        3 * tick,
        "a point's worth is less than its tick"
    );
}

/// Verge's pulsed fixture with under_range high from 0.5 s to 0.52 s of each second, in a lane
/// above DIO0, and no flag.
fn pulsed_under() -> (Harness<'static, Host>, Arc<Gate>) {
    let mut cap = pulsed();
    cap.under = |i| (500..520).contains(&(i % 1000));
    let (mut h, gate) = shaped(cap.write(), true);
    let host = h.state_mut();
    (host.flags, host.lanes) = (vec![], vec![UNDER, 3, 4, 5, DIO3]);
    super::shape::align(&mut h, PER);
    (h, gate)
}

#[test]
fn a_grip_lands_an_edge_on_another_rows_edge_within_six_points_unless_alt_is_held() {
    // DIO3 rises at each second and falls 30 ms on, under_range rises at each half and falls 20
    // ms on, and a point is 2 ms. DIO3 already moved 0.1 s and read so: a drag on to 0.497 s
    // lands DIO3's rise 1.5 points short of under_range's, its fall 3.5 points past
    // under_range's; to 0.534 s leaves its rise 7 points past under_range's fall, its nearest.
    for (to, alt, wanted) in [
        (497, Modifiers::NONE, 500),
        (497, Modifiers::ALT, 497),
        (534, Modifiers::NONE, 534),
    ] {
        let (mut h, _gate) = pulsed_under();
        shape(&mut h).set_offset(DIO3, 100 * MS);
        landed_moved(&mut h);
        let dx = ((to - 100) * MS) as f32 / PER as f32;
        let from = grip(&h, 4);
        drag_held(&mut h, from, vec2(dx, 0.0), 5, alt, |_| {});
        let case = format!("to {to} ms, alt {}", alt.alt);
        assert_eq!(offset(&mut h, DIO3), wanted * MS, "{case}");
        assert_eq!(asked(&h), [(DIO3, wanted * MS)], "{case}");
    }
}

/// A row moved whose moved answer hasn't landed draws its held answer moved, and a grip lands on
/// its edges where they are drawn.
#[test]
fn a_grip_lands_on_another_rows_edge_where_it_is_drawn_before_its_move_is_read() {
    // The viewer let go of the file, so the answer held stays read unmoved. under_range moved 50
    // ms, its rise and fall drawn at 0.55 s and 0.57 s, read at 0.5 s and 0.52 s: a drag to
    // 0.565 s lands DIO3's rise on under_range's fall as drawn.
    let (mut h, _gate) = pulsed_under();
    viewer(&h).release();
    shape(&mut h).set_offset(UNDER, 50 * MS);
    h.run_steps(2);
    assert!(viewer(&h).held().is_some_and(|x| x.moves.is_empty()));
    let from = grip(&h, 4);
    let dx = (565 * MS) as f32 / PER as f32;
    drag_held(&mut h, from, vec2(dx, 0.0), 5, Modifiers::NONE, |_| {});
    assert_eq!(offset(&mut h, DIO3), 570 * MS);
}

#[test]
fn a_grip_snaps_an_edge_it_brings_onto_the_views_last_whole_tick() {
    // DIO3 rises at 1 s and under_range a pair, a millisecond, later. A window 125 ticks a point
    // whose last whole tick, at the plot's right edge, is 2 ticks short of under_range's rise:
    // a drag of 998 ticks, 8 points, brings DIO3's rise to that tick, and it lands 2 further on.
    let mut cap = Capture::new(1000, 3000, |i| {
        if (1000..1030).contains(&i) {
            3_000_000
        } else {
            350_000
        }
    });
    cap.dio = true;
    cap.under = |i| (1001..1011).contains(&i);
    let (mut h, _gate) = shaped(cap.write(), true);
    let host = h.state_mut();
    (host.flags, host.lanes) = (vec![], vec![UNDER, DIO3]);
    h.run_steps(2);
    let columns = drawn(&h).layout.plot.width().round() as i64;
    let end = SECOND + 998;
    let window = end - 125 * columns..end;
    h.state_mut().state.window = Window::At(window.clone());
    answered(&mut h, window);
    h.run_steps(2);
    let dx = 998.0 / per(&h);
    assert_eq!((f64::from(dx as f32) * per(&h)).round() as i64, 998);
    let l = drawn(&h).layout;
    let from = pos2(l.gutter.left() + GRIP / 2.0, l.lanes[1].center().y);
    drag_held(
        &mut h,
        from,
        vec2(dx as f32, 0.0),
        4,
        Modifiers::NONE,
        |_| {},
    );
    assert_eq!(offset(&mut h, DIO3), 1000, "landed on under_range's rise");
    // Free, it stays where the drag put it.
    shape(&mut h).set_offset(DIO3, 0);
    h.run_steps(2);
    drag_held(
        &mut h,
        from,
        vec2(dx as f32, 0.0),
        4,
        Modifiers::ALT,
        |_| {},
    );
    assert_eq!(offset(&mut h, DIO3), 998);
}

/// The channels of the rows from the top, as the host would give its order.
fn rows_order(h: &Harness<'_, Host>) -> Vec<usize> {
    let host = h.state();
    let mut order: Vec<usize> = host.trace.into_iter().collect();
    order.extend(&host.lanes);
    order
}

/// `order` with `channel` put before `before`, or last.
fn reorder(mut order: Vec<usize>, channel: usize, before: Option<usize>) -> Vec<usize> {
    order.retain(|&c| c != channel);
    let at = before.and_then(|b| order.iter().position(|&c| c == b));
    order.insert(at.unwrap_or(order.len()), channel);
    order
}

#[test]
fn a_grip_dragged_over_another_row_moves_its_row_there_and_stays_under_the_pointer() {
    let (mut h, _gate) = shaped(pulsed().write(), true);
    let from = grip(&h, 3);
    let over = drawn(&h).layout.lanes[1].center().y;
    let mut seen = Vec::new();
    // Sideways too, by less.
    drag_held(
        &mut h,
        from,
        vec2(12.0, over - from.y),
        3,
        Modifiers::NONE,
        |h| {
            seen.push(change(h));
            // The host puts the row where the grip says; the row then lies under the pointer.
            let Some(ShapeChange::Reordered { channel, before }) = change(h) else {
                panic!("{:?}", change(h));
            };
            let order = reorder(rows_order(h), channel, before);
            h.state_mut().order = order;
            h.step();
            let lanes = drawn(h).layout.lanes;
            let at = h.state().lanes.iter().position(|&c| c == DIO3).unwrap();
            assert!(
                lanes[at].y_range().contains(over),
                "{:?} under {over}",
                lanes[at]
            );
            assert_eq!(change(h), None, "the row is where the pointer is");
            assert!(h.ctx.dragged_id().is_some(), "the grip still held");
        },
    );
    assert_eq!(
        seen[0],
        Some(ShapeChange::Reordered {
            channel: DIO3,
            before: Some(DIO1)
        })
    );
    assert_eq!(offset(&mut h, DIO3), 0, "and not moved in time");
}

#[test]
fn a_grips_keys_move_its_channel_a_points_worth_ten_with_shift_and_its_row_up_or_down() {
    let (mut h, _gate) = shaped(pulsed().write(), true);
    let step = key_step(per(&h), false, Ratio::ONE);
    let node = h.get_by_label_contains("Move DIO3,");
    assert_eq!(node.accesskit_node().role_description(), Some("move grip"));
    node.focus();
    h.step();
    changes(&mut h);
    press(&mut h, Modifiers::NONE, egui::Key::ArrowRight);
    assert_eq!(offset(&mut h, DIO3), step);
    assert_eq!(changes(&mut h), [ShapeChange::Moved { channel: DIO3 }]);
    assert_eq!(asked(&h), [(DIO3, step)], "a key gives it at once");
    press(&mut h, Modifiers::SHIFT, egui::Key::ArrowRight);
    assert_eq!(offset(&mut h, DIO3), step + 10 * step);
    press(&mut h, Modifiers::SHIFT, egui::Key::ArrowLeft);
    press(&mut h, Modifiers::NONE, egui::Key::ArrowLeft);
    assert_eq!(offset(&mut h, DIO3), 0);
    changes(&mut h);
    press(&mut h, Modifiers::NONE, egui::Key::ArrowUp);
    assert_eq!(
        changes(&mut h),
        [ShapeChange::Reordered {
            channel: DIO3,
            before: Some(DIO2)
        }]
    );
    assert!(
        h.get_by_label_contains("Move DIO3,").is_focused(),
        "the arrows keep the focus, DIO2's grip above"
    );
    press(&mut h, Modifiers::NONE, egui::Key::ArrowDown);
    assert_eq!(changes(&mut h), [], "the last row goes no lower");
    // Two presses in one frame, as a key held down repeats: the second moves on from the first.
    twice(&mut h, egui::Key::ArrowRight);
    assert_eq!(offset(&mut h, DIO3), 2 * step);
    twice(&mut h, egui::Key::ArrowLeft);
    // Its AccessKit name says the move.
    press(&mut h, Modifiers::NONE, egui::Key::ArrowRight);
    h.step();
    let label = h
        .get_by_label_contains("Move DIO3,")
        .accesskit_node()
        .label()
        .unwrap_or_default();
    assert!(label.contains("later than recorded"), "{label}");
}

#[test]
fn a_bar_dragged_trims_its_channel_to_whole_ticks_or_onto_its_own_edge() {
    let (mut h, _gate) = shaped(pulsed().write(), true);
    let length = pulsed().length();
    // Moved 0.1 s and read so: its data, its bars and its edges 0.1 s on.
    let d = 100 * MS;
    shape(&mut h).set_offset(DIO3, d);
    landed_moved(&mut h);
    let lane = drawn(&h).layout.lanes[3];
    let start = pos2(x_at(&h, d as f64) - 1.0, lane.center().y);
    assert!(
        h.query_by_label("End of what is kept of DIO3").is_none(),
        "an end past the window has no bar"
    );
    // A drop away from DIO3's edges, three quarters into a tick: kept from the nearest whole one.
    let tick = (600 * MS) as f64 + 0.75;
    let to = x_at(&h, tick);
    let dropped = {
        let s = drawn(&h);
        s.window.start as f64 + f64::from(to - s.layout.plot.left()) * per(&h)
    };
    assert!(dropped.fract() > 0.5 && dropped.fract() < 0.99, "{dropped}");
    let changes = drag_held(
        &mut h,
        start,
        vec2(to - start.x, 0.0),
        3,
        Modifiers::NONE,
        |h| {
            assert!(
                drawn(h).reading.is_none(),
                "the probe reads while a bar drags"
            );
            assert_eq!(asked(h), [(DIO3, d)], "a keep isn't a move");
        },
    );
    assert_eq!(
        changes.last(),
        Some(&ShapeChange::Trimmed { channel: DIO3 })
    );
    let kept = shape(&mut h).keep(DIO3);
    assert_eq!(kept, Some(dropped.round() as i64 - d..length));
    h.run_steps(2);
    assert!(drawn(&h).reading.is_some(), "let go of, the probe reads");
    // A drag moves the bar from its first point, as the web's does: 3 points in the first frame.
    let from = pos2(x_at(&h, dropped.round()), lane.center().y);
    let on = from - vec2(1.0, 0.0);
    h.event(egui::Event::PointerMoved(on));
    h.step();
    button(&mut h, on, true);
    h.event(egui::Event::PointerMoved(from + vec2(3.0, 0.0)));
    h.step();
    let kept = dropped.round() as i64 - d + 3 * PER;
    assert_eq!(shape(&mut h).keep(DIO3), Some(kept..length));
    button(&mut h, from + vec2(3.0, 0.0), false);
    // The press gave the bar the focus, so its keys work after the drag.
    assert!(h.get_by_label("Start of what is kept of DIO3").is_focused());
    // Dropped 3 points short of DIO3's rise at 1 s of its own, it lands on it.
    let from = pos2(x_at(&h, (kept + d) as f64) - 1.0, lane.center().y);
    let near = x_at(&h, (SECOND + d) as f64) - 3.0;
    drag_held(
        &mut h,
        from,
        vec2(near - from.x, 0.0),
        3,
        Modifiers::NONE,
        |_| {},
    );
    assert_eq!(shape(&mut h).keep(DIO3), Some(SECOND..length));
}

/// The whole recording shown with cursors, `DIO3`'s row and both its bars at the plot's ends.
fn whole<'a>() -> (Harness<'a, Host>, std::sync::Arc<Gate>, Rect) {
    let (mut h, gate) = shaped(pulsed().write(), true);
    h.state_mut().cursors = Some(crate::Cursors::default());
    let length = pulsed().length();
    h.state_mut().state.window = Window::At(0..length);
    answered(&mut h, 0..length);
    h.run_steps(2);
    let lane = drawn(&h).layout.lanes[3];
    (h, gate, lane)
}

/// A row's first and last points are the plot's: a click there places a cursor, and a drag from
/// there, as the select gesture starts at the end of the data, trims nothing.
#[test]
fn a_press_on_the_ends_of_the_data_is_the_plots() {
    let (mut h, _gate, lane) = whole();
    let y = lane.center().y;
    for (n, x) in [lane.left() + 1.0, lane.right() - 1.0]
        .into_iter()
        .enumerate()
    {
        h.event(egui::Event::PointerMoved(pos2(x, y)));
        button(&mut h, pos2(x, y), true);
        button(&mut h, pos2(x, y), false);
        h.run_steps(4);
        let placed = h.state().cursors.as_ref().unwrap().ticks();
        assert_eq!(placed.iter().flatten().count(), n + 1, "{placed:?}");
    }
    let last = pos2(lane.right() - 1.0, y);
    let changes = drag_held(&mut h, last, vec2(-40.0, 0.0), 4, Modifiers::SHIFT, |_| {});
    assert_eq!(changes, []);
    assert!(stretch(&h).is_some(), "it sets A and B");
    assert_eq!(shape(&mut h).keep(DIO3), None);
    // Outside the data, the bar.
    let bar = h.get_by_label("End of what is kept of DIO3").rect();
    assert!(bar.left() >= lane.right(), "{bar:?} from {}", lane.right());
    drag_held(
        &mut h,
        bar.center(),
        vec2(-40.0, 0.0),
        4,
        Modifiers::NONE,
        |_| {},
    );
    assert!(shape(&mut h).keep(DIO3).is_some());
}

/// A bar that is dragged, or has the focus, as it has after a drag, says beside it from when to
/// when its channel keeps its data, off what it keeps; and at rest nothing does.
#[test]
fn a_bar_says_what_its_channel_keeps() {
    let (mut h, _gate, lane) = whole();
    let said = |h: &Harness<'_, Host>| {
        let mut all = texts(h)
            .into_iter()
            .map(|(t, r)| (t.replace('\u{a0}', " "), r));
        all.find(|(t, _)| t.contains(" to "))
    };
    assert_eq!(said(&h), None);
    let moved = -SECOND / 2;
    let shape_of = h.state_mut().shape.as_mut().unwrap();
    shape_of.set_offset(DIO3, moved);
    h.run_steps(2);
    let label = "End of what is kept of DIO3";
    let bar = h.get_by_label(label).rect().center();
    let mut held = None;
    drag_held(&mut h, bar, vec2(-200.0, 0.0), 4, Modifiers::NONE, |h| {
        held = said(h).zip(shape(h).keep(DIO3));
    });
    let ((words, at), kept) = held.expect("it says so");
    let time = |t: i64| {
        let clock = (Ratio::integer(SECOND as u64).unwrap(), Ratio::ONE);
        let interval = escapement_tickwave_view::readouts::format_interval;
        interval(t, clock.0, clock.1).replace('\u{a0}', " ")
    };
    let drawn = kept.start + moved..kept.end + moved;
    assert_eq!(
        words,
        format!("{} to {}", time(drawn.start), time(drawn.end))
    );
    assert!(at.left() > x_at(&h, drawn.end as f64) && at.right() < lane.right());
    h.run_steps(2);
    assert_eq!(said(&h).map(|(t, _)| t), Some(words), "with the focus");
    press(&mut h, Modifiers::NONE, egui::Key::Escape);
    assert_eq!(
        (said(&h), shape(&mut h).keep(DIO3)),
        (None, None),
        "taken back"
    );
}

/// Escape takes back the trim just made: on the bar after a drag or a run of keys, with the drag
/// still held, and pressed by the host. The trim before it stays, and once a cursor is placed
/// Escape clears the marks instead.
#[test]
fn escape_takes_back_the_trim_just_made() {
    let (mut h, _gate, _) = whole();
    let length = pulsed().length();
    let before = Some(SECOND / 2..length);
    shape(&mut h).set_keep(DIO3, before.clone());
    h.run_steps(2);
    let start = |h: &Harness<'_, Host>| h.get_by_label("Start of what is kept of DIO3").rect();
    let last = |h: &Harness<'_, Host>| drawn(h).last_trim;
    assert_eq!(last(&h), None);
    let drag = |h: &mut Harness<'_, Host>| {
        let at = start(h).center();
        drag_held(h, at, vec2(60.0, 0.0), 4, Modifiers::NONE, |_| {});
        h.step();
        assert_ne!(shape(h).keep(DIO3), Some(SECOND / 2..length));
        assert_eq!(last(h), Some(ShapeChange::Trimmed { channel: DIO3 }));
    };
    drag(&mut h);
    changes(&mut h);
    press(&mut h, Modifiers::NONE, egui::Key::Escape);
    assert_eq!(shape(&mut h).keep(DIO3), before);
    assert_eq!(changes(&mut h), [ShapeChange::Trimmed { channel: DIO3 }]);
    assert_eq!(last(&h), None);
    // The keys, as one.
    h.get_by_label("Start of what is kept of DIO3").focus();
    h.step();
    for _ in 0..3 {
        press(&mut h, Modifiers::NONE, egui::Key::ArrowRight);
    }
    assert_ne!(shape(&mut h).keep(DIO3), before);
    press(&mut h, Modifiers::NONE, egui::Key::Escape);
    assert_eq!(shape(&mut h).keep(DIO3), before);
    // The drag still held: its moves after Escape do nothing.
    let at = start(&h).center();
    drag_held(&mut h, at, vec2(60.0, 0.0), 4, Modifiers::NONE, |h| {
        press(h, Modifiers::NONE, egui::Key::Escape);
        h.event(egui::Event::PointerMoved(at + vec2(90.0, 0.0)));
        h.step();
        assert_eq!(shape(h).keep(DIO3), Some(SECOND / 2..length));
    });
    assert_eq!(shape(&mut h).keep(DIO3), before);
    // The host's Clear.
    drag(&mut h);
    h.state_mut().press = Some(egui::Key::Escape);
    h.run_steps(2);
    assert_eq!(shape(&mut h).keep(DIO3), before);
    // A keep the host sets since, and a cursor, each put the trim past taking back.
    drag(&mut h);
    shape(&mut h).set_keep(DIO3, None);
    h.run_steps(2);
    assert_eq!(last(&h), None);
    shape(&mut h).set_keep(DIO3, before.clone());
    h.run_steps(2);
    drag(&mut h);
    let kept = shape(&mut h).keep(DIO3);
    let at = drawn(&h).layout.plot.center();
    h.event(egui::Event::PointerMoved(at));
    button(&mut h, at, true);
    button(&mut h, at, false);
    h.run_steps(4);
    assert_eq!(last(&h), None);
    press(&mut h, Modifiers::NONE, egui::Key::Escape);
    assert_eq!(h.state().cursors.as_ref().unwrap().ticks(), [None; 2]);
    assert_eq!(shape(&mut h).keep(DIO3), kept, "the trim stays");
}

#[test]
fn a_bars_keys_move_its_end_and_home_and_end_keep_the_datas_own() {
    let (mut h, _gate) = shaped(pulsed().write(), true);
    let length = pulsed().length();
    h.state_mut().state.window = Window::At(0..length);
    answered(&mut h, 0..length);
    h.run_steps(2);
    let step = key_step(per(&h), false, Ratio::ONE);
    h.get_by_label("Start of what is kept of DIO3").focus();
    h.step();
    changes(&mut h);
    press(&mut h, Modifiers::NONE, egui::Key::ArrowRight);
    assert_eq!(shape(&mut h).keep(DIO3), Some(step..length));
    assert_eq!(changes(&mut h), [ShapeChange::Trimmed { channel: DIO3 }]);
    press(&mut h, Modifiers::SHIFT, egui::Key::ArrowRight);
    assert_eq!(shape(&mut h).keep(DIO3), Some(11 * step..length));
    let value = h
        .get_by_label("Start of what is kept of DIO3")
        .accesskit_node()
        .value();
    assert!(
        value.as_deref().is_some_and(|v| v.ends_with("\u{a0}ms")),
        "{value:?}"
    );
    press(&mut h, Modifiers::NONE, egui::Key::End);
    assert_eq!(
        shape(&mut h).keep(DIO3),
        Some(11 * step..length),
        "End is an end bar's"
    );
    press(&mut h, Modifiers::NONE, egui::Key::Home);
    assert_eq!(shape(&mut h).keep(DIO3), None, "all of it kept");
    h.get_by_label("End of what is kept of DIO3").focus();
    h.step();
    press(&mut h, Modifiers::NONE, egui::Key::ArrowLeft);
    assert_eq!(shape(&mut h).keep(DIO3), Some(0..length - step));
    twice(&mut h, egui::Key::ArrowLeft);
    assert_eq!(shape(&mut h).keep(DIO3), Some(0..length - 3 * step));
    press(&mut h, Modifiers::NONE, egui::Key::End);
    assert_eq!(shape(&mut h).keep(DIO3), None);
    // A start moved past the end keeps a tick, inside the data.
    shape(&mut h).set_keep(DIO3, Some(0..2 * step));
    h.run_steps(2);
    h.get_by_label("Start of what is kept of DIO3").focus();
    h.step();
    press(&mut h, Modifiers::SHIFT, egui::Key::ArrowRight);
    assert_eq!(shape(&mut h).keep(DIO3), Some(10 * step..10 * step + 1));
}

#[test]
fn a_row_that_follows_another_lies_as_that_one_does_and_has_no_grip() {
    let (mut h, _gate) = shaped(pulsed().write(), true);
    let lane = drawn(&h).layout.lanes[3];
    let rest = corners(&h, lane);
    shape(&mut h).set_follows([(DIO3, DIO2)]);
    h.run_steps(2);
    assert!(h.query_by_label_contains("Move DIO3,").is_none());
    let from = grip(&h, 2);
    drag_held(&mut h, from, vec2(40.0, 0.0), 8, Modifiers::ALT, |_| ());
    h.run_steps(2);
    let by = offset(&mut h, DIO2);
    assert_eq!((by, offset(&mut h, DIO3)), (40 * PER, by));
    moved_by(&rest, &corners(&h, lane), 40.0, inside(&h, 40.0)).unwrap();
    let shape = shape(&mut h);
    shape.set_offset(DIO3, 5 * PER);
    assert_eq!(shape.moves(), [(DIO2, by), (DIO3, by)]);
    shape.set_keep(DIO2, Some(0..SECOND));
    shape.set_keep(DIO3, Some(0..SECOND / 2));
    let kept: Vec<_> = shape
        .shaped()
        .into_iter()
        .map(|s| (s.channel, s.keep))
        .collect();
    assert_eq!(kept, [DIO2, DIO3].map(|c| (c, Some(0..SECOND))));
    // What was asked of it meanwhile was of no effect.
    shape.set_follows([]);
    assert_eq!((shape.offset(DIO3), shape.keep(DIO3)), (0, None));
}

/// One that follows a channel which follows another lies as the last of them does.
#[test]
fn a_row_may_follow_one_that_follows() {
    let mut shape = ShapeState::default();
    shape.set_follows([(2, 1), (1, 0)]);
    shape.set_offset(0, 7);
    shape.set_keep(0, Some(3..9));
    assert_eq!(shape.moves(), [(0, 7), (1, 7), (2, 7)]);
    assert_eq!(shape.keep(2), Some(3..9));
    shape.set_follows([(2, 1), (1, 2)]);
    assert_eq!(
        (shape.offset(1), shape.offset(2)),
        (0, 0),
        "round and round"
    );
}

#[test]
fn a_derived_or_overlaid_row_and_one_this_version_cant_read_have_no_grip_or_bars() {
    let (mut h, _gate) = shaped(pulsed().write(), true);
    let host = h.state_mut();
    host.traces = [0, I, 7].map(TraceState::new).to_vec();
    h.run_steps(3);
    for name in ["V", "I", "DIO0"] {
        h.get_by_label_contains(&format!("Move {name},"));
    }
    assert!(
        h.query_by_label_contains("Move P,").is_none(),
        "P, derived, moves with I"
    );
    assert!(h.query_by_label("Start of what is kept of P").is_none());

    let mut h = overlaid(Some(&overlaid_sidecar(RAILS)), &[V5, V3, V1], 0..20_000);
    h.state_mut().shape = Some(ShapeState::default());
    h.run_steps(3);
    assert!(
        h.query_by_label_contains("Move V5,").is_none(),
        "an overlaid row"
    );
    h.get_by_label_contains("Move EN,");

    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures/unavailable.tickwave");
    let mut h = harness(ViewState::default());
    let opened = Viewer::open(&h.ctx, &path).unwrap();
    let names: Vec<(usize, String, bool)> = opened.recording(|r| {
        (r.channels().iter().enumerate())
            .map(|(i, c)| (i, c.name.clone(), c.unavailable.is_some()))
            .collect()
    });
    let host = h.state_mut();
    (host.trace, host.flags) = (None, vec![]);
    host.lanes = names.iter().map(|n| n.0).collect();
    host.viewer = Some(opened);
    host.shape = Some(ShapeState::default());
    wait(&mut h);
    h.run_steps(2);
    let unavailable = names
        .iter()
        .find(|n| n.2)
        .expect("a channel this version can't read");
    let readable = names.iter().find(|n| !n.2).expect("one it can");
    assert!(
        h.query_by_label_contains(&format!("Move {},", unavailable.1))
            .is_none()
    );
    h.get_by_label_contains(&format!("Move {},", readable.1));
}

#[test]
fn a_shaping_graph_keeps_room_for_its_grips_and_draws_them_hue_free() {
    let (mut h, _gate) = shaped(pulsed().write(), true);
    let shaping = drawn(&h).layout.plot.left();
    h.state_mut().shape = None;
    h.run_steps(2);
    assert_eq!(shaping - drawn(&h).layout.plot.left(), GRIP);
    h.state_mut().shape = Some(ShapeState::default());
    h.run_steps(2);
    let p = palette();
    let at = grip(&h, 3);
    let rect = Rect::from_center_size(at, vec2(GRIP, 1.0));
    let washed = |h: &Harness<'_, Host>| {
        shapes(h).iter().any(|s| {
            matches!(&s.shape, Shape::Rect(r) if r.fill == p.wash && r.rect.contains(at)
                && (r.rect.left() - rect.left()).abs() < 0.01 && (r.rect.width() - GRIP).abs() < 0.01)
        })
    };
    let dots = |h: &Harness<'_, Host>, ink: egui::Color32| {
        (shapes(h).iter())
            .filter(|s| matches!(&s.shape, Shape::Circle(c) if c.fill == ink && (c.center.x - at.x).abs() < 3.0 && (c.center.y - at.y).abs() <= 6.01))
            .count()
    };
    assert_eq!([dots(&h, p.grip), dots(&h, p.ink)], [6, 0], "at rest");
    assert!(!washed(&h));
    h.event(egui::Event::PointerMoved(at));
    h.run_steps(2);
    assert!(washed(&h), "washed under the pointer");
    assert_eq!([dots(&h, p.grip), dots(&h, p.ink)], [0, 6]);
    let ringed = |h: &Harness<'_, Host>| {
        shapes(h).iter().any(|s| {
            matches!(&s.shape, Shape::Rect(r) if r.stroke.color == p.ink && r.stroke.width == 1.5
                && r.rect.contains(at) && r.rect.width() < GRIP + 4.0)
        })
    };
    assert!(!ringed(&h));
    h.event(egui::Event::PointerMoved(pos2(0.0, 0.0)));
    h.get_by_label_contains("Move DIO3,").focus();
    press(&mut h, Modifiers::NONE, egui::Key::ArrowDown);
    h.run_steps(2);
    assert!(ringed(&h), "ringed in ink with the keys' focus");
    // A bar's line: ink at rest a little faded, whole under the pointer.
    let lane = drawn(&h).layout.lanes[3];
    let x = drawn(&h).layout.plot.left() - 1.0;
    let line = |h: &Harness<'_, Host>, colour: egui::Color32| {
        shapes(h).iter().any(|s| {
            matches!(&s.shape, Shape::LineSegment { points, stroke } if stroke.color == colour
                && (points[0].x - x).abs() < 0.01 && points[0].y > lane.top() && points[1].y < lane.bottom())
        })
    };
    assert!(line(&h, p.ink.gamma_multiply(0.55)));
    h.event(egui::Event::PointerMoved(pos2(x - 1.0, lane.center().y)));
    h.run_steps(2);
    assert!(line(&h, p.ink), "whole under the pointer");
}

#[test]
fn a_press_and_its_first_move_in_one_frame_drag_the_grip_not_the_plot() {
    let (mut h, _gate) = shaped(pulsed().write(), true);
    let window = drawn(&h).window;
    let at = grip(&h, 3);
    h.event(egui::Event::PointerMoved(at));
    h.step();
    // Past the grip into the plot at once, where egui gives the drag to the plot.
    h.input_mut().events.extend([
        egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        },
        egui::Event::PointerMoved(at + vec2(30.0, 0.0)),
    ]);
    h.step();
    h.event(egui::Event::PointerMoved(at + vec2(40.0, 0.0)));
    h.step();
    button(&mut h, at + vec2(40.0, 0.0), false);
    h.run_steps(2);
    assert_eq!(drawn(&h).window, window, "the plot didn't pan");
    let wanted = (f64::from(40.0f32) * per(&h)).round() as i64;
    assert_eq!(offset(&mut h, DIO3), wanted);
}

/// A drag does one of the two that a grip does, by the way it set off, however far it goes the other way
/// after: a row put elsewhere stays as it is in time, even where an edge of its own lies so near another
/// row's that it would land on that, and one moved in time stays where it is.
#[test]
fn a_drag_moves_the_row_or_its_channel_in_time_and_never_both() {
    let (mut h, _gate) = pulsed_under();
    // Its rise a tick short of under_range's.
    shape(&mut h).set_offset(DIO3, 500 * MS - 1);
    landed_moved(&mut h);
    let up = drawn(&h).layout.lanes[0].center().y - drawn(&h).layout.lanes[4].center().y;
    let from = grip(&h, 4);
    changes(&mut h);
    let mut seen = drag_held(&mut h, from, vec2(60.0, up), 9, Modifiers::NONE, |_| {});
    seen.dedup();
    assert!(!seen.is_empty());
    let reorders = |c: &ShapeChange| matches!(c, ShapeChange::Reordered { .. });
    assert!(seen.iter().all(reorders), "{seen:?}");
    assert_eq!(offset(&mut h, DIO3), 500 * MS - 1);

    let (mut h, _gate) = pulsed_under();
    let from = grip(&h, 4);
    h.event(egui::Event::PointerMoved(from));
    h.step();
    button(&mut h, from, true);
    changes(&mut h);
    for by in [vec2(5.0, 1.0), vec2(40.0, up)] {
        h.event(egui::Event::PointerMoved(from + by));
        h.step();
    }
    button(&mut h, from + vec2(40.0, up), false);
    assert_eq!(offset(&mut h, DIO3), 40 * PER);
    let moved = ShapeChange::Moved { channel: DIO3 };
    assert_eq!(changes(&mut h), [moved, moved]);
}
