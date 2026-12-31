//! The probe: the row under the pointer, read from the answer the graph holds, as the web's
//! prober reads the tiles a view has drawn. An analog row reads a value or the range its pixel
//! draws; a lane reads a pulse's level, width, period, frequency and duty, marked on the lane, or
//! a crowded pixel's edges and share high. A pulse whose edges lie past the answer is measured on
//! the viewer's query thread once the pointer has rested within it.

use std::ops::Range;
use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat};
use egui::{Galley, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use escapement_tickwave_view::columns::{DigitalColumns, Edges, Grid, State};
use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::probe::{
    self, AnalogAt, Dense, EdgeAt, Known, Pulse, dense_figures, pulse_figures,
};
use escapement_tickwave_view::readouts::format_value;
use escapement_tickwave_view::spans::Tick;
use escapement_tickwave_view::{ChannelInfo, Crowded, Drawn, Point, Resolution, SpanEdges};
use escapement_tickwave_words::{Marked, of, tr, tr_mark};

use crate::draw::{
    Frame, Mark, Read, SPOT, Spot, Swatch, TraceRow, overlay_pen, swatch, text_width,
};
use crate::layout::{KEY_GAP, Layout, Overlaid, View, row_label};
use crate::palette::Palette;
use crate::rows::Row;
use crate::viewer::{Facts, Held, Measure, Measured};

/// A pulse whose edges lie past the answer is measured once the pointer has rested within it
/// this long, in seconds.
pub(crate) const REST: f64 = 0.15;
/// The reading where one pixel holds several edges, after its edges and its share of time high.
const ZOOM_IN: Marked = tr_mark!("zoom in to measure");
const UNMEASURED: Marked = tr_mark!("unmeasured");
/// An overlaid row's line for a trace that holds no value at the pointer.
const NONE_READ: &str = "–";
const EDGES_LOST: Marked = tr_mark!("edges lost");
const MEASURING: Marked = tr_mark!("measuring…");
/// Room between the reading and what it sits beside, and inside its box, in points.
const GAP: f32 = 4.0;
const PAD: f32 = 4.0;
/// The room a reading beside the pointer keeps from it on either side, in points: the pointer's
/// arrow is as wide.
const CURSOR: f32 = 12.0;
// A reading beside the pointer keeps clear of the spot at the pointer's x.
const _: () = assert!(SPOT < GAP);

/// A digital channel that marks some of a trace's samples, as an instrument's "under range" does.
/// Where it is high at a single sample's tick, the sample draws pale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flag<'a> {
    /// The trace whose samples it marks, by its channel.
    pub trace: usize,
    /// The digital channel, high at the samples it marks.
    pub channel: usize,
    /// What the probe says on a second line where it reads such a sample, "under range" say. It is
    /// the host's, since nothing in a recording says what a flag means; None for no line.
    pub word: Option<&'a str>,
}

impl<'a> Flag<'a> {
    /// The one of `flags` that marks channel `trace`'s samples.
    pub(crate) fn of(flags: &'a [Flag<'a>], trace: usize) -> Option<&'a Flag<'a>> {
        flags.iter().find(|f| f.trace == trace)
    }
}

/// What the probe read under the pointer in the frame drawn, as `Graph::shown` gives it. A host
/// builds none.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Reading {
    /// The row's channel: an overlaid row's first trace's.
    pub channel: usize,
    /// The channels read: the row's, or each trace an overlaid row shows, in its list's order, a
    /// line each.
    pub traces: Vec<usize>,
    /// The tick read.
    pub tick: i64,
    /// The reading's lines, as drawn.
    pub lines: Vec<String>,
    /// The level whose word the first line begins with, where it begins with one.
    pub level: Option<bool>,
    /// The pulse's edges are being found on the viewer's query thread: the lines give its level
    /// and "measuring…" meanwhile.
    pub measuring: bool,
}

/// What a frame read at the pointer.
#[derive(Clone, Debug)]
pub(crate) struct Probed {
    pub row: Row,
    /// The row's rect.
    pub rect: Rect,
    /// The row's name as the graph draws it, or the trace's channel's.
    pub name: String,
    pub reading: Reading,
    pub mark: Option<Mark>,
    /// Where each trace read is marked, by its index among the graph's traces.
    pub spots: Vec<(usize, Spot)>,
    /// An overlaid row's: each line's trace's pen and its swatch's length, which go before it.
    pub swatches: Vec<Swatch>,
    /// The middle of the pulse it measures, where it is marked, which its reading goes under;
    /// else the pointer's x, which the reading sits beside.
    pub under: f32,
    /// A pulse whose edges lie past the answer, to measure once the pointer rests in it.
    pub wants: Option<Measure>,
    /// A measured pulse that runs to the end of a recording since grown, to measure again; its
    /// figures read meanwhile.
    pub stale: Option<Measure>,
}

impl Probed {
    /// What it reads as its row shows it, washed where `wash`.
    pub(crate) fn on_row(&self, wash: bool) -> Read<'_> {
        Read {
            row: self.row,
            rect: self.rect,
            wash,
            x: self.under,
            spots: &self.spots,
            mark: self.mark.filter(|_| matches!(self.row, Row::Lane(_))),
        }
    }
}

