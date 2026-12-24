//! The view's queries on small recordings, as instructions and estimated cycles under Callgrind.
//! Each set-up opens the recording and, for a warm query, asks it once first, so the bench counts
//! the query alone. `merge_clocked`, `merge_on_timeline` and `merge_shared` count the cursors a
//! decoder's wire input reads instead, and `period_counter` and `periods_over_blocks` a span's
//! periods.
use std::hint::black_box;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_bench::{
    CLOCK_HZ, Capture, DIO0, RATE, SHARED_LINES, Synth, clock_edges, jittered_edges, stamps,
};
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::snapshot::Snapshot;
use escapement_tickwave_view::cursor::{Budget, DigitalCursor, Groups, Merge, Seen, Until};
use escapement_tickwave_view::readouts::{SourceEdges, period_stats};
use escapement_tickwave_view::roles::length_at;
use escapement_tickwave_view::shape::ChannelShape;
use escapement_tickwave_view::{Answer, Bytes, Cache, MarkerQuery, NoteLane, Query, Recording};
use gungraun::prelude::*;
use gungraun::{Callgrind, FlamegraphConfig};

const DIR: &str = env!("CARGO_TARGET_TMPDIR");

fn open(capture: Capture) -> Recording {
    let bytes: Arc<dyn Bytes> = Arc::new(std::fs::read(capture.path(DIR)).unwrap());
    Recording::open(bytes, Cache::new(256 << 20)).unwrap()
}

/// timing.rs's query: 1,920 columns of I, DIO0 to DIO3 under it, I's range flag, the strip, the
/// window's statistics and up to 100 markers, `per` ticks a column about the middle.
fn query(rec: &Recording, per: i64) -> Query {
    let extent = rec.extent().unwrap();
    let width = per * 1920;
    let start = (extent.start + extent.end) / 2 - width / 2;
    let window = start..start + width;
    {
        let mut query = Query::new(window.clone(), 1920);
        query.channels = vec![1, 4, 5, 6, 7];
        query.flags = vec![(1, 3)];
        query.strip = Some((1, 1920));
        query.statistics = vec![window];
        query.markers = {
            let mut markers = MarkerQuery::default();
            markers.limit = 100;
            markers
        };
        query
    }
}

/// The recording just opened and a query `steps` levels in from its finest overview level's
/// edge.
fn cold(capture: Capture, steps: u8) -> (Recording, Query) {
    let bytes = std::fs::read(capture.path(DIR)).unwrap();
    let shift = Footer::parse_file(&bytes).unwrap().header.overview_shift;
    let rec = open(capture);
    let q = query(&rec, 1 << (shift - steps));
    (rec, q)
}

/// `cold`'s, the query asked once.
fn warm(capture: Capture, steps: u8) -> (Recording, Query) {
    let (rec, q) = cold(capture, steps);
    rec.query(&q, &AtomicBool::new(false)).unwrap();
    (rec, q)
}

#[library_benchmark]
#[bench::finest_edge(args = (Capture::Verge, 0), setup = warm)]
#[bench::one_step_in(args = (Capture::Verge, 1), setup = warm)]
fn query_warm((rec, q): (Recording, Query)) {
    black_box(rec.query(black_box(&q), &AtomicBool::new(false)).unwrap());
}

#[library_benchmark]
#[bench::one_step_in(args = (Capture::Verge, 1), setup = cold)]
fn query_cold((rec, q): (Recording, Query)) {
    black_box(rec.query(black_box(&q), &AtomicBool::new(false)).unwrap());
}

/// The moves a shape previews: I later, `under_range`, which flags it, earlier, and DIO0 later.
const MOVES: [(usize, i64); 3] = [(1, 12_345), (3, -6_789), (DIO0, 2_000)];

/// `warm`'s recording, its channels moved.
fn shaped_warm(capture: Capture, steps: u8) -> (Recording, Query) {
    let (rec, q) = cold(capture, steps);
    let rec = rec.moved(&MOVES).unwrap();
    rec.query(&q, &AtomicBool::new(false)).unwrap();
    (rec, q)
}

