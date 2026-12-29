//! The room the plot and the shelf under it have.

use super::*;
use crate::capture::body::MARGIN;
use egui::{Key, Rect, Vec2, vec2};

const WIDE: Vec2 = vec2(1440.0, 900.0);
const SMALL: Vec2 = vec2(700.0, 600.0);

/// What has the focus, by its words.
fn focused(scene: &mut Scene) -> Option<String> {
    let nodes = scene.seen().0;
    nodes.into_iter().find(|n| n.focused).map(|n| n.label)
}

/// The clip the first row's `name` is drawn in, which is the room the rows show in.
fn rows(scene: &mut Scene, name: &str) -> Option<Rect> {
    let out = scene.whole_output(vec![]);
    let row = out.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == name => {
            (s.clip_rect.left() == MARGIN).then_some(s.clip_rect)
        }
        _ => None,
    });
    out.drop_without_applying_deltas();
    row
}

/// From whatever of the shelf has the focus, Escape gives it to the plot, its list as it was. From the
/// recording's name it lets go.
#[test]
fn escape_in_the_shelf_goes_back_to_the_plot() {
    let mut scene = Scene::open(fixture("identify-swd.tickwave"), None, WIDE);
    scene.place_cursors([377_100_000, 377_130_000]);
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
    assert!(scene.cursors.ticks()[0].is_some(), "not the plot's Escape");

    let mut scene = Scene::open(fixture("identify-swd.tickwave"), None, WIDE);
    scene.quiet();
    scene.focus_on(pressed(Key::Tab), "identify-swd");
    scene.whole(vec![pressed(Key::Escape)]);
    scene.whole(vec![]);
    assert_eq!(focused(&mut scene), None, "from the name it lets go");
}

/// However small the window, 160 points of the rows show.
#[test]
fn the_rows_keep_their_room() {
    let recordings = [
        ("identify-swd.tickwave", "SWCLK"),
        ("swd-long.bundle.tickwave", "SWCLK"),
        ("energy.tickwave", "V"),
    ];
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
        }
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

/// The corner's controls and the shelf's are of one height.
#[test]
fn what_is_pressed_is_28_high() {
    let (_dir, mut scene) = super::right_click::decoded();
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
        for control in ["identify-swd"].iter().chain(controls) {
            let found = (nodes.iter())
                .filter(|n| n.role != egui::accesskit::Role::Label)
                .find(|n| n.label.split(':').next() == Some(*control));
            let at = found.unwrap_or_else(|| panic!("{control}")).rect;
            assert!((at.height() - 28.0).abs() < 0.6, "{control} {at:?}");
        }
    }
}
