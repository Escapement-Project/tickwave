//! What the view measures at one point: a digital channel's pulse around a tick, with its width,
//! period, frequency and duty, or where a pixel is too crowded for a pulse, its edges and its
//! share of time high; and an analog channel's value or range at a pixel. A port of
//! web/src/probe.ts; `find_edge` and `complete_pulse` search a `Recording`.

use std::borrow::Cow;
use std::ops::Range;
use std::sync::LazyLock;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_format::mapping::Mapping;
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_words::{tr, tr_n};

use crate::cache::Reading;
use crate::columns::{AnalogOverview, DigitalOverview, Edges, Samples};
use crate::js;
use crate::readouts::{
    format_count, format_part_interval, format_source_interval, format_source_rate,
};
use crate::recording::{Error, Place, Recording};
use crate::runs::{Runs, sample_at_or_before, sample_holding};
use crate::shade::{counts, duty_share};
use crate::spans::{ChannelPlace, Tick};

/// How a digital channel's edges in hand work back to its source's ticks, which its figures count.
#[derive(Clone, Copy, Debug)]
pub struct SourceTicks<'a> {
    pub map: Mapping,
    /// Each edge's source tick, where two of them can share an axis tick (`Mapping::shares_ticks`).
    pub ticks: Option<&'a [i64]>,
}

impl SourceTicks<'_> {
    /// Edge `k` of `edges`, whose source ticks these are.
    fn tick(&self, edges: &[i64], k: usize) -> Tick {
        Tick::of(&self.map, edges[k], self.ticks.map(|source| source[k]))
    }
}

/// The ticks where a channel's level is known, `start..end`. An edge can lie at the channel's own
/// start (FORMAT.md, "Blocks").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Known {
    pub start: Tick,
    pub end: Tick,
}

/// The span of digital channel `c`'s data around `tick`, between the gaps either side; the whole
/// of it without a tick, or where no span holds it. None for an analog channel.
///
/// At a gap it ends at the first source tick of the gap's first axis tick: an edge before the gap
/// can share that axis tick, and none is shown there.
pub fn known_span(c: &ChannelPlace, tick: Option<i64>) -> Option<Known> {
    let ChannelPlace::Digital {
        start,
        end,
        gaps,
        map,
        source,
    } = *c
    else {
        return None;
    };
    // The gap before the tick and the one after.
    let (before, after) = match tick.filter(|t| (start..end).contains(t)) {
        Some(t) => {
            let k = gaps.partition_point(|g| g.to <= t);
            match gaps.get(k) {
                Some(g) if g.from <= t => (None, None),
                after => (k.checked_sub(1), after.map(|_| k)),
            }
        }
        None => (None, None),
    };
    Some(Known {
        start: match before {
            Some(k) => Tick::of(&map, gaps[k].to, source.map(|s| s.gaps[k].to)),
            None => Tick::of(&map, start, source.map(|s| s.start)),
        },
        end: match after {
            Some(k) => Tick::of(&map, gaps[k].from, None),
            None => Tick::of(&map, end, source.map(|s| s.end)),
        },
    })
}

/// Where a pulse's edge is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeAt {
    Tick(Tick),
    /// There is none: the pulse runs from where the channel's level is first known, or to its
    /// end.
    Open,
    /// The edges in hand don't reach it.
    Unread,
}

impl EdgeAt {
    /// The edge's tick on the axis, None where it is open or unread.
    pub fn tick(self) -> Option<i64> {
        self.place().map(|t| t.axis)
    }

    /// Its source tick, None where it is open or unread.
    pub fn source(self) -> Option<i64> {
        self.place().map(|t| t.source)
    }

    fn place(self) -> Option<Tick> {
        match self {
            Self::Tick(t) => Some(t),
            Self::Open | Self::Unread => None,
        }
    }
}

/// The pulse a tick lies in: the level over it and the edges around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pulse {
    pub level: bool,
    /// The edge the pulse starts at.
    pub start: EdgeAt,
    /// The edge it ends at.
    pub end: EdgeAt,
    /// The edge after `end`, which closes the period that starts at `start`.
    pub next: EdgeAt,
}

