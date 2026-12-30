//! What stands beside the cursors' flags (`Graph::cursor_tools`): which of it there is, where it
//! has room, and what a press, a key or the menu of it all does.

use egui::accesskit::{Role, Toggled};
use egui::{Event, Key, pos2, vec2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};

use super::overview::clocks;
use super::*;
use crate::{CursorTool, CursorTools, Cursors, ShapeChange, ShapeState, Window, WrittenNote};

const MEASURE: &str = "What each channel does from A to B";
const AT_A: &str = "What each channel reads at A";
const PAIRS: &str = "Every pair of edges like these two";
const SAVE: &str = "Save A to B as a recording…";
const KEEP: &str = "Keep only A to B of every channel";
const PUT_BACK: &str = "Put back what each channel kept";
const CLEAR: &str = "Take A and B away";
const CLEAR_A: &str = "Take A away";

const SHOWN: Range<i64> = 2 * SECOND..4 * SECOND;

fn all() -> CursorTools {
    CursorTools {
        measure: Some(false),
        pairs: Some(false),
        save: Some(Ok(())),
    }
}

/// Two digital rows over `SHOWN` with every tool, and the cursors at `at`.
fn beside(at: &[i64]) -> Harness<'static, Host> {
    let mut h = clocks(SHOWN);
    h.state_mut().tools = Some(all());
    place(&mut h, at);
    h
}

fn place(h: &mut Harness<'_, Host>, at: &[i64]) {
    let cursors = h.state_mut().cursors.as_mut().unwrap();
    cursors.clear();
    at.iter().for_each(|&t| cursors.place_at(t));
    h.run_steps(2);
}

fn ticks(h: &Harness<'_, Host>) -> [Option<i64>; 2] {
    h.state().cursors.as_ref().unwrap().ticks()
}

/// The buttons drawn beside the flags, from the left, each with what it is called.
fn buttons(h: &Harness<'_, Host>) -> Vec<(String, Rect)> {
    let across = drawn(h).layout.overview.unwrap().x_range();
    let lane = drawn(h).layout.strip.unwrap();
    let mut all: Vec<(String, Rect)> = (h.query_all_by_role(Role::Button))
        .filter(|n| {
            lane.y_range().contains(n.rect().center().y) && across.contains(n.rect().left())
        })
        .map(|n| (n.accesskit_node().label().unwrap_or_default(), n.rect()))
        .filter(|(name, _)| !name.starts_with("Cursor "))
        .collect();
    all.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
    all
}

fn names(h: &Harness<'_, Host>) -> Vec<String> {
    buttons(h).into_iter().map(|(name, _)| name).collect()
}

/// The flags, and the length between them, from the left.
fn said(h: &Harness<'_, Host>) -> (Vec<Rect>, Option<Rect>) {
    let mut flags: Vec<Rect> = (texts(h).into_iter())
        .filter(|(t, _)| t.starts_with("A ") || t.starts_with("B "))
        .filter(|(t, _)| t.ends_with('s'))
        .map(|(_, r)| r)
        .collect();
    flags.sort_by(|a, b| a.left().total_cmp(&b.left()));
    let length = texts(h).into_iter().find(|(t, _)| t.starts_with('Δ'));
    (flags, length.map(|(_, r)| r))
}

fn words(h: &Harness<'_, Host>) -> bool {
    ["Measure", "Every pair"]
        .iter()
        .all(|w| texts(h).iter().any(|(t, _)| t == w))
}

fn press(h: &mut Harness<'_, Host>, name: &str) {
    h.get_by_label(name).click();
    h.run_steps(3);
}