// `query_warm` of a recording with channels moved, as the convert flow's preview of a shape asks
// it: each moved lane read over its window moved back.
#[library_benchmark]
#[bench::one_step_in(args = (Capture::Verge, 1), setup = shaped_warm)]
fn query_moved((rec, q): (Recording, Query)) {
    black_box(rec.query(black_box(&q), &AtomicBool::new(false)).unwrap());
}

/// A recording a query has read, to move.
fn to_move(capture: Capture) -> Recording {
    warm(capture, 1).0
}

// What a moved copy of a recording costs to make: it reads nothing, and shares the file's store.
// Both are given back, so neither is dropped inside the count.
#[library_benchmark]
#[bench::verge(args = (Capture::Verge,), setup = to_move)]
#[bench::markers(args = (Capture::Markers,), setup = to_move)]
fn moved_recording(rec: Recording) -> (Recording, Recording) {
    let moved = rec.moved(black_box(&MOVES)).unwrap();
    (rec, moved)
}

#[library_benchmark]
#[bench::verge(Capture::Verge)]
fn open_recording(capture: Capture) {
    let bytes: Arc<dyn Bytes> = Arc::new(std::fs::read(capture.path(DIR)).unwrap());
    black_box(Recording::open(bytes, Cache::new(256 << 20)).unwrap());
}

// A second's statistics on a grid of half ticks: every sample summed one by one, as a live
// window's open block is.
#[library_benchmark]
#[bench::second(args = (Capture::HalfTicks,), setup = open)]
fn statistics_each_sample(rec: Recording) {
    let window = (CLOCK_HZ / 2) as i64..(CLOCK_HZ * 3 / 2) as i64;
    black_box(rec.statistics(window, &AtomicBool::new(false)).unwrap());
}

fn markers_read(capture: Capture) -> Recording {
    let rec = open(capture);
    rec.markers(0..rec.length(), None, 512);
    rec
}

// The whole recording's first page of markers from 36,000, the parts in the cache.
#[library_benchmark]
#[bench::whole(args = (Capture::Markers,), setup = markers_read)]
fn markers_by_range(rec: Recording) {
    black_box(rec.markers(0..rec.length(), None, 512));
}

/// The query egui's graph asks for its lane of notes over `window`, a lane 1,900 points wide with
/// three sub-lanes over the lanes it draws, and nothing else.
fn lane_query(window: Range<i64>) -> Query {
    let (width, sub_lanes) = (1900, 3);
    let mut q = Query::new(window, 1920);
    q.markers = {
        let mut m = MarkerQuery::default();
        m.limit = sub_lanes * (width as usize + 3);
        let names = ["I", "DIO0", "DIO1", "DIO2", "DIO3"]
            .map(str::to_owned)
            .to_vec();
        m.notes = Some(NoteLane::new(names, width, sub_lanes));
        m
    };
    q
}

/// `capture`, and its lane's query over `window` of it in tenths of a second, asked once so the
/// parts it reads are cached; with every marker read first (`Recording::load_markers`), as a host
/// with a catalog has them, where `read`.
fn lane((capture, window, read): (Capture, Range<i64>, bool)) -> (Recording, Query) {
    let rec = open(capture);
    if read {
        rec.load_markers().unwrap();
    }
    let tenth = CLOCK_HZ as i64 / 10;
    let q = lane_query(window.start * tenth..window.end * tenth);
    rec.query(&q, &AtomicBool::new(false)).unwrap();
    (rec, q)
}

// A lane's page of notes (`MarkerQuery::notes`), from the parts the window meets or from every
// marker read: `Markers`'s 36,000 generated ones over a second (1,000 in it) and over the whole;
// Flood's 20,004 hand-written ones over the whole second and over its first tenth, which 6,000 of
// the flood's spans meet and 14,000 follow.
#[library_benchmark]
#[bench::markers_second(args = ((Capture::Markers, 100..110, false),), setup = lane)]
#[bench::markers_whole(args = ((Capture::Markers, 0..360, false),), setup = lane)]
#[bench::markers_second_read(args = ((Capture::Markers, 100..110, true),), setup = lane)]
#[bench::markers_whole_read(args = ((Capture::Markers, 0..360, true),), setup = lane)]
#[bench::flood_whole(args = ((Capture::Flood, 0..10, false),), setup = lane)]
#[bench::flood_early(args = ((Capture::Flood, 0..1, false),), setup = lane)]
#[bench::flood_whole_read(args = ((Capture::Flood, 0..10, true),), setup = lane)]
#[bench::flood_early_read(args = ((Capture::Flood, 0..1, true),), setup = lane)]
fn notes_by_range((rec, q): (Recording, Query)) -> Recording {
    black_box(rec.query(black_box(&q), &AtomicBool::new(false)).unwrap());
    rec
}

