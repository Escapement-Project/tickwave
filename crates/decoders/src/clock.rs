//! A clock on any digital channel: its sessions, between pauses longer than the `pause` setting,
//! and their bursts, which a gap of at least the `gap` setting ends. A burst of at least 8 periods
//! joins the group of its median period; each group's share is its periods' share of the
//! session's. The session says the largest groups' shares, and each group of at least the `share`
//! setting has an example item: its first run of 32 periods or more that are each at most twice
//! its median, up to 64 of them, among each burst's first 4,096 rises; else its longest burst's
//! first 64. A period is the time from one rise to the next, at the recording's resolution, and
//! lengths within a tick of the most common are counted together, as their mean (`classes`). At a
//! session's close, its groups whose medians are within a tick of each other are one. A group is
//! written as its most common lengths where those lie within a tick of its bursts' median, and as
//! that median otherwise.

use escapement_tickwave_decode::contract::{Cut, Edge, EdgeDecoder, Out, Val, Why};
use escapement_tickwave_decode::{
    Bound, Cause, Definition, FieldId, FieldType, Id, KindDecl, KindId, Label, Measure, Notation,
    PortDecl, Schema, SettingDecl, SettingId, Status, Tick, TickLength, Time, field,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

pub const CLOCK_PORT: u8 = 0;

pub const SESSION: KindId = KindId(0);
pub const EXAMPLE: KindId = KindId(1);

/// `SESSION`'s fields.
pub const BURSTS: FieldId = FieldId(0);
pub const PERIODS: FieldId = FieldId(1);
/// `EXAMPLE`'s fields.
pub const PERIOD: FieldId = FieldId(0);
pub const COMMON: FieldId = FieldId(1);
pub const GROUP_PERIODS: FieldId = FieldId(2);

pub const GAP_CUT: Cause = Cause(0);

pub const PAUSE: SettingId = SettingId(0);
pub const GAP: SettingId = SettingId(1);
pub const SHARE: SettingId = SettingId(2);

/// The fewest periods a burst takes to join a group.
const BURST_AT_LEAST: u64 = 8;
/// An example run's fewest and most periods.
const RUN_AT_LEAST: usize = 32;
const RUN_AT_MOST: usize = 64;
/// The most groups a session keeps: a burst past them joins none.
const GROUPS_AT_MOST: usize = 4096;
/// The most different period lengths a session's groups count together, and a burst counts: past
/// them, a length not seen counts as the nearest that has been.
const LENGTHS_AT_MOST: usize = 1 << 16;
/// How many of a burst's first rises an example is looked for among, and how many of its periods
/// wait to be counted together.
const HEAD_AT_MOST: usize = 4096;
/// The most periods a restored state counts: as many as a recording has ticks.
const PERIODS_AT_MOST: u128 = 1 << 53;
/// The longest text a list of shares takes.
const SHARES_MAX: usize = 160;

pub fn schema() -> Schema {
    let grouped = |n| field(n, FieldType::Word { bits: 64 }).in_notation(Notation::Grouped);
    Schema::new(vec![
        KindDecl::new("session")
            .as_summary()
            .with_fields(vec![
                field("bursts", FieldType::Text { max: SHARES_MAX }),
                grouped("periods"),
            ])
            .with_labels(vec![
                Label::default()
                    .text("Bursts at ")
                    .field(BURSTS)
                    .text(" of the periods"),
                Label::default().text("Clock session"),
            ]),
        KindDecl::new("clock")
            .as_summary()
            .with_row(1)
            .with_parents(["session"])
            .with_fields(vec![
                field("period", FieldType::Text { max: 32 }),
                field("common", FieldType::Text { max: SHARES_MAX }),
                grouped("periods"),
            ])
            .with_labels(vec![
                (Label::default().text("Bursts at ").field(PERIOD).text(": "))
                    .field(COMMON)
                    .text(" of their ")
                    .field(GROUP_PERIODS)
                    .text(" periods"),
                Label::default().text("Bursts at ").field(PERIOD),
            ])
            .with_measure(Measure::Rate, "clock"),
    ])
    .with_causes(["a recording gap interrupts it"])
    .with_rows(["sessions", "examples"])
    // A session, and its examples, opened and closed together at its end.
    .with_open_at_most(2)
}

pub fn definition() -> Arc<Definition> {
    Arc::new(
        Definition::new("clock", 1, schema())
            .with_versions(3, 2)
            .with_ports([PortDecl::new("clock").about("The clock, read at its rises.")])
            .with_settings(vec![
                SettingDecl::time("pause", Time::ms(20))
                    .label("Pause between sessions")
                    .about("A pause between rises longer than this ends a session."),
                SettingDecl::time("gap", Time::us(5))
                    .label("Gap between bursts")
                    .about("The shortest gap between rises that ends a burst."),
                SettingDecl::decimal("share", 2, 0..=10_000, 200)
                    .label("Group share, %")
                    .about(
                        "The least share of a session's periods, in percent, a group takes to have \
                         an example.",
                    ),
            ]),
    )
}

/// `ticks` as a time where `tick` says how long one is: nanoseconds, to the digit of one tick as the
/// viewers' readouts have it, the largest power of ten not longer than the tick, down to the
/// picosecond, trailing zeros left off; else, or past 2^64 ps, ticks.
pub(crate) fn duration(ticks: i64, tick: Option<TickLength>) -> String {
    let Some((tick, ps)) = tick.and_then(|t| Some((t, Time::from_ticks(ticks, t)?))) else {
        return format!("{ticks} ticks");
    };
    let long = u128::from(tick.num) * 1_000_000_000_000;
    let mut digit = 1;
    while 10 * u128::from(digit) * u128::from(tick.den) <= long && digit <= u64::MAX / 100 {
        digit *= 10;
    }
    let ps = ps.picoseconds();
    let ps = (ps / digit + u64::from(ps % digit >= digit.div_ceil(2))).saturating_mul(digit);
    if ps % 1000 == 0 {
        format!("{} ns", ps / 1000)
    } else {
        let text = format!("{}.{:03}", ps / 1000, ps % 1000);
        format!("{} ns", text.trim_end_matches('0'))
    }
}

/// `ticks` as a time where `tick` says how long one is, in the largest unit from picoseconds to
/// seconds it holds a whole one of, its digits exact and trailing zeros left off: "816 ns",
/// "13.427 µs", "1.2 ms"; else, or past 2^64 ps, ticks.
pub(crate) fn duration_scaled(ticks: i64, tick: Option<TickLength>) -> String {
    let Some(ps) = tick.and_then(|t| Time::from_ticks(ticks, t)) else {
        return format!("{ticks} ticks");
    };
    let ps = ps.picoseconds();
    let units = [("s", 12), ("ms", 9), ("µs", 6), ("ns", 3)];
    let (unit, digits) = (units.into_iter())
        .find(|&(_, d)| ps >= 10u64.pow(d))
        .unwrap_or(("ps", 0));
    let per = 10u64.pow(digits);
    if ps % per == 0 {
        return format!("{} {unit}", ps / per);
    }
    let text = format!("{}.{:0w$}", ps / per, ps % per, w = digits as usize);
    format!("{} {unit}", text.trim_end_matches('0'))
}

/// `n` of `total` as a whole percentage.
pub(crate) fn percent(n: u64, total: u64) -> String {
    // As Python's `{:.0%}`: the quotient, then a hundredfold.
    format!("{:.0}%", n as f64 / total.max(1) as f64 * 100.0)
}

/// Bursts whose medians are one, counted together.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Group {
    periods: u64,
    /// Its bursts' medians in half ticks, exact, each times the burst's periods.
    medians: i128,
    /// How many of its periods are each length.
    lengths: BTreeMap<Tick, u64>,
    /// Its example run's first and last rises.
    example: Option<(Tick, Tick)>,
    /// Its longest burst's periods, first rise and 64th rise or last.
    longest: Option<(u64, Tick, Tick)>,
}

