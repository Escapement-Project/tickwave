//! Notes and decoders on a shaped capture: the editor holds them for the recording Save writes,
//! Save carries them into that recording's sidecar, not saved yet, or bundles them in it for Save
//! with its sidecar, and Shape again asks before it drops notes the saved recording hasn't saved.

use std::path::Path;

use escapement_tickwave_format::edit::{Fields, Op};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::times::Time;

use super::converting::{data, settled};
use super::*;
use crate::annotation_edit::HELD;

/// `capture` dropped on the window and converted, Save writing to `to`.
fn shaped(capture: &Path, to: &Path) -> (Context, App) {
    let ctx = desktop_context();
    let mut app = app(None);
    crate::testing::set_save_to(&ctx, to.to_owned());
    dropping(&mut app, &ctx, &[capture.to_owned()]);
    settled(&mut app, &ctx, "the conversion");
    (ctx, app)
}

fn capture(app: &mut App) -> &mut Capture {
    app.capture.as_mut().unwrap()
}

/// `op` applied to the shown capture's annotation document, read first where it isn't, and
/// landed.
fn edit(app: &mut App, ctx: &Context, op: Op) {
    let idle = |app: &App| (app.capture.as_ref().unwrap().document()).is_some_and(|d| d.idle());
    if !capture(app).edit(ctx, op.clone()) {
        run_until(app, ctx, SIZE, "the document", idle);
        assert!(capture(app).edit(ctx, op), "applied");
    }
    run_until(app, ctx, SIZE, "the change", idle);
}

/// A note `id` from `start` to `end` ticks, on `channels`, none for every channel.
fn note(at: usize, id: &str, (start, end): (i64, i64), channels: &[&str]) -> Op {
    Op::Insert {
        index: at,
        fields: Fields {
            id: Some(id.into()),
            start: Some(Time::Ticks(start)),
            end: Some(Time::Ticks(end)),
            channels: (!channels.is_empty())
                .then(|| channels.iter().map(|c| c.to_string()).collect()),
            ..Fields::default()
        },
    }
}

/// Frames until the Save under way has landed.
fn saved(app: &mut App, ctx: &Context) {
    run_until(app, ctx, SIZE, "the save", |app| {
        let capture = app.capture.as_ref().unwrap();
        capture.stage.saved().is_some()
            || capture.stage.shaping().is_some_and(|s| s.problem.is_some())
    });
    let problem = (app.capture.as_ref().unwrap().stage.shaping()).and_then(|s| s.problem.clone());
    assert_eq!(problem, None);
    settled(app, ctx, "the saved recording");
}

fn says(app: &mut App, ctx: &Context, said: &str) -> bool {
    quiet(app, ctx).iter().any(|(l, _)| l == said)
}

/// The capture bar's ▾ opened: whether Save with its sidecar in it is on.
fn save_with_its_sidecar(app: &mut App, ctx: &Context) -> Option<bool> {
    let nodes = quiet(app, ctx);
    let more = (nodes.iter())
        .filter(|(l, _)| l == "▾")
        .map(|(_, r)| *r)
        .max_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap();
    crate::testing::click(more.center())
        .into_iter()
        .for_each(|events| frame(app, ctx, events, false, None).drop_without_applying_deltas());
    let out = frame(app, ctx, vec![], false, None);
    let item = (crate::testing::nodes_of(&out).into_iter())
        .find(|n| n.label == "Save with its sidecar")
        .map(|n| !n.off);
    out.drop_without_applying_deltas();
    item
}

