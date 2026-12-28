//! The row at the window's foot, and what the app keeps of the panel's width.

use egui::Event;

use super::adding::showing;
use super::menus::{LEAST, WIDE, after, drawn, find, sent};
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

/// Nothing the row says moves what is in it, long or short; Discard changes… and Save come into the
/// room at its end kept for them. All of it is in the window.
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
        // In fewer words where what the row says needs the room.
        let discard = match size == LEAST {
            true => "Discard…",
            false => "Discard changes…",
        };
        let discard = places(&mut app, &ctx, size, &[discard])[0];
        assert_eq!(discard.right(), save.left() - 8.0, "{size:?}: {discard:?}");
        assert_eq!(save.right(), size.x - 12.0, "at the row's end");
        assert!(save.left() >= quiet[1].right() + 8.0, "{size:?}: {save:?}");
        assert!(save.bottom() <= size.y, "{size:?}: {save:?}");
        app.error = Some("Short.".into());
        assert_eq!(places(&mut app, &ctx, size, &["Save"]), [save]);
        let nodes = sent(&mut app, &ctx, size, vec![]);
        let said = nodes.iter().find(|n| n.value == "Short.").unwrap().rect;
        assert!(said.right() <= discard.left() - 8.0, "{size:?}: {said:?}");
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
        app.settings.shelf_height.map(|h| h as f32),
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
    assert_eq!(app.settings.shelf_height, None);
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
    assert_eq!(app.settings.shelf_height, None, "not while it is dragged");
    sent(&mut app, &ctx, SIZE, vec![button(to, false)]);
    let kept = app.settings.shelf_height.expect("kept");
    assert_eq!(edge(&mut app).top(), was.top() + 60.0);
    let mut next = showing(&ctx, &swd);
    next.size = side::Size::new(app.settings.panel_width as f32, Some(kept as f32));
    annotations(&mut next, &ctx);
    assert!((edge(&mut next).top() - was.top() - 60.0).abs() <= 1.0);
}

/// The words by the strip's tabs, and the lines drawn there, in a window `size` points.
fn strip(app: &mut App, ctx: &Context, size: egui::Vec2) -> (Vec<(String, egui::Rect)>, usize) {
    sent(app, ctx, size, vec![]);
    let out = drawn(app, ctx, size, vec![]);
    let (mut words, mut lines) = (vec![], 0);
    for shape in &out.shapes {
        let at = shape.shape.visual_bounding_rect();
        if at.left() < size.x - side::STRIP + 2.0 || at.top() < 46.0 {
            continue;
        }
        match &shape.shape {
            egui::Shape::Text(t) => words.push((t.galley.text().into(), at)),
            egui::Shape::Path(_) => lines += 1,
            _ => {}
        }
    }
    out.drop_without_applying_deltas();
    (words, lines)
}

/// Every tab has its word whole, also where its drawing has no room.
#[test]
fn a_tab_keeps_its_word_where_its_drawing_has_no_room() {
    let (_dir, ctx, mut app) = shown(false);
    let all = Tab::ALL.map(|t| t.words().to_owned());
    for (size, drawn) in [
        (WIDE, true),
        (LEAST, true),
        (egui::vec2(480.0, 240.0), false),
    ] {
        let (words, lines) = strip(&mut app, &ctx, size);
        let names: Vec<&String> = words.iter().map(|(w, _)| w).collect();
        assert_eq!(names, all.iter().collect::<Vec<_>>(), "{size:?}");
        assert_eq!(lines > 0, drawn, "{size:?}: {lines} lines");
        for (above, below) in words.iter().zip(&words[1..]) {
            assert!(above.1.bottom() <= below.1.top(), "{size:?}: {words:?}");
        }
        assert!(words.iter().all(|(_, r)| r.right() <= size.x), "{words:?}");
    }
}

/// The save state is read out as it changes, also over the form that changed it, and Discard
/// changes… asks before it takes them back.
#[test]
fn the_foot_says_the_state_and_discards_with_the_form_open() {
    let (_dir, ctx, mut app) = shown(false);
    add_a_note(&mut app, &ctx);
    let out = drawn(&mut app, &ctx, WIDE, vec![]);
    let update = out.platform_output.accesskit_update.as_ref().unwrap();
    let live: Vec<String> = (update.nodes.iter())
        .filter(|(_, n)| n.live() == Some(egui::accesskit::Live::Polite))
        .filter_map(|(_, n)| n.value().map(str::to_owned))
        .collect();
    out.drop_without_applying_deltas();
    let state = |said: &[String]| {
        said.iter()
            .filter(|w| w.starts_with("Changes not saved"))
            .count()
    };
    assert_eq!(state(&live), 1, "{live:?}");
    let changed = |app: &App| app.capture.as_ref().unwrap().unsaved();
    let press = |app: &mut App, words: &str| {
        let nodes = after(app, &ctx, WIDE, vec![]);
        let at = find(&nodes, words).rect.center();
        after(app, &ctx, WIDE, crate::testing::click(at))
    };
    let asked = press(&mut app, "Discard changes…");
    assert!(changed(&app), "asks first");
    find(&asked, "Keep editing");
    press(&mut app, "Keep editing");
    assert!(changed(&app));
    press(&mut app, "Discard changes…");
    // Its answer, not the foot's button, which the question covers.
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    let answer = nodes.iter().find(|n| n.label == "Discard changes").unwrap();
    after(
        &mut app,
        &ctx,
        WIDE,
        crate::testing::click(answer.rect.center()),
    );
    until(&mut app, &ctx, "the discard", |app| !changed(app));
}
