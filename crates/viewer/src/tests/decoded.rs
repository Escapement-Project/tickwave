//! What was decoded, taken along in a recording that is saved or sent: its tick on Send's sheet and in
//! Save's menu, what that says, and what a window does while a Save waits for it.

use std::path::Path;
use std::sync::atomic::Ordering;

use egui::Key;
use egui::accesskit::Role;
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_format::auxiliary::placed;

use super::adding::showing;
use super::carrying::{edit, note};
use super::entries::{CTRL, WIDE, after, capture_of, find, tapped};
use super::following::Window;
use super::sending::{DECODED, SAVE, SEND, SWD, click_at, lines, pressed, sent, with};
use super::*;
use crate::annotation_bundle::{footer, read};
use crate::testing::{Gate, Node, fixture, generated, hold_passes, set_save_to};

const TICK: &str = "What was decoded too";
const MORE: &str = "More ways to save";
const NOTES: &str = "Save the notes and decoders on their own";
/// With a decoder in it, and what `tickwave decode --record` makes of that.
const BUNDLED: &str = "decoding.bundle.tickwave";
const RECORDED: &str = "decoding.record.tickwave";

/// The record that the recording at `path` has.
fn record(path: &Path) -> Option<Vec<u8>> {
    let bytes = std::fs::read(path).unwrap();
    let footer = footer(&bytes).unwrap();
    let found = placed(&footer, |at, len| read(&bytes, at, len)).unwrap();
    found.map(|found| found.unwrap().1)
}

/// The line under the tick, which is the next thing there.
fn under(nodes: &[Node]) -> &str {
    let at = nodes.iter().position(|n| n.label == TICK).expect("a tick");
    let line = nodes[at + 1..].iter().find(|n| n.role == Role::Label);
    &line.expect("its line").value
}

fn idle(app: &App) -> bool {
    let capture = capture_of(app);
    !capture.saving() && capture.document().is_some_and(|d| d.idle())
}

/// Frames until the line under the tick says `words`.
fn comes_under(app: &mut App, ctx: &Context, words: &str) -> Vec<Node> {
    until(app, ctx, words, |app| {
        let too = capture_of(app).decoded_too();
        too.is_some_and(|too| too.says.starts_with(words))
    });
    after(app, ctx, WIDE, vec![])
}

/// Off at first, with nothing said and nothing decoded. Ticked on Send's sheet, the recording is
/// decoded and what that adds is said, and nothing there moves for it. The file saved has the bytes
/// that the command writes, and none once the tick is off again.
#[test]
fn the_file_sent_has_it_where_that_is_ticked() {
    if !generated(BUNDLED) || !generated(RECORDED) {
        return;
    }
    let dir = copies(&[(BUNDLED, "wire.tickwave")]);
    let ctx = desktop_context();
    let gate = std::sync::Arc::new(Gate::default());
    hold_passes(&ctx, Some(gate.clone()));
    let mut app = showing(&ctx, &dir.path().join("wire.tickwave"));
    let nodes = sent(&mut app, &ctx);
    let tick = find(&nodes, TICK);
    assert!(!tick.on && tick.says.contains("decoding done"), "{tick:?}");
    assert_eq!(under(&nodes), "");
    assert_eq!(gate.arrived.load(Ordering::Relaxed), 0, "nobody asked");
    let places = |nodes: &[Node]| -> Vec<egui::Rect> {
        let pressed = [Role::Dialog, Role::Button, Role::CheckBox];
        let pressed = nodes.iter().filter(|n| pressed.contains(&n.role));
        pressed.map(|n| n.rect).collect()
    };
    let before = places(&nodes);

    let expect = record(&fixture(RECORDED)).unwrap();
    click_at(&mut app, &ctx, tick);
    let nodes = comes_under(&mut app, &ctx, "Adds");
    assert!(find(&nodes, TICK).on);
    assert_eq!(under(&nodes), format!("Adds {} bytes", expect.len()));
    assert_eq!(places(&nodes), before);
    let save = |app: &mut App, name: &str| {
        let to = dir.path().join(name);
        set_save_to(&ctx, to.clone());
        pressed(app, &ctx, SAVE);
        run_until(app, &ctx, WIDE, "the copy", idle);
        assert_eq!(capture_of(app).failure(), None);
        record(&to)
    };
    assert!(save(&mut app, "with.tickwave") == Some(expect));
    assert_eq!(gate.arrived.load(Ordering::Relaxed), 1, "decoded once");

    let nodes = sent(&mut app, &ctx);
    let nodes = click_at(&mut app, &ctx, find(&nodes, TICK));
    assert!(!find(&nodes, TICK).on);
    assert_eq!(under(&nodes), "");
    assert!(save(&mut app, "without.tickwave").is_none());
}

