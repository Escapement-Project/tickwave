//! Overlaid channels (ANNOTATIONS.md, "Overlays"): which rows a view lays out for the channels it
//! shows, an overlay's value ranges, shared or each its own, a gesture on an overlaid row's scale,
//! a trace's colour, its dash and its key's swatch, and where a dashed band draws. Ported by
//! `web/src/render/overlay.ts`, and both are held to `testdata/view/overlay.json`, so the web view,
//! egui and render lay out and draw an overlay alike.
//!
//! An overlay comes from the recording's sidecar, through `Recording::overlays`, and has no
//! public constructor: a host chooses among the declared overlays, all of them, some or none, and
//! declares none of its own.

use escapement_tickwave_format::annotations::{self, Colour, OverlayScale, roles::dash_fits};

use crate::roles::{Dash, rgb};
use crate::scale::{
    Rounded, ScaleLimits, ValueRange, move_range, rounded, scale_limits, zoom_range,
};

/// One channel of an overlay and how it looks.
#[derive(Clone, Debug, PartialEq)]
pub struct Trace {
    channel: usize,
    series: Option<String>,
    colour: Option<Colour>,
    dash: Option<Vec<f64>>,
}

impl Trace {
    /// The channel, by its index in `Recording::channels`.
    pub fn channel(&self) -> usize {
        self.channel
    }

    /// The page's series it takes its colour from, `--series-<name>`.
    pub fn series(&self) -> Option<&str> {
        self.series.as_deref()
    }

    /// Its own colour, under the series'.
    pub fn colour(&self) -> Option<&Colour> {
        self.colour.as_ref()
    }

    /// (dash, gap) pairs in line widths, as the sidecar gives them; `dash` gives the one it draws.
    pub fn dash(&self) -> Option<&[f64]> {
        self.dash.as_deref()
    }
}

/// Two or more channels a view draws in one row.
#[derive(Clone, Debug, PartialEq)]
pub struct Overlay {
    label: Option<String>,
    scale: OverlayScale,
    traces: Vec<Trace>,
}

impl Overlay {
    /// The row's name; its traces' channel names, joined by " / ", where None.
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    /// Whether its traces share one value scale or each takes its own.
    pub fn scale(&self) -> OverlayScale {
        self.scale
    }

    /// In the sidecar's order, the order they draw in: the later over the earlier. A trace's
    /// place in this list sets the dash it falls back on.
    pub fn traces(&self) -> &[Trace] {
        &self.traces
    }

    /// Each trace's channel, in the traces' order: what `rows` takes.
    pub fn channels(&self) -> impl Iterator<Item = usize> + '_ {
        self.traces.iter().map(|t| t.channel)
    }

    /// `o` with its channels by index; None where `index` knows one of them by no index, which
    /// for an overlay the sidecar's check passed is none.
    pub(crate) fn declared(
        o: &annotations::Overlay,
        index: impl Fn(&str) -> Option<usize>,
    ) -> Option<Self> {
        let traces = (o.traces.iter())
            .map(|t| {
                Some(Trace {
                    channel: index(&t.channel)?,
                    series: t.series.clone(),
                    colour: t.colour.clone(),
                    dash: t.dash.clone(),
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            label: o.label.clone(),
            scale: o.scale,
            traces,
        })
    }
}

/// A row a view lays out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowOf {
    /// A channel in a row of its own, by index.
    Channel(usize),
    /// An overlay, by its index in the overlays `rows` took, and the places in its list of traces
    /// that the row draws, in that list's order.
    Overlay { overlay: usize, traces: Vec<usize> },
}

