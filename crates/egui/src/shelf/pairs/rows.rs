//! The rows of the time between two wires: which pairs are listed and in what order, or which edges
//! in none, and what they are as text.

use std::ops::Range;

use escapement_tickwave_present::Row;
use escapement_tickwave_present::pairs::{Limit, alone};
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::pairs::{LISTED, Limit as Cut, Pair, PairEnd, PairUnit, Pairs, Past};
use escapement_tickwave_view::readouts::{format_count, format_interval, plain_interval};
use escapement_tickwave_words::{either_side, tr, tr_parts};

use super::read::IN_TIME;
use crate::shelf::Scene;
use crate::shelf::icons::Mark;
use crate::shelf::rows::{Key, Written};
use crate::shelf::table::plain_ms;

/// The order pairs are listed in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Order {
    #[default]
    Time,
    Longest,
    Shortest,
    /// By what the channel beside them comes to over each: `figures::Totals` has them so, and where
    /// it hasn't, they lie in order of time.
    Most,
    Least,
}

impl Order {
    /// Those by the total: whether the most of it comes first.
    pub fn most_first(self) -> Option<bool> {
        match self {
            Self::Most => Some(true),
            Self::Least => Some(false),
            _ => None,
        }
    }

    /// Of pairs that last as long, the earliest is first.
    pub fn sort(self, of: &mut [Pair]) {
        match self {
            Self::Time | Self::Most | Self::Least => of.sort_unstable_by_key(|p| p.from),
            Self::Longest => of.sort_unstable_by_key(|p| (std::cmp::Reverse(p.ticks), p.from)),
            Self::Shortest => of.sort_unstable_by_key(|p| (p.ticks, p.from)),
        }
    }
}

/// A side of the limit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::shelf) enum Side {
    Under,
    #[default]
    Over,
}

impl Side {
    pub const BOTH: [Self; 2] = [Self::Under, Self::Over];

    /// "over 1 µs".
    pub fn of_limit(self, limit: &str) -> String {
        match self {
            Self::Under => tr!("under {limit}", limit),
            Self::Over => tr!("over {limit}", limit),
        }
    }

    /// "12 over".
    pub fn counted(self, n: u64) -> String {
        let n = format_count(n as i64);
        match self {
            Self::Under => tr!("{n} under", n),
            Self::Over => tr!("{n} over", n),
        }
    }

    pub fn count(self, past: Past) -> u64 {
        match self {
            Self::Under => past.under,
            Self::Over => past.over,
        }
    }

    /// The ticks that a pair on this side of `cut` lasts: one at the limit is on neither.
    pub fn ticks(self, cut: Cut) -> Range<i64> {
        match self {
            Self::Under => 0..cut.ceil,
            Self::Over => cut.floor.saturating_add(1)..i64::MAX,
        }
    }
}

/// What the list is narrowed to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::shelf) enum Alone {
    /// The pairs on this side of the limit.
    Past(Side),
    /// The edges of this end that are in no pair.
    End(usize),
    /// Those whose partner may lie where nothing was recorded.
    Unsure,
}

/// What a row stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::shelf) enum One {
    Pair(Pair),
    /// An edge of this end that is in no pair, or where that isn't `sure`, may have its partner
    /// where nothing was recorded.
    Edge {
        at: i64,
        end: usize,
        sure: bool,
    },
}

/// The edges at `at` that are in no pair, or where that isn't `sure`, may be: the k-th of end
/// `end(k)`.
pub(super) fn edges(at: &[i64], end: impl Fn(usize) -> usize, sure: bool) -> Vec<One> {
    let one = |(k, &at): (usize, &i64)| One::Edge {
        at,
        end: end(k),
        sure,
    };
    at.iter().enumerate().map(one).collect()
}

impl One {
    pub fn key(&self) -> Key {
        match self {
            Self::Pair(p) => Key::Pair(p.from, p.to),
            Self::Edge { at, .. } => Key::Edge(*at),
        }
    }

    pub fn span(&self) -> std::ops::Range<i64> {
        match self {
            Self::Pair(p) => p.from..p.to,
            Self::Edge { at, .. } => *at..*at,
        }
    }
}

