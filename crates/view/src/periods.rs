//! A digital channel's periods over a span, its blocks read a group at a time and their edges
//! never joined. The browser's module works them out the same way, over groups it can wait for
//! (`Periods` in crates/wasm/src/reads.rs).

use std::ops::Range;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_format::decode::BlockChannel;
use escapement_tickwave_format::model::Gap;

use crate::cache::Reading;
use crate::read::level_at;
use crate::readouts::{DISTINCT_AT_MOST, PIECE_EDGES, PeriodCounter, PeriodStats, feed};
use crate::recording::{BlockAt, Error, Place, Recording};
use crate::spans::Tick;

/// A span's periods, as `Recording::periods` reads them.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Periods {
    /// The span read: the one asked for, held to the recording as it was at the call.
    pub covered: Range<i64>,
    /// None where `covered` holds fewer than two rising edges with no gap between them.
    pub stats: Option<PeriodStats>,
    /// The channel's gaps that meet `covered`, where nothing is known: over them, neither its edge
    /// count nor its periods are whole. A gap from the channel's start is where its data starts,
    /// not one of these.
    pub gaps: Vec<Gap>,
}

impl Periods {
    /// Its ticks moved `d` later: a moved channel's, read unmoved.
    fn moved(mut self, d: i64) -> Self {
        if d != 0 {
            let by = |t: i64| t.saturating_add(d);
            self.covered = by(self.covered.start)..by(self.covered.end);
            for g in &mut self.gaps {
                (g.from, g.to) = (by(g.from), by(g.to));
            }
        }
        self
    }
}

/// The most a read of a span's periods holds: distinct periods, and the edges of the blocks one
/// group holds. A test sets them small.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    pub distinct_at_most: usize,
    pub piece_edges: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            distinct_at_most: DISTINCT_AT_MOST,
            piece_edges: PIECE_EDGES,
        }
    }
}

/// The ends in axis ticks `span` of a digital place's gaps, the one from its start first, in its
/// source's ticks.
fn source_ends(place: &Place, span: &Range<i64>) -> Vec<(i64, bool)> {
    let Place::Digital {
        leading,
        gaps,
        map,
        source,
        ..
    } = place
    else {
        return Vec::new();
    };
    let first = leading
        .iter()
        .map(|g| (g, source.as_ref().map(|s| s.start)));
    let after = gaps.iter().enumerate();
    let after = after.map(|(k, g)| (g, source.as_ref().map(|s| s.gaps[k].to)));
    (first.chain(after))
        .filter(|(g, _)| span.contains(&g.to))
        .map(|(g, stated)| (Tick::of(map, g.to, stated).source, g.level))
        .collect()
}

/// A block as a pass reads it: where it starts, its level there, its edges on the axis and in its
/// source's ticks, and which of them lie in the span.
struct BlockEdges<'a> {
    start: i64,
    initial: bool,
    edges: &'a [i64],
    source: &'a [i64],
    lo: usize,
    hi: usize,
}

impl Recording {
    /// Digital channel `channel`'s periods over axis ticks `span`, in its source's ticks, as
    /// `readouts::period_stats` gives them from its edges there (`source_edges`). `covered` is
    /// `span` held to the recording's length at the call, and both passes read within it.
    ///
    /// It blocks while it reads and decodes the span's blocks, so call it from a worker or a
    /// query thread, never a frame. The blocks are read a group at a time, a group held until its
    /// blocks hold `PIECE_EDGES` edges or more, so a span's edges are never joined. A span read
    /// as one group is counted twice from it; a longer one has its blocks read again for the
    /// second pass, all but its last group's, which is held from the first: at most two groups at
    /// once. Blocks the cache holds are taken from it, and those decoded are not kept, so a long
    /// span crowds out no view's blocks. Cancel is checked between blocks.
    pub fn periods(
        &self,
        channel: usize,
        span: Range<i64>,
        cancel: &AtomicBool,
    ) -> Result<Periods, Error> {
        let (span, d) = self.back(channel, span);
        let periods = self.periods_within(channel, span, cancel, Limits::default(), || {})?;
        Ok(periods.moved(d))
    }

