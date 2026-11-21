//! A clock on any digital channel: its sessions, between pauses longer than the `pause` setting,
//! and their bursts, which a gap of at least the `gap` setting ends. A burst of at least 8 periods
//! joins the group of its median period; each group's share is its periods' share of the
//! session's. The session says the largest groups' shares, and each group of at least the `share`
//! setting has an example item: its first run of 32 periods or more that are each at most twice
//! its median, up to 64 of them, among each burst's first 4,096 periods; else its longest burst's
//! first 64. A period is the time from one rise to the next, at the recording's resolution, and
//! lengths within a tick of the most common are counted together, as their mean (`classes`). At a
//! session's close, its groups whose medians are within a tick of each other are one. A group is
//! written as its most common lengths where those lie within a tick of its bursts' median, and as
//! that median otherwise.

use escapement_tickwave_decode::{
    Cause, Decoder, Definition, Exchange, Factory, FieldId, FieldType, Id, KindDecl, KindId, Label,
    Measure, Notation, Observed, Out, Pause, PortDecl, Request, Schema, SettingDecl, SettingId,
    Status, Tick, TickLength, Time, Value, field,
};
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
const BURST_AT_LEAST: usize = 8;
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
/// The longest text a list of shares takes.
const SHARES_MAX: usize = 160;

