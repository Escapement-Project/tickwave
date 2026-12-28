//! A list of any length, by the counts: how many rows there are, how many come before a time, and
//! where a row lies that isn't decoded. A view decodes the few around those it shows
//! (`Running::list_rows`), and has the rest from here.

use std::ops::Range;

use super::Running;
use crate::find::RowsOf;
use escapement_tickwave_decode::{KindId, Store};

/// A list of no more rows than this has them all, however much is decoded for them.
const FEW: u64 = 1 << 12;
/// How many rows a longer one has on either side of those in sight, and how many bytes of text, of
/// which a line takes many.
const ROWS: u64 = 1 << 11;
const BYTES: u64 = 1 << 15;

/// Which of `len` rows decoded over `at`, a part of the list of `of`, start in it and have all come,
/// and as much of `at` as those are all of; None where that is nothing. `start` is where one starts
/// on the axis, and `open` whether its item has yet to end. A line of text, where they are `lines`,
/// may have begun before the part, and go on after it. While not `all` of the part is decoded, the
/// last row there may not be all of itself.
pub fn rows_in(
    (at, of): (Range<i64>, &Range<i64>),
    len: usize,
    (lines, all): (bool, bool),
    start: impl Fn(usize) -> i64,
    open: impl Fn(usize) -> bool,
) -> Option<(Range<usize>, Range<i64>)> {
    if !all && len == 0 {
        return None;
    }
    let from = |at: i64| {
        let (mut lo, mut hi) = (0, len);
        while lo < hi {
            let mid = lo.midpoint(hi);
            match start(mid) < at {
                true => lo = mid + 1,
                false => hi = mid,
            }
        }
        lo
    };
    let (mut end, mut to) = (at.end, len);
    if !all || at.end < of.end {
        to = from(at.end);
        let cut = (to.saturating_sub(64)..to).find(|&k| open(k)).unwrap_or(to);
        let cut = cut.min(to.saturating_sub(usize::from(!all || lines)));
        if cut < to {
            (end, to) = (start(cut), cut);
        }
    }
    let first = match at.start > of.start {
        true => from(at.start) + usize::from(lines),
        false => 0,
    };
    (end > at.start).then(|| (first.min(to)..to, at.start..end))
}

impl Running {
    /// Whether a list of `rows` in `of` has them all: their chain holds few enough items there to
    /// decode at once, or they are few. A longer one has those around the ones in sight
    /// (`rows_around`).
    pub fn rows_whole(&self, rows: &RowsOf, of: &Range<i64>) -> bool {
        let holds = match *of == (0..self.recording.length()) {
            true => self.chain_items(rows.lane),
            false => self.chain_held(rows.lane, of),
        };
        holds <= self.list_at_most || self.rows_held(rows, of) <= FEW.min(self.list_at_most)
    }

    /// The span that a long list of `rows` in `of` has the rows of while those numbered `sight` are
    /// in sight; where its rows are bytes of text, they make its `lines`.
    pub fn rows_around(
        &self,
        rows: &RowsOf,
        of: &Range<i64>,
        sight: &Range<u64>,
        lines: bool,
    ) -> Range<i64> {
        let around = self.around(lines);
        let total = self.rows_held(rows, of);
        let to = sight.end.saturating_add(around).min(total);
        self.rows_span(rows, of, sight.start.saturating_sub(around)..to)
    }

    fn around(&self, lines: bool) -> u64 {
        (if lines { BYTES } else { ROWS }).min(self.list_at_most / 4)
    }

    /// The span to read for a part of the list of `of` in place of `at`, which came to have only
    /// `found` of its rows: None where those will do, or are all there are. A kind counted with
    /// others may have few where the counts say many, or none; so may a part of a line. It reaches
    /// nine times as far, so that what was read before is little of what is.
    pub(super) fn rows_further(
        &self,
        rows: &RowsOf,
        (at, of): (&Range<i64>, &Range<i64>),
        found: usize,
    ) -> Option<Range<i64>> {
        if at == of || found as u64 >= self.around(false) / 4 {
            return None;
        }
        let first = self.rows_before(rows, of, at.start);
        let held = self.rows_held(rows, at).max(self.around(false));
        let to = first.saturating_add(held.saturating_mul(5));
        let span = self.rows_span(rows, of, first.saturating_sub(held * 4)..to);
        let span = span.start.min(at.start)..span.end.max(at.end);
        Some(if span == *at { of.clone() } else { span })
    }