/// The row at `p`, if any: a trace's plot, an overlaid row's by its first trace, or a lane,
/// across the plot's width.
fn row_at(p: Pos2, layout: &Layout) -> Option<(Row, Rect)> {
    if p.x < layout.plot.left() || p.x >= layout.plot.right() {
        return None;
    }
    let row = layout.row_at(p.y)?;
    matches!(row, Row::Trace(_) | Row::Lane(_)).then(|| (row, layout.row(row)))
}

/// An analog channel over the ticks [c0, c1) a column covers, from the samples the answer holds:
/// the one sample whose time holds `tick` where the column holds at most one, else the smallest
/// and largest in it, as the trace draws them; and whether any of them is flagged.
pub(crate) fn from_points(points: &[Point], c0: f64, c1: f64, tick: i64) -> (AnalogAt, bool) {
    let i = points.partition_point(|p| (p.tick as f64) < c0);
    let j = i + points[i..].partition_point(|p| (p.tick as f64) < c1);
    let inside = &points[i..j];
    if inside.len() > 1 {
        let (mut min, mut max, mut flagged) = (f64::INFINITY, f64::NEG_INFINITY, false);
        for p in inside.iter().filter(|p| !p.value.is_nan()) {
            min = min.min(p.value);
            max = max.max(p.value);
            flagged |= p.flagged;
        }
        return match min.partial_cmp(&max) {
            Some(std::cmp::Ordering::Less) => (AnalogAt::Range { min, max }, flagged),
            Some(std::cmp::Ordering::Equal) => (AnalogAt::Value(min), flagged),
            _ => (AnalogAt::None, false),
        };
    }
    let at = points.partition_point(|p| p.tick <= tick);
    match at.checked_sub(1).map(|k| &points[k]) {
        Some(p) if tick < p.end && !p.value.is_nan() => (AnalogAt::Value(p.value), p.flagged),
        _ => (AnalogAt::None, false),
    }
}

/// The span of a channel the answer in hand doesn't reach the ends of.
const UNKNOWN: Known = {
    const fn far(t: i64) -> Tick {
        Tick { axis: t, source: t }
    }
    Known {
        start: far(i64::MIN / 2),
        end: far(i64::MAX / 2),
    }
};

/// Whether a measured pulse holds `tick`.
fn within(p: &Pulse, tick: i64) -> bool {
    let after = |e: EdgeAt| e.tick().is_none_or(|s| s <= tick);
    let before = |e: EdgeAt| e.tick().is_none_or(|e| tick < e);
    after(p.start) && before(p.end)
}

/// A complete pulse's lines, the edge-loss gaps that bound its known span said: before it,
/// after it.
fn pulse_lines(
    p: &Pulse,
    timebase: Ratio,
    known: Known,
    step: Ratio,
    lost: (bool, bool),
) -> Vec<String> {
    let f = pulse_figures(p, timebase, known, step);
    let level = if f.level == "high" {
        tr!("high")
    } else {
        tr!("low")
    };
    let mut lines = vec![format!("{level} {}", f.width_said())];
    if let Some(period) = &f.period {
        lines.push(tr!("period {period}", period));
        lines.push(tr!("duty {duty}", duty = f.duty.as_deref().unwrap_or("–")));
        lines.push(f.frequency.clone().unwrap_or_else(|| "–".into()));
    }
    if let Some(w) = &f.inverse_width {
        lines.push(tr!("1/width {inverse}", inverse = w));
    }
    if lost.0 && p.start == EdgeAt::Open {
        lines.push(tr!("edges lost before").into());
    }
    if lost.1 && p.end == EdgeAt::Open {
        lines.push(tr!("edges lost after").into());
    }
    lines
}

/// A crowded pixel's lines: its figures, then the ask to zoom in.
fn dense_lines(d: Option<&Dense>, timebase: Ratio, step: Ratio) -> Vec<String> {
    let mut lines = d.map_or_else(Vec::new, |d| dense_figures(d, timebase, step));
    lines.push(of(ZOOM_IN).into());
    lines
}

/// What a row's reading reads from, as `read` finds it under the pointer: the frame's view, the
/// answer held and the recording's facts; the channel, its facts and its mapping; and the tick,
/// with the column `k` of the answer's grid that holds it, over the ticks [c0, c1).
struct Head<'a> {
    view: &'a View,
    held: &'a Held,
    facts: &'a Facts,
    channel: usize,
    info: &'a ChannelInfo,
    map: Mapping,
    tick: i64,
    k: usize,
    c0: f64,
    c1: f64,
}

