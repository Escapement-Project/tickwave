//! What a frame's words are drawn on.

use escapement_tickwave_desktop::DAY;

use super::*;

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

/// Move and Select are one choice of what a drag does: the one that holds is pressed in, and Select
/// pressed again is Move.
#[test]
fn a_drag_moves_or_selects() {
    let size = egui::vec2(1440.0, 900.0);
    let mut scene = Scene::desktop(fixture("energy.tickwave"), None, size);
    scene.settled();
    assert!(!scene.state.select_mode);
    for (press, selects) in [
        ("Move", false),
        ("Select", true),
        ("Move", false),
        ("Select", true),
        ("Select", false),
    ] {
        scene.press(press);
        // Off the button, whose ground the pointer washes.
        let off = vec![egui::Event::PointerGone];
        scene.whole_output(off).drop_without_applying_deltas();
        assert_eq!(scene.state.select_mode, selects, "after {press}");
        let day = day(&mut scene, vec![]);
        for (words, on) in [("Move", !selects), ("Select", selects)] {
            let ground = if on { DAY.ink } else { DAY.raised };
            assert_eq!(
                day.under(day.beside(words)),
                ground,
                "{words} after {press}"
            );
        }
    }
}
