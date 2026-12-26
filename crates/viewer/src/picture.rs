//! File's "Save a picture…": the plot as the window shows it, taken from a frame drawn after the menu
//! has closed and with the pointer gone, so it holds nothing either adds.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use eframe::egui::{self, ColorImage};

#[derive(Default)]
pub enum Picture {
    #[default]
    None,
    /// The menu asked for one.
    Asked,
    /// The next frame is the one to take: its pointer is gone.
    Next,
    Taking(Receiver<ColorImage>),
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

    /// Once the frame has drawn the plot at `rect`: asks the window for what it paints there.
    pub fn drawn(&mut self, ctx: &egui::Context, rect: egui::Rect) {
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
                *self = Picture::Taking(picture);
            }
            Picture::None | Picture::Taking(_) => {}
        }
    }

    /// The picture, once the window has given it.
    pub fn take(&self) -> Option<ColorImage> {
        match self {
            Picture::Taking(picture) => picture.try_recv().ok(),
            _ => None,
        }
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
