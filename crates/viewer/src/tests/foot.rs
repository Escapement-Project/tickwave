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

/// Discard changes… and Save come into the room at the row's end kept for them, and nothing the row
/// says, long or short, moves them. All of it is in the window.
#[test]
fn what_the_foot_says_moves_nothing_in_it() {
    for size in [WIDE, NARROW, LEAST] {
        let (_dir, ctx, mut app) = shown(false);
        let plot = |app: &mut App, ctx: &Context| {
            let nodes = sent(app, ctx, size, vec![]);
            nodes
                .into_iter()
                .find(|n| n.label.starts_with("Plot."))
                .expect("the plot")
                .rect
        };
        sent(&mut app, &ctx, size, vec![]);
        let was = plot(&mut app, &ctx);
        add_a_note(&mut app, &ctx);
        let save = places(&mut app, &ctx, size, &["Save"])[0];
        assert_eq!(save.right(), size.x - 12.0, "at the row's end");
        assert!(save.bottom() <= size.y, "{size:?}: {save:?}");
        for said in ["Short.", &"A problem of many words. ".repeat(20)] {
            app.tab.error = Some(said.into());
            sent(&mut app, &ctx, size, vec![]);
            // In fewer words where what the row says needs the room.
            let discard = match size == LEAST {
                true => "Discard…",
                false => "Discard changes…",
            };
            let now = places(&mut app, &ctx, size, &[discard, "Save"]);
            assert_eq!(now[1], save, "{size:?}");
            assert_eq!(now[0].right(), save.left() - 8.0, "{size:?}: {:?}", now[0]);
            let nodes = sent(&mut app, &ctx, size, vec![]);
            let words = nodes.iter().filter(|n| n.value == said);
            let words = words
                .map(|n| n.rect)
                .max_by(|a, b| a.top().total_cmp(&b.top()));
            let words = words.expect("what it says");
            assert!(words.right() <= now[0].left() - 8.0, "{size:?}: {words:?}");
            assert!(words.left() >= 12.0, "{size:?}: {words:?}");
        }
        app.tab.error = None;
        assert_eq!(plot(&mut app, &ctx).x_range(), was.x_range());
    }
}

/// The width the panel was dragged to is the app's own: kept with its settings as the drag ends,
/// and the next recording's too. A press that drags nothing keeps nothing.
#[test]
fn the_panels_width_is_kept_with_the_settings() {
    let ctx = desktop_context();
    let energy = crate::testing::fixture("energy.tickwave");
    let mut app = showing(&ctx, &energy);
    open_tab(&mut app, Tab::Recording);
    quiet(&mut app, &ctx);
    let edge = egui::pos2(SIZE.x - side::STRIP - side::WIDTH - side::EDGE / 2.0, 400.0);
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
        (egui::vec2(480.0, 198.0), false),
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

/// The save state is read out as it changes, and Discard changes… asks before it takes them back.
#[test]
fn the_foot_says_the_state_and_discards_from_the_list_of_notes() {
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
    let changed = |app: &App| app.tab.capture.as_ref().unwrap().unsaved();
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