/// The burst under way.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Burst {
    first: Tick,
    periods: u64,
    /// Its first periods, one fewer than `HEAD_AT_MOST` of them at the most.
    head: Vec<Tick>,
    /// How many of its periods are each length, and those not counted yet.
    lengths: BTreeMap<Tick, u64>,
    pending: Vec<Tick>,
}

/// A session from its first rise.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Session {
    id: Id,
    /// The last rise.
    last: Tick,
    groups: BTreeMap<Tick, Group>,
    /// The lengths its groups count, together.
    #[serde(skip)]
    lengths: usize,
    burst: Burst,
}

/// A clock's sessions, with their settings.
pub struct Clock {
    pause: Tick,
    gap: Tick,
    /// The least share of a session's periods a group takes to have an example, in hundredths of
    /// a percent.
    share: u64,
    tick: Option<TickLength>,
}

impl EdgeDecoder for Clock {
    type State = Option<Session>;

    fn definition() -> Definition {
        Arc::unwrap_or_clone(definition())
    }

    fn bind(b: &Bound) -> Self {
        Self {
            pause: b.time(PAUSE).unwrap_or(0).max(1),
            gap: b.time(GAP).unwrap_or(0).max(1),
            share: b.decimal(SHARE).map_or(200, |s| s.clamp(0, 10_000) as u64),
            tick: b.tick(),
        }
    }