    /// Whether `span` (`rows_around`) has rows that `had` hasn't, enough to decode it for: while
    /// their analysis is still counted there are a few more after every step.
    pub fn rows_gained(
        &self,
        rows: &RowsOf,
        had: &Range<i64>,
        span: &Range<i64>,
        lines: bool,
    ) -> bool {
        let more = [span.start..had.start, had.end..span.end];
        let more = (more.iter().filter(|at| !at.is_empty())).map(|at| self.rows_held(rows, at));
        let least = match self.done(rows.lane) {
            Some(_) => self.around(lines) / 2,
            None => 0,
        };
        more.sum::<u64>() > least
    }

    /// How many items lane `k`'s chain holds in `axis`, of every analysis and parts included, by
    /// its counts so far: what decoding that comes to.
    pub fn chain_held(&self, k: usize, axis: &Range<i64>) -> u64 {
        let root = self.lanes[k].root;
        let lanes = self.lanes.iter().filter(|l| l.root == root);
        lanes
            .map(|l| l.counting(true).every(axis.start, axis.end))
            .sum()
    }

    /// `chain_held` of the whole recording, at no cost.
    pub fn chain_items(&self, k: usize) -> u64 {
        let root = self.lanes[k].root;
        let lanes = self.lanes.iter().filter(|l| l.root == root);
        lanes.map(|l| l.counting(true).items()).sum()
    }

    /// Whether `rows_held` is how many rows there are: once their analysis has counted all it will,
    /// where they are counted apart (`rows_apart`).
    pub fn rows_exact(&self, rows: &RowsOf) -> bool {
        self.done(rows.lane).is_none() && self.rows_apart(rows)
    }

    /// Whether no kind that isn't among `rows` shares a row of the schema with one that is: the
    /// counts are of those rows.
    pub fn rows_apart(&self, rows: &RowsOf) -> bool {
        let schema = &self.lanes[rows.lane].schema;
        let row = |id: KindId| schema.kind(id).map(|kind| kind.row);
        let every = (0..schema.kinds.len()).map(|n| KindId(n as u16));
        (every.filter(|id| !rows.kinds.contains(id)))
            .all(|id| rows.kinds.iter().all(|shown| row(*shown) != row(id)))
    }

    /// The rows of its analysis's counts that `rows` has a kind of, by their places there.
    pub(super) fn counted(&self, rows: &RowsOf) -> impl Iterator<Item = usize> {
        let lane = &self.lanes[rows.lane];
        let row_of = |id: &KindId| lane.schema.kind(*id).map(|kind| kind.row);
        let shown: Vec<_> = rows.kinds.iter().filter_map(row_of).collect();
        (lane.counting(true).rows().iter().enumerate())
            .filter(move |(_, row)| shown.contains(row))
            .map(|(n, _)| n)
    }

    /// How many rows start in `axis`, by the counts so far: those of the finest buckets it meets.
    pub fn rows_held(&self, rows: &RowsOf, axis: &Range<i64>) -> u64 {
        let counts = self.lanes[rows.lane].counting(true);
        let held = self.counted(rows).map(|n| {
            let scale = counts.row_scale(n, 0.0);
            let (all, marked) = counts.row_count(n, scale, axis.start, axis.end);
            if rows.marked { marked } else { all }
        });
        held.sum()
    }

    /// Reads all `rows` in `axis` through for a file of them, in place of what it read so before: a
    /// piece at a time, which `take_rows` hands over. A chain decoded again lets it go.
    pub fn read_rows(&mut self, rows: &RowsOf, axis: Range<i64>) {
        self.drop_rows();
        let mut s = self.sift(rows, axis);
        self.go_on(&mut s, Self::derives_shown);
        self.through = Some((rows.lane, s));
    }

