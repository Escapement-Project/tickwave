//! A phrase of an app's text that links into an article (`Article::link`), and the figure it drops.

use std::time::{Duration, Instant};

use egui::{Event, Id, Key, LayerId, Modifiers, Order, Pos2, Rect, Role, Vec2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

use super::READ;
use super::view::{Page, WIDE, article, frames, read, rests, says};
use crate::tests::{click, texts_of, wheel};

/// Longer than a mouse has to come back, in the harness's steps.
const A_WHILE: usize = 4;

/// The SWD fixture under a line with `links` into it, `down` from the top.
fn linked(size: Vec2, links: &[(&'static str, &'static str)], down: f32) -> Harness<'static, Page> {
    let mut h = read(size);
    h.state_mut().links = (links.to_vec(), down);
    rests(&mut h);
    h
}

const ONE: &[(&str, &str)] = &[("who it is", "dpidr-read")];

fn figure_of(h: &Harness<'_, Page>, n: usize) -> Id {
    h.state().linked[n].id.with("figure")
}

/// Where the figure of link `n` is, where it is out.
fn out(h: &Harness<'_, Page>, n: usize) -> Option<Rect> {
    let id = figure_of(h, n);
    let layer = LayerId::new(Order::Foreground, id);
    h.ctx.memory(|m| {
        let seen = m.areas().is_visible(&layer);
        seen.then(|| m.area_rect(id).unwrap())
    })
}

fn words(h: &Harness<'_, Page>, n: usize) -> Rect {
    h.state().linked[n].rect
}

fn moves(h: &mut Harness<'_, Page>, to: Pos2) {
    h.event(Event::PointerMoved(to));
    h.step();
}

/// Points at the words of link `n` until what they drop has all it shows.
fn points(h: &mut Harness<'_, Page>, n: usize) {
    let on = words(h, n).center();
    moves(h, on);
    rests(h);
}

/// The words painted, in their order.
fn drawn(h: &Harness<'_, Page>) -> Vec<String> {
    texts_of(&h.output().shapes)
}

#[test]
fn a_link_is_one_that_its_note_describes() {
    let links = [
        ("who it is", "dpidr-read"),
        ("its answer", READ),
        ("the clock", "clocked"),
        ("nothing", "nowhere"),
    ];
    let h = linked(WIDE, &links, 0.0);
    for (words, about) in [
        (
            "who it is",
            "Reading the ID register. The first thing a probe asks.",
        ),
        ("its answer", "Read DP 0x00: OK, 0x6BA02477"),
        (
            "the clock",
            "The read's clock. It runs only while it is needed.",
        ),
        ("nothing", "no annotation nowhere"),
    ] {
        let link = h.get_by_role_and_label(Role::Link, words);
        let says = link.accesskit_node().description();
        assert_eq!(says.as_deref(), Some(about), "{words}");
    }
}

/// Its figure comes at once, beside the words and never over them, holds while the pointer is on either,
/// and leaves the view alone.
#[test]
fn pointed_at_it_drops_its_figure_beside_it() {
    let mut h = linked(WIDE, ONE, 0.0);
    let before = article(&h).window();
    assert_eq!(out(&h, 0), None);
    points(&mut h, 0);
    let (at, on) = (out(&h, 0).unwrap(), words(&h, 0));
    assert_eq!(at.left_top(), pos2(on.left(), on.bottom() + 6.0));
    assert_eq!(at.width(), 440.0);
    let has = drawn(&h);
    let figure = &has[has.len() - 12..];
    for says in [
        "Reading the ID register",
        "The first thing a probe asks.",
        "SWCLK",
        "SWDIO",
        "SWD",
    ] {
        assert!(figure.iter().any(|t| t == says), "{says}: {figure:?}");
    }
    assert!(!says(&h, "0x6BA02477"), "no card");

    // Into the figure, over the gap, and out again.
    moves(&mut h, pos2(on.center().x, on.bottom() + 3.0));
    moves(&mut h, at.center());
    h.run_steps(A_WHILE);
    assert_eq!(out(&h, 0), Some(at));
    moves(&mut h, pos2(at.right() + 40.0, at.center().y));
    h.step();
    assert!(out(&h, 0).is_some(), "for a moment yet");
    h.run_steps(A_WHILE);
    assert_eq!(out(&h, 0), None);
    assert_eq!(article(&h).window(), before);
}

