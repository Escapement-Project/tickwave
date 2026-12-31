//! "Save a picture of this window…": the plot as the window shows it, taken from a frame drawn after the
//! sheet has closed and with the pointer gone, so it holds nothing either adds. With it goes what an SVG
//! of that frame is drawn from.

use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use eframe::egui::{self, ColorImage};
use escapement_tickwave_words::{Marked, of, tr, tr_mark};

use crate::figure::Figure;

/// Why a recording being written has no SVG.
const GROWING: Marked =
    tr_mark!("an SVG can be saved once the recording is finished. Until then, name it .png");

#[derive(Default)]
pub enum Picture {
    #[default]
    None,
    /// The window was asked in this frame for what it paints in the next.
    Asked(u64, Receiver<Arc<ColorImage>>),
    /// The frame being drawn is the one to take: its pointer is gone.
    Next(Receiver<Arc<ColorImage>>, Option<Plot>),
    Taking(Receiver<Arc<ColorImage>>, Plot),
}

/// The plot as the frame to take has it: where, in points of `pixels` each, and what an SVG of it is
/// drawn from.
pub struct Plot {
    at: egui::Rect,
    pixels: f32,
    figure: Option<Box<Figure>>,
}

/// The plot as a frame showed it.
pub struct Taken {
    pub image: ColorImage,
    /// None where nothing but the window can say what it showed.
    pub figure: Option<Figure>,
}

impl Picture {
    /// Asks the window for a picture. It gives what it paints after the frame that asks.
    pub fn ask(&mut self, ctx: &egui::Context) {
        let (send, window) = channel();
        let again = ctx.clone();
        ctx.request_screenshot(move |window| {
            let _ = send.send(window);
            again.request_repaint();
        });
        *self = Picture::Asked(ctx.cumulative_frame_nr(), window);
    }

    /// Before every frame: takes the pointer out of `raw` for the one the window gives.
    pub fn before(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        *self = match std::mem::take(self) {
            Picture::Asked(asked, window) if ctx.cumulative_frame_nr() == asked + 1 => {
                raw.events.push(egui::Event::PointerGone);
                Picture::Next(window, None)
            }
            // Another tab was drawn in the frame it gave.
            Picture::Asked(..) => return self.ask(ctx),
            Picture::Next(window, plot) => {
                plot.map_or(Picture::None, |plot| Picture::Taking(window, plot))
            }
            same => same,
        };
    }

    /// Whether the frame being drawn is the one to take, which leaves out what only the pointer
    /// needs.
    pub fn next(&self) -> bool {
        matches!(self, Picture::Next(..))
    }

    /// Once the frame to take has drawn the plot at `at`, with the `figure` of it.
    pub fn drawn(&mut self, ctx: &egui::Context, at: egui::Rect, figure: Option<Figure>) {
        if let Picture::Next(_, plot) = self {
            *plot = Some(Plot {
                at,
                pixels: ctx.pixels_per_point(),
                figure: figure.map(Box::new),
            });
        }
    }

    /// The picture, once the window has given it.
    pub fn take(&mut self) -> Option<Taken> {
        let Picture::Taking(window, plot) = self else {
            return None;
        };
        let window = window.try_recv().ok()?;
        let taken = Taken {
            image: cut(&window, plot.at, plot.pixels),
            figure: plot.figure.take().map(|figure| *figure),
        };
        *self = Picture::None;
        Some(taken)
    }
}

/// The part of `window` at `rect`, in points of `pixels` each, as much of it as the window holds.
fn cut(window: &ColorImage, rect: egui::Rect, pixels: f32) -> ColorImage {
    let [w, h] = window.size;
    let at = |v: f32, most: usize| ((v * pixels).round().max(0.0) as usize).min(most);
    let (x, y) = (at(rect.left(), w), at(rect.top(), h));
    let size = [at(rect.right(), w) - x, at(rect.bottom(), h) - y];
    window.region_by_pixels([x, y], size)
}

impl Taken {
    /// The kinds of file it can be written as, each by its extension.
    pub fn kinds(&self) -> impl Iterator<Item = (&'static str, &'static str)> {
        let svg = self.figure.as_ref().map(|_| (tr!("SVG drawing"), "svg"));
        std::iter::once((tr!("PNG picture"), "png")).chain(svg)
    }

    /// Its bytes for a file named `path`: an SVG where that is what the name ends in, else a PNG.
    pub fn written(self, path: &Path) -> Result<Vec<u8>, String> {
        let svg = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("svg"));
        match self.figure {
            _ if !svg => png(&self.image).map_err(|why| why.to_string()),
            Some(figure) => match figure.svg() {
                Ok(svg) => Ok(svg.into_bytes()),
                Err(why) => Err(why.to_string()),
            },
            None => Err(of(GROWING).into()),
        }
    }
}

/// `picture` as a PNG. A window's own alpha says nothing of the plot, so none is written.
pub fn png(picture: &ColorImage) -> Result<Vec<u8>, png::EncodingError> {
    let mut out = Vec::new();
    let [w, h] = picture.size.map(|n| n as u32);
    let mut encoder = png::Encoder::new(&mut out, w, h);
    encoder.set_color(png::ColorType::Rgb);
    let rgb: Vec<u8> = (picture.pixels.iter())
        .flat_map(|p| [p.r(), p.g(), p.b()])
        .collect();
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&rgb)?;
    writer.finish()?;
    Ok(out)
}