/// The pulse at `tick` from edges read over [from, to), which hold `tick`, and their source ticks.
/// An edge at a tick is where the new level starts.
pub fn pulse_from_edges(
    e: &Edges,
    source: SourceTicks,
    from: i64,
    to: i64,
    known: Known,
    tick: i64,
) -> Pulse {
    let t = e.ticks;
    // The edges at or before the tick.
    let i = t.partition_point(|&x| x <= tick);
    let level = e.level ^ (i % 2 == 1);
    let start = match i {
        0 if from <= known.start.axis => EdgeAt::Open,
        0 => EdgeAt::Unread,
        _ => EdgeAt::Tick(source.tick(t, i - 1)),
    };
    let after = |k: usize| match t.get(k) {
        Some(_) => EdgeAt::Tick(source.tick(t, k)),
        None if to >= known.end.axis => EdgeAt::Open,
        None => EdgeAt::Unread,
    };
    let end = after(i);
    let next = if end == EdgeAt::Open {
        EdgeAt::Open
    } else {
        after(i + 1)
    };
    Pulse {
        level,
        start,
        end,
        next,
    }
}

/// Whether every edge the pulse's figures need is in hand.
pub fn complete(p: &Pulse) -> bool {
    p.start != EdgeAt::Unread && p.end != EdgeAt::Unread && p.next != EdgeAt::Unread
}

/// A pulse's figures, as text: what a label or a readout line shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PulseFigures {
    pub level: &'static str,
    /// The pulse's width, or the known part of it where it is `at_least` that.
    pub width: String,
    /// Whether it runs from the start of what is known of the channel, or to its end.
    pub at_least: bool,
    /// The width's reciprocal as a rate, where both edges are known: one UART bit gives the baud
    /// rate.
    pub inverse_width: Option<String>,
    pub period: Option<String>,
    pub frequency: Option<String>,
    /// The share of the period spent high.
    pub duty: Option<String>,
}

impl PulseFigures {
    /// The width in words: "4.00 µs", or "at least 1.2 ms".
    pub fn width_said(&self) -> Cow<'_, str> {
        match self.at_least {
            true => tr!("at least {time}", time = self.width).into(),
            false => (&*self.width).into(),
        }
    }
}

/// A pulse's figures, an unread edge read as open, from its edges' source ticks. Widths are whole
/// ones; a rate and a duty carry the digits they support. `m` is how many of the recording's ticks
/// one of the source's lasts.
pub fn pulse_figures(p: &Pulse, timebase: Ratio, known: Known, m: Ratio) -> PulseFigures {
    let level = if p.level { "high" } else { "low" };
    let (s, e, n) = (p.start.source(), p.end.source(), p.next.source());
    let interval = |ticks| format_source_interval(ticks, timebase, m);
    let width = interval(e.unwrap_or(known.end.source) - s.unwrap_or(known.start.source));
    let at_least = s.is_none() || e.is_none();
    let inverse_width = match (s, e) {
        (Some(s), Some(e)) => format_source_rate(1, e - s, timebase, 1, m),
        _ => None,
    };
    let (Some(s), Some(e), Some(n)) = (s, e, n) else {
        return PulseFigures {
            level,
            width,
            at_least,
            inverse_width,
            period: None,
            frequency: None,
            duty: None,
        };
    };
    let period = n - s;
    let high = if p.level { e - s } else { n - e };
    PulseFigures {
        level,
        width,
        at_least,
        inverse_width,
        period: Some(interval(period)),
        frequency: format_source_rate(1, period, timebase, 1, m),
        duty: Some(format_duty(high, period)),
    }
}

/// `high` of `period` ticks of the source, as a percentage. Each span is off by less than one of
/// them, so the share is uncertain by about 100 / period percent; the last digit shown is at the
/// largest power of ten not larger than that, as a rate's is.
pub fn format_duty(high: i64, period: i64) -> String {
    let (high, period) = (high as f64, period as f64);
    format_share(100.0 * high / period, (100.0 / period).log10().floor())
}

/// `share`, a percentage, with its last digit at 10^`place`.
fn format_share(share: f64, place: f64) -> String {
    // A no-break space before the unit, as every readout writes it.
    if place < 0.0 {
        return format!("{}\u{a0}%", js::to_fixed(share, (-place) as u32));
    }
    // `powf`, not `powi`: it rounds as the web's `10 ** place` does.
    let unit = 10f64.powf(place);
    format!("{}\u{a0}%", js::string(js::round(share / unit) * unit))
}

/// An analog channel at one pixel of the plot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AnalogAt {
    Value(f64),
    Range { min: f64, max: f64 },
    None,
}

