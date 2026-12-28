//! Which channel follows which: one's edges come so long after another's, nearly all of them. And a
//! channel that nothing drives, whose short pulses come beside another's edges.
//!
//! Channels that share a clock keep step whether or not they have to do with each other: a UART's bits
//! with a PWM beside it, say. What tells is the leader's own rhythm. After each pause it begins anew, and
//! a follower's edges with it. So nothing is said of what follows a clock that never pauses.

use crate::beside::{SURE, Walk, chance, surprise};
use crate::lengths::{Lengths, quantile};
use crate::pieces::Piece;

/// How many edges are picked of each channel, at most, and of all channels together.
const PICKED: usize = 4096;
const PICKED_IN_ALL: usize = 65_536;
/// How many edges it takes to tell.
const FEWEST: usize = 20;
/// The share of a follower's edges that come after its leader's.
const NEARLY_ALL: f64 = 0.85;

/// The edges of a follower that come after its leader's rises, or after its falls, about as long.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct After {
    pub rises: bool,
    /// How many of the follower's edges do, of 1. Where it has more than 4,096, or a share of 65,536 for
    /// each channel, so many are picked evenly.
    pub share: f64,
    /// The least and the most they come after, in the recording's ticks.
    pub lag: (i64, i64),
}

/// A channel whose edges come after another's. Channels are indices into the recording's.
#[derive(Clone, Debug, PartialEq)]
pub struct Follows {
    pub channel: usize,
    pub leader: usize,
    /// One or two, the commonest first: a line that a host and a target drive in turn may have a lag of
    /// each.
    pub after: Vec<After>,
    /// Where nothing seems to drive the channel and it only picks the leader up: the lengths of its
    /// pulses in its source's ticks, all but the shortest and the longest hundredth. The rest is then
    /// about the edges that begin its pulses.
    pub picks_up: Option<(f64, f64)>,
}

/// An edge picked of a channel's.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Picked {
    at: i64,
    channel: usize,
    /// The level it begins.
    level: bool,
}

impl Picked {
    pub fn at(&self) -> i64 {
        self.at
    }
}

/// Picks some of the edges it's given, spread evenly over them.
struct Picker {
    seen: u64,
    /// An edge is picked if its number, scattered over the u64s, is no more than this.
    under: u64,
    picked: Vec<(u64, Picked)>,
}

impl Picker {
    fn new() -> Self {
        Self {
            seen: 0,
            under: u64::MAX,
            picked: Vec::new(),
        }
    }

    #[inline]
    fn add(&mut self, edge: Picked, most: usize) {
        // The multiples of 2^64 over the golden ratio fall evenly, whatever period the edges have.
        let scattered = self.seen.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.seen += 1;
        if scattered <= self.under {
            self.pick(scattered, edge, most);
        }
    }

    #[cold]
    fn pick(&mut self, scattered: u64, edge: Picked, most: usize) {
        self.picked.push((scattered, edge));
        while self.picked.len() > most {
            self.under /= 2;
            self.picked.retain(|(s, _)| *s <= self.under);
        }
    }
}

/// Gathers what this rule needs of a channel on the first pass.
pub(crate) struct Gather {
    channel: usize,
    most: usize,
    picker: Picker,
}

/// What a channel is like, for this rule.
#[derive(Clone, Debug, Default)]
pub(crate) struct Traits {
    /// The median length of its pulses, high and low, in the recording's ticks.
    pulse: f64,
    /// How many of its edges were picked, by the level they begin.
    picked: [usize; 2],
    short: Option<Short>,
}

/// The pulses of a channel that rests at one level, where they are of many lengths. A strobe that
/// something drives has pulses of one length.
#[derive(Clone, Debug)]
struct Short {
    level: bool,
    /// All but the shortest and the longest hundredth, in its source's ticks.
    lengths: (f64, f64),
    /// The longest of those in the recording's ticks.
    most: f64,
}

impl Gather {
    /// For channel `channel` of a recording with `channels` digital ones.
    pub fn new(channel: usize, channels: usize) -> Self {
        Self {
            channel,
            most: (PICKED_IN_ALL / channels.max(1)).clamp(1, PICKED),
            picker: Picker::new(),
        }
    }

