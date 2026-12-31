//! A channel worked out from a capture's own, added in the sheet that `+ Row` opens, which draws what
//! it comes to first: the capture is converted again and shown with it as it stood, its names, shape,
//! window, notes and rows kept; what can't be worked out is said in the sheet; Remove takes one off;
//! and Save writes what the command line writes.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use egui::accesskit::Role;
use escapement_tickwave_egui::view::{Drawn, Query};
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::edit::{Fields, Op};
use escapement_tickwave_format::times::Time;
use escapement_tickwave_words::Marked;

use super::carrying::{edit, listed, note};
use super::converting::{data, settled};
use super::saving::{problem, saved};
use super::shaping::{control, key, node, nodes, press_own, right_click, typing as typed};
use super::*;
use crate::testing::Gate;

/// session50-cut converted, its analog channels named VDD and VI, Save writing to `to`.
pub(super) fn shaped(to: &Path) -> (Context, App) {
    let ctx = desktop_context();
    let mut app = app(None);
    crate::testing::set_save_to(&ctx, to.to_owned());
    dropping(&mut app, &ctx, &[data().join("saleae/session50-cut")]);
    settled(&mut app, &ctx, "the conversion");
    typed(&mut app, &ctx, "Name for analog_0", "VDD");
    typed(&mut app, &ctx, "Name for analog_1", "VI");
    (ctx, app)
}

/// Enter in the field labelled `label`.
fn enter(app: &mut App, ctx: &Context, label: &str) {
    control(app, ctx, label);
    for events in [vec![key(egui::Key::Enter)], vec![]] {
        frame(app, ctx, events, false, None).drop_without_applying_deltas();
    }
}

/// `text` typed in the field labelled `label`, then Enter.
fn enter_typed(app: &mut App, ctx: &Context, label: &str, text: &str) {
    typed(app, ctx, label, text);
    enter(app, ctx, label);
}

pub(super) fn list(app: &mut App) -> &mut crate::capture_list::Shaping {
    app.tab
        .capture
        .as_mut()
        .unwrap()
        .stage
        .shaping_mut()
        .unwrap()
}

/// The names of the channels taken, as the reader sees them, in the order of the rows.
pub(super) fn rows(app: &App) -> Vec<String> {
    let capture = app.tab.capture.as_ref().unwrap();
    let list = capture.stage.shaping().unwrap();
    let typed = list.names();
    let own = |c: usize| (capture.viewer()).recording(|r| r.channels()[c].name.clone());
    (capture.rows().into_iter())
        .filter(|&c| list.taken(c) != Some(false))
        .map(|c| (typed.iter().find(|(n, _)| *n == c)).map_or_else(|| own(c), |(_, n)| n.clone()))
        .collect()
}

/// The conversion that adds a channel landed.
pub(super) fn added(app: &mut App, ctx: &Context) {
    until(app, ctx, "the conversion begun", |app| {
        app.tab.opening.is_some()
    });
    run_until(app, ctx, SIZE, "the conversion", |app| {
        app.tab.opening.is_none()
    });
    assert_eq!(app.tab.error, None);
    settled(app, ctx, "the capture with the channel");
}

/// A current `name` from VI, 100 mV for 1 mA and 3 mV at 0, typed in the sheet.
fn sensor(app: &mut App, ctx: &Context, name: &str) {
    ask(app, ctx, name, "VI");
}

/// The sheet for one, opened.
pub(super) fn form(app: &mut App, ctx: &Context) {
    press(app, ctx, "+ Row");
    press(app, ctx, "A channel worked out from others…");
    for _ in 0..3 {
        quiet(app, ctx);
    }
}

fn ask(app: &mut App, ctx: &Context, name: &str, from: &str) {
    form(app, ctx);
    choose(app, ctx, "Sensor", from);
    let nodes = quiet(app, ctx);
    if nodes.iter().any(|(l, _)| l == BY_OUTPUT) {
        press(app, ctx, BY_OUTPUT);
        quiet(app, ctx);
        let first = focused(app, ctx);
        assert_eq!(first.as_deref(), Some("Its output"), "the focus");
    }
    typed(app, ctx, "Its output", "100 mV");
    typed(app, ctx, "is a reading of", "1 mA");
    typed(app, ctx, "Output at 0", "3 mV");
    typed(app, ctx, "Name", name);
}

const BY_OUTPUT: &str = "By what its output stands for";