/// What the probe reads at `p` in the frame `f`: the row there, from the answer it holds. Nothing
/// in a row drawn moved since that answer was read (`Frame::shifts`): the answer's ticks there
/// aren't the axis's. `measured` is the last pulse measured, which reads at once anywhere within
/// it.
pub(crate) fn read(
    p: Pos2,
    f: &Frame<'_>,
    flags: &[Flag<'_>],
    measured: Option<&Measured>,
) -> Option<Probed> {
    let held = f.held?;
    let (row, rect) = row_at(p, f.layout)?;
    let (channel, moved) = match row {
        Row::Trace(i) => {
            let mut row = f.layout.row_traces(i).map(|t| &f.traces[t]);
            (f.traces[i].channel, row.any(|t| !t.shift.is_none()))
        }
        Row::Lane(k) => (f.lanes[k], !f.shifts.of(f.lanes[k]).is_none()),
        Row::Held(_) | Row::Under(_) | Row::Made(_) => return None,
    };
    let (grid, around) = (held.answer.grid, &held.answer.around);
    let tick = f.view.tick(p.x).floor() as i64;
    if moved || !around.contains(&tick) {
        return None;
    }
    let k = column_of(&grid, tick)?;
    let head = |channel: usize| {
        let head = Head {
            view: f.view,
            held,
            facts: f.facts,
            channel,
            info: f.facts.channels.get(channel)?,
            map: held.mapping(channel).unwrap_or(Mapping::IDENTITY),
            tick,
            k,
            c0: grid.x0 + k as f64 * grid.per,
            c1: grid.x0 + (k + 1) as f64 * grid.per,
        };
        Some((held.drawn(channel)?, head))
    };
    let probed = Probed {
        row,
        rect,
        name: f.named(channel).whole.to_owned(),
        reading: Reading {
            channel,
            traces: vec![channel],
            tick,
            lines: Vec::new(),
            level: None,
            measuring: false,
        },
        mark: None,
        spots: Vec::new(),
        swatches: Vec::new(),
        under: p.x,
        wants: None,
        stale: None,
    };
    if let Row::Trace(i) = row
        && let Some(o) = f.layout.overlaid_of(i)
    {
        return Some(read_overlaid(probed, o, f, head, flags));
    }
    let (drawn, head) = head(channel)?;
    match (drawn, row) {
        (Drawn::Analog { .. }, Row::Trace(i)) => read_trace(probed, &head, i, drawn, flags),
        (
            Drawn::Digital {
                columns,
                gaps,
                edges,
                crowded,
                ..
            },
            _,
        ) => read_lane(
            probed,
            &head,
            columns,
            gaps,
            edges.as_deref(),
            crowded,
            measured,
        ),
        _ => None,
    }
}

/// What channel `c` says at `tick` of the frame's axis beside its name (`Graph::names_column`): its
/// level, or its value or values there to its own digits. None where the answer held has nothing
/// there, or a column with both levels in it.
pub(crate) fn said_at(f: &Frame<'_>, c: usize, tick: i64) -> Option<Vec<String>> {
    let held = f.held?;
    let tick = f.shifts.of(c).back(tick);
    let (grid, around) = (&held.answer.grid, &held.answer.around);
    let k = column_of(grid, tick).filter(|_| around.contains(&tick))?;
    let gone = |lost: &[Range<i64>]| lost.iter().any(|l| l.contains(&tick));
    match held.drawn(c)? {
        Drawn::Digital { columns, gaps, .. } => {
            let high = level_in(columns, grid, k, tick).filter(|_| !gone(gaps))?;
            Some(vec![if high { tr!("high") } else { tr!("low") }.to_owned()])
        }
        Drawn::Analog {
            columns,
            samples,
            lost,
            ..
        } => {
            let c0 = grid.x0 + k as f64 * grid.per;
            let value = match samples {
                Some(points) => from_points(points, c0, c0 + grid.per, tick).0,
                None => column_at(columns.min[k], columns.max[k]),
            };
            let info = f.facts.channels.get(c).filter(|_| !gone(lost))?;
            let step = info.resolution.map(Resolution::step);
            let said = |x| format_value(x, step, &info.unit, info.significant.map(u32::from));
            match value {
                AnalogAt::Value(x) => said(x).map(|x| vec![x]),
                AnalogAt::Range { min, max } => {
                    let mut ends = vec![said(max)?, said(min)?];
                    ends.dedup();
                    Some(ends)
                }
                AnalogAt::None => None,
            }
        }
        _ => None,
    }
}

/// Overlaid row `o`'s reading, under the row's name: a line a trace it shows, in its list's order,
/// after the trace's swatch, its channel's name, then its value or range as a channel's row reads
/// it, marked by a spot; "–" where it holds none. `head` gives what reads a channel, where the
/// answer holds it.
fn read_overlaid<'h>(
    mut probed: Probed,
    o: &Overlaid,
    f: &Frame<'_>,
    head: impl Fn(usize) -> Option<(&'h Drawn, Head<'h>)>,
    flags: &[Flag<'_>],
) -> Probed {
    let blank = probed.clone();
    let overlay = &f.overlays[o.overlay];
    let channels: Vec<usize> = o.traces.iter().map(|&(t, _)| f.traces[t].channel).collect();
    for (&(t, place), &c) in o.traces.iter().zip(&channels) {
        let name = f.name(c);
        let read = head(c).and_then(|(drawn, h)| read_trace(blank.clone(), &h, t, drawn, flags));
        let line = match read {
            Some(r) => {
                probed.spots.extend(r.spots);
                format!("{name} {}", r.reading.lines.join(" "))
            }
            None => format!("{name} {NONE_READ}"),
        };
        probed.reading.lines.push(line);
        let pen = overlay_pen(f.palette, overlay, place, f.ink, f.pixels_per_point);
        (probed.swatches).push((pen, f.palette.swatch(overlay, place)));
    }
    probed.name = row_label(overlay, channels.iter().map(|&c| f.named(c).whole));
    probed.reading.traces = channels;
    probed
}

/// Trace `trace`'s reading, from its channel as `drawn`: the value or the range its column draws at
/// the tick, marked by a spot, and its flag's word where that is high there. None where it is no
/// analog channel.
fn read_trace(
    mut probed: Probed,
    head: &Head,
    trace: usize,
    drawn: &Drawn,
    flags: &[Flag<'_>],
) -> Option<Probed> {
    let Drawn::Analog {
        columns,
        samples,
        lost,
        ..
    } = drawn
    else {
        return None;
    };
    let Head {
        held,
        channel,
        info,
        tick,
        k,
        c0,
        c1,
        ..
    } = *head;
    let flag = Flag::of(flags, channel);
    if lost.iter().any(|l| l.start <= tick && tick < l.end) {
        probed.reading.lines = vec![of(UNMEASURED).into()];
        return Some(probed);
    }
    let (value, flagged) = match samples {
        Some(points) => from_points(points, c0, c1, tick),
        None => (
            column_at(columns.min[k], columns.max[k]),
            flag_at(held, flag.map(|f| f.channel), k),
        ),
    };
    let v = |x: f64| {
        format_value(
            x,
            info.resolution.map(Resolution::step),
            &info.unit,
            info.significant.map(u32::from),
        )
    };
    let (lines, spot) = match value {
        AnalogAt::Value(x) => (vec![v(x)?], Spot::Value(x)),
        // Ends that read alike to the channel's digits read as one value: the digits
        // can't tell them apart.
        AnalogAt::Range { min, max } => match (v(min)?, v(max)?) {
            (a, b) if a == b => (vec![a], Spot::Value((min + max) / 2.0)),
            (a, b) => (
                vec![tr!("{first} to {second}", first = a, second = b)],
                Spot::Range(min, max),
            ),
        },
        AnalogAt::None => return None,
    };
    probed.reading.lines = lines;
    probed.spots.push((trace, spot));
    if flagged && let Some(word) = flag.and_then(|f| f.word) {
        probed.reading.lines.push(word.into());
    }
    Some(probed)
}

/// A digital channel's reading, as a lane's: the pulse at the tick, from the answer's edges or
/// the pulse `measured`, marked on the lane, else asked to be measured; or a crowded pixel's
/// figures.
fn read_lane(
    mut probed: Probed,
    head: &Head,
    columns: &DigitalColumns,
    gaps: &[Range<i64>],
    edges: Option<&[SpanEdges]>,
    crowded: &Crowded,
    measured: Option<&Measured>,
) -> Option<Probed> {
    let Head {
        view,
        held,
        facts,
        channel,
        map,
        tick,
        k,
        c0,
        c1,
        ..
    } = *head;
    let step = map.m();
    let (grid, around) = (held.answer.grid, &held.answer.around);
    let timebase = facts.timebase;
    if gaps.iter().any(|g| g.start <= tick && tick < g.end) {
        probed.reading.lines = vec![of(EDGES_LOST).into()];
        return Some(probed);
    }
    let state = columns.state[k];
    if state == State::None {
        return None;
    }
    let mut lost = (false, false);
    // Whether the answer says for certain which level the tick is at: from its edges, or
    // from a column wholly low or high.
    let certain = edges.is_some() || matches!(state, State::Low | State::High);
    let (pulse, known) = match edges {
        Some(spans) => {
            let s = spans.iter().find(|s| s.span.contains(&tick))?;
            let SpanEdges {
                span, level, ticks, ..
            } = s;
            let (whole, source) = (s.known(&map), s.source_ticks(map));
            let e = Edges {
                level: *level,
                ticks,
            };
            let (a, b) = (c0.ceil() as i64, c1.ceil() as i64);
            let n = ticks.partition_point(|&t| t < b) - ticks.partition_point(|&t| t < a);
            if n > 1 {
                let d = probe::dense_from_edges(&e, source, c0, c1, whole);
                probed.reading.lines = dense_lines(Some(&d), timebase, step);
                return Some(probed);
            }
            // Where `around` cuts the span, its edges past `around` aren't in hand.
            let known = Known {
                start: if span.start > around.start {
                    whole.start
                } else {
                    UNKNOWN.start
                },
                end: if span.end < around.end {
                    whole.end
                } else {
                    UNKNOWN.end
                },
            };
            lost = (
                gaps.iter().any(|g| g.end == known.start.axis),
                gaps.iter().any(|g| g.start == known.end.axis),
            );
            let p = probe::pulse_from_edges(&e, source, span.start, span.end, known, tick);
            (p, known)
        }
        None => {
            let level = match state {
                State::Low => false,
                State::High => true,
                State::Rise | State::Fall => level_in(columns, &grid, k, tick)?,
                State::Busy | State::None => {
                    let d = crowded.get(k).or_else(|| exact_column(columns, k, step));
                    probed.reading.lines = dense_lines(d.as_ref(), timebase, step);
                    return Some(probed);
                }
            };
            let unread = Pulse {
                level,
                start: EdgeAt::Unread,
                end: EdgeAt::Unread,
                next: EdgeAt::Unread,
            };
            (unread, UNKNOWN)
        }
    };
    // A measured pulse reads wherever it holds the tick, but not over a level the answer
    // is certain of and it isn't: an Open end holds every later tick, past edges written
    // since. Nor past a gap of lost edges that bounds it: past that is another pulse,
    // where a recording still being written only moves its known end on.
    let (pulse, known) = match measured {
        Some(m)
            if !probe::complete(&pulse)
                && m.channel == channel
                && within(&m.pulse, tick)
                && !(m.lost.0 && tick < m.known.start.axis)
                && !(m.lost.1 && tick >= m.known.end.axis)
                && (!certain || m.pulse.level == pulse.level) =>
        {
            lost = m.lost;
            let open = [m.pulse.start, m.pulse.end, m.pulse.next].contains(&EdgeAt::Open);
            if open && m.length != facts.length {
                probed.stale = Some(Measure {
                    channel,
                    pulse: Pulse {
                        end: if m.pulse.end == EdgeAt::Open {
                            EdgeAt::Unread
                        } else {
                            m.pulse.end
                        },
                        next: if m.pulse.next == EdgeAt::Open {
                            EdgeAt::Unread
                        } else {
                            m.pulse.next
                        },
                        ..m.pulse
                    },
                    tick,
                    // Searched to the end of what was known then: the pointer may be
                    // past an edge written since.
                    after: m.known.end.axis - 1,
                });
            }
            (m.pulse, m.known)
        }
        _ => (pulse, known),
    };
    if !probe::complete(&pulse) {
        let level = if pulse.level { tr!("high") } else { tr!("low") };
        probed.reading.lines = vec![level.into(), of(MEASURING).into()];
        probed.reading.level = Some(pulse.level);
        probed.reading.measuring = true;
        probed.wants = Some(Measure {
            channel,
            pulse,
            tick,
            after: tick,
        });
        return Some(probed);
    }
    probed.reading.lines = pulse_lines(&pulse, timebase, known, step, lost);
    probed.reading.level = Some(pulse.level);
    if let (EdgeAt::Tick(start), EdgeAt::Tick(end)) = (pulse.start, pulse.end) {
        let next = pulse.next.tick();
        probed.mark = Some(Mark {
            level: pulse.level,
            start: start.axis,
            end: end.axis,
            next,
        });
        let last = next.unwrap_or(end.axis);
        probed.under = (view.x(start.axis as f64) + view.x(last as f64)) / 2.0;
    }
    Some(probed)
}

/// Whether the flag channel `flag` is high anywhere in column `k`, where the answer holds its
/// columns: a column holding a flagged sample.
fn flag_at(held: &Held, flag: Option<usize>, k: usize) -> bool {
    let Some(Drawn::Digital { columns, .. }) = flag.and_then(|f| held.drawn(f)) else {
        return false;
    };
    matches!(
        columns.state.get(k),
        Some(State::High | State::Rise | State::Fall | State::Busy)
    )
}

/// An analog column's reading: its one value, its range, or nothing where it holds nothing.
fn column_at(min: f64, max: f64) -> AnalogAt {
    match min.partial_cmp(&max) {
        Some(std::cmp::Ordering::Less) => AnalogAt::Range { min, max },
        Some(std::cmp::Ordering::Equal) => AnalogAt::Value(min),
        _ => AnalogAt::None,
    }
}

/// A busy column read from edges alone, from its own counts: its edges and its known ticks,
/// those high. Whole ones, but where a tick of the channel's source is not, `m`.
fn exact_column(columns: &DigitalColumns, k: usize, m: Ratio) -> Option<Dense> {
    let ticks = |x: f64| if m.den() == 1 { x.round() } else { x };
    let (edges, high, known) = (columns.edges[k], columns.high[k], columns.known[k]);
    (edges.fract() == 0.0 && edges >= 0.0).then(|| Dense {
        edges: (edges as u64, edges as u64),
        ticks: ticks(known),
        exact: Some((ticks(high), ticks(known))),
        share: None,
    })
}

/// Whether ticks `a` and `b` of `channel` lie in one pulse, as far as the answer `held` shows:
/// no edge between them.
pub(crate) fn one_pulse(held: &Held, channel: usize, a: i64, b: i64) -> bool {
    let (lo, hi) = (a.min(b), a.max(b));
    let answer = &held.answer;
    if lo < answer.around.start || hi >= answer.around.end {
        return false;
    }
    let Some(Drawn::Digital { columns, edges, .. }) = held.drawn(channel) else {
        return false;
    };
    if let Some(spans) = edges {
        let Some(s) = spans.iter().find(|s| s.span.contains(&lo)) else {
            return false;
        };
        // An edge at a tick starts the level after it: none in (lo, hi].
        let after = |t: i64| s.ticks.partition_point(|&x| x <= t);
        return hi < s.span.end && after(hi) == after(lo);
    }
    let g = answer.grid;
    let (Some(k0), Some(k1)) = (column_of(&g, lo), column_of(&g, hi)) else {
        return false;
    };
    let (Some(level), Some(other)) = (level_in(columns, &g, k0, lo), level_in(columns, &g, k1, hi))
    else {
        return false;
    };
    // No edge between them: the columns between wholly at the level, the one edge of `lo`'s
    // column before it and that of `hi`'s after it.
    let edge_on = |k: usize, ahead: bool| match columns.state[k] {
        State::Rise => level != ahead,
        State::Fall => level == ahead,
        _ => true,
    };
    let at_level = |k: usize| columns.state[k] == if level { State::High } else { State::Low };
    level == other
        && (k0 == k1 || edge_on(k0, false) && edge_on(k1, true))
        && (k0 + 1..k1).all(at_level)
}

/// The column of `g` that `t` falls in, as the columns place it; None outside the grid.
fn column_of(g: &Grid, t: i64) -> Option<usize> {
    let k = g.column(t);
    (g.x0 + k as f64 * g.per <= t as f64 && k < g.count).then_some(k)
}

/// The level at tick `t` in column `k`, where the column says: its level where it holds no edge,
/// the side of its one edge `t` is on where it holds one, None where it holds several or none.
fn level_in(columns: &DigitalColumns, g: &Grid, k: usize, t: i64) -> Option<bool> {
    let c0 = g.x0 + k as f64 * g.per;
    let past = || (t as f64 + 0.5 - c0) / g.per >= columns.at[k];
    match columns.state[k] {
        State::Low => Some(false),
        State::High => Some(true),
        State::Rise => Some(past()),
        State::Fall => Some(!past()),
        State::Busy | State::None => None,
    }
}

/// Whether row `row` takes its readings inside it: at least three times as tall as the tallest
/// reading it gives, `tallest` points, whatever reading it shows. A tall row isn't washed while it
/// is read.
fn tall(row: Rect, tallest: f32) -> bool {
    row.height() >= 3.0 * tallest
}

/// The height of the tallest reading `row`, of `traces` traces, gives: on a trace a value, with the
/// host's word for a flagged sample where it names one; on an overlaid row a line a trace; on a
/// lane a measured pulse's six lines, its edges lost on one side.
pub(crate) fn tallest(
    ui: &Ui,
    row: Row,
    traces: usize,
    flag_word: Option<&str>,
    palette: &Palette,
) -> f32 {
    let lines: Vec<String> = match row {
        Row::Trace(_) if traces > 1 => vec!["0".to_owned(); traces],
        Row::Trace(_) => std::iter::once("0")
            .chain(flag_word)
            .map(str::to_owned)
            .collect(),
        Row::Lane(_) | Row::Held(_) | Row::Under(_) | Row::Made(_) => vec!["0".to_owned(); 6],
    };
    size_of(
        &lay_out(ui, (&lines, None), palette, false, false),
        &[],
        false,
    )
    .y
}

/// Where the reading goes, `size` points on its lines or `one` on one line, for the row `probed`
/// read at `p`: inside a `tall` row, at the pointer's height and to its left, clear of the trace
/// there, inside the part of the row on screen; where a tall row has no place clear of it on
/// either side of the pointer, and in every other row, beside the row, on the side toward the
/// rows' middle, never over the row. Where no side of the row holds it inside `visible`, it goes
/// on one line over the time axis, clear of the Live toggle, so it covers no row it could be
/// compared with; or beside the row where the axis is off screen. Across, a marked pulse's reading is centred
/// under the pulse; any other sits beside the pointer's x, `CURSOR` and `GAP` from it, to its left,
/// or to its right where the left has no room on screen. Always inside `visible`, its left and top
/// edges on `visible`'s where it is wider or taller. Whether it is on one line.
#[expect(
    clippy::too_many_arguments,
    reason = "a reading's sizes, the row it reads and where the graph's parts are"
)]
pub(crate) fn place(
    size: Vec2,
    one: Vec2,
    probed: &Probed,
    tall: bool,
    p: Pos2,
    layout: &Layout,
    visible: Rect,
    live: Option<Rect>,
    trace_y: impl Fn(f32, f32) -> Vec<(f32, f32)>,
) -> (Rect, bool) {
    let row = probed.rect;
    let plot = layout.plot;
    let keep = |r: Rect| {
        let x = r
            .left()
            .min(visible.right() - r.width())
            .max(visible.left());
        let y = r
            .top()
            .min(visible.bottom() - r.height())
            .max(visible.top());
        Rect::from_min_size(pos2(x, y), r.size())
    };
    if tall {
        // Beside the pointer, at its height where the trace under it leaves room, else moved up
        // or down to the nearest place clear of it: to the pointer's left, or to its right where
        // that is nearer its height or the left has no room on screen.
        let clear = |x: f32| {
            let ranges = trace_y(x, x + size.x);
            let free = |y: f32| {
                ranges
                    .iter()
                    .all(|&(a, b)| y > b + GAP || y + size.y < a - GAP)
            };
            let (lo, hi) = (
                row.top().max(visible.top()).max(plot.top()) + GAP,
                row.bottom().min(visible.bottom()).min(plot.bottom()) - GAP - size.y,
            );
            let at = (p.y - size.y / 2.0).clamp(lo, hi.max(lo));
            (0..)
                .map(|k| k as f32 * 2.0)
                .take_while(|d| at - d >= lo || at + d <= hi)
                .flat_map(|d| [at - d, at + d])
                .find(|&y| (lo..=hi).contains(&y) && free(y))
        };
        let (left, right) = (p.x - CURSOR - GAP - size.x, p.x + CURSOR + GAP);
        let room = |x: f32| {
            x >= plot.left().max(visible.left()) && x + size.x <= plot.right().min(visible.right())
        };
        let pick = [left, right]
            .into_iter()
            .filter(|&x| room(x))
            .filter_map(|x| clear(x).map(|y| (x, y)))
            .min_by(|a, b| {
                let off = |y: f32| (y + size.y / 2.0 - p.y).abs();
                off(a.1).total_cmp(&off(b.1))
            });
        if let Some((x, y)) = pick {
            return (keep(Rect::from_min_size(pos2(x, y), size)), false);
        }
    }
    let axis = layout.axis;
    let rows = || (layout.traces.iter().chain(&layout.lanes)).chain(&layout.held);
    let top = rows().map(|r| r.top()).fold(row.top(), f32::min);
    let bottom = rows().map(|r| r.bottom()).fold(row.bottom(), f32::max);
    let below = row.center().y <= (top + bottom) / 2.0;
    // Across, `w` wide, short of `right`.
    let across = |w: f32, right: f32| {
        if probed.mark.is_some() {
            return (probed.under - w / 2.0).clamp(plot.left(), (right - w).max(plot.left()));
        }
        let (lo, hi) = (plot.left().max(visible.left()), right.min(visible.right()));
        let (left, right) = (p.x - CURSOR - GAP - w, p.x + CURSOR + GAP);
        let sides = [left, right];
        (sides.into_iter())
            .find(|&x| x >= lo && x + w <= hi)
            .unwrap_or_else(|| sides[0].clamp(lo, (hi - w).max(lo)))
    };
    // Beside the row on the side toward the middle, or the other where only it is on screen.
    let beside = |size: Vec2| {
        let x = across(size.x, plot.right());
        let (b, a) = (row.bottom() + GAP, row.top() - GAP - size.y);
        // Nor over what the row of a digital channel being made has to press.
        let clear = |y: f32| !egui::Rangef::new(y, y + size.y).intersects(layout.made.y_range());
        let shown = |y: f32| y >= visible.top() && y + size.y <= visible.bottom();
        let fits = |y: f32| shown(y) && clear(y);
        let y = match (below, fits(b), fits(a)) {
            (true, true, _) | (false, true, false) => Some(b),
            (false, _, true) | (true, false, true) => Some(a),
            _ => None,
        };
        y.map(|y| Rect::from_min_size(pos2(x, y), size))
    };
    if layout.order.len() > 1
        || (row.top() - layout.rect.top()).max(layout.rect.bottom() - row.bottom()) >= size.y + GAP
    {
        if let Some(r) = beside(size) {
            return (keep(r), false);
        }
        let axis_shown = axis.top() >= visible.top() && axis.bottom() <= visible.bottom();
        if let Some(r) = beside(one).filter(|_| !axis_shown) {
            return (keep(r), true);
        }
    }
    let x = across(one.x, live.map_or(plot.right(), |l| l.left() - GAP));
    let r = Rect::from_min_size(pos2(x, axis.center().y - one.y / 2.0), one);
    (keep(r), true)
}

