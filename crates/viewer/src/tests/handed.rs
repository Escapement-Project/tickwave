//! A recording that another program hands over, through the socket and the window's own frames:
//! which window takes it, what the window then shows, and what it keeps.

use std::time::{Duration, Instant, SystemTime};

use eframe::egui::ViewportCommand;
use escapement_tickwave_viewing::Places;
use escapement_tickwave_viewing::open::{Ask, Request, hand_over_in};

use super::adding::showing;
use super::carrying::capture;
use super::converting::{data, settled};
use super::*;

/// The app of `ctx` taking recordings in a folder of its own.
pub(super) fn listening(ctx: &Context, app: &mut App) -> (tempfile::TempDir, Places) {
    let dir = tempfile::tempdir().unwrap();
    // On Windows the last part of the path alone tells it from another test's.
    let name = dir.path().file_name().unwrap();
    let places = Places::only(&dir.path().join(name));
    app.handed.start(ctx, places.clone()).unwrap();
    until(app, ctx, "listening", |app| app.handed.listens());
    (dir, places)
}

pub(super) fn request(recording: impl AsRef<Path>) -> Request {
    Request {
        recording: recording.as_ref().to_str().unwrap().into(),
        ..Request::default()
    }
}

/// Whether the window had what `request` names open, or took it where it was empty. One that opens it
/// beside what it had is put back as it was.
pub(super) fn takes(app: &mut App, ctx: &Context, places: &Places, request: Request) -> bool {
    match took(app, ctx, places, request) {
        Took::There => true,
        Took::Beside => {
            shut_the_new_one(app);
            false
        }
        Took::Not => false,
    }
}

/// Where a window has what it was handed.
#[derive(Debug, PartialEq)]
pub(super) enum Took {
    /// In a tab that it had.
    There,
    /// In a new one, in front.
    Beside,
    Not,
}

/// Takes the tab in front, the last, out of the row, with the one before it in front again.
fn shut_the_new_one(app: &mut App) {
    let last = app.behind.count() - 1;
    assert_eq!(app.behind.place(), last);
    app.behind.take(&mut app.tab, last);
}

/// What the window did with `request`, the app drawing frames meanwhile. A window that takes one
/// comes forward, and no other does.
pub(super) fn took(app: &mut App, ctx: &Context, places: &Places, request: Request) -> Took {
    let had = app.behind.count();
    let places = places.clone();
    let handing = std::thread::spawn(move || {
        loop {
            let asked = Instant::now();
            let taken = hand_over_in(&places, &request);
            // Frames late under load leave it with no answer, which takes this long at least: a
            // refusal comes sooner.
            if taken || asked.elapsed() < Ask::Take.within() {
                return taken;
            }
        }
    });
    let began = Instant::now();
    let mut told = Vec::new();
    loop {
        // One frame more once it's answered: what it sent the window goes with the next.
        let last = handing.is_finished();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SIZE)),
            ..Default::default()
        };
        let mut eframe = eframe::Frame::_new_kittest();
        let out = crate::testing::as_frame(|| {
            ctx.run_ui(input, |ui| {
                eframe::App::logic(app, ui.ctx(), &mut eframe);
                eframe::App::ui(app, ui, &mut eframe)
            })
        });
        told.extend(commands(out));
        if last {
            break;
        }
        assert!(began.elapsed() < crate::testing::HANGS, "no answer");
        std::thread::sleep(Duration::from_millis(2));
    }
    let taken = handing.join().unwrap();
    let forward = told.contains(&ViewportCommand::Focus);
    assert_eq!(forward, taken, "{told:?}");
    assert_eq!(told.contains(&ViewportCommand::Minimized(false)), taken);
    match app.behind.count() - had {
        0 if taken => Took::There,
        0 => Took::Not,
        1 if taken => Took::Beside,
        new => panic!("{new} new tabs, {taken}"),
    }
}

/// `path` written again as it is, later than anything read it.
fn write_again(path: &Path) {
    let file = std::fs::File::options().append(true).open(path).unwrap();
    let later = SystemTime::now() + Duration::from_secs(2);
    file.set_modified(later).unwrap();
}

