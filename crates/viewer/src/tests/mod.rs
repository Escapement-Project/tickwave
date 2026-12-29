use super::*;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use escapement_tickwave_desktop::Pending;
use escapement_tickwave_egui::shelf::List;

use crate::address::NOT_AN_ADDRESS;
use crate::capture::{Capture, Offer, Stage};
use crate::dialog::{Dialog, Wants};
use crate::folders::filename;
use crate::http::is_address;
use crate::leaving::{
    LEAVE_ON_SHAPE_AGAIN, LOSE_CAPTURE_ON_CLOSE, LOSE_CAPTURE_ON_OPEN, LOSE_ON_CLOSE, LOSE_ON_OPEN,
    LOSE_ON_SHAPE_AGAIN, Leave,
};
use crate::opening::{Opening, STILL_LOADING, takes_place};
use crate::pick_list::Set;
use crate::recent::{EMPTY_WIDTH, HINT};
use crate::repairing::Repairing;
use crate::side::Tab;
use crate::source::{At, Item};
use crate::tabs::Do;
use crate::testing::{NOBODY, generated, labelled};
use crate::toolbar::Said;

/// A capture read with a sidecar Open annotations chose over the shown one takes its place
/// where the sidecar opened, and not where none of it is the recording's; a capture opened
/// afresh always does.
#[test]
fn a_sidecar_with_problems_opened_over_a_capture_leaves_it_shown() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let fixtures = crate::testing::fixtures();
    let recording = fixtures.join("identify-swd.tickwave");
    let dir = tempfile::tempdir().unwrap();
    let problems = dir.path().join("problems.annotations.toml");
    std::fs::write(
        &problems,
        "format = \"tickwave-annotations/1\"\n\n[[annotation]]\nid = \"late\"\nstart = 999999999999\n",
    )
    .unwrap();
    let ctx = Context::default();
    let open = |sidecar: Option<PathBuf>| Capture::open(&ctx, recording.clone(), sidecar).unwrap();
    let mut shown = open(None);
    let mut good = open(Some(fixtures.join("identify-swd.annotations.toml")));
    assert!(takes_place(Some(&mut shown), &mut good, true));
    let mut bad = open(Some(problems.clone()));
    assert!(
        takes_place(Some(&mut shown), &mut bad, false),
        "opened afresh"
    );
    let mut bad = open(Some(problems));
    assert!(takes_place(None, &mut bad, true), "nothing shown");
    assert!(!takes_place(Some(&mut shown), &mut bad, true));
}

/// A file dropped on the window, in a test.
#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

const SIZE: egui::Vec2 = egui::vec2(1600.0, 900.0);

/// The app showing `capture`, with no settings file read or kept.
fn app(capture: Option<Capture>) -> App {
    App {
        tab: Box::new(crate::tab::Tab {
            capture,
            ..Default::default()
        }),
        behind: Behind::default(),
        shared: Shared::new(
            (Settings::default(), None),
            Recent::default(),
            Memory::default(),
            std::env::temp_dir().join("tickwave-viewer-tests"),
        ),
        face: KeptFace::load(None),
        menus: Menus::default(),
        help: Help::default(),
        asking: Asking::default(),
        handed: Handed::default(),
        reopened: Reopened::default(),
        title: String::new(),
        text: 1.0,
        #[cfg(feature = "figures")]
        figures: None,
    }
}

/// One of the app's frames: `events`, the window's close asked for where `close`, and a file
/// dropped where `dropped`.
fn frame(
    app: &mut App,
    ctx: &Context,
    events: Vec<egui::Event>,
    close: bool,
    dropped: Option<&Path>,
) -> egui::FullOutput {
    let mut input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SIZE)),
        events,
        ..Default::default()
    };
    if close {
        let root = input.viewports.entry(egui::ViewportId::ROOT).or_default();
        root.events.push(egui::ViewportEvent::Close);
    }
    if let Some(path) = dropped {
        input
            .dropped_files
            .push(std::sync::Arc::new(Dropped(path.to_owned())));
    }
    let mut eframe = eframe::Frame::_new_kittest();
    crate::testing::as_frame(|| {
        if let Some(capture) = &mut app.tab.capture {
            capture.poll_navigation();
        }
        ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut eframe))
    })
}

fn quiet(app: &mut App, ctx: &Context) -> Vec<(String, egui::Rect)> {
    let out = frame(app, ctx, vec![], false, None);
    let nodes = labelled(&out);
    out.drop_without_applying_deltas();
    nodes
}

/// Clicks `at`, a frame for each of the click's events.
fn click(app: &mut App, ctx: &Context, at: egui::Pos2) {
    for events in crate::testing::click(at) {
        frame(app, ctx, events, false, None).drop_without_applying_deltas();
    }
}

fn press(app: &mut App, ctx: &Context, label: &str) {
    let nodes = quiet(app, ctx);
    let at = (nodes.iter())
        .find(|(l, _)| l == label)
        .unwrap_or_else(|| panic!("{label} in {nodes:?}"))
        .1
        .center();
    click(app, ctx, at);
}

/// Opens `tab`, where it isn't open.
fn open_tab(app: &mut App, tab: Tab) {
    let capture = app.tab.capture.as_mut().unwrap();
    if capture.tab() != Some(tab) {
        capture.press_tab(tab);
    }
}

/// Opens `list` in the shelf.
fn open_list(app: &mut App, list: List) {
    app.tab
        .capture
        .as_mut()
        .unwrap()
        .shelf_mut()
        .open(Some(list));
}

/// The list of notes opened, and frames until its document has read the sidecar and the list
/// the recording's annotations.
fn annotations(app: &mut App, ctx: &Context) {
    open_list(app, List::Notes);
    until(app, ctx, "the document", |app| {
        app.tab.capture.as_ref().unwrap().document().is_some()
    });
    until(app, ctx, "the notes", |app| {
        !app.tab.capture.as_ref().unwrap().reading_notes()
    });
}

fn from_menu(app: &mut App, ctx: &Context, menu: &str, entry: &str) {
    press(app, ctx, menu);
    let nodes = quiet(app, ctx);
    let (_, at) = (nodes.iter())
        .find(|(l, _)| l == entry || l.starts_with(&format!("{entry} ")))
        .unwrap_or_else(|| panic!("{entry} in {nodes:?}"));
    click(app, ctx, at.center());
}

