//! Notes and decoders on a shaped capture: the editor holds them for the recording Save writes,
//! Save puts them in it, and Shape again asks before it drops notes made on it since.

use std::ops::Range;
use std::path::Path;

use escapement_tickwave_egui::view::format::annotations::persistence::{
    Anchor, Edge, Persistence, SpanOf,
};
use escapement_tickwave_format::edit::{Fields, Op};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::times::Time;

use super::converting::{data, settled};
use super::shaping::nodes;
use super::*;
use eframe::egui::accesskit::Role;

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
    app.tab.capture.as_mut().unwrap()
}

/// `op` applied to the shown capture's annotation document, read first where it isn't, and
/// landed, in the list too.
pub(super) fn edit(app: &mut App, ctx: &Context, op: Op) {
    let idle = |app: &App| (app.tab.capture.as_ref().unwrap().document()).is_some_and(|d| d.idle());
    if !capture(app).edit(ctx, op.clone()) {
        run_until(app, ctx, SIZE, "the document", idle);
        assert!(capture(app).edit(ctx, op), "applied");
    }
    run_until(app, ctx, SIZE, "the change", |app| {
        let capture = app.tab.capture.as_ref().unwrap();
        idle(app) && !capture.reading_notes()
    });
}

/// A note `id` from `start` to `end` ticks, on `channels`, none for every channel.
pub(super) fn note(at: usize, id: &str, (start, end): (i64, i64), channels: &[&str]) -> Op {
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
        let capture = app.tab.capture.as_ref().unwrap();
        capture.stage.saved().is_some()
            || capture.stage.shaping().is_some_and(|s| s.problem.is_some())
    });
    let problem =
        (app.tab.capture.as_ref().unwrap().stage.shaping()).and_then(|s| s.problem.clone());
    assert_eq!(problem, None);
    settled(app, ctx, "the saved recording");
}

pub(super) fn says(app: &mut App, ctx: &Context, said: &str) -> bool {
    quiet(app, ctx).iter().any(|(l, _)| l.contains(said))
}

/// Holds what is said of the Save that ended to the size of the file at `to`, with what's in it.
pub(super) fn says_its_size(app: &mut App, to: &Path) {
    let size = std::fs::metadata(to).unwrap().len();
    let of = escapement_tickwave_egui::view::readouts::format_bytes(size);
    let took = &capture(app).stage.saved().unwrap().written.took;
    assert!(
        took.starts_with(&format!("{of}, ")),
        "{took} of {size} bytes"
    );
}

/// The files of the sidecar in the recording shown, by name.
pub(super) fn bundled(app: &mut App) -> std::collections::BTreeMap<String, String> {
    (capture(app).viewer())
        .recording(|r| r.bundled_sidecar(1 << 20).unwrap().map(|b| b.files))
        .expect("a sidecar in the recording")
}

/// Frames until the list shows note `id` at tick `at`, and where that row is.
pub(super) fn listed(app: &mut App, ctx: &Context, id: &str, at: i64) -> egui::Pos2 {
    let tb = capture(app).viewer().recording(|r| r.timebase());
    let at = escapement_tickwave_egui::view::readouts::format_interval(at, tb, Ratio::ONE);
    let words = format!("{at}  {id}").replace('\u{a0}', " ");
    let t = std::time::Instant::now();
    loop {
        let nodes = nodes(app, ctx);
        let rows = nodes.iter().filter(|n| n.role == Role::ListBoxOption);
        let rows: Vec<_> = rows
            .map(|n| (n.label.replace('\u{a0}', " "), n.rect))
            .collect();
        if let Some((_, rect)) = rows.iter().find(|(l, _)| l.starts_with(&words)) {
            return rect.center();
        }
        assert!(t.elapsed() < crate::testing::HANGS, "{words} in {rows:?}");
    }
}

/// The notes on a shaped capture are held for the recording Save writes: they have no other ways to be
/// saved, and no discard. A note on the capture is a change to lose, and is changed where the
/// plot draws it.
#[test]
fn a_shaped_capture_holds_its_notes() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = shaped(
        &data().join("saleae/swd50-cut"),
        &dir.path().join("held.tickwave"),
    );
    annotations(&mut app, &ctx);
    let shown = quiet(&mut app, &ctx);
    let has = |label: &str| shown.iter().any(|(l, _)| l == label);
    assert!(has("Save") && !has("More ways to save, and to discard"));
    assert!(!capture(&mut app).unsaved(), "no notes yet");
    edit(
        &mut app,
        &ctx,
        note(0, "a-note", (2000, 3000), &["analog_0"]),
    );
    assert!(capture(&mut app).unsaved(), "a note to lose");
    // The list shows the note where the plot draws it: with analog_0 moved, moved.
    listed(&mut app, &ctx, "a-note", 2000);
    let list = capture(&mut app).stage.shaping_mut().unwrap();
    let (a0, _) = list.channel_named("analog_0").unwrap();
    list.shape.set_offset(a0, 1000);
    let on = listed(&mut app, &ctx, "a-note", 3000);
    click(&mut app, &ctx, on);
    press(&mut app, &ctx, "Change the note");
    until(&mut app, &ctx, "the form", |app| {
        app.tab.capture.as_ref().unwrap().editing()
    });
    assert_eq!(capture(&mut app).placed(), [Some(3000), Some(4000)]);
}

