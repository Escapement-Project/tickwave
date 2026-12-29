//! "Save a picture of this window…": the plot as the window shows it, taken from a frame drawn after the
//! sheet has closed and with the pointer gone, so it holds nothing either adds. With it goes what an SVG
//! of that frame is drawn from.

use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use eframe::egui::{self, ColorImage};

use crate::figure::Figure;

/// Why a recording being written has no SVG.
const GROWING: &str =
    "an SVG can be saved once the recording is finished. Until then, name it .png";

#[derive(Default)]
pub enum Picture {
    #[default]
    None,
    /// The reader asked for one.
    Asked,
    /// The next frame is the one to take: its pointer is gone.
    Next,
    Taking(Receiver<ColorImage>, Option<Box<Figure>>),
}

/// The plot as a frame showed it.
pub struct Taken {
    pub image: ColorImage,
    /// None where nothing but the window can say what it showed.
    pub figure: Option<Figure>,
}

impl Picture {
    /// Before a frame: where one was asked for, takes the pointer out of `raw`.
    pub fn before(&mut self, raw: &mut egui::RawInput) {
        if let Picture::Asked = self {
            raw.events.push(egui::Event::PointerGone);
            *self = Picture::Next;
        }
    }

    /// Whether the frame being drawn is the one to take, which leaves out what only the pointer
    /// needs.
    pub fn next(&self) -> bool {
        matches!(self, Picture::Next)
    }

    /// Once the frame has drawn the plot at `rect`: asks the window for what it paints there, to go
    /// with the `figure` of that frame.
    pub fn drawn(&mut self, ctx: &egui::Context, rect: egui::Rect, figure: Option<Figure>) {
        match self {
            Picture::Asked => ctx.request_repaint(),
            Picture::Next => {
                let (send, picture) = channel();
                let again = ctx.clone();
                let pixels = ctx.pixels_per_point();
                let take = move |window: Arc<ColorImage>| {
                    let _ = send.send(cut(&window, rect, pixels));
                    again.request_repaint();
                };
                ctx.request_screenshot(take);
                *self = Picture::Taking(picture, figure.map(Box::new));
            }
            Picture::None | Picture::Taking(..) => {}
        }
    }

    /// The picture, once the window has given it.
    pub fn take(&mut self) -> Option<Taken> {
        let Picture::Taking(picture, figure) = self else {
            return None;
        };
        let (image, figure) = (
            picture.try_recv().ok()?,
            figure.take().map(|figure| *figure),
        );
        *self = Picture::None;
        Some(Taken { image, figure })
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
        let svg = self.figure.as_ref().map(|_| ("SVG drawing", "svg"));
        std::iter::once(("PNG picture", "png")).chain(svg)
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
            None => Err(GROWING.into()),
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
