//! What differs between two recordings, from what `look` answers of each. `--json` writes it as it is
//! here, and `against_text` in words.

use std::ops::Range;

use escapement_tickwave_format::model::Ratio;
use serde::Serialize;

use super::answer::{Asked, BUSY, Channel, Counts, Digital, Does, Edge, Port, Unlike};
use crate::question::{Recorded, Span, Ticks, Unknown};
use crate::words::Values;

/// By how much something seen a few times has to change, of the larger.
pub const APART: f64 = 0.1;

/// One of each recording: of the one asked about, and of the one it's held against.
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Pair<T> {
    pub recording: T,
    pub against: T,
}

impl<T> Pair<T> {
    pub fn new(recording: T, against: T) -> Self {
        Self { recording, against }
    }

    pub fn as_ref(&self) -> Pair<&T> {
        Pair::new(&self.recording, &self.against)
    }

    pub fn map<U>(self, mut each: impl FnMut(T) -> U) -> Pair<U> {
        Pair::new(each(self.recording), each(self.against))
    }

    pub fn zip<U>(self, other: Pair<U>) -> Pair<(T, U)> {
        Pair::new(
            (self.recording, other.recording),
            (self.against, other.against),
        )
    }

    pub fn any(self, mut is: impl FnMut(T) -> bool) -> bool {
        is(self.recording) || is(self.against)
    }

    pub fn all(self, mut is: impl FnMut(T) -> bool) -> bool {
        is(self.recording) && is(self.against)
    }
}

impl<T> Pair<Option<T>> {
    pub fn both(self) -> Option<Pair<T>> {
        Some(Pair::new(self.recording?, self.against?))
    }
}

impl Pair<f64> {
    /// How far they are apart, of the larger.
    pub fn by(self) -> f64 {
        let most = self.recording.abs().max(self.against.abs());
        match most > 0.0 {
            true => self.off() / most,
            false => 0.0,
        }
    }

    pub fn off(self) -> f64 {
        (self.recording - self.against).abs()
    }

    pub fn most(self) -> f64 {
        self.recording.max(self.against)
    }
}

impl Pair<u64> {
    /// Whether they differ by more than one poll more or less, and by more than a tenth.
    pub fn differ(self) -> bool {
        self.recording.abs_diff(self.against) >= 2 && self.map(|n| n as f64).by() > APART
    }
}

#[derive(Debug, Serialize)]
pub struct Against {
    pub format: &'static str,
    pub tickwave: &'static str,
    pub command: &'static str,
    /// The one asked about. A name has its folder where both files are named alike.
    pub recording: Recorded,
    /// The one it's held against.
    pub against: Recorded,
    pub asked: Asked,
    /// The channels both have, of the ones asked for: what was compared.
    pub in_both: Vec<String>,
    /// The edge both have that lines them up. None where no edge will do: no times are compared then,
    /// nor how many bursts there are, nor how many edges a busy channel has.
    pub lined_up: Option<Event>,
    /// The stretch of each that was compared, in its own ticks.
    pub compared: Pair<Span>,
    /// The most telling first.
    pub differ: Vec<Compared>,
    /// What was measured in both and is too near to be a difference, the furthest apart first.
    pub alike: Vec<Compared>,
    pub not_compared: Vec<NotCompared>,
}

/// Something measured in both.
#[derive(Debug, Serialize)]
pub struct Compared {
    #[serde(flatten)]
    pub what: What,
    /// How far they are apart, of the larger. None where that is no number.
    pub by: Option<f64>,
    /// A stretch of each to see it in, the same once they're lined up.
    pub see: Option<Pair<Span>>,
}

/// An edge that both have, of a channel that was still before it.
#[derive(Clone, Debug, Serialize)]
pub struct Event {
    pub channel: String,
    /// Which of the channel's edges it is, from 1.
    pub edge: u64,
    pub edges: Pair<u64>,
    pub rises: bool,
    pub at: Pair<i64>,
    #[serde(skip)]
    pub source_tick: Pair<Ratio>,
}