    /// `periods` held to `limits`, calling `between` between the passes.
    pub(crate) fn periods_within(
        &self,
        channel: usize,
        span: Range<i64>,
        cancel: &AtomicBool,
        limits: Limits,
        between: impl FnOnce(),
    ) -> Result<Periods, Error> {
        self.digital(channel)?;
        let start = span.start.clamp(0, self.length);
        let covered = start..span.end.clamp(start, self.length);
        if covered.is_empty() {
            return Ok(Periods {
                covered,
                stats: None,
                gaps: Vec::new(),
            });
        }
        let (place, blocks) = {
            let r = Reading::new(cancel);
            let place = self.place_over(&r, channel, covered.clone())?;
            (
                place,
                self.blocks_covering(&r, channel, start, covered.end)?,
            )
        };
        let Place::Digital { gaps, leading, .. } = &*place else {
            return Err(Error::NoChannel(channel));
        };
        let ends = source_ends(&place, &covered);
        let meeting = (gaps.iter())
            .filter(|g| g.from < covered.end && covered.start < g.to)
            .copied()
            .collect();
        let piece = limits.piece_edges;
        let (mut counter, mut rest) = (None, &ends[..]);
        let last = self.pass(channel, &blocks, &covered, piece, cancel, |b| {
            let c = counter.get_or_insert_with(|| {
                let level = level_at(
                    b.start,
                    b.initial,
                    b.edges,
                    b.lo,
                    start,
                    gaps,
                    leading.as_ref(),
                );
                PeriodCounter::new(level, limits.distinct_at_most)
            });
            rest = feed(c, &b.source[b.lo..b.hi], rest, PeriodCounter::edge).as_slice();
        })?;
        between();
        let Some(mut counter) = counter else {
            return Ok(Periods {
                covered,
                stats: None,
                gaps: meeting,
            });
        };
        rest.iter().for_each(|&(_, level)| counter.gap(level));
        if counter.fences() {
            rest = &ends[..];
            // While `last` holds the first pass's last group, the second finds its blocks
            // passing through the cache rather than decoding them again.
            self.pass(channel, &blocks, &covered, piece, cancel, |b| {
                rest = feed(
                    &mut counter,
                    &b.source[b.lo..b.hi],
                    rest,
                    PeriodCounter::again,
                )
                .as_slice();
            })?;
            drop(last);
            rest.iter().for_each(|&(_, level)| counter.gap(level));
        }
        Ok(Periods {
            covered,
            stats: counter.stats(),
            gaps: meeting,
        })
    }

    /// The ends of digital channel `channel`'s gaps in axis ticks `span`, in order: each the
    /// source tick where its level is known again, and that level, as `readouts::period_stats` and
    /// `PeriodCounter::gap` take them. The gap from the channel's start is among them. Where the
    /// channel's list is in pages, only the pages the span needs are read. No edge lies at a gap's
    /// end (FORMAT.md, "Gaps"), so a gap end and an edge never share a source tick.
    pub fn source_gap_ends(
        &self,
        channel: usize,
        span: Range<i64>,
        cancel: &AtomicBool,
    ) -> Result<Vec<(i64, bool)>, Error> {
        self.digital(channel)?;
        if span.is_empty() {
            return Ok(Vec::new());
        }
        let (span, _) = self.back(channel, span);
        let place = self.place_over(&Reading::new(cancel), channel, span.clone())?;
        Ok(source_ends(&place, &span))
    }

    /// Whether channel `channel` is digital, or why not.
    pub(crate) fn digital(&self, channel: usize) -> Result<(), Error> {
        self.untrimmed(channel)?;
        match self.places.get(channel) {
            Some(Place::Digital { .. }) => Ok(()),
            Some(Place::Unavailable(why)) => Err(Error::Unavailable {
                channel,
                why: why.clone(),
            }),
            _ => Err(Error::NoChannel(channel)),
        }
    }