/// The reading's lines laid out: the first in `ink`, the rest in `ink_2`, the word of its `level`
/// set as wide as the wider of "high" and "low"; an overlaid row's, `swatched`, alike in ink. On one
/// line, joined, where `one`: an overlaid row's each its own, followed by a comma, so its swatch goes
/// before it.
pub(crate) fn lay_out(
    ui: &Ui,
    (lines, level): (&[String], Option<bool>),
    palette: &Palette,
    one: bool,
    swatched: bool,
) -> Vec<Arc<Galley>> {
    let font = palette.figures.clone();
    let width = |s: &str| text_width(ui.painter(), palette, s, &font);
    let job = |text: &str, level: Option<bool>, colour| {
        let mut job = LayoutJob::default();
        let format = TextFormat::simple(font.clone(), colour);
        let levels = [tr!("high"), tr!("low")];
        let word = level.map(|high| levels[usize::from(!high)]);
        let (word, rest) = match word.and_then(|word| text.strip_prefix(word)) {
            Some(rest) => (&text[..text.len() - rest.len()], rest),
            None => (text, ""),
        };
        let pad = match level {
            Some(_) => width(levels[0]).max(width(levels[1])) - width(word),
            None => 0.0,
        };
        job.append(word, 0.0, format.clone());
        if !rest.is_empty() || pad > 0.0 {
            job.append(rest, pad, format);
        }
        ui.fonts_mut(|f| f.layout_job(job))
    };
    // The level is the first line's alone.
    let at = |i: usize| level.filter(|_| i == 0);
    match (one, swatched) {
        (true, false) => vec![job(&lines.join(", "), level, palette.ink)],
        (true, true) => (lines.iter().enumerate())
            .map(|(i, l)| match i + 1 < lines.len() {
                true => job(&format!("{l}, "), at(i), palette.ink),
                false => job(l, at(i), palette.ink),
            })
            .collect(),
        (false, _) => (lines.iter().enumerate())
            .map(|(i, l)| {
                let ink = if i == 0 || swatched {
                    palette.ink
                } else {
                    palette.ink_2
                };
                job(l, at(i), ink)
            })
            .collect(),
    }
}