/// The editor on a shaped capture holds its notes for the recording Save writes: it says so in
/// place of the sidecar's path, and has no save, copy or discard of its own. A note on the capture
/// is a change to lose, and turns Save with its sidecar on.
#[test]
fn the_editor_on_a_shaped_capture_holds_its_notes() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = shaped(
        &data().join("saleae/swd50-cut"),
        &dir.path().join("held.tickwave"),
    );
    assert_eq!(
        save_with_its_sidecar(&mut app, &ctx),
        Some(false),
        "nothing to carry"
    );
    frame(
        &mut app,
        &ctx,
        vec![super::shaping::key(egui::Key::Escape)],
        false,
        None,
    )
    .drop_without_applying_deltas();
    press(&mut app, &ctx, "Edit");
    run_until(&mut app, &ctx, SIZE, "the document", |app| {
        app.capture.as_ref().unwrap().document().is_some()
    });
    let nodes = quiet(&mut app, &ctx);
    assert!(nodes.iter().any(|(l, _)| l == HELD), "{nodes:?}");
    for gone in ["Save sidecar", "Save a copy", "Discard changes…"] {
        assert!(!nodes.iter().any(|(l, _)| l == gone), "{gone}");
    }
    assert!(!capture(&mut app).unsaved(), "no notes yet");
    edit(
        &mut app,
        &ctx,
        note(0, "a-note", (2000, 3000), &["analog_0"]),
    );
    assert!(capture(&mut app).unsaved(), "a note to lose");
    // The editor's list shows the note where the plot draws it: with analog_0 moved, moved.
    let when = |app: &mut App| capture(app).document().unwrap().rows()[0][1].clone();
    let before = when(&mut app);
    let list = capture(&mut app).stage.shaping_mut().unwrap();
    let (a0, _) = list.channel_named("analog_0").unwrap();
    list.shape.set_offset(a0, 1000);
    quiet(&mut app, &ctx);
    let after = when(&mut app);
    let tb = capture(&mut app).viewer().recording(|r| r.timebase());
    let at = |t| {
        escapement_tickwave_egui::view::readouts::format_interval(t, tb, Ratio::ONE)
            .replace('\u{a0}', " ")
    };
    assert_eq!(
        after,
        format!("{} to {}", at(3000), at(4000)),
        "was {before}"
    );
    let drawn = quiet(&mut app, &ctx);
    let row = (drawn.iter()).find(|(l, _)| l.starts_with("a-note, "));
    let row = row.map(|(l, _)| l.replace('\u{a0}', " "));
    assert_eq!(row, Some(format!("a-note, {after}")), "the list as drawn");
    assert_eq!(
        save_with_its_sidecar(&mut app, &ctx),
        Some(true),
        "a sidecar to carry"
    );
}

/// Save carries the capture's notes and decoders into the saved recording's new sidecar, not
/// saved yet: a note on one moved channel lies over the same data it lay over in the capture, one
/// on every channel keeps its time, one on a channel left out goes, and a decoder reads its
/// channel's new name. The bar says what was carried, and the leave ask asks for the new sidecar.
/// Shape again asks first; Keep editing stays, and Shape again without saving goes back to the
/// capture with its notes.
#[test]
fn save_carries_the_notes_into_the_recordings_sidecar() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("carried.tickwave");
    let (ctx, mut app) = shaped(&data().join("saleae/swd50-cut"), &to);
    let list = capture(&mut app).stage.shaping_mut().unwrap();
    let names = [("analog_0", "VTREF"), ("digital_4_0", "CLK")];
    list.take_as(&names.map(|(c, n)| (c.to_owned(), n.to_owned())));
    let (a0, a0_span) = list.channel_named("VTREF").unwrap();
    let (_, clk_span) = list.channel_named("CLK").unwrap();
    list.shape.set_offset(a0, 1000);
    // VTREF kept from its own tick 10,000: the note on it lies before what is kept.
    list.shape.set_keep(a0, Some(10_000..a0_span.end));
    edit(
        &mut app,
        &ctx,
        note(0, "on-vtref", (2000, 3000), &["analog_0"]),
    );
    edit(&mut app, &ctx, note(1, "every", (5000, 6000), &[]));
    edit(&mut app, &ctx, note(2, "on-i", (2000, 3000), &["analog_1"]));
    let clock = "[[decode]]\nid = \"ticks\"\ndecoder = \"clock\"\nversion = 1\n\
                 inputs = { clock = \"digital_4_0\" }\n";
    let op = Op::Decode {
        recipe: Some(clock.into()),
        tables: None,
    };
    edit(&mut app, &ctx, op);
    press(&mut app, &ctx, "Save swd50-cut.tickwave");
    saved(&mut app, &ctx);

    let said = "The new sidecar holds 2 notes and 1 decoder from the capture, 1 outside what was \
                kept. Left out: 1 note on channels not kept.";
    assert!(says(&mut app, &ctx, said), "{:?}", quiet(&mut app, &ctx));
    let shown = capture(&mut app);
    assert!(shown.unsaved(), "the new sidecar isn't saved");
    let (marked, vtref, clk) = shown.viewer().recording(|r| {
        let page = r.markers(i64::MIN..i64::MAX, None, 100);
        let marked: Vec<(String, i64, Vec<String>)> = (page.entries.iter())
            .map(|m| {
                (
                    m.annotation.id.clone(),
                    m.annotation.start,
                    m.annotation.channels.clone(),
                )
            })
            .collect();
        let start = |name| r.known(r.channel(name).unwrap()).unwrap().start();
        (marked, start("VTREF"), start("CLK"))
    });
    let at = |id: &str| marked.iter().find(|(m, _, _)| m == id).cloned();
    let (_, on_vtref, channels) = at("on-vtref").expect("carried");
    assert_eq!(channels, ["VTREF"]);
    assert_eq!(
        on_vtref - vtref,
        2000 - 10_000,
        "where it lay by VTREF's data"
    );
    let (_, every, _) = at("every").expect("carried");
    assert_eq!(every - clk, 5000 - clk_span.start, "its time kept");
    assert!(at("on-i").is_none(), "left out");
    let doc = shown.document().expect("read at once");
    assert_eq!(doc.state(), "New sidecar, not saved yet");
    let text = doc.previewed().hand.clone();
    assert!(text.contains("clock = \"CLK\""), "{text}");
    assert!(
        !to.with_file_name("carried.annotations.toml").exists(),
        "nowhere yet"
    );

    press(&mut app, &ctx, "Shape again");
    assert!(says(&mut app, &ctx, LOSE_ON_SHAPE_AGAIN));
    press(&mut app, &ctx, "Keep editing");
    assert!(
        capture(&mut app).stage.saved().is_some(),
        "the saved recording stays"
    );
    press(&mut app, &ctx, "Shape again");
    press(&mut app, &ctx, "Shape again without saving");
    let back = capture(&mut app);
    assert!(back.stage.shaping().is_some(), "the capture");
    assert_eq!(
        back.document().map(|d| d.notes()),
        Some(3),
        "with its notes"
    );
}

