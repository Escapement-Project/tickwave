//! A graph whose names stand in a column with their readings (`Graph::names_column`): what lies over
//! the rows and stays in sight, a scale that holds still, what the names read, and the grips.

use egui::{Rangef, pos2};

use super::*;
use crate::{Window, Y};

/// The current of `fixture` and its digital channels, in a column, the window from `window`.
fn columned(window: Range<i64>) -> Harness<'static, Host> {
    let mut cap = fixture();
    cap.markers = vec![(2 * SECOND, 1, "one".into())];
    let state = ViewState {
        window: Window::At(window),
        ..ViewState::default()
    };
    let (mut h, _gate) = showing(cap.write(), state, true);
    let host = h.state_mut();
    (host.column, host.include_zero) = (true, false);
    host.order = [I].into_iter().chain(LANES).collect();
    host.traces = vec![TraceState {
        y: Y::Whole,
        ..TraceState::new(I)
    }];
    wait(&mut h);
    h.run_steps(2);
    h
}

/// The words in the names' column over rows `y`, from the left.
pub fn cell(h: &Harness<'_, Host>, y: Rangef) -> Vec<(String, Rect)> {
    let left = drawn(h).layout.plot.left();
    let seen = |s: &egui::epaint::ClippedShape| match &s.shape {
        egui::Shape::Text(t) if s.clip_rect.contains(t.pos) => Some((
            t.galley.text().to_owned(),
            Rect::from_min_size(t.pos, t.galley.size()),
        )),
        _ => None,
    };
    let mut said: Vec<_> = (flat(&h.output().shapes).iter())
        .filter_map(seen)
        .filter(|(_, at)| at.right() <= left && y.contains(at.center().y))
        .collect();
    said.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
    said
}

/// The current's scale, as its ends are written beside its row from the top, its `Y`, and the range
/// it is drawn over.
fn scale(h: &Harness<'_, Host>) -> (Vec<String>, Y, (f64, f64)) {
    let shown = drawn(h);
    let row = shown.layout.traces[0].y_range();
    let marks = shown.layout.plot.left() - 46.0;
    let mut ends: Vec<_> = (cell(h, row).into_iter())
        .filter(|(_, at)| at.left() > marks)
        .collect();
    ends.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
    let words = ends.into_iter().map(|(w, _)| w.replace('\u{a0}', " "));
    (words.collect(), h.state().traces[0].y, shown.traces[0].1)
}

fn click(h: &mut Harness<'_, Host>, at: Pos2) {
    h.hover_at(at);
    h.step();
    button(h, at, true);
    h.step();
    button(h, at, false);
    h.run_steps(2);
}

/// The time axis and the lane of notes lie over the rows, and while a graph taller than what shows
/// of it is scrolled they stay at the top of what shows, the rows passing under them.
#[test]
fn the_axis_and_the_notes_lie_over_the_rows_and_stay_in_sight() {
    let mut h = columned(1_500_000..2_500_000);
    let l = drawn(&h).layout;
    let notes = l.notes.expect("the lane of notes");
    assert_eq!(l.axis.top(), l.rect.top());
    assert_eq!(notes.top(), l.axis.bottom());
    assert_eq!(
        (notes.bottom(), l.lanes[3].bottom()),
        (l.traces[0].top(), l.rect.bottom())
    );
    let first = l.traces[0].top();
    let seen = Rangef::new(200.0, 500.0);
    h.state_mut().seen = Some(seen);
    h.run_steps(2);
    let l = drawn(&h).layout;
    let notes = l.notes.expect("the lane of notes");
    assert_eq!((l.axis.top(), notes.top()), (200.0, l.axis.bottom()));
    assert_eq!((l.plot.top(), l.plot.bottom()), (notes.bottom(), 500.0));
    assert_eq!(l.traces[0].top(), first, "the rows scroll");
    // The times and the note are drawn in what shows of them, and no name over them.
    let said = texts(&h);
    let at = |word: &str| said.iter().find(|(w, _)| w == word).map(|(_, at)| *at);
    assert!(l.axis.contains_rect(at("2.0\u{a0}s").expect("a time")));
    assert!(notes.intersects(at("1 one").expect("the note")));
}

/// A scale left at `Y::Whole` is the whole recording's wherever the window lies, its ends written
/// at the row's top and foot in the names' column.
#[test]
fn a_scale_of_the_whole_recording_holds_still_as_the_window_moves() {
    // Flat at 350 µA for the first window, over a pulse to 3 mA for the second.
    let mut h = columned(4_100_000..4_900_000);
    let flat = scale(&h);
    assert_eq!(flat.0, ["3 mA", "0 mA"]);
    assert_eq!(flat.1, Y::Whole);
    h.state_mut().state.window = Window::At(4_990_000..5_100_000);
    wait(&mut h);
    h.run_steps(5);
    assert_eq!(scale(&h), flat);
    // The same windows fitted: each its own.
    h.state_mut().traces[0].y = Y::Fit;
    h.run_steps(2);
    let fitted = scale(&h).2;
    assert_ne!(fitted, flat.2);
    h.state_mut().state.window = Window::At(4_100_000..4_900_000);
    answered(&mut h, 4_100_000..4_900_000);
    h.run_steps(5);
    assert_ne!(scale(&h).2, fitted);
}