/// The length, Measure, Every pair, the scissors and the cross, in that order, between the flags;
/// with less room there their marks alone, or the first of the two that has the room beside both
/// flags; then the length with one mark for them all, and that mark alone. Nothing covers a flag or
/// leaves the lane.
#[test]
fn they_show_as_much_as_there_is_room_for() {
    let mut h = beside(&[]);
    // The graph's width; A's place in the lane and how far B is from it, in points; whether the
    // length and the words show, how many buttons do, and whether they stand between the flags.
    let cases = [
        (1100.0, 80.0, 700.0, (true, true, 4), true),
        (1100.0, 80.0, 380.0, (true, true, 4), true),
        (1100.0, 80.0, 330.0, (true, true, 4), false),
        (1100.0, 250.0, 250.0, (true, false, 4), true),
        (1100.0, 460.0, 330.0, (true, true, 4), false),
        (700.0, 100.0, 200.0, (true, false, 1), true),
        (700.0, 240.0, 100.0, (true, false, 1), false),
        (640.0, 170.0, 60.0, (false, false, 1), true),
        (700.0, 350.0, 10.0, (true, false, 4), false),
    ];
    let mut seen = Vec::new();
    for (wide, from, apart, _, _) in cases {
        h.set_size(vec2(wide, 700.0));
        h.run_steps(2);
        let lane = drawn(&h).layout.overview.unwrap();
        let per = (SHOWN.end - SHOWN.start) as f64 / f64::from(lane.width());
        let a = SHOWN.start + (from * per) as i64;
        place(&mut h, &[a, a + (apart * per) as i64]);
        let (flags, length) = said(&h);
        let buttons = buttons(&h);
        let first = length.map_or(buttons[0].1, |l| l.expand2(vec2(6.0, 0.0)));
        let whole = buttons.iter().fold(first, |all, (_, r)| all | *r);
        let between = flags[0].right() < whole.left() && whole.right() < flags[1].left();
        let form = (length.is_some(), words(&h), buttons.len());
        seen.push((wide, from, apart, form, between));
        if buttons.len() == 4 {
            assert_eq!(names(&h), [MEASURE, PAIRS, SAVE, CLEAR]);
        }
        assert!(first.right() <= buttons[0].1.right(), "the length is first");
        assert!(whole.left() >= lane.left() && whole.right() <= lane.right());
        for f in flags {
            let clear = !f.expand(5.9).intersects(whole);
            assert!(clear, "{from} {apart}: {f:?} {whole:?}");
        }
        for pair in buttons.windows(2) {
            assert_eq!(pair[0].1.right() + 1.0, pair[1].1.left());
        }
    }
    assert_eq!(seen, cases);
}

/// Where the two flags fill the lane, the one mark for them all stands left of it, in the names'
/// column, past the buttons there.
#[test]
fn where_the_flags_fill_the_lane_one_mark_stands_with_the_names() {
    let mut h = beside(&[]);
    h.state_mut().column = true;
    h.set_size(vec2(355.0, 700.0));
    h.run_steps(2);
    place(&mut h, &[5 * SECOND / 2, 7 * SECOND / 2]);
    let layout = drawn(&h).layout;
    let lane = layout.overview.unwrap();
    let (flags, length) = said(&h);
    let left = lane.width() - flags.iter().map(|f| f.width()).sum::<f32>();
    assert!(left < 46.0 && length.is_none(), "{left} {length:?}");
    let mark = h.get_by_label_contains("A to B, 1").rect();
    assert!(mark.right() < lane.left(), "{mark:?} {lane:?}");
    assert!(mark.left() > h.get_by_label("Show the whole capture").rect().right());
    h.get_by_label_contains("A to B, 1").click();
    h.run_steps(3);
    h.get_by_label_contains(MEASURE).click();
    h.run_steps(3);
    assert_eq!(h.state().pressed, [CursorTool::Measure]);
}

