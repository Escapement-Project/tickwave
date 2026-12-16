//! A converted capture shaped from its list and from its view, which edit one shape: a channel's
//! Time fields take its move and trim and show those the view's grips and bars make, a row moved
//! in the view moves in the list, Take shows and hides a channel, a name typed shows in the view,
//! and Trim to the selection trims every channel.
//!
//! swd50-cut ticks a nanosecond. Its analog channels hold 50,000 samples from tick 0, and
//! digital_4_0 is known to 11,031,886 (`tickwave info`). The list's first rows and their Time
//! fields show in the test's window; a field the list scrolls past takes no click.

use egui::accesskit;

use super::converting::{data, settled};
use super::*;
use crate::capture_words::ticks_of;

/// swd50-cut dropped on the window and converted.
fn shaped() -> (Context, App) {
    let ctx = desktop_context();
    let mut app = app(None);
    dropping(&mut app, &ctx, &[data().join("saleae/swd50-cut")]);
    settled(&mut app, &ctx, "swd50-cut");
    assert!(app.capture.as_ref().is_some_and(|c| c.shaping.is_some()));
    (ctx, app)
}

fn shape(app: &App) -> &escapement_tickwave_egui::ShapeState {
    &app.capture
        .as_ref()
        .unwrap()
        .shaping
        .as_ref()
        .unwrap()
        .shape
}

/// The recording's channel named `name`.
fn channel(app: &App, name: &str) -> usize {
    let capture = app.capture.as_ref().unwrap();
    (capture.viewer())
        .recording(|r| r.channels().iter().position(|c| c.name == name))
        .unwrap()
}

/// The frame's nodes, each with its role, words and place.
pub(super) fn nodes(app: &mut App, ctx: &Context) -> Vec<crate::testing::Node> {
    let out = frame(app, ctx, vec![], false, None);
    let nodes = crate::testing::nodes_of(&out);
    out.drop_without_applying_deltas();
    nodes
}

/// The node labelled `label`.
pub(super) fn node<'a>(nodes: &'a [crate::testing::Node], label: &str) -> &'a crate::testing::Node {
    (nodes.iter())
        .find(|n| n.label == label)
        .unwrap_or_else(|| panic!("{label}"))
}

/// The top of the node whose label starts `start`, where one shows.
fn top(nodes: &[(String, egui::Rect)], start: &str) -> Option<f32> {
    nodes
        .iter()
        .find(|(l, _)| l.starts_with(start))
        .map(|(_, r)| r.top())
}

pub(super) fn key(key: egui::Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}

/// `text` typed into the field labelled `label` in place of what it held, then Enter.
pub(super) fn type_into(app: &mut App, ctx: &Context, label: &str, text: &str) {
    typing(app, ctx, label, text);
    frame(app, ctx, vec![key(egui::Key::Enter)], false, None).drop_without_applying_deltas();
    quiet(app, ctx);
}

/// `text` typed into the field labelled `label` in place of what it held, the field still focused.
fn typing(app: &mut App, ctx: &Context, label: &str, text: &str) {
    press(app, ctx, label);
    let all = egui::Event::Key {
        key: egui::Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    };
    let typed = match text {
        "" => key(egui::Key::Backspace),
        text => egui::Event::Text(text.into()),
    };
    for events in [vec![all], vec![typed]] {
        frame(app, ctx, events, false, None).drop_without_applying_deltas();
    }
}

/// Tab until the focus is on the node whose label starts `start`.
pub(super) fn focus(app: &mut App, ctx: &Context, start: &str) {
    for _ in 0..80 {
        let out = frame(app, ctx, vec![key(egui::Key::Tab)], false, None);
        let update = out.platform_output.accesskit_update.as_ref().unwrap();
        let focused = (update.nodes.iter())
            .find(|(id, _)| *id == update.focus)
            .and_then(|(_, n)| n.label().map(str::to_owned));
        out.drop_without_applying_deltas();
        if focused.is_some_and(|l| l.starts_with(start)) {
            return;
        }
    }
    panic!("{start} never focused");
}

/// The toolbar's line says `said`, as a problem is said.
fn says(app: &mut App, ctx: &Context, said: &str) -> bool {
    quiet(app, ctx).iter().any(|(l, _)| l == said)
}