/// The greatest and the least value of what the sheet has worked out, once it shows them.
pub(super) fn reach(app: &mut App, ctx: &Context) -> [String; 2] {
    let mut seen = Vec::new();
    for _ in 0..600 {
        let nodes = nodes(app, ctx);
        let sheet = nodes.iter().find(|n| n.role == Role::Dialog).unwrap().rect;
        // At the right end, under what is typed and over what adds it.
        let foot = node(&nodes, "Add the row").rect.top();
        let end = sheet.right() - 24.0..sheet.right();
        let beside = |n: &&crate::testing::Node| {
            n.role == Role::Label && end.contains(&n.rect.right()) && n.rect.top() < foot
        };
        seen = (nodes.iter().filter(beside))
            .map(|n| n.value.clone())
            .collect();
        if let [greatest, least] = &seen[..] {
            return [greatest.clone(), least.clone()];
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("no figures: {seen:?}");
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
pub(super) fn choose(app: &mut App, ctx: &Context, label: &str, option: &str) {
    let of = |nodes: Vec<crate::testing::Node>| {
        let named = nodes.into_iter().filter(|n| n.label == option);
        named.map(|n| n.rect).collect::<Vec<_>>()
    };
    let now = nodes(app, ctx);
    // A tile can read as the dropdown does.
    let chooser = now.iter().rfind(|n| n.label == label).unwrap().rect;
    let before = of(now);
    click(app, ctx, chooser.center());
    quiet(app, ctx);
    let after = of(nodes(app, ctx));
    // Not a row's name, which can read as the option does.
    let new = after.iter().find(|at| !before.contains(at));
    click(app, ctx, new.unwrap_or_else(|| panic!("{option}")).center());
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
    enter(&mut app, &ctx, "Name");
    added(&mut app, &ctx);
    assert_eq!(rows(&app), ["VDD", "VI", "I", "digital_4_0"]);
    let capture = app.tab.capture.as_ref().unwrap();
    assert_eq!(capture.window(), Some(window), "the window");
    assert!(capture.carried().is_some(), "the note, read or not");
    let shape = &list(&mut app).shape;
    assert_eq!((shape.offset(vi), shape.keep(vi)), (1000, Some(keep)));
    run_until(&mut app, &ctx, SIZE, "the document", read);
    let document = app.tab.capture.as_ref().unwrap().document();
    assert_eq!(document.map(|d| d.notes()), Some(1), "the note");
    let of = |app: &mut App, from: &str| {
        press_own(app, &ctx, "I");
        let says = format!("from {from}: 100 mV is 1 mA, 0 at 3 mV");
        let nodes = quiet(app, &ctx);
        assert!(nodes.iter().any(|(l, _)| *l == says), "{nodes:?}");
        press_own(app, &ctx, "I");
    };
    of(&mut app, "VI");
    typed(&mut app, &ctx, "Name for analog_1", "VSENSE");
    of(&mut app, "VSENSE");
    let all = nodes(&mut app, &ctx);
    let own = all
        .iter()
        .find(|n| n.role == Role::Button && n.label == "I");
    for events in crate::testing::right_click(own.unwrap().rect.center()) {
        frame(&mut app, &ctx, events, false, None).drop_without_applying_deltas();
    }
    let menu = nodes(&mut app, &ctx);
    node(&menu, "Hide it");
    let goes = menu.iter().any(|n| n.label == "Take it out");
    assert!(!goes, "Remove, at its name, does that");
    frame(&mut app, &ctx, vec![key(egui::Key::Escape)], false, None).drop_without_applying_deltas();

    form(&mut app, &ctx);
    press(&mut app, &ctx, "Power");
    choose(&mut app, &ctx, "Voltage", "VDD");
    choose(&mut app, &ctx, "Current", "I");
    typed(&mut app, &ctx, "Name", "P");
    press(&mut app, &ctx, "Add the row");
    added(&mut app, &ctx);
    assert_eq!(rows(&app), ["VDD", "P", "VSENSE", "I", "digital_4_0"]);

    // Untouched since, it is still not the capture as converted at first.
    assert!(app.tab.capture.as_ref().unwrap().capture_changed());
    let shape = &mut list(&mut app).shape;
    shape.set_offset(vi, 0);
    shape.set_keep(vi, None);
    press(&mut app, &ctx, "Save");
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

/// A channel worked out goes where what it is from is moved, and a note on it goes along: in the list, on
/// the plot and in the recording Save writes.
#[test]
fn a_channel_worked_out_moves_with_what_it_is_from() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = shaped(&dir.path().join("amps.tickwave"));
    sensor(&mut app, &ctx, "I");
    enter(&mut app, &ctx, "Name");
    added(&mut app, &ctx);
    annotations(&mut app, &ctx);
    edit(&mut app, &ctx, note(0, "on-i", (2000, 3000), &["I"]));
    listed(&mut app, &ctx, "on-i", 2000);
    // Where I's data begins, where VI's does, and where the note does.
    let lie = |app: &App| {
        (app.tab.capture.as_ref().unwrap().viewer()).recording(|r| {
            let start = |c: usize| r.known(c).unwrap().start();
            let page = r.markers(i64::MIN..i64::MAX, None, 9);
            let on = (page.entries.iter()).find(|m| m.annotation.id == "on-i");
            let channel = |name| r.channel(name);
            let vi = channel("VI").or_else(|| channel("analog_1")).unwrap();
            [
                start(channel("I").unwrap()),
                start(vi),
                on.unwrap().annotation.start,
            ]
        })
    };
    let [i, vi, _] = lie(&app);
    assert_eq!(i, vi);
    let (c, _) = list(&mut app).channel_named("VI").unwrap();
    let (worked, _) = list(&mut app).channel_named("I").unwrap();
    list(&mut app).shape.set_offset(c, 1000);
    run_until(&mut app, &ctx, SIZE, "VI moved", |app| {
        lie(app)[1] == vi + 1000
    });
    assert_eq!(lie(&app), [vi + 1000, vi + 1000, 3000]);
    let shape = &mut list(&mut app).shape;
    shape.set_keep(c, Some(2000..9000));
    assert_eq!(
        shape.keep(worked),
        Some(2000..9000),
        "nor has it what VI drops"
    );
    shape.set_keep(c, None);
    listed(&mut app, &ctx, "on-i", 3000);

    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);
    let [i, of, on] = lie(&app);
    assert_eq!((i, on - i), (of, 2000 - vi));
}

/// A table of V at 0.2 and 3 V by turns for 20 rows each, W at half of that and I at 1 A and 2 A, shown,
/// Save writing beside it.
fn volts_and_amps(dir: &Path) -> (Context, App) {
    let mut text = "Time [s],V [V],W [V],I [A]\n".to_owned();
    for i in 0..200 {
        let row = ["0.2,0.1,1", "3.0,1.5,2"][i / 20 % 2];
        text += &format!("{:.6},{row}\n", i as f64 * 1e-6);
    }
    let table = dir.join("table.csv");
    std::fs::write(&table, text).unwrap();
    let (ctx, mut app) = (desktop_context(), app(None));
    crate::testing::set_save_to(&ctx, dir.join("table.tickwave"));
    dropping(&mut app, &ctx, &[table]);
    settled(&mut app, &ctx, "the conversion");
    (ctx, app)
}

/// Adds what `make` makes of `from`, the words at its inputs with their channels, as `name`.
fn make(app: &mut App, ctx: &Context, make: &str, from: &[(&str, &str)], name: &str) {
    form(app, ctx);
    press(app, ctx, make);
    for &(word, channel) in from {
        choose(app, ctx, word, channel);
    }
    typed(app, ctx, "Name", name);
    press(app, ctx, "Add the row");
    added(app, ctx);
}

/// The unit of the channel `name` of what is shown, which its row has too, with its least and its
/// greatest value.
fn reads(app: &App, name: &str) -> (String, f64, f64) {
    let capture = app.tab.capture.as_ref().unwrap();
    capture.viewer().recording(|r| {
        let c = r.channel(name).unwrap();
        if let Some(unit) = capture.stage.shaping().and_then(|s| s.unit_of(c)) {
            assert_eq!(unit, r.channels()[c].unit, "{name}");
        }
        let all = r
            .statistics(0..r.length(), &AtomicBool::new(false))
            .unwrap();
        let of = all.channels[c].as_ref().unwrap();
        (
            r.channels()[c].unit.clone(),
            of.min.unwrap(),
            of.max.unwrap(),
        )
    })
}

/// A unit typed later is in what is worked out from its channel, on the plot and in the recording Save
/// writes: a sensor's reading of so many mV is another, and a power has another unit. Undo takes it back
/// there too.
#[test]
fn a_unit_typed_later_is_in_what_is_worked_out() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = volts_and_amps(dir.path());
    ask(&mut app, &ctx, "C", "V");
    typed(&mut app, &ctx, "Output at 0", "");
    press(&mut app, &ctx, "Add the row");
    added(&mut app, &ctx);
    make(
        &mut app,
        &ctx,
        "Power",
        &[("Voltage", "V"), ("Current", "I")],
        "P",
    );
    let both = |app: &App| [reads(app, "C"), reads(app, "P")];
    let volts = [("A".into(), 0.002, 0.03), ("W".into(), 0.2, 6.0)];
    assert_eq!(both(&app), volts);

    typed(&mut app, &ctx, "Unit for V", "mV");
    for _ in 0..5 {
        quiet(&mut app, &ctx);
    }
    assert!(app.tab.opening.is_none(), "not while it's typed");
    enter(&mut app, &ctx, "Unit for V");
    added(&mut app, &ctx);
    let millivolts = [("A".into(), 0.000_002, 0.000_03), ("mW".into(), 0.2, 6.0)];
    assert_eq!(both(&app), millivolts);
    let undoes = |app: &App, forth| {
        let undoes = app.tab.capture.as_ref().unwrap().undoes(forth);
        undoes.map(Marked::english)
    };
    assert_eq!(undoes(&app, false), Some("unit changed"));
    for (forth, reads) in [(false, &volts), (true, &millivolts)] {
        app.tab.capture.as_mut().unwrap().undo(&ctx, forth);
        added(&mut app, &ctx);
        assert_eq!(both(&app), *reads);
        assert_eq!(undoes(&app, !forth), Some("unit changed"));
    }

    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);
    assert_eq!(both(&app), millivolts);
}

