//! Undo of what Save makes of a capture and of a merge, and in a window of several tabs.

use escapement_tickwave_egui::Clock;
use escapement_tickwave_words::Marked;

use super::adding::showing;
use super::carrying::capture;
use super::converting::{data, settled};
use super::entries::{CTRL, WIDE, after, find, tapped};
use super::merging::merging;
use super::setup::{set_up, using};
use super::shaping::{node, nodes, place, press_own, tick, type_into, typing};
use super::*;
use crate::setup_stand::SetupStand;
use crate::testing::fixture;

const REDO: egui::Modifiers = CTRL.plus(egui::Modifiers::SHIFT);

/// What Undo names, and Redo.
pub(super) fn ways(app: &mut App) -> [Option<&'static str>; 2] {
    [false, true].map(|forth| capture(app).undoes(forth).map(Marked::english))
}

/// Undo by its key, or with `forth` Redo, until it's done.
#[track_caller]
pub(super) fn turn(app: &mut App, ctx: &Context, forth: bool) {
    assert!(capture(app).undoes(forth).is_some(), "there is one to turn");
    let before = ways(app);
    let with = if forth { REDO } else { CTRL };
    let key = tapped(egui::Key::Z, with);
    frame(app, ctx, key, false, None).drop_without_applying_deltas();
    let t = std::time::Instant::now();
    while ways(app) == before || capture(app).notes_busy() {
        assert!(t.elapsed() < crate::testing::HANGS, "{before:?} turned");
        quiet(app, ctx);
    }
    quiet(app, ctx);
}

/// What Save makes of it, and its rows in order.
pub(super) type Stands = (SetupStand, Vec<usize>);

pub(super) fn stands(app: &mut App) -> Stands {
    let capture = capture(app);
    let shaping = capture.stage.shaping().unwrap();
    (shaping.stand(), capture.rows())
}

type Does<'a> = &'a dyn Fn(&mut App, &Context);

