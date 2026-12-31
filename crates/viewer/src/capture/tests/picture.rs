//! File's "Save a picture…": which frame it takes, and which part of it.

use egui::{Color32, ColorImage, Key};
use escapement_tickwave_egui::Expected;

use super::*;
use crate::figure::Figure;
use crate::picture::{Taken, png};
use crate::testing::asks_for_picture;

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

pub(super) struct Pictured {
    /// The part of the window the picture is of, in points.
    of: egui::Rect,
    /// What the frame it was taken from wrote, and where.
    texts: Vec<(String, egui::Rect)>,
    /// How many grips it drew.
    grips: usize,
    figure: Option<Figure>,
}

/// The grips `out` drew: a height's or an edge's bars, in the palette's own colour at rest.
fn grips(scene: &Scene, out: &egui::FullOutput) -> usize {
    let palette = Palette::from_visuals(&scene.ctx.style_of(egui::Theme::Light).visuals);
    (out.shapes.iter())
        .filter(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.fill == palette.grip))
        .count()
}

/// The sheet's entry taken with the pointer on it, over the plot, and the frame the window gives:
/// the one it paints after that which asked.
pub(super) fn taken(scene: &mut Scene) -> Pictured {
    let name = scene.capture.name();
    scene.press(name.strip_suffix(".tickwave").unwrap_or(&name));
    scene.focus_on(pressed(Key::Tab), "Save a picture of this window…");
    let over = scene.size.to_pos2() * 0.6;
    scene.whole(vec![egui::Event::PointerMoved(over)]);
    let out = scene.whole_output(vec![pressed(Key::Enter)]);
    let asked = asks_for_picture(&out);
    out.drop_without_applying_deltas();
    let callback = asked.expect("a picture asked for");
    assert!(scene.ctx.pointer_hover_pos().is_some());

    let out = scene.whole_output(vec![]);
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
    assert_eq!(scene.ctx.pointer_hover_pos(), None, "the pointer is gone");
    scene.whole(vec![]);
    assert!(scene.picture.take().is_none(), "the window hasn't answered");
    let size = [scene.size.x, scene.size.y].map(|n| n as usize);
    callback.complete(Arc::new(mapped(size)));
    let Taken {
        image: picture,
        figure,
    } = scene.picture.take().expect("a picture");
    assert!(scene.picture.take().is_none(), "one picture an ask");
    let ends = [picture.pixels[0], *picture.pixels.last().unwrap()].map(place);
    let of = egui::Rect::from_min_max(ends[0], ends[1] + egui::vec2(1.0, 1.0));
    assert_eq!([of.width(), of.height()], picture.size.map(|n| n as f32));
    Pictured {
        of,
        texts,
        grips,
        figure,
    }
}

