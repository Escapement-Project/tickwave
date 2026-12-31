//! The recordings of a set, listed in a tab that opens one of them at a time.

use super::carrying::{edit, note};
use super::entries::{
    CTRL, LEAST, WIDE, after, capture_of, dropped, find, focused, labels, tapped,
};
use super::unopened::{names, says};
use super::*;
use crate::annotation_edit::Elsewhere;
use crate::explain::Failure;
use crate::leaving::Unsaved;
use crate::opening::{Opens, Received};
use crate::testing::{HANGS, Node, click, fixture_bytes};
use egui::Rect;
use egui::accesskit::Role;

const LIST: &str = "Back to the list";
const CUT: &str = "cut.tickwave, Cut off before its end";
const ENERGY: &str = "energy.tickwave, 30.0 ms, 6 channels";
const NONE: &str = "none.tickwave, It doesn't open";
const OVERLAID: &str = "overlaid.tickwave, 40.0 ms, 6 channels, with its annotations";
const ROWS: [&str; 4] = [CUT, ENERGY, NONE, OVERLAID];

/// An app with four recordings dropped on it, one with a sidecar, one cut off and one that is none, and
/// what it shows once all four have been read.
fn listing() -> (tempfile::TempDir, Context, App, Vec<Node>) {
    let dir = copies(&[
        ("energy.tickwave", "energy.tickwave"),
        ("overlaid.tickwave", "overlaid.tickwave"),
        ("overlaid.annotations.toml", "overlaid.annotations.toml"),
    ]);
    let cut = &fixture_bytes("swd50-cut.tickwave")[..60_000];
    std::fs::write(dir.path().join("cut.tickwave"), cut).unwrap();
    std::fs::write(dir.path().join("none.tickwave"), "words").unwrap();
    let ctx = desktop_context();
    let mut app = app(None);
    dropping(&mut app, &ctx, &[dir.path().to_path_buf()]);
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    assert!(says(
        &nodes,
        "There are 4 recordings here. Choose one to open:"
    ));
    let nodes = read(&mut app, &ctx, WIDE);
    (dir, ctx, app, nodes)
}

