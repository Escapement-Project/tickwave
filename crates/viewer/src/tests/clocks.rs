//! A merge whose recordings' clocks run apart, set right at its rows: one held and stretched, the merge
//! made again with that, and what Save, Add and Remove keep of it.

use escapement_tickwave_egui::Clock;
use escapement_tickwave_egui::view::format::model::Ratio;

use super::converting::{Quiet, settled};
use super::merging::{merging, typed};
use super::shaping::{node, nodes};
use super::*;
use crate::testing::Node;
use egui::accesskit::Role;

/// The merge's second recording.
const ENERGY: usize = 1;
const HOLD: &str = "Hold energy.tickwave where it is";

fn list(app: &App) -> &crate::capture_list::Shaping {
    (app.tab.capture.as_ref().unwrap().stage).shaping().unwrap()
}

fn list_mut(app: &mut App) -> &mut crate::capture_list::Shaping {
    (app.tab.capture.as_mut().unwrap().stage)
        .shaping_mut()
        .unwrap()
}

fn clock(app: &App) -> Option<Clock> {
    list(app).shape.clock(ENERGY).cloned()
}

/// How the merge shown has its recordings' ticks.
fn stretched(app: &App) -> Vec<Ratio> {
    let merging = app.tab.capture.as_ref().unwrap().stage.merging().unwrap();
    merging.inputs.iter().map(|i| i.stretch).collect()
}

fn channel(app: &App, name: &str) -> usize {
    let capture = app.tab.capture.as_ref().unwrap();
    (capture.viewer())
        .recording(|r| r.channels().iter().position(|c| c.name == name))
        .unwrap()
}

/// Where the recording shown has the channel `name`'s data, unmoved.
fn span(app: &App, name: &str) -> std::ops::Range<i64> {
    let c = channel(app, name);
    let capture = app.tab.capture.as_ref().unwrap();
    (capture.viewer()).recording(|r| {
        let known = r.known(c).unwrap();
        known.start()..known.end()
    })
}

/// The energy capture's band, held, dragged by `by` from `at` of the way along it.
pub(super) fn drag_band(app: &mut App, ctx: &Context, at: f32, by: f32) {
    let all = nodes(app, ctx);
    let band = (all.iter())
        .find(|n| n.label.starts_with("Stretch energy.tickwave, held"))
        .expect("its band, held")
        .rect;
    let from = egui::pos2(egui::lerp(band.x_range(), at), band.bottom() - 2.0);
    drag(app, ctx, from, by);
}

/// Pressed at `from`, moved `by` and let go of there.
fn drag(app: &mut App, ctx: &Context, from: egui::Pos2, by: f32) {
    let mut events = crate::testing::click(from);
    let up = events.pop().unwrap();
    let to = from + egui::vec2(by, 0.0);
    events.push(vec![egui::Event::PointerMoved(to)]);
    for events in events {
        frame(app, ctx, events, false, None).drop_without_applying_deltas();
    }
    assert!(app.tab.opening.is_none(), "not while it is dragged");
    let up = (up.into_iter()).map(|e| match e {
        egui::Event::PointerButton {
            button,
            pressed,
            modifiers,
            ..
        } => egui::Event::PointerButton {
            pos: to,
            button,
            pressed,
            modifiers,
        },
        e => e,
    });
    frame(app, ctx, up.collect(), false, None).drop_without_applying_deltas();
}

/// The energy capture held at the middle of the window and stretched from near its right end, the merge
/// made again with that.
fn drifting(ctx: &Context) -> (tempfile::TempDir, App) {
    let (dir, mut app) = merging(ctx);
    press(&mut app, ctx, HOLD);
    quiet(&mut app, ctx);
    drag_band(&mut app, ctx, 0.9, 40.0);
    settled(&mut app, ctx, "the merge made again");
    assert_eq!(app.tab.error, None);
    (dir, app)
}

