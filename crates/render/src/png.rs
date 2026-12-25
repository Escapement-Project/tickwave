//! The drawing list as a PNG, its pixels the SVG's device pixels: each colour the one the SVG
//! falls back on for the face asked, where no page sets a token; each glyph filled from its face's
//! outline at the shaped position, unhinted, as the SVG asks a browser to lay text out.

use escapement_tickwave_view::roles::rgb;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{GlyphId, MetadataProvider};
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Mask, Paint as Brush, Path, PathBuilder, Pixmap,
    PixmapPaint, PremultipliedColorU8, Rect, Stroke, StrokeDash, Transform,
};

use crate::scene::{Item, PX_PER_INCH, Paint, Scene, strip_runs, whole};
use crate::svg::value;
use crate::text::{Face, shaped, units_per_em};
use crate::{Background, Colours, Error};

/// What fills or strokes `paint` at `alpha` on the face.
fn brush(scene: &Scene, paint: Paint, alpha: f64, night: bool) -> Result<Brush<'static>, Error> {
    let colour = value(paint, scene, night).colour;
    let [r, g, b] = rgb(&colour).ok_or_else(|| Error::Png(format!("colour {colour:?}")))?;
    let mut colour = Color::from_rgba8(r, g, b, 255);
    colour.set_alpha(alpha.clamp(0.0, 1.0) as f32);
    let mut brush = Brush::default();
    brush.set_color(colour);
    Ok(brush)
}

/// Each run a move then lines; closed where `close` says.
fn path(runs: &[Vec<(f64, f64)>], least: usize, close: bool) -> Option<Path> {
    let mut b = PathBuilder::new();
    for run in runs.iter().filter(|r| r.len() >= least) {
        for (k, &(x, y)) in run.iter().enumerate() {
            match k {
                0 => b.move_to(x as f32, y as f32),
                _ => b.line_to(x as f32, y as f32),
            }
        }
        if close {
            b.close();
        }
    }
    b.finish()
}

/// A glyph's outline into a path, its em square `size` px across, y down, from the pen's place.
struct Pen<'a> {
    b: &'a mut PathBuilder,
    at: (f32, f32),
}

impl OutlinePen for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.b.move_to(self.at.0 + x, self.at.1 - y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.b.line_to(self.at.0 + x, self.at.1 - y);
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        let (ox, oy) = self.at;
        self.b.quad_to(ox + cx0, oy - cy0, ox + x, oy - y);
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let (ox, oy) = self.at;
        self.b
            .cubic_to(ox + cx0, oy - cy0, ox + cx1, oy - cy1, ox + x, oy - y);
    }

    fn close(&mut self) {
        self.b.close();
    }
}

/// `text`'s glyphs in `face` at `size` px, the first's pen at (x, y) on the baseline, and how wide
/// their advances run.
fn glyphs(face: Face, size: f64, text: &str, (x, y): (f64, f64)) -> (Option<Path>, f64) {
    let font = read_fonts::FontRef::new(face.bytes()).expect("a carried face reads");
    let outlines = font.outline_glyphs();
    let px = size as f32 / units_per_em(face);
    let settings = || DrawSettings::unhinted(Size::new(size as f32), LocationRef::default());
    let mut b = PathBuilder::new();
    let mut pen = 0.0_f32;
    for g in shaped(face, text) {
        if let Some(glyph) = outlines.get(GlyphId::new(g.id)) {
            let at = (
                x as f32 + (pen + g.offset.0) * px,
                y as f32 - g.offset.1 * px,
            );
            // A glyph that doesn't draw leaves the others drawn.
            let _ = glyph.draw(settings(), &mut Pen { b: &mut b, at });
        }
        pen += g.advance;
    }
    (b.finish(), f64::from(pen * px))
}

/// `r` filled as a path, as resvg fills a `<rect>`: tiny-skia's `fill_rect` covers a fractional
/// edge differently.
fn fill(pixmap: &mut Pixmap, r: Option<Rect>, brush: &Brush<'_>, mask: Option<&Mask>) {
    if let Some(r) = r {
        let p = PathBuilder::from_rect(r);
        pixmap.fill_path(&p, brush, FillRule::Winding, Transform::identity(), mask);
    }
}

/// A circle about (x, y) as four cubic quarters, as usvg draws the SVG's arcs.
fn circle(b: &mut PathBuilder, x: f32, y: f32, r: f32) {
    // A quarter circle's control points lie this far along its tangents, in radii.
    const K: f32 = 0.552_284_8;
    let k = K * r;
    b.move_to(x + r, y);
    b.cubic_to(x + r, y + k, x + k, y + r, x, y + r);
    b.cubic_to(x - k, y + r, x - r, y + k, x - r, y);
    b.cubic_to(x - r, y - k, x - k, y - r, x, y - r);
    b.cubic_to(x + k, y - r, x + r, y - k, x + r, y);
    b.close();
}