/// Words that the page scrolled under a mouse that rests aren't pointed at until it moves.
#[test]
fn a_mouse_that_rests_opens_nothing() {
    let mut h = linked(WIDE, ONE, 60.0);
    let on = words(&h, 0).center() + vec2(0.0, 80.0);
    moves(&mut h, on);
    h.state_mut().links.1 += 80.0;
    h.run_steps(A_WHILE);
    assert!(words(&h, 0).contains(on));
    assert_eq!(out(&h, 0), None);
    moves(&mut h, on + vec2(1.0, 0.0));
    rests(&mut h);
    assert!(out(&h, 0).is_some());
}

/// Where the window has no room under the words it stands over them, and it keeps off the window's sides.
#[test]
fn it_keeps_in_the_window_and_off_the_words() {
    let links = [("a", "clocked"), ("who it is", "dpidr-read")];
    let mut h = linked(vec2(480.0, 600.0), &links, 460.0);
    points(&mut h, 1);
    let (at, on) = (out(&h, 1).unwrap(), words(&h, 1));
    assert_eq!(at.bottom(), on.top() - 6.0);
    assert_eq!(at.right(), 480.0 - 8.0);
}

/// Words over several lines are one stop for the keyboard, and have the figure under the last of them.
#[test]
fn words_over_lines_are_one_link() {
    let long =
        "the way that a probe asks a chip that it has never seen before who it is, and is told";
    let mut h = linked(vec2(320.0, 700.0), &[(long, "dpidr-read")], 0.0);
    let on = words(&h, 0);
    assert!(on.height() > 30.0, "{on:?}");
    // The end of the first line, where the last has none.
    moves(&mut h, on.right_top() + vec2(-20.0, 6.0));
    rests(&mut h);
    let at = out(&h, 0).unwrap();
    assert_eq!(at.top(), on.bottom() + 6.0);
    assert_eq!(at.width(), 320.0 - 16.0);
    h.key_press(Key::Tab);
    h.step();
    assert!(h.state().linked[0].has_focus());
    h.key_press(Key::Tab);
    h.step();
    let next = h.ctx.memory(|m| m.focused()).unwrap();
    let own = h.state().linked[0].id;
    assert!(next != own && (1..5).all(|n| next != own.with(n)));
}

/// Tab drops it too, Escape puts it away and leaves the focus where it is, and Enter goes there.
#[test]
fn the_keyboard_has_all_of_it() {
    let mut h = linked(WIDE, ONE, 0.0);
    let before = article(&h).window();
    h.key_press(Key::Tab);
    rests(&mut h);
    assert!(out(&h, 0).is_some());
    h.run_steps(A_WHILE);
    assert!(out(&h, 0).is_some(), "while it has the focus");
    h.key_press(Key::Escape);
    h.run_steps(A_WHILE);
    assert_eq!(out(&h, 0), None);
    assert!(h.state().linked[0].has_focus());
    assert_eq!(article(&h).window(), before);
    h.key_press(Key::Enter);
    rests(&mut h);
    assert_eq!(out(&h, 0), None);
    assert!(says(&h, "0x6BA02477"));
    assert_ne!(article(&h).window(), before);

    // The focus going on takes it along.
    h.key_press(Key::Escape);
    h.step();
    h.key_press(Key::Tab);
    rests(&mut h);
    assert!(out(&h, 0).is_some());
    h.key_press(Key::Tab);
    h.run_steps(2);
    assert_eq!(out(&h, 0), None);
}

/// A press on the words or on the figure goes there, and puts the figure away until the words are
/// pointed at anew.
#[test]
fn a_press_goes_there() {
    for on_figure in [false, true] {
        let mut h = linked(WIDE, ONE, 0.0);
        let before = article(&h).window();
        points(&mut h, 0);
        let on = match on_figure {
            true => out(&h, 0).unwrap().center(),
            false => words(&h, 0).center(),
        };
        click(&mut h, on);
        rests(&mut h);
        assert_eq!(out(&h, 0), None);
        assert_ne!(article(&h).window(), before);
        assert!(says(&h, "0x6BA02477"));
        assert_eq!(h.state().away, 0);
        if !on_figure {
            moves(&mut h, on + vec2(2.0, 0.0));
            rests(&mut h);
            assert_eq!(out(&h, 0), None, "not until it has left");
        }
        moves(&mut h, pos2(900.0, 690.0));
        points(&mut h, 0);
        assert!(out(&h, 0).is_some());
    }
}

