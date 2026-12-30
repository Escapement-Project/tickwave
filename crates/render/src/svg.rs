//! The drawing list as an SVG that stands alone: shown at the scene's CSS size, or its size on
//! paper in mm, its coordinates device pixels. Each colour is a page's token with the design
//! system's value after it, by day, and by night where the reader's system is, so the image follows
//! the reader's face and, set inline in a page of the project, that page's tokens; on a background
//! of its own it is one face's plain colours. The faces it uses are subsets in data URIs, so text
//! stays text and loads nothing.

use std::collections::BTreeSet;
use std::fmt::Write;

use base64::Engine;

use crate::colour::{Value, value};
use crate::scene::{self, Item, Paint, Scene, strip_runs};
use crate::text::font_face;
use crate::{Background, Colours, Error};

/// A number as SVG takes it: to a thousandth of a device pixel, no trailing zeros. It is written
/// where it is formatted, with no string of its own.
fn num(v: f64) -> Num {
    Num(v)
}

/// A number `num` writes.
#[derive(Clone, Copy)]
struct Num(f64);

/// Below this many thousandths every half is a float. So where `v * 1000.0` isn't a half, no half
/// lies between it and the exact product, which it is the nearest float to: both round to the
/// integer `{:.3}` rounds the exact value to.
const EXACT_BELOW: f64 = (1u64 << 52) as f64;

impl std::fmt::Display for Num {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let scaled = self.0 * 1000.0;
        let r = scaled.round();
        if r.abs() < EXACT_BELOW && (scaled - r).abs() < 0.5 {
            let k = r as i64;
            let sign = if k < 0 { "-" } else { "" };
            let (whole, mut frac) = (k.unsigned_abs() / 1000, k.unsigned_abs() % 1000);
            return match frac {
                0 if whole == 0 => f.write_str("0"),
                0 => write!(f, "{sign}{whole}"),
                _ => {
                    let mut digits = 3;
                    while frac % 10 == 0 {
                        (frac, digits) = (frac / 10, digits - 1);
                    }
                    write!(f, "{sign}{whole}.{frac:0digits$}")
                }
            };
        }
        // A half, or past `EXACT_BELOW`: `{:.3}` rounds the exact value.
        let s = format!("{:.3}", self.0);
        let s = s.trim_end_matches('0').trim_end_matches('.');
        f.write_str(match s {
            "-0" | "" => "0",
            s => s,
        })
    }
}

/// Each run of at least `least` points a move then lines, closed where `close` says: a path's `d`.
fn path_d(runs: &[Vec<(f64, f64)>], least: usize, close: bool) -> String {
    let mut d = String::new();
    for run in runs.iter().filter(|r| r.len() >= least) {
        for (k, (x, y)) in run.iter().enumerate() {
            let op = if k == 0 { 'M' } else { 'L' };
            let _ = write!(d, "{op}{} {}", num(*x), num(*y));
        }
        if close {
            d.push('Z');
        }
    }
    d
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

/// Whether a paint fills or strokes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Use {
    Fill,
    Stroke,
}

impl Use {
    fn property(self) -> &'static str {
        match self {
            Use::Fill => "fill",
            Use::Stroke => "stroke",
        }
    }
}

/// The class a paint takes for a use: `f-ink-2`, `s-trace`.
fn class(paint: Paint, use_: Use) -> String {
    let p = match use_ {
        Use::Fill => 'f',
        Use::Stroke => 's',
    };
    match paint {
        Paint::Role(name) => format!("{p}-{name}"),
        Paint::Trace => format!("{p}-trace"),
        Paint::Overlaid(k) => format!("{p}-overlaid{k}"),
        Paint::Driver(k) => format!("{p}-driver{k}"),
    }
}

