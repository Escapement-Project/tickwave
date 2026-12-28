//! The PNG held to the SVG it draws beside: resvg, which rasterises with the same tiny-skia and
//! outlines glyphs with the same skrifa, renders the SVG with each token's colour for the face and
//! the faces carried. Without their text the two images agree to within 2 levels of a channel at
//! each pixel but a few; with it, they differ only where glyphs' edges fall a fraction of a pixel
//! apart.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_view::{Cache, Recording};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{self, FontData, FontKey, FontResolver};

use crate::scene::{Item, Scene};
use crate::text::Face;
use crate::{Ask, Background, Colours, render};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn open(path: &str, sidecar: Option<&str>) -> Arc<Recording> {
    let bytes = std::fs::read(root().join(path)).unwrap();
    let rec = Recording::open(Arc::new(bytes), Cache::new(64 << 20)).unwrap();
    Arc::new(match sidecar {
        Some(s) => {
            let text = std::fs::read_to_string(root().join(s)).unwrap();
            rec.with_sidecar(&text, &[]).unwrap()
        }
        None => rec,
    })
}

fn scene(rec: &Arc<Recording>, ask: Ask) -> Scene {
    let ask = ask.decoders(registry());
    render(rec, &ask, &AtomicBool::new(false), &|_, _, _| {}).unwrap()
}

/// The faces the SVG names, as render carries them.
const FACES: [Face; 4] = [Face::Text400, Face::Text500, Face::Text600, Face::Figures];

/// Hands usvg the face a text's first family names, and nothing to fall back on.
struct Faces;

impl FontResolver for Faces {
    fn select_font(&self, font: &usvg::Font) -> Option<FontKey> {
        let first = font.families().first()?;
        let usvg::FontFamily::Named(name) = first else {
            return None;
        };
        let at = FACES.iter().position(|f| f.family() == name)?;
        Some(FontKey(at as u64))
    }

    fn select_fallback(&self, _: char, _: &usvg::Font, _: &[FontKey]) -> Option<FontKey> {
        None
    }

    fn load(&self, key: FontKey) -> Option<FontData> {
        Some(FontData::new(FACES.get(key.0 as usize)?.bytes(), 0))
    }
}

/// `css` with each `var(--name,fallback)` its fallback, nested ones too.
fn fallbacks(css: &str) -> String {
    let mut out = css.to_owned();
    while let Some(at) = out.find("var(--") {
        let comma = at + out[at..].find(',').unwrap();
        let mut depth = 1;
        let mut end = comma + 1;
        for (k, c) in out[comma + 1..].char_indices() {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                end = comma + 1 + k;
                break;
            }
        }
        let inner = out[comma + 1..end].to_owned();
        out.replace_range(at..=end, &inner);
    }
    out
}

/// The SVG as usvg reads it on a face: its tokens' fallbacks, the night block's rules in place of
/// the day's on the night face, and neither `@font-face` nor the `@supports` around the day's, which
/// usvg doesn't read.
fn for_usvg(svg: &str, colours: Colours) -> String {
    let style = svg.find("<style>\n").unwrap() + "<style>\n".len();
    let end = svg.find("\n</style>").unwrap();
    let css = &svg[style..end];
    let dark = css
        .find("\n@media (prefers-color-scheme: dark) {\n")
        .unwrap();
    let (day, night) = (&css[..dark], &css[dark..]);
    let night = night
        .trim_start_matches("\n@media (prefers-color-scheme: dark) {\n")
        .trim_end_matches("\n}");
    let kept: Vec<&str> = (day.lines())
        .filter(|l| !l.starts_with("@font-face") && !l.starts_with("@supports") && *l != "}")
        .collect();
    let mut rules = kept.join("\n");
    if colours == Colours::Night {
        rules.push('\n');
        rules.push_str(night);
    }
    format!("{}{}{}", &svg[..style], fallbacks(&rules), &svg[end..])
}

/// How far the two images are apart: the largest difference in any channel, and how many pixels
/// a channel of which differs by more than `by`.
fn apart(ours: &Pixmap, oracle: &Pixmap, by: u8) -> (u8, usize) {
    assert_eq!(
        (ours.width(), ours.height()),
        (oracle.width(), oracle.height())
    );
    let mut worst = 0;
    let mut over = 0;
    for (a, b) in ours.pixels().iter().zip(oracle.pixels()) {
        let d = [
            a.red().abs_diff(b.red()),
            a.green().abs_diff(b.green()),
            a.blue().abs_diff(b.blue()),
            a.alpha().abs_diff(b.alpha()),
        ];
        let m = d.into_iter().max().unwrap();
        worst = worst.max(m);
        over += usize::from(m > by);
    }
    (worst, over)
}

/// The scene's PNG on `colours`' face, and resvg's raster of its SVG on that face.
fn both(scene: &Scene, colours: Colours) -> (Pixmap, Pixmap) {
    let ours = Pixmap::decode_png(&scene.png(colours).unwrap()).unwrap();
    let svg = for_usvg(&scene.svg().unwrap(), colours);
    let resolvers = usvg::Resolvers {
        font: &Faces,
        ..usvg::Resolvers::default()
    };
    let tree = usvg::Tree::from_str(&svg, &usvg::Options::default(), &resolvers).unwrap();
    let mut oracle = Pixmap::new(ours.width(), ours.height()).unwrap();
    let k = ours.width() as f32 / tree.size().width();
    resvg::render(&tree, Transform::from_scale(k, k), &mut oracle.as_mut());
    (ours, oracle)
}

