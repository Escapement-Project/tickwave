//! Notes and decoders on a shaped capture: the editor holds them for the recording Save writes,
//! Save puts them in it, and Shape again asks before it drops notes made on it since.

use std::path::Path;

use escapement_tickwave_format::edit::{Fields, Op};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::times::Time;

use super::converting::{data, settled};
use super::shaping::nodes;
use super::*;
use crate::annotation_edit::HELD;

/// `capture` dropped on the window and converted, Save writing to `to`.
pub(super) fn shaped(capture: &Path, to: &Path) -> (Context, App) {
    let ctx = desktop_context();
    let mut app = app(None);
    crate::testing::set_save_to(&ctx, to.to_owned());
    dropping(&mut app, &ctx, &[capture.to_owned()]);
    settled(&mut app, &ctx, "the conversion");
    (ctx, app)
}

pub(super) fn capture(app: &mut App) -> &mut Capture {
    app.capture.as_mut().unwrap()
}

/// `op` applied to the shown capture's annotation document, read first where it isn't, and
/// landed.
pub(super) fn edit(app: &mut App, ctx: &Context, op: Op) {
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
pub(super) fn saved(app: &mut App, ctx: &Context) {
    run_until(app, ctx, SIZE, "the save", |app| {
        let capture = app.capture.as_ref().unwrap();
        capture.stage.saved().is_some()
            || capture.stage.shaping().is_some_and(|s| s.problem.is_some())
    });
    let problem = (app.capture.as_ref().unwrap().stage.shaping()).and_then(|s| s.problem.clone());
    assert_eq!(problem, None);
    settled(app, ctx, "the saved recording");
}

pub(super) fn says(app: &mut App, ctx: &Context, said: &str) -> bool {
    quiet(app, ctx).iter().any(|(l, _)| l == said)
}

/// The files of the sidecar in the recording shown, by name.
pub(super) fn bundled(app: &mut App) -> std::collections::BTreeMap<String, String> {
    (capture(app).viewer())
        .recording(|r| r.bundled_sidecar(1 << 20).unwrap().map(|b| b.files))
        .expect("a sidecar in the recording")
}

/// The editor on a shaped capture holds its notes for the recording Save writes: it says so in
/// place of the sidecar's path, and has no save, copy or discard of its own. A note on the capture
/// is a change to lose.
#[test]
fn the_editor_on_a_shaped_capture_holds_its_notes() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = shaped(
        &data().join("saleae/swd50-cut"),
        &dir.path().join("held.tickwave"),
    );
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
}

/// A new annotation covers the span between the cursors, whichever is first, and says it in times
/// that read back as the cursors' ticks.
#[test]
fn a_new_annotation_covers_the_span_between_the_cursors() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("span.tickwave");
    let (ctx, mut app) = shaped(&data().join("saleae/swd50-cut"), &to);
    press(&mut app, &ctx, "Edit");
    run_until(&mut app, &ctx, SIZE, "the document", |app| {
        app.capture.as_ref().unwrap().document().is_some()
    });
    let plot = (quiet(&mut app, &ctx).into_iter())
        .find(|(l, _)| l.starts_with("Plot."))
        .unwrap()
        .1;
    for (i, x) in [0.75, 0.5].into_iter().enumerate() {
        let at = egui::pos2(plot.left() + x * plot.width(), plot.center().y);
        click(&mut app, &ctx, at);
        run_until(&mut app, &ctx, SIZE, "the cursor", |app| {
            app.capture.as_ref().unwrap().placed()[i].is_some()
        });
    }
    let [Some(a), Some(b)] = capture(&mut app).placed() else {
        unreachable!()
    };
    assert!(b < a, "B is the first: {b} {a}");
    press(&mut app, &ctx, "New annotation");
    let tb = capture(&mut app).viewer().recording(|r| r.timebase());
    let mut fields = nodes(&mut app, &ctx);
    fields.retain(|n| n.role == egui::accesskit::Role::TextInput);
    fields.sort_by(|m, n| m.rect.top().total_cmp(&n.rect.top()));
    let shown: Vec<String> = fields.into_iter().map(|n| n.value).collect();
    let ticks = |t: &String| {
        crate::capture_words::ticks_of(t, tb)
            .ok()
            .flatten()
            .filter(|_| t.contains('s'))
    };
    let times: Vec<i64> = shown.iter().filter_map(ticks).collect();
    assert_eq!(times, [b, a], "{shown:?}");
}