/// The bench crate's layout live: a second written with `markers` markers, every one still in lines
/// no part holds yet, and the recording made live from a snapshot then; and the snapshot after a 10
/// ms batch more, to update it with. A recorder writing a marker a minute has 60 pending an hour
/// in, and 600 ten hours in.
fn live(markers: u64) -> (Recording, Snapshot) {
    let mut s = Synth::new(Ratio::integer(CLOCK_HZ / RATE).unwrap(), RATE, 1);
    s.second(0, true, markers);
    let first = s.writer.snapshot();
    let pending: usize = (first.unwritten_parts().unwrap().iter())
        .map(|p| p.lines().count())
        .sum();
    assert_eq!(pending as u64, markers, "every marker in pending lines");
    s.batch(1, RATE / 100, true);
    let next = s.writer.snapshot();
    let bytes: Arc<dyn Bytes> = Arc::new(s.file);
    let rec = Recording::live(first, bytes, Cache::new(64 << 20)).unwrap();
    (rec, next)
}

// One live update by a 10 ms batch with no marker in it. The recording is returned, so dropping
// it isn't counted.
#[library_benchmark]
#[bench::one_marker_pending(args = (1,), setup = live)]
#[bench::sixty_markers_pending(args = (60,), setup = live)]
#[bench::six_hundred_markers_pending(args = (600,), setup = live)]
fn live_update((mut rec, next): (Recording, Snapshot)) -> Recording {
    rec.update(black_box(next)).unwrap();
    rec
}

/// A writer's first snapshot after a second with `markers` markers in pending lines, the file as
/// written by then, and a cache.
fn first_snapshot(markers: u64) -> (Snapshot, Arc<dyn Bytes>, Cache) {
    let mut s = Synth::new(Ratio::integer(CLOCK_HZ / RATE).unwrap(), RATE, 1);
    s.second(0, true, markers);
    let first = s.writer.snapshot();
    (first, Arc::new(s.file), Cache::new(64 << 20))
}

// A recording made live from that snapshot. The recording is returned, so dropping it isn't
// counted.
#[library_benchmark]
#[bench::one_marker_pending(args = (1,), setup = first_snapshot)]
#[bench::six_hundred_markers_pending(args = (600,), setup = first_snapshot)]
fn make_live((first, bytes, cache): (Snapshot, Arc<dyn Bytes>, Cache)) -> Recording {
    Recording::live(black_box(first), bytes, cache).unwrap()
}

/// The clock's 1,920 columns of DIO0 alone, `per` ticks a column from the second's start: a
/// million edges, at its finest level's edge (`per` 2^13) and over the whole second.
fn clock(per: i64) -> (Recording, Query) {
    let rec = open(Capture::Clock);
    let width = per * 1920;
    let q = {
        let mut query = Query::new(0..width, 1920);
        query.channels = vec![escapement_tickwave_bench::DIO0];
        query
    };
    rec.query(&q, &AtomicBool::new(false)).unwrap();
    (rec, q)
}

// A dense digital channel's columns, warm: from its finest level's buckets, from the edges one
// step in, and the whole second from a level, as the model's edges and time high are summed.
#[library_benchmark]
#[bench::finest_edge(args = (1 << 13,), setup = clock)]
#[bench::one_step_in(args = (1 << 12,), setup = clock)]
#[bench::whole_second(args = (CLOCK_HZ as i64 / 1920,), setup = clock)]
fn query_dense((rec, q): (Recording, Query)) {
    black_box(rec.query(black_box(&q), &AtomicBool::new(false)).unwrap());
}

/// `query`'s, with DIO0 to DIO3's columns over the extent as egui's graph asks for its lanes.
fn with_fallbacks(mut q: Query) -> Query {
    q.fallbacks = (4..8).map(|c| (c, 1920)).collect();
    q
}

