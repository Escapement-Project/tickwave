//! Text as the web view sets it: the site's faces, shaped with harfrust so a label's width is its
//! glyphs' advances, and for the SVG a subset of each face used, holding the characters drawn.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};

use base64::Engine;
use read_fonts::TableProvider;
use read_fonts::collections::IntSet;
use read_fonts::types::{NameId, Tag};
use skrifa::MetadataProvider;
use skrifa::instance::{LocationRef, Size};

use crate::Error;

/// A face the web view draws with: Hanken Grotesk, `--font-text` (site/tokens.css), at the
/// weights a row's name, a persistence view's and the time axis take; and Martian Mono at the stretch and weight
/// `--font-figures` sets, which a decoder's bits row writes its values and bits in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Face {
    Text400,
    Text500,
    Text600,
    Figures,
}

impl Face {
    pub(crate) fn bytes(self) -> &'static [u8] {
        // Statics, each one copy: a constant's bytes go wherever this is inlined.
        static TEXT_400: &[u8] = include_bytes!("../../desktop/fonts/HankenGrotesk-Regular.ttf");
        static TEXT_500: &[u8] = include_bytes!("../../desktop/fonts/HankenGrotesk-Medium.ttf");
        static TEXT_600: &[u8] = include_bytes!("../../desktop/fonts/HankenGrotesk-SemiBold.ttf");
        static FIGURES: &[u8] =
            include_bytes!("../../desktop/fonts/MartianMono-SemiExpanded-Medium.ttf");
        match self {
            Face::Text400 => TEXT_400,
            Face::Text500 => TEXT_500,
            Face::Text600 => TEXT_600,
            Face::Figures => FIGURES,
        }
    }

    /// The family its subset takes in an SVG: its own, so no face on a page that shows the SVG
    /// inline stands in for it.
    pub fn family(self) -> &'static str {
        match self {
            Face::Text400 => "tickwave-text-400",
            Face::Text500 => "tickwave-text-500",
            Face::Text600 => "tickwave-text-600",
            Face::Figures => "tickwave-figures",
        }
    }

    /// The families a reader falls back on where the subset doesn't load: the site's own.
    pub fn fallback(self) -> &'static str {
        match self {
            Face::Figures => "\"Martian Mono\", ui-monospace, monospace",
            _ => "\"Hanken Grotesk\", \"Helvetica Neue\", Arial, sans-serif",
        }
    }

    pub fn weight(self) -> u16 {
        match self {
            Face::Text400 => 400,
            Face::Text500 | Face::Figures => 500,
            Face::Text600 => 600,
        }
    }

    /// The class its text takes in an SVG.
    pub fn class(self) -> &'static str {
        match self {
            Face::Text400 => "t400",
            Face::Text500 => "t500",
            Face::Text600 => "t600",
            Face::Figures => "f500",
        }
    }
}

/// The licence texts of the faces carried, by family: they ship with any binary that carries the
/// faces.
pub const LICENCES: [(&str, &str); 2] = [
    (
        "Hanken Grotesk",
        include_str!("../../desktop/fonts/hanken-grotesk-OFL.txt"),
    ),
    (
        "Martian Mono",
        include_str!("../../desktop/fonts/martian-mono-OFL.txt"),
    ),
];

/// The faces, each shaped once a string and size, and the characters each has drawn.
#[derive(Default)]
pub(crate) struct Text {
    widths: RefCell<HashMap<(Face, String), f32>>,
    used: RefCell<HashMap<Face, BTreeSet<char>>>,
}

impl Text {
    /// `text`'s advance in `face` at `size` CSS px: its glyphs' advances, kerned, as harfrust
    /// shapes it. Measuring doesn't count as drawing.
    pub fn width(&self, face: Face, size: f32, text: &str) -> f32 {
        let key = (face, text.to_owned());
        let units = *self
            .widths
            .borrow_mut()
            .entry(key)
            .or_insert_with(|| advance(face, text));
        units * size / units_per_em(face)
    }

