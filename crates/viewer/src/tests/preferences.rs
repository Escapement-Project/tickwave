//! The settings: what each does at once, in every tab, and what is kept of them.

use egui::accesskit::Role;
use egui::{Event, Key, Modifiers};
use escapement_tickwave_egui::Y;

use super::adding::showing;
use super::carrying::capture;
use super::entries::{LEAST, WIDE, after, find, focused, labels, sent, tapped};
use super::left::add_decoder;
use super::*;
use crate::settings::Values;
use crate::testing::{Node, click as clicked, fixture, generated};

const CTRL: Modifiers = Modifiers {
    ctrl: true,
    command: true,
    ..Modifiers::NONE
};

/// Ctrl+comma, which opens the settings and shuts them.
fn asked() -> Vec<Vec<Event>> {
    vec![tapped(Key::Comma, CTRL), vec![], vec![]]
}

fn chosen(app: &mut App, ctx: &Context, words: &str) -> Vec<Node> {
    let nodes = after(app, ctx, WIDE, vec![vec![]]);
    let at = find(&nodes, words).rect.center();
    after(app, ctx, WIDE, clicked(at))
}

pub(super) fn wheel(by: egui::Vec2) -> Vec<Vec<Event>> {
    let turned = Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: by,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    };
    let mut frames = vec![vec![turned]];
    // The turn is eased.
    frames.extend(std::iter::repeat_with(Vec::new).take(40));
    frames
}

/// Ctrl+comma opens the settings over the recording, whose rows stay where they are, with the focus in
/// them; again, or Escape, shuts them, and the focus is where it was. With nothing open there is no
/// decoder to say how much is held of.
#[test]
fn the_settings_open_over_the_recording_and_shut() {
    let ctx = desktop_context();
    let dir = copies(&[("identify-swd.tickwave", "identify-swd.tickwave")]);
    let mut app = showing(&ctx, &dir.path().join("identify-swd.tickwave"));
    let before = after(&mut app, &ctx, WIDE, vec![vec![]]);
    let plot = find(&before, "Plot.").rect;
    after(&mut app, &ctx, WIDE, clicked(plot.center()));
    let open = after(&mut app, &ctx, WIDE, asked());
    assert_eq!(focused(&open), "zooms in time");
    assert_eq!(find(&open, "Plot.").rect, plot);
    for words in [
        "scrolls the rows",
        "hex",
        "decimal",
        "binary",
        "their whole scale",
        "always fit to the window",
        "Memory for decoded items",
        "Night",
        "85 %",
        "150 %",
        "Open a recording where I left it",
    ] {
        find(&open, words);
    }
    for shut in [asked(), vec![tapped(Key::Escape, Modifiers::NONE), vec![]]] {
        let nodes = after(&mut app, &ctx, WIDE, shut);
        assert!(!labels(&nodes).contains(&"decimal"));
        assert!(focused(&nodes).starts_with("Plot."), "{}", focused(&nodes));
        after(&mut app, &ctx, WIDE, asked());
    }
    let mut empty = super::app(None);
    let nodes = after(&mut empty, &ctx, WIDE, asked());
    let says = |n: &Node| n.value.contains("150,000 items at most");
    assert!(nodes.iter().any(says));
}

/// The sheet that the recording's name drops down has them too: they come in its place, beside the name,
/// stay while the plot is used, and go with their cross. What the name drops down takes their place.
#[test]
fn the_settings_drop_down_from_the_name() {
    let ctx = desktop_context();
    let mut app = showing(&ctx, &fixture("identify-swd.tickwave"));
    let nodes = after(&mut app, &ctx, SIZE, vec![vec![]]);
    let name = |n: &&Node| n.label == "identify-swd";
    let name = nodes.iter().find(name).unwrap().rect;
    in_sheet(&mut app, &ctx, "Settings…");
    let open = after(&mut app, &ctx, SIZE, vec![]);
    let sheet = |nodes: &[Node]| {
        let mut sheets = nodes.iter().filter(|n| n.role == Role::Dialog);
        let sheet = sheets.next().map(|n| (n.label.clone(), n.rect));
        assert!(sheets.next().is_none(), "one at a time");
        sheet
    };
    let (title, at) = sheet(&open).unwrap();
    assert_eq!(title, "Settings");
    assert!(
        at.left() > name.right() && at.top() <= name.bottom(),
        "{at:?}"
    );
    assert_eq!(focused(&open), "zooms in time");
    let plot = find(&open, "Plot.").rect.center_bottom() - egui::vec2(-300.0, 20.0);
    let open = after(&mut app, &ctx, SIZE, clicked(plot));
    assert!(sheet(&open).is_some(), "a setting is tried on the plot");
    press_name(&mut app, &ctx);
    let (title, _) = sheet(&after(&mut app, &ctx, SIZE, vec![])).unwrap();
    assert_eq!(title, "identify-swd.tickwave");
    let open = after(&mut app, &ctx, SIZE, asked());
    let cross = |n: &&Node| n.label == "Shut" && at.contains_rect(n.rect);
    let cross = open.iter().find(cross).unwrap().rect.center();
    let shut = after(&mut app, &ctx, SIZE, clicked(cross));
    assert_eq!(sheet(&shut), None);
    assert_eq!(focused(&shut), "identify-swd");
}