    fn start(&self, _: Option<Tick>) -> Option<Session> {
        None
    }

    #[inline]
    fn edge(&self, session: &mut Option<Session>, e: &Edge, out: &mut Out<'_>) {
        if !e.rose(CLOCK_PORT) {
            return;
        }
        let t = e.at;
        let Some(s) = session else {
            *session = Some(Session::open(t, out));
            return;
        };
        let period = t - s.last;
        if period > self.pause {
            s.end_burst();
            self.close(s, s.last + 1, Status::Complete, None, out);
            *s = Session::open(t, out);
        } else if period >= self.gap {
            s.end_burst();
            s.burst.first = t;
        } else {
            s.burst.add(period);
        }
        s.last = t;
    }

    /// A pause the input proves before it ends closes the session as a later rise would.
    fn cut(&self, session: &mut Option<Session>, cut: Cut, out: &mut Out<'_>) -> Option<Tick> {
        let mut s = session.take()?;
        s.end_burst();
        let after = s.last + 1;
        let (end, status, why) = match cut.why {
            _ if cut.at - s.last > self.pause => (after, Status::Complete, None),
            Why::Gap => (cut.at, Status::Incomplete(GAP_CUT), Some(cut.why)),
            why => (after, Status::Complete, Some(why)),
        };
        self.close(&s, end, status, why, out);
        None
    }

    /// Its session's start, since a session's examples come at its end.
    #[inline]
    fn holds(&self, session: &Option<Session>) -> Option<Tick> {
        session.as_ref().map(|s| s.id.anchor)
    }

    fn restore(&self, session: &mut Option<Session>) -> Result<(), &'static str> {
        let Some(s) = session else { return Ok(()) };
        s.lengths = s.groups.values().map(|g| g.lengths.len()).sum();
        // A session's close adds these up, and takes a hundredfold of the sum.
        let groups = s.groups.values();
        let counts = (groups.flat_map(|g| g.lengths.values().chain([&g.periods])))
            .chain(s.burst.lengths.values())
            .chain([&s.burst.periods]);
        match counts.map(|&n| u128::from(n)).sum::<u128>() <= PERIODS_AT_MOST {
            true => Ok(()),
            false => Err("more periods than a recording has ticks"),
        }
    }
}

impl Burst {
    fn add(&mut self, period: Tick) {
        self.periods += 1;
        self.pending.push(period);
        if self.pending.len() >= HEAD_AT_MOST {
            self.count_pending();
        }
        if self.head.len() + 1 < HEAD_AT_MOST {
            self.head.push(period);
        }
    }

    /// The rise `n` of its first periods end at.
    fn rise(&self, n: usize) -> Tick {
        (self.head.iter().take(n)).fold(self.first, |t, p| t.saturating_add(*p))
    }