fn reading(min: f64, max: f64) -> AnalogAt {
    if min > max {
        AnalogAt::None
    } else if min == max {
        AnalogAt::Value(min)
    } else {
        AnalogAt::Range { min, max }
    }
}

/// An analog channel over the ticks [t0, t1) a pixel covers, from samples read over the span:
/// the one sample whose time holds `tick` where the pixel holds at most one, else the smallest and
/// largest whose time meets it, as the trace draws them. `end` is the end of the channel's data.
pub fn analog_from_samples<T: Copy + Into<f64>>(
    c: &Runs,
    end: i64,
    s: &Samples<T>,
    t0: f64,
    t1: f64,
    tick: f64,
) -> AnalogAt {
    let from = js::max(c.start() as f64, t0.ceil());
    let before = sample_at_or_before(c, end, from);
    let (Some(before), true) = (before, (c.start()..end).contains(&(tick.floor() as i64))) else {
        return AnalogAt::None;
    };
    // A sample before a loss or a pause that `t0` lies in ended there.
    let first = sample_holding(c, end, from).unwrap_or(before + 1);
    let mut last = first;
    while last + 1 < c.count && (c.tick(last + 1) as f64) < t1 {
        last += 1;
    }
    let value = |i: u64| {
        i.checked_sub(s.first)
            .and_then(|k| s.values.get(k as usize))
            .map_or(f64::NAN, |&v| v.into())
    };
    if last <= first || c.tick(first + 1) as f64 >= t1 {
        let v = sample_holding(c, end, tick.floor()).map(value);
        return match v.filter(|v| v.is_finite()) {
            Some(v) => AnalogAt::Value(v),
            None => AnalogAt::None,
        };
    }
    let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
    for v in (first..=last).map(value).filter(|v| v.is_finite()) {
        if v < min {
            min = v;
        }
        if v > max {
            max = v;
        }
    }
    reading(min, max)
}

/// An analog channel over [t0, t1) from an overview: the smallest and largest of the buckets it
/// meets.
pub fn analog_from_overview<T: Copy + Into<f64>>(
    o: &AnalogOverview<T>,
    t0: f64,
    t1: f64,
) -> AnalogAt {
    let (start, bucket) = (o.start as f64, o.bucket as f64);
    let k0 = js::max(0.0, ((t0 - start) / bucket).floor()) as usize;
    let k1 = js::min(o.min.len() as f64, ((t1 - start) / bucket).ceil()) as usize;
    let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
    for k in k0..k1 {
        // A bucket past the maxima reads as no maximum, as the web's read past the end does.
        let (a, b) = (
            o.min[k].into(),
            o.max.get(k).map_or(f64::NEG_INFINITY, |&b| b.into()),
        );
        if a < min {
            min = a;
        }
        if b > max {
            max = b;
        }
    }
    reading(min, max)
}

/// A pixel too crowded to measure a pulse in: how many edges, over how many ticks, and its known
/// time's share high. From edges each is exact; from an overview each is the bounds its buckets'
/// densities and duties give (FORMAT.md, "Overview"), over the buckets the pixel meets, whole.
///
/// Its ticks are the axis's, as the pixel is, and a part of one where an edge or an end of the
/// channel's data lies between two of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dense {
    /// The least and the most edges, equal where exact.
    pub edges: (u64, u64),
    /// The ticks the figures cover.
    pub ticks: f64,
    /// From edges: its ticks high, of those known.
    pub exact: Option<(f64, f64)>,
    /// From an overview: the least and the most share of its time high, 0 to 1, where the channel
    /// is known throughout it.
    pub share: Option<(f64, f64)>,
}