/// Time opens a channel's move and trim under its row and closes them again, in its place, and
/// the columns keep their widths. A move and a trim typed there go into the view's shape, the
/// trim held inside the channel's data, and the fields show them as the shape has them. A time
/// that reads as no time leaves the shape as it was, marks its field and says why on the toolbar's
/// line; one that reads clears that.
#[test]
fn a_channels_time_fields_take_its_move_and_trim() {
    let (ctx, mut app) = shaped();
    let analog = channel(&app, "analog_0");
    let before = nodes(&mut app, &ctx);
    press(&mut app, &ctx, "Time of analog_0");
    let after = nodes(&mut app, &ctx);
    let time = node(&after, "Time of analog_0");
    assert_eq!(
        time.rect,
        node(&before, "Time of analog_0").rect,
        "Time stays"
    );
    // The rows under it move down a line; the columns keep their widths.
    for column in [
        "Name for analog_1",
        "Unit for analog_1",
        "Time of digital_4_0",
    ] {
        assert_eq!(
            node(&after, column).rect.x_range(),
            node(&before, column).rect.x_range(),
            "{column}"
        );
    }
    for field in ["Move analog_0 by", "Keep analog_0 from", "Keep analog_0 to"] {
        assert_eq!(
            node(&after, field).value,
            "",
            "{field}: a move of none, all of it kept"
        );
    }
    let expanded = |app: &mut App| {
        let out = frame(app, &ctx, vec![], false, None);
        let update = out.platform_output.accesskit_update.as_ref().unwrap();
        let open = (update.nodes.iter())
            .find(|(_, n)| n.label() == Some("Time of analog_0"))
            .and_then(|(_, n)| n.is_expanded());
        out.drop_without_applying_deltas();
        open
    };
    assert_eq!(expanded(&mut app), Some(true));

    // As typed, a field changes nothing; Enter, or leaving it, does.
    typing(&mut app, &ctx, "Move analog_0 by", "12 parsecs");
    assert_eq!(shape(&app).offset(analog), 0);
    let said = "analog_0: a time is ticks, or a decimal with a unit, such as -40 ns or 1.2 ms.";
    assert!(!says(&mut app, &ctx, said));

    type_into(&mut app, &ctx, "Move analog_0 by", "-40 ns");
    assert_eq!(shape(&app).offset(analog), -40);
    let value = |app: &mut App, label: &str| node(&nodes(app, &ctx), label).value.clone();
    assert_eq!(value(&mut app, "Move analog_0 by"), "-40 ns");

    type_into(&mut app, &ctx, "Keep analog_0 from", "10 µs");
    assert_eq!(shape(&app).keep(analog), Some(10_000..50_000));
    assert_eq!(value(&mut app, "Keep analog_0 from"), "10.000 µs");
    assert_eq!(value(&mut app, "Keep analog_0 to"), "50.000 µs");
    assert_eq!(shape(&app).offset(analog), -40, "the move stays");

    type_into(&mut app, &ctx, "Keep analog_0 to", "12 parsecs");
    assert_eq!(shape(&app).keep(analog), Some(10_000..50_000));
    assert!(says(&mut app, &ctx, said));
    let invalid = |app: &mut App, label: &str| {
        let out = frame(app, &ctx, vec![], false, None);
        let update = out.platform_output.accesskit_update.as_ref().unwrap();
        let bad = (update.nodes.iter())
            .find(|(_, n)| n.label() == Some(label))
            .is_some_and(|(_, n)| n.invalid() == Some(accesskit::Invalid::True));
        out.drop_without_applying_deltas();
        bad
    };
    assert!(invalid(&mut app, "Keep analog_0 to"));
    assert!(!invalid(&mut app, "Keep analog_0 from"));

    // Before the data's start and past its end: all of it, so no trim.
    type_into(&mut app, &ctx, "Keep analog_0 to", "20 ms");
    type_into(&mut app, &ctx, "Keep analog_0 from", "-5");
    assert_eq!(shape(&app).keep(analog), None);
    assert!(!says(&mut app, &ctx, said));
    assert!(!invalid(&mut app, "Keep analog_0 to"));
    assert_eq!(value(&mut app, "Keep analog_0 from"), "");
    type_into(&mut app, &ctx, "Move analog_0 by", "0");
    assert_eq!(shape(&app).offset(analog), 0);
    assert_eq!(value(&mut app, "Move analog_0 by"), "", "a move of none");

    press(&mut app, &ctx, "Time of analog_0");
    assert_eq!(expanded(&mut app), Some(false));
    let shut = nodes(&mut app, &ctx);
    assert!(!shut.iter().any(|n| n.label == "Move analog_0 by"));
    assert_eq!(node(&shut, "Time of analog_0").rect, time.rect);
}

