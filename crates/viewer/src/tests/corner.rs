//! The recording's corner in the window: its name and what stands beside it.

use egui::{Key, Modifiers};

use super::entries::{WIDE, after, find, focused, tapped};
use super::*;

/// Tab comes to the name and what is under it before the graph beside them, and Enter drops the name's
/// sheet down.
#[test]
fn tab_comes_to_the_name_before_the_graph() {
    let ctx = desktop_context();
    let dir = copies(&[("identify-swd.tickwave", "identify-swd.tickwave")]);
    let recording = dir.path().join("identify-swd.tickwave");
    let mut app = super::adding::showing(&ctx, &recording);
    let mut stops: Vec<String> = Vec::new();
    while stops.last().is_none_or(|l| !l.starts_with("Plot.")) {
        assert!(stops.len() < 20, "{stops:?}");
        let nodes = after(
            &mut app,
            &ctx,
            WIDE,
            vec![tapped(Key::Tab, Modifiers::NONE)],
        );
        stops.push(focused(&nodes).to_owned());
    }
    let corner = ["identify-swd", "Write a note", "Send it"];
    assert_eq!(stops[stops.len() - 4..stops.len() - 1], corner, "{stops:?}");
    let mut presses = vec![tapped(Key::Tab, Modifiers::SHIFT); 3];
    presses.push(tapped(Key::Enter, Modifiers::NONE));
    let nodes = after(&mut app, &ctx, WIDE, presses);
    find(&nodes, "All details");
}

/// Another recording opens with nothing dropped down of the one before it.
#[test]
fn what_a_recording_is_goes_with_it() {
    let fixtures = crate::testing::fixtures();
    let ctx = Context::default();
    dressed(&ctx);
    ctx.enable_accesskit();
    let shown = Capture::open(&ctx, fixtures.join("identify-swd.tickwave"), None).unwrap();
    let mut app = app(Some(shown));
    quiet(&mut app, &ctx);
    press(&mut app, &ctx, "identify-swd");
    let said = |app: &mut App, words: &str| quiet(app, &ctx).iter().any(|(l, _)| l == words);
    assert!(said(&mut app, "All details"));
    app.tab.open(
        &mut app.shared,
        &ctx,
        fixtures.join("energy.tickwave"),
        None,
        OpenAt::default(),
    );
    let t = std::time::Instant::now();
    while app.tab.opening.is_some() {
        assert!(
            t.elapsed() < std::time::Duration::from_secs(20),
            "energy opens"
        );
        ctx.run_ui(egui::RawInput::default(), |ui| {
            eframe::App::logic(&mut app, ui.ctx(), &mut eframe::Frame::_new_kittest())
        })
        .drop_without_applying_deltas();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    quiet(&mut app, &ctx);
    assert!(said(&mut app, "energy"));
    assert!(!said(&mut app, "All details"), "shut");
}
