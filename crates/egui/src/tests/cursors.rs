//! Cursors that move: dragged by their line or their flag, and stepped from edge to edge by the keys,
//! over two digital rows with bursts seconds apart.

use std::ops::Range;

use egui::{CursorIcon, Event, Key, Modifiers, Pos2, vec2};
use egui_kittest::kittest::Queryable as _;

use super::*;
use crate::{Cursors, Window};

/// Where each channel changes level, in microseconds.
const CLK: &[i64] = &[1000, 1010, 1020, 1030, 5_000_000, 5_000_010, 5_000_020];
const DAT: &[i64] = &[1005, 1025, 1200, 2_000_000, 5_000_007];
const END: i64 = 8_000_000;

fn bursts() -> Vec<u8> {
    let timebase = Ratio::integer(SECOND as u64).unwrap();
    let digital = |n: &str| DeclaredChannel::new(n.into(), DeclaredKind::digital(false));
    let source = SourceHeader::new(SourceFormat::Other("test".into()), timebase);
    let declaration =
        Declaration::new(timebase, vec![digital("CLK"), digital("DAT")], vec![source]);
    let mut w = Writer::new(declaration, WriteOptions::default()).unwrap();
    let mut edges: Vec<(i64, usize)> = [CLK, DAT]
        .iter()
        .enumerate()
        .flat_map(|(c, at)| at.iter().map(move |&t| (t, c)))
        .collect();
    edges.sort();
    for (t, c) in edges {
        w.edge(c, t).unwrap();
    }
    let mut out = w.take_output();
    out.extend(w.finish(END, &[END; 2], Finish::default()).unwrap().tail);
    out
}

/// The bursts over `window`, CLK's row over DAT's, with cursors, through a gate.
fn open(window: Range<i64>) -> (Harness<'static, Host>, Opens) {
    let state = ViewState {
        window: Window::At(window),
        ..ViewState::default()
    };
    let (mut h, gate) = showing(bursts(), state, false);
    let host = h.state_mut();
    (host.trace, host.flags, host.lanes) = (None, vec![], vec![0, 1]);
    host.cursors = Some(Cursors::default());
    wait(&mut h);
    (h, Opens(gate))
}

fn ticks(h: &Harness<'_, Host>) -> [Option<i64>; 2] {
    h.state().cursors.as_ref().expect("cursors").ticks()
}

/// The channel each cursor was put on an edge of.
fn on_channels(h: &Harness<'_, Host>) -> [Option<usize>; 2] {
    h.state().cursors.as_ref().unwrap().channels()
}

fn window(h: &Harness<'_, Host>) -> Range<i64> {
    match h.state().state.window.clone() {
        Window::At(w) => w,
        w => panic!("a window of its own, not {w:?}"),
    }
}

/// Where `tick` lies on lane `lane`'s middle.
fn on(h: &Harness<'_, Host>, tick: i64, lane: usize) -> Pos2 {
    let s = drawn(h);
    let (r, w) = (s.layout.lanes[lane], s.window);
    let share = (tick - w.start) as f64 / (w.end - w.start) as f64;
    egui::pos2(
        s.layout.plot.left() + share as f32 * s.layout.plot.width(),
        r.center().y,
    )
}

/// The middle of the flag that says `word`.
fn flag(h: &Harness<'_, Host>, word: &str) -> Pos2 {
    let (_, r) = (texts(h).into_iter().find(|(t, _)| t == word)).expect("a flag");
    r.center()
}

fn click(h: &mut Harness<'_, Host>, p: Pos2) {
    h.event(Event::PointerMoved(p));
    h.run_steps(30);
    button(h, p, true);
    button(h, p, false);
    rest(h);
}

/// Steps until no edge search is on its way.
fn rest(h: &mut Harness<'_, Host>) {
    h.step();
    stepped(h, "the edge searches", |h| {
        h.state().cursors.as_ref().unwrap().idle()
    });
    h.run_steps(2);
}

fn pull(h: &mut Harness<'_, Host>, from: Pos2, to: Pos2) {
    drag(h, from, to - from, 8);
    rest(h);
}