/// The rows a view lays out for the channels it shows, `order`, each once, in the view's order:
/// the page's, the stored view's or the host's. `overlays` gives each overlay's channels in its
/// traces' order (`Overlay::channels`), and `unavailable` the channels this version can't read.
///
/// An overlay with two or more channels shown that the view can read takes one row, at the place
/// of the earliest of them in `order`, and they have no row of their own. A channel the view
/// can't read keeps a row of its own, and one in an overlay with fewer than two such channels is
/// a channel's row as any other.
pub fn rows<O>(order: &[usize], overlays: O, unavailable: &[usize]) -> Vec<RowOf>
where
    O: IntoIterator,
    O::Item: IntoIterator<Item = usize>,
{
    let members: Vec<Vec<usize>> = (overlays.into_iter())
        .map(|o| o.into_iter().collect())
        .collect();
    let drawn = |c: &usize| order.contains(c) && !unavailable.contains(c);
    // Each overlay's places whose channels the view draws; one with two or more takes a row.
    let places: Vec<Vec<usize>> = (members.iter())
        .map(|channels| {
            (0..channels.len())
                .filter(|&p| drawn(&channels[p]))
                .collect()
        })
        .collect();
    let overlay_of = |c: usize| {
        (0..members.len())
            .find(|&o| places[o].len() >= 2 && places[o].iter().any(|&p| members[o][p] == c))
    };
    let mut out = Vec::new();
    let mut placed = vec![false; members.len()];
    for &c in order {
        match overlay_of(c) {
            Some(o) if !placed[o] => {
                placed[o] = true;
                out.push(RowOf::Overlay {
                    overlay: o,
                    traces: places[o].clone(),
                });
            }
            Some(_) => {}
            None => out.push(RowOf::Channel(c)),
        }
    }
    out
}

/// Whether `r` holds any value.
fn holds(r: &ValueRange) -> bool {
    r.lo <= r.hi
}

/// The range over every range of `rs` that holds a value; None where none does.
fn union(rs: impl IntoIterator<Item = ValueRange>) -> Option<ValueRange> {
    (rs.into_iter()).filter(holds).reduce(|a, b| ValueRange {
        lo: if b.lo < a.lo { b.lo } else { a.lo },
        hi: if b.hi > a.hi { b.hi } else { a.hi },
    })
}

/// Each trace's range, from `fits`, each trace's own, in the traces' order: under a shared scale
/// every trace takes the range over all of them, and each its own otherwise. A trace with none
/// yet, None, shares the row's. A consumer rounds the result as it rounds a channel's.
pub fn ranges(scale: OverlayScale, fits: &[Option<ValueRange>]) -> Vec<Option<ValueRange>> {
    match scale {
        OverlayScale::Shared => vec![union(fits.iter().flatten().copied()); fits.len()],
        _ => fits.to_vec(),
    }
}

/// The resolution each trace's range is rounded and marked by, from each one's channel's, `own`:
/// under a shared scale the finest among them all, for every trace; each its own otherwise.
pub fn resolutions(scale: OverlayScale, own: &[Option<f64>]) -> Vec<Option<f64>> {
    match scale {
        OverlayScale::Shared => vec![own.iter().flatten().copied().reduce(f64::min); own.len()],
        _ => own.to_vec(),
    }
}

/// Each trace's whole range from the least and greatest values each holds, `raws`: their `ranges`,
/// out to round steps (`scale::rounded`) by their `resolutions`. Under a shared scale every trace
/// takes the range over all of them, rounded once by the finest resolution among them.
pub fn wholes(
    scale: OverlayScale,
    raws: &[Option<ValueRange>],
    own: &[Option<f64>],
) -> Vec<Option<Rounded>> {
    (ranges(scale, raws).into_iter().zip(resolutions(scale, own)))
        .map(|(r, by)| r.and_then(|r| rounded(r, by)))
        .collect()
}

/// Each trace's scale limits, from its whole range and its channel's resolution, as
/// `scale_limits` gives a channel's. Under a shared scale every trace takes the same: the whole
/// range over all of them, zooming in as far as the finest trace allows and out to four times
/// that whole.
pub fn limits(
    scale: OverlayScale,
    wholes: &[Option<ValueRange>],
    resolutions: &[Option<f64>],
) -> Vec<Option<ScaleLimits>> {
    match scale {
        OverlayScale::Shared => {
            let shared = union(wholes.iter().flatten().copied()).map(|whole| {
                let finest = (resolutions.iter())
                    .map(|&r| scale_limits(whole, r).min_span)
                    .fold(f64::INFINITY, |a, b| if b < a { b } else { a });
                let mut l = scale_limits(whole, None);
                if finest.is_finite() {
                    l.min_span = finest;
                }
                l
            });
            vec![shared; wholes.len()]
        }
        _ => (wholes.iter().zip(resolutions))
            .map(|(w, &r)| w.map(|w| scale_limits(w, r)))
            .collect(),
    }
}

