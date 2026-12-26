//! Lengths by class: how many of each there are, how long they take together, and where the first
//! is.
//!
//! [`Lengths`] keeps any number of lengths in a fixed number of buckets. Each length up to 127 has a
//! bucket to itself, and a longer one shares its with those less than 1/64 longer. A bucket keeps its
//! own least and most, so a length that is the only one of its kind stays exact.

/// Each doubling of a length has 2^FINE buckets.
const FINE: u32 = 6;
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
    /// Exact up to 127 ticks and where all are the same, else within 1/64.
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
            median: quantile(buckets, 0.5),
            total: all.total,
            first: all.first,
        }
    }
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

/// Any number of lengths, in 145 KiB.
#[derive(Clone, Debug)]
pub struct Lengths {
    buckets: Box<[Bucket]>,
    /// The buckets that hold any, in no order.
    used: Vec<usize>,
}

impl Default for Lengths {
    fn default() -> Self {
        Self {
            buckets: vec![Bucket::default(); BUCKETS].into(),
            used: Vec::new(),
        }
    }
}

impl Lengths {
    /// Takes one length, which begins at tick `at`.
    #[inline]
    pub fn add(&mut self, length: i64, at: i64) {
        let length = length.max(0);
        let one = Bucket {
            count: 1,
            least: length,
            most: length,
            total: length,
            first: at,
        };
        self.merge_at(bucket_of(length), &one);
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
    }

    pub fn clear(&mut self) {
        for i in self.used.drain(..) {
            self.buckets[i] = Bucket::default();
        }
    }

    /// The buckets that hold any, the shortest lengths first.
    pub(crate) fn sorted(&self) -> Vec<Bucket> {
        let mut used = self.used.clone();
        used.sort_unstable();
        used.iter().map(|&i| self.buckets[i]).collect()
    }

    /// Every class, the shortest first. A length unlike any other is a class of its own.
    pub fn classes(&self) -> Vec<Class> {
        self.sorted()
            .chunk_by(|a, b| b.least - a.most <= a.most / 25 + 1)
            .map(Class::of)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
