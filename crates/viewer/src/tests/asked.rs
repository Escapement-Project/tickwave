//! A program that asks what the viewer shows, through the socket and the window's own frames: the
//! answer, what's said where there is nothing to say, and how the reader sees it was read.

use escapement_tickwave_viewing::{Found, Places, Viewing, ask_in};

use super::carrying::{edit, note, saved};
use super::converting::data;
use super::shaping::{tick, type_into};
use super::*;
use crate::asked::READ;
use crate::corner::about::READ_BY;

/// The app of `ctx` listening in a folder of its own.
pub(super) fn listening(ctx: &Context, app: &mut App) -> (tempfile::TempDir, Places) {
    let dir = tempfile::tempdir().unwrap();
    // On Windows the last part of the path alone tells it from another test's.
    let name = dir.path().file_name().unwrap();
    let places = Places::only(&dir.path().join(name));
    app.asking.start(ctx, places.clone()).unwrap();
    until(app, ctx, "listening", |app| app.asking.listens());
    (dir, places)
}

/// What a program hears, the app drawing frames meanwhile.
fn asked(app: &mut App, ctx: &Context, places: &Places) -> Found {
    let places = places.clone();
    let asking = std::thread::spawn(move || ask_in(&places).unwrap());
    run_until(app, ctx, SIZE, "the answer", |_| asking.is_finished());
    asking.join().unwrap()
}

/// The one view in the one answer.
pub(super) fn seen(app: &mut App, ctx: &Context, places: &Places) -> Viewing {
    let mut found = asked(app, ctx, places);
    assert_eq!((found.replies.len(), found.silent.len()), (1, 0));
    let mut reply = found.replies.remove(0);
    assert_eq!((reply.viewing.len(), reply.nothing.len()), (1, 0));
    reply.viewing.remove(0)
}

/// The answer is how things are when it's asked, the time with it, and says when the reader last did
/// something.
#[test]
fn a_program_is_told_what_the_window_shows_now() {
    let (_copies, ctx, mut app) = shown(false);
    let (_dir, places) = listening(&ctx, &mut app);
    let first = seen(&mut app, &ctx, &places);
    assert_eq!(first.recording.name, "identify-swd.tickwave");
    assert_eq!(first.selection, None);
    assert_eq!(first.last_used, None);
    let plot = (quiet(&mut app, &ctx).into_iter())
        .find(|(l, _)| l.starts_with("Plot."))
        .unwrap()
        .1;
    for events in crate::testing::click(plot.center()) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SIZE)),
            events,
            ..Default::default()
        };
        let mut eframe = eframe::Frame::_new_kittest();
        ctx.run_ui(input, |ui| {
            eframe::App::logic(&mut app, ui.ctx(), &mut eframe);
            eframe::App::ui(&mut app, ui, &mut eframe)
        })
        .drop_without_applying_deltas();
    }
    until(&mut app, &ctx, "cursor A", |app| {
        app.tab
            .capture
            .as_ref()
            .is_some_and(|c| c.placed()[0].is_some())
    });
    let second = seen(&mut app, &ctx, &places);
    assert!(second.cursors.a.is_some() && first.cursors.a.is_none());
    assert!(second.at > first.at, "{} {}", second.at, first.at);
    let used = second.last_used.unwrap();
    assert!(first.at < used && used < second.at, "{used}");
}

#[test]
fn an_empty_window_says_no_recording_is_open() {
    let ctx = desktop_context();
    let mut app = app(None);
    let (_dir, places) = listening(&ctx, &mut app);
    let found = asked(&mut app, &ctx, &places);
    let reply = &found.replies[0];
    assert!(reply.viewing.is_empty());
    assert_eq!(reply.nothing[0].why, "No recording is open in it");
    assert!(reply.nothing[0].empty);
}