    /// Counts the periods waiting into its lengths, each length once.
    fn count_pending(&mut self) {
        if self.lengths.len() + self.pending.len() < LENGTHS_AT_MOST {
            // The map cannot fill, so no tally takes a nearest length and the order they come in
            // changes nothing. A clock's periods take a few lengths: those count here first.
            const FEW: usize = 8;
            let mut few = [(0 as Tick, 0u64); FEW];
            let mut n = 0;
            let mut past = self.pending.len();
            for (k, &p) in self.pending.iter().enumerate() {
                match few[..n].iter_mut().find(|(t, _)| *t == p) {
                    Some((_, c)) => *c += 1,
                    None if n < FEW => {
                        few[n] = (p, 1);
                        n += 1;
                    }
                    None => {
                        past = k;
                        break;
                    }
                }
            }
            // More lengths than that: the rest sorted, each run of one length counted once.
            let rest = &mut self.pending[past..];
            rest.sort_unstable();
            for run in rest.chunk_by(|a, b| a == b) {
                *self.lengths.entry(run[0]).or_insert(0) += run.len() as u64;
            }
            for &(t, c) in &few[..n] {
                *self.lengths.entry(t).or_insert(0) += c;
            }
        } else {
            self.pending.sort_unstable();
            for run in self.pending.chunk_by(|a, b| a == b) {
                let full = self.lengths.len() >= LENGTHS_AT_MOST;
                crate::tally(&mut self.lengths, run[0], run.len() as u64, full);
            }
        }
        self.pending.clear();
    }

    /// The first run of `RUN_AT_LEAST` periods or more among its first, each at most twice `median`:
    /// its first rise, and the rise `RUN_AT_MOST` periods on or its last.
    fn example(&self, median: Tick) -> Option<(Tick, Tick)> {
        let within = |p: &Tick| *p <= median.saturating_mul(2);
        let mut from = 0;
        for run in self.head.chunk_by(|a, b| within(a) == within(b)) {
            if run.len() >= RUN_AT_LEAST && within(&run[0]) {
                let end = from + run.len().min(RUN_AT_MOST);
                return Some((self.rise(from), self.rise(end)));
            }
            from += run.len();
        }
        None
    }
}

impl Session {
    fn open(t: Tick, out: &mut Out<'_>) -> Self {
        Self {
            id: out.item(SESSION, t).id(),
            last: t,
            groups: BTreeMap::new(),
            lengths: 0,
            burst: Burst {
                first: t,
                ..Burst::default()
            },
        }
    }

    /// Takes the burst its rises end, into its median's group, and starts the next empty.
    fn end_burst(&mut self) {
        let burst = &mut self.burst;
        burst.count_pending();
        let n = std::mem::take(&mut burst.periods);
        if n >= BURST_AT_LEAST
            && let Some(half) = half_median(&burst.lengths)
            && let Ok(median) = Tick::try_from(half.div_euclid(2))
            && (self.groups.len() < GROUPS_AT_MOST || self.groups.contains_key(&median))
        {
            let g = self.groups.entry(median).or_default();
            g.periods += n;
            g.medians = g.medians.saturating_add(half.saturating_mul(n.into()));
            for (&length, &count) in &burst.lengths {
                let full = self.lengths >= LENGTHS_AT_MOST;
                if crate::tally(&mut g.lengths, length, count, full) {
                    self.lengths += 1;
                }
            }
            if g.example.is_none() {
                g.example = burst.example(median);
            }
            if g.longest.is_none_or(|(m, _, _)| n > m) {
                g.longest = Some((n, burst.first, burst.rise(RUN_AT_MOST)));
            }
        }
        burst.head.clear();
        burst.lengths.clear();
    }
}

impl Clock {
    /// Closes session `s` at `end`: its groups merged by class of median, their shares, and an
    /// example for each merged group of at least the share setting.
    fn close(&self, s: &Session, end: Tick, status: Status, cut: Option<Why>, out: &mut Out<'_>) {
        let groups = merged(&s.groups);
        let total: u64 = groups.iter().map(|(_, g)| g.periods).sum();
        for (m, g) in &groups {
            // In hundredths of a percent, so a share of 0.5% compares exactly. Each product is of
            // two u64s.
            if 10_000 * u128::from(g.periods) < u128::from(self.share) * u128::from(total) {
                continue;
            }
            let Some((a, z)) = g.example.or(g.longest.map(|(_, a, z)| (a, z))) else {
                continue;
            };
            let mut item = out.item(EXAMPLE, a).within(s.id);
            item.set(PERIOD, &*duration(*m, self.tick));
            let common = common(&g.lengths);
            let common = common.iter().take(3).map(|c| (c.mean, c.total));
            item.set(COMMON, &*self.shares(common, g.periods));
            item.set(GROUP_PERIODS, Val::Word(g.periods));
            item.close(z + 1);
        }
        let mut item = out.again(s.id);
        if total > 0 {
            let mut shares: Vec<(u64, Tick)> =
                groups.iter().map(|(m, g)| (g.periods, *m)).collect();
            shares.sort_unstable_by(|a, b| b.cmp(a));
            let most = shares.iter().take(4).filter(|&&(n, _)| 100 * n >= total);
            item.set(BURSTS, &*self.shares(most.map(|&(n, m)| (m, n)), total));
            item.set(PERIODS, Val::Word(total));
        }
        item.end(end.max(s.id.anchor + 1), status, cut);
    }