/// The window that has the recording takes it by any path to it, and stays as it is but for where
/// the request says to go; what isn't saved is kept.
#[test]
fn the_window_that_has_the_recording_goes_to_the_stretch_and_keeps_its_changes() {
    let (copies, ctx, mut app) = shown(true);
    let (_dir, places) = listening(&ctx, &mut app);
    capture(&mut app).set_window(500..900);
    let file = copies.path().join("identify-swd.tickwave");
    let roundabout = copies.path().join(".").join("identify-swd.tickwave");
    assert!(takes(&mut app, &ctx, &places, request(&roundabout)));
    assert_eq!(capture(&mut app).window(), Some(500..900));
    assert!(app.tab.opening.is_none());

    let there = Request {
        window: Some("1000..3000".into()),
        ..request(&file)
    };
    assert!(takes(&mut app, &ctx, &places, there));
    assert_eq!(capture(&mut app).window(), Some(1000..3000));
    assert!(capture(&mut app).unsaved());
    assert!(app.tab.opening.is_none() && app.tab.leaving.is_none());
}

#[cfg(unix)]
#[test]
fn a_link_to_the_recording_is_the_recording() {
    let (copies, ctx, mut app) = shown(false);
    let (_dir, places) = listening(&ctx, &mut app);
    let link = copies.path().join("link.tickwave");
    std::os::unix::fs::symlink(copies.path().join("identify-swd.tickwave"), &link).unwrap();
    assert!(takes(&mut app, &ctx, &places, request(&link)));
}

/// Gone to by an annotation's id, or on the plot while a persistence view shows, and to a
/// persistence view.
#[test]
fn it_goes_to_an_annotation_and_to_and_from_a_persistence_view() {
    let dir = copies(&[
        ("identify-swd.tickwave", "x.tickwave"),
        ("persistence.annotations.toml", "x.annotations.toml"),
    ]);
    let file = dir.path().join("x.tickwave");
    let ctx = desktop_context();
    let mut app = showing(&ctx, &file);
    let (_dir, places) = listening(&ctx, &mut app);
    let view = Request {
        persistence: Some("times".into()),
        ..request(&file)
    };
    assert!(takes(&mut app, &ctx, &places, view));
    assert_eq!(capture(&mut app).persistence(), Some("times"));
    // A plain one leaves the reader where he is.
    assert!(takes(&mut app, &ctx, &places, request(&file)));
    assert_eq!(capture(&mut app).persistence(), Some("times"));

    let before = capture(&mut app).window();
    let at = Request {
        at: Some("span".into()),
        ..request(&file)
    };
    assert!(takes(&mut app, &ctx, &places, at));
    assert_eq!(capture(&mut app).persistence(), None);
    run_until(&mut app, &ctx, SIZE, "the annotation", |app| {
        let window = app.tab.capture.as_ref().unwrap().window();
        window != before && window.is_some_and(|w| w.start < 377_050_000 && w.end > 377_120_000)
    });
}

/// An empty window opens it as the command line would, in the stretch asked for and with the
/// cursors. One handed later takes their place, inside the capture, and one without leaves them.
#[test]
fn an_empty_window_takes_a_recording() {
    let dir = copies(&[("identify-swd.tickwave", "x.tickwave")]);
    let file = dir.path().join("x.tickwave");
    let ctx = desktop_context();
    let mut app = app(None);
    let (_dir, places) = listening(&ctx, &mut app);
    let there = Request {
        window: Some("1000..3000".into()),
        cursors: vec!["2us".into(), "1500".into()],
        ..request(&file)
    };
    assert!(takes(&mut app, &ctx, &places, there));
    settled(&mut app, &ctx, "the recording");
    assert_eq!(app.tab.error, None);
    assert_eq!(capture(&mut app).source.name(), "x.tickwave");
    assert_eq!(capture(&mut app).window(), Some(1000..3000));
    let cursors = |app: &mut App| capture(app).cursor_ticks();
    assert_eq!(cursors(&mut app), [Some(2000), Some(1500)]);
    assert!(takes(&mut app, &ctx, &places, request(&file)));
    assert_eq!(cursors(&mut app), [Some(2000), Some(1500)]);
    let before_it = Request {
        cursors: vec!["-5us".into()],
        ..request(&file)
    };
    assert!(takes(&mut app, &ctx, &places, before_it));
    assert_eq!(cursors(&mut app), [Some(0), None]);
}

/// A capture is converted, as a double click on it has it. What isn't saved as a recording is no
/// file's: the same capture again gets a tab of its own.
#[test]
fn an_empty_window_converts_a_capture_and_has_no_recording_by_it() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("demo-logic.vcd");
    std::fs::copy(data().join("import/demo-logic.vcd"), &file).unwrap();
    let ctx = desktop_context();
    let mut app = app(None);
    let (_dir, places) = listening(&ctx, &mut app);
    assert!(takes(&mut app, &ctx, &places, request(&file)));
    settled(&mut app, &ctx, "the conversion");
    assert!(capture(&mut app).stage.shaping().is_some());
    assert!(!takes(&mut app, &ctx, &places, request(&file)));
}