/// Every tab says what it shows, in the row's order, and which is in front. When its reader was last
/// at it goes with each. An empty one in front says so, with the others behind it.
#[test]
fn each_tab_says_what_it_shows() {
    let (_copies, ctx, mut app) = shown(false);
    let (_dir, places) = listening(&ctx, &mut app);
    let act = |app: &mut App| {
        frame(app, &ctx, vec![egui::Event::Text("x".into())], false, None)
            .drop_without_applying_deltas();
        let input = egui::RawInput {
            events: vec![egui::Event::Text("x".into())],
            ..Default::default()
        };
        let mut eframe = eframe::Frame::_new_kittest();
        ctx.run_ui(input, |ui| eframe::App::logic(app, ui.ctx(), &mut eframe))
            .drop_without_applying_deltas();
    };
    act(&mut app);
    let other = crate::testing::fixture("energy.tickwave");
    frame(&mut app, &ctx, vec![], false, Some(&other)).drop_without_applying_deltas();
    run_until(&mut app, &ctx, SIZE, "the other", |app| {
        app.tab.opening.is_none()
    });
    let told = |app: &mut App| {
        let reply = asked(app, &ctx, &places).replies.remove(0);
        let views = (reply.viewing.into_iter()).map(|v| (v.recording.name, v.behind, v.last_used));
        (views.collect::<Vec<_>>(), reply.nothing)
    };
    let (views, nothing) = told(&mut app);
    let names = |views: &[(String, bool, Option<String>)]| {
        let each = views
            .iter()
            .map(|(name, behind, _)| (name.clone(), *behind));
        each.collect::<Vec<_>>()
    };
    let (swd, energy) = ("identify-swd.tickwave", "energy.tickwave");
    let both = |swd_behind| {
        vec![
            (swd.to_owned(), swd_behind),
            (energy.to_owned(), !swd_behind),
        ]
    };
    assert_eq!(names(&views), both(true));
    assert!(nothing.is_empty());
    assert!(views[0].2.is_some() && views[1].2.is_none(), "{views:?}");

    app.tabs_do(&ctx, Do::Show(0));
    assert_eq!(names(&told(&mut app).0), both(false));
    app.tabs_do(&ctx, Do::New);
    let (views, nothing) = told(&mut app);
    assert!(views.len() == 2 && views.iter().all(|(_, behind, _)| *behind));
    assert!(nothing[0].empty);
}

/// A window whose thread is held up, as by a stopped process, is told from one that isn't open.
#[test]
fn a_window_that_gives_no_answer_is_said_to() {
    let (_copies, ctx, mut app) = shown(false);
    let (_dir, places) = listening(&ctx, &mut app);
    let found = ask_in(&places).unwrap();
    assert!(found.replies[0].viewing.is_empty());
    let why = &found.replies[0].nothing[0].why;
    assert!(why.contains("no answer"), "{why}");
    // Nobody read it, so the reader isn't told anyone did.
    quiet(&mut app, &ctx);
    eframe::App::logic(&mut app, &ctx, &mut eframe::Frame::_new_kittest());
    assert!(
        !quiet(&mut app, &ctx)
            .iter()
            .any(|(l, _)| l.starts_with(READ.english()))
    );
}

/// Asked, the viewer changes nothing: no view, no setting, no file.
#[test]
fn being_asked_changes_nothing() {
    let (copies, ctx, mut app) = shown(true);
    let (_dir, places) = listening(&ctx, &mut app);
    let files = || {
        let mut files: Vec<_> = (std::fs::read_dir(copies.path()).unwrap())
            .map(|e| e.unwrap())
            .map(|e| (e.path(), e.metadata().unwrap().modified().unwrap()))
            .collect();
        files.sort();
        files
    };
    let (before, on_disk) = (seen(&mut app, &ctx, &places), files());
    let after = seen(&mut app, &ctx, &places);
    assert_eq!(before.unsaved_notes, 1);
    let at = before.at.clone();
    assert_eq!(Viewing { at, ..after }, before);
    assert_eq!(files(), on_disk);
}

/// The eye beside the recording's name and the details' row say a program has read the viewer, from
/// when one first has. The eye has its room from the start, so no control moves as it comes; pressed,
/// it says so in a sheet, in place of the one that was open.
#[test]
fn the_reader_is_told_that_a_program_read_it() {
    let (_copies, ctx, mut app) = shown(false);
    let (_dir, places) = listening(&ctx, &mut app);
    press(&mut app, &ctx, "identify-swd");
    press(&mut app, &ctx, "All details");
    // The sheet goes up as they unfold in it.
    let mut before = quiet(&mut app, &ctx);
    let still = (0..100).any(|_| {
        let next = quiet(&mut app, &ctx);
        std::mem::replace(&mut before, next.clone()) == next
    });
    assert!(still, "the sheet never lay still: {before:?}");
    let has = |nodes: &[(String, egui::Rect)], start: &str| {
        nodes.iter().any(|(l, _)| l.starts_with(start))
    };
    assert!(!has(&before, READ.english()));
    assert!(has(&before, READ_BY.english()) && has(&before, "Not since the viewer opened"));
    seen(&mut app, &ctx, &places);
    let after = quiet(&mut app, &ctx);
    assert!(has(&after, READ.english()), "{after:?}");
    assert!(has(&after, "Last at ") && !has(&after, "Not since"));
    let place = |nodes: &[(String, egui::Rect)], label: &str| {
        (nodes.iter().find(|(l, _)| l == label)).map(|(_, rect)| *rect)
    };
    for label in ["identify-swd", "Forward again", "All details", "find"] {
        assert!(place(&before, label).is_some(), "{label}");
        assert_eq!(place(&before, label), place(&after, label), "{label}");
    }
    let (said, eye) = after
        .iter()
        .find(|(l, _)| l.starts_with(READ.english()))
        .unwrap();
    assert_eq!(eye.size(), egui::Vec2::splat(28.0));
    click(&mut app, &ctx, eye.center());
    let read = quiet(&mut app, &ctx);
    assert!(has(&read, "Read by a program") && !has(&read, "All details"));
    assert_eq!(read.iter().filter(|(l, _)| l == said).count(), 2);
}