/// The merge is made once, when the drag is let go of, and stands as the one it was made from did: its
/// window, cursors, names and what it takes.
#[test]
fn a_recording_stretched_is_merged_again_once_let_go_of() {
    let ctx = desktop_context();
    let (_dir, mut app) = merging(&ctx);
    typed(&mut app, &ctx, "Name for V", "volts");
    press(&mut app, &ctx, "Take under_range");
    let ticks = span(&app, "V");
    let window = -3_000_000..900_000_000;
    let capture = app.tab.capture.as_mut().unwrap();
    capture.set_window(window.clone());
    capture.place_cursors([1_000, 700_000_000]);
    press(&mut app, &ctx, HOLD);
    quiet(&mut app, &ctx);
    let held = clock(&app).expect("held");
    assert_eq!((held.stretch, held.pins.len()), (Ratio::ONE, 1));
    assert!(list(&app).shape.is_read() && app.tab.opening.is_none());

    drag_band(&mut app, &ctx, 0.9, 40.0);
    let clock = clock(&app).unwrap();
    assert!(clock.stretch != Ratio::ONE && clock.pins.len() == 2);
    assert_eq!(stretched(&app), [Ratio::ONE; 2], "as it was read");
    settled(&mut app, &ctx, "the merge made again");
    assert_eq!(app.tab.error, None);
    assert_eq!(stretched(&app), [Ratio::ONE, clock.stretch]);
    assert_eq!(self::clock(&app), Some(clock.clone()));
    assert!(list(&app).shape.is_read());
    let lie = list(&app).shape.lie(ENERGY);
    assert_eq!(
        span(&app, "V"),
        lie.place(ticks.start)..lie.place(ticks.end)
    );
    let capture = app.tab.capture.as_ref().unwrap();
    assert_eq!(capture.window(), Some(window));
    assert_eq!(
        capture.placed(),
        [Some(1_000), Some(700_000_000)],
        "the cursors"
    );
    let all = nodes(&mut app, &ctx);
    assert_eq!(node(&all, "Name for V").value, "volts");
    let (kept, _) = app.tab.capture.as_ref().unwrap().takes().unwrap();
    assert!(!kept.contains(&channel(&app, "under_range")));
    for _ in 0..5 {
        quiet(&mut app, &ctx);
        assert!(app.tab.opening.is_none(), "made once");
    }
}

/// The words on a band take a press as they lie, though the pointer goes a little as it is let go of.
#[test]
fn a_press_on_a_bands_words_moves_nothing() {
    let ctx = desktop_context();
    let (_dir, mut app) = merging(&ctx);
    let on = |app: &mut App, label: &str| node(&nodes(app, &ctx), label).rect.center();
    let from = on(&mut app, HOLD);
    drag(&mut app, &ctx, from, 2.0);
    quiet(&mut app, &ctx);
    assert_eq!(list(&app).shape.align(ENERGY), 0);
    let held = clock(&app).expect("held all the same");
    let from = on(&mut app, "Align energy.tickwave by");
    drag(&mut app, &ctx, from, 2.0);
    quiet(&mut app, &ctx);
    assert_eq!(clock(&app), Some(held));
    assert!(app.tab.opening.is_none());
    let all = nodes(&mut app, &ctx);
    let field = all.iter().find(|n| n.focused).map(|n| &*n.label);
    assert_eq!(field, Some("Align energy.tickwave by"));
}

/// Stretched further and moved while the merge is made, it stays so, what is typed is typed on, and the
/// merge is made once more.
#[test]
fn what_is_changed_while_it_is_merged_stays() {
    let ctx = desktop_context();
    let (_dir, mut app) = merging(&ctx);
    press(&mut app, &ctx, HOLD);
    quiet(&mut app, &ctx);
    drag_band(&mut app, &ctx, 0.9, 40.0);
    quiet(&mut app, &ctx);
    assert!(app.tab.opening.is_some(), "being made");
    let mut later = clock(&app).unwrap();
    later.stretch = Ratio::new(101, 100).unwrap();
    let shape = &mut list_mut(&mut app).shape;
    shape.set_clock(ENERGY, Some(later.clone()));
    press(&mut app, &ctx, "Align energy.tickwave by");
    let all = egui::Event::Key {
        key: egui::Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    };
    for events in [vec![all], vec![egui::Event::Text("2".into())]] {
        frame(&mut app, &ctx, events, false, None).drop_without_applying_deltas();
    }
    settled(&mut app, &ctx, "the merge made twice");
    assert_eq!(app.tab.error, None);
    for event in [
        egui::Event::Text(" ms".into()),
        super::shaping::key(egui::Key::Enter),
    ] {
        frame(&mut app, &ctx, vec![event], false, None).drop_without_applying_deltas();
    }
    assert_eq!(clock(&app), Some(later));
    assert_eq!(list(&app).shape.align(ENERGY), 24_000_000);
    assert_eq!(stretched(&app)[ENERGY], Ratio::new(101, 100).unwrap());
    let field = node(&nodes(&mut app, &ctx), "Align energy.tickwave by")
        .value
        .clone();
    assert_eq!(field, "+2.00000000 ms");
}

