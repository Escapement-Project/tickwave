//! A tab with nothing open: the one place to drop a capture on or choose one from, an address, those
//! opened before as they look, and the examples.

use std::time::Instant;

use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, Rect, Shape};

use super::adding::showing;
use super::carrying::{edit, note};
use super::converting::settled;
use super::entries::{CTRL, LEAST, WIDE, after, drawn, find, labels, sent, tapped};
use super::recent::{kept, listing, open, text};
use super::*;
use crate::source::Source;
use crate::testing::{Node, click, fixture};

const EXAMPLES: [(&str, &str); 2] = [
    (
        "A debug probe starting an SWD session",
        "524 ms, 2 channels",
    ),
    (
        "An SWD bus on a mixed-signal analyser's analog inputs",
        "50.0 µs, 3 channels",
    ),
];
const SIDECAR: &str = "Its sidecar's address, if it has one";

/// How many shapes of a trace lie in `at`, of what a frame of `events` paints.
fn traces(app: &mut App, ctx: &Context, at: Rect) -> usize {
    let out = drawn(app, ctx, WIDE, vec![]);
    let of = |shape: &egui::epaint::ClippedShape| {
        let traces = matches!(shape.shape, Shape::Mesh(_) | Shape::Vec(_));
        traces && at.contains_rect(shape.shape.visual_bounding_rect())
    };
    let count = out.shapes.iter().filter(|shape| of(shape)).count();
    out.drop_without_applying_deltas();
    count
}

/// Frames until a node's name starts with `words`, and those of the last.
fn waits(app: &mut App, ctx: &Context, size: egui::Vec2, words: &str) -> Vec<Node> {
    let t = Instant::now();
    loop {
        let nodes = sent(app, ctx, size, vec![]);
        if nodes.iter().any(|n| n.label.starts_with(words)) {
            return nodes;
        }
        let shown = labels(&nodes);
        assert!(t.elapsed() < crate::testing::HANGS, "{words} in {shown:?}");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// Files and a folder are chosen from one button, the folder behind its ▾, in the middle of the window,
/// and by neither while one is being chosen.
#[test]
fn files_or_a_folder_are_chosen_in_the_middle() {
    let ctx = desktop_context();
    let ways = ["Choose files", "More ways to choose"];
    for folder in [false, true] {
        let mut app = app(None);
        let nodes = after(&mut app, &ctx, WIDE, vec![]);
        let [files, more] = ways.map(|way| find(&nodes, way));
        assert!(!files.off && !more.off);
        assert_eq!(files.rect.right(), more.rect.left());
        let middle = (files.rect.left() + more.rect.right()) / 2.0;
        assert!((middle - WIDE.x / 2.0).abs() <= 1.0, "{middle}");
        if folder {
            let nodes = after(&mut app, &ctx, WIDE, click(more.rect.center()));
            let folder = find(&nodes, "Choose a folder").rect.center();
            after(&mut app, &ctx, WIDE, click(folder));
        } else {
            after(&mut app, &ctx, WIDE, click(files.rect.center()));
        }
        let wants = &app.tab.dialog.as_ref().unwrap().wants;
        match folder {
            true => assert!(matches!(wants, Wants::Folder { add: false })),
            false => assert!(matches!(wants, Wants::Files { add: false })),
        }
        let nodes = after(&mut app, &ctx, WIDE, vec![]);
        for way in ways.into_iter().chain(["Open", EXAMPLES[0].0]) {
            assert!(find(&nodes, way).off, "{way}");
        }
    }
}

/// Files held over the window light the place, and leave it as it was.
#[test]
fn files_held_over_the_window_light_the_place() {
    let ctx = desktop_context();
    let mut app = app(None);
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    let files = find(&nodes, "Choose files").rect;
    let mut ground = |held: bool| {
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, WIDE)),
            ..Default::default()
        };
        input
            .hovered_files
            .extend(held.then(egui::HoveredFile::default));
        let mut eframe = eframe::Frame::_new_kittest();
        let out = ctx.run_ui(input, |ui| eframe::App::ui(&mut app, ui, &mut eframe));
        let mut shapes = Vec::new();
        for shape in &out.shapes {
            match &shape.shape {
                Shape::Vec(more) => shapes.extend(more.clone()),
                one => shapes.push(one.clone()),
            }
        }
        out.drop_without_applying_deltas();
        let around = |shape: &Shape| match shape {
            Shape::Rect(r) if r.rect.contains_rect(files) => {
                (r.rect.width() == EMPTY_WIDTH).then_some(r.fill)
            }
            _ => None,
        };
        shapes.iter().find_map(around).expect("the place")
    };
    let was = ground(false);
    assert_ne!(ground(true), was);
    assert_eq!(ground(false), was);
}