/// The unit `unit` typed for V, whose conversion waits at the gate it gives.
fn held_in(app: &mut App, ctx: &Context, unit: &str) -> Arc<Gate> {
    let gate = Gate::shut();
    crate::testing::hold_passes(ctx, Some(Arc::clone(&gate)));
    super::shaping::type_into(app, ctx, "Unit for V", unit);
    until(app, ctx, "the conversion begun", |_| {
        gate.reached.load(Relaxed) > 0
    });
    gate
}

/// What the reader does while that is converted stays: a note, a channel they removed, and the sheet they
/// opened, with a time half typed in it.
#[test]
fn what_is_done_while_a_unit_is_taken_stays() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = volts_and_amps(dir.path());
    let factors = [("Voltage", "V"), ("Current", "I")];
    for name in ["P", "Q"] {
        make(&mut app, &ctx, "Power", &factors, name);
    }
    let gate = held_in(&mut app, &ctx, "mV");
    take_away(&mut app, &ctx, "P");
    edit(&mut app, &ctx, note(0, "late", (10, 20), &["V"]));
    press_own(&mut app, &ctx, "I");
    typed(&mut app, &ctx, "Move I by", "3");
    assert_eq!(reads(&app, "Q").0, "W", "still converting");
    crate::testing::hold_passes(&ctx, None);
    gate.open();
    run_until(&mut app, &ctx, SIZE, "the conversion", |app| {
        reads(app, "Q").0 == "mW" && app.tab.opening.is_none()
    });
    let field = |app: &mut App| {
        let field = (focused(app, &ctx), nodes(app, &ctx));
        (field.0, node(&field.1, "Move I by").value.clone())
    };
    let is = |text: &str| (Some("Move I by".to_owned()), text.to_owned());
    assert_eq!(field(&mut app), is("3"));
    let more = vec![egui::Event::Text(" µs".into())];
    frame(&mut app, &ctx, more, false, None).drop_without_applying_deltas();
    assert_eq!(field(&mut app), is("3 µs"));
    assert_eq!(rows(&app), ["V", "Q", "W", "I"]);
    run_until(&mut app, &ctx, SIZE, "the note", |app| {
        app.tab.capture.as_ref().unwrap().annotations() == 1
    });
}