/// A new note covers the span between the cursors, whichever is first, and says so.
#[test]
fn a_new_note_covers_the_span_between_the_cursors() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("span.tickwave");
    let (ctx, mut app) = shaped(&data().join("saleae/swd50-cut"), &to);
    annotations(&mut app, &ctx);
    let plot = (quiet(&mut app, &ctx).into_iter())
        .find(|(l, _)| l.starts_with("Plot."))
        .unwrap()
        .1;
    for (i, x) in [0.75, 0.5].into_iter().enumerate() {
        let at = egui::pos2(plot.left() + x * plot.width(), plot.center().y);
        click(&mut app, &ctx, at);
        run_until(&mut app, &ctx, SIZE, "the cursor", |app| {
            app.tab.capture.as_ref().unwrap().placed()[i].is_some()
        });
    }
    let [Some(a), Some(b)] = capture(&mut app).placed() else {
        unreachable!()
    };
    assert!(b < a, "B is the first: {b} {a}");
    press(&mut app, &ctx, "New…");
    until(&mut app, &ctx, "the form", |app| {
        app.tab.capture.as_ref().unwrap().editing()
    });
    assert_eq!(capture(&mut app).placed(), [Some(b), Some(a)]);
    let tb = capture(&mut app).viewer().recording(|r| r.timebase());
    let time = |t| escapement_tickwave_egui::view::readouts::format_interval(t, tb, Ratio::ONE);
    let over = format!("{} to {}", time(b), time(a));
    assert!(says(&mut app, &ctx, &over), "{over}");
}

/// Save puts the capture's notes and decoders in the recording it writes: a note on one moved
/// channel lies over the same data it lay over in the capture, one on every channel keeps its time as
/// the others stay, one on a channel left out goes, and a decoder reads its channel's new name. The
/// bar says what was carried. After another note on the saved recording Shape again asks first; Keep
/// editing stays, and Shape again without saving goes back to the capture with its notes.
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
    let figures = Fields {
        values: Some([("asked".into(), "50 MHz".into())].into()),
        ..Fields::default()
    };
    let op = Op::Change {
        index: 1,
        fields: figures,
        remove: vec![],
    };
    edit(&mut app, &ctx, op);
    edit(&mut app, &ctx, note(2, "on-i", (2000, 3000), &["analog_1"]));
    let clock = "[[decode]]\nid = \"ticks\"\ndecoder = \"clock\"\nversion = 1\n\
                 inputs = { clock = \"digital_4_0\" }\n";
    let op = Op::Decode {
        recipe: Some(clock.into()),
        tables: None,
    };
    edit(&mut app, &ctx, op);
    press(&mut app, &ctx, "Save");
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
    assert!(text.contains("values = { asked = \"50 MHz\" }"), "{text}");

    edit(&mut app, &ctx, note(0, "since", (5000, 6000), &[]));
    assert!(capture(&mut app).unsaved());
    in_sheet(&mut app, &ctx, "Shape again");
    assert!(says(&mut app, &ctx, LOSE_ON_SHAPE_AGAIN.english()));
    press(&mut app, &ctx, "Keep editing");
    assert!(
        capture(&mut app).stage.saved().is_some(),
        "the saved recording stays"
    );
    in_sheet(&mut app, &ctx, "Shape again");
    press(&mut app, &ctx, "Shape again without saving");
    let back = capture(&mut app);
    assert!(back.stage.shaping().is_some(), "the capture");
    assert_eq!(
        back.document().map(|d| d.notes()),
        Some(3),
        "with its notes"
    );
}