/// Frames until `done`, each with a moment for the workers.
fn until(app: &mut App, ctx: &Context, what: &str, done: impl Fn(&App) -> bool) {
    let t = std::time::Instant::now();
    while !done(app) {
        assert!(t.elapsed() < crate::testing::HANGS, "{what}");
        quiet(app, ctx);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// The app showing a copy of identify-swd, a capture with no sidecar, with one annotation
/// added in the editor and not saved, or none where not `changed`.
fn shown(changed: bool) -> (tempfile::TempDir, Context, App) {
    let fixtures = crate::testing::fixtures();
    let dir = tempfile::tempdir().unwrap();
    let recording = dir.path().join("identify-swd.tickwave");
    std::fs::copy(fixtures.join("identify-swd.tickwave"), &recording).unwrap();
    let ctx = Context::default();
    dressed(&ctx);
    ctx.enable_accesskit();
    let capture = Capture::open(&ctx, recording, None).unwrap();
    let mut app = app(Some(capture));
    if changed {
        add_a_note(&mut app, &ctx);
    }
    // Frames as a window draws before the reader can close it.
    for _ in 0..5 {
        quiet(&mut app, &ctx);
    }
    (dir, ctx, app)
}

/// A note added in the form where a click in the plot put cursor A: the annotations then
/// have a change not saved.
fn add_a_note(app: &mut App, ctx: &Context) {
    annotations(app, ctx);
    let nodes = quiet(app, ctx);
    let find = |starts| nodes.iter().find(|(l, _)| l.starts_with(starts));
    let plot = find("Plot.").unwrap().1;
    // On a channel's row, or in the room under a decoder's, whose items take a click.
    let y = find("Height of").map_or(plot.bottom() + 20.0, |(_, edge)| edge.top() - 8.0);
    click(app, ctx, egui::pos2(plot.center().x, y));
    // A new annotation starts at A once A has snapped, which the viewer's thread looks up.
    until(app, ctx, "cursor A", |app| {
        app.tab
            .capture
            .as_ref()
            .is_some_and(|c| c.placed()[0].is_some())
    });
    write_a_note(app, ctx);
    press(app, ctx, "Add the note");
    until(app, ctx, "the note added", |app| {
        let on = app.tab.capture.as_ref().unwrap();
        on.editing_changed() && !on.editing()
    });
}

/// "Mine" written in the form of a new note, which has the focus as it opens.
fn write_a_note(app: &mut App, ctx: &Context) {
    annotations(app, ctx);
    press(app, ctx, "New…");
    until(app, ctx, "the form", |app| {
        app.tab.capture.as_ref().unwrap().editing()
    });
    quiet(app, ctx);
    let words = vec![egui::Event::Text("Mine".into())];
    frame(app, ctx, words, false, None).drop_without_applying_deltas();
    assert!(app.tab.capture.as_ref().unwrap().unfinished());
}

/// The commands `output` gives the window, the output dropped first: dropped as a failing
/// assertion unwinds, an output that carries texture changes panics and aborts the run.
fn commands(output: egui::FullOutput) -> Vec<egui::ViewportCommand> {
    let commands = (output.viewport_output.get(&egui::ViewportId::ROOT))
        .map(|v| v.commands.clone())
        .unwrap_or_default();
    output.drop_without_applying_deltas();
    commands
}

/// The window's close with changes not saved is cancelled, and asks in the web's words:
/// Keep editing stays; Close without saving closes, and lets the next close through. With
/// nothing unsaved, the close goes through at once.
#[test]
fn closing_with_unsaved_changes_asks_first() {
    let (_dir, ctx, mut app) = shown(true);
    let out = frame(&mut app, &ctx, vec![], true, None);
    assert!(commands(out).contains(&egui::ViewportCommand::CancelClose));
    let said = quiet(&mut app, &ctx);
    assert!(said.iter().any(|(l, _)| l == LOSE_ON_CLOSE), "{said:?}");
    press(&mut app, &ctx, "Keep editing");
    assert!(app.tab.leaving.is_none());
    let out = frame(&mut app, &ctx, vec![], true, None);
    assert!(commands(out).contains(&egui::ViewportCommand::CancelClose));
    let nodes = quiet(&mut app, &ctx);
    let at = (nodes.iter())
        .find(|(l, _)| l == "Close without saving")
        .unwrap()
        .1
        .center();
    let mut events = crate::testing::click(at);
    let release = events.pop().unwrap();
    for events in events {
        frame(&mut app, &ctx, events, false, None).drop_without_applying_deltas();
    }
    let out = frame(&mut app, &ctx, release, false, None);
    assert!(commands(out).contains(&egui::ViewportCommand::Close));
    let out = frame(&mut app, &ctx, vec![], true, None);
    assert!(!commands(out).contains(&egui::ViewportCommand::CancelClose));

    let (_dir, ctx, mut app) = shown(false);
    let out = frame(&mut app, &ctx, vec![], true, None);
    assert!(!commands(out).contains(&egui::ViewportCommand::CancelClose));
    assert!(app.tab.leaving.is_none());
}

/// Another recording dropped opens in a tab of its own, in front, and asks nothing: the changes stay
/// where they are. Open annotations from a file…, which would take their place, asks first, in the
/// web's words, and Keep editing opens nothing.
#[test]
fn another_opens_beside_and_annotations_ask_first() {
    let fixtures = crate::testing::fixtures();
    let other = fixtures.join("energy.tickwave");
    let (_dir, ctx, mut app) = shown(true);
    from_menu(&mut app, &ctx, "File", "Open annotations from a file…");
    assert!(matches!(
        app.tab.leaving,
        Some(Leave::Open(Next::Annotations))
    ));
    assert!(app.tab.dialog.is_none(), "no file dialog");
    let said = quiet(&mut app, &ctx);
    assert!(said.iter().any(|(l, _)| l == LOSE_ON_OPEN), "{said:?}");
    press(&mut app, &ctx, "Keep editing");
    assert!(app.tab.dialog.is_none() && app.tab.leaving.is_none());

    frame(&mut app, &ctx, vec![], false, Some(&other)).drop_without_applying_deltas();
    assert!(app.tab.leaving.is_none() && app.tab.capture.is_none());
    assert_eq!(
        app.tab.opening.as_ref().and_then(|o| o.what.file.clone()),
        Some(other.clone())
    );
    assert_eq!((app.behind.place(), app.behind.count()), (1, 2));
    let first = app.behind.row(&app.tab).next().unwrap();
    assert!(first.capture.as_ref().unwrap().editing_changed());

    // An empty tab takes it itself.
    let ctx = desktop_context();
    let mut app = self::app(None);
    frame(&mut app, &ctx, vec![], false, Some(&other)).drop_without_applying_deltas();
    assert!(app.tab.opening.is_some());
    assert_eq!(app.behind.count(), 1);
}

/// A note added while another opens in its place, as one of a set's list does, isn't in what the
/// reader agreed to lose as it began, so the ask comes when it has opened: Keep editing keeps the
/// capture and the note, and puts away the one opened; Open without saving shows that. Changes that
/// were there as the open began aren't asked about again. A sidecar dropped is asked about only then.
#[test]
fn a_change_made_while_another_opens_asks_before_it_goes() {
    let other = crate::testing::fixtures().join("energy.tickwave");
    let (_dir, ctx, mut app) = shown(false);
    let first = app.tab.capture.as_ref().unwrap().path();
    let land = |app: &mut App, ctx: &Context| {
        let t = std::time::Instant::now();
        while app.tab.opening.is_some() {
            assert!(t.elapsed() < std::time::Duration::from_secs(20), "opening");
            std::thread::sleep(std::time::Duration::from_millis(2));
            eframe::App::logic(app, ctx, &mut eframe::Frame::_new_kittest());
        }
        // The ask's first frame only sizes it.
        quiet(app, ctx);
    };
    let path = |app: &App| app.tab.capture.as_ref().unwrap().path();
    let opens = |app: &mut App, ctx: &Context| {
        let at = OpenAt::default();
        (app.tab).open(&mut app.shared, ctx, other.clone(), None, at);
    };

    opens(&mut app, &ctx);
    assert!(app.tab.opening.is_some() && app.tab.leaving.is_none());
    add_a_note(&mut app, &ctx);
    land(&mut app, &ctx);
    assert_eq!(path(&app), first, "the capture stays while the ask waits");
    let said = quiet(&mut app, &ctx);
    assert!(said.iter().any(|(l, _)| l == LOSE_ON_OPEN), "{said:?}");
    press(&mut app, &ctx, "Keep editing");
    assert!(app.tab.leaving.is_none() && app.tab.opening.is_none());
    assert_eq!(path(&app), first);
    let noted = |app: &App| app.tab.capture.as_ref().unwrap().editing_changed();
    assert!(noted(&app), "the note");

    let sidecar = crate::testing::fixture("persistence.annotations.toml");
    frame(&mut app, &ctx, vec![], false, Some(&sidecar)).drop_without_applying_deltas();
    assert!(app.tab.opening.is_some() && app.tab.leaving.is_none());
    land(&mut app, &ctx);
    assert!(matches!(app.tab.leaving, Some(Leave::Place { .. })));
    press(&mut app, &ctx, "Keep editing");
    assert!(noted(&app), "the note");

    // With the note there as the open begins, the reader was asked then.
    opens(&mut app, &ctx);
    land(&mut app, &ctx);
    assert!(app.tab.leaving.is_none());
    assert_eq!(path(&app), other);

    let (_dir, ctx, mut app) = shown(false);
    opens(&mut app, &ctx);
    add_a_note(&mut app, &ctx);
    land(&mut app, &ctx);
    press(&mut app, &ctx, "Open without saving");
    assert!(app.tab.leaving.is_none());
    assert_eq!(path(&app), other);

    // One that opens while an ask shows waits for the answer, and doesn't put its own there.
    let (_dir, ctx, mut app) = shown(false);
    opens(&mut app, &ctx);
    add_a_note(&mut app, &ctx);
    from_menu(&mut app, &ctx, "File", "Open annotations from a file…");
    for _ in 0..100 {
        std::thread::sleep(std::time::Duration::from_millis(2));
        eframe::App::logic(&mut app, &ctx, &mut eframe::Frame::_new_kittest());
    }
    assert!(matches!(
        app.tab.leaving,
        Some(Leave::Open(Next::Annotations))
    ));
    press(&mut app, &ctx, "Keep editing");
    land(&mut app, &ctx);
    assert!(matches!(app.tab.leaving, Some(Leave::Place { .. })));
}

/// A frame of `app` with `paths` dropped on its window together.
fn dropping(app: &mut App, ctx: &Context, paths: &[PathBuf]) {
    let mut input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SIZE)),
        ..Default::default()
    };
    for path in paths {
        (input.dropped_files).push(std::sync::Arc::new(Dropped(path.clone())));
    }
    let mut eframe = eframe::Frame::_new_kittest();
    crate::testing::as_frame(|| ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut eframe)))
        .drop_without_applying_deltas();
}

/// Puts `ctx` in the face and the look the app wears.
fn dressed(ctx: &Context) {
    desktop::install(ctx);
    look::install(ctx);
}

/// A context with AccessKit on, in what the app wears.
fn desktop_context() -> Context {
    let ctx = Context::default();
    dressed(&ctx);
    ctx.enable_accesskit();
    // The keys have other names on a Mac.
    ctx.set_os(egui::os::OperatingSystem::Nix);
    ctx
}

/// Copies of fixtures `names` in a folder of their own, each under the name it is given.
fn copies(names: &[(&str, &str)]) -> tempfile::TempDir {
    let fixtures = crate::testing::fixtures();
    let dir = tempfile::tempdir().unwrap();
    for (from, to) in names {
        std::fs::copy(fixtures.join(from), dir.path().join(to)).unwrap();
    }
    dir
}

/// Two recordings dropped with one's sidecar make the pick list: the web's lead, the
/// recordings in order, "with its annotations" by the one that has its sidecar. Choosing one
/// opens it with that sidecar, and the list stays, marking it; Close puts the list away.
#[test]
fn several_recordings_dropped_make_a_list_each_opens_from() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let dir = copies(&[
        ("identify-swd.tickwave", "identify-swd.tickwave"),
        (
            "identify-swd.annotations.toml",
            "identify-swd.annotations.toml",
        ),
        ("identify-swd.swd.jsonl", "identify-swd.swd.jsonl"),
        ("identify-jtag.tickwave", "identify-jtag.tickwave"),
    ]);
    let d = dir.path();
    let ctx = desktop_context();
    let mut app = app(None);
    let names = [
        "identify-swd.tickwave",
        "identify-swd.annotations.toml",
        "identify-jtag.tickwave",
    ];
    dropping(&mut app, &ctx, &names.map(|n| d.join(n)));
    let nodes = quiet(&mut app, &ctx);
    let said: Vec<&str> = nodes.iter().map(|(l, _)| l.as_str()).collect();
    let at = |l: &str| {
        said.iter()
            .position(|s| *s == l)
            .unwrap_or_else(|| panic!("{l} in {said:?}"))
    };
    at("There are 2 recordings here. Choose one to open:");
    let (jtag, swd) = (at("identify-jtag.tickwave"), at("identify-swd.tickwave"));
    let row = |l: &str| nodes.iter().find(|(s, _)| s == l).unwrap().1;
    assert!(
        row("identify-jtag.tickwave").top() < row("identify-swd.tickwave").top(),
        "{jtag} {swd}"
    );
    assert_eq!(
        said.iter()
            .filter(|s| **s == "with its annotations")
            .count(),
        1
    );
    assert!(row("with its annotations").center().y == row("identify-swd.tickwave").center().y);
    press(&mut app, &ctx, "identify-swd.tickwave");
    run_until(&mut app, &ctx, SIZE, "the open", |app| {
        app.tab.opening.is_none() && app.tab.capture.is_some()
    });
    let sidecar = app
        .tab
        .capture
        .as_ref()
        .and_then(|c| c.sidecar_path().map(Path::to_path_buf));
    assert_eq!(sidecar, Some(d.join("identify-swd.annotations.toml")));
    assert_eq!(
        app.tab.set.as_ref().and_then(|s| s.chosen),
        Some(1),
        "marked, and still shown"
    );
    press(&mut app, &ctx, "Close");
    assert!(app.tab.set.is_none());
}

