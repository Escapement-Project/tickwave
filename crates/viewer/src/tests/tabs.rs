//! The row of tabs, through the window's own frames: by its keys and the pointer, and what it asks
//! before one goes, or the window with all of them.

use eframe::egui::{Event, Key, Modifiers, PointerButton, pos2};

use super::carrying::{edit, note};
use super::menus::{WIDE, after, find, tapped};
use super::*;
use crate::testing::{Node, fixture};

const CTRL: Modifiers = Modifiers {
    ctrl: true,
    command: true,
    ..Modifiers::NONE
};

/// A window with the fixtures `names` open, each in its tab, the last in front.
fn window(names: &[&str]) -> (Context, App) {
    let ctx = desktop_context();
    let mut app = app(None);
    for name in names {
        let dropped = fixture(name);
        frame(&mut app, &ctx, vec![], false, Some(&dropped)).drop_without_applying_deltas();
        run_until(&mut app, &ctx, SIZE, name, |app| app.tab.opening.is_none());
        assert_eq!(app.tab.error, None, "{name}");
    }
    (ctx, app)
}

/// The names in the row, the one in front in brackets.
fn row(app: &App) -> String {
    let names = (app.behind.row(&app.tab).enumerate()).map(|(k, tab)| {
        let name = tab.name().replace(".tickwave", "");
        match k == app.behind.place() {
            true => format!("[{name}]"),
            false => name,
        }
    });
    names.collect::<Vec<_>>().join(" ")
}

const THREE: [&str; 3] = [
    "energy.tickwave",
    "phased.tickwave",
    "identify-swd.tickwave",
];

fn tab<'a>(nodes: &'a [Node], name: &str) -> &'a Node {
    let role = egui::accesskit::Role::Tab;
    (nodes.iter())
        .find(|n| n.role == role && n.label.starts_with(name))
        .unwrap_or_else(|| panic!("no tab {name}"))
}

#[test]
fn keys_go_along_the_row_and_open_and_shut() {
    let (ctx, mut app) = window(&THREE);
    let mut press = |key, held: Modifiers| {
        after(&mut app, &ctx, WIDE, vec![tapped(key, held)]);
        row(&app)
    };
    let back = CTRL | Modifiers::SHIFT;
    assert_eq!(press(Key::Tab, CTRL), "[energy] phased identify-swd");
    assert_eq!(press(Key::Tab, back), "energy phased [identify-swd]");
    assert_eq!(press(Key::Num2, CTRL), "energy [phased] identify-swd");
    assert_eq!(press(Key::Num9, CTRL), "energy [phased] identify-swd");
    assert_eq!(press(Key::W, CTRL), "energy [identify-swd]");
    assert_eq!(press(Key::W, CTRL), "[energy]");
    assert_eq!(press(Key::T, CTRL), "energy [New tab]");
    assert_eq!(press(Key::Num1, CTRL), "[energy] New tab");
    assert_eq!(press(Key::W, CTRL), "[New tab]");
}

/// Shut, the last leaves the empty page, and the empty page's own shutting is the window's.
#[test]
fn the_empty_page_alone_takes_the_window_with_it() {
    let (ctx, mut app) = window(&THREE[..1]);
    let mut shuts = || {
        let mut told = Vec::new();
        for events in [tapped(Key::W, CTRL), vec![]] {
            told.extend(commands(frame(&mut app, &ctx, events, false, None)));
        }
        (told.contains(&egui::ViewportCommand::Close), row(&app))
    };
    assert_eq!(shuts(), (false, "[New tab]".into()));
    assert_eq!(shuts(), (true, "[New tab]".into()));
}

