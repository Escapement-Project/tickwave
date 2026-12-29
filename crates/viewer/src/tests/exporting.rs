//! File → Export as VCD or sigrok…: its form writes the channels shown and the time chosen as the import crate
//! writes them, says what the file lacks, and leaves nothing behind where it is stopped or fails.
//! The tests write where `testing::set_save_to` says, under the name the form offers.

use std::ops::{ControlFlow, Range};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use escapement_tickwave_import::{export_sr, export_vcd, saleae::SampleRate};

use super::adding::showing;
use super::converting::{data, settled};
use super::merging::merging;
use super::saving::names;
use super::shaping::key;
use super::*;
use crate::testing::{Gate, HANGS, Node, fixture_bytes, nodes_of, set_save_to};

const SR: &str = "sigrok session (.sr)";

/// A copy of the fixture `name` shown, and the folder it is in, which exports go to.
fn opened(name: &str) -> (tempfile::TempDir, Context, App) {
    let dir = copies(&[(name, name)]);
    let ctx = desktop_context();
    let app = showing(&ctx, &dir.path().join(name));
    set_save_to(&ctx, dir.path().join("asked"));
    (dir, ctx, app)
}

fn capture(app: &mut App) -> &mut Capture {
    app.tab.capture.as_mut().unwrap()
}

/// Every node, and the label of the one with the focus.
fn drawn(app: &mut App, ctx: &Context) -> (Vec<Node>, String) {
    let out = frame(app, ctx, vec![], false, None);
    let update = out.platform_output.accesskit_update.as_ref().unwrap();
    let focused = (update.nodes.iter())
        .find(|(id, _)| *id == update.focus)
        .and_then(|(_, n)| n.label().map(str::to_owned));
    let nodes = nodes_of(&out);
    out.drop_without_applying_deltas();
    (nodes, focused.unwrap_or_default())
}

/// The control labelled `label`, not the words beside it.
fn node<'a>(nodes: &'a [Node], label: &str) -> &'a Node {
    (nodes.iter())
        .find(|n| n.label == label && n.role != egui::accesskit::Role::Label)
        .unwrap_or_else(|| panic!("no {label}"))
}

fn says(nodes: &[Node], words: &str) -> bool {
    nodes.iter().any(|n| n.label == words || n.value == words)
}

fn open_form(app: &mut App, ctx: &Context) {
    press(app, ctx, "File");
    press(app, ctx, "Export as VCD or sigrok…");
    quiet(app, ctx);
    assert!(app.tab.exporting(), "the form");
}

fn choose(app: &mut App, ctx: &Context, field: &str, choice: &str) {
    let at = node(&drawn(app, ctx).0, field).rect.center();
    click(app, ctx, at);
    press(app, ctx, choice);
    quiet(app, ctx);
}

/// `rate` typed into the empty field, and Enter.
fn enter_rate(app: &mut App, ctx: &Context, rate: &str) {
    let at = node(&drawn(app, ctx).0, "Sample rate").rect.center();
    click(app, ctx, at);
    for event in [egui::Event::Text(rate.into()), key(egui::Key::Enter)] {
        frame(app, ctx, vec![event], false, None).drop_without_applying_deltas();
    }
}