/// Frames until each has said what it is, and the nodes of the last.
fn read(app: &mut App, ctx: &Context, size: egui::Vec2) -> Vec<Node> {
    let t = std::time::Instant::now();
    loop {
        let nodes = after(app, ctx, size, vec![]);
        if ROWS.iter().all(|row| says(&nodes, row)) {
            return nodes;
        }
        assert!(t.elapsed() < HANGS, "{:?}", labels(&nodes));
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// Presses the row or the button called `words` and waits for what that opens; what shows then.
fn chosen(app: &mut App, ctx: &Context, nodes: &[Node], words: &str) -> Vec<Node> {
    after(app, ctx, WIDE, click(find(nodes, words).rect.center()));
    run_until(app, ctx, WIDE, words, |app| app.tab.opening.is_none());
    after(app, ctx, WIDE, vec![])
}

/// Each stands in the order of their names, by how long it is and how many channels it has, or why that
/// can't be said, one under the other within the window. The one pressed opens in the list's tab, with
/// its sidecar.
#[test]
fn each_says_what_it_is_and_opens_in_the_lists_tab() {
    let (dir, ctx, mut app, nodes) = listing();
    assert_eq!(names(&app), ["4 recordings"]);
    assert!(!says(&nodes, LIST));
    for (size, nodes) in [(WIDE, nodes), (LEAST, after(&mut app, &ctx, LEAST, vec![]))] {
        let at = ROWS.map(|row| find(&nodes, row).rect);
        assert!(at.windows(2).all(|two| two[0].bottom() < two[1].top()));
        let window = Rect::from_min_size(egui::Pos2::ZERO, size);
        assert!(
            at.iter()
                .all(|at| window.x_range().contains(at.left()) && at.right() <= size.x)
        );
    }
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    chosen(&mut app, &ctx, &nodes, "overlaid");
    assert_eq!(names(&app), ["overlaid.tickwave"]);
    let beside = dir.path().join("overlaid.annotations.toml");
    assert_eq!(capture_of(&app).sidecar_path(), Some(&*beside));
}

/// The way back from one of them, at its name, shows the list over it: it keeps what isn't saved, has
/// the focus and an edge there, and pressing it or Back shows it again. Another asks before it takes
/// its place.
#[test]
fn the_list_comes_back_over_the_one_that_is_open() {
    let (_dir, ctx, mut app, nodes) = listing();
    chosen(&mut app, &ctx, &nodes, "energy");
    edit(&mut app, &ctx, note(0, "here", (510_000, 520_000), &[]));
    let list = |app: &mut App| {
        let nodes = dropped(app, &ctx, WIDE);
        let entry = find(&nodes, "Back to the list of 4 recordings").rect;
        after(app, &ctx, WIDE, click(entry.center()))
    };
    for back in [ENERGY, "Back to energy.tickwave"] {
        let nodes = list(&mut app);
        let on = ROWS.map(|row| find(&nodes, row).on);
        assert_eq!(on, [false, true, false, false]);
        assert_eq!(focused(&nodes), ENERGY);
        assert_eq!(names(&app), ["energy.tickwave"], "{back}");
        chosen(&mut app, &ctx, &nodes, back);
        assert!(!app.tab.lists(), "{back}");
        assert!(capture_of(&app).editing_changed());
    }
    let nodes = list(&mut app);
    let nodes = chosen(&mut app, &ctx, &nodes, "overlaid");
    let leaving = &app.tab.leaving;
    assert!(matches!(leaving, Some(Leave::Open(Next::Member(3)))));
    assert!(says(&nodes, LOSE_ON_OPEN.english()));
}

/// Over the list nothing of the recording under it shows, what it says neither, and the key for an
/// address goes to the list's own field.
#[test]
fn the_list_has_the_window_to_itself() {
    let (dir, ctx, mut app, nodes) = listing();
    chosen(&mut app, &ctx, &nodes, "energy");
    edit(&mut app, &ctx, note(0, "here", (510_000, 520_000), &[]));
    crate::testing::set_save_to(&ctx, dir.path().join("no such folder/copy.tickwave"));
    let copy = Command::Save(Some(Elsewhere::Copy));
    app.act(&ctx, &eframe::Frame::_new_kittest(), copy);
    run_until(&mut app, &ctx, WIDE, "why not", |app| {
        capture_of(app).failure().is_some()
    });
    let why = capture_of(&app).failure().unwrap();
    for over in [false, true] {
        if over {
            app.tab.list();
        }
        let nodes = after(&mut app, &ctx, WIDE, vec![]);
        assert_eq!(
            [&*why, "Send it"].map(|words| says(&nodes, words)),
            [!over; 2]
        );
    }
    let nodes = after(&mut app, &ctx, WIDE, vec![tapped(egui::Key::L, CTRL)]);
    assert!(app.shared.address.is_none());
    assert!(nodes.iter().any(|n| n.focused && n.role == Role::TextInput));
}

/// One that doesn't open says why in the list's tab, and has the way back to the list, which has the
/// way back to the one that is open.
#[test]
fn one_that_does_not_open_goes_back_to_the_list() {
    let (_dir, ctx, mut app, nodes) = listing();
    let why = "none.tickwave isn't a tickwave recording. The viewer reads .tickwave files, and \
               converts a capture into one first.";
    let nodes = chosen(&mut app, &ctx, &nodes, "none");
    assert!(says(&nodes, why));
    assert!(!says(&nodes, ENERGY));
    let nodes = chosen(&mut app, &ctx, &nodes, LIST);
    assert!(says(&nodes, ENERGY) && !says(&nodes, LIST) && !says(&nodes, why));
    assert_eq!(names(&app), ["4 recordings"]);

    chosen(&mut app, &ctx, &nodes, "energy");
    app.tab.list();
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    let nodes = chosen(&mut app, &ctx, &nodes, "none");
    let nodes = chosen(&mut app, &ctx, &nodes, LIST);
    chosen(&mut app, &ctx, &nodes, "Back to energy");
    assert!(!app.tab.lists());
    assert_eq!(app.tab.error, None);
}

/// What is opening is said where another could be chosen, with what stops it, and the list stands
/// still.
#[test]
fn the_list_stands_still_while_one_opens() {
    let (_dir, ctx, mut app, nodes) = listing();
    let at = |nodes: &[Node]| ROWS.map(|row| find(nodes, row).rect);
    let address = |nodes: &[Node]| find(nodes, "Its sidecar").rect;
    let (was, under) = (at(&nodes), address(&nodes));
    let what = Opens {
        name: "slow.tickwave".into(),
        address: true,
        ..Opens::default()
    };
    let never = |_: &Context, stop: &AtomicBool, _: &Received| {
        while !stop.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        Err(Failure::Unfinished {
            name: String::new(),
        })
    };
    app.tab.opening = Some(Opening::start(&ctx, what, Unsaved::default(), never).unwrap());
    comes(&mut app, &ctx, "Stop");
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    assert!(!says(&nodes, "Choose files"));
    assert_eq!((at(&nodes), address(&nodes)), (was, under));
    let nodes = chosen(&mut app, &ctx, &nodes, "Stop");
    assert!(says(&nodes, "Choose files"));
    assert_eq!((at(&nodes), address(&nodes)), (was, under));
}

/// Annotations dropped on the one that is open go with it, and leave it its list.
#[test]
fn annotations_dropped_on_one_leave_its_list() {
    let (dir, ctx, mut app, nodes) = listing();
    chosen(&mut app, &ctx, &nodes, "energy");
    let hand = dir.path().join("overlaid.annotations.toml");
    dropping(&mut app, &ctx, &[hand]);
    run_until(&mut app, &ctx, WIDE, "the annotations", |app| {
        app.tab.opening.is_none()
    });
    let nodes = dropped(&mut app, &ctx, WIDE);
    find(&nodes, "Back to the list of 4 recordings");
}
