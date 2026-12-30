//! A window of a recording drawn once, as tickwave's web view draws it: a still figure for a page,
//! a README or a reader that takes an image. Every rule it draws by comes from the view crate (the
//! columns, a digital column's look, the time axis); this crate lays them out and writes them.
//!
//! [`render`] reads the window, finer than a view does (`Oversample`), and lays it out as a
//! [`Scene`]: a list of rects, stroked paths and text in device pixels, which [`Scene::svg`]
//! writes as an SVG that stands alone, and `Scene::png` (the `png` feature, on by default) as a
//! PNG of one face. Text is shaped with the site's faces, carried in the binary, and an SVG embeds
//! a subset of each face it uses. Colours are the design system's roles, the page's tokens first
//! in an SVG.
//!
//! This version draws digital and analog channels, the channels a recording overlays in one row,
//! a decode's rows among them, the lane of notes, the time axis and two cursors; or in their place
//! a persistence view (`Ask::fold`).

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_decode::recipe::Registry;
use escapement_tickwave_view::format::annotations::OverlayScale;
use escapement_tickwave_view::overlay::{self, Overlay, RowOf};
use escapement_tickwave_view::persistence::Persistence;
use escapement_tickwave_view::readouts::finest_step;
use escapement_tickwave_view::roles::{Dash, rgb};
use escapement_tickwave_view::scale::{ValueRange, scale_limits};
use escapement_tickwave_view::spans::{ChannelPlace, known_spans};
use escapement_tickwave_view::{
    AnalogColumns, ChannelInfo, ChannelKind, Drawn, Oversample, Point, Recording, Resolution,
};

mod analog;
mod colour;
mod cursors;
mod decoded;
mod drivers;
mod lengths;
mod notes;
mod overlaid;
mod persist;
mod plot;
#[cfg(feature = "png")]
mod png;
mod rows;
mod scene;
mod svg;
mod text;
mod tokens;

pub use decoded::Decode;
pub use scene::Scene;
pub use text::LICENCES;

use drivers::Drivers;
use plot::{Layout, View};
use rows::{Is, Line};
use scene::{Item, Paint, Trace};
use text::Text;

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
    /// The recording's `[[decode]]` tables didn't bind, or their decode failed.
    #[error("the decode: {0}")]
    Decode(String),
    /// A PNG wasn't written: an image too large, or a colour it can't take.
    #[error("the PNG: {0}")]
    Png(String),
    /// A persistence view wasn't drawn: what it needs that the render doesn't have.
    #[error("the persistence view: {0}")]
    Persistence(String),
}

/// Why a build without the `png` feature draws no persistence view.
pub(crate) const NO_PNG: &str =
    "this build leaves out the PNG encoder a persistence SVG embeds; build with the png feature";

/// The design system's colours a raster takes for one face, by day or by night, where an SVG
/// follows the reader's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Colours {
    #[default]
    Day,
    Night,
}

impl Colours {
    /// The face whose ink stands out more on `background`: day's where that is lighter than halfway
    /// between the two inks, by the ratio a contrast is.
    pub(crate) fn on(background: [u8; 3]) -> Self {
        let luminance = |rgb: [u8; 3]| {
            let [r, g, b] = rgb.map(|c| (f64::from(c) / 255.0).powf(2.2));
            0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
        };
        let ink = tokens::role("ink").expect("an ink");
        let of = |hex: &str| luminance(rgb(hex).expect("a role is #rrggbb"));
        match luminance(background).powi(2) < of(&ink.day) * of(&ink.night) {
            true => Colours::Night,
            false => Colours::Day,
        }
    }
}

/// What a figure is drawn on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Background {
    /// The page's surface, by day and by night.
    #[default]
    Surface,
    /// Nothing, so what the figure lies on shows through. An SVG still follows its reader's face,
    /// and a PNG is in the ink of the face `Scene::png` is asked for.
    Transparent,
    /// Red, green and blue. It is one colour by day and by night, so the figure has one face, the
    /// one whose ink reads on it: an SVG then follows neither its reader's face nor a page's
    /// tokens, and `Scene::png` draws that face whichever it is asked for.
    Colour([u8; 3]),
}

/// The values an analog row shows, as a view's `values` attribute chooses them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Values {
    /// The channel's whole range, out to round steps.
    #[default]
    Whole,
    /// The least to the greatest value the window shows, within the row's limits.
    Fit,
}

/// The decoders whose every row a figure draws, by their analyses' ids: the others are folded to the
/// row that stands for them, as a view shows them before its reader opens one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unfold {
    All,
    Only(Vec<String>),
}

impl Unfold {
    fn has(&self, id: &str) -> bool {
        match self {
            Unfold::All => true,
            Unfold::Only(ids) => ids.iter().any(|i| i == id),
        }
    }
}