/// Where the viewer can't listen, the details say so and why.
#[test]
#[cfg(unix)]
fn a_viewer_that_cant_listen_says_why() {
    let (copies, ctx, mut app) = shown(false);
    let file = copies.path().join("file");
    std::fs::write(&file, "").unwrap();
    app.asking.start(&ctx, Places::only(&file)).unwrap();
    until(&mut app, &ctx, "refused", |app| {
        app.asking.read().line.starts_with("They can't")
    });
    assert!(app.asking.read().line.contains(file.to_str().unwrap()));
}

/// A capture not saved is told by the files it came from, with each channel's name as typed, its
/// move and its trim, and every note and decoder on it unsaved. Saved, it is a recording.
#[test]
fn a_capture_not_saved_is_told_by_its_files() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("saved.tickwave");
    let source = data().join("saleae/swd50-cut");
    let (ctx, mut app) = super::carrying::shaped(&source, &to);
    let (_dir, places) = listening(&ctx, &mut app);
    type_into(&mut app, &ctx, "Name for analog_0", "supply");
    super::shaping::press_own(&mut app, &ctx, "analog_0");
    type_into(&mut app, &ctx, "Move analog_0 by", "-40 ns");
    type_into(&mut app, &ctx, "Keep analog_0 from", "10 µs");
    edit(&mut app, &ctx, note(0, "here", (100, 200), &[]));
    let shown = seen(&mut app, &ctx, &places);
    let recording = &shown.recording;
    assert!(!recording.saved);
    assert_eq!((&recording.path, &recording.id), (&None, &None));
    assert!(!recording.made_of.is_empty());
    for file in &recording.made_of {
        let file = Path::new(file);
        assert!(file.is_absolute() && file.exists(), "{file:?}");
        assert!(file.to_str().unwrap().contains("swd50-cut"), "{file:?}");
    }
    let analog = (shown.channels.iter())
        .find(|c| c.name == "analog_0")
        .unwrap();
    assert_eq!(analog.shown_as.as_deref(), Some("supply"));
    assert_eq!(analog.moved.as_ref().map(|by| by.tick), Some(-40));
    let kept = analog.kept.as_ref().unwrap();
    assert_eq!((kept.start.tick, kept.end.tick), (10_000, 50_000));
    let other = shown.channels.iter().find(|c| c.name == "analog_1");
    let other = other.unwrap();
    assert_eq!(
        (&other.shown_as, &other.moved, &other.kept),
        (&None, &None, &None)
    );
    assert_eq!(shown.unsaved_notes, 1);

    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);
    let shown = seen(&mut app, &ctx, &places);
    assert!(shown.recording.saved && shown.recording.made_of.is_empty());
    assert_eq!(shown.recording.path.as_deref(), to.to_str());
    assert!(shown.recording.id.is_some());
    assert_eq!(shown.unsaved_notes, 0);
}

/// A merge not saved is told by the recordings in it.
#[test]
fn a_merge_not_saved_is_told_by_its_recordings() {
    let ctx = desktop_context();
    let (copies, mut app) = super::merging::merging(&ctx);
    let (_dir, places) = listening(&ctx, &mut app);
    let recording = seen(&mut app, &ctx, &places).recording;
    assert!(!recording.saved && recording.id.is_none());
    let names: Vec<_> = ["identify-swd.tickwave", "energy.tickwave"]
        .map(|name| copies.path().join(name).display().to_string())
        .into();
    assert_eq!(recording.made_of, names);
}

/// A channel ticked off in the Channels menu goes from the answer with its row.
#[test]
fn a_channel_hidden_is_not_among_those_shown() {
    let (_copies, ctx, mut app) = shown(false);
    let (_dir, places) = listening(&ctx, &mut app);
    let names = |app: &mut App| -> Vec<String> {
        let shown = seen(app, &ctx, &places);
        shown.channels.into_iter().map(|c| c.name).collect()
    };
    assert_eq!(names(&mut app), ["SWCLK", "SWDIO"]);
    tick(&mut app, &ctx, &["SWCLK"]);
    assert_eq!(names(&mut app), ["SWDIO"]);
}
