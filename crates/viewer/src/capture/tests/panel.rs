//! The panel at the right, the strip of tabs that opens it, and the room the two leave the plot.

use super::*;
use crate::side::Seat;
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, Rect, Vec2, pos2, vec2};

const WIDE: Vec2 = vec2(1440.0, 900.0);
/// Too low and too narrow for a panel beside the plot or under it.
const SMALL: Vec2 = vec2(700.0, 600.0);

/// The strip's tabs: each one's words, its place, and whether it is the one open.
fn strip(scene: &mut Scene) -> Vec<(String, Rect, bool)> {
    let out = scene.whole_output(vec![]);
    let update = out.platform_output.accesskit_update.as_ref().unwrap();
    let edge = scene.size.x - crate::side::STRIP;
    let mut tabs: Vec<_> = (update.nodes.iter())
        .filter(|(_, n)| n.role() == Role::Tab)
        .filter_map(|(_, n)| {
            let at = testing::rect(n.bounds()?);
            Some((n.label()?.to_owned(), at, n.is_selected() == Some(true)))
        })
        .filter(|(_, at, _)| at.left() >= edge)
        .collect();
    out.drop_without_applying_deltas();
    tabs.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
    tabs
}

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

#[test]
fn a_press_on_a_tab_opens_it_and_another_press_closes_it() {
    let mut scene = Scene::open(fixture("energy.tickwave"), None, WIDE);
    scene.quiet();
    let was = strip(&mut scene);
    let places: Vec<Rect> = was.iter().map(|t| t.1).collect();
    assert_eq!(was.iter().filter(|t| t.2).count(), 0, "none at first");
    let alone = plot(&mut scene);
    for (k, tab) in Tab::ALL.into_iter().enumerate() {
        scene.click(places[k].center());
        let now = strip(&mut scene);
        assert_eq!(now.iter().map(|t| t.1).collect::<Vec<_>>(), places);
        let open: Vec<_> = (now.iter()).filter(|t| t.2).map(|t| &t.0[..]).collect();
        assert_eq!(open, [tab.words()]);
        assert!(plot(&mut scene).right() < alone.right() - 400.0, "{tab:?}");
    }
    scene.click(places[2].center());
    assert_eq!(scene.tab(), None);
    assert_eq!(strip(&mut scene), was);
    assert_eq!(plot(&mut scene), alone);
}

/// Tab comes to the strip once and leaves it with the next press; ↑ and ↓ go through it, round its
/// ends, and open nothing; Enter opens the tab they came to and closes it.
#[test]
fn the_strip_is_one_tab_stop_which_the_arrows_go_through() {
    let mut scene = Scene::open(fixture("energy.tickwave"), None, WIDE);
    scene.quiet();
    let named = |l: &Option<String>| Tab::ALL.iter().any(|t| l.as_deref() == Some(t.words()));
    let mut stops = Vec::new();
    for _ in 0..60 {
        scene.whole(vec![pressed(Key::Tab)]);
        stops.push(focused(&mut scene));
    }
    let round = (stops.iter().skip(1))
        .position(|s| *s == stops[0])
        .expect("round the window");
    let of_strip = stops[..=round].iter().filter(|l| named(l)).count();
    assert_eq!(of_strip, 1, "{:?}", &stops[..=round]);

    scene.focus_on(pressed(Key::Tab), "Channels");
    for (key, to) in [
        (Key::ArrowDown, "Measure"),
        (Key::ArrowUp, "Channels"),
        (Key::ArrowUp, "Recording"),
        (Key::ArrowDown, "Channels"),
        (Key::End, "Recording"),
        (Key::Home, "Channels"),
        (Key::ArrowDown, "Measure"),
    ] {
        scene.whole(vec![pressed(key)]);
        scene.whole(vec![]);
        assert_eq!(focused(&mut scene).as_deref(), Some(to), "{key:?}");
        assert_eq!(scene.tab(), None, "{key:?} opens nothing");
    }
    for open in [Some(Tab::Measure), None] {
        scene.whole(vec![pressed(Key::Enter)]);
        scene.whole(vec![]);
        assert_eq!(scene.tab(), open);
        assert_eq!(focused(&mut scene).as_deref(), Some("Measure"));
    }
}

/// From whatever of a tab has the focus, Escape gives it to the plot: the panel stays beside it,
/// and goes where it lies over it.
#[test]
fn escape_in_the_panel_goes_back_to_the_plot() {
    let first = [
        (Tab::Channels, "More for SWCLK"),
        (Tab::Measure, "Channel for periods"),
    ];
    for size in [WIDE, SMALL] {
        for (tab, control) in first {
            let mut scene = Scene::open(fixture("identify-swd.tickwave"), None, size);
            scene.cursors.place_at(377_100_000);
            scene.state.selection = Some(377_100_000..377_130_000);
            scene.tabs.show(tab);
            scene.quiet();
            scene.focus_on(pressed(Key::Tab), control);
            scene.whole(vec![pressed(Key::Escape)]);
            scene.whole(vec![]);
            let on = focused(&mut scene);
            assert!(
                on.as_deref().is_some_and(|l| l.starts_with("Plot.")),
                "{size:?} {tab:?}: {on:?}"
            );
            let stays = (size == WIDE).then_some(tab);
            assert_eq!(scene.tab(), stays, "{size:?}");
            assert!(scene.cursors.ticks()[0].is_some(), "not the plot's Escape");
        }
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
    scene.tabs.show(Tab::Channels);
    scene.quiet();
    scene.focus_on(pressed(Key::Tab), "View");
    scene.whole(vec![pressed(Key::Escape)]);
    scene.whole(vec![]);
    assert_eq!(focused(&mut scene), None, "from the bar it lets go");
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
        let (left, plot) = (w - crate::side::STRIP, room.capture);
        assert_eq!(room.strip.left(), left);
        assert_eq!(room.foot.top(), 46.0 + h - FOOT);
        match seat {
            Seat::Beside => {
                assert!(plot.width() >= 480.0 && panel.width() >= 360.0);
                assert_eq!(plot.width() + edge.width() + panel.width(), left);
            }
            Seat::Under => {
                assert!(plot.height() >= keeps && panel.height() >= 240.0);
                assert_eq!((plot.width(), panel.width()), (left, left));
            }
            Seat::Over => assert_eq!(panel, plot),
        }
        seat
    };
    assert_eq!(seat(1440.0, 850.0), Seat::Beside);
    assert_eq!(seat(1100.0, 650.0), Seat::Beside);
    // The strip's 84, the panel's least, its edge, and the plot's least with room round it.
    assert_eq!(seat(957.0, 550.0), Seat::Beside);
    assert_eq!(seat(956.0, 550.0), Seat::Under);
    // The foot's 42, the edge, 240, and what the plot keeps.
    assert_eq!(seat(700.0, 521.0), Seat::Under);
    assert_eq!(seat(700.0, 520.0), Seat::Over);
}

