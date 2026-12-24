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

use crate::state;
use escapement_tickwave_decode::{
    Bound, Cause, Cut, Decoder, Definition, Exchange, Factory, FieldId, FieldType, Id, KindDecl,
    KindId, Label, Measure, Notation, Observed, Out, Pause, PortDecl, Request, Restorer, Schema,
    SettingDecl, SettingId, StateError, Status, Tick, TickLength, Time, Value, field,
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
            .with_versions(3, 1)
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
    /// The least share of a session's periods a group takes to have an example, in hundredths of
    /// a percent.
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
        Box::new(move |b, local| Box::new(Self::bound(b, local, window)))
    }

    /// A run from `local` with the settings `b` binds.
    fn bound(b: &Bound, local: Option<Tick>, window: Tick) -> Self {
        let share = b.decimal(SHARE).map_or(200, |s| s.clamp(0, 10_000) as u64);
        let (pause, gap) = (b.time(PAUSE).unwrap_or(0), b.time(GAP).unwrap_or(0));
        Self::new(local, window, pause, gap, share, b.tick())
    }

    fn new(
        local: Option<Tick>,
        window: Tick,
        pause: Tick,
        gap: Tick,
        share: u64,
        tick: Option<TickLength>,
    ) -> Self {
        Self {
            next: local.unwrap_or(0),
            window: window.max(1),
            eof: None,
            pause: pause.max(1),
            gap: gap.max(1),
            share,
            tick,
            lost: None,
            last: None,
            session: None,
            head: vec![],
            periods: 0,
            lengths: BTreeMap::new(),
            pending: vec![],
        }
    }

    /// Makes runs of the clock from their state's bytes, reading windows of `window` ticks, with
    /// the settings as bound.
    pub fn restorer(window: Tick) -> Restorer {
        Box::new(move |b, bytes| Ok(Box::new(Self::bound(b, None, window).restored(bytes)?)))
    }

    /// This run, as made with its settings, holding the state `bytes` spell.
    fn restored(mut self, bytes: &[u8]) -> Result<Self, StateError> {
        let s: State = state::read(bytes)?;
        state::check(
            s.head.len() <= HEAD_AT_MOST,
            "more of a burst's rises than it holds",
        )?;
        state::check(
            s.pending.len() < HEAD_AT_MOST,
            "more periods waiting than it holds",
        )?;
        state::check(
            s.lengths.len() <= LENGTHS_AT_MOST,
            "more lengths than it counts",
        )?;
        // A burst's median sums its lengths' counts.
        state::total(s.lengths.values().copied())?;
        let mut ticks: Vec<Tick> = vec![s.next];
        ticks.extend(s.eof.into_iter().chain(s.lost).chain(s.last));
        ticks.extend(s.pending.iter().copied().chain(s.lengths.keys().copied()));
        let mut counts: Vec<u64> = vec![s.periods];
        let usize_of =
            |n: u64| usize::try_from(n).map_err(|_| StateError::new("a count past usize"));
        let periods = usize_of(s.periods)?;
        let session = match s.session {
            Some(x) => {
                state::check(
                    x.groups.len() <= GROUPS_AT_MOST,
                    "more groups than it holds",
                )?;
                // Its close sums the groups' periods, and merging groups sums their lengths'.
                state::total(x.groups.values().map(|g| g.periods))?;
                state::total(x.groups.values().flat_map(|g| g.lengths.values().copied()))?;
                // It counts each length a group takes in once.
                let distinct: usize = x.groups.values().map(|g| g.lengths.len()).sum();
                state::check(
                    usize_of(x.lengths)? == distinct,
                    "a session's count of lengths isn't its groups'",
                )?;
                ticks.extend([x.id.anchor, x.last]);
                ticks.extend(x.groups.keys().copied());
                let mut groups = BTreeMap::new();
                for (median, g) in x.groups {
                    state::check(
                        g.lengths.len() <= LENGTHS_AT_MOST,
                        "more lengths than it counts",
                    )?;
                    state::check(
                        g.medians.unsigned_abs() <= 1 << 114,
                        "medians past their bound",
                    )?;
                    ticks.extend(g.lengths.keys().copied());
                    ticks.extend(g.example.iter().flat_map(|&(a, z)| [a, z]));
                    ticks.extend(g.longest.iter().flat_map(|&(_, a, z)| [a, z]));
                    counts.extend(g.longest.map(|(n, _, _)| n));
                    let longest = match g.longest {
                        Some((n, a, z)) => Some((usize_of(n)?, a, z)),
                        None => None,
                    };
                    let group = Group {
                        periods: g.periods,
                        medians: g.medians,
                        lengths: g.lengths,
                        example: g.example,
                        longest,
                    };
                    groups.insert(median, group);
                }
                Some(Session {
                    id: x.id,
                    last: x.last,
                    groups,
                    lengths: distinct,
                })
            }
            None => None,
        };
        state::counts(counts)?;
        let head = state::undeltas(s.next, &s.head)?;
        state::ticks(ticks)?;
        self.next = s.next;
        self.eof = s.eof;
        self.lost = s.lost;
        self.last = s.last;
        self.session = session;
        self.head = head;
        self.periods = periods;
        self.lengths = s.lengths;
        self.pending = s.pending;
        Ok(self)
    }

    fn rise(&mut self, t: Tick, out: &mut Out) {
        let Some(last) = self.last.replace(t) else {
            self.open(t, out);
            return;
        };
        let dt = t.saturating_sub(last);
        if dt > self.pause {
            self.end_burst();
            self.close(last.saturating_add(1), Status::Complete, None, out);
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

    /// `boundary`, unless the input up to `at` already proves the pause since the last rise.
    fn cut(&self, at: Tick, boundary: Cut) -> Option<Cut> {
        self.last
            .filter(|&t| at.saturating_sub(t) <= self.pause)
            .map(|_| boundary)
    }

    /// Closes the session at `end`: its groups merged by class of median, their shares, and an
    /// example for each merged group of at least the share setting.
    fn close(&mut self, end: Tick, status: Status, cut: Option<Cut>, out: &mut Out) {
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
                // In hundredths of a percent, so a share of 0.5% compares exactly. Each product
                // is of two u64s.
                if 10_000 * u128::from(g.periods) < u128::from(self.share) * u128::from(total) {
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
        out.close_with(s.id, end.max(s.id.anchor.saturating_add(1)), status, cut);
    }

    fn lose(&mut self, at: Tick, out: &mut Out) {
        if self.lost.is_none() {
            self.lost = Some(at);
            self.end_burst();
            // A pause the input proves before the loss ends the session as a later rise would.
            match (self.cut(at, Cut::Gap), self.last) {
                (None, Some(last)) => {
                    self.close(last.saturating_add(1), Status::Complete, None, out)
                }
                (cut, _) => self.close(at, Status::Incomplete(GAP_CUT), cut, out),
            }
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

/// The clock's state as it writes it: the session's groups, the burst under way, and where it
/// has read to. The burst's first rises are differences, the first from `next`. Its settings, the
/// pause, the gap and the share, and the recording's tick are the binding's.
#[derive(Serialize, Deserialize)]
struct State {
    next: Tick,
    eof: Option<Tick>,
    lost: Option<Tick>,
    last: Option<Tick>,
    session: Option<SessionState>,
    head: Vec<i64>,
    periods: u64,
    lengths: BTreeMap<Tick, u64>,
    pending: Vec<Tick>,
}

#[derive(Serialize, Deserialize)]
struct SessionState {
    id: Id,
    last: Tick,
    groups: BTreeMap<Tick, GroupState>,
    lengths: u64,
}

#[derive(Serialize, Deserialize)]
struct GroupState {
    periods: u64,
    medians: i128,
    lengths: BTreeMap<Tick, u64>,
    example: Option<(Tick, Tick)>,
    longest: Option<(u64, Tick, Tick)>,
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
            self.close(
                last,
                Status::Complete,
                self.cut(end, Cut::RecordingEnd),
                &mut ex.out,
            );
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

    fn write_state(&self, out: &mut Vec<u8>) -> bool {
        let session = self.session.as_ref().map(|s| SessionState {
            id: s.id,
            last: s.last,
            groups: (s.groups.iter())
                .map(|(&m, g)| {
                    let state = GroupState {
                        periods: g.periods,
                        medians: g.medians,
                        lengths: g.lengths.clone(),
                        example: g.example,
                        longest: g.longest.map(|(n, a, z)| (n as u64, a, z)),
                    };
                    (m, state)
                })
                .collect(),
            lengths: s.lengths as u64,
        });
        let s = State {
            next: self.next,
            eof: self.eof,
            lost: self.lost,
            last: self.last,
            session,
            head: state::deltas(self.next, self.head.iter().copied()),
            periods: self.periods as u64,
            lengths: self.lengths.clone(),
            pending: self.pending.clone(),
        };
        state::write(&s, out)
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
            share: 200,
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

    /// A group of `periods` periods all of length 10, with its longest burst.
    fn group(periods: u64) -> GroupState {
        GroupState {
            periods,
            medians: 20 * i128::from(periods),
            lengths: BTreeMap::from([(10, periods)]),
            example: None,
            longest: Some((periods, 0, 10)),
        }
    }

    /// A session of `groups`, counting `lengths` lengths, and a burst under way of `burst`.
    fn session(groups: Vec<(Tick, GroupState)>, lengths: u64, burst: &[(Tick, u64)]) -> State {
        State {
            next: 0,
            eof: None,
            lost: None,
            last: Some(0),
            session: Some(SessionState {
                id: Id::new(SESSION, 0),
                last: 0,
                groups: groups.into_iter().collect(),
                lengths,
            }),
            head: vec![],
            periods: burst.iter().map(|&(_, n)| n).sum(),
            lengths: burst.iter().copied().collect(),
            pending: vec![],
        }
    }

    fn restored(s: &State) -> Result<Clock, StateError> {
        let mut bytes = vec![];
        assert!(state::write(s, &mut bytes));
        Clock::new(None, 1000, 1000, 100, 2, None).restored(&bytes)
    }

    fn refused(s: &State, why: &str) {
        match restored(s) {
            Ok(_) => panic!("restored: {why}"),
            Err(e) => assert!(e.to_string().contains(why), "{e}, not {why}"),
        }
    }

    /// A burst's end and a session's close add up counts over maps and groups, and a session
    /// counts its groups' lengths: a state past either is refused, and one just within closes.
    #[test]
    fn counts_the_close_adds_up_are_held_to_their_bound_together() {
        let bound = state::COUNT_BOUND;
        for ok in [
            session(vec![(10, group(8))], 1, &[(10, 8)]),
            session(vec![(10, group(bound))], 1, &[(10, bound)]),
            session(vec![(10, group(bound / 2)), (20, group(bound / 2))], 2, &[]),
        ] {
            let mut c = restored(&ok).unwrap();
            c.end_burst();
            c.close(100, Status::Complete, None, &mut Out::default());
        }
        let together = "together";
        let mut burst = session(vec![], 0, &[(10, bound), (11, 1)]);
        burst.periods = 8;
        refused(&burst, together);
        let mut bare = group(bound);
        bare.lengths.clear();
        refused(&session(vec![(10, bare), (20, group(1))], 1, &[]), together);
        let mut wide = group(1);
        wide.lengths = BTreeMap::from([(10, bound), (11, 1)]);
        refused(&session(vec![(10, wide)], 2, &[]), together);
        let lengths = "a session's count of lengths";
        refused(&session(vec![(10, group(8))], 0, &[]), lengths);
        refused(&session(vec![(10, group(8))], u64::MAX, &[]), lengths);
    }
}