/// What to draw: a window of the recording, its channels in order, and how.
#[derive(Clone, Debug)]
pub struct Ask {
    window: Range<i64>,
    channels: Vec<usize>,
    width: f64,
    scale: f64,
    paper: bool,
    background: Background,
    oversample: Oversample,
    series: Option<String>,
    overlays: Option<Vec<Overlay>>,
    values: Values,
    decoders: Option<Registry>,
    of: Option<notes::Of>,
    fold: Option<Persistence>,
    lengths: Vec<usize>,
    unfold: Unfold,
    as_window: bool,
    cursors: [Option<i64>; 2],
    names: BTreeMap<usize, String>,
    says: Option<String>,
    heights: BTreeMap<usize, f64>,
    ranges: BTreeMap<usize, ValueRange>,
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
            paper: false,
            background: Background::Surface,
            oversample: Oversample::default(),
            series: None,
            overlays: None,
            values: Values::Whole,
            decoders: None,
            of: None,
            fold: None,
            lengths: vec![],
            unfold: Unfold::Only(vec![]),
            as_window: false,
            cursors: [None, None],
            names: BTreeMap::new(),
            says: None,
            heights: BTreeMap::new(),
            ranges: BTreeMap::new(),
        }
    }

    /// A table's fold, its whole `around` over the width, in place of a window and its channels
    /// (ANNOTATIONS.md, "Persistence"). It folds to the end, a decode's walk feeding it where the
    /// table needs decoded items. Of the rest asked, the size, background, series and decoders
    /// apply; the fold reads as it does whatever the oversampling, an occurrence busier than 64
    /// edges or samples a column from an overview. `progress` is told each anchor's occurrences
    /// folded and how many there are, 0 until that is known, under the anchor's place among the
    /// table's anchors.
    pub fn fold(table: Persistence) -> Self {
        let window = table.around();
        Self {
            fold: Some(table),
            ..Self::new(window, vec![])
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

    /// The width the figure is printed at, `mm` wide, at `dpi` device pixels an inch: `width` and
    /// `scale` at a CSS px of 1/96 inch, so a name is set at 9.75 pt and an axis label at 8.25 pt
    /// whatever the width. The SVG gives its size in mm, and the PNG carries its pixels an inch.
    #[must_use]
    pub fn paper(mut self, mm: f64, dpi: f64) -> Self {
        self.width = mm / scene::MM_PER_PX;
        self.scale = dpi / scene::PX_PER_INCH;
        self.paper = true;
        self
    }

    /// What the figure is drawn on, the page's surface unless set.
    #[must_use]
    pub fn background(mut self, background: Background) -> Self {
        self.background = background;
        self
    }

    #[must_use]
    pub fn oversample(mut self, oversample: Oversample) -> Self {
        self.oversample = oversample;
        self
    }

    /// A series name, such as `verge`: the traces take the page's `--series-verge`, as a view's
    /// `series` attribute has them, the design system's value of it under it. A series tokens.css
    /// gives none takes the stored view's colour or ink under it.
    #[must_use]
    pub fn series(mut self, series: Option<String>) -> Self {
        self.series = series;
        self
    }

    /// The overlays to draw, among those `Recording::overlays` declares: None, the default, draws
    /// each one the recording declares, and an empty list none, so each channel takes a row of
    /// its own.
    #[must_use]
    pub fn overlays(mut self, overlays: Option<Vec<Overlay>>) -> Self {
        self.overlays = overlays;
        self
    }

    /// The values each analog row shows: its whole range, the default, or those the window shows.
    #[must_use]
    pub fn values(mut self, values: Values) -> Self {
        self.values = values;
        self
    }

    /// The decoders the recording's `[[decode]]` tables bind through: each takes its rows among the
    /// channels', as a view lists them. Without them, the default, none does.
    #[must_use]
    pub fn decoders(mut self, registry: Registry) -> Self {
        self.decoders = Some(registry);
        self
    }

    /// The channels, of those shown, whose pulse lengths take a row under their own: digital ones.
    /// Those unlike the rest are marked there by `look::Lasts`.
    #[must_use]
    pub fn lengths(mut self, channels: Vec<usize>) -> Self {
        self.lengths = channels;
        self
    }

    /// The decoders whose every row is drawn; none, the default, folds each to one row.
    #[must_use]
    pub fn unfold(mut self, unfold: Unfold) -> Self {
        self.unfold = unfold;
        self
    }

    /// The rows of a viewer's own window, in place of a figure's: a folded decoder names its wires
    /// beside its own name, where a figure has their rows, and an unfolded one keeps the rows that
    /// have nothing in the window.
    #[must_use]
    pub fn as_window(mut self) -> Self {
        self.as_window = true;
        self
    }

    /// Cursors A and B, in axis ticks: each a line down the rows with its time over it, and
    /// between two how long it is from one to the other. One outside the window isn't drawn.
    #[must_use]
    pub fn cursors(mut self, at: [Option<i64>; 2]) -> Self {
        self.cursors = at;
        self
    }

    /// What channels are called in place of their names, by index: those a reader has typed for a
    /// capture not yet saved.
    #[must_use]
    pub fn names(mut self, names: impl IntoIterator<Item = (usize, String)>) -> Self {
        self.names = names.into_iter().collect();
        self
    }

    /// What stands over a persistence view's key (`Ask::fold`), in a line of its own: what the view is
    /// of. Nothing unless given.
    #[must_use]
    pub fn says(mut self, words: impl Into<String>) -> Self {
        self.says = Some(words.into());
        self
    }

    /// How tall channels' rows are, by index, in CSS px: where a reader has set them, say. An
    /// overlaid row is as tall as its first channel's. The others, and one too low to draw in,
    /// have a view's own height.
    #[must_use]
    pub fn heights(mut self, heights: impl IntoIterator<Item = (usize, f64)>) -> Self {
        self.heights = heights.into_iter().collect();
        self
    }

    /// The least and greatest value the rows of analog channels show, by index, in place of what
    /// `values` gives them. Traces that share a scale take the first one's.
    #[must_use]
    pub fn ranges(mut self, ranges: impl IntoIterator<Item = (usize, (f64, f64))>) -> Self {
        let ranges = ranges
            .into_iter()
            .map(|(c, (lo, hi))| (c, ValueRange { lo, hi }));
        self.ranges = ranges.filter(|(_, r)| r.lo < r.hi).collect();
        self
    }

    /// `channels` by the names it gives them.
    fn named<'c>(&self, channels: &'c [ChannelInfo]) -> Cow<'c, [ChannelInfo]> {
        let mut named = Cow::Borrowed(channels);
        for (&c, name) in &self.names {
            if channels.get(c).is_some_and(|i| i.name != *name) {
                named.to_mut()[c].name.clone_from(name);
            }
        }
        named
    }

    /// The annotation the figure is of, `id` from `start` to `end`, or a point: the notes drawn are
    /// its own and those of the annotations wholly inside it, in place of all a view would show. Of a
    /// decoded item, or an alias of one, its decoder's rows are the item's own, its bits and the
    /// wires it was read from, as a view that cites it has them.
    #[must_use]
    pub fn annotation(mut self, id: impl Into<String>, start: i64, end: Option<i64>) -> Self {
        let id = id.into();
        self.of = Some(notes::Of { id, start, end });
        self
    }
}