/// A window on a recording with a decoder in its own file, in a folder of its own, a note added to it.
fn noted() -> (tempfile::TempDir, Context, App) {
    let dir = tempfile::tempdir().unwrap();
    let plain = with(dir.path(), DECODED);
    let ctx = desktop_context();
    let mut app = showing(&ctx, &plain);
    let to = dir.path().join("wire.tickwave");
    set_save_to(&ctx, to.clone());
    sent(&mut app, &ctx);
    pressed(&mut app, &ctx, SAVE);
    run_until(&mut app, &ctx, WIDE, "the copy", idle);
    let mut app = showing(&ctx, &to);
    edit(&mut app, &ctx, note(0, "mine", (100, 200), &[]));
    after(&mut app, &ctx, WIDE, vec![]);
    (dir, ctx, app)
}

/// Save's menu has the same tick, which leaves it open; and Save itself has it go into the recording,
/// where the tick is on from then.
#[test]
fn save_takes_it_into_the_recording() {
    let (dir, ctx, mut app) = noted();
    let to = dir.path().join("wire.tickwave");
    assert!(record(&to).is_none());
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    let nodes = click_at(&mut app, &ctx, find(&nodes, MORE));
    click_at(&mut app, &ctx, find(&nodes, TICK));
    let nodes = comes_under(&mut app, &ctx, "Adds");
    let adds = under(&nodes).to_owned();
    find(&nodes, NOTES);
    let menu = nodes.iter().filter(|n| n.role == Role::Button);
    let wide = menu.map(|n| n.rect.right()).fold(0.0, f32::max);
    assert!(wide <= WIDE.x, "in the window");

    after(&mut app, &ctx, WIDE, vec![tapped(Key::S, CTRL)]);
    run_until(&mut app, &ctx, WIDE, "the save", |app| {
        idle(app) && !capture_of(app).unsaved()
    });
    assert_eq!(capture_of(&app).failure(), None);
    let had = record(&to).expect("in the recording");
    assert_eq!(adds, format!("Adds {} bytes", had.len()));

    let mut again = showing(&ctx, &to);
    let nodes = sent(&mut again, &ctx);
    assert!(find(&nodes, TICK).on, "as it came");
    assert_eq!(under(&nodes), adds);
}

/// A Save that waits for the decode says so, with a way to call it off, which leaves the notes unsaved
/// and the tick on.
#[test]
fn a_save_that_waits_for_it_can_be_called_off() {
    let (dir, ctx, mut app) = noted();
    let to = dir.path().join("wire.tickwave");
    let before = std::fs::read(&to).unwrap();
    let gate = Gate::shut();
    hold_passes(&ctx, Some(gate.clone()));
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    let nodes = click_at(&mut app, &ctx, find(&nodes, MORE));
    let nodes = click_at(&mut app, &ctx, find(&nodes, TICK));
    assert_eq!(under(&nodes), "Decoding");
    assert!(!nodes.iter().any(|n| n.label == "Cancel"), "nothing waits");

    after(&mut app, &ctx, WIDE, vec![tapped(Key::S, CTRL)]);
    comes(&mut app, &ctx, "Cancel");
    press(&mut app, &ctx, "Cancel");
    run_until(&mut app, &ctx, WIDE, "none of it", idle);
    let capture = capture_of(&app);
    assert!(capture.unsaved() && capture.failure().is_none());
    assert!(capture.decoded_too().unwrap().on);
    gate.open();
    after(&mut app, &ctx, WIDE, vec![]);
    assert!(std::fs::read(&to).unwrap() == before);
}

/// There is no tick where nothing decodes, nor in a recording that is still being written, which has it
/// once that is finished.
#[test]
fn it_is_offered_where_a_whole_recording_decodes() {
    let ctx = desktop_context();
    let mut app = showing(&ctx, &fixture(SWD));
    let nodes = sent(&mut app, &ctx);
    assert!(!nodes.iter().any(|n| n.label == TICK), "no decoder");

    let mut window = Window::new();
    let ctx = window.ctx.clone();
    let uart = Recipe::parse(super::following::UART).unwrap();
    let capture = window.app.tab.capture.as_mut().unwrap();
    capture.decode_with(&ctx, uart);
    let (nodes, _) = pressed(&mut window.app, &ctx, SEND);
    assert!(!nodes.iter().any(|n| n.label == TICK), "being written");
    window.finish();
    until(&mut window.app, &ctx, "the tick", |app| {
        capture_of(app).decoded_too().is_some()
    });
    let nodes = after(&mut window.app, &ctx, WIDE, vec![]);
    assert!(nodes.iter().any(|n| n.label == TICK), "{:?}", lines(&nodes));
}