/// `warm`'s query with the lanes' columns over the extent, asked once at `before`'s window moved
/// by `moved` tenths of its width, so the one counted is the same query, or a pan from it.
fn fallbacks((capture, steps, moved): (Capture, u8, i64)) -> (Recording, Query) {
    let (rec, q) = cold(capture, steps);
    let q = with_fallbacks(q);
    let width = q.window.end - q.window.start;
    let mut before = q.clone();
    before.window = q.window.start - moved * width / 10..q.window.end - moved * width / 10;
    before.statistics = vec![before.window.clone()];
    rec.query(&before, &AtomicBool::new(false)).unwrap();
    (rec, q)
}

// The graph's query with its lanes' columns over the extent: asked again, and panned by a tenth.
#[library_benchmark]
#[bench::again(args = ((Capture::Verge, 0, 0),), setup = fallbacks)]
#[bench::panned(args = ((Capture::Verge, 0, 1),), setup = fallbacks)]
fn query_fallbacks((rec, q): (Recording, Query)) {
    black_box(rec.query(black_box(&q), &AtomicBool::new(false)).unwrap());
}

/// `live`'s recording asked the graph's query with its lanes' columns over the extent, then
/// updated by the next snapshot: the extent has grown, so the query counted reads them anew.
fn live_fallbacks(markers: u64) -> (Recording, Query) {
    let (mut rec, next) = live(markers);
    let extent = rec.extent().unwrap();
    let q = {
        let mut q = Query::new(extent.end - CLOCK_HZ as i64 / 2..extent.end, 1920);
        q.channels = vec![1, 4, 5, 6, 7];
        q.strip = Some((1, 1920));
        with_fallbacks(q)
    };
    rec.query(&q, &AtomicBool::new(false)).unwrap();
    rec.update(next).unwrap();
    (rec, q)
}

// After a live update: the query a following graph asks again, with its lanes' columns.
#[library_benchmark]
#[bench::after_update(args = (1,), setup = live_fallbacks)]
fn query_live_fallbacks((rec, q): (Recording, Query)) -> Recording {
    black_box(rec.query(black_box(&q), &AtomicBool::new(false)).unwrap());
    rec
}

/// `live`'s recording followed as egui's graph follows it: the last half second in aligned
/// columns, the trace's strip and the lanes' columns over the extent; the answer held, the
/// recording updated by the next snapshot, and the window moved to its new end.
fn followed(markers: u64) -> (Recording, (Answer, Query, Query)) {
    let (mut rec, next) = live(markers);
    let follow = |end: i64| {
        let mut q = Query::new(end - CLOCK_HZ as i64 / 2..end, 1920);
        q.channels = vec![1, 4, 5, 6, 7];
        q.strip = Some((1, 1920));
        q.aligned = true;
        with_fallbacks(q)
    };
    let asked = follow(rec.extent().unwrap().end);
    let held = rec.query(&asked, &AtomicBool::new(false)).unwrap();
    rec.update(next).unwrap();
    let q = follow(rec.extent().unwrap().end);
    // An extend, not a whole query.
    let extended = rec.extend(&held, &asked, &q, &AtomicBool::new(false));
    assert!(extended.unwrap().is_some(), "the answer extends");
    (rec, (held, asked, q))
}

// A followed answer extended after a live update, as egui's query thread does at each snapshot.
#[library_benchmark]
#[bench::with_fallbacks(args = (1,), setup = followed)]
fn extend_followed((rec, (held, asked, q)): (Recording, (Answer, Query, Query))) -> Recording {
    let cancel = AtomicBool::new(false);
    black_box(rec.extend(&held, &asked, black_box(&q), &cancel).unwrap());
    rec
}

