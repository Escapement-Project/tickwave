//! The density ladder: how many items start where on the axis, at a ladder of bucket sizes, which a
//! zoomed-out track draws in place of its items, and where a window finds the items it meets.

use escapement_tickwave_decode::{Closed, Id, Item, KindId, Schema, Tick};
use escapement_tickwave_view::format::decode_record as rec;
use escapement_tickwave_view::format::mapping::Mapping;
use std::collections::BTreeMap;

use crate::{closed_condition, condition};

/// Items narrower than this, on average, are drawn as density.
const CROWDED: f32 = 3.0;

/// One level of a density ladder: counts of items starting in each bucket of `2^shift` axis
/// ticks, from bucket `first`, and how many of them are conditions. `marked` is empty until a
/// bucket marks one, as few do, and then as long as `counts`.
#[derive(Clone, Debug)]
struct Level {
    shift: u8,
    first: i64,
    counts: Vec<u32>,
    marked: Vec<u32>,
}

impl Level {
    /// Sum the same aligned groups as a full ladder, including its u32 saturation
    /// per group. A column touching part of a group counts it all.
    fn compact_count(&self, mut at: usize, from: i64, to: i64) -> (u64, u64) {
        let first = i128::from(self.first);
        let last = first + self.counts.len() as i128 - 1;
        let shift = usize::from(self.shift) + at;
        let mut a = (i128::from(from) >> shift).max(first >> at);
        let mut b = ((i128::from(to) - 1) >> shift).min(last >> at);
        let mut totals = (0, 0);
        while a <= b {
            let mut add = |bucket: i128| {
                let edge =
                    |j: i128| ((j << at) - first).clamp(0, self.counts.len() as i128) as usize;
                let (lo, hi) = (edge(bucket), edge(bucket + 1));
                let n = self.counts[lo..hi]
                    .iter()
                    .copied()
                    .fold(0u32, u32::saturating_add);
                totals.0 += u64::from(n);
                totals.1 += self.marked_in(lo, hi).min(u64::from(u32::MAX));
            };
            if (last >> at) - (first >> at) <= 1 {
                for j in a..=b {
                    add(j);
                }
                break;
            }
            if a & 1 == 1 {
                add(a);
                a += 1;
            }
            if b & 1 == 0 {
                add(b);
                b -= 1;
            }
            a >>= 1;
            b >>= 1;
            at += 1;
        }
        totals
    }

    /// Widens the level to hold buckets `lo..=hi`.
    fn cover(&mut self, lo: i64, hi: i64) {
        if lo < self.first {
            let n = (self.first - lo) as usize;
            self.counts.splice(0..0, std::iter::repeat_n(0, n));
            if !self.marked.is_empty() {
                self.marked.splice(0..0, std::iter::repeat_n(0, n));
            }
            self.first = lo;
        }
        let len = (hi - self.first + 1) as usize;
        if len > self.counts.len() {
            self.counts.resize(len, 0);
            if !self.marked.is_empty() {
                self.marked.resize(len, 0);
            }
        }
    }

    /// The conditions bucket `k` marks.
    #[inline]
    fn marked_at(&self, k: usize) -> u32 {
        self.marked.get(k).copied().unwrap_or(0)
    }

    /// The conditions buckets `a..b` mark.
    #[inline]
    fn marked_in(&self, a: usize, b: usize) -> u64 {
        (self.marked.get(a..b)).map_or(0, |m| m.iter().map(|&x| u64::from(x)).sum())
    }

    /// Sets bucket `k`'s marks to `n`, holding marks first where `n` is the first.
    fn set_marked(&mut self, k: usize, n: u32) {
        if self.marked.is_empty() {
            if n == 0 || k >= self.counts.len() {
                return;
            }
            self.marked = vec![0; self.counts.len()];
        }
        if let Some(m) = self.marked.get_mut(k) {
            *m = n;
        }
    }

    /// Adds `n` marks to bucket `k`.
    fn add_marked(&mut self, k: usize, n: u32) {
        let m = self.marked_at(k).saturating_add(n);
        self.set_marked(k, m);
    }

    /// Adds `n` starts at axis tick `start`, and `m` conditions, to the bucket that holds it, and
    /// nothing where no bucket of it does.
    #[inline]
    fn add(&mut self, start: i64, n: u32, m: u32) {
        let k = (start >> self.shift) - self.first;
        let Some(k) = usize::try_from(k).ok().filter(|&k| k < self.counts.len()) else {
            return;
        };
        self.counts[k] = self.counts[k].saturating_add(n);
        if m > 0 {
            self.add_marked(k, m);
        }
    }

    /// The level above it: each bucket the sum of two of its own.
    fn above(&self) -> Self {
        let first = self.first >> 1;
        let len = ((self.first + self.counts.len() as i64 - 1) >> 1) - first + 1;
        let mut next = Self {
            shift: self.shift + 1,
            first,
            counts: vec![0; len as usize],
            marked: match self.marked.is_empty() {
                true => vec![],
                false => vec![0; len as usize],
            },
        };
        for (k, &c) in self.counts.iter().enumerate() {
            let j = (((self.first + k as i64) >> 1) - first) as usize;
            next.counts[j] = next.counts[j].saturating_add(c);
        }
        for (k, &m) in self.marked.iter().enumerate() {
            let j = (((self.first + k as i64) >> 1) - first) as usize;
            next.marked[j] = next.marked[j].saturating_add(m);
        }
        next
    }

    fn shrink(&mut self) {
        self.counts.shrink_to_fit();
        self.marked.shrink_to_fit();
    }
}

/// An item a density holds apart, with its span on the axis: a long one, or one open when it was
/// counted. `marked` says whether it was counted as a condition, and `drives` whether it held a
/// field some role drives once closed.
#[derive(Clone, Copy, Debug)]
struct Held {
    id: Id,
    start: i64,
    end: Option<i64>,
    marked: bool,
    drives: bool,
}

/// A closed item shorter than `Density::long` with a field some role drives, and its span on the
/// axis: what `driving` walks for a view's driver paint, where `meeting` walks every item.
#[derive(Clone, Copy, Debug)]
struct Driving {
    id: Id,
    start: i64,
    end: i64,
}

/// Whether `item` holds a field some role drives over a span of its own.
fn drives(item: &Item) -> bool {
    (item.fields.iter()).any(|f| f.span.is_some() && f.driver.is_some())
}

/// Which items, by anchor, a density has counted.
#[derive(Clone, Copy, Debug, Default)]
enum Counted {
    #[default]
    None,
    Before(Tick),
    All,
}

/// Levels of buckets, finest first, each a shift coarser than the one below it, a bucket the sum
/// of the two below it once carried.
#[derive(Clone, Debug, Default)]
struct Ladder {
    levels: Vec<Level>,
}

impl Ladder {
    /// Widens it to hold starts `lo..=hi`: coarser levels on top until one holds them in two
    /// buckets, and the finest dropped while it would hold more than `at_most`. A ladder not yet
    /// built starts from a finest level of `2^base` axis ticks a bucket.
    fn widen_from(&mut self, lo: i64, hi: i64, base: u8, at_most: usize) {
        let need = |l: &Level| (hi >> l.shift) - (lo >> l.shift) + 1;
        if self.levels.is_empty() {
            self.levels.push(Level {
                shift: base,
                first: lo >> base,
                counts: vec![0],
                marked: vec![],
            });
        }
        while let Some(top) = self.levels.last().filter(|l| need(l) > 2) {
            let next = top.above();
            self.levels.push(next);
        }
        while self.levels.len() > 1 && need(&self.levels[0]) > at_most as i64 {
            self.levels.remove(0);
        }
        for l in &mut self.levels {
            l.cover(lo >> l.shift, hi >> l.shift);
        }
    }

    /// The finest level `widen_from` builds, alone: `2^base` axis ticks a bucket, or coarser
    /// while that would hold more than `at_most` buckets.
    fn finest_from(&mut self, lo: i64, hi: i64, base: u8, at_most: usize) {
        let need = |shift: u8| (hi >> shift) - (lo >> shift) + 1;
        let mut shift = base;
        while shift < 63 && need(shift) > at_most as i64 {
            shift += 1;
        }
        self.levels = vec![Level {
            shift,
            first: lo >> shift,
            counts: vec![0; need(shift) as usize],
            marked: vec![],
        }];
    }

    /// Counts `n` starts at axis tick `start` at the finest level, `m` of them conditions, and
    /// returns its bucket there; the levels above owe a `carry`.
    #[inline]
    fn add(&mut self, start: i64, n: u32, m: u32) -> Option<i64> {
        let l = self.levels.first_mut()?;
        let at = start >> l.shift;
        let k = (at - l.first) as usize;
        if let Some(c) = l.counts.get_mut(k) {
            *c = c.saturating_add(n);
            if m > 0 {
                l.add_marked(k, m);
            }
        }
        Some(at)
    }

    /// Sums the finest level's buckets `a..=b`, changed since, into the levels above.
    fn carry(&mut self, mut a: i64, mut b: i64) {
        for k in 1..self.levels.len() {
            (a, b) = (a >> 1, b >> 1);
            let (below, above) = self.levels.split_at_mut(k);
            let (from, to) = (&below[k - 1], &mut above[0]);
            let lo = a.max(to.first);
            let hi = b.min(to.first + to.counts.len() as i64 - 1);
            if lo > hi {
                continue;
            }
            let range = (lo - to.first) as usize..=(hi - to.first) as usize;
            pairs(&from.counts, from.first, &mut to.counts[range.clone()], lo);
            // Marks go up only from a level that has them, and a level above takes them on only
            // where the pairs it sums hold one.
            if from.marked.is_empty() {
                if !to.marked.is_empty() {
                    to.marked[range].fill(0);
                }
                continue;
            }
            if to.marked.is_empty() {
                let i = |j: i64| usize::try_from(j - from.first).unwrap_or(0);
                let under = from
                    .marked
                    .get(i(2 * lo)..i(2 * hi + 2).min(from.marked.len()));
                if under.is_none_or(|m| m.iter().all(|&x| x == 0)) {
                    continue;
                }
                to.marked = vec![0; to.counts.len()];
            }
            pairs(&from.marked, from.first, &mut to.marked[range], lo);
        }
    }

    /// `carry` over its whole finest level.
    fn carry_all(&mut self) {
        if let Some(l) = self.levels.first() {
            let first = l.first;
            self.carry(first, first + l.counts.len() as i64 - 1);
        }
    }

    /// Adds `n` to every level's count at `at`, as a carry would after counting them at the
    /// finest.
    fn add_all(&mut self, at: i64, n: u32) {
        for l in &mut self.levels {
            l.add(at, n, 0);
        }
    }

    /// Adds `marked` conditions to every level at `at`, a start already counted.
    fn mark(&mut self, at: i64, marked: u32) {
        for l in &mut self.levels {
            let k = ((at >> l.shift) - l.first) as usize;
            l.add_marked(k, marked);
        }
    }

    fn shrink(&mut self) {
        for l in &mut self.levels {
            l.shrink();
        }
        self.levels.shrink_to_fit();
    }

    /// The coarsest level whose buckets are no wider than `per`, else the finest; none before a
    /// level is built.
    #[inline]
    fn level(&self, per: f64) -> Option<usize> {
        if let [fine] = self.levels.as_slice() {
            // A compact overview omits the upper levels. Stop where widen_from would
            // have stopped, even when a column is wider than the whole track.
            let mut first = fine.first;
            let mut last = first + (fine.counts.len() as i64 - 1);
            let mut at = 0;
            while last - first > 1 && ((1u128 << (usize::from(fine.shift) + at + 1)) as f64) <= per
            {
                first >>= 1;
                last >>= 1;
                at += 1;
            }
            return Some(at);
        }
        (0..self.levels.len())
            .rev()
            .find(|&k| ((1u128 << self.levels[k].shift) as f64) <= per)
            .or((!self.levels.is_empty()).then_some(0))
    }

    /// Starts in `[from, to)` and how many are conditions, at level `at`.
    #[inline]
    fn count_at(&self, at: usize, from: i64, to: i64) -> (u64, u64) {
        if let [fine] = self.levels.as_slice()
            && fine.counts.len() > 2
        {
            return fine.compact_count(at, from, to);
        }
        let shift = self.levels[at].shift;
        // Buckets `a..b` of that level, by their index from zero. A level's bucket is the sum of
        // two of the level below's, so each level takes the odd one at either end, and the rest
        // the level above holds.
        let (mut a, mut b) = (from >> shift, ((to - 1) >> shift) + 1);
        let (mut c, mut m) = (0u64, 0u64);
        for (k, l) in self.levels[at..].iter().enumerate() {
            (a, b) = (a.max(l.first), b.min(l.first + l.counts.len() as i64));
            if a >= b {
                break;
            }
            let i = |j: i64| (j - l.first) as usize;
            if at + k + 1 == self.levels.len() {
                c += l.counts[i(a)..i(b)]
                    .iter()
                    .map(|&x| u64::from(x))
                    .sum::<u64>();
                m += l.marked_in(i(a), i(b));
                break;
            }
            if a & 1 == 1 {
                c += u64::from(l.counts[i(a)]);
                m += u64::from(l.marked_at(i(a)));
                a += 1;
            }
            if b & 1 == 1 {
                b -= 1;
                c += u64::from(l.counts[i(b)]);
                m += u64::from(l.marked_at(i(b)));
            }
            (a, b) = (a >> 1, b >> 1);
        }
        (c, m)
    }

    /// Its finest level's nearest bucket that counts a start, by the ticks it spans: the first
    /// that ends after `at` where `next`, else the last that starts before it.
    fn nearest(&self, at: i64, next: bool) -> Option<std::ops::Range<i64>> {
        let l = self.levels.first()?;
        let span = |j: usize| {
            let start = (l.first + j as i64) << l.shift;
            start..start.saturating_add(1 << l.shift)
        };
        // By place in the level: the bucket `at` lies in, and the last that starts before it.
        let len = l.counts.len() as i64;
        if next {
            let from = ((at >> l.shift) - l.first).clamp(0, len) as usize;
            (from..l.counts.len()).find(|&j| l.counts[j] > 0).map(span)
        } else {
            let to = ((at.saturating_sub(1) >> l.shift) - l.first + 1).clamp(0, len) as usize;
            (0..to).rev().find(|&j| l.counts[j] > 0).map(span)
        }
    }

    /// Its finest level's buckets that aren't 0, each at the tick it starts at, in order: what
    /// `Counts::Few` keeps, counted by bucket as the levels count them.
    fn finest_starts(&self) -> Vec<(i64, u32)> {
        let Some(l) = self.levels.first() else {
            return vec![];
        };
        (l.counts.iter().enumerate())
            .filter(|&(_, &n)| n > 0)
            .map(|(k, &n)| ((l.first + k as i64) << l.shift, n))
            .collect()
    }

    /// Its levels' counts, without their marks.
    fn counts_only(&self) -> Self {
        let levels = (self.levels.iter())
            .map(|l| Level {
                marked: vec![],
                ..l.clone()
            })
            .collect();
        Self { levels }
    }

    /// Levels of `like`'s shifts and spans, every bucket 0.
    fn shaped_like(like: &Ladder) -> Self {
        let levels = (like.levels.iter())
            .map(|l| Level {
                shift: l.shift,
                first: l.first,
                counts: vec![0; l.counts.len()],
                marked: vec![],
            })
            .collect();
        Self { levels }
    }

    /// The bytes its levels hold.
    fn bytes(&self) -> usize {
        use std::mem::size_of;
        (self.levels.iter())
            .map(|l| (l.counts.capacity() + l.marked.capacity()) * size_of::<u32>())
            .sum::<usize>()
            + self.levels.capacity() * size_of::<Level>()
    }
}

/// The most starts a row keeps apart by tick, `Counts::Few`, before it counts them in levels of
/// its own: few enough that a frame's columns walk them all at little cost.
const FEW_AT_MOST: usize = 4096;

/// How a row counts where its items start, or where its conditions do.
#[derive(Clone, Debug, Default)]
enum Counts {
    #[default]
    Empty,
    /// The density's ladder's counts, which are the row's: every item counted there is the row's,
    /// and the row has no other. Never a row's conditions.
    Shared,
    /// Each start counted, by its axis tick, in order, and how many start there.
    Few(Vec<(i64, u32)>),
    /// Levels of the row's own, their counts its starts, their marks unused.
    Own(Ladder),
}

impl Counts {
    fn bytes(&self) -> usize {
        match self {
            Self::Few(v) => v.capacity() * std::mem::size_of::<(i64, u32)>(),
            Self::Own(l) => l.bytes(),
            Self::Empty | Self::Shared => 0,
        }
    }

    fn shrink(&mut self) {
        match self {
            Self::Few(v) => v.shrink_to_fit(),
            Self::Own(l) => l.shrink(),
            Self::Empty | Self::Shared => {}
        }
    }

    /// `n` more at axis tick `t`, kept apart while no more than `few` ticks hold one; past that,
    /// in levels of their own, shaped as `like` is, that owe a `carry` over the bucket `t` lies in,
    /// as the density's do.
    fn add(&mut self, t: i64, n: u32, like: &Ladder, few: usize) {
        match self {
            Self::Empty => *self = Self::Few(vec![(t, n)]),
            // The ladder counts it.
            Self::Shared => {}
            Self::Few(v) => {
                let at = v.partition_point(|&(x, _)| x <= t);
                match at.checked_sub(1).map(|k| &mut v[k]) {
                    Some((x, m)) if *x == t => *m = m.saturating_add(n),
                    _ => v.insert(at, (t, n)),
                }
                if v.len() > few {
                    let mut own = Ladder::shaped_like(like);
                    for &(x, m) in v.iter() {
                        own.add(x, m, 0);
                    }
                    own.carry_all();
                    *self = Self::Own(own);
                }
            }
            Self::Own(l) => {
                l.add(t, n, 0);
            }
        }
    }