/// A window that shows another recording opens it in a tab beside, in front, and one that has it in a
/// tab behind brings that to the front, where the request says. One that asks the reader something
/// takes none, unless it's the one asked about.
#[test]
fn a_window_with_another_recording_takes_it_in_a_tab() {
    let (copies, ctx, mut app) = shown(true);
    let first = copies.path().join("identify-swd.tickwave");
    let other = copies.path().join("other.tickwave");
    std::fs::copy(&first, &other).unwrap();
    let (_dir, places) = listening(&ctx, &mut app);
    let there = |path: &Path| Request {
        window: Some("1000..3000".into()),
        ..request(path)
    };
    assert_eq!(took(&mut app, &ctx, &places, there(&other)), Took::Beside);
    settled(&mut app, &ctx, "the other");
    assert_eq!(app.tab.error, None);
    assert_eq!(capture(&mut app).path(), other);
    assert_eq!(capture(&mut app).window(), Some(1000..3000));
    assert_eq!((app.behind.place(), app.behind.count()), (1, 2));

    assert_eq!(took(&mut app, &ctx, &places, there(&first)), Took::There);
    assert_eq!((app.behind.place(), app.behind.count()), (0, 2));
    assert_eq!(capture(&mut app).path(), first);
    assert_eq!(capture(&mut app).window(), Some(1000..3000));
    assert!(capture(&mut app).unsaved(), "as it was left");

    app.act(&ctx, &eframe::Frame::_new_kittest(), Command::Address);
    let missing = copies.path().join("missing.tickwave");
    for asked in [&other, &missing] {
        assert_eq!(took(&mut app, &ctx, &places, request(asked)), Took::Not);
    }
    assert_eq!(took(&mut app, &ctx, &places, request(&first)), Took::There);
    assert!(app.shared.address.is_some() && app.tab.opening.is_none());
    app.shared.address = None;
    quiet(&mut app, &ctx);
    assert_eq!(took(&mut app, &ctx, &places, request(&other)), Took::There);
    assert_eq!(app.behind.place(), 1);
}

/// With a sidecar, it's the window that has that one; without, whichever sidecar it has.
#[test]
fn a_sidecar_asked_for_must_be_the_one_shown() {
    let dir = copies(&[
        ("identify-swd.tickwave", "x.tickwave"),
        ("persistence.annotations.toml", "one.annotations.toml"),
        ("persistence.annotations.toml", "two.annotations.toml"),
    ]);
    let file = dir.path().join("x.tickwave");
    let sidecar = |name: &str| dir.path().join(name).to_str().map(str::to_owned);
    let ctx = desktop_context();
    let mut plain = showing(&ctx, &file);
    let one = Some(dir.path().join("one.annotations.toml"));
    let mut app = app(Some(Capture::open(&ctx, file.clone(), one).unwrap()));
    settled(&mut app, &ctx, "the recording");
    let with = |name| Request {
        sidecar: sidecar(name),
        ..request(&file)
    };
    let (_dir, places) = listening(&ctx, &mut app);
    assert!(takes(&mut app, &ctx, &places, request(&file)));
    assert!(takes(&mut app, &ctx, &places, with("one.annotations.toml")));
    assert!(!takes(
        &mut app,
        &ctx,
        &places,
        with("two.annotations.toml")
    ));

    let (_dir, places) = listening(&ctx, &mut plain);
    assert!(!takes(
        &mut plain,
        &ctx,
        &places,
        with("one.annotations.toml")
    ));
}

/// Written since the window read it, the recording or its sidecar isn't what the window shows; the
/// window's own Save leaves it what it shows.
#[test]
fn a_window_has_no_recording_that_was_written_since() {
    let (copies, ctx, mut app) = shown(true);
    let file = copies.path().join("identify-swd.tickwave");
    let (_dir, places) = listening(&ctx, &mut app);
    let as_it_was = std::fs::metadata(&file).unwrap().modified().unwrap();
    press(&mut app, &ctx, "Save");
    until(&mut app, &ctx, "the save", |app| {
        !app.tab.capture.as_ref().unwrap().editing_changed()
    });
    let saved = std::fs::metadata(&file).unwrap().modified().unwrap();
    assert!(saved > as_it_was);
    assert!(takes(&mut app, &ctx, &places, request(&file)));
    write_again(&file);
    assert!(!takes(&mut app, &ctx, &places, request(&file)));

    for there in [false, true] {
        let (copies, ctx, mut app) = shown(false);
        let file = copies.path().join("identify-swd.tickwave");
        let sidecar = copies.path().join("identify-swd.annotations.toml");
        let write = || {
            let persistence = crate::testing::fixture("persistence.annotations.toml");
            std::fs::copy(persistence, &sidecar).unwrap();
        };
        if there {
            write();
            app = showing(&ctx, &file);
        }
        let (_dir, places) = listening(&ctx, &mut app);
        assert!(takes(&mut app, &ctx, &places, request(&file)), "{there}");
        write();
        write_again(&sidecar);
        assert!(!takes(&mut app, &ctx, &places, request(&file)), "{there}");
    }
}

