//! The density ladder: how many items start where on the axis, at a ladder of bucket sizes, which a
//! zoomed-out track draws in place of its items, and where a window finds the items it meets.

use escapement_tickwave_decode::{Closed, Id, Item, KindId, Tick};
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

/// How many items start where, on the axis, at a ladder of bucket sizes: what a zoomed-out
/// track draws. It grows with its store (`grow`), counting each item once, so a frame costs
/// nothing past the columns drawn and a snapshot only what it added. Its counts are of the items
/// that are no part of another. A part lies within its item, so counting it would turn a
/// decoder that emits parts to density sooner than one that doesn't. Conditions are marked
/// wherever they are, parts included.
#[derive(Clone, Debug)]
pub struct Density {
    levels: Vec<Level>,
    /// The first and last start counted, on the axis.
    lo: i64,
    hi: i64,
    /// The longest closed item, in axis ticks.
    longest: i64,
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
    /// The bytes its vectors hold, and for each level its shift, its buckets and how many of them
    /// hold an item: what a measurement of a view's memory reads.
    pub fn heap(&self) -> (usize, Vec<(u8, usize, usize)>) {
        use std::mem::size_of;
        let levels = (self.levels.iter())
            .map(|l| {
                let filled = l.counts.iter().filter(|&&c| c > 0).count();
                (l.shift, l.counts.len(), filled)
            })
            .collect();
        let bytes = (self.levels.iter())
            .map(|l| (l.counts.capacity() + l.marked.capacity()) * size_of::<u32>())
            .sum::<usize>()
            + self.levels.capacity() * size_of::<Level>()
            + self.held.capacity() * size_of::<Held>()
            + self.driving.capacity() * size_of::<Driving>();
        (bytes, levels)
    }

    /// Its buckets over every level, and how many of them mark a condition.
    pub fn marks(&self) -> (usize, usize) {
        let buckets = self.levels.iter().map(|l| l.marked.len()).sum();
        let marked = (self.levels.iter())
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
            levels: vec![],
            lo: 0,
            hi: 0,
            longest: 0,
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
            finest_at_most: FINEST,
        }
    }
}

impl Density {
    /// The density of a window chain's store, its buckets over the chain's `axis` alone: the
    /// view draws the chain only where its axis meets the window, and the chain's items can start
    /// long before it, as far back as its checkpoint.
    pub fn within(axis: &std::ops::Range<i64>) -> Self {
        Self {
            within: Some((axis.start, axis.end)),
            finest_at_most: WINDOW_FINEST,
            ..Self::default()
        }
    }

    /// Whether it counts an item starting at `start` in its buckets.
    fn holds(&self, start: i64) -> bool {
        self.within.is_none_or(|(a, b)| a <= start && start < b)
    }

    /// The ladder of `items`, placed on the axis by `map`, with `marked` saying which are
    /// conditions. It counts every item there, so `grow` only settles those still open.
    pub fn of(items: &BTreeMap<Id, Item>, map: &Mapping, marked: impl Fn(&Item) -> bool) -> Self {
        let mut d = Self::default();
        d.take(items, map, &marked, std::ops::Bound::Unbounded);
        d
    }

    /// The ladder of a decode record's density overview of an analysis (FORMAT.md, "Density
    /// overview"), with `summaries`, the analysis's summary items, which the overview leaves out,
    /// counted as `of` counts items, placed on the axis by `map`. Its finest level is the
    /// overview's, or coarser where that would hold more than `FINEST` buckets. Its items are the
    /// overview's starts and the summaries: it has no count of parts.
    pub fn overview(
        record: &impl rec::DensityWalk,
        summaries: &BTreeMap<Id, Item>,
        map: &Mapping,
    ) -> Self {
        Self::overview_built(record, summaries, map, true)
    }

    /// As `overview`, its finest level alone, without the ladder of coarser levels above it, and
    /// without their memory or the building of them. It counts a window's items and decides which
    /// windows it draws as `overview` does; a column it draws sums the finest buckets under it,
    /// where the ladder takes a coarser level's. For a view that shows a few items, and draws a
    /// crowded window rarely.
    pub fn overview_finest(
        record: &impl rec::DensityWalk,
        summaries: &BTreeMap<Id, Item>,
        map: &Mapping,
    ) -> Self {
        Self::overview_built(record, summaries, map, false)
    }