fn typed(h: &mut Harness<'_, Host>, text: &str) {
    h.event(Event::Text(text.into()));
    h.step();
}

fn focus_plot(h: &mut Harness<'_, Host>) {
    h.get_by_label_contains("Plot.").focus();
    h.run_steps(2);
}

fn at(h: &mut Harness<'_, Host>, a: Option<i64>, b: Option<i64>) {
    stepped(h, &format!("cursors at {a:?} and {b:?}"), |h| {
        ticks(h) == [a, b]
    });
    h.run_steps(2);
}

fn says(h: &Harness<'_, Host>, words: &str) -> bool {
    texts(h).iter().any(|(t, _)| t == words)
}

#[track_caller]
fn said(h: &mut Harness<'_, Host>, words: &str) {
    stepped(h, words, |h| says(h, words));
}

/// About a tick a point, so an edge a few points off is another tick.
const WIDE: Range<i64> = 900..1900;

#[test]
fn a_cursor_dragged_by_its_line_snaps_to_the_row_under_the_pointer_and_pans_nothing() {
    let (mut h, _opens) = open(WIDE);
    for t in [1010, 1020] {
        let p = on(&h, t, 0);
        click(&mut h, p);
    }
    assert_eq!(ticks(&h), [Some(1010), Some(1020)]);
    // A's line, held 2 points beside it, onto DAT's row 3 points off its edge: past B.
    let (a, dat) = (on(&h, 1010, 0), on(&h, 1200, 1));
    pull(&mut h, a - vec2(2.0, 0.0), dat + vec2(1.0, 0.0));
    assert_eq!(ticks(&h), [Some(1200), Some(1020)]);
    assert_eq!(on_channels(&h), [Some(1), Some(0)]);
    // CLK has no edge there: it goes where it is put.
    let clk = on(&h, 1200, 0);
    pull(&mut h, dat, clk + vec2(4.0, 0.0));
    let free = ticks(&h)[0].unwrap();
    assert!((1201..1207).contains(&free), "{free}");
    assert_eq!(on_channels(&h), [None, Some(0)], "on no edge");
    // Past the plot's edge it stays inside, and the response says it moved.
    h.state_mut().changed = false;
    let b = on(&h, 1020, 0);
    pull(&mut h, b, egui::pos2(2.0, b.y));
    assert_eq!(ticks(&h), [Some(free), Some(WIDE.start)]);
    assert!(h.state().changed);
    assert_eq!(window(&h), WIDE);
}

/// Held by its flag, 6 points from its line, a cursor snaps to CLK's edge though the flag is over
/// every row, and keeps its distance from the pointer; dragged down onto DAT's row, to DAT's.
#[test]
fn a_cursor_dragged_by_its_flag_snaps_to_any_rows_edge() {
    let (mut h, _opens) = open(WIDE);
    h.state_mut().cursors.as_mut().unwrap().place_at(1500);
    h.step();
    let held = flag(&h, "A") + vec2(6.0, 0.0);
    let layout = drawn(&h).layout;
    assert!(layout.strip.unwrap().contains(held) && !layout.rows().contains(held));
    let by = |h: &Harness<'_, Host>, tick: i64| on(h, tick, 0).x - on(h, 1500, 0).x;
    let to = held + vec2(by(&h, 997), 0.0);
    pull(&mut h, held, to);
    assert_eq!(ticks(&h), [Some(1000), None]);
    // Down onto DAT's row, 6 ticks past CLK's edge at 1030 and out of reach of DAT's at 1025.
    let past = by(&h, 1036) - by(&h, 1000);
    let held = flag(&h, "A") + vec2(6.0, 0.0);
    let down = egui::pos2(held.x + past, on(&h, 1036, 1).y);
    pull(&mut h, held, down);
    assert_eq!(on_channels(&h), [None, None], "{:?}", ticks(&h));
}

