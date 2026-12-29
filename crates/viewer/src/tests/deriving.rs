//! A channel worked out from a capture's own, added in the form under the list: the capture is
//! converted again and shown with it as it stood, its names, shape, window, notes and rows kept;
//! what can't be worked out is said in the form; Remove takes one off; and Save writes what the
//! command line writes.

use std::path::Path;
use std::sync::Arc;

use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::edit::{Fields, Op};
use escapement_tickwave_format::times::Time;

use super::converting::{data, settled};
use super::saving::{problem, saved};
use super::shaping::{focus_where, key, node, nodes};
use super::*;
use crate::testing::Gate;

/// session50-cut converted, its analog channels named VDD and VI, Save writing to `to`.
fn shaped(to: &Path) -> (Context, App) {
    let ctx = desktop_context();
    let mut app = app(None);
    crate::testing::set_save_to(&ctx, to.to_owned());
    dropping(&mut app, &ctx, &[data().join("saleae/session50-cut")]);
    settled(&mut app, &ctx, "the conversion");
    typed(&mut app, &ctx, "Name for analog_0", "VDD");
    typed(&mut app, &ctx, "Name for analog_1", "VI");
    (ctx, app)
}

/// `pressed` on the control labelled `label`, the keyboard's focus taken there with Tab: the list's
/// rows past its height take no click.
fn keyed(app: &mut App, ctx: &Context, label: &str, pressed: egui::Key) {
    focus_where(app, ctx, label, |l| l == label);
    for events in [vec![key(pressed)], vec![]] {
        frame(app, ctx, events, false, None).drop_without_applying_deltas();
    }
}

/// `text` typed into the field labelled `label`, the keyboard's focus taken there with Tab and
/// left there.
fn typed(app: &mut App, ctx: &Context, label: &str, text: &str) {
    focus_where(app, ctx, label, |l| l == label);
    let all = egui::Event::Key {
        key: egui::Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    };
    for events in [vec![all], vec![egui::Event::Text(text.into())]] {
        frame(app, ctx, events, false, None).drop_without_applying_deltas();
    }
}

fn list(app: &mut App) -> &mut crate::capture_list::Shaping {
    app.tab
        .capture
        .as_mut()
        .unwrap()
        .stage
        .shaping_mut()
        .unwrap()
}

/// The names of the channels in the view, a row each, as the reader sees them.
fn rows(app: &App) -> Vec<String> {
    let capture = app.tab.capture.as_ref().unwrap();
    let names = capture.stage.shaping().unwrap().names();
    (capture.rows().into_iter())
        .map(|c| (names.iter().find(|(n, _)| *n == c)).map_or("?".into(), |(_, n)| n.clone()))
        .collect()
}

/// The conversion that adds a channel landed.
fn added(app: &mut App, ctx: &Context) {
    until(app, ctx, "the conversion begun", |app| {
        app.tab.opening.is_some()
    });
    run_until(app, ctx, SIZE, "the conversion", |app| {
        app.tab.opening.is_none()
    });
    assert_eq!(app.tab.error, None);
    settled(app, ctx, "the capture with the channel");
}

/// A sensor's reading `name` of `from`, 100 mV for 1 mA and 3 mV at 0, asked for in the form.
fn sensor(app: &mut App, ctx: &Context, name: &str) {
    ask(app, ctx, name, "VI");
}

fn ask(app: &mut App, ctx: &Context, name: &str, from: &str) {
    keyed(
        app,
        ctx,
        "Add a channel worked out from these",
        egui::Key::Enter,
    );
    let first = focused(app, ctx);
    assert_eq!(first.as_deref(), Some("What"), "the form's first control");
    choose(app, ctx, "From", from);
    typed(app, ctx, "Its output", "100 mV");
    typed(app, ctx, "a reading of", "1 mA");
    typed(app, ctx, "Output at 0", "3 mV");
    typed(app, ctx, "Name", name);
}