/// The page scrolls to where the item's row stands in sight with its card under it, and is left alone
/// where both are.
#[test]
fn the_page_scrolls_to_what_it_goes_to() {
    let press = |h: &mut Harness<'_, Page>| {
        let on = words(h, 0).center();
        click(h, on);
        frames(h, 60);
        rests(h);
    };
    let row = |h: &Harness<'_, Page>| {
        let (_, state) = article(h).decoded.as_ref().unwrap();
        state.chosen.row.unwrap().at
    };
    let mut h = linked(vec2(1000.0, 900.0), ONE, 0.0);
    press(&mut h);
    assert_eq!(h.state().scrolled, 0.0);

    // All of it, where the window has the room.
    let mut h = linked(WIDE, ONE, 0.0);
    h.state_mut().above = 600.0;
    h.run_steps(2);
    press(&mut h);
    let at = h.state().at[0];
    let screen = Rect::from_min_size(Pos2::ZERO, WIDE);
    assert!(h.state().scrolled > 0.0);
    assert!(screen.expand(1.0).contains_rect(at), "{at:?}");

    // Else its rows with its card under them, and where that's too much the item's row alone.
    for (tall, tops) in [(260.0, 40.0..60.0), (200.0, 0.0..20.0)] {
        let mut h = linked(vec2(1000.0, tall), ONE, 0.0);
        h.state_mut().above = 600.0;
        h.run_steps(2);
        press(&mut h);
        let row = row(&h);
        assert!(tops.contains(&row.min), "{row:?}");
    }
}

/// So it does from under the view, with as much of that in sight as there is room for.
#[test]
fn the_page_scrolls_back_up_to_it() {
    for (tall, whole, tops) in [
        (700.0, true, 200.0..220.0),
        (370.0, false, 130.0..165.0),
        (200.0, false, 0.0..20.0),
    ] {
        let mut h = linked(vec2(1000.0, tall), ONE, 0.0);
        h.state_mut().below = true;
        h.run_steps(2);
        let down = words(&h, 0).top() - 20.0;
        wheel(
            &mut h,
            pos2(990.0, 100.0),
            vec2(0.0, -down),
            Modifiers::NONE,
        );
        assert!(h.state().at[0].bottom() < 60.0);
        let on = words(&h, 0).center();
        click(&mut h, on);
        frames(&mut h, 60);
        rests(&mut h);
        let (_, state) = article(&h).decoded.as_ref().unwrap();
        let (at, row) = (h.state().at[0], state.chosen.row.unwrap().at);
        assert_eq!(at.top() > 0.0, whole, "{at:?}");
        assert!(tops.contains(&row.min), "{tall}: {row:?}");
        // egui leaves its spacing over it or under it, by where the page came from last.
        assert!(at.bottom() < tall + 13.0, "its card too: {at:?}");
    }
}

/// How far the page has scrolled once it is where a press or the wheel had it go.
fn scrolled_there(h: &mut Harness<'_, Page>) -> f32 {
    let t = Instant::now();
    let (mut last, mut still) = (0.0, 0);
    loop {
        frames(h, 1);
        let now = h.state().scrolled;
        still = if now == last { still + 1 } else { 0 };
        if now > 0.0 && still == 4 {
            return now;
        }
        last = now;
        assert!(t.elapsed() < Duration::from_secs(30), "it scrolls there");
    }
}

