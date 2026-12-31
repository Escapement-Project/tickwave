//! The row of tabs, through the window's own frames: by its keys and the pointer, and what it asks
//! before one goes, or the window with all of them.

use eframe::egui::{Event, Key, Modifiers, PointerButton, pos2};
use escapement_tickwave_egui::view::format::annotations::persistence::Edge;

use super::carrying::{capture, edit, lay, note};
use super::entries::{WIDE, after, find, tapped};
use super::*;
use crate::handed::Given;
use crate::reopened::{Reopened, TABS};
use crate::testing::{Node, fixture};

const CTRL: Modifiers = Modifiers {
    ctrl: true,
    command: true,
    ..Modifiers::NONE
};

/// A window with the fixtures `names` open, each in its tab, the last in front.
pub(super) fn window(names: &[&str]) -> (Context, App) {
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
    let (ctx, mut app) = window(&[THREE[2], THREE[0], THREE[1]]);
    assert!(!close(&mut app, &ctx).contains(&stays));
    changed(&mut app, &ctx);
    app.tabs_do(&ctx, Do::Show(1));
    assert!(close(&mut app, &ctx).contains(&stays));
    assert_eq!(row(&app), "identify-swd energy [phased]");
    assert_eq!(
        asked(&mut app, &ctx).as_deref(),
        Some(LOSE_ON_CLOSE.english())
    );
    press(&mut app, &ctx, "Keep editing");

    rest(&ctx);
    app.tabs_do(&ctx, Do::Show(1));
    changed(&mut app, &ctx);
    assert!(close(&mut app, &ctx).contains(&stays));
    let words = "energy.tickwave and phased.tickwave have changes that aren't saved. Close the \
                 window and lose them?";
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

/// A persistence view that isn't saved is asked about as its tab goes, and as the window does,
/// where it can't be kept. Kept, it's there as the next window opens the tabs again, whether or not
/// recordings open where they were left.
#[test]
fn a_view_that_isnt_saved_is_asked_about_or_comes_back() {
    let stays = egui::ViewportCommand::CancelClose;
    let close = |app: &mut App, ctx: &Context| commands(frame(app, ctx, vec![], true, None));
    let (ctx, mut app) = window(&THREE);
    let falls = ("SWCLK", Edge::Fall);
    lay((&mut app, &ctx), falls, None, false);
    app.tabs_do(&ctx, Do::Show(0));
    assert!(!close(&mut app, &ctx).contains(&stays), "only opened");
    app.tabs_do(&ctx, Do::Show(2));
    lay((&mut app, &ctx), falls, None, true);
    let mine = capture(&mut app).lays().written();
    app.tabs_do(&ctx, Do::Show(0));
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    tab(&nodes, "identify-swd.tickwave, not saved");
    app.tabs_do(&ctx, Do::Shut(2));
    let words = "identify-swd.tickwave has changes to its annotations that aren't saved. Close it \
                 and lose them?";
    assert_eq!(asked(&mut app, &ctx).as_deref(), Some(words));
    press(&mut app, &ctx, "Keep editing");
    app.tabs_do(&ctx, Do::Show(0));
    assert!(close(&mut app, &ctx).contains(&stays));
    assert_eq!(row(&app), "energy phased [identify-swd]");
    assert_eq!(
        asked(&mut app, &ctx).as_deref(),
        Some(LOSE_ON_CLOSE.english())
    );
    press(&mut app, &ctx, "Keep editing");

    let dir = tempfile::tempdir().unwrap();
    let keeps = |app: &mut App| {
        app.shared.left = Memory::new(Some(dir.path().join("left.json")));
        app.reopened = Reopened::new(Some(dir.path().join(TABS)));
    };
    keeps(&mut app);
    assert!(!close(&mut app, &ctx).contains(&stays));
    drop(app);
    for as_left in [false, true] {
        let ctx = desktop_context();
        let mut app = self::app(None);
        app.shared.settings.open_as_left = as_left;
        keeps(&mut app);
        app.reopen();
        assert_eq!(row(&app), "energy phased [identify-swd]");
        run_until(&mut app, &ctx, SIZE, "the one in front", |app| {
            app.tab.opening.is_none() && app.tab.waits.is_none()
        });
        assert_eq!(capture(&mut app).lays().written(), mine);
        assert!(app.tab.unsaved());
        assert!(!close(&mut app, &ctx).contains(&stays));
        if as_left {
            app.tabs_do(&ctx, Do::Shut(2));
            assert_eq!(row(&app), "energy [phased]", "it's kept");
        }
    }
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

/// A window with identify-swd in two tabs, `one` and `two`, and energy in a third. What's left is kept
/// in the file given.
fn twins() -> (Context, App, tempfile::TempDir, PathBuf) {
    let copies = copies(&[
        (THREE[2], "one.tickwave"),
        (THREE[2], "two.tickwave"),
        (THREE[0], "three.tickwave"),
    ]);
    let kept = copies.path().join("left.json");
    let ctx = desktop_context();
    let mut app = app(None);
    app.shared.left = Memory::new(Some(kept.clone()));
    for name in ["one.tickwave", "two.tickwave", "three.tickwave"] {
        let dropped = copies.path().join(name);
        frame(&mut app, &ctx, vec![], false, Some(&dropped)).drop_without_applying_deltas();
        run_until(&mut app, &ctx, SIZE, name, |app| app.tab.opening.is_none());
    }
    (ctx, app, copies, kept)
}

fn adds(app: &mut App, ctx: &Context, tab: usize, decoder: &str) {
    app.tabs_do(ctx, Do::Show(tab));
    super::left::add_decoder(app, ctx, decoder);
}

/// One recording in two tabs, with a decoder added in each that isn't saved. What's written of the
/// first while both are open isn't written over for the second, so the window asks about that one
/// before it closes. Refused each time, it doesn't keep a third tab waiting.
#[test]
fn one_recording_in_two_tabs_loses_neithers_decoder() {
    let (ctx, mut app, _copies, kept) = twins();
    let file = || std::fs::read_to_string(&kept).unwrap_or_default();
    // A frame is a sixtieth of a second, and a write comes every ten.
    let frames = |app: &mut App, done: &dyn Fn() -> bool| {
        (0..1500).any(|_| {
            quiet(app, &ctx);
            app.keep_up(&ctx);
            done()
        })
    };
    adds(&mut app, &ctx, 0, "SWD, SWCLK SWDIO");
    let has_first = || file().contains(r#""decoder": "swd""#);
    assert!(frames(&mut app, &has_first), "{}", file());
    adds(&mut app, &ctx, 1, "Clock");
    app.tabs_do(&ctx, Do::Show(2));
    app.tab.capture.as_mut().unwrap().set_window(1_000..9_000);
    let has_third = || file().contains(r#""start": 1000"#);
    assert!(frames(&mut app, &has_third), "{}", file());
    frames(&mut app, &|| false);
    assert!(has_first() && !file().contains("clock"), "{}", file());

    let told = commands(frame(&mut app, &ctx, vec![], true, None));
    assert!(told.contains(&egui::ViewportCommand::CancelClose));
    assert_eq!(row(&app), "one [two] three");
    assert!(asked(&mut app, &ctx).is_some());
}

/// The same while the second's is being written: the first waits for that, and isn't told of it as of
/// its own.
#[test]
fn a_tab_that_waits_for_anothers_write_isnt_told_of_it() {
    let (ctx, mut app, _copies, kept) = twins();
    adds(&mut app, &ctx, 0, "SWD, SWCLK SWDIO");
    adds(&mut app, &ctx, 1, "Clock");
    std::fs::remove_file(&kept).unwrap_or_default();
    app.shared.left = Memory::new(Some(kept.clone()));
    let two = (
        app.tab.id,
        app.tab.capture.as_ref().unwrap().leaving().unwrap(),
    );
    app.shared.left.keep_up(&ctx, |_| Some(two));
    let row = app.behind.row_mut(&mut app.tab);
    let asks: Vec<bool> = row.map(|tab| tab.asks_to_close(&mut app.shared)).collect();
    assert_eq!(asks, [true, false, false]);
    let file = std::fs::read_to_string(&kept).unwrap();
    assert!(
        file.contains("clock") && !file.contains(r#""decoder": "swd""#),
        "{file}"
    );
}

/// The next window opens the last one's tabs, in their order. The one that was in front opens, and
/// each other once it comes there, with the sidecar it had, or says there that it's gone. An empty
/// one isn't kept, and neither is an address that may hold a secret.
#[test]
fn the_tabs_open_again_as_they_were_left() {
    let copies = copies(&[
        ("energy.tickwave", "a.tickwave"),
        ("phased.tickwave", "gone.tickwave"),
        ("identify-swd.tickwave", "swd.tickwave"),
        ("persistence.annotations.toml", "other.toml"),
    ]);
    let at = |name: &str| copies.path().join(name);
    let served = |name: &str| {
        (
            name.to_owned(),
            crate::testing::fixture_bytes("energy.tickwave"),
        )
    };
    let site = site(
        ["far.tickwave", "far.tickwave?token=abc"]
            .map(served)
            .into(),
    );
    let kept = copies.path().join("config").join(TABS);
    let window = || {
        let ctx = desktop_context();
        let mut app = app(None);
        app.reopened = Reopened::new(Some(kept.clone()));
        app.reopen();
        (ctx, app)
    };
    let landed = |app: &mut App, ctx: &Context, what: &str| {
        run_until(app, ctx, SIZE, what, |app| {
            app.tab.opening.is_none() && app.tab.waits.is_none()
        });
    };
    let (ctx, mut first) = window();
    assert_eq!(row(&first), "[New tab]");
    for name in ["a.tickwave", "gone.tickwave"] {
        frame(&mut first, &ctx, vec![], false, Some(&at(name))).drop_without_applying_deltas();
        landed(&mut first, &ctx, name);
    }
    for (recording, sidecar) in [
        (at("swd.tickwave"), Some(at("other.toml"))),
        (site.url("/f/far.tickwave").into(), None),
        (site.url("/f/far.tickwave?token=abc").into(), None),
    ] {
        let given = Given::new(recording, sidecar, OpenAt::default());
        first.tab.ask_to_open(&mut first.shared, given);
        first.open_asked(&ctx);
        landed(&mut first, &ctx, "the one asked for");
        assert_eq!(first.tab.error, None);
    }
    first.tabs_do(&ctx, Do::New);
    first.tabs_do(&ctx, Do::Show(2));
    let whole = "a gone [swd] far far New tab";
    assert_eq!(row(&first), whole);
    quiet(&mut first, &ctx);
    eframe::App::logic(&mut first, &ctx, &mut eframe::Frame::_new_kittest());
    let another = Reopened::new(Some(kept.clone()));
    assert!(another.row().tabs.is_empty(), "they're open in the first");
    drop(first);
    std::fs::remove_file(at("gone.tickwave")).unwrap();

    let there = Reopened::new(Some(kept.clone())).row();
    let sidecars: Vec<_> = there
        .tabs
        .iter()
        .map(|tab| tab.sidecar.as_deref())
        .collect();
    let other = at("other.toml");
    assert_eq!(sidecars, [None, None, other.to_str(), None]);
    let (ctx, mut again) = window();
    assert_eq!(row(&again), "a gone [swd] far");
    landed(&mut again, &ctx, "the one in front");
    let sidecar = |app: &App| {
        app.tab
            .capture
            .as_ref()
            .unwrap()
            .sidecar_path()
            .map(Path::to_owned)
    };
    assert_eq!(sidecar(&again), Some(at("other.toml")));
    let open = |app: &App| {
        let row = app.behind.row(&app.tab);
        row.map(|tab| tab.capture.is_some()).collect::<Vec<_>>()
    };
    assert_eq!(open(&again), [false, false, true, false]);
    again.tabs_do(&ctx, Do::Show(3));
    landed(&mut again, &ctx, "the address");
    assert_eq!(open(&again), [false, false, true, true]);
    again.tabs_do(&ctx, Do::Show(1));
    landed(&mut again, &ctx, "the one gone");
    let said = again.tab.error.clone().unwrap();
    assert!(said.contains("gone.tickwave"), "{said}");
    // Shut without having been seen, it's kept from before.
    drop(again);
    let (_, last) = window();
    assert_eq!(row(&last), "a [swd] far");
}

/// One that waits is what a program that hands it over finds, and it opens where that says.
#[test]
fn a_tab_that_waits_is_had_and_opens_where_asked() {
    let ctx = desktop_context();
    let mut app = app(None);
    let mut waits = Box::<crate::tab::Tab>::default();
    let (recording, at) = (fixture(THREE[2]), OpenAt::default());
    waits.waits = Some(Given::new(recording.clone(), None, at));
    app.tab.capture = Some(Capture::open(&ctx, fixture(THREE[0]), None).unwrap());
    app.behind.add_behind(waits);
    let (_dir, places) = super::handed::listening(&ctx, &mut app);
    assert_eq!(row(&app), "[energy] identify-swd");
    assert!(app.behind.row(&app.tab).nth(1).unwrap().waits.is_some());
    let there = escapement_tickwave_viewing::open::Request {
        window: Some("1000..3000".into()),
        ..super::handed::request(&recording)
    };
    let took = super::handed::took(&mut app, &ctx, &places, there);
    assert_eq!(took, super::handed::Took::There);
    run_until(&mut app, &ctx, SIZE, "it opened", |app| {
        app.tab.opening.is_none() && app.tab.waits.is_none()
    });
    assert_eq!(row(&app), "energy [identify-swd]");
    assert_eq!(app.tab.capture.as_ref().unwrap().window(), Some(1000..3000));
}

/// The one in front has as much memory for decoded data as those behind have between them, whichever
/// that is, and all of it back once it's alone.
#[test]
fn those_behind_share_what_the_one_in_front_has() {
    let (ctx, mut app) = window(&THREE);
    let rooms = |app: &mut App| {
        eframe::App::logic(app, &ctx, &mut eframe::Frame::_new_kittest());
        let each = app.behind.row(&app.tab);
        (each.map(|tab| tab.capture.as_ref().unwrap().room().unwrap() >> 20)).collect::<Vec<_>>()
    };
    assert_eq!(rooms(&mut app), [128, 128, 256]);
    app.tabs_do(&ctx, Do::Show(0));
    assert_eq!(rooms(&mut app), [256, 128, 128]);
    app.tabs_do(&ctx, Do::Shut(2));
    assert_eq!(rooms(&mut app), [256, 256]);
}