/// A unit that one can't be worked out in is said, once, and converts nothing; it's taken as the other
/// channel gets one that goes with it.
#[test]
fn a_unit_that_does_not_go_is_said() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = volts_and_amps(dir.path());
    let two = [("This", "V"), ("less", "W")];
    make(&mut app, &ctx, "Difference", &two, "X");
    assert_eq!(reads(&app, "X"), ("V".into(), 0.1, 1.5));
    super::shaping::type_into(&mut app, &ctx, "Unit for V", "mV");
    let says = "X: a difference is of two channels in one unit, and V is in \"mV\", W in \"V\"";
    comes(&mut app, &ctx, says);
    assert!(app.tab.opening.is_none());
    super::shaping::type_into(&mut app, &ctx, "Unit for W", "mV");
    added(&mut app, &ctx);
    assert_eq!(reads(&app, "X"), ("mV".into(), 0.1, 1.5));
    let said = quiet(&mut app, &ctx);
    assert!(!said.iter().any(|(l, _)| l == says));
}

/// Takes away `name`, a channel worked out here.
fn take_away(app: &mut App, ctx: &Context, name: &str) {
    press_own(app, ctx, name);
    press(app, ctx, &format!("Remove {name}"));
}

/// One removed is worked out in the unit too, for Undo to bring back as it's worked out by then.
#[test]
fn one_removed_comes_back_from_before_a_unit() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = volts_and_amps(dir.path());
    let factors = [("Voltage", "V"), ("Current", "I")];
    for name in ["P", "Q"] {
        make(&mut app, &ctx, "Power", &factors, name);
    }
    take_away(&mut app, &ctx, "Q");
    super::shaping::type_into(&mut app, &ctx, "Unit for V", "mV");
    added(&mut app, &ctx);
    let (watts, milliwatts) = (("W".into(), 0.2, 6.0), ("mW".into(), 0.2, 6.0));
    assert_eq!(reads(&app, "P"), milliwatts);
    assert_eq!(rows(&app), ["V", "P", "W", "I"]);
    app.tab.capture.as_mut().unwrap().undo(&ctx, false);
    added(&mut app, &ctx);
    assert_eq!(rows(&app), ["V", "P", "W", "I"]);
    app.tab.capture.as_mut().unwrap().undo(&ctx, false);
    let every = ["V", "Q", "P", "W", "I"];
    until(&mut app, &ctx, "it's back", |app| rows(app) == every);
    assert_eq!([reads(&app, "P"), reads(&app, "Q")], [watts.clone(), watts]);
}

/// So does one removed while that is converted, in the unit it's worked out in by then.
#[test]
fn one_removed_while_a_unit_is_taken_comes_back_in_it() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = volts_and_amps(dir.path());
    let factors = [("Voltage", "V"), ("Current", "I")];
    make(&mut app, &ctx, "Power", &factors, "P");
    let gate = held_in(&mut app, &ctx, "mV");
    take_away(&mut app, &ctx, "P");
    crate::testing::hold_passes(&ctx, None);
    gate.open();
    run_until(&mut app, &ctx, SIZE, "the conversion", |app| {
        reads(app, "P").0 == "mW" && app.tab.opening.is_none()
    });
    app.tab.capture.as_mut().unwrap().undo(&ctx, false);
    let every = ["V", "P", "W", "I"];
    until(&mut app, &ctx, "it's back", |app| rows(app) == every);
    assert_eq!(reads(&app, "P"), ("mW".into(), 0.2, 6.0));
}

/// One removed that can't be worked out in the unit doesn't keep the others from it. Undo has nothing to
/// bring it back to then, and begins anew.
#[test]
fn one_removed_that_does_not_go_is_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = volts_and_amps(dir.path());
    make(
        &mut app,
        &ctx,
        "Difference",
        &[("This", "V"), ("less", "W")],
        "X",
    );
    let factors = [("Voltage", "V"), ("Current", "I")];
    make(&mut app, &ctx, "Power", &factors, "P");
    take_away(&mut app, &ctx, "X");
    super::shaping::type_into(&mut app, &ctx, "Name for P", "RX");
    super::shaping::type_into(&mut app, &ctx, "Unit for V", "mV");
    added(&mut app, &ctx);
    assert_eq!(reads(&app, "P"), ("mW".into(), 0.2, 6.0));
    let capture = app.tab.capture.as_ref().unwrap();
    assert_eq!(capture.own_names(), ["V", "W", "I", "P"]);
    assert_eq!(capture.undoes(false), None);
    assert_eq!(capture.failure(), None);
    assert_eq!(rows(&app), ["V", "RX", "W", "I"]);
}

