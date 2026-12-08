//! What a host reads of the graph and the viewer, and what it can ask of them (round 3, for
//! verge-gui): the window and value range drawn, whether a query is under way.

use std::time::Duration;

use egui::pos2;

use super::*;
use crate::{Window, Y};

fn at(window: std::ops::Range<i64>) -> ViewState {
    ViewState {
        window: Window::At(window),
        ..ViewState::default()
    }
}

#[test]
fn the_host_reads_the_window_and_value_range_drawn_and_fixes_y_where_it_is() {
    let (mut h, _gate) = showing(fixture().write(), at(2 * SECOND..4 * SECOND), true);
    wait(&mut h);
    h.step();
    let read = h.state().shown.clone().expect("a frame drawn");
    let own = drawn(&h);
    assert_eq!((read.window.clone(), read.y), (own.window.clone(), own.y));
    assert_eq!(read.window, 2 * SECOND..4 * SECOND);
    // The columns the lanes were drawn in: the window's width over the plot's pixels, from a
    // window's width before it.
    let grid = read.grid.expect("an answer drawn");
    let columns = (own.layout.traced().width() * h.ctx.pixels_per_point()).round() as f64;
    assert!(
        (grid.per * columns - (2 * SECOND) as f64).abs() < 1.0,
        "{grid:?}"
    );
    assert!((grid.x0 - 0.0).abs() < 1.0, "{grid:?}");
    assert_eq!(h.state().state.y, Y::Fit);
    // Fit off in place: the range drawn, fixed, draws the same.
    h.state_mut().state.y = Y::Fixed {
        low: read.y.0,
        high: read.y.1,
    };
    // A window with no pulse in it, which fits otherwise: fixed, it keeps the range read.
    let quiet = 2 * SECOND + 100 * MS..2 * SECOND + 500 * MS;
    h.state_mut().state.window = Window::At(quiet.clone());
    wait(&mut h);
    h.step();
    let later = h.state().shown.clone().unwrap();
    assert_eq!(later.window, quiet);
    assert_eq!(later.y, read.y);
    h.state_mut().state.y = Y::Fit;
    h.step();
    h.step();
    assert_ne!(h.state().shown.clone().unwrap().y, read.y);
}