/// Ticks [t0, t1) from edges whose level at their span's start is `e.level`, within `known`, each
/// edge at its own time, `source`'s, not the axis tick it maps to.
pub fn dense_from_edges(e: &Edges, source: SourceTicks, t0: f64, t1: f64, known: Known) -> Dense {
    let (from, to) = (t0.ceil() as i64, t1.ceil() as i64);
    let a = from.max(known.start.axis);
    let b = a.max(to.min(known.end.axis));
    let t = e.ticks;
    let i = t.partition_point(|&x| x < a);
    let j = i + t[i..].partition_point(|&x| x < b);
    let mut level = e.level ^ (i % 2 == 1);
    // Times in whole ticks, and in parts of one past them (`Mapping::part_past`). The pixel's own
    // ends are whole; the channel's, where the pixel reaches past them, needn't be.
    let den = source.map.m().den();
    let past = |k: i64| i128::from(source.map.part_past(k));
    let bound = |known: Tick, cuts: bool| match cuts && a < b {
        true => past(known.source),
        false => 0,
    };
    let start = bound(known.start, a == known.start.axis);
    let end = bound(known.end, to > b && b == known.end.axis);
    let (mut at, mut high) = ((a, start), (0, 0));
    for k in i..j {
        let edge = match den {
            1 => (t[k], 0),
            _ => (t[k], past(source.tick(t, k).source)),
        };
        if level {
            high = (high.0 + edge.0 - at.0, high.1 + edge.1 - at.1);
        }
        at = edge;
        level = !level;
    }
    if level {
        high = (high.0 + b - at.0, high.1 + end - at.1);
    }
    let ticks = |whole: i64, parts: i128| whole as f64 + parts as f64 / den as f64;
    let n = (j - i) as u64;
    let known = ticks(b - a, end - start);
    Dense {
        edges: (n, n),
        ticks: known,
        exact: Some((ticks(high.0, high.1), known)),
        share: None,
    }
}

/// Ticks [t0, t1) from an overview: the buckets they meet, whole, held to the recording's
/// `length`. A bucket outside the channel's kept span, or past the duties, adds its edges and
/// none of its time. No share where the ticks or their buckets reach out of `known`: a duty counts
/// a gap, and the time past the channel's end, at the level from before (FORMAT.md, "Overview").
///
/// A duty has each edge at the axis tick it maps to. Where a tick of the channel's source isn't whole
/// on the axis, `m` of its ticks, the edge itself lies up to a tick later: the share's bounds are as
/// much wider.
pub fn dense_from_overview(
    o: &DigitalOverview,
    t0: f64,
    t1: f64,
    known: Known,
    length: i64,
    m: Ratio,
) -> Dense {
    let mut b = Bounds::new(m.den() != 1);
    b.add(o, t0, t1, length);
    b.dense(t0, t1, known.start.axis..known.end.axis, length)
}

/// Each density's least and most edges, and each duty's least and most share high, worked once: a
/// query's crowded columns read one of each for every bucket they meet.
static EDGES: LazyLock<[Option<(u64, u64)>; 256]> =
    LazyLock::new(|| std::array::from_fn(|d| counts(d as u8)));
static SHARES: LazyLock<[Option<(f64, f64)>; 256]> =
    LazyLock::new(|| std::array::from_fn(|d| duty_share(d as u8).map(|(_, a, b)| (a, b))));

/// `dense_from_overview`'s sums, over one overview or several in the order of their ticks: a column
/// whose ticks two levels read takes both, over the span of the buckets either meets.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Bounds {
    /// Whether an edge can lie past the axis tick it maps to.
    parts: bool,
    edges: (u64, u64),
    /// The buckets met, from the first's start to the last's end, held to the length.
    span: Option<(i64, i64)>,
    known: f64,
    least: f64,
    most: f64,
}

impl Bounds {
    pub(crate) fn new(parts: bool) -> Self {
        Self {
            parts,
            ..Self::default()
        }
    }

    /// Adds the buckets of `o` that [t0, t1) meets, at least one, but for those already in: a
    /// column's ticks either side of a gap can share a bucket.
    pub(crate) fn add(&mut self, o: &DigitalOverview, t0: f64, t1: f64, length: i64) {
        let (start, bucket, n) = (o.start as f64, o.bucket as f64, o.density.len());
        let k0 = js::max(0.0, ((t0 - start) / bucket).floor()) as usize;
        let k1 = js::min(
            n as f64,
            js::max(k0 as f64 + 1.0, ((t1 - start) / bucket).ceil()),
        ) as usize;
        let (edges, shares) = (&*EDGES, &*SHARES);
        let counted = self.span.map_or(i64::MIN, |(_, end)| end);
        for k in k0..k1 {
            let b0 = o.start + k as i64 * o.bucket;
            if b0 < counted {
                continue;
            }
            let (few, many) = edges[usize::from(o.density[k])].unwrap_or_default();
            self.edges = (
                self.edges.0.saturating_add(few),
                self.edges.1.saturating_add(many),
            );
            let ticks = ((b0 + o.bucket).min(length) - b0).max(0) as f64;
            // A bucket past the duties reads as outside the kept span, as the columns read it.
            let duty = o.duty.get(k).copied().unwrap_or(15);
            let Some((a, b)) = shares[usize::from(duty)] else {
                continue;
            };
            // A tick at most for each fall, which adds time high, and for each rise, which takes it.
            let late = if self.parts {
                many.div_ceil(2) as f64
            } else {
                0.0
            };
            self.known += ticks;
            self.least += (ticks * a - late).max(0.0);
            self.most += (ticks * b + late).min(ticks);
        }
        let first = o.start + k0 as i64 * o.bucket;
        let last = (o.start + k1 as i64 * o.bucket).min(length).max(first);
        self.span = Some(match self.span {
            None => (first, last),
            Some((a, b)) => (a.min(first), b.max(last)),
        });
    }

