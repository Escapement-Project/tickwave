//! A note that is being written isn't lost with the window or the recording: each way they go asks
//! first, and goes on once the reader drops the note.

use super::carrying::{capture, edit, note, saved, shaped};
use super::converting::data;
use super::following::Window;
use super::*;
use crate::capture::Saves;
use crate::testing::{Node, nodes_of};
use escapement_tickwave_words::Marked;

const DROP: &str = "Drop the note you're writing?";

fn nodes(app: &mut App, ctx: &Context) -> Vec<Node> {
    let out = frame(app, ctx, vec![], false, None);
    let nodes = nodes_of(&out);
    out.drop_without_applying_deltas();
    nodes
}

/// What is in the form's first field, where there is a form.
fn written(app: &mut App, ctx: &Context) -> Option<String> {
    let nodes = nodes(app, ctx);
    let field = nodes.iter().find(|n| n.label == "What happens here");
    field.map(|n| n.value.clone())
}

fn asks(app: &mut App, ctx: &Context, words: &str) -> bool {
    // An ask's first frame only sizes it.
    quiet(app, ctx);
    quiet(app, ctx).iter().any(|(said, _)| said == words)
}

fn close(app: &mut App, ctx: &Context) -> Vec<egui::ViewportCommand> {
    commands(frame(app, ctx, vec![], true, None))
}

/// Presses `label`, and whether the window was told to close.
fn closes(app: &mut App, ctx: &Context, label: &str) -> bool {
    let nodes = quiet(app, ctx);
    let (_, at) = nodes.iter().find(|(l, _)| l == label).unwrap();
    let mut closes = false;
    for events in crate::testing::click(at.center()) {
        let told = commands(frame(app, ctx, events, false, None));
        closes |= told.contains(&egui::ViewportCommand::Close);
    }
    closes |=
        commands(frame(app, ctx, vec![], false, None)).contains(&egui::ViewportCommand::Close);
    closes
}

/// Once the note is dropped the notes that aren't saved are asked about, as ever.
#[test]
fn closing_the_window_asks_about_the_note_and_then_the_unsaved_ones() {
    let stays = egui::ViewportCommand::CancelClose;
    for unsaved in [false, true] {
        let (_dir, ctx, mut app) = shown(unsaved);
        write_a_note(&mut app, &ctx);
        assert!(close(&mut app, &ctx).contains(&stays));
        assert!(asks(&mut app, &ctx, DROP));
        press(&mut app, &ctx, "Keep writing");
        assert!(app.tab.leaving.is_none());
        assert_eq!(written(&mut app, &ctx).as_deref(), Some("Mine"));
        assert!(close(&mut app, &ctx).contains(&stays));
        assert!(asks(&mut app, &ctx, DROP));
        assert!(closes(&mut app, &ctx, "Drop it"), "it goes on closing");
        // Which is asked for again, as the reader's was.
        assert_eq!(close(&mut app, &ctx).contains(&stays), unsaved);
        assert_eq!(asks(&mut app, &ctx, LOSE_ON_CLOSE.english()), unsaved);
        assert_eq!(written(&mut app, &ctx), None);
    }
}

/// The tab stays until the note is dropped. One that was opening in its place as the note was begun
/// waits for the answer, and is put away where the reader goes on writing.
#[test]
fn the_tab_and_what_opens_in_it_wait_for_the_note() {
    let other = crate::testing::fixtures().join("energy.tickwave");
    let (_dir, ctx, mut app) = shown(false);
    let first = app.tab.capture.as_ref().unwrap().path();
    let shows = |app: &App| app.tab.capture.as_ref().unwrap().path();
    write_a_note(&mut app, &ctx);
    app.tabs_do(&ctx, Do::Shut(0));
    assert!(asks(&mut app, &ctx, DROP));
    press(&mut app, &ctx, "Keep writing");
    assert!(app.tab.leaving.is_none());
    assert_eq!(written(&mut app, &ctx).as_deref(), Some("Mine"));

    press(&mut app, &ctx, "Cancel");
    let at = OpenAt::default();
    (app.tab).open(&mut app.shared, &ctx, other, None, at);
    write_a_note(&mut app, &ctx);
    run_until(&mut app, &ctx, SIZE, "it opened", |app| {
        app.tab.opening.is_none()
    });
    assert!(asks(&mut app, &ctx, DROP));
    press(&mut app, &ctx, "Keep writing");
    assert_eq!(written(&mut app, &ctx).as_deref(), Some("Mine"));
    assert_eq!(shows(&app), first);

    app.tabs_do(&ctx, Do::Shut(0));
    assert!(asks(&mut app, &ctx, DROP));
    press(&mut app, &ctx, "Drop it");
    quiet(&mut app, &ctx);
    assert!(app.tab.empty());
}