/// The tallest a row is made, in CSS px.
const HEIGHT_AT_MOST: f64 = 4096.0;

/// Where channel `c` is in the ask: a row reports its read under that place.
fn place_in(ask: &Ask, c: usize) -> usize {
    ask.channels.iter().position(|&a| a == c).unwrap_or(0)
}

/// A row as the render lays it out: a channel's, over its whole range where it is analog and with
/// the lengths of its pulses under it where they were asked for, or an overlay's.
enum Planned {
    Channel {
        channel: usize,
        range: Option<analog::Values>,
        lengths: Option<lengths::Row>,
    },
    Overlay(Overlaid),
}

impl Planned {
    /// The first channel it draws, which places it among the rows.
    fn first(&self) -> usize {
        match self {
            Planned::Channel { channel, .. } => *channel,
            Planned::Overlay(o) => o.traces.first().map_or(usize::MAX, |t| t.channel),
        }
    }

    /// Its channel's name, or its overlay's.
    fn name(&self, infos: &[ChannelInfo]) -> String {
        match self {
            Planned::Channel { channel, .. } => infos.get(*channel).map(|i| i.name.clone()),
            Planned::Overlay(o) => Some(o.label.clone()),
        }
        .unwrap_or_default()
    }

    fn has_lengths(&self) -> bool {
        matches!(
            self,
            Planned::Channel {
                lengths: Some(_),
                ..
            }
        )
    }

    /// Its height, in CSS px, without its pulses' lengths, which have a row of their own: the one
    /// `given` its first channel, where that is enough.
    fn height(
        &self,
        infos: &[ChannelInfo],
        drivers: &Drivers,
        given: &BTreeMap<usize, f64>,
    ) -> f64 {
        let (least, own) = match self {
            Planned::Channel { channel, .. } if is_analog(infos, *channel) => {
                (analog::LEAST, analog::ROW)
            }
            Planned::Channel { channel, .. } => {
                let key = drivers.least(*channel).unwrap_or(0.0);
                (plot::LEAST.max(key), plot::ROW.max(key))
            }
            Planned::Overlay(o) => {
                let least = overlaid::least(o.traces.len(), o.shared);
                (least, analog::ROW.max(least))
            }
        };
        let given = given
            .get(&self.first())
            .filter(|h| (least..=HEIGHT_AT_MOST).contains(h));
        given.copied().unwrap_or(own)
    }
}

/// An overlaid row: its label, whether its traces share a scale, and its traces in the overlay's
/// order.
struct Overlaid {
    label: String,
    shared: bool,
    traces: Vec<Traced>,
}

impl Overlaid {
    /// `overlay`'s row of the traces at `places`, over the values each channel `held`. Their colours go
    /// on `colours`, in the order their paints name them.
    fn of(
        overlay: &Overlay,
        places: &[usize],
        infos: &[ChannelInfo],
        held: impl Fn(usize) -> (f64, f64),
        colours: &mut Vec<scene::OverlaidColour>,
    ) -> Result<Self, Error> {
        let shared = overlay.scale() == OverlayScale::Shared;
        let channel = |p: usize| overlay.traces()[p].channel();
        let fits: Vec<Option<ValueRange>> = (places.iter())
            .map(|&p| {
                let (lo, hi) = held(channel(p));
                Some(ValueRange { lo, hi })
            })
            .collect();
        let own: Vec<Option<f64>> = (places.iter())
            .map(|&p| resolution(infos, channel(p)))
            .collect();
        let ranges = (overlay::wholes(overlay.scale(), &fits, &own).into_iter())
            .map(|w| w.map(analog::Values::of));
        let mut traces = Vec::with_capacity(places.len());
        for (&p, range) in places.iter().zip(ranges) {
            let t = &overlay.traces()[p];
            let dash = overlay::dash(t.dash(), p, tokens::pattern);
            colours.push(scene::OverlaidColour {
                series: t.series().map(str::to_owned),
                own: t.colour().cloned(),
                place: p,
            });
            traces.push(Traced {
                channel: t.channel(),
                swatch: overlay::swatch_length(&dash, plot::LINE_WEIGHT, overlaid::KEY_SWATCH),
                look: analog::Look {
                    paint: Paint::Overlaid(colours.len() - 1),
                    dash: match dash {
                        Dash::Pattern(d) => Some(d),
                        _ => None,
                    },
                },
                range,
            });
        }
        let label = match overlay.label() {
            Some(l) => l.to_owned(),
            None => (traces.iter())
                .map(|t| info(infos, t.channel).map(|c| c.name.as_str()))
                .collect::<Result<Vec<_>, _>>()?
                .join(" / "),
        };
        Ok(Self {
            label,
            shared,
            traces,
        })
    }
}

