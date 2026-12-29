//! What a render draws, as a list both writers take: rects, stroked paths and text, in device
//! pixels, each in a colour role and an opacity, some under a clip.

use std::collections::BTreeSet;

use escapement_tickwave_view::format::annotations::Colour;
use escapement_tickwave_view::format::annotations::roles::Role;

use crate::Background;
use crate::text::Face;

/// A colour: one of the design system's roles, the trace's, or an overlaid trace's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Paint {
    /// A role of site/tokens.css by its name, `ink-2` say.
    Role(&'static str),
    /// The trace's: the series where the ask names one, then the design system's value of it,
    /// else the stored view's colour, else ink (web/src/palette.ts, `resolvePalette`).
    Trace,
    /// An overlaid trace's, by its place in `Scene::overlaid`.
    Overlaid(usize),
    /// A decoder role's, by its place in `Scene::roles`: a part of a decoded item filled in the
    /// colour of who drives it.
    Driver(usize),
}

/// Where an overlaid trace's colour comes from (`overlay::colour`): its series where it names one,
/// then the design system's value of it, else its own colour, else its place in its overlay's
/// list.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OverlaidColour {
    pub series: Option<String>,
    pub own: Option<Colour>,
    pub place: usize,
}

/// A stroke's dash: its dash and gap lengths, and how far into them the path starts, in device px.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Dash {
    pub pattern: Vec<f64>,
    pub offset: f64,
}

/// How a wire's line draws: in line widths its dash, in CSS px what it is heavier than a trace's.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pen {
    pub paint: Paint,
    pub weight: f64,
    pub dash: Option<Vec<f64>>,
}

impl Pen {
    pub const fn plain(paint: Paint) -> Self {
        Pen {
            paint,
            weight: 0.0,
            dash: None,
        }
    }
}

/// A wire's columns `from` to `to`, and the pen that draws them.
pub(crate) struct Stroke<'a> {
    pub from: usize,
    pub to: usize,
    pub pen: &'a Pen,
}

/// The roles a render draws with: none of them may be one the reader's contrast setting changes
/// (tokens.rs holds it to that).
pub(crate) const ROLES: [&str; 9] = [
    "surface",
    "ink",
    "ink-2",
    "hair",
    "rule",
    "attention-ink",
    "attention-fill",
    "fault-ink",
    "fault-fill",
];

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Item {
    Rect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        paint: Paint,
        alpha: f64,
    },
    /// Columns a device px wide from `left`, each filled `depth` deep from `y` at its opacity out
    /// of 255: a layer of a trace's fills, as a canvas draws a strip of one-pixel columns
    /// stretched to the layer's depth.
    Strip {
        left: f64,
        y: f64,
        depth: f64,
        alpha: Vec<u8>,
        paint: Paint,
    },
    /// Stroked, not filled: each run a move then lines, `width` wide, butt ends and mitred joins
    /// as a canvas strokes, dashed where `dash` says.
    Path {
        runs: Vec<Vec<(f64, f64)>>,
        width: f64,
        paint: Paint,
        dash: Option<Dash>,
    },
    /// Filled: each run a closed outline, at `alpha`, as a canvas fills a path of them with the
    /// nonzero rule.
    Area {
        runs: Vec<Vec<(f64, f64)>>,
        paint: Paint,
        alpha: f64,
    },
    /// A filled circle of `radius` about each point.
    Dots {
        at: Vec<(f64, f64)>,
        radius: f64,
        paint: Paint,
    },
    /// Its baseline's start at (x, y). Where it is wider than `squeeze`, it is drawn squeezed into
    /// that width, as a canvas's `fillText` with a `maxWidth` draws it.
    Text {
        x: f64,
        y: f64,
        face: Face,
        size: f64,
        paint: Paint,
        text: String,
        squeeze: Option<f64>,
    },
    /// A rect's outline, `width` wide, centred on its edges, as a canvas strokes a `rect`.
    Outline {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        width: f64,
        paint: Paint,
    },
    /// `items` drawn inside `rects` alone.
    Clip {
        rects: Vec<(f64, f64, f64, f64)>,
        items: Vec<Item>,
    },
    /// A raster `width` by `height` device px from (`left`, `top`), each pixel filled in `paint`
    /// at its opacity out of 255, row by row: a persistence view's shade of one trace.
    Shade {
        left: f64,
        top: f64,
        width: u32,
        height: u32,
        alpha: Vec<u8>,
        paint: Paint,
    },
}

/// A strip's columns at one opacity, run by run: each run's first column, the column past its
/// last, and its opacity out of 255; runs at none left out.
pub(crate) fn strip_runs(alpha: &[u8]) -> impl Iterator<Item = (usize, usize, u8)> + '_ {
    let mut c = 0;
    std::iter::from_fn(move || {
        while c < alpha.len() {
            let (a, start) = (alpha[c], c);
            while c < alpha.len() && alpha[c] == a {
                c += 1;
            }
            if a > 0 {
                return Some((start, c, a));
            }
        }
        None
    })
}

/// CSS px an inch, as CSS defines one, and the mm one takes on paper.
pub(crate) const PX_PER_INCH: f64 = 96.0;
pub(crate) const MM_PER_PX: f64 = 25.4 / PX_PER_INCH;

/// The whole device px that hold `length` of them; a rounding error past a whole number holds no
/// more.
pub(crate) fn whole(length: f64) -> f64 {
    (length - 1e-6).ceil()
}

/// What a figure `w` by `h` device px begins with: its background out to whole px, so that a PNG's
/// last row and column are opaque, or nothing where it is transparent.
pub(crate) fn ground(background: Background, w: f64, h: f64) -> Vec<Item> {
    match background {
        Background::Transparent => vec![],
        Background::Surface | Background::Colour(_) => vec![Item::Rect {
            x: 0.0,
            y: 0.0,
            w: whole(w),
            h: whole(h),
            paint: Paint::Role("surface"),
            alpha: 1.0,
        }],
    }
}

/// The trace's colour as a render knows it: the series the ask names, and the stored view's
/// colour, day and night.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Trace {
    pub series: Option<String>,
    pub stored: Option<(String, String)>,
}

/// A window of a recording drawn: its size in CSS pixels, how many device pixels each takes, the
/// drawing list, the overlaid traces' colours, and the text it holds by face.
#[derive(Clone, Debug)]
pub struct Scene {
    pub(crate) width: f64,
    pub(crate) height: f64,
    pub(crate) scale: f64,
    /// Whether its size is one on paper (`Ask::paper`).
    pub(crate) paper: bool,
    pub(crate) background: Background,
    pub(crate) items: Vec<Item>,
    pub(crate) trace: Trace,
    pub(crate) overlaid: Vec<OverlaidColour>,
    /// The sidecar's roles, then each decoder role it doesn't declare, in its analyses' order:
    /// what a `Paint::Driver` names, and its place among them its colour's fallback.
    pub(crate) roles: Vec<Role>,
    pub(crate) drawn: Vec<(Face, BTreeSet<char>)>,
}

impl Scene {
    /// Its width in CSS pixels: what an image of it is shown at.
    pub fn width(&self) -> f64 {
        self.width
    }

    /// Its height in CSS pixels.
    pub fn height(&self) -> f64 {
        self.height
    }

    /// The whole device pixels it takes, across and down: its PNG's width and height.
    pub fn pixels(&self) -> (u32, u32) {
        let px = |css: f64| whole(css * self.scale) as u32;
        (px(self.width), px(self.height))
    }
}
