//! File's "Save a picture…": which frame it takes, and which part of it.

use egui::{Color32, ColorImage};

use super::*;
use crate::picture::png;

/// A window whose every pixel says where it is.
fn mapped([w, h]: [usize; 2]) -> ColorImage {
    let at = |i: usize| {
        let (x, y) = (i % w, i / w);
        Color32::from_rgb(x as u8, y as u8, (x >> 8 | (y >> 8) << 4) as u8)
    };
    ColorImage::new([w, h], (0..w * h).map(at).collect())
}

/// Where `p` is in a window `mapped`.
fn place(p: Color32) -> egui::Pos2 {
    let [r, g, b] = [p.r(), p.g(), p.b()].map(usize::from);
    egui::pos2((r | (b & 15) << 8) as f32, (g | (b >> 4) << 8) as f32)
}

struct Taken {
    /// The part of the window the picture is of, in points.
    of: egui::Rect,
    /// What the frame it was taken from wrote, and where.
    texts: Vec<(String, egui::Rect)>,
    /// How many grips it drew.
    grips: usize,
}

/// The grips `out` drew: a height's or an edge's bars, in the palette's own colour at rest.
fn grips(scene: &Scene, out: &egui::FullOutput) -> usize {
    let palette = Palette::from_visuals(&scene.ctx.style_of(egui::Theme::Light).visuals);
    (out.shapes.iter())
        .filter(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.fill == palette.grip))
        .count()
}

/// File's entry taken with the pointer on it, over the plot, and the frame it asked the window for.
fn taken(scene: &mut Scene) -> Taken {
    for label in ["File", "Save a picture…"] {
        scene.press(label);
    }
    assert!(scene.ctx.pointer_hover_pos().is_some());
    for _ in 0..5 {
        let out = scene.whole_output(vec![]);
        let commands = &out.viewport_output[&egui::ViewportId::ROOT].commands;
        let asked = commands.iter().find_map(|c| match c {
            egui::ViewportCommand::Screenshot(callback) => Some(callback.clone()),
            _ => None,
        });
        let texts = (out.shapes.iter())
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((
                    t.galley.text().replace('\u{a0}', " "),
                    t.visual_bounding_rect(),
                )),
                _ => None,
            })
            .collect();
        let grips = grips(scene, &out);
        out.drop_without_applying_deltas();
        let Some(callback) = asked else { continue };
        assert_eq!(scene.ctx.pointer_hover_pos(), None, "the pointer is gone");
        assert!(scene.picture.take().is_none(), "the window hasn't answered");
        let size = [scene.size.x, scene.size.y].map(|n| n as usize);
        callback.complete(Arc::new(mapped(size)));
        let picture = scene.picture.take().expect("a picture");
        assert!(scene.picture.take().is_none(), "one picture an ask");
        let ends = [picture.pixels[0], *picture.pixels.last().unwrap()].map(place);
        let of = egui::Rect::from_min_max(ends[0], ends[1] + egui::vec2(1.0, 1.0));
        assert_eq!([of.width(), of.height()], picture.size.map(|n| n as f32));
        return Taken { of, texts, grips };
    }
    panic!("no picture asked for");
}

impl Taken {
    /// Whether what the frame wrote as `text` is in the picture, whole; None where it wrote none.
    fn holds(&self, text: &str) -> Option<bool> {
        let (_, at) = self.texts.iter().find(|(t, _)| t == text)?;
        Some(self.of.contains_rect(*at))
    }
}

#[test]
fn a_picture_is_the_plot_alone_once_the_menu_has_closed() {
    let mut scene = Scene::measured(
        "identify-swd.tickwave",
        [100_000_000, 200_000_000],
        // The list takes no more than half of it, and the rows named have to be in sight.
        egui::vec2(1200.0, 1000.0),
    );
    scene.quiet();
    let t = taken(&mut scene);
    for name in ["SWCLK", "SWDIO", "200 ms"] {
        assert_eq!(t.holds(name), Some(true), "{name} in {:?}", t.of);
    }
    for around in ["File", "A to B", "Recording"] {
        assert_eq!(t.holds(around), Some(false), "{around} in {:?}", t.of);
    }
    assert_eq!(t.holds("Save a picture…"), None, "the menu has closed");
}