/// The rows as they stand, and what they are said by.
pub(in crate::shelf) struct Listing {
    pub rows: Vec<One>,
    /// They lie in order of time.
    pub in_time: bool,
    pub ends: [PairEnd; 2],
    pub unit: PairUnit,
    pub limit: Option<Limit>,
    /// The side of it that pairs aren't to be on.
    pub side: Side,
}

impl Listing {
    /// Edges in no pair are listed.
    pub fn of_edges(&self) -> bool {
        matches!(self.rows.first(), Some(One::Edge { .. }))
    }

    /// What is as wide as any row says: whichever those are, so that no column moves as more come.
    pub fn widest(&self, of: &Scene<'_>) -> Vec<String> {
        if self.of_edges() {
            let says = |end: &PairEnd| {
                [true, false].map(|sure| alone(of.channel(end.channel), end.kind, sure))
            };
            return self.ends.iter().flat_map(says).collect();
        }
        let nines = (1..19).map(|k| 10_i64.pow(k) - 1);
        let longest = std::iter::once(of.length);
        (nines.take_while(|t| *t < of.length).chain(longest))
            .map(|t| self.unit.format(t, of.timebase))
            .collect()
    }

    /// Whether `pair` is on the wrong side of the limit.
    pub fn is_past(&self, pair: &Pair, timebase: Ratio) -> bool {
        let cut = (self.limit.as_ref()).map(|l| self.unit.limit(&l.time, timebase));
        cut.is_some_and(|cut| self.side.ticks(cut).contains(&pair.ticks))
    }

    pub fn place(&self, key: Key) -> Option<usize> {
        let start = match key {
            Key::Pair(from, _) | Key::Edge(from) => from,
            _ => return None,
        };
        if self.in_time {
            let k = self.rows.partition_point(|one| one.span().start < start);
            let same = self.rows[k..]
                .iter()
                .take_while(|one| one.span().start == start);
            return Some(k + same.clone().position(|one| one.key() == key)?);
        }
        self.rows.iter().position(|one| one.key() == key)
    }

    /// The row after that of `key` where `next`, or the one before it: by its time where it has no
    /// row, and none where the rows don't lie by that.
    pub fn beside(&self, key: Key, next: bool) -> Option<usize> {
        let to = match (self.place(key), key) {
            (Some(k), _) if next => k + 1,
            (Some(k), _) => k.checked_sub(1)?,
            (None, Key::Pair(from, _) | Key::Edge(from)) if self.in_time => {
                let past = self.rows.partition_point(|one| one.span().start <= from);
                if next { past } else { past.checked_sub(1)? }
            }
            _ => return None,
        };
        (to < self.rows.len()).then_some(to)
    }

    /// How row `one` reads.
    pub fn written(&self, one: &One, of: &Scene<'_>) -> Written {
        let at = one.span();
        let first = match one {
            One::Pair(_) => 0,
            One::Edge { end, .. } => *end,
        };
        let past = matches!(one, One::Pair(p) if self.is_past(p, of.timebase));
        let (label, short) = match one {
            One::Pair(p) => (self.unit.format(p.ticks, of.timebase), None),
            One::Edge { end, sure, .. } => {
                let end = self.ends[*end];
                let says = |name: &str| alone(name, end.kind, *sure);
                let name = of.named(end.channel);
                (says(name.whole), name.is_short().then(|| says(name.shown)))
            }
        };
        Written {
            key: one.key(),
            mark: Mark::Stopwatch,
            row: Row {
                time: format_interval(at.start, of.timebase, of.step(self.ends[first].channel)),
                ms: self.ms(at.start, first, of),
                kind: None,
                label,
                marked: false,
            },
            short,
            span: at,
            open: false,
            lights: None,
            waits: false,
            figure: matches!(one, One::Pair(_)),
            past: (self.limit.as_ref().filter(|_| past)).map(|l| self.side.of_limit(&l.says)),
        }
    }