    #[inline]
    pub fn add(&mut self, p: &Piece) {
        if p.edge_ends {
            let edge = Picked {
                at: p.to.axis,
                channel: self.channel,
                level: !p.level,
            };
            self.picker.add(edge, self.most);
        }
    }

    /// The channel's traits, given its lengths low and high, `both` as one, and `scale`, how many of the
    /// recording's ticks one of its source's lasts. And its picked edges.
    pub fn finish(
        self,
        lengths: [&Lengths; 2],
        both: &Lengths,
        scale: f64,
    ) -> (Traits, Vec<Picked>) {
        let mut counts = [0; 2];
        for (_, edge) in &self.picker.picked {
            counts[usize::from(edge.level)] += 1;
        }
        let picked = self.picker.picked.iter().map(|(_, edge)| *edge).collect();
        let time = lengths.map(|l| l.sorted().iter().map(|b| b.total as f64).sum::<f64>());
        let level = time[1] < time[0];
        let short = lengths[usize::from(level)].sorted();
        let at = |share| quantile(&short, share);
        let varied = at(0.9) >= 1.5 * at(0.1);
        let traits = Traits {
            pulse: quantile(&both.sorted(), 0.5) * scale,
            picked: counts,
            short: varied.then(|| Short {
                level,
                lengths: (at(0.01), at(0.99)),
                most: at(0.99) * scale,
            }),
        };
        (traits, picked)
    }
}

/// An edge of a channel as it lies after one of the leader's.
struct Laid {
    edge: Picked,
    after_rise: bool,
    since: i64,
    /// How many times the leader's rhythm has begun anew.
    rhythm: u64,
    /// The chance that it lies in a window as wide as the leader's, wherever that is.
    chance: f64,
}

/// A channel as the others' leader, on the second pass.
pub(crate) struct Leader<'a> {
    channel: usize,
    pulse: f64,
    /// How far the lags of a follower may differ, in the recording's ticks.
    window: i64,
    walk: Walk<'a, Picked>,
    laid: Vec<Laid>,
    rhythm: u64,
    /// Where its last four pieces began, in its source's ticks, the latest last.
    begins: [i64; 4],
}

impl<'a> Leader<'a> {
    /// `picked` are every channel's picked edges in the order of their ticks.
    pub fn new(channel: usize, traits: &Traits, picked: &'a [Picked]) -> Self {
        Self {
            channel,
            pulse: traits.pulse,
            window: ((0.06 * traits.pulse) as i64).max(2),
            walk: Walk::new(picked, Picked::at),
            laid: Vec::new(),
            rhythm: 0,
            begins: [i64::MIN; 4],
        }
    }

    #[inline]
    pub fn add(&mut self, p: &Piece) {
        self.walk.add(p, |edge, lengths| {
            if p.edge_begins && edge.channel != self.channel {
                self.laid.push(Laid {
                    edge: *edge,
                    after_rise: p.level,
                    since: edge.at - p.from.axis,
                    rhythm: self.rhythm,
                    chance: chance(lengths, self.window.saturating_add(1)),
                });
            }
        });
        // A pause: longer by a quarter than a period, which is half of the last four pieces.
        let two = p.from.source.saturating_sub(self.begins[0]);
        self.rhythm += u64::from(p.length().saturating_mul(8) > two.saturating_mul(5));
        let [_, a, b, c] = self.begins;
        self.begins = [a, b, c, p.from.source];
    }

    /// The channels that follow this one.
    pub fn finish(mut self, traits: &[Traits]) -> Vec<Follows> {
        self.laid.sort_by_key(|l| l.edge.channel);
        let each = (self.laid).chunk_by(|a, b| a.edge.channel == b.edge.channel);
        each.filter_map(|laid| self.follower(laid, &traits[laid[0].edge.channel]))
            .collect()
    }

