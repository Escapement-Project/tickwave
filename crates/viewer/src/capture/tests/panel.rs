//! The channels' panel, and the room it leaves the plot.

use super::*;
use crate::side::Seat;
use egui::{Event, Key, Modifiers, Rect, Vec2, pos2, vec2};

const WIDE: Vec2 = vec2(1440.0, 900.0);
/// Too low and too narrow for a panel beside the plot or under it.
const SMALL: Vec2 = vec2(700.0, 600.0);

fn plot(scene: &mut Scene) -> Rect {
    let nodes = scene.whole(vec![]);
    let plot = nodes.iter().find(|(l, _)| l.starts_with("Plot."));
    plot.expect("the plot").1
}

/// What has the focus, by its words.
fn focused(scene: &mut Scene) -> Option<String> {
    let nodes = scene.seen().0;
    nodes.into_iter().find(|n| n.focused).map(|n| n.label)
}

/// The clip the first row's `name` is drawn in, which is the room the rows show in; None where no
/// row is drawn. A panel under the plot, which may have the name too, starts at the window's edge.
fn rows(scene: &mut Scene, name: &str) -> Option<Rect> {
    let out = scene.whole_output(vec![]);
    let row = out.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == name => {
            (s.clip_rect.left() == crate::side::MARGIN).then_some(s.clip_rect)
        }
        _ => None,
    });
    out.drop_without_applying_deltas();
    row
}

/// Its cross shuts it, and the plot has its room and the focus.
#[test]
fn the_panels_cross_gives_the_plot_its_room_back() {
    let mut scene = Scene::open(fixture("energy.tickwave"), None, WIDE);
    scene.quiet();
    let alone = plot(&mut scene);
    scene.channels_open = true;
    scene.quiet();
    assert!(plot(&mut scene).right() < alone.right() - 400.0);
    scene.press("Shut the channels");
    assert!(!scene.channels_open);
    assert_eq!(plot(&mut scene), alone);
    let on = focused(&mut scene);
    assert!(on.is_some_and(|l| l.starts_with("Plot.")));
}

/// From whatever of the panel has the focus, Escape gives it to the plot: the panel stays beside it,
/// and goes where it lies over it.
#[test]
fn escape_in_the_panel_goes_back_to_the_plot() {
    let control = "More for SWCLK";
    for size in [WIDE, SMALL] {
        let mut scene = Scene::open(fixture("identify-swd.tickwave"), None, size);
        scene.place_cursors([377_100_000, 377_130_000]);
        scene.channels_open = true;
        scene.quiet();
        scene.focus_on(pressed(Key::Tab), control);
        scene.whole(vec![pressed(Key::Escape)]);
        scene.whole(vec![]);
        let on = focused(&mut scene);
        assert!(
            on.as_deref().is_some_and(|l| l.starts_with("Plot.")),
            "{size:?}: {on:?}"
        );
        assert_eq!(scene.channels_open, size == WIDE, "{size:?}");
        assert!(scene.cursors.ticks()[0].is_some(), "not the plot's Escape");
    }
    // The shelf's gives it to the plot too, its list as it was.
    let mut scene = Scene::open(fixture("identify-swd.tickwave"), None, WIDE);
    scene.annotations();
    scene.focus_on(pressed(Key::Tab), "New…");
    scene.whole(vec![pressed(Key::Escape)]);
    scene.whole(vec![]);
    let on = focused(&mut scene);
    assert!(
        on.as_deref().is_some_and(|l| l.starts_with("Plot.")),
        "{on:?}"
    );
    assert_eq!(scene.shelf.opened(), Some(&List::Notes));

    let mut scene = Scene::open(fixture("identify-swd.tickwave"), None, WIDE);
    scene.channels_open = true;
    scene.quiet();
    scene.focus_on(pressed(Key::Tab), "identify-swd");
    scene.whole(vec![pressed(Key::Escape)]);
    scene.whole(vec![]);
    assert_eq!(focused(&mut scene), None, "from the name it lets go");
}

/// Beside the plot where the window is wide enough, under it where the rows keep their room, else
/// in the plot's place.
#[test]
fn the_panel_has_the_seat_there_is_room_for() {
    let ctx = context();
    let keeps = 230.0;
    let seat = |w: f32, h: f32| {
        let all = Rect::from_min_size(pos2(0.0, 46.0), vec2(w, h));
        let (room, _) = Size::default().room(&ctx, all, FOOT, true, keeps);
        let (seat, panel, edge) = room.panel.unwrap();
        let plot = room.capture;
        assert_eq!(room.foot.top(), 46.0 + h - FOOT);
        match seat {
            Seat::Beside => {
                assert!(plot.width() >= 480.0 && panel.width() >= 360.0);
                assert_eq!(plot.width() + edge.width() + panel.width(), w);
            }
            Seat::Under => {
                assert!(plot.height() >= keeps && panel.height() >= 240.0);
                assert_eq!((plot.width(), panel.width()), (w, w));
            }
            Seat::Over => assert_eq!(panel, plot),
        }
        seat
    };
    assert_eq!(seat(1440.0, 850.0), Seat::Beside);
    assert_eq!(seat(1100.0, 650.0), Seat::Beside);
    // The panel's least, its edge, and the plot's least with room round it.
    assert_eq!(seat(873.0, 550.0), Seat::Beside);
    assert_eq!(seat(872.0, 550.0), Seat::Under);
    // The foot's 42, the edge, 240, and what the plot keeps.
    assert_eq!(seat(700.0, 521.0), Seat::Under);
    assert_eq!(seat(700.0, 520.0), Seat::Over);
}