/// Cancel leaves them as they were, and nothing converts for the same unit again.
#[test]
fn a_unit_whose_conversion_is_cancelled_is_let_be() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = volts_and_amps(dir.path());
    let factors = [("Voltage", "V"), ("Current", "I")];
    make(&mut app, &ctx, "Power", &factors, "P");
    let gate = held_in(&mut app, &ctx, "mV");
    comes(&mut app, &ctx, "Cancel");
    press(&mut app, &ctx, "Cancel");
    crate::testing::hold_passes(&ctx, None);
    gate.open();
    for _ in 0..5 {
        run_until(&mut app, &ctx, SIZE, "a frame", |_| true);
        assert!(app.tab.opening.is_none());
    }
    assert_eq!(reads(&app, "P").0, "W");
}

/// Save pressed meanwhile writes them in that unit, and Shape again has them so too.
#[test]
fn a_save_while_a_unit_is_taken_has_it() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = volts_and_amps(dir.path());
    let factors = [("Voltage", "V"), ("Current", "I")];
    make(&mut app, &ctx, "Power", &factors, "P");
    let gate = held_in(&mut app, &ctx, "mV");
    press(&mut app, &ctx, "Save");
    crate::testing::hold_passes(&ctx, None);
    gate.open();
    saved(&mut app, &ctx);
    let milliwatts = ("mW".into(), 0.2, 6.0);
    assert_eq!(reads(&app, "P"), milliwatts);
    in_sheet(&mut app, &ctx, "Shape again");
    run_until(&mut app, &ctx, SIZE, "it in that unit", |app| {
        app.tab.opening.is_none() && reads(app, "P") == milliwatts
    });
    assert_eq!(rows(&app), ["V", "P", "W", "I"]);
}

/// Save says which channel is lacking for one worked out from it, by the names on the rows, and writes
/// nothing until the other one is left out too.
#[test]
fn a_channel_isnt_saved_without_what_it_is_from() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = volts_and_amps(dir.path());
    let factors = [("Voltage", "V"), ("Current", "I")];
    make(&mut app, &ctx, "Power", &factors, "P");
    super::shaping::type_into(&mut app, &ctx, "Name for V", "VBUS");
    super::shaping::type_into(&mut app, &ctx, "Name for P", "RX");
    press(&mut app, &ctx, "Take V");
    press(&mut app, &ctx, "Save");
    comes(&mut app, &ctx, "RX is worked out from VBUS: take VBUS too.");
    assert!(!app.tab.capture.as_ref().unwrap().saving());
    press(&mut app, &ctx, "Take P");
    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);
    let capture = app.tab.capture.as_ref().unwrap();
    assert_eq!(capture.own_names(), ["W", "I"]);
}

/// A row of how long a channel's pulses last stays under it as a channel is added.
#[test]
fn a_row_of_pulses_stays_as_a_channel_is_added() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = shaped(&dir.path().join("x.tickwave"));
    assert!(right_click(&mut app, &ctx, "digital_4_0"));
    press(&mut app, &ctx, "A row of how long each pulse lasts");
    // From the top, once they have slid to their places.
    let rows = |app: &mut App| {
        for _ in 0..30 {
            quiet(app, &ctx);
        }
        let mut rows = nodes(app, &ctx);
        let of = |n: &crate::testing::Node| {
            n.label.starts_with("Move ") || n.label.starts_with("How long each pulse")
        };
        rows.retain(of);
        rows.sort_by(|a, b| a.rect.top().total_cmp(&b.rect.top()));
        let first = |n: &crate::testing::Node| n.label.split(&[',', ':']).next().map(str::to_owned);
        rows.iter().filter_map(first).collect::<Vec<_>>()
    };
    let digital = [
        "Move digital_4_0",
        "How long each pulse of digital_4_0 lasts",
    ];
    assert_eq!(rows(&mut app)[2..], digital);
    sensor(&mut app, &ctx, "I");
    enter(&mut app, &ctx, "Name");
    added(&mut app, &ctx);
    assert_eq!(rows(&mut app)[2..], digital);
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
        enter(&mut app, &ctx, "Name");
        added(&mut app, &ctx);
    }
    assert!(app.tab.capture.as_ref().unwrap().capture_changed());
    let gate = Gate::shut();
    crate::testing::hold_passes(&ctx, Some(Arc::clone(&gate)));
    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);
    assert_eq!(gate.reached.load(std::sync::atomic::Ordering::Relaxed), 0);
}