/// Each of `steps` done, which Undo names as it says; then all of them taken back and made again, the
/// capture as it was at each.
fn go_back_and_forth(app: &mut App, ctx: &Context, steps: &[(&'static str, Does)]) {
    let mut were = vec![stands(app)];
    for (says, does) in steps {
        does(app, ctx);
        quiet(app, ctx);
        assert_eq!(ways(app), [Some(*says), None]);
        let now = stands(app);
        assert_ne!(were.last(), Some(&now), "{says}");
        were.push(now);
    }
    for (k, (says, _)) in steps.iter().enumerate().rev() {
        turn(app, ctx, false);
        assert_eq!(stands(app), were[k], "{says} undone");
        assert_eq!(ways(app)[1], Some(*says));
    }
    assert_eq!(ways(app)[0], None);
    for (k, (says, _)) in steps.iter().enumerate() {
        turn(app, ctx, true);
        assert_eq!(stands(app), were[k + 1], "{says} made again");
    }
    assert_eq!(ways(app)[1], None);
}

fn shaped(name: &str) -> (Context, App) {
    let ctx = desktop_context();
    let mut app = app(None);
    dropping(&mut app, &ctx, &[data().join("saleae").join(name)]);
    settled(&mut app, &ctx, name);
    (ctx, app)
}

fn value(app: &mut App, ctx: &Context, field: &str) -> String {
    node(&nodes(app, ctx), field).value.clone()
}

/// What is typed in a channel's fields, moved, trimmed, left out and put elsewhere is a step each.
#[test]
fn a_captures_channels_go_back_and_forth() {
    let (ctx, mut app) = shaped("swd50-cut");
    press_own(&mut app, &ctx, "analog_1");
    let [by, from] = ["Move analog_1 by", "Keep analog_1 from"].map(|f| value(&mut app, &ctx, f));
    go_back_and_forth(
        &mut app,
        &ctx,
        &[
            ("channel moved", &|app, ctx| {
                type_into(app, ctx, "Move analog_1 by", "-40")
            }),
            ("channel trimmed", &|app, ctx| {
                type_into(app, ctx, "Keep analog_1 from", "10 us");
                assert!(says(app, ctx, "Trimmed: analog_1"));
            }),
            ("channel renamed", &|app, ctx| {
                type_into(app, ctx, "Name for analog_0", "VTREF")
            }),
            ("unit changed", &|app, ctx| {
                type_into(app, ctx, "Unit for analog_0", "mV")
            }),
            ("row hidden", &|app, ctx| tick(app, ctx, &["VTREF"])),
            ("channel left out", &|app, ctx| {
                press(app, ctx, "Take digital_4_0")
            }),
        ],
    );
    for _ in 0..6 {
        turn(&mut app, &ctx, false);
    }
    // The fields have what the capture has.
    press_own(&mut app, &ctx, "analog_1");
    assert_eq!(value(&mut app, &ctx, "Move analog_1 by"), by);
    assert_eq!(value(&mut app, &ctx, "Keep analog_1 from"), from);
    assert_eq!(value(&mut app, &ctx, "Name for analog_0"), "");
}

pub(super) fn says(app: &mut App, ctx: &Context, words: &str) -> bool {
    quiet(app, ctx).iter().any(|(l, _)| l == words)
}

/// The name it's saved under, its title and how it's stored.
#[test]
fn how_a_capture_is_stored_goes_back_and_forth() {
    let (ctx, mut app) = shaped("identify-swd");
    let press_encoding = |app: &mut App, ctx: &Context| {
        press_name(app, ctx);
        press(app, ctx, "Encoding");
    };
    go_back_and_forth(
        &mut app,
        &ctx,
        &[
            ("recording renamed", &|app, ctx| {
                typing(app, ctx, "Save it as", "mine");
                press_name(app, ctx);
            }),
            ("title changed", &|app, ctx| {
                type_into(app, ctx, "Title", "A read");
                press_name(app, ctx);
            }),
            ("metadata changed", &|app, ctx| {
                press_encoding(app, ctx);
                let field =
                    |n: &crate::testing::Node| n.role == egui::accesskit::Role::MultilineTextInput;
                let at = place(app, ctx, field).expect("the metadata's field");
                // It takes a press once what folds it is open.
                let t = std::time::Instant::now();
                while !ctx.text_edit_focused() {
                    assert!(
                        t.elapsed() < crate::testing::HANGS,
                        "{at:?} takes the press"
                    );
                    click(app, ctx, at.center());
                }
                let typed = vec![egui::Event::Text("firmware = verge".into())];
                frame(app, ctx, typed, false, None).drop_without_applying_deltas();
                press_name(app, ctx);
            }),
        ],
    );
}

/// What is typed is one step as the reader leaves the field, whatever they leave it for, and the field
/// has the keys until then.
#[test]
fn a_field_left_for_another_change_is_a_step_of_its_own() {
    let (ctx, mut app) = shaped("swd50-cut");
    typing(&mut app, &ctx, "Name for analog_0", "VTR");
    let more = vec![egui::Event::Text("EF".into())];
    frame(&mut app, &ctx, more, false, None).drop_without_applying_deltas();
    assert_eq!(ways(&mut app), [None, None], "still typing");
    press(&mut app, &ctx, "Take digital_4_0");
    quiet(&mut app, &ctx);
    assert_eq!(ways(&mut app), [Some("channel left out"), None]);
    turn(&mut app, &ctx, false);
    assert_eq!(value(&mut app, &ctx, "Name for analog_0"), "VTREF");
    assert_eq!(ways(&mut app)[0], Some("channel renamed"));
    turn(&mut app, &ctx, false);
    assert_eq!(value(&mut app, &ctx, "Name for analog_0"), "");
    assert_eq!(ways(&mut app)[0], None);
}

/// A time typed is taken only as its field is left, by the same press.
#[test]
fn a_time_typed_is_a_step_apart_from_what_its_field_is_left_for() {
    let (ctx, mut app) = shaped("swd50-cut");
    press_own(&mut app, &ctx, "analog_1");
    let was = stands(&mut app);
    typing(&mut app, &ctx, "Move analog_1 by", "-40");
    press(&mut app, &ctx, "Take digital_4_0");
    quiet(&mut app, &ctx);
    assert_eq!(ways(&mut app), [Some("channel left out"), None]);
    turn(&mut app, &ctx, false);
    assert_eq!(ways(&mut app)[0], Some("channel moved"));
    turn(&mut app, &ctx, false);
    assert_eq!((stands(&mut app), ways(&mut app)[0]), (was, None));
}

/// The bar takes the focus as it's pressed, and the drag goes on from there.
#[test]
fn what_is_typed_before_a_drag_is_a_step_apart_from_it() {
    let (ctx, mut app) = shaped("swd50-cut");
    press_own(&mut app, &ctx, "analog_1");
    let unit =
        |n: &crate::testing::Node| n.role == egui::accesskit::Role::TextInput && n.label == "Unit";
    let at = place(&mut app, &ctx, unit).expect("its unit's field");
    click(&mut app, &ctx, at.center());
    let typed = vec![egui::Event::Text("k".into())];
    frame(&mut app, &ctx, typed, false, None).drop_without_applying_deltas();
    trim(&mut app, &ctx, "analog_1", |_| ());
    assert_eq!(ways(&mut app), [Some("channel trimmed"), None]);
    turn(&mut app, &ctx, false);
    assert_eq!(ways(&mut app)[0], Some("unit changed"));
}

/// Drags the start of what is kept of `channel`, `held` asked in each frame until it's let go.
fn trim(app: &mut App, ctx: &Context, channel: &str, held: impl Fn(&mut App)) {
    let bar = format!("Start of what is kept of {channel}");
    let from = node(&nodes(app, ctx), &bar).rect.center();
    let mut events = crate::testing::click(from);
    events.pop();
    let to = |x: f32| from + egui::vec2(x, 0.0);
    let moved = |x: f32| vec![egui::Event::PointerMoved(to(x))];
    events.extend([moved(30.0), moved(60.0), moved(90.0)]);
    for e in events {
        frame(app, ctx, e, false, None).drop_without_applying_deltas();
        held(app);
    }
    let up = egui::Event::PointerButton {
        pos: to(90.0),
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    };
    frame(app, ctx, vec![up], false, None).drop_without_applying_deltas();
}

/// A trim by its bar is one step from the press to the letting go.
#[test]
fn a_drag_is_one_step() {
    let (ctx, mut app) = shaped("swd50-cut");
    press_own(&mut app, &ctx, "digital_4_0");
    quiet(&mut app, &ctx);
    let was = stands(&mut app);
    trim(&mut app, &ctx, "digital_4_0", |app| {
        assert_eq!(ways(app), [None, None], "while it's held");
    });
    assert_ne!(stands(&mut app), was);
    assert_eq!(ways(&mut app), [Some("channel trimmed"), None]);
    turn(&mut app, &ctx, false);
    assert_eq!((stands(&mut app), ways(&mut app)[0]), (was.clone(), None));
}

/// The setup of another recording is one step, its names, rows and decoder.
#[test]
fn a_setup_taken_is_one_step() {
    let dir = tempfile::tempdir().unwrap();
    let last = dir.path().join("last.tickwave");
    set_up(&last, false);
    let (ctx, mut app) = shaped("identify-swd");
    let was = stands(&mut app);
    let decoders = |app: &mut App| capture(app).decoders();
    using(&mut app, &ctx, last);
    until(&mut app, &ctx, "its decoder", |app| {
        let capture = app.tab.capture.as_ref().unwrap();
        !capture.decoders().is_empty() && !capture.notes_busy()
    });
    let set = (stands(&mut app), decoders(&mut app));
    assert_eq!(ways(&mut app), [Some("names and decoders taken"), None]);
    turn(&mut app, &ctx, false);
    assert_eq!((stands(&mut app), decoders(&mut app)), (was, vec![]));
    assert_eq!(ways(&mut app)[0], None);
    turn(&mut app, &ctx, true);
    assert_eq!((stands(&mut app), decoders(&mut app)), set);
}

/// Has the decoders be `recipe`, run and in the notes, as something pressed does.
fn decoding(app: &mut App, ctx: &Context, recipe: &str) {
    let pressed = tapped(egui::Key::Escape, egui::Modifiers::NONE);
    frame(app, ctx, pressed, false, None).drop_without_applying_deltas();
    let run = escapement_tickwave_decode::recipe::Recipe::parse(recipe).unwrap();
    capture(app).decode_with(ctx, run);
    quiet(app, ctx);
    let op = escapement_tickwave_format::edit::Op::Decode {
        recipe: Some(recipe.to_owned()),
        tables: None,
    };
    super::carrying::edit(app, ctx, op);
    quiet(app, ctx);
}

/// identify-swd's capture with a decoder "own" on it, which is hidden.
fn with_one_hidden() -> (Context, App) {
    let (ctx, mut app) = shaped("identify-swd");
    let own = "[[decode]]\nid = \"own\"\ndecoder = \"swd\"\nversion = 1\n\
               inputs = { SWCLK = \"digital_3_0\", SWDIO = \"digital_3_1\" }\n";
    decoding(&mut app, &ctx, own);
    press(&mut app, &ctx, "SWD");
    press(&mut app, &ctx, "Hide it");
    assert_eq!(decoders_hidden(&mut app), hid(true, "own"));
    (ctx, app)
}

fn hid(is: bool, id: &str) -> Vec<(bool, String)> {
    vec![(is, id.to_owned())]
}

/// Whether each decoder is hidden, with its id.
fn decoders_hidden(app: &mut App) -> Vec<(bool, String)> {
    let capture = capture(app);
    let hides = capture.decoding().unwrap().1.hidden();
    let of = |id: String| (hides.contains(&id), id);
    capture.decoders().into_iter().map(of).collect()
}

/// A decoder that the reader hid before is hidden again once a setup's one, taken in its place, is undone.
#[test]
fn a_setup_undone_leaves_a_decoder_hidden() {
    let dir = tempfile::tempdir().unwrap();
    let last = dir.path().join("last.tickwave");
    set_up(&last, false);
    let (ctx, mut app) = with_one_hidden();
    using(&mut app, &ctx, last);
    until(&mut app, &ctx, "its decoder", |app| {
        let capture = app.tab.capture.as_ref().unwrap();
        capture.undoes(false).map(Marked::english) == Some("names and decoders taken")
            && !capture.notes_busy()
    });
    assert_eq!(decoders_hidden(&mut app), hid(false, "swd"));
    for _ in 0..2 {
        turn(&mut app, &ctx, false);
        assert_eq!(decoders_hidden(&mut app), hid(true, "own"));
        turn(&mut app, &ctx, true);
        assert_eq!(decoders_hidden(&mut app), hid(false, "swd"));
    }
    turn(&mut app, &ctx, false);
    turn(&mut app, &ctx, false);
    assert_eq!(decoders_hidden(&mut app), hid(false, "own"));
}

/// One that goes while it's hidden brings no row back, and Undo has it hidden still.
#[test]
fn a_hidden_decoder_taken_off_is_one_step() {
    let (ctx, mut app) = with_one_hidden();
    decoding(&mut app, &ctx, "");
    assert_eq!(capture(&mut app).decoders(), [""; 0]);
    assert_eq!(ways(&mut app), [Some("decoder taken off"), None]);
    turn(&mut app, &ctx, false);
    assert_eq!(decoders_hidden(&mut app), hid(true, "own"));
    assert_eq!(ways(&mut app)[0], Some("row hidden"));
}

fn clock(app: &mut App) -> Option<Clock> {
    let shaping = capture(app).stage.shaping().unwrap();
    shaping.shape.clock(1).cloned()
}

/// A merge's recording aligned, held and stretched is a step each, which the merge made again for the
/// stretch keeps; and so is it made again as each is undone.
#[test]
fn a_merges_steps_outlast_the_merge_made_again() {
    let ctx = desktop_context();
    let (_dir, mut app) = merging(&ctx);
    super::merging::typed(&mut app, &ctx, "Align energy.tickwave by", "1ms");
    assert_eq!(ways(&mut app), [Some("recording moved"), None]);
    let aligned = stands(&mut app);
    press(&mut app, &ctx, "Hold energy.tickwave where it is");
    quiet(&mut app, &ctx);
    assert_eq!(ways(&mut app)[0], Some("recording held"));
    let held = clock(&mut app).unwrap();
    super::clocks::drag_band(&mut app, &ctx, 0.9, 40.0);
    settled(&mut app, &ctx, "the merge made again");
    let stretched = clock(&mut app).unwrap();
    assert_ne!(stretched.stretch, held.stretch);
    assert_eq!(ways(&mut app)[0], Some("recording stretched"));

    turn(&mut app, &ctx, false);
    settled(&mut app, &ctx, "the merge as it was");
    assert_eq!(clock(&mut app), Some(held));
    assert_eq!(
        ways(&mut app),
        [Some("recording held"), Some("recording stretched")]
    );
    turn(&mut app, &ctx, true);
    settled(&mut app, &ctx, "the merge stretched again");
    assert_eq!(clock(&mut app), Some(stretched));
    turn(&mut app, &ctx, false);
    settled(&mut app, &ctx, "the merge as it was");
    turn(&mut app, &ctx, false);
    assert_eq!(stands(&mut app), aligned);
    turn(&mut app, &ctx, false);
    assert_eq!(stands(&mut app).0.heads[1].align, 0);
    assert_eq!(ways(&mut app)[0], None);
    assert_eq!(app.tab.error, None);
}

/// The decoders that a merge begins with are the recording's it began with, and no step.
#[test]
fn a_merge_begins_with_nothing_to_undo() {
    let ctx = desktop_context();
    let dir = copies(&[("energy.tickwave", "energy.tickwave")]);
    let decoded = dir.path().join("decoded.tickwave");
    std::fs::copy(fixture("identify-swd.tickwave"), &decoded).unwrap();
    let mut app = showing(&ctx, &decoded);
    let swd = "[[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\n\
               inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n";
    let recipe = escapement_tickwave_decode::recipe::Recipe::parse(swd).unwrap();
    capture(&mut app).decode_with(&ctx, recipe);
    quiet(&mut app, &ctx);
    let energy = dir.path().join("energy.tickwave");
    app.tab.add(&mut app.shared, &ctx, vec![energy], None);
    settled(&mut app, &ctx, "the merge");
    assert_eq!(capture(&mut app).decoders().len(), 1);
    assert_eq!(ways(&mut app), [None, None]);
    press(&mut app, &ctx, "SWD");
    press(&mut app, &ctx, "Take it off");
    until(&mut app, &ctx, "it off", |app| {
        app.tab.capture.as_ref().unwrap().undoes(false).is_some()
    });
    assert_eq!(ways(&mut app)[0], Some("decoder taken off"));
    turn(&mut app, &ctx, false);
    assert_eq!(capture(&mut app).decoders().len(), 1);
    assert_eq!(ways(&mut app)[0], None);
}

/// Each tab has its own steps, and the keys are the one's in front.
#[test]
fn each_tab_has_its_own_steps() {
    let (ctx, mut app) = super::tabs::window(&["identify-swd.tickwave", "phased.tickwave"]);
    let every = capture(&mut app).rows();
    let first = channels(&mut app)[0].clone();
    tick(&mut app, &ctx, &[&first]);
    quiet(&mut app, &ctx);
    assert_eq!(ways(&mut app), [Some("row hidden"), None]);
    app.tabs_do(&ctx, crate::tabs::Do::Show(0));
    assert_eq!(ways(&mut app), [None, None]);
    after(&mut app, &ctx, WIDE, vec![tapped(egui::Key::Z, CTRL)]);
    app.tabs_do(&ctx, crate::tabs::Do::Show(1));
    assert_eq!(ways(&mut app), [Some("row hidden"), None]);
    turn(&mut app, &ctx, false);
    assert_eq!(capture(&mut app).rows(), every);
}

fn channels(app: &mut App) -> Vec<String> {
    (capture(app).viewer()).recording(|r| r.channels().iter().map(|c| c.name.clone()).collect())
}

/// Closing the window asks while an undo is on its way into the notes.
#[test]
fn closing_asks_while_an_undo_is_under_way() {
    let stays = egui::ViewportCommand::CancelClose;
    let (_dir, ctx, mut app) = shown(true);
    turn(&mut app, &ctx, false);
    let close = |app: &mut App| commands(frame(app, &ctx, vec![], true, None));
    assert!(!close(&mut app).contains(&stays), "nothing to save");
    let held = crate::testing::hold(capture(&mut app).viewer());
    let key = tapped(egui::Key::Z, REDO);
    frame(&mut app, &ctx, key, false, None).drop_without_applying_deltas();
    assert!(close(&mut app).contains(&stays));
    drop(held);
}

/// While Save writes a capture, its name's sheet has Undo off, and the keys do nothing. The recording
/// made of it begins anew, and Shape again has the capture's steps.
#[test]
fn a_save_under_way_takes_no_undo() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("saved.tickwave");
    let (ctx, mut app) = super::carrying::shaped(&data().join("saleae/identify-swd"), &to);
    type_into(&mut app, &ctx, "Name for digital_3_0", "SWCLK");
    let named = stands(&mut app);
    let gate = crate::testing::Gate::shut();
    crate::testing::hold_passes(&ctx, Some(Arc::clone(&gate)));
    press(&mut app, &ctx, "Save");
    until(&mut app, &ctx, "the save", |app| {
        app.tab.capture.as_ref().unwrap().saving()
    });
    let key = tapped(egui::Key::Z, CTRL);
    frame(&mut app, &ctx, key, false, None).drop_without_applying_deltas();
    let sheet = super::entries::dropped(&mut app, &ctx, SIZE);
    let undo = find(&sheet, "Undo");
    assert!(
        undo.off && undo.label.contains("channel renamed"),
        "{undo:?}"
    );
    assert_eq!(stands(&mut app), named);
    gate.open();
    super::carrying::saved(&mut app, &ctx);
    assert_eq!(ways(&mut app), [None, None]);
    in_sheet(&mut app, &ctx, "Shape again");
    quiet(&mut app, &ctx);
    assert_eq!(ways(&mut app), [Some("channel renamed"), None]);
    turn(&mut app, &ctx, false);
    assert_eq!(value(&mut app, &ctx, "Name for digital_3_0"), "");
}