    /// The wider of "0" and "1" by the ink they leave in `face` at `size` CSS px, and a CSS px:
    /// the least width a sequence's cell takes for its value to show (plot.ts's `bitPx`). The ink is
    /// the glyph's box in the glyf table, which is its outline's as the carried faces are static.
    pub fn bit(&self, face: Face, size: f32) -> f64 {
        let f = read_fonts::FontRef::new(face.bytes()).expect("a carried face reads");
        let (loca, glyf) = (f.loca(None).ok(), f.glyf().ok());
        let charmap = f.charmap();
        let ink = |c: char| {
            let glyph = loca.as_ref()?.get(charmap.map(c)?, glyf.as_ref()?)?;
            let g = glyph.glyph()?;
            Some(f64::from(g.x_max()) - f64::from(g.x_min()))
        };
        let units = ink('0').unwrap_or(0.0).max(ink('1').unwrap_or(0.0));
        units * f64::from(size / units_per_em(face)) + 1.0
    }

    /// Notes that `text` is drawn in `face`, so its subset holds it.
    pub fn draw(&self, face: Face, text: &str) {
        self.used
            .borrow_mut()
            .entry(face)
            .or_default()
            .extend(text.chars());
    }

    /// Each face drawn with, and the characters drawn in it, in face order.
    pub fn drawn(&self) -> Vec<(Face, BTreeSet<char>)> {
        let mut out: Vec<_> = (self.used.borrow().iter())
            .map(|(&f, c)| (f, c.clone()))
            .collect();
        out.sort();
        out
    }
}

fn font(face: Face) -> harfrust::Font {
    harfrust::Font::new(face.bytes(), 0).expect("a carried face reads")
}

pub(crate) fn units_per_em(face: Face) -> f32 {
    let f = read_fonts::FontRef::new(face.bytes()).expect("a carried face reads");
    f32::from(
        f.metrics(Size::unscaled(), LocationRef::default())
            .units_per_em,
    )
}

/// A glyph as `text` is shaped in `face`: its id, and its pen's advance past it and offset at it,
/// in font units.
#[cfg(feature = "png")]
pub(crate) struct Shaped {
    pub id: u32,
    pub advance: f32,
    pub offset: (f32, f32),
}

/// `text`'s glyphs in `face`, shaped as `advance` shapes it.
#[cfg(feature = "png")]
pub(crate) fn shaped(face: Face, text: &str) -> Vec<Shaped> {
    let font = font(face);
    let shaper = harfrust::ShaperFont::new(&font);
    let mut buffer = harfrust::Buffer::new();
    buffer.push_str(text);
    buffer.guess_segment_properties();
    if harfrust::shape(&shaper, &mut buffer, harfrust::ShapeOptions::new()).is_err() {
        return vec![];
    }
    (buffer.glyph_infos().iter().zip(buffer.glyph_positions()))
        .map(|(i, p)| Shaped {
            id: i.glyph_id,
            advance: p.x_advance as f32,
            offset: (p.x_offset as f32, p.y_offset as f32),
        })
        .collect()
}

/// `text`'s advance in `face`, in font units.
fn advance(face: Face, text: &str) -> f32 {
    let font = font(face);
    let shaper = harfrust::ShaperFont::new(&font);
    let mut buffer = harfrust::Buffer::new();
    buffer.push_str(text);
    buffer.guess_segment_properties();
    if harfrust::shape(&shaper, &mut buffer, harfrust::ShapeOptions::new()).is_err() {
        return 0.0;
    }
    buffer
        .glyph_positions()
        .iter()
        .map(|p| p.x_advance as f32)
        .sum()
}

/// A subset of `face` holding `chars`, its cmap and the layout tables a browser shapes it with,
/// as hb-subset's defaults keep them, unhinted: a browser shapes it as `advance` shapes the face.
/// Its names keep hb-subset's (0 to 6, the copyright among them) and the licence's description
/// and address (13 and 14), so the embedded face carries its copyright and licence, as the OFL's
/// second condition asks of a font distributed in a document.
pub(crate) fn subset(face: Face, chars: &BTreeSet<char>) -> Result<Vec<u8>, Error> {
    let f = read_fonts::FontRef::new(face.bytes()).expect("a carried face reads");
    let unicodes: IntSet<u32> = chars.iter().map(|&c| c as u32).collect();
    let mut scripts = IntSet::empty();
    scripts.invert();
    let features: IntSet<Tag> = skera::DEFAULT_LAYOUT_FEATURES.iter().copied().collect();
    let mut names = IntSet::empty();
    names.insert_range(NameId::from(0)..=NameId::from(6));
    names.insert_range(NameId::from(13)..=NameId::from(14));
    let mut languages = IntSet::empty();
    languages.insert(0x0409u16);
    let plan = skera::Plan::new(
        &IntSet::empty(),
        &unicodes,
        &f,
        skera::SubsetFlags::SUBSET_FLAGS_NO_HINTING,
        &dropped(),
        &scripts,
        &features,
        &names,
        &languages,
    );
    skera::subset_font(&f, &plan).map_err(|e| Error::Font(e.to_string()))
}