/// Where the two would meet A's flag gives way to B's, neither covers the other, and each takes its
/// own cursor; at the plot's end both stay inside the graph.
#[test]
fn two_flags_that_would_meet_stand_side_by_side() {
    let (mut h, _opens) = open(WIDE);
    for (a, b) in [(1500, 1503), (WIDE.end - 2, WIDE.end)] {
        let cursors = h.state_mut().cursors.as_mut().unwrap();
        cursors.clear();
        cursors.place_at(a);
        cursors.place_at(b);
        h.step();
        let drawn_as = |h: &Harness<'_, Host>, word: &str| {
            let p = flag(h, word);
            let clip = drawn(h).layout.rows();
            let clip = Rect::from_min_max(drawn(h).layout.strip.unwrap().min, clip.max);
            (rects_of(h, clip, palette().ink).into_iter())
                .find(|r| r.contains(p))
                .expect("a flag's ground")
        };
        let (left, right) = (drawn_as(&h, "A"), drawn_as(&h, "B"));
        assert!(left.right() < right.left(), "{left:?} {right:?}");
        assert!(right.right() <= drawn(&h).layout.rect.right(), "{right:?}");
        let to = left.center() - vec2(200.0, 0.0);
        pull(&mut h, left.center(), to);
        assert_eq!(ticks(&h)[1], Some(b), "A's flag took B");
        assert!(ticks(&h)[0].unwrap() < a - 100, "{:?}", ticks(&h));
    }
}

#[test]
fn b_is_taken_where_both_are_at_one_tick_and_shift_sets_both_anew_from_a_cursor() {
    let (mut h, _opens) = open(WIDE);
    let host = h.state_mut().cursors.as_mut().unwrap();
    host.place_at(1500);
    host.place_at(1500);
    h.step();
    let (from, to) = (on(&h, 1500, 0), on(&h, 1700, 0));
    pull(&mut h, from, to);
    let [a, b] = ticks(&h);
    assert_eq!(a, Some(1500));
    assert!((1698..=1702).contains(&b.unwrap()), "{b:?}");
    super::stretch::shift_drag(&mut h, to, from - to);
    rest(&mut h);
    let [a, b] = ticks(&h).map(Option::unwrap);
    assert!(
        (1698..=1702).contains(&a) && (1498..=1502).contains(&b),
        "{a} {b}"
    );
}

/// A drag that sets both puts each on an edge near it, of the row it is on, or along the axis of
/// any, and on no other cursor's place; and each lands there where it was let go before the edge
/// was found.
#[test]
fn a_drag_that_sets_both_puts_each_on_an_edge() {
    let (mut h, _opens) = open(WIDE);
    let set = |h: &mut Harness<'_, Host>, from: Pos2, to: Pos2| {
        super::stretch::shift_drag(h, from, to - from);
        rest(h);
        ticks(h).map(Option::unwrap)
    };
    let off = |p: Pos2, x: f32| p + vec2(x, 0.0);
    let along = |h: &Harness<'_, Host>, tick: i64| {
        let axis = drawn(h).layout.axis;
        egui::pos2(on(h, tick, 0).x, axis.center().y)
    };
    let (from, to) = (off(on(&h, 1000, 0), -3.0), off(on(&h, 1020, 0), 3.0));
    assert_eq!(set(&mut h, from, to), [1000, 1020], "CLK's edges");
    assert_eq!(on_channels(&h), [Some(0), Some(0)]);
    let (from, to) = (off(along(&h, 1010), -2.0), off(along(&h, 1200), 4.0));
    assert_eq!(set(&mut h, from, to), [1010, 1200], "CLK's and DAT's");
    assert_eq!(on_channels(&h), [Some(0), Some(1)]);
    // Right to left, DAT's edge being none of CLK's row.
    let (from, to) = (on(&h, 1200, 0), on(&h, 1100, 0));
    let [a, b] = set(&mut h, off(from, 3.0), to);
    assert!((1202..=1204).contains(&a), "{a}");
    assert!((1099..=1101).contains(&b), "{b}");
    assert_eq!(on_channels(&h), [None, None]);
    // Both by one edge: the one that goes with the pointer goes on with it.
    let edge = on(&h, 1200, 1);
    let [a, b] = set(&mut h, off(edge, -4.0), off(edge, 5.0));
    assert_eq!(a, 1200);
    assert!((1204..=1206).contains(&b), "{b}");
}