/// What a channel does, where it does little or another number of things.
#[derive(Debug, Serialize)]
pub struct Edges {
    pub starts: Option<bool>,
    pub count: u64,
    /// The first twelve.
    pub first: Vec<Edge>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Lengths {
    /// The pulses that nearly all are, high and low alike.
    Pulses,
    HighPulses,
    LowPulses,
    /// What its pulses are whole multiples of.
    PulseUnit,
    /// The most of those that aren't as nearly all are, as where a clock waits: high and low alike.
    OtherPulses,
    OtherHighPulses,
    OtherLowPulses,
}

#[derive(Debug, Serialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum What {
    /// From one channel's edge to another's, negative where they come the other way round.
    Interval {
        from: Event,
        to: Event,
        lasts: Pair<Ticks>,
        /// An earlier edge that it keeps its distance from, which may be what it waits for.
        or_from: Option<Earlier>,
    },
    Edges {
        channel: String,
        edges: Pair<Edges>,
        #[serde(skip)]
        source_tick: Pair<Ratio>,
    },
    /// None where it doesn't read as this.
    Reading {
        decoder: &'static str,
        channels: Vec<Port>,
        read: Pair<Option<Counts>>,
    },
    Length {
        channel: String,
        of: Lengths,
        lasts: Pair<Ticks>,
        #[serde(skip)]
        source_tick: Pair<Ratio>,
    },
    Bursts(BurstsDiffer),
    Level {
        channel: String,
        level: Pair<Held>,
        #[serde(skip)]
        values: Pair<Values>,
    },
    AnalogBursts(AnalogBurstsDiffer),
    Lag {
        channel: String,
        leader: String,
        /// Whether after the leader's rises, or its falls.
        rises: bool,
        lag: Pair<Span>,
    },
    /// Whether nothing seems to drive it.
    PicksUp {
        channel: String,
        leader: String,
        picks_up: Pair<bool>,
    },
    /// Something unlike the rest of its channel in one of them only.
    Unlike {
        unlike: Pair<Option<Unlike>>,
    },
}

/// Only what differs is there.
#[derive(Debug, Serialize)]
pub struct BurstsDiffer {
    pub channel: String,
    pub count: Option<Pair<u64>>,
    /// How many edges most of them have.
    pub edges: Option<Pair<u64>>,
    /// From the shortest pause between two to the longest.
    pub apart: Option<Pair<[Ticks; 2]>>,
    #[serde(skip)]
    pub source_tick: Pair<Ratio>,
}

/// Only what differs is there.
#[derive(Debug, Serialize)]
pub struct AnalogBurstsDiffer {
    pub channel: String,
    /// The value they go over. None in one that never goes that high.
    pub over: Pair<Option<f64>>,
    pub count: Option<Pair<u64>>,
    /// The mean of most of them.
    pub mean: Option<Pair<f64>>,
    #[serde(skip)]
    pub values: Pair<Values>,
}

#[derive(Debug, Serialize)]
pub struct Earlier {
    pub from: Event,
    pub lasts: Pair<Ticks>,
}

/// A level a channel keeps to, or None and from where to where it goes, where it keeps to none near the
/// other's.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Held {
    pub kept: Option<Kept>,
    pub least: f64,
    pub most: f64,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Kept {
    pub median: f64,
    pub share: f64,
}

#[derive(Debug, Serialize)]
#[serde(tag = "why", rename_all = "snake_case")]
pub enum NotCompared {
    /// The channels only one of them has.
    OnlyInOne { channels: Pair<Vec<String>> },
    /// Digital in one and analog in the other, or in another unit.
    OtherKind { channel: String, kind: Pair<String> },
    /// Its edges come at other times, and nothing was said of it: other data would do that too.
    Data { channel: String, edges: Pair<u64> },
    /// Neither keeps to a level or has bursts.
    Samples { channel: String },
    /// What is said by a protocol that both read as, and what `tickwave decode -d` takes to read it.
    Said {
        decoder: &'static str,
        channels: Vec<Port>,
        recipe: Pair<String>,
    },
    /// Not known throughout.
    NotRecorded {
        channel: String,
        unknown: Pair<Unknown>,
    },
    /// No rule looks at it: it's worked out from others, or this version can't read it.
    NotLookedAt { channel: String },
    /// The protocols tried. `tickwave decoders` has more.
    OnlyProtocols { tried: Vec<&'static str> },
}

/// The two recordings on one axis. Times in seconds compare whatever each one's ticks are.
#[derive(Clone, Copy, Debug)]
pub struct Axis {
    /// How long a tick is, in seconds.
    second: Pair<f64>,
    pub length: Pair<i64>,
    /// One place in both.
    at: Option<Pair<i64>>,
}

impl Axis {
    pub fn new(timebase: Pair<Ratio>, length: Pair<i64>) -> Self {
        Self {
            second: timebase.map(|t| t.den() as f64 / t.num() as f64),
            length,
            at: None,
        }
    }

    pub fn lined_up(self, by: Option<&Event>) -> Self {
        let at = by.map(|e| e.at);
        Self { at, ..self }
    }

    /// Where `tick` of the one asked about is in the other.
    pub fn there(&self, tick: i64) -> Option<i64> {
        let at = self.at?;
        Some(shift(
            tick,
            at.recording,
            at.against,
            self.second.recording / self.second.against,
        ))
    }

    /// Where `tick` of the other is in the one asked about.
    pub fn here(&self, tick: i64) -> Option<i64> {
        let at = self.at?;
        Some(shift(
            tick,
            at.against,
            at.recording,
            self.second.against / self.second.recording,
        ))
    }