/// So does what is open of the decoders: the list of what can have a row stays where it is, with the
/// words typed there, and takes the next.
#[test]
fn the_list_of_rows_stays_open_while_it_is_merged() {
    let ctx = desktop_context();
    let (_dir, mut app) = drifting(&ctx);
    press(&mut app, &ctx, "+ Row");
    quiet(&mut app, &ctx);
    let types = |app: &mut App, text: &str| {
        let text = vec![egui::Event::Text(text.into())];
        frame(app, &ctx, text, false, None).drop_without_applying_deltas();
    };
    let field = |app: &mut App, holds: &str| {
        let is = |n: &Node| n.role == Role::TextInput && n.value == holds;
        nodes(app, &ctx).into_iter().find(is).map(|n| n.rect)
    };
    types(&mut app, "trst");
    for _ in 0..30 {
        quiet(&mut app, &ctx);
    }
    let at = field(&mut app, "trst").expect("the list, with what is typed");
    let mut later = clock(&app).unwrap();
    later.stretch = Ratio::new(101, 100).unwrap();
    list_mut(&mut app).shape.set_clock(ENERGY, Some(later));
    settled(&mut app, &ctx, "the merge made again");
    assert_eq!(stretched(&app)[ENERGY], Ratio::new(101, 100).unwrap());
    assert_eq!(field(&mut app, "trst"), Some(at));
    types(&mut app, " t");
    assert_eq!(field(&mut app, "trst t"), Some(at));
}

/// Save merges the recordings as `tickwave merge --align 2=<ticks> --stretch 2=<ratio>` does.
#[test]
fn save_writes_the_merge_stretched_as_shown() {
    use escapement_tickwave_import::merge as import;
    let ctx = desktop_context();
    let (dir, mut app) = drifting(&ctx);
    let to = dir.path().join("saved.tickwave");
    crate::testing::set_save_to(&ctx, to.clone());
    let (align, stretch) = (list(&app).shape.align(ENERGY), clock(&app).unwrap().stretch);
    press(&mut app, &ctx, "Save");
    super::saving::saved(&mut app, &ctx);

    let open = || {
        let read = |stem: &str| {
            let bytes = std::fs::read(dir.path().join(format!("{stem}.tickwave"))).unwrap();
            import::Input::read(std::sync::Arc::new(bytes), stem)
        };
        ["identify-swd", "energy"].into_iter().map(read).collect()
    };
    let energy = import::InputSettings {
        align: Some(align.to_string()),
        stretch: Some(format!("{}/{}", stretch.num(), stretch.den())),
        ..Default::default()
    };
    let settings = import::Settings {
        inputs: vec![import::InputSettings::default(), energy],
        ..Default::default()
    };
    let mut by_command = std::io::Cursor::new(Vec::new());
    import::merge(&open, &settings, &Quiet, &mut by_command).unwrap();
    let id = |bytes: &[u8]| {
        let footer = escapement_tickwave_format::decode::Footer::parse_file(bytes).unwrap();
        footer.header.content_id.to_string()
    };
    assert_eq!(
        id(&std::fs::read(&to).unwrap()),
        id(&by_command.into_inner())
    );
}

/// A Save pressed while the merge is made again writes it as it is held, and what was being made goes
/// until Shape again.
#[test]
fn a_save_meanwhile_is_kept() {
    let ctx = desktop_context();
    let (dir, mut app) = merging(&ctx);
    let to = dir.path().join("saved.tickwave");
    crate::testing::set_save_to(&ctx, to.clone());
    press(&mut app, &ctx, HOLD);
    quiet(&mut app, &ctx);
    drag_band(&mut app, &ctx, 0.9, 40.0);
    quiet(&mut app, &ctx);
    let stretch = clock(&app).unwrap().stretch;
    assert!(app.tab.opening.is_some(), "being made");
    // As a press of Save does.
    app.tab.start_save(&ctx, to.clone());
    super::saving::saved(&mut app, &ctx);
    assert!(app.tab.capture.as_ref().unwrap().stage.saved().is_some());
    let bytes = std::fs::read(&to).unwrap();
    let footer = escapement_tickwave_format::decode::Footer::parse_file(&bytes).unwrap();
    let sources = footer.header.sources.iter().map(|s| s.stretch);
    assert_eq!(sources.collect::<Vec<_>>(), [None, Some(stretch)]);
    until(&mut app, &ctx, "nothing is made", |app| {
        app.tab.opening.is_none()
    });
    assert!(app.tab.capture.as_ref().unwrap().stage.saved().is_some());
    in_sheet(&mut app, &ctx, "Shape again");
    settled(&mut app, &ctx, "the merge made again");
    assert_eq!(stretched(&app)[ENERGY], stretch);
}