/// With nothing open they come from the tab's foot, and what stands in its middle stays in sight.
#[test]
fn the_settings_open_from_an_empty_tab() {
    let ctx = desktop_context();
    let mut app = super::app(None);
    let nodes = after(&mut app, &ctx, SIZE, vec![vec![]]);
    let settings = find(&nodes, "Settings…").rect;
    let middle = find(&nodes, "Open an address…").rect;
    let open = after(&mut app, &ctx, SIZE, clicked(settings.center()));
    let sheet = find(&open, "Settings").rect;
    assert!(sheet.left() > middle.right(), "{sheet:?} on {middle:?}");
    assert_eq!(find(&open, "Settings…").rect, settings);
    let shut = after(&mut app, &ctx, SIZE, clicked(settings.center()));
    assert!(!labels(&shut).contains(&"decimal"));
}

/// In the smallest window the keys go through all of them, each in sight as it has the focus.
#[test]
fn the_keys_go_through_the_settings_in_a_small_window() {
    let ctx = desktop_context();
    let mut app = super::app(None);
    let mut nodes = after(&mut app, &ctx, LEAST, asked());
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, LEAST);
    let mut went = Vec::new();
    for _ in 0..16 {
        let on = nodes.iter().find(|n| n.focused).unwrap();
        assert!(window.contains_rect(on.rect), "{}: {}", on.label, on.rect);
        went.push(on.label.clone());
        let next = vec![tapped(Key::Tab, Modifiers::NONE), vec![], vec![], vec![]];
        nodes = after(&mut app, &ctx, LEAST, next);
    }
    for last in ["Night", "Open a recording where I left it"] {
        assert!(went.iter().any(|l| l == last), "{last} in {went:?}");
    }
}

/// The wheel over the plot scrolls the rows once the reader has it so, and the time shown stays.
#[test]
fn the_wheel_does_what_the_reader_chose() {
    const LOW: egui::Vec2 = egui::vec2(900.0, 400.0);
    let ctx = desktop_context();
    let mut app = showing(&ctx, &fixture("energy.tickwave"));
    let nodes = after(&mut app, &ctx, LOW, vec![vec![]]);
    let (plot, row) = (find(&nodes, "Plot.").rect, "Move V");
    let over = vec![vec![Event::PointerMoved(
        plot.center_top() + egui::vec2(60.0, 160.0),
    )]];
    after(&mut app, &ctx, LOW, over);
    let turned = |app: &mut App, by: f32| {
        let top = |nodes: &[Node]| find(nodes, row).rect.top();
        let was = (capture(app).window(), top(&sent(app, &ctx, LOW, vec![])));
        let nodes = after(app, &ctx, LOW, wheel(egui::vec2(0.0, by)));
        (capture(app).window() != was.0, top(&nodes) - was.1)
    };
    let was = turned(&mut app, 50.0);
    assert!(was.0 && was.1.abs() < 0.5, "it zooms: {was:?}");
    app.shared.settings.wheel_scrolls = true;
    let is = turned(&mut app, -50.0);
    assert!(!is.0 && is.1 < -20.0, "it scrolls: {is:?}");
}

/// Decoded values, the analog rows and the memory are as the reader chose from the next frame on, in a
/// tab that comes to the front too.
#[test]
fn a_choice_holds_in_every_tab_at_once() {
    let ctx = desktop_context();
    let mut app = showing(&ctx, &fixture("energy.tickwave"));
    app.tabs_do(&ctx, crate::tabs::Do::New);
    after(&mut app, &ctx, WIDE, asked());
    let nodes = chosen(&mut app, &ctx, "always fit to the window");
    let on = |nodes: &[Node], words: &str| find(nodes, words).role == Role::RadioButton;
    assert!(on(&nodes, "always fit"));
    chosen(&mut app, &ctx, "decimal");
    let settings = &app.shared.settings;
    assert!(settings.keep_values_fitted && settings.values == Values::Decimal);
    app.tabs_do(&ctx, crate::tabs::Do::Show(0));
    after(&mut app, &ctx, WIDE, vec![vec![]]);
    let (_, traces) = capture(&mut app).rows_mut();
    assert!(traces.iter().all(|t| t.y == Y::Fit));
}