/// Writes a Logic MSO export into `dir`: `digital_0`, ten edges 1 us apart from 100 us on, and
/// `analog_0`, which begins 5 us before it.
fn early_analog(dir: &Path) {
    let file = |kind: i32| {
        let mut b = b"<SALEAE>".to_vec();
        b.extend(1i32.to_le_bytes());
        b.extend(kind.to_le_bytes());
        b.extend(1i64.to_le_bytes());
        b
    };
    let mut digital = file(0);
    digital.extend(0u32.to_le_bytes());
    for t in [1e9f64, 0.0, 1e-3] {
        digital.extend(t.to_le_bytes());
    }
    digital.extend(10i64.to_le_bytes());
    for i in 0..10 {
        digital.extend((f64::from(100_000 + 1_000 * i) / 1e9).to_le_bytes());
    }
    let mut analog = file(1);
    for t in [-5e-6f64, 0.0, 1e6] {
        analog.extend(t.to_le_bytes());
    }
    analog.extend(1u64.to_le_bytes());
    analog.extend(1_000u64.to_le_bytes());
    for i in 0..1_000u16 {
        analog.extend((f32::from(i % 7) * 0.25).to_le_bytes());
    }
    std::fs::create_dir(dir).unwrap();
    std::fs::write(dir.join("digital_0.bin"), digital).unwrap();
    std::fs::write(dir.join("analog_0.bin"), analog).unwrap();
}

/// Save without the channel that began first: its recording starts later than the view did, and
/// the trim still keeps the edges it held there, with the notes over them.
#[test]
fn save_without_the_channel_that_began_first_cuts_where_the_view_shows() {
    let dir = tempfile::tempdir().unwrap();
    let (export, to) = (dir.path().join("mso"), dir.path().join("saved.tickwave"));
    early_analog(&export);
    let (ctx, mut app) = shaped(&export, &to);
    let list = capture(&mut app).stage.shaping_mut().unwrap();
    list.take_as(&[("digital_0".to_owned(), "D".to_owned())]);
    let (d, _) = list.channel_named("D").unwrap();
    // The ten edges lie from 105,000 on the view's axis.
    list.shape.set_keep(d, Some(105_000..115_000));
    let burst = (105_000, 114_001);
    edit(&mut app, &ctx, note(0, "on-d", burst, &["digital_0"]));
    edit(&mut app, &ctx, note(1, "every", burst, &[]));
    press(&mut app, &ctx, "Save mso.tickwave");
    saved(&mut app, &ctx);
    let shown = capture(&mut app);
    let header = crate::annotation_bundle::footer(&std::fs::read(&to).unwrap()).unwrap();
    let channel = &header.header.channels[0];
    let kept = channel.shaping.kept.unwrap();
    assert_eq!((kept.from, kept.to), (100_000, 110_000));
    use escapement_tickwave_format::header::ChannelKind;
    assert!(
        matches!(channel.data, ChannelKind::Digital { edges: 10, .. }),
        "{channel:?}"
    );
    let marked: Vec<(String, i64, Option<i64>)> = shown.viewer().recording(|r| {
        let page = r.markers(i64::MIN..i64::MAX, None, 100);
        (page.entries.iter())
            .map(|m| {
                (
                    m.annotation.id.clone(),
                    m.annotation.start,
                    m.annotation.end,
                )
            })
            .collect()
    });
    let at = |id: &str| (id.to_owned(), 0, Some(9_001));
    assert_eq!(marked, [at("on-d"), at("every")]);
}