    /// Periods, each with how many of `total` it counts: "33 ns 99%, 34 ns 1%".
    fn shares(&self, of: impl Iterator<Item = (Tick, u64)>, total: u64) -> String {
        of.map(|(t, n)| format!("{} {}", duration(t, self.tick), percent(n, total)))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Lengths counted together: those a class holds, how many they count, and their mean.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Class {
    members: Vec<Tick>,
    total: u64,
    /// Its lengths each times its count, summed: its mean, exact, over `total`.
    sum: i128,
    mean: Tick,
}

/// `counts`'s lengths in classes. The most common length not in a class yet, the shorter of two as
/// common, starts one, with the lengths a tick either side of it that are in none yet; until every
/// length is in one. Each is written as its mean, weighted by the counts, to the nearest tick, half
/// up: so a clock whose period is not a whole number of ticks, or jitters by a tick, reads as one
/// length.
fn classes(counts: &BTreeMap<Tick, u64>) -> Vec<Class> {
    let mut order: Vec<(Tick, u64)> = counts.iter().map(|(&t, &n)| (t, n)).collect();
    order.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut taken = std::collections::HashSet::new();
    let mut out = vec![];
    for (t, _) in order {
        if taken.contains(&t) {
            continue;
        }
        let mut members: Vec<Tick> = [t.saturating_sub(1), t, t.saturating_add(1)]
            .into_iter()
            .filter(|m| counts.contains_key(m) && !taken.contains(m))
            .collect();
        members.dedup();
        taken.extend(members.iter().copied());
        let weight = |m: &Tick| counts.get(m).copied().unwrap_or(0);
        let total: u64 = members.iter().map(weight).sum();
        let sum = (members.iter()).fold(0i128, |s, m| {
            s.saturating_add(i128::from(*m) * i128::from(weight(m)))
        });
        let mean = nearest(sum, i128::from(total).max(1)).unwrap_or(t);
        out.push(Class {
            members,
            total,
            sum,
            mean,
        });
    }
    out
}

/// The classes of `lengths`, the most counted first and the longer of two as counted.
fn common(lengths: &BTreeMap<Tick, u64>) -> Vec<Class> {
    let mut by = classes(lengths);
    by.sort_unstable_by_key(|c| std::cmp::Reverse((c.total, c.mean)));
    by
}

/// `groups`, by median, merged by class of median, weighted by their periods: periods, exact
/// medians and length counts summed, the earliest example, and the longest of their longest
/// bursts. Each by the period it is written as, in order of it: its most common class of lengths'
/// mean, where that lies within a tick of its bursts' exact median, else that median; rounded
/// once, half up.
fn merged(groups: &BTreeMap<Tick, Group>) -> Vec<(Tick, Group)> {
    let weights: BTreeMap<Tick, u64> = groups.iter().map(|(&m, g)| (m, g.periods)).collect();
    let mut out: Vec<(Tick, Group)> = classes(&weights)
        .into_iter()
        .map(|c| {
            let parts: Vec<&Group> = c.members.iter().filter_map(|m| groups.get(m)).collect();
            let mut g = Group::default();
            for part in &parts {
                g.periods += part.periods;
                g.medians = g.medians.saturating_add(part.medians);
                for (&length, &n) in &part.lengths {
                    *g.lengths.entry(length).or_default() += n;
                }
            }
            g.example = parts.iter().filter_map(|p| p.example).min_by_key(|e| e.0);
            g.longest = (parts.iter().filter_map(|p| p.longest))
                .max_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
            // Its most common lengths where they lie within a tick of its bursts' median, as
            // where bursts mix lengths they centre on none of them; else that median.
            let median = (g.medians, 2 * i128::from(g.periods));
            let period = match common(&g.lengths).first() {
                _ if g.periods == 0 => Some(c.mean),
                Some(top) if within_one((top.sum, i128::from(top.total)), median) => Some(top.mean),
                _ => nearest(median.0, median.1),
            };
            (period.unwrap_or(c.mean), g)
        })
        .collect();
    out.sort_by_key(|(m, _)| *m);
    out
}

/// The median of the lengths `counts` counts in half ticks, exact: twice the middle length, or the
/// sum of the middle two where there are two. A group is keyed by its lower half.
fn half_median(counts: &BTreeMap<Tick, u64>) -> Option<i128> {
    let n: u64 = counts.values().sum();
    // The `k`th length, from 0, in order.
    let nth = |k: u64| {
        let mut seen = 0;
        counts.iter().find_map(|(&t, &c)| {
            seen += c;
            (seen > k).then_some(t)
        })
    };
    match n {
        0 => None,
        _ if n % 2 == 1 => Some(2 * i128::from(nth(n / 2)?)),
        _ => Some(i128::from(nth(n / 2 - 1)?) + i128::from(nth(n / 2)?)),
    }
}

/// `n / d` to the nearest whole number, half up, where `d` is positive.
fn nearest(n: i128, d: i128) -> Option<Tick> {
    let (q, r) = (n.checked_div_euclid(d)?, n.checked_rem_euclid(d)?);
    Tick::try_from(q + i128::from(r >= d - r)).ok()
}

/// Whether `a.0 / a.1` and `b.0 / b.1`, each over a positive denominator, are at most 1 apart:
/// compared exactly, by whole parts and then remainders. False where a product would overflow.
fn within_one(a: (i128, i128), b: (i128, i128)) -> bool {
    let split = |(n, d): (i128, i128)| Some((n.checked_div_euclid(d)?, n.checked_rem_euclid(d)?));
    let (Some((qa, ra)), Some((qb, rb))) = (split(a), split(b)) else {
        return false;
    };
    // a - b = (qa - qb) + (ra / a.1 - rb / b.1), the second part strictly between -1 and 1.
    let (x, y) = (ra.checked_mul(b.1), rb.checked_mul(a.1));
    match (qa.checked_sub(qb), x, y) {
        (Some(0), ..) => true,
        (Some(1), Some(x), Some(y)) => x <= y,
        (Some(-1), Some(x), Some(y)) => x >= y,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A time scaled to its unit keeps every digit its ticks give, and leaves off trailing zeros.
    #[test]
    fn a_scaled_duration_takes_the_largest_unit_it_holds_a_whole_one_of() {
        let ns = TickLength {
            num: 1,
            den: 1_000_000_000,
        };
        let ps = TickLength {
            num: 1,
            den: 1_000_000_000_000,
        };
        for (ticks, tick, want) in [
            (816, Some(ns), "816 ns"),
            (13_427, Some(ns), "13.427 µs"),
            (600_000, Some(ns), "600 µs"),
            (1_200_000, Some(ns), "1.2 ms"),
            (1_000_000_007, Some(ns), "1.000000007 s"),
            (999, Some(ns), "999 ns"),
            (1_000, Some(ns), "1 µs"),
            (12_500, Some(ps), "12.5 ns"),
            (500, Some(ps), "500 ps"),
            (0, Some(ns), "0 ps"),
            (816, None, "816 ticks"),
        ] {
            assert_eq!(duration_scaled(ticks, tick), want, "{ticks} ticks");
        }
        assert_eq!(
            duration(13_427, Some(ns)),
            "13427 ns",
            "duration stays in nanoseconds"
        );
    }

    /// 7 ticks of 96 MHz are 72.917 ns, and 5 of 150 MHz 33.333: to the tick's digit, 10 ns and 1.
    #[test]
    fn a_duration_claims_no_digit_past_its_ticks() {
        for (ticks, den, want) in [
            (7, 96_000_000, "70 ns"),
            (9_600, 96_000_000, "100000 ns"),
            (5, 150_000_000, "33 ns"),
            (3, 400_000_000, "8 ns"),
            (3, 24_000_000_000, "0.13 ns"),
            (5, 1_000_000_000, "5 ns"),
            (3, 2_000_000_000_000, "0.002 ns"),
        ] {
            let tick = Some(TickLength { num: 1, den });
            assert_eq!(duration(ticks, tick), want, "{ticks} ticks of {den} Hz");
        }
    }

    /// Two exact fractions at most a whole one apart, either way; and halves round up.
    #[test]
    fn within_one_compares_exactly() {
        assert!(
            within_one((1, 1), (2, 1)) && within_one((2, 1), (1, 1)),
            "exactly 1"
        );
        assert!(!within_one((1, 1), (2001, 1000)) && !within_one((2001, 1000), (1, 1)));
        assert!(within_one((7, 2), (5, 2)), "3.5 and 2.5");
        assert!(!within_one((7, 2), (49, 20)), "3.5 and 2.45");
        assert!(within_one((160, 3), (2358, 44)), "53.33 and 53.59");
        assert!(!within_one((106, 2), (133, 2)), "53 and 66.5");
        assert_eq!((nearest(133, 2), nearest(132, 2)), (Some(67), Some(66)));
        assert_eq!((nearest(5, 3), nearest(4, 3)), (Some(2), Some(1)));
    }

    /// A session of `groups`, each its median and how many periods of 10 ticks it counts, with `burst`
    /// periods of each length under way.
    fn session(groups: &[(Tick, u64)], burst: &[(Tick, u64)]) -> Option<Session> {
        let group = |&(median, periods): &(Tick, u64)| {
            let group = Group {
                periods,
                medians: 20 * i128::from(periods),
                lengths: BTreeMap::from([(10, periods)]),
                example: None,
                longest: Some((periods, 0, 10)),
            };
            (median, group)
        };
        Some(Session {
            id: Id::new(SESSION, 0),
            last: 0,
            groups: groups.iter().map(group).collect(),
            lengths: 0,
            burst: Burst {
                periods: burst.iter().map(|&(_, n)| n).sum(),
                lengths: burst.iter().copied().collect(),
                ..Burst::default()
            },
        })
    }

    /// A session's close adds up its counts, over its lengths and its groups, and takes a hundredfold
    /// of the sum: a state past a recording's ticks together is refused, and one that holds as many
    /// closes. How many lengths its groups count is worked out from them.
    #[test]
    fn counts_the_close_adds_up_are_held_to_their_bound_together() {
        let clock = Clock {
            pause: 1000,
            gap: 100,
            share: 200,
            tick: None,
        };
        let most = PERIODS_AT_MOST as u64;
        for (groups, burst, lengths) in [
            (&[][..], &[][..], 0),
            (&[(10, 8)], &[(10, 8)], 1),
            // A group's periods and its lengths' both count.
            (&[(10, most / 4), (20, most / 4)], &[], 2),
            (&[], &[(10, most / 4), (11, most / 4)], 0),
        ] {
            let mut s = session(groups, burst);
            assert_eq!(clock.restore(&mut s), Ok(()), "{groups:?}, {burst:?}");
            let mut s = s.unwrap();
            assert_eq!(s.lengths, lengths);
            s.end_burst();
            assert!(merged(&s.groups).iter().all(|(_, g)| 100 * g.periods > 0));
        }
        for (groups, burst) in [
            (&[(10, most / 2), (20, 1)][..], &[][..]),
            (&[], &[(10, most / 2), (11, 1)]),
            (&[(10, most / 2)], &[(10, 1)]),
        ] {
            let refused = clock.restore(&mut session(groups, burst));
            assert!(refused.is_err(), "{groups:?}, {burst:?}");
        }
        // One count past the most.
        let mut s = session(&[(10, most / 4), (20, most / 4)], &[]);
        s.as_mut().unwrap().burst.periods = 1;
        assert!(clock.restore(&mut s).is_err());
        assert_eq!(clock.restore(&mut None), Ok(()));
    }
}