    /// How many in `[from, to)`, at `level` of the ladder it counts in where it is levels; where it
    /// keeps them apart, those in the buckets of `2^shift` ticks the range meets, as levels at that
    /// shift count them.
    #[inline]
    fn count(
        &self,
        ladder: &Ladder,
        level: Option<usize>,
        shift: Option<u8>,
        from: i64,
        to: i64,
    ) -> u64 {
        match (self, level) {
            (Self::Few(v), _) => {
                // By bucket index, which rises with the tick: no bound overflows.
                let s = shift.unwrap_or(0);
                let (lo, hi) = (from >> s, (to - 1) >> s);
                let a = v.partition_point(|&(x, _)| x >> s < lo);
                let b = v.partition_point(|&(x, _)| x >> s <= hi);
                v[a..b.max(a)].iter().map(|&(_, n)| u64::from(n)).sum()
            }
            (Self::Shared, Some(at)) => ladder.count_at(at, from, to).0,
            (Self::Own(l), Some(at)) => l.count_at(at, from, to).0,
            _ => 0,
        }
    }

    /// Where its nearest start lies at or past `at` where `next`, else before it: from its tick,
    /// a bucket of `ladder`'s finest level long, where it keeps them apart (an overview keeps each
    /// bucket's start, a tally each item's), else the finest bucket of the levels that count it.
    fn nearest(&self, ladder: &Ladder, at: i64, next: bool) -> Option<std::ops::Range<i64>> {
        match self {
            Self::Few(v) => {
                let wide = ladder.levels.first().map_or(1, |l| 1i64 << l.shift);
                // The first that ends after `at`, or the last that starts before it.
                let (x, _) = match next {
                    true => v.get(v.partition_point(|&(x, _)| x.saturating_add(wide) <= at))?,
                    false => v.get(v.partition_point(|&(x, _)| x < at).checked_sub(1)?)?,
                };
                Some(*x..x.saturating_add(wide))
            }
            Self::Shared => ladder.nearest(at, next),
            Self::Own(l) => l.nearest(at, next),
            Self::Empty => None,
        }
    }

    /// The level a frame of columns `per` ticks wide counts it at, in `ladder` where it is shared.
    fn level(&self, ladder: &Ladder, per: f64) -> Option<usize> {
        match self {
            Self::Shared => ladder.level(per),
            Self::Own(l) => l.level(per),
            Self::Empty | Self::Few(_) => None,
        }
    }
}

/// A row of an analysis's track, as a density counts it: where its items start, and where its
/// conditions do.
#[derive(Clone, Debug, Default)]
struct Row {
    starts: Counts,
    marks: Counts,
}

/// The levels a frame reads row `r` at, from `Density::row_scale`, for `Density::row_count`: each
/// count's own, and for starts kept apart, the shift of the ladder's level at that scale, whose
/// buckets they are counted by.
#[derive(Clone, Copy, Debug)]
pub struct RowScale {
    starts: Option<usize>,
    marks: Option<usize>,
    shift: Option<u8>,
}

/// How many items start where, on the axis, at a ladder of bucket sizes: what a zoomed-out
/// track draws. It grows with its store (`grow`), counting each item once, so a frame costs
/// nothing past the columns drawn and a snapshot only what it added. Its ladder counts the items
/// that are no part of another, which decide where a track is crowded. A part lies within its
/// item, so counting it there would turn a decoder that emits parts to density sooner than one
/// that doesn't. Each row of the analysis's schema counts every item of its kinds, parts included,
/// which the track draws in that row's lanes: apart while they are few, in the ladder where they
/// are the ladder's own, else in levels of the row's own. Conditions are marked wherever they are,
/// parts included, in the ladder and in their row.
#[derive(Clone, Debug)]
pub struct Density {
    ladder: Ladder,
    /// Each row's, in order of row. In a density that grows, each row's levels are those `ladder`
    /// holds, of the same shifts and spans, so a carry over the ladder's buckets is a carry over
    /// theirs.
    rows: Vec<Row>,
    /// The items with no parent the ladder's buckets count.
    tops_counted: u64,
    /// The most ticks a row keeps its starts apart at: `FEW_AT_MOST`.
    few_at_most: usize,
    /// Each row's number in the schema, by its place in `rows`.
    row_numbers: Vec<usize>,
    /// Each kind's row, by its place in `rows`.
    row_of: Vec<u8>,
    /// Whether each kind is a summary kind, by kind.
    summary: Vec<bool>,
    /// The first and last start counted, on the axis.
    lo: i64,
    hi: i64,
    /// The longest closed item of a kind not a summary kind, in axis ticks: where it is a few
    /// points wide, the items crowd. A summary kind's items draw at every zoom (`summary_rows`), so
    /// a session's length doesn't keep its transfers from crowding.
    longest: i64,
    /// All unresolved boxes share the same drawing limit. Their union lets every
    /// consumer make the same length decision without walking the store per frame.
    unresolved: Option<(i64, i64)>,
    items: u64,
    /// The items counted that are no part of another.
    top: u64,
    /// Where it is a decode record's overview, the shift of its finest level's buckets, the
    /// record's or coarser where that held more than `FINEST`: it can't say where within one an
    /// item starts, so a window whose columns are narrower is crowded, for a view to derive.
    finest: Option<u8>,
    /// Where a window finds its items: closed ones shorter than `2^(long - 1)` ticks start at
    /// most `reach` before it, and the rest are held in `held`, in id order, so a few long items
    /// do not make every window walk back as far as they reach. `long` only rises: lowering it
    /// would need the spans of short items, which are not kept.
    long: u32,
    reach: i64,
    held: Vec<Held>,
    /// The closed short items counted that hold a driven field, in id order. A field's span lies
    /// within its item's, so these are every item a window's paint can come from, with `held`.
    driving: Vec<Driving>,
    /// Closed items counted, by length class: what `long` is chosen from.
    classes: [u64; 65],
    counted: Counted,
    /// Where it counts starts in buckets, on the axis, where it counts them only there: a window
    /// chain's axis. Every item counted is found by `meeting` wherever it starts.
    within: Option<(i64, i64)>,
    /// Where `within` is given, the first and last start of every item counted, in buckets or not:
    /// `long` is chosen by how thickly the items it holds lie, not the starts it buckets alone.
    spread: Option<(i64, i64)>,
    /// The most buckets the finest level holds: `FINEST`, or `WINDOW_FINEST` over a window
    /// chain's axis.
    finest_at_most: usize,
}

/// The most buckets the finest level holds.
const FINEST: usize = 1 << 20;

/// The most buckets the finest level of a window chain's density holds over its axis: 2^17, a few
/// dozen to a column of a wide view of the window the chain was derived for, its axis three
/// windows wide.
const WINDOW_FINEST: usize = 1 << 17;

impl Density {
    /// The bytes its vectors hold, and for each level of its ladder its shift, its buckets and how
    /// many of them hold an item: what a measurement of a view's memory reads.
    pub fn heap(&self) -> (usize, Vec<(u8, usize, usize)>) {
        use std::mem::size_of;
        let levels = (self.ladder.levels.iter())
            .map(|l| {
                let filled = l.counts.iter().filter(|&&c| c > 0).count();
                (l.shift, l.counts.len(), filled)
            })
            .collect();
        let bytes = self.ladder.bytes()
            + (self.rows.iter())
                .map(|r| r.starts.bytes() + r.marks.bytes())
                .sum::<usize>()
            + self.rows.capacity() * size_of::<Row>()
            + self.held.capacity() * size_of::<Held>()
            + self.driving.capacity() * size_of::<Driving>();
        (bytes, levels)
    }

    /// Its ladder's buckets over every level, and how many of them mark a condition.
    pub fn marks(&self) -> (usize, usize) {
        let levels = &self.ladder.levels;
        let buckets = levels.iter().map(|l| l.marked.len()).sum();
        let marked = (levels.iter())
            .map(|l| l.marked.iter().filter(|&&m| m > 0).count())
            .sum();
        (buckets, marked)
    }
}

/// Sets each of `to`, the buckets of a level from bucket `lo`, to the sum of the two below it in
/// `from`, the level below from its bucket `first`: bucket `j` above sums `2j` and `2j + 1` below,
/// one outside `from` counting 0.
fn pairs(from: &[u32], first: i64, mut to: &mut [u32], lo: i64) {
    let below = |i: i64| (usize::try_from(i).ok()).and_then(|i| from.get(i)).copied();
    // A bucket whose pair begins before `from`, as where `first` is odd.
    let mut i = 2 * lo - first;
    while i < 0 {
        let Some((x, rest)) = to.split_first_mut() else {
            return;
        };
        *x = below(i)
            .unwrap_or(0)
            .saturating_add(below(i + 1).unwrap_or(0));
        (to, i) = (rest, i + 2);
    }
    let (pairs, last) = from.get(i as usize..).unwrap_or(&[]).as_chunks::<2>();
    let mut out = to.iter_mut();
    // Pairs first: a zip takes from its first iterator before it finds the second ended.
    for (&[x, y], o) in pairs.iter().zip(&mut out) {
        *o = x.saturating_add(y);
    }
    // The last bucket below alone, where `from` ends between a pair, then none.
    let mut last = last.iter().copied();
    for o in out {
        *o = last.next().unwrap_or(0);
    }
}

/// The most items a density holds apart as long.
const LONG_AT_MOST: u64 = 1 << 16;

/// An item's length class: lengths from `2^(k-1)` up to `2^k` are class `k`.
#[inline]
fn class(len: i64) -> u32 {
    64 - len.max(0).leading_zeros()
}

/// The class from which items are held apart: the one that makes a window's walk least, about the
/// items starting within reach of it plus every held one, with `classes` closed and `open` open
/// over `span` axis ticks.
fn pick_long(classes: &[u64; 65], open: u64, span: u128) -> u32 {
    let n = classes.iter().sum::<u64>() + open;
    let per_tick = n as f64 / span.max(1) as f64;
    let (mut long, mut least, mut above) = (65u32, f64::INFINITY, open);
    for k in (0..=65u32).rev() {
        if k < 65 {
            above += classes[k as usize];
        }
        if above > LONG_AT_MOST {
            break;
        }
        let reach = if k == 0 { 0.0 } else { 2f64.powi(k as i32 - 1) };
        let cost = per_tick * 2.0 * reach + above as f64;
        if cost < least {
            (long, least) = (k, cost);
        }
    }
    long
}

impl Default for Density {
    fn default() -> Self {
        Self {
            ladder: Ladder::default(),
            rows: vec![],
            tops_counted: 0,
            few_at_most: FEW_AT_MOST,
            row_numbers: vec![],
            row_of: vec![],
            summary: vec![],
            lo: 0,
            hi: 0,
            longest: 0,
            unresolved: None,
            items: 0,
            top: 0,
            finest: None,
            long: 0,
            reach: 0,
            held: vec![],
            driving: vec![],
            classes: [0; 65],
            counted: Counted::None,
            within: None,
            spread: None,
            finest_at_most: FINEST,
        }
    }
}

impl Density {
    /// An empty density of an analysis of `schema`: a ladder for each row its kinds take. The
    /// default has none, and counts no row.
    pub fn new(schema: &Schema) -> Self {
        let mut rows: Vec<usize> = schema.kinds.iter().map(|k| k.row).collect();
        rows.sort_unstable();
        rows.dedup();
        let place = |row: usize| rows.iter().position(|&r| r == row).unwrap_or(0) as u8;
        Self {
            row_of: schema.kinds.iter().map(|k| place(k.row)).collect(),
            summary: schema.kinds.iter().map(|k| k.summary).collect(),
            rows: vec![Row::default(); rows.len()],
            row_numbers: rows,
            ..Self::default()
        }
    }

    /// The density of a window chain's store, its buckets over the chain's `axis` alone: the
    /// view draws the chain only where its axis meets the window, and the chain's items can start
    /// long before it, as far back as its checkpoint.
    pub fn within(schema: &Schema, axis: &std::ops::Range<i64>) -> Self {
        Self {
            within: Some((axis.start, axis.end)),
            finest_at_most: WINDOW_FINEST,
            ..Self::new(schema)
        }
    }

    /// Whether it counts an item starting at `start` in its buckets.
    fn holds(&self, start: i64) -> bool {
        self.within.is_none_or(|(a, b)| a <= start && start < b)
    }

    /// The span `long` is chosen over: `lo` to `hi`, the first and last start it buckets; or where
    /// it buckets only those `within` its axis, `spread`, the first and last of every start
    /// counted.
    fn span(&self, spread: Option<(i64, i64)>, lo: i64, hi: i64) -> u128 {
        match self.within {
            None => hi.saturating_sub(lo) as u128,
            Some(_) => spread.map_or(0, |(a, b)| b.saturating_sub(a) as u128),
        }
    }

    /// The place in `rows` of kind `kind`'s row.
    #[inline]
    fn row(&self, kind: KindId) -> Option<usize> {
        self.row_of
            .get(usize::from(kind.0))
            .map(|&r| usize::from(r))
    }

    /// The ladder of `items`, of an analysis of `schema`, placed on the axis by `map`, with
    /// `marked` saying which are conditions. It counts every item there, so `grow` only settles
    /// those still open.
    pub fn of(
        schema: &Schema,
        items: &BTreeMap<Id, Item>,
        map: &Mapping,
        marked: impl Fn(&Item) -> bool,
    ) -> Self {
        let mut d = Self::new(schema);
        d.take(items, map, &marked, std::ops::Bound::Unbounded);
        d
    }

    /// The ladder of a decode record's density overview of an analysis of `schema` (FORMAT.md,
    /// "Density overview"), with `summaries`, the analysis's summary items, which the overview
    /// leaves out, counted as `of` counts items, placed on the axis by `map`. Its finest level is
    /// at the coarsest of the record's rows' shifts, or coarser where that would hold more than
    /// `FINEST` buckets, and so is each row's.
    pub fn overview(
        schema: &Schema,
        record: &impl rec::DensityWalk,
        summaries: &BTreeMap<Id, Item>,
        map: &Mapping,
    ) -> Self {
        Self::overview_built(schema, record, summaries, map, true)
    }

    /// As `overview`, its finest levels alone, without the ladders of coarser levels above them,
    /// and without their memory or the building of them. It counts a window's items and decides
    /// which windows it draws as `overview` does; a column it draws sums the finest buckets under
    /// it, where the ladder takes a coarser level's. For a view that shows a few items, and draws
    /// a crowded window rarely.
    pub fn overview_finest(
        schema: &Schema,
        record: &impl rec::DensityWalk,
        summaries: &BTreeMap<Id, Item>,
        map: &Mapping,
    ) -> Self {
        Self::overview_built(schema, record, summaries, map, false)
    }