/// Each of those opened before stands with its traces, its length and how many channels it has, which a
/// file beside the settings keeps: a later window lists it without the recording. Clear the list
/// forgets how they look too.
#[test]
fn what_was_opened_before_is_listed_as_it_looks() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("energy.tickwave");
    std::fs::copy(fixture("energy.tickwave"), &copy).unwrap();
    let beside = dir.path().join("tickwave-viewer-recent.json");
    let looks = || std::fs::read_to_string(&beside).unwrap_or_default();
    let mut first = listing(dir.path(), &[]);
    dropping(&mut first, &ctx, std::slice::from_ref(&copy));
    open(&mut first, &ctx, "the recording");
    run_until(&mut first, &ctx, WIDE, "how it looks", |_| {
        looks().contains("energy.tickwave")
    });
    first.tabs_do(&ctx, Do::New);
    let listed = "energy.tickwave, 30.0 ms, 6 channels";
    let row = find(&waits(&mut first, &ctx, WIDE, listed), listed).rect;
    let drawn = traces(&mut first, &ctx, row);
    assert!(drawn > 0);
    drop(first);
    std::fs::remove_file(&copy).unwrap();

    let ctx = desktop_context();
    let mut again = listing(dir.path(), &[]);
    let nodes = after(&mut again, &ctx, WIDE, vec![]);
    let there = find(&nodes, listed);
    assert_eq!((there.rect, &there.says), (row, &text(&copy)));
    assert_eq!(traces(&mut again, &ctx, row), drawn);
    let clear = find(&nodes, "Clear the list").rect.center();
    after(&mut again, &ctx, WIDE, click(clear));
    assert!(!looks().contains("energy"), "{}", looks());
}

/// One that another window took off the list while it was being drawn isn't put back.
#[test]
fn one_no_longer_listed_isnt_kept() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let swd = fixture("identify-swd.tickwave");
    let settings = Some(dir.path().join("tickwave-viewer.json"));
    let mut list = Recent::load(settings.clone());
    let places = [text(&swd), "/elsewhere/another.tickwave".to_owned()];
    for place in &places {
        list.add(place);
    }
    Recent::load(settings).remove(&places[0]);
    // The second is of the same recording, by another name: it is drawn after the first.
    let looks = || std::fs::read_to_string(dir.path().join("tickwave-viewer-recent.json"));
    let t = Instant::now();
    while !looks().is_ok_and(|kept| kept.contains(&places[1])) {
        assert!(t.elapsed() < crate::testing::HANGS, "{:?}", looks());
        for place in &places {
            list.draw(&ctx, place, &Source::File(swd.clone()));
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(!looks().unwrap().contains("identify-swd"));
}

/// An example opens in this tab with its notes and its decoder, which find what they are about. It
/// isn't one of those opened before, and its first Save asks where.
#[test]
fn an_example_opens_where_it_is_pressed() {
    let ctx = desktop_context();
    for (k, (says, facts)) in EXAMPLES.into_iter().enumerate() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = listing(dir.path(), &[text(&fixture("energy.tickwave"))]);
        let card = format!("{says}, {facts}");
        let nodes = waits(&mut app, &ctx, WIDE, &card);
        let at = find(&nodes, &card).rect;
        assert!(traces(&mut app, &ctx, at) > 0, "{says}");
        after(&mut app, &ctx, WIDE, click(at.center()));
        open(&mut app, &ctx, says);
        settled(&mut app, &ctx, says);
        assert_eq!(app.behind.count(), 1);
        assert_eq!(kept(dir.path()).len(), 1);
        assert_eq!(app.tab.error, None);
        let capture = app.tab.capture.as_ref().unwrap();
        assert_eq!(capture.annotation_failure(), None);
        let notes = capture.annotations();
        assert_eq!(notes, [5, 0][k], "{says}");
        assert_eq!(capture.source.file(), None);

        // As a recording of the reader's own: this one is no file of theirs.
        let to = dir.path().join("mine.tickwave");
        crate::testing::set_save_to(&ctx, to.clone());
        edit(&mut app, &ctx, note(notes, "mine", (100, 200), &[]));
        after(&mut app, &ctx, WIDE, vec![tapped(Key::S, CTRL)]);
        run_until(&mut app, &ctx, WIDE, "the save", |_| to.exists());
        let mine = showing(&ctx, &to);
        let mine = mine.tab.capture.as_ref().unwrap();
        assert_eq!(mine.annotation_failure(), None);
        assert_eq!(mine.annotations(), notes + 1);
    }
}

