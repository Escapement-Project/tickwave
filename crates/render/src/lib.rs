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
//! a decode's tracks, the lane of notes, and the time axis; or in their place a persistence view
//! (`Ask::fold`).

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_decode::recipe::Registry;
use escapement_tickwave_view::format::annotations::OverlayScale;
use escapement_tickwave_view::overlay::{self, Overlay, RowOf};
use escapement_tickwave_view::persistence::Persistence;
use escapement_tickwave_view::roles::Dash;
use escapement_tickwave_view::scale::{ValueRange, scale_limits};
use escapement_tickwave_view::spans::{ChannelPlace, known_spans};
use escapement_tickwave_view::{
    AnalogColumns, ChannelInfo, ChannelKind, Drawn, Oversample, Point, Recording, Resolution,
};

mod analog;
mod decoded;
mod notes;
mod overlaid;
mod persist;
mod plot;
#[cfg(feature = "png")]
mod png;
mod scene;
mod svg;
mod text;
mod tokens;

pub use decoded::Decode;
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

/// The values an analog row shows, as a view's `values` attribute chooses them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Values {
    /// The channel's whole range, out to round steps.
    #[default]
    Whole,
    /// The least to the greatest value the window shows, within the row's limits.
    Fit,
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
    overlays: Option<Vec<Overlay>>,
    values: Values,
    decoders: Option<Registry>,
    inset: Option<notes::Inset>,
    fold: Option<Persistence>,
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
            overlays: None,
            values: Values::Whole,
            decoders: None,
            inset: None,
            fold: None,
        }
    }

    /// A table's fold, its whole `around` over the width, in place of a window and its channels
    /// (ANNOTATIONS.md, "Persistence"). It folds to the end, a decode's walk feeding it where the
    /// table needs decoded items. Of the rest asked, the width, scale, series and decoders apply;
    /// the fold reads as it does whatever the oversampling, an occurrence busier than 64 edges or
    /// samples a column from an overview. `progress` is told each anchor's occurrences folded and
    /// how many there are, 0 until that is known, under the anchor's place among the table's
    /// anchors.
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
    /// Fitted, the names column holds room for the widest mark, as a view's does.
    #[must_use]
    pub fn values(mut self, values: Values) -> Self {
        self.values = values;
        self
    }

    /// The decoders the recording's `[[decode]]` tables bind through: the decode's tracks are drawn
    /// under the rows, as a view draws them. Without them, the default, none is.
    #[must_use]
    pub fn decoders(mut self, registry: Registry) -> Self {
        self.decoders = Some(registry);
        self
    }

    /// Draws the lane an inset over an annotation draws, in place of a view's: one sub-lane of
    /// the annotations whose spans lie wholly inside the annotation's, `start` to `end`, but those
    /// named in `own` (the annotation and the one it refers to); no lane where there are none,
    /// and none for a point.
    #[must_use]
    pub fn inset(mut self, start: i64, end: Option<i64>, own: Vec<String>) -> Self {
        self.inset = Some(notes::Inset { start, end, own });
        self
    }
}

/// The lane of notes a render draws: none, a view's, or an inset's of the annotations it takes.
enum Lane {
    None,
    View,
    Inset(Vec<escapement_tickwave_view::format::annotations::Annotation>),
}

/// Where channel `c` is in the ask: a row reports its read under that place.
fn place_in(ask: &Ask, c: usize) -> usize {
    ask.channels.iter().position(|&a| a == c).unwrap_or(0)
}

/// A row as the render lays it out: a channel's, over its whole range where it is analog, or an
/// overlay's.
enum Planned {
    Channel {
        channel: usize,
        range: Option<analog::Values>,
    },
    Overlay(Overlaid),
}

/// An overlaid row: its label, whether its traces share a scale, and its traces in the overlay's
/// order.
struct Overlaid {
    label: String,
    shared: bool,
    traces: Vec<Traced>,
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
        let (overlay, places) = match row {
            RowOf::Channel(c) => {
                let range = (is_analog(infos, *c))
                    .then(|| {
                        let (lo, hi) = held(*c);
                        analog::whole(lo, hi, resolution(infos, *c))
                    })
                    .flatten();
                planned.push(Planned::Channel { channel: *c, range });
                continue;
            }
            RowOf::Overlay { overlay, traces } => (&overlays[*overlay], traces),
        };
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
        planned.push(Planned::Overlay(Overlaid {
            label,
            shared,
            traces,
        }));
    }
    Ok((planned, colours))
}