    fn overview_built(
        schema: &Schema,
        record: &impl rec::DensityWalk,
        summaries: &BTreeMap<Id, Item>,
        map: &Mapping,
        ladder: bool,
    ) -> Self {
        let mut d = Self::new(schema);
        let rows = record.rows();
        // Each of the record's rows' place in `d.rows`; the reader held each to a row of the
        // schema.
        let place: Vec<Option<usize>> = (rows.iter())
            .map(|r| (d.row_numbers.iter()).position(|&n| n == usize::from(r.row)))
            .collect();
        // Bucket `j`'s start on the axis at shift `s`, `j << s`, past `i64::MAX` held there: a
        // multiply that checks for overflow is a call into compiler-rt on wasm32, once a bucket.
        let at = |j: u64, s: u8| match i64::try_from(j) {
            Ok(j) if j <= i64::MAX >> s => j << s,
            _ => i64::MAX,
        };
        let axis = |t: Tick| map.axis_saturating(t);
        use rec::CountOf::{Children, Conditions, Tops};
        // What each row holds, from its buckets and its summaries: its span on the axis, how many
        // buckets or summaries hold its starts and its conditions, and whether any of its items
        // have no parent, and any have one.
        #[derive(Clone, Copy, Default)]
        struct Seen {
            span: Option<(i64, i64)>,
            starts: u64,
            marks: u64,
            tops: bool,
            children: bool,
        }
        let mut seen = vec![Seen::default(); d.rows.len()];
        let widen = |s: &mut Seen, t: i64| {
            s.span = Some(s.span.map_or((t, t), |(a, b)| (a.min(t), b.max(t))));
        };
        for (r, p) in rows.iter().zip(&place) {
            let Some(s) = p.map(|p| &mut seen[p]) else {
                continue;
            };
            if let Some((a, b)) = r.span {
                widen(s, at(a, r.shift));
                widen(s, at(b, r.shift));
            }
            let b = |of: rec::CountOf| r.buckets[of as usize];
            s.starts += b(Tops) + b(Children);
            s.marks += b(Conditions);
            s.tops |= b(Tops) > 0;
            s.children |= b(Children) > 0;
        }
        for i in summaries.values() {
            if let Some(p) = d.row(i.id.kind) {
                let s = &mut seen[p];
                widen(s, axis(i.start));
                s.starts += 1;
                s.marks += u64::from(condition(i));
                s.tops |= i.parent.is_none();
                s.children |= i.parent.is_some();
            }
        }
        let span =
            (seen.iter().filter_map(|s| s.span)).reduce(|(a, b), (x, y)| (a.min(x), b.max(y)));
        let Some((lo, hi)) = span else {
            d.counted = Counted::All;
            return d;
        };
        let (mut classes, mut open) = ([0u64; 65], 0);
        for i in summaries.values() {
            match i.end {
                Some(e) => classes[class(axis(e).saturating_sub(axis(i.start))) as usize] += 1,
                None => open += 1,
            }
        }
        d.raise_long(pick_long(&classes, open, hi.saturating_sub(lo) as u128));
        (d.lo, d.hi) = (lo, hi);
        let base = rows.iter().map(|r| r.shift).max().unwrap_or(0);
        let at_most = d.finest_at_most;
        let build = |l: &mut Ladder, (a, b): (i64, i64), base: u8| match ladder {
            true => l.widen_from(a, b, base, at_most),
            false => l.finest_from(a, b, base, at_most),
        };
        build(&mut d.ladder, (lo, hi), base);
        // Each row's starts in the ladder where they are its own, it alone holding items with no
        // parent and holding no other; apart where few; else in levels of the row's own, of the
        // ladder's shifts and spans, so a frame counts the row by the buckets it counts the ladder
        // by. Its conditions likewise, never in the ladder.
        let shift = d.ladder.levels[0].shift;
        let with_tops = seen.iter().filter(|s| s.tops).count();
        let counts = |n: u64, span: Option<(i64, i64)>| match (n, span) {
            (0, _) | (_, None) => Counts::Empty,
            (n, _) if n <= d.few_at_most as u64 => Counts::Few(Vec::with_capacity(n as usize)),
            (_, Some(_)) => Counts::Own(Ladder::shaped_like(&d.ladder)),
        };
        for (row, s) in d.rows.iter_mut().zip(&seen) {
            row.starts = match s.tops && !s.children && with_tops == 1 {
                true => Counts::Shared,
                false => counts(s.starts, s.span),
            };
            row.marks = counts(s.marks, s.span);
        }
        let (mut items, mut tops) = (0u64, 0u64);
        let (top, by_row) = (&mut d.ladder.levels[0], &mut d.rows);
        let into = |c: &mut Counts, t: i64, n: u32| match c {
            Counts::Few(v) => v.push((t, n)),
            Counts::Own(l) => l.levels[0].add(t, n, 0),
            Counts::Empty | Counts::Shared => {}
        };
        record.walk(|r, of, j, n| {
            let (Some(Some(p)), Some(s)) = (place.get(r), rows.get(r)) else {
                return;
            };
            let row = &mut by_row[*p];
            let start = at(j, s.shift);
            let n = u32::try_from(n).unwrap_or(u32::MAX);
            match of {
                Conditions => {
                    top.add(start, 0, n);
                    into(&mut row.marks, start, n);
                }
                Tops => {
                    top.add(start, n, 0);
                    into(&mut row.starts, start, n);
                    items += u64::from(n);
                    tops += u64::from(n);
                }
                Children => {
                    into(&mut row.starts, start, n);
                    items += u64::from(n);
                }
            }
        });
        // A row's two counts of starts each come in order, one after the other: merged by tick.
        for row in &mut d.rows {
            for c in [&mut row.starts, &mut row.marks] {
                if let Counts::Few(v) = c {
                    v.sort_unstable_by_key(|&(t, _)| t);
                    v.dedup_by(|(t, n), (u, m)| {
                        let same = t == u;
                        if same {
                            *m = m.saturating_add(*n);
                        }
                        same
                    });
                }
            }
        }
        (d.items, d.top, d.tops_counted) = (d.items + items, d.top + tops, tops);
        for i in summaries.values() {
            d.add(i, &axis, &condition);
        }
        if ladder {
            d.ladder.carry_all();
            for r in &mut d.rows {
                for c in [&mut r.starts, &mut r.marks] {
                    if let Counts::Own(l) = c {
                        l.carry_all();
                    }
                }
            }
        }
        d.held.sort_unstable_by_key(|h| h.id);
        d.counted = Counted::All;
        // Its finest level, which `widen_from` makes coarser than the record's where that one
        // would hold more than `FINEST` buckets.
        d.finest = (!rows.is_empty()).then_some(shift);
        d
    }

    /// Counts the items of `items`, the store it grows with, that it has not counted and whose
    /// anchors lie before `frontier`, and settles those it counted open that have closed since.
    /// `frontier` is the host's start frontier for the analysis: no item starts before it from
    /// then on, and an item's anchor lies at or after its start, so every item anchored before it
    /// is in the store already. One that has left the store uncounted, as an unkept closed item
    /// does, is not counted.
    pub fn grow(
        &mut self,
        items: &BTreeMap<Id, Item>,
        map: &Mapping,
        marked: impl Fn(&Item) -> bool,
        frontier: Tick,
    ) {
        self.take(items, map, &marked, std::ops::Bound::Excluded(frontier));
    }

    pub(crate) fn note_open(&mut self, items: &BTreeMap<Id, Item>, map: &Mapping, frontier: Tick) {
        let ordinary = |id: Id| self.summary.get(usize::from(id.kind.0)) != Some(&true);
        let held = self
            .held
            .iter()
            .filter(|h| h.end.is_none() && ordinary(h.id))
            .map(|h| h.start);
        let tail = self
            .tail(items)
            .filter(|i| i.end.is_none() && ordinary(i.id))
            .map(|i| map.axis_saturating(i.start));
        self.unresolved = held
            .chain(tail)
            .min()
            .map(|start| (start, map.axis_saturating(frontier)));
    }

    fn tail<'a>(&self, items: &'a BTreeMap<Id, Item>) -> impl Iterator<Item = &'a Item> + use<'a> {
        match self.counted {
            Counted::None => Some(items.range(..)),
            Counted::Before(t) => Some(items.range(Id::new(KindId(0), t)..)),
            Counted::All => None,
        }
        .into_iter()
        .flatten()
        .map(|(_, i)| i)
    }

    fn take(
        &mut self,
        items: &BTreeMap<Id, Item>,
        map: &Mapping,
        marked: &dyn Fn(&Item) -> bool,
        upto: std::ops::Bound<Tick>,
    ) {
        use std::ops::Bound;
        let axis = |t: Tick| map.axis_saturating(t);
        self.settle(items, &axis, marked);
        let from = match self.counted {
            Counted::None => Bound::Unbounded,
            Counted::Before(t) => Bound::Included(Id::new(KindId(0), t)),
            Counted::All => return,
        };
        let to = match upto {
            Bound::Excluded(t) => Bound::Excluded(Id::new(KindId(0), t)),
            _ => Bound::Unbounded,
        };
        if let (Bound::Included(a), Bound::Excluded(b)) = (from, to)
            && b <= a
        {
            return;
        }
        let new = || items.range((from, to)).map(|(_, i)| i);
        // The cut between short and long, over what is counted and what comes now.
        let (mut classes, mut open) = (self.classes, self.open());
        let (mut lo, mut hi) = (self.lo, self.hi);
        let (mut any, mut ranged) = (self.items > 0, !self.ladder.levels.is_empty());
        let mut spread = self.spread;
        for i in new() {
            let start = axis(i.start);
            spread = Some(spread.map_or((start, start), |(a, b)| (a.min(start), b.max(start))));
            if self.holds(start) {
                (lo, hi) = if ranged {
                    (lo.min(start), hi.max(start))
                } else {
                    (start, start)
                };
                ranged = true;
            }
            any = true;
            match i.end {
                Some(e) => classes[class(axis(e).saturating_sub(start)) as usize] += 1,
                None => open += 1,
            }
        }
        if self.within.is_some() {
            self.spread = spread;
        }
        if any {
            let span = self.span(spread, lo, hi);
            self.raise_long(pick_long(&classes, open, span));
            if ranged {
                (self.lo, self.hi) = (lo, hi);
                self.widen();
            }
            // Counted at the finest level, then carried up over the buckets they touched.
            let (mut a, mut b) = (i64::MAX, i64::MIN);
            for i in new() {
                if let Some(at) = self.add(i, &axis, marked) {
                    (a, b) = (a.min(at), b.max(at));
                }
            }
            if a <= b {
                self.carry(a, b);
            }
        }
        self.counted = match upto {
            Bound::Excluded(t) => Counted::Before(t),
            _ => Counted::All,
        };
    }

    /// Counts the items a forward run tallied as they closed (`Host::tally`), each once: the
    /// density of a pass that keeps no items, which a zoomed-out track draws. It finds no items in
    /// a store, so a zoomed-in track takes the density of the store it draws.
    pub fn tally(&mut self, closed: &[Closed], map: &Mapping) {
        if closed.is_empty() {
            return;
        }
        let axis = |t: Tick| map.axis_saturating(t);
        let mut classes = self.classes;
        let (mut lo, mut hi) = (self.lo, self.hi);
        let mut ranged = !self.ladder.levels.is_empty();
        let mut spread = self.spread;
        for c in closed {
            let start = axis(c.start);
            spread = Some(spread.map_or((start, start), |(a, b)| (a.min(start), b.max(start))));
            if self.holds(start) {
                (lo, hi) = if ranged {
                    (lo.min(start), hi.max(start))
                } else {
                    (start, start)
                };
                ranged = true;
            }
            classes[class(axis(c.end).saturating_sub(start)) as usize] += 1;
        }
        if self.within.is_some() {
            self.spread = spread;
        }
        let span = self.span(spread, lo, hi);
        self.raise_long(pick_long(&classes, self.open(), span));
        if ranged {
            (self.lo, self.hi) = (lo, hi);
            self.widen();
        }
        let (mut a, mut b) = (i64::MAX, i64::MIN);
        for c in closed {
            let (start, end) = (axis(c.start), axis(c.end));
            let at = self.add_at(
                c.id,
                start,
                Some(end),
                closed_condition(c),
                c.parent.is_none(),
                false,
            );
            if let Some(at) = at {
                (a, b) = (a.min(at), b.max(at));
            }
        }
        if a <= b {
            self.carry(a, b);
        }
        self.held.sort_unstable_by_key(|h| h.id);
        self.counted = Counted::All;
    }

    /// How many held items are open.
    fn open(&self) -> u64 {
        self.held.iter().filter(|h| h.end.is_none()).count() as u64
    }

    /// Holds items apart from class `long` up, where that is higher than now.
    fn raise_long(&mut self, long: u32) {
        if long <= self.long {
            return;
        }
        self.long = long;
        let mut reach = self.reach;
        let mut now_short = vec![];
        self.held.retain(|h| match h.end {
            Some(e) if class(e.saturating_sub(h.start)) < long => {
                reach = reach.max(e.saturating_sub(h.start));
                if h.drives {
                    now_short.push(Driving {
                        id: h.id,
                        start: h.start,
                        end: e,
                    });
                }
                false
            }
            _ => true,
        });
        self.reach = reach;
        if !now_short.is_empty() {
            self.driving.extend(now_short);
            self.driving.sort_unstable_by_key(|d| d.id);
        }
    }

    /// Counts item `i` at the finest level, which `widen` has made hold it, and returns its
    /// bucket there; the levels above owe a `carry`.
    fn add(
        &mut self,
        i: &Item,
        axis: &impl Fn(Tick) -> i64,
        marked: &dyn Fn(&Item) -> bool,
    ) -> Option<i64> {
        let top = i.parent.is_none();
        let d = i.end.is_some() && drives(i);
        self.add_at(i.id, axis(i.start), i.end.map(axis), marked(i), top, d)
    }

    /// Counts an item starting at `start` (on the axis), closed at `end` or open, as `add` does;
    /// in the ladder's counts only where it is `top`, no part of another, in its row's whatever
    /// it is, and in either only where it `holds` the start. `drives` says whether a closed one
    /// holds a driven field. Its bucket at the ladder's finest level, where it counted it there.
    fn add_at(
        &mut self,
        id: Id,
        start: i64,
        end: Option<i64>,
        m: bool,
        top: bool,
        drives: bool,
    ) -> Option<i64> {
        self.items += 1;
        self.top += u64::from(top);
        let at = match self.holds(start) {
            true => {
                if let Some(r) = self.row(id.kind) {
                    self.count_row(r, start, top, m);
                }
                self.tops_counted += u64::from(top);
                self.ladder.add(start, u32::from(top), u32::from(m))
            }
            false => None,
        };
        let held = Held {
            id,
            start,
            end: None,
            marked: m,
            drives,
        };
        match end {
            Some(e) => self.closed(held, e),
            None => self.held.push(held),
        }
        at
    }

    /// Counts an item starting at `start` in row `r`, one with no parent where `top`, and a
    /// condition where `m`, before the ladder counts it. A row shares the ladder's counts from the
    /// first item the ladder counts, where it is the row's, while every item the ladder counts is
    /// the row's and the row has no other. At the first item that ends that, it takes the ladder's
    /// counts as its own: apart where few, else in levels.
    fn count_row(&mut self, r: usize, start: i64, top: bool, m: bool) {
        let Self {
            rows,
            ladder,
            tops_counted,
            few_at_most,
            ..
        } = self;
        let (few, tops) = (*few_at_most, *tops_counted);
        let own = |ladder: &Ladder| match tops <= few as u64 {
            true => Counts::Few(ladder.finest_starts()),
            false => Counts::Own(ladder.counts_only()),
        };
        if top {
            for (q, row) in rows.iter_mut().enumerate() {
                if q != r && matches!(row.starts, Counts::Shared) {
                    row.starts = own(ladder);
                }
            }
        }
        let row = &mut rows[r];
        match (&row.starts, top) {
            (Counts::Shared, true) => {}
            (Counts::Shared, false) => {
                row.starts = own(ladder);
                row.starts.add(start, 1, ladder, few);
            }
            (Counts::Empty, true) if tops == 0 => row.starts = Counts::Shared,
            _ => row.starts.add(start, 1, ladder, few),
        }
        if m {
            row.marks.add(start, 1, ladder, few);
        }
    }

    /// Item `h`, counted, closed at `end`: held if long, else within reach.
    fn closed(&mut self, h: Held, end: i64) {
        let len = end.saturating_sub(h.start);
        let summary = self.summary.get(usize::from(h.id.kind.0)) == Some(&true);
        if !summary {
            self.longest = self.longest.max(len);
        }
        self.classes[class(len) as usize] += 1;
        if class(len) < self.long {
            self.reach = self.reach.max(len);
            if h.drives {
                // Counted in id order, past those counted before, but for one counted open that
                // closed since: those are recent, so near the end.
                let d = Driving {
                    id: h.id,
                    start: h.start,
                    end,
                };
                let at = self.driving.partition_point(|x| x.id < d.id);
                self.driving.insert(at, d);
            }
        } else {
            self.held.push(Held {
                end: Some(end),
                ..h
            });
        }
    }

    /// Settles the items it counted open that have closed since: their lengths, and whether they
    /// closed as conditions. One gone from the store closed unkept, its end unknown.
    fn settle(
        &mut self,
        items: &BTreeMap<Id, Item>,
        axis: &impl Fn(Tick) -> i64,
        marked: &dyn Fn(&Item) -> bool,
    ) {
        let open: Vec<Held> = (self.held.iter())
            .filter(|h| h.end.is_none())
            .copied()
            .collect();
        for h in open {
            let item = items.get(&h.id);
            if item.is_some_and(|i| i.end.is_none()) {
                continue;
            }
            self.held.retain(|x| x.id != h.id);
            let Some(i) = item else { continue };
            if !h.marked && marked(i) {
                self.mark(h.id.kind, h.start, 1);
            }
            if let Some(e) = i.end {
                let h = Held {
                    drives: drives(i),
                    ..h
                };
                self.closed(h, axis(e));
            }
        }
        self.held.sort_unstable_by_key(|h| h.id);
    }

    /// Widens the ladder and every row's to the starts counted, `lo..=hi`, as `Ladder::widen_from`
    /// does from a finest level of a tick a bucket.
    fn widen(&mut self) {
        let (lo, hi, at_most) = (self.lo, self.hi, self.finest_at_most);
        self.ladder.widen_from(lo, hi, 0, at_most);
        for c in self
            .rows
            .iter_mut()
            .flat_map(|r| [&mut r.starts, &mut r.marks])
        {
            if let Counts::Own(l) = c {
                l.widen_from(lo, hi, 0, at_most);
            }
        }
    }

    /// Sums the finest level's buckets `a..=b`, changed since, into the levels above, the
    /// ladder's and every row's.
    fn carry(&mut self, a: i64, b: i64) {
        self.ladder.carry(a, b);
        for c in self
            .rows
            .iter_mut()
            .flat_map(|r| [&mut r.starts, &mut r.marks])
        {
            if let Counts::Own(l) = c {
                l.carry(a, b);
            }
        }
    }

    /// Adds `marked` conditions at `at`, the start of an item of kind `kind` already counted, to
    /// every level of the ladder and of the kind's row.
    fn mark(&mut self, kind: KindId, at: i64, marked: u32) {
        self.ladder.mark(at, marked);
        if let Some(r) = self.row(kind) {
            match &mut self.rows[r].marks {
                Counts::Own(l) => l.add_all(at, marked),
                c => c.add(at, marked, &self.ladder, self.few_at_most),
            }
        }
    }

    /// Gives back what its vectors hold past their lengths: once it grows no more, as a forward
    /// pass's tally once the pass has finished.
    pub fn shrink(&mut self) {
        self.ladder.shrink();
        for r in &mut self.rows {
            r.starts.shrink();
            r.marks.shrink();
        }
        self.held.shrink_to_fit();
        self.driving.shrink_to_fit();
    }

    /// How many items it has counted, parts included.
    #[inline]
    pub fn items(&self) -> u64 {
        self.items
    }

    /// How many items it has counted that are no part of another.
    #[inline]
    pub fn top(&self) -> u64 {
        self.top
    }

    /// Whether `window` (axis ticks) over `width` points is too crowded to draw items apart: the
    /// longest a few points wide, or more of them than the width shows apart, parts not counted.
    /// An overview knows no item's length, and holds a window crowded where its columns are at
    /// least its finest buckets wide.
    #[inline]
    pub fn crowded(&self, window: &std::ops::Range<i64>, width: f32) -> bool {
        let (count, _) = self.count(window.start, window.end, 0.0);
        count as f32 * CROWDED > width
            || (self.coarse(window, width)
                && !self
                    .unresolved
                    .is_some_and(|(start, limit)| start < window.end && limit >= window.start))
    }

    /// Whether an overview draws `window` over `width` points as it is: more items than the width
    /// shows apart, in columns at least its finest buckets wide. False of any other density.
    #[inline]
    pub fn draws(&self, window: &std::ops::Range<i64>, width: f32) -> bool {
        let (count, _) = self.count(window.start, window.end, 0.0);
        self.finest.is_some() && self.coarse(window, width) && count as f32 * CROWDED > width
    }

    /// Whether `window` over `width` points has columns too wide to draw items apart in by length:
    /// the longest item a few points wide, or, of an overview, columns at least a finest bucket
    /// wide, which it draws as they are.
    #[inline]
    pub(crate) fn coarse(&self, window: &std::ops::Range<i64>, width: f32) -> bool {
        let per = (window.end - window.start) as f64 / f64::from(width);
        match self.finest {
            Some(s) => {
                // A bucket's width, without overflowing whatever the shift.
                let bucket = 1u128.checked_shl(u32::from(s));
                per >= bucket.map_or(f64::INFINITY, |b| b as f64)
            }
            None => (self.longest as f64 / per) < f64::from(CROWDED),
        }
    }

    /// The items of `items` (the store it grows with) that meet `window` (axis ticks), in id
    /// order, an open one reaching `settled`.
    #[inline]
    pub fn meeting<'a>(
        &'a self,
        items: &'a BTreeMap<Id, Item>,
        map: &'a Mapping,
        window: &'a std::ops::Range<i64>,
        settled: Tick,
    ) -> impl Iterator<Item = &'a Item> + 'a {
        let axis = |t: Tick| map.axis_saturating(t);
        let meets = move |start: i64, end: Option<i64>| {
            start < window.end && end.unwrap_or(axis(settled)) >= window.start
        };
        let counted = move |id: &Id| match self.counted {
            Counted::None => false,
            Counted::Before(t) => id.anchor < t,
            Counted::All => true,
        };
        // An item's anchor lies at or after its start and within it, on its timeline: the first
        // that can meet the window starts `reach` before it on the axis.
        let lo = Id::new(
            KindId(0),
            map.first_at(window.start.saturating_sub(self.reach.saturating_add(1))),
        );
        let short = (items.range(lo..).map(|(_, i)| i))
            .take_while(move |i| counted(&i.id))
            .take_while(move |i| axis(i.start) < window.end.saturating_add(self.reach))
            .filter(move |i| {
                let start = axis(i.start);
                let end = i.end.map(axis);
                let short = end.is_some_and(|e| class(e.saturating_sub(start)) < self.long);
                short && meets(start, end)
            });
        // Items not yet counted, past where it has grown to: few, so each is tried.
        let tail = self
            .tail(items)
            .filter(move |i| meets(axis(i.start), i.end.map(axis)));
        let long = (self.held.iter())
            .filter(move |h| meets(h.start, h.end))
            .filter_map(|h| items.get(&h.id));
        Merge {
            a: short.chain(tail).peekable(),
            b: long.peekable(),
        }
    }

    /// The items of `items` that meet `window` and may hold a driven field, in id order, as
    /// `meeting` gives them with `settled` past every tick: the short ones from `driving`, the
    /// held ones and those not yet counted.
    #[inline]
    pub fn driving<'a>(
        &'a self,
        items: &'a BTreeMap<Id, Item>,
        map: &'a Mapping,
        window: &'a std::ops::Range<i64>,
    ) -> impl Iterator<Item = &'a Item> + 'a {
        let axis = |t: Tick| map.axis_saturating(t);
        let meets = move |start: i64, end: Option<i64>| {
            start < window.end && end.unwrap_or(axis(Tick::MAX)) >= window.start
        };
        let lo = Id::new(
            KindId(0),
            map.first_at(window.start.saturating_sub(self.reach.saturating_add(1))),
        );
        let from = self.driving.partition_point(|d| d.id < lo);
        let short = (self.driving[from..].iter())
            .take_while(move |d| d.start < window.end.saturating_add(self.reach))
            .filter(move |d| meets(d.start, Some(d.end)))
            .filter_map(|d| items.get(&d.id));
        let tail = self
            .tail(items)
            .filter(move |i| meets(axis(i.start), i.end.map(axis)));
        let long = (self.held.iter())
            .filter(move |h| meets(h.start, h.end))
            .filter_map(|h| items.get(&h.id));
        Merge {
            a: short.chain(tail).peekable(),
            b: long.peekable(),
        }
    }

    /// Whether `window` over `width` points is too crowded to draw items apart, as an estimate
    /// tells it: as `crowded`, but counting by `share`, so a window inside one of its buckets
    /// isn't crowded for that bucket's whole count.
    pub fn crowded_by_share(&self, window: &std::ops::Range<i64>, width: f32) -> bool {
        self.coarse(window, width) || self.share(window.start, window.end) as f32 * CROWDED > width
    }

    /// Items starting in `[from, to)` as the finest level tells them, each bucket the range cuts
    /// counted for its share by length, its starts taken as spread evenly through it. `count`
    /// takes such a bucket whole.
    pub fn share(&self, from: i64, to: i64) -> f64 {
        let Some(l) = self.ladder.levels.first().filter(|_| from < to) else {
            return 0.0;
        };
        let whole = self.count_at(0, from, to).0 as f64;
        let width = (1i128 << l.shift) as f64;
        let at = |t: i64| {
            let j = t >> l.shift;
            let k = usize::try_from(j - l.first).ok()?;
            Some((f64::from(*l.counts.get(k)?), (i128::from(j) << l.shift)))
        };
        // The parts of the end buckets outside the range.
        let mut out = 0.0;
        if let Some((c, start)) = at(from) {
            out += c * (i128::from(from) - start) as f64 / width;
        }
        if let Some((c, start)) = at(to - 1) {
            out += c * (start + (1i128 << l.shift) - i128::from(to)) as f64 / width;
        }
        (whole - out).max(0.0)
    }

    /// Items starting in `[from, to)` that are no part of another, and how many items there are
    /// conditions, parts included, at the coarsest level whose buckets are no wider than `per`;
    /// with `per` 0, the finest.
    #[inline]
    pub fn count(&self, from: i64, to: i64, per: f64) -> (u64, u64) {
        self.level(per)
            .map_or((0, 0), |at| self.count_at(at, from, to))
    }

    /// The coarsest level of its ladder whose buckets are no wider than `per`, else the finest;
    /// none before a level is built. It depends on the scale alone, so a frame chooses it once.
    #[inline]
    pub fn level(&self, per: f64) -> Option<usize> {
        self.ladder.level(per)
    }

    /// As `count`, at level `at`, which `level` gave.
    #[inline]
    pub fn count_at(&self, at: usize, from: i64, to: i64) -> (u64, u64) {
        self.ladder.count_at(at, from, to)
    }

    /// The rows it counts, each by its row's number in the analysis's schema, in order of row:
    /// row `r` of `row_scale` and `row_count` is the `r`th. The schema's layout stacks its rows'
    /// lanes in the same order.
    pub fn rows(&self) -> &[usize] {
        &self.row_numbers
    }

    /// The levels a frame of columns `per` ticks wide reads row `r` at, for `row_count`: it
    /// depends on the scale alone, so a frame chooses it once a row.
    #[inline]
    pub fn row_scale(&self, r: usize, per: f64) -> RowScale {
        let row = self.rows.get(r);
        RowScale {
            starts: row.and_then(|row| row.starts.level(&self.ladder, per)),
            marks: row.and_then(|row| row.marks.level(&self.ladder, per)),
            shift: (self.ladder.level(per)).map(|k| self.ladder.levels[0].shift + k as u8),
        }
    }

    /// Where row `r`'s nearest items start, at or past axis tick `at` where `next`, else before
    /// it: the tick where the row keeps its starts apart, else the finest bucket that counts them.
    /// None where it counts none that way.
    pub fn row_nearest(&self, r: usize, at: i64, next: bool) -> Option<std::ops::Range<i64>> {
        (self.rows.get(r)?.starts).nearest(&self.ladder, at, next)
    }

    /// Items of row `r` starting in `[from, to)`, parts included, and how many of them are
    /// conditions, at `scale`, which `row_scale` gave: in each bucket the range meets at the
    /// ladder's level for that scale, as `count` counts, however the row keeps them.
    #[inline]
    pub fn row_count(&self, r: usize, scale: RowScale, from: i64, to: i64) -> (u64, u64) {
        let Some(row) = self.rows.get(r) else {
            return (0, 0);
        };
        (
            (row.starts).count(&self.ladder, scale.starts, scale.shift, from, to),
            (row.marks).count(&self.ladder, scale.marks, scale.shift, from, to),
        )
    }
}

