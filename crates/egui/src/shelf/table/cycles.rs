//! What a wire does over a stretch of time: its edges, and its periods from rise to rise or from
//! fall to fall, with where the shortest and the longest of them are.
//!
//! The edges are read a part of the stretch at a time, so that no more of them are held at once
//! than a part has.

use std::ops::Range;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::readouts::{
    DISTINCT_AT_MOST, PeriodCounter, PeriodStats, SourceEdges,
};
use escapement_tickwave_view::spans::ChannelPlace;
use escapement_tickwave_view::{Error, Recording};

/// The most edges a part holds.
const PART: u64 = 1 << 20;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Between {
    pub edges: u64,
    /// The gaps that meet the stretch, over which neither its edges nor its periods are whole.
    pub gaps: usize,
    /// The level it stays at, where it has no edge and is known all through.
    pub stays: Option<bool>,
    /// How many of the edges are ones a period starts at.
    pub starts: u64,
    /// None where fewer than two such edges have no gap between them.
    pub periods: Option<PeriodStats>,
    /// Where on the axis the first of the shortest and of the longest periods are.
    pub shortest: Option<Range<i64>>,
    pub longest: Option<Range<i64>>,
    /// How many of the recording's ticks one of the wire's source's lasts.
    pub m: Ratio,
}

/// What wire `channel` does over `span`, its periods from fall to fall where `falls`. A period that
/// ends on the span's end counts, though the edge there is none of its edges.
pub(super) fn between(
    recording: &Recording,
    channel: usize,
    span: &Range<i64>,
    falls: bool,
    cancel: &AtomicBool,
) -> Result<Between, Error> {
    in_parts(recording, channel, span, falls, (PART, cancel))
}

/// `between`, read in parts of `most` edges at most.
fn in_parts(
    recording: &Recording,
    channel: usize,
    span: &Range<i64>,
    falls: bool,
    (most, cancel): (u64, &AtomicBool),
) -> Result<Between, Error> {
    let map = recording.mapping(channel)?;
    let ChannelPlace::Digital {
        start, end, gaps, ..
    } = recording.known(channel)?
    else {
        return Err(Error::NoChannel(channel));
    };
    let from = gaps.partition_point(|g| g.to <= span.start);
    let gaps = gaps[from..].partition_point(|g| g.from < span.end);
    let known = span.start >= start && span.end <= end;
    let edges = Edges::read(recording, (channel, span), (most, cancel))?;
    let mut counter = PeriodCounter::new(false, DISTINCT_AT_MOST);
    let mut starts = Starts::default();
    let (mut count, mut first) = (0, None);
    edges.walk(|of| match of {
        Of::Level(level) => {
            first.get_or_insert(level);
            counter.gap(level != falls);
            starts.from(level != falls);
        }
        Of::Edge(tick, counts) => {
            count += u64::from(counts);
            counter.edge(tick);
            starts.edge(tick, counts);
        }
    })?;
    if counter.fences() {
        edges.walk(|of| match of {
            Of::Level(level) => counter.gap(level != falls),
            Of::Edge(tick, _) => counter.again(tick),
        })?;
    }
    let place = |(lasts, at): (i64, i64)| map.axis_saturating(at)..map.axis_saturating(at + lasts);
    let still = count == 0 && gaps == 0 && known;
    Ok(Between {
        edges: count,
        gaps,
        stays: first.filter(|_| still),
        starts: starts.count,
        periods: counter.stats(),
        shortest: starts.shortest.map(place),
        longest: starts.longest.map(place),
        m: map.m(),
    })
}

/// What `Edges::walk` comes by.
enum Of {
    /// From here on the level is this, and nothing is known of what was before.
    Level(bool),
    /// An edge at this tick of the source's, and whether it is in the span or on its end.
    Edge(i64, bool),
}

/// A wire's edges over a span and on its end.
struct Edges<'r> {
    recording: &'r Recording,
    channel: usize,
    cancel: &'r AtomicBool,
    parts: Vec<Range<i64>>,
    /// The one part, where there is one: what is walked twice is then read once.
    held: Option<SourceEdges>,
    closing: SourceEdges,
}

impl<'r> Edges<'r> {
    fn read(
        recording: &'r Recording,
        (channel, span): (usize, &Range<i64>),
        (most, cancel): (u64, &'r AtomicBool),
    ) -> Result<Self, Error> {
        let mut parts = Vec::new();
        cut(recording, (channel, most), span, cancel, &mut parts)?;
        let read = |part: Range<i64>| recording.source_edges(channel, part, cancel);
        let held = match &parts[..] {
            [part] => Some(read(part.clone())?),
            _ => None,
        };
        Ok(Self {
            closing: read(span.end..span.end.saturating_add(1))?,
            recording,
            channel,
            cancel,
            parts,
            held,
        })
    }

    fn walk(&self, mut take: impl FnMut(Of)) -> Result<(), Error> {
        let mut level = Some(());
        let mut part = |part: &SourceEdges, counts| {
            if level.take().is_some() {
                take(Of::Level(part.level));
            }
            let mut ends = part.gap_ends.iter().peekable();
            for &tick in &part.ticks {
                while let Some((_, level)) = ends.next_if(|(end, _)| *end <= tick) {
                    take(Of::Level(*level));
                }
                take(Of::Edge(tick, counts));
            }
            ends.for_each(|(_, level)| take(Of::Level(*level)));
        };
        match &self.held {
            Some(held) => part(held, true),
            None => {
                for of in &self.parts {
                    let of = of.clone();
                    part(
                        &(self.recording).source_edges(self.channel, of, self.cancel)?,
                        true,
                    );
                }
            }
        }
        part(&self.closing, false);
        Ok(())
    }
}

/// Cuts `span` into parts of `most` edges at most, in order, unless they lie on one tick.
fn cut(
    recording: &Recording,
    (channel, most): (usize, u64),
    span: &Range<i64>,
    cancel: &AtomicBool,
    parts: &mut Vec<Range<i64>>,
) -> Result<(), Error> {
    if span.is_empty() {
        return Ok(());
    }
    let (start, end) = (span.start, span.end);
    let edges = recording.edge_count(channel, start, end, cancel)?;
    if edges <= most || end - start == 1 {
        parts.push(span.clone());
        return Ok(());
    }
    let middle = start + (end - start) / 2;
    cut(recording, (channel, most), &(start..middle), cancel, parts)?;
    cut(recording, (channel, most), &(middle..end), cancel, parts)
}

/// The edges a period starts at, how many of them count, and the first of the shortest and of the
/// longest periods between two of them, each how long it is and where it starts. `PeriodCounter`
/// says how long those are, but not where.
#[derive(Default)]
struct Starts {
    /// The next edge is one a period starts at.
    next: bool,
    last: Option<i64>,
    count: u64,
    shortest: Option<(i64, i64)>,
    longest: Option<(i64, i64)>,
}

impl Starts {
    /// The level is `level` from here, and nothing is known of what was before.
    fn from(&mut self, level: bool) {
        (self.next, self.last) = (!level, None);
    }

    fn edge(&mut self, tick: i64, counts: bool) {
        if self.next {
            if let Some(last) = self.last {
                let lasts = tick - last;
                if self.shortest.is_none_or(|(least, _)| lasts < least) {
                    self.shortest = Some((lasts, last));
                }
                if self.longest.is_none_or(|(most, _)| lasts > most) {
                    self.longest = Some((lasts, last));
                }
            }
            self.last = Some(tick);
            self.count += u64::from(counts);
        }
        self.next = !self.next;
    }
}

#[cfg(test)]
mod tests;