/// Save over a file through a link, once as the conversion wrote the recording and once with its
/// sidecar bundled: the file the link leads to is replaced and keeps its permissions, the link
/// stays, and a file named as the destination with `.partial` after it is left alone.
#[cfg(unix)]
#[test]
fn a_save_over_a_file_keeps_its_link_and_its_permissions() {
    use std::os::unix::fs::PermissionsExt;

    use super::saving::{names, saved};
    for (bundle, save) in [
        (false, "Save swd50-cut.tickwave"),
        (true, "Save with its sidecar"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("folder");
        std::fs::create_dir(&folder).unwrap();
        let real = folder.join("real.tickwave");
        std::fs::write(&real, "old").unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o640)).unwrap();
        std::fs::write(folder.join("real.tickwave.partial"), "other").unwrap();
        let to = dir.path().join("link.tickwave");
        std::os::unix::fs::symlink("folder/real.tickwave", &to).unwrap();
        let (ctx, mut app) = shaped(&data().join("saleae/swd50-cut"), &to);
        if bundle {
            edit(&mut app, &ctx, note(0, "every", (5000, 6000), &[]));
            save_with_its_sidecar(&mut app, &ctx);
        }
        press(&mut app, &ctx, save);
        saved(&mut app, &ctx);
        assert_eq!(names(dir.path()), ["folder", "link.tickwave"], "{save}");
        assert!(to.is_symlink(), "{save}");
        assert_eq!(
            names(&folder),
            ["real.tickwave", "real.tickwave.partial"],
            "{save}"
        );
        assert_ne!(std::fs::read(&real).unwrap(), b"old", "{save}");
        assert_eq!(file_mode(&real), 0o640, "{save}");
        let other = std::fs::read(folder.join("real.tickwave.partial")).unwrap();
        assert_eq!(other, b"other", "{save}");
    }
}

/// Save with its sidecar, on once there are notes on the capture, writes the recording with the
/// carried sidecar bundled in it, under the sidecar's own name and with a new file's mode; the
/// recording opens with it as its own, saved, so the bar says so, the toolbar says nothing of a new
/// sidecar, and Shape again asks nothing.
#[test]
fn save_with_its_sidecar_bundles_the_notes() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("bundled.tickwave");
    let (ctx, mut app) = shaped(&data().join("saleae/swd50-cut"), &to);
    edit(&mut app, &ctx, note(0, "every", (5000, 6000), &[]));
    assert_eq!(save_with_its_sidecar(&mut app, &ctx), Some(true));
    press(&mut app, &ctx, "Save with its sidecar");
    run_until(&mut app, &ctx, SIZE, "the save", |app| {
        app.capture.as_ref().unwrap().stage.saved().is_some()
    });
    assert!(
        !capture(&mut app).unsaved(),
        "its own sidecar, from the first frame"
    );
    saved(&mut app, &ctx);
    let shown = capture(&mut app);
    let files = (shown.viewer())
        .recording(|r| r.bundled_sidecar(1 << 20).unwrap().map(|b| b.files))
        .expect("a bundle");
    let names: Vec<&str> = files.keys().map(String::as_str).collect();
    assert_eq!(names, ["bundled.annotations.toml"]);
    assert!(files["bundled.annotations.toml"].contains("id = \"every\""));
    assert!(!shown.unsaved(), "the bundle is its own");
    assert_eq!(super::saving::names(dir.path()), ["bundled.tickwave"]);
    let said = "The sidecar saved in the recording holds 1 note from the capture.";
    assert!(says(&mut app, &ctx, said), "{:?}", quiet(&mut app, &ctx));
    assert_eq!(capture(&mut app).status_line(), None, "nothing new to save");
    #[cfg(unix)]
    assert_eq!(
        file_mode(&to),
        new_file_mode(dir.path()),
        "a new file's mode"
    );
    press(&mut app, &ctx, "Shape again");
    assert!(capture(&mut app).stage.shaping().is_some(), "no ask");
}