/// The tables hb-subset drops by default (skera's CLI lists them the same).
fn dropped() -> IntSet<Tag> {
    [
        b"morx", b"mort", b"kerx", b"kern", b"JSTF", b"DSIG", b"EBDT", b"EBLC", b"EBSC", b"SVG ",
        b"PCLT", b"LTSH", b"Feat", b"Glat", b"Gloc", b"Silf", b"Sill",
    ]
    .into_iter()
    .map(Tag::new)
    .collect()
}

/// `face`'s `@font-face` rule holding `chars`, its subset as a data URI.
pub(crate) fn font_face(face: Face, chars: &BTreeSet<char>) -> Result<String, Error> {
    let data = base64::engine::general_purpose::STANDARD.encode(subset(face, chars)?);
    Ok(format!(
        "@font-face{{font-family:\"{}\";font-weight:{};src:url(data:font/ttf;base64,{data}) format(\"truetype\")}}",
        face.family(),
        face.weight()
    ))
}

/// The share of its width a name may be squeezed to before it is cut, and for a name of no more
/// than `LEAST` characters, which no cut shortens: web/src/render/fit.ts.
const SQUEEZE: f32 = 0.55;
const SQUEEZE_SHORT: f32 = 0.45;
const LEAST: usize = 6;
const ELLIPSIS: char = '…';

fn squeeze_for(name: &str) -> f32 {
    match name.chars().count() <= LEAST {
        true => SQUEEZE_SHORT,
        false => SQUEEZE,
    }
}

/// The longest prefix of `text` that fits `room` with an ellipsis, or `text` where it fits whole;
/// None below `least` characters. fit.ts's `elide`.
pub(crate) fn elide(
    text: &str,
    room: f32,
    least: usize,
    measure: impl Fn(&str) -> f32,
) -> Option<String> {
    elided(text, (room, false), least, measure)
}

/// Whether `name` is a wire's path through a simulator's scopes, as `top.i2c.scl`: many of a recording
/// then begin alike, and its end says which it is. fit.ts's `isPath`.
fn is_path(name: &str) -> bool {
    let begins = name.starts_with(|c: char| c.is_alphabetic() || matches!(c, '_' | '\\' | '$'));
    let last = name.rsplit(['.', '/']).next().map_or(0, str::len);
    begins && (1..name.len()).contains(&last) && !name.contains(char::is_whitespace)
}

/// `elide` for a name: a path keeps its end. fit.ts's `elideName`.
pub(crate) fn elide_name(
    name: &str,
    room: f32,
    least: usize,
    measure: impl Fn(&str) -> f32,
) -> Option<String> {
    elided(name, (room, is_path(name)), least, measure)
}

/// The most of `text` that fits `room` with an ellipsis: its first characters, or its last where it's to
/// keep its `end`.
fn elided(
    text: &str,
    (room, end): (f32, bool),
    least: usize,
    measure: impl Fn(&str) -> f32,
) -> Option<String> {
    if measure(text) <= room {
        return Some(text.to_owned());
    }
    let chars: Vec<char> = text.chars().collect();
    let cut = |n: usize| match end {
        true => std::iter::once(&ELLIPSIS)
            .chain(&chars[chars.len() - n..])
            .collect(),
        false => format!(
            "{}{ELLIPSIS}",
            chars[..n].iter().collect::<String>().trim_end()
        ),
    };
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        match measure(&cut(mid)) <= room {
            true => lo = mid,
            false => hi = mid - 1,
        }
    }
    (lo >= least).then(|| cut(lo))
}