/// Wherever rows show, 160 points of them do, whatever tab is open.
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
            scene.tabs.close();
            scene.quiet();
            let alone = rows(&mut scene, row).expect("the rows");
            assert!(alone.height() >= 160.0, "{name} {size:?}: {alone:?}");
            for tab in Tab::ALL {
                scene.tabs.show(tab);
                for _ in 0..3 {
                    scene.whole(vec![]);
                }
                let left = rows(&mut scene, row);
                assert!(size != SMALL || left.is_none(), "{name} {tab:?}: {left:?}");
                if let Some(left) = left {
                    assert!(left.height() >= 160.0, "{name} {size:?} {tab:?}: {left:?}");
                    under += (size.x == 700.0) as usize;
                }
            }
        }
    }
    assert!(under > 10, "{under}");
}

/// The pointer takes the edge where it is and the panel's width follows it, within what leaves the
/// plot its room; every tab has that width.
#[test]
fn a_drag_of_the_edge_sets_the_width_of_every_tab() {
    let mut scene = Scene::open(fixture("energy.tickwave"), None, WIDE);
    scene.tabs.show(Tab::Channels);
    scene.quiet();
    assert_eq!(scene.panel.width, 468.0);
    let edge = |scene: &Scene| WIDE.x - crate::side::STRIP - scene.panel.width - 4.5;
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
    scene.tabs.show(Tab::Recording);
    assert_eq!(plot(&mut scene), left);
    // A width kept from a wider window: the drag starts from what this one shows.
    scene.panel.width = 5000.0;
    scene.quiet();
    let from = pos2(WIDE.x - crate::side::STRIP - widest - 4.5, 400.0);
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
    scene.tabs.show(Tab::Measure);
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

/// The readings between the cursors are read for Measure alone: with it shut, nothing asks for
/// them.
#[test]
fn a_shut_measure_tab_reads_nothing() {
    let mut scene = Scene::energy(WIDE);
    scene.cursors.place_at(500_000);
    scene.cursors.place_at(1_500_000);
    for tab in [None, Some(Tab::Channels), Some(Tab::Recording)] {
        scene.tabs.open = tab;
        for _ in 0..5 {
            scene.whole(vec![]);
            assert!(scene.measurements.at_rest(), "{tab:?}");
        }
    }
    scene.tabs.show(Tab::Measure);
    scene.whole(vec![]);
    assert!(!scene.measurements.at_rest(), "open, it reads");
    scene.settled();
    scene.tabs.show(Tab::Channels);
    scene.whole(vec![]);
    assert!(scene.measurements.at_rest(), "left, it stops");
}

/// Where a tab was scrolled to is there when it is shown again.
#[test]
fn a_tab_keeps_its_scroll_while_another_shows() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let size = vec2(1440.0, 420.0);
    let mut scene = Scene::open(fixture("identify-swd.tickwave"), None, size);
    scene.tabs.show(Tab::Recording);
    scene.quiet();
    let details = |scene: &mut Scene| -> Vec<(String, Rect)> {
        let of_tab = Rect::from_min_max(pos2(900.0, 100.0), pos2(1340.0, 340.0));
        let mut rows = scene.seen().1;
        rows.retain(|(_, at)| of_tab.contains_rect(*at));
        rows
    };
    let was = details(&mut scene);
    scene.turn(pos2(1200.0, 200.0), -60.0);
    let turned = details(&mut scene);
    assert!(turned.len() > 3 && turned != was, "{turned:?}");
    scene.tabs.show(Tab::Measure);
    scene.whole(vec![]);
    assert_ne!(details(&mut scene), turned, "another shows");
    scene.tabs.close();
    scene.whole(vec![]);
    scene.tabs.show(Tab::Recording);
    scene.whole(vec![]);
    assert_eq!(details(&mut scene), turned);
}

/// The bar's controls, the panel's and the shelf's are of one height.
#[test]
fn what_is_pressed_is_28_high() {
    let (_dir, mut scene) = super::right_click::decoded();
    scene.tabs.show(Tab::Channels);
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
        for control in ["File", "Move", "Select", "More for SWCLK"]
            .iter()
            .chain(controls)
        {
            let found = (nodes.iter())
                .filter(|n| n.role != egui::accesskit::Role::Label)
                .find(|n| n.label.split(':').next() == Some(*control));
            let at = found.unwrap_or_else(|| panic!("{control}")).rect;
            assert!((at.height() - 28.0).abs() < 0.6, "{control} {at:?}");
        }
    }
}
