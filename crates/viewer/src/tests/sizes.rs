//! What the app keeps of how tall the shelf is.

use egui::Event;

use super::adding::showing;
use super::entries::{find, sent};
use super::*;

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
    next.shared.shelf = Some(kept as f32);
    annotations(&mut next, &ctx);
    assert!((edge(&mut next).top() - was.top() - 60.0).abs() <= 1.0);
}