/// The room a host keeps for itself in the corner stays its own: that mark stands left of it, and
/// not at all where the buttons leave it none.
#[test]
fn that_mark_keeps_out_of_what_the_host_draws_in() {
    let mut h = beside(&[]);
    h.set_size(vec2(355.0, 700.0));
    h.run_steps(2);
    place(&mut h, &[5 * SECOND / 2, 7 * SECOND / 2]);
    let at = |h: &Harness<'_, Host>| {
        (h.query_by_label_contains("A to B, 1")).map(|n| n.rect().x_range())
    };
    // Eight points are free at the end whatever the host has there.
    let free = at(&h).expect("the mark").max;
    for (keeps, end) in [(8.0, free), (9.0, free - 1.0)] {
        h.state_mut().over.as_mut().unwrap().keeps = keeps;
        h.run_steps(2);
        assert_eq!(at(&h).map(|x| x.max), Some(end));
    }
    h.state_mut().over.as_mut().unwrap().keeps = 60.0;
    h.run_steps(2);
    assert_eq!(at(&h), None);
}

/// Beside one cursor there are Measure and the cross alone, and no length; where the host gave no
/// tools, or draws a picture, the length alone; and with no cursor nothing. Every pair needs a
/// digital row, and the scissors something for them to do.
#[test]
fn what_there_is_goes_by_the_cursors_and_the_host() {
    let mut h = beside(&[3 * SECOND]);
    assert_eq!(names(&h), [AT_A, CLEAR_A]);
    assert_eq!(said(&h).1, None);
    place(&mut h, &[]);
    assert_eq!(names(&h), [""; 0]);
    let two = [5 * SECOND / 2, 7 * SECOND / 2];
    place(&mut h, &two);
    assert_eq!(names(&h), [MEASURE, PAIRS, SAVE, CLEAR]);
    // At one tick there is no stretch.
    place(&mut h, &[3 * SECOND; 2]);
    assert_eq!(names(&h), [AT_A, CLEAR]);
    place(&mut h, &two);
    h.state_mut().grips = false;
    h.run_steps(2);
    assert_eq!(names(&h), [""; 0]);
    assert!(said(&h).1.is_some(), "a picture has the length");
    h.state_mut().grips = true;
    h.state_mut().tools = Some(CursorTools::default());
    h.run_steps(2);
    assert_eq!(names(&h), [CLEAR]);
    h.state_mut().tools = None;
    h.run_steps(2);
    assert_eq!(names(&h), [""; 0]);
    assert!(said(&h).1.is_some());

    let (mut h, _gate) = showing(fixture().write(), ViewState::default(), true);
    let host = h.state_mut();
    (host.over, host.cursors) = (Some(Over::default()), Some(Cursors::default()));
    (host.tools, host.lanes, host.flags) = (Some(all()), vec![], vec![]);
    wait(&mut h);
    place(&mut h, &[5 * SECOND, 15 * SECOND]);
    assert_eq!(names(&h), [MEASURE, SAVE, CLEAR], "no digital row");
}

/// A press, M or E says which to the host, once; what the host has in sight stands pressed. No key
/// is taken where there is nothing for it to do, or from a field.
#[test]
fn a_press_or_its_key_is_the_hosts_to_do() {
    let mut h = beside(&[5 * SECOND / 2, 7 * SECOND / 2]);
    let pressed = |h: &mut Harness<'_, Host>| std::mem::take(&mut h.state_mut().pressed);
    for (name, tool) in [
        (MEASURE, CursorTool::Measure),
        (PAIRS, CursorTool::Pairs),
        (SAVE, CursorTool::Save),
    ] {
        press(&mut h, name);
        assert_eq!(pressed(&mut h), [tool]);
    }
    let key = |h: &mut Harness<'_, Host>, key| {
        h.key_press(key);
        h.run_steps(3);
        pressed(h)
    };
    assert_eq!(key(&mut h, Key::M), [CursorTool::Measure]);
    assert_eq!(key(&mut h, Key::E), [CursorTool::Pairs]);
    let on = |h: &Harness<'_, Host>, name: &str| {
        h.get_by_label(name).accesskit_node().toggled() == Some(Toggled::True)
    };
    assert!(!on(&h, MEASURE));
    h.state_mut().tools = Some(CursorTools {
        measure: Some(true),
        save: Some(Err("not now")),
        ..all()
    });
    h.run_steps(2);
    assert!(on(&h, MEASURE) && !on(&h, PAIRS));
    press(&mut h, SAVE);
    assert_eq!(pressed(&mut h), [], "off");

    // A's time is being typed.
    let a = said(&h).0[0].center();
    h.event(Event::PointerMoved(a));
    h.step();
    button(&mut h, a, true);
    button(&mut h, a, false);
    h.run_steps(3);
    assert!(h.ctx.text_edit_focused());
    assert_eq!(key(&mut h, Key::M), []);
    h.key_press(Key::Escape);
    h.run_steps(3);
    place(&mut h, &[3 * SECOND]);
    assert_eq!(key(&mut h, Key::E), [], "no stretch");
    assert_eq!(key(&mut h, Key::M), [CursorTool::Measure]);
    place(&mut h, &[]);
    assert_eq!(key(&mut h, Key::M), [], "no cursor");
}