/// The pick list holds its rows whole: with a few, every row shows in full and the list
/// doesn't scroll, so nothing is cut at the panel's edge and no scroll bar shows; with more
/// than its height holds, it scrolls.
#[test]
fn the_pick_list_shows_its_rows_whole_and_scrolls_past_its_height() {
    let ctx = desktop_context();
    for (count, scrolls) in [(2, false), (12, true)] {
        let mut app = app(None);
        let items: Vec<Item> = (0..count)
            .map(|i| Item::path(PathBuf::from(format!("/nowhere/r{i}.tickwave"))))
            .collect();
        let members: Vec<_> = (0..count).map(|i| (i, None)).collect();
        let mut set = Set::of(&members, &[], &items);
        set.chosen = Some(count - 1);
        app.tab.set = Some(set);
        let row = |app: &mut App| {
            let nodes = quiet(app, &ctx);
            (nodes.iter())
                .find(|(l, _)| l == "r0.tickwave")
                .unwrap_or_else(|| panic!("{nodes:?}"))
                .1
        };
        for _ in 0..3 {
            row(&mut app);
        }
        let before = row(&mut app);
        let wheel = vec![
            egui::Event::PointerMoved(before.center()),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -200.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        frame(&mut app, &ctx, wheel, false, None).drop_without_applying_deltas();
        for _ in 0..30 {
            row(&mut app);
        }
        let after = row(&mut app);
        assert_eq!(
            after != before,
            scrolls,
            "{count} rows: {before:?} then {after:?}"
        );
    }
}

/// A recording dropped with the only sidecar beside it opens with that sidecar, whatever its
/// name; a folder dropped alone opens as its own files would, those in folders inside it left
/// out.
#[test]
fn a_recording_opens_with_the_sidecar_dropped_with_it_and_a_folder_as_its_files() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let dir = copies(&[
        ("identify-swd.tickwave", "capture.tickwave"),
        ("identify-swd.annotations.toml", "notes.toml"),
        ("identify-swd.swd.jsonl", "identify-swd.swd.jsonl"),
    ]);
    let d = dir.path();
    std::fs::create_dir(d.join("inside")).unwrap();
    std::fs::copy(
        d.join("capture.tickwave"),
        d.join("inside").join("other.tickwave"),
    )
    .unwrap();
    let ctx = desktop_context();
    for drop in [
        vec![d.join("capture.tickwave"), d.join("notes.toml")],
        vec![d.to_path_buf()],
    ] {
        let mut app = app(None);
        dropping(&mut app, &ctx, &drop);
        assert!(app.tab.set.is_none(), "{drop:?}: one recording, no list");
        run_until(&mut app, &ctx, SIZE, "the open", |app| {
            app.tab.opening.is_none()
        });
        let sidecar = app
            .tab
            .capture
            .as_ref()
            .and_then(|c| c.sidecar_path().map(Path::to_path_buf));
        assert_eq!(sidecar, Some(d.join("notes.toml")), "{drop:?}");
    }
}

fn zip(name: &str) -> PathBuf {
    crate::testing::fixture("zip").join(name)
}

/// A zip opens as its files would, whichever tool wrote it: its recording with the sidecar
/// beside it in the zip, said to stand beside the zip. The toolbar says it is unzipping
/// meanwhile.
#[test]
fn a_zip_opens_as_its_files_would_whichever_tool_wrote_it() {
    let ctx = desktop_context();
    for name in ["stored.zip", "deflated.zip", "streamed.zip", "macos.zip"] {
        let mut app = app(None);
        dropping(&mut app, &ctx, &[zip(name)]);
        assert!(app.tab.unzipping.is_some(), "{name}");
        let nodes = quiet(&mut app, &ctx);
        let said = format!("Unzipping {name}…");
        assert!(nodes.iter().any(|(l, _)| *l == said), "{name}: {nodes:?}");
        run_until(&mut app, &ctx, SIZE, name, |app| {
            app.tab.unzipping.is_none() && app.tab.opening.is_none()
        });
        assert_eq!(app.tab.error, None, "{name}");
        let capture = app.tab.capture.as_ref().expect(name);
        assert_eq!(capture.path(), zip("identify-swd.tickwave"), "{name}");
        assert_eq!(
            capture.sidecar_path(),
            Some(zip("identify-swd.annotations.toml").as_path()),
            "{name}: the zip's"
        );
        assert_eq!(capture.annotation_failure(), None, "{name}");
        assert_eq!(app.tab.repairable, None, "{name}");
    }
}

/// A zip of several recordings, or one dropped with a recording beside it, makes the pick
/// list, each recording with its own sidecar from the zip.
#[test]
fn a_zip_of_several_recordings_makes_the_list() {
    let fixtures = crate::testing::fixtures();
    let ctx = desktop_context();
    for (drop, names) in [
        (
            vec![zip("set.zip")],
            ["identify-jtag.tickwave", "identify-swd.tickwave"],
        ),
        (
            vec![zip("deflated.zip"), fixtures.join("energy.tickwave")],
            ["energy.tickwave", "identify-swd.tickwave"],
        ),
    ] {
        let mut app = app(None);
        dropping(&mut app, &ctx, &drop);
        run_until(&mut app, &ctx, SIZE, "the unzip", |app| {
            app.tab.unzipping.is_none()
        });
        let set = app
            .tab
            .set
            .as_ref()
            .unwrap_or_else(|| panic!("{drop:?}: {:?}", app.tab.error));
        let listed: Vec<String> = set.members.iter().map(|m| m.source.name()).collect();
        assert_eq!(listed, names, "{drop:?}");
        let hands: Vec<bool> = set.members.iter().map(|m| m.hand.is_some()).collect();
        assert_eq!(hands, [false, true], "{drop:?}");
        press(&mut app, &ctx, "identify-swd.tickwave");
        run_until(&mut app, &ctx, SIZE, "the open", |app| {
            app.tab.opening.is_none() && app.tab.capture.is_some()
        });
        let sidecar = app.tab.capture.as_ref().and_then(|c| c.sidecar_path());
        assert_eq!(
            sidecar,
            Some(
                drop[0]
                    .with_file_name("identify-swd.annotations.toml")
                    .as_path()
            ),
            "{drop:?}"
        );
    }
}

/// A sidecar from a zip reads the files it includes from the zip too, not from beside where
/// its recording stands, whether the recording opens alone or from the list.
#[test]
fn a_zips_sidecar_reads_its_includes_from_the_zip() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let fixtures = crate::testing::fixtures();
    // The recordings in a folder of their own, without the sidecar's files.
    let dir = copies(&[
        ("identify-swd.tickwave", "identify-swd.tickwave"),
        ("identify-jtag.tickwave", "identify-jtag.tickwave"),
    ]);
    let d = dir.path();
    let read = |name: &str| Item {
        name: name.into(),
        at: At::Text(std::fs::read_to_string(fixtures.join(name)).unwrap()),
    };
    let sidecar = [
        read("identify-swd.annotations.toml"),
        read("identify-swd.swd.jsonl"),
    ];
    let ctx = desktop_context();
    for recordings in [
        vec!["identify-swd.tickwave"],
        vec!["identify-swd.tickwave", "identify-jtag.tickwave"],
    ] {
        let mut items: Vec<Item> = recordings.iter().map(|r| Item::path(d.join(r))).collect();
        items.extend(sidecar.iter().cloned());
        let mut app = app(None);
        app.tab.take_items(&mut app.shared, &ctx, items, None);
        if app.tab.set.is_some() {
            press(&mut app, &ctx, "identify-swd.tickwave");
        }
        run_until(&mut app, &ctx, SIZE, "the open", |app| {
            app.tab.opening.is_none() && app.tab.capture.is_some()
        });
        let capture = app.tab.capture.as_ref().unwrap();
        assert_eq!(capture.annotation_failure(), None, "{recordings:?}");
        assert_eq!(
            capture.sidecar_path(),
            Some(d.join("identify-swd.annotations.toml").as_path()),
            "{recordings:?}"
        );
    }
}

/// A recording cut off inside a zip says so, and offers no Repair a copy…: there is no file
/// of its own to repair.
#[test]
fn a_cut_off_recording_in_a_zip_offers_no_repair() {
    let mut bytes = std::fs::read(zip("stored.zip")).unwrap();
    let central = (0..bytes.len() - 4)
        .find(|&i| bytes[i..i + 4] == *b"PK\x01\x02")
        .unwrap();
    // The stored recording's sizes, both of them, cut to its first 3000 bytes.
    for field in [20, 24] {
        bytes[central + field..central + field + 4].copy_from_slice(&3000u32.to_le_bytes());
    }
    let dir = tempfile::tempdir().unwrap();
    let cut = dir.path().join("cut.zip");
    std::fs::write(&cut, bytes).unwrap();
    let ctx = desktop_context();
    let mut app = app(None);
    dropping(&mut app, &ctx, &[cut]);
    let nodes = run_until(&mut app, &ctx, SIZE, "the open", |app| {
        app.tab.unzipping.is_none() && app.tab.opening.is_none()
    });
    let says = "identify-swd.tickwave is a tickwave recording cut off before its end, or still \
                being written. Unzip it, and the command tickwave repair finishes the copy.";
    assert_eq!(app.tab.error.as_deref(), Some(says));
    assert_eq!(app.tab.repairable, None);
    assert!(
        !nodes.iter().any(|(l, _)| l == "Repair a copy…"),
        "{nodes:?}"
    );
}