    /// The rows as text, a tab between its columns and the units in their heads.
    pub fn text(&self, of: &Scene<'_>) -> String {
        let named = |k: usize| {
            let end = self.ends[k];
            format!(
                "{} {}",
                of.whole(end.channel),
                escapement_tickwave_words::of(end.kind.word())
            )
        };
        let past =
            (self.limit.as_ref()).map(|l| self.side.of_limit(&l.says.replace('\u{a0}', " ")));
        let pairs = !self.of_edges();
        let mut heads = match pairs {
            true => vec![
                format!("{} (ms)", named(0)),
                format!("{} (ms)", named(1)),
                "length (ms)".to_owned(),
            ],
            false => vec!["time (ms)".to_owned(), "edge".to_owned()],
        };
        heads.extend(past.filter(|_| pairs));
        let mut lines = vec![heads.join("\t")];
        for one in &self.rows {
            lines.push(match one {
                One::Pair(p) => {
                    let long = plain_ms(&self.unit.format(p.ticks, of.timebase));
                    let mut cells = vec![self.ms(p.from, 0, of), self.ms(p.to, 1, of), long];
                    if self.limit.is_some() {
                        let past = self.is_past(p, of.timebase);
                        cells.push(if past { "yes" } else { "" }.to_owned());
                    }
                    cells.join("\t")
                }
                One::Edge { at, end: k, sure } => {
                    let end = self.ends[*k];
                    let says = alone(of.whole(end.channel), end.kind, *sure);
                    format!("{}\t{says}", self.ms(*at, *k, of))
                }
            });
        }
        lines.join("\n") + "\n"
    }

    /// When the edge at `at` is, one of end `end`.
    fn ms(&self, at: i64, end: usize, of: &Scene<'_>) -> String {
        let step = of.step(self.ends[end].channel);
        plain_interval(at, of.timebase, step, "ms").unwrap_or_default()
    }
}

/// How many are listed of how many there are: the words before the figure, that, and the words
/// after it.
pub(super) fn tally(
    (held, count, all): (usize, u64, u64),
    (alone, order, done): (Option<Alone>, Order, bool),
) -> (String, String, String) {
    let figure = |n: u64| format_count(n as i64);
    let in_time = order == Order::Time || !matches!(alone, None | Some(Alone::Past(_)));
    if held > 0 && (held as u64) < count && done {
        let parts = match order {
            _ if in_time => tr_parts!("the first {n} of {all}"),
            Order::Longest => tr_parts!("the longest {n} of {all}"),
            Order::Shortest => tr_parts!("the shortest {n} of {all}"),
            _ => tr_parts!("the first {n} of {all}"),
        };
        let (lead, tail) = either_side(parts, "n", &[("all", &figure(count))]);
        return (lead, figure(held as u64), tail);
    }
    let (lead, tail) = match alone {
        Some(Alone::Past(_)) => {
            either_side(tr_parts!("{n} of {all}"), "n", &[("all", &figure(all))])
        }
        None if done => either_side(tr_parts!("all {n}"), "n", &[]),
        _ if done => Default::default(),
        _ => either_side(tr_parts!("{n} so far"), "n", &[]),
    };
    (lead, figure(count), tail)
}

/// The pairs to list in this order, all or those on one side of a limit; or None where neither the first
/// of all nor the shortest and the longest hold them.
pub(super) fn listed(
    (pairs, first): (&Pairs, &[Pair]),
    order: Order,
    past: Option<(Side, Cut)>,
) -> Option<Vec<Pair>> {
    let there = |of: &[Pair]| -> Vec<Pair> {
        let ticks = past.map(|(side, cut)| side.ticks(cut));
        let there = |p: &&Pair| ticks.as_ref().is_none_or(|t| t.contains(&p.ticks));
        of.iter().filter(there).copied().collect()
    };
    let sorted = |mut of: Vec<Pair>| {
        order.sort(&mut of);
        Some(of)
    };
    if first.len() as u64 == pairs.count {
        return sorted(there(first));
    }
    let Some((side, _)) = past else {
        return Some(match order {
            Order::Time | Order::Most | Order::Least => first.to_vec(),
            Order::Longest => pairs.longest.clone(),
            Order::Shortest => pairs.shortest.clone(),
        });
    };
    let (furthest, own) = match side {
        Side::Under => (&pairs.shortest, Order::Shortest),
        Side::Over => (&pairs.longest, Order::Longest),
    };
    let held = there(furthest);
    // Fewer than are held are all there are.
    if held.len() < furthest.len() {
        return sorted(held);
    }
    (order == own).then_some(held)
}

/// As many as are listed in this order at most.
pub(super) fn most(order: Order) -> usize {
    match order {
        Order::Time => IN_TIME,
        _ => LISTED,
    }
}
