//! Lengths by class: how many of each there are, how long they take together, and where the first
//! is. And what they come to: the median, and whether it stands for the rest.
//!
//! [`Lengths`] keeps any number of lengths in a fixed number of buckets. Each length up to 127 has a
//! bucket to itself, and a longer one shares its with those less than 1/64 longer. A bucket keeps its
//! own least and most, so a length that is the only one of its kind stays exact. Beside them it counts
//! each length by itself, while no more than 65,536 differ.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

/// Each doubling of a length has 2^FINE buckets.
const FINE: u32 = 6;
/// The least length that shares its bucket.
const SHARES: i64 = 2 << FINE;
/// How many different lengths are counted each by itself.
const APART: usize = 1 << 16;
/// Enough buckets for every length an i64 holds.
const BUCKETS: usize = (64 - FINE as usize) << FINE;

fn bucket_of(length: i64) -> usize {
    let n = length as u64;
    let shift = (63 - (n | 1).leading_zeros()).saturating_sub(FINE);
    ((shift as usize) << FINE) + (n >> shift) as usize
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Bucket {
    pub count: u64,
    pub least: i64,
    pub most: i64,
    pub total: i64,
    pub first: i64,
}

impl Bucket {
    /// `count` of one length, the first at tick `first`.
    #[inline]
    fn of(length: i64, count: u64, first: i64) -> Self {
        Self {
            count,
            least: length,
            most: length,
            total: length.saturating_mul(count as i64),
            first,
        }
    }

    #[inline]
    fn merge(&mut self, b: &Bucket) {
        if self.count == 0 {
            *self = *b;
            return;
        }
        self.count += b.count;
        self.least = self.least.min(b.least);
        self.most = self.most.max(b.most);
        self.total = self.total.saturating_add(b.total);
        self.first = self.first.min(b.first);
    }

    pub fn mean(&self) -> f64 {
        self.total as f64 / self.count.max(1) as f64
    }
}

/// Lengths of about one size: sorted, each is at most 4 % and a tick longer than the one before it.
/// Lengths are in the channel's source's ticks.
#[derive(Clone, Debug, PartialEq)]
pub struct Class {
    pub count: u64,
    pub least: i64,
    pub most: i64,
    /// One of the lengths, the lower of the middle two of an even count. Within 1/64 where more than
    /// 65,536 lengths differ.
    pub median: f64,
    /// How long they take together.
    pub total: i64,
    /// Where the first one begins, in the recording's ticks.
    pub first: i64,
}

impl Class {
    pub(crate) fn of(buckets: &[Bucket]) -> Self {
        let mut all = Bucket::default();
        buckets.iter().for_each(|b| all.merge(b));
        Self {
            count: all.count,
            least: all.least,
            most: all.most,
            median: median(buckets, all.count),
            total: all.total,
            first: all.first,
        }
    }
}

/// The middle one of the `count` lengths in `buckets`, and the lower of an even count's two, so that
/// it's a length that occurred.
fn median(buckets: &[Bucket], count: u64) -> f64 {
    nth(buckets, count.saturating_sub(1) / 2)
}

/// The length that `share` of those in `buckets` are no longer than.
pub(crate) fn quantile(buckets: &[Bucket], share: f64) -> f64 {
    let count: u64 = buckets.iter().map(|b| b.count).sum();
    let rank = share * count.saturating_sub(1) as f64;
    let (below, above) = (nth(buckets, rank as u64), nth(buckets, rank.ceil() as u64));
    below + (above - below) * rank.fract()
}

/// The length `rank` places after the shortest, those of one bucket taken as spread evenly from its
/// least to its most.
fn nth(buckets: &[Bucket], mut rank: u64) -> f64 {
    for b in buckets {
        if rank < b.count {
            let past = rank as f64 / (b.count - 1).max(1) as f64;
            return b.least as f64 + (b.most - b.least) as f64 * past;
        }
        rank -= b.count;
    }
    buckets.last().map_or(0.0, |b| b.most as f64)
}

/// What a set of lengths comes to, in the ticks they were given in.
#[derive(Clone, Debug, PartialEq)]
pub struct Figures {
    pub count: u64,
    pub least: i64,
    /// Nine tenths of the lengths or more lie from `p5` to `p95`: a twentieth is left out at each end.
    pub p5: f64,
    /// As [`Class::median`].
    pub median: f64,
    pub p95: f64,
    pub most: i64,
    pub mean: f64,
    /// Whether `p5`, `median` and `p95` are lengths that occurred. Else each is within 1/64 of one.
    pub exact: bool,
}

/// Every sort here is of the lengths alone, not of what is kept of them: a browser's module holds one
/// sort for each type that is sorted, and has one of these.
fn ascending(lengths: impl Iterator<Item = i64>) -> Vec<i64> {
    let mut lengths: Vec<i64> = lengths.collect();
    lengths.sort_unstable();
    lengths
}

/// Spreads whole numbers over a table: lengths need no defence against a chosen one.
#[derive(Clone, Copy, Debug, Default)]
struct Spread(u64);

impl Hasher for Spread {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|&b| self.write_i64(b.into()));
    }

    #[inline]
    fn write_i64(&mut self, n: i64) {
        // The table takes its slot from the low bits, and a product's high ones are the well mixed.
        let mixed = (self.0 ^ n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 = mixed ^ (mixed >> 32);
    }
}