/// What the form says once it has: the live lines under its buttons, from the top. The toolbar's
/// are above them and the readout's in the window's lower half.
fn answer(app: &mut App, ctx: &Context) -> Vec<String> {
    let buttons = f64::from(node(&drawn(app, ctx).0, "Export").rect.max.y);
    let under = buttons..f64::from(SIZE.y / 2.0);
    let started = Instant::now();
    loop {
        let out = frame(app, ctx, vec![], false, None);
        let update = out.platform_output.accesskit_update.as_ref().unwrap();
        let mut said: Vec<(f64, String)> = (update.nodes.iter())
            .filter(|(_, n)| n.live() == Some(egui::accesskit::Live::Polite))
            .filter_map(|(_, n)| Some((n.bounds()?.y0, n.value()?.to_owned())))
            .filter(|(top, _)| under.contains(top))
            .collect();
        out.drop_without_applying_deltas();
        if !said.is_empty() {
            said.sort_by(|a, b| a.0.total_cmp(&b.0));
            return said.into_iter().map(|(_, words)| words).collect();
        }
        assert!(started.elapsed() < HANGS, "no answer");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn export(app: &mut App, ctx: &Context) -> Vec<String> {
    press(app, ctx, "Export");
    answer(app, ctx)
}

fn vcd(name: &str, channels: &[&str], window: Option<Range<i64>>) -> Vec<u8> {
    let channels: Vec<String> = channels.iter().map(|&c| c.to_owned()).collect();
    let (mut out, go) = (vec![], &mut |_, _| ControlFlow::Continue(()));
    export_vcd::write(&fixture_bytes(name), &channels, window, &mut out, go).unwrap();
    out
}

fn sr(name: &str, channels: &[&str], window: Option<Range<i64>>, rate: Option<&str>) -> Vec<u8> {
    let channels: Vec<String> = channels.iter().map(|&c| c.to_owned()).collect();
    let rate: Option<SampleRate> = rate.map(|r| r.parse().unwrap());
    let (mut out, go) = (vec![], &mut |_, _| ControlFlow::Continue(()));
    export_sr::write(&fixture_bytes(name), &channels, window, rate, &mut out, go).unwrap();
    out
}

/// Export pressed with the worker held at its first word of progress.
fn held(app: &mut App, ctx: &Context) -> Arc<Gate> {
    let gate = Gate::shut();
    crate::testing::hold_passes(ctx, Some(Arc::clone(&gate)));
    press(app, ctx, "Export");
    until(app, ctx, "the export under way", |_| {
        gate.reached.load(Ordering::Relaxed) > 0
    });
    gate
}

/// Waits for `dir` to hold only `left`.
fn left(dir: &Path, left: &[&str]) {
    let started = Instant::now();
    while names(dir) != left {
        assert!(started.elapsed() < HANGS, "{:?}", names(dir));
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Each format and time writes its own file, and the form says what the file lacks. It opens on the
/// stretch from A to B where there is one, else on the whole recording. Only a session file has a
/// rate.
#[test]
fn each_choice_writes_its_file() {
    let (dir, ctx, mut app) = opened("energy.tickwave");
    let all = ["V", "I", "range", "under_range", "DIO0", "P"];
    let read = |name: &str| std::fs::read(dir.path().join(name)).unwrap();
    capture(&mut app).set_window(100_000..200_000);

    open_form(&mut app, &ctx);
    let (nodes, focused) = drawn(&mut app, &ctx);
    assert_eq!(focused, "Format");
    assert_eq!(node(&nodes, "Format").value, "VCD");
    assert_eq!(node(&nodes, "Time").value, "The whole recording");
    assert!(node(&nodes, "Sample rate").off, "a VCD has no rate");
    let said = export(&mut app, &ctx);
    assert!(said[0].starts_with("Saved energy.vcd, "), "{said:?}");
    let lost = "Left out P: it is worked out from I and V, not recorded";
    assert_eq!(said[1], lost);
    assert!(read("energy.vcd") == vcd("energy.tickwave", &all, None));

    choose(&mut app, &ctx, "Time", "What's on screen");
    export(&mut app, &ctx);
    let screen = Some(100_000..200_000);
    assert!(read("energy.vcd") == vcd("energy.tickwave", &all, screen.clone()));

    choose(&mut app, &ctx, "Format", SR);
    assert!(!node(&drawn(&mut app, &ctx).0, "Sample rate").off);
    let said = export(&mut app, &ctx);
    assert!(said[0].starts_with("Saved energy.sr, "), "{said:?}");
    assert!(read("energy.sr") == sr("energy.tickwave", &all, screen, None));

    press(&mut app, &ctx, "Close");
    quiet(&mut app, &ctx);
    capture(&mut app).place_cursors([300_001, 500_002]);
    open_form(&mut app, &ctx);
    let (nodes, _) = drawn(&mut app, &ctx);
    assert_eq!(node(&nodes, "Time").value, "A to B");
    choose(&mut app, &ctx, "Format", SR);
    enter_rate(&mut app, &ctx, "12.5k");
    answer(&mut app, &ctx);
    let selected = Some(300_001..500_002);
    assert!(read("energy.sr") == sr("energy.tickwave", &all, selected, Some("12.5k")));
}

/// The channels shown go in the order shown, and the hidden are counted.
#[test]
fn the_channels_shown_are_written_in_their_order() {
    let dir = copies(&[("energy.tickwave", "energy.tickwave")]);
    let sidecar = r#"format = "tickwave-annotations/1"
recording_id = "blake3:d9a38a24d16a4cdb984ed2a901f89973b02a8c44d80cf3a5deed33b489148326"
[view]
channels = ["DIO0", "V", "I"]
"#;
    std::fs::write(dir.path().join("energy.annotations.toml"), sidecar).unwrap();
    let ctx = desktop_context();
    let mut app = showing(&ctx, &dir.path().join("energy.tickwave"));
    set_save_to(&ctx, dir.path().join("asked"));
    open_form(&mut app, &ctx);
    let hidden = "3 hidden channels are left out";
    assert!(says(&drawn(&mut app, &ctx).0, hidden));
    let said = export(&mut app, &ctx);
    assert!(!said.iter().any(|l| l.starts_with("left out")), "{said:?}");
    let shown = vcd("energy.tickwave", &["DIO0", "V", "I"], None);
    assert!(std::fs::read(dir.path().join("energy.vcd")).unwrap() == shown);
}

/// A capture and a merge that no file holds yet have the entry off, and it says why.
#[test]
fn what_no_file_holds_yet_is_saved_first() {
    let ctx = desktop_context();
    let mut shaped = app(None);
    dropping(&mut shaped, &ctx, &[data().join("saleae/swd50-cut")]);
    settled(&mut shaped, &ctx, "the conversion");
    let other = desktop_context();
    let (_dir, merge) = merging(&other);
    for (ctx, mut app) in [(ctx, shaped), (other, merge)] {
        press(&mut app, &ctx, "File");
        let (nodes, _) = drawn(&mut app, &ctx);
        let entry = node(&nodes, "Export as VCD or sigrok…");
        assert!(entry.off);
        let hover = vec![egui::Event::PointerMoved(entry.rect.center())];
        frame(&mut app, &ctx, hover, false, None).drop_without_applying_deltas();
        let said = (0..120).any(|_| says(&drawn(&mut app, &ctx).0, "Save it as a recording first"));
        assert!(said, "why it is off");
    }
}

/// Cancel stops an export, which leaves no file and the form as it was; its controls wait meanwhile
/// and its buttons stay in place. Escape stops one and closes the form, and the focus goes back to
/// the menu.
#[test]
fn a_stopped_export_leaves_no_file() {
    let (dir, ctx, mut app) = opened("energy.tickwave");
    open_form(&mut app, &ctx);
    choose(&mut app, &ctx, "Format", SR);
    let (before, _) = drawn(&mut app, &ctx);
    let gate = held(&mut app, &ctx);
    quiet(&mut app, &ctx);
    let (during, focused) = drawn(&mut app, &ctx);
    assert!(says(&during, "Writing"), "the bar");
    assert_eq!(focused, "Cancel");
    for control in ["Format", "Time", "Sample rate", "Export"] {
        assert!(node(&during, control).off, "{control}");
    }
    for button in ["Cancel", "Export"] {
        let (was, is) = (node(&before, button).rect, node(&during, button).rect);
        assert_eq!(was, is, "{button} stays");
    }
    assert_eq!(names(dir.path()).len(), 2, "its partial file");
    press(&mut app, &ctx, "Cancel");
    gate.open();
    left(dir.path(), &["energy.tickwave"]);
    let (after, _) = drawn(&mut app, &ctx);
    assert!(!says(&after, "Writing"));
    assert_eq!(node(&after, "Format").value, SR);

    let gate = held(&mut app, &ctx);
    let escape = vec![key(egui::Key::Escape)];
    frame(&mut app, &ctx, escape, false, None).drop_without_applying_deltas();
    gate.open();
    left(dir.path(), &["energy.tickwave"]);
    until(&mut app, &ctx, "the form closed", |app| {
        !app.tab.exporting()
    });
    quiet(&mut app, &ctx);
    assert_eq!(drawn(&mut app, &ctx).1, "File");
}

/// The window closing part way through waits for the export to take its partial file away.
#[test]
fn closing_the_window_leaves_no_partial_file() {
    let (dir, ctx, mut app) = opened("energy.tickwave");
    open_form(&mut app, &ctx);
    let gate = held(&mut app, &ctx);
    assert_eq!(names(dir.path()).len(), 2, "its partial file");
    let opening = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        gate.open();
    });
    drop(app);
    assert_eq!(names(dir.path()), ["energy.tickwave"]);
    opening.join().unwrap();
}

/// A rate that reads as none, and the recording's own file, are refused in the form, which can then
/// be put right.
#[cfg(unix)]
#[test]
fn a_refusal_says_why_and_writes_nothing() {
    let (dir, ctx, mut app) = opened("energy.tickwave");
    open_form(&mut app, &ctx);
    choose(&mut app, &ctx, "Format", SR);
    enter_rate(&mut app, &ctx, "50x");
    quiet(&mut app, &ctx);
    let why = "Not done: expected a rate in hertz, such as 50000000, 50M or 12.5M; got \"50x\"";
    let (nodes, focused) = drawn(&mut app, &ctx);
    assert!(says(&nodes, why), "Enter exports");
    assert_eq!(focused, "Export");
    assert_eq!(names(dir.path()), ["energy.tickwave"]);

    // The rate is a session file's.
    choose(&mut app, &ctx, "Format", "VCD");
    let own = dir.path().join("energy.tickwave");
    std::fs::hard_link(&own, dir.path().join("energy.vcd")).unwrap();
    let said = export(&mut app, &ctx);
    let why = "Not done: the recording is read from energy.vcd. Choose another file";
    assert_eq!(said, [why]);
    assert!(std::fs::read(&own).unwrap() == fixture_bytes("energy.tickwave"));
    std::fs::remove_file(dir.path().join("energy.vcd")).unwrap();
    assert!(export(&mut app, &ctx)[0].starts_with("Saved "));
}

/// A session file too large at the exact rate puts one that would do in the field, and Export then
/// writes at that one.
#[test]
fn too_large_at_the_exact_rate_offers_a_lower_one() {
    let (dir, ctx, mut app) = opened("burst.tickwave");
    open_form(&mut app, &ctx);
    choose(&mut app, &ctx, "Format", SR);
    let said = export(&mut app, &ctx);
    let why = "Not done: it takes 1 GHz to have a sample at every edge, and that is 3600.0 GB of \
               samples. Give a lower sample rate, such as 1M";
    assert_eq!(said, [why]);
    let (nodes, _) = drawn(&mut app, &ctx);
    assert_eq!(node(&nodes, "Sample rate").value, "1M");
    assert_eq!(names(dir.path()), ["burst.tickwave"]);
    let gate = held(&mut app, &ctx);
    press(&mut app, &ctx, "Cancel");
    gate.open();
    left(dir.path(), &["burst.tickwave"]);
}

/// A recording that can't be read through any more is no export, however much was written.
#[test]
fn a_recording_cut_off_part_way_writes_nothing() {
    let (dir, ctx, mut app) = opened("energy.tickwave");
    open_form(&mut app, &ctx);
    let gate = held(&mut app, &ctx);
    let recording = dir.path().join("energy.tickwave");
    let recording = std::fs::File::options()
        .write(true)
        .open(recording)
        .unwrap();
    recording.set_len(100).unwrap();
    gate.open();
    let said = answer(&mut app, &ctx);
    assert!(
        said[0].starts_with("Not done: energy.tickwave: "),
        "{said:?}"
    );
    assert_eq!(names(dir.path()), ["energy.tickwave"]);
}

/// Another recording on its way there when the form opens is shown once it closes, and none dropped on it
/// opens: what is exported is what is shown.
#[test]
fn the_recording_stays_while_its_form_is_open() {
    let (_dir, ctx, mut app) = opened("energy.tickwave");
    let name = |app: &App| app.tab.capture.as_ref().unwrap().source.name();
    let swd = crate::testing::fixture("identify-swd.tickwave");
    let at = OpenAt::default();
    app.tab.open(&mut app.shared, &ctx, swd, None, at);
    assert!(app.tab.opening.is_some(), "on its way");
    open_form(&mut app, &ctx);
    let frames = |app: &mut App| {
        let left = std::cell::Cell::new(100);
        run_until(app, &ctx, SIZE, "frames", |_| {
            left.set(left.get() - 1);
            left.get() == 0
        });
    };
    frames(&mut app);
    assert_eq!(name(&app), "energy.tickwave");
    press(&mut app, &ctx, "Cancel");
    settled(&mut app, &ctx, "the other shown");
    assert_eq!(name(&app), "identify-swd.tickwave");

    open_form(&mut app, &ctx);
    let burst = crate::testing::fixture("burst.tickwave");
    dropping(&mut app, &ctx, &[burst]);
    assert!(app.tab.opening.is_none(), "nothing opens under it");
    frames(&mut app);
    assert_eq!(name(&app), "identify-swd.tickwave");
}
