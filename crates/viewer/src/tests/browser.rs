//! Open in the browser, by the app: the Open page for a recording by its address, and `tickwave open`
//! for a file, a stand-in here, which goes as the window does.

use super::shaping::decoded;
use super::*;
use crate::testing::{COMMAND, fixture_bytes, modules::module, nodes_of};

const SIDECAR: &str = "identify-swd.annotations.toml";

/// identify-swd inside its first transfer, read from `recording` with `sidecar`, SWD decoded and
/// the transfer selected.
fn reading(ctx: &Context, recording: PathBuf, sidecar: Option<PathBuf>) -> App {
    let mut app = app(None);
    app.tab
        .open_given(&mut app.shared, ctx, recording, sidecar, OpenAt::default());
    run_until(&mut app, ctx, SIZE, "the open", |app| {
        app.tab.opening.is_none() && (app.tab.capture.is_some() || app.tab.error.is_some())
    });
    assert_eq!(app.tab.error, None);
    decoded(&mut app, ctx, "wire/transfer/377095057").unwrap();
    (app.tab.capture.as_mut().unwrap()).set_window(377_100_000..377_135_000);
    until(&mut app, ctx, "the view", |app| {
        !app.tab.capture.as_ref().unwrap().viewer_busy()
    });
    let track = on(&mut app, ctx, "SWD's rows");
    click(&mut app, ctx, track);
    app
}

/// The middle of the plot across, and where what is named `starts` is down.
fn on(app: &mut App, ctx: &Context, starts: &str) -> egui::Pos2 {
    let nodes = quiet(app, ctx);
    let named = |starts: &str| {
        let found = nodes.iter().find(|(l, _)| l.starts_with(starts));
        found.unwrap_or_else(|| panic!("{starts} in {nodes:?}")).1
    };
    egui::pos2(named("Plot.").center().x, named(starts).center().y)
}

/// Open in the browser in the menu between the cursors, over the row `lane`: where it is and
/// whether it's off.
fn offered(app: &mut App, ctx: &Context, lane: &str) -> (egui::Rect, bool) {
    (app.tab.capture.as_mut().unwrap()).place_cursors([377_105_000, 377_130_000]);
    // Shut, a decoder stands for its wires.
    let height = format!("Height of {lane}");
    if !quiet(app, ctx).iter().any(|(l, _)| *l == height) {
        press(app, ctx, "SWD's rows");
    }
    let lane = on(app, ctx, &format!("Height of {lane}")) - egui::vec2(0.0, 8.0);
    for events in crate::testing::right_click(lane) {
        frame(app, ctx, events, false, None).drop_without_applying_deltas();
    }
    let out = frame(app, ctx, vec![], false, None);
    let nodes = nodes_of(&out);
    out.drop_without_applying_deltas();
    let entry = nodes.iter().find(|n| n.label == "Open in the browser");
    let entry = entry.unwrap_or_else(|| panic!("{nodes:?}"));
    (entry.rect, entry.off)
}

/// Chooses Open in the browser; what that asked of the desktop.
fn choose(app: &mut App, ctx: &Context, lane: &str) -> Vec<egui::OutputCommand> {
    let (entry, off) = offered(app, ctx, lane);
    assert!(!off);
    let mut asked = Vec::new();
    for events in crate::testing::click(entry.center()) {
        let out = frame(app, ctx, events, false, None);
        asked.extend(out.platform_output.commands.clone());
        out.drop_without_applying_deltas();
    }
    asked
}

/// identify-swd's sidecar as a test's folder has it, decoded by SWD as `wire`.
fn sidecar() -> String {
    let hand = String::from_utf8(fixture_bytes(SIDECAR)).unwrap();
    let id = (hand.lines())
        .find(|l| l.starts_with("recording_id"))
        .unwrap();
    format!(
        "format = \"tickwave-annotations/1.1\"\n{id}\n\n\
         [[decode]]\nid = \"wire\"\ndecoder = \"swd\"\nversion = 1\n\
         inputs = {{ SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }}\n"
    )
}