/// Decoded values are written as the reader has them, and a list holds as much as the reader allows. The
/// settings say so of the list that is open.
#[test]
fn decoded_values_and_the_memory_are_as_the_reader_has_them() {
    let name = "swd-longer.record.tickwave";
    if !generated(name) {
        return;
    }
    let ctx = desktop_context();
    let mut app = showing(&ctx, &fixture(name));
    add_decoder(&mut app, &ctx, "SWD sessions on SWD");
    let held = |app: &App| app.tab.capture.as_ref().unwrap().held(10);
    let all = |app: &App| held(app).map(|held| (held.name, held.keeps.all));
    until(&mut app, &ctx, "the decode", |app| {
        all(app) == Some(("SWD".into(), 32_003))
    });
    let [swd, sessions] = capture(&mut app).decoders().try_into().unwrap();
    open_list(&mut app, List::Decoder(sessions));
    after(&mut app, &ctx, WIDE, vec![vec![]]);
    assert_eq!(all(&app).unwrap().0, "SWD sessions");
    open_list(&mut app, List::Decoder(swd));
    for (mb, whole) in [(25, false), (3200, true), (25, false)] {
        app.shared.settings.decoded_mb = mb;
        after(&mut app, &ctx, WIDE, vec![vec![]; 2]);
        let keeps = held(&app).unwrap().keeps;
        assert_eq!(keeps.rows == keeps.all, whole, "{mb} MB: {}", keeps.rows);
    }
    let hex = |app: &mut App| {
        let since = std::time::Instant::now();
        loop {
            let nodes = after(app, &ctx, WIDE, vec![vec![]; 2]);
            let mut rows = (nodes.iter())
                .filter(|n| n.role == Role::ListBoxOption)
                .peekable();
            if rows.peek().is_some() {
                return rows.any(|n| n.label.contains("0x"));
            }
            assert!(since.elapsed() < crate::testing::HANGS, "no rows");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    assert!(hex(&mut app));
    app.shared.settings.values = Values::Decimal;
    assert!(!hex(&mut app));
}

/// The slider says how much of the list stays decoded: all of this one, however little it is given.
#[test]
fn the_memory_is_said_of_the_list_that_is_open() {
    let ctx = desktop_context();
    let recipe = "[[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\ninputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n";
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("swd.tickwave");
    std::fs::copy(fixture("identify-swd.tickwave"), &path).unwrap();
    let hand = format!(
        "format = \"tickwave-annotations/1.1\"\nrecording_id = \"{}\"\n\n{recipe}",
        super::left::SWD
    );
    std::fs::write(dir.path().join("swd.annotations.toml"), hand).unwrap();
    let mut app = showing(&ctx, &path);
    until(&mut app, &ctx, "the decode", |app| {
        let held = app.tab.capture.as_ref().unwrap().held(10);
        held.is_some_and(|held| held.keeps.all == 175)
    });
    let nodes = after(&mut app, &ctx, WIDE, asked());
    let says = |nodes: &[Node], words: &str| nodes.iter().any(|n| n.value.starts_with(words));
    assert!(says(&nodes, "100 MB"));
    assert!(says(&nodes, "All 175 items of SWD stay decoded"));
    let slider = find(&nodes, "Memory for decoded items").rect;
    after(
        &mut app,
        &ctx,
        WIDE,
        clicked(slider.left_center() + egui::vec2(2.0, 0.0)),
    );
    assert_eq!(app.shared.settings.decoded_mb, 25);
    after(
        &mut app,
        &ctx,
        WIDE,
        clicked(slider.right_center() - egui::vec2(2.0, 0.0)),
    );
    assert_eq!(app.shared.settings.decoded_mb, 3200);
    let nodes = after(&mut app, &ctx, WIDE, vec![vec![]]);
    assert!(says(&nodes, "3.2 GB"));
}

/// Text and controls are as large as the reader chose, and as a key has made them; both are kept.
#[test]
fn text_is_as_large_as_the_reader_chose_or_a_key_made_it() {
    let ctx = desktop_context();
    let mut app = super::app(None);
    after(&mut app, &ctx, WIDE, asked());
    chosen(&mut app, &ctx, "130 %");
    after(&mut app, &ctx, WIDE, vec![vec![]]);
    assert_eq!(ctx.zoom_factor(), 1.3);
    let larger = vec![tapped(Key::Plus, CTRL), vec![], vec![]];
    after(&mut app, &ctx, WIDE, larger);
    assert_eq!(app.shared.settings.text_percent, 140);
    assert_eq!(ctx.zoom_factor(), 1.4);
}

/// What the reader sets is written at once, and what another window has set since stays.
#[test]
fn a_setting_is_written_and_another_windows_stays() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("tickwave-viewer.json");
    let kept = || desktop::kept::<Settings>(&file).unwrap();
    let mut windows = [0, 1].map(|_| {
        let mut app = super::app(None);
        app.shared = Shared::new(
            (Settings::default(), Some(file.clone())),
            Recent::default(),
            Memory::default(),
            dir.path().to_owned(),
        );
        app
    });
    for (app, words) in windows.iter_mut().zip(["scrolls the rows", "binary"]) {
        after(app, &ctx, WIDE, asked());
        chosen(app, &ctx, words);
    }
    let both = Settings {
        wheel_scrolls: true,
        values: Values::Binary,
        ..Settings::default()
    };
    assert_eq!(kept(), both);
    // Nor does the first write what it had once more with what it sets next.
    let zooms = serde_json::json!({"wheel_scrolls": false});
    desktop::keep(&file, zooms.as_object().unwrap()).unwrap();
    chosen(&mut windows[0], &ctx, "115 %");
    let since = Settings {
        wheel_scrolls: false,
        text_percent: 115,
        ..both
    };
    assert_eq!(kept(), since);
}