/// What an analysis's rows of summary kinds draw as items where the analysis is crowded: summary
/// items are few, and a view wants them at every zoom.
#[derive(Debug, Default)]
pub struct SummaryRows<'a> {
    /// The rows that draw items, by number, in order.
    pub rows: Vec<usize>,
    /// Their items that meet the window, in id order.
    pub items: Vec<&'a Item>,
}

/// How far an analysis's summary items lie from their anchors, taken in as they arrive: it bounds
/// the anchors of the items that meet a window, so `summary_rows` reads those alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reach {
    /// The most a closed item ends after its anchor. Wider than a tick: an item can span the
    /// whole of i64.
    back: i128,
    /// The most an item's anchor lies after its start.
    lead: i128,
    /// The least anchor of an item taken in open: it reaches as far as the pass has settled.
    open: Option<Tick>,
}

impl Reach {
    /// The reach of `items`.
    pub fn of<'a>(items: impl IntoIterator<Item = &'a Item>) -> Self {
        let mut reach = Self::default();
        for item in items {
            reach.take(item);
        }
        reach
    }

    /// Takes in `item`. The reach only grows, so it holds for every item taken in, whichever
    /// store keeps it.
    pub fn take(&mut self, item: &Item) {
        let anchor = item.id.anchor;
        self.lead = self.lead.max(i128::from(anchor) - i128::from(item.start));
        match item.end {
            Some(end) => self.back = self.back.max(i128::from(end) - i128::from(anchor)),
            None => self.open = Some(self.open.map_or(anchor, |o| o.min(anchor))),
        }
    }

    /// The anchors an item taken in can have and meet `window`, axis ticks `map` places it on.
    /// One meeting it starts before the source tick the window's end maps back to, and its
    /// anchor is at most `lead` after; it ends at or after the one its start maps back to, and
    /// its anchor is at most `back` before, unless it is open.
    fn anchors(&self, map: &Mapping, window: &std::ops::Range<i64>) -> (Tick, Tick) {
        let tick = |t: i128| t.clamp(i128::from(Tick::MIN), i128::from(Tick::MAX)) as Tick;
        let from = tick(i128::from(map.first_at(window.start)) - self.back);
        let from = self.open.map_or(from, |o| from.min(o));
        (from, tick(i128::from(map.first_at(window.end)) + self.lead))
    }
}

/// The rows of an analysis of `schema` whose kinds are all summary kinds, with their items of
/// `summaries` (the analysis's summary items, placed on the axis by `map`) that meet `window`
/// (axis ticks), an open one reaching `settled`, where `width` points draws them apart, `CROWDED`
/// points each. A row of more draws density, as every other row of a crowded analysis does.
/// `reach` is the summaries' (`Reach::take`): only the items whose anchors it allows are read.
pub fn summary_rows<'a>(
    schema: &Schema,
    summaries: &'a BTreeMap<Id, Item>,
    reach: &Reach,
    map: &Mapping,
    window: &std::ops::Range<i64>,
    width: f32,
    settled: Tick,
) -> SummaryRows<'a> {
    let mut rows: Vec<usize> = (schema.kinds.iter())
        .filter(|k| k.summary)
        .map(|k| k.row)
        .collect();
    rows.sort_unstable();
    rows.dedup();
    rows.retain(|&r| (schema.kinds.iter()).all(|k| k.row != r || k.summary));
    if rows.is_empty() {
        return SummaryRows::default();
    }
    let axis = |t: Tick| map.axis_saturating(t);
    let fits = |count: usize| count as f32 * CROWDED <= width;
    let mut counts = vec![0usize; rows.len()];
    // A crowded row draws counts, so its items stop being counted once it is.
    let mut crowded = (counts.iter()).filter(|&&n| !fits(n)).count();
    let mut meeting = vec![];
    let (from, to) = reach.anchors(map, window);
    let first = |anchor: Tick, kind: u16, disc: u32| Id {
        anchor,
        kind: KindId(kind),
        disc,
    };
    let near = match from <= to {
        true => Some(summaries.range(first(from, 0, 0)..=first(to, u16::MAX, u32::MAX))),
        false => None,
    };
    for item in near.into_iter().flatten().map(|(_, i)| i) {
        if crowded == rows.len() {
            break;
        }
        let Some(r) =
            (schema.kind(item.id.kind)).and_then(|k| rows.iter().position(|&n| n == k.row))
        else {
            continue;
        };
        let (start, end) = (axis(item.start), axis(item.end.unwrap_or(settled)));
        if fits(counts[r]) && start < window.end && end >= window.start {
            counts[r] += 1;
            crowded += usize::from(!fits(counts[r]));
            meeting.push((r, item));
        }
    }
    let apart = |r: usize| fits(counts[r]);
    SummaryRows {
        rows: (rows.iter().enumerate())
            .filter(|&(r, _)| apart(r))
            .map(|(_, &n)| n)
            .collect(),
        items: (meeting.into_iter())
            .filter(|&(r, _)| apart(r))
            .map(|(_, i)| i)
            .collect(),
    }
}

/// Two iterators of items in id order, merged in id order.
struct Merge<A: Iterator, B: Iterator> {
    a: std::iter::Peekable<A>,
    b: std::iter::Peekable<B>,
}