/// What can't be worked out is said in the sheet, which keeps what was typed and moves nothing; one the
/// capture has is taken off with Remove, once nothing is worked out from it.
#[test]
fn the_sheet_says_why_and_remove_takes_one_off() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = shaped(&dir.path().join("x.tickwave"));
    sensor(&mut app, &ctx, "VDD");
    let foot = |app: &mut App| node(&nodes(app, &ctx), "Add the row").rect;
    let before = foot(&mut app);
    press(&mut app, &ctx, "Add the row");
    let says = "VDD: there are two channels by this name";
    comes(&mut app, &ctx, says);
    assert_eq!(foot(&mut app), before);
    assert!(app.tab.opening.is_none(), "nothing converted");
    // Nor can it be drawn, until its name alone is another.
    typed(&mut app, &ctx, "Output at 0", "4 mV");
    let said = quiet(&mut app, &ctx);
    assert!(!said.iter().any(|(l, _)| l == says), "{said:?}");
    comes(&mut app, &ctx, says);
    typed(&mut app, &ctx, "Name", "I");
    reach(&mut app, &ctx);
    press(&mut app, &ctx, "Add the row");
    added(&mut app, &ctx);

    form(&mut app, &ctx);
    press(&mut app, &ctx, "Power");
    choose(&mut app, &ctx, "Current", "I");
    typed(&mut app, &ctx, "Name", "P");
    press(&mut app, &ctx, "Add the row");
    added(&mut app, &ctx);
    let remove = |app: &mut App, name: &str| {
        press_own(app, &ctx, name);
        press(app, &ctx, &format!("Remove {name}"));
    };
    remove(&mut app, "I");
    let refused = "P is worked out from I: remove it first.";
    assert_eq!(problem(&app).as_deref(), Some(refused));
    // Its sheet stays open, to say it beside.
    press_own(&mut app, &ctx, "I");
    remove(&mut app, "P");
    remove(&mut app, "I");
    assert_eq!(problem(&app), None);
    assert_eq!(rows(&app), ["VDD", "VI", "digital_4_0"]);
}

/// The sheet stays as a channel is added, taking nothing, and shuts once its row is there. It says why
/// where the capture couldn't be converted again, or the window does where it was shut meanwhile.
#[test]
fn the_sheet_waits_for_the_row() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = shaped(&dir.path().join("x.tickwave"));
    let file = dir.path().join("no folder");
    std::fs::write(&file, "").unwrap();
    let spools = std::mem::replace(&mut app.shared.spools, file.join("spools"));
    // Each system has words of its own for it.
    let refusal = std::fs::create_dir_all(file.join("spools")).unwrap_err();
    let refusal = refusal.to_string();
    let sheet = |app: &mut App| {
        let nodes = nodes(app, &ctx);
        let open = nodes.iter().any(|n| n.role == Role::Dialog);
        open.then(|| node(&nodes, "Add the row").off)
    };
    let ended = |app: &mut App| {
        run_until(app, &ctx, SIZE, "its end", |app| app.tab.opening.is_none());
    };
    sensor(&mut app, &ctx, "I");
    enter(&mut app, &ctx, "Name");
    ended(&mut app);
    assert_eq!(app.tab.error, None);
    let said = |app: &mut App| {
        let nodes = quiet(app, &ctx);
        nodes.iter().any(|(l, _)| l.contains(&refusal))
    };
    assert!(said(&mut app), "{:?}", quiet(&mut app, &ctx));
    assert_eq!(sheet(&mut app), Some(false), "to try again");

    let held = |app: &mut App| {
        let gate = Gate::shut();
        crate::testing::hold_passes(&ctx, Some(Arc::clone(&gate)));
        press(app, &ctx, "Add the row");
        until(app, &ctx, "the conversion begun", |_| {
            gate.reached.load(Relaxed) == 1
        });
        crate::testing::hold_passes(&ctx, None);
        gate
    };
    press(&mut app, &ctx, "Add the row");
    press(&mut app, &ctx, "+ Row");
    ended(&mut app);
    let why = app.tab.error.take();
    assert!(
        why.as_ref().is_some_and(|why| why.contains(&refusal)),
        "{why:?}"
    );
    assert_eq!(sheet(&mut app), None);

    app.shared.spools = spools;
    form(&mut app, &ctx);
    let gate = held(&mut app);
    assert_eq!(sheet(&mut app), Some(true), "as it converts");
    gate.open();
    added(&mut app, &ctx);
    assert_eq!(sheet(&mut app), None);
}

/// A note made while the capture is converted again for a channel isn't lost, and Cancel leaves
/// the capture as it was, its list taking changes again and the sheet what was typed in it.
#[test]
fn a_note_made_while_it_converts_stays() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = shaped(&dir.path().join("x.tickwave"));
    let begin = |app: &mut App| {
        let gate = Gate::shut();
        crate::testing::hold_passes(&ctx, Some(Arc::clone(&gate)));
        enter(app, &ctx, "Name");
        until(app, &ctx, "the conversion begun", |app| {
            app.tab.opening.is_some()
        });
        gate
    };
    sensor(&mut app, &ctx, "I");
    let gate = begin(&mut app);
    comes(&mut app, &ctx, "Cancel");
    press(&mut app, &ctx, "Cancel");
    gate.open();
    assert!(app.tab.opening.is_none());
    assert_eq!(rows(&app), ["VDD", "VI", "digital_4_0"]);

    let typed = nodes(&mut app, &ctx);
    assert!(!node(&typed, "Add the row").off, "to try again");
    assert_eq!(
        node(&typed, "Its output").value,
        "100 mV",
        "as it was typed"
    );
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
    form(&mut app, &ctx);
    let typed = nodes(&mut app, &ctx);
    // Another sensor is likely given as the last was.
    assert_eq!(node(&typed, "Its output").value, "", "added");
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