/// Save puts the capture's notes and decoders in the recording it writes: a note on one moved
/// channel lies over the same data it lay over in the capture, one on every channel keeps its time,
/// one on a channel left out goes, and a decoder reads its channel's new name. The bar says what
/// was carried. After another note on the saved recording Shape again asks first; Keep editing
/// stays, and Shape again without saving goes back to the capture with its notes.
#[test]
fn save_carries_the_notes_into_the_recording() {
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

    let said = "The recording holds 2 notes and 1 decoder from the capture, 1 outside what was \
                kept. Left out: 1 note on channels not kept.";
    assert!(says(&mut app, &ctx, said), "{:?}", quiet(&mut app, &ctx));
    let shown = capture(&mut app);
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
    let text = &bundled(&mut app)["carried.annotations.toml"];
    assert!(text.contains("clock = \"CLK\""), "{text}");

    edit(&mut app, &ctx, note(0, "since", (5000, 6000), &[]));
    assert!(capture(&mut app).unsaved());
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

/// What the view in `app` shows: its channels, top to bottom, and its window.
pub(super) fn view(app: &mut App) -> (Vec<String>, Option<std::ops::Range<i64>>) {
    let capture = capture(app);
    let names: Vec<String> =
        (capture.viewer()).recording(|r| r.channels().iter().map(|c| c.name.clone()).collect());
    let shown = capture.rows().into_iter().map(|c| names[c].clone());
    (shown.collect(), capture.window())
}

/// Save keeps how the capture's view stands: its recording opens on the window it was on, though it
/// starts later than the capture did, with the channels hidden there hidden, and says so. With no
/// notes on it, its sidecar holds that alone. Shape again, the whole capture shown and every
/// channel: the next Save stores nothing.
#[test]
fn a_saved_capture_opens_as_the_view_stood() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("opens.tickwave");
    let (ctx, mut app) = shaped(&data().join("saleae/swd50-cut"), &to);
    let list = capture(&mut app).stage.shaping_mut().unwrap();
    let names = [
        ("analog_0", "VTREF"),
        ("analog_1", "I"),
        ("digital_4_0", "CLK"),
    ];
    list.take_as(&names.map(|(c, n)| (c.to_owned(), n.to_owned())));
    let (clk, clk_span) = list.channel_named("CLK").unwrap();
    // The recording Save writes starts where the first of its channels does.
    for c in ["VTREF", "I"] {
        let (c, span) = list.channel_named(c).unwrap();
        list.shape.set_keep(c, Some(20_000..span.end));
    }
    list.shape
        .set_keep(clk, Some(clk_span.start.max(10_000)..clk_span.end));
    quiet(&mut app, &ctx);
    super::shaping::tick(&mut app, &ctx, &["VTREF"]);
    let window = 30_000..42_000;
    capture(&mut app).set_window(window.clone());
    press(&mut app, &ctx, "Save swd50-cut.tickwave");
    saved(&mut app, &ctx);
    let said = "It opens on the window shown, with 1 channel hidden.";
    assert!(says(&mut app, &ctx, said), "{:?}", quiet(&mut app, &ctx));
    let (shown, on) = view(&mut app);
    assert_eq!(shown, ["I", "CLK"]);
    let start = (capture(&mut app).viewer())
        .recording(|r| r.known(r.channel("CLK").unwrap()).unwrap().start());
    let moved = start - clk_span.start.max(10_000);
    assert_ne!(moved, 0, "the recording starts later");
    assert_eq!(on, Some(window.start + moved..window.end + moved));
    let files = bundled(&mut app);
    let text = &files["opens.annotations.toml"];
    assert!(
        text.contains("[view]\nchannels = [\"I\", \"CLK\"]\n"),
        "{text}"
    );
    assert!(!text.contains("[["), "{text}");

    press(&mut app, &ctx, "Shape again");
    super::shaping::tick(&mut app, &ctx, &["VTREF"]);
    // Zoomed out past both ends.
    capture(&mut app).set_window(-1_000..1 << 40);
    press(&mut app, &ctx, "Save swd50-cut.tickwave");
    saved(&mut app, &ctx);
    let none =
        (capture(&mut app).viewer()).recording(|r| r.bundled_sidecar(1 << 20).unwrap().is_none());
    assert!(none, "nothing to store");
    assert_eq!(view(&mut app).0, ["VTREF", "I", "CLK"]);
}