/// Its trim stays on the samples it was set at, by the recording's own clock, and is written so.
#[test]
fn a_trim_keeps_its_samples_through_a_stretch() {
    let ctx = desktop_context();
    let (_dir, mut app) = merging(&ctx);
    let v = channel(&app, "V");
    let ticks = span(&app, "V");
    let (from, to) = (ticks.start + 12_000_000, ticks.end - 24_000_000);
    list_mut(&mut app).shape.set_keep(v, Some(from..to));
    press(&mut app, &ctx, HOLD);
    quiet(&mut app, &ctx);
    let keeps = |app: &App| {
        let list = list(app);
        let settings = list.merge_settings(list.merged().unwrap(), "m".into());
        settings.unwrap().keeps
    };
    let before = keeps(&app);
    assert!(before.len() == 1 && before[0].1.is_some() && before[0].2.is_some());
    drag_band(&mut app, &ctx, 0.9, 40.0);
    assert_eq!(keeps(&app), before, "while it is drawn stretched");
    settled(&mut app, &ctx, "the merge made again");
    assert_eq!(keeps(&app), before);
    let lie = list(&app).shape.lie(ENERGY);
    let stretched = lie.stretch;
    assert!(stretched != Ratio::ONE);
    let at = |t: i64| t as f64 * stretched.num() as f64 / stretched.den() as f64;
    let v = channel(&app, "V");
    let keep = list(&app).shape.keep(v).unwrap();
    assert!((keep.start as f64 - at(from)).abs() < 2.0, "{keep:?}");
    assert!((keep.end as f64 - at(to)).abs() < 2.0, "{keep:?}");
    // And Save cuts it on a tick of its source, 125 of the merge's by its own clock.
    let saved = list(&app).as_saved();
    let cut = (saved.iter().find(|s| s.channel == v)).and_then(|s| s.keep.clone());
    let cut = cut.unwrap();
    for (cut, keep) in [(cut.start, keep.start), (cut.end, keep.end)] {
        assert!(cut.abs_diff(keep) < 140, "{cut} for {keep}");
        let own = list(&app).shape.read(v).tick(cut);
        assert!((own + 1).rem_euclid(125) <= 2, "{own}");
    }
}

/// Let go of, both clocks run alike again, and the merge is made so.
#[test]
fn let_go_of_the_merge_has_both_clocks_alike_again() {
    let ctx = desktop_context();
    let (_dir, mut app) = drifting(&ctx);
    let drift = escapement_tickwave_egui::two_clocks::drift_text(clock(&app).unwrap().stretch);
    press(&mut app, &ctx, &format!("{HOLD}, its clock {drift}"));
    settled(&mut app, &ctx, "alike");
    assert_eq!((app.tab.error.clone(), clock(&app)), (None, None));
    assert_eq!(stretched(&app), [Ratio::ONE; 2]);
    assert!(list(&app).shape.is_read());
}

/// A merge that can't be made so says why, once, and leaves what is shown; another stretch is tried.
#[test]
fn a_stretch_the_merge_refuses_is_said_once() {
    let ctx = desktop_context();
    let (_dir, mut app) = merging(&ctx);
    press(&mut app, &ctx, HOLD);
    quiet(&mut app, &ctx);
    let pins = clock(&app).unwrap().pins;
    let set = |app: &mut App, stretch: Ratio| {
        let pins = pins.clone();
        let clock = Some(Clock { stretch, pins });
        list_mut(app).shape.set_clock(ENERGY, clock);
        settled(app, &ctx, "the merge tried");
    };
    // Terms no merged tick can be counted by.
    set(&mut app, Ratio::new((1 << 52) + 1, (1 << 52) - 1).unwrap());
    let why = app.tab.error.clone();
    assert!(why.is_some(), "it says why");
    assert_eq!(stretched(&app), [Ratio::ONE; 2]);
    app.tab.error = None;
    for _ in 0..5 {
        quiet(&mut app, &ctx);
        assert!(app.tab.opening.is_none() && app.tab.error.is_none(), "once");
    }
    let half = Ratio::new(101, 100).unwrap();
    set(&mut app, half);
    assert_eq!(app.tab.error, None);
    assert_eq!(stretched(&app), [Ratio::ONE, half]);
}

/// Add and Remove leave it held where it was and as it was stretched, its places on the merge's other
/// time axis.
#[test]
fn add_and_remove_leave_it_held() {
    let ctx = desktop_context();
    let (dir, mut app) = drifting(&ctx);
    let was = clock(&app).unwrap();
    let seven = dir.path().join("seven.tickwave");
    super::adding::ticking(&seven, 7_000_000, 1000);
    app.tab.add(&mut app.shared, &ctx, vec![seven], None);
    settled(&mut app, &ctx, "three");
    assert_eq!(app.tab.error, None);
    // 84 GHz, not 12.
    let is = clock(&app).unwrap();
    assert_eq!(is.stretch, was.stretch);
    for (is, was) in is.pins.iter().zip(&was.pins) {
        assert!((is - was * 7).abs() <= 7 * 12, "{is} of {was}");
    }
    assert_eq!(stretched(&app), [Ratio::ONE, was.stretch, Ratio::ONE]);
    press(&mut app, &ctx, "Remove seven.tickwave");
    settled(&mut app, &ctx, "two again");
    assert_eq!(clock(&app).unwrap().stretch, was.stretch);
    assert_eq!(stretched(&app), [Ratio::ONE, was.stretch]);
    assert!(list(&app).shape.is_read());
}