/// How many there are of each length, and where the first begins.
type Apart = HashMap<i64, (u64, i64), BuildHasherDefault<Spread>>;

/// Any number of lengths, in 145 KiB, and up to 4 MiB where very many differ.
#[derive(Clone, Debug)]
pub struct Lengths {
    buckets: Box<[Bucket]>,
    /// The buckets that hold any, in no order.
    used: Vec<usize>,
    /// The lengths that share a bucket, each by itself. None once more than `most` differ.
    apart: Option<Apart>,
    most: usize,
}

impl Default for Lengths {
    fn default() -> Self {
        Self::counting(APART)
    }
}

impl Lengths {
    /// One that counts up to `most` different lengths each by itself.
    fn counting(most: usize) -> Self {
        Self {
            buckets: vec![Bucket::default(); BUCKETS].into(),
            used: Vec::new(),
            apart: Some(Apart::default()),
            most,
        }
    }

    /// One in its buckets alone, for a rule that needs no more and has very many that differ.
    pub(crate) fn rough() -> Self {
        Self::counting(0)
    }

    /// Takes one length, which begins at tick `at`.
    #[inline]
    pub fn add(&mut self, length: i64, at: i64) {
        let length = length.max(0);
        self.merge_at(bucket_of(length), &Bucket::of(length, 1, at));
        if length >= SHARES {
            self.count_apart(length, 1, at);
        }
    }

    #[inline]
    fn count_apart(&mut self, length: i64, count: u64, first: i64) {
        let Some(apart) = &mut self.apart else {
            return;
        };
        let one = apart.entry(length).or_insert((0, first));
        *one = (one.0 + count, one.1.min(first));
        if apart.len() > self.most {
            self.apart = None;
        }
    }

    #[inline]
    fn merge_at(&mut self, i: usize, b: &Bucket) {
        if self.buckets[i].count == 0 {
            self.used.push(i);
        }
        self.buckets[i].merge(b);
    }

    pub fn merge(&mut self, other: &Lengths) {
        for &i in &other.used {
            self.merge_at(i, &other.buckets[i]);
        }
        match &other.apart {
            Some(apart) => apart
                .iter()
                .for_each(|(&length, &(count, first))| self.count_apart(length, count, first)),
            None => self.apart = None,
        }
    }

    pub fn clear(&mut self) {
        for i in self.used.drain(..) {
            self.buckets[i] = Bucket::default();
        }
        self.apart.get_or_insert_default().clear();
    }

    /// The buckets that hold any, the shortest lengths first.
    pub(crate) fn sorted(&self) -> Vec<Bucket> {
        let used = self.used.iter().map(|&i| self.buckets[i].least);
        let of = |least| self.buckets[bucket_of(least)];
        ascending(used).into_iter().map(of).collect()
    }

    /// Each length that occurs, the shortest first, or `sorted` where they aren't all told apart.
    fn lengths(&self) -> Vec<Bucket> {
        let mut lengths = self.sorted();
        if let Some(apart) = &self.apart {
            lengths.retain(|b| b.most < SHARES);
            let one = |length| {
                let (count, first) = apart[&length];
                Bucket::of(length, count, first)
            };
            lengths.extend(ascending(apart.keys().copied()).into_iter().map(one));
        }
        lengths
    }