/// A note on two channels stays while one of them alone is moved, and goes with both, in the list, on
/// the plot and in the recording Save writes.
#[test]
fn a_note_on_two_channels_moves_once_both_have() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("both.tickwave");
    let (ctx, mut app) = shaped(&data().join("saleae/swd50-cut"), &to);
    annotations(&mut app, &ctx);
    let on = ["analog_0", "digital_4_0"];
    edit(&mut app, &ctx, note(0, "both", (2000, 3000), &on));
    listed(&mut app, &ctx, "both", 2000);
    let drawn = |app: &App| {
        let of = |r: &escapement_tickwave_egui::view::Recording| {
            let page = r.markers(i64::MIN..i64::MAX, None, 9);
            (page.entries.iter())
                .find_map(|m| (m.annotation.id == "both").then_some(m.annotation.start))
        };
        (app.tab.capture.as_ref().unwrap().viewer()).recording(of)
    };
    let shift = |app: &mut App, channel: &str| {
        let list = capture(app).stage.shaping_mut().unwrap();
        let (c, span) = list.channel_named(channel).unwrap();
        list.shape.set_offset(c, 1000);
        span.start
    };
    shift(&mut app, "analog_0");
    // Another note goes with the channel moved, so the list has taken the move.
    edit(&mut app, &ctx, note(1, "one", (2000, 3000), &on[..1]));
    listed(&mut app, &ctx, "one", 3000);
    listed(&mut app, &ctx, "both", 2000);
    let clk = shift(&mut app, "digital_4_0");
    listed(&mut app, &ctx, "both", 3000);
    run_until(&mut app, &ctx, SIZE, "the marker", |app| {
        drawn(app) == Some(3000)
    });

    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);
    let now = (capture(&mut app).viewer())
        .recording(|r| r.known(r.channel("digital_4_0").unwrap()).unwrap().start());
    assert_eq!(drawn(&app).map(|at| at - now), Some(2000 - clk));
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
    press(&mut app, &ctx, "Save");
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

/// The view of `channel`'s rises, or its falls, with `within` that part of the capture alone, zoomed
/// in on where it's to be `changed`; how many occurrences it has.
pub(super) fn lay(
    (app, ctx): (&mut App, &Context),
    (channel, edge): (&str, Edge),
    within: Option<Range<i64>>,
    changed: bool,
) -> u64 {
    let channel = channel.to_owned();
    (capture(app).lays()).lay(&Anchor::Edge { channel, edge }, within);
    quiet(app, ctx);
    let count = counted(app, ctx);
    if changed {
        capture(app).press = Some(egui::Key::ArrowUp);
        quiet(app, ctx);
        assert_eq!(counted(app, ctx), count, "zoomed");
    }
    count
}

/// How many occurrences the persistence view that shows has, once it has them all.
pub(super) fn counted(app: &mut App, ctx: &Context) -> u64 {
    let folded = |app: &App| app.tab.capture.as_ref().unwrap().folded().cloned();
    let whole = |app: &App| folded(app).is_some_and(|f| f.complete);
    until(app, ctx, "the view", whole);
    folded(app).unwrap().anchors[0].folded
}

/// The persistence views as the recording's sidecar has them, each as "D:rise 0..4000 on D".
pub(super) fn laid(app: &mut App) -> Vec<String> {
    let says = |t: &Persistence| {
        let span = match t.span {
            Some(SpanOf::Ticks { start, end }) => format!(" {start}..{end}"),
            _ => String::new(),
        };
        let on: Vec<&str> = t.traces.iter().map(|t| &*t.channel).collect();
        format!("{}{span} on {}", t.anchor, on.join(" "))
    };
    capture(app).lays().filed().iter().map(says).collect()
}