    /// One pass over the edges of `blocks` in `covered`, in order, each block given to `each`.
    /// A group of blocks is read through one reading, which holds them until they hold `piece`
    /// edges or more, then lets them go. Gives back the last group's reading, holding its blocks.
    fn pass<'c>(
        &self,
        channel: usize,
        blocks: &[BlockAt],
        covered: &Range<i64>,
        piece: usize,
        cancel: &'c AtomicBool,
        mut each: impl FnMut(BlockEdges<'_>),
    ) -> Result<Reading<'c>, Error> {
        let fresh = || Reading::new(cancel).keeping(false);
        let (mut reading, mut holds) = (fresh(), 0);
        for at in blocks {
            if holds >= piece {
                (reading, holds) = (fresh(), 0);
            }
            let block = self.block(&reading, channel, at)?;
            let BlockChannel::Digital {
                initial,
                edges,
                source,
            } = &block.data
            else {
                return Err(Error::NoChannel(channel));
            };
            let lo = edges.partition_point(|&t| t < covered.start);
            let hi = lo + edges[lo..].partition_point(|&t| t < covered.end);
            each(BlockEdges {
                start: block.start,
                initial: *initial,
                edges,
                source: source.as_ref().unwrap_or(edges),
                lo,
                hi,
            });
            holds += edges.len();
        }
        Ok(reading)
    }
}