/// The bench crate's layout live, written as verge-probe writes, 1 MiB blocks closed only at its
/// flush a second: a second flushed, then `pairs` of the next unflushed, so the open block holds
/// them; the recording made live from a snapshot then and followed as `followed`'s is; and the
/// snapshot after a 10 ms batch more.
fn open_block(pairs: u64) -> (Recording, (Answer, Query, Snapshot)) {
    let mut s = Synth::new(Ratio::integer(CLOCK_HZ / RATE).unwrap(), RATE, 1);
    s.second(0, true, 1);
    s.batch(1, pairs, true);
    let first = s.writer.snapshot();
    s.batch(1, RATE / 100, false);
    let next = s.writer.snapshot();
    let bytes: Arc<dyn Bytes> = Arc::new(s.file);
    let rec = Recording::live(first, bytes, Cache::new(64 << 20)).unwrap();
    let end = rec.extent().unwrap().end;
    let mut q = Query::new(end - CLOCK_HZ as i64 / 2..end, 1920);
    q.channels = vec![1, 4, 5, 6, 7];
    q.strip = Some((1, 1920));
    q.aligned = true;
    let q = with_fallbacks(q);
    let held = rec.query(&q, &AtomicBool::new(false)).unwrap();
    (rec, (held, q, next))
}

// A live update by a 10 ms batch, the open block holding 10 ms or 900 ms of samples before it.
#[library_benchmark]
#[bench::open_10ms(args = (RATE / 100,), setup = open_block)]
#[bench::open_900ms(args = (9 * RATE / 10,), setup = open_block)]
fn update_open((mut rec, (_, _, next)): (Recording, (Answer, Query, Snapshot))) -> Recording {
    rec.update(black_box(next)).unwrap();
    rec
}

/// `open_block`'s recording updated, and its followed query at the new end.
fn open_block_updated(pairs: u64) -> (Recording, (Answer, Query, Query)) {
    let (mut rec, (held, asked, next)) = open_block(pairs);
    rec.update(next).unwrap();
    let end = rec.extent().unwrap().end;
    let mut q = asked.clone();
    q.window = end - CLOCK_HZ as i64 / 2..end;
    q.statistics = vec![q.window.clone()];
    let extended = rec.extend(&held, &asked, &q, &AtomicBool::new(false));
    assert!(extended.unwrap().is_some(), "the answer extends");
    (rec, (held, asked, q))
}

// The follow-up after that update: the answer extended to the new end.
#[library_benchmark]
#[bench::open_10ms(args = (RATE / 100,), setup = open_block_updated)]
#[bench::open_900ms(args = (9 * RATE / 10,), setup = open_block_updated)]
fn extend_open((rec, (held, asked, q)): (Recording, (Answer, Query, Query))) -> Recording {
    let cancel = AtomicBool::new(false);
    black_box(rec.extend(&held, &asked, black_box(&q), &cancel).unwrap());
    rec
}

/// A row's line in `paths` of `points` points each, x rising a pixel a point and its length with
/// it, flat as `length_at` takes them.
fn line((paths, points): (usize, usize)) -> Vec<Vec<f64>> {
    (0..paths)
        .map(|p| {
            (0..points)
                .flat_map(|k| {
                    let x = (p * points + k) as f64;
                    [x, x * 1.5]
                })
                .collect()
        })
        .collect()
}

// Where a dash's phase starts along a long row: near its end, which a scan from the start
// reaches last.
#[library_benchmark]
#[bench::many_paths(args = ((4000, 8),), setup = line)]
#[bench::one_long_path(args = ((1, 32000),), setup = line)]
fn dash_phase(paths: Vec<Vec<f64>>) -> Vec<Vec<f64>> {
    let x = (paths.len() * paths[0].len() / 2) as f64 - 10.5;
    black_box(length_at(black_box(&paths), black_box(x)));
    paths
}

/// A merge over `channels` of `rec` from its start, the channels its ports in that order.
fn merge_of(rec: &Recording, channels: std::ops::Range<usize>) -> Merge {
    let cancel = AtomicBool::new(false);
    let cursors = channels
        .map(|c| DigitalCursor::seek(rec, c, 0, &Budget::LARGE, &cancel).unwrap())
        .collect();
    Merge::new(cursors)
}

/// The clock's channels from its start, as a wire source reads them: a merge over DIO0 alone, or
/// over DIO0 to DIO3, three of them idle as a JTAG chain's are while its clock runs.
fn merged(ports: usize) -> (Recording, Merge) {
    let rec = open(Capture::Clock);
    let merge = merge_of(&rec, DIO0..DIO0 + ports);
    (rec, merge)
}

