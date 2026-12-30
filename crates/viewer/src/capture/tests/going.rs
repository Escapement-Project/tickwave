//! Back and forward among the windows shown.

use eframe::egui::accesskit::Role;

use super::*;

const BACK: &str = "Back to what was shown before";
const FORWARD: &str = "Forward again";
const FIRST: Range<i64> = 480_000..1_920_000;

/// `window` shown for as long as a reader rests on it.
fn rest(scene: &mut Scene, window: Range<i64>) {
    scene.state.window = Window::At(window);
    scene.eased(vec![]);
}

fn shift_backspace() -> egui::Event {
    pressed_with(egui::Key::Backspace, egui::Modifiers::SHIFT)
}

/// The buttons beside the strip, and Backspace with Shift or without, go through the windows the
/// reader rested on, and not those a pan or a zoom went through; a move of the reader's leaves
/// nothing to go forward to.
#[test]
fn back_and_forward_go_through_the_windows_rested_on() {
    let mut scene = Scene::energy(egui::vec2(1000.0, 700.0));
    let at = |scene: &Scene| match scene.state.window.clone() {
        Window::At(window) => window,
        w => panic!("{w:?}"),
    };
    let (second, third) = (600_000..800_000, 900_000..950_000);
    rest(&mut scene, FIRST);
    assert_eq!(scene.trail.leads(), [false, false]);
    rest(&mut scene, second.clone());
    for k in 1..10 {
        scene.state.window = Window::At(600_000 + k * 30_000..800_000 + k * 15_000);
        scene.whole(vec![]);
    }
    rest(&mut scene, third.clone());
    scene.press(BACK);
    assert_eq!(at(&scene), second);
    let on_the_way = scene.seen().1;
    scene.eased(vec![]);
    let there = scene.seen().1;
    assert_ne!(on_the_way, there, "it eases there");
    assert_eq!(scene.seen().1, there);
    scene.press(BACK);
    assert_eq!(at(&scene), FIRST);
    assert_eq!(scene.trail.leads(), [false, true]);
    scene.whole(vec![shift_backspace()]);
    assert_eq!(at(&scene), second);
    scene.whole(vec![pressed(egui::Key::Backspace)]);
    assert_eq!(at(&scene), FIRST);
    scene.whole(vec![]);
    scene.press(FORWARD);
    assert_eq!(at(&scene), second);
    scene.eased(vec![]);
    rest(&mut scene, 1_000_000..1_100_000);
    assert_eq!(scene.trail.leads(), [true, false]);
}

/// In a text field Backspace is the field's, with Shift or without.
#[test]
fn backspace_in_a_field_takes_a_letter_and_leaves_the_window() {
    let mut scene = Scene::energy(egui::vec2(1000.0, 700.0));
    rest(&mut scene, FIRST);
    rest(&mut scene, 600_000..800_000);
    rest(&mut scene, 900_000..950_000);
    scene.whole(vec![pressed(egui::Key::Backspace)]);
    assert_eq!(scene.trail.leads(), [true, true]);
    let shown = scene.state.window.clone();
    scene.whole(vec![egui::Event::Text("/".into())]);
    scene.whole(vec![]);
    scene.whole(vec![egui::Event::Text("abc".into())]);
    // One of each: the two together would bring the window back to where it was.
    for press in [pressed(egui::Key::Backspace), shift_backspace()] {
        scene.whole(vec![press]);
        assert_eq!(scene.state.window, shown);
    }
    let nodes = scene.seen().0;
    let field = nodes.iter().find(|n| n.role == Role::TextInput);
    assert_eq!(field.expect("the find").value, "a");
}

/// A press on a cursor's flag opens the field of its time over the whole flag, with the keys, and
/// Enter puts the cursor at the time typed. In the app's frame, whose focus ring asks after the
/// focused widget.
#[test]
fn a_press_on_a_flag_types_its_time() {
    let mut scene = Scene::measured(
        "identify-swd.tickwave",
        [380_000_000, 385_000_000],
        egui::vec2(1400.0, 900.0),
    );
    scene.quiet();
    let nodes = scene.seen().0;
    let flag = nodes.iter().find(|n| n.label.starts_with("Cursor A, "));
    let flag = flag.expect("A's flag").rect;
    for events in click(flag.center()) {
        scene.ringed(events);
    }
    (0..3).for_each(|_| _ = scene.ringed(vec![]));
    scene.ringed(vec![egui::Event::Text("381 ms".into())]);
    let (nodes, focused) = scene.ringed(vec![]);
    assert_eq!(focused.as_deref(), Some("Time of cursor A"));
    let (_, field) = nodes.iter().find(|(l, _)| l == "Time of cursor A").unwrap();
    assert!(field.right() > flag.right() - 0.1, "{field} over {flag}");
    scene.ringed(vec![pressed(egui::Key::Enter)]);
    assert_eq!(
        scene.cursors.ticks(),
        [Some(381_000_000), Some(385_000_000)]
    );
}