/// The names column's width: the widest of each row's name and marks, an overlaid row's label,
/// key and marks, and each track's names. A trace's marks take its range's labels, or with `fit`,
/// the widest its unit can take, as the range follows the window.
fn gutter(
    text: &Text,
    planned: &[Planned],
    specs: &[decoded::Spec],
    infos: &[ChannelInfo],
    fit: bool,
) -> Result<f64, Error> {
    let marks_width = |r: &analog::Values, unit: &str| match fit {
        true => analog::widest(text, unit),
        false => analog::labels_width(text, r, unit),
    };
    let mut gutter: f64 = 0.0;
    for row in planned {
        let width = match row {
            Planned::Channel { channel, range } => {
                let ch = info(infos, *channel)?;
                let name = text.width(Face::Text500, plot::LABEL_PX as f32, &ch.name);
                let marks = range.map_or(0.0, |r| marks_width(&r, &ch.unit));
                f64::from(name).max(marks)
            }
            Planned::Overlay(o) => {
                let wholes: Vec<_> = o.traces.iter().map(|t| t.range).collect();
                let keys = keys(o, &wholes, infos);
                overlaid::gutter(text, &o.label, &keys, o.shared, &marks_width)
            }
        };
        gutter = gutter.max(width);
    }
    for spec in specs {
        gutter = gutter.max(spec.gutter(text));
    }
    Ok(gutter)
}

/// The lane of notes over the rows: an inset's where any annotation lies inside its own; a view's
/// where the recording has annotations, or aliases of decoded items, as a view's lane takes room
/// for them; else none. `shown` names the channels shown.
fn lane_of(rec: &Recording, ask: &Ask, shown: &[String]) -> Lane {
    match &ask.inset {
        Some(inset) => match notes::inside(rec, shown, inset) {
            taken if taken.is_empty() => Lane::None,
            taken => Lane::Inset(taken),
        },
        None if rec.has_markers() || rec.decoded_aliases().is_ok_and(|a| !a.is_empty()) => {
            Lane::View
        }
        None => Lane::None,
    }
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
/// column's ticks, the scale, and whether the values are fitted to the window.
struct Rows<'a> {
    text: &'a Text,
    v: &'a View<'a>,
    infos: &'a [ChannelInfo],
    per: f64,
    s: f64,
    fit: bool,
}