/// What a wire source reads of a merge for a host's turn: a window, and at most so many groups.
const WINDOW: i64 = 1 << 17;
const TURN: Budget = Budget {
    items: 512,
    ..Budget::LARGE
};

// What a merge costs an edge of a running clock: 100,000 of DIO0's, in a wire source's windows.
#[library_benchmark]
#[bench::one_port(args = (1,), setup = merged)]
#[bench::four_ports(args = (4,), setup = merged)]
fn merge_clocked((rec, mut merge): (Recording, Merge)) -> usize {
    let cancel = AtomicBool::new(false);
    let (mut groups, mut seen, mut from) = (Groups::new(), 0, 0i64);
    while seen < 100_000 {
        groups.clear();
        let b = merge
            .next_in(
                &rec,
                Until::Axis(from + WINDOW),
                &TURN,
                &cancel,
                &mut groups,
            )
            .unwrap();
        seen += groups.len();
        from = b.reached;
    }
    black_box(seen)
}

/// The clock's DIO0 to DIO3 from their start, DIO0 moved `by` ticks later, a whole number of
/// their source's, and kept but for its first `off` ticks: a merge over them as a wire source
/// makes it.
fn on_timeline((by, off): (i64, i64)) -> (Recording, Merge) {
    let rec = open(Capture::Clock);
    let shape = ChannelShape {
        channel: DIO0,
        by,
        keep: (off > 0).then(|| off..rec.length()),
    };
    let rec = rec.shaped(&[shape]).unwrap();
    let merge = merge_of(&rec, DIO0..DIO0 + 4);
    (rec, merge)
}