/// The list follows the view: a channel moved by its grip's keys shows its move in its Time
/// field, and a row moved up in the view moves up in the list.
#[test]
fn the_list_follows_the_view() {
    let (ctx, mut app) = shaped();
    let digital = channel(&app, "digital_4_0");
    press(&mut app, &ctx, "Time of digital_4_0");
    focus(&mut app, &ctx, "Move digital_4_0,");
    for events in [vec![key(egui::Key::ArrowRight)], vec![]] {
        frame(&mut app, &ctx, events, false, None).drop_without_applying_deltas();
    }
    let moved = shape(&app).offset(digital);
    assert!(moved > 0, "{moved}");
    let shown = node(&nodes(&mut app, &ctx), "Move digital_4_0 by")
        .value
        .clone();
    let tb = (app.capture.as_ref().unwrap().viewer()).recording(|r| r.timebase());
    assert_eq!(ticks_of(&shown, tb), Ok(Some(moved)), "{shown}");

    let order = |app: &mut App| {
        let seen = quiet(app, &ctx);
        let list = [top(&seen, "Take analog_1"), top(&seen, "Take digital_4_0")];
        let view = [
            top(&seen, "Move analog_1,"),
            top(&seen, "Move digital_4_0,"),
        ];
        (list.map(Option::unwrap), view.map(Option::unwrap))
    };
    let (list, view) = order(&mut app);
    assert!(list[0] < list[1] && view[0] < view[1]);
    for events in [vec![key(egui::Key::ArrowUp)], vec![], vec![]] {
        frame(&mut app, &ctx, events, false, None).drop_without_applying_deltas();
    }
    let (list, view) = order(&mut app);
    assert!(list[1] < list[0], "the list: {list:?}");
    assert!(view[1] < view[0], "the view: {view:?}");
}

/// Take shows a channel in the view and takes it away again, its row back in its place, and the
/// first trace shown again first among the traces, which supplies the overview; with none taken,
/// the view says to choose one.
#[test]
fn take_shows_and_hides_a_channel() {
    let (ctx, mut app) = shaped();
    let [a0, a1] = ["analog_0", "analog_1"].map(|c| channel(&app, c));
    press(&mut app, &ctx, "Take analog_0");
    press(&mut app, &ctx, "Take analog_0");
    assert_eq!(app.capture.as_ref().unwrap().trace_order(), [a0, a1]);
    press(&mut app, &ctx, "Take analog_1");
    let seen = quiet(&mut app, &ctx);
    assert_eq!(top(&seen, "Move analog_1"), None);
    assert!(top(&seen, "Move analog_0").is_some() && top(&seen, "Move digital_4_0").is_some());
    press(&mut app, &ctx, "Take all");
    let seen = quiet(&mut app, &ctx);
    let tops = ["Move analog_0", "Move analog_1", "Move digital_4_0"].map(|g| top(&seen, g));
    let [Some(a), Some(b), Some(c)] = tops else {
        panic!("{tops:?}")
    };
    assert!(a < b && b < c, "in its place: {tops:?}");
    press(&mut app, &ctx, "Take none");
    let seen = quiet(&mut app, &ctx);
    assert!(
        seen.iter()
            .any(|(l, _)| l == "Choose a channel to display.")
    );
    assert_eq!(top(&seen, "Move analog_0"), None);
}

/// A name typed for a channel shows in the view as it is typed; emptied, the channel's own.
#[test]
fn a_name_typed_shows_in_the_view() {
    let (ctx, mut app) = shaped();
    type_into(&mut app, &ctx, "Name for analog_0", "VTREF");
    let seen = quiet(&mut app, &ctx);
    assert!(top(&seen, "Move VTREF").is_some(), "{seen:?}");
    assert_eq!(top(&seen, "Move analog_0"), None);
    type_into(&mut app, &ctx, "Name for analog_0", "");
    assert!(top(&quiet(&mut app, &ctx), "Move analog_0").is_some());
}

