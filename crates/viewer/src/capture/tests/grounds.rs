//! What the capture and what is round it are drawn on.

use escapement_tickwave_desktop::DAY;

use super::*;
use crate::capture::body::MARGIN;

/// What a frame drew by day: its filled boxes, last on top, and its text.
struct Day {
    boxes: Vec<(egui::Color32, egui::Rect)>,
    texts: Vec<(String, egui::Rect)>,
}

fn day(scene: &mut Scene, events: Vec<egui::Event>) -> Day {
    scene.ctx.set_theme(egui::Theme::Light);
    let out = scene.whole_in(&Palette::from(&DAY), events);
    fn boxes(shape: &egui::Shape, into: &mut Vec<(egui::Color32, egui::Rect)>) {
        match shape {
            egui::Shape::Rect(r) => into.push((r.fill, r.rect)),
            egui::Shape::Vec(all) => all.iter().for_each(|s| boxes(s, into)),
            _ => {}
        }
    }
    let mut drawn = Day {
        boxes: vec![],
        texts: vec![],
    };
    for clipped in &out.shapes {
        let from = drawn.boxes.len();
        boxes(&clipped.shape, &mut drawn.boxes);
        for (_, at) in &mut drawn.boxes[from..] {
            *at = at.intersect(clipped.clip_rect);
        }
        if let egui::Shape::Text(t) = &clipped.shape {
            let at = t.visual_bounding_rect();
            drawn
                .texts
                .push((t.galley.text().replace('\u{a0}', " "), at));
        }
    }
    out.drop_without_applying_deltas();
    drawn
}

impl Day {
    /// The colour under `at`: the last opaque box's there, or the page the window lays.
    fn under(&self, at: egui::Pos2) -> egui::Color32 {
        let there =
            |(fill, rect): &&(egui::Color32, egui::Rect)| fill.is_opaque() && rect.contains(at);
        (self.boxes.iter().rfind(there)).map_or(DAY.page, |b| b.0)
    }

    /// Just off the left end of the text `words`, where its ground shows.
    fn beside(&self, words: &str) -> egui::Pos2 {
        let (_, at) = (self.texts.iter())
            .find(|(t, _)| t == words)
            .unwrap_or_else(|| panic!("no {words} in {:?}", self.texts));
        at.left_center() - egui::vec2(3.0, 0.0)
    }
}

/// The capture alone is on `surface`: its rows, its notes and its time axis. The names, the cursors'
/// flags and the recording's name are on the page.
#[test]
fn the_capture_alone_is_on_the_sheet() {
    let size = egui::vec2(1440.0, 900.0);
    let mut scene = Scene::open(fixture("energy.tickwave"), None, size);
    for tick in [960_000, 1_440_000] {
        scene.cursors.place_at(tick);
    }
    scene.quiet();
    let day = day(&mut scene, vec![]);
    for on in ["1 Marker 1", "10 ms"] {
        assert_eq!(day.under(day.beside(on)), DAY.surface, "{on}");
    }
    for round in ["under_range", "DIO0", "energy"] {
        assert_eq!(day.under(day.beside(round)), DAY.page, "{round}");
    }
    let flag = day.beside("A 10.00000 ms") - egui::vec2(10.0, 0.0);
    assert_eq!(day.under(flag), DAY.page, "beside A's flag");
}

/// The shelf is raised, and the rows at the foot are on the page with what is round the sheet, which
/// stands off the shelf.
#[test]
fn the_shelf_is_raised_and_the_foot_is_on_the_page() {
    if !generated("decoding.bundle.tickwave") {
        return;
    }
    let size = egui::vec2(1600.0, 900.0);
    let mut scene = Scene::open(fixture("decoding.bundle.tickwave"), None, size);
    scene.until("the decode", |s| {
        s.decoding.decode.as_ref().is_some_and(|(d, _)| {
            matches!(d.progress(), escapement_tickwave_egui::Progress::Running(_))
        })
    });
    scene.shelf.open(Some(List::Notes));
    scene.quiet();
    let day = day(&mut scene, vec![]);
    for (on, ground) in [
        ("this window", DAY.raised),
        ("SWD", DAY.page),
        ("find", DAY.page),
    ] {
        assert_eq!(day.under(day.beside(on)), ground, "{on}");
    }
    let sheet = (day.boxes.iter())
        .filter(|(fill, _)| *fill == DAY.surface)
        .max_by(|a, b| a.1.area().total_cmp(&b.1.area()))
        .expect("the sheet")
        .1;
    let words = day.beside("this window");
    let raised = (day.boxes.iter())
        .find(|(fill, at)| *fill == DAY.raised && at.contains(words))
        .expect("the shelf")
        .1;
    let gap = raised.top() - sheet.bottom();
    assert!(gap >= MARGIN, "over it: {gap}");
}