/// What only the pointer needs is no part of a picture: the frame it is taken from leaves the plot's
/// grips out, and the frame after it has them again.
#[test]
fn a_picture_has_no_grips() {
    let mut scene = Scene::open(
        fixture("identify-swd.tickwave"),
        None,
        egui::vec2(1200.0, 700.0),
    );
    scene.quiet();
    let shown = |scene: &mut Scene| {
        let out = scene.whole_output(vec![]);
        let grips = grips(scene, &out);
        out.drop_without_applying_deltas();
        grips
    };
    let before = shown(&mut scene);
    assert!(before >= 2, "{before} grips, two rows' heights");
    assert_eq!(taken(&mut scene).grips, 0);
    assert_eq!(shown(&mut scene), before);
}

#[test]
fn a_picture_takes_the_decoded_tracks_and_leaves_the_shelf() {
    if !generated("decoding.bundle.tickwave") {
        return;
    }
    let size = egui::vec2(1600.0, 900.0);
    let mut scene = Scene::open(fixture("decoding.bundle.tickwave"), None, size);
    scene.state.window = Window::At(377_000_000..377_600_000);
    scene.until("the decode", |s| {
        s.decoding.decode.as_ref().is_some_and(|(d, _)| {
            matches!(d.progress(), escapement_tickwave_egui::Progress::Running(_))
        })
    });
    // The decoder's every row, which start folded into one.
    let (_, state) = scene.decoding.decode.as_mut().unwrap();
    state.open(vec!["wire".to_string()]);
    scene.shelf.open(Some(List::Decoder("wire".into())));
    scene.panel.shelf = Some(200.0);
    let t = taken(&mut scene);
    for track in ["SWD", "transfers", "errors"] {
        assert_eq!(t.holds(track), Some(true), "{track} in {:?}", t.of);
    }
    assert_eq!(
        t.holds("this window"),
        Some(false),
        "the shelf in {:?}",
        t.of
    );
}

/// The lane says so where its notes lie on no channel shown: a picture doesn't.
#[test]
fn a_picture_doesnt_say_that_the_lane_holds_no_notes() {
    let (_dir, recording) = identify_copy(false);
    let hand = format!(
        "format = \"tickwave-annotations/1\"\nrecording_id = \"{CONTENT}\"\n\n\
         [[annotation]]\nid = \"data\"\nstart = 377000000\nchannels = [\"SWDIO\"]\n"
    );
    fs::write(sidecar::beside(&recording), hand).unwrap();
    let mut scene = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    scene.catalogued();
    let data = (scene.named().iter()).position(|c| c.name == "SWDIO");
    scene.rows.set(data.unwrap(), false);
    scene.until("the view's answer", |s| {
        s.viewer_answered() && !s.viewer_busy()
    });
    let said = |scene: &mut Scene| {
        scene.whole(vec![]);
        scene.seen().1.iter().any(|(w, _)| w == EMPTY_LANE)
    };
    let t = Instant::now();
    while !said(&mut scene) {
        assert!(t.elapsed() < HANGS, "the lane's words");
        std::thread::sleep(Duration::from_millis(2));
    }
    let t = taken(&mut scene);
    assert_eq!(t.holds(EMPTY_LANE), None, "{:?}", t.of);
    assert!(said(&mut scene), "again in the next frame");
    assert_eq!(t.holds("SWCLK"), Some(true), "{:?}", t.of);
}

#[test]
fn no_picture_without_a_plot() {
    let mut scene = Scene::open(
        fixture("identify-swd.tickwave"),
        None,
        egui::vec2(1200.0, 700.0),
    );
    scene.rows.lanes.clear();
    scene.press("File");
    let (nodes, _) = scene.seen();
    let item = nodes.iter().find(|n| n.label == "Save a picture…").unwrap();
    assert!(item.off);
}

#[test]
fn a_picture_is_written_as_the_window_painted_it() {
    let mut picture = mapped([300, 2]);
    // A window may hold any alpha.
    picture.pixels[1] = Color32::from_rgba_premultiplied(10, 20, 30, 40);
    let bytes = png(&picture).unwrap();
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    let mut read = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut read).unwrap();
    assert_eq!(
        (info.width, info.height, info.color_type),
        (300, 2, png::ColorType::Rgb)
    );
    let want = picture.pixels.iter().flat_map(|p| [p.r(), p.g(), p.b()]);
    assert!(read.into_iter().eq(want));
}