/// Every trace's range zoomed by `factor` (above 1 zooms out) about the value at `place` in it,
/// 0 its low and 1 its high, each within its own limits: one gesture on an overlaid row's scale.
/// A shared scale's traces hold one range and one set of limits, so they stay one.
pub fn zoom_each(
    ranges: &[ValueRange],
    limits: &[ScaleLimits],
    place: f64,
    factor: f64,
) -> Vec<ValueRange> {
    (ranges.iter().zip(limits))
        .map(|(r, l)| zoom_range(*r, r.lo + place * (r.hi - r.lo), factor, l))
        .collect()
}

/// Every trace's range moved by `share` of its own span, up for a positive share, each within its
/// own limits.
pub fn move_each(ranges: &[ValueRange], limits: &[ScaleLimits], share: f64) -> Vec<ValueRange> {
    (ranges.iter().zip(limits))
        .map(|(r, l)| move_range(*r, share * (r.hi - r.lo), l))
        .collect()
}

/// Where a trace's colour comes from, `C` the host's colour type.
#[derive(Clone, Debug, PartialEq)]
pub enum TraceColour<C> {
    /// The host's colour for the trace's series: `--series-<name>` on a page.
    Series(C),
    /// The trace's own colour on the host's face: red, green, blue.
    Stored([u8; 3]),
    /// The trace's colour as a channel's row takes it: the first place's.
    Trace,
    /// The second ink, `--ink-2` on a page: every later place's.
    Ink2,
}

/// The colour a trace in place `place` draws in, from the first that gives one: `series`, the
/// host's colour for the trace's series where it names one and the host sets it; `own`, the
/// trace's colour, on the host's face, night or day; then its place in the overlay's list, as with
/// the dash. The first place takes the trace's colour and every later one the second ink, whatever
/// traces a row shows.
pub fn colour<C>(
    series: Option<C>,
    own: Option<&Colour>,
    place: usize,
    night: bool,
) -> TraceColour<C> {
    let stored = own.and_then(|c| rgb(if night { &c.night } else { &c.day }));
    match (series, stored) {
        (Some(c), _) => TraceColour::Series(c),
        (None, Some(c)) => TraceColour::Stored(c),
        (None, None) if place == 0 => TraceColour::Trace,
        (None, None) => TraceColour::Ink2,
    }
}

/// The line width a token's dash is given at: tokens.css gives its line patterns in px at a 2 px
/// line, scaled with the line's width.
pub const TOKEN_LINE: f64 = 2.0;

/// A place's neutral dash: the design token that gives it, and its value where a renderer can't
/// read the token, in px at a `TOKEN_LINE` line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Neutral {
    pub token: &'static str,
    pub fallback: &'static [f64],
}

/// The dashes of the second to fourth places, which mean nothing but a trace's place in its row.
pub const NEUTRAL: [Neutral; 3] = [
    Neutral {
        token: "--dash-overlay-2",
        fallback: &[6.0, 2.0, 6.0, 6.0],
    },
    Neutral {
        token: "--dash-overlay-3",
        fallback: &[6.0, 2.0, 2.0, 2.0, 2.0, 2.0],
    },
    Neutral {
        token: "--dash-overlay-4",
        fallback: &[2.0, 2.0, 2.0, 2.0, 2.0, 6.0],
    },
];

/// Place `place`'s neutral dash, from 0; None for the first place, which draws solid, and from the
/// fifth on, which the sidecar gives a dash.
pub fn neutral(place: usize) -> Option<&'static Neutral> {
    NEUTRAL.get(place.checked_sub(1)?)
}