pub fn schema() -> Schema {
    let grouped = |n| field(n, FieldType::Word { bits: 64 }).in_notation(Notation::Grouped);
    Schema::new(vec![
        KindDecl::new("session")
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
            .with_ports([PortDecl::new("clock").about("The clock, read at its rises.")])
            .with_settings(vec![
                SettingDecl::time("pause", Time::ms(20))
                    .about("A pause between rises longer than this ends a session."),
                SettingDecl::time("gap", Time::us(5))
                    .about("The shortest gap between rises that ends a burst."),
                SettingDecl::int("share", 0..=100, 2).about(
                    "The least share of a session's periods, in percent, a group takes to have \
                     an example.",
                ),
            ]),
    )
}

/// `ticks` as a time where `tick` says how long one is: nanoseconds, to the picosecond where
/// they are not whole; else, or past 2^64 ps, ticks.
pub(crate) fn duration(ticks: i64, tick: Option<TickLength>) -> String {
    let Some(ps) = tick.and_then(|t| Time::from_ticks(ticks, t)) else {
        return format!("{ticks} ticks");
    };
    let ps = ps.picoseconds();
    if ps % 1000 == 0 {
        format!("{} ns", ps / 1000)
    } else {
        let text = format!("{}.{:03}", ps / 1000, ps % 1000);
        format!("{} ns", text.trim_end_matches('0'))
    }
}

/// `n` of `total` as a whole percentage.
pub(crate) fn percent(n: u64, total: u64) -> String {
    // As Python's `{:.0%}`: the quotient, then a hundredfold.
    format!("{:.0}%", n as f64 / total.max(1) as f64 * 100.0)
}

#[derive(Clone, Debug, Default)]
struct Group {
    periods: u64,
    /// Its bursts' medians in half ticks, exact, each times the burst's periods.
    medians: i128,
    /// How many of its periods are each length.
    lengths: BTreeMap<Tick, u64>,
    /// Its example run's first and last rises.
    example: Option<(Tick, Tick)>,
    /// Its longest burst's periods, first rise and 64th rise or last.
    longest: Option<(usize, Tick, Tick)>,
}

#[derive(Clone, Debug)]
struct Session {
    id: Id,
    last: Tick,
    groups: BTreeMap<Tick, Group>,
    /// The lengths its groups count, together.
    lengths: usize,
}

#[derive(Clone, Debug)]
pub struct Clock {
    next: Tick,
    window: Tick,
    eof: Option<Tick>,
    pause: Tick,
    gap: Tick,
    share: u64,
    tick: Option<TickLength>,
    /// Where the clock became unknown, while it is.
    lost: Option<Tick>,
    last: Option<Tick>,
    session: Option<Session>,
    /// The current burst's first rises, how many periods it has, how many are each length, and
    /// the periods not counted yet.
    head: Vec<Tick>,
    periods: usize,
    lengths: BTreeMap<Tick, u64>,
    pending: Vec<Tick>,
}

impl Clock {
    /// Makes runs reading windows of `window` ticks.
    pub fn factory(window: Tick) -> Factory {
        Box::new(move |b, local| {
            Box::new(Self {
                next: local.unwrap_or(0),
                window: window.max(1),
                eof: None,
                pause: b.time(PAUSE).unwrap_or(0).max(1),
                gap: b.time(GAP).unwrap_or(0).max(1),
                share: b.int(SHARE).map_or(2, |s| s.clamp(0, 100) as u64),
                tick: b.tick(),
                lost: None,
                last: None,
                session: None,
                head: vec![],
                periods: 0,
                lengths: BTreeMap::new(),
                pending: vec![],
            })
        })
    }

    fn rise(&mut self, t: Tick, out: &mut Out) {
        let Some(last) = self.last.replace(t) else {
            self.open(t, out);
            return;
        };
        let dt = t.saturating_sub(last);
        if dt > self.pause {
            self.end_burst();
            self.close(last.saturating_add(1), Status::Complete, out);
            self.open(t, out);
        } else if dt >= self.gap {
            self.end_burst();
            self.head.push(t);
        } else {
            self.periods += 1;
            self.pending.push(dt);
            if self.pending.len() == HEAD_AT_MOST {
                self.count_pending();
            }
            if self.head.len() < HEAD_AT_MOST {
                self.head.push(t);
            }
        }
        if let Some(s) = &mut self.session {
            s.last = t;
        }
    }

    fn open(&mut self, t: Tick, out: &mut Out) {
        let id = Id::new(SESSION, t);
        out.open(id, None, t);
        self.session = Some(Session {
            id,
            last: t,
            groups: BTreeMap::new(),
            lengths: 0,
        });
        self.head.clear();
        self.head.push(t);
    }

    /// Counts the periods waiting into the burst's lengths, each length once.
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

    /// Takes the burst its rises end, into its median's group, and starts the next empty.
    fn end_burst(&mut self) {
        self.count_pending();
        let n = std::mem::take(&mut self.periods);
        let lengths = std::mem::take(&mut self.lengths);
        if let Some(s) = &mut self.session
            && n >= BURST_AT_LEAST
            && let Some(half) = half_median(&lengths)
            && let Ok(median) = Tick::try_from(half.div_euclid(2))
            && (s.groups.len() < GROUPS_AT_MOST || s.groups.contains_key(&median))
        {
            let g = s.groups.entry(median).or_default();
            g.periods += n as u64;
            g.medians = g.medians.saturating_add(half.saturating_mul(n as i128));
            for (&length, &count) in &lengths {
                let full = s.lengths >= LENGTHS_AT_MOST;
                if crate::tally(&mut g.lengths, length, count, full) {
                    s.lengths += 1;
                }
            }
            if g.example.is_none() {
                g.example = example(&self.head, median);
            }
            let reach = self.head.get(RUN_AT_MOST).or(self.head.last());
            if g.longest.is_none_or(|(m, _, _)| n > m)
                && let (Some(&a), Some(&z)) = (self.head.first(), reach)
            {
                g.longest = Some((n, a, z));
            }
        }
        self.head.clear();
    }

    /// Closes the session at `end`: its groups merged by class of median, their shares, and an
    /// example for each merged group of at least the share setting.
    fn close(&mut self, end: Tick, status: Status, out: &mut Out) {
        let Some(s) = self.session.take() else {
            return;
        };
        let groups = merged(s.groups);
        let total: u64 = groups.iter().map(|(_, g)| g.periods).sum();
        if total > 0 {
            let mut shares: Vec<(u64, Tick)> =
                groups.iter().map(|(m, g)| (g.periods, *m)).collect();
            shares.sort_unstable_by(|a, b| b.cmp(a));
            let text = (shares.iter())
                .take(4)
                .filter(|&&(n, _)| 100 * n >= total)
                .map(|&(n, m)| format!("{} {}", duration(m, self.tick), percent(n, total)))
                .collect::<Vec<_>>()
                .join(", ");
            out.set(s.id, BURSTS, Value::Text(text));
            let periods = Value::Word {
                value: total,
                bits: 64,
            };
            out.set(s.id, PERIODS, periods);
            for (m, g) in &groups {
                if 100 * g.periods < self.share * total {
                    continue;
                }
                let Some((a, z)) = g.example.or(g.longest.map(|(_, a, z)| (a, z))) else {
                    continue;
                };
                let id = Id::new(EXAMPLE, a);
                out.open(id, Some(s.id), a);
                out.set(id, PERIOD, Value::Text(duration(*m, self.tick)));
                let text = (common(&g.lengths).iter())
                    .take(3)
                    .map(|c| {
                        format!(
                            "{} {}",
                            duration(c.mean, self.tick),
                            percent(c.total, g.periods)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                out.set(id, COMMON, Value::Text(text));
                let periods = Value::Word {
                    value: g.periods,
                    bits: 64,
                };
                out.set(id, GROUP_PERIODS, periods);
                out.close(id, z.saturating_add(1), Status::Complete);
            }
        }
        out.close(s.id, end.max(s.id.anchor.saturating_add(1)), status);
    }

    fn lose(&mut self, at: Tick, out: &mut Out) {
        if self.lost.is_none() {
            self.lost = Some(at);
            self.end_burst();
            self.close(at, Status::Incomplete(GAP_CUT), out);
            self.last = None;
        }
    }

    /// Where its next item may start: its session's start, while one is open, since its
    /// examples come at the session's end.
    fn frontier(&self, upto: Tick) -> Tick {
        let open = self.session.as_ref().map(|s| s.id.anchor);
        self.lost.or(open).unwrap_or(upto).min(upto)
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
fn merged(groups: BTreeMap<Tick, Group>) -> Vec<(Tick, Group)> {
    let weights: BTreeMap<Tick, u64> = groups.iter().map(|(&m, g)| (m, g.periods)).collect();
    let mut groups = groups;
    let mut out: Vec<(Tick, Group)> = classes(&weights)
        .into_iter()
        .map(|c| {
            let parts: Vec<Group> = (c.members.iter())
                .filter_map(|m| groups.remove(m))
                .collect();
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

/// The first run of `RUN_AT_LEAST` periods or more between `rises`, each at most twice `median`:
/// its first rise, and the rise `RUN_AT_MOST` periods on or its last.
fn example(rises: &[Tick], median: Tick) -> Option<(Tick, Tick)> {
    let within = |w: &[Tick]| w[1].saturating_sub(w[0]) <= median.saturating_mul(2);
    let mut from = 0;
    for (k, w) in rises.windows(2).enumerate() {
        if !within(w) {
            from = k + 1;
            continue;
        }
        if k + 1 - from >= RUN_AT_LEAST {
            // Carry on to its end, or as many periods as an example takes.
            let mut end = k + 1;
            while end - from < RUN_AT_MOST && rises.get(end..end + 2).is_some_and(within) {
                end += 1;
            }
            return Some((rises[from], rises[end]));
        }
    }
    None
}

impl Decoder for Clock {
    fn turn(&mut self, ex: &mut Exchange<'_>) -> Pause {
        if let Some(end) = self.eof {
            self.end_burst();
            let last = self.last.map_or(end, |l| l.saturating_add(1));
            self.close(last, Status::Complete, &mut ex.out);
            if let Some(from) = self.lost.take()
                && from < end
            {
                ex.lost(from, end);
            }
            ex.finish(end);
            return Pause::Finished;
        }
        let Some(w) = ex.reply() else {
            ex.request(Request::Window {
                from: self.next,
                upto: self.next.saturating_add(self.window),
            });
            return Pause::Input;
        };
        for e in &w.events {
            match *e {
                Observed::Start { port, level } if port == CLOCK_PORT => {
                    if level.is_none() {
                        self.lose(w.from, &mut ex.out);
                    }
                }
                Observed::Edge { at, port, level } if port == CLOCK_PORT => {
                    if level && self.lost.is_none() {
                        self.rise(at, &mut ex.out);
                    }
                }
                Observed::Known { at, port, .. } if port == CLOCK_PORT => {
                    if let Some(from) = self.lost.take()
                        && from < at
                    {
                        ex.lost(from, at);
                    }
                }
                Observed::Unknown { at, port } if port == CLOCK_PORT && w.end != Some(at) => {
                    self.lose(at, &mut ex.out);
                }
                _ => {}
            }
        }
        ex.frontier(self.frontier(w.upto));
        if let Some(end) = w.end {
            self.eof = Some(end);
            return Pause::Work;
        }
        self.next = w.upto;
        ex.request(Request::Window {
            from: self.next,
            upto: self.next.saturating_add(self.window),
        });
        Pause::Input
    }

    fn save(&self) -> Option<Box<dyn Decoder>> {
        Some(Box::new(self.clone()))
    }

    fn heap_bytes(&self) -> usize {
        let groups = self.session.as_ref().map_or(0, |s| {
            s.groups.len() * std::mem::size_of::<(Tick, Group)>()
                + (s.groups.values())
                    .map(|g| g.lengths.len() * std::mem::size_of::<(Tick, u64)>())
                    .sum::<usize>()
        });
        groups
            + crate::held::<Tick>(self.head.capacity() + self.pending.capacity())
            + self.lengths.len() * std::mem::size_of::<(Tick, u64)>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// Neither the example search nor a burst's end reads past a head with no rises in it.
    #[test]
    fn an_empty_head_holds_no_example() {
        assert_eq!(example(&[], 33), None);
        assert_eq!(example(&[100], 33), None);
        let mut c = Clock {
            next: 0,
            window: 1,
            eof: None,
            pause: 1000,
            gap: 100,
            share: 2,
            tick: None,
            lost: None,
            last: None,
            session: Some(Session {
                id: Id::new(SESSION, 0),
                last: 0,
                groups: BTreeMap::new(),
                lengths: 0,
            }),
            head: vec![],
            periods: 0,
            lengths: BTreeMap::new(),
            pending: vec![],
        };
        c.periods = BURST_AT_LEAST;
        c.pending = vec![33; BURST_AT_LEAST];
        c.end_burst();
        let g = &c.session.as_ref().unwrap().groups[&33];
        assert_eq!((g.periods, g.example, g.longest), (8, None, None));
    }
}