/// In a window narrow enough that the toolbar takes two rows, the line it says once Save has
/// written the recording ("New sidecar, not saved yet") comes on its last row and leaves it as
/// tall as it was: Shape again stands where Save did. The editor is open on the capture, so the
/// toolbar says nothing of it before.
#[test]
fn shape_again_stands_where_save_did_in_a_narrow_window() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("narrow.tickwave");
    let (ctx, mut app) = shaped(&data().join("saleae/swd50-cut"), &to);
    edit(&mut app, &ctx, note(0, "every", (5000, 6000), &[]));
    press(&mut app, &ctx, "Edit");
    let narrow = egui::vec2(1280.0, 800.0);
    let at = |app: &mut App, label: &str| {
        let mut nodes = Vec::new();
        for _ in 0..3 {
            nodes = run_until(app, &ctx, narrow, "a narrow frame", |_| true);
        }
        let found = nodes.iter().find(|(l, _)| l == label);
        found.unwrap_or_else(|| panic!("{label} in {nodes:?}")).1
    };
    let save = at(&mut app, "Save swd50-cut.tickwave");
    let face = at(
        &mut app,
        "Day or night: as the desktop is set, or always one of them",
    );
    assert!(face.top() > 40.0, "on the toolbar's second row: {face:?}");
    press(&mut app, &ctx, "Save swd50-cut.tickwave");
    saved(&mut app, &ctx);
    assert!(capture(&mut app).unsaved(), "a line to say");
    let said = at(&mut app, "New sidecar, not saved yet");
    assert!(said.top() > 40.0, "said on the second row: {said:?}");
    assert_eq!(at(&mut app, "Shape again"), save);
}

/// Frames until a node labelled `label` is drawn, for at most 20 s.
fn until_drawn(app: &mut App, ctx: &Context, label: &str) {
    let t = std::time::Instant::now();
    while !quiet(app, ctx).iter().any(|(l, _)| l == label) {
        assert!(t.elapsed() < std::time::Duration::from_secs(20), "{label}");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// A file where the editor's Save writes the carried sidecar, other than the sidecar it read,
/// is replaced only once the reader says to, in the portal's words: Cancel leaves it as it was,
/// and Replace writes the sidecar over it.
#[test]
fn the_editors_save_asks_before_it_replaces_a_file_there() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("stale.tickwave");
    let stale = dir.path().join("stale.annotations.toml");
    let old = "format = \"tickwave-annotations/1\"\n# another recording's\n";
    std::fs::write(&stale, old).unwrap();
    let (ctx, mut app) = shaped(&data().join("saleae/swd50-cut"), &to);
    edit(&mut app, &ctx, note(0, "every", (5000, 6000), &[]));
    press(&mut app, &ctx, "Save swd50-cut.tickwave");
    saved(&mut app, &ctx);
    press(&mut app, &ctx, "Edit");
    let ask = "A file named “stale.annotations.toml” already exists. Do you want to replace it?";
    press(&mut app, &ctx, "Save sidecar");
    until_drawn(&mut app, &ctx, ask);
    assert_eq!(std::fs::read_to_string(&stale).unwrap(), old, "asked first");
    press(&mut app, &ctx, "Cancel");
    assert!(!says(&mut app, &ctx, ask), "the ask goes");
    assert_eq!(
        std::fs::read_to_string(&stale).unwrap(),
        old,
        "left as it was"
    );
    assert!(capture(&mut app).unsaved());
    press(&mut app, &ctx, "Save sidecar");
    until_drawn(&mut app, &ctx, ask);
    press(&mut app, &ctx, "Replace");
    until_drawn(&mut app, &ctx, "Saved stale.annotations.toml");
    let written = std::fs::read_to_string(&stale).unwrap();
    assert!(written.contains("id = \"every\""), "{written}");
    assert!(!capture(&mut app).unsaved(), "saved");
}