/// The reading's size, laid out as `galleys`, each after its swatch of `swatches` where it has
/// them, on one line where `one`; its padding about it.
pub(crate) fn size_of(galleys: &[Arc<Galley>], swatches: &[Swatch], one: bool) -> Vec2 {
    let lead = |i: usize| swatches.get(i).map_or(0.0, |(_, length)| length + KEY_GAP);
    let widths = (galleys.iter().enumerate()).map(|(i, g)| lead(i) + g.size().x);
    let heights = galleys.iter().map(|g| g.size().y);
    let (w, h) = match one && !swatches.is_empty() {
        true => (widths.sum(), heights.fold(0.0, f32::max)),
        false => (widths.fold(0.0, f32::max), heights.sum()),
    };
    vec2(w + 2.0 * PAD, h + 2.0 * PAD)
}

/// A reading laid out both ways it may show: its lines one under another, and on one line.
pub(crate) struct LaidOut {
    lines: Vec<Arc<Galley>>,
    one: Vec<Arc<Galley>>,
    /// Its row takes it inside (`tall`).
    pub tall: bool,
}

impl LaidOut {
    /// `probed`'s reading, with room for the word that one of `flags` has for its trace.
    pub(crate) fn of(ui: &Ui, probed: &Probed, flags: &[Flag<'_>], palette: &Palette) -> Self {
        let flag_word = Flag::of(flags, probed.reading.channel).and_then(|f| f.word);
        let (lines, level) = (&probed.reading.lines, probed.reading.level);
        let swatched = !probed.swatches.is_empty();
        let traces = probed.reading.traces.len();
        let tallest = tallest(ui, probed.row, traces, flag_word, palette);
        Self {
            lines: lay_out(ui, (lines, level), palette, false, swatched),
            one: lay_out(ui, (lines, level), palette, true, swatched),
            tall: tall(probed.rect, tallest),
        }
    }

    /// Paints it over the frame `f` that `probed` read at `p` (`place`), and gives it to AccessKit
    /// as a label. Its rect, before the clip.
    pub(crate) fn paint(
        self,
        ui: &Ui,
        id: egui::Id,
        probed: &Probed,
        p: Pos2,
        f: &Frame<'_>,
    ) -> Rect {
        // The ranges under a reading across [x0, x1] of the traces its row shows, as y spans.
        let read: Vec<&TraceRow<'_>> = match probed.row {
            Row::Trace(i) => f.layout.row_traces(i).map(|t| &f.traces[t]).collect(),
            Row::Lane(_) | Row::Held(_) | Row::Under(_) | Row::Made(_) => Vec::new(),
        };
        let trace_y = |x0: f32, x1: f32| -> Vec<(f32, f32)> {
            let (a, b) = (
                f.view.tick(x0).floor() as i64,
                f.view.tick(x1).ceil() as i64,
            );
            let mut ys = Vec::new();
            for (row, t) in read.iter().filter_map(|r| r.data.as_ref().map(|t| (r, t))) {
                ys.extend(
                    (t.ranges(&(a..b.max(a + 1))).into_iter())
                        .map(|(lo, hi)| (row.y_at(hi), row.y_at(lo))),
                );
            }
            ys
        };
        let (rect, one) = place(
            size_of(&self.lines, &probed.swatches, false),
            size_of(&self.one, &probed.swatches, true),
            probed,
            self.tall,
            p,
            f.layout,
            f.visible,
            f.live,
            trace_y,
        );
        let galleys = if one { self.one } else { self.lines };
        let said = (
            probed.name.as_str(),
            &probed.reading.lines[..],
            &probed.swatches[..],
        );
        paint(ui, id, said, galleys, one, rect, f.visible, f.palette);
        rect
    }
}