/// A trace of an overlaid row: its channel, look, swatch length in CSS px, and range.
struct Traced {
    channel: usize,
    look: analog::Look,
    swatch: f64,
    range: Option<analog::Values>,
}

/// Overlaid row `o`'s traces as its names column shows them, each over its range of `ranges`.
fn keys<'a>(
    o: &'a Overlaid,
    ranges: &'a [Option<analog::Values>],
    infos: &'a [ChannelInfo],
) -> Vec<overlaid::Key<'a>> {
    (o.traces.iter().zip(ranges))
        .filter_map(|(t, range)| {
            let ch = infos.get(t.channel)?;
            Some(overlaid::Key {
                name: &ch.name,
                look: &t.look,
                swatch: t.swatch,
                range: range.as_ref().map(|r| (r, ch.unit.as_str())),
            })
        })
        .collect()
}

/// An analog channel's read of the window: its columns, its samples where it draws a line, the
/// spans it lost, and where it holds data.
struct Analog<'r> {
    columns: AnalogColumns,
    samples: Option<Vec<Point>>,
    lost: Vec<Range<i64>>,
    place: ChannelPlace<'r>,
}

impl Analog<'_> {
    fn read(&self) -> analog::Read<'_> {
        analog::Read {
            columns: &self.columns,
            samples: self.samples.as_deref(),
        }
    }
}

/// Channel `c`'s facts.
fn info(infos: &[ChannelInfo], c: usize) -> Result<&ChannelInfo, Error> {
    (infos.get(c)).ok_or(Error::View(escapement_tickwave_view::Error::NoChannel(c)))
}

/// Whether channel `c` takes an analog row.
fn is_analog(infos: &[ChannelInfo], c: usize) -> bool {
    matches!(
        infos.get(c).map(|i| &i.kind),
        Some(ChannelKind::Analog | ChannelKind::Derived { .. })
    )
}

/// The step between channel `c`'s values; None where it declares none.
fn resolution(infos: &[ChannelInfo], c: usize) -> Option<f64> {
    (infos.get(c)).and_then(|i| i.resolution.map(Resolution::step))
}