    /// What of `window`, or of all of it, the other has too, in each one's ticks. All of the other where
    /// they aren't lined up, and None where it has none of it.
    pub fn stretch(&self, window: Option<&Range<i64>>) -> Option<Pair<Span>> {
        let all = self.length.map(|length| [0, length]);
        let [from, to] = match window {
            Some(w) => [w.start.max(0), w.end.min(self.length.recording)],
            None => all.recording,
        };
        let (Some(begins), Some(ends)) = (self.here(0), self.here(self.length.against)) else {
            return Some(Pair::new([from, to], all.against));
        };
        let here = [from.max(begins), to.min(ends)];
        let there = here.map(|t| self.there(t).unwrap_or(0).clamp(0, self.length.against));
        (here[0] < here[1] && there[0] < there[1]).then_some(Pair::new(here, there))
    }

    pub fn seconds(&self, ticks: Pair<f64>) -> Pair<f64> {
        ticks.zip(self.second).map(|(ticks, second)| ticks * second)
    }

    /// Whether one of them goes on for long enough after the edge that lines them up, or began long enough
    /// before it, to have what the other has at `at`: for a tenth longer than that takes.
    pub fn reaches(&self, at: Pair<Option<i64>>) -> bool {
        let Some(by) = self.at else {
            return true;
        };
        let further =
            |t: i64, by: i64| t.saturating_add((t.saturating_sub(by) as f64 * APART) as i64);
        let has = |length: i64, t: Option<i64>| t.is_some_and(|t| (0..length).contains(&t));
        match (at.recording, at.against) {
            (Some(t), _) => has(self.length.against, self.there(further(t, by.recording))),
            (_, Some(t)) => has(self.length.recording, self.here(further(t, by.against))),
            _ => false,
        }
    }
}

fn shift(tick: i64, from: i64, to: i64, by: f64) -> i64 {
    match by == 1.0 {
        true => tick.saturating_sub(from).saturating_add(to),
        false => to.saturating_add((tick.saturating_sub(from) as f64 * by).round() as i64),
    }
}

/// The channels both have, in the order of the first.
pub fn common<'a>(of: Pair<&'a [Channel]>) -> Vec<(&'a str, Pair<&'a Channel>)> {
    let named = |c: &&'a Channel| of.against.iter().find(|o| o.name == c.name);
    let common = of.recording.iter();
    common
        .filter_map(|c| Some((&*c.name, Pair::new(c, named(&c)?))))
        .collect()
}

pub fn digital<'a>(of: Pair<&'a Channel>) -> Option<Pair<&'a Digital>> {
    let digital = |c: &'a Channel| match &c.does {
        Does::Digital(d) => Some(d),
        _ => None,
    };
    of.map(digital).both()
}

/// Whether all its edges are among the first.
pub fn few(d: &Digital) -> bool {
    d.first_edges.len() as u64 == d.edges
}

/// Whether something began at its first edge: the channel was still before it for longer than between any
/// two of its edges, or, where it has few, is so after its last. A poll or a blinking light that the
/// recording began in the middle of isn't.
pub fn begins(d: &Digital, length: i64) -> bool {
    let (Some(first), Some(last), Some(_)) = (d.first_edges.first(), d.last_edge, d.starts) else {
        return false;
    };
    let pause = d.bursts.as_ref().map_or(0.0, |b| b.pauses[1].0);
    let longest = (d.lengths.all.iter())
        .map(|c| c.most.0)
        .fold(pause, f64::max);
    first.at as f64 > longest || few(d) && (length - last) as f64 > longest
}

/// The edges that both have, of the channels that were still before them, the first first. Where a channel
/// has few, and as many in both, that is each of them, and else its first.
pub fn events(whole: Pair<&[Channel]>, length: Pair<i64>) -> Vec<Event> {
    let mut events = Vec::new();
    for (name, of) in common(whole) {
        let Some(d) = digital(of) else {
            continue;
        };
        let alike = d.recording.starts == d.against.starts;
        if !alike || !d.zip(length).all(|(d, length)| begins(d, length)) {
            continue;
        }
        let each = d.all(few) && d.recording.edges == d.against.edges;
        let count = if each {
            d.recording.first_edges.len()
        } else {
            1
        };
        events.extend((0..count).map(|k| Event {
            channel: name.to_owned(),
            edge: k as u64 + 1,
            edges: d.map(|d| d.edges),
            rises: d.recording.first_edges[k].rises,
            at: d.map(|d| d.first_edges[k].at),
            source_tick: d.map(|d| d.source_tick),
        }));
    }
    events.sort_by_key(|e| e.at.recording);
    events
}

/// The earliest edge that both have of a channel that was still before it. A channel with few edges, and
/// more of them in one, may have another first edge there.
pub fn line_up(whole: Pair<&[Channel]>, length: Pair<i64>) -> Option<Event> {
    let events = events(whole, length);
    let mut sure = events.into_iter().filter(|e| {
        let edges = e.edges;
        edges.recording == edges.against || edges.all(|n| n >= BUSY)
    });
    sure.next()
}