#[cfg(test)]
mod tests {
    use std::ops::Range;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    use escapement_tickwave_format::header::{
        Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
    };
    use escapement_tickwave_format::model::{Gap, Ratio};
    use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};

    use super::{Limits, Periods};
    use crate::cache::Reading;
    use crate::readouts::{PIECE_EDGES, PeriodStats, SourceEdges, period_stats};
    use crate::{Bytes, Cache, ChannelKind, Error, Recording};

    static NEVER: AtomicBool = AtomicBool::new(false);

    fn fixture(name: &str) -> Vec<u8> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures");
        std::fs::read(path.join(name)).unwrap()
    }

    fn open(file: Vec<u8>) -> Recording {
        Recording::open(Arc::new(file), Cache::new(64 << 20)).unwrap()
    }

    /// `period_stats` of channel `c`'s edges over `span`, as `edges` joins them, with the ends
    /// there of `written`, the gaps the test wrote.
    fn joined(rec: &Recording, c: usize, span: Range<i64>, written: &[Gap]) -> Option<PeriodStats> {
        let (level, ticks) = rec.edges(c, span.start, span.end, &NEVER).unwrap();
        let ends = ends(written, &span);
        period_stats(&SourceEdges::new(level, ticks, ends, Ratio::ONE))
    }

    /// The ends of `gaps` in `span`, worked out from the gaps a test wrote.
    fn ends(gaps: &[Gap], span: &Range<i64>) -> Vec<(i64, bool)> {
        let inside = gaps
            .iter()
            .filter(|g| span.start <= g.to && g.to < span.end);
        inside.map(|g| (g.to, g.level)).collect()
    }

    fn pieces_of(piece_edges: usize) -> Limits {
        Limits {
            piece_edges,
            ..Limits::default()
        }
    }

    fn periods(rec: &Recording, c: usize, span: Range<i64>, limits: Limits) -> Periods {
        rec.periods_within(c, span, &NEVER, limits, || {}).unwrap()
    }

    /// Where channel `c`'s blocks after its first start.
    fn boundaries(rec: &Recording, c: usize) -> Vec<i64> {
        let blocks = rec.blocks_covering(&Reading::new(&NEVER), c, 0, rec.length());
        blocks.unwrap().iter().skip(1).map(|b| b.start).collect()
    }

    /// A file in memory that records each read.
    struct Counted {
        bytes: Vec<u8>,
        reads: Mutex<Vec<(u64, u32)>>,
    }

    impl Bytes for Counted {
        fn size(&self) -> std::io::Result<u64> {
            Ok(self.bytes.len() as u64)
        }

        fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
            self.reads.lock().unwrap().push((offset, buf.len() as u32));
            let at = offset as usize;
            buf.copy_from_slice(&self.bytes[at..at + buf.len()]);
            Ok(())
        }
    }

    impl Counted {
        /// The reads since the last, of the frames `frames` names.
        fn of(&self, frames: &[(u64, u32)]) -> usize {
            let reads = std::mem::take(&mut *self.reads.lock().unwrap());
            reads.iter().filter(|r| frames.contains(r)).count()
        }
    }

    #[test]
    fn a_spans_periods_are_period_stats_of_its_edges_joined_across_blocks_and_pieces() {
        let rec = open(fixture("identify-swd.4k.tickwave"));
        let length = rec.length();
        let starts = boundaries(&rec, 0);
        assert_eq!(starts.len(), 7, "SWCLK's eight blocks");
        // Spans that start and end either side of each of SWCLK's block boundaries, and the
        // capture's ends: a period across a boundary has its rising edges in two blocks.
        let ticks: Vec<i64> = std::iter::once(0)
            .chain(starts.iter().flat_map(|&b| [b - 1, b + 1]))
            .chain([length])
            .collect();
        let mut spans = 0;
        for &s in &ticks {
            for &e in ticks.iter().filter(|&&e| e > s) {
                spans += 1;
                for c in [0, 1] {
                    let want = joined(&rec, c, s..e, &[]);
                    // Blocks of about 2,040 edges: all of them one group, groups of two or three,
                    // and each block alone.
                    for piece in [PIECE_EDGES, 4_100, 1] {
                        let got = periods(&rec, c, s..e, pieces_of(piece));
                        assert_eq!(
                            (got.covered, got.stats),
                            (s..e, want),
                            "channel {c}, [{s}, {e}), pieces of {piece} edges"
                        );
                    }
                }
            }
        }
        assert_eq!(spans, 16 * 15 / 2);
        // Not vacuous: the whole capture's 7,643 rising SWCLK edges give 7,642 periods, the
        // export's count; a span with no edge gives none.
        let whole = periods(&rec, 0, 0..length, pieces_of(1));
        assert_eq!(whole.stats.map(|s| s.count), Some(7642));
        assert_eq!(periods(&rec, 0, 0..1, Limits::default()).stats, None);
    }

    /// SWCLK's eight blocks hold 2,039, 2,040, 2,043, 2,046, 2,046, 2,046, 2,044 and 982 edges.
    /// In pieces of 4,100 edges they make groups of blocks 0 to 2, 3 to 5, and 6 and 7, so the
    /// second pass reads the six before the last group again; in pieces of one edge, a group a
    /// block, the seven before the last.
    #[test]
    fn a_span_read_as_one_group_is_read_once_and_a_longer_one_again_but_its_last_group() {
        let file = fixture("identify-swd.4k.tickwave");
        let counted = Arc::new(Counted {
            bytes: file.clone(),
            reads: Mutex::new(Vec::new()),
        });
        // A cache that holds no block, so only a group's reading holds one.
        let rec = Recording::open(counted.clone(), Cache::new(1)).unwrap();
        let length = rec.length();
        let frames = rec.block_ranges(0, 0, length).unwrap();
        assert_eq!(frames.len(), 8, "SWCLK's eight blocks");
        let want = joined(&open(file), 0, 0..length, &[]);
        let reads = |piece| {
            counted.of(&frames);
            let got = periods(&rec, 0, 0..length, pieces_of(piece));
            assert_eq!(got.stats, want, "pieces of {piece} edges");
            counted.of(&frames)
        };
        assert_eq!(reads(PIECE_EDGES), 8);
        assert_eq!(reads(4_100), 8 + 6);
        assert_eq!(reads(1), 8 + 7);
    }

    #[test]
    fn a_spans_periods_keep_no_block_in_the_cache_and_take_those_it_holds() {
        let file = fixture("identify-swd.4k.tickwave");
        let counted = Arc::new(Counted {
            bytes: file,
            reads: Mutex::new(Vec::new()),
        });
        let cache = Cache::new(64 << 20);
        let rec = Recording::open(counted.clone(), cache.clone()).unwrap();
        let length = rec.length();
        // The index pages read, so the cache holds them before.
        let frames = rec.block_ranges(0, 0, length).unwrap();
        let before = cache.bytes();
        let got = rec.periods(0, 0..length, &NEVER).unwrap();
        assert_eq!(cache.bytes(), before, "no block kept");
        assert_eq!(counted.of(&frames), 8);
        // Once a view's read keeps them, a span's periods read none.
        rec.edges(0, 0, length, &NEVER).unwrap();
        assert!(cache.bytes() > before);
        counted.of(&frames);
        assert_eq!(rec.periods(0, 0..length, &NEVER).unwrap(), got);
        assert_eq!(counted.of(&frames), 0);
    }

    #[test]
    fn past_a_small_cap_a_spans_count_least_most_and_mean_stay_exact_with_no_median() {
        let rec = open(fixture("identify-swd.4k.tickwave"));
        let length = rec.length();
        let (level, ticks) = rec.edges(0, 0, length, &NEVER).unwrap();
        let edges = SourceEdges::new(level, ticks.clone(), Vec::new(), Ratio::ONE);
        let want = period_stats(&edges).unwrap();
        // SWCLK's periods are rising edge to rising edge: their ends, the first and the last.
        let rising: Vec<i64> = (ticks.iter().enumerate())
            .filter(|&(i, _)| !(level ^ (i % 2 == 1)))
            .map(|(_, &t)| t)
            .collect();
        let capped = PeriodStats {
            count: want.count,
            source_median: None,
            source_min: want.source_min,
            source_max: want.source_max,
            source_min_at: want.source_min_at,
            source_max_at: want.source_max_at,
            used: want.count,
            runs: 1,
            source_span: rising[rising.len() - 1] - rising[0],
        };
        for piece in [PIECE_EDGES, 1] {
            let limits = Limits {
                distinct_at_most: 8,
                piece_edges: piece,
            };
            let got = periods(&rec, 0, 0..length, limits);
            assert_eq!(got.stats, Some(capped), "pieces of {piece} edges");
        }
        // Not vacuous: more than 8 distinct periods, and a median and fences below the cap.
        let distinct: std::collections::BTreeSet<i64> =
            rising.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(distinct.len() > 8, "{}", distinct.len());
        assert!(
            want.source_median.is_some() && want.used < want.count,
            "{want:?}"
        );
    }

    fn declaration() -> Declaration {
        let timebase = Ratio::integer(1_000_000).unwrap();
        Declaration::new(
            timebase,
            vec![
                DeclaredChannel::new("D".into(), DeclaredKind::digital(false))
                    .with_source_name("d".into()),
            ],
            vec![SourceHeader::new(
                SourceFormat::Other("periods".into()),
                timebase,
            )],
        )
    }

    /// A clock as `gapped` writes it, from `t`: `n` periods, a rising edge every 10 ticks, each high
    /// for 4, but every 7th period 13 ticks. Gives the tick after its last period.
    fn clock(w: &mut Writer, t: i64, n: usize) -> i64 {
        let mut t = t;
        for k in 0..n {
            w.edge(0, t).unwrap();
            w.edge(0, t + 4).unwrap();
            t += if k % 7 == 6 { 13 } else { 10 };
        }
        t
    }

    /// D, low at first, in 64-byte blocks: from tick 100, `gaps` times a clock of 20 periods then
    /// a gap of 60 ticks, high and low by turns, then a last clock. Gives the file and its gaps.
    fn gapped(gaps: usize) -> (Vec<u8>, Vec<Gap>) {
        let mut w = Writer::new(
            declaration(),
            WriteOptions::default()
                .with_block_bytes(64)
                .with_promise_with_items(true),
        )
        .unwrap();
        let (mut t, mut out) = (100, Vec::new());
        for k in 0..gaps {
            t = clock(&mut w, t, 20);
            let gap = Gap {
                from: t,
                to: t + 60,
                level: k % 2 == 0,
            };
            w.gap(0, gap).unwrap();
            out.push(gap);
            t += 61;
        }
        let length = clock(&mut w, t, 20) + 5;
        let mut file = w.take_output();
        file.extend(w.finish(length, &[length], Finish::default()).unwrap().tail);
        (file, out)
    }

    #[test]
    fn a_spans_periods_across_gaps_are_period_stats_of_its_edges_joined() {
        // 70 gaps: more than a header holds, so the list is in pages, read for each span's start.
        let (file, gaps) = gapped(70);
        let rec = open(file);
        assert!(rec.paged(0), "the list in pages");
        let length = rec.length();
        // Spans whose ends fall either side of a gap's two ends and of a block boundary.
        let starts = boundaries(&rec, 0);
        assert!(starts.len() > 40, "{} blocks", starts.len() + 1);
        let ticks: Vec<i64> = std::iter::once(0)
            .chain(
                gaps[30..36]
                    .iter()
                    .flat_map(|g| [g.from - 1, g.from + 1, g.to - 1, g.to + 1]),
            )
            .chain(starts[30..33].iter().flat_map(|&b| [b - 1, b + 1]))
            .chain([length])
            .collect();
        let mut crossed = 0;
        for &s in &ticks {
            for &e in ticks.iter().filter(|&&e| e > s) {
                let want = joined(&rec, 0, s..e, &gaps);
                for piece in [PIECE_EDGES, 1] {
                    let got = periods(&rec, 0, s..e, pieces_of(piece));
                    assert_eq!(got.stats, want, "[{s}, {e}), pieces of {piece} edges");
                }
                crossed +=
                    usize::from(gaps.iter().any(|g| s < g.from && g.to < e) && want.is_some());
            }
        }
        // Not vacuous: spans over a gap with periods either side; the whole recording's, 19
        // periods a clock and none across a gap. A clock's 13-tick periods, its 7th and 14th, fall
        // outside the fences and split it in three runs.
        assert!(crossed > 50, "{crossed}");
        let whole = periods(&rec, 0, 0..length, Limits::default());
        assert_eq!(
            whole.stats.map(|s| (s.count, s.runs)),
            Some((71 * 19, 71 * 3))
        );
        assert_eq!(whole.gaps, gaps);
    }

    /// By hand, from `gapped`'s clock: before a gap, rising edges 20 and 10 ticks before it
    /// starts, each falling 4 ticks later; after it, edges 1, 5, 11, 15, 21 and 25 ticks past its
    /// end. A high gap's end makes the first of those fall, a low one's makes it rise.
    #[test]
    fn a_gap_ends_the_run_of_periods_and_its_end_sets_the_level() {
        let (file, gaps) = gapped(3);
        let rec = open(file);
        assert!(!rec.paged(0));
        let figures = |span: Range<i64>| {
            let got = periods(&rec, 0, span, Limits::default());
            let stats = got
                .stats
                .map(|s| (s.count, s.source_min, s.source_max, s.runs));
            (stats, got.gaps)
        };
        for (g, high) in [(gaps[0], true), (gaps[1], false)] {
            assert_eq!(g.level, high);
            // Across the gap: the period either side of it alone, two runs. After a high gap,
            // 5 and 15 rise; after a low one, 1, 11 and 21.
            let across = if high { (2, 10, 10, 2) } else { (3, 10, 10, 2) };
            assert_eq!(
                figures(g.from - 20..g.to + 22),
                (Some(across), vec![g]),
                "{g:?}"
            );
            // From inside the gap: its end sets the level, whatever the level read there.
            let inside = if high { (1, 10, 10, 1) } else { (2, 10, 10, 1) };
            assert_eq!(
                figures(g.from + 10..g.to + 22),
                (Some(inside), vec![g]),
                "{g:?}"
            );
            // From just past its end, as `edges` gives the level there.
            let after = if high { (1, 10, 10, 1) } else { (2, 10, 10, 1) };
            assert_eq!(figures(g.to + 1..g.to + 22), (Some(after), vec![]), "{g:?}");
            // A gap that starts inside the span and runs past its end: no end in it, no edge after
            // its start, so the one period before it.
            assert_eq!(
                figures(g.from - 20..g.from + 30),
                (Some((1, 10, 10, 1)), vec![g])
            );
            // Spans that end where a gap starts and start where it ends meet none of it.
            assert_eq!(figures(g.from - 20..g.from).1, vec![]);
            assert_eq!(figures(g.to..g.to + 22).1, vec![]);
        }
    }

    #[test]
    fn a_channels_gap_ends_are_those_of_its_gaps_in_the_span_paged_or_not() {
        // In the header, in one list page, and in two: a page holds 4,096 gaps, so spans about
        // the 4,096th reach into the second.
        for (n, near) in [(3, 0), (70, 0), (4_200, 4_094)] {
            let (file, gaps) = gapped(n);
            let rec = open(file);
            assert_eq!(rec.paged(0), n > 64);
            let length = rec.length();
            let mut ticks = vec![0, length];
            for g in &gaps[near..(near + 3).min(n)] {
                ticks.extend([g.from - 1, g.from, g.from + 1, g.to - 1, g.to, g.to + 1]);
            }
            for &s in &ticks {
                for &e in ticks.iter().filter(|&&e| e > s) {
                    let got = rec.source_gap_ends(0, s..e, &NEVER).unwrap();
                    assert_eq!(got, ends(&gaps, &(s..e)), "{n} gaps, [{s}, {e})");
                    // A span's periods take the same ends, and say which gaps it meets.
                    let got = periods(&rec, 0, s..e, Limits::default());
                    let meeting = gaps.iter().filter(|g| g.from < e && s < g.to);
                    assert_eq!(got.gaps, meeting.copied().collect::<Vec<_>>(), "[{s}, {e})");
                    assert_eq!(got.stats, joined(&rec, 0, s..e, &gaps), "[{s}, {e})");
                }
            }
            assert_eq!(rec.source_gap_ends(0, 0..length, &NEVER).unwrap().len(), n);
        }
    }

    #[test]
    fn the_gap_fixtures_periods_by_hand() {
        // web/fixtures/middle-gap.tickwave's A: a 10 µs clock from 400 µs, unknown from 600 to
        // 700 µs and high after: rises at 580 and 590 µs, then falls at 705 and rises at 710 and
        // 720 µs. Joined, 705 and 715 µs would rise and a 115 µs period would span the gap.
        let rec = open(fixture("middle-gap.tickwave"));
        let gap = Gap {
            from: 600_000,
            to: 700_000,
            level: true,
        };
        assert_eq!(
            rec.source_gap_ends(0, 0..rec.length(), &NEVER).unwrap(),
            [(700_000, true)]
        );
        let got = rec.periods(0, 580_000..730_000, &NEVER).unwrap();
        let stats = got.stats.map(|s| {
            (
                s.count,
                s.source_min,
                s.source_max,
                s.used,
                s.runs,
                s.source_span,
            )
        });
        assert_eq!(
            (stats, got.gaps),
            (Some((2, 10_000, 10_000, 2, 2, 20_000)), vec![gap])
        );
        // web/fixtures/leading-gap.tickwave's A: unknown until 300 µs and high there, falling at
        // 400 µs and rising at 405 and 415 µs. From the recording's start, the gap's end sets the
        // level: by 412 µs one rising edge, by 422 µs one period. A gap from the channel's start
        // is where its data starts, not a gap in the span.
        let rec = open(fixture("leading-gap.tickwave"));
        assert_eq!(
            rec.source_gap_ends(0, 0..rec.length(), &NEVER).unwrap(),
            [(300_000, true)]
        );
        assert_eq!(rec.periods(0, 0..412_000, &NEVER).unwrap().stats, None);
        let got = rec.periods(0, 0..422_000, &NEVER).unwrap();
        assert_eq!(
            got.stats.map(|s| (s.count, s.source_min)),
            Some((1, 10_000))
        );
        assert_eq!(got.gaps, vec![]);
    }

    #[test]
    fn fewer_than_two_rising_edges_give_no_periods() {
        // Rising edges at 100 and 110, falling at 104 and 114.
        let rec = open(gapped(0).0);
        for (span, count) in [
            (0..100, None),
            (100..101, None),
            (100..110, None),
            (104..115, None),
            (100..111, Some(1)),
        ] {
            let got = periods(&rec, 0, span.clone(), Limits::default());
            assert_eq!(got.stats.map(|s| s.count), count, "{span:?}");
            assert_eq!(got.stats, joined(&rec, 0, span.clone(), &[]), "{span:?}");
        }
    }

    #[test]
    fn a_span_past_the_recording_is_covered_to_its_end_and_an_empty_one_reads_nothing() {
        let (file, gaps) = gapped(3);
        let rec = open(file);
        let length = rec.length();
        let past = periods(&rec, 0, -50..length + 1_000, Limits::default());
        assert_eq!(past.covered, 0..length);
        assert_eq!(past.stats, joined(&rec, 0, 0..length, &gaps));
        for span in [length + 10..length + 20, length / 2..length / 4] {
            let got = periods(&rec, 0, span.clone(), Limits::default());
            assert!(
                got.covered.is_empty() && got.stats.is_none(),
                "{span:?}: {got:?}"
            );
        }
    }

    #[test]
    fn an_analog_channel_an_unavailable_one_and_a_cancelled_read_are_errors() {
        let energy = open(fixture("energy.tickwave"));
        let analog = (0..energy.channels().len())
            .find(|&c| energy.channels()[c].kind != ChannelKind::Digital)
            .unwrap();
        let err = energy.periods(analog, 0..energy.length(), &NEVER);
        assert!(
            matches!(err, Err(Error::NoChannel(c)) if c == analog),
            "{err:?}"
        );
        let unavailable = open(fixture("unavailable.tickwave"));
        let c = (0..unavailable.channels().len())
            .find(|&c| matches!(unavailable.channels()[c].kind, ChannelKind::Unavailable))
            .unwrap();
        let err = unavailable.periods(c, 0..unavailable.length(), &NEVER);
        assert!(
            matches!(err, Err(Error::Unavailable { channel, .. }) if channel == c),
            "{err:?}"
        );
        let rec = open(fixture("identify-swd.4k.tickwave"));
        let cancel = AtomicBool::new(true);
        let err = rec.periods(0, 0..rec.length(), &cancel);
        assert!(matches!(err, Err(Error::Cancelled)), "{err:?}");
        cancel.store(false, Ordering::Relaxed);
        assert!(rec.periods(0, 0..rec.length(), &cancel).is_ok());
    }

    /// A file a writer still appends to: reads see what it holds now.
    #[cfg(feature = "live")]
    struct Growing(Mutex<Vec<u8>>);

    #[cfg(feature = "live")]
    impl Bytes for Growing {
        fn size(&self) -> std::io::Result<u64> {
            Ok(self.0.lock().unwrap().len() as u64)
        }

        fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
            let file = self.0.lock().unwrap();
            let at = offset as usize;
            buf.copy_from_slice(&file[at..at + buf.len()]);
            Ok(())
        }
    }

    #[cfg(feature = "live")]
    #[test]
    fn a_live_spans_periods_are_covered_to_its_end_and_growth_between_the_passes_changes_nothing() {
        let mut w = Writer::new(
            declaration(),
            WriteOptions::default()
                .with_block_bytes(64)
                .with_promise_with_items(true),
        )
        .unwrap();
        let file = Arc::new(Growing(Mutex::new(w.take_output())));
        let take = |w: &mut Writer| {
            let s = w.snapshot();
            file.0.lock().unwrap().extend(w.take_output());
            s
        };
        let mut t = clock(&mut w, 100, 500);
        w.flush(t).unwrap();
        let mut rec = Recording::live(take(&mut w), file.clone(), Cache::new(1 << 20)).unwrap();
        let end = rec.length();
        let asked = 0..end + 100_000;
        let alone = rec.periods(0, asked.clone(), &NEVER).unwrap();
        assert_eq!(alone.covered, 0..end);
        assert_eq!(alone.stats, joined(&rec, 0, 0..end, &[]));
        // The writer writes on between the passes, into the file the recording reads.
        let mut next = None;
        let grown = rec
            .periods_within(0, asked.clone(), &NEVER, Limits::default(), || {
                t = clock(&mut w, t, 500);
                w.flush(t).unwrap();
                next = Some(take(&mut w));
            })
            .unwrap();
        assert_eq!(grown, alone);
        // Not vacuous: the file grew, and the recording updated reads on.
        rec.update(next.unwrap()).unwrap();
        let after = rec.periods(0, asked, &NEVER).unwrap();
        assert!(after.covered.end > end, "{after:?}");
        assert_eq!(after.stats.unwrap().count, 999);
        assert_eq!(alone.stats.unwrap().count, 499);
    }
}
