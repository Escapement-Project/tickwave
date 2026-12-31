//! The graph before the viewer's thread has answered once. The footer says what a finished recording
//! covers, so the reader's first press lands at a time in it; one with nothing in it yet has no time to
//! press at.

use egui::{Key, Modifiers, vec2};
use egui_kittest::kittest::Queryable as _;

use super::live::Live;
use super::*;
use crate::{Cursors, Window};

/// Draws `h`, with cursors.
fn drawn_with_cursors(h: &mut Harness<'_, Host>) {
    h.state_mut().cursors = Some(Cursors::default());
    for _ in 0..3 {
        h.step();
    }
}

/// The fixture whole, its viewer held back from its first read.
fn unanswered() -> (Harness<'static, Host>, Opens) {
    let (mut h, gate) = showing(fixture().write(), ViewState::default(), true);
    gate.close();
    viewer(&h).no_sketch();
    drawn_with_cursors(&mut h);
    (h, Opens(gate))
}

fn press(h: &mut Harness<'_, Host>, at: Pos2) {
    button(h, at, true);
    button(h, at, false);
}

fn focus_plot(h: &mut Harness<'_, Host>) {
    h.get_by_label_contains("Plot.").focus();
    h.step();
    h.step();
}

fn cursor(h: &Harness<'_, Host>) -> Option<i64> {
    h.state().cursors.as_ref().unwrap().ticks()[0]
}

#[test]
fn a_press_before_the_first_answer_lands_in_the_recording() {
    let whole = {
        let (mut h, _gate) = showing(fixture().write(), ViewState::default(), true);
        wait(&mut h).extent.clone().unwrap()
    };
    let (mut h, _opens) = unanswered();
    assert_eq!(drawn(&h).window, whole);
    let middle = plot(&h).center();
    let near =
        |tick: i64| (tick - (whole.start + whole.end) / 2).abs() < (whole.end - whole.start) / 100;
    press(&mut h, middle);
    let at = cursor(&h).expect("a cursor where the press was");
    assert!(near(at), "{at} in {whole:?}");
    // A zoom, a pan by the pointer and one by the keys each move the window inside the recording.
    wheel(&mut h, middle, vec2(0.0, 200.0), Modifiers::NONE);
    let zoomed = drawn(&h).target;
    assert!(near((zoomed.start + zoomed.end) / 2), "{zoomed:?}");
    assert!(
        zoomed.end - zoomed.start < (whole.end - whole.start) * 9 / 10,
        "{zoomed:?}"
    );
    // Clear of the cursor, which a drag there would move.
    drag(&mut h, middle + vec2(200.0, 0.0), vec2(-60.0, 0.0), 4);
    let panned = drawn(&h).target;
    assert!(
        panned.start > zoomed.start && panned.end <= whole.end,
        "{panned:?}"
    );
    focus_plot(&mut h);
    h.key_press(Key::ArrowLeft);
    h.step();
    let stepped = drawn(&h).target;
    assert!(
        whole.start <= stepped.start && stepped.start < panned.start,
        "{stepped:?}"
    );
    assert!(viewer(&h).answer().is_none(), "all before the first answer");
}

/// A recording just begun: a press, the wheel, a drag and the keys leave the window following it and
/// place no cursor, and all work once it has something in it.
#[test]
fn a_recording_with_nothing_in_it_yet_takes_no_time() {
    let mut live = Live::new(Capture::new(1000, 100_000, noisy));
    let snapshot = live.write(0);
    let mut h = harness(ViewState::default());
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    drawn_with_cursors(&mut h);
    let middle = plot(&h).center();
    let follows = Window::Follow { span: i64::MAX };
    let untouched = |h: &Harness<'_, Host>, after: &str| {
        assert_eq!(h.state().state.window, follows, "after {after}");
        assert_eq!(cursor(h), None, "after {after}");
    };
    press(&mut h, middle);
    untouched(&h, "a press");
    wheel(&mut h, middle, vec2(0.0, 200.0), Modifiers::NONE);
    untouched(&h, "the wheel");
    wheel(&mut h, middle, vec2(200.0, 0.0), Modifiers::NONE);
    untouched(&h, "the wheel sideways");
    drag(&mut h, middle, vec2(-60.0, 0.0), 4);
    untouched(&h, "a drag");
    focus_plot(&mut h);
    for key in [Key::ArrowRight, Key::Plus, Key::Minus, Key::Enter] {
        h.key_press(key);
        h.step();
        untouched(&h, key.name());
    }
    viewer(&h).update(live.write(4000));
    let t = Instant::now();
    // With nothing in it, all of it has no end.
    while drawn(&h).window.end == i64::MAX {
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "{:?}",
            drawn(&h).window
        );
        h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    press(&mut h, middle);
    let at = cursor(&h).expect("a cursor once there is something to press at");
    assert!((SECOND..3 * SECOND).contains(&at), "{at}");
}
