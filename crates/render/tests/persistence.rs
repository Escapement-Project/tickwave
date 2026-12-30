//! A persistence view drawn (`Ask::fold`) on the committed fixtures: what it counts, against the
//! recording's edges read directly; its shade, as an SVG mask and as PNG pixels alike; its dash
//! cutting the shade; the key's words; and each way a table fails to fold. A build without the
//! png feature refuses a fold, which the lib's own test holds.
#![cfg(feature = "png")]

use std::cell::RefCell;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use base64::Engine;
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_render::{Ask, Background, Colours, Error, Scene, render};
use escapement_tickwave_view::format::annotations::Included;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::persistence::anchor_rule;
use escapement_tickwave_view::{Cache, Recording};

static NEVER: AtomicBool = AtomicBool::new(false);

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &str) -> String {
    std::fs::read_to_string(root().join(path)).unwrap()
}

/// `recording` with the hand-written `sidecar`, and its `include`, from tests/sidecars/.
fn open(recording: &str, sidecar: &str, include: Option<&str>) -> Arc<Recording> {
    let hand = read(&format!("crates/render/tests/sidecars/{sidecar}"));
    open_with(recording, &hand, include)
}

/// `recording` with the hand-written file `hand`, and its `include` from tests/sidecars/.
fn open_with(recording: &str, hand: &str, include: Option<&str>) -> Arc<Recording> {
    let bytes = std::fs::read(root().join(recording)).unwrap();
    let rec = Recording::open(Arc::new(bytes), Cache::new(64 << 20)).unwrap();
    let text = include.map(|i| read(&format!("crates/render/tests/sidecars/{i}")));
    let included: Vec<Included> = (include.zip(text.as_deref()))
        .map(|(name, text)| Included { name, text })
        .into_iter()
        .collect();
    Arc::new(rec.with_sidecar(hand, &included).unwrap())
}

const SWD: &str = "web/fixtures/identify-swd.tickwave";
const SWD_SIDECAR: &str = "identify-swd-persistence.annotations.toml";
const SWD_MARKS: &str = "identify-swd-persistence.marks.jsonl";

/// identify-swd, 1 ns a tick, with its persistence sidecar.
fn swd() -> Arc<Recording> {
    open(SWD, SWD_SIDECAR, Some(SWD_MARKS))
}

/// Table `id` drawn `width` CSS px wide at scale 1, decoding where `decode`, and each anchor's
/// occurrences folded as the render last told them.
fn fold(
    rec: &Arc<Recording>,
    id: &str,
    width: f64,
    decode: bool,
) -> (Result<Scene, Error>, Vec<u64>) {
    let table = (rec.persistences().unwrap().into_iter())
        .find(|t| t.id() == id)
        .unwrap_or_else(|| panic!("no table {id}"));
    let mut ask = Ask::fold(table).width(width).scale(1.0);
    if decode {
        ask = ask.decoders(registry());
    }
    let folded = RefCell::new(vec![]);
    let scene = render(rec, &ask, &NEVER, &|a, n, _| {
        let mut f = folded.borrow_mut();
        if f.len() <= a {
            f.resize(a + 1, 0);
        }
        f[a] = n;
    });
    (scene, folded.into_inner())
}

/// The rises of `channel` in `span`, from its edges: the level alternates from its level at the
/// span's start.
fn rises(rec: &Recording, channel: &str, span: std::ops::Range<i64>) -> u64 {
    let c = rec.channel(channel).unwrap();
    let (high, edges) = rec.edges(c, span.start, span.end, &NEVER).unwrap();
    (0..edges.len()).filter(|i| (i % 2 == 0) != high).count() as u64
}

/// Each of the SVG's masks: its place and size in device px, and its opacities, row by row.
struct Mask {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    alpha: Vec<u8>,
}