// `merge_clocked` over four ports bounded on their source's timeline, as a wire source bounds
// them: as recorded, with DIO0 moved apart from the other three, and with it trimmed.
#[library_benchmark]
#[bench::four_ports(args = ((0, 0),), setup = on_timeline)]
#[bench::one_moved_apart(args = ((1_000, 0),), setup = on_timeline)]
#[bench::one_trimmed(args = ((0, 1_000),), setup = on_timeline)]
fn merge_on_timeline((rec, mut merge): (Recording, Merge)) -> usize {
    let cancel = AtomicBool::new(false);
    let (mut groups, mut seen, mut from) = (Groups::new(), 0, 0i64);
    while seen < 100_000 {
        groups.clear();
        let b = merge
            .next_in(
                &rec,
                Until::Source(from + WINDOW),
                &TURN,
                &cancel,
                &mut groups,
            )
            .unwrap();
        seen += groups.len();
        from = b.reached;
    }
    black_box(seen)
}

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// An edge of port `port` at `tick` leaving `level`, mixed (splitmix64's finaliser) so that sums
/// over different sets of edges differ.
fn edge_key(port: usize, tick: i64, level: bool) -> u64 {
    let mut z = (tick as u64) << 4 | (port as u64) << 1 | u64::from(level);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// An edge count and FNV-1a over groups, with a group of `edges` edges whose keys sum to `sum`
/// added: the groups' order changes it, the order of edges within a group doesn't.
fn add_group((count, hash): (u64, u64), edges: u64, sum: u64) -> (u64, u64) {
    (count + edges, (hash ^ sum).wrapping_mul(FNV_PRIME))
}

/// Shared's lines from its start, as a wire source reads them, and the digest of their edges as
/// written merged in order: a group a timestamp.
fn shared_merged() -> (Recording, Merge, (u64, u64)) {
    let rec = open(Capture::Shared);
    let merge = merge_of(&rec, 0..SHARED_LINES);
    let (mut expected, mut levels) = ((0, FNV_OFFSET), [false; SHARED_LINES]);
    for (t, lines) in stamps() {
        let (mut edges, mut sum) = (0, 0u64);
        for (c, level) in levels.iter_mut().enumerate() {
            if lines >> c & 1 == 1 {
                *level = !*level;
                (edges, sum) = (edges + 1, sum.wrapping_add(edge_key(c, t, *level)));
            }
        }
        expected = add_group(expected, edges, sum);
    }
    (rec, merge, expected)
}

// Lines that toggle together, merged in time order to their end in a wire source's windows: which
// edges each group at one tick holds, and the groups' order, checked against the edges as written.
// A group's edges may come in any order, as `Merge` promises none.
#[library_benchmark]
#[bench::eight_lines(setup = shared_merged)]
fn merge_shared((rec, mut merge, expected): (Recording, Merge, (u64, u64))) -> (Recording, Merge) {
    let cancel = AtomicBool::new(false);
    let (mut groups, mut from, mut digest) = (Groups::new(), 0i64, (0, FNV_OFFSET));
    while from < rec.length() {
        groups.clear();
        let b = merge
            .next_in(
                &rec,
                Until::Axis(from + WINDOW),
                &TURN,
                &cancel,
                &mut groups,
            )
            .unwrap();
        for g in groups.iter() {
            let (mut edges, mut sum) = (0, 0u64);
            for &(port, seen) in g.seen {
                if let Seen::Edge(e) = seen {
                    edges += 1;
                    sum = sum.wrapping_add(edge_key(port, e.axis, e.level));
                }
            }
            if edges > 0 {
                digest = add_group(digest, edges, sum);
            }
        }
        from = b.reached;
    }
    assert_eq!(
        black_box(digest),
        expected,
        "the edges merged, group by group"
    );
    (rec, merge)
}

/// Edges low before the first: the clock's DIO0, 500,000 periods of 192 ticks; or a million
/// periods, period k 20 + (k × 7919) mod 300,001 ticks, each high for a tick, so 300,001
/// distinct periods.
fn period_edges(distinct: bool) -> SourceEdges {
    let edges = |ticks| SourceEdges::new(false, ticks, Vec::new(), Ratio::ONE);
    if !distinct {
        return edges(clock_edges().collect());
    }
    let mut t = 100;
    let ticks = (0..1_000_000i64).flat_map(|k| {
        let rising = t;
        t += 20 + (k * 7919) % 300_001;
        [rising, rising + 1]
    });
    edges(ticks.collect())
}

// A counter's two passes (`period_stats`): a clock's periods, all one, which it tallies as they
// come, and 300,001 distinct ones, merged a batch at a time.
#[library_benchmark]
#[bench::clock(args = (false,), setup = period_edges)]
#[bench::distinct(args = (true,), setup = period_edges)]
fn period_counter(edges: SourceEdges) -> SourceEdges {
    let stats = period_stats(black_box(&edges));
    assert!(black_box(stats).is_some_and(|s| s.source_median.is_some()));
    edges
}

/// Jittered just opened, and a span of its first 900,000 edges, whose blocks hold fewer than a
/// piece's edges, or of all 1.5 million.
fn jittered(whole: bool) -> (Recording, Range<i64>) {
    let rec = open(Capture::Jittered);
    let blocks = rec.block_ranges(0, 0, rec.length()).unwrap().len();
    assert!(blocks > 40, "{blocks} blocks");
    let end = if whole {
        rec.length()
    } else {
        jittered_edges()[900_000]
    };
    (rec, 0..end)
}

// A span's periods over many blocks: read once for both passes where one piece holds them, and
// read again for the second where it doesn't.
#[library_benchmark]
#[bench::one_piece(args = (false,), setup = jittered)]
#[bench::two_pieces(args = (true,), setup = jittered)]
fn periods_over_blocks((rec, span): (Recording, Range<i64>)) -> Recording {
    let periods = rec.periods(0, black_box(span), &AtomicBool::new(false));
    assert!(black_box(periods).unwrap().stats.is_some());
    rec
}

library_benchmark_group!(
    name = view,
    benchmarks = [
        merge_clocked,
        merge_on_timeline,
        merge_shared,
        query_warm,
        query_cold,
        query_moved,
        moved_recording,
        open_recording,
        statistics_each_sample,
        markers_by_range,
        notes_by_range,
        live_update,
        make_live,
        query_dense,
        query_fallbacks,
        query_live_fallbacks,
        extend_followed,
        update_open,
        extend_open,
        dash_phase,
        period_counter,
        periods_over_blocks
    ]
);

// A flamegraph of each bench beside its Callgrind output, under target/gungraun/.
main!(
    config = LibraryBenchmarkConfig::default()
        .tool(Callgrind::default().flamegraph(FlamegraphConfig::default())),
    library_benchmark_groups = view
);
