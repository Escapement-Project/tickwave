//! What the capture and what is round it are drawn on, and the grips on the panels' edges.

use escapement_tickwave_desktop::DAY;

use super::*;

/// What a frame drew by day: its filled boxes, last on top, its text, and what a reader hears.
struct Day {
    boxes: Vec<(egui::Color32, egui::Rect)>,
    texts: Vec<(String, egui::Rect)>,
    nodes: Vec<Node>,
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
        nodes: nodes_of(&out),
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

    /// The bars drawn in `colour`, a grip's thickness high.
    fn bars(&self, colour: egui::Color32) -> Vec<egui::Rect> {
        let bar = |(fill, at): &&(egui::Color32, egui::Rect)| {
            *fill == colour && at.height() == escapement_tickwave_egui::grip::THICK
        };
        self.boxes.iter().filter(bar).map(|b| b.1).collect()
    }
}

/// The capture alone is on `surface`: its rows, its notes and its time axis. The names, the cursors'
/// flags, the bar and the readout are on the page.
#[test]
fn the_capture_alone_is_on_the_sheet() {
    let size = egui::vec2(1440.0, 900.0);
    let mut scene = Scene::desktop(fixture("energy.tickwave"), None, size);
    for tick in [960_000, 1_440_000] {
        scene.cursors.place_at(tick);
    }
    scene.settled();
    let day = day(&mut scene, vec![]);
    for on in ["1 Marker 1", "10 ms"] {
        assert_eq!(day.under(day.beside(on)), DAY.surface, "{on}");
    }
    for round in ["under_range", "DIO0", "File", "10.00000 ms"] {
        assert_eq!(day.under(day.beside(round)), DAY.page, "{round}");
    }
    let flag = day.beside("A") - egui::vec2(10.0, 0.0);
    assert_eq!(day.under(flag), DAY.page, "beside A's flag");
}

/// Beside the decoder panel the sheet ends at the panel's edge, and goes down to the readout; the
/// panel's head is raised, and what is under it on the page.
#[test]
fn the_sheet_ends_at_the_decoder_panel() {
    if !generated("decoding.bundle.tickwave") {
        return;
    }
    let size = egui::vec2(1600.0, 900.0);
    let mut scene = Scene::desktop(fixture("decoding.bundle.tickwave"), None, size);
    scene.until("the decode", |s| {
        s.decoding
            .decode
            .as_ref()
            .is_some_and(|(d, _)| d.tracks_height() > 0.0)
    });
    let day = day(&mut scene, vec![]);
    let head = day.beside("Selected");
    assert_eq!(day.under(head), DAY.raised, "its head");
    let says = day.beside("Select an item on a track to see it here.");
    assert_eq!(day.under(says), DAY.page, "what is under it");
    let sheet = (day.boxes.iter())
        .filter(|(fill, _)| *fill == DAY.surface)
        .max_by(|a, b| a.1.area().total_cmp(&b.1.area()))
        .expect("the sheet")
        .1;
    let raised = (day.boxes.iter())
        .find(|(fill, at)| *fill == DAY.raised && at.contains(head))
        .expect("the head")
        .1;
    assert_eq!(sheet.right(), raised.left(), "where they meet");
    let clear = (day.nodes.iter()).find(|n| n.label == "Clear");
    let clear = clear.expect("the readout's Clear").rect;
    let gap = clear.top() - sheet.bottom();
    assert!((0.0..=16.0).contains(&gap), "{sheet} above {clear}");
}

/// Each panel under the capture shows a grip on its top edge, which stands out, longer, while the
/// pointer is on that edge.
#[test]
fn a_panels_edge_shows_its_grip() {
    type Open = fn(&mut Scene);
    let panels: [(&str, Open); 2] = [
        ("Annotations", |s| s.navigating.navigation.open = true),
        ("Recording details", |s| s.details_open = true),
    ];
    for (panel, open) in panels {
        let size = egui::vec2(1440.0, 900.0);
        let mut scene = Scene::desktop(fixture("energy.tickwave"), None, size);
        open(&mut scene);
        scene.settled();
        // Its height is a point off until it has been drawn a few times.
        for _ in 0..4 {
            scene.whole_output(vec![]).drop_without_applying_deltas();
        }
        // The rows' and the overview's are others: a panel's is in the window's middle.
        let middle = |bars: Vec<egui::Rect>| -> Vec<egui::Rect> {
            let mid = |b: &egui::Rect| (b.center().x - size.x / 2.0).abs() < 8.0;
            bars.into_iter().filter(mid).collect()
        };
        let rest = middle(day(&mut scene, vec![]).bars(DAY.rule));
        let [at] = rest[..] else {
            panic!("{panel}: {rest:?}");
        };
        let edge = egui::pos2(at.left() - 100.0, at.top() - 1.0);
        for _ in 0..2 {
            let on = vec![egui::Event::PointerMoved(edge)];
            scene.whole_output(on).drop_without_applying_deltas();
        }
        let day = day(&mut scene, vec![]);
        assert_eq!(middle(day.bars(DAY.rule)), [], "{panel}: at rest no more");
        let lit = middle(day.bars(DAY.ink));
        let [lit] = lit[..] else {
            panic!("{panel}: lit {lit:?}");
        };
        assert_eq!(lit.center(), at.center(), "{panel}: it stays where it is");
        assert!(lit.width() > at.width(), "{panel}: longer");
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