/// The dash a trace in place `place` draws, in line widths: the sidecar's, `given`, else solid in
/// the first place and the neutral dash in the second to fourth. `token` reads a design token's
/// numbers where the renderer has the tokens, in px at a `TOKEN_LINE` line; a token that doesn't
/// read, or makes no dash a sidecar could give, takes the fallback.
pub fn dash(given: Option<&[f64]>, place: usize, token: impl Fn(&str) -> Option<Vec<f64>>) -> Dash {
    if let Some(d) = given {
        return Dash::Pattern(d.to_vec());
    }
    let Some(n) = neutral(place) else {
        return Dash::Solid;
    };
    let widths = |px: &[f64]| px.iter().map(|x| x / TOKEN_LINE).collect::<Vec<_>>();
    let read = token(n.token).map(|t| widths(&t)).filter(|d| dash_fits(d));
    Dash::Pattern(read.unwrap_or_else(|| widths(n.fallback)))
}

/// A key's swatch length for `dash` on a line `line_width` wide, at least `at_least`: one whole
/// period of the dash, so a part of one pattern can't pass for another.
pub fn swatch_length(dash: &Dash, line_width: f64, at_least: f64) -> f64 {
    match dash {
        Dash::Solid => at_least,
        Dash::Pattern(d) => {
            let period = d.iter().sum::<f64>() * line_width;
            if period > at_least { period } else { at_least }
        }
    }
}

/// Where a dashed band draws from `a` to `b` along x: each dash of `pattern`, dash and gap
/// lengths, from `a`, as a dashed line's phase runs from its start; and each of `steep`, the runs
/// too tall for a dash to cut, whole within `a` to `b`, so an edge or a spike in a gap of the dash
/// still draws. In order, those that meet joined. `steep` comes in the order of its starts. A
/// pattern that isn't lengths of 0 or more summing to more than 0 draws the band whole.
pub fn dash_runs(
    a: f64,
    b: f64,
    pattern: &[f64],
    steep: impl IntoIterator<Item = (f64, f64)>,
) -> Vec<(f64, f64)> {
    let mut dashes = Vec::new();
    let period: f64 = pattern.iter().sum();
    if period > 0.0 && pattern.iter().all(|x| x.is_finite() && *x >= 0.0) {
        let (mut x, mut k) = (a, 0);
        while x < b {
            if k % 2 == 0 && pattern[k] > 0.0 {
                dashes.push((x, (x + pattern[k]).min(b)));
            }
            x += pattern[k];
            k = (k + 1) % pattern.len();
        }
    } else {
        dashes.push((a, b));
    }
    let mut started = f64::NEG_INFINITY;
    let mut steep = (steep.into_iter())
        .inspect(|&(from, _)| {
            debug_assert!(from >= started, "steep runs out of order at {from}");
            started = from;
        })
        .filter(|&(from, to)| to > a && from < b)
        .map(|(from, to)| (from.max(a), to.min(b)))
        .peekable();
    let mut dashes = dashes.into_iter().peekable();
    let mut out: Vec<(f64, f64)> = Vec::new();
    // Both in order, so merged by start.
    while let Some(r) = match (dashes.peek(), steep.peek()) {
        (Some(d), Some(s)) if s.0 < d.0 => steep.next(),
        (Some(_), _) => dashes.next(),
        (None, _) => steep.next(),
    } {
        match out.last_mut() {
            Some(last) if r.0 <= last.1 => last.1 = last.1.max(r.1),
            _ => out.push(r),
        }
    }
    out
}

/// Which of `columns` pixel columns from 0 a dashed band draws (`dash_runs`, no steep runs): a
/// column where its middle falls in a dash. A `pattern` that isn't a dash draws every column.
pub fn dash_columns(columns: usize, pattern: &[f64]) -> Vec<bool> {
    let runs = dash_runs(0.0, columns as f64, pattern, std::iter::empty());
    // In order and apart, so a run ending by one column's middle ends by every later one's.
    let mut runs = runs.iter().peekable();
    (0..columns)
        .map(|x| {
            let mid = x as f64 + 0.5;
            while runs.next_if(|&&(_, b)| b <= mid).is_some() {}
            runs.peek().is_some_and(|&&(a, b)| a <= mid && mid < b)
        })
        .collect()
}
