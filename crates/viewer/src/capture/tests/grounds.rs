//! What the capture and what is round it are drawn on, and the grips on the panels' edges.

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

    /// The bars drawn in `colour`, a grip's thickness high or wide.
    fn bars(&self, colour: egui::Color32) -> Vec<egui::Rect> {
        let bar = |(fill, at): &&(egui::Color32, egui::Rect)| {
            *fill == colour && at.size().min_elem() == escapement_tickwave_egui::grip::THICK
        };
        self.boxes.iter().filter(bar).map(|b| b.1).collect()
    }
}

/// The capture alone is on `surface`: its rows, its notes and its time axis. The names, the cursors'
/// flags, the bar and the readout are on the page.
#[test]
fn the_capture_alone_is_on_the_sheet() {
    let size = egui::vec2(1440.0, 900.0);
    let mut scene = Scene::open(fixture("energy.tickwave"), None, size);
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

/// The panel and the shelf are raised, and the strip and the rows at the foot are on the page with
/// what is round the sheet, which stands off all of them as far.
#[test]
fn the_sheet_stands_off_the_panel_and_the_foot() {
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
    scene.tabs.show(Tab::Recording);
    scene.shelf.open(Some(List::Notes));
    scene.quiet();
    let day = day(&mut scene, vec![]);
    let head = "decoding.bundle.tickwave";
    for (on, ground) in [
        (head, DAY.raised),
        ("this window", DAY.raised),
        ("SWD", DAY.page),
        ("find", DAY.page),
        ("Measure", DAY.page),
        ("Clear", DAY.page),
    ] {
        assert_eq!(day.under(day.beside(on)), ground, "{on}");
    }
    let sheet = (day.boxes.iter())
        .filter(|(fill, _)| *fill == DAY.surface)
        .max_by(|a, b| a.1.area().total_cmp(&b.1.area()))
        .expect("the sheet")
        .1;
    let head = day.beside(head);
    let raised = (day.boxes.iter())
        .find(|(fill, at)| *fill == DAY.raised && at.contains(head))
        .expect("the panel")
        .1;
    let edge = raised.left() - crate::side::EDGE;
    assert_eq!(edge - sheet.right(), MARGIN, "beside");
    let gap = raised.bottom() - sheet.bottom();
    assert!((MARGIN..MARGIN + 2.0).contains(&gap), "under: {gap}");
}

/// The panel shows a grip in the middle of its edge, beside the plot and under it, which stands
/// out, longer, while the pointer is on that edge.
#[test]
fn the_panels_edge_shows_its_grip() {
    for (panel, size) in [
        ("beside", egui::vec2(1440.0, 900.0)),
        ("under", egui::vec2(640.0, 900.0)),
    ] {
        let mut scene = Scene::open(fixture("energy.tickwave"), None, size);
        scene.tabs.show(Tab::Recording);
        scene.settled();
        let beside = panel == "beside";
        // The rows' and the overview's are others, at the names and at the overview's ends.
        let middle = |bars: Vec<egui::Rect>| -> Vec<egui::Rect> {
            let mid = |b: &egui::Rect| match beside {
                true => b.center().x > size.x / 2.0 && b.height() > b.width() && b.height() > 30.0,
                false => b.width() > 30.0 && b.center().x > size.x / 3.0,
            };
            bars.into_iter().filter(mid).collect()
        };
        let long = |at: egui::Rect| at.size().max_elem();
        let rest = middle(day(&mut scene, vec![]).bars(DAY.rule));
        let [at] = rest[..] else {
            panic!("{panel}: {rest:?}");
        };
        let along = if beside {
            egui::vec2(1.0, 100.0)
        } else {
            egui::vec2(100.0, 1.0)
        };
        let edge = at.center() + along;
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
        assert!(long(lit) > long(at), "{panel}: longer");
    }
}

/// Move and Select are one choice of what a drag does: the one that holds is pressed in, and Select
/// pressed again is Move.
#[test]
fn a_drag_moves_or_selects() {
    let size = egui::vec2(1440.0, 900.0);
    let mut scene = Scene::open(fixture("energy.tickwave"), None, size);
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
