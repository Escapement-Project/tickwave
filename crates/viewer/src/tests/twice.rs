//! A double click on what opens a recording: its second click finds the recording under the pointer, and
//! does nothing there.

use egui::{Event, Pos2};

use super::converting::settled;
use super::entries::{WIDE, after, capture_of, drawn_at, find};
use super::recent::{listing, text};
use super::*;
use crate::testing::{HANGS, click, fixture};

/// A frame of `events`, `at` seconds after the first click.
fn at(app: &mut App, ctx: &Context, at: f64, events: Vec<Event>) {
    let out = drawn_at(app, ctx, WIDE, Some(FIRST + at), events);
    out.drop_without_applying_deltas();
}

/// When the first click is let go of, past every frame that comes before it.
const FIRST: f64 = 100.0;

/// Something that opens a recording, and the words of what it is pressed at.
type Way = (&'static str, fn(&Context, &Path) -> App);

const EXAMPLE: Way = ("A debug probe starting", |_, _| app(None));
const RECENT: Way = ("energy.tickwave", |_, dir| {
    listing(dir, &[text(&fixture("energy.tickwave"))])
});
const LISTED: Way = ("energy.tickwave", |ctx, dir| {
    for name in ["energy.tickwave", "overlaid.tickwave"] {
        std::fs::copy(fixture(name), dir.join(name)).unwrap();
    }
    let mut app = app(None);
    dropping(&mut app, ctx, &[dir.to_path_buf()]);
    app
});

/// `way` pressed at its left end, which lies on a row of the plot once that shows, and where that is.
fn pressed((words, begun): Way, ctx: &Context, dir: &Path) -> (App, Pos2) {
    let mut app = begun(ctx, dir);
    let place = comes_with(&mut app, ctx, words).left_center() + egui::vec2(12.0, 0.0);
    for events in click(place) {
        at(&mut app, ctx, 0.0, events);
    }
    (app, place)
}

/// Frames until something's words start so, and where it lies then.
fn comes_with(app: &mut App, ctx: &Context, words: &str) -> egui::Rect {
    let t = std::time::Instant::now();
    loop {
        let nodes = after(app, ctx, WIDE, vec![]);
        if nodes.iter().any(|n| n.label.starts_with(words)) {
            return find(&nodes, words).rect;
        }
        assert!(t.elapsed() < HANGS, "{words}");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

fn lands(app: &mut App, ctx: &Context, when: f64) {
    let t = std::time::Instant::now();
    while app.tab.capture.is_none() || app.tab.opening.is_some() {
        assert!(t.elapsed() < HANGS, "the recording");
        at(app, ctx, when, vec![]);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    // Drawn, so that a press finds the plot there.
    at(app, ctx, when, vec![]);
}

/// Whether the second click comes once the recording shows or while it opens, and a third with it.
#[test]
fn the_double_click_that_opens_a_recording_puts_no_cursor_on_it() {
    for (k, way) in [EXAMPLE, RECENT, LISTED].into_iter().enumerate() {
        for soon in [false, true] {
            let ctx = desktop_context();
            let dir = tempfile::tempdir().unwrap();
            let (mut app, place) = pressed(way, &ctx, dir.path());
            let [_, down, up] = <[_; 3]>::try_from(click(place)).unwrap();
            if !soon {
                lands(&mut app, &ctx, 0.05);
            }
            at(&mut app, &ctx, 0.1, down.clone());
            if soon {
                lands(&mut app, &ctx, 0.15);
            }
            at(&mut app, &ctx, 0.2, up.clone());
            at(&mut app, &ctx, 0.35, down.clone());
            at(&mut app, &ctx, 0.4, up.clone());
            settled(&mut app, &ctx, "the recording");
            assert_eq!(capture_of(&app).placed(), [None; 2], "way {k}, soon {soon}");
            // The next is a click on the recording.
            at(&mut app, &ctx, 1.0, down);
            at(&mut app, &ctx, 1.1, up);
            until(&mut app, &ctx, "a cursor", |app| {
                capture_of(app).placed()[0].is_some()
            });
        }
    }
}

/// Tabs come and go under the pointer in their row, where each click is one.
#[test]
fn quick_clicks_in_the_row_of_tabs_each_count() {
    let ctx = desktop_context();
    let mut app = app(None);
    for what in [Do::New, Do::New, Do::Show(0)] {
        app.tabs_do(&ctx, what);
    }
    let first = comes_with(&mut app, &ctx, "Close").center();
    for events in [click(first), click(first)].concat() {
        at(&mut app, &ctx, 0.0, events);
    }
    assert_eq!(app.behind.count(), 1);
}