/// The files a sidecar includes are part of what the window shows.
#[test]
fn a_window_has_no_recording_whose_includes_were_written_since() {
    let dir = copies(&[("identify-swd.tickwave", "x.tickwave")]);
    let file = dir.path().join("x.tickwave");
    let included = dir.path().join("x.jsonl");
    let id = "blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697";
    let hand = [
        "format = \"tickwave-annotations/1\"",
        "recording = \"x.tickwave\"",
        &format!("recording_id = \"{id}\""),
        "include = [\"x.jsonl\"]",
    ];
    std::fs::write(dir.path().join("x.annotations.toml"), hand.join("\n")).unwrap();
    let head = format!(
        "{{\"format\":\"tickwave-annotations/1\",\"source\":\"x\",\"recording_id\":\"{id}\"}}"
    );
    let line = "{\"id\":\"a\",\"start\":5}";
    std::fs::write(&included, format!("{head}\n{line}\n")).unwrap();
    let ctx = desktop_context();
    let mut app = showing(&ctx, &file);
    assert_eq!(capture(&mut app).annotation_failure(), None);
    let (_dir, places) = listening(&ctx, &mut app);
    assert!(takes(&mut app, &ctx, &places, request(&file)));
    write_again(&included);
    assert!(!takes(&mut app, &ctx, &places, request(&file)));
}

/// One that opens the recording has it already: a double click made twice is one window's.
#[test]
fn a_window_still_opening_the_recording_has_it() {
    let dir = copies(&[("identify-swd.tickwave", "x.tickwave")]);
    let file = dir.path().join("x.tickwave");
    let ctx = desktop_context();
    let mut app = app(None);
    let (_dir, places) = listening(&ctx, &mut app);
    app.tab
        .open(&mut app.shared, &ctx, file.clone(), None, OpenAt::default());
    let held = app.tab.opening.take().unwrap();
    // The open under way stays under way: its worker's result is never read.
    app.tab.opening = Some(Opening {
        result: Pending::spawn(&ctx, "tickwave open", || {
            loop {
                std::thread::park()
            }
        })
        .unwrap(),
        ..held
    });
    let there = Request {
        window: Some("1000..3000".into()),
        ..request(&file)
    };
    assert!(!takes(&mut app, &ctx, &places, there));
    assert!(takes(&mut app, &ctx, &places, request(&file)));
}

/// Opened by its address, it's had by that address, and by no file's path; its sidecar likewise.
#[test]
fn a_recording_at_an_address_is_had_by_it() {
    let fixture = |name: &str| (name.to_owned(), crate::testing::fixture_bytes(name));
    let sidecar = "persistence.annotations.toml";
    let server = site(vec![fixture("identify-swd.tickwave"), fixture(sidecar)]);
    let url = server.url("/f/identify-swd.tickwave");
    let with = |sidecar: String| Request {
        sidecar: Some(sidecar),
        ..request(&url)
    };
    let sidecar_url = server.url(&format!("/f/{sidecar}"));
    let ctx = desktop_context();
    let mut app = app(None);
    let (_dir, places) = listening(&ctx, &mut app);
    let first = with(sidecar_url.clone());
    assert!(takes(&mut app, &ctx, &places, first), "empty");
    settled(&mut app, &ctx, "the recording");
    let file = crate::testing::fixture("identify-swd.tickwave");
    let sidecar_file = crate::testing::fixture(sidecar);
    for (request, has_it) in [
        (request(&url), true),
        (request(format!("{url}?v=2")), false),
        (request(file), false),
        (with(sidecar_url.clone()), true),
        (with(format!("{sidecar_url}?v=2")), false),
        (with(sidecar_file.to_str().unwrap().into()), false),
    ] {
        let said = format!("{request:?}");
        assert_eq!(takes(&mut app, &ctx, &places, request), has_it, "{said}");
    }
}