fn masks(svg: &str) -> Vec<Mask> {
    let doc = roxmltree::Document::parse(svg).unwrap();
    let n =
        |node: roxmltree::Node, a: &str| node.attribute(a).unwrap().parse::<f64>().unwrap() as u32;
    (doc.descendants())
        .filter(|m| m.has_tag_name("mask"))
        .map(|m| {
            let id = m.attribute("id").unwrap();
            let masked = format!("url(#{id})");
            assert!(
                doc.descendants().any(|r| r.has_tag_name("rect")
                    && r.attribute("mask") == Some(masked.as_str())
                    && r.attribute("class").is_some_and(|c| c.starts_with("f-"))),
                "a rect in a trace's class under mask {id}"
            );
            let image = m.children().find(|c| c.has_tag_name("image")).unwrap();
            let href = image.attribute("href").unwrap();
            let data = href.strip_prefix("data:image/png;base64,").unwrap();
            let png = base64::engine::general_purpose::STANDARD
                .decode(data)
                .unwrap();
            let mut reader = png::Decoder::new(Cursor::new(png)).read_info().unwrap();
            let mut buf = vec![0; reader.output_buffer_size().unwrap()];
            let info = reader.next_frame(&mut buf).unwrap();
            assert_eq!(info.color_type, png::ColorType::GrayscaleAlpha);
            // White, so it masks alike by luminance or by alpha.
            let grey = buf[..(info.width * info.height * 2) as usize].chunks(2);
            assert!(grey.into_iter().all(|p| p[0] == 255), "mask {id} is white");
            let (width, height) = (n(image, "width"), n(image, "height"));
            assert_eq!((info.width, info.height), (width, height));
            Mask {
                x: n(image, "x"),
                y: n(image, "y"),
                width,
                height,
                alpha: buf[..(width * height * 2) as usize]
                    .chunks(2)
                    .map(|p| p[1])
                    .collect(),
            }
        })
        .collect()
}

/// The texts the SVG writes.
fn texts(svg: &str) -> Vec<String> {
    let doc = roxmltree::Document::parse(svg).unwrap();
    (doc.descendants())
        .filter(|t| t.has_tag_name("text"))
        .filter_map(|t| t.text().map(str::to_owned))
        .collect()
}