/// A server for `files`, each at `/f/<name>`, keeping to RFC 9110; anything else is a 404.
fn site(files: Vec<(String, Vec<u8>)>) -> crate::http::tests::Server {
    use crate::http::tests::{Reply, head, ranged, serve};
    serve(move |asked| {
        let found = (files.iter()).find(|(name, _)| asked.path == format!("/f/{name}"));
        match found {
            Some((_, file)) if asked.range.is_some() => ranged(file, asked, "\"v1\""),
            Some((_, file)) => Reply::Answer {
                head: head("200 OK", &[("Content-Length", file.len().to_string())]),
                body: file.clone(),
            },
            None => Reply::Answer {
                head: head("404 Not Found", &[("Content-Length", "0".into())]),
                body: Vec::new(),
            },
        }
    })
}

/// The toolbar's line, by the labels of the last frame drawn.
fn foot_says(app: &mut App, ctx: &Context, words: &str) -> bool {
    quiet(app, ctx).iter().any(|(l, _)| l == words)
}

/// A problem too long for the row at the foot shows whole over the plot, which stays, until
/// Dismiss. What fits the row has no box.
#[test]
fn a_problem_cut_short_shows_whole_until_dismissed() {
    let ctx = desktop_context();
    let path = crate::testing::fixtures().join("energy.tickwave");
    let mut app = app(Some(Capture::open(&ctx, path, None).unwrap()));
    let plot = |nodes: &[(String, egui::Rect)]| {
        let mut plots = nodes.iter().filter(|(l, _)| l.starts_with("Plot."));
        plots.next().expect("the plot").1
    };
    let shown = |nodes: &[(String, egui::Rect)], words: &str| {
        nodes.iter().filter(|(l, _)| l == words).count()
    };
    let before = plot(&quiet(&mut app, &ctx));
    let long = "Could not open broken.tickwave: no trailer at the end: a tickwave recording cut \
                off or still being written, or not one at all, and what else there is to say \
                of it in the words of whatever read it, which go on for longer than the row at \
                the foot has room for beside what else it holds";
    app.tab.error = Some(long.into());
    // The box is measured in its first frame.
    quiet(&mut app, &ctx);
    let nodes = quiet(&mut app, &ctx);
    assert_eq!(shown(&nodes, long), 2, "in the row, and whole: {nodes:?}");
    assert_eq!(plot(&nodes), before, "the plot stays");
    press(&mut app, &ctx, "Dismiss");
    let nodes = quiet(&mut app, &ctx);
    assert_eq!((shown(&nodes, long), app.tab.error.as_deref()), (0, None));
    app.tab.error = Some("No".into());
    let nodes = quiet(&mut app, &ctx);
    assert_eq!((shown(&nodes, "No"), shown(&nodes, "Dismiss")), (1, 0));
}

/// Open an address… opens the recording at the address given with the sidecar at the one
/// given, its includes read from beside it; nothing is guessed beside an address without one.
#[test]
fn an_address_opens_with_the_sidecar_at_its_address() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let names = [
        "identify-swd.tickwave",
        "identify-swd.annotations.toml",
        "identify-swd.swd.jsonl",
    ];
    let server = site(
        names
            .map(|n| (n.to_owned(), crate::testing::fixture_bytes(n)))
            .into(),
    );
    let ctx = desktop_context();
    let mut app = app(None);
    app.shared.address = Some(AddressForm {
        recording: server.url("/f/identify-swd.tickwave"),
        sidecar: server.url("/f/identify-swd.annotations.toml"),
        ..AddressForm::default()
    });
    // A modal lays itself out in its first frame and shows from the next.
    quiet(&mut app, &ctx);
    press(&mut app, &ctx, "Open");
    assert!(app.shared.address.is_none(), "the form put away");
    run_until(&mut app, &ctx, SIZE, "the open", |app| {
        app.tab.opening.is_none() && (app.tab.capture.is_some() || app.tab.error.is_some())
    });
    assert_eq!(app.tab.error, None);
    let capture = app.tab.capture.as_ref().unwrap();
    assert_eq!(capture.source.name(), "identify-swd.tickwave");
    assert_eq!(capture.annotation_failure(), None, "its includes read");
    assert_eq!(
        capture.sidecar_path(),
        Some(Path::new("identify-swd.annotations.toml"))
    );
    let paths: Vec<String> = server.asked().into_iter().map(|a| a.path).collect();
    assert!(
        paths.contains(&"/f/identify-swd.swd.jsonl".to_owned()),
        "{paths:?}"
    );
    // Without a sidecar's address, none beside the recording's is asked for.
    let before = server.asked().len();
    app.tab.open_given(
        &mut app.shared,
        &ctx,
        PathBuf::from(server.url("/f/identify-swd.tickwave")),
        None,
        OpenAt::default(),
    );
    run_until(&mut app, &ctx, SIZE, "the open", |app| {
        app.tab.opening.is_none()
    });
    assert_eq!(app.tab.capture.as_ref().unwrap().sidecar_path(), None);
    let asked: Vec<String> = server.asked()[before..]
        .iter()
        .map(|a| a.path.clone())
        .collect();
    assert!(
        asked.iter().all(|p| p == "/f/identify-swd.tickwave"),
        "{asked:?}"
    );
}

/// A sidecar's address that gives nothing, a 404 or no answer, doesn't stop the recording
/// opening: it opens without the sidecar, and the problems panel says why in the Open page's
/// words.
#[test]
fn a_sidecar_address_that_fails_leaves_the_recording_opened() {
    let server = site(vec![(
        "identify-swd.tickwave".into(),
        crate::testing::fixture_bytes("identify-swd.tickwave"),
    )]);
    let missing = server.url("/f/missing.annotations.toml");
    let gone = format!("{NOBODY}/gone.annotations.toml");
    let ctx = desktop_context();
    for (sidecar, says) in [
        (
            missing.clone(),
            format!("There's no file at {missing}: the server answered 404."),
        ),
        (
            gone.clone(),
            "gone.annotations.toml didn't arrive: the server gave no answer.".into(),
        ),
    ] {
        let mut app = app(None);
        let recording = server.url("/f/identify-swd.tickwave");
        app.tab.open_address(
            &mut app.shared,
            &ctx,
            recording,
            Some(sidecar.clone()),
            OpenAt::default(),
        );
        run_until(&mut app, &ctx, SIZE, "the open", |app| {
            app.tab.opening.is_none()
        });
        assert_eq!(app.tab.error, None, "{sidecar}");
        let capture = app.tab.capture.as_ref().expect("opened");
        assert_eq!(
            capture.annotation_failure(),
            Some(format!("Could not load annotations from {sidecar}: {says}")),
        );
        let nodes = quiet(&mut app, &ctx);
        assert!(nodes.iter().any(|(l, _)| *l == says), "{nodes:?}");
    }
}

/// The command line takes an address for the recording and for its sidecar, and a local
/// recording with its sidecar's address.
#[test]
fn the_command_line_takes_addresses() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let names = ["identify-swd.annotations.toml", "identify-swd.swd.jsonl"];
    let server = site(
        names
            .map(|n| (n.to_owned(), crate::testing::fixture_bytes(n)))
            .into(),
    );
    let dir = copies(&[("identify-swd.tickwave", "identify-swd.tickwave")]);
    let ctx = desktop_context();
    let mut app = app(None);
    app.tab.open_given(
        &mut app.shared,
        &ctx,
        dir.path().join("identify-swd.tickwave"),
        Some(PathBuf::from(
            server.url("/f/identify-swd.annotations.toml"),
        )),
        OpenAt::default(),
    );
    run_until(&mut app, &ctx, SIZE, "the open", |app| {
        app.tab.opening.is_none()
    });
    assert_eq!(app.tab.error, None);
    let capture = app.tab.capture.as_ref().unwrap();
    assert_eq!(capture.annotation_failure(), None);
    assert_eq!(
        capture.source.file(),
        Some(dir.path().join("identify-swd.tickwave").as_path())
    );
    assert!(is_address("HTTPS://example.org/a.tickwave"));
    assert!(!is_address("httpx://example.org/a.tickwave"));
    assert!(!is_address("http:/"));
}

/// Ctrl+L (Cmd+L on macOS), and File → Open an address…, show the form; an Open with something
/// that isn't an address says so and keeps the form; Cancel puts it away.
#[test]
fn open_an_address_shows_its_form_and_says_what_isnt_an_address() {
    let ctx = desktop_context();
    let mut app = app(None);
    let ctrl_l = egui::Event::Key {
        key: egui::Key::L,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    };
    frame(&mut app, &ctx, vec![ctrl_l], false, None).drop_without_applying_deltas();
    assert!(app.shared.address.is_some());
    // The keyboard goes to the recording's field: typing fills it.
    quiet(&mut app, &ctx);
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::Text("https://e.org/x".into())],
        false,
        None,
    )
    .drop_without_applying_deltas();
    assert_eq!(
        app.shared.address.as_ref().unwrap().recording,
        "https://e.org/x"
    );
    for (recording, sidecar) in [
        ("example.org/a.tickwave", ""),
        ("https://e.org/a.tickwave", "a.toml"),
    ] {
        let form = app.shared.address.as_mut().unwrap();
        form.recording = recording.into();
        form.sidecar = sidecar.into();
        press(&mut app, &ctx, "Open");
        assert!(app.tab.opening.is_none(), "{recording}");
        assert!(foot_says(&mut app, &ctx, NOT_AN_ADDRESS), "{recording}");
    }
    press(&mut app, &ctx, "Cancel");
    assert!(app.shared.address.is_none());
    from_menu(&mut app, &ctx, "File", "Open an address…");
    assert!(app.shared.address.is_some());
}