    /// The figures for ticks [t0, t1), with a share only where `known`, a known span of the
    /// channel's, holds them and their buckets.
    pub(crate) fn dense(&self, t0: f64, t1: f64, known: Range<i64>, length: i64) -> Dense {
        let (start, end) = self.span.unwrap_or_default();
        let from = start.min((t0.floor() as i64).max(0));
        let to = end.max((t1.ceil() as i64).min(length));
        let whole = known.start <= from && to <= known.end;
        Dense {
            edges: self.edges,
            ticks: (end - start) as f64,
            exact: None,
            // From none to all of it says nothing.
            share: (whole && (self.least > 0.0 || self.most < self.known))
                .then_some((self.least / self.known, self.most / self.known)),
        }
    }
}

/// A share from 0 to 1 as a percentage to a tenth: the bounds a duty gives are 1/28 apart.
pub(crate) fn percent(x: f64) -> String {
    format!("{}\u{a0}%", js::to_fixed(100.0 * x, 1))
}

/// A crowded pixel's figures as the label's lines: its edges over its time, then its share of
/// that time high, where it has one. `step` as `pulse_figures` takes it, for the time, and for an
/// exact share, which reads as a duty over that time does, but to no more than a tenth: finer
/// would only crowd the label.
pub fn dense_figures(d: &Dense, timebase: Ratio, step: Ratio) -> Vec<String> {
    let (lo, hi) = d.edges;
    let n = |x: u64| format_count(i64::try_from(x).unwrap_or(i64::MAX));
    let count = match lo == hi {
        true => n(lo),
        false => tr!("{first} to {second}", first = n(lo), second = n(hi)),
    };
    let mut lines = vec![tr_n!(
        hi,
        "{n} edge in {time}",
        "{n} edges in {time}",
        n = count,
        time = format_part_interval(d.ticks, timebase, step)
    )];
    match (d.exact, d.share) {
        (Some((high, known)), _) if known > 0.0 => {
            let ticks = known * step.den() as f64 / step.num() as f64;
            let place = (100.0 / ticks).log10().floor().max(-1.0);
            let value = format_share(100.0 * high / known, place);
            lines.push(tr!("high {value}", value));
        }
        (_, Some((least, most))) => lines.push(if least == most {
            tr!("high {value}", value = percent(least))
        } else if least <= 0.0 {
            tr!("high under {value}", value = percent(most))
        } else if most >= 1.0 {
            tr!("high over {value}", value = percent(least))
        } else {
            let least = js::to_fixed(100.0 * least, 1);
            let value = tr!("{first} to {second}", first = least, second = percent(most));
            tr!("high {value}", value)
        }),
        _ => {}
    }
    lines
}

/// Below this many ticks, a search reads the span's edges rather than narrowing further.
const DIRECT: i64 = 1 << 16;
/// A search narrows by about this many buckets a step.
const FAN: i64 = 64;

/// Digital channel `channel`'s first edge in [lo, hi) (`forward`) or its last, or None where
/// there is none. It reads the overview's change bits to narrow the span, a level at a time, and
/// the edges of one small span at the end, so finding the edges of a long quiet stretch decodes
/// little.
pub fn find_edge(
    rec: &Recording,
    channel: usize,
    lo: i64,
    hi: i64,
    forward: bool,
    cancel: &AtomicBool,
) -> Result<Option<i64>, Error> {
    let (span, d) = rec.back(channel, lo..hi);
    let found = find_edge_at(rec, channel, span.start, span.end, forward, cancel)?;
    Ok(found.map(|t| t.axis.saturating_add(d)))
}