/// Paints a reading at `rect`, clipped to `clip`, over everything else, on the palette's `surface`
/// with a `hair` edge: `said`'s lines, laid out as `galleys`, each after its swatch where it has
/// one, on one line where `one`; and gives it to AccessKit as a label: `said`'s name, then its
/// lines.
#[expect(
    clippy::too_many_arguments,
    reason = "a reading, its lines laid out, where it goes and the palette"
)]
pub(crate) fn paint(
    ui: &Ui,
    id: egui::Id,
    (name, lines, swatches): (&str, &[String], &[Swatch]),
    galleys: Vec<Arc<Galley>>,
    one: bool,
    rect: Rect,
    clip: Rect,
    palette: &Palette,
) {
    let painter = ui.painter().with_clip_rect(clip);
    painter.rect(
        rect,
        3.0,
        palette.surface,
        Stroke::new(1.0, palette.hair),
        StrokeKind::Inside,
    );
    let mut at = rect.min + vec2(PAD, PAD);
    for (i, g) in galleys.into_iter().enumerate() {
        let size = g.size();
        let mut x = at.x;
        if let Some((pen, length)) = swatches.get(i) {
            swatch(&painter, pos2(x, at.y + size.y / 2.0), *length, pen);
            x += length + KEY_GAP;
        }
        painter.galley(pos2(x, at.y), g, palette.ink);
        match one && !swatches.is_empty() {
            true => at.x = x + size.x,
            false => at.y += size.y,
        }
    }
    let label = format!("{name}: {}", lines.join(", "));
    ui.interact(rect.intersect(clip), id.with("reading"), Sense::hover())
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, label.clone()));
}