/// A recording read by its address opens on the Open page by a link with both addresses, the item,
/// the window and the cursors. With a sidecar from this disk, which that page can't read, the link has neither
/// it nor an item of its decoders'.
#[test]
fn a_recording_from_an_address_opens_on_the_open_page() {
    let ctx = desktop_context();
    let server = site(vec![
        (
            "identify-swd.tickwave".into(),
            fixture_bytes("identify-swd.tickwave"),
        ),
        (SIDECAR.into(), sidecar().into_bytes()),
    ]);
    let recording = PathBuf::from(server.url("/f/identify-swd.tickwave"));
    let base = server.url("/f/").replace(':', "%3A").replace('/', "%2F");
    let page = "https://escapement-project.github.io/tickwave/open.html";
    let window = "&window=377100000+377135000&cursors=377105000+377130000";
    let link = |rest: &str| {
        let url = format!("{page}?src={base}identify-swd.tickwave{rest}{window}");
        [egui::OutputCommand::OpenUrl(egui::OpenUrl::new_tab(url))]
    };
    let beside = PathBuf::from(server.url(&format!("/f/{SIDECAR}")));
    let mut app = reading(&ctx, recording.clone(), Some(beside));
    let both = format!("&annotations={base}{SIDECAR}&annotation=wire%2Ftransfer%2F377095057");
    assert_eq!(choose(&mut app, &ctx, "SWDIO"), link(&both));
    assert!(app.shared.served.is_empty());

    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().join(SIDECAR);
    std::fs::write(&local, sidecar()).unwrap();
    let mut app = reading(&ctx, recording, Some(local));
    assert_eq!(choose(&mut app, &ctx, "SWDIO"), link(""));
}

/// A stand-in for the `tickwave` command, which does `then` once it has written its id and what it
/// was given to the file `given` beside it.
#[cfg(unix)]
fn stand_in(dir: &Path, then: &str) -> PathBuf {
    let command = dir.join("tickwave");
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$$\" \"$@\" > '{0}.part'\nmv '{0}.part' '{0}'\n{then}\n",
        dir.join("given").display()
    );
    // Written by a process of its own: one that another test starts meanwhile would hold a file
    // open here, and a program open for writing can't be started.
    let wrote = std::process::Command::new("sh")
        .args(["-c", "printf %s \"$2\" > \"$1\" && chmod +x \"$1\"", "sh"])
        .arg(&command)
        .arg(script)
        .status();
    assert!(wrote.unwrap().success());
    command
}

/// A file is served by the command, which gets the reader's window and the modules loaded there, and
/// is stopped as the window closes.
#[cfg(unix)]
#[test]
fn a_file_is_served_until_the_window_closes() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    COMMAND.set(Some(stand_in(dir.path(), "exec sleep 600")));
    let (recording, hand) = (
        dir.path().join("a b.tickwave"),
        dir.path().join("a b.annotations.toml"),
    );
    std::fs::write(&recording, fixture_bytes("identify-swd.tickwave")).unwrap();
    std::fs::write(&hand, sidecar()).unwrap();
    let mut app = reading(&ctx, recording.clone(), None);
    let modules = ["one_wire.wasm", "gone.wasm"].map(|name| dir.path().join(name));
    for file in &modules {
        std::fs::write(file, module("one-wire", "one_wire.wasm")).unwrap();
    }
    app.load_given(&ctx, modules.to_vec());
    run_until(&mut app, &ctx, SIZE, "the modules", |app| {
        !app.shared.loading()
    });
    std::fs::remove_file(&modules[1]).unwrap();
    assert_eq!(choose(&mut app, &ctx, "SWDIO"), []);
    let given = dir.path().join("given");
    until(&mut app, &ctx, "the command", |_| given.exists());
    let given = std::fs::read_to_string(given).unwrap();
    let mut lines = given.lines();
    let id = lines.next().unwrap().to_owned();
    let given: Vec<_> = lines.collect();
    let sidecar = format!("--sidecar={}", hand.display());
    let loads = format!("--module={}", modules[0].display());
    let expect = [
        "open",
        &loads,
        "--browser",
        &sidecar,
        "--at=wire/transfer/377095057",
        "--window=377100000..377135000",
        "--cursor=377105000",
        "--cursor=377130000",
        "--",
        recording.to_str().unwrap(),
    ];
    assert_eq!(given, expect);
    let runs = || {
        let mut look = std::process::Command::new("kill");
        let look = look.args(["-0", &id]).stderr(std::process::Stdio::null());
        look.status().unwrap().success()
    };
    app.tab.error = app.shared.poll_served();
    assert_eq!((app.shared.served.len(), runs()), (1, true));
    // Another recording in its place leaves the page what it reads.
    app.tab.capture = None;
    quiet(&mut app, &ctx);
    app.tab.error = app.shared.poll_served();
    assert!(runs());
    drop(app);
    assert!(!runs());
}