/// Trim to the selection with nothing selected says to select a span first; with a span
/// selected, every channel keeps the span where the view draws it, a moved channel's moved with
/// it, and the Time fields show it.
#[test]
fn trim_to_the_selection_trims_every_channel() {
    let (ctx, mut app) = shaped();
    press(&mut app, &ctx, "Trim to the selection");
    let first = "Select a span first: drag along the view's time axis.";
    assert!(says(&mut app, &ctx, first));
    assert_eq!(shape(&app).keep(0), None);

    press(&mut app, &ctx, "Time of analog_1");
    type_into(&mut app, &ctx, "Move analog_1 by", "-40");
    let span = Some(10_000..20_000);
    app.capture.as_mut().unwrap().set_selection(span);
    press(&mut app, &ctx, "Trim to the selection");
    assert!(!says(&mut app, &ctx, first));
    let [a0, a1, d] = ["analog_0", "analog_1", "digital_4_0"].map(|c| channel(&app, c));
    assert_eq!(shape(&app).keep(a0), Some(10_000..20_000));
    assert_eq!(shape(&app).keep(a1), Some(10_040..20_040), "moved with it");
    assert_eq!(shape(&app).keep(d), Some(10_000..20_000));
    let seen = nodes(&mut app, &ctx);
    assert_eq!(node(&seen, "Keep analog_1 from").value, "10.040 µs");
    assert_eq!(node(&seen, "Keep analog_1 to").value, "20.040 µs");

    // Past the analog channels' 50,000 samples: their last tick.
    app.capture
        .as_mut()
        .unwrap()
        .set_selection(Some(2_000_000..3_000_000));
    press(&mut app, &ctx, "Trim to the selection");
    assert_eq!(shape(&app).keep(a0), Some(49_999..50_000));
    assert_eq!(shape(&app).keep(a1), Some(49_999..50_000));
    assert_eq!(shape(&app).keep(d), Some(2_000_000..3_000_000));
}

/// While decoders run on the shaped capture with a channel moved, the line over the plot says
/// they read the channels where the capture has them, in place of the record's line; once no
/// channel is moved, the record's line is back. With no decoder, a move says nothing.
#[test]
fn a_move_says_the_decoders_read_the_capture_unmoved() {
    use crate::capture_words::DECODED_UNMOVED;
    let ctx = desktop_context();
    let mut app = app(None);
    dropping(&mut app, &ctx, &[data().join("saleae/identify-swd")]);
    settled(&mut app, &ctx, "identify-swd");
    let said = |app: &mut App, line: &str| quiet(app, &ctx).iter().any(|(l, _)| l == line);
    let until_said = |app: &mut App, line: &str| {
        let t = std::time::Instant::now();
        while !said(app, line) {
            assert!(t.elapsed() < std::time::Duration::from_secs(20), "{line}");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    let offset = |app: &mut App, c: usize, d: i64| {
        let shaping = app.capture.as_mut().unwrap().shaping.as_mut().unwrap();
        shaping.shape.set_offset(c, d);
    };
    let dio = channel(&app, "digital_3_1");
    offset(&mut app, dio, 1000);
    assert!(!said(&mut app, DECODED_UNMOVED), "no decoder");
    press(&mut app, &ctx, "Decoders");
    press(&mut app, &ctx, "Add decoder…");
    until_said(&mut app, "Clock");
    press(&mut app, &ctx, "Clock");
    press(&mut app, &ctx, "Save");
    until_said(&mut app, DECODED_UNMOVED);
    let record = "Decoded from the start, as the recording has no decode record";
    assert!(!said(&mut app, record), "in the record line's place");
    offset(&mut app, dio, 0);
    until_said(&mut app, record);
    assert!(!said(&mut app, DECODED_UNMOVED), "nothing moved");
}

/// While a capture is shaped, Open annotations… is off, and a sidecar dropped alone is refused at
/// once in its words, the capture changed or not, which stays as it was: no ask comes first. Nor
/// for files that can't open at all.
#[test]
fn a_shaped_capture_takes_no_sidecar() {
    use crate::files::{CAPTURE_SIDECAR, NOTHING_HERE};
    let (ctx, mut app) = shaped();
    let clk = channel(&app, "digital_4_0");
    let shaping = app.capture.as_mut().unwrap().shaping.as_mut().unwrap();
    shaping.shape.set_offset(clk, 1000);
    assert!(app.capture.as_ref().unwrap().unsaved(), "a change to lose");
    let nodes = nodes(&mut app, &ctx);
    assert!(node(&nodes, "Open annotations…").off, "off while shaped");
    let dir = tempfile::tempdir().unwrap();
    let notes = dir.path().join("notes.annotations.toml");
    std::fs::write(&notes, "format = \"tickwave-annotations/1\"\n").unwrap();
    let other = dir.path().join("notes.txt");
    std::fs::write(&other, "words\n").unwrap();
    for (dropped, said) in [(&notes, CAPTURE_SIDECAR), (&other, NOTHING_HERE)] {
        frame(&mut app, &ctx, vec![], false, Some(dropped)).drop_without_applying_deltas();
        quiet(&mut app, &ctx);
        assert!(app.leaving.is_none(), "no ask for {dropped:?}");
        assert_eq!(app.error.as_deref(), Some(said));
        let capture = app.capture.as_ref().unwrap();
        assert!(capture.shaping.is_some(), "the capture stays");
        assert!(capture.unsaved(), "as it was");
    }
}