#[test]
fn the_pointer_shows_shuts_and_moves_them() {
    let (ctx, mut app) = window(&THREE);
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    let at = |name: &str| tab(&nodes, name).rect.left_center() + egui::vec2(20.0, 0.0);
    after(&mut app, &ctx, WIDE, crate::testing::click(at("energy")));
    assert_eq!(row(&app), "[energy] phased identify-swd");

    // Dragged past the last one's middle, held, and let go.
    let button = |at, pressed| Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let (from, to) = (at("energy"), tab(&nodes, "identify").rect.right_center());
    let steps = (1..=6).map(|k| vec![Event::PointerMoved(from.lerp(to, k as f32 / 6.0))]);
    let mut drag = vec![vec![Event::PointerMoved(from)], vec![button(from, true)]];
    drag.extend(steps);
    drag.push(vec![button(to, false)]);
    after(&mut app, &ctx, WIDE, drag);
    assert_eq!(row(&app), "phased identify-swd [energy]");

    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    let cross = find(&nodes, "Close identify-swd").rect.center();
    after(&mut app, &ctx, WIDE, crate::testing::click(cross));
    assert_eq!(row(&app), "phased [energy]");
    let middle = |pressed| Event::PointerButton {
        pos: pos2(40.0, 22.0),
        button: PointerButton::Middle,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let events = vec![
        vec![Event::PointerMoved(pos2(40.0, 22.0))],
        vec![middle(true)],
        vec![middle(false)],
    ];
    after(&mut app, &ctx, WIDE, events);
    assert_eq!(row(&app), "[energy]");
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    let plus = find(&nodes, "New tab").rect.center();
    after(&mut app, &ctx, WIDE, crate::testing::click(plus));
    assert_eq!(row(&app), "energy [New tab]");
}

/// The row is the first that Tab comes to, at the tab in front. The arrows go along it from there, the
/// focus with them.
#[test]
fn the_arrows_take_the_focus_along() {
    let (ctx, mut app) = window(&THREE);
    let focused = |nodes: &[Node]| nodes.iter().find(|n| n.focused).map(|n| n.label.clone());
    let nodes = after(
        &mut app,
        &ctx,
        WIDE,
        vec![tapped(Key::Tab, Modifiers::NONE)],
    );
    assert_eq!(focused(&nodes).as_deref(), Some("identify-swd.tickwave"));
    let press = |app: &mut App, key| {
        let nodes = after(app, &ctx, WIDE, vec![tapped(key, Modifiers::NONE)]);
        (row(app), focused(&nodes))
    };
    let on = |row: &str, name: &str| (row.to_owned(), Some(format!("{name}.tickwave")));
    let left = press(&mut app, Key::ArrowLeft);
    assert_eq!(left, on("energy [phased] identify-swd", "phased"));
    let left = press(&mut app, Key::ArrowLeft);
    assert_eq!(left, on("[energy] phased identify-swd", "energy"));
    let right = press(&mut app, Key::ArrowRight);
    assert_eq!(right, on("energy [phased] identify-swd", "phased"));
}

fn changed(app: &mut App, ctx: &Context) {
    edit(app, ctx, note(0, "a-note", (100, 200), &[]));
}

fn asked(app: &mut App, ctx: &Context) -> Option<String> {
    quiet(app, ctx);
    let said = quiet(app, ctx);
    let question = |(words, _): (String, _)| words.ends_with("lose them?").then_some(words);
    said.into_iter().find_map(question)
}

/// One that would lose something comes to the front to ask, by its name. Keep editing keeps it
/// there; Close without saving takes it, and nothing else.
#[test]
fn shutting_one_that_isnt_saved_asks_by_its_name() {
    let (ctx, mut app) = window(&THREE);
    app.tabs_do(&ctx, Do::Show(1));
    changed(&mut app, &ctx);
    app.tabs_do(&ctx, Do::Show(0));
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    tab(&nodes, "phased.tickwave, not saved");
    let words = "phased.tickwave has changes to its annotations that aren't saved. Close it and \
                 lose them?";
    app.tabs_do(&ctx, Do::Shut(1));
    assert_eq!(row(&app), "energy [phased] identify-swd");
    assert_eq!(asked(&mut app, &ctx).as_deref(), Some(words));
    // The row waits for the answer.
    after(&mut app, &ctx, WIDE, vec![tapped(Key::Num1, CTRL)]);
    assert_eq!(row(&app), "energy [phased] identify-swd");
    press(&mut app, &ctx, "Keep editing");
    assert_eq!(row(&app), "energy [phased] identify-swd");
    app.tabs_do(&ctx, Do::Shut(1));
    quiet(&mut app, &ctx);
    press(&mut app, &ctx, "Close without saving");
    assert_eq!(row(&app), "energy [identify-swd]");
}

/// The window's close asks about one that isn't saved in front, and of several at once by their
/// names.
#[test]
fn closing_the_window_asks_about_all_that_isnt_saved() {
    let stays = egui::ViewportCommand::CancelClose;
    let close = |app: &mut App, ctx: &Context| commands(frame(app, ctx, vec![], true, None));
    let (ctx, mut app) = window(&THREE);
    assert!(!close(&mut app, &ctx).contains(&stays));
    changed(&mut app, &ctx);
    app.tabs_do(&ctx, Do::Show(0));
    assert!(close(&mut app, &ctx).contains(&stays));
    assert_eq!(row(&app), "energy phased [identify-swd]");
    assert_eq!(asked(&mut app, &ctx).as_deref(), Some(LOSE_ON_CLOSE));
    press(&mut app, &ctx, "Keep editing");

    app.tabs_do(&ctx, Do::Show(0));
    changed(&mut app, &ctx);
    assert!(close(&mut app, &ctx).contains(&stays));
    let words = "energy.tickwave and identify-swd.tickwave have changes that aren't saved. Close \
                 the window and lose them?";
    assert_eq!(asked(&mut app, &ctx).as_deref(), Some(words));
    press(&mut app, &ctx, "Keep editing");
    assert_eq!(asked(&mut app, &ctx), None);
    assert!(close(&mut app, &ctx).contains(&stays));
    quiet(&mut app, &ctx);
    let at = {
        let said = quiet(&mut app, &ctx);
        let (_, at) = (said.iter().find(|(l, _)| l == "Close without saving")).unwrap();
        at.center()
    };
    let mut told = Vec::new();
    for events in crate::testing::click(at) {
        told.extend(commands(frame(&mut app, &ctx, events, false, None)));
    }
    assert!(told.contains(&egui::ViewportCommand::Close));
    assert!(!close(&mut app, &ctx).contains(&stays), "it was asked");
}

/// One opens while another is in front, and stays behind. Cancel, on one that a tab was made for,
/// takes that tab away and goes back to the one that asked.
#[test]
fn an_open_goes_on_behind_and_a_stopped_one_takes_its_tab() {
    let (ctx, mut app) = window(&THREE[..2]);
    let dropped = fixture(THREE[2]);
    frame(&mut app, &ctx, vec![], false, Some(&dropped)).drop_without_applying_deltas();
    app.tabs_do(&ctx, Do::Show(0));
    let behind = |app: &App| app.behind.row(&app.tab).nth(2).unwrap().capture.is_some();
    run_until(&mut app, &ctx, SIZE, "the one behind", behind);
    assert_eq!(row(&app), "[energy] phased identify-swd");

    let capture = crate::testing::fixtures().join("../../testdata/import/demo-logic.vcd");
    frame(&mut app, &ctx, vec![], false, Some(&capture)).drop_without_applying_deltas();
    assert_eq!(app.behind.place(), 3);
    assert!(app.tab.opening.is_some());
    app.act(&ctx, &eframe::Frame::_new_kittest(), Command::Stop);
    assert_eq!(row(&app), "[energy] phased identify-swd");
}

/// What the reader left in a tab behind is kept as the window closes, as in the one in front.
#[test]
fn where_the_reader_left_off_is_kept_in_every_tab() {
    let dir = tempfile::tempdir().unwrap();
    let kept = || Memory::new(Some(dir.path().join("left.json")));
    let stretch = |k: usize| 1_000 * (k as i64 + 1)..500_000 * (k as i64 + 1);
    let (_, mut app) = window(&THREE[..2]);
    app.shared.left = kept();
    for (k, tab) in app.behind.row_mut(&mut app.tab).enumerate() {
        tab.capture.as_mut().unwrap().set_window(stretch(k));
    }
    drop(app);
    let ctx = desktop_context();
    let mut app = self::app(None);
    app.shared.left = kept();
    for (k, name) in THREE[..2].iter().enumerate() {
        frame(&mut app, &ctx, vec![], false, Some(&fixture(name))).drop_without_applying_deltas();
        run_until(&mut app, &ctx, SIZE, name, |app| app.tab.opening.is_none());
        let window = app.tab.capture.as_ref().unwrap().window();
        assert_eq!(window, Some(stretch(k)), "{name}");
    }
}