/// Overlaid row `o`'s ranges fitted to what its traces' `reads` show over `window`, as plot.ts's
/// `fitRanges` gives them: under a shared scale, every trace's over all of them within the row's
/// limits; each its own, its own within its, its marks at its edges. A trace that shows nothing
/// keeps its whole range.
fn fitted(
    o: &Overlaid,
    reads: &[Option<Analog<'_>>],
    window: &Range<i64>,
    infos: &[ChannelInfo],
) -> Vec<Option<analog::Values>> {
    let shown: Vec<Option<ValueRange>> = (reads.iter())
        .map(|a| a.as_ref().and_then(|a| analog::shown(&a.read(), window)))
        .collect();
    let wholes: Vec<Option<ValueRange>> = (o.traces.iter())
        .map(|t| t.range.map(|r| ValueRange { lo: r.lo, hi: r.hi }))
        .collect();
    let resolutions: Vec<Option<f64>> = (o.traces.iter())
        .map(|t| resolution(infos, t.channel))
        .collect();
    let scale = match o.shared {
        true => OverlayScale::Shared,
        false => OverlayScale::Own,
    };
    let limits = overlay::limits(scale, &wholes, &resolutions);
    let shown = overlay::ranges(scale, &shown);
    let marked = overlay::resolutions(scale, &resolutions);
    (o.traces.iter().zip(shown).zip(limits).zip(marked))
        .map(|(((t, shown), limits), by)| {
            let whole = t.range?;
            Some(match limits {
                Some(l) => analog::fitted(&whole, shown, &l, by, !o.shared),
                None => whole,
            })
        })
        .collect()
}

/// The rows `ask` lays out over `rec`, in order: each channel's, over its whole range where it is
/// analog, and each overlay's drawn; and the overlaid traces' colours, in the order their paints
/// name them. Each analog channel's least and greatest values over the recording are read once.
fn plan(
    rec: &Recording,
    ask: &Ask,
    infos: &[ChannelInfo],
    window: &Range<i64>,
    cancel: &AtomicBool,
) -> Result<(Vec<Planned>, Vec<scene::OverlaidColour>), Error> {
    // A sidecar that doesn't read overlays nothing, as it stores no view below.
    let declared;
    let overlays: &[Overlay] = match &ask.overlays {
        Some(o) => o,
        None => {
            declared = rec.overlays().unwrap_or_default();
            &declared
        }
    };
    let unavailable: Vec<usize> = (ask.channels.iter().copied())
        .filter(|&c| {
            matches!(
                infos.get(c).map(|i| &i.kind),
                Some(ChannelKind::Unavailable)
            )
        })
        .collect();
    let rows = overlay::rows(
        &ask.channels,
        overlays.iter().map(Overlay::channels),
        &unavailable,
    );
    // Each analog channel's least and greatest values over the recording, read once: its marks
    // widen the names column.
    let mut extremes = BTreeMap::new();
    for row in &rows {
        let channels: Vec<usize> = match row {
            RowOf::Channel(c) => vec![*c],
            RowOf::Overlay { overlay, traces } => (traces.iter())
                .map(|&p| overlays[*overlay].traces()[p].channel())
                .collect(),
        };
        for c in channels.into_iter().filter(|&c| is_analog(infos, c)) {
            if let std::collections::btree_map::Entry::Vacant(e) = extremes.entry(c) {
                e.insert(analog::extremes(rec, c, cancel)?);
            }
        }
    }
    // A channel no row reads as analog holds nothing: an overlay of another recording's channels
    // may name one, and its trace's read says so.
    let held = |c: usize| (extremes.get(&c).copied()).unwrap_or((f64::INFINITY, f64::NEG_INFINITY));
    let mut colours = Vec::new();
    let mut planned = Vec::with_capacity(rows.len());
    for row in &rows {
        planned.push(match row {
            RowOf::Channel(c) => {
                let range = (is_analog(infos, *c))
                    .then(|| {
                        let (lo, hi) = held(*c);
                        analog::whole(lo, hi, resolution(infos, *c))
                    })
                    .flatten();
                let lengths = (ask.lengths.contains(c))
                    .then(|| lengths::Row::of(rec, *c, window, cancel))
                    .transpose()?;
                Planned::Channel {
                    channel: *c,
                    range,
                    lengths,
                }
            }
            RowOf::Overlay { overlay, traces } => {
                let overlay = &overlays[*overlay];
                Planned::Overlay(Overlaid::of(overlay, traces, infos, held, &mut colours)?)
            }
        });
    }
    Ok((planned, colours))
}

/// The names column's width: the widest of each row's name with what stands beside it, an overlaid
/// row's label, key and marks, and a row's marks. A trace's marks take the room of the widest label
/// its unit can take, whatever its range, as a view's do (plot.ts's `resize`, egui's `layout`).
fn gutter(
    text: &Text,
    planned: &[Planned],
    lines: &[Line],
    infos: &[ChannelInfo],
    drivers: &Drivers,
) -> Result<f64, Error> {
    // Right of what a row says at the column's right, and left of it.
    const ABOUT: f64 = 14.0;
    let mut gutter: f64 = 0.0;
    for line in lines {
        let planned = line.is.planned().map(|p| &planned[p]);
        gutter = gutter.max(match (planned, line.is) {
            (Some(Planned::Overlay(o)), _) => {
                let wholes: Vec<_> = o.traces.iter().map(|t| t.range).collect();
                let keys = keys(o, &wholes, infos);
                let marks = |_: &analog::Values, unit: &str| analog::widest(text, unit);
                overlaid::gutter(text, &o.label, &keys, o.shared, &marks) + ABOUT
            }
            (Some(Planned::Channel { lengths, .. }), Is::Lengths(_)) => {
                let marks = lengths.as_ref().map_or(0.0, |row| row.marks_width(text));
                line.gutter(text) + marks + ABOUT
            }
            (Some(Planned::Channel { channel, range, .. }), _) => {
                let unit = &info(infos, *channel)?.unit;
                let marks = range.map_or(0.0, |_| analog::widest(text, unit) + ABOUT);
                let key = line.left() + drivers.width(text, *channel) + rows::GAP;
                line.gutter(text).max(marks).max(key)
            }
            (None, _) => line.gutter(text),
        });
    }
    Ok(gutter)
}

/// What a render reads its rows through: the recording, the ask, the window and its columns
/// across the plot, and the cancel flag and the progress each read reports to.
struct Reader<'a> {
    rec: &'a Recording,
    ask: &'a Ask,
    window: &'a Range<i64>,
    columns: u32,
    cancel: &'a AtomicBool,
    progress: &'a dyn Fn(usize, u64, u64),
}

impl<'a> Reader<'a> {
    /// Channel `c`'s columns over the window, its progress told under its place in the ask.
    fn read(&self, c: usize) -> Result<Drawn, Error> {
        let at = place_in(self.ask, c);
        let progress = |done, total| (self.progress)(at, done, total);
        let over = self.ask.oversample;
        let window = self.window.clone();
        Ok((self.rec).render_columns(c, window, self.columns, over, self.cancel, &progress)?)
    }

    /// Analog channel `c`'s read of the window, and where it holds data.
    fn analog(&self, c: usize, infos: &[ChannelInfo]) -> Result<Analog<'a>, Error> {
        let Drawn::Analog {
            columns,
            samples,
            lost,
            ..
        } = self.read(c)?
        else {
            return Err(Error::Channel(
                info(infos, c)?.name.clone(),
                "not read as analog",
            ));
        };
        let place = self.rec.known(c)?;
        Ok(Analog {
            columns,
            samples,
            lost,
            place,
        })
    }
}