/// `find_edge` over the channel's data unmoved, and the edge's source tick.
fn find_edge_at(
    rec: &Recording,
    channel: usize,
    lo: i64,
    hi: i64,
    forward: bool,
    cancel: &AtomicBool,
) -> Result<Option<Tick>, Error> {
    // Every edge lies in the recording's ticks.
    let (lo, hi) = (lo.max(0), hi.min(rec.length));
    if hi <= lo {
        return Ok(None);
    }
    if hi - lo <= DIRECT {
        return edge_in(rec, channel, lo, hi, forward, cancel);
    }
    let Some(level) = rec.level_for(channel, ((hi - lo + FAN - 1) / FAN) as f64) else {
        return edge_in(rec, channel, lo, hi, forward, cancel);
    };
    let shift = rec.levels[channel][level].shift;
    let bucket = 1i64 << shift;
    if bucket >= hi - lo {
        return edge_in(rec, channel, lo, hi, forward, cancel);
    }
    let covered = rec.levels[channel][level].end();
    let (k0, k1) = (lo >> shift, ((hi.min(covered) - 1) >> shift) + 1);
    let mut spans: Vec<(i64, i64)> = Vec::new();
    if k1 > k0 {
        let reading = crate::cache::Reading::new(cancel);
        let (density, _) = rec.digital_buckets(&reading, channel, level, k0 as u64, k1 as u64)?;
        for (j, &d) in density.iter().enumerate() {
            if d > 0 {
                let k = k0 + j as i64;
                spans.push((lo.max(k * bucket), hi.min((k + 1) * bucket)));
            }
        }
    }
    // Past the buckets a live recording has settled no level holds the span: its edges are
    // searched directly.
    let past = (hi > covered).then_some((lo.max(covered), hi));
    if !forward {
        if let Some((s, e)) = past
            && let Some(found) = edge_in(rec, channel, s, e, forward, cancel)?
        {
            return Ok(Some(found));
        }
        spans.reverse();
    }
    for (s, e) in spans {
        if e <= s {
            continue;
        }
        // A bucket at the span's end can hold its edge outside the span: then the next one has it.
        if let Some(found) = find_edge_at(rec, channel, s, e, forward, cancel)? {
            return Ok(Some(found));
        }
    }
    match past {
        Some((s, e)) if forward => edge_in(rec, channel, s, e, forward, cancel),
        _ => Ok(None),
    }
}

/// `find_edge` read from the edges of [lo, hi) themselves.
fn edge_in(
    rec: &Recording,
    channel: usize,
    lo: i64,
    hi: i64,
    forward: bool,
    cancel: &AtomicBool,
) -> Result<Option<Tick>, Error> {
    let (_, t, source) = rec.edges_at(channel, lo, hi, cancel, Mapping::shares_ticks)?;
    let Some(last) = t.len().checked_sub(1) else {
        return Ok(None);
    };
    let source = SourceTicks {
        map: rec.stored_mapping(channel)?,
        ticks: source.as_deref(),
    };
    let found = source.tick(&t, if forward { 0 } else { last });
    Ok(Some(found).filter(|x| (lo..hi).contains(&x.axis)))
}

/// `p` with the edges it lacks found by searching `channel`.
pub fn complete_pulse(
    rec: &Recording,
    channel: usize,
    p: &Pulse,
    tick: i64,
    known: Known,
    cancel: &AtomicBool,
) -> Result<Pulse, Error> {
    let d = rec.shift(channel);
    if d == 0 {
        return complete_pulse_at(rec, channel, p, tick, known, cancel);
    }
    // A move changes no source tick.
    let edges = |p: &Pulse, by: &dyn Fn(i64) -> i64| {
        let at = |e: EdgeAt| match e {
            EdgeAt::Tick(t) => EdgeAt::Tick(Tick {
                axis: by(t.axis),
                ..t
            }),
            other => other,
        };
        Pulse {
            level: p.level,
            start: at(p.start),
            end: at(p.end),
            next: at(p.next),
        }
    };
    let back = |t: i64| t.saturating_sub(d);
    let bound = |t: Tick| Tick {
        axis: back(t.axis),
        ..t
    };
    let known = Known {
        start: bound(known.start),
        end: bound(known.end),
    };
    let unmoved = complete_pulse_at(rec, channel, &edges(p, &back), back(tick), known, cancel)?;
    Ok(edges(&unmoved, &|t| t.saturating_add(d)))
}