/// Escape, a second finger, or the pointer come back to where the press was put back the cursors
/// there were, with the channels whose edges they were on; and the window stays.
#[test]
fn a_drag_that_sets_both_puts_back_what_there_was() {
    let (mut h, _opens) = open(WIDE);
    let (a, b) = (on(&h, 1010, 0), on(&h, 1200, 1));
    click(&mut h, a);
    click(&mut h, b);
    let was = (ticks(&h), on_channels(&h));
    assert_eq!(was, ([Some(1010), Some(1200)], [Some(0), Some(1)]));
    let shift = |h: &mut Harness<'_, Host>, on: bool| {
        let held = if on {
            Modifiers::SHIFT
        } else {
            Modifiers::NONE
        };
        h.event(Event::ModifiersChanged(held));
    };
    let from = on(&h, 1500, 0);
    let there = |h: &Harness<'_, Host>| (ticks(h), on_channels(h));

    shift(&mut h, true);
    drag_with(&mut h, from, vec2(200.0, 0.0), 8, |h| {
        assert_ne!(there(h).0, was.0, "it sets them");
        h.key_press(Key::Escape);
        h.run_steps(2);
        assert_eq!(there(h), was, "Escape");
    });
    rest(&mut h);
    assert_eq!(there(&h), was, "and as the button is let go");

    drag_with(&mut h, from, vec2(200.0, 0.0), 8, |h| {
        assert_ne!(there(h).0, was.0);
        for x in [150.0, 80.0, 3.0] {
            h.event(Event::PointerMoved(from + vec2(x, 0.0)));
            h.step();
        }
        button(h, from + vec2(3.0, 0.0), false);
    });
    rest(&mut h);
    assert_eq!(there(&h), was, "back about where it began");
    assert_eq!(window(&h), WIDE);

    let touch = |h: &mut Harness<'_, Host>, id: u64, pos: Pos2, phase| {
        h.event(Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(id),
            phase,
            pos,
            force: None,
        });
    };
    touch(&mut h, 1, from, egui::TouchPhase::Start);
    h.event(Event::PointerMoved(from));
    button(&mut h, from, true);
    for x in [40.0, 90.0, 140.0] {
        touch(&mut h, 1, from + vec2(x, 0.0), egui::TouchPhase::Move);
        h.event(Event::PointerMoved(from + vec2(x, 0.0)));
        h.step();
    }
    assert_ne!(there(&h).0, was.0);
    touch(&mut h, 2, from - vec2(50.0, 0.0), egui::TouchPhase::Start);
    h.run_steps(3);
    assert_eq!(there(&h), was, "a second finger");
    // What the two do from then on is the plot's.
    for x in [160.0, 200.0, 240.0] {
        touch(&mut h, 1, from + vec2(x, 0.0), egui::TouchPhase::Move);
        h.event(Event::PointerMoved(from + vec2(x, 0.0)));
        h.step();
    }
    assert_eq!(there(&h), was);
    assert_ne!(window(&h), WIDE, "it pans and zooms");
}

#[test]
fn the_pointer_resizes_over_a_cursor_and_nowhere_else() {
    let (mut h, _opens) = open(WIDE);
    h.state_mut().cursors.as_mut().unwrap().place_at(1500);
    h.step();
    let icon = |h: &mut Harness<'_, Host>, p: Pos2| {
        h.event(Event::PointerMoved(p));
        h.run_steps(2);
        h.output().platform_output.cursor_icon
    };
    let line = on(&h, 1500, 0);
    let on_flag = flag(&h, "A");
    assert_eq!(
        icon(&mut h, line + vec2(3.5, 0.0)),
        CursorIcon::ResizeHorizontal
    );
    assert_eq!(icon(&mut h, on_flag), CursorIcon::ResizeHorizontal);
    assert_ne!(
        icon(&mut h, line + vec2(5.0, 0.0)),
        CursorIcon::ResizeHorizontal
    );
    // A drag beside it pans.
    pull(&mut h, line + vec2(20.0, 0.0), line + vec2(80.0, 0.0));
    assert_eq!(ticks(&h)[0], Some(1500));
    assert!(window(&h).start < WIDE.start);
}