/// The label of the control with the keyboard's focus.
fn focused(app: &mut App, ctx: &Context) -> Option<String> {
    let out = frame(app, ctx, vec![], false, None);
    let update = out.platform_output.accesskit_update.as_ref().unwrap();
    let on = update.nodes.iter().find(|(id, _)| *id == update.focus);
    let label = on.and_then(|(_, n)| n.label().map(str::to_owned));
    out.drop_without_applying_deltas();
    label
}

/// `option` chosen in the dropdown labelled `label`.
fn choose(app: &mut App, ctx: &Context, label: &str, option: &str) {
    keyed(app, ctx, label, egui::Key::Enter);
    // Not a row's name, which can read as the option does.
    let at = node(&nodes(app, ctx), option).rect.center();
    click(app, ctx, at);
    quiet(app, ctx);
}

/// A sensor's reading added over a moved, trimmed and renamed capture with a note on it stands
/// under the channel it's from, says what it's from by the names typed, and leaves the rest as it
/// was; power takes the reading; and Save writes the content `tickwave convert` writes with the
/// same channels, which its Save again copies.
#[test]
fn a_channel_added_joins_the_capture_as_it_stands() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("amps.tickwave");
    let (ctx, mut app) = shaped(&to);
    let (vi, span) = list(&mut app).channel_named("VI").unwrap();
    list(&mut app).shape.set_offset(vi, 1000);
    let keep = span.start + 500..span.end - 500;
    list(&mut app).shape.set_keep(vi, Some(keep.clone()));
    let note = Op::Insert {
        index: 0,
        fields: Fields {
            id: Some("a-note".into()),
            start: Some(Time::Ticks(2000)),
            end: Some(Time::Ticks(3000)),
            ..Fields::default()
        },
    };
    let capture = app.tab.capture.as_mut().unwrap();
    capture.edit(&ctx, note.clone());
    let read = |app: &App| (app.tab.capture.as_ref().unwrap().document()).is_some_and(|d| d.idle());
    run_until(&mut app, &ctx, SIZE, "the document", read);
    assert!(app.tab.capture.as_mut().unwrap().edit(&ctx, note));
    run_until(&mut app, &ctx, SIZE, "the note", read);
    let window = 1000..span.end / 2;
    app.tab.capture.as_mut().unwrap().set_window(window.clone());
    assert_eq!(rows(&app), ["VDD", "VI", "digital_4_0"]);

    sensor(&mut app, &ctx, "I");
    keyed(&mut app, &ctx, "Name", egui::Key::Enter);
    added(&mut app, &ctx);
    assert_eq!(rows(&app), ["VDD", "VI", "I", "digital_4_0"]);
    let capture = app.tab.capture.as_ref().unwrap();
    assert_eq!(capture.window(), Some(window), "the window");
    assert!(capture.carried().is_some(), "the note, read or not");
    let shape = &list(&mut app).shape;
    assert_eq!((shape.offset(vi), shape.keep(vi)), (1000, Some(keep)));
    let nodes = run_until(&mut app, &ctx, SIZE, "the document", read);
    let document = app.tab.capture.as_ref().unwrap().document();
    assert_eq!(document.map(|d| d.notes()), Some(1), "the note");
    let says = "from VI: 100 mV is 1 mA, 0 at 3 mV";
    assert!(nodes.iter().any(|(l, _)| l == says), "{nodes:?}");
    typed(&mut app, &ctx, "Name for analog_1", "VSENSE");
    let nodes = quiet(&mut app, &ctx);
    let says = "from VSENSE: 100 mV is 1 mA, 0 at 3 mV";
    assert!(nodes.iter().any(|(l, _)| l == says), "{nodes:?}");

    keyed(
        &mut app,
        &ctx,
        "Add a channel worked out from these",
        egui::Key::Enter,
    );
    choose(&mut app, &ctx, "What", "Power");
    choose(&mut app, &ctx, "Voltage", "VDD");
    choose(&mut app, &ctx, "Current", "I");
    typed(&mut app, &ctx, "Name", "P");
    keyed(&mut app, &ctx, "Add", egui::Key::Enter);
    added(&mut app, &ctx);
    assert_eq!(rows(&app), ["VDD", "P", "VSENSE", "I", "digital_4_0"]);

    // Untouched since, it is still not the capture as converted at first.
    assert!(app.tab.capture.as_ref().unwrap().capture_changed());
    let shape = &mut list(&mut app).shape;
    shape.set_offset(vi, 0);
    shape.set_keep(vi, None);
    press(&mut app, &ctx, "Save session50-cut.tickwave");
    saved(&mut app, &ctx);
    let shown = app.tab.capture.as_ref().unwrap();
    let units: Vec<(String, String)> = (shown.viewer()).recording(|r| {
        (r.channels().iter())
            .map(|c| (c.name.clone(), c.unit.clone()))
            .collect()
    });
    let unit = |name: &str| units.iter().find(|(n, _)| n == name).unwrap().1.clone();
    assert_eq!((unit("I"), unit("P")), ("A".into(), "W".into()));
}

