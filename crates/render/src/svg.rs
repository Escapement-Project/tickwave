//! The drawing list as an SVG that stands alone: shown at the scene's CSS size, or its size on
//! paper in mm, its coordinates device pixels. Each colour is a page's token with the design
//! system's value after it, by day, and by night where the reader's system is, so the image follows
//! the reader's face and, set inline in a page of the project, that page's tokens; on a background
//! of its own it is one face's plain colours. The faces it uses are subsets in data URIs, so text
//! stays text and loads nothing.

use std::collections::BTreeSet;
use std::convert::Infallible;
use std::fmt::Write;

use base64::Engine;
use escapement_tickwave_view::overlay::{self, TraceColour};
use escapement_tickwave_view::roles::{self, Host, LookColour};

use crate::scene::{self, Item, OverlaidColour, Paint, Scene, Trace, strip_runs};
use crate::text::font_face;
use crate::tokens;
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

/// A paint's value on a face: the page's tokens it takes, the first a page sets winning, and the
/// colour where it sets none. The SVG writes it as nested `var()`s; a raster takes the colour.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Value {
    tokens: Vec<String>,
    pub colour: String,
}

impl Value {
    fn of(colour: String) -> Self {
        Value {
            tokens: vec![],
            colour,
        }
    }

    /// The same, under the page's token `name`, which a page that sets it takes first.
    fn under(mut self, name: String) -> Self {
        self.tokens.insert(0, name);
        self
    }

    fn css(&self) -> String {
        (self.tokens.iter().rev()).fold(self.colour.clone(), |inner, t| {
            format!("var(--{t},{inner})")
        })
    }
}

/// A colour under no token.
fn hex([r, g, b]: [u8; 3]) -> Value {
    Value::of(format!("#{r:02x}{g:02x}{b:02x}"))
}

/// A role's value: the page's token, else the design system's value on the face.
fn role(name: &str, night: bool) -> Value {
    debug_assert!(
        crate::scene::ROLES.contains(&name),
        "{name} is not in ROLES"
    );
    let pair = tokens::role(name).unwrap_or_else(|| panic!("a role tokens.css gives: {name}"));
    let value = if night { &pair.night } else { &pair.day };
    Value::of(value.clone()).under(name.to_owned())
}

/// Series `name`'s value on a face: the page's token, else the design system's value of it, as a
/// role's falls back on its, else `own` where tokens.css gives the series none.
fn series(name: &str, own: Value, night: bool) -> Value {
    let token = format!("series-{name}");
    let value = match tokens::role(&token) {
        Some(pair) => Value::of((if night { &pair.night } else { &pair.day }).clone()),
        None => own,
    };
    value.under(token)
}

/// The trace's value on a face, as web/src/palette.ts resolves it on a page with the design
/// system's tokens: the series (`series`), else the stored colour, else ink.
fn trace(t: &Trace, night: bool) -> Value {
    let own = match &t.stored {
        Some((day, n)) => Value::of((if night { n } else { day }).clone()),
        None => role("ink", night),
    };
    match &t.series {
        Some(name) => series(name, own, night),
        None => own,
    }
}

/// An overlaid trace's value on a face, as web/src/render/overlay.ts's `traceColour` takes it: its
/// series where it names one (`series`), else its own colour, else its place's, the first the
/// trace's as a channel's row has it and every later one the second ink.
fn overlaid(l: &OverlaidColour, t: &Trace, night: bool) -> Value {
    let own = match overlay::colour::<Infallible>(None, l.own.as_ref(), l.place, night) {
        TraceColour::Stored(rgb) => hex(rgb),
        TraceColour::Trace => trace(t, night),
        TraceColour::Ink2 => role("ink-2", night),
        TraceColour::Series(never) => match never {},
    };
    match &l.series {
        Some(name) => series(name, own, night),
        None => own,
    }
}

/// Decoder role `k` of `scene.roles` on a face, as web/src/roles.ts's `roleLook` takes its colour:
/// the page's `--tickwave-role-<name>`, else the colour the sidecar declares, else its place's,
/// the first role the trace's and every later one ink.
fn driver(scene: &Scene, k: usize, night: bool) -> Value {
    let name = &scene.roles[k].name;
    let look = roles::look::<Infallible>(&scene.roles, name, Host::default(), night);
    let own = match look.map(|l| l.colour) {
        Some(LookColour::Stored(rgb)) => hex(rgb),
        Some(LookColour::Trace) => trace(&scene.trace, night),
        Some(LookColour::Ink) | None => role("ink", night),
        Some(LookColour::Host(never)) => match never {},
    };
    // A name a custom property can't carry takes no page token.
    match name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        true => own.under(format!("tickwave-role-{name}")),
        false => own,
    }
}

pub(crate) fn value(paint: Paint, scene: &Scene, night: bool) -> Value {
    match (paint, scene.background) {
        (Paint::Role("surface"), Background::Colour(rgb)) => hex(rgb),
        (Paint::Role(name), _) => role(name, night),
        (Paint::Trace, _) => trace(&scene.trace, night),
        (Paint::Overlaid(k), _) => overlaid(&scene.overlaid[k], &scene.trace, night),
        (Paint::Driver(k), _) => driver(scene, k, night),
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
                let _ = write!(
                    out,
                    r#"preserveAspectRatio="none" image-rendering="optimizeSpeed" "#
                );
                let _ = writeln!(
                    out,
                    r#"href="data:image/png;base64,{}"/></mask>"#,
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

    #[test]
    fn a_trace_takes_the_series_then_the_design_systems_value_of_it_then_the_stored_colour_then_ink()
     {
        let stored = Some(("#d9480f".into(), "#ff8a50".into()));
        let both = Trace {
            series: Some("verge".into()),
            stored: stored.clone(),
        };
        assert_eq!(trace(&both, false).css(), "var(--series-verge,#0f8a6c)");
        assert_eq!(trace(&both, true).css(), "var(--series-verge,#1aa384)");
        assert_eq!(trace(&both, true).colour, "#1aa384");
        // A series tokens.css doesn't give falls back on the stored colour.
        let unknown = Trace {
            series: Some("nope".into()),
            stored,
        };
        assert_eq!(trace(&unknown, false).css(), "var(--series-nope,#d9480f)");
        assert_eq!(trace(&unknown, true).colour, "#ff8a50");
        let none = Trace::default();
        assert_eq!(trace(&none, false).css(), "var(--ink,#11171d)");
        assert_eq!(trace(&none, true).css(), "var(--ink,#e6ebee)");
        assert_eq!(trace(&none, true).colour, "#e6ebee");
    }
}