/// An address that doesn't give a recording says why in the Open page's words: a 404, no
/// answer; one cut off says to download it, and offers no repair.
#[test]
fn an_address_that_fails_says_why_in_the_open_pages_words() {
    let cut = crate::testing::fixture_bytes("swd50-cut.tickwave")[..60_000].to_vec();
    let server = site(vec![("cut.tickwave".into(), cut)]);
    let ctx = desktop_context();
    let missing = server.url("/f/missing.tickwave");
    for (url, says) in [
        (
            missing.clone(),
            format!("There's no file at {missing}: the server answered 404."),
        ),
        (
            format!("{NOBODY}/gone.tickwave"),
            "gone.tickwave didn't arrive: the server gave no answer.".to_owned(),
        ),
        (
            server.url("/f/cut.tickwave"),
            "cut.tickwave is a tickwave recording cut off before its end, or still being \
             written. Download it, and the command tickwave repair finishes the copy."
                .to_owned(),
        ),
    ] {
        let mut app = app(None);
        app.tab
            .open_address(&mut app.shared, &ctx, url.clone(), None, OpenAt::default());
        run_until(&mut app, &ctx, SIZE, "the open", |app| {
            app.tab.opening.is_none()
        });
        assert_eq!(app.tab.error.as_deref(), Some(says.as_str()), "{url}");
        assert!(foot_says(&mut app, &ctx, &says), "{url}");
        assert_eq!(app.tab.repairable, None, "{url}");
    }
}