impl Pictured {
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
    for around in ["+ Row", "A to B", "identify-swd"] {
        assert_eq!(t.holds(around), Some(false), "{around} in {:?}", t.of);
    }
    let entry = "Save a picture of this window…";
    assert_eq!(t.holds(entry), None, "the sheet has shut");
    assert_eq!(t.holds("Note"), None, "it has nothing to press");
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

/// Where another tab is drawn in the frame that the window gives, it's asked again for the next.
#[test]
fn a_picture_is_of_its_own_capture() {
    let recording = fixture("identify-swd.tickwave");
    let mut scene = Scene::open(recording, None, egui::vec2(1200.0, 700.0));
    scene.quiet();
    // The frame it is asked for in, and the other tab's.
    scene.capture.picture.ask(&scene.ctx);
    for _ in 0..2 {
        let out = scene.ctx.run_ui(egui::RawInput::default(), |_| {});
        out.drop_without_applying_deltas();
    }
    let mut asks = |takes: bool| {
        let out = scene.whole_output(vec![]);
        let (asks, grips) = (asks_for_picture(&out).is_some(), grips(&scene, &out));
        out.drop_without_applying_deltas();
        assert_eq!(grips == 0, takes);
        asks
    };
    assert!(asks(false));
    assert!(!asks(true));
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
    state.open(Some(vec!["wire".to_string()]));
    scene.shelf.open(Some(List::Decoder("wire".into())));
    scene.tall = Some(200.0);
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
    let data = (scene.channels.iter()).position(|c| c.name == "SWDIO");
    scene.rows.set(data.unwrap(), false);
    scene.until("the view's answer", |s| {
        s.viewer_answered() && !s.viewer_busy()
    });
    let said = |scene: &mut Scene| {
        scene.whole(vec![]);
        scene
            .seen()
            .1
            .iter()
            .any(|(w, _)| w == EMPTY_LANE.english())
    };
    let t = Instant::now();
    while !said(&mut scene) {
        assert!(t.elapsed() < HANGS, "the lane's words");
        std::thread::sleep(Duration::from_millis(2));
    }
    let t = taken(&mut scene);
    assert_eq!(t.holds(EMPTY_LANE.english()), None, "{:?}", t.of);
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
    scene.press("identify-swd");
    let (nodes, _) = scene.seen();
    let entry = |n: &&Node| n.label == "Save a picture of this window…";
    let item = nodes.iter().find(entry).unwrap();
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

/// What an SVG writes in the faces of its rows' names, from the top: each with where its middle is, in
/// points.
pub(super) fn names(svg: &str) -> Vec<(String, f32)> {
    let named = svg.lines().filter(|l| l.contains(" t600\""));
    let name = |l: &str| {
        let y = l.split_once(" y=\"").unwrap().1.split_once('"').unwrap().0;
        let says = l.split_once('>').unwrap().1.split_once('<').unwrap().0;
        (says.to_owned(), y.parse::<f32>().unwrap() / 2.0)
    };
    let mut names: Vec<_> = named.map(name).collect();
    names.sort_by(|a, b| a.1.total_cmp(&b.1));
    names
}

fn says(svg: &str, words: &str) -> bool {
    svg.replace('\u{a0}', " ").contains(&format!(">{words}<"))
}

impl Pictured {
    pub(super) fn svg(&mut self) -> String {
        self.figure.take().expect("a figure").svg().unwrap()
    }

    /// Where the frame wrote each of `names` first, from the top.
    fn wrote(&self, names: &[(String, f32)]) -> Vec<(String, f32)> {
        let at = |(name, _): &(String, f32)| {
            let (_, at) = self.texts.iter().find(|(t, _)| t == name)?;
            Some((name.clone(), at.center().y))
        };
        let mut wrote: Vec<_> = names.iter().filter_map(at).collect();
        wrote.sort_by(|a, b| a.1.total_cmp(&b.1));
        wrote
    }
}

/// `scene`'s decoder of id `wire`, once it runs, opened to its every row or shut.
fn opened(scene: &mut Scene, open: bool) {
    scene.until("the decode", |s| {
        s.decoding.decode.as_ref().is_some_and(|(d, _)| {
            matches!(d.progress(), escapement_tickwave_egui::Progress::Running(_))
        })
    });
    let (_, state) = scene.decoding.decode.as_mut().unwrap();
    state.open(Some(open.then(|| "wire".to_string()).into_iter().collect()));
}

/// The rows of a decoder as the reader has them, folded or open, with who drives a wire and the cursors,
/// over the window shown.
#[test]
fn an_svg_has_the_windows_own_rows() {
    if !generated("decoding.bundle.tickwave") {
        return;
    }
    let size = egui::vec2(1200.0, 900.0);
    let mut scene = Scene::open(fixture("decoding.bundle.tickwave"), None, size);
    scene.state.window = Window::At(377_000_000..377_600_000);
    opened(&mut scene, false);
    let svg = taken(&mut scene).svg();
    let of = |names: &[(String, f32)]| names.iter().map(|n| n.0.clone()).collect::<Vec<_>>();
    assert_eq!(of(&names(&svg)), ["SWD"], "its wires are folded away");
    assert!(says(&svg, "SWCLK SWDIO"));

    scene.cursors.place_a_at(377_100_000);
    scene.cursors.place_b_at(377_400_000);
    opened(&mut scene, true);
    let mut t = taken(&mut scene);
    let svg = t.svg();
    let drawn = names(&svg);
    assert_eq!(of(&drawn)[..3], ["SWD", "SWCLK", "SWDIO"]);
    assert_eq!(of(&t.wrote(&drawn)), of(&drawn));
    for words in [
        "target drives",
        "A 377.100000 ms",
        "B 377.400000 ms",
        "300.000 µs",
    ] {
        assert!(says(&svg, words), "{words}");
    }
}

/// The rows are in the reader's order, without those hidden, and an analog one is as tall as they made
/// it and shows the values they set.
#[test]
fn an_svg_has_the_rows_as_they_were_set() {
    let mut scene = Scene::energy(egui::vec2(1000.0, 700.0));
    let channel = scene.rows.traces[0].channel;
    scene.rows.traces[0].y = Y::Fixed {
        low: 3.29,
        high: 3.31,
    };
    scene.state.heights.insert(channel, 150.0);
    let hidden = scene.rows.lanes[0];
    scene.rows.set(hidden, false);
    let last = *scene.rows.lanes.last().unwrap();
    scene.rows.move_to(&[last], Some(channel));
    let name = |c: usize| scene.channels[c].name.clone();
    let shown: Vec<String> = scene.rows.shown().map(name).collect();
    assert_eq!(shown[..2], [name(last), name(channel)]);
    scene.quiet();
    let mut t = taken(&mut scene);
    let svg = t.svg();
    let mark = |t: &&String| t.starts_with("3.") && t.ends_with(" V");
    let marks: Vec<_> = t.texts.iter().map(|(t, _)| t).filter(mark).collect();
    assert!(marks.len() >= 2, "{:?}", t.texts);
    for mark in marks {
        assert!(says(&svg, mark), "{mark}");
    }
    let drawn = names(&svg);
    assert_eq!(drawn.iter().map(|n| n.0.clone()).collect::<Vec<_>>(), shown);
    let apart = |n: &[(String, f32)]| n[1].1 - n[0].1;
    let wrote = t.wrote(&drawn);
    assert!(
        (apart(&drawn) - apart(&wrote)).abs() < 12.0,
        "{drawn:?} and {wrote:?}"
    );
}

/// What the reader has not saved yet is in it: a decoder just added, and which errors they expect.
#[test]
fn an_svg_has_what_isnt_saved() {
    let recording = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/decoders/swd-wait-runs.tickwave");
    let mut scene = Scene::open(recording, None, egui::vec2(1200.0, 900.0));
    scene.quiet();
    assert!(!says(&taken(&mut scene).svg(), "SWD"));
    let table = "[[decode]]\nid = \"wire\"\ndecoder = \"swd\"\nversion = 1\n\
                 inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n";
    let ctx = scene.ctx.clone();
    scene.capture.decode(&ctx, Recipe::parse(table).unwrap());
    scene.state.window = Window::At(225_000..245_000);
    opened(&mut scene, false);
    let svg = taken(&mut scene).svg();
    let fault = "Write AP 0x04: FAULT: FAULT to a write AP 0x04";
    assert!(says(&svg, "SWD") && says(&svg, fault));
    let expected = Expected::Words("FAULT to a write AP 0x04".into());
    scene.decoding.expect(vec![expected]);
    assert!(!says(&taken(&mut scene).svg(), fault));
}

/// The kind of file is what the name says, whatever its case, and a PNG where it says nothing.
#[test]
fn a_pictures_name_says_its_kind() {
    let mut scene = Scene::open(
        fixture("identify-swd.tickwave"),
        None,
        egui::vec2(1200.0, 700.0),
    );
    scene.quiet();
    let written = |figure, name: &str| {
        let image = mapped([4, 4]);
        Taken { image, figure }.written(Path::new(name))
    };
    for (name, starts) in [
        ("a.svg", &b"<svg"[..]),
        ("a.SVG", b"<svg"),
        ("a.png", b"\x89PNG"),
        ("a", b"\x89PNG"),
    ] {
        let bytes = written(taken(&mut scene).figure, name).unwrap();
        assert!(bytes.starts_with(starts), "{name}");
    }
    // Of a recording still being written.
    assert!(written(None, "a.png").is_ok());
    let why = written(None, "a.svg").unwrap_err();
    assert!(why.contains("once the recording is finished"), "{why}");
}