/// A setup leaves a channel worked out here as it is, with the channel it's from, though the recording
/// has neither; the channels counted are the capture's own.
#[test]
fn a_setup_leaves_what_was_worked_out_here() {
    let dir = tempfile::tempdir().unwrap();
    let last = dir.path().join("last.tickwave");
    let (ctx, mut app) = shaped(&last);
    let own = |c: &str, name: &str| (c.to_owned(), name.to_owned());
    list(&mut app).take_as(&[own("digital_4_0", "IRQ"), own("analog_0", "I")]);
    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);

    let (ctx, mut app) = shaped(&dir.path().join("next.tickwave"));
    sensor(&mut app, &ctx, "I");
    enter(&mut app, &ctx, "Name");
    added(&mut app, &ctx);
    super::setup::using(&mut app, &ctx, last);
    let said = "2 of 3 channels set up as in last.tickwave, the other one left out.";
    let nodes = quiet(&mut app, &ctx);
    assert!(nodes.iter().any(|(l, _)| l.contains(said)), "{nodes:?}");
    // Its name is taken here, so the channel that had it in the recording keeps its own.
    assert_eq!(rows(&app), ["IRQ", "analog_0", "I"]);
    let order = list(&mut app).order();
    let viewer = app.tab.capture.as_ref().unwrap().viewer();
    let own = |c: &usize| viewer.recording(|r| r.channels()[*c].name.clone());
    let names: Vec<String> = order.iter().map(own).collect();
    assert_eq!(names, ["digital_4_0", "analog_0", "analog_1", "I"]);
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
        enter(&mut app, &ctx, "Name");
        added(&mut app, &ctx);
    }
    typed(&mut app, &ctx, "Name for I", "AMPS");
    press(&mut app, &ctx, "Take SPARE");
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
    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);
    let header = Footer::parse_file(&std::fs::read(&to).unwrap())
        .unwrap()
        .header;
    let derived: Vec<&str> = header.derived.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(derived, ["AMPS"]);

    in_sheet(&mut app, &ctx, "Shape again");
    settled(&mut app, &ctx, "the merge again");
    press(&mut app, &ctx, "Remove identify-swd.tickwave");
    settled(&mut app, &ctx, "the capture alone");
    assert_eq!(rows(&app), before);
}

/// Before a channel is added, the sheet draws it over the whole capture, with its greatest value over
/// its least: worked by hand from its sensor's. They stand while what is typed next is worked out, and
/// a name alone is nothing to work out.
#[test]
fn the_sheet_draws_what_it_comes_to() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = shaped(&dir.path().join("x.tickwave"));
    let (vi, _) = list(&mut app).channel_named("VI").unwrap();
    let ends = |app: &App, channel: usize| {
        let viewer = app.tab.capture.as_ref().unwrap().viewer();
        viewer.recording(|r| {
            let mut query = Query::new(0..r.length(), 1);
            query.channels = vec![channel];
            let answer = r.query(&query, &AtomicBool::new(false)).unwrap();
            let Drawn::Analog { fit, .. } = answer.channels[0] else {
                panic!("an analog channel");
            };
            fit.unwrap()
        })
    };
    let (least, greatest) = ends(&app, vi);
    sensor(&mut app, &ctx, "I");
    let says = reach(&mut app, &ctx);

    let gate = Gate::shut();
    crate::testing::hold_passes(&ctx, Some(Arc::clone(&gate)));
    typed(&mut app, &ctx, "Name", "AMPS");
    for _ in 0..40 {
        quiet(&mut app, &ctx);
    }
    let tried = || gate.reached.load(Relaxed);
    assert_eq!(tried(), 0, "a name alone");
    typed(&mut app, &ctx, "Its output", "10 mV");
    until(&mut app, &ctx, "the next begun", |_| tried() == 1);
    assert_eq!(reach(&mut app, &ctx), says, "as they were meanwhile");
    crate::testing::hold_passes(&ctx, None);
    gate.open();
    let more = |app: &mut App| {
        for _ in 0..600 {
            let now = reach(app, &ctx);
            if now != says {
                return now;
            }
        }
        panic!("the figures stay {says:?}");
    };
    let tenfold = more(&mut app);

    press(&mut app, &ctx, "Add the row");
    added(&mut app, &ctx);
    let (amps, _) = list(&mut app).channel_named("AMPS").unwrap();
    let viewer = app.tab.capture.as_ref().unwrap().viewer();
    let by_hand = [greatest, least].map(|v| (v - 0.003) / 0.01 * 0.001);
    let shown = by_hand.map(|v| viewer.valued(amps, v).unwrap().replace('\u{a0}', " "));
    assert_eq!(tenfold, shown);
    let milliamps = |said: &String| {
        let figures = said.strip_suffix(" mA").unwrap().replace('−', "-");
        figures.parse::<f64>().unwrap()
    };
    for (said, v) in says.iter().zip(by_hand) {
        let off = milliamps(said) - v * 100.0;
        assert!(off.abs() < 0.006, "{said} for {v} A over ten");
    }
}