#[test]
fn busy_while_a_query_waits_or_runs_and_not_once_its_answer_lands() {
    let (mut h, gate) = showing(fixture().write(), at(2 * SECOND..4 * SECOND), true);
    let _opens = Opens(Arc::clone(&gate));
    gate.close();
    h.step();
    assert!(viewer(&h).busy());
    gate.open();
    wait(&mut h);
    for _ in 0..100 {
        if !viewer(&h).busy() {
            break;
        }
        h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(!viewer(&h).busy());
}

/// Moves the pointer to `pos` and holds it there past the tooltip's delay.
fn hover(h: &mut Harness<'_, Host>, pos: Pos2) {
    h.event(egui::Event::PointerMoved(pos));
    for _ in 0..60 {
        h.step();
    }
}

/// The texts painted that hold `part`.
fn said(h: &Harness<'_, Host>, part: &str) -> Vec<String> {
    texts(h)
        .into_iter()
        .map(|(t, _)| t)
        .filter(|t| t.contains(part))
        .collect()
}

/// A note under the pointer in the lane, its tick or its label, says its time at the recording's
/// tick and its label; over the rows, or further off, nothing. A drag from it pans.
#[test]
fn a_note_under_the_pointer_says_its_time_and_label() {
    let mut cap = fixture();
    cap.markers = vec![(5 * SECOND + 250 * MS, 7, "seven".into())];
    let (mut h, _gate) = showing(cap.write(), at(4 * SECOND..6 * SECOND), true);
    wait(&mut h);
    h.step();
    let l = drawn(&h).layout;
    let x = super::notes::x_at(&h, 5 * SECOND + 250 * MS);
    let label = (texts(&h).into_iter())
        .find(|(t, _)| t == "7 seven")
        .expect("its label")
        .1;
    let y = label.center().y;
    // Over its tick, then over its label.
    hover(&mut h, pos2(x + 1.0, y));
    let reading = "5.250000\u{a0}s · 7 seven";
    assert_eq!(said(&h, " · "), [reading]);
    hover(&mut h, pos2(label.right() - 2.0, y));
    assert_eq!(said(&h, " · "), [reading]);
    // Over the rows, nothing.
    hover(&mut h, pos2(x + 1.0, l.traced().center().y));
    assert!(said(&h, " · ").is_empty(), "{:?}", said(&h, " · "));
    hover(&mut h, pos2(x + 1.0, l.lanes[1].center().y));
    assert!(said(&h, " · ").is_empty(), "{:?}", said(&h, " · "));
    // Within 3 points of its tick's 2 either side, it; further off, nothing.
    hover(&mut h, pos2(x - 4.5, y));
    assert_eq!(said(&h, " · "), [reading]);
    hover(&mut h, pos2(x - 10.0, y));
    assert!(said(&h, " · ").is_empty(), "{:?}", said(&h, " · "));
    // A drag from the note pans, as from anywhere on the plot.
    drag(&mut h, pos2(x, y), egui::vec2(-100.0, 0.0), 4);
    assert_ne!(h.state().state.window, Window::At(4 * SECOND..6 * SECOND));
}

/// Bytes the test's opener gave, counted while alive.
struct Counted {
    bytes: Arc<dyn Bytes>,
    alive: Arc<std::sync::atomic::AtomicUsize>,
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.alive.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

impl Bytes for Counted {
    fn size(&self) -> std::io::Result<u64> {
        self.bytes.size()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        self.bytes.read_at(offset, buf)
    }
}

#[test]
fn released_the_viewer_holds_no_handle_and_draws_its_answer_until_it_reopens() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let alive = Arc::new(AtomicUsize::new(0));
    let file: Arc<dyn Bytes> = Arc::new(Arc::<[u8]>::from(fixture().write()));
    let opener = {
        let alive = Arc::clone(&alive);
        Box::new(move || {
            alive.fetch_add(1, Ordering::SeqCst);
            Ok(Arc::new(Counted {
                bytes: Arc::clone(&file),
                alive: Arc::clone(&alive),
            }) as Arc<dyn Bytes>)
        })
    };
    let mut h = harness(at(2 * SECOND..4 * SECOND));
    h.state_mut().viewer = Some(Viewer::with_opener(&h.ctx, opener, 64 << 20).unwrap());
    let held = wait(&mut h);
    assert_eq!(alive.load(Ordering::SeqCst), 1);
    viewer(&h).release();
    assert_eq!(alive.load(Ordering::SeqCst), 0, "a handle after release");
    // A pan while let go: the answer held, drawn moved, asks nothing it can answer and fails
    // nothing.
    let panned = 2 * SECOND + 500 * MS..4 * SECOND + 500 * MS;
    h.state_mut().state.window = Window::At(panned.clone());
    for _ in 0..10 {
        h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(Arc::ptr_eq(&viewer(&h).answer().unwrap(), &held));
    assert_eq!(drawn(&h).window, panned);
    let blank = super::graph::blank(&h, &(2 * SECOND + 500 * MS..4 * SECOND));
    assert!(blank.is_empty(), "blank at {blank:?}");
    assert_eq!(viewer(&h).failure(), None);
    assert_eq!(alive.load(Ordering::SeqCst), 0);
    // Opened again: one handle, and the pan's own answer.
    viewer(&h).reopen().unwrap();
    assert_eq!(alive.load(Ordering::SeqCst), 1);
    let a = answered(&mut h, panned);
    assert!(!Arc::ptr_eq(&a, &held));
    assert_eq!(alive.load(Ordering::SeqCst), 1);
}