/// What every row draws with: the text, the plot's view of the window, the channels' facts, a
/// column's ticks, the scale, and the ask, which says the values each shows.
struct Rows<'a> {
    text: &'a Text,
    v: &'a View<'a>,
    infos: &'a [ChannelInfo],
    per: f64,
    s: f64,
    ask: &'a Ask,
    drivers: &'a Drivers,
}

impl Rows<'_> {
    /// Channel `c`'s values, `whole` over the recording, for a row that shows `shown` of them: those
    /// the ask gives it, or fitted to these where it asks for that.
    fn values(
        &self,
        c: usize,
        whole: &analog::Values,
        shown: Option<ValueRange>,
    ) -> analog::Values {
        let by = resolution(self.infos, c);
        if let Some(r) = self.ask.ranges.get(&c) {
            return analog::set(whole, *r, by, false);
        }
        if self.ask.values == Values::Whole {
            return *whole;
        }
        let limits = scale_limits(
            ValueRange {
                lo: whole.lo,
                hi: whole.hi,
            },
            by,
        );
        analog::fitted(whole, shown, &limits, by, false)
    }

    /// Overlaid row `o`'s, by its traces, as their `reads` show them.
    fn overlaid(&self, o: &Overlaid, reads: &[Option<Analog<'_>>]) -> Vec<Option<analog::Values>> {
        let given = |t: &Traced| self.ask.ranges.get(&t.channel);
        let first = o.traces.first().and_then(given);
        if first.is_none() && self.ask.values == Values::Fit {
            return fitted(o, reads, self.v.window, self.infos);
        }
        let own = o
            .traces
            .iter()
            .map(|t| resolution(self.infos, t.channel))
            .collect::<Vec<_>>();
        let scale = if o.shared {
            OverlayScale::Shared
        } else {
            OverlayScale::Own
        };
        let marked = overlay::resolutions(scale, &own);
        let each = o.traces.iter().zip(marked).map(|(t, by)| {
            let given = if o.shared { first } else { given(t) };
            let whole = t.range?;
            Some(given.map_or(whole, |r| analog::set(&whole, *r, by, !o.shared)))
        });
        each.collect()
    }

    /// `row` at `rect`, its pulses' lengths at `under`.
    fn planned(
        &self,
        reader: &Reader,
        row: &Planned,
        rect: (f64, f64),
        under: Option<(f64, f64)>,
        items: &mut Vec<Item>,
    ) -> Result<(), Error> {
        match row {
            Planned::Overlay(o) => self.overlay(reader, o, rect, items),
            Planned::Channel {
                channel,
                range,
                lengths,
            } => {
                let lengths = lengths.as_ref().zip(under);
                self.channel(reader, *channel, range.as_ref(), lengths, rect, items)
            }
        }
    }

    /// The rows of `planned` where `lines` have them, each wire's with the key of who drives it.
    fn channels(
        &self,
        reader: &Reader,
        planned: &[Planned],
        lines: &[Line],
        items: &mut Vec<Item>,
    ) -> Result<(), Error> {
        let l = self.v.layout;
        for (p, row) in planned.iter().enumerate() {
            let place = |is: Is| lines.iter().zip(&l.rows).find(|(line, _)| line.is == is);
            let Some((line, &rect)) = place(Is::Planned(p)) else {
                continue;
            };
            let under = place(Is::Lengths(p)).map(|(_, &rect)| rect);
            self.planned(reader, row, rect, under, items)?;
            if let Planned::Channel { channel, .. } = row {
                let room = (line.left(), l.left - rows::GAP);
                (self.drivers).draw_key(self.text, *channel, rect, room, self.s, items);
            }
        }
        Ok(())
    }

    /// The rows of `decode` among `lines`, drawing `answers`.
    fn decode(
        &self,
        decode: &Decode,
        answers: &[decoded::Answer],
        lines: &[Line],
        items: &mut Vec<Item>,
    ) {
        let analyses = &decode.running.lanes;
        let roles = &self.drivers.roles;
        for (k, (analysis, answer)) in analyses.iter().zip(answers).enumerate() {
            let schema = &analysis.schema;
            // A part's driver, by its place among its decoder's roles, as its place among all.
            let driver = |k: usize| {
                let name = schema.roles.get(k)?;
                let at = roles.iter().position(|r| *r.name == **name);
                at.map(Paint::Driver)
            };
            let draw = decoded::Draw {
                text: self.text,
                v: self.v,
                schema,
                places: &rows::places(k, lines, &self.v.layout.rows),
                driver: &driver,
                timebase: decode.running.recording.timebase(),
                s: self.s,
            };
            draw.answer(answer, items);
        }
    }

    /// Overlaid row `o` at `rect`: its names column, then its traces, the later over the earlier,
    /// and where any lost data, washed once.
    fn overlay(
        &self,
        reader: &Reader,
        o: &Overlaid,
        rect: (f64, f64),
        items: &mut Vec<Item>,
    ) -> Result<(), Error> {
        let (v, s) = (self.v, self.s);
        let reads = (o.traces.iter())
            .map(|t| {
                t.range
                    .map(|_| reader.analog(t.channel, self.infos))
                    .transpose()
            })
            .collect::<Result<Vec<_>, _>>()?;
        let ranges = self.overlaid(o, &reads);
        let keys = keys(o, &ranges, self.infos);
        overlaid::names(
            self.text, v.layout, rect, &o.label, &keys, o.shared, s, items,
        );
        let mut lost = Vec::new();
        for ((t, r), a) in o.traces.iter().zip(&ranges).zip(&reads) {
            if let (Some(r), Some(a)) = (r, a) {
                analog::trace(v, rect, r, &a.read(), &a.place, self.per, &t.look, s, items);
                lost.extend(a.lost.iter().cloned());
            }
        }
        analog::washes(v, rect, &lost, s, items);
        Ok(())
    }

    /// Channel `c`'s row at `rect`, over `range` where it is analog: a lane, an analog trace with its
    /// marks, or what a channel this version can't read says; and the row of its pulses' `lengths`.
    fn channel(
        &self,
        reader: &Reader,
        c: usize,
        range: Option<&analog::Values>,
        lengths: Option<(&lengths::Row, (f64, f64))>,
        rect: (f64, f64),
        items: &mut Vec<Item>,
    ) -> Result<(), Error> {
        let (text, v, s) = (self.text, self.v, self.s);
        let l = v.layout;
        let ch = info(self.infos, c)?;
        match ch.kind {
            ChannelKind::Unavailable => plot::unavailable(text, l, rect, s, items),
            ChannelKind::Digital => {
                let Drawn::Digital {
                    columns: cols,
                    gaps,
                    ..
                } = reader.read(c)?
                else {
                    return Err(Error::Channel(ch.name.clone(), "not read as digital"));
                };
                let place = reader.rec.known(c)?;
                let known = known_spans(&place, v.window.start, v.window.end);
                let extent = place.start()..place.end();
                let tb = reader.rec.timebase();
                let strokes = self.drivers.strokes(c, v, cols.state.len());
                plot::lane(
                    v, rect, &cols, self.per, tb, &known, extent, &gaps, &strokes, s, items,
                );
                if let Some((lengths, under)) = lengths {
                    lengths.draw(reader.rec, text, v, under, &gaps, s, reader.cancel, items)?;
                }
            }
            ChannelKind::Analog | ChannelKind::Derived { .. } => {
                let Some(whole) = range else {
                    return Ok(());
                };
                let a = reader.analog(c, self.infos)?;
                let r = self.values(c, whole, analog::shown(&a.read(), v.window));
                analog::marks(text, l, rect, &r, &ch.unit, s, items);
                let look = analog::Look {
                    paint: Paint::Trace,
                    dash: None,
                };
                analog::trace(v, rect, &r, &a.read(), &a.place, self.per, &look, s, items);
                analog::washes(v, rect, &a.lost, s, items);
            }
        }
        Ok(())
    }
}