    /// Where the first of those that are `length` long begins, in the recording's ticks. None where
    /// there is none, or where more than 65,536 differ and it can't be told from others.
    pub fn first_of(&self, length: i64) -> Option<i64> {
        let lengths = self.lengths();
        let one = lengths.iter().find(|b| b.most >= length)?;
        (one.least == length && one.most == length).then_some(one.first)
    }

    /// What they come to, or None where there are none.
    pub fn figures(&self) -> Option<Figures> {
        let lengths = self.lengths();
        let (first, last) = (lengths.first()?, lengths.last()?);
        let count: u64 = lengths.iter().map(|b| b.count).sum();
        let total: f64 = lengths.iter().map(|b| b.total as f64).sum();
        let left_out = count / 20;
        Some(Figures {
            count,
            least: first.least,
            p5: nth(&lengths, left_out),
            median: median(&lengths, count),
            p95: nth(&lengths, count - 1 - left_out),
            most: last.most,
            mean: total / count as f64,
            exact: self.apart.is_some(),
        })
    }

    /// Whether no one figure stands for them: the middle nine tenths lie over an eighth apart, as those
    /// of a clock that changes speed do. Lengths of one size that were sampled lie up to `step` apart,
    /// which is a tick of their source or an analog channel's time between samples, and whole ticks
    /// round that up. So lengths no farther apart than that aren't mixed, however short they are.
    pub fn mixed(&self, step: f64) -> bool {
        self.figures().is_some_and(|f| {
            let apart = f.p95 - f.p5;
            apart > step.ceil() && apart > f.p5 / 8.0
        })
    }

    /// Every class, the shortest first. A length unlike any other is a class of its own.
    pub fn classes(&self) -> Vec<Class> {
        self.lengths()
            .chunk_by(|a, b| b.least - a.most <= a.most / 25 + 1)
            .map(Class::of)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_length_is_found_where_it_first_was() {
        let mut lengths = Lengths::counting(3);
        for (length, at) in [(5, 90), (5000, 70), (5001, 10), (5000, 40), (5, 100)] {
            lengths.add(length, at);
        }
        let first = |lengths: &Lengths| [5, 5000, 5001, 4999].map(|l| lengths.first_of(l));
        assert_eq!(first(&lengths), [Some(90), Some(40), Some(10), None]);
        // Once too many differ, those that share a bucket aren't told apart.
        lengths.add(9000, 0);
        lengths.add(9001, 0);
        assert_eq!(first(&lengths), [Some(90), None, None, None]);
    }

    #[test]
    fn every_length_has_a_bucket_and_a_longer_one_no_earlier_bucket() {
        let mut last = 0;
        let doublings = (0..63).flat_map(|s| [1i64 << s, (1 << s) + ((1i64 << s) >> 1)]);
        for n in (0..128).chain(doublings.filter(|n| *n > 127)) {
            let b = bucket_of(n);
            assert!(b < BUCKETS && b >= last, "{n} is in {b}, after {last}");
            assert!(n > 127 || b as i64 == n, "{n} shares bucket {b}");
            last = b;
        }
        assert!(bucket_of(i64::MAX) < BUCKETS);
    }

    /// Lengths `from` 1,000 on, `n` of them, each a tick over the one before.
    fn differ(from: i64, n: usize) -> Lengths {
        let mut lengths = Lengths::default();
        (0..n as i64).for_each(|i| lengths.add(1000 + from + i, i));
        lengths
    }

    #[test]
    fn up_to_65_536_lengths_are_told_apart() {
        let half = APART as i64 / 2;
        let figures = |lengths: &Lengths| {
            let f = lengths.figures().unwrap();
            (f.exact, f.median)
        };
        let mut halves = differ(0, APART / 2);
        halves.merge(&differ(half, APART / 2));
        for whole in [differ(0, APART), halves] {
            assert_eq!(figures(&whole), (true, (999 + half) as f64));
        }

        let mut halves = differ(0, 10);
        halves.merge(&differ(10, APART + 1));
        for mut over in [differ(0, APART + 1), halves] {
            let (exact, median) = figures(&over);
            let wanted = (1000 + half) as f64;
            assert!(!exact && (median / wanted - 1.0).abs() < 1.0 / 64.0);
            over.clear();
            over.add(5000, 0);
            assert_eq!(figures(&over), (true, 5000.0));
        }
    }
}