    fn follower(&self, laid: &[Laid], traits: &Traits) -> Option<Follows> {
        let follows = |after, picks_up| Follows {
            channel: laid[0].edge.channel,
            leader: self.channel,
            after,
            picks_up,
        };
        let short = traits.short.as_ref().filter(|s| 2.0 * s.most < self.pulse);
        let picked_up = short.and_then(|s| {
            let begins: Vec<&Laid> = laid.iter().filter(|l| l.edge.level == s.level).collect();
            let found = self.nearly_all(&begins, traits.picked[usize::from(s.level)])?;
            Some(follows(found, Some(s.lengths)))
        });
        picked_up.or_else(|| {
            let all: Vec<&Laid> = laid.iter().collect();
            let found = self.nearly_all(&all, traits.picked[0] + traits.picked[1])?;
            Some(follows(found, None))
        })
    }

    /// How `laid`, of a channel's `of` picked edges those that come after any of the leader's, lie after
    /// those, where nearly all of the `of` do so alike.
    fn nearly_all(&self, laid: &[&Laid], of: usize) -> Option<Vec<After>> {
        let mut since: Vec<(bool, i64)> = laid.iter().map(|l| (l.after_rise, l.since)).collect();
        since.sort_unstable();
        let mut after: Vec<After> = Vec::new();
        for _ in 0..2 {
            let Some(found) = tightest(&since, self.window, of) else {
                break;
            };
            let (least, most) = found.lag;
            since.retain(|(r, s)| *r != found.rises || !(least..=most).contains(s));
            if found.share >= 0.05 {
                after.push(found);
            }
        }
        // The first of them each time the leader's rhythm begins anew.
        let anew = || laid.chunk_by(|a, b| a.rhythm == b.rhythm).map(|r| r[0]);
        let expected = anew().map(|l| l.chance).sum();
        let in_step = anew().filter(|l| {
            let within = |a: &After| (a.lag.0..=a.lag.1).contains(&l.since);
            after.iter().any(|a| a.rises == l.after_rise && within(a))
        });
        let told = of >= FEWEST
            && after.iter().map(|a| a.share).sum::<f64>() >= NEARLY_ALL
            && surprise(in_step.count() as f64, expected) >= SURE;
        told.then_some(after)
    }
}

/// The most of the lags `since`, sorted, that lie within `window` of each other after the same edges, as
/// a share of `of`.
fn tightest(since: &[(bool, i64)], window: i64, of: usize) -> Option<After> {
    let mut end = 0;
    let runs = since.iter().enumerate().map(|(i, &(rises, least))| {
        while let Some(&(r, s)) = since.get(end)
            && r == rises
            && s - least <= window
        {
            end += 1;
        }
        (end - i, rises, (least, since[end - 1].1))
    });
    let (n, rises, lag) = runs.max_by_key(|(n, ..)| *n)?;
    let share = n as f64 / of.max(1) as f64;
    Some(After { rises, share, lag })
}

impl Follows {
    /// The most that its edges come after its leader's.
    fn longest(&self) -> i64 {
        self.after.iter().map(|a| a.lag.1).max().unwrap_or(0)
    }
}

/// Puts each of a leader's `followers` in `best`, each channel's so far, where it comes sooner after
/// this leader than after the one there.
pub(crate) fn sooner(best: &mut [Option<Follows>], followers: Vec<Follows>) {
    for found in followers {
        let best = &mut best[found.channel];
        if (best.as_ref()).is_none_or(|b| found.longest() < b.longest()) {
            *best = Some(found);
        }
    }
}

/// Each follower and its leader. Where channels lead each other in a ring, as a clock and its copy do,
/// the one that comes longest after its leader leads the rest.
pub(crate) fn settle(mut best: Vec<Option<Follows>>) -> Vec<Follows> {
    let mut seen = vec![usize::MAX; best.len()];
    for from in 0..best.len() {
        let mut at = from;
        while let Some(f) = &best[at]
            && seen[at] == usize::MAX
        {
            seen[at] = from;
            at = f.leader;
        }
        // The end of a chain, whose channel follows none, or one that an earlier walk met.
        if seen[at] != from {
            continue;
        }
        // A ring, walked round once.
        let (start, mut longest) = (at, at);
        while let Some(f) = &best[at] {
            if f.longest() > best[longest].as_ref().map_or(0, Follows::longest) {
                longest = at;
            }
            at = f.leader;
            if at == start {
                break;
            }
        }
        best[longest] = None;
    }
    best.into_iter().flatten().collect()
}