/// A window over all of the capture is no window, though a channel moved later ends past it: the
/// recording opens on all of it, with nothing stored.
#[test]
fn a_channel_moved_past_the_end_makes_no_window() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("moved.tickwave");
    let (ctx, mut app) = shaped(&data().join("saleae/swd50-cut"), &to);
    let length = capture(&mut app).viewer().recording(|r| r.length());
    let list = capture(&mut app).stage.shaping_mut().unwrap();
    let (last, _) = (["analog_0", "analog_1", "digital_4_0"].iter())
        .map(|c| list.channel_named(c).unwrap())
        .max_by_key(|(_, span)| span.end)
        .unwrap();
    list.shape.set_offset(last, 500);
    capture(&mut app).set_window(0..length);
    press(&mut app, &ctx, "Save swd50-cut.tickwave");
    saved(&mut app, &ctx);
    let (longer, none) = (capture(&mut app).viewer())
        .recording(|r| (r.length(), r.bundled_sidecar(1 << 20).unwrap().is_none()));
    assert!(longer > length, "{longer} over {length}");
    assert!(none, "nothing to store");
}

/// A channel the list leaves out, ticked in the Channels menu, has no part in how the recording
/// opens, though one Save writes has its name.
#[test]
fn a_channel_left_out_is_none_of_those_a_recording_opens_with() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = shaped(
        &data().join("saleae/swd50-cut"),
        &dir.path().join("out.tickwave"),
    );
    let list = capture(&mut app).stage.shaping_mut().unwrap();
    let names = [("analog_1", "I"), ("digital_4_0", "analog_0")];
    list.take_as(&names.map(|(c, n)| (c.to_owned(), n.to_owned())));
    super::shaping::tick(&mut app, &ctx, &["I"]);
    assert_eq!(view(&mut app).0, ["analog_0", "digital_4_0"]);
    assert!(
        says(&mut app, &ctx, "1 channel hidden"),
        "of those Save writes"
    );
    press(&mut app, &ctx, "Save swd50-cut.tickwave");
    saved(&mut app, &ctx);
    assert_eq!(view(&mut app).0, ["analog_0"]);
    let said = "It opens with 1 channel hidden.";
    assert!(says(&mut app, &ctx, said), "{:?}", quiet(&mut app, &ctx));
}

/// Save over a file through a link, once as the conversion wrote the recording and once with a note
/// in it: the file the link leads to is replaced and keeps its permissions, the link stays, and a
/// file named as the destination with `.partial` after it is left alone.
#[cfg(unix)]
#[test]
fn a_save_over_a_file_keeps_its_link_and_its_permissions() {
    use std::os::unix::fs::PermissionsExt;

    use super::saving::{names, saved};
    for noted in [false, true] {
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
        if noted {
            edit(&mut app, &ctx, note(0, "every", (5000, 6000), &[]));
        }
        press(&mut app, &ctx, "Save swd50-cut.tickwave");
        saved(&mut app, &ctx);
        assert_eq!(names(dir.path()), ["folder", "link.tickwave"], "{noted}");
        assert!(to.is_symlink(), "{noted}");
        assert_eq!(
            names(&folder),
            ["real.tickwave", "real.tickwave.partial"],
            "{noted}"
        );
        assert_ne!(std::fs::read(&real).unwrap(), b"old", "{noted}");
        assert_eq!(file_mode(&real), 0o640, "{noted}");
        let other = std::fs::read(folder.join("real.tickwave.partial")).unwrap();
        assert_eq!(other, b"other", "{noted}");
    }
}