/// A press held still on a cursor moves it nowhere, though an edge lies within reach.
#[test]
fn a_press_held_still_on_a_cursor_leaves_it() {
    let (mut h, _opens) = open(WIDE);
    h.state_mut().cursors.as_mut().unwrap().place_at(1203);
    h.step();
    let p = on(&h, 1203, 1) + vec2(1.0, 0.0);
    drag_with(&mut h, p, vec2(0.0, 0.0), 1, |h| {
        h.run_steps(60);
        assert!(h.state().cursors.as_ref().unwrap().dragged().is_some());
    });
    rest(&mut h);
    assert_eq!(ticks(&h), [Some(1203), None]);
}

/// Escape puts back a cursor being dragged and keeps the focus on the plot, and the button let go
/// after it changes nothing. The next Escape clears.
#[test]
fn escape_puts_a_dragged_cursor_back() {
    let (mut h, _opens) = open(980..1040);
    let a = on(&h, 1010, 0);
    click(&mut h, a);
    let to = on(&h, 1030, 0);
    drag_with(&mut h, a, to - a, 8, |h| {
        stepped(h, "the edge dragged to", |h| ticks(h)[0] == Some(1030));
        h.key_press(Key::Escape);
        h.run_steps(2);
        assert_eq!(ticks(h), [Some(1010), None]);
        assert_eq!(on_channels(h), [Some(0), None]);
    });
    rest(&mut h);
    assert_eq!(ticks(&h), [Some(1010), None]);
    assert_eq!(window(&h), 980..1040);
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert_eq!(ticks(&h), [None, None]);
}

/// The span between the cursors is as the drag found it until the release, though they move, and
/// the last place asked for wins over answers held up on the way.
#[test]
fn the_span_waits_for_the_release_and_the_last_place_wins() {
    let (mut h, opens) = open(WIDE);
    let host = h.state_mut().cursors.as_mut().unwrap();
    host.place_at(1010);
    host.place_at(1500);
    h.run_steps(2);
    let span = |h: &Harness<'_, Host>| h.state().shown.as_ref().unwrap().cursor_span.clone();
    assert_eq!(span(&h), Some(1010..1500));
    let (b, by) = (on(&h, 1500, 1), on(&h, 1200, 1));
    let gate = Arc::clone(&opens.0);
    gate.close();
    drag_with(&mut h, b, by - b + vec2(3.0, 0.0), 8, |h| {
        let at = ticks(h)[1].unwrap();
        assert!((1201..1206).contains(&at), "it follows the pointer: {at}");
        assert_eq!(span(h), Some(1010..1500));
        gate.open();
        stepped(h, "the last place's edge", |h| ticks(h)[1] == Some(1200));
        assert_eq!(span(h), Some(1010..1500));
    });
    rest(&mut h);
    assert_eq!(ticks(&h), [Some(1010), Some(1200)]);
    assert_eq!(span(&h), Some(1010..1200));
}