/// What is read late has the view grow, which is brought in again, but for a reader who has scrolled on.
#[test]
fn one_that_grows_is_brought_in_again() {
    for scrolls in [false, true] {
        let mut h = linked(WIDE, ONE, 0.0);
        h.state_mut().above = 600.0;
        h.run_steps(2);
        let on = words(&h, 0).center();
        click(&mut h, on);
        let mut was = scrolled_there(&mut h);
        if scrolls {
            h.event(Event::PointerMoved(pos2(990.0, 300.0)));
            h.event(Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, 90.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: Modifiers::NONE,
            });
            frames(&mut h, 4);
            was = scrolled_there(&mut h);
        }
        h.state_mut().articles[0].height(Some(680.0));
        frames(&mut h, 40);
        let (to, view) = (h.state().scrolled, h.state().at[0]);
        assert_eq!(view.height(), 680.0);
        match scrolls {
            true => assert_eq!(to, was, "it stays where the wheel had it"),
            false => assert!(view.bottom() < 693.0, "{view:?}"),
        }
    }
}

/// The rows of one that has a height scroll to the item's, and the page only for a link.
#[test]
fn its_own_rows_scroll_to_what_it_goes_to() {
    let mut h = linked(WIDE, &[], 0.0);
    h.state_mut().above = 600.0;
    h.state_mut().articles[0].height(Some(240.0));
    h.state_mut().articles[0].go_to(READ);
    rests(&mut h);
    h.run_steps(8);
    assert_eq!(h.state().scrolled, 0.0);
    h.state_mut().above = 0.0;
    h.run_steps(2);
    let (_, state) = article(&h).decoded.as_ref().unwrap();
    let row = state.chosen.row.unwrap().at;
    let card = h.get_by_label("Shut what's selected").rect();
    assert!(row.max < card.top());
}

/// Pressed while the app has the view put away it says so, and the view is there once it is shown.
#[test]
fn pressed_without_the_view_it_says_so() {
    let mut h = linked(WIDE, ONE, 0.0);
    h.state_mut().hides = true;
    h.run_steps(3);
    let on = words(&h, 0).center();
    click(&mut h, on);
    h.run_steps(3);
    assert_eq!(h.state().away, 1);
    h.state_mut().hides = false;
    h.state_mut().above = 900.0;
    rests(&mut h);
    assert!(says(&h, "0x6BA02477"));
    assert!(h.state().scrolled > 0.0);
}

/// A finger's first press has it out and the next puts it away, and one on the figure goes there.
#[test]
fn a_finger_has_it_out_first() {
    let mut h = linked(WIDE, ONE, 0.0);
    let before = article(&h).window();
    let tap = |h: &mut Harness<'_, Page>, at: Pos2| {
        for (phase, pressed) in [
            (egui::TouchPhase::Start, true),
            (egui::TouchPhase::End, false),
        ] {
            // All in one frame, as a window has them of one touch.
            let events = &mut h.input_mut().events;
            events.push(Event::Touch {
                device_id: egui::TouchDeviceId(0),
                id: egui::TouchId(0),
                phase,
                pos: at,
                force: None,
            });
            events.push(Event::PointerMoved(at));
            events.push(Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
            if !pressed {
                events.push(Event::PointerGone);
            }
            h.step();
        }
        rests(h);
    };
    let on = words(&h, 0).center();
    tap(&mut h, on);
    assert!(out(&h, 0).is_some());
    h.run_steps(A_WHILE);
    assert!(out(&h, 0).is_some(), "the finger is gone");
    tap(&mut h, on);
    assert_eq!(out(&h, 0), None);
    tap(&mut h, on);
    tap(&mut h, pos2(900.0, 690.0));
    assert_eq!(out(&h, 0), None, "a press elsewhere");
    assert_eq!(article(&h).window(), before);
    tap(&mut h, on);
    let at = out(&h, 0).unwrap().center();
    tap(&mut h, at);
    assert_eq!(out(&h, 0), None);
    assert_ne!(article(&h).window(), before);
}

/// One that names nothing says so in its figure and, pressed, in the view.
#[test]
fn one_that_names_nothing_says_so() {
    let mut h = linked(WIDE, &[("nothing", "nowhere")], 0.0);
    points(&mut h, 0);
    let says_so = |h: &Harness<'_, Page>| {
        let words = "no annotation nowhere".to_owned();
        drawn(h).iter().filter(|t| **t == words).count()
    };
    assert!(out(&h, 0).is_some());
    assert_eq!(says_so(&h), 1);
    let on = words(&h, 0).center();
    click(&mut h, on);
    rests(&mut h);
    assert_eq!(out(&h, 0), None);
    assert_eq!(says_so(&h), 1, "on the card");
}