/// An empty field that has to be filled gives an example of what to type, all of it in sight and in
/// another face than what is typed. One that can stay empty says what it counts as then.
#[test]
fn an_empty_field_isnt_taken_for_a_filled_one() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = shaped(&dir.path().join("x.tickwave"));
    // What stands in each of these fields, and its font: the last drawn there, over the plot.
    let stands = |app: &mut App, fields: [&str; 3]| {
        let nodes = nodes(app, &ctx);
        let out = frame(app, &ctx, vec![], false, None);
        let texts: Vec<_> = (out.shapes.iter())
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((t.visual_bounding_rect(), t.galley.clone())),
                _ => None,
            })
            .collect();
        out.drop_without_applying_deltas();
        fields.map(|label| {
            let field = node(&nodes, label).rect;
            let within = |(at, _): &&(egui::Rect, _)| field.contains(at.center());
            let (_, text) = texts.iter().rev().find(within).unwrap();
            assert!(!text.elided, "{} is cut", text.text());
            let font = text.job.sections[0].format.font_id.clone();
            (text.text().to_owned(), font)
        })
    };
    let says = |of: &[(String, egui::FontId); 3]| of.clone().map(|(says, _)| says);
    let by_shunt = ["Shunt, Ω", "Gain", "At no current, mV"];
    form(&mut app, &ctx);
    choose(&mut app, &ctx, "Sensor", "VI");
    let shunt = stands(&mut app, by_shunt);
    assert_eq!(says(&shunt), ["such as 0.5", "1", "0"]);
    typed(&mut app, &ctx, "Gain", "200");
    let filled = stands(&mut app, by_shunt);
    assert_eq!(says(&filled), ["such as 0.5", "200", "0"]);
    assert_ne!(filled[1].1, shunt[1].1);
    assert_ne!(filled[1].1, filled[0].1);
    press(&mut app, &ctx, BY_OUTPUT);
    quiet(&mut app, &ctx);
    let output = stands(&mut app, ["Its output", "is a reading of", "Output at 0"]);
    assert_eq!(says(&output), ["such as 100 mV", "such as 1 mA", "0 V"]);
}

/// What is missing has the focus and is said, and nothing is drawn of it. What is typed stays as the
/// sheet shuts, until the channel is added. A shunt times its gain is what its output stands for.
#[test]
fn a_current_goes_by_a_shunt_and_its_gain() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = shaped(&dir.path().join("x.tickwave"));
    let said = |app: &mut App, words: &str| {
        let nodes = quiet(app, &ctx);
        assert!(nodes.iter().any(|(l, _)| l == words), "{nodes:?}");
    };
    form(&mut app, &ctx);
    choose(&mut app, &ctx, "Sensor", "VI");
    press(&mut app, &ctx, "Add the row");
    said(&mut app, "Give the shunt's resistance, in Ω.");
    assert_eq!(focused(&mut app, &ctx).as_deref(), Some("Shunt, Ω"));
    typed(&mut app, &ctx, "Shunt, Ω", "0,5");
    enter_typed(&mut app, &ctx, "Gain", "0");
    said(&mut app, "The gain is a number over 0.");
    assert_eq!(focused(&mut app, &ctx).as_deref(), Some("Gain"));
    typed(&mut app, &ctx, "Gain", "200");
    typed(&mut app, &ctx, "At no current, mV", "3");

    press(&mut app, &ctx, "+ Row");
    let shut = quiet(&mut app, &ctx);
    let sheets = ["Worked out from others", "Add a row"];
    let open = shut.iter().find(|(l, _)| sheets.contains(&l.as_str()));
    assert_eq!(open, None, "pressed again");
    form(&mut app, &ctx);
    let nodes = nodes(&mut app, &ctx);
    assert_eq!(node(&nodes, "Gain").value, "200", "as it was typed");
    press(&mut app, &ctx, "Add the row");
    added(&mut app, &ctx);
    // By the name that stood in the field while none was typed.
    press_own(&mut app, &ctx, "I");
    said(&mut app, "from VI: 100 mV is 1 mA, 0 at 3 mV");
    press_own(&mut app, &ctx, "I");

    form(&mut app, &ctx);
    let nodes = self::nodes(&mut app, &ctx);
    assert_eq!(node(&nodes, "Gain").value, "", "added");
    press(&mut app, &ctx, BY_OUTPUT);
    quiet(&mut app, &ctx);
    press(&mut app, &ctx, "Add the row");
    said(
        &mut app,
        "Say what its output stands for, such as 100 mV for 1 mA.",
    );
    assert_eq!(focused(&mut app, &ctx).as_deref(), Some("Its output"));
}

/// A power takes a voltage and a current: where there is no current yet, its place has the way to work
/// one out, which comes back to the shunt.
#[test]
fn a_power_without_a_current_leads_to_one() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = shaped(&dir.path().join("x.tickwave"));
    form(&mut app, &ctx);
    press(&mut app, &ctx, "Power");
    press(&mut app, &ctx, "Add the row");
    let nodes = quiet(&mut app, &ctx);
    let says = "There's no channel for Current.";
    assert!(nodes.iter().any(|(l, _)| l == says), "{nodes:?}");
    let first = "Work one out first";
    assert_eq!(focused(&mut app, &ctx).as_deref(), Some(first));
    press(&mut app, &ctx, first);
    quiet(&mut app, &ctx);
    assert_eq!(focused(&mut app, &ctx).as_deref(), Some("Shunt, Ω"));
    let on = self::nodes(&mut app, &ctx);
    assert!(on.iter().any(|n| n.label == "Current" && n.on), "{on:?}");
}