/// The cross takes the cursors away and gives the plot the focus. While a note is written they are
/// its ends: the host is told the reader wants to leave it, and they stay.
#[test]
fn the_cross_takes_the_cursors_away_but_not_a_notes_ends() {
    let mut h = beside(&[5 * SECOND / 2, 7 * SECOND / 2]);
    h.state_mut().written = Some(WrittenNote {
        annotation: Some(escapement_tickwave_format::annotations::Annotation {
            id: String::new(),
            source: None,
            target: None,
            start: 5 * SECOND / 2,
            end: Some(7 * SECOND / 2),
            channels: vec![],
            label: None,
            kind: None,
            text: None,
            paint: None,
            measure: None,
            values: None,
        }),
        instead: vec![],
        changes: None,
        role: None,
    });
    h.run_steps(2);
    let was = ticks(&h);
    h.get_by_label(CLEAR).click();
    let mut left = 0;
    for _ in 0..4 {
        h.step();
        left += usize::from(drawn(&h).escaped);
    }
    assert_eq!((left, ticks(&h)), (1, was));
    h.state_mut().written = None;
    h.run_steps(2);
    h.state_mut().changed = false;
    h.get_by_label(CLEAR).focus();
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(ticks(&h), [None, None]);
    assert!(h.state().changed);
    assert_eq!(names(&h), [""; 0]);
    assert!(h.get_by_label_contains("Plot.").is_focused());
}

/// Where one mark stands for them all, its menu has each with its key, under what it is of.
#[test]
fn one_mark_opens_them_all() {
    let mut h = beside(&[]);
    h.set_size(vec2(700.0, 700.0));
    h.run_steps(2);
    place(&mut h, &[5 * SECOND / 2, 7 * SECOND / 2]);
    let heading = |h: &Harness<'_, Host>| names(h)[0].replace('\u{a0}', " ");
    assert_eq!(buttons(&h).len(), 1);
    assert_eq!(heading(&h), "A to B, 1.000000 s");
    let more = buttons(&h)[0].1.center();
    let open = |h: &mut Harness<'_, Host>| {
        h.event(Event::PointerMoved(more));
        h.step();
        button(h, more, true);
        button(h, more, false);
        h.run_steps(3);
    };
    open(&mut h);
    for name in [MEASURE, PAIRS, SAVE, CLEAR] {
        assert!(h.query_by_label_contains(name).is_some(), "{name}");
    }
    h.get_by_label_contains(PAIRS).click();
    h.run_steps(3);
    assert_eq!(h.state().pressed, [CursorTool::Pairs]);
    assert!(h.query_by_label_contains(SAVE).is_none(), "shut");
    open(&mut h);
    h.get_by_label_contains(CLEAR).click();
    h.run_steps(3);
    assert_eq!(ticks(&h), [None, None]);
}