/// `name` as the web view draws it in `room`: whole where squeezing it into the room takes it no
/// narrower than its share (`squeeze_for`), else cut with an ellipsis to fit at that squeeze;
/// None where fewer than `LEAST` characters would show. fit.ts's `fitName`; a name wider than
/// the room is drawn squeezed into it.
pub(crate) fn fit_name(name: &str, room: f32, measure: impl Fn(&str) -> f32) -> Option<String> {
    match room > 0.0 {
        true => elide_name(name, room / squeeze_for(name), LEAST, measure),
        false => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_subset_maps_its_characters_and_shapes_as_the_face_does() {
        let text = "SWCLK SWDIO 0 µs 200 µs −1.5 mA 0x84770001";
        for face in [Face::Text400, Face::Text500, Face::Text600] {
            let chars: BTreeSet<char> = text.chars().collect();
            let sub = subset(face, &chars).unwrap();
            assert!(
                sub.len() < face.bytes().len() / 2,
                "{face:?}: {} bytes",
                sub.len()
            );
            let f = read_fonts::FontRef::new(&sub).unwrap();
            for &c in &chars {
                assert!(f.charmap().map(c).is_some(), "{face:?}: {c:?} unmapped");
            }
            let shaped = |font: &harfrust::Font| {
                let shaper = harfrust::ShaperFont::new(font);
                let mut b = harfrust::Buffer::new();
                b.push_str(text);
                b.guess_segment_properties();
                harfrust::shape(&shaper, &mut b, harfrust::ShapeOptions::new()).unwrap();
                b.glyph_positions()
                    .iter()
                    .map(|p| p.x_advance)
                    .collect::<Vec<_>>()
            };
            // The copyright and the licence's description and address, as the face has them.
            use read_fonts::TableProvider;
            let name_of = |font: &read_fonts::FontRef, id: u16| {
                let n = font.name().unwrap();
                (n.name_record().iter())
                    .find(|r| r.name_id() == NameId::new(id))
                    .map(|r| {
                        r.string(n.string_data())
                            .unwrap()
                            .chars()
                            .collect::<String>()
                    })
            };
            let whole = read_fonts::FontRef::new(face.bytes()).unwrap();
            for id in [0, 13, 14] {
                let kept = name_of(&f, id);
                assert!(kept.is_some(), "{face:?}: name {id} left out");
                assert_eq!(kept, name_of(&whole, id), "{face:?}: name {id}");
            }
            assert!(name_of(&f, 13).unwrap().contains("Open Font License"));
            let sub_font = harfrust::Font::new(sub, 0).unwrap();
            assert_eq!(shaped(&font(face)), shaped(&sub_font), "{face:?}");
        }
    }

    /// The names that the page's test reads too.
    #[test]
    fn a_path_keeps_its_end() {
        let table = include_str!("../../../testdata/view/names.json");
        let table: serde_json::Value = serde_json::from_str(table).unwrap();
        for (names, want) in [("paths", true), ("names", false)] {
            for name in table[names].as_array().unwrap() {
                assert_eq!(is_path(name.as_str().unwrap()), want, "{name}");
            }
        }
        let measure = |s: &str| 6.0 * s.chars().count() as f32;
        let cut = |name, room| elide_name(name, room, LEAST, measure);
        let path = "top.board.i2c.scl";
        assert_eq!(cut(path, 60.0).as_deref(), Some("…d.i2c.scl"));
        assert_eq!(cut("SWD sessions", 60.0).as_deref(), Some("SWD sessi…"));
        assert_eq!(cut(path, 102.0).as_deref(), Some(path));
        assert_eq!(cut(path, 36.0), None);
    }

    #[test]
    fn a_name_is_squeezed_then_cut() {
        // Ten units a character.
        let measure = |s: &str| 10.0 * s.chars().count() as f32;
        // Fits whole.
        assert_eq!(fit_name("SWCLK", 50.0, measure).as_deref(), Some("SWCLK"));
        // Squeezed whole: 120 units into 70 of room is 0.58 of it, past 0.55.
        assert_eq!(
            fit_name("TwelveLetter", 70.0, measure).as_deref(),
            Some("TwelveLetter")
        );
        // Squeezed past 0.55: cut to fit 60 / 0.55 = 109 units, ten with the ellipsis.
        assert_eq!(
            fit_name("TwelveLetter", 60.0, measure).as_deref(),
            Some("TwelveLet…")
        );
        // A short name squeezes to 0.45, and below that none is drawn.
        assert_eq!(fit_name("SWDIO", 23.0, measure).as_deref(), Some("SWDIO"));
        assert_eq!(fit_name("SWDIO", 22.0, measure), None);
        assert_eq!(fit_name("SWDIO", 0.0, measure), None);
    }
}