/// An address is typed in the tab, where Ctrl+L puts the focus: Enter opens it with the sidecar given
/// under it, and what is no address says so and has the focus back.
#[test]
fn an_address_is_typed_where_nothing_is_open() {
    let names = ["overlaid.tickwave", "overlaid.annotations.toml"];
    let files = names.map(|name| (name.to_owned(), crate::testing::fixture_bytes(name)));
    let server = site(files.into());
    let ctx = desktop_context();
    let mut app = app(None);
    let typed = |words: &str| vec![Event::Text(words.into())];
    let enter = || tapped(Key::Enter, Modifiers::NONE);
    let nodes = after(&mut app, &ctx, WIDE, vec![tapped(Key::L, CTRL)]);
    assert!(app.shared.address.is_none());
    let typing = |nodes: &[Node]| {
        let on = nodes.iter().find(|n| n.focused).map(|n| (n.role, n.rect));
        on.filter(|(role, _)| *role == Role::TextInput)
    };
    let field = typing(&nodes).expect("the address's field");
    assert!(field.1.top() > find(&nodes, "Choose files").rect.bottom());
    // Nothing yet, by the button and the key.
    let button = find(&nodes, "Open").rect.center();
    for tries in [click(button), vec![enter()], vec![typed("e.org"), enter()]] {
        app.tab.error = None;
        let nodes = after(&mut app, &ctx, WIDE, tries);
        assert_eq!(app.tab.error.as_deref(), Some(NOT_AN_ADDRESS.english()));
        assert_eq!(typing(&nodes), Some(field));
        assert!(nodes.iter().any(|n| n.value == NOT_AN_ADDRESS.english()));
    }
    let all = tapped(Key::A, CTRL);
    let url = server.url("/f/overlaid.tickwave");
    let nodes = after(&mut app, &ctx, WIDE, vec![all, typed(&url)]);
    let fold = find(&nodes, SIDECAR).rect.center();
    after(&mut app, &ctx, WIDE, click(fold));
    // It unfolds over a few frames.
    let nodes = after(&mut app, &ctx, WIDE, vec![vec![]; 30]);
    let by = |n: &&Node| n.role == Role::TextInput && n.label == SIDECAR;
    let at = nodes.iter().find(by).expect("its field").rect.center();
    let url = server.url("/f/overlaid.annotations.toml");
    after(&mut app, &ctx, WIDE, click(at));
    after(&mut app, &ctx, WIDE, vec![typed(&url), enter()]);
    open(&mut app, &ctx, "the address");
    settled(&mut app, &ctx, "its notes");
    let capture = app.tab.capture.as_ref().expect("opened");
    assert_eq!(capture.source.name(), "overlaid.tickwave");
    assert_eq!(capture.annotation_failure(), None);
    assert_eq!(capture.annotations(), 1);
}