/// `complete_pulse` over the channel's data unmoved.
fn complete_pulse_at(
    rec: &Recording,
    channel: usize,
    p: &Pulse,
    tick: i64,
    known: Known,
    cancel: &AtomicBool,
) -> Result<Pulse, Error> {
    let map = rec.stored_mapping(channel)?;
    let found = |x: Option<Tick>| x.map_or(EdgeAt::Open, EdgeAt::Tick);
    let start = match p.start {
        EdgeAt::Unread => found(find_edge_at(
            rec,
            channel,
            known.start.axis,
            tick + 1,
            false,
            cancel,
        )?),
        other => other,
    };
    let end = match p.end {
        EdgeAt::Unread => found(find_edge_at(
            rec,
            channel,
            tick + 1,
            known.end.axis,
            true,
            cancel,
        )?),
        other => other,
    };
    let next = match (p.next, end) {
        (EdgeAt::Unread, EdgeAt::Tick(e)) => {
            // A pulse the source stamped with one time, or a tick long where two of its ticks
            // share one: the period's last edge shares the tick of `end`.
            let e = e.axis;
            let (_, at_end, source) =
                rec.edges_at(channel, e, e + 1, cancel, Mapping::shares_ticks)?;
            if at_end.len() > 1 {
                let ticks = source.as_deref();
                EdgeAt::Tick(SourceTicks { map, ticks }.tick(&at_end, 1))
            } else {
                let end = known.end.axis;
                found(find_edge_at(rec, channel, e + 1, end, true, cancel)?)
            }
        }
        (EdgeAt::Unread, _) => EdgeAt::Open,
        (other, _) => other,
    };
    Ok(Pulse {
        level: p.level,
        start,
        end,
        next,
    })
}

/// The recorded sample supporting `tick`, including for a derived channel. A gap or a
/// non-finite sample has no reading.
pub fn value_at(
    rec: &Recording,
    channel: usize,
    tick: i64,
    cancel: &AtomicBool,
) -> Result<Option<f64>, Error> {
    let tick = tick.saturating_sub(rec.shift(channel));
    let reading = Reading::new(cancel);
    let place = rec.place_over(&reading, channel, tick..tick.saturating_add(1))?;
    let ChannelPlace::Analog { runs, end } = place.known() else {
        return Err(Error::NoChannel(channel));
    };
    let Some(index) = sample_at_or_before(&runs, end, tick as f64) else {
        return Ok(None);
    };
    if !runs
        .support(index, end)
        .is_some_and(|span| span.contains(&tick))
    {
        return Ok(None);
    }
    let mut value = None;
    rec.each_sample_in(
        &reading,
        channel,
        &place,
        index,
        index + 1,
        |_, sample, _| {
            value = sample.is_finite().then_some(sample);
            Ok(())
        },
    )?;
    Ok(value)
}

/// The digital pulse at `tick`, bounded by the channel's known span on either side.
pub fn pulse_at(
    rec: &Recording,
    channel: usize,
    tick: i64,
    cancel: &AtomicBool,
) -> Result<Option<PulseFigures>, Error> {
    let tick = tick.saturating_sub(rec.shift(channel));
    let reading = Reading::new(cancel);
    let to = tick.saturating_add(1);
    let place = rec.place_at_pulse(&reading, channel, tick..to)?;
    let Place::Digital { map, .. } = &*place else {
        return Err(Error::NoChannel(channel));
    };
    let known = known_span(&place.known(), Some(tick)).ok_or(Error::NoChannel(channel))?;
    // Outside the data, or in a gap, where the known span is the channel's whole.
    if !place.knows(tick) {
        return Ok(None);
    }
    let (level, ticks, source) = rec.edges_sourced(&reading, channel, &place, tick, to)?;
    let edges = Edges {
        level,
        ticks: &ticks,
    };
    let source = SourceTicks {
        map: *map,
        ticks: source.as_deref(),
    };
    let initial = pulse_from_edges(&edges, source, tick, to, known, tick);
    let pulse = complete_pulse_at(rec, channel, &initial, tick, known, cancel)?;
    Ok(Some(pulse_figures(&pulse, rec.timebase(), known, map.m())))
}