/// A command that fails says why in the window. One that somebody stopped says nothing. Neither is
/// kept.
#[cfg(unix)]
#[test]
fn a_command_that_fails_says_why() {
    let ctx = desktop_context();
    let says = "Could not open the recording in the browser: ";
    let failed = "echo 'Error: reading a.tickwave\n\nCaused by:\n    gone' >&2; exit 1";
    for (then, error) in [
        (failed, Some("reading a.tickwave: gone")),
        (
            "echo 'serving the viewer until Ctrl-C' >&2; kill -9 $$",
            None,
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        COMMAND.set(Some(stand_in(dir.path(), then)));
        let recording = dir.path().join("a.tickwave");
        std::fs::write(&recording, fixture_bytes("identify-swd.tickwave")).unwrap();
        std::fs::write(dir.path().join("a.annotations.toml"), sidecar()).unwrap();
        let mut app = reading(&ctx, recording, None);
        choose(&mut app, &ctx, "SWDIO");
        assert_eq!(app.shared.served.len(), 1, "{then}");
        run_until(&mut app, &ctx, SIZE, "its end", |app| {
            app.shared.served.is_empty()
        });
        assert_eq!(app.tab.error, error.map(|why| format!("{says}{why}")));
    }
    COMMAND.set(Some(PathBuf::from("/nowhere/tickwave")));
    let dir = tempfile::tempdir().unwrap();
    let hand = dir.path().join(SIDECAR);
    std::fs::write(&hand, sidecar()).unwrap();
    let mut app = reading(
        &ctx,
        crate::testing::fixture("identify-swd.tickwave"),
        Some(hand),
    );
    choose(&mut app, &ctx, "SWDIO");
    assert!(app.tab.error.as_ref().is_some_and(|e| e.starts_with(says)));
}

/// A capture converted as it opened is in no file the command could serve, until it is saved: then
/// it's the recording Save wrote.
#[cfg(unix)]
#[test]
fn a_capture_is_served_once_it_is_saved() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    COMMAND.set(Some(stand_in(dir.path(), "")));
    let mut app = super::shaping::decoding_swd(&ctx);
    (app.tab.capture.as_mut().unwrap()).set_window(377_100_000..377_135_000);
    assert!(offered(&mut app, &ctx, "digital_3_0").1);
    click(&mut app, &ctx, egui::pos2(2.0, SIZE.y - 2.0));
    let to = dir.path().join("saved.tickwave");
    crate::testing::set_save_to(&ctx, to.clone());
    press(&mut app, &ctx, "Save");
    super::saving::saved(&mut app, &ctx);
    choose(&mut app, &ctx, "digital_3_0");
    let given = dir.path().join("given");
    until(&mut app, &ctx, "the command", |_| given.exists());
    let given = std::fs::read_to_string(given).unwrap();
    assert_eq!(given.lines().last(), to.to_str());
}