/// Where the middle of the name of `row` goes, what it has being `is`, and how much of the names
/// column's right its marks take from it. None for an overlay's, which says its name itself.
fn name_place(
    is: Is,
    planned: Option<&Planned>,
    row: (f64, f64),
    drivers: &Drivers,
    text: &Text,
) -> Option<(f64, f64)> {
    let middle = row.0 + row.1 / 2.0;
    match (is, planned) {
        (_, Some(Planned::Overlay(_))) => None,
        (Is::Lengths(_), Some(Planned::Channel { lengths, .. })) => {
            let marks = lengths.as_ref().map_or(0.0, |row| row.marks_width(text));
            Some((middle, marks))
        }
        // An analog row's marks stand over and under its name.
        (_, Some(Planned::Channel { channel, .. })) => Some((drivers.name_at(*channel, row), 0.0)),
        _ => Some((middle, 0.0)),
    }
}

/// `ask`'s window of `rec`, laid out. `progress` is told, for each channel by its place in the
/// ask, the edges read so far and how many its window holds, as `Recording::render_columns`
/// tells it. Cancel stops the read with `Error::View(Cancelled)`.
///
/// The channels take rows in the ask's order, but the overlays drawn (`Ask::overlays`) each take
/// one, at the place of the earliest of its channels the ask shows, as `overlay::rows` lays them
/// out. With `Ask::decoders`, the recording's decode runs to its end first, over the recording as
/// given, its sidecar with it, and its decoders have their rows among the channels' as
/// `present::rows` lists them, their wires in sight.
pub fn render(
    rec: &Arc<Recording>,
    ask: &Ask,
    cancel: &AtomicBool,
    progress: &dyn Fn(usize, u64, u64),
) -> Result<Scene, Error> {
    let window = ask.window.start..ask.window.end.max(ask.window.start + 1);
    // A fold's walk splits its span by counts of the whole recording.
    let counted = ask.fold.is_none().then_some(&window);
    let decode = match &ask.decoders {
        Some(registry) => Decode::bind(rec, registry, counted, None)?,
        None => None,
    };
    render_with(rec, ask, decode, cancel, progress)
}

/// Whether `line` is a row of a decoder's that isn't the one that stands for it, and `answers` have
/// nothing for it.
fn is_empty(line: &Line, answers: &[decoded::Answer]) -> bool {
    match line.is {
        Is::Items { analysis, row } => !line.lead && answers[analysis].is_empty(row),
        _ => false,
    }
}