/// Each of the SVG's paths in role `class`, `s-rule` say, as the lines of its `d`: each from a point
/// to a point.
fn lines(svg: &str, class: &str) -> Vec<((f64, f64), (f64, f64))> {
    let doc = roxmltree::Document::parse(svg).unwrap();
    let point = |p: &str| {
        let (x, y) = p.split_once(' ').unwrap();
        (x.parse().unwrap(), y.parse().unwrap())
    };
    (doc.descendants())
        .filter(|p| p.has_tag_name("path") && p.attribute("class") == Some(class))
        .flat_map(|p| {
            let d = p.attribute("d").unwrap();
            (d.split('M').filter(|run| !run.is_empty()))
                .map(|run| {
                    let (from, to) = run.split_once('L').unwrap();
                    (point(from.trim()), point(to.trim()))
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The trace's shade: the mask of a row, the tallest.
fn trace_mask(svg: &str) -> Mask {
    (masks(svg).into_iter())
        .max_by_key(|m| m.height)
        .expect("a shade")
}

#[test]
fn a_span_as_times_and_as_each_kind_of_id_folds_the_anchors_in_it() {
    let rec = swd();
    assert_eq!(rec.timebase(), Ratio::integer(1_000_000_000).unwrap());
    let span = 377_050_000..377_120_000;
    let want = rises(&rec, "SWCLK", span);
    let all = rises(&rec, "SWCLK", 0..rec.length());
    assert!(0 < want && want < all, "{want} of {all}");
    for id in ["times", "hand", "generated"] {
        let (scene, folded) = fold(&rec, id, 480.0, true);
        assert_eq!(folded, [want], "{id}");
        let words = format!("share of {want} occurrences");
        assert!(
            texts(&scene.unwrap().svg().unwrap()).contains(&words),
            "{id}"
        );
    }
    let (_, folded) = fold(&rec, "whole", 480.0, false);
    assert_eq!(folded, [all]);
    // The alias's item is one transfer: its own start is the one transfer that starts in it.
    let (scene, folded) = fold(&rec, "alias", 480.0, true);
    assert_eq!(folded, [1]);
    assert!(texts(&scene.unwrap().svg().unwrap()).contains(&"share of 1 occurrence".to_owned()));
    // The same transfer as a trace's own anchor, after the table's edge anchor.
    let (_, folded) = fold(&rec, "mixed", 480.0, true);
    assert!(
        folded.len() == 2 && folded[0] > 0 && folded[1] == 1,
        "{folded:?}"
    );
}

#[test]
fn a_points_span_is_its_tick_alone() {
    let rec = swd();
    let c = rec.channel("SWCLK").unwrap();
    let (high, edges) = rec.edges(c, 377_050_000, 377_120_000, &NEVER).unwrap();
    let rise = edges[usize::from(high)];
    let table = |at: i64| {
        let point = format!(
            r#"
[[annotation]]
id = "pt"
start = "{at} ns"

[[persistence]]
id = "point"
anchor = "SWCLK:rise"
around = "-1us..3us"
span = "@pt"
traces = [{{ channel = "SWCLK" }}]
"#
        );
        read(&format!("crates/render/tests/sidecars/{SWD_SIDECAR}")) + &point
    };
    for (at, want) in [(rise, 1), (rise + 1, 0)] {
        let rec = open_with(SWD, &table(at), Some(SWD_MARKS));
        let (scene, folded) = fold(&rec, "point", 240.0, false);
        assert_eq!(folded, [want], "a point at {at}");
        scene.unwrap();
    }
}

#[test]
fn a_digital_trace_takes_the_first_places_look_in_its_own_row() {
    // SWDIO second in one table and first in the other: in a row of its own, first, in both.
    let rec = swd();
    let swdio = |id: &str, last: bool| {
        let svg = fold(&rec, id, 480.0, false).0.unwrap().svg().unwrap();
        let rows = masks(&svg).into_iter().filter(|m| m.height > 8);
        match last {
            true => rows.max_by_key(|m| m.y),
            false => rows.min_by_key(|m| m.y),
        }
        .unwrap()
    };
    let (second, first) = (swdio("times", true), swdio("swapped", false));
    assert_eq!((second.width, second.height), (first.width, first.height));
    assert!(
        second.alpha == first.alpha,
        "SWDIO's shade is its own, whatever its place"
    );
    // And its colour the first place's, as SWCLK's: where each shades fully, the same ink.
    let scene = fold(&rec, "times", 480.0, false).0.unwrap();
    let rows: Vec<Mask> = (masks(&scene.svg().unwrap()).into_iter())
        .filter(|m| m.height > 8)
        .collect();
    let png = scene.png(Colours::Day).unwrap();
    let mut reader = png::Decoder::new(Cursor::new(png)).read_info().unwrap();
    let mut rgb = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut rgb).unwrap();
    let pixel = |x: u32, y: u32| {
        let at = ((y * info.width + x) * 3) as usize;
        [rgb[at], rgb[at + 1], rgb[at + 2]].map(f64::from)
    };
    // The ink each row's most opaque pixel implies over the surface, in the corner.
    let ground = pixel(0, 0);
    let ink = |m: &Mask| {
        let (k, &a) = (m.alpha.iter().enumerate())
            .max_by_key(|(_, a)| **a)
            .unwrap();
        assert!(a >= 128, "a pixel at {a} reads its ink closely enough");
        let p = pixel(m.x + k as u32 % m.width, m.y + k as u32 / m.width);
        let a = f64::from(a) / 255.0;
        [0, 1, 2].map(|c| ground[c] + (p[c] - ground[c]) / a)
    };
    assert_eq!(rows.len(), 2);
    let (swclk, swdio) = (ink(&rows[0]), ink(&rows[1]));
    assert!(
        (0..3).all(|c| (swclk[c] - swdio[c]).abs() <= 4.0),
        "{swclk:?} and {swdio:?}"
    );
}

/// What the view is of stands in a line of its own over the key, which goes down by it with all that
/// is under it. A channel has the name it's given.
#[test]
fn a_fold_says_what_it_is_of_under_the_names_given() {
    let rec = swd();
    let named = |name: &str| rec.channels().iter().position(|c| c.name == name).unwrap();
    let table = (rec.persistences().unwrap().into_iter())
        .find(|t| t.id() == "times")
        .unwrap();
    let ask = Ask::fold(table).width(640.0).scale(1.0);
    let svg = |ask: &Ask| {
        render(&rec, ask, &NEVER, &|_, _, _| {})
            .unwrap()
            .svg()
            .unwrap()
    };
    let (was, now) = (svg(&ask), svg(&ask.clone().says("At every rise of CLK")));
    assert_eq!(trace_mask(&now).y, trace_mask(&was).y + 15);
    let (was, now) = (texts(&was), texts(&now));
    assert_eq!(now[0], "At every rise of CLK");
    assert_eq!(now[1..], was[..]);
    let called = svg(&ask.names([(named("SWCLK"), "CLK".to_owned())]));
    assert!(texts(&called).iter().any(|t| t == "CLK"));
    assert!(!called.contains(">SWCLK<"));
}

#[test]
fn a_fold_takes_a_size_on_paper_and_a_background_as_a_window_does() {
    let rec = swd();
    let table = (rec.persistences().unwrap().into_iter())
        .find(|t| t.id() == "times")
        .unwrap();
    let on = |background: Background| {
        let ask = (Ask::fold(table.clone()).paper(25.4, 192.0)).background(background);
        render(&rec, &ask, &NEVER, &|_, _, _| {}).unwrap()
    };
    assert!(!(on(Background::Transparent).svg().unwrap()).contains("f-surface"));
    let scene = on(Background::Colour([11, 37, 69]));
    let svg = scene.svg().unwrap();
    assert!(svg.contains(" width=\"25.4mm\""), "{svg}");
    assert!(
        svg.contains(".f-surface{fill:#0b2545}") && !svg.contains("var("),
        "{svg}"
    );
    // One face, night's, the ink that reads on it, whichever is asked for.
    let png = scene.png(Colours::Day).unwrap();
    assert!(png == scene.png(Colours::Night).unwrap());
    let mut reader = png::Decoder::new(Cursor::new(png)).read_info().unwrap();
    let mut rgb = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut rgb).unwrap();
    assert_eq!((info.width, &rgb[..3]), (192, &[11, 37, 69][..]));
    let a_metre = reader.info().pixel_dims.map(|d| (d.xppu, d.unit));
    assert_eq!(a_metre, Some((7559, png::Unit::Meter)));
    assert!(rgb.iter().any(|&c| c > 200), "night's ink, lighter than it");
}

#[test]
fn a_paint_filter_folds_only_the_occurrences_its_role_paints() {
    let rec = swd();
    let (_, all) = fold(&rec, "whole", 240.0, true);
    let (_, painted) = fold(&rec, "target", 240.0, true);
    assert!(
        0 < painted[0] && painted[0] < all[0],
        "{painted:?} of {all:?}"
    );
}

#[test]
fn a_shade_is_the_same_as_an_svg_mask_and_as_png_pixels() {
    let rec = swd();
    let (scene, _) = fold(&rec, "whole", 480.0, false);
    let scene = scene.unwrap();
    let shown = masks(&scene.svg().unwrap());
    // The trace's shade, and its swatch in the key.
    assert_eq!(shown.len(), 2);
    let png = scene.png(Colours::Day).unwrap();
    let mut reader = png::Decoder::new(Cursor::new(png)).read_info().unwrap();
    let mut rgb = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut rgb).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgb);
    let pixel = |x: u32, y: u32| {
        let at = ((y * info.width + x) * 3) as usize;
        [rgb[at], rgb[at + 1], rgb[at + 2]]
    };
    // The surface, in the corner nothing is drawn over.
    let ground = pixel(0, 0);
    // The anchor's rule, drawn over the shade, a pixel wide.
    let [((rule, _), _)] = lines(&scene.svg().unwrap(), "s-rule")[..] else {
        panic!("one rule")
    };
    for m in &shown {
        let place = |k: usize| (m.x + (k as u32 % m.width), m.y + (k as u32 / m.width));
        let full = place(m.alpha.iter().position(|&a| a == 255).unwrap());
        let ink = pixel(full.0, full.1);
        assert_ne!(ink, ground);
        for (k, &a) in m.alpha.iter().enumerate() {
            let (x, y) = place(k);
            if f64::from(x) == rule.floor() {
                continue;
            }
            let p = pixel(x, y);
            for c in 0..3 {
                let blend = (f64::from(ground[c]) * f64::from(255 - a)
                    + f64::from(ink[c]) * f64::from(a))
                    / 255.0;
                assert!(
                    (f64::from(p[c]) - blend).abs() <= 2.0,
                    "({x}, {y}) at {a}: {p:?}, not {ink:?} over {ground:?}"
                );
            }
        }
    }
}

#[test]
fn every_occurrence_passes_its_own_anchors_edge() {
    let rec = swd();
    let (scene, _) = fold(&rec, "whole", 480.0, false);
    let m = trace_mask(&scene.unwrap().svg().unwrap());
    // -1 µs to 3 µs: the anchor a quarter of the way across. The high rail is the top pixel row.
    let zero = m.width as usize / 4;
    let at = |row: u32, column: usize| m.alpha[row as usize * m.width as usize + column];
    let (high, low) = (0, m.height - 1);
    assert_eq!((at(low, zero - 3), at(high, zero + 3)), (255, 255));
    assert_eq!((at(high, zero - 3), at(low, zero + 3)), (0, 0));
}

#[test]
fn a_dash_cuts_a_shade_along_x_from_the_plots_left() {
    let rec = swd();
    let (whole, _) = fold(&rec, "whole", 480.0, false);
    let (dashed, _) = fold(&rec, "dashed", 480.0, false);
    let whole = trace_mask(&whole.unwrap().svg().unwrap());
    let dashed = trace_mask(&dashed.unwrap().svg().unwrap());
    assert_eq!((dashed.width, dashed.height), (whole.width, whole.height));
    // [2, 1] line widths of 1.5 px: 3 px drawn, then 1.5 px left out, from the plot's left. A
    // column is drawn where its middle is.
    let drawn = |c: u32| (f64::from(c) + 0.5) % 4.5 < 3.0;
    let (mut cut, mut kept) = (0, 0);
    for (k, (&d, &w)) in dashed.alpha.iter().zip(&whole.alpha).enumerate() {
        let c = k as u32 % whole.width;
        match drawn(c) {
            true => assert_eq!(d, w, "column {c}"),
            false => assert_eq!(d, 0, "column {c}"),
        }
        cut += usize::from(!drawn(c) && w > 0);
        kept += usize::from(drawn(c) && w > 0);
    }
    assert!(cut > 0 && kept > 0, "{cut} cut, {kept} kept");
    // The key's swatch is cut alike from its own left.
    let (scene, _) = fold(&rec, "dashed", 480.0, false);
    let swatch = (masks(&scene.unwrap().svg().unwrap()).into_iter())
        .min_by_key(|m| m.height)
        .unwrap();
    for (k, &a) in swatch.alpha.iter().enumerate() {
        let c = k as u32 % swatch.width;
        assert_eq!(a > 0, drawn(c), "the swatch's column {c}");
    }
}

#[test]
fn an_unreadable_channel_says_so_in_the_key_and_shades_nothing() {
    let rec = open(
        "web/fixtures/unavailable.tickwave",
        "unavailable-persistence.annotations.toml",
        None,
    );
    let (scene, folded) = fold(&rec, "e", 480.0, false);
    let svg = scene.unwrap().svg().unwrap();
    assert_eq!(folded, [0]);
    let said = texts(&svg);
    assert!(
        said.contains(&"no occurrence: E is unavailable to this version".to_owned()),
        "{said:?}"
    );
    assert!(
        said.contains(&"E unavailable to this version".to_owned()),
        "{said:?}"
    );
    assert!(masks(&svg).is_empty());
    // D's rises, every 1,000 ticks, and V and I traced beside them. V takes no row: the analog
    // row is I's alone, named for it, where V's would make it "V / I".
    let (scene, folded) = fold(&rec, "d", 480.0, false);
    let said = texts(&scene.unwrap().svg().unwrap());
    assert!(said.contains(&"I".to_owned()), "{said:?}");
    assert!(!said.iter().any(|s| s == "V" || s == "V / I"), "{said:?}");
    let want = rises(&rec, "D", 0..rec.length());
    assert_eq!(folded, [want]);
    assert!(
        said.contains(&format!("share of {want} occurrences")),
        "{said:?}"
    );
    assert!(
        said.contains(&"V unavailable to this version".to_owned()),
        "{said:?}"
    );
}

#[test]
fn a_table_that_cant_fold_is_an_error_in_the_words_a_check_gives() {
    let rec = swd();
    let why = |id: &str, decode: bool| match fold(&rec, id, 240.0, decode).0 {
        Err(Error::Persistence(why)) => why,
        other => panic!("{id}: {:?}", other.map(|_| ())),
    };
    assert_eq!(
        why("kind", true),
        "anchor \"swd/transfr\": decoder swd declares no kind \"transfr\""
    );
    assert_eq!(
        why("role", true),
        "paint: no role \"targt\": neither the sidecar nor a decoder of its analyses declares it"
    );
    assert_eq!(
        why("alias", false),
        "it needs the decoders, and the render binds none"
    );
    let missing = why("missing", true);
    assert!(missing.starts_with("span names \"none\": "), "{missing}");
}

/// The anchor's rule runs from the first row's top to the axis where tick 0 falls, as the web's plot
/// draws it (`persistence::anchor_rule`): on the axis's mark for 0.
#[test]
fn the_anchors_rule_runs_across_the_rows_at_0() {
    let rec = swd();
    let table = (rec.persistences().unwrap().into_iter())
        .find(|t| t.id() == "whole")
        .unwrap();
    let around = table.around();
    let svg = fold(&rec, "whole", 480.0, false).0.unwrap().svg().unwrap();
    let [((x, top), (x1, bottom))] = lines(&svg, "s-rule")[..] else {
        panic!("one rule: {:?}", lines(&svg, "s-rule"))
    };
    assert_eq!(x, x1);
    let [((left, axis), (right, _))] = lines(&svg, "s-hair")[..] else {
        panic!("one axis line")
    };
    let at = anchor_rule(around.start as f64, around.end as f64, left, right);
    assert_eq!(Some(x), at);
    assert_eq!(bottom, axis - 0.5, "to the axis's top");
    let mask = trace_mask(&svg);
    assert!(
        top <= f64::from(mask.y) && top > 0.0,
        "from the row's top, {top}"
    );
    let marks = lines(&svg, "s-ink-2");
    assert!(
        marks.iter().any(|&((m, _), _)| m == x),
        "on a mark of the axis: {marks:?}"
    );
}