/// What is under way, and what comes of it, stands where captures are dropped, and nothing else moves.
/// A window begun with a recording says that alone, until it is stopped.
#[test]
fn nothing_moves_as_something_opens() {
    if !generated("swd-long.tickwave") {
        return;
    }
    let ctx = desktop_context();
    for begun in [false, true] {
        let (_server, _spools, mut app) = dribbling(&ctx);
        let still = |nodes: &[Node]| -> Vec<(String, Rect)> {
            let rest = ["Open", SIDECAR, EXAMPLES[0].0, EXAMPLES[1].0, "Settings"];
            let there = nodes
                .iter()
                .filter(|n| rest.iter().any(|r| n.label.starts_with(r)));
            let there = there.filter(|n| !n.label.starts_with("Opening"));
            there
                .map(|n| (n.label[..4].to_owned(), n.rect))
                .collect::<Vec<_>>()
        };
        let opening = app.tab.opening.take();
        let before = match begun {
            false => still(&after(&mut app, &ctx, WIDE, vec![])),
            true => Vec::new(),
        };
        app.tab.opening = opening;
        let nodes = waits(&mut app, &ctx, WIDE, "Stop");
        let foot = still(&nodes).len();
        if begun {
            assert_eq!(foot, 1, "the foot alone: {:?}", labels(&nodes));
        } else {
            assert_eq!(foot, 5);
            assert_eq!(still(&nodes), before);
        }
        assert!(!labels(&nodes).contains(&"Choose files"));
        let stop = find(&nodes, "Stop").rect.center();
        let nodes = after(&mut app, &ctx, WIDE, click(stop));
        assert_eq!(still(&nodes).len(), 5);
        if !begun {
            assert_eq!(still(&nodes), before);
        }
    }
}

/// Everything there is within the narrowest window, two side by side where there is room, and comes in
/// sight as the keys get to it.
#[test]
fn a_small_window_has_all_of_it() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let places = ["identify-swd.tickwave", "energy.tickwave"].map(|n| text(&fixture(n)));
    let mut app = listing(dir.path(), &places);
    let pairs = [
        ["identify-swd.tickwave", "energy.tickwave"],
        EXAMPLES.map(|(says, _)| says),
    ];
    for (size, beside) in [(WIDE, true), (LEAST, false)] {
        let nodes = after(&mut app, &ctx, size, vec![]);
        for pair in pairs {
            let [one, two] = pair.map(|name| find(&nodes, name).rect);
            assert!(!one.intersects(two));
            assert_eq!(one.top() == two.top(), beside, "{pair:?}");
            assert_eq!(one.left() == two.left(), !beside, "{pair:?}");
        }
        for node in &nodes {
            let across = 0.0..=size.x;
            assert!(across.contains(&node.rect.left()), "{node:?}");
            assert!(across.contains(&node.rect.right()), "{node:?}");
        }
    }
    let sight = Rect::from_min_size(egui::Pos2::ZERO, LEAST);
    let last = EXAMPLES[1].0;
    let mut went = Vec::new();
    loop {
        after(
            &mut app,
            &ctx,
            LEAST,
            vec![tapped(Key::Tab, Modifiers::NONE)],
        );
        // What a press scrolled to slides there.
        let nodes = after(&mut app, &ctx, LEAST, vec![vec![]; 30]);
        let on = nodes.iter().find(|n| n.focused).expect("something");
        assert!(sight.contains_rect(on.rect.shrink(1.0)), "{on:?}");
        went.push(on.label.clone());
        if on.label.starts_with(last) {
            break;
        }
        assert!(went.len() < 30, "{went:?}");
    }
    for name in ["Choose files", "More ways", SIDECAR, "energy.tickwave"] {
        assert!(went.iter().any(|w| w.starts_with(name)), "{name}: {went:?}");
    }
    after(
        &mut app,
        &ctx,
        LEAST,
        vec![tapped(Key::Enter, Modifiers::NONE)],
    );
    open(&mut app, &ctx, last);
    assert_eq!(app.tab.name(), "session50-cut.tickwave");
}
