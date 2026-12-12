//! A window of a recording drawn once, as tickwave's web view draws it: a still figure for a page,
//! a README or a reader that takes an image. Every rule it draws by comes from the view crate (the
//! columns, a digital column's look, the time axis); this crate lays them out and writes them.
//!
//! [`render`] reads the window, finer than a view does (`Oversample`), and lays it out as a
//! [`Scene`]: a list of rects, stroked paths and text in device pixels, which [`Scene::svg`]
//! writes as an SVG that stands alone. Text is shaped with the site's faces, carried in the
//! binary, and an SVG embeds a subset of each face it uses. Colours are the design system's roles,
//! the page's tokens first.
//!
//! This version draws digital and analog channels and the time axis.

use std::ops::Range;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_view::spans::known_spans;
use escapement_tickwave_view::{ChannelKind, Drawn, Oversample, Recording, Resolution};

mod analog;
mod plot;
mod scene;
mod svg;
mod text;
mod tokens;

pub use scene::Scene;
pub use text::LICENCES;

use plot::{View, layout};
use scene::{Item, Paint, Trace};
use text::{Face, Text};

/// Why a render didn't draw.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    #[error(transparent)]
    View(#[from] escapement_tickwave_view::Error),
    /// A face's subset didn't build.
    #[error("a font subset: {0}")]
    Font(String),
    /// A channel this version draws no row of yet.
    #[error("channel {0}: {1}")]
    Channel(String, &'static str),
}

/// What to draw: a window of the recording, its channels in order, and how.
#[derive(Clone, Debug)]
pub struct Ask {
    window: Range<i64>,
    channels: Vec<usize>,
    width: f64,
    scale: f64,
    oversample: Oversample,
    series: Option<String>,
}

impl Ask {
    /// `channels`, by index, over `window`, in axis ticks; 960 CSS px wide, at 2 device px each,
    /// read at `Oversample`'s default.
    pub fn new(window: Range<i64>, channels: Vec<usize>) -> Self {
        Self {
            window,
            channels,
            width: 960.0,
            scale: 2.0,
            oversample: Oversample::default(),
            series: None,
        }
    }

    /// The width the figure is shown at, in CSS px: names, labels and their crowding are decided
    /// at it.
    #[must_use]
    pub fn width(mut self, css_px: f64) -> Self {
        self.width = css_px;
        self
    }

    /// Device pixels a CSS px, at least a quarter: the columns a trace is read in, and a raster's
    /// resolution.
    #[must_use]
    pub fn scale(mut self, device_px: f64) -> Self {
        self.scale = device_px;
        self
    }

    #[must_use]
    pub fn oversample(mut self, oversample: Oversample) -> Self {
        self.oversample = oversample;
        self
    }

    /// A series name, such as `verge`: the traces take the page's `--series-verge`, as a view's
    /// `series` attribute has them, the stored view's colour or ink under it.
    #[must_use]
    pub fn series(mut self, series: Option<String>) -> Self {
        self.series = series;
        self
    }
}

/// `ask`'s window of `rec`, laid out. `progress` is told, for each channel by its place in the
/// ask, the edges read so far and how many its window holds, as `Recording::render_columns`
/// tells it. Cancel stops the read with `Error::View(Cancelled)`.
pub fn render(
    rec: &Recording,
    ask: &Ask,
    cancel: &AtomicBool,
    progress: &dyn Fn(usize, u64, u64),
) -> Result<Scene, Error> {
    let s = ask.scale.max(0.25);
    let width = ask.width;
    let window = ask.window.start..ask.window.end.max(ask.window.start + 1);
    let text = Text::default();
    let infos = rec.channels();
    let info = |c: usize| {
        infos
            .get(c)
            .ok_or(Error::View(escapement_tickwave_view::Error::NoChannel(c)))
    };
    let analog = |c: usize| {
        matches!(
            infos.get(c).map(|i| &i.kind),
            Some(ChannelKind::Analog | ChannelKind::Derived { .. })
        )
    };
    // Each analog channel's whole range, before the layout: its marks widen the names column.
    let mut ranges = Vec::with_capacity(ask.channels.len());
    for &c in &ask.channels {
        ranges.push(match analog(c) {
            true => {
                let (lo, hi) = analog::extremes(rec, c, cancel)?;
                analog::rounded(lo, hi, info(c)?.resolution.map(Resolution::step))
            }
            false => None,
        });
    }
    let mut gutter: f64 = 0.0;
    for (&c, range) in ask.channels.iter().zip(&ranges) {
        let ch = info(c)?;
        gutter = gutter.max(f64::from(text.width(
            Face::Text500,
            plot::LABEL_PX as f32,
            &ch.name,
        )));
        if let Some(r) = range {
            gutter = gutter.max(analog::labels_width(&text, r, &ch.unit));
        }
    }
    let sizes: Vec<(f64, f64)> = (ask.channels.iter().enumerate())
        .map(|(k, &c)| match analog(c) {
            true => (if k > 0 { analog::ABOVE } else { 0.0 }, analog::ROW),
            false => (0.0, plot::ROW),
        })
        .collect();
    let l = layout(width, gutter, &sizes);
    let v = View {
        layout: &l,
        window: &window,
    };
    let columns = ((l.right - l.left) * s).round().max(1.0);
    let per = (window.end - window.start) as f64 / columns;
    let mut items = vec![Item::Rect {
        x: 0.0,
        y: 0.0,
        w: width * s,
        h: l.height * s,
        paint: Paint::Role("surface"),
        alpha: 1.0,
    }];
    for (row, &c) in ask.channels.iter().enumerate() {
        let (top, height) = l.rows[row];
        let ch = info(c)?;
        plot::name(&text, &l, (top, height), &ch.name, s, &mut items);
        match ch.kind {
            ChannelKind::Unavailable => plot::unavailable(&text, &l, top, s, &mut items),
            ChannelKind::Digital => {
                let drawn = rec.render_columns(
                    c,
                    window.clone(),
                    columns as u32,
                    ask.oversample,
                    cancel,
                    &|done, total| progress(row, done, total),
                )?;
                let Drawn::Digital {
                    columns: cols,
                    gaps,
                    ..
                } = drawn
                else {
                    return Err(Error::Channel(ch.name.clone(), "not read as digital"));
                };
                let place = rec.known(c)?;
                let known = known_spans(&place, window.start, window.end);
                let extent = place.start()..place.end();
                plot::lane(
                    &v,
                    top,
                    &cols,
                    per,
                    rec.timebase(),
                    &known,
                    extent,
                    &gaps,
                    s,
                    &mut items,
                );
            }
            ChannelKind::Analog | ChannelKind::Derived { .. } => {
                let Some(r) = ranges[row] else {
                    continue;
                };
                analog::marks(&text, &l, (top, height), &r, &ch.unit, s, &mut items);
                let drawn = rec.render_columns(
                    c,
                    window.clone(),
                    columns as u32,
                    ask.oversample,
                    cancel,
                    &|done, total| progress(row, done, total),
                )?;
                let Drawn::Analog {
                    columns: cols,
                    samples,
                    lost,
                    ..
                } = drawn
                else {
                    return Err(Error::Channel(ch.name.clone(), "not read as analog"));
                };
                let read = analog::Read {
                    columns: &cols,
                    samples: samples.as_deref(),
                };
                let look = analog::Look {
                    paint: Paint::Trace,
                };
                let place = rec.known(c)?;
                analog::trace(
                    &v,
                    (top, height),
                    &r,
                    &read,
                    &place,
                    per,
                    &look,
                    s,
                    &mut items,
                );
                analog::washes(&v, (top, height), &lost, s, &mut items);
            }
        }
    }
    plot::axis(&text, &v, rec.timebase(), s, &mut items);
    let stored = (rec.stored_view().ok().flatten()).and_then(|v| v.colour);
    Ok(Scene {
        width,
        height: l.height,
        scale: s,
        items,
        trace: Trace {
            series: ask.series.clone(),
            stored: stored.map(|c| (c.day, c.night)),
        },
        drawn: text.drawn(),
    })
}