/// What the command line couldn't give is refused, and changes nothing.
#[test]
fn a_request_no_command_line_makes_is_refused() {
    let ctx = desktop_context();
    let mut app = app(None);
    let (_dir, places) = listening(&ctx, &mut app);
    let file = crate::testing::fixture("identify-swd.tickwave");
    let bad = [
        request("identify-swd.tickwave"),
        request(""),
        Request {
            window: Some("soon".into()),
            ..request(&file)
        },
        Request {
            sidecar: Some("identify-swd.annotations.toml".into()),
            ..request(&file)
        },
    ];
    for bad in bad {
        let said = format!("{bad:?}");
        assert!(!takes(&mut app, &ctx, &places, bad), "{said}");
        assert!(
            app.tab.opening.is_none() && app.tab.error.is_none(),
            "{said}"
        );
    }
}

/// A window whose thread is held up, before it's asked anything or once it has said it's empty, costs
/// the reader a second, and doesn't open the recording once it goes on: the program that asked has
/// opened it by then.
#[test]
fn a_window_that_was_held_up_opens_nothing_late() {
    let dir = copies(&[("identify-swd.tickwave", "x.tickwave")]);
    let ctx = desktop_context();
    let mut app = app(None);
    let (_dir, places) = listening(&ctx, &mut app);
    let logic = |app: &mut App| {
        eframe::App::logic(app, &ctx, &mut eframe::Frame::_new_kittest());
    };
    for says_empty in [false, true] {
        let (places, request) = (places.clone(), request(dir.path().join("x.tickwave")));
        let began = Instant::now();
        let handing = std::thread::spawn(move || hand_over_in(&places, &request));
        if says_empty {
            while !app.handed.waits() {
                assert!(began.elapsed() < crate::testing::HANGS, "not asked");
                std::thread::sleep(Duration::from_millis(2));
            }
            logic(&mut app);
        }
        assert!(!handing.join().unwrap(), "{says_empty}");
        assert!(began.elapsed() < Duration::from_secs(2), "{says_empty}");
        assert!(app.handed.waits());
        logic(&mut app);
        let nothing = app.tab.opening.is_none() && app.tab.capture.is_none();
        assert!(nothing, "{says_empty}");
    }
}

/// A window about to close takes nothing: the recording would go with it.
#[test]
fn a_window_that_closes_takes_nothing() {
    let (copies, ctx, mut app) = shown(false);
    let (_dir, places) = listening(&ctx, &mut app);
    let file = copies.path().join("identify-swd.tickwave");
    app.shared.closing = true;
    assert!(!takes(&mut app, &ctx, &places, request(&file)));
}

fn asked_by(args: &[&str]) -> Option<Request> {
    let args = ["tickwave-viewer"].iter().chain(args);
    crate::handed::request(&crate::Args::try_parse_from(args).unwrap())
}

/// The command line's own words go over, a path made whole from the folder the program runs in and
/// an address as it is.
#[test]
fn the_command_line_is_handed_over_whole() {
    let here = std::env::current_dir().unwrap();
    let whole = |name: &str| here.join(name).to_str().unwrap().to_owned();
    let given = asked_by(&[
        "x.tickwave",
        "--sidecar=y.toml",
        "--at=a",
        "--window=1us..2us",
        "--cursor=2us",
        "--cursor",
        "-1us",
        "--persistence=p",
        "--module=m.wasm",
    ]);
    let expected = Request {
        recording: whole("x.tickwave"),
        sidecar: Some(whole("y.toml")),
        at: Some("a".into()),
        window: Some("1us..2us".into()),
        cursors: vec!["2us".into(), "-1us".into()],
        persistence: Some("p".into()),
        modules: vec![whole("m.wasm")],
    };
    assert_eq!(given, Some(expected));
    let address = "HTTPS://e.org/a/../r.tickwave?v=1";
    assert_eq!(asked_by(&[address]), Some(request(address)));
}

/// `--new-window`, and a start with nothing to open, ask no window.
#[test]
fn a_window_of_its_own_is_asked_for() {
    assert_eq!(asked_by(&["--new-window", "x.tickwave"]), None);
    assert_eq!(asked_by(&["--new-window"]), None);
    assert_eq!(asked_by(&[]), None);
}

/// A name that isn't text goes to no other window, nor does a recording without the sidecar it was
/// given with.
#[cfg(unix)]
#[test]
fn a_name_that_is_not_text_stays() {
    use std::ffi::{OsStr, OsString};
    use std::os::unix::ffi::OsStrExt;
    let odd = OsStr::from_bytes(b"\xff.tickwave").to_owned();
    let args = |given: &[OsString]| {
        let args = std::iter::once(OsString::from("tickwave-viewer")).chain(given.iter().cloned());
        crate::handed::request(&crate::Args::try_parse_from(args).unwrap())
    };
    assert_eq!(args(std::slice::from_ref(&odd)), None);
    assert_eq!(args(&["x.tickwave".into(), "--sidecar".into(), odd]), None);
}