/// `render`, with the rows of `decode`, bound over `rec`, in place of a decode `Ask::decoders`
/// binds: for a caller that finds a decoded item's span in the decode before it asks. Its pass
/// runs to its end first where it hasn't. A decode bound over another recording, even one of the
/// same file, is refused with `Error::Decode`.
pub fn render_with(
    rec: &Arc<Recording>,
    ask: &Ask,
    mut decode: Option<Decode>,
    cancel: &AtomicBool,
    progress: &dyn Fn(usize, u64, u64),
) -> Result<Scene, Error> {
    if decode.as_ref().is_some_and(|d| !d.over(rec)) {
        return Err(Error::Decode("bound over another recording".into()));
    }
    if let Some(table) = &ask.fold {
        return persist::scene(rec, ask, table, decode, cancel, progress);
    }
    let s = ask.scale.max(0.25);
    let width = ask.width;
    let window = ask.window.start..ask.window.end.max(ask.window.start + 1);
    let text = Text::default();
    let infos = &*ask.named(rec.channels());
    let (planned, colours) = plan(rec, ask, infos, &window, cancel)?;
    if let Some(d) = &mut decode {
        d.run(cancel)?;
    }
    let cited = decode.as_ref().zip(ask.of.as_ref());
    let cited = cited.and_then(|(d, of)| d.cited(&of.id));
    let folds = (&ask.unfold, !ask.as_window);
    let mut lines = rows::list(&planned, infos, decode.as_ref(), folds, cited);
    // Where things lie across the plot needs no heights, and the heights follow from it: a decoded
    // row is as tall as what it holds over the window, and the notes' lane too.
    let stored = (rec.stored_view().ok().flatten()).and_then(|v| v.colour);
    let names = |drivers: &Drivers| gutter(&text, &planned, &lines, infos, drivers);
    let mut across = Layout::across(width, names(&Drivers::default())?);
    if let Some(d) = &mut decode {
        d.read(&window, across.right - across.left, cancel)?;
    }
    let coloured = ask.series.is_some() || stored.is_some();
    let over = (&window, across.right - across.left);
    let drivers = Drivers::of(rec, decode.as_ref(), over, coloured);
    // Who drives a wire is known once the window is read, and says how wide the names are.
    across = Layout::across(width, names(&drivers)?);
    let v = View {
        layout: &across,
        window: &window,
    };
    let answers = decode.as_mut().map(|d| d.answers(&v, &text, cancel));
    let answers = answers.transpose()?.unwrap_or_default();
    lines.retain(|line| ask.as_window || !is_empty(line, &answers));
    let aliases = decode
        .as_ref()
        .map(decoded::Decode::aliases)
        .unwrap_or_default();
    // Notes say which channels they are on by the recording's own names.
    let shown =
        (ask.channels.iter()).filter_map(|&c| rec.channels().get(c).map(|i| i.name.clone()));
    let of = ask.of.as_ref();
    let lane = notes::lay_out(rec, of, shown.collect(), &window, &across, &aliases, &text)?;
    let height = |line: &Line| match line.is {
        Is::Planned(p) => planned[p].height(infos, &drivers, &ask.heights),
        Is::Lengths(_) => lengths::ROW,
        Is::Items { analysis, row } => answers[analysis].height(row, line.lead),
        Is::Bits { .. } => decoded::Answer::BITS,
    };
    let l = across.listed(
        cursors::height(&ask.cursors),
        lane.height(),
        lines.iter().map(height),
    );
    let v = View {
        layout: &l,
        window: &window,
    };
    let columns = ((l.right - l.left) * s).round().max(1.0);
    let mut items = scene::ground(ask.background, width * s, l.height * s);
    let clock = (rec.timebase(), finest_step(rec.timebase(), rec.sources()));
    let cursors = cursors::Cursors::new(ask.cursors, &v, clock, s);
    cursors.wash(&mut items);
    let place = |line: &Line, row| {
        let planned = line.is.planned().map(|p| &planned[p]);
        name_place(line.is, planned, row, &drivers, &text)
    };
    rows::names(&text, l.left, &lines, &l.rows, place, s, &mut items);
    let reader = Reader {
        rec,
        ask,
        window: &window,
        columns: columns as u32,
        cancel,
        progress,
    };
    let rows = Rows {
        text: &text,
        v: &v,
        infos,
        per: (window.end - window.start) as f64 / columns,
        s,
        ask,
        drivers: &drivers,
    };
    rows.channels(&reader, &planned, &lines, &mut items)?;
    if let Some(d) = &decode {
        rows.decode(d, &answers, &lines, &mut items);
    }
    notes::draw(&text, l.notes_top(), &lane, s, &mut items);
    plot::axis(&text, &v, rec.timebase(), &cursors.lines(), s, &mut items);
    cursors.draw(&text, &mut items);
    Ok(Scene {
        width,
        height: l.height,
        scale: s,
        paper: ask.paper,
        background: ask.background,
        items,
        trace: Trace {
            series: ask.series.clone(),
            stored: stored.map(|c| (c.day, c.night)),
        },
        overlaid: colours,
        roles: drivers.roles,
        drawn: text.drawn(),
    })
}