#[test]
fn a_finger_takes_a_cursor_by_its_flag_and_pans_by_its_line() {
    let (mut h, _opens) = open(WIDE);
    h.state_mut().cursors.as_mut().unwrap().place_at(1500);
    h.step();
    let swipe = |h: &mut Harness<'_, Host>, from: Pos2, by: f32| {
        let touch = |h: &mut Harness<'_, Host>, pos: Pos2, phase| {
            h.event(Event::Touch {
                device_id: egui::TouchDeviceId(1),
                id: egui::TouchId(1),
                phase,
                pos,
                force: None,
            });
        };
        touch(h, from, egui::TouchPhase::Start);
        h.event(Event::PointerMoved(from));
        button(h, from, true);
        for i in 1..=8 {
            let p = from + vec2(by * i as f32 / 8.0, 0.0);
            touch(h, p, egui::TouchPhase::Move);
            h.event(Event::PointerMoved(p));
            h.step();
        }
        let to = from + vec2(by, 0.0);
        touch(h, to, egui::TouchPhase::End);
        button(h, to, false);
        h.event(Event::PointerGone);
        rest(h);
    };
    let line = on(&h, 1500, 1);
    swipe(&mut h, line, 100.0);
    assert_eq!(ticks(&h)[0], Some(1500));
    let panned = window(&h);
    assert!(panned.start < WIDE.start, "{panned:?}");
    let beside = flag(&h, "A") + vec2(18.0, 0.0);
    swipe(&mut h, beside, 100.0);
    assert!(ticks(&h)[0].unwrap() > 1550, "{:?}", ticks(&h));
    assert_eq!(window(&h), panned);
}

#[test]
fn the_step_keys_go_from_edge_to_edge_and_the_window_goes_along() {
    let (mut h, _opens) = open(980..1040);
    focus_plot(&mut h);
    // With none placed, from the middle, 1010, along the first row.
    typed(&mut h, ".");
    at(&mut h, Some(1020), None);
    assert!(says(&h, "Along CLK"));
    // B starts from A.
    typed(&mut h, ">");
    at(&mut h, Some(1020), Some(1030));
    typed(&mut h, ",");
    at(&mut h, Some(1010), Some(1030));
    assert_eq!(window(&h), 980..1040, "nothing pans to an edge in view");
    // Two presses in one frame each take a step, and the window goes along past its end.
    h.event(Event::Text(">".into()));
    typed(&mut h, ">");
    at(&mut h, Some(1010), Some(5_000_010));
    let w = window(&h);
    assert!(w.contains(&5_000_010) && w.end - w.start == 60, "{w:?}");
    typed(&mut h, "<");
    at(&mut h, Some(1010), Some(5_000_000));
    // A is out of view, so it steps from the middle, which the first of the two put at 5,000,000.
    typed(&mut h, ".");
    at(&mut h, Some(5_000_010), Some(5_000_000));
    // From a row's lower edge, along that row, and on along it.
    h.get_by_label_contains("Height of DAT").focus();
    h.run_steps(2);
    typed(&mut h, ",");
    at(&mut h, Some(5_000_007), Some(5_000_000));
    said(&mut h, "Along DAT");
    focus_plot(&mut h);
    typed(&mut h, ".");
    said(&mut h, "No edge of DAT after this");
    assert_eq!(ticks(&h)[0], Some(5_000_007));
    // And along the row of the last click.
    let p = on(&h, 5_000_010, 0);
    click(&mut h, p);
    typed(&mut h, ".");
    at(&mut h, Some(5_000_020), None);
}

/// A step goes along the row last clicked, or that a cursor was let go on, though near no edge.
#[test]
fn a_click_or_a_drag_near_no_edge_sets_the_row_the_steps_go_along() {
    let (mut h, _opens) = open(980..1040);
    let p = on(&h, 1015, 1);
    click(&mut h, p);
    let placed = ticks(&h)[0].unwrap();
    assert!((1014..=1016).contains(&placed), "{placed}");
    typed(&mut h, ".");
    at(&mut h, Some(1025), None);
    said(&mut h, "Along DAT");
    let (from, to) = (on(&h, 1025, 1), on(&h, 1005, 0));
    pull(&mut h, from, to);
    let left = ticks(&h)[0].unwrap();
    assert!((1004..=1006).contains(&left), "{left}");
    typed(&mut h, ".");
    at(&mut h, Some(1010), None);
    said(&mut h, "Along CLK");
}