/// The recording Save wrote goes, as the capture it came from comes back, once the note begun on it
/// is dropped.
#[test]
fn shape_again_waits_for_the_note() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = shaped(
        &data().join("saleae/swd50-cut"),
        &dir.path().join("x.tickwave"),
    );
    edit(&mut app, &ctx, note(0, "first", (100, 200), &[]));
    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);
    write_a_note(&mut app, &ctx);
    in_sheet(&mut app, &ctx, "Shape again");
    assert!(asks(&mut app, &ctx, DROP));
    assert!(capture(&mut app).stage.shaping().is_none());
    press(&mut app, &ctx, "Keep writing");
    assert_eq!(written(&mut app, &ctx).as_deref(), Some("Mine"));
    in_sheet(&mut app, &ctx, "Shape again");
    assert!(asks(&mut app, &ctx, DROP));
    press(&mut app, &ctx, "Drop it");
    quiet(&mut app, &ctx);
    assert!(capture(&mut app).stage.shaping().is_some());
}

/// Save would write the file without it, one begun as a dialog asks where to save too.
#[test]
fn save_waits_for_the_note() {
    let (_dir, ctx, mut app) = shown(true);
    assert_eq!(capture(&mut app).to_save(), Ok(Saves::Notes));
    write_a_note(&mut app, &ctx);
    let why = "Add the note you're writing first, or drop it";
    let save = capture(&mut app).to_save().map_err(Marked::english);
    assert_eq!(save, Err(why));
    let said = nodes(&mut app, &ctx);
    let save = said.iter().find(|n| n.label == "Save").unwrap();
    assert!(save.off);
    press(&mut app, &ctx, "Cancel");
    quiet(&mut app, &ctx);
    assert_eq!(capture(&mut app).to_save(), Ok(Saves::Notes));

    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("x.tickwave");
    let (ctx, mut app) = shaped(&data().join("saleae/swd50-cut"), &to);
    write_a_note(&mut app, &ctx);
    capture(&mut app).start_save(&ctx, to);
    let shaping = capture(&mut app).stage.shaping().unwrap();
    assert_eq!(shaping.problem.as_deref(), Some(why));
    assert_eq!(written(&mut app, &ctx).as_deref(), Some("Mine"));
}

/// As the recording being followed is finished, the note goes on being written over what has taken
/// its place, and goes into that.
#[test]
fn a_note_goes_on_being_written_as_the_recording_is_finished() {
    let mut w = Window::new();
    let ctx = w.ctx.clone();
    capture(&mut w.app).place_cursors([100_000, 700_000]);
    write_a_note(&mut w.app, &ctx);
    let ends = capture(&mut w.app).placed();
    let field = ctx.memory(|m| m.focused());
    assert!(field.is_some(), "the caret is in its words");
    w.finish();
    assert_eq!(written(&mut w.app, &ctx).as_deref(), Some("Mine"));
    assert_eq!(ctx.memory(|m| m.focused()), field);
    assert_eq!(capture(&mut w.app).placed(), ends);
    press(&mut w.app, &ctx, "Add the note");
    until(&mut w.app, &ctx, "the note added", |app| {
        let on = app.tab.capture.as_ref().unwrap();
        on.editing_changed() && !on.editing()
    });
    let text = capture(&mut w.app).document().unwrap().text().to_owned();
    assert!(text.contains("id = \"mine\""), "{text}");
}

/// Another window writes the sidecar both have open: this one's note is written on, and Save says
/// the file has changed rather than lose either's.
#[test]
fn a_sidecar_another_window_saved_keeps_both_notes() {
    let (dir, ctx, mut first) = shown(false);
    let recording = first.tab.capture.as_ref().unwrap().path();
    let beside = dir.path().join("identify-swd.annotations.toml");
    let id = first.tab.capture.as_ref().unwrap().id();
    let head = format!("format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n");
    std::fs::write(&beside, &head).unwrap();
    first.tab.capture = Some(Capture::open(&ctx, recording, None).unwrap());
    capture(&mut first).place_cursors([377_000_000, 377_100_000]);
    write_a_note(&mut first, &ctx);
    let theirs = format!("{head}\n[[annotation]]\nid = \"theirs\"\nstart = 100\n");
    std::fs::write(&beside, &theirs).unwrap();
    for _ in 0..5 {
        quiet(&mut first, &ctx);
    }
    assert_eq!(written(&mut first, &ctx).as_deref(), Some("Mine"));
    press(&mut first, &ctx, "Add the note");
    until(&mut first, &ctx, "the note added", |app| {
        let on = app.tab.capture.as_ref().unwrap();
        on.editing_changed() && !on.editing()
    });
    press(&mut first, &ctx, "Save");
    until(&mut first, &ctx, "what Save says", |app| {
        app.tab
            .capture
            .as_ref()
            .unwrap()
            .document()
            .unwrap()
            .problem()
            .is_some()
    });
    assert_eq!(std::fs::read_to_string(&beside).unwrap(), theirs);
    let document = capture(&mut first).document().unwrap();
    assert!(document.changed() && document.text().contains("id = \"mine\""));
}