impl<'a, A: Iterator<Item = &'a Item>, B: Iterator<Item = &'a Item>> Iterator for Merge<A, B> {
    type Item = &'a Item;

    fn next(&mut self) -> Option<&'a Item> {
        match (self.a.peek(), self.b.peek()) {
            (Some(x), Some(y)) if y.id < x.id => self.b.next(),
            (Some(_), _) => self.a.next(),
            (None, _) => self.b.next(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use escapement_tickwave_decode::{KindDecl, Span, Status, Value};

    /// A schema of `n` kinds, kind `k` in row `k`.
    fn rows(n: usize) -> Schema {
        Schema::new(
            (0..n)
                .map(|k| KindDecl::new(format!("k{k}")).with_row(k))
                .collect(),
        )
    }

    /// A schema of kinds in one row, enough for every kind the tests below make.
    fn one_row() -> Schema {
        Schema::new((0..4).map(|k| KindDecl::new(format!("k{k}"))).collect())
    }

    /// A crowded analysis's rows of summary kinds alone draw their items where few enough meet the
    /// window to draw apart, `CROWDED` points each; a row of more, or a row a summary kind shares
    /// with another kind, draws counts.
    #[test]
    fn summary_rows_draw_their_items_where_few_enough_meet_the_window() {
        let schema = Schema::new(vec![
            KindDecl::new("a").as_summary(),
            KindDecl::new("b").as_summary().with_row(1),
            KindDecl::new("c").as_summary().with_row(2),
            KindDecl::new("d").with_row(2),
        ]);
        let item = |kind: u16, start: i64, end: i64| {
            let mut i = Item::new(Id::new(KindId(kind), start), start);
            (i.end, i.status) = (Some(end), Some(Status::Complete));
            (i.id, i)
        };
        // Row 0's two meet 0..1000 and its third lies past it; row 1's ten meet it, and so does
        // row 2's summary.
        let mut items: BTreeMap<Id, Item> = [
            item(0, 100, 200),
            item(0, 900, 1100),
            item(0, 2000, 2100),
            item(2, 100, 200),
        ]
        .into();
        items.extend((0..10).map(|k| item(1, k * 90, k * 90 + 50)));
        let drawn = |width: f32| {
            let reach = Reach::of(items.values());
            let d = summary_rows(
                &schema,
                &items,
                &reach,
                &Mapping::IDENTITY,
                &(0..1000),
                width,
                0,
            );
            let items: Vec<(u16, i64)> = d.items.iter().map(|i| (i.id.kind.0, i.start)).collect();
            (d.rows, items)
        };
        // At 30 points, row 1's ten take 30 and row 0's two 6.
        let (rows, items) = drawn(30.0);
        assert_eq!((rows, items.len()), (vec![0, 1], 12));
        // At 29, row 1's are too many to draw apart.
        assert_eq!(drawn(29.0), (vec![0], vec![(0, 100), (0, 900)]));
        // At 5, so are row 0's.
        assert_eq!(drawn(5.0), (vec![], vec![]));
    }

    /// `summary_rows` as first written: every summary item looked at, each row counted whole.
    fn every_summary<'a>(
        schema: &Schema,
        summaries: &'a BTreeMap<Id, Item>,
        map: &Mapping,
        window: &std::ops::Range<i64>,
        width: f32,
        settled: Tick,
    ) -> (Vec<usize>, Vec<&'a Item>) {
        let mut rows: Vec<usize> = (schema.kinds.iter())
            .filter(|k| k.summary)
            .map(|k| k.row)
            .collect();
        rows.sort_unstable();
        rows.dedup();
        rows.retain(|&r| (schema.kinds.iter()).all(|k| k.row != r || k.summary));
        let axis = |t: Tick| map.axis_saturating(t);
        let mut counts = vec![0usize; rows.len()];
        let mut meeting = vec![];
        for item in summaries.values() {
            let Some(r) =
                (schema.kind(item.id.kind)).and_then(|k| rows.iter().position(|&n| n == k.row))
            else {
                continue;
            };
            let (start, end) = (axis(item.start), axis(item.end.unwrap_or(settled)));
            if start < window.end && end >= window.start {
                counts[r] += 1;
                meeting.push((r, item));
            }
        }
        let apart = |r: usize| counts[r] as f32 * CROWDED <= width;
        (
            (rows.iter().enumerate())
                .filter(|&(r, _)| apart(r))
                .map(|(_, &n)| n)
                .collect(),
            (meeting.into_iter())
                .filter(|&(r, _)| apart(r))
                .map(|(_, i)| i)
                .collect(),
        )
    }

    /// The rows of summary kinds draw what looking at every summary item draws, over random
    /// stores: short items in two rows, long ones in a third, a row a summary kind shares with
    /// another kind, an item still open, anchors after their items' ends and before their starts,
    /// ticks at the ends of i64, on the identity and on a source stretched either way, over
    /// windows of every width, empty and backwards ones too.
    #[test]
    fn summary_rows_draw_what_every_summary_draws() {
        use escapement_tickwave_view::format::model::Ratio;
        let schema = Schema::new(vec![
            KindDecl::new("a").as_summary(),
            KindDecl::new("b").as_summary().with_row(1),
            KindDecl::new("long").as_summary().with_row(2),
            KindDecl::new("c").as_summary().with_row(3),
            KindDecl::new("d").with_row(3),
        ]);
        let maps = [
            Mapping::IDENTITY,
            Mapping::new(1_000, -500, Ratio::new(3, 2).unwrap()),
            Mapping::new(-7, 13, Ratio::new(2, 3).unwrap()),
        ];
        let widths = [0.0, 3.0, 30.0, 300.0, 3_000.0, f32::NAN];
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let mut tried = [0usize; 2];
        for case in 0..400 {
            let mut items = BTreeMap::new();
            for _ in 0..rng.below(300) {
                let kind = rng.below(5) as u16;
                let start = rng.below(100_000) as i64 - 10_000;
                let length = match kind {
                    2 => rng.below(40_000) as i64,
                    _ => rng.below(200) as i64,
                };
                let anchor = match rng.below(20) {
                    0 => start - rng.below(100) as i64,
                    1 => start + length + rng.below(100) as i64,
                    _ => start + rng.below(length.max(1) as u64) as i64,
                };
                let id = Id {
                    anchor,
                    kind: KindId(kind),
                    disc: rng.below(3) as u32,
                };
                let mut i = Item::new(id, start);
                (i.end, i.status) = (Some(start + length), Some(Status::Complete));
                items.insert(id, i);
            }
            if case % 3 == 0 {
                let id = Id::new(KindId(rng.below(4) as u16), rng.below(100_000) as i64);
                items.insert(id, Item::new(id, id.anchor - rng.below(1_000) as i64));
            }
            if case % 7 == 0 {
                let mut far = |anchor: Tick, start: Tick, end: Tick| {
                    let id = Id::new(KindId(rng.below(4) as u16), anchor);
                    let mut i = Item::new(id, start);
                    (i.end, i.status) = (Some(end), Some(Status::Complete));
                    items.insert(id, i);
                };
                far(i64::MIN + 5, i64::MIN, i64::MAX);
                far(i64::MAX - 5, i64::MAX - 9, i64::MAX);
                far(0, i64::MIN, 50);
            }
            let reach = Reach::of(items.values());
            for _ in 0..20 {
                let map = &maps[rng.below(3) as usize];
                let from = rng.below(160_000) as i64 - 30_000;
                let window = match rng.below(10) {
                    0 => from..from,
                    1 => from..from - rng.below(5_000) as i64,
                    2 => i64::MIN..i64::MAX,
                    3 => i64::MAX - 100..i64::MAX,
                    _ => from..from + rng.below(30_000) as i64,
                };
                let width = widths[rng.below(6) as usize];
                let settled = match rng.below(4) {
                    0 => Tick::MAX,
                    _ => rng.below(120_000) as i64,
                };
                let d = summary_rows(&schema, &items, &reach, map, &window, width, settled);
                let all = every_summary(&schema, &items, map, &window, width, settled);
                let ids = |items: &[&Item]| items.iter().map(|i| i.id).collect::<Vec<_>>();
                assert_eq!(
                    (&d.rows, ids(&d.items)),
                    (&all.0, ids(&all.1)),
                    "case {case}, {window:?} at {width} points on {map:?}, settled {settled}"
                );
                tried[usize::from(!d.items.is_empty())] += 1;
            }
        }
        assert!(tried.iter().all(|&n| n > 1_000), "{tried:?}");
    }

    /// A small generator, so the cases repeat.
    struct Rng(u64);

    impl Rng {
        fn below(&mut self, n: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % n.max(1)
        }
    }

    #[test]
    fn compact_columns_saturate_as_the_ladder_combines_buckets() {
        let map = Mapping::IDENTITY;
        let schema = rows(1);
        let max = u64::from(u32::MAX);
        let starts: Vec<_> = (3..5000)
            .map(|k| (k, if k < 10 { max } else { 1 }))
            .collect();
        let record = record_of(vec![row_of(0, 0, starts.clone(), starts)]);
        let full = Density::overview(&schema, &record, &BTreeMap::new(), &map);
        let compact = Density::overview_finest(&schema, &record, &BTreeMap::new(), &map);
        for (from, to) in [(0, 4), (3, 5), (7, 11), (8, 12), (9, 15)] {
            let expected = row_count(&full, 0, from, to, 4.);
            assert_eq!(compact.count(from, to, 4.), full.count(from, to, 4.));
            assert_eq!(row_count(&compact, 0, from, to, 4.), expected);
        }
        assert_eq!(row_count(&compact, 0, 7, 11, 4.), (2 * max, 2 * max));
    }

    #[test]
    fn compact_columns_match_the_ladder_and_tally() {
        let map = Mapping::IDENTITY;
        let schema = rows(1);
        for n in [3, 5000] {
            let ticks: Vec<i64> = [0, 7, 31].into_iter().chain(32..n + 29).collect();
            let starts: Vec<_> = ticks.iter().map(|&x| (x as u64, 1)).collect();
            let record = record_of(vec![row_of(0, 0, starts.clone(), starts)]);
            let full = Density::overview(&schema, &record, &BTreeMap::new(), &map);
            let compact = Density::overview_finest(&schema, &record, &BTreeMap::new(), &map);
            let mut tally = Density::new(&schema);
            let closed: Vec<_> = ticks
                .iter()
                .map(|&start| {
                    let mut item = Item::new(Id::new(KindId(0), start), start);
                    item.end = Some(start + 1);
                    item.status = Some(Status::Incomplete(escapement_tickwave_decode::Cause(0)));
                    Closed::of(&item).unwrap()
                })
                .collect();
            tally.tally(&closed, &map);
            assert_eq!(compact.ladder.levels.len(), 1);
            assert_eq!(row_count(&compact, 0, 0, 6, 6.), (2, 2));
            for per in [0., 1., 4., 6., 16., 256., 1e30] {
                for (a, b) in [
                    (0, 4),
                    (0, 6),
                    (6, 12),
                    (-3, 1),
                    (-7, 0),
                    (16, 17),
                    (31, 32),
                    (32, 33),
                    (4095, 4101),
                    (i64::MIN, 1),
                    (7, i64::MAX),
                ] {
                    let expected = row_count(&full, 0, a, b, per);
                    assert_eq!(
                        row_count(&compact, 0, a, b, per),
                        expected,
                        "{a}..{b} at {per}"
                    );
                    assert_eq!(row_count(&tally, 0, a, b, per), expected);
                    assert_eq!(compact.count(a, b, per), full.count(a, b, per));
                }
            }
        }
    }

    /// A record's row at `shift`: its items with no parent in `tops`, and its conditions.
    fn row_of(
        row: u8,
        shift: u8,
        tops: Vec<(u64, u64)>,
        conditions: Vec<(u64, u64)>,
    ) -> rec::RowDensity {
        let counts = [
            (rec::CountOf::Tops, tops),
            (rec::CountOf::Conditions, conditions),
        ];
        rec::RowDensity {
            row,
            shift,
            counts: (counts.into_iter())
                .filter(|(_, b)| !b.is_empty())
                .map(|(of, buckets)| rec::Count { of, buckets })
                .collect(),
        }
    }

    /// A record's overview of rows `rows`.
    fn record_of(rows: Vec<rec::RowDensity>) -> rec::Density {
        rec::Density { rows }
    }

    /// Row `r`'s items starting in `[from, to)` and its conditions, at the levels `per` picks.
    fn row_count(d: &Density, r: usize, from: i64, to: i64, per: f64) -> (u64, u64) {
        d.row_count(r, d.row_scale(r, per), from, to)
    }

    /// A decode record's overview counts its starts and conditions at its finest shift, and its
    /// summaries as items: a window over columns at least a bucket wide, crowded by count, it
    /// draws as it is; over narrower ones, or with few enough items to draw apart, it doesn't,
    /// and holds a coarse window crowded whatever its count.
    #[test]
    fn an_overview_draws_a_crowded_window_down_to_its_finest_buckets() {
        // Buckets of 2^10 ticks: 300 starts in bucket 5, 2 conditions there, and a start at 40.
        let record = record_of(vec![
            row_of(0, 10, vec![(5, 200), (40, 1)], vec![(5, 2)]),
            row_of(1, 10, vec![(5, 100)], vec![]),
        ]);
        let mut summary = Item::new(Id::new(KindId(2), 7_000), 7_000);
        summary.end = Some(9_000);
        summary.status = Some(Status::Complete);
        let summaries = BTreeMap::from([(summary.id, summary)]);
        let d = Density::overview(&rows(3), &record, &summaries, &Mapping::IDENTITY);
        assert_eq!((d.items(), d.top()), (302, 302));
        assert_eq!(d.count(5 << 10, 6 << 10, 0.0), (300, 2));
        assert_eq!(d.count(0, 41 << 10, f64::from(1u32 << 12)), (302, 2));
        assert_eq!(
            d.count(7_000, 7_001, 0.0),
            (1, 0),
            "the summary, in its bucket"
        );
        let bucket = 5 << 10..6 << 10;
        // 300 in a bucket: crowded over 100 points; over a bucket a point, drawn as it is.
        let wide = 0..100 << 10;
        assert!(d.draws(&wide, 100.0) && d.crowded(&wide, 100.0));
        // Columns narrower than a bucket: crowded, and not drawn as it is, for a chain to derive.
        assert!(!d.draws(&bucket, 100.0) && d.crowded(&bucket, 100.0));
        // Few enough to draw apart, over columns two buckets wide: not drawn as it is, for a
        // chain to derive, and crowded for its columns alone; over columns narrower, not crowded.
        let far = 30 << 10..230 << 10;
        assert!(!d.draws(&far, 100.0) && d.crowded(&far, 100.0));
        assert!(!d.crowded(&(30 << 10..50 << 10), 100.0));
        // A tally is never an overview.
        let mut t = Density::new(&rows(3));
        t.tally(&[], &Mapping::IDENTITY);
        assert!(!t.draws(&wide, 100.0));
    }

    /// A row's nearest stretch that counts items, either way from a tick: an overview's bucket,
    /// kept apart or in levels, and a tally's item start; none past the first or the last.
    #[test]
    fn a_rows_nearest_stretch_is_the_next_or_last_bucket_that_counts_one() {
        // Row 0 at 2^10 ticks a bucket: starts in buckets 5 and 40, in the ladder's counts; and
        // the same beside row 1's, kept apart by bucket.
        let shared = record_of(vec![row_of(0, 10, vec![(5, 200), (40, 1)], vec![])]);
        let apart = record_of(vec![
            row_of(0, 10, vec![(5, 200), (40, 1)], vec![]),
            row_of(1, 10, vec![(7, 3)], vec![]),
        ]);
        let none = BTreeMap::new();
        let s = Density::overview(&rows(2), &shared, &none, &Mapping::IDENTITY);
        let a = Density::overview(&rows(2), &apart, &none, &Mapping::IDENTITY);
        assert!(matches!(s.rows[0].starts, Counts::Shared));
        assert!(matches!(a.rows[0].starts, Counts::Few(_)));
        let b = |k: i64| k << 10..(k + 1) << 10;
        for d in [s, a] {
            assert_eq!(d.row_nearest(0, 0, true), Some(b(5)));
            let inside = (5 << 10) + 3;
            assert_eq!(
                d.row_nearest(0, inside, true),
                Some(b(5)),
                "the bucket it lies in"
            );
            assert_eq!(d.row_nearest(0, 6 << 10, true), Some(b(40)));
            assert_eq!(d.row_nearest(0, 41 << 10, true), None);
            assert_eq!(
                d.row_nearest(0, 40 << 10, false),
                Some(b(5)),
                "40's starts at it"
            );
            assert_eq!(d.row_nearest(0, (40 << 10) + 1, false), Some(b(40)));
            assert_eq!(d.row_nearest(0, 5 << 10, false), None);
        }
        // A tally of row 0's items alone, which the ladder counts: each start, its finest
        // buckets a tick wide here.
        let closed = |start: Tick| {
            let mut i = Item::new(Id::new(KindId(0), start), start);
            i.end = Some(start + 1);
            i.status = Some(Status::Complete);
            Closed::of(&i).unwrap()
        };
        let mut t = Density::new(&rows(2));
        t.tally(&[0, 1_000, 9_000, 20_000].map(closed), &Mapping::IDENTITY);
        assert!(matches!(t.rows[0].starts, Counts::Shared));
        assert_eq!(t.row_nearest(0, 9_001, true), Some(20_000..20_001));
        assert_eq!(t.row_nearest(0, 9_001, false), Some(9_000..9_001));
        assert_eq!(t.row_nearest(0, 0, false), None);
        assert_eq!(t.row_nearest(0, 20_001, true), None);
        assert_eq!(t.row_nearest(1, 0, true), None, "a row that counts none");
    }

    /// An overview draws each row from the record's own counts of it, a part's start in its row
    /// and not in the ladder that says where it is crowded, and each row's conditions in it alone,
    /// every row's finest level at the coarsest of the record's rows' shifts; its summaries in
    /// theirs.
    #[test]
    fn an_overview_counts_each_row_from_the_records_row() {
        // Row 0 at 2^10 ticks a bucket: 10 starts in bucket 3. Row 2 at 2^8, parts: 40 in bucket
        // 12, which lies in row 0's bucket 3, 1 condition there, and 5 in bucket 100.
        let children = rec::RowDensity {
            row: 2,
            shift: 8,
            counts: vec![
                rec::Count {
                    of: rec::CountOf::Children,
                    buckets: vec![(12, 40), (100, 5)],
                },
                rec::Count {
                    of: rec::CountOf::Conditions,
                    buckets: vec![(12, 1)],
                },
            ],
        };
        let record = record_of(vec![row_of(0, 10, vec![(3, 10)], vec![]), children]);
        let mut summary = Item::new(Id::new(KindId(1), 50_000), 50_000);
        summary.end = Some(60_000);
        summary.status = Some(Status::Complete);
        let summaries = BTreeMap::from([(summary.id, summary)]);
        let schema = rows(3);
        let map = Mapping::IDENTITY;
        for d in [
            Density::overview(&schema, &record, &summaries, &map),
            Density::overview_finest(&schema, &record, &summaries, &map),
        ] {
            assert_eq!(d.finest, Some(10), "the coarser row's shift");
            // Two rows hold items with no parent, and each row few starts: each apart.
            assert!(d.rows.iter().all(|r| matches!(r.starts, Counts::Few(_))));
            assert_eq!((d.items(), d.top()), (56, 11));
            let all = (0, 1 << 20);
            assert_eq!(d.count(all.0, all.1, 0.0), (11, 1));
            assert_eq!(row_count(&d, 0, all.0, all.1, 0.0), (10, 0));
            assert_eq!(row_count(&d, 1, all.0, all.1, 0.0), (1, 0), "the summary");
            assert_eq!(row_count(&d, 2, all.0, all.1, 0.0), (45, 1));
            // Row 2's bucket 12 lies at 3,072 to 3,328, in the ladder's bucket 3; its bucket 100
            // at 25,600, in the ladder's bucket 25.
            let b = 1 << 10;
            assert_eq!(row_count(&d, 2, 3 * b, 4 * b, 0.0), (40, 1));
            assert_eq!(row_count(&d, 2, 25 * b, 26 * b, 0.0), (5, 0));
            assert_eq!(row_count(&d, 0, 25 * b, 26 * b, 0.0), (0, 0));
        }
    }

    /// An overview's row that alone holds items with no parent, and no other, draws from the
    /// ladder itself; a row with more starts than a row keeps apart, from levels of its own at the
    /// ladder's shift; the rest, and every row's conditions here, apart. Each counts what the
    /// record says, from the ladder and from its finest levels alone.
    #[test]
    fn an_overview_shares_its_ladder_with_the_row_that_is_all_of_it_and_keeps_few_starts_apart() {
        use rec::CountOf::Children;
        let children = |row: u8, buckets: Vec<(u64, u64)>| rec::RowDensity {
            row,
            shift: 4,
            counts: vec![rec::Count {
                of: Children,
                buckets,
            }],
        };
        // Buckets of 16 ticks. Row 0: a start in every other bucket from 0, ten of them
        // conditions. Row 1: three parts in each bucket between, too many to keep apart. Row 2:
        // two parts in bucket 7.
        let n = FEW_AT_MOST as u64 + 1_000;
        let record = record_of(vec![
            row_of(
                0,
                4,
                (0..n).map(|k| (2 * k, 1)).collect(),
                (0..10).map(|k| (200 * k, 1)).collect(),
            ),
            children(1, (0..n).map(|k| (2 * k + 1, 3)).collect()),
            children(2, vec![(7, 2)]),
        ]);
        let (schema, map) = (rows(3), Mapping::IDENTITY);
        for d in [
            Density::overview(&schema, &record, &BTreeMap::new(), &map),
            Density::overview_finest(&schema, &record, &BTreeMap::new(), &map),
        ] {
            assert!(matches!(d.rows[0].starts, Counts::Shared));
            assert!(matches!(d.rows[0].marks, Counts::Few(_)));
            assert!(matches!(&d.rows[1].starts, Counts::Own(l) if l.levels[0].shift == 4));
            assert!(matches!(d.rows[2].starts, Counts::Few(_)));
            let all = (0, 1 << 30);
            for per in [0.0, 16.0, 1e6] {
                assert_eq!(row_count(&d, 0, all.0, all.1, per), (n, 10), "at {per}");
                assert_eq!(row_count(&d, 1, all.0, all.1, per), (3 * n, 0));
                assert_eq!(row_count(&d, 2, all.0, all.1, per), (2, 0));
            }
            // Buckets 0 and 1: row 0's first start, a condition, and row 1's first parts.
            assert_eq!(row_count(&d, 0, 0, 32, 0.0), (1, 1));
            assert_eq!(row_count(&d, 1, 0, 32, 0.0), (3, 0));
            // Bucket 7, 112 to 128: row 1's and row 2's parts, each by the bucket a range meets,
            // as the ladder counts, however the row keeps them.
            assert_eq!(row_count(&d, 1, 112, 128, 0.0), (3, 0));
            assert_eq!(row_count(&d, 2, 112, 128, 0.0), (2, 0));
            assert_eq!(row_count(&d, 2, 120, 121, 0.0), (2, 0));
            assert_eq!(row_count(&d, 2, 128, 200, 0.0), (0, 0));
            assert_eq!(d.count(all.0, all.1, 0.0), (n, 10));
        }
    }

    /// A row that shared a pass's ladder takes the ladder's counts as its own when an item of
    /// another row with no parent comes, or a part of its own: apart while few, else in levels of
    /// the ladder's shifts and spans. Its counts hold either way, and the other row's start apart.
    #[test]
    fn a_row_that_shared_the_ladder_keeps_its_counts_when_another_rows_item_comes() {
        let closed = |kind: u16, start: Tick, parent: bool| {
            let mut i = Item::new(Id::new(KindId(kind), start), start);
            i.end = Some(start + 1);
            i.status = Some(Status::Complete);
            i.parent = parent.then(|| Id::new(KindId(0), start));
            Closed::of(&i).unwrap()
        };
        let map = Mapping::IDENTITY;
        for (few, kept) in [(FEW_AT_MOST, "apart"), (4, "in levels")] {
            for (other, parent) in [(1, false), (0, true)] {
                let mut d = Density::new(&rows(2));
                d.few_at_most = few;
                let row0: Vec<Closed> = (0..10).map(|k| closed(0, 1_000 * k, false)).collect();
                d.tally(&row0, &map);
                assert!(matches!(d.rows[0].starts, Counts::Shared), "{kept}");
                d.tally(&[closed(other, 4_500, parent)], &map);
                let now = &d.rows[0].starts;
                match parent {
                    false => assert!(match few {
                        4 => matches!(now, Counts::Own(_)),
                        _ => matches!(now, Counts::Few(_)),
                    }),
                    true => assert!(!matches!(now, Counts::Shared)),
                }
                d.tally(&[closed(0, 20_000, false)], &map);
                let all = (i64::MIN / 2, i64::MAX / 2);
                let mine = 11 + u64::from(parent);
                assert_eq!(row_count(&d, 0, all.0, all.1, 0.0), (mine, 0), "{kept}");
                assert_eq!(
                    row_count(&d, 0, 4_000, 5_000, 0.0),
                    (1 + u64::from(parent), 0)
                );
                assert_eq!(row_count(&d, 1, all.0, all.1, 0.0), (u64::from(!parent), 0));
                assert_eq!(d.count(all.0, all.1, 0.0).0, 11 + u64::from(!parent));
            }
        }
    }

    /// The levels above a finest one, every bucket left as `above` would make it, then cleared.
    fn ladder(first: i64, counts: Vec<u32>, marked: Vec<u32>) -> Density {
        let mut levels = vec![Level {
            shift: 0,
            first,
            counts,
            marked,
        }];
        while levels.last().unwrap().counts.len() > 2 {
            let next = levels.last().unwrap().above();
            levels.push(next);
        }
        for l in &mut levels[1..] {
            l.counts.fill(0);
            l.marked = vec![];
        }
        Density {
            ladder: Ladder { levels },
            ..Density::default()
        }
    }

    /// `carry` as it summed a bucket at a time.
    fn carry_by_bucket(d: &mut Density, mut a: i64, mut b: i64) {
        let levels = &mut d.ladder.levels;
        for k in 1..levels.len() {
            (a, b) = (a >> 1, b >> 1);
            let (below, above) = levels.split_at_mut(k);
            let (from, to) = (&below[k - 1], &mut above[0]);
            let at = |j: i64| {
                let i = usize::try_from(j - from.first).ok()?;
                Some((*from.counts.get(i)?, from.marked_at(i)))
            };
            for j in a..=b {
                let (c, m) = [at(2 * j), at(2 * j + 1)]
                    .into_iter()
                    .flatten()
                    .fold((0u32, 0u32), |(c, m), (x, y)| {
                        (c.saturating_add(x), m.saturating_add(y))
                    });
                let i = (j - to.first) as usize;
                if let Some(x) = to.counts.get_mut(i) {
                    *x = c;
                    to.set_marked(i, m);
                }
            }
        }
    }

    /// Carried over slices, each level above sums the pairs below it as a bucket at a time did,
    /// its marks too: whether the finest level starts on a pair's first bucket or its second, ends
    /// inside a pair, carries all of it or part, holds marks or none.
    #[test]
    fn carry_sums_each_pair_below_as_a_bucket_at_a_time_did() {
        // Five buckets from bucket 1: above them, 1 alone, then 2 + 3 and 4 + 5.
        let mut d = ladder(1, vec![1, 2, 3, 4, 5], vec![]);
        d.carry(1, 5);
        assert_eq!(d.ladder.levels[1].counts, [1, 5, 9]);
        assert_eq!(
            (d.ladder.levels[2].first, &d.ladder.levels[2].counts[..]),
            (0, &[6, 9][..])
        );
        for first in [0i64, 1, 6, 7] {
            for len in [1usize, 2, 3, 8, 13] {
                let counts: Vec<u32> = (0..len as u32).map(|k| k * 7 % 5 + 1).collect();
                let none = vec![];
                let some: Vec<u32> = (0..len as u32).map(|k| u32::from(k % 3 == 1) * 2).collect();
                for marked in [&none, &some] {
                    let last = first + len as i64 - 1;
                    for (a, b) in [
                        (first, last),
                        (first + 1, last),
                        (first, first),
                        (last, last),
                    ] {
                        let (a, b) = (a.min(last), b.max(a.min(last)));
                        let mut by_slice = ladder(first, counts.clone(), marked.clone());
                        let mut by_bucket = ladder(first, counts.clone(), marked.clone());
                        by_slice.carry(a, b);
                        carry_by_bucket(&mut by_bucket, a, b);
                        for (x, y) in by_slice.ladder.levels.iter().zip(&by_bucket.ladder.levels) {
                            let at = format!("{first} {len} {a}..={b} at shift {}", x.shift);
                            assert_eq!((x.first, &x.counts), (y.first, &y.counts), "{at}");
                            let marks = |l: &Level| {
                                (0..l.counts.len())
                                    .map(|k| l.marked_at(k))
                                    .collect::<Vec<_>>()
                            };
                            assert_eq!(marks(x), marks(y), "marks, {at}");
                        }
                    }
                }
            }
        }
    }

    /// Its finest level alone, an overview counts a window's items, decides what it draws and
    /// finds the summaries a window meets as its ladder does.
    #[test]
    fn an_overview_without_its_ladder_counts_and_draws_as_the_ladder_does() {
        let record = record_of(vec![row_of(
            0,
            10,
            vec![(5, 200), (40, 1), (900, 7)],
            vec![(5, 2)],
        )]);
        let mut summary = Item::new(Id::new(KindId(2), 7_000), 7_000);
        summary.end = Some(9_000);
        summary.status = Some(Status::Complete);
        let summaries = BTreeMap::from([(summary.id, summary)]);
        let map = Mapping::IDENTITY;
        let schema = rows(3);
        let (ladder, finest) = (
            Density::overview(&schema, &record, &summaries, &map),
            Density::overview_finest(&schema, &record, &summaries, &map),
        );
        assert!(ladder.heap().1.len() > 1);
        assert_eq!(
            finest.heap().1.len(),
            1,
            "a ladder built above the finest level"
        );
        let counts = |d: &Density| (d.items(), d.top());
        assert_eq!(
            counts(&finest),
            counts(&ladder),
            "counted unlike the ladder"
        );
        // 200, 1 and 7 starts and the summary; the conditions aren't items.
        assert_eq!(counts(&finest), (209, 209));
        let b = 1i64 << 10;
        for w in [
            0..b,
            5 * b..6 * b,
            0..100 * b,
            30 * b..2_000 * b,
            7_000..7_001,
        ] {
            assert_eq!(
                finest.count(w.start, w.end, 0.0),
                ladder.count(w.start, w.end, 0.0),
                "{w:?}"
            );
            for width in [1.0, 10.0, 100.0, 1000.0] {
                let said = |d: &Density| (d.draws(&w, width), d.crowded(&w, width));
                assert_eq!(said(&finest), said(&ladder), "{w:?} over {width}");
            }
        }
        assert_eq!(finest.count(0, 1_000 * b, 0.0), (209, 2));
        let met = |d: &Density, w: std::ops::Range<i64>| -> Vec<Id> {
            d.meeting(&summaries, &map, &w, 0).map(|i| i.id).collect()
        };
        for w in [0..7_000, 8_000..8_001, 9_000..20_000] {
            assert_eq!(met(&finest, w.clone()), met(&ladder, w.clone()), "{w:?}");
        }
        assert_eq!(met(&finest, 8_000..8_001), [Id::new(KindId(2), 7_000)]);
        // A record's level past `FINEST` buckets, a level coarser, as the ladder's finest.
        let wide = record_of(vec![row_of(
            0,
            0,
            vec![(0, 300), ((1 << 20) + 1, 1)],
            vec![],
        )]);
        let none = BTreeMap::new();
        let (l, f) = (
            Density::overview(&schema, &wide, &none, &map),
            Density::overview_finest(&schema, &wide, &none, &map),
        );
        let level = |d: &Density| {
            (
                d.ladder.levels[0].shift,
                d.ladder.levels[0].first,
                d.ladder.levels[0].counts.len(),
            )
        };
        assert_eq!(level(&f), level(&l), "a finest level unlike the ladder's");
        assert_eq!(level(&f).0, 1);
        // A record's level of `FINEST` buckets exactly, kept.
        let full = record_of(vec![row_of(
            0,
            0,
            vec![(0, 1), (FINEST as u64 - 1, 1)],
            vec![],
        )]);
        let (l, f) = (
            Density::overview(&schema, &full, &none, &map),
            Density::overview_finest(&schema, &full, &none, &map),
        );
        assert_eq!(level(&f), level(&l), "a finest level unlike the ladder's");
        assert_eq!(level(&f), (0, 0, FINEST));
    }

    /// An estimate's share of a window: a bucket the window cuts counts for the share of it the
    /// window covers, where `count` takes it whole; and the window narrower than a bucket isn't
    /// crowded for the bucket's whole count.
    #[test]
    fn a_share_counts_the_buckets_a_window_cuts_by_how_much_it_covers() {
        // Buckets of 2^10 ticks: 300 starts in bucket 5, 100 in bucket 6.
        let record = record_of(vec![row_of(0, 10, vec![(5, 300), (6, 100)], vec![])]);
        let d = Density::overview(&rows(1), &record, &BTreeMap::new(), &Mapping::IDENTITY);
        let b = 1 << 10;
        // A tenth of bucket 5: count takes 300, the share 30.
        let tenth = 5 * b..5 * b + b / 10;
        assert_eq!(d.count(tenth.start, tenth.end, 0.0).0, 300);
        assert!((d.share(tenth.start, tenth.end) - 30.0).abs() < 1.0);
        // The second half of bucket 5 and the first quarter of 6: 150 and 25.
        assert!((d.share(5 * b + b / 2, 6 * b + b / 4) - 175.0).abs() < 1.0);
        // Whole buckets as count has them, and nothing outside them or for an empty range.
        assert_eq!(d.share(5 * b, 7 * b), 400.0);
        // A range ending where a bucket ends takes nothing of the next.
        assert_eq!(d.share(5 * b, 6 * b), 300.0);
        assert_eq!((d.share(0, 5 * b), d.share(6 * b, 6 * b)), (0.0, 0.0));
        // Over 100 points, 30 starts aren't crowded; the bucket's 300 are.
        assert!(d.crowded(&tenth, 100.0) && !d.crowded_by_share(&tenth, 100.0));
    }

    /// A bucket whose start lies past the axis's last tick is placed at that tick: at shift 62,
    /// bucket 1 starts at 2^62, and buckets 2 and `u64::MAX` past the axis, so the span ends at its
    /// last tick and the one bucket there holds them all.
    #[test]
    fn a_bucket_past_the_axis_lies_at_its_end() {
        let record = record_of(vec![row_of(
            0,
            62,
            vec![(1, 3), (2, 4), (u64::MAX, 5)],
            vec![],
        )]);
        let d = Density::overview(&rows(1), &record, &BTreeMap::new(), &Mapping::IDENTITY);
        assert_eq!((d.lo, d.hi), (1 << 62, i64::MAX));
        assert_eq!(d.count(i64::MAX - 1, i64::MAX, 0.0).0, 12);
    }

    /// A record's finest level spanning more than `FINEST` buckets at its shift is held a level
    /// coarser, two buckets a bucket: the overview draws only columns at least that coarser
    /// bucket wide, and leaves narrower ones, though wider than the record's, to a chain.
    #[test]
    fn an_overview_coarser_than_its_records_finest_level_draws_only_its_own_buckets() {
        // 300 starts in bucket 0 and one in bucket 2^20 + 1, a tick a bucket: 2^20 + 2 buckets.
        let record = record_of(vec![row_of(
            0,
            0,
            vec![(0, 300), ((1 << 20) + 1, 1)],
            vec![],
        )]);
        let d = Density::overview(&rows(1), &record, &BTreeMap::new(), &Mapping::IDENTITY);
        assert_eq!(
            d.ladder.levels[0].shift, 1,
            "the record's level holds more than FINEST"
        );
        assert_eq!(d.count(0, 2, 0.0), (300, 0));
        // Columns of 1.5 ticks: wider than the record's buckets, narrower than its own.
        assert!(
            !d.draws(&(0..150), 100.0),
            "drawn though its buckets are wider than a column"
        );
        assert!(d.crowded(&(0..150), 100.0));
        // Columns of 2 ticks, its buckets' width: drawn as it is.
        assert!(d.draws(&(0..200), 100.0));
    }

    /// `count` summed bucket by bucket at the level it picks.
    fn flat(d: &Density, from: i64, to: i64, per: f64) -> (u64, u64) {
        let levels = &d.ladder.levels;
        let Some(l) = (levels.iter())
            .rev()
            .find(|l| ((1u128 << l.shift) as f64) <= per)
            .or(levels.first())
        else {
            return (0, 0);
        };
        let a = ((from >> l.shift) - l.first).max(0) as usize;
        let b = ((((to - 1) >> l.shift) - l.first + 1).max(0) as usize).min(l.counts.len());
        if a >= b {
            return (0, 0);
        }
        let c = l.counts[a..b].iter().map(|&x| u64::from(x)).sum();
        let m = l.marked_in(a, b);
        (c, m)
    }

    /// Items starting in time order, some long and some closing incomplete, opened and closed in
    /// batches as a forward pass would, with a density grown after each to the start frontier.
    /// The store keeps `keep`.
    fn grown(seed: u64, keep: Span) -> (escapement_tickwave_decode::Store, Density) {
        grown_seeing(seed, keep, FEW_AT_MOST, |_, _, _| {})
    }

    /// `grown`, a row keeping no more than `few` ticks apart, `seen` handed the density, the
    /// store's items and the frontier after each step.
    fn grown_seeing(
        seed: u64,
        keep: Span,
        few: usize,
        mut seen: impl FnMut(&Density, &BTreeMap<Id, Item>, Tick),
    ) -> (escapement_tickwave_decode::Store, Density) {
        use escapement_tickwave_decode::{Cause, Op, Store};
        let mut rng = seed;
        let mut next = |n: u64| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng % n
        };
        let map = Mapping::new(
            0,
            0,
            escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
        );
        // (start, end, incomplete, anchor), by start; one in five anchored inside it.
        let mut items = vec![];
        let mut t = -2_000_000i64;
        for _ in 0..4_000 {
            t += 1 + next(1_000) as i64;
            let len = match next(50) {
                0 => 200_000 + next(2_000_000) as i64,
                _ => 1 + next(800) as i64,
            };
            let anchor = if next(5) == 0 {
                t + next(len as u64) as i64
            } else {
                t
            };
            items.push((t, t + len, next(7) == 0, anchor));
        }
        // The first long and anchored near its end, so it is counted after items starting later.
        if let Some(first) = items.first_mut() {
            *first = (first.0, first.0 + 1_000_000, false, first.0 + 999_000);
        }
        let mut store = Store::with_keep(vec![keep]);
        let mut d = Density::new(&rows(3));
        d.few_at_most = few;
        let (mut opened, mut closed) = (0, vec![false; items.len()]);
        while opened < items.len() || closed.iter().any(|c| !c) {
            // Open up to the next few starts, then close everything ending before the last.
            let upto = (opened + 1 + next(60) as usize).min(items.len());
            let now = items.get(upto).map_or(i64::MAX, |i| i.0);
            let mut ops = vec![];
            for (k, &(start, _, _, anchor)) in items.iter().enumerate().take(upto).skip(opened) {
                let id = Id::new(KindId((k % 3) as u16), anchor);
                ops.push(Op::Open {
                    id,
                    parent: None,
                    start,
                });
            }
            opened = upto;
            for (k, &(_, end, bad, anchor)) in items.iter().enumerate().take(opened) {
                if !closed[k] && end <= now {
                    let id = Id::new(KindId((k % 3) as u16), anchor);
                    let status = if bad {
                        Status::Incomplete(Cause(0))
                    } else {
                        Status::Complete
                    };
                    ops.push(Op::Close {
                        cut: None,
                        id,
                        end,
                        status,
                    });
                    closed[k] = true;
                }
            }
            store.apply_batch(&ops, 1 << 20).unwrap();
            // A host's frontier can lag where the items are: no new one starts before it. At no
            // lag, the next item is anchored at the frontier itself.
            let lag = if next(3) == 0 { 0 } else { next(5_000) as i64 };
            let frontier = now.saturating_sub(lag);
            d.grow(store.items(), &map, condition, frontier);
            seen(&d, store.items(), frontier);
        }
        (store, d)
    }

    fn all() -> Span {
        Span {
            start: Tick::MIN,
            end: Tick::MAX,
        }
    }

    /// The paint of every item of `items` that `of` gives, as egui's `driver_paints` writes it:
    /// each driven field's role and its span on the axis.
    fn paint_of<'a>(
        schema: &Schema,
        of: impl Iterator<Item = &'a Item>,
        map: &Mapping,
        w: &std::ops::Range<i64>,
    ) -> Vec<(u16, std::ops::Range<i64>)> {
        let axis = |t: Tick| map.axis_saturating(t);
        let mut out = vec![];
        for item in of {
            for f in &item.fields {
                let (Some(span), Some(d)) = (f.span, f.driver) else {
                    continue;
                };
                let span = axis(span.start)..axis(span.end);
                if usize::from(d.0) < schema.roles.len() && span.end > w.start && span.start < w.end
                {
                    out.push((d.0, span));
                }
            }
        }
        out
    }

    /// A store growing as a host's does, its items driven over fields set as they open or later,
    /// some long, some with a part that is driven itself; and the paint of the items `driving`
    /// gives at each snapshot is the paint of every item the window meets, in id order, as
    /// walking each of them gives it. Once with the frontier always behind, so long items turn short as more
    /// are counted, and once at no lag a third of the time.
    #[test]
    fn the_paint_from_the_driven_items_is_the_paint_of_every_item() {
        paint_of_every_item(false);
        paint_of_every_item(true);
    }

    fn paint_of_every_item(no_lag: bool) {
        use escapement_tickwave_decode::{FieldId, Op, Role, Store};
        let mut rng = 0xd71e_u64;
        let mut next = |n: u64| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng % n
        };
        let map = Mapping::new(
            0,
            0,
            escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
        );
        let schema = Schema::new(vec![]).with_roles(["probe", "target"]);
        let driven = |id, field, start, end, role| Op::Set {
            id,
            field: FieldId(field),
            value: Value::Phase,
            span: Some(Span { start, end }),
            driver: Some(Role(role)),
        };
        // (start, end, anchor, driven when it opens, driven when it closes, with a driven part)
        let mut items = vec![];
        let mut t = 0i64;
        for _ in 0..3_000 {
            // Apart by more than an anchor can lie past its start, so no two ids meet.
            t += 11 + next(400) as i64;
            let len = match next(40) {
                0 => 100_000 + next(400_000) as i64,
                _ => 10 + next(600) as i64,
            };
            let anchor = t + if next(4) == 0 { next(10) as i64 } else { 0 };
            items.push((t, t + len, anchor, next(3) == 0, next(3) == 0, next(5) == 0));
        }
        let mut store = Store::with_keep(vec![all()]);
        let mut d = Density::default();
        let (mut opened, mut closed) = (0, vec![false; items.len()]);
        let mut now = 0;
        let mut checked = 0;
        while closed.iter().any(|c| !c) {
            now += 1 + next(20_000) as i64;
            let mut ops = vec![];
            let upto = items.partition_point(|i| i.0 < now);
            let opening = items.iter().enumerate().take(upto).skip(opened);
            for (k, &(start, end, anchor, at_open, _, part)) in opening {
                let id = Id::new(KindId(0), anchor);
                ops.push(Op::Open {
                    id,
                    parent: None,
                    start,
                });
                if at_open {
                    ops.push(driven(id, 0, start, start + 5, (k % 2) as u16));
                }
                if part {
                    let p = Id::new(KindId(1), start);
                    ops.push(Op::Open {
                        id: p,
                        parent: Some(id),
                        start,
                    });
                    ops.push(driven(p, 0, start, (start + 4).min(end), 1));
                    ops.push(Op::Close {
                        cut: None,
                        id: p,
                        end: (start + 4).min(end),
                        status: Status::Complete,
                    });
                }
            }
            opened = upto;
            for (&(_, end, anchor, _, at_close, _), closed) in
                items.iter().zip(&mut closed).take(opened)
            {
                if !*closed && end <= now {
                    let id = Id::new(KindId(0), anchor);
                    if at_close {
                        ops.push(driven(id, 1, end - 3, end, 0));
                    }
                    ops.push(Op::Close {
                        cut: None,
                        id,
                        end,
                        status: Status::Complete,
                    });
                    *closed = true;
                }
            }
            store.apply_batch(&ops, 1 << 20).unwrap();
            // At no lag, a short item still open is counted, and closes after later ones are.
            let lag = if no_lag && next(3) == 0 {
                0
            } else {
                next(30_000) as i64
            };
            let frontier = now.saturating_sub(lag);
            d.grow(store.items(), &map, condition, frontier);
            for _ in 0..8 {
                let from = next(now.max(1) as u64 + 50_000) as i64 - 20_000;
                let w = from..from + 1 + next(60_000) as i64;
                // Before an item is counted every window is crowded, and a view draws no paint.
                if d.crowded(&w, 1e12) {
                    continue;
                }
                let got = paint_of(&schema, d.driving(store.items(), &map, &w), &map, &w);
                let walked = paint_of(
                    &schema,
                    d.meeting(store.items(), &map, &w, Tick::MAX),
                    &map,
                    &w,
                );
                let every = (store.items().values())
                    .filter(|i| i.start < w.end && i.end.unwrap_or(Tick::MAX) >= w.start);
                assert_eq!(got, walked, "{w:?} at {now}, frontier {frontier}");
                assert_eq!(got, paint_of(&schema, every, &map, &w), "{w:?} at {now}");
                checked += usize::from(!got.is_empty());
            }
        }
        assert!(checked > 100, "windows that hold paint: {checked}");
        assert!(d.driving.len() > 1_000, "{}", d.driving.len());
        assert!(
            d.held.iter().any(|h| h.drives),
            "a long driven item is held"
        );
    }

    /// A short driven item anchored past a later one's start comes after it in id order: a window
    /// that meets it finds it, though the item before it starts past the window.
    #[test]
    fn a_driven_item_anchored_past_a_later_ones_start_is_found() {
        use escapement_tickwave_decode::{FieldId, Op, Role, Store};
        let map = Mapping::new(
            0,
            0,
            escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
        );
        let schema = Schema::new(vec![]).with_roles(["probe"]);
        let mut store = Store::with_keep(vec![all()]);
        // (start, end, anchor, driven): the first over 0..60 anchored at 50, the second over
        // 20..30 anchored at 21, then a thousand short ones so both count as short.
        let mut items = vec![(0, 60, 50, true), (20, 30, 21, true)];
        items
            .extend((0..1_000).map(|k| (1_000 + 100 * k, 1_010 + 100 * k, 1_000 + 100 * k, false)));
        for (start, end, anchor, driven) in items {
            let id = Id::new(KindId(0), anchor);
            let mut ops = vec![Op::Open {
                id,
                parent: None,
                start,
            }];
            ops.extend(driven.then_some(Op::Set {
                id,
                field: FieldId(0),
                value: Value::Phase,
                span: Some(Span { start, end }),
                driver: Some(Role(0)),
            }));
            ops.push(Op::Close {
                cut: None,
                id,
                end,
                status: Status::Complete,
            });
            store.apply_batch(&ops, 8).unwrap();
        }
        let d = Density::of(&one_row(), store.items(), &map, condition);
        assert_eq!(d.driving.len(), 2, "both driven items are short");
        let w = 0..10;
        assert!(!d.crowded(&w, 100.0));
        let paint = paint_of(&schema, d.driving(store.items(), &map, &w), &map, &w);
        assert_eq!(paint, [(0, 0..60)]);
    }

    /// A window chain's density counts starts over its axis alone, however far before it the
    /// chain's items start, its finest level as fine as `WINDOW_FINEST` buckets over the axis
    /// allow. Over the axis it counts what lies there exactly, at that level's buckets, and finds
    /// every item that meets a window inside it, those starting before the axis too.
    #[test]
    fn a_window_density_counts_over_its_axis_alone() {
        let map = Mapping::new(
            0,
            0,
            escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
        );
        let (store, _) = grown(0x5ea1, all());
        let items = store.items();
        // 600,000 ticks of the store's 2,000,000 of starts.
        let axis = -1_000_000..-400_000;
        let mut d = Density::within(&one_row(), &axis);
        d.grow(items, &map, condition, Tick::MAX);
        assert_eq!(
            d.ladder.levels[0].shift, 3,
            "75,000 buckets of 8 ticks, where 2^17 buckets of 4 can't span the axis"
        );
        let top_starting = |from: i64, to: i64| {
            (items.values())
                .filter(|i| i.parent.is_none() && from <= i.start && i.start < to)
                .count() as u64
        };
        let mut rng = 0x51ed_u64;
        let mut next = |n: u64| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng % n
        };
        for _ in 0..300 {
            let from = axis.start + 8 * next(70_000) as i64;
            let to = (from + 8 * (1 + next(5_000) as i64)).min(axis.end);
            assert_eq!(
                d.count(from, to, 0.0).0,
                top_starting(from, to),
                "{from}..{to}"
            );
            let window = from..to;
            let found: Vec<Id> = d
                .meeting(items, &map, &window, Tick::MAX)
                .map(|i| i.id)
                .collect();
            let meets: Vec<Id> = (items.values())
                .filter(|i| i.start < to && i.end.unwrap_or(Tick::MAX) >= from)
                .map(|i| i.id)
                .collect();
            assert_eq!(found, meets, "{from}..{to}");
        }
    }

    /// A tally kept to a span chooses its long items as a tally of every start does, from how
    /// thickly every item it counts lies, though it buckets the starts in the span alone: over
    /// every item counted so far, an item at a time as a pass closes them. So does a density kept to
    /// a span that grows from a store, as a window chain's does.
    #[test]
    fn a_tally_kept_to_a_span_holds_the_long_items_a_whole_one_does() {
        let map = Mapping::new(
            0,
            0,
            escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
        );
        let (store, _) = grown(0x7a11, all());
        let mut closed: Vec<Closed> = store.items().values().filter_map(Closed::of).collect();
        closed.sort_by_key(|c| (c.end, c.id));
        let mut whole = Density::new(&rows(3));
        let mut kept = Density::within(&rows(3), &(0..2_000));
        for batch in closed.chunks(1) {
            whole.tally(batch, &map);
            kept.tally(batch, &map);
        }
        assert!(kept.count(0, 2_000, 0.0).0 < whole.count(-3_000_000, 3_000_000, 0.0).0);
        assert_eq!((kept.long, kept.held.len()), (whole.long, whole.held.len()));
        let mut kept = Density::within(&rows(3), &(0..2_000));
        let (_, whole) = grown_seeing(0x7a11, all(), FEW_AT_MOST, |_, items, frontier| {
            kept.grow(items, &map, condition, frontier)
        });
        assert_eq!((kept.long, kept.held.len()), (whole.long, whole.held.len()));
    }

    /// A density tallied from a pass that keeps nothing, batch by batch in the order items close,
    /// counts as one built from a store that kept them all.
    #[test]
    fn a_tallied_density_counts_as_one_built_from_the_kept_items() {
        let map = Mapping::new(
            0,
            0,
            escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
        );
        let (store, _) = grown(0x7a11, all());
        let built = Density::of(&rows(3), store.items(), &map, condition);
        let mut closed: Vec<Closed> = store.items().values().filter_map(Closed::of).collect();
        closed.sort_by_key(|c| (c.end, c.id));
        let mut tallied = Density::new(&rows(3));
        let mut rng = 0x9e37_u64;
        let mut next = |n: u64| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng % n
        };
        let mut rest = &closed[..];
        while !rest.is_empty() {
            let (batch, more) = rest.split_at((1 + next(90) as usize).min(rest.len()));
            tallied.tally(batch, &map);
            rest = more;
        }
        assert_eq!(tallied.items(), built.items());
        assert_eq!(tallied.longest, built.longest);
        for _ in 0..400 {
            let from = -2_100_000 + next(4_500_000) as i64;
            let to = from + 1 + next(3_000_000) as i64;
            let per = [0.0, 1.0, 37.0, 4096.0, 1e9][next(5) as usize];
            assert_eq!(tallied.count(from, to, per), built.count(from, to, per));
            for r in 0..3 {
                assert_eq!(
                    row_count(&tallied, r, from, to, per),
                    row_count(&built, r, from, to, per),
                    "row {r}"
                );
            }
            let w = from..to;
            assert_eq!(tallied.crowded(&w, 800.0), built.crowded(&w, 800.0));
        }
        let marked = closed.iter().filter(|c| closed_condition(c)).count() as u64;
        assert!(marked > 0);
        assert_eq!(tallied.count(i64::MIN / 2, i64::MAX / 2, 1e18).1, marked);
    }

    #[test]
    fn a_density_grown_with_its_store_counts_as_one_built_at_the_end() {
        let map = Mapping::new(
            0,
            0,
            escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
        );
        let (store, grown) = grown(0x5eed, all());
        let built = Density::of(&rows(3), store.items(), &map, condition);
        assert_eq!(grown.items(), built.items());
        assert_eq!(grown.items(), store.items().len() as u64);
        assert_eq!(grown.longest, built.longest);
        // The long items, 200,000 ticks and more, held apart; the short ones within reach.
        assert!(grown.reach <= 800, "{}", grown.reach);
        let long = (store.items().values())
            .filter(|i| i.end.unwrap() - i.start >= 200_000)
            .count();
        assert_eq!(grown.held.len(), long);
        let mut rng = 0x1234_u64;
        let mut next = |n: u64| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng % n
        };
        for _ in 0..400 {
            let from = -2_100_000 + next(4_500_000) as i64;
            let to = from + 1 + next(3_000_000) as i64;
            let per = [0.0, 1.0, 37.0, 4096.0, 1e9][next(5) as usize];
            assert_eq!(grown.count(from, to, per), built.count(from, to, per));
            for r in 0..3 {
                assert_eq!(
                    row_count(&grown, r, from, to, per),
                    row_count(&built, r, from, to, per),
                    "row {r}"
                );
            }
            let w = from..to;
            let ids = |d: &Density| -> Vec<Id> {
                d.meeting(store.items(), &map, &w, Tick::MAX)
                    .map(|i| i.id)
                    .collect()
            };
            assert_eq!(ids(&grown), ids(&built), "{w:?}");
        }
    }

    #[test]
    fn a_growing_density_finds_every_item_and_counts_every_counted_one_at_each_snapshot() {
        // At the default, each row's few starts kept apart; at 200, each row past them in levels
        // of its own.
        for few in [FEW_AT_MOST, 200] {
            growing_at_each_snapshot(few);
        }
    }

    fn growing_at_each_snapshot(few: usize) {
        let map = Mapping::new(
            0,
            0,
            escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
        );
        let mut rng = 0x77_u64;
        let mut next = |n: u64| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng % n
        };
        let (mut steps, mut own) = (0, 0);
        grown_seeing(0xfeed, all(), few, |d, items, frontier| {
            steps += 1;
            if steps % 5 != 1 {
                return;
            }
            let levels = &d.ladder.levels;
            assert!(levels[0].counts.len() <= FINEST && levels.last().unwrap().counts.len() <= 2);
            assert!(levels.windows(2).all(|l| l[1].shift == l[0].shift + 1));
            // Counted: the items anchored before the frontier, as a density built over them.
            let counted: BTreeMap<Id, Item> = (items.iter())
                .filter(|(id, _)| id.anchor < frontier)
                .map(|(id, i)| (*id, i.clone()))
                .collect();
            let built = Density::of(&rows(3), &counted, &map, condition);
            assert_eq!(d.items(), built.items());
            // Each row's levels of its own are the ladder's.
            let shape = |l: &[Level]| -> Vec<(u8, i64, usize)> {
                l.iter()
                    .map(|l| (l.shift, l.first, l.counts.len()))
                    .collect()
            };
            for c in d.rows.iter().flat_map(|r| [&r.starts, &r.marks]) {
                if let Counts::Own(l) = c {
                    assert_eq!(shape(&l.levels), shape(levels));
                    own += 1;
                }
            }
            for _ in 0..40 {
                let from = -2_100_000 + next(4_500_000) as i64;
                let w = from..from + 1 + next(400_000) as i64;
                let per = [0.0, 1.0, 37.0, 4096.0, 1e9][next(5) as usize];
                assert_eq!(
                    d.count(w.start, w.end, per),
                    built.count(w.start, w.end, per)
                );
                // And at the finest level, against the counted items' starts bucket by bucket.
                let s = d.ladder.levels[0].shift;
                let (a, b) = (w.start >> s, (w.end - 1) >> s);
                let bucketed = |i: &&Item| (a..=b).contains(&(i.start >> s));
                let inside = counted.values().filter(bucketed);
                let marked = inside.clone().filter(|i| condition(i)).count() as u64;
                assert_eq!(
                    d.count(w.start, w.end, 0.0),
                    (inside.clone().count() as u64, marked)
                );
                // Each row its own kind's, by bucket, however it keeps them.
                for r in 0..3u16 {
                    let of = inside.clone().filter(|i| i.id.kind == KindId(r));
                    let marked = of.clone().filter(|i| condition(i)).count() as u64;
                    assert_eq!(
                        row_count(d, usize::from(r), w.start, w.end, 0.0),
                        (of.count() as u64, marked),
                        "row {r}"
                    );
                }
                // Found: every item the window meets, an open one reaching past it.
                let want: Vec<Id> = (items.values())
                    .filter(|i| i.start < w.end && i.end.unwrap_or(Tick::MAX) >= w.start)
                    .map(|i| i.id)
                    .collect();
                let got: Vec<Id> = (d.meeting(items, &map, &w, Tick::MAX))
                    .map(|i| i.id)
                    .collect();
                assert_eq!(got, want, "{w:?} at {frontier}");
            }
        });
        assert!(steps > 50);
        assert_eq!(
            own > 0,
            few < FEW_AT_MOST,
            "{own} rows' counts in levels at {few}"
        );
    }

    #[test]
    fn a_growing_density_over_a_store_that_keeps_a_span_finds_only_what_it_keeps() {
        let map = Mapping::new(
            0,
            0,
            escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
        );
        let keep = Span {
            start: -500_000,
            end: 500_000,
        };
        let (store, d) = grown(0xabcd, keep);
        let w = -3_000_000..3_000_000;
        let found: Vec<Id> = (d.meeting(store.items(), &map, &w, Tick::MAX))
            .map(|i| i.id)
            .collect();
        let kept: Vec<Id> = store.items().keys().copied().collect();
        assert_eq!(found, kept);
    }

    #[test]
    fn exact_window_an_open_item_beside_a_short_one_keeps_boxes() {
        use escapement_tickwave_decode::{Op, Store};
        let schema = Schema::new(vec![
            KindDecl::new("item"),
            KindDecl::new("summary").as_summary().with_row(1),
        ]);
        for (kind, anchor) in [(0, 30), (0, 300), (1, 30)] {
            let mut store = Store::with_keep(vec![all()]);
            let id = Id::new(KindId(0), 10);
            let long = Id::new(KindId(kind), anchor);
            store
                .apply_batch(
                    &[
                        Op::Open {
                            id,
                            parent: None,
                            start: 10,
                        },
                        Op::Close {
                            cut: None,
                            id,
                            end: 11,
                            status: Status::Complete,
                        },
                        Op::Open {
                            id: long,
                            parent: None,
                            start: 30,
                        },
                    ],
                    8,
                )
                .unwrap();
            let mut d = Density::within(&schema, &(0..200));
            d.grow(store.items(), &Mapping::IDENTITY, condition, 200);
            d.note_open(store.items(), &Mapping::IDENTITY, 200);
            assert!(d.crowded(&(0..30), 10.));
            assert!(d.crowded(&(201..240), 10.));
            assert!(d.crowded(&(0..100), 2.));
            assert_eq!(d.crowded(&(0..100), 10.), kind == 1);
            store
                .apply_batch(
                    &[Op::Close {
                        cut: None,
                        id: long,
                        end: anchor + 1,
                        status: Status::Complete,
                    }],
                    8,
                )
                .unwrap();
            d.grow(store.items(), &Mapping::IDENTITY, condition, 400);
            d.note_open(store.items(), &Mapping::IDENTITY, 400);
            assert!(d.crowded(&(0..10_000), 10.));
        }
    }

    #[test]
    fn the_cut_between_short_and_long_rises_as_long_items_become_common() {
        use escapement_tickwave_decode::{Op, Store};
        let map = Mapping::new(
            0,
            0,
            escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
        );
        let mut store = Store::with_keep(vec![all()]);
        let put = |store: &mut Store, k: i64, len: i64| {
            let (id, start) = (Id::new(KindId(0), k * 100), k * 100);
            let ops = [
                Op::Open {
                    id,
                    parent: None,
                    start,
                },
                Op::Close {
                    cut: None,
                    id,
                    end: start + len,
                    status: Status::Complete,
                },
            ];
            store.apply_batch(&ops, 8).unwrap();
        };
        // A few items 3,000 ticks long among short ones: held apart.
        for k in 0..25 {
            put(&mut store, k, if k % 5 == 0 { 3_000 } else { 1 + k % 10 });
        }
        let mut d = Density::default();
        d.grow(store.items(), &map, condition, 2_500);
        let long = d.long;
        assert_eq!(d.held.len(), 5);
        // Then two thousand more of them: holding them all apart would cost more than reaching.
        for k in 25..2_025 {
            put(&mut store, k, 3_000);
        }
        d.grow(store.items(), &map, condition, Tick::MAX);
        assert!(d.long > long && d.held.is_empty() && d.reach >= 3_000);
        for from in (-5_000..210_000).step_by(1_700) {
            let w = from..from + 900;
            let want: Vec<Id> = (store.items().values())
                .filter(|i| i.start < w.end && i.end.unwrap() >= w.start)
                .map(|i| i.id)
                .collect();
            let got: Vec<Id> = (d.meeting(store.items(), &map, &w, Tick::MAX))
                .map(|i| i.id)
                .collect();
            assert_eq!(got, want, "{w:?}");
        }
    }

    /// On a timeline that is not the axis, as an aligned source's or one slower than the axis's,
    /// a window finds every item it meets on the axis.
    #[test]
    fn a_density_finds_what_a_window_meets_on_a_timeline_that_is_not_the_axis() {
        use escapement_tickwave_decode::{Op, Store};
        use escapement_tickwave_view::format::model::Ratio;
        let mut store = Store::with_keep(vec![all()]);
        for k in 0..1_000 {
            let (id, start) = (Id::new(KindId(0), k * 100), k * 100);
            let ops = [
                Op::Open {
                    id,
                    parent: None,
                    start,
                },
                Op::Close {
                    cut: None,
                    id,
                    end: start + 40,
                    status: Status::Complete,
                },
            ];
            store.apply_batch(&ops, 8).unwrap();
        }
        let m = |n| Ratio::integer(n).unwrap();
        for map in [
            Mapping::new(1_000_000, 0, m(1)),
            Mapping::new(0, 0, m(2)),
            Mapping::new(-300, 50, m(3)),
        ] {
            let mut d = Density::default();
            d.grow(store.items(), &map, condition, Tick::MAX);
            let axis = |t| map.axis_saturating(t);
            for at in (0..100_000).step_by(7_919) {
                let w = axis(at)..axis(at) + 500;
                let want: Vec<Id> = (store.items().values())
                    .filter(|i| axis(i.start) < w.end && axis(i.end.unwrap()) >= w.start)
                    .map(|i| i.id)
                    .collect();
                let got: Vec<Id> = (d.meeting(store.items(), &map, &w, Tick::MAX))
                    .map(|i| i.id)
                    .collect();
                assert!(!want.is_empty());
                assert_eq!(got, want, "{w:?}");
            }
        }
    }

    #[test]
    fn a_count_through_the_levels_is_the_sum_of_its_buckets() {
        let mut rng = 0x5eed_u64;
        let mut next = |n: u64| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng % n
        };
        let map = Mapping::new(
            0,
            0,
            escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
        );
        for origin in [0i64, -3_000_000, -1_500_017] {
            let all = Span {
                start: Tick::MIN,
                end: Tick::MAX,
            };
            let mut store = escapement_tickwave_decode::Store::with_keep(vec![all]);
            for _ in 0..5_000 {
                let start = origin + next(4_000_000) as i64;
                let id = Id::new(KindId(next(2) as u16), start);
                if store.items().contains_key(&id) {
                    continue;
                }
                let status = match next(5) {
                    0 => Status::Incomplete(escapement_tickwave_decode::Cause(0)),
                    _ => Status::Complete,
                };
                let end = start + 1 + next(1000) as i64;
                let ops = [
                    escapement_tickwave_decode::Op::Open {
                        id,
                        parent: None,
                        start,
                    },
                    escapement_tickwave_decode::Op::Close {
                        cut: None,
                        id,
                        end,
                        status,
                    },
                ];
                store.apply_batch(&ops, 8).unwrap();
            }
            let d = Density::of(&one_row(), store.items(), &map, condition);
            for _ in 0..400 {
                let from = origin - 100_000 + next(4_200_000) as i64;
                let to = from + 1 + next(4_000_000) as i64;
                let per = [0.0, 1.0, 37.0, 4096.0, 1e9][next(5) as usize];
                assert_eq!(
                    d.count(from, to, per),
                    flat(&d, from, to, per),
                    "{from}..{to} at {per}"
                );
            }
        }
    }

    /// `n` transfers 100 ticks apart, each 80 long with a field the probe drives; where `parts`,
    /// each with four parts of 15 ticks inside it, every third transfer's last part closing
    /// incomplete.
    fn transfers(n: i64, parts: bool) -> BTreeMap<Id, Item> {
        use escapement_tickwave_decode::{Cause, FieldId, Op, Role, Store};
        let mut store = Store::with_keep(vec![all()]);
        for k in 0..n {
            let start = 100 * k;
            let id = Id::new(KindId(0), start);
            let mut ops = vec![
                Op::Open {
                    id,
                    parent: None,
                    start,
                },
                Op::Set {
                    id,
                    field: FieldId(0),
                    value: Value::Phase,
                    span: Some(Span {
                        start,
                        end: start + 40,
                    }),
                    driver: Some(Role(0)),
                },
            ];
            for j in (0..4).filter(|_| parts) {
                let at = start + 20 * j;
                let part = Id::new(KindId(1), at);
                let status = match (j, k % 3) {
                    (3, 0) => Status::Incomplete(Cause(0)),
                    _ => Status::Complete,
                };
                ops.push(Op::Open {
                    id: part,
                    parent: Some(id),
                    start: at,
                });
                ops.push(Op::Close {
                    cut: None,
                    id: part,
                    end: at + 15,
                    status,
                });
            }
            ops.push(Op::Close {
                cut: None,
                id,
                end: start + 80,
                status: Status::Complete,
            });
            store.apply_batch(&ops, 8).unwrap();
        }
        store.items().clone()
    }

    /// A decoder that gives its items parts turns to density at the same zoom as one that gives
    /// none: its parts lie within its items, so the top row is no fuller. Its parts' conditions
    /// still mark the columns they start in.
    #[test]
    fn parts_do_not_make_a_track_crowded_sooner() {
        let map = Mapping::new(
            0,
            0,
            escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
        );
        let n = 2_000;
        let (plain, parted) = (transfers(n, false), transfers(n, true));
        assert_eq!(parted.len() as i64, 5 * n);
        let built = Density::of(&rows(2), &parted, &map, condition);
        let mut tallied = Density::new(&rows(2));
        let mut closed: Vec<Closed> = parted.values().filter_map(Closed::of).collect();
        closed.sort_by_key(|c| (c.end, c.id));
        tallied.tally(&closed, &map);
        let alone = Density::of(&rows(2), &plain, &map, condition);
        assert_eq!((built.items(), alone.items()), (5 * n as u64, n as u64));
        // Windows of 100 to 200,000 ticks over 800 points: from 8 transfers to all of them.
        let (mut sparse, mut crowded) = (0, 0);
        for span in [
            100, 1_000, 10_000, 20_000, 24_000, 26_000, 40_000, 80_000, 200_000,
        ] {
            let w = 1_000..1_000 + span;
            let want = alone.crowded(&w, 800.0);
            assert_eq!(built.crowded(&w, 800.0), want, "{span} ticks");
            assert_eq!(tallied.crowded(&w, 800.0), want, "{span} ticks, tallied");
            (sparse, crowded) = (sparse + u32::from(!want), crowded + u32::from(want));
            assert_eq!(
                built.count(w.start, w.end, 0.0).0,
                alone.count(w.start, w.end, 0.0).0
            );
        }
        assert!(sparse > 0 && crowded > 0, "the sweep crosses the switch");
        // 200 transfers of 3.2 points each take 600 of 800 points: drawn apart, with their
        // paint, though with their parts they would be 1,000 items.
        let w = 0..20_000;
        let schema = Schema::new(vec![]).with_roles(["probe"]);
        assert!(!built.crowded(&w, 800.0));
        let paint = paint_of(&schema, built.driving(&parted, &map, &w), &map, &w);
        assert_eq!(paint.len(), 200);
        let marked = (0..n).filter(|k| k % 3 == 0).count() as u64;
        assert_eq!(
            built.count(i64::MIN / 2, i64::MAX / 2, 1e18),
            (n as u64, marked)
        );
        assert_eq!(
            tallied.count(i64::MIN / 2, i64::MAX / 2, 1e18),
            (n as u64, marked)
        );
    }

    /// Each row counts every item of its kinds where it starts, a part as well as an item of no
    /// other, and marks its own conditions: the transfers in row 0, their parts and the parts'
    /// conditions in row 1, from the store and from the pass's tally, at every scale. The ladder
    /// that says where a track is crowded counts the transfers alone.
    #[test]
    fn each_row_counts_its_own_items_parts_included_and_its_own_conditions() {
        let map = Mapping::new(
            0,
            0,
            escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
        );
        let n = 2_000;
        let parted = transfers(n, true);
        let built = Density::of(&rows(2), &parted, &map, condition);
        let mut tallied = Density::new(&rows(2));
        let mut closed: Vec<Closed> = parted.values().filter_map(Closed::of).collect();
        closed.sort_by_key(|c| (c.end, c.id));
        tallied.tally(&closed, &map);
        let marked = (0..n).filter(|k| k % 3 == 0).count() as u64;
        let all = (i64::MIN / 2, i64::MAX / 2);
        for d in [&built, &tallied] {
            assert_eq!(d.rows(), [0, 1]);
            for per in [0.0, 1.0, 64.0, 1e18] {
                assert_eq!(
                    row_count(d, 0, all.0, all.1, per),
                    (n as u64, 0),
                    "at {per}"
                );
                assert_eq!(row_count(d, 1, all.0, all.1, per), (4 * n as u64, marked));
            }
            assert_eq!(d.count(all.0, all.1, 0.0), (n as u64, marked));
            // The transfer at 1,000 and its parts at 1,000 to 1,060, the last a condition there.
            assert_eq!(row_count(d, 0, 1_000, 1_100, 0.0), (1, 0));
            assert_eq!(row_count(d, 1, 1_000, 1_100, 0.0), (4, 0));
            assert_eq!(row_count(d, 1, 1_200, 1_300, 0.0), (4, 1), "transfer 12's");
        }
    }
}