/// A press on a row's scale fits it to what the window shows, and another goes back to the whole
/// recording's. A scale zoomed by the wheel is the reader's, and a press fits that too.
#[test]
fn a_press_on_a_scale_fits_it_to_the_window_and_another_goes_back() {
    let mut h = columned(4_100_000..4_900_000);
    let whole = scale(&h);
    let l = drawn(&h).layout;
    let on = pos2(l.plot.left() - 20.0, l.traces[0].center().y);
    click(&mut h, on);
    let (words, y, fit) = scale(&h);
    assert_eq!(y, Y::Fit);
    assert_ne!((words, fit), (whole.0.clone(), whole.2));
    // Apart from the first press, or egui takes the two for a double click.
    h.run_steps(60);
    click(&mut h, on);
    assert_eq!(scale(&h), whole);
    h.run_steps(60);
    wheel(&mut h, on, egui::vec2(0.0, 60.0), egui::Modifiers::NONE);
    h.run_steps(3);
    assert!(matches!(scale(&h).1, Y::Fixed { .. }), "{:?}", scale(&h));
    h.run_steps(60);
    click(&mut h, on);
    assert_eq!(scale(&h).1, Y::Fit);
    // The press gave it the focus: Enter does as a press, and Home goes to the whole recording's.
    let mut seen = vec![];
    for key in [egui::Key::Enter, egui::Key::Enter, egui::Key::Home] {
        h.key_press(key);
        h.run_steps(2);
        seen.push(scale(&h).1);
    }
    assert_eq!(seen, [Y::Whole, Y::Fit, Y::Whole]);
}

/// Each row reads its channel under the pointer, the current's value left of its scale and a
/// channel's level in a word, both ending where the others do, and the corner over them the time.
/// Off the plot they read nothing.
#[test]
fn the_names_read_their_channels_under_the_pointer() {
    let mut h = columned(4 * SECOND..5 * SECOND);
    let said = |h: &Harness<'_, Host>, k: usize| {
        let l = drawn(h).layout;
        let y = l
            .lanes
            .get(k)
            .map_or(l.traces[0].y_range(), |l| l.y_range());
        let named = cell(h, y).into_iter().skip(1);
        // The scale's ends aside.
        let read = named.filter(|(_, at)| k < 4 || (at.center().y - y.center()).abs() < 1.0);
        read.map(|(w, at)| (w.replace('\u{a0}', " "), at.right()))
            .collect::<Vec<_>>()
    };
    let over = |h: &Harness<'_, Host>| {
        let l = drawn(h).layout;
        let words = cell(h, Rangef::new(l.rect.top(), l.plot.top()));
        (words.into_iter().map(|(w, _)| w.replace('\u{a0}', " "))).collect::<Vec<_>>()
    };
    assert_eq!(
        (said(&h, 4), said(&h, 0), over(&h)),
        (vec![], vec![], vec![])
    );
    let p = plot(&h);
    // In the pulse, then past it.
    h.hover_at(pos2(p.left() + 10.0, p.center().y));
    h.run_steps(3);
    assert_eq!(said(&h, 4), [("3.000 mA".to_owned(), 190.0)]);
    assert_eq!(said(&h, 0), [("low".to_owned(), 230.0)]);
    assert_eq!(over(&h), ["4.012019 s"]);
    // Where a pixel holds a range, its greatest over its least, clear of the name.
    let l = drawn(&h).layout;
    h.state_mut().state.window = Window::At(0..10 * SECOND);
    answered(&mut h, 0..10 * SECOND);
    h.hover_at(pos2(p.left() + 0.4 * p.width() + 2.5, p.center().y));
    h.run_steps(3);
    let ends: Vec<_> = (cell(&h, l.traces[0].y_range()).into_iter())
        .filter(|(w, at)| w != "I" && at.right() < 200.0)
        .collect();
    let [(greatest, over_least), (least, under)] = &ends[..] else {
        panic!("{ends:?}");
    };
    assert_eq!(
        (greatest.as_str(), least.as_str()),
        ("3.000\u{a0}mA", "350.0\u{a0}µA")
    );
    assert!(over_least.bottom() <= under.top() && over_least.left() > 60.0);
    h.state_mut().state.window = Window::At(4 * SECOND..5 * SECOND);
    answered(&mut h, 4 * SECOND..5 * SECOND);
    h.hover_at(pos2(p.left() + 400.0, p.center().y));
    h.run_steps(3);
    assert_eq!(said(&h, 4), [("350.0 µA".to_owned(), 190.0)]);
    h.hover_at(pos2(20.0, 5.0));
    h.run_steps(3);
    assert_eq!((said(&h, 4), over(&h)), (vec![], vec![]));
}

/// A grip moves a channel's row among the others, the current's as a digital one's, and the host is
/// told which moved and what it stands before. Without the column there is no grip.
#[test]
fn a_grip_moves_a_channels_row() {
    use egui_kittest::kittest::Queryable;
    let mut h = columned(4 * SECOND..5 * SECOND);
    h.get_by_label("Move DIO1").focus();
    h.run_steps(2);
    h.key_press(egui::Key::ArrowUp);
    h.run_steps(3);
    let moved = |h: &Harness<'_, Host>| -> Vec<(Vec<usize>, Option<usize>)> {
        let all = h.state().rows_moved.iter().cloned();
        all.map(|m| (m.channels, m.before)).collect()
    };
    assert_eq!(moved(&h), [(vec![4], Some(3))]);
    assert_eq!(h.state().order, [I, 4, 3, 5, 6]);
    let grip = h.get_by_label("Move I").rect().center();
    let last = drawn(&h).layout.lanes[3].center().y + 2.0;
    drag(&mut h, grip, egui::vec2(0.0, last - grip.y), 6);
    h.run_steps(2);
    assert_eq!(h.state().order, [4, 3, 5, 6, I]);
    assert_eq!(moved(&h).last(), Some(&(vec![I], None)));
    assert_eq!(
        drawn(&h).layout.traces[0].bottom(),
        drawn(&h).layout.rect.bottom()
    );
    h.state_mut().column = false;
    h.run_steps(2);
    assert!(h.query_by_label("Move I").is_none());
}