/// Save writes one file, the notes in it under a sidecar's own name, with a new file's mode. It
/// opens with nothing left to save, so the bar says what it holds, the toolbar says nothing, and
/// Shape again asks nothing.
#[test]
fn save_writes_one_file_with_the_notes_in_it() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("bundled.tickwave");
    let (ctx, mut app) = shaped(&data().join("saleae/swd50-cut"), &to);
    edit(&mut app, &ctx, note(0, "every", (5000, 6000), &[]));
    press(&mut app, &ctx, "Save swd50-cut.tickwave");
    run_until(&mut app, &ctx, SIZE, "the save", |app| {
        app.capture.as_ref().unwrap().stage.saved().is_some()
    });
    assert!(
        !capture(&mut app).unsaved(),
        "nothing to save, from the first frame"
    );
    saved(&mut app, &ctx);
    let files = bundled(&mut app);
    let names: Vec<&str> = files.keys().map(String::as_str).collect();
    assert_eq!(names, ["bundled.annotations.toml"]);
    assert!(files["bundled.annotations.toml"].contains("id = \"every\""));
    assert!(!capture(&mut app).unsaved());
    assert_eq!(super::saving::names(dir.path()), ["bundled.tickwave"]);
    let said = "The recording holds 1 note from the capture.";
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

/// A sidecar saved beside the recording Save wrote has notes the capture hasn't: Shape again asks
/// before it leaves them. Saved again, the recording is another one than the sidecar's, which stays
/// as it was, and the box over the plot says that the recording's own annotations show.
#[test]
fn a_sidecar_saved_since_is_asked_about_and_leaves_the_recordings_own_notes() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("x.tickwave");
    let (ctx, mut app) = shaped(&data().join("saleae/swd50-cut"), &to);
    edit(&mut app, &ctx, note(0, "first", (100, 200), &[]));
    press(&mut app, &ctx, "Save swd50-cut.tickwave");
    saved(&mut app, &ctx);
    edit(&mut app, &ctx, note(1, "second", (5000, 6000), &[]));
    press(&mut app, &ctx, "Edit");
    press(&mut app, &ctx, "Save sidecar");
    until_drawn(&mut app, &ctx, "Saved x.annotations.toml");
    assert!(!capture(&mut app).unsaved());

    press(&mut app, &ctx, "Shape again");
    assert!(says(&mut app, &ctx, LEAVE_ON_SHAPE_AGAIN));
    assert!(capture(&mut app).stage.shaping().is_none(), "asked first");
    press(&mut app, &ctx, "Shape again without them");
    quiet(&mut app, &ctx);
    let list = capture(&mut app).stage.shaping_mut().expect("the capture");
    let (moved, _) = list.channel_named("analog_0").unwrap();
    list.shape.set_offset(moved, 1000);
    press(&mut app, &ctx, "Save swd50-cut.tickwave");
    saved(&mut app, &ctx);
    drop(app);

    let beside = std::fs::read_to_string(dir.path().join("x.annotations.toml")).unwrap();
    assert!(beside.contains("id = \"second\""), "{beside}");
    let mut app = super::adding::showing(&ctx, &to);
    let said = "The sidecar has problems, so the recording shows the annotations it holds:";
    assert!(says(&mut app, &ctx, said), "{:?}", quiet(&mut app, &ctx));
    press(&mut app, &ctx, "Annotations");
    assert!(says(&mut app, &ctx, "first"), "{:?}", quiet(&mut app, &ctx));
}

/// In a window narrow enough that the toolbar takes two rows, the line it says once a note is made
/// on the recording Save wrote ("Changes not saved") comes on its last row and leaves it as tall as
/// it was: Shape again stands where Save did. The editor is open on the capture, so the toolbar
/// says nothing of it before.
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
    edit(&mut app, &ctx, note(1, "since", (5000, 6000), &[]));
    let said = at(&mut app, "Changes not saved");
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

/// A file where the editor's Save writes the saved recording's sidecar, other than the one it read,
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
    press(&mut app, &ctx, "Save swd50-cut.tickwave");
    saved(&mut app, &ctx);
    edit(&mut app, &ctx, note(0, "every", (5000, 6000), &[]));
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