/// With a channel added and nothing else changed, there is something to lose, and Save writes the
/// recording the conversion that added it wrote, with no pass run.
#[test]
fn save_writes_what_adding_converted() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = desktop_context();
    let mut app = app(None);
    crate::testing::set_save_to(&ctx, dir.path().join("x.tickwave"));
    dropping(&mut app, &ctx, &[data().join("saleae/session50-cut")]);
    settled(&mut app, &ctx, "the conversion");
    for (name, from) in [("D", "analog_1"), ("I", "analog_1")] {
        ask(&mut app, &ctx, name, from);
        keyed(&mut app, &ctx, "Name", egui::Key::Enter);
        added(&mut app, &ctx);
    }
    assert!(app.tab.capture.as_ref().unwrap().capture_changed());
    let gate = Gate::shut();
    crate::testing::hold_passes(&ctx, Some(Arc::clone(&gate)));
    press(&mut app, &ctx, "Save session50-cut.tickwave");
    saved(&mut app, &ctx);
    assert_eq!(gate.reached.load(std::sync::atomic::Ordering::Relaxed), 0);
}

/// What can't be worked out is said in the form, which keeps what was typed; one the capture has
/// is taken off with Remove, once nothing is worked out from it.
#[test]
fn the_form_says_why_and_remove_takes_one_off() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = shaped(&dir.path().join("x.tickwave"));
    sensor(&mut app, &ctx, "VDD");
    keyed(&mut app, &ctx, "Add", egui::Key::Enter);
    let nodes = quiet(&mut app, &ctx);
    let says = "VDD: there are two channels by this name";
    assert!(nodes.iter().any(|(l, _)| l == says), "{nodes:?}");
    assert!(app.tab.opening.is_none(), "nothing converted");
    typed(&mut app, &ctx, "Name", "I");
    keyed(&mut app, &ctx, "Add", egui::Key::Enter);
    added(&mut app, &ctx);

    keyed(
        &mut app,
        &ctx,
        "Add a channel worked out from these",
        egui::Key::Enter,
    );
    choose(&mut app, &ctx, "What", "Power");
    choose(&mut app, &ctx, "Current", "I");
    typed(&mut app, &ctx, "Name", "P");
    keyed(&mut app, &ctx, "Add", egui::Key::Enter);
    added(&mut app, &ctx);
    keyed(&mut app, &ctx, "Remove I", egui::Key::Enter);
    let refused = "P is worked out from I: remove it first.";
    assert_eq!(problem(&app).as_deref(), Some(refused));
    keyed(&mut app, &ctx, "Remove P", egui::Key::Enter);
    keyed(&mut app, &ctx, "Remove I", egui::Key::Enter);
    assert_eq!(problem(&app), None);
    assert_eq!(rows(&app), ["VDD", "VI", "digital_4_0"]);
}

