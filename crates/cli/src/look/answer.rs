//! What `look` answers, as `--json` writes it. `text` is made from this and nothing else, so it says
//! nothing that isn't here.
//!
//! Places are ticks of the recording, and lengths are in its ticks too, though a source with ticks of its
//! own may make one no whole number.

use std::ops::Range;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_format::header::Header;
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_look::{self as rules, Beside};
use escapement_tickwave_view::spans::ChannelPlace;
use escapement_tickwave_view::{ChannelKind, Error, Recording};
use serde::{Serialize, Serializer};

use super::words::{Values, roundest};

/// A channel has to have so many edges before its keeping step with another, or its reading as a
/// protocol, would say anything.
pub const BUSY: u64 = 20;

/// A number of the recording's ticks, written as a whole number where it is one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ticks(pub f64);

impl Serialize for Ticks {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            t if t.fract() == 0.0 && t.abs() < 2f64.powi(53) => s.serialize_i64(t as i64),
            t => s.serialize_f64(t),
        }
    }
}

/// From one tick to another.
pub type Span = [i64; 2];

fn span(r: &Range<i64>) -> Span {
    [r.start, r.end]
}

#[derive(Debug, Serialize)]
pub struct Answer {
    pub format: &'static str,
    /// The version that wrote it. What `look` finds, and the names it has for that, may change with it.
    pub tickwave: &'static str,
    pub command: &'static str,
    pub recording: Recorded,
    pub asked: Asked,
    pub channels: Vec<Channel>,
    pub follows: Vec<Follows>,
    pub unlike: Vec<Unlike>,
    pub reads_as: Vec<Reading>,
    pub not_looked_at: Vec<NotLooked>,
}

#[derive(Debug, Serialize)]
pub struct Recorded {
    pub name: String,
    pub content_id: Option<String>,
    pub ticks_per_second: [u64; 2],
    pub length: i64,
}

#[derive(Debug, Serialize)]
pub struct Asked {
    /// Empty for every channel.
    pub channels: Vec<String>,
    pub span: Span,
}

#[derive(Debug, Serialize)]
pub struct Channel {
    pub name: String,
    /// From where to where it was recorded, of the span asked for. None where that has none of it, or
    /// where the channel has no data of its own.
    pub known: Option<Span>,
    pub unknown: Unknown,
    #[serde(flatten)]
    pub does: Does,
}

/// Where a channel isn't known, in the span asked for: samples lost, and before it begins or after it ends.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Unknown {
    /// How many such stretches there are.
    pub count: u64,
    /// How long they are together.
    pub ticks: i64,
    /// How many samples the capture says were lost. It may not say.
    pub samples: u64,
    /// The first twelve.
    pub first: Vec<Span>,
}

impl From<&rules::Unseen> for Unknown {
    fn from(u: &rules::Unseen) -> Self {
        Self {
            count: u.count,
            ticks: u.ticks,
            samples: u.samples,
            first: u.first.iter().map(span).collect(),
        }
    }
}