/// With `Graph::cursor_clicks` off, a click on a lane, a trace or an edge leaves A and B as they
/// are, set or not, and a drag along the axis, a flag and the keys place them as ever.
#[test]
fn with_its_clicks_off_only_a_drag_or_a_key_places_a_cursor() {
    let (mut h, _opens) = open(980..1040);
    h.state_mut().cursor_clicks = false;
    h.run_steps(2);
    let (edge, between) = (on(&h, 1010, 0), on(&h, 1015, 1));
    for p in [edge, between] {
        click(&mut h, p);
        assert_eq!(ticks(&h), [None, None], "a click with none set");
    }
    set_stretch(&mut h, 1000..1030);
    for p in [edge, between] {
        click(&mut h, p);
        assert_eq!(ticks(&h), [Some(1000), Some(1030)], "a click with both set");
    }
    // The flag, by its middle, and a drag along the axis from a time to another.
    let (from, to) = (flag(&h, "B"), on(&h, 1020, 0));
    pull(&mut h, from, to);
    assert_eq!(ticks(&h), [Some(1000), Some(1020)], "the flag");
    let axis = drawn(&h).layout.axis.center().y;
    let along = |p: Pos2| egui::pos2(p.x, axis);
    let (from, to) = (along(on(&h, 1005, 0)), along(on(&h, 1025, 0)));
    pull(&mut h, from, to);
    let [Some(a), Some(b)] = ticks(&h) else {
        panic!("{:?}", ticks(&h));
    };
    assert!(
        (1004..=1006).contains(&a) && (1024..=1026).contains(&b),
        "{a} {b}"
    );
    h.state_mut().cursors.as_mut().unwrap().clear();
    focus_plot(&mut h);
    h.key_press(Key::Enter);
    at(&mut h, Some(1010), None);
}

#[test]
fn eight_steps_wait_at_most_and_escape_or_another_recording_drops_them() {
    let (mut h, opens) = open(980..1040);
    focus_plot(&mut h);
    let gate = Arc::clone(&opens.0);
    h.state_mut().cursors.as_mut().unwrap().place_at(1000);
    gate.close();
    // Ten back and forth: were all taken it would end where it began.
    for _ in 0..5 {
        typed(&mut h, ".");
    }
    for _ in 0..5 {
        typed(&mut h, ",");
    }
    gate.open();
    rest(&mut h);
    // Five on, to 5,000,010, and three back.
    assert_eq!(ticks(&h), [Some(1020), None]);
    gate.close();
    for _ in 0..3 {
        typed(&mut h, ".");
    }
    let viewer = gated(&h.ctx, bursts(), &Arc::default(), true);
    let _old = h.state_mut().viewer.replace(viewer);
    gate.open();
    rest(&mut h);
    assert_eq!(ticks(&h), [Some(1020), None], "another recording");
    let gate = Arc::new(Gate::default());
    let _opens = Opens(Arc::clone(&gate));
    h.state_mut().viewer = Some(gated(&h.ctx, bursts(), &gate, false));
    wait(&mut h);
    gate.close();
    for _ in 0..3 {
        typed(&mut h, ".");
    }
    h.key_press(Key::Escape);
    h.step();
    gate.open();
    rest(&mut h);
    assert_eq!(ticks(&h), [None, None], "Escape");
}

#[test]
fn a_graph_of_no_digital_row_says_so() {
    let (mut h, _gate) = showing(fixture().write(), ViewState::default(), true);
    let host = h.state_mut();
    (host.flags, host.lanes) = (vec![], Vec::new());
    host.cursors = Some(Cursors::default());
    wait(&mut h);
    focus_plot(&mut h);
    typed(&mut h, ".");
    said(&mut h, "No digital channel to step along");
    assert_eq!(ticks(&h), [None, None]);
}

/// A tick put in view by the host pans only where it is outside the window, to its middle.
#[test]
fn a_tick_is_brought_into_the_windows_middle_only_from_outside_it() {
    let (mut h, _opens) = open(980..1040);
    let show = |h: &mut Harness<'_, Host>, t| {
        h.state_mut().cursors.as_mut().unwrap().bring_into_view(t);
        h.run_steps(2);
    };
    show(&mut h, 1039);
    assert_eq!(window(&h), 980..1040);
    show(&mut h, 2_000_000);
    assert_eq!(window(&h), 1_999_970..2_000_030);
}