/// `mask` and `inner` both: their coverages multiplied.
fn both(mask: Option<&Mask>, mut inner: Mask) -> Mask {
    if let Some(outer) = mask {
        for (i, o) in inner.data_mut().iter_mut().zip(outer.data()) {
            *i = (u16::from(*i) * u16::from(*o) / 255) as u8;
        }
    }
    inner
}

fn draw(
    pixmap: &mut Pixmap,
    scene: &Scene,
    items: &[Item],
    mask: Option<&Mask>,
    night: bool,
) -> Result<(), Error> {
    let none = Transform::identity();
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
                let brush = brush(scene, *paint, *alpha, night)?;
                let r = Rect::from_xywh(*x as f32, *y as f32, *w as f32, *h as f32);
                fill(pixmap, r, &brush, mask);
            }
            Item::Strip {
                left,
                y,
                depth,
                alpha,
                paint,
            } => {
                // Each run of columns at one opacity a rect, as the SVG writes them.
                for (start, end, a) in strip_runs(alpha) {
                    let brush = brush(scene, *paint, f64::from(a) / 255.0, night)?;
                    let (x, w) = (left + start as f64, (end - start) as f64);
                    let r = Rect::from_xywh(x as f32, *y as f32, w as f32, *depth as f32);
                    fill(pixmap, r, &brush, mask);
                }
            }
            Item::Path {
                runs,
                width,
                paint,
                dash,
            } => {
                let Some(p) = path(runs, 2, false) else {
                    continue;
                };
                let stroke = Stroke {
                    width: *width as f32,
                    miter_limit: 10.0,
                    line_cap: LineCap::Butt,
                    line_join: LineJoin::Miter,
                    dash: dash.as_ref().and_then(|d| {
                        let pattern = d.pattern.iter().map(|&x| x as f32).collect();
                        StrokeDash::new(pattern, d.offset as f32)
                    }),
                };
                pixmap.stroke_path(&p, &brush(scene, *paint, 1.0, night)?, &stroke, none, mask);
            }
            Item::Area { runs, paint, alpha } => {
                if let Some(p) = path(runs, 3, true) {
                    let brush = brush(scene, *paint, *alpha, night)?;
                    pixmap.fill_path(&p, &brush, FillRule::Winding, none, mask);
                }
            }
            Item::Dots { at, radius, paint } => {
                let mut b = PathBuilder::new();
                for &(x, y) in at {
                    circle(&mut b, x as f32, y as f32, *radius as f32);
                }
                if let Some(p) = b.finish() {
                    let brush = brush(scene, *paint, 1.0, night)?;
                    pixmap.fill_path(&p, &brush, FillRule::Winding, none, mask);
                }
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
                let (Some(p), advance) = glyphs(*face, *size, text, (*x, *y)) else {
                    continue;
                };
                // Squeezed as the SVG's textLength and spacingAndGlyphs squeeze it: across, about
                // its start.
                let k = match squeeze {
                    Some(w) if advance > 0.0 => (w / advance) as f32,
                    _ => 1.0,
                };
                let t = Transform::from_row(k, 0.0, 0.0, 1.0, *x as f32 * (1.0 - k), 0.0);
                let brush = brush(scene, *paint, 1.0, night)?;
                pixmap.fill_path(&p, &brush, FillRule::Winding, t, mask);
            }
            Item::Outline {
                x,
                y,
                w,
                h,
                width,
                paint,
            } => {
                let Some(r) = Rect::from_xywh(*x as f32, *y as f32, *w as f32, *h as f32) else {
                    continue;
                };
                let stroke = Stroke {
                    width: *width as f32,
                    ..Stroke::default()
                };
                let p = PathBuilder::from_rect(r);
                pixmap.stroke_path(&p, &brush(scene, *paint, 1.0, night)?, &stroke, none, mask);
            }
            Item::Clip { rects, items } => {
                let mut b = PathBuilder::new();
                for &(x, y, w, h) in rects {
                    if let Some(r) = Rect::from_xywh(x as f32, y as f32, w as f32, h as f32) {
                        b.push_rect(r);
                    }
                }
                let (Some(p), Some(mut inner)) =
                    (b.finish(), Mask::new(pixmap.width(), pixmap.height()))
                else {
                    continue;
                };
                inner.fill_path(&p, FillRule::Winding, true, none);
                let inner = both(mask, inner);
                draw(pixmap, scene, items, Some(&inner), night)?;
            }
            Item::Shade {
                left,
                top,
                width,
                height,
                alpha,
                paint,
            } => {
                let colour = value(*paint, scene, night).colour;
                let [r, g, b] =
                    rgb(&colour).ok_or_else(|| Error::Png(format!("colour {colour:?}")))?;
                let Some(mut shade) = Pixmap::new(*width, *height) else {
                    continue;
                };
                for (px, &a) in shade.pixels_mut().iter_mut().zip(alpha) {
                    let by = |c: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
                    if let Some(c) = PremultipliedColorU8::from_rgba(by(r), by(g), by(b), a) {
                        *px = c;
                    }
                }
                let paint = PixmapPaint::default();
                let (x, y) = (*left as i32, *top as i32);
                pixmap.draw_pixmap(x, y, shade.as_ref(), &paint, none, mask);
            }
        }
    }
    Ok(())
}

