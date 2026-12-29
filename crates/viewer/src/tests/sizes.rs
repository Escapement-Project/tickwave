//! What the app keeps of how wide the panel is and how tall the shelf.

use egui::Event;

use super::adding::showing;
use super::entries::{find, sent};
use super::*;

/// The width the panel was dragged to is the app's own: kept with its settings as the drag ends,
/// and the next recording's too. A press that drags nothing keeps nothing.
#[test]
fn the_panels_width_is_kept_with_the_settings() {
    let ctx = desktop_context();
    let energy = crate::testing::fixture("energy.tickwave");
    let mut app = showing(&ctx, &energy);
    open_channels(&mut app);
    quiet(&mut app, &ctx);
    let edge = egui::pos2(SIZE.x - side::WIDTH - side::EDGE / 2.0, 400.0);
    let was = app.shared.settings.panel_width;
    click(&mut app, &ctx, edge);
    assert_eq!(app.shared.settings.panel_width, was, "a press alone");
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let to = edge - egui::vec2(72.0, 0.0);
    for event in [
        Event::PointerMoved(edge),
        button(edge, true),
        Event::PointerMoved(edge - egui::vec2(30.0, 0.0)),
        Event::PointerMoved(to),
    ] {
        frame(&mut app, &ctx, vec![event], false, None).drop_without_applying_deltas();
    }
    assert_eq!(
        app.shared.settings.panel_width, was,
        "not while it is dragged"
    );
    frame(&mut app, &ctx, vec![button(to, false)], false, None).drop_without_applying_deltas();
    assert_eq!(app.shared.settings.panel_width, was + 72);
    let step = Event::AccessKitActionRequest(egui::accesskit::ActionRequest {
        action: egui::accesskit::Action::Increment,
        target_tree: egui::accesskit::TreeId::ROOT,
        target_node: side::Size::edge().accesskit_id(),
        data: None,
    });
    frame(&mut app, &ctx, vec![step], false, None).drop_without_applying_deltas();
    assert_eq!(app.shared.settings.panel_width, was + 96);
    let mut next = showing(&ctx, &energy);
    next.shared.size = side::Size::new(
        app.shared.settings.panel_width as f32,
        app.shared.settings.shelf_height.map(|h| h as f32),
    );
    open_channels(&mut next);
    let plot = |app: &mut App| {
        let nodes = quiet(app, &ctx);
        nodes
            .iter()
            .find(|(l, _)| l.starts_with("Plot."))
            .unwrap()
            .1
    };
    assert_eq!(plot(&mut next), plot(&mut app));
}

/// A height the shelf is dragged to is kept as it is let go of, and the next window's shelf is as
/// tall.
#[test]
fn the_shelfs_height_is_kept_with_the_settings() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let ctx = desktop_context();
    let swd = crate::testing::fixture("identify-swd.tickwave");
    let mut app = showing(&ctx, &swd);
    annotations(&mut app, &ctx);
    let edge = |app: &mut App| find(&sent(app, &ctx, SIZE, vec![]), "Height of the shelf").rect;
    let was = edge(&mut app);
    assert_eq!(app.shared.settings.shelf_height, None);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let (from, to) = (was.center(), was.center() + egui::vec2(0.0, 60.0));
    for event in [
        Event::PointerMoved(from),
        button(from, true),
        Event::PointerMoved(from + egui::vec2(0.0, 30.0)),
        Event::PointerMoved(to),
    ] {
        sent(&mut app, &ctx, SIZE, vec![event]);
    }
    assert_eq!(
        app.shared.settings.shelf_height, None,
        "not while it is dragged"
    );
    sent(&mut app, &ctx, SIZE, vec![button(to, false)]);
    let kept = app.shared.settings.shelf_height.expect("kept");
    assert_eq!(edge(&mut app).top(), was.top() + 60.0);
    let mut next = showing(&ctx, &swd);
    next.shared.size = side::Size::new(app.shared.settings.panel_width as f32, Some(kept as f32));
    annotations(&mut next, &ctx);
    assert!((edge(&mut next).top() - was.top() - 60.0).abs() <= 1.0);
}