/// A server that ignores Range dribbling the whole file: the app's open of it, a spool file
/// begun, and the spool folder.
fn dribbling(ctx: &Context) -> (crate::http::tests::Server, tempfile::TempDir, App) {
    use crate::http::tests::{Reply, head, serve};
    let file = crate::testing::fixture_bytes("swd-long.tickwave");
    let server = serve(move |_| Reply::Dribble {
        head: head("200 OK", &[("Content-Length", file.len().to_string())]),
        body: file.clone(),
    });
    let spools = tempfile::tempdir().unwrap();
    let mut app = app(None);
    app.shared.spools = spools.path().to_owned();
    app.tab.open_address(
        &mut app.shared,
        ctx,
        server.url("/f/swd-long.tickwave"),
        None,
        OpenAt::default(),
    );
    let spooled = |dir: &Path| std::fs::read_dir(dir).map_or(0, |d| d.count());
    let t = std::time::Instant::now();
    while app
        .tab
        .opening
        .as_ref()
        .is_none_or(|o| o.received.got.load(Ordering::Relaxed) == 0)
        || spooled(spools.path()) == 0
    {
        assert!(
            t.elapsed() < std::time::Duration::from_secs(10),
            "the spool begun"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    (server, spools, app)
}

/// Frames until the folder `dir` holds no file: within 2 s, well inside the 4.7 s the server
/// takes to send the whole file, so a stop that isn't heard shows.
fn emptied(app: &mut App, ctx: &Context, dir: &Path) {
    let empty = |dir: &Path| std::fs::read_dir(dir).map_or(true, |mut d| d.next().is_none());
    let t = std::time::Instant::now();
    while !empty(dir) {
        quiet(app, ctx);
        assert!(
            t.elapsed() < std::time::Duration::from_secs(2),
            "{dir:?} emptied"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// A file a server sends whole says how much has come; another open replaces it, which
/// stops it, and its spool file goes.
#[test]
fn a_new_open_replaces_one_under_way_leaving_no_spool() {
    if !generated("swd-long.tickwave") {
        return;
    }
    let ctx = desktop_context();
    let (_server, spools, mut app) = dribbling(&ctx);
    let nodes = quiet(&mut app, &ctx);
    assert!(
        nodes
            .iter()
            .any(|(l, _)| l.starts_with("Opening swd-long.tickwave: ") && l.contains(" of ")),
        "{nodes:?}"
    );
    // What opens another stays ready while it opens.
    press(&mut app, &ctx, "File");
    let out = frame(&mut app, &ctx, vec![], false, None);
    let ready = crate::testing::nodes_of(&out);
    out.drop_without_applying_deltas();
    press(&mut app, &ctx, "File");
    for entry in ["Open…", "Open a folder…", "Open an address…"] {
        let node = ready.iter().find(|n| n.label.starts_with(entry)).unwrap();
        assert!(!node.off, "{entry}");
    }
    let dir = copies(&[("identify-swd.tickwave", "identify-swd.tickwave")]);
    app.tab.open(
        &mut app.shared,
        &ctx,
        dir.path().join("identify-swd.tickwave"),
        None,
        OpenAt::default(),
    );
    run_until(&mut app, &ctx, SIZE, "the open", |app| {
        app.tab.opening.is_none()
    });
    assert_eq!(
        app.tab.capture.as_ref().unwrap().source.name(),
        "identify-swd.tickwave"
    );
    emptied(&mut app, &ctx, spools.path());
}

/// Stop stops an address's open, and its spool file goes.
#[test]
fn stop_stops_an_address_and_leaves_no_spool() {
    if !generated("swd-long.tickwave") {
        return;
    }
    let ctx = desktop_context();
    let (_server, spools, mut app) = dribbling(&ctx);
    press(&mut app, &ctx, "Stop");
    assert!(app.tab.opening.is_none());
    emptied(&mut app, &ctx, spools.path());
    assert!(app.tab.capture.is_none() && app.tab.error.is_none());
}

/// A frame of `app` at input time `time`, its logic run too.
fn frame_at(app: &mut App, ctx: &Context, time: f64) -> Vec<(String, egui::Rect)> {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SIZE)),
        time: Some(time),
        ..Default::default()
    };
    let mut eframe = eframe::Frame::_new_kittest();
    let out = crate::testing::as_frame(|| {
        ctx.run_ui(input, |ui| {
            eframe::App::logic(app, ui.ctx(), &mut eframe);
            eframe::App::ui(app, ui, &mut eframe)
        })
    });
    let nodes = labelled(&out);
    out.drop_without_applying_deltas();
    nodes
}

/// An open that hasn't answered after 5 s of input time says it is still loading, as the
/// web's notice does; before that it names what it opens.
#[test]
fn an_open_slow_to_answer_says_it_is_still_loading_after_five_seconds() {
    let server = crate::http::tests::serve(|_| crate::http::tests::Reply::Silent);
    let ctx = desktop_context();
    let mut app = app(None);
    frame_at(&mut app, &ctx, 100.0);
    app.tab.open_address(
        &mut app.shared,
        &ctx,
        server.url("/f/slow.tickwave"),
        None,
        OpenAt::default(),
    );
    let said = |nodes: &[(String, egui::Rect)], w: &str| nodes.iter().any(|(l, _)| l == w);
    let early = frame_at(&mut app, &ctx, 104.9);
    assert!(said(&early, "Opening slow.tickwave"), "{early:?}");
    assert!(!said(&early, STILL_LOADING));
    let late = frame_at(&mut app, &ctx, 105.0);
    assert!(said(&late, STILL_LOADING), "{late:?}");
    app.tab.opening = None;
}

/// The plot's data that hasn't come after 5 s of input time says it is still loading, and a
/// read that fails says the data did not load.
#[test]
fn data_slow_or_failing_to_come_says_so_on_the_toolbar() {
    use crate::http::tests::{Reply, head, ranged, serve, written_once};
    let file = written_once();
    let tail = format!("bytes=-{}", 32 << 10);
    let failing = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let server = {
        let failing = Arc::clone(&failing);
        serve(move |asked| {
            if asked.range.as_deref() == Some(tail.as_str()) {
                return ranged(file, asked, "\"v1\"");
            }
            if failing.load(Ordering::SeqCst) {
                return Reply::Answer {
                    head: head(
                        "500 Internal Server Error",
                        &[("Content-Length", "0".into())],
                    ),
                    body: Vec::new(),
                };
            }
            std::thread::sleep(std::time::Duration::from_millis(1500));
            ranged(file, asked, "\"v1\"")
        })
    };
    let ctx = desktop_context();
    let mut app = app(None);
    app.tab.open_address(
        &mut app.shared,
        &ctx,
        server.url("/f/r.tickwave"),
        None,
        OpenAt::default(),
    );
    run_until(&mut app, &ctx, SIZE, "the open", |app| {
        app.tab.opening.is_none()
    });
    assert!(app.tab.capture.is_some(), "{:?}", app.tab.error);
    let said = |nodes: &[(String, egui::Rect)], w: &str| nodes.iter().any(|(l, _)| l == w);
    let first = frame_at(&mut app, &ctx, 200.0);
    assert!(
        app.tab.capture.as_ref().unwrap().viewer_busy(),
        "the first frame's data on its way"
    );
    assert!(!said(&first, STILL_LOADING));
    frame_at(&mut app, &ctx, 204.9);
    let late = frame_at(&mut app, &ctx, 205.0);
    assert!(said(&late, STILL_LOADING), "{late:?}");
    failing.store(true, Ordering::SeqCst);
    let t = std::time::Instant::now();
    let mut time = 205.0;
    loop {
        time += 0.016;
        let nodes = frame_at(&mut app, &ctx, time);
        if let Some((l, _)) = nodes
            .iter()
            .find(|(l, _)| l.starts_with("Data did not load: "))
        {
            assert!(l.ends_with("HTTP 500"), "{l}");
            break;
        }
        assert!(
            t.elapsed() < std::time::Duration::from_secs(20),
            "{nodes:?}"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// The counts for each fixture opened by its address through the app, as a table in
/// `TICKWAVE_COUNTS` where it is set: requests and bytes from Open to the first frame drawn
/// with its data, then to zoom to its middle tenth, then to pan one window right.
#[test]
fn counts_by_address() {
    let Some(out) = std::env::var_os("TICKWAVE_COUNTS") else {
        return;
    };
    let root = crate::testing::fixtures().join("..");
    let mut files: Vec<(String, Vec<u8>)> = ["fixtures", "fixtures-local"]
        .iter()
        .filter_map(|d| std::fs::read_dir(root.join(d)).ok())
        .flatten()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "tickwave") && p.is_file())
        .map(|p| {
            (
                p.strip_prefix(&root).unwrap().display().to_string(),
                std::fs::read(&p).unwrap(),
            )
        })
        .collect();
    files.sort();
    files.push((
        "written in the test".into(),
        crate::http::tests::written_once().to_vec(),
    ));
    let mut table = String::from(
        "| recording | size | open and first frame | zoom to the middle tenth | pan one window |\n\
         | --- | ---: | ---: | ---: | ---: |\n",
    );
    for (name, file) in files {
        let size = file.len();
        let server = crate::http::tests::serve(move |asked| {
            crate::http::tests::ranged(&file, asked, "\"v1\"")
        });
        let ctx = desktop_context();
        let mut app = app(None);
        app.tab.open_address(
            &mut app.shared,
            &ctx,
            server.url("/r.tickwave"),
            None,
            OpenAt::default(),
        );
        // Frames until the app's data has come and the server has taken no request for 300 ms.
        let settled = |app: &mut App| {
            let t = std::time::Instant::now();
            let mut last = (server.counts(), std::time::Instant::now());
            loop {
                quiet(app, &ctx);
                let input = egui::RawInput::default();
                ctx.run_ui(input, |ui| {
                    eframe::App::logic(app, ui.ctx(), &mut eframe::Frame::_new_kittest())
                })
                .drop_without_applying_deltas();
                if server.counts() != last.0 {
                    last = (server.counts(), std::time::Instant::now());
                }
                let busy = app.tab.capture.as_ref().is_some_and(|c| c.viewer_busy());
                let quiet_for = last.1.elapsed() > std::time::Duration::from_millis(300);
                if app.tab.opening.is_none() && !busy && quiet_for {
                    return last.0;
                }
                assert!(t.elapsed() < std::time::Duration::from_secs(30), "{name}");
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        let cell = |(r, b): (usize, u64)| format!("{r} / {:.1} KiB", b as f64 / 1024.0);
        let first = settled(&mut app);
        let Some(extent) = app.tab.capture.as_ref().map(|c| c.extent().unwrap_or(0..1)) else {
            let words = app.tab.error.clone().unwrap_or_default();
            table.push_str(&format!(
                "| {name} | {:.1} KiB | {words} | | |\n",
                size as f64 / 1024.0
            ));
            continue;
        };
        let window = |app: &mut App, window| {
            if let Some(capture) = app.tab.capture.as_mut() {
                capture.set_window(window);
            }
            settled(app)
        };
        let tenth = (extent.end - extent.start) / 10;
        let mid = extent.start + 4 * tenth + tenth / 2;
        let zoomed = window(&mut app, mid..mid + tenth);
        let panned = window(&mut app, mid + tenth..mid + 2 * tenth);
        let delta = |a: (usize, u64), b: (usize, u64)| (b.0 - a.0, b.1 - a.1);
        let row = format!(
            "{} | {} | {}",
            cell(first),
            cell(delta(first, zoomed)),
            cell(delta(zoomed, panned))
        );
        table.push_str(&format!(
            "| {name} | {:.1} KiB | {row} |\n",
            size as f64 / 1024.0
        ));
    }
    std::fs::write(out, table).unwrap();
}

thread_local! {
    /// What a test changes of the reader's options on its thread.
    pub static READING: std::cell::RefCell<fn(http::Options) -> http::Options> =
        const { std::cell::RefCell::new(|o| o) };
    static PAGE: std::cell::Cell<u64> = const { std::cell::Cell::new(64 << 10) };
}

/// Wall-clock time to the first frame with its data, in a table in `TICKWAVE_TIMING` where it
/// is set: each recording opened by its path, and by its address with every request answered
/// after an added wait (20 or 80 ms: the test server sleeps before it answers, a round trip
/// with no limit on bandwidth), at 16, 64 and 256 KiB pages. The median of
/// `TICKWAVE_TIMING_RUNS` (5) opens, each in an app of its own; run it with `--release`.
#[test]
fn time_to_first_frame() {
    let Some(out) = std::env::var_os("TICKWAVE_TIMING") else {
        return;
    };
    let runs: usize = std::env::var("TICKWAVE_TIMING_RUNS")
        .ok()
        .and_then(|r| r.parse().ok())
        .unwrap_or(5);
    let mut files: Vec<(String, Vec<u8>)> = ["swd-long.tickwave", "energy.tickwave"]
        .into_iter()
        .filter(|f| crate::testing::generated(f))
        .map(|f| (format!("fixtures/{f}"), crate::testing::fixture_bytes(f)))
        .collect();
    files.push((
        "written in the test".into(),
        crate::http::tests::written_once().to_vec(),
    ));
    files.push((
        "usual blocks, 6 M noisy samples".into(),
        crate::http::tests::written_with(1 << 20, 6_000_000, true),
    ));
    let ready = |app: &mut App, ctx: &Context, t: std::time::Instant, name: &str| {
        loop {
            quiet(app, ctx);
            let input = egui::RawInput::default();
            ctx.run_ui(input, |ui| {
                eframe::App::logic(app, ui.ctx(), &mut eframe::Frame::_new_kittest())
            })
            .drop_without_applying_deltas();
            let drawn =
                (app.tab.capture.as_ref()).is_some_and(|c| c.viewer_answered() && !c.viewer_busy());
            if app.tab.opening.is_none() && drawn {
                return t.elapsed();
            }
            assert!(t.elapsed() < std::time::Duration::from_secs(60), "{name}");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    };
    let median = |mut times: Vec<std::time::Duration>| {
        times.sort();
        format!("{:.0}", times[times.len() / 2].as_secs_f64() * 1000.0)
    };
    let mut table = String::from(
        "| recording | size | by path | by address: wait, page | ms |\n| --- | ---: | ---: | --- | ---: |\n",
    );
    for (name, file) in files {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("r.tickwave");
        std::fs::write(&path, &file).unwrap();
        let by_path = median(
            (0..runs)
                .map(|_| {
                    let ctx = desktop_context();
                    let mut app = app(None);
                    let t = std::time::Instant::now();
                    app.tab
                        .open(&mut app.shared, &ctx, path.clone(), None, OpenAt::default());
                    ready(&mut app, &ctx, t, &name)
                })
                .collect(),
        );
        let size = format!("{:.1} MiB", file.len() as f64 / (1 << 20) as f64);
        let file = Arc::new(file);
        for wait in [20u64, 80] {
            for page in [16u64, 64, 256] {
                PAGE.set(page << 10);
                READING.with(|r| {
                    *r.borrow_mut() = |o| http::Options {
                        page: PAGE.get(),
                        ..o
                    }
                });
                let file = Arc::clone(&file);
                let server = crate::http::tests::serve(move |asked| {
                    std::thread::sleep(std::time::Duration::from_millis(wait));
                    crate::http::tests::ranged(&file, asked, "\"v1\"")
                });
                let ms = median(
                    (0..runs)
                        .map(|_| {
                            let ctx = desktop_context();
                            let mut app = app(None);
                            let t = std::time::Instant::now();
                            let url = server.url("/r.tickwave");
                            app.tab.open_address(
                                &mut app.shared,
                                &ctx,
                                url,
                                None,
                                OpenAt::default(),
                            );
                            ready(&mut app, &ctx, t, &name)
                        })
                        .collect(),
                );
                table.push_str(&format!(
                    "| {name} | {size} | {by_path} | {wait} ms, {page} KiB | {ms} |\n"
                ));
            }
        }
        READING.with(|r| *r.borrow_mut() = |o| o);
    }
    std::fs::write(out, table).unwrap();
}

/// The toolbar's line says what is under way before a problem, and a problem before the
/// capture's status.
#[test]
fn the_toolbar_line_says_what_is_under_way_before_a_problem() {
    let ctx = desktop_context();
    let mut app = app(None);
    assert!(app.tab.foot_says(0.0).is_none());
    app.tab.error = Some("broken".into());
    assert!(matches!(app.tab.foot_says(0.0), Some(Said::Problem(p)) if p == "broken"));
    let server = crate::http::tests::serve(|_| crate::http::tests::Reply::Silent);
    app.tab.open_address(
        &mut app.shared,
        &ctx,
        server.url("/f/slow.tickwave"),
        None,
        OpenAt::default(),
    );
    app.tab.error = Some("broken".into());
    let said = app.tab.foot_says(0.0);
    assert!(matches!(said, Some(Said::Live(l)) if l == "Opening slow.tickwave"));
    app.tab.opening = None;
}

/// A zip the viewer can't take says why on the toolbar, in the Open page's words.
#[test]
fn a_zip_it_cannot_take_says_why() {
    let ctx = desktop_context();
    let mut app = app(None);
    dropping(&mut app, &ctx, &[zip("duplicate.zip")]);
    let nodes = run_until(&mut app, &ctx, SIZE, "the unzip", |app| {
        app.tab.unzipping.is_none()
    });
    let says = "duplicate.zip couldn't be unzipped: a/identify-swd.tickwave and \
                b/identify-swd.tickwave share a name, so either could be the one meant.";
    assert_eq!(app.tab.error.as_deref(), Some(says));
    assert!(nodes.iter().any(|(l, _)| l == says), "{nodes:?}");
    assert!(app.tab.capture.is_none() && app.tab.set.is_none());
}

/// A sidecar dropped alone is read over the recording shown, as Open annotations from a file… reads one;
/// with nothing shown it says, in the Open page's words, that it has nothing to draw. A capture
/// dropped converts.
#[test]
fn a_sidecar_dropped_alone_reads_over_the_recording_shown() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let dir = copies(&[
        ("identify-swd.tickwave", "identify-swd.tickwave"),
        ("identify-swd.annotations.toml", "notes.annotations.toml"),
        ("identify-swd.swd.jsonl", "identify-swd.swd.jsonl"),
    ]);
    let d = dir.path();
    let ctx = desktop_context();
    let mut nothing = app(None);
    dropping(&mut nothing, &ctx, &[d.join("notes.annotations.toml")]);
    assert_eq!(nothing.tab.error.as_deref(), Some(files::SIDECAR_ALONE));
    assert!(nothing.tab.opening.is_none());
    let shown = Capture::open(&ctx, d.join("identify-swd.tickwave"), None).unwrap();
    assert_eq!(shown.sidecar_path(), None);
    let mut app = app(Some(shown));
    dropping(&mut app, &ctx, &[d.join("notes.annotations.toml")]);
    assert!(
        app.tab.opening.as_ref().is_some_and(|o| o.what.over),
        "read over it"
    );
    run_until(&mut app, &ctx, SIZE, "the open", |app| {
        app.tab.opening.is_none()
    });
    let sidecar = app
        .tab
        .capture
        .as_ref()
        .and_then(|c| c.sidecar_path().map(Path::to_path_buf));
    assert_eq!(sidecar, Some(d.join("notes.annotations.toml")));
    let vcd = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../testdata/import/demo-logic.vcd"
    ));
    dropping(&mut app, &ctx, &[vcd]);
    assert_eq!(app.tab.error, None);
    assert!(
        app.tab
            .opening
            .as_ref()
            .is_some_and(|o| o.what.converting.is_some())
    );
}

/// Choosing from the list with the annotations' changes not saved asks first, in the web's
/// words, as another recording dropped does.
#[test]
fn choosing_from_the_list_with_unsaved_changes_asks_first() {
    let (_dir, ctx, mut app) = shown(true);
    let fixtures = crate::testing::fixtures();
    let paths = [
        fixtures.join("energy.tickwave"),
        fixtures.join("phased.tickwave"),
    ];
    let items: Vec<Item> = paths.into_iter().map(Item::path).collect();
    app.tab.set = Some(Set::of(&[(0, None), (1, None)], &[], &items));
    press(&mut app, &ctx, "phased.tickwave");
    assert!(matches!(
        app.tab.leaving,
        Some(Leave::Open(Next::Member(1)))
    ));
    assert!(app.tab.opening.is_none());
    let said = quiet(&mut app, &ctx);
    assert!(said.iter().any(|(l, _)| l == LOSE_ON_OPEN), "{said:?}");
}

/// A line on the toolbar takes the room left on the controls' row, cut to fit: with a
/// capture shown in a window too narrow for the words, a failed open of another file leaves
/// the toolbar one row high and the plot where it was.
#[test]
fn a_long_line_leaves_the_toolbar_and_the_plot_in_place() {
    let fixtures = crate::testing::fixtures();
    let ctx = Context::default();
    dressed(&ctx);
    ctx.enable_accesskit();
    let shown = Capture::open(&ctx, fixtures.join("energy.tickwave"), None).unwrap();
    let mut app = app(Some(shown));
    let size = egui::vec2(1500.0, 700.0);
    let drawn = |app: &mut App| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        };
        let mut eframe = eframe::Frame::_new_kittest();
        let out = crate::testing::as_frame(|| {
            ctx.run_ui(input, |ui| {
                eframe::App::logic(app, ui.ctx(), &mut eframe);
                eframe::App::ui(app, ui, &mut eframe)
            })
        });
        let nodes = labelled(&out);
        out.drop_without_applying_deltas();
        nodes
    };
    let at = |nodes: &[(String, egui::Rect)], label: &str| {
        (nodes.iter())
            .find(|(l, _)| l.starts_with(label))
            .unwrap_or_else(|| panic!("{label} in {nodes:?}"))
            .1
    };
    for _ in 0..5 {
        drawn(&mut app);
    }
    let before = drawn(&mut app);
    let dir = tempfile::tempdir().unwrap();
    let missing = dir
        .path()
        .join("a-recording-whose-name-is-long-enough-not-to-fit.tickwave");
    app.tab
        .open(&mut app.shared, &ctx, missing, None, OpenAt::default());
    let t = std::time::Instant::now();
    let after = loop {
        let nodes = drawn(&mut app);
        if app.tab.opening.is_none() {
            break drawn(&mut app);
        }
        assert!(
            t.elapsed() < std::time::Duration::from_secs(20),
            "{nodes:?}"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    };
    let error = app.tab.error.clone().expect("the open failed");
    // The box under the toolbar says it too, whole.
    let said = after.iter().filter(|(l, _)| *l == error).map(|(_, r)| *r);
    let line = said.max_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
    let foot = size.y - 42.0..size.y;
    assert!(
        foot.contains(&line.center().y),
        "in the row at the foot: {line:?}"
    );
    assert!(line.right() <= size.x, "cut to the window: {line:?}");
    assert_eq!(at(&after, "Plot."), at(&before, "Plot."), "the plot stays");
}

/// Frames of `app` in a window `size` points, the app's logic run in each, until `done`.
/// Returns the last frame's labelled nodes.
fn run_until(
    app: &mut App,
    ctx: &Context,
    size: egui::Vec2,
    what: &str,
    done: impl Fn(&App) -> bool,
) -> Vec<(String, egui::Rect)> {
    let t = std::time::Instant::now();
    loop {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        };
        let mut eframe = eframe::Frame::_new_kittest();
        let out = crate::testing::as_frame(|| {
            ctx.run_ui(input, |ui| {
                eframe::App::logic(app, ui.ctx(), &mut eframe);
                eframe::App::ui(app, ui, &mut eframe)
            })
        });
        let nodes = labelled(&out);
        out.drop_without_applying_deltas();
        if done(app) {
            return nodes;
        }
        assert!(t.elapsed() < crate::testing::HANGS, "{what}: {nodes:?}");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// A local file cut off opens on what it has, and Repair a copy… is offered of it, leaving the
/// toolbar and the plot where they were; another failure offers nothing. The copy written opens,
/// and the file repaired keeps its bytes.
#[test]
fn a_cut_off_file_offers_a_repaired_copy_that_opens() {
    let fixtures = crate::testing::fixtures();
    let dir = tempfile::tempdir().unwrap();
    let cut = dir.path().join("cut.tickwave");
    let bytes = std::fs::read(fixtures.join("swd50-cut.tickwave")).unwrap()[..60_000].to_vec();
    std::fs::write(&cut, &bytes).unwrap();
    let notes = dir.path().join("notes.tickwave");
    std::fs::write(&notes, "not a recording\n".repeat(4000)).unwrap();
    let ctx = Context::default();
    dressed(&ctx);
    ctx.enable_accesskit();
    let shown = Capture::open(&ctx, fixtures.join("energy.tickwave"), None).unwrap();
    let mut app = app(Some(shown));
    let size = egui::vec2(1500.0, 700.0);
    let at = |nodes: &[(String, egui::Rect)], label: &str| {
        (nodes.iter())
            .find(|(l, _)| l.starts_with(label))
            .map(|(_, r)| *r)
    };
    run_until(&mut app, &ctx, size, "drawn", |_| true);
    app.tab
        .open(&mut app.shared, &ctx, cut.clone(), None, OpenAt::default());
    run_until(&mut app, &ctx, size, "the open", |app| {
        app.tab.opening.is_none()
    });
    let before = run_until(&mut app, &ctx, size, "drawn", |_| true);
    assert_eq!(at(&before, "Repair a copy…"), None);
    run_until(&mut app, &ctx, size, "the offer", |app| {
        app.tab.to_repair().is_some()
    });
    assert_eq!(app.tab.to_repair().as_ref(), Some(&cut));
    assert_eq!(app.tab.error, None);
    let offered = run_until(&mut app, &ctx, size, "drawn", |_| true);
    let button = at(&offered, "Repair a copy…").expect("offered");
    assert!(button.right() <= size.x, "whole in the window: {button:?}");
    assert_eq!(
        at(&offered, "Plot."),
        at(&before, "Plot."),
        "the plot stays"
    );
    app.tab
        .open(&mut app.shared, &ctx, notes, None, OpenAt::default());
    run_until(&mut app, &ctx, size, "the open", |app| {
        app.tab.opening.is_none()
    });
    let refused = run_until(&mut app, &ctx, size, "drawn", |_| true);
    assert_eq!(
        at(&refused, "Repair a copy…"),
        None,
        "not for a file that isn't one"
    );
    let copy = dir.path().join("cut-repaired.tickwave");
    app.tab.repair(&ctx, cut.clone(), copy.clone());
    run_until(
        &mut app,
        &ctx,
        size,
        "the repair and the copy's open",
        |app| (app.tab.capture.as_ref()).is_some_and(|c| c.follows().is_none()),
    );
    assert_eq!(app.tab.error, None);
    let title = app.tab.capture.as_ref().map(|c| c.title().to_owned());
    assert_eq!(title.as_deref(), Some("cut-repaired.tickwave"));
    assert_eq!(
        std::fs::read(&cut).unwrap(),
        bytes,
        "the file repaired is read only"
    );
}

/// A copy named as the file repaired, however the path spells it, is refused before anything
/// runs: the file stays as it is.
#[test]
fn a_repair_never_writes_over_the_file_it_repairs() {
    let fixtures = crate::testing::fixtures();
    let dir = tempfile::tempdir().unwrap();
    let cut = dir.path().join("cut.tickwave");
    let bytes = std::fs::read(fixtures.join("swd50-cut.tickwave")).unwrap()[..60_000].to_vec();
    std::fs::write(&cut, &bytes).unwrap();
    std::fs::create_dir(dir.path().join("sub")).unwrap();
    let ctx = Context::default();
    let mut app = app(None);
    let around = dir.path().join("sub").join("..").join("cut.tickwave");
    assert_ne!(around, cut, "another spelling");
    for to in [cut.clone(), around] {
        app.tab.repair(&ctx, cut.clone(), to);
        assert!(app.tab.repairing.is_none(), "nothing runs");
        assert_eq!(
            app.tab.error.as_deref(),
            Some("Choose another file for the copy: cut.tickwave stays as it is.")
        );
    }
    assert_eq!(std::fs::read(&cut).unwrap(), bytes);
}

/// While a copy is written, Stop repair stands where Repair a copy… was, and stops it: its
/// words come to the toolbar's line.
#[test]
fn stop_repair_stops_the_copy() {
    let ctx = Context::default();
    dressed(&ctx);
    ctx.enable_accesskit();
    let mut app = app(None);
    let from = PathBuf::from("cut.tickwave");
    app.tab.repairable = Some(from.clone());
    let offered = quiet(&mut app, &ctx);
    let place = (offered.iter())
        .find(|(l, _)| l == "Repair a copy…")
        .unwrap()
        .1;
    let result = Pending::cancellable(&ctx, "held repair", |stop| {
        while !stop.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        Err("The repair of cut.tickwave stopped, and wrote nothing.".to_owned())
    })
    .unwrap();
    app.tab.repairing = Some(Repairing {
        from,
        to: PathBuf::from("copy.tickwave"),
        size: 100,
        read: Arc::new(AtomicU64::new(40)),
        result,
    });
    let running = quiet(&mut app, &ctx);
    let stop = (running.iter())
        .find(|(l, _)| l == "Stop repair")
        .unwrap()
        .1;
    // Nothing else opens meanwhile: the copy opens once it is written.
    let fixtures = crate::testing::fixtures();
    frame(
        &mut app,
        &ctx,
        vec![],
        false,
        Some(&fixtures.join("energy.tickwave")),
    )
    .drop_without_applying_deltas();
    assert!(
        app.tab.opening.is_none(),
        "a drop opens nothing while the copy is written"
    );
    let end = |r: egui::Rect| (r.right(), r.y_range());
    assert_eq!(end(stop), end(place), "at Repair a copy…'s end");
    assert!(
        running
            .iter()
            .any(|(l, _)| l == "Repairing cut.tickwave: 40 %"),
        "{running:?}"
    );
    press(&mut app, &ctx, "Stop repair");
    run_until(&mut app, &ctx, SIZE, "the stop", |app| {
        app.tab.repairing.is_none()
    });
    assert_eq!(
        app.tab.error.as_deref(),
        Some("The repair of cut.tickwave stopped, and wrote nothing.")
    );
}

/// Repair a copy… opens the copy in place of the recording shown, so where the annotations
/// have changes not saved it asks first, as every other open does, before anything is
/// written; Keep editing leaves both as they were.
#[test]
fn repair_a_copy_asks_first_where_changes_arent_saved() {
    let (dir, ctx, mut app) = shown(true);
    let cut = dir.path().join("cut.tickwave");
    let bytes = std::fs::read(crate::testing::fixture("swd50-cut.tickwave")).unwrap();
    std::fs::write(&cut, &bytes[..60_000]).unwrap();
    app.tab.repairable = Some(cut);
    press(&mut app, &ctx, "Repair a copy…");
    assert!(matches!(app.tab.leaving, Some(Leave::Open(Next::Repair))));
    assert!(app.tab.dialog.is_none(), "no file dialog before the answer");
    let said = quiet(&mut app, &ctx);
    assert!(said.iter().any(|(l, _)| l == LOSE_ON_OPEN), "{said:?}");
    press(&mut app, &ctx, "Keep editing");
    assert!(app.tab.leaving.is_none() && app.tab.dialog.is_none());
    assert!(app.tab.repairable.is_some(), "still offered");
    assert!(app.tab.capture.as_ref().is_some_and(Capture::unsaved));
}

/// An open that fails says why in the Open page's words: on the toolbar's line, read out as
/// it changes, and with nothing shown, in full in the empty window too, under what it says,
/// which keeps its place.
#[test]
fn a_failed_open_says_why_on_the_toolbar_and_in_the_empty_window() {
    let dir = tempfile::tempdir().unwrap();
    let notes = dir.path().join("notes.tickwave");
    std::fs::write(&notes, "not a recording\n".repeat(4000)).unwrap();
    let said = "notes.tickwave isn't a tickwave recording. The viewer reads .tickwave files, \
                and converts a capture into one first.";
    let ctx = Context::default();
    dressed(&ctx);
    ctx.enable_accesskit();
    let mut app = app(None);
    let hint = HINT;
    let place = |app: &mut App| {
        let nodes = quiet(app, &ctx);
        (nodes.iter()).find(|(l, _)| l == hint).unwrap().1
    };
    let before = place(&mut app);
    app.tab
        .open(&mut app.shared, &ctx, notes, None, OpenAt::default());
    let t = std::time::Instant::now();
    while app.tab.opening.is_some() {
        assert!(t.elapsed() < std::time::Duration::from_secs(20), "the open");
        ctx.run_ui(egui::RawInput::default(), |ui| {
            eframe::App::logic(&mut app, ui.ctx(), &mut eframe::Frame::_new_kittest())
        })
        .drop_without_applying_deltas();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(app.tab.error.as_deref(), Some(said));
    let out = frame(&mut app, &ctx, vec![], false, None);
    let update = out.platform_output.accesskit_update.as_ref().unwrap();
    let shown: Vec<(String, bool)> = (update.nodes.iter())
        .filter(|(_, n)| n.role() == egui::accesskit::Role::Label)
        .filter_map(|(_, n)| {
            let text = n.label().or(n.value())?;
            (text == said).then(|| {
                (
                    text.to_owned(),
                    n.live() == Some(egui::accesskit::Live::Polite),
                )
            })
        })
        .collect();
    out.drop_without_applying_deltas();
    assert_eq!(
        shown.iter().filter(|(_, live)| *live).count(),
        1,
        "the toolbar's line, read out: {shown:?}"
    );
    assert_eq!(shown.len(), 2, "and in the window: {shown:?}");
    let nodes = quiet(&mut app, &ctx);
    let widest = (nodes.iter())
        .filter(|(l, _)| l == said)
        .map(|(_, r)| r.width())
        .fold(f32::INFINITY, f32::min);
    assert!(widest <= EMPTY_WIDTH, "the window's, wrapped: {widest}");
    assert_eq!(
        place(&mut app),
        before,
        "what the window says keeps its place"
    );
}

/// Another recording opens with its own tab, and not the one the reader had open here.
#[test]
fn a_tab_stays_with_its_recording() {
    let fixtures = crate::testing::fixtures();
    let ctx = Context::default();
    dressed(&ctx);
    ctx.enable_accesskit();
    let shown = Capture::open(&ctx, fixtures.join("identify-swd.tickwave"), None).unwrap();
    let mut app = app(Some(shown));
    from_menu(&mut app, &ctx, "View", "Recording");
    let said = |app: &mut App, words: &str| quiet(app, &ctx).iter().any(|(l, _)| l == words);
    assert!(said(&mut app, "identify-swd.tickwave"), "the panel is on");
    app.tab.open(
        &mut app.shared,
        &ctx,
        fixtures.join("energy.tickwave"),
        None,
        OpenAt::default(),
    );
    let t = std::time::Instant::now();
    while app.tab.opening.is_some() {
        assert!(
            t.elapsed() < std::time::Duration::from_secs(20),
            "energy opens"
        );
        ctx.run_ui(egui::RawInput::default(), |ui| {
            eframe::App::logic(&mut app, ui.ctx(), &mut eframe::Frame::_new_kittest())
        })
        .drop_without_applying_deltas();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(!said(&mut app, "Length"), "none open");
    assert!(said(&mut app, "Height of V"), "energy's");
}

/// The window takes the recording's title once it opens, its file's name where it states
/// none.
#[test]
fn the_window_is_titled_by_the_recording() {
    let fixtures = crate::testing::fixtures();
    for (name, title) in [
        ("energy.tickwave", "A synthetic energy capture · tickwave"),
        ("identify-swd.tickwave", "identify-swd.tickwave · tickwave"),
    ] {
        let ctx = Context::default();
        let mut app = app(None);
        app.tab.open(
            &mut app.shared,
            &ctx,
            fixtures.join(name),
            None,
            OpenAt::default(),
        );
        let t = std::time::Instant::now();
        loop {
            let out = ctx.run_ui(egui::RawInput::default(), |ui| {
                eframe::App::logic(&mut app, ui.ctx(), &mut eframe::Frame::_new_kittest())
            });
            let titled = commands(out).contains(&egui::ViewportCommand::Title(title.into()));
            if titled {
                break;
            }
            assert!(app.tab.opening.is_some(), "{name} opened without the title");
            assert!(t.elapsed() < std::time::Duration::from_secs(20), "{name}");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
}

#[test]
fn the_icon_decodes() {
    let icon = icon();
    assert_eq!((icon.width, icon.height), (128, 128));
    assert_eq!(icon.rgba.len(), 128 * 128 * 4);
}

/// The toolbar's menus keep to one row, in their order and inside the window, and line up.
#[test]
fn the_toolbars_menus_keep_to_one_row() {
    let (_dir, ctx, mut app) = shown(false);
    for width in [1280.0, 600.0, 420.0] {
        let size = egui::vec2(width, 800.0);
        let mut nodes = Vec::new();
        for _ in 0..3 {
            nodes = run_until(&mut app, &ctx, size, "a frame", |_| true);
        }
        let at = |found: Option<&(String, egui::Rect)>, what: &str| {
            found
                .unwrap_or_else(|| panic!("{what} at {width}: {nodes:?}"))
                .1
        };
        let labelled = |label: &str| at(nodes.iter().find(|(l, _)| l == label), label);
        let menus = ["File", "View", "Help"].map(labelled);
        for pair in menus.windows(2) {
            let even = (pair[0].center().y - pair[1].center().y).abs() < 0.5;
            assert!(even, "a row at {width}: {menus:?}");
            let order = pair[0].right() <= pair[1].left() + 1.0;
            assert!(order, "left to right at {width}: {menus:?}");
        }
        assert!(menus[2].right() <= width, "{menus:?}");
    }
}

/// The mode of a file `File::create` makes in `dir`: what the umask leaves of 0666.
#[cfg(unix)]
fn new_file_mode(dir: &Path) -> u32 {
    let made = dir.join("made by File::create");
    std::fs::File::create(&made).unwrap();
    let mode = file_mode(&made);
    std::fs::remove_file(made).unwrap();
    mode
}

#[cfg(unix)]
fn file_mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

mod adding;
mod asked;
mod browser;
mod carrying;
mod converting;
mod deriving;
mod exporting;
mod following;
mod foot;
mod handed;
mod keys;
mod left;
mod menus;
mod merging;
mod preferences;
mod recent;
mod saving;
mod setup;
mod shaping;
mod tabs;
mod writing;