/// Each paint the items use, and how.
fn uses(items: &[Item], out: &mut BTreeSet<(Paint, Use)>) {
    for item in items {
        match item {
            Item::Rect { paint, .. }
            | Item::Text { paint, .. }
            | Item::Strip { paint, .. }
            | Item::Area { paint, .. }
            | Item::Dots { paint, .. }
            | Item::Shade { paint, .. } => {
                out.insert((*paint, Use::Fill));
            }
            Item::Path { paint, .. } | Item::Outline { paint, .. } => {
                out.insert((*paint, Use::Stroke));
            }
            Item::Clip { items, .. } => uses(items, out),
        }
    }
}

fn style(scene: &Scene) -> Result<String, Error> {
    let mut used = BTreeSet::new();
    uses(&scene.items, &mut used);
    let mut css = String::new();
    for (face, chars) in &scene.drawn {
        css.push_str(&font_face(*face, chars)?);
        css.push('\n');
    }
    for (face, _) in &scene.drawn {
        let _ = writeln!(
            css,
            ".{}{{font-family:\"{}\",{};font-weight:{}}}",
            face.class(),
            face.family(),
            face.fallback(),
            face.weight()
        );
    }
    let rules = |css: fn(&Value) -> String, night: bool| {
        (used.iter())
            .map(|&(paint, use_)| {
                let v = css(&value(paint, scene, night));
                format!(".{}{{{}:{v}}}", class(paint, use_), use_.property())
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    if let Background::Colour(background) = scene.background {
        css.push_str(&rules(
            |v| v.colour.clone(),
            Colours::on(background) == Colours::Night,
        ));
        return Ok(css);
    }
    // Inkscape draws black what a `var()` colours, and passes over both blocks. A block nested in
    // the first would have it read that one too.
    let _ = write!(
        css,
        "{}\n@supports (color:var(--a)) {{\n{}\n}}\n@media (prefers-color-scheme: dark) {{\n{}\n}}",
        rules(|v| v.colour.clone(), false),
        rules(Value::css, false),
        rules(Value::css, true)
    );
    Ok(css)
}

/// `items` written to `out`, `ids` the clips and masks written before them.
fn items(out: &mut String, items: &[Item], ids: &mut usize) -> Result<(), Error> {
    for item in items {
        match item {
            Item::Rect {
                x,
                y,
                w,
                h,
                paint,
                alpha,
            } => {
                let _ = write!(
                    out,
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" class=\"{}\"",
                    num(*x),
                    num(*y),
                    num(*w),
                    num(*h),
                    class(*paint, Use::Fill)
                );
                if *alpha < 1.0 {
                    let _ = write!(out, " fill-opacity=\"{}\"", num(*alpha));
                }
                out.push_str("/>\n");
            }
            Item::Strip {
                left,
                y,
                depth,
                alpha,
                paint,
            } => {
                // A path an opacity, each run of columns at it a rect: an opacity's runs share
                // a path, so the file follows the shades drawn, not the columns.
                let mut by: std::collections::BTreeMap<u8, String> = Default::default();
                for (start, end, a) in strip_runs(alpha) {
                    let w = (end - start) as f64;
                    let _ = write!(
                        by.entry(a).or_default(),
                        "M{} {}h{}v{}h-{}z",
                        num(left + start as f64),
                        num(*y),
                        num(w),
                        num(*depth),
                        num(w)
                    );
                }
                for (a, d) in by {
                    let _ = write!(
                        out,
                        "<path d=\"{d}\" class=\"{}\"",
                        class(*paint, Use::Fill)
                    );
                    if a < 255 {
                        let _ = write!(out, " fill-opacity=\"{}\"", num(f64::from(a) / 255.0));
                    }
                    out.push_str("/>\n");
                }
            }
            Item::Path {
                runs,
                width,
                paint,
                dash,
            } => {
                let d = path_d(runs, 2, false);
                if d.is_empty() {
                    continue;
                }
                let _ = write!(
                    out,
                    "<path d=\"{d}\" class=\"{}\" fill=\"none\" stroke-width=\"{}\" stroke-miterlimit=\"10\"",
                    class(*paint, Use::Stroke),
                    num(*width)
                );
                if let Some(dash) = dash {
                    out.push_str(" stroke-dasharray=\"");
                    for (k, &x) in dash.pattern.iter().enumerate() {
                        let gap = if k == 0 { "" } else { " " };
                        let _ = write!(out, "{gap}{}", num(x));
                    }
                    out.push('"');
                    let offset = num(dash.offset).to_string();
                    if offset != "0" {
                        let _ = write!(out, " stroke-dashoffset=\"{offset}\"");
                    }
                }
                out.push_str("/>\n");
            }
            Item::Area { runs, paint, alpha } => {
                let d = path_d(runs, 3, true);
                if d.is_empty() {
                    continue;
                }
                let _ = write!(
                    out,
                    "<path d=\"{d}\" class=\"{}\"",
                    class(*paint, Use::Fill)
                );
                if *alpha < 1.0 {
                    let _ = write!(out, " fill-opacity=\"{}\"", num(*alpha));
                }
                out.push_str("/>\n");
            }
            Item::Dots { at, radius, paint } => {
                // Each a circle of two half arcs, all in one path.
                let mut d = String::new();
                let (r, across) = (num(*radius), num(2.0 * radius));
                for (x, y) in at {
                    let _ = write!(
                        d,
                        "M{} {}a{r} {r} 0 1 0 -{across} 0a{r} {r} 0 1 0 {across} 0z",
                        num(x + radius),
                        num(*y)
                    );
                }
                if d.is_empty() {
                    continue;
                }
                let _ = writeln!(
                    out,
                    "<path d=\"{d}\" class=\"{}\"/>",
                    class(*paint, Use::Fill)
                );
            }
            Item::Text {
                x,
                y,
                face,
                size,
                paint,
                text,
                squeeze,
            } => {
                let _ = write!(
                    out,
                    "<text x=\"{}\" y=\"{}\" class=\"{} {}\" font-size=\"{}\"",
                    num(*x),
                    num(*y),
                    class(*paint, Use::Fill),
                    face.class(),
                    num(*size)
                );
                if let Some(w) = squeeze {
                    let _ = write!(
                        out,
                        " textLength=\"{}\" lengthAdjust=\"spacingAndGlyphs\"",
                        num(*w)
                    );
                }
                let _ = writeln!(out, ">{}</text>", escape(text));
            }
            Item::Outline {
                x,
                y,
                w,
                h,
                width,
                paint,
            } => {
                let _ = writeln!(
                    out,
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" class=\"{}\" fill=\"none\" stroke-width=\"{}\"/>",
                    num(*x),
                    num(*y),
                    num(*w),
                    num(*h),
                    class(*paint, Use::Stroke),
                    num(*width)
                );
            }
            Item::Clip {
                rects,
                items: inner,
            } => {
                *ids += 1;
                let id = *ids;
                let _ = write!(out, "<clipPath id=\"c{id}\">");
                for (x, y, w, h) in rects {
                    let _ = write!(
                        out,
                        "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/>",
                        num(*x),
                        num(*y),
                        num(*w),
                        num(*h)
                    );
                }
                let _ = writeln!(out, "</clipPath>\n<g clip-path=\"url(#c{id})\">");
                self::items(out, inner, ids)?;
                out.push_str("</g>\n");
            }
            Item::Shade {
                left,
                top,
                width,
                height,
                alpha,
                paint,
            } => {
                // A rect in the trace's class under a mask of the shade's opacities, so its colour
                // still follows the reader's face.
                *ids += 1;
                let id = *ids;
                let png = mask_png(*width, *height, alpha)?;
                let (x, y, w, h) = (
                    num(*left),
                    num(*top),
                    num(*width as f64),
                    num(*height as f64),
                );
                let place = format!(r#"x="{x}" y="{y}" width="{w}" height="{h}""#);
                let _ = write!(
                    out,
                    r#"<mask id="m{id}" maskUnits="userSpaceOnUse" {place}><image {place} "#
                );
                // Shown at one pixel a CSS px it's half as large as it is. With `image-rendering` set to
                // take the nearest pixels, some programs then leave out lines that are one wide.
                let _ = writeln!(
                    out,
                    r#"preserveAspectRatio="none" href="data:image/png;base64,{}"/></mask>"#,
                    base64::engine::general_purpose::STANDARD.encode(png)
                );
                let class = class(*paint, Use::Fill);
                let _ = writeln!(out, r#"<rect {place} class="{class}" mask="url(#m{id})"/>"#);
            }
        }
    }
    Ok(())
}

/// A shade's opacities as a PNG whose alpha is each, for a mask.
#[cfg(feature = "png")]
fn mask_png(width: u32, height: u32, alpha: &[u8]) -> Result<Vec<u8>, Error> {
    crate::png::mask(width, height, alpha)
}

#[cfg(not(feature = "png"))]
fn mask_png(_: u32, _: u32, _: &[u8]) -> Result<Vec<u8>, Error> {
    Err(Error::Persistence(crate::NO_PNG.into()))
}

impl Scene {
    /// The scene as a standalone SVG document. Its text is laid out at its font size, unhinted
    /// (`geometricPrecision`): a browser that hints it instead, at the size the image is shown
    /// at, rounds each glyph's advance, and a name comes out wider than the room it was fitted
    /// to.
    pub fn svg(&self) -> Result<String, Error> {
        let mut out = String::new();
        let s = self.scale;
        let (per, unit) = match self.paper {
            true => (scene::MM_PER_PX, "mm"),
            false => (1.0, ""),
        };
        let _ = writeln!(
            out,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}{unit}\" height=\"{}{unit}\" viewBox=\"0 0 {} {}\" text-rendering=\"geometricPrecision\">",
            num(self.width * per),
            num(self.height * per),
            num(self.width * s),
            num(self.height * s)
        );
        let _ = writeln!(out, "<style>\n{}\n</style>", style(self)?);
        items(&mut out, &self.items, &mut 0)?;
        out.push_str("</svg>\n");
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_short_and_never_negative_zero() {
        let num = |v| num(v).to_string();
        assert_eq!(num(1.0), "1");
        assert_eq!(num(1.25), "1.25");
        assert_eq!(num(-0.0001), "0");
        assert_eq!(num(2.0004), "2");
        assert_eq!(num(1234.5678), "1234.568");
        assert_eq!(num(-0.005), "-0.005");
        assert_eq!(num(f64::NAN), "NaN");
    }

    /// `num` writes what `{:.3}`, its zeros trimmed, writes of any value: near a half of a
    /// thousandth, where the product by 1000 rounds across it, and past `EXACT_BELOW`.
    #[test]
    fn a_number_is_written_as_formatting_to_three_places_writes_it() {
        let formatted = |v: f64| {
            let s = format!("{v:.3}");
            let s = s.trim_end_matches('0').trim_end_matches('.');
            match s {
                "-0" | "" => "0".to_owned(),
                s => s.to_owned(),
            }
        };
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut checked = 0;
        for scale in [1e-3, 1.0, 1e3, 1e6, 1e9, 1e12, 1e15] {
            for _ in 0..20_000 {
                let thousandths = (next() % 2_000_000) as f64 - 1_000_000.0;
                // A half of a thousandth, a little either side, or a thousandth at random.
                let off = match next() % 3 {
                    0 => 0.5,
                    1 => 0.5 + ((next() % 2001) as f64 - 1000.0) * 1e-9,
                    _ => (next() % 1000) as f64 / 1000.0,
                };
                let v = (thousandths + off) / 1000.0 * scale;
                assert_eq!(num(v).to_string(), formatted(v), "{v:e}");
                checked += 1;
            }
        }
        // The floats either side of a half, to past `EXACT_BELOW`.
        for shift in 40..56 {
            for _ in 0..2_000 {
                let n = (1u64 << shift) + next() % (1u64 << shift);
                let half = (n as f64 + 0.5) / 1000.0;
                for step in 0..16 {
                    let v = f64::from_bits(half.to_bits() - 8 + step);
                    assert_eq!(num(v).to_string(), formatted(v), "{v:e}");
                    checked += 1;
                }
            }
        }
        assert_eq!(checked, 652_000);
    }
}