/// A capture's Save keeps the persistence views the reader changed: under the names it gives their
/// channels, the part each looks at on the recording's own axis, without the rows it leaves out, and
/// says how many go with their channel. The view that shows goes on showing, and one only opened is
/// there still, though in no file.
#[test]
fn a_captures_save_keeps_the_persistence_views() {
    let dir = tempfile::tempdir().unwrap();
    let (export, to) = (dir.path().join("mso"), dir.path().join("saved.tickwave"));
    early_analog(&export);
    std::fs::copy(export.join("digital_0.bin"), export.join("digital_1.bin")).unwrap();
    let (ctx, mut app) = shaped(&export, &to);
    let list = capture(&mut app).stage.shaping_mut().unwrap();
    list.take_as(&[("digital_0".to_owned(), "D".to_owned())]);
    quiet(&mut app, &ctx);
    let on = |app: &mut App, of, within, changed| lay((app, &ctx), of, within, changed);
    on(&mut app, ("digital_1", Edge::Rise), None, true);
    on(&mut app, ("digital_0", Edge::Fall), None, false);
    // The ten edges lie from 105,000 on the view's axis, and from 100,000 on the recording's.
    let part = Some(105_000..109_000);
    let rises = on(&mut app, ("digital_0", Edge::Rise), part, true);
    assert!(rises > 0);
    let around = capture(&mut app).lays().written()[1].around;
    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);
    let said = "It keeps your persistence views. Left out: 1 persistence view of what isn't kept.";
    assert!(says(&mut app, &ctx, said), "{:?}", quiet(&mut app, &ctx));
    assert_eq!(laid(&mut app), ["D:rise 100000..104000 on D"]);
    let lays = capture(&mut app).lays();
    assert_eq!(lays.written()[0].around, around, "as zoomed");
    assert!(!lays.unsaved());
    assert_eq!(lays.shown(), Some("digital_0-rises"));
    let opened = lays.opened();
    let ids: Vec<&str> = opened.iter().map(|t| &*t.id).collect();
    assert_eq!(ids, ["digital_0-falls"]);
    assert_eq!(counted(&mut app, &ctx), rises);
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
    press(&mut app, &ctx, "Save");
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

    in_sheet(&mut app, &ctx, "Shape again");
    super::shaping::tick(&mut app, &ctx, &["VTREF"]);
    // Zoomed out past both ends.
    capture(&mut app).set_window(-1_000..1 << 40);
    press(&mut app, &ctx, "Save");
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
    press(&mut app, &ctx, "Save");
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
    press(&mut app, &ctx, "Save");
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
        press(&mut app, &ctx, "Save");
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
/// opens with nothing left to save, so what it holds is said, and Shape again asks nothing.
#[test]
fn save_writes_one_file_with_the_notes_in_it() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("bundled.tickwave");
    let (ctx, mut app) = shaped(&data().join("saleae/swd50-cut"), &to);
    edit(&mut app, &ctx, note(0, "every", (5000, 6000), &[]));
    press(&mut app, &ctx, "Save");
    run_until(&mut app, &ctx, SIZE, "the save", |app| {
        app.tab.capture.as_ref().unwrap().stage.saved().is_some()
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
    #[cfg(unix)]
    assert_eq!(
        file_mode(&to),
        new_file_mode(dir.path()),
        "a new file's mode"
    );
    in_sheet(&mut app, &ctx, "Shape again");
    assert!(capture(&mut app).stage.shaping().is_some(), "no ask");
}

/// Save says how large the file is that it wrote, with the note in it: where it copies the first
/// conversion's recording, and where it converts the capture again.
#[test]
fn a_save_says_the_size_of_the_file_it_wrote() {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("export");
    early_analog(&from);
    let mut sizes = Vec::new();
    for (noted, named) in [(false, false), (true, false), (true, true)] {
        let to = dir.path().join(format!("{noted}-{named}.tickwave"));
        let (ctx, mut app) = shaped(&from, &to);
        if noted {
            edit(&mut app, &ctx, note(0, "every", (5000, 6000), &[]));
        }
        if named {
            let list = capture(&mut app).stage.shaping_mut().unwrap();
            list.take_as(&[("digital_0".to_owned(), "CLK".to_owned())]);
        }
        press(&mut app, &ctx, "Save");
        saved(&mut app, &ctx);
        says_its_size(&mut app, &to);
        let took = &capture(&mut app).stage.saved().unwrap().written.took;
        sizes.push(took.split(',').next().unwrap().to_owned());
    }
    assert!(sizes[0] != sizes[1], "the note shows in it: {sizes:?}");
}

/// Notes saved in the recording Save wrote are notes the capture hasn't: Shape again asks before it
/// leaves them. Saved again, the recording has the capture's own.
#[test]
fn notes_saved_since_are_asked_about_as_the_capture_is_shaped_again() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("x.tickwave");
    let (ctx, mut app) = shaped(&data().join("saleae/swd50-cut"), &to);
    edit(&mut app, &ctx, note(0, "first", (100, 200), &[]));
    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);
    edit(&mut app, &ctx, note(1, "second", (5000, 6000), &[]));
    annotations(&mut app, &ctx);
    press(&mut app, &ctx, "Save");
    until(&mut app, &ctx, "the save", |app| {
        !app.tab.capture.as_ref().unwrap().unsaved()
    });
    let held = |app: &mut App| {
        annotations(app, &ctx);
        ["first", "second"].map(|note| says(app, &ctx, note))
    };
    let mut other = super::adding::showing(&ctx, &to);
    assert_eq!(held(&mut other), [true, true]);

    in_sheet(&mut app, &ctx, "Shape again");
    assert!(says(&mut app, &ctx, LEAVE_ON_SHAPE_AGAIN.english()));
    assert!(capture(&mut app).stage.shaping().is_none(), "asked first");
    press(&mut app, &ctx, "Shape again without them");
    quiet(&mut app, &ctx);
    let list = capture(&mut app).stage.shaping_mut().expect("the capture");
    let (moved, _) = list.channel_named("analog_0").unwrap();
    list.shape.set_offset(moved, 1000);
    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);
    drop(app);
    let mut other = super::adding::showing(&ctx, &to);
    assert_eq!(held(&mut other), [true, false]);
}
