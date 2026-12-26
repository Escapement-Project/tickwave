//! The row at the window's foot, and what the app keeps of the panel's width.

use egui::Event;

use super::adding::showing;
use super::menus::{LEAST, WIDE, drawn, sent};
use super::*;

const NARROW: egui::Vec2 = egui::vec2(700.0, 600.0);

/// Where the controls `labels` are in a window `size` points.
fn places(app: &mut App, ctx: &Context, size: egui::Vec2, labels: &[&str]) -> Vec<egui::Rect> {
    let nodes = sent(app, ctx, size, vec![]);
    let place = |label: &&str| {
        let of = |n: &&crate::testing::Node| {
            n.label == **label && n.role == egui::accesskit::Role::Button
        };
        let found = nodes.iter().find(of);
        found.unwrap_or_else(|| panic!("{label}")).rect
    };
    labels.iter().map(place).collect()
}

/// Nothing the row says moves what is in it, long or short; Save comes into the room at its end
/// kept for it. All of it is in the window.
#[test]
fn what_the_foot_says_moves_nothing_in_it() {
    for size in [WIDE, NARROW, LEAST] {
        let (_dir, ctx, mut app) = shown(false);
        let marks = ["Clear", "Copy"];
        let quiet = places(&mut app, &ctx, size, &marks);
        for said in ["Short.", &"A problem of many words. ".repeat(20)] {
            app.error = Some(said.into());
            for _ in 0..2 {
                assert_eq!(places(&mut app, &ctx, size, &marks), quiet, "{size:?}");
            }
        }
        app.error = None;
        add_a_note(&mut app, &ctx);
        let with_save = places(&mut app, &ctx, size, &["Clear", "Copy", "Save"]);
        assert_eq!(with_save[..2], quiet, "{size:?}");
        let save = with_save[2];
        assert_eq!(save.right(), size.x - 12.0, "at the row's end");
        assert!(save.left() >= quiet[1].right() + 8.0, "{size:?}: {save:?}");
        assert!(save.bottom() <= size.y, "{size:?}: {save:?}");
        app.error = Some("Short.".into());
        assert_eq!(places(&mut app, &ctx, size, &["Save"]), [save]);
        let nodes = sent(&mut app, &ctx, size, vec![]);
        let said = nodes.iter().find(|n| n.value == "Short.").unwrap().rect;
        assert!(said.right() <= save.left() - 8.0, "{size:?}: {said:?}");
        assert!(said.left() >= quiet[1].right(), "{size:?}: {said:?}");
    }
}

/// Where one row is too narrow for the times and the rest, the times have a row to themselves, and
/// all their digits.
#[test]
fn the_times_are_whole_in_a_narrow_window() {
    let (_dir, ctx, mut app) = shown(false);
    let capture = app.capture.as_mut().unwrap();
    capture.place_cursors([377_098_805, 399_119_559]);
    for size in [WIDE, NARROW] {
        sent(&mut app, &ctx, size, vec![]);
        let out = drawn(&mut app, &ctx, size, vec![]);
        let texts = out.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.pos.y > size.y - 90.0 => Some(&t.galley),
            _ => None,
        });
        let said: Vec<(String, bool)> = texts.map(|g| (g.text().into(), g.elided)).collect();
        out.drop_without_applying_deltas();
        for time in [
            "377.098805\u{a0}ms",
            "399.119559\u{a0}ms",
            "22.020754\u{a0}ms (45.411706\u{a0}Hz)",
        ] {
            assert!(
                said.contains(&(time.into(), false)),
                "{size:?}: {time} in {said:?}"
            );
        }
    }
}

/// The width the panel was dragged to is the app's own: kept with its settings as the drag ends,
/// and the next recording's too. A press that drags nothing keeps nothing.
#[test]
fn the_panels_width_is_kept_with_the_settings() {
    let ctx = desktop_context();
    let energy = crate::testing::fixture("energy.tickwave");
    let mut app = showing(&ctx, &energy);
    open_tab(&mut app, Tab::Measure);
    quiet(&mut app, &ctx);
    let edge = egui::pos2(SIZE.x - side::STRIP - side::WIDTH - side::EDGE / 2.0, 400.0);
    let was = app.settings.panel_width;
    click(&mut app, &ctx, edge);
    assert_eq!(app.settings.panel_width, was, "a press alone");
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
    assert_eq!(app.settings.panel_width, was, "not while it is dragged");
    frame(&mut app, &ctx, vec![button(to, false)], false, None).drop_without_applying_deltas();
    assert_eq!(app.settings.panel_width, was + 72);
    let step = Event::AccessKitActionRequest(egui::accesskit::ActionRequest {
        action: egui::accesskit::Action::Increment,
        target_tree: egui::accesskit::TreeId::ROOT,
        target_node: side::Size::edge().accesskit_id(),
        data: None,
    });
    frame(&mut app, &ctx, vec![step], false, None).drop_without_applying_deltas();
    assert_eq!(app.settings.panel_width, was + 96);
    let mut next = showing(&ctx, &energy);
    next.size = side::Size::new(
        app.settings.panel_width as f32,
        app.settings.panel_split as f32,
    );
    open_tab(&mut next, Tab::Recording);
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