/// In the plot's place, it leaves the recording's name in sight, which drops down what that is.
#[test]
fn the_panel_over_the_plot_leaves_the_name() {
    let mut scene = Scene::open(fixture("identify-swd.tickwave"), None, SMALL);
    scene.channels_open = true;
    scene.quiet();
    assert_eq!(rows(&mut scene, "SWCLK"), None, "over the plot");
    let nodes = scene.whole(vec![]);
    let (name, shut) = (at(&nodes, "identify-swd"), at(&nodes, "Shut the channels"));
    assert!(name.bottom() < shut.top(), "{name:?} {shut:?}");
    scene.press("identify-swd");
    let nodes = scene.whole(vec![]);
    at(&nodes, "All details");
}

/// Wherever rows show, 160 points of them do, with the panel open too.
#[test]
fn the_rows_keep_their_room() {
    let recordings = [
        ("identify-swd.tickwave", "SWCLK"),
        ("swd-long.bundle.tickwave", "SWCLK"),
        ("energy.tickwave", "V"),
    ];
    let mut under = 0;
    for (name, row) in recordings {
        let notes = match name {
            "identify-swd.tickwave" => Some("identify-swd.swd.jsonl"),
            "swd-long.bundle.tickwave" => Some("swd-long.swd.jsonl"),
            _ => None,
        };
        if notes.is_some_and(|notes| !generated(notes)) {
            continue;
        }
        for size in [WIDE, vec2(1100.0, 700.0), SMALL]
            .into_iter()
            .chain((620..900).step_by(20).map(|h| vec2(700.0, h as f32)))
        {
            let mut scene = Scene::open(fixture(name), None, size);
            scene.quiet();
            let alone = rows(&mut scene, row).expect("the rows");
            assert!(alone.height() >= 160.0, "{name} {size:?}: {alone:?}");
            scene.channels_open = true;
            for _ in 0..3 {
                scene.whole(vec![]);
            }
            let left = rows(&mut scene, row);
            assert!(size != SMALL || left.is_none(), "{name}: {left:?}");
            if let Some(left) = left {
                assert!(left.height() >= 160.0, "{name} {size:?}: {left:?}");
                under += (size.x == 700.0) as usize;
            }
        }
    }
    assert!(under > 10, "{under}");
}

/// The pointer takes the edge where it is and the panel's width follows it, within what leaves the
/// plot its room.
#[test]
fn a_drag_of_the_edge_sets_the_panels_width() {
    let mut scene = Scene::open(fixture("energy.tickwave"), None, WIDE);
    scene.channels_open = true;
    scene.quiet();
    assert_eq!(scene.panel.width, 468.0);
    let edge = |scene: &Scene| WIDE.x - scene.panel.width - 4.5;
    let drag = |scene: &mut Scene, by: f32| {
        // Off the edge's middle, which must not jump to the pointer.
        let from = pos2(edge(scene) + 3.0, 400.0);
        for events in [
            vec![Event::PointerMoved(from)],
            vec![button(from, true)],
            vec![Event::PointerMoved(from + vec2(by / 2.0, 0.0))],
            vec![Event::PointerMoved(from + vec2(by, 0.0))],
            vec![button(from + vec2(by, 0.0), false)],
        ] {
            scene.whole(events);
        }
        scene.panel.width
    };
    assert_eq!(drag(&mut scene, -100.0), 568.0);
    assert_eq!(drag(&mut scene, 60.0), 508.0);
    assert_eq!(drag(&mut scene, 900.0), 360.0, "its least");
    let widest = drag(&mut scene, -2000.0);
    assert!(widest > 700.0, "{widest}");
    let left = plot(&mut scene);
    assert!(left.width() >= crate::side::PLOT_LEAST - 1.0, "{left:?}");
    // A width kept from a wider window: the drag starts from what this one shows.
    scene.panel.width = 5000.0;
    scene.quiet();
    let from = pos2(WIDE.x - widest - 4.5, 400.0);
    for events in [
        vec![Event::PointerMoved(from)],
        vec![button(from, true)],
        vec![Event::PointerMoved(from + vec2(50.0, 0.0))],
        vec![button(from + vec2(50.0, 0.0), false)],
    ] {
        scene.whole(events);
    }
    assert_eq!(scene.panel.width, widest - 50.0);
}