/// A note made while the capture is converted again for a channel isn't lost, and Cancel leaves
/// the capture as it was, its list taking changes again.
#[test]
fn a_note_made_while_it_converts_stays() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = shaped(&dir.path().join("x.tickwave"));
    let begin = |app: &mut App| {
        let gate = Gate::shut();
        crate::testing::hold_passes(&ctx, Some(Arc::clone(&gate)));
        keyed(app, &ctx, "Name", egui::Key::Enter);
        until(app, &ctx, "the conversion begun", |app| {
            app.tab.opening.is_some()
        });
        gate
    };
    sensor(&mut app, &ctx, "I");
    let gate = begin(&mut app);
    press(&mut app, &ctx, "Cancel");
    gate.open();
    assert!(app.tab.opening.is_none());
    assert_eq!(rows(&app), ["VDD", "VI", "digital_4_0"]);

    sensor(&mut app, &ctx, "I");
    let gate = begin(&mut app);
    let note = Op::Insert {
        index: 0,
        fields: Fields {
            id: Some("late".into()),
            start: Some(Time::Ticks(2000)),
            ..Fields::default()
        },
    };
    let read = |app: &App| (app.tab.capture.as_ref().unwrap().document()).is_some_and(|d| d.idle());
    app.tab.capture.as_mut().unwrap().edit(&ctx, note.clone());
    run_until(&mut app, &ctx, SIZE, "the document", read);
    assert!(app.tab.capture.as_mut().unwrap().edit(&ctx, note));
    run_until(&mut app, &ctx, SIZE, "the note", read);
    assert!(app.tab.opening.is_some(), "still converting");
    press(&mut app, &ctx, "Take analog_0");
    assert_eq!(
        list(&mut app).taken(0),
        Some(true),
        "the list takes nothing meanwhile"
    );
    crate::testing::hold_passes(&ctx, None);
    gate.open();
    added(&mut app, &ctx);
    assert_eq!(rows(&app), ["VDD", "VI", "I", "digital_4_0"]);
    run_until(&mut app, &ctx, SIZE, "the document read", read);
    assert_eq!(
        app.tab
            .capture
            .as_ref()
            .unwrap()
            .document()
            .map(|d| d.notes()),
        Some(1)
    );
}

/// A recording added takes a channel worked out here along under the name typed for it, and leaves
/// out one that isn't taken, in the view and in the recording Save writes. Remove brings the list
/// back as it was.
#[test]
fn a_merge_takes_an_added_channel_as_the_list_has_it() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("merged.tickwave");
    let (ctx, mut app) = shaped(&to);
    for name in ["I", "SPARE"] {
        sensor(&mut app, &ctx, name);
        keyed(&mut app, &ctx, "Name", egui::Key::Enter);
        added(&mut app, &ctx);
    }
    typed(&mut app, &ctx, "Name for I", "AMPS");
    keyed(&mut app, &ctx, "Take SPARE", egui::Key::Space);
    let before = rows(&app);
    assert_eq!(before, ["VDD", "VI", "AMPS", "digital_4_0"]);

    // Without its sidecar, which names a file that only `generate.ts` makes.
    let other = dir.path().join("identify-swd.tickwave");
    std::fs::write(
        &other,
        crate::testing::fixture_bytes("identify-swd.tickwave"),
    )
    .unwrap();
    app.tab.add(&mut app.shared, &ctx, vec![other], None);
    settled(&mut app, &ctx, "the merge");
    let mut merged = rows(&app);
    merged.sort();
    let all = ["AMPS", "SWCLK", "SWDIO", "VDD", "VI", "digital_4_0"];
    assert_eq!(merged, all);
    press(&mut app, &ctx, "Save session50-cut+identify-swd.tickwave");
    saved(&mut app, &ctx);
    let header = Footer::parse_file(&std::fs::read(&to).unwrap())
        .unwrap()
        .header;
    let derived: Vec<&str> = header.derived.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(derived, ["AMPS"]);

    press(&mut app, &ctx, "Shape again");
    settled(&mut app, &ctx, "the merge again");
    keyed(
        &mut app,
        &ctx,
        "Remove identify-swd.tickwave",
        egui::Key::Enter,
    );
    settled(&mut app, &ctx, "the capture alone");
    assert_eq!(rows(&app), before);
}