/// From where to where a channel was recorded, of `within`. None where that has none of it.
pub fn known(place: &ChannelPlace, within: &Range<i64>) -> Option<Span> {
    let known = [place.start().max(within.start), place.end().min(within.end)];
    (known[0] < known[1]).then_some(known)
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Does {
    Digital(Digital),
    Analog(Analog),
    /// Worked out from others.
    Derived {
        from: Vec<String>,
    },
    /// This version can't read it.
    Unavailable,
}

#[derive(Debug, Serialize)]
pub struct Digital {
    /// How far apart two edges are at least: one tick of its source.
    pub step: Ticks,
    #[serde(skip)]
    pub source_tick: Ratio,
    pub starts: Option<bool>,
    pub edges: u64,
    /// The first twelve.
    pub first_edges: Vec<Edge>,
    pub last_edge: Option<i64>,
    /// The share of the time its level is known for that it's high.
    pub high_share: Option<f64>,
    pub lengths: Lengths,
    pub pulse_unit: Option<PulseUnit>,
    pub bursts: Option<Bursts>,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Edge {
    pub at: i64,
    pub rises: bool,
}

/// How long its pulses last, the shortest first.
#[derive(Debug, Serialize)]
pub struct Lengths {
    pub all: Vec<Class>,
    pub high: Vec<Class>,
    pub low: Vec<Class>,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Class {
    pub count: u64,
    pub least: Ticks,
    pub most: Ticks,
    /// Within 1/64 where `least` and `most` differ.
    pub median: Ticks,
    /// How long they last together.
    pub total: Ticks,
    /// Where the first one begins.
    pub first: i64,
}

/// What its pulses are whole multiples of.
#[derive(Debug, Serialize)]
pub struct PulseUnit {
    pub ticks: Ticks,
    /// How many pulses shorter than twelve units there are, and how many of them are no multiple.
    pub pulses: u64,
    pub odd: u64,
}

#[derive(Debug, Serialize)]
pub struct Bursts {
    pub count: u64,
    /// The shortest pause between two, and the longest.
    pub pauses: [Ticks; 2],
    /// Each kind, in the order of their first ones.
    pub kinds: Vec<Burst>,
    /// How many are of none of these kinds.
    pub others: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Burst {
    pub count: u64,
    /// The first of them.
    pub first: Span,
    pub edges: u64,
    pub length: Ticks,
    /// Whether a pause was seen on each side. If not, it may be part of a longer one.
    pub whole: bool,
    /// Those that take the most time first, twelve at most.
    pub lengths: Vec<Class>,
}

#[derive(Debug, Serialize)]
pub struct Analog {
    #[serde(skip)]
    pub values: Values,
    pub unit: String,
    pub samples: u64,
    pub least: Option<f64>,
    pub most: Option<f64>,
    pub mean: Option<f64>,
    pub levels: Vec<Level>,
    pub bursts: Option<AnalogBursts>,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Level {
    pub median: f64,
    pub least: f64,
    pub most: f64,
    /// The share of the samples at it.
    pub share: f64,
    /// The share of the sum of the samples it makes up, where none is below zero.
    pub of_sum: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct AnalogBursts {
    /// The value they go over.
    pub over: f64,
    pub count: u64,
    pub kinds: Vec<AnalogBurst>,
    pub others: u64,
    pub between: Vec<Between>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AnalogBurst {
    pub count: u64,
    pub first: Span,
    pub samples: u64,
    pub mean: f64,
    pub whole: bool,
}

/// The level between bursts, from a place on, and how many times in a row it comes back to it.
#[derive(Debug, Serialize)]
pub struct Between {
    pub level: f64,
    pub from: i64,
    pub count: u64,
}

#[derive(Debug, Serialize)]
pub struct Follows {
    pub channel: String,
    pub leader: String,
    pub after: Vec<After>,
    /// Where nothing seems to drive it.
    pub picks_up: Option<PicksUp>,
}

#[derive(Debug, Serialize)]
pub struct PicksUp {
    /// The level it's at between its pulses.
    pub rests: bool,
    /// How long they last, all but the shortest and the longest hundredth.
    pub pulses: [Ticks; 2],
}

#[derive(Debug, Serialize)]
pub struct After {
    /// Whether they come after the leader's rises, or its falls.
    pub rises: bool,
    pub share: f64,
    pub lag: Span,
}

/// Something unlike the rest of its channel, and whose edges it lies beside.
#[derive(Clone, Debug, Serialize)]
pub struct Unlike {
    pub channel: String,
    #[serde(flatten)]
    pub what: Odd,
    pub beside: Vec<Near>,
    /// The channels whose edges come no nearer to it than chance would have them.
    pub no_nearer: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum Odd {
    /// Pulses that are no whole multiple of the unit the rest are.
    Pulses {
        pulse_unit: Ticks,
        pulses: u64,
        places: u64,
        /// The first 1,024 places.
        at: Vec<i64>,
    },
    /// An edge that was probably not on the wire, by a guess.
    ExtraEdge {
        /// 256 at most.
        count: u64,
        first: Vec<Extra>,
    },
    /// Bursts unlike the kind that nearly all are of.
    Bursts {
        /// How many bursts were seen whole, and how many of them are alike.
        of: u64,
        alike: u64,
        /// The first of each other kind.
        at: Vec<Span>,
    },
}

#[derive(Clone, Debug, Serialize)]
pub struct Extra {
    pub at: i64,
    /// How long the shorter part is of the half-period it splits.
    pub short: Ticks,
    /// The clock reads upside down until here.
    pub until: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Near {
    pub channel: String,
    /// So many `of` the places lie `within` so many ticks of an edge.
    pub near: u64,
    pub of: u64,
    pub within: i64,
    /// How far after the edge at the median, negative before it.
    pub median: i64,
    /// How many edges the channel has in all.
    pub edges: u64,
}

/// A protocol a decoder reads on some channels.
#[derive(Debug, Serialize)]
pub struct Reading {
    pub decoder: &'static str,
    pub channels: Vec<Port>,
    /// What it read without an error, and where. The first is what shows the protocol.
    pub read: Vec<Stretch>,
    /// Where it was tried and doesn't read as this.
    pub not_so: Vec<Span>,
    /// The rate by the line's own lengths, where the decoder takes one, to four figures.
    pub measured_rate: Option<f64>,
    /// What `tickwave decode -d` takes.
    pub recipe: String,
    /// Others that read it equally well.
    pub or_recipes: Vec<String>,
}

/// A channel, and what the decoder takes it as.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Port {
    pub port: &'static str,
    pub channel: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Stretch {
    pub span: Span,
    #[serde(flatten)]
    pub counts: Counts,
}

/// How many of each there are, of those the protocol has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Counts {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frames: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transfers: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    /// Of SWD's transfers, and of I2C's addresses.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unanswered: Option<u64>,
    /// Transfers answered WAIT, and FAULT.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waits: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub faults: Option<u64>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "why", rename_all = "snake_case")]
pub enum NotLooked {
    /// This version can't read the channel.
    CannotRead {
        channel: String,
        reason: Option<String>,
    },
    /// No rule looks at a channel that is worked out from others.
    WorkedOut { channel: String },
    /// Whether `channels` follow a clock that never pauses can't be told.
    ClockNeverPauses {
        clock: String,
        channels: Vec<String>,
        /// A place to see them at.
        see: Span,
    },
    /// The channels past the busiest ones, on which no protocol was tried.
    TooMany { channels: Vec<String> },
    /// The protocols tried. `tickwave decoders` has more.
    OnlyProtocols { tried: Vec<&'static str> },
}

/// Turns what the rules say of a recording into the answer's words, channel by channel.
pub struct Teller<'a> {
    pub rec: &'a Recording,
    pub header: &'a Header,
    pub told: &'a rules::Look,
}

impl Teller<'_> {
    pub fn name(&self, c: usize) -> String {
        self.rec.channels()[c].name.clone()
    }

    fn names(&self, channels: impl IntoIterator<Item = usize>) -> Vec<String> {
        channels.into_iter().map(|c| self.name(c)).collect()
    }

    /// How many of the recording's ticks one of a channel's source is.
    pub fn step(&self, c: usize) -> Ratio {
        self.rec.mapping(c).map_or(Ratio::ONE, |map| map.m())
    }

    pub fn digital(&self, c: usize) -> Option<&rules::Digital> {
        match &self.told.channels[c] {
            rules::Channel::Digital(d) => Some(d),
            _ => None,
        }
    }

    pub fn edges(&self, c: usize) -> u64 {
        self.digital(c).map_or(0, |d| d.edges.count)
    }

    pub fn channel(&self, c: usize, within: &Range<i64>) -> Channel {
        let info = &self.rec.channels()[c];
        let unseen = match &self.told.channels[c] {
            rules::Channel::Digital(d) => Some(&d.unseen),
            rules::Channel::Analog(a) => Some(&a.unseen),
            rules::Channel::Untold => None,
        };
        let known = unseen.and_then(|_| known(&self.rec.known(c).ok()?, within));
        let does = match &self.told.channels[c] {
            rules::Channel::Digital(d) => Does::Digital(digital(d, self.step(c))),
            rules::Channel::Analog(a) => Does::Analog(analog(
                a,
                Values {
                    unit: info.unit.clone(),
                    step: info.resolution.map(|r| r.step()),
                    significant: info.significant.map(u32::from),
                },
            )),
            rules::Channel::Untold => match &info.kind {
                ChannelKind::Derived { operands } => Does::Derived {
                    from: match operands {
                        (a, b) if a == b => vec![self.name(*a)],
                        (a, b) => self.names([*a, *b]),
                    },
                },
                _ => Does::Unavailable,
            },
        };
        Channel {
            name: info.name.clone(),
            known,
            unknown: unseen.map(Unknown::from).unwrap_or_default(),
            does,
        }
    }

    pub fn follows(&self, f: &rules::Follows) -> Follows {
        let m = factor(self.step(f.channel));
        Follows {
            channel: self.name(f.channel),
            leader: self.name(f.leader),
            after: (f.after.iter())
                .map(|a| After {
                    rises: a.rises,
                    share: a.share,
                    lag: [a.lag.0, a.lag.1],
                })
                .collect(),
            picks_up: f.picks_up.map(|(a, b)| PicksUp {
                rests: (self.digital(f.channel)).is_some_and(|d| d.edges.time[1] > d.edges.time[0]),
                pulses: [Ticks(a * m), Ticks(b * m)],
            }),
        }
    }

    /// Whether one of two channels follows the other. Their edges then lie beside each other anyway.
    pub fn tied(&self, a: usize, b: usize) -> bool {
        (self.told.follows.iter())
            .any(|f| [(f.channel, f.leader), (f.leader, f.channel)].contains(&(a, b)))
    }

    /// Everything unlike the rest, with whose edges it lies beside.
    pub fn unlike(&self, span: &Range<i64>, cancel: &AtomicBool) -> Result<Vec<Unlike>, Error> {
        let mut found: Vec<(usize, Odd, Vec<i64>)> = Vec::new();
        for (c, told) in self.told.channels.iter().enumerate() {
            let odd = match told {
                rules::Channel::Digital(d) => self.odd_of(c, d),
                rules::Channel::Analog(a) => odd_analog_bursts(a).into_iter().collect(),
                rules::Channel::Untold => Vec::new(),
            };
            found.extend(odd.into_iter().map(|(odd, places)| (c, odd, places)));
        }
        if found.is_empty() {
            return Ok(Vec::new());
        }
        let sets: Vec<Vec<i64>> = found.iter().map(|f| f.2.clone()).collect();
        let beside = rules::beside(self.rec, &sets, span, cancel)?;
        let unlike = found.into_iter().zip(beside).map(|((c, what, _), beside)| {
            let (mut near, mut no_nearer) = (Vec::new(), Vec::new());
            for (other, how) in beside {
                if other == c || self.tied(c, other) {
                    continue;
                }
                match how {
                    Beside::Chance => no_nearer.push(self.name(other)),
                    Beside::Edges {
                        near: some,
                        of,
                        within,
                        median,
                        ..
                    } => near.push(Near {
                        channel: self.name(other),
                        near: some,
                        of,
                        within,
                        median,
                        edges: self.edges(other),
                    }),
                }
            }
            Unlike {
                channel: self.name(c),
                what,
                beside: near,
                no_nearer,
            }
        });
        Ok(unlike.collect())
    }

    fn odd_of(&self, c: usize, d: &rules::Digital) -> Vec<(Odd, Vec<i64>)> {
        let m = factor(self.step(c));
        let mut odd = Vec::new();
        // A follower's edges come when its leader's do, whatever unit they seem to have.
        let follows = self.told.follows.iter().any(|f| f.channel == c);
        if let Some(unit) = d.unit.as_ref().filter(|u| u.odd > 0 && !follows) {
            let what = Odd::Pulses {
                pulse_unit: Ticks(unit.ticks * m),
                pulses: unit.odd,
                places: unit.places,
                at: unit.at.clone(),
            };
            odd.push((what, unit.at.clone()));
        }
        if !d.extra_edges.is_empty() {
            let extra = |e: &rules::ExtraEdge| Extra {
                at: e.at,
                short: Ticks(e.short as f64 * m),
                until: e.until,
            };
            let what = Odd::ExtraEdge {
                count: d.extra_edges.len() as u64,
                first: d.extra_edges.iter().map(extra).collect(),
            };
            odd.push((what, d.extra_edges.iter().map(|e| e.at).collect()));
        }
        if let Some(b) = &d.stretches {
            let kinds = b.kinds.iter().map(|k| (k.count, k.whole, &k.first));
            odd.extend(odd_bursts(b.others, kinds));
        }
        odd
    }

    /// Why no rule looked at channel `c`, where none did.
    pub fn untold(&self, c: usize) -> Option<NotLooked> {
        let rules::Channel::Untold = self.told.channels[c] else {
            return None;
        };
        let channel = self.name(c);
        let info = &self.rec.channels()[c];
        Some(match &info.kind {
            ChannelKind::Derived { .. } => NotLooked::WorkedOut { channel },
            _ => NotLooked::CannotRead {
                channel,
                reason: info.unavailable.clone(),
            },
        })
    }

    /// The clocks that never pause, each with the busy channels that may follow it: a follower shows by
    /// beginning anew with its leader after a pause.
    pub fn steady_clocks(&self, within: &Range<i64>) -> Vec<NotLooked> {
        let count = self.told.channels.len();
        let alone = |c: usize| !self.told.follows.iter().any(|f| f.channel == c);
        let clocks = (0..count).filter(|&c| {
            self.digital(c)
                .is_some_and(|d| d.stretches.is_none() && steady(d))
        });
        clocks
            .filter_map(|c| {
                let edges = self.edges(c);
                let others: Vec<usize> = (0..count)
                    .filter(|&o| o != c && !self.tied(o, c) && alone(o))
                    .filter(|&o| (BUSY..=edges).contains(&self.edges(o)))
                    // Of two clocks as fast, one is enough.
                    .filter(|&o| self.edges(o) < edges || o > c)
                    .collect();
                let at = self.digital(*others.first()?)?.edges.first.first()?.0;
                let d = self.digital(c)?;
                let half = d.all.iter().max_by_key(|l| l.count)?.median * factor(self.step(c));
                let by = (half * 20.0).max(2.0) as i64;
                let least = at.saturating_sub(by).max(within.start);
                let most = at.saturating_add(by).min(within.end);
                Some(NotLooked::ClockNeverPauses {
                    clock: self.name(c),
                    channels: self.names(others),
                    see: [
                        roundest(least, at.saturating_sub(by / 2).max(least)),
                        roundest(at.saturating_add(by / 2).min(most), most),
                    ],
                })
            })
            .collect()
    }
}

/// Whether a channel is a clock: nine in ten of its pulses, high or low, last as long.
fn steady(d: &rules::Digital) -> bool {
    let regular = |classes: &[rules::Class]| {
        let count: u64 = classes.iter().map(|c| c.count).sum();
        let most = classes.iter().map(|c| c.count).max().unwrap_or(0);
        10 * most >= 9 * count
    };
    d.edges.count >= BUSY && regular(&d.high) && regular(&d.low)
}

pub fn factor(step: Ratio) -> f64 {
    step.num() as f64 / step.den() as f64
}

fn class(c: &rules::Class, m: f64) -> Class {
    Class {
        count: c.count,
        least: Ticks(c.least as f64 * m),
        most: Ticks(c.most as f64 * m),
        median: Ticks(c.median.round() * m),
        total: Ticks(c.total as f64 * m),
        first: c.first,
    }
}

fn digital(d: &rules::Digital, step: Ratio) -> Digital {
    let m = factor(step);
    let classes = |of: &[rules::Class]| of.iter().map(|c| class(c, m)).collect::<Vec<_>>();
    let [low, high] = d.edges.time.map(|t| t as f64);
    Digital {
        step: Ticks(m),
        source_tick: step,
        starts: d.edges.starts,
        edges: d.edges.count,
        first_edges: (d.edges.first.iter())
            .map(|&(at, rises)| Edge { at, rises })
            .collect(),
        last_edge: d.edges.last,
        high_share: (low + high > 0.0).then_some(high / (low + high)),
        lengths: Lengths {
            all: classes(&d.all),
            high: classes(&d.high),
            low: classes(&d.low),
        },
        pulse_unit: d.unit.as_ref().map(|u| PulseUnit {
            ticks: Ticks(u.ticks * m),
            pulses: u.pulses,
            odd: u.odd,
        }),
        bursts: d.stretches.as_ref().map(|s| Bursts {
            count: s.count,
            pauses: [Ticks(s.pauses.0 as f64 * m), Ticks(s.pauses.1 as f64 * m)],
            kinds: (s.kinds.iter())
                .map(|k| Burst {
                    count: k.count,
                    first: span(&k.first),
                    edges: k.edges,
                    length: Ticks(k.length as f64 * m),
                    whole: k.whole,
                    lengths: classes(&k.classes),
                })
                .collect(),
            others: s.others,
        }),
    }
}

fn analog(a: &rules::Analog, values: Values) -> Analog {
    let share = |samples: u64| samples as f64 / a.samples.max(1) as f64;
    Analog {
        unit: values.unit.clone(),
        values,
        samples: a.samples,
        least: a.range.map(|r| r.0),
        most: a.range.map(|r| r.1),
        mean: a.range.map(|r| r.2),
        levels: (a.kept.iter())
            .map(|l| Level {
                median: l.median,
                least: l.least,
                most: l.most,
                share: share(l.samples),
                of_sum: l.of_sum,
            })
            .collect(),
        bursts: a.bursts.as_ref().map(|b| AnalogBursts {
            over: b.over,
            count: b.count,
            kinds: (b.kinds.iter())
                .map(|k| AnalogBurst {
                    count: k.count,
                    first: span(&k.first),
                    samples: k.samples,
                    mean: k.mean,
                    whole: k.whole,
                })
                .collect(),
            others: b.others,
            between: (b.between.iter())
                .map(|x| Between {
                    level: x.level,
                    from: x.from,
                    count: x.count,
                })
                .collect(),
        }),
    }
}

/// The bursts unlike the rest, where nine in ten of ten or more are of one kind. Each kind is its count,
/// whether each was seen whole, and its first; `others` are of none.
fn odd_bursts<'a>(
    others: u64,
    kinds: impl Iterator<Item = (u64, bool, &'a Range<i64>)>,
) -> Option<(Odd, Vec<i64>)> {
    let whole: Vec<_> = kinds.filter(|k| k.1).collect();
    let of: u64 = whole.iter().map(|k| k.0).sum();
    let alike = whole.iter().map(|k| k.0).max()?;
    let told = others == 0 && of >= 10 && 10 * alike >= 9 * of && alike < of;
    told.then(|| {
        let at: Vec<Span> = (whole.iter().filter(|k| k.0 < alike))
            .map(|k| span(k.2))
            .collect();
        let places = at.iter().map(|s| s[0]).collect();
        (Odd::Bursts { of, alike, at }, places)
    })
}

fn odd_analog_bursts(a: &rules::Analog) -> Option<(Odd, Vec<i64>)> {
    let b = a.bursts.as_ref()?;
    let kinds = b.kinds.iter().map(|k| (k.count, k.whole, &k.first));
    odd_bursts(b.others, kinds)
}