/// The edge says how wide the panel is and the least and the most it can be, and goes where
/// assistive technology asks, no further.
#[test]
fn assistive_technology_moves_the_edge() {
    use egui::accesskit::{Action, ActionData};
    let mut scene = Scene::open(fixture("energy.tickwave"), None, WIDE);
    scene.channels_open = true;
    let edge = |scene: &mut Scene, events: Vec<Event>| {
        scene.whole(events);
        let out = scene.whole_output(vec![]);
        let update = out.platform_output.accesskit_update.clone().unwrap();
        out.drop_without_applying_deltas();
        let mut nodes = update.nodes.into_iter();
        let edge = nodes.find(|(id, _)| *id == Size::edge().accesskit_id());
        let node = edge.unwrap().1;
        assert_eq!(node.label(), Some("Width of the panel"));
        (node.numeric_value().unwrap(), node.max_numeric_value())
    };
    let (width, most) = edge(&mut scene, vec![]);
    assert_eq!(width, 468.0);
    let most = most.unwrap();
    let step = |action| asked_of_the_edge(action, None);
    let set = |to| asked_of_the_edge(Action::SetValue, Some(ActionData::NumericValue(to)));
    for (events, to) in [
        (vec![step(Action::Increment); 2], 516.0),
        (vec![step(Action::Decrement)], 492.0),
        (vec![set(600.0)], 600.0),
        (vec![set(10.0)], 360.0),
        (vec![set(9000.0)], most),
    ] {
        assert_eq!(edge(&mut scene, events).0, to);
        assert_eq!(scene.panel.width, to as f32);
    }
}

/// What assistive technology sends to have the panel's edge do `action`.
fn asked_of_the_edge(
    action: egui::accesskit::Action,
    data: Option<egui::accesskit::ActionData>,
) -> Event {
    Event::AccessKitActionRequest(egui::accesskit::ActionRequest {
        action,
        target_tree: egui::accesskit::TreeId::ROOT,
        target_node: Size::edge().accesskit_id(),
        data,
    })
}

fn button(pos: egui::Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

/// A decoded item or a note clicked on the plot stands in the shelf, one in the place of the other,
/// and the item takes the place of a note's form, once the reader drops what they changed in it.
#[test]
fn a_click_on_the_plot_stands_what_is_there_in_the_shelf() {
    let (_dir, mut scene) = super::right_click::decoded();
    assert!(!scene.shelf.shows());
    let item = |scene: &mut Scene| {
        let at = scene.on_track("SWD");
        scene.click(at);
        // Later than a second click of a double one would come.
        scene.until("the item stands", |s| s.item().is_some() && s.shelf.shows());
        scene.whole(vec![]);
        scene.shelf.notes_stand()
    };
    let note = |scene: &mut Scene| {
        let at = scene.drawn("The <ack>");
        scene.click(at);
        scene.whole(vec![]);
        scene.shelf.notes_stand()
    };
    assert!(!item(&mut scene));
    assert!(note(&mut scene));
    assert!(!item(&mut scene));
    assert!(note(&mut scene));
    let changes = |scene: &mut Scene| {
        scene.press("Change the note");
        scene.begun();
    };
    changes(&mut scene);
    assert!(!item(&mut scene), "no changes");
    assert!(scene.annotating.writing.is_none());
    assert!(note(&mut scene));
    changes(&mut scene);
    scene.write_in_field(HERE, "typed");
    item(&mut scene);
    scene.press("Keep writing");
    assert_eq!(scene.written(HERE).value, "typed");
}

/// The corner's controls, the panel's and the shelf's are of one height.
#[test]
fn what_is_pressed_is_28_high() {
    let (_dir, mut scene) = super::right_click::decoded();
    scene.channels_open = true;
    for (list, controls) in [
        (List::Notes, &["New…"][..]),
        (
            List::Decoder("wire".into()),
            &[
                "Set up",
                "Copy what it shows",
                "Shut the list",
                "all",
                "this window",
            ],
        ),
    ] {
        scene.shelf.open(Some(list));
        scene.whole(vec![]);
        scene.whole(vec![]);
        let nodes = scene.seen().0;
        for control in ["identify-swd", "More for SWCLK"].iter().chain(controls) {
            let found = (nodes.iter())
                .filter(|n| n.role != egui::accesskit::Role::Label)
                .find(|n| n.label.split(':').next() == Some(*control));
            let at = found.unwrap_or_else(|| panic!("{control}")).rect;
            assert!((at.height() - 28.0).abs() < 0.6, "{control} {at:?}");
        }
    }
}