/// In a graph that shapes its rows the scissors keep A to B of every channel, each moved as it is,
/// and stand pressed: pressed again, or with Escape, each keeps what it did before. Once a cursor
/// has moved they trim anew. The host's own menu presses them too.
#[test]
fn the_scissors_trim_every_channel_and_put_back_what_each_kept() {
    let mut h = beside(&[]);
    let mut shape = ShapeState::default();
    shape.set_keep(1, Some(SECOND..6 * SECOND));
    shape.set_offset(1, SECOND / 4);
    h.state_mut().shape = Some(shape);
    let (a, b) = (5 * SECOND / 2, 7 * SECOND / 2);
    place(&mut h, &[b, a]);
    stepped(&mut h, "the scissors", |h| h.query_by_label(KEEP).is_some());
    stepped(&mut h, "where the channels lie", |h| {
        !h.get_by_label(KEEP).accesskit_node().is_disabled()
    });
    let kept = |h: &Harness<'_, Host>| {
        let shape = h.state().shape.as_ref().unwrap();
        [shape.keep(0), shape.keep(1)]
    };
    let was = [None, Some(SECOND..6 * SECOND)];
    let now = [Some(a..b), Some(a - SECOND / 4..b - SECOND / 4)];
    press(&mut h, KEEP);
    assert_eq!(kept(&h), now);
    assert_eq!(drawn(&h).last_trim, Some(ShapeChange::TrimmedAll));
    press(&mut h, PUT_BACK);
    assert_eq!(kept(&h), was);
    assert_eq!(h.state().shape_changes, [ShapeChange::TrimmedAll; 2]);
    assert_eq!(drawn(&h).last_trim, None);

    press(&mut h, KEEP);
    assert_eq!(kept(&h), now);
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert_eq!(kept(&h), was, "Escape");
    assert_eq!(ticks(&h), [Some(b), Some(a)], "and the cursors stay");

    h.get_by_label(KEEP).focus();
    h.run_steps(2);
    for _ in 0..2 {
        h.key_press(Key::Enter);
        h.run_steps(3);
    }
    assert_eq!(kept(&h), was, "Enter twice");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(kept(&h), now);
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert_eq!(kept(&h), was, "Escape on the scissors");
    assert_eq!(ticks(&h), [Some(b), Some(a)], "and the cursors stay");

    press(&mut h, KEEP);
    place(&mut h, &[a, b - SECOND / 2]);
    assert!(h.query_by_label(PUT_BACK).is_none(), "a cursor moved");
    press(&mut h, KEEP);
    assert_eq!(kept(&h)[0], Some(a..b - SECOND / 2));
    h.state_mut().scissors = true;
    h.run_steps(3);
    assert_eq!(kept(&h), now, "as the last press found them");
    assert_eq!(h.state().pressed, [], "nothing is the host's to do");
}

/// While B is dragged along the axis, they are there and take nothing of the drag, and the plot
/// keeps the focus.
#[test]
fn a_drag_along_the_axis_goes_past_them() {
    let mut h = beside(&[]);
    let layout = drawn(&h).layout;
    let from = pos2(layout.plot.left() + 100.0, layout.axis.center().y);
    drag_with(&mut h, from, vec2(600.0, 0.0), 12, |h| {
        assert_eq!(names(h), [MEASURE, PAIRS, SAVE, CLEAR]);
        let over = buttons(h)[1].1.center();
        h.event(Event::PointerMoved(over));
        h.run_steps(2);
        h.event(Event::PointerMoved(from + vec2(600.0, 0.0)));
        h.run_steps(2);
    });
    h.run_steps(2);
    assert_eq!(h.state().pressed, []);
    let per = (SHOWN.end - SHOWN.start) as f64 / f64::from(layout.plot.width());
    let long = stretch(&h).map(|s| (s.end - s.start) as f64 / per);
    assert!(long.is_some_and(|l| (l - 600.0).abs() < 2.0), "{long:?}");
    assert_eq!(h.state().state.window, Window::At(SHOWN));
}