/// Each case: a name, and its scene.
fn cases() -> Vec<(&'static str, Scene)> {
    let swd = open(
        "testdata/decoders/swd-wait-runs.tickwave",
        Some("crates/render/tests/sidecars/swd-wait-runs.annotations.toml"),
    );
    let jtag = open(
        "testdata/decoders/jtag-dap.tickwave",
        Some("crates/render/tests/sidecars/jtag-dap.annotations.toml"),
    );
    let energy = open("web/fixtures/energy.tickwave", None);
    let overlaid = open(
        "web/fixtures/overlaid.tickwave",
        Some("web/fixtures/overlaid.annotations.toml"),
    );
    let aliases = open(
        "web/fixtures/identify-swd.tickwave",
        Some("crates/render/tests/sidecars/identify-swd-aliases.annotations.toml"),
    );
    let all = |rec: &Recording| (0..rec.channels().len()).collect::<Vec<_>>();
    vec![
        (
            "swd-transfer",
            scene(&swd, Ask::new(23_000..70_000, all(&swd)).width(660.0)),
        ),
        (
            "swd-crowded",
            scene(&swd, Ask::new(0..swd.length(), all(&swd)).width(200.0)),
        ),
        (
            "jtag-dap",
            scene(&jtag, Ask::new(0..jtag.length(), all(&jtag)).width(960.0)),
        ),
        (
            "energy",
            scene(
                &energy,
                Ask::new(0..energy.length(), all(&energy)).width(480.0),
            ),
        ),
        (
            "overlaid",
            scene(
                &overlaid,
                Ask::new(0..overlaid.length(), all(&overlaid)).width(480.0),
            ),
        ),
        (
            "aliases",
            scene(
                &aliases,
                Ask::new(377_040_000..377_140_000, all(&aliases)).width(640.0),
            ),
        ),
        (
            "overlaid-bands",
            scene(
                &overlaid,
                Ask::new(5_000..15_000, all(&overlaid)).width(360.0),
            ),
        ),
        (
            "energy-samples",
            scene(
                &energy,
                Ask::new(
                    0..30_000,
                    vec![energy.channel("V").unwrap(), energy.channel("I").unwrap()],
                )
                .width(640.0),
            ),
        ),
        (
            "energy-at-1",
            scene(
                &energy,
                Ask::new(0..energy.length(), all(&energy))
                    .width(480.0)
                    .scale(1.0),
            ),
        ),
    ]
}

/// `items` without their text.
fn textless(items: &[Item]) -> Vec<Item> {
    (items.iter())
        .filter(|i| !matches!(i, Item::Text { .. }))
        .map(|i| match i {
            Item::Clip { rects, items } => Item::Clip {
                rects: rects.clone(),
                items: textless(items),
            },
            other => other.clone(),
        })
        .collect()
}

#[test]
fn the_png_is_the_svg_as_resvg_draws_it_on_each_face() {
    for (name, scene) in cases() {
        let bare = Scene {
            items: textless(&scene.items),
            ..scene.clone()
        };
        for colours in [Colours::Day, Colours::Night] {
            // Without text, every pixel within 2 levels of a channel, opacities rounded apart,
            // but for a few at a stroke's corner: 7 in energy's steps.
            let (ours, oracle) = both(&bare, colours);
            let (worst, far) = apart(&ours, &oracle, 2);
            assert!(
                far <= 8,
                "{name}, {colours:?}, without text: {far} px more than 2 apart, the worst {worst}"
            );
            // With it, glyphs' edges a fraction of a pixel apart, where usvg places a glyph a
            // little off harfrust's advances: at most 0.2 % of the pixels, 0.11 % the most seen.
            let (ours, oracle) = both(&scene, colours);
            let (worst, far) = apart(&ours, &oracle, 2);
            let share = far as f64 / ours.pixels().len() as f64;
            assert!(
                share <= 0.002,
                "{name}, {colours:?}: {share:.5} of the pixels more than 2 apart, the worst {worst}"
            );
        }
    }
}

/// The PNG holds the pixels drawn: in three bytes each where every one is opaque, as the surface
/// leaves them though the image's right edge cuts a column of pixels, and on nothing in four, the
/// bytes tiny-skia writes.
#[test]
fn the_png_holds_the_pixels_drawn_in_three_bytes_each_where_every_one_is_opaque() {
    let swd = open("testdata/decoders/swd-wait-runs.tickwave", None);
    let all: Vec<usize> = (0..swd.channels().len()).collect();
    // The header's colour type: 2, RGB, or 6, RGBA.
    for (width, background, colour_type) in [
        (640.0, Background::Surface, 2),
        (640.5, Background::Surface, 2),
        (640.5, Background::Transparent, 6),
    ] {
        let ask = Ask::new(23_000..70_000, all.clone())
            .width(width)
            .scale(1.0)
            .background(background);
        let scene = scene(&swd, ask);
        for colours in [Colours::Day, Colours::Night] {
            let drawn = scene.pixmap(colours).unwrap();
            let png = scene.png(colours).unwrap();
            assert_eq!(png[25], colour_type, "{width} px, {colours:?}");
            let pixels = Pixmap::decode_png(&png).unwrap();
            assert!(pixels.data() == drawn.data(), "{width} px, {colours:?}");
            if colour_type == 6 {
                assert!(
                    png == drawn.encode_png().unwrap(),
                    "{width} px, {colours:?}"
                );
            }
        }
    }
}