/// `alpha`, `width` by `height`, as a white PNG whose alpha is each: an SVG's mask of a shade,
/// which masks alike by luminance or by alpha.
pub(crate) fn mask(width: u32, height: u32, alpha: &[u8]) -> Result<Vec<u8>, Error> {
    let bytes: Vec<u8> = alpha.iter().flat_map(|&a| [255, a]).collect();
    write(
        width,
        height,
        ::png::ColorType::GrayscaleAlpha,
        None,
        &bytes,
    )
}

impl Scene {
    /// The scene as a PNG, a pixel each of its device pixels, in the colours of `colours`' face:
    /// what the SVG shows a reader on that face where its page sets none of the tokens. One on
    /// paper carries how many pixels it takes an inch, to the nearest a metre, as PNG counts them.
    pub fn png(&self, colours: Colours) -> Result<Vec<u8>, Error> {
        let a_metre = PX_PER_INCH * self.scale / 0.0254;
        let a_metre = self.paper.then_some(a_metre.round() as u32);
        encode(&self.pixmap(colours)?, a_metre)
    }

    /// The scene drawn, a pixel each of its device pixels, on `colours`' face, or the one its
    /// background's colour takes.
    fn pixmap(&self, colours: Colours) -> Result<Pixmap, Error> {
        let face = match self.background {
            Background::Colour(rgb) => Colours::on(rgb),
            Background::Surface | Background::Transparent => colours,
        };
        let night = face == Colours::Night;
        let (w, h) = (
            whole(self.width * self.scale),
            whole(self.height * self.scale),
        );
        let mut pixmap = Pixmap::new(w as u32, h as u32)
            .ok_or_else(|| Error::Png(format!("a {w} by {h} px image")))?;
        draw(&mut pixmap, self, &self.items, None, night)?;
        Ok(pixmap)
    }
}

/// `pixmap` as a PNG: three bytes a pixel where every pixel is opaque, their premultiplied colours
/// their colours, as the surface drawn first leaves them; else four, demultiplied, as tiny-skia
/// writes them.
// Inline in Scene::png, its one caller: compiled apart, its loop over the pixels runs slower.
#[inline]
fn encode(pixmap: &Pixmap, a_metre: Option<u32>) -> Result<Vec<u8>, Error> {
    let (pixels, _) = pixmap.data().as_chunks::<4>();
    let mut rgb = Vec::with_capacity(pixels.len() * 3);
    for p in pixels {
        if p[3] != u8::MAX {
            let rgba = pixmap.clone().take_demultiplied();
            return write(
                pixmap.width(),
                pixmap.height(),
                ::png::ColorType::Rgba,
                a_metre,
                &rgba,
            );
        }
        rgb.extend_from_slice(&p[..3]);
    }
    write(
        pixmap.width(),
        pixmap.height(),
        ::png::ColorType::Rgb,
        a_metre,
        &rgb,
    )
}

/// `bytes`, pixels `width` by `height` as `colour` lays them out, as a PNG deflated at level 6,
/// each row filtered as suits it; `a_metre`, the pixels it takes a metre, where it says.
fn write(
    width: u32,
    height: u32,
    colour: ::png::ColorType,
    a_metre: Option<u32>,
    bytes: &[u8],
) -> Result<Vec<u8>, Error> {
    let failed = |e: ::png::EncodingError| Error::Png(e.to_string());
    let mut out = Vec::new();
    let mut png = ::png::Encoder::new(&mut out, width, height);
    png.set_color(colour);
    png.set_depth(::png::BitDepth::Eight);
    png.set_deflate_compression(::png::DeflateCompression::Level(6));
    png.set_filter(::png::Filter::Adaptive);
    png.set_pixel_dims(a_metre.map(|n| ::png::PixelDimensions {
        xppu: n,
        yppu: n,
        unit: ::png::Unit::Meter,
    }));
    let mut writer = png.write_header().map_err(failed)?;
    writer.write_image_data(bytes).map_err(failed)?;
    writer.finish().map_err(failed)?;
    Ok(out)
}

#[cfg(test)]
mod oracle;
