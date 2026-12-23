//! What a view decodes to answer: a selection's edge count from the index, with only the blocks
//! at its ends decoded; and a window's samples, with the block before it read only where a
//! sample there reaches into it. What a cache keeps where two files share it, and the most a
//! recording decodes from one frame.

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_format::decode::{DecodeError, Footer};
use escapement_tickwave_format::header::{
    AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::{Ratio, Sample};
use escapement_tickwave_format::overview::AnalogOverview;
use escapement_tickwave_format::samples::{Values, value_f64};
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
use escapement_tickwave_view::{Bytes, Cache, Drawn, Error, Overview, Query, Recording};

mod common;

use common::Counted;

impl Counted {
    /// How many of the frames at `offsets` were read since the last call.
    fn frames_read(&self, offsets: &[u64]) -> usize {
        let reads = std::mem::take(&mut *self.reads.lock().unwrap());
        offsets
            .iter()
            .filter(|&&o| reads.iter().any(|r| r.start == o))
            .count()
    }
}

fn declaration(data: DeclaredKind) -> Declaration {
    let timebase = Ratio::integer(1000).unwrap();
    Declaration::new(
        timebase,
        vec![DeclaredChannel::new("C".into(), data).with_source_name("c".into())],
        vec![SourceHeader::new(
            SourceFormat::Other("test".into()),
            timebase,
        )],
    )
    .with_overview_shift(4)
}

/// Every block's frame offset in `file`'s channel 0.
fn block_offsets(file: &[u8]) -> Vec<u64> {
    Footer::parse_file(file)
        .unwrap()
        .block_refs(0, |at, len| {
            Ok::<_, DecodeError>(file[at as usize..][..len as usize].to_vec())
        })
        .unwrap()
        .iter()
        .map(|b| b.row.offset)
        .collect()
}

/// A selection's edges are counted from the index: across thousands of blocks on two pages, only
/// the blocks holding its ends are decoded, none where an end falls on a block's start, and the
/// count is the edges written there.
#[test]
fn a_selections_edges_are_counted_from_the_index() {
    let options = WriteOptions::default()
        .with_level(1)
        .with_block_bytes(1)
        .with_promise_with_items(true);
    let mut w = Writer::new(declaration(DeclaredKind::digital(false)), options).unwrap();
    let edges: Vec<i64> = (0..10_000).map(|k| 4 * k + k % 3).collect();
    for &t in &edges {
        w.edge(0, t).unwrap();
    }
    let length = 40_100;
    let mut file = w.take_output();
    file.extend(w.finish(length, &[length], Finish::default()).unwrap().tail);
    let blocks = block_offsets(&file);
    assert!(blocks.len() > 4096, "{} blocks", blocks.len());
    let bytes = Counted::new(file);
    let rec = Recording::open(bytes.clone(), Cache::new(64 << 20)).unwrap();
    let cancel = AtomicBool::new(false);
    let truth = |a: i64, b: i64| edges.iter().filter(|&&t| a <= t && t < b).count() as u64;
    // In all, from the header, with no block read.
    assert_eq!(rec.edge_total(0), Some(edges.len() as u64));
    assert_eq!(bytes.frames_read(&blocks), 0);
    for (a, b, decoded) in [
        (5, 39_000, 2),
        (-100, 50_000, 0),
        (17_001, 17_002, 1),
        (0, length, 0),
        (30_000, 20_000, 0),
    ] {
        let start = bytes.frames_read(&blocks);
        assert_eq!(start, 0);
        let n = rec.edge_count(0, a, b, &cancel).unwrap();
        assert_eq!(n, truth(a, b), "{a}..{b}");
        assert!(
            bytes.frames_read(&blocks) <= decoded,
            "{a}..{b}: more than {decoded} blocks decoded"
        );
    }
    // Against the edges read, at every few ticks.
    for a in (0..length).step_by(997) {
        let b = a + 3_001;
        let read = rec.edges(0, a, b, &cancel).unwrap().1.len() as u64;
        assert_eq!(rec.edge_count(0, a, b, &cancel).unwrap(), read, "{a}..{b}");
    }
}

/// A window past the last sample, or between a break's runs, reads no block: no sample outside
/// it reaches into it, by its line or its time. Inside a run, between two samples, both are read,
/// and so is the last sample where its time reaches in.
#[test]
fn a_window_reads_a_neighbour_only_where_it_reaches_in() {
    let options = WriteOptions::default()
        .with_level(1)
        .with_block_bytes(1)
        .with_promise_with_items(true);
    let d = declaration(DeclaredKind::analog(
        "V".into(),
        Ratio::integer(10).unwrap(),
        AnalogCoding::F32,
    ));
    let mut w = Writer::new(d, options).unwrap();
    // Samples at 0, 10, ..., 90, then a break to 1,000, ..., 1,090.
    w.run(0, 0, 0).unwrap();
    for i in 0..10 {
        w.sample(0, i as f32).unwrap();
    }
    w.run(0, 1000, 0).unwrap();
    for i in 0..10 {
        w.sample(0, 10.0 + i as f32).unwrap();
    }
    let mut file = w.take_output();
    file.extend(w.finish(10_000, &[], Finish::default()).unwrap().tail);
    let blocks = block_offsets(&file);
    let bytes = Counted::new(file);
    let rec = Recording::open(bytes.clone(), Cache::new(0)).unwrap();
    let cancel = AtomicBool::new(false);
    let points = |window: Range<i64>| {
        let q = {
            let mut query = Query::new(window, 100);
            query.channels = vec![0];
            query
        };
        bytes.frames_read(&blocks);
        let a = rec.query(&q, &cancel).unwrap();
        let Drawn::Analog {
            samples: Some(s), ..
        } = &a.channels[0]
        else {
            panic!("{:?}", a.channels[0]);
        };
        let ticks: Vec<i64> = s.iter().map(|p| p.tick).collect();
        (ticks, bytes.frames_read(&blocks))
    };
    // A query's samples are `around`'s, the window and a width either side. Past the last
    // sample's time, and inside the break past the first run's last.
    assert_eq!(points(5_000..6_000), (vec![], 0));
    assert_eq!(points(400..600), (vec![], 0));
    assert_eq!(points(101..102), (vec![], 0));
    // The last sample's time, to 1,100, reaches into it.
    assert_eq!(points(1_099..1_100).0, [1_090]);
    // Between two samples of a run: the line joins them.
    assert_eq!(points(44..46).0, [40, 50]);
    // Up to a break: the run's last two, and not the next run's first, which no line joins.
    assert_eq!(points(92..95).0, [80, 90]);
}

/// A live recording's edges are counted from the blocks a writer holds and has written.
#[test]
fn a_live_recordings_edges_are_counted_as_read() {
    let options = WriteOptions::default()
        .with_level(1)
        .with_block_bytes(1)
        .with_promise_with_items(true);
    let mut w = Writer::new(declaration(DeclaredKind::digital(false)), options).unwrap();
    let edges: Vec<i64> = (0..300).map(|k| 4 * k + k % 3).collect();
    for &t in &edges {
        w.edge(0, t).unwrap();
    }
    let snapshot = w.snapshot();
    let file = w.take_output();
    let rec = Recording::live(snapshot, Arc::new(file), Cache::new(1 << 20)).unwrap();
    let cancel = AtomicBool::new(false);
    assert_eq!(rec.edge_total(0), None, "live, the header counts none");
    for (a, b) in [(0, 2000), (5, 600), (601, 602), (900, 1200)] {
        let truth = edges.iter().filter(|&&t| a <= t && t < b).count() as u64;
        let read = rec.edges(0, a, b, &cancel).unwrap().1.len() as u64;
        assert_eq!(
            (rec.edge_count(0, a, b, &cancel).unwrap(), read),
            (truth, truth),
            "{a}..{b}"
        );
    }
}

/// A span's samples are those whose ticks lie in it, as the format crate alone places and values
/// them, over spans of every fixture's channels: in f32 where the channel stores f32 or codes, bit
/// for bit, in f64 for any other. A moved channel's are at its moved ticks.
#[test]
fn a_spans_samples_are_those_the_format_puts_there() {
    let never = AtomicBool::new(false);
    let (mut narrow, mut wide, mut empty) = (0, 0, 0);
    for name in common::FIXTURES {
        // Its channels this version can't read have no samples to place.
        if name == "unavailable.tickwave" {
            continue;
        }
        let file = common::fixture(name);
        let rec = common::open(&file);
        let codings: Vec<_> = (Footer::parse_file(&file).unwrap().header.channels.iter())
            .map(|c| c.coding())
            .collect();
        for (c, truth) in common::oracle(&file).iter().enumerate() {
            let Some(truth) = truth else {
                assert!(
                    rec.samples(c, 0..10, &never).is_err(),
                    "{name}, channel {c}"
                );
                continue;
            };
            let per = i128::try_from(truth.per).unwrap();
            let ticks: Vec<i64> = (truth.samples.iter())
                .map(|s| s.0.div_euclid(per) as i64)
                .collect();
            let moved = rec.moved(&[(c, 5)]).unwrap();
            let (first, last) = (ticks[0], ticks[ticks.len() - 1]);
            let mid = ticks[ticks.len() / 2];
            for span in [
                0..rec.length(),
                first..last,
                first + 1..mid,
                mid..mid + 1,
                mid + 1..mid + 2,
                mid..mid,
                last..last + 10,
                last + 1..rec.length() + 50,
                -50..first,
            ] {
                let at = format!("{name}, channel {c}, {span:?}");
                let from = ticks.partition_point(|&t| t < span.start);
                let to = ticks.partition_point(|&t| t < span.end).max(from);
                let want = truth.samples[from..to].iter().map(|s| s.2);
                empty += usize::from(from == to);
                let (index, got) = rec.samples(c, span.clone(), &never).unwrap();
                assert_eq!(index, from as u64, "{at}");
                match (&got, codings.get(c).copied().flatten()) {
                    (Values::F32(v), Some(AnalogCoding::F32 | AnalogCoding::Codes { .. })) => {
                        narrow += 1;
                        assert!(v.iter().map(|&x| f64::from(x)).eq(want), "{at}");
                    }
                    (Values::F64(v), None | Some(AnalogCoding::Int(_) | AnalogCoding::F64)) => {
                        wide += 1;
                        assert!(v.iter().copied().eq(want), "{at}");
                    }
                    (_, coding) => panic!("{at}: {coding:?} as another kind"),
                }
                let later = moved.samples(c, span.start + 5..span.end + 5, &never);
                assert_eq!(later.unwrap(), (index, got), "{at}: moved");
            }
        }
    }
    assert!(
        narrow > 20 && wide > 50 && empty > 20,
        "{narrow}, {wide}, {empty}"
    );
}

/// A span's buckets are its channel's level's as the format crate decodes it whole, at the coarsest
/// level that fits, from the bucket the span starts in to the one it ends in or the channel's data
/// does; none for a span with no tick in the recording, or a limit finer than the finest level.
#[test]
fn a_spans_buckets_are_its_levels_as_the_format_decodes_it() {
    let never = AtomicBool::new(false);
    let (mut digital, mut analog, mut empty, mut finer) = (0, 0, 0, 0);
    for name in common::FIXTURES {
        let file = common::fixture(name);
        let rec = common::open(&file);
        let footer = Footer::parse_file(&file).unwrap();
        for c in 0..rec.channels().len() {
            if rec.channels()[c].unavailable.is_some() {
                let read = rec.overview(c, 0..10, f64::INFINITY, &never);
                assert!(
                    matches!(read, Err(Error::Unavailable { .. })),
                    "{name}: {c}"
                );
                continue;
            }
            let ends_at = rec.known(c).unwrap().end();
            let levels = common::levels(&file, c);
            let stored = footer.header.channels.get(c).and_then(|ch| ch.coding());
            let product = (c.checked_sub(footer.header.channels.len()))
                .and_then(|d| footer.products[d])
                .map(|p| p.2);
            // A stored number of the level as the channel's value.
            let value = |s: Sample| match product {
                Some(p) => p.value(s),
                None => value_f64(s, stored.unwrap()),
            };
            let moved = rec.moved(&[(c, 7)]).unwrap();
            let length = rec.length();
            for (l, level) in levels.iter().enumerate() {
                let bucket = 1i64 << level.shift;
                let mid = (length / 2) / bucket * bucket;
                for span in [
                    0..length,
                    mid..mid + 1,
                    mid - 1..mid + 1,
                    mid..mid + bucket,
                    mid..mid + bucket + 1,
                    ends_at - 1..length + 5,
                    length..length + 9,
                    0..0,
                    -9..-2,
                    -9..1,
                ] {
                    let at = format!("{name}, channel {c}, 2^{}, {span:?}", level.shift);
                    let from = span
                        .start
                        .max(0)
                        .div_euclid(bucket)
                        .min(level.buckets as i64);
                    let end = span.end.min(ends_at).max(0);
                    let to = (from..level.buckets as i64)
                        .find(|k| k * bucket >= end)
                        .unwrap_or(level.buckets as i64);
                    let kept = from as usize..to as usize;
                    empty += usize::from(kept.is_empty());
                    // At its own width, and at the widest that is still short of the next level's.
                    let next = levels
                        .get(l + 1)
                        .map_or(f64::INFINITY, |n| (1u64 << n.shift) as f64);
                    let most = next * 0.999;
                    let got = rec
                        .overview(c, span.clone(), bucket as f64, &never)
                        .unwrap();
                    let wide = rec.overview(c, span.clone(), most, &never).unwrap();
                    assert_eq!(got, wide, "{at}: up to {most}");
                    let (first, by) = (from * bucket, 7);
                    let later = span.start + by..span.end + by;
                    let later = moved.overview(c, later, bucket as f64, &never).unwrap();
                    match (got.unwrap(), later.unwrap()) {
                        (
                            Overview::Digital {
                                bucket: b,
                                start,
                                density,
                                duty,
                                ..
                            },
                            Overview::Digital {
                                start: s,
                                density: d,
                                duty: u,
                                ..
                            },
                        ) => {
                            digital += 1;
                            assert_eq!((b, start, s), (bucket, first, first + by), "{at}");
                            let want: Vec<_> = kept.map(|k| level.data.digital(k as u64)).collect();
                            let want: Vec<_> = want.iter().map(|b| b.unwrap()).collect();
                            assert!(
                                density.iter().copied().eq(want.iter().map(|b| b.density)),
                                "{at}"
                            );
                            assert!(duty.iter().copied().eq(want.iter().map(|b| b.duty)), "{at}");
                            assert_eq!((d, u), (density, duty), "{at}: moved");
                        }
                        (
                            Overview::Analog {
                                bucket: b,
                                start,
                                min,
                                max,
                                ..
                            },
                            Overview::Analog {
                                start: s,
                                min: lo,
                                max: hi,
                                ..
                            },
                        ) => {
                            analog += 1;
                            assert_eq!((b, start, s), (bucket, first, first + by), "{at}");
                            let all = level.data.analog().unwrap();
                            // A code's place in order turns over through a negative scale, which no
                            // fixture has, and a bucket with no sample holds none of its codes.
                            let want: Vec<(f64, f64)> = kept
                                .map(|k| match all {
                                    AnalogOverview::F32(o) => (o.min[k].into(), o.max[k].into()),
                                    AnalogOverview::F64(o) => (o.min[k], o.max[k]),
                                    AnalogOverview::U64(o) if o.min[k] <= o.max[k] => {
                                        (value(Sample::U64(o.min[k])), value(Sample::U64(o.max[k])))
                                    }
                                    AnalogOverview::I64(o) if o.min[k] <= o.max[k] => {
                                        (value(Sample::I64(o.min[k])), value(Sample::I64(o.max[k])))
                                    }
                                    _ => (f64::INFINITY, f64::NEG_INFINITY),
                                })
                                .collect();
                            assert!(min.iter().copied().eq(want.iter().map(|w| w.0)), "{at}");
                            assert!(max.iter().copied().eq(want.iter().map(|w| w.1)), "{at}");
                            assert_eq!((lo, hi), (min, max), "{at}: moved");
                        }
                        got => panic!("{at}: {got:?}"),
                    }
                }
                finer += usize::from(l > 0);
            }
            let finest = (1u64 << levels[0].shift) as f64;
            let none = rec.overview(c, 0..length, finest * 0.999, &never).unwrap();
            assert_eq!(none, None, "{name}, channel {c}: finer than its finest");
        }
    }
    assert!(
        digital > 200 && analog > 200 && empty > 100 && finer > 10,
        "{digital}, {analog}, {empty}, {finer}"
    );
}

/// A small file claims 2^46 buckets, runs of empty ones a few bytes each: a span that holds more than
/// a read gives is refused, and one that holds fewer, or a coarser level, reads.
#[test]
fn a_span_of_more_buckets_than_a_read_gives_is_refused() {
    let never = AtomicBool::new(false);
    let digital = declaration(DeclaredKind::digital(false));
    let mut w = Writer::new(digital, WriteOptions::default()).unwrap();
    for t in [5, 10, 1 << 40] {
        w.edge(0, t).unwrap();
    }
    let length = 1 << 50;
    let mut file = w.take_output();
    file.extend(w.finish(length, &[length], Finish::default()).unwrap().tail);
    assert!(file.len() < 10_000, "{} bytes", file.len());
    let rec = common::open(&file);
    let most = 1 << 24;
    let level = |span: Range<i64>, at_most: f64| rec.overview(0, span, at_most, &never);
    for span in [0..length, 0..16 * most + 1, length - 16 * most - 1..length] {
        let e = level(span.clone(), 16.0).unwrap_err().to_string();
        assert!(
            e.contains("more than a read holds (16777216)"),
            "{span:?}: {e}"
        );
    }
    let Some(Overview::Digital { density, .. }) = level(0..16 * most, 16.0).unwrap() else {
        panic!("2^24 buckets read")
    };
    assert_eq!((density.len() as i64, density[0] > 0), (most, true));
    let strip = level(0..length, f64::INFINITY).unwrap();
    assert!(matches!(strip, Some(Overview::Digital { density, .. }) if density.len() <= 1024));
}

/// Two files whose blocks lie at the same offsets, over one cache: each reads its own, and what they
/// keep between them goes least recently used first, whichever file's it is.
#[test]
fn two_files_share_a_cache_and_read_their_own_blocks() {
    let never = AtomicBool::new(false);
    let file = |k: i64| {
        let options = WriteOptions::default()
            .with_level(1)
            .with_block_bytes(1)
            .with_promise_with_items(true);
        let mut w = Writer::new(declaration(DeclaredKind::digital(false)), options).unwrap();
        for i in 0..100 {
            w.edge(0, 10 * i + k).unwrap();
        }
        let mut file = w.take_output();
        file.extend(w.finish(1000, &[1000], Finish::default()).unwrap().tail);
        file
    };
    let (a, b) = (file(1), file(4));
    assert_eq!(block_offsets(&a), block_offsets(&b), "the same places");
    let cache = Cache::new(1 << 20);
    let (a, b) = (Counted::new(a), Counted::new(b));
    let first = Recording::open(a.clone(), cache.clone()).unwrap();
    let second = Recording::open(b.clone(), cache.another_file()).unwrap();
    let edges = |k: i64| (0..100).map(|i| 10 * i + k).collect::<Vec<_>>();
    for _ in 0..2 {
        assert_eq!(first.edges(0, 0, 1000, &never).unwrap().1, edges(1));
        assert_eq!(second.edges(0, 0, 1000, &never).unwrap().1, edges(4));
    }
    // Each block read once: the second time both files' come from the cache.
    let blocks = block_offsets(&a.bytes);
    assert_eq!(
        (a.frames_read(&blocks), b.frames_read(&blocks)),
        (blocks.len(), blocks.len())
    );
    // Half the bytes: what the first file read, least recently used, goes and the second's stays.
    let held = cache.bytes();
    cache.resize(held / 2);
    assert!(cache.bytes() <= held / 2 && cache.bytes() > held / 4);
    second.edges(0, 0, 1000, &never).unwrap();
    assert_eq!(b.frames_read(&blocks), 0, "the second's are here");
    first.edges(0, 0, 1000, &never).unwrap();
    assert_eq!(
        a.frames_read(&blocks),
        blocks.len(),
        "the first's are read again"
    );
}

/// Opened with the most it may decode from one frame, a recording refuses a block, an overview
/// block and a strip that decode to more, and reads those that don't.
#[test]
fn a_frame_past_the_most_a_recording_decodes_is_refused() {
    let never = AtomicBool::new(false);
    let file = common::fixture("swd50-cut.tickwave");
    let open = |max: usize| {
        let footer = Footer::parse_file(&file).unwrap();
        let bytes: Arc<dyn Bytes> = Arc::new(file.clone());
        Recording::from_footer(footer, bytes, Cache::new(64 << 20), max)
    };
    let refused = |e: Result<(), Error>, max: usize| {
        let said = e.unwrap_err().to_string();
        let want = format!("more than this reader holds ({max})");
        assert!(said.contains(&want), "{said}");
    };
    // SWCLK: 50,000 samples of 16-bit codes in a block, 172,373 buckets of 2^6 ticks in overview
    // blocks of 4,096, and a strip of 674.
    let asked = |per: i64| Query::new(0..per * 100, 100);
    for (max, block, level, strip) in [
        (1 << 20, true, true, true),
        (99_999, false, true, true),
        (20_000, false, false, true),
        (1_000, false, false, false),
    ] {
        let rec = open(max);
        let draw = |per: i64| {
            let mut q = asked(per);
            q.channels = vec![0];
            rec.query(&q, &never).map(|_| ())
        };
        let samples = rec.each_sample(0, 0, 10, &never, |_, _, _| Ok(()));
        for (read, reads) in [(samples, block), (draw(64), level), (draw(1 << 14), strip)] {
            match reads {
                true => read.unwrap(),
                false => refused(read, max),
            }
        }
    }
}