    fn overview_built(
        record: &impl rec::DensityWalk,
        summaries: &BTreeMap<Id, Item>,
        map: &Mapping,
        ladder: bool,
    ) -> Self {
        let mut d = Self::default();
        let s = record.shift();
        // Bucket `j`'s start on the axis, `j << s`, past `i64::MAX` held there: a multiply that
        // checks for overflow is a call into compiler-rt on wasm32, once a bucket.
        let at = |j: u64| match i64::try_from(j) {
            Ok(j) if j <= i64::MAX >> s => j << s,
            _ => i64::MAX,
        };
        let axis = |t: Tick| map.axis_saturating(t);
        let buckets = record.span().map(|(a, b)| [at(a), at(b)]);
        let starts = summaries.values().map(|i| axis(i.start));
        let mut span = buckets.into_iter().flatten().chain(starts);
        let Some(first) = span.next() else {
            d.counted = Counted::All;
            return d;
        };
        let (lo, hi) = span.fold((first, first), |(lo, hi), t| (lo.min(t), hi.max(t)));
        let (mut classes, mut open) = ([0u64; 65], 0);
        for i in summaries.values() {
            match i.end {
                Some(e) => classes[class(axis(e).saturating_sub(axis(i.start))) as usize] += 1,
                None => open += 1,
            }
        }
        d.raise_long(pick_long(&classes, open, hi.saturating_sub(lo) as u128));
        (d.lo, d.hi) = (lo, hi);
        match ladder {
            true => d.widen_from(s),
            false => d.finest_from(s),
        }
        let l = &mut d.levels[0];
        let mut items = 0u64;
        record.walk(|conditions, j, n| {
            let k = ((at(j) >> l.shift) - l.first) as usize;
            let n = u32::try_from(n).unwrap_or(u32::MAX);
            if k >= l.counts.len() {
                return;
            }
            match conditions {
                true => l.add_marked(k, n),
                false => {
                    l.counts[k] = l.counts[k].saturating_add(n);
                    items += u64::from(n);
                }
            }
        });
        (d.items, d.top) = (d.items + items, d.top + items);
        for i in summaries.values() {
            d.add(i, &axis, &condition);
        }
        if ladder {
            let first = d.levels[0].first;
            d.carry(first, first + d.levels[0].counts.len() as i64 - 1);
        }
        d.held.sort_unstable_by_key(|h| h.id);
        d.counted = Counted::All;
        // Its finest level, which `widen_from` makes coarser than the record's where that one
        // would hold more than `FINEST` buckets.
        d.finest = record.has_counts().then_some(d.levels[0].shift);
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
        let (mut any, mut ranged) = (self.items > 0, !self.levels.is_empty());
        for i in new() {
            let start = axis(i.start);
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
        if any {
            let span = hi.saturating_sub(lo) as u128;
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
        let mut ranged = !self.levels.is_empty();
        for c in closed {
            let start = axis(c.start);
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
        let span = hi.saturating_sub(lo) as u128;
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
    /// in the buckets' counts only where it is `top`, no part of another, and where it `holds`
    /// the start. `drives` says whether a closed one holds a driven field. Its bucket at the
    /// finest level, where it counted it there.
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
        let at = match (self.holds(start), self.levels.first_mut()) {
            (true, Some(l)) => {
                let at = start >> l.shift;
                let k = (at - l.first) as usize;
                if let Some(c) = l.counts.get_mut(k) {
                    *c = c.saturating_add(u32::from(top));
                    if m {
                        l.add_marked(k, 1);
                    }
                }
                Some(at)
            }
            _ => None,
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

    /// Item `h`, counted, closed at `end`: held if long, else within reach.
    fn closed(&mut self, h: Held, end: i64) {
        let len = end.saturating_sub(h.start);
        self.longest = self.longest.max(len);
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
                self.mark(h.start, 1);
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

    /// Widens the ladder to the starts counted, `lo..=hi`: coarser levels on top until one holds
    /// them in two buckets, and the finest dropped while it would hold more than `FINEST`.
    fn widen(&mut self) {
        self.widen_from(0);
    }

    /// As `widen`, the finest level of a ladder not yet built `2^base` axis ticks a bucket.
    fn widen_from(&mut self, base: u8) {
        let (lo, hi) = (self.lo, self.hi);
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
        while self.levels.len() > 1 && need(&self.levels[0]) > self.finest_at_most as i64 {
            self.levels.remove(0);
        }
        for l in &mut self.levels {
            l.cover(lo >> l.shift, hi >> l.shift);
        }
    }

    /// The finest level `widen_from` builds, alone: `2^base` axis ticks a bucket, or coarser
    /// while that would hold more than `finest_at_most` buckets.
    fn finest_from(&mut self, base: u8) {
        let (lo, hi) = (self.lo, self.hi);
        let need = |shift: u8| (hi >> shift) - (lo >> shift) + 1;
        let mut shift = base;
        while shift < 63 && need(shift) > self.finest_at_most as i64 {
            shift += 1;
        }
        self.levels = vec![Level {
            shift,
            first: lo >> shift,
            counts: vec![0; need(shift) as usize],
            marked: vec![],
        }];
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

    /// Adds `marked` conditions to every level at `at`, a start already counted.
    fn mark(&mut self, at: i64, marked: u32) {
        for l in &mut self.levels {
            let k = ((at >> l.shift) - l.first) as usize;
            l.add_marked(k, marked);
        }
    }

    /// Gives back what its vectors hold past their lengths: once it grows no more, as a forward
    /// pass's tally once the pass has finished.
    pub fn shrink(&mut self) {
        for l in &mut self.levels {
            l.shrink();
        }
        self.levels.shrink_to_fit();
        self.held.shrink_to_fit();
        self.driving.shrink_to_fit();
    }

    /// How many items it has counted, parts included where it counted items: an overview counts
    /// none.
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
        self.coarse(window, width) || count as f32 * CROWDED > width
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
        let tail = match self.counted {
            Counted::None => Some(items.range(..)),
            Counted::Before(t) => Some(items.range(Id::new(KindId(0), t)..)),
            Counted::All => None,
        };
        let tail = (tail.into_iter().flatten().map(|(_, i)| i))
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
        let tail = match self.counted {
            Counted::None => Some(items.range(..)),
            Counted::Before(t) => Some(items.range(Id::new(KindId(0), t)..)),
            Counted::All => None,
        };
        let tail = (tail.into_iter().flatten().map(|(_, i)| i))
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
        let Some(l) = self.levels.first().filter(|_| from < to) else {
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

    /// Items starting in `[from, to)` and how many are conditions, at the coarsest level whose
    /// buckets are no wider than `per`; with `per` 0, the finest.
    #[inline]
    pub fn count(&self, from: i64, to: i64, per: f64) -> (u64, u64) {
        self.level(per)
            .map_or((0, 0), |at| self.count_at(at, from, to))
    }

    /// The coarsest level whose buckets are no wider than `per`, else the finest; none before a
    /// level is built. It depends on the scale alone, so a frame chooses it once.
    #[inline]
    pub fn level(&self, per: f64) -> Option<usize> {
        (0..self.levels.len())
            .rev()
            .find(|&k| ((1u128 << self.levels[k].shift) as f64) <= per)
            .or((!self.levels.is_empty()).then_some(0))
    }

    /// As `count`, at level `at`, which `level` gave.
    #[inline]
    pub fn count_at(&self, at: usize, from: i64, to: i64) -> (u64, u64) {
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
    use escapement_tickwave_decode::{Schema, Span, Status, Value};

    /// A decode record's overview counts its starts and conditions at its finest shift, and its
    /// summaries as items: a window over columns at least a bucket wide, crowded by count, it
    /// draws as it is; over narrower ones, or with few enough items to draw apart, it doesn't,
    /// and holds a coarse window crowded whatever its count.
    #[test]
    fn an_overview_draws_a_crowded_window_down_to_its_finest_buckets() {
        let count = |kind, conditions, buckets: Vec<(u64, u64)>| rec::Count {
            kind,
            conditions,
            buckets,
        };
        // Buckets of 2^10 ticks: 300 starts in bucket 5, 2 conditions there, and a start at 40.
        let record = rec::Density {
            shift: 10,
            counts: vec![
                count(0, false, vec![(5, 200), (40, 1)]),
                count(0, true, vec![(5, 2)]),
                count(1, false, vec![(5, 100)]),
            ],
        };
        let mut summary = Item::new(Id::new(KindId(2), 7_000), 7_000);
        summary.end = Some(9_000);
        summary.status = Some(Status::Complete);
        let summaries = BTreeMap::from([(summary.id, summary)]);
        let d = Density::overview(&record, &summaries, &Mapping::IDENTITY);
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
        let mut t = Density::default();
        t.tally(&[], &Mapping::IDENTITY);
        assert!(!t.draws(&wide, 100.0));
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
            levels,
            ..Density::default()
        }
    }

    /// `carry` as it summed a bucket at a time.
    fn carry_by_bucket(d: &mut Density, mut a: i64, mut b: i64) {
        for k in 1..d.levels.len() {
            (a, b) = (a >> 1, b >> 1);
            let (below, above) = d.levels.split_at_mut(k);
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
        assert_eq!(d.levels[1].counts, [1, 5, 9]);
        assert_eq!(
            (d.levels[2].first, &d.levels[2].counts[..]),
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
                        for (x, y) in by_slice.levels.iter().zip(&by_bucket.levels) {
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
        let record = rec::Density {
            shift: 10,
            counts: vec![
                rec::Count {
                    kind: 0,
                    conditions: false,
                    buckets: vec![(5, 200), (40, 1), (900, 7)],
                },
                rec::Count {
                    kind: 0,
                    conditions: true,
                    buckets: vec![(5, 2)],
                },
            ],
        };
        let mut summary = Item::new(Id::new(KindId(2), 7_000), 7_000);
        summary.end = Some(9_000);
        summary.status = Some(Status::Complete);
        let summaries = BTreeMap::from([(summary.id, summary)]);
        let map = Mapping::IDENTITY;
        let (ladder, finest) = (
            Density::overview(&record, &summaries, &map),
            Density::overview_finest(&record, &summaries, &map),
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
        let wide = rec::Density {
            shift: 0,
            counts: vec![rec::Count {
                kind: 0,
                conditions: false,
                buckets: vec![(0, 300), ((1 << 20) + 1, 1)],
            }],
        };
        let none = BTreeMap::new();
        let (l, f) = (
            Density::overview(&wide, &none, &map),
            Density::overview_finest(&wide, &none, &map),
        );
        let level = |d: &Density| {
            (
                d.levels[0].shift,
                d.levels[0].first,
                d.levels[0].counts.len(),
            )
        };
        assert_eq!(level(&f), level(&l), "a finest level unlike the ladder's");
        assert_eq!(level(&f).0, 1);
        // A record's level of `FINEST` buckets exactly, kept.
        let full = rec::Density {
            shift: 0,
            counts: vec![rec::Count {
                kind: 0,
                conditions: false,
                buckets: vec![(0, 1), (FINEST as u64 - 1, 1)],
            }],
        };
        let (l, f) = (
            Density::overview(&full, &none, &map),
            Density::overview_finest(&full, &none, &map),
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
        let record = rec::Density {
            shift: 10,
            counts: vec![rec::Count {
                kind: 0,
                conditions: false,
                buckets: vec![(5, 300), (6, 100)],
            }],
        };
        let d = Density::overview(&record, &BTreeMap::new(), &Mapping::IDENTITY);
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
        let record = rec::Density {
            shift: 62,
            counts: vec![rec::Count {
                kind: 0,
                conditions: false,
                buckets: vec![(1, 3), (2, 4), (u64::MAX, 5)],
            }],
        };
        let d = Density::overview(&record, &BTreeMap::new(), &Mapping::IDENTITY);
        assert_eq!((d.lo, d.hi), (1 << 62, i64::MAX));
        assert_eq!(d.count(i64::MAX - 1, i64::MAX, 0.0).0, 12);
    }

    /// A record's finest level spanning more than `FINEST` buckets at its shift is held a level
    /// coarser, two buckets a bucket: the overview draws only columns at least that coarser
    /// bucket wide, and leaves narrower ones, though wider than the record's, to a chain.
    #[test]
    fn an_overview_coarser_than_its_records_finest_level_draws_only_its_own_buckets() {
        // 300 starts in bucket 0 and one in bucket 2^20 + 1, a tick a bucket: 2^20 + 2 buckets.
        let record = rec::Density {
            shift: 0,
            counts: vec![rec::Count {
                kind: 0,
                conditions: false,
                buckets: vec![(0, 300), ((1 << 20) + 1, 1)],
            }],
        };
        let d = Density::overview(&record, &BTreeMap::new(), &Mapping::IDENTITY);
        assert_eq!(
            d.levels[0].shift, 1,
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
        let Some(l) = (d.levels.iter())
            .rev()
            .find(|l| ((1u128 << l.shift) as f64) <= per)
            .or(d.levels.first())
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
    /// The store keeps `keep`. Each snapshot is the density, the store's items and the frontier.
    #[expect(clippy::type_complexity, reason = "a test's tuple")]
    fn grown(
        seed: u64,
        keep: Span,
    ) -> (
        escapement_tickwave_decode::Store,
        Density,
        Vec<(Density, BTreeMap<Id, Item>, Tick)>,
    ) {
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
        let mut d = Density::default();
        let mut snapshots = vec![];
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
                    ops.push(Op::Close { id, end, status });
                    closed[k] = true;
                }
            }
            store.apply_batch(&ops, 1 << 20).unwrap();
            // A host's frontier can lag where the items are: no new one starts before it. At no
            // lag, the next item is anchored at the frontier itself.
            let lag = if next(3) == 0 { 0 } else { next(5_000) as i64 };
            let frontier = now.saturating_sub(lag);
            d.grow(store.items(), &map, condition, frontier);
            snapshots.push((d.clone(), store.items().clone(), frontier));
        }
        (store, d, snapshots)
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
                id,
                end,
                status: Status::Complete,
            });
            store.apply_batch(&ops, 8).unwrap();
        }
        let d = Density::of(store.items(), &map, condition);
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
        let (store, _, _) = grown(0x5ea1, all());
        let items = store.items();
        // 600,000 ticks of the store's 2,000,000 of starts.
        let axis = -1_000_000..-400_000;
        let mut d = Density::within(&axis);
        d.grow(items, &map, condition, Tick::MAX);
        assert_eq!(
            d.levels[0].shift, 3,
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

    /// A density tallied from a pass that keeps nothing, batch by batch in the order items close,
    /// counts as one built from a store that kept them all.
    #[test]
    fn a_tallied_density_counts_as_one_built_from_the_kept_items() {
        let map = Mapping::new(
            0,
            0,
            escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
        );
        let (store, _, _) = grown(0x7a11, all());
        let built = Density::of(store.items(), &map, condition);
        let mut closed: Vec<Closed> = store.items().values().filter_map(Closed::of).collect();
        closed.sort_by_key(|c| (c.end, c.id));
        let mut tallied = Density::default();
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
        let (store, grown, _) = grown(0x5eed, all());
        let built = Density::of(store.items(), &map, condition);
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
        let map = Mapping::new(
            0,
            0,
            escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
        );
        let (_, _, snapshots) = grown(0xfeed, all());
        let mut rng = 0x77_u64;
        let mut next = |n: u64| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng % n
        };
        assert!(snapshots.len() > 50);
        for (d, items, frontier) in snapshots.iter().step_by(5) {
            let levels = &d.levels;
            assert!(levels[0].counts.len() <= FINEST && levels.last().unwrap().counts.len() <= 2);
            assert!(levels.windows(2).all(|l| l[1].shift == l[0].shift + 1));
            // Counted: the items anchored before the frontier, as a density built over them.
            let counted: BTreeMap<Id, Item> = (items.iter())
                .filter(|(id, _)| id.anchor < *frontier)
                .map(|(id, i)| (*id, i.clone()))
                .collect();
            let built = Density::of(&counted, &map, condition);
            assert_eq!(d.items(), built.items());
            for _ in 0..40 {
                let from = -2_100_000 + next(4_500_000) as i64;
                let w = from..from + 1 + next(400_000) as i64;
                let per = [0.0, 1.0, 37.0, 4096.0, 1e9][next(5) as usize];
                assert_eq!(
                    d.count(w.start, w.end, per),
                    built.count(w.start, w.end, per)
                );
                // And at the finest level, against the counted items' starts bucket by bucket.
                let s = d.levels[0].shift;
                let (a, b) = (w.start >> s, (w.end - 1) >> s);
                let inside = (counted.values()).filter(|i| (a..=b).contains(&(i.start >> s)));
                let marked = inside.clone().filter(|i| condition(i)).count() as u64;
                assert_eq!(
                    d.count(w.start, w.end, 0.0),
                    (inside.count() as u64, marked)
                );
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
        }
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
        let (store, d, _) = grown(0xabcd, keep);
        let w = -3_000_000..3_000_000;
        let found: Vec<Id> = (d.meeting(store.items(), &map, &w, Tick::MAX))
            .map(|i| i.id)
            .collect();
        let kept: Vec<Id> = store.items().keys().copied().collect();
        assert_eq!(found, kept);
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
                    escapement_tickwave_decode::Op::Close { id, end, status },
                ];
                store.apply_batch(&ops, 8).unwrap();
            }
            let d = Density::of(store.items(), &map, condition);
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
                    id: part,
                    end: at + 15,
                    status,
                });
            }
            ops.push(Op::Close {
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
        let built = Density::of(&parted, &map, condition);
        let mut tallied = Density::default();
        let mut closed: Vec<Closed> = parted.values().filter_map(Closed::of).collect();
        closed.sort_by_key(|c| (c.end, c.id));
        tallied.tally(&closed, &map);
        let alone = Density::of(&plain, &map, condition);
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
}
