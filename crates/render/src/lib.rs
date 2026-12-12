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
//! a decode's tracks, the lane of notes, and the time axis.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_decode::recipe::Registry;
use escapement_tickwave_view::format::annotations::OverlayScale;
use escapement_tickwave_view::overlay::{self, Overlay, RowOf};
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
mod plot;
#[cfg(feature = "png")]
mod png;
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
    /// The recording's `[[decode]]` tables didn't bind, or their decode failed.
    #[error("the decode: {0}")]
    Decode(String),
    /// A PNG wasn't written: an image too large, or a colour it can't take.
    #[error("the PNG: {0}")]
    Png(String),
}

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

/// Overlaid row `o`'s ranges fitted to what its traces' `reads` show over `window`, as plot.ts's
/// `fitRanges` gives them: under a shared scale, every trace's over all of them within the row's
/// limits; each its own, its own within its, its marks at its edges. A trace that shows nothing
/// keeps its whole range. `resolution` gives a channel's.
fn fitted(
    o: &Overlaid,
    reads: &[Option<Analog<'_>>],
    window: &Range<i64>,
    resolution: &dyn Fn(usize) -> Option<f64>,
) -> Vec<Option<analog::Values>> {
    let shown: Vec<Option<ValueRange>> = (reads.iter())
        .map(|a| a.as_ref().and_then(|a| analog::shown(&a.read(), window)))
        .collect();
    let wholes: Vec<Option<ValueRange>> = (o.traces.iter())
        .map(|t| t.range.map(|r| ValueRange { lo: r.lo, hi: r.hi }))
        .collect();
    let resolutions: Vec<Option<f64>> = o.traces.iter().map(|t| resolution(t.channel)).collect();
    let scale = match o.shared {
        true => OverlayScale::Shared,
        false => OverlayScale::Own,
    };
    let limits = overlay::limits(scale, &wholes, &resolutions);
    let shown = overlay::ranges(scale, &shown);
    // A shared row marks by its finest resolution, each own scale by its channel's.
    let finest = resolutions.iter().flatten().copied().reduce(f64::min);
    (o.traces.iter().zip(shown).zip(limits).zip(&resolutions))
        .map(|(((t, shown), limits), &own)| {
            let whole = t.range?;
            let by = if o.shared { finest } else { own };
            Some(match limits {
                Some(l) => analog::fitted(&whole, shown, &l, by, !o.shared),
                None => whole,
            })
        })
        .collect()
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
    let resolution = |c: usize| {
        infos
            .get(c)
            .and_then(|i| i.resolution.map(Resolution::step))
    };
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
        for c in channels.into_iter().filter(|&c| analog(c)) {
            if let std::collections::btree_map::Entry::Vacant(e) = extremes.entry(c) {
                e.insert(analog::extremes(rec, c, cancel)?);
            }
        }
    }
    // A channel no row reads as analog holds nothing: an overlay of another recording's channels
    // may name one, and its trace's read says so.
    let held = |c: usize| (extremes.get(&c).copied()).unwrap_or((f64::INFINITY, f64::NEG_INFINITY));
    let whole = |c: usize| {
        let (lo, hi) = held(c);
        analog::whole(lo, hi, resolution(c))
    };
    let mut colours = Vec::new();
    let mut planned = Vec::with_capacity(rows.len());
    for row in &rows {
        let (overlay, places) = match row {
            RowOf::Channel(c) => {
                let range = analog(*c).then(|| whole(*c)).flatten();
                planned.push(Planned::Channel { channel: *c, range });
                continue;
            }
            RowOf::Overlay { overlay, traces } => (&overlays[*overlay], traces),
        };
        let shared = overlay.scale() == OverlayScale::Shared;
        let channel = |p: usize| overlay.traces()[p].channel();
        // Under a shared scale, one range over every trace that holds a value, out to round steps
        // by the finest resolution among them; else each its own, as a channel's row has it.
        let fits: Vec<Option<ValueRange>> = (places.iter())
            .map(|&p| {
                let (lo, hi) = held(channel(p));
                Some(ValueRange { lo, hi })
            })
            .collect();
        let finest = (places.iter())
            .filter_map(|&p| resolution(channel(p)))
            .reduce(f64::min);
        let ranges = (overlay::ranges(overlay.scale(), &fits)
            .into_iter()
            .zip(places))
        .map(|(r, &p)| {
            let by = if shared {
                finest
            } else {
                resolution(channel(p))
            };
            r.and_then(|r| analog::whole(r.lo, r.hi, by))
        });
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
                .map(|t| info(t.channel).map(|c| c.name.as_str()))
                .collect::<Result<Vec<_>, _>>()?
                .join(" / "),
        };
        planned.push(Planned::Overlay(Overlaid {
            label,
            shared,
            traces,
        }));
    }
    let mut decode = match &ask.decoders {
        Some(registry) => decoded::bind(rec, registry, cancel)?,
        None => None,
    };
    let specs = decode.as_ref().map_or(&[][..], |d| &d.specs[..]);
    let fit = ask.values == Values::Fit;
    // The room a trace's marks take in the names column: its range's labels, or fitted, the widest
    // its unit can take, as the range follows the window.
    let marks_width = |r: &analog::Values, unit: &str| match fit {
        true => analog::widest(&text, unit),
        false => analog::labels_width(&text, r, unit),
    };
    let mut gutter: f64 = 0.0;
    for row in &planned {
        let width = match row {
            Planned::Channel { channel, range } => {
                let ch = info(*channel)?;
                let name = text.width(Face::Text500, plot::LABEL_PX as f32, &ch.name);
                let marks = range.map_or(0.0, |r| marks_width(&r, &ch.unit));
                f64::from(name).max(marks)
            }
            Planned::Overlay(o) => {
                let wholes: Vec<_> = o.traces.iter().map(|t| t.range).collect();
                let keys = keys(o, &wholes, infos);
                overlaid::gutter(&text, &o.label, &keys, o.shared, &marks_width)
            }
        };
        gutter = gutter.max(width);
    }
    for spec in specs {
        gutter = gutter.max(spec.gutter(&text));
    }
    let sizes: Vec<(f64, f64)> = (planned.iter().enumerate())
        .map(|(k, row)| {
            let above = if k > 0 { analog::ABOVE } else { 0.0 };
            match row {
                Planned::Channel { channel, .. } if analog(*channel) => (above, analog::ROW),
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
    // A view's lane of notes where the recording has annotations, or aliases of decoded items, as
    // a view's lane takes room for them; an inset's where any lies inside its annotation.
    let aliases = decode
        .as_ref()
        .map(decoded::Decode::aliases)
        .unwrap_or_default();
    let lane = match &ask.inset {
        Some(inset) => match notes::inside(rec, &shown, inset) {
            taken if taken.is_empty() => Lane::None,
            taken => Lane::Inset(taken),
        },
        None if rec.has_markers() || rec.decoded_aliases().is_ok_and(|a| !a.is_empty()) => {
            Lane::View
        }
        None => Lane::None,
    };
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
    let per = (window.end - window.start) as f64 / columns;
    let mut items = vec![Item::Rect {
        x: 0.0,
        y: 0.0,
        w: width * s,
        h: l.height * s,
        paint: Paint::Role("surface"),
        alpha: 1.0,
    }];
    // An analog channel's read of the window.
    let read = |c: usize| -> Result<Analog<'_>, Error> {
        let at = place_in(ask, c);
        let drawn = rec.render_columns(
            c,
            window.clone(),
            columns as u32,
            ask.oversample,
            cancel,
            &|done, total| progress(at, done, total),
        )?;
        let Drawn::Analog {
            columns,
            samples,
            lost,
            ..
        } = drawn
        else {
            return Err(Error::Channel(info(c)?.name.clone(), "not read as analog"));
        };
        let place = rec.known(c)?;
        Ok(Analog {
            columns,
            samples,
            lost,
            place,
        })
    };
    let limits =
        |r: &analog::Values, by: Option<f64>| scale_limits(ValueRange { lo: r.lo, hi: r.hi }, by);
    for (k, row) in planned.iter().enumerate() {
        let rect = l.rows[k];
        let (c, range) = match row {
            Planned::Channel { channel, range } => (*channel, range),
            Planned::Overlay(o) => {
                let reads = (o.traces.iter())
                    .map(|t| t.range.map(|_| read(t.channel)).transpose())
                    .collect::<Result<Vec<_>, _>>()?;
                let ranges = match fit {
                    true => fitted(o, &reads, &window, &resolution),
                    false => o.traces.iter().map(|t| t.range).collect(),
                };
                let keys = keys(o, &ranges, infos);
                overlaid::names(&text, &l, rect, &o.label, &keys, o.shared, s, &mut items);
                // The later over the earlier, and where any lost data, washed once.
                let mut lost = Vec::new();
                for ((t, r), a) in o.traces.iter().zip(&ranges).zip(&reads) {
                    if let (Some(r), Some(a)) = (r, a) {
                        analog::trace(
                            &v,
                            rect,
                            r,
                            &a.read(),
                            &a.place,
                            per,
                            &t.look,
                            s,
                            &mut items,
                        );
                        lost.extend(a.lost.iter().cloned());
                    }
                }
                analog::washes(&v, rect, &lost, s, &mut items);
                continue;
            }
        };
        let ch = info(c)?;
        plot::name(&text, &l, rect, &ch.name, s, &mut items);
        match ch.kind {
            ChannelKind::Unavailable => plot::unavailable(&text, &l, rect.0, s, &mut items),
            ChannelKind::Digital => {
                let at = place_in(ask, c);
                let drawn = rec.render_columns(
                    c,
                    window.clone(),
                    columns as u32,
                    ask.oversample,
                    cancel,
                    &|done, total| progress(at, done, total),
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
                    rect.0,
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
                let Some(whole) = range else {
                    continue;
                };
                let a = read(c)?;
                let r = match fit {
                    true => {
                        let shown = analog::shown(&a.read(), &window);
                        let by = resolution(c);
                        analog::fitted(whole, shown, &limits(whole, by), by, false)
                    }
                    false => *whole,
                };
                analog::marks(&text, &l, rect, &r, &ch.unit, s, &mut items);
                let look = analog::Look {
                    paint: Paint::Trace,
                    dash: None,
                };
                analog::trace(&v, rect, &r, &a.read(), &a.place, per, &look, s, &mut items);
                analog::washes(&v, rect, &a.lost, s, &mut items);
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
        Lane::View => Some(notes::lay_out(
            rec, &shown, &window, &l, &aliases, &text, cancel,
        )?),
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