    /// The rows read since the last call, each without its elements, and the share read of them all,
    /// 1 where these are the last: none where nothing is being read.
    pub fn take_rows(&mut self) -> Option<(Store, f64)> {
        let (lane, s) = self.through.as_mut()?;
        let (rows, over) = (s.take_kept(*lane), s.over());
        // What it has read by now may round to all.
        let share = if over { 1.0 } else { s.share().min(0.999) };
        if over {
            self.drop_rows();
        }
        Some((rows, share))
    }

    /// Reads them no further.
    pub fn drop_rows(&mut self) {
        let gone = self.through.take();
        gone.iter().for_each(|(_, s)| self.retire_search(s));
    }

    pub(super) fn rows_step(&mut self) {
        if let Some((lane, mut s)) = self.through.take() {
            if !s.over() {
                self.go_on(&mut s, Self::derives_shown);
            }
            self.through = Some((lane, s));
        }
    }

    /// Where in the recording there are rows: the start of each of so many equal `columns` of it that
    /// one starts in.
    pub fn rows_marked(&self, rows: &RowsOf, columns: i64) -> Vec<i64> {
        let long = self.recording.length();
        let edge = |n: i64| (i128::from(long) * i128::from(n) / i128::from(columns)) as i64;
        (0..columns)
            .map(|n| edge(n)..edge(n + 1))
            .filter(|at| !at.is_empty() && self.rows_held(rows, at) > 0)
            .map(|at| at.start)
            .collect()
    }

    /// The finest bucket of lane `k`'s counts that holds tick `at`: as exactly as they say where a
    /// row lies.
    pub fn bucket(&self, k: usize, at: i64) -> Range<i64> {
        let shift = self.lanes[k].counting(true).finest();
        let start = at >> shift << shift;
        start..start.saturating_add(1 << shift)
    }

    /// How many rows in `of` start before the bucket that holds `at`.
    pub fn rows_before(&self, rows: &RowsOf, of: &Range<i64>, at: i64) -> u64 {
        let to = self.bucket(rows.lane, at).start.min(of.end);
        match to > of.start {
            true => self.rows_held(rows, &(of.start..to)),
            false => 0,
        }
    }

    /// The bucket that row number `n` of those in `of` starts in.
    pub fn row_place(&self, rows: &RowsOf, of: &Range<i64>, n: u64) -> Range<i64> {
        // The last tick with no more rows than `n` before its bucket.
        let (mut at, mut past) = (of.start, of.end);
        while past - at > 1 {
            let mid = at.midpoint(past);
            match self.rows_before(rows, of, mid) <= n {
                true => at = mid,
                false => past = mid,
            }
        }
        self.bucket(rows.lane, at)
    }

    /// The span whose rows are those in `of` numbered `numbers`, with the others of the buckets it
    /// starts and ends in; no further than they are counted, and fewer where a list doesn't take as
    /// many.
    pub fn rows_span(&self, rows: &RowsOf, of: &Range<i64>, numbers: Range<u64>) -> Range<i64> {
        let lane = &self.lanes[rows.lane];
        let reach = match self.done(rows.lane) {
            None => of.end,
            Some(_) => (lane.map.axis_saturating(self.host.consumed(lane.id))).min(of.end),
        };
        let Range { mut start, mut end } = numbers;
        loop {
            let from = match start {
                0 => of.start,
                _ => self.row_place(rows, of, start).start.max(of.start),
            };
            let to = self.row_place(rows, of, end).end.min(reach).max(from + 1);
            let span = from..to;
            if self.rows_held(rows, &span) <= self.list_at_most || end - start <= 1 {
                return span;
            }
            let quarter = (end - start).div_ceil(4);
            (start, end) = (start + quarter, (end - quarter).max(start + quarter + 1));
        }
    }
}