impl Rows<'_> {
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
        let ranges = match self.fit {
            true => fitted(o, &reads, v.window, self.infos),
            false => o.traces.iter().map(|t| t.range).collect(),
        };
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

    /// Channel `c`'s row at `rect`, over `range` where it is analog: its name, then a lane, an
    /// analog trace with its marks, or what a channel this version can't read says.
    fn channel(
        &self,
        reader: &Reader,
        c: usize,
        range: Option<&analog::Values>,
        rect: (f64, f64),
        items: &mut Vec<Item>,
    ) -> Result<(), Error> {
        let (text, v, s) = (self.text, self.v, self.s);
        let l = v.layout;
        let ch = info(self.infos, c)?;
        plot::name(text, l, rect, &ch.name, s, items);
        match ch.kind {
            ChannelKind::Unavailable => plot::unavailable(text, l, rect.0, s, items),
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
                plot::lane(
                    v, rect.0, &cols, self.per, tb, &known, extent, &gaps, s, items,
                );
            }
            ChannelKind::Analog | ChannelKind::Derived { .. } => {
                let Some(whole) = range else {
                    return Ok(());
                };
                let a = reader.analog(c, self.infos)?;
                let r = match self.fit {
                    true => {
                        let shown = analog::shown(&a.read(), v.window);
                        let by = resolution(self.infos, c);
                        let limits = scale_limits(
                            ValueRange {
                                lo: whole.lo,
                                hi: whole.hi,
                            },
                            by,
                        );
                        analog::fitted(whole, shown, &limits, by, false)
                    }
                    false => *whole,
                };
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

/// `ask`'s window of `rec`, laid out. `progress` is told, for each channel by its place in the
/// ask, the edges read so far and how many its window holds, as `Recording::render_columns`
/// tells it. Cancel stops the read with `Error::View(Cancelled)`.
///
/// The channels take rows in the ask's order, but the overlays drawn (`Ask::overlays`) each take
/// one, at the place of the earliest of its channels the ask shows, as `overlay::rows` lays them
/// out. With `Ask::decoders`, the recording's decode runs to its end first, over the recording as
/// given, its sidecar with it, and its tracks follow the rows.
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

/// `render`, with the tracks of `decode`, bound over `rec`, in place of a decode `Ask::decoders`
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
    let infos = rec.channels();
    let (planned, colours) = plan(rec, ask, infos, cancel)?;
    if let Some(d) = &mut decode {
        d.run(cancel)?;
    }
    let specs = decode.as_ref().map_or(&[][..], |d| &d.specs[..]);
    let fit = ask.values == Values::Fit;
    let gutter = gutter(&text, &planned, specs, infos, fit)?;
    let sizes: Vec<(f64, f64)> = (planned.iter().enumerate())
        .map(|(k, row)| {
            let above = if k > 0 { analog::ABOVE } else { 0.0 };
            match row {
                Planned::Channel { channel, .. } if is_analog(infos, *channel) => {
                    (above, analog::ROW)
                }
                Planned::Channel { .. } => (0.0, plot::ROW),
                Planned::Overlay(o) => {
                    let least = overlaid::least(o.traces.len(), o.shared);
                    (above, analog::ROW.max(least))
                }
            }
        })
        .collect();
    let heights: Vec<f64> = specs.iter().map(decoded::Spec::height).collect();
    let shown: Vec<String> = (ask.channels.iter())
        .filter_map(|&c| infos.get(c).map(|i| i.name.clone()))
        .collect();
    let aliases = decode
        .as_ref()
        .map(decoded::Decode::aliases)
        .unwrap_or_default();
    let lane = lane_of(rec, ask, &shown);
    let lane_height = match &lane {
        Lane::None => 0.0,
        Lane::View => notes::HEIGHT,
        Lane::Inset(_) => notes::INSET_HEIGHT,
    };
    let l = layout(width, gutter, lane_height, &sizes, &heights);
    let v = View {
        layout: &l,
        window: &window,
    };
    let columns = ((l.right - l.left) * s).round().max(1.0);
    let mut items = vec![Item::Rect {
        x: 0.0,
        y: 0.0,
        w: width * s,
        h: l.height * s,
        paint: Paint::Role("surface"),
        alpha: 1.0,
    }];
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
        fit,
    };
    for (row, &rect) in planned.iter().zip(&l.rows) {
        match row {
            Planned::Overlay(o) => rows.overlay(&reader, o, rect, &mut items)?,
            Planned::Channel { channel, range } => {
                rows.channel(&reader, *channel, range.as_ref(), rect, &mut items)?;
            }
        }
    }
    let mut roles = vec![];
    if let Some(d) = &mut decode {
        let answers = d.answers(&v, &text, cancel)?;
        roles = decoded::roles(rec.roles().unwrap_or_default(), &d.specs);
        for ((spec, answer), &rect) in d.specs.iter().zip(&answers).zip(&l.tracks) {
            // A part's driver, by its place among its decoder's roles, as its place among all.
            let driver = |k: usize| {
                let name = spec.roles.get(k)?;
                roles
                    .iter()
                    .position(|r| &r.name == name)
                    .map(Paint::Driver)
            };
            let tb = rec.timebase();
            decoded::draw(&text, &v, rect, spec, answer, &driver, tb, s, &mut items);
        }
    }
    let laid = match &lane {
        Lane::None => None,
        Lane::View => Some(notes::lay_out(rec, &shown, &window, &l, &aliases, &text)?),
        Lane::Inset(taken) => Some(notes::lay_out_inset(taken, &window, &l, &text)),
    };
    if let Some(laid) = laid {
        notes::draw(&text, &l, 2.0, &laid, s, &mut items);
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
        overlaid: colours,
        roles,
        drawn: text.drawn(),
    })
}
