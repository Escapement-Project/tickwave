//! A render's read of one channel over a window (`Recording::render_columns`): every edge or
//! sample where the window holds at most 64 × k × columns of them, else the coarsest overview
//! level with at least k buckets a column; every edge or sample, read a block at a time, for
//! `Oversample::Exact`.

use std::cell::{Cell, RefCell};
use std::num::NonZeroU32;
use std::ops::Range;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_bench::{digital_declaration, digital_file_with};
use escapement_tickwave_format::header::{
    AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::overview::ChannelOverview;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
use escapement_tickwave_view::columns::{
    self, AnalogColumns, DigitalColumns, DigitalOverview, Edges, Grid, Samples,
};
use escapement_tickwave_view::{Drawn, Error, Oversample, Recording};

mod common;
use common::{levels, open};

/// D's finest overview level: 16 ticks, about one edge a bucket. Its levels are 2^4, 2^8 and the
/// strip at 2^12.
const SHIFT: u8 = 4;
/// Small blocks, so a window holds many and a read of every edge goes a block at a time.
const BLOCK_BYTES: usize = 4096;
const EDGES: usize = 80_000;

static NEVER: AtomicBool = AtomicBool::new(false);

fn by(k: u32) -> Oversample {
    Oversample::By(NonZeroU32::new(k).unwrap())
}

/// splitmix64's next output from `state`.
fn next(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// D's edges: each 1 to 24 ticks after the one before, from a fixed seed, so no bucket's share
/// high is one its duty holds exactly.
fn edges() -> Vec<i64> {
    let mut state = 7;
    let mut t = 0;
    (0..EDGES)
        .map(|_| {
            t += 1 + (next(&mut state) % 24) as i64;
            t
        })
        .collect()
}

fn digital_file() -> (Vec<u8>, Vec<i64>) {
    let e = edges();
    let end = e.last().unwrap() + 10;
    let d = digital_declaration(&["D"], 1_000_000_000, "test", SHIFT);
    let options = WriteOptions::default().with_block_bytes(BLOCK_BYTES);
    (
        digital_file_with(d, std::slice::from_ref(&e), end, options),
        e,
    )
}

fn grid(window: &Range<i64>, columns: u32) -> Grid {
    Grid {
        x0: window.start as f64,
        per: (window.end - window.start) as f64 / f64::from(columns),
        count: columns as usize,
    }
}

fn render(rec: &Recording, window: Range<i64>, columns: u32, over: Oversample) -> Drawn {
    rec.render_columns(0, window, columns, over, &NEVER, &|_, _| {})
        .unwrap()
}

fn digital(d: &Drawn) -> &DigitalColumns {
    match d {
        Drawn::Digital { columns, .. } => columns,
        other => panic!("not digital: {other:?}"),
    }
}

fn analog(d: &Drawn) -> &escapement_tickwave_view::AnalogColumns {
    match d {
        Drawn::Analog { columns, .. } => columns,
        other => panic!("not analog: {other:?}"),
    }
}

/// The columns from every edge of the window, read in one go.
fn from_edges(rec: &Recording, window: &Range<i64>, columns: u32) -> DigitalColumns {
    let (level, ticks) = rec.edges(0, window.start, window.end, &NEVER).unwrap();
    let e = Edges {
        level,
        ticks: &ticks,
    };
    let g = grid(window, columns);
    columns::digital_from_edges(&g, &e, window.start as f64, window.end as f64)
}

/// The columns from the file's overview level of `shift`, decoded by the format crate.
fn from_level(file: &[u8], window: &Range<i64>, columns: u32, shift: u8) -> DigitalColumns {
    let level = levels(file, 0)
        .into_iter()
        .find(|l| l.shift == shift)
        .unwrap();
    let ChannelOverview::Digital { density, duty } = &level.data else {
        panic!("not digital")
    };
    // Two duties a byte, the even bucket's in the low bits.
    let duty: Vec<u8> = (0..density.len())
        .map(|k| duty[k / 2] >> (4 * (k % 2)) & 15)
        .collect();
    let ov = DigitalOverview {
        bucket: 1 << shift,
        start: 0,
        density,
        duty: &duty,
    };
    let g = grid(window, columns);
    columns::digital_from_overview(&g, &ov, window.start as f64, window.end as f64)
}

/// Whether two columns' lists agree: their states and edge counts exactly, their times to a
/// millionth of a tick, which a column cut at a block's end sums in two parts.
fn alike(a: &DigitalColumns, b: &DigitalColumns) -> bool {
    let close = |x: &[f64], y: &[f64]| x.iter().zip(y).all(|(p, q)| (p - q).abs() <= 1e-6);
    a.state == b.state
        && a.edges == b.edges
        && close(&a.high, &b.high)
        && close(&a.known, &b.known)
        && close(&a.at, &b.at)
}

#[test]
fn exact_takes_every_edge_a_block_at_a_time() {
    let (file, _) = digital_file();
    let rec = open(&file);
    let len = rec.length();
    for (window, columns) in [(0..len, 37), (12_345..543_210, 101), (100_000..100_400, 7)] {
        let blocks = rec.block_ranges(0, window.start, window.end).unwrap().len();
        let got = render(&rec, window.clone(), columns, Oversample::Exact);
        let want = from_edges(&rec, &window, columns);
        assert!(
            alike(digital(&got), &want),
            "{window:?} over {columns} columns, {blocks} blocks: {:?}\nagainst {:?}",
            digital(&got).high,
            want.high
        );
    }
    // The whole window spans many blocks, so the read went a block at a time.
    assert!(rec.block_ranges(0, 0, len).unwrap().len() > 10);
}

#[test]
fn a_coarse_read_differs_from_every_edge() {
    // The row the test above must disagree with: the same window from an overview level.
    let (file, _) = digital_file();
    let rec = open(&file);
    let window = 0..rec.length();
    let got = render(&rec, window.clone(), 37, by(1));
    assert!(!alike(digital(&got), &from_edges(&rec, &window, 37)));
}

#[test]
fn a_window_reads_every_edge_up_to_64_k_a_column() {
    let (file, e) = digital_file();
    let rec = open(&file);
    // (k, columns): the budget is 64 × k × columns edges.
    for (k, columns) in [(1u32, 1u32), (2, 1), (1, 2), (3, 2)] {
        let budget = 64 * k as usize * columns as usize;
        let start = 1_000;
        let first = e.partition_point(|&t| t < start);
        for (edges, exact) in [(budget, true), (budget + 1, false)] {
            let window = start..e[first + edges - 1] + 1;
            assert_eq!(
                rec.edge_count(0, window.start, window.end, &NEVER).unwrap(),
                edges as u64
            );
            let got = render(&rec, window.clone(), columns, by(k));
            let want = from_edges(&rec, &window, columns);
            assert_eq!(
                alike(digital(&got), &want),
                exact,
                "k {k}, {columns} columns, {edges} edges: {:?} against {:?}",
                digital(&got).edges,
                want.edges
            );
        }
    }
}

#[test]
fn oversampling_reads_the_coarsest_level_with_k_buckets_a_column() {
    let (file, _) = digital_file();
    let rec = open(&file);
    let window = 0..rec.length();
    let per = (window.end - window.start) as f64 / 10.0;
    // Each k past the budget, and the level it reads: the coarsest with at least k buckets a
    // column. The finest, 2^4, holds about one edge a bucket, so any k asking for it is within
    // the budget; a burst reaches it below.
    for (k, shift) in [(1u32, 12u8), (24, 12), (25, 8), (64, 8), (124, 8)] {
        assert!(per / f64::from(1u32 << shift) >= f64::from(k));
        assert!(shift == 12 || per / f64::from(1u32 << (shift + 4)) < f64::from(k));
        assert!(rec.edge_count(0, 0, window.end, &NEVER).unwrap() > 64 * 10 * u64::from(k));
        let got = render(&rec, window.clone(), 10, by(k));
        for other in [4u8, 8, 12] {
            let want = from_level(&file, &window, 10, other);
            assert_eq!(
                alike(digital(&got), &want),
                other == shift,
                "k {k}: against level 2^{other}"
            );
        }
    }
}

/// An edge every 1,000 ticks over 10 M ticks, and a burst of 50,000 a tick apart from tick
/// 5,000,000: far denser than the channel's finest level, 2^10, was cut for.
fn burst_file() -> Vec<u8> {
    let mut e: Vec<i64> = (1..10_000)
        .map(|k| k * 1_000)
        .filter(|&t| !(5_000_000..5_051_000).contains(&t))
        .collect();
    e.extend(5_000_000..5_050_000);
    e.sort_unstable();
    let d = digital_declaration(&["D"], 1_000_000_000, "test", 10);
    let options = WriteOptions::default().with_block_bytes(BLOCK_BYTES);
    digital_file_with(d, &[e], 10_000_010, options)
}

#[test]
fn a_burst_with_no_level_that_fine_reads_the_finest() {
    let file = burst_file();
    let rec = open(&file);
    // One column at k = 64 asks for buckets of 781 ticks, finer than any level; its 50,000 edges
    // are past the budget of 4,096.
    let window = 5_000_000..5_050_000;
    let got = render(&rec, window.clone(), 1, by(64));
    assert!(alike(digital(&got), &from_level(&file, &window, 1, 10)));
    assert!(!alike(digital(&got), &from_edges(&rec, &window, 1)));
}

#[test]
fn a_cancelled_render_stops() {
    let (file, _) = digital_file();
    let rec = open(&file);
    let cancel = AtomicBool::new(true);
    for over in [Oversample::Exact, by(1)] {
        let got = rec.render_columns(0, 0..rec.length(), 37, over, &cancel, &|_, _| {});
        assert!(matches!(got, Err(Error::Cancelled)), "{over:?}: {got:?}");
    }
    // One column of V over its strip, which the footer holds: nothing past the footer is read.
    let rec = open(&analog_file());
    let got = rec.render_columns(0, 0..rec.length(), 1, by(1), &cancel, &|_, _| {});
    assert!(matches!(got, Err(Error::Cancelled)), "{got:?}");
    // Cancelled once the first block is read, the read stops before the next: edges and samples.
    for file in [digital_file().0, analog_file()] {
        let rec = open(&file);
        let cancel = AtomicBool::new(false);
        let calls = Cell::new(0);
        let stop = |_, _| {
            calls.set(calls.get() + 1);
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        };
        let got = rec.render_columns(0, 0..rec.length(), 37, Oversample::Exact, &cancel, &stop);
        assert!(matches!(got, Err(Error::Cancelled)), "{got:?}");
        assert_eq!(calls.get(), 1);
    }
}

#[test]
fn progress_counts_the_edges_read() {
    let (file, _) = digital_file();
    let rec = open(&file);
    let calls = RefCell::new(Vec::new());
    let window = 0..rec.length();
    rec.render_columns(
        0,
        window.clone(),
        37,
        Oversample::Exact,
        &NEVER,
        &|done, total| calls.borrow_mut().push((done, total)),
    )
    .unwrap();
    let calls = calls.into_inner();
    assert!(calls.len() > 10, "a call a block: {}", calls.len());
    assert!(calls.windows(2).all(|w| w[0].0 < w[1].0));
    assert_eq!(calls.last(), Some(&(EDGES as u64, EDGES as u64)));
    // An overview read reads no edge.
    let called = RefCell::new(0);
    rec.render_columns(0, window, 37, by(1), &NEVER, &|_, _| {
        *called.borrow_mut() += 1
    })
    .unwrap();
    assert_eq!(called.into_inner(), 0);
}

const SAMPLES: u64 = 100_000;

/// V: f32 samples every 3 ticks, a wandering value with spikes, in small blocks; finest level
/// 2^4, its strip 2^12.
fn analog_file() -> Vec<u8> {
    let timebase = Ratio::integer(1_000_000).unwrap();
    let d = Declaration::new(
        timebase,
        vec![
            DeclaredChannel::new(
                "V".into(),
                DeclaredKind::analog("V".into(), Ratio::integer(3).unwrap(), AnalogCoding::F32),
            )
            .with_source_name("v".into()),
        ],
        vec![SourceHeader::new(
            SourceFormat::Other("test".into()),
            timebase,
        )],
    )
    .with_overview_shift(SHIFT);
    let options = WriteOptions::default()
        .with_block_bytes(BLOCK_BYTES)
        .with_promise_with_items(true);
    let mut w = Writer::new(d, options).unwrap();
    let mut out = w.take_output();
    w.run(0, 0, 0).unwrap();
    let (mut state, mut v) = (11u64, 0f32);
    for i in 0..SAMPLES {
        v += (next(&mut state) % 1001) as f32 / 1000.0 - 0.5;
        // A spike every 4,096 samples, where a read in chunks of a power of two at least as
        // large starts a chunk: a sample a chunk's end leaves out shows in the envelope.
        let spike = if i % 4096 == 0 { 1000.0 } else { 0.0 };
        w.sample(0, v + spike).unwrap();
        out.extend(w.take_output());
    }
    let len = 3 * SAMPLES as i64;
    out.extend(w.finish(len, &[], Finish::default()).unwrap().tail);
    out
}

/// V's columns from every sample, read in one go.
fn from_samples(rec: &Recording, window: &Range<i64>, columns: u32) -> AnalogColumns {
    let mut values = Vec::new();
    rec.each_sample(0, 0, SAMPLES, &NEVER, |_, v, _| {
        values.push(v);
        Ok(())
    })
    .unwrap();
    let s = Samples {
        first: 0,
        values: &values,
        runs: None,
    };
    let runs = rec.runs(0).unwrap();
    let g = grid(window, columns);
    columns::analog_from_samples(&g, &s, &runs, window.start as f64, window.end as f64)
}

#[test]
fn exact_takes_every_sample_a_chunk_at_a_time() {
    let rec = open(&analog_file());
    assert!(rec.block_ranges(0, 0, rec.length()).unwrap().len() > 10);
    for (window, columns) in [(0..rec.length(), 53), (1_234..250_001, 97)] {
        let calls = Cell::new(0);
        let got = rec
            .render_columns(
                0,
                window.clone(),
                columns,
                Oversample::Exact,
                &NEVER,
                &|_, _| calls.set(calls.get() + 1),
            )
            .unwrap();
        assert!(calls.get() > 1, "{window:?}: read in one chunk");
        let want = from_samples(&rec, &window, columns);
        assert_eq!(
            (&analog(&got).min, &analog(&got).max),
            (&want.min, &want.max),
            "{window:?}"
        );
    }
    // The row it must disagree with: an overview level's envelope, wider.
    let window = 0..rec.length();
    let got = render(&rec, window.clone(), 53, by(1));
    assert_ne!(analog(&got).max, from_samples(&rec, &window, 53).max);
}

#[test]
fn a_window_reads_every_sample_up_to_64_k_a_column() {
    let rec = open(&analog_file());
    // 64 × 2 × 3 samples, 3 ticks apart, from tick 3,000.
    let budget = 64 * 2 * 3;
    for (samples, exact) in [(budget, true), (budget + 1, false)] {
        let window = 3_000..3_000 + 3 * samples;
        let got = render(&rec, window.clone(), 3, by(2));
        let want = from_samples(&rec, &window, 3);
        let same = analog(&got).min == want.min && analog(&got).max == want.max;
        assert_eq!(same, exact, "{samples} samples");
    }
}

#[test]
fn a_short_window_gives_its_samples() {
    // 100 samples over 200 columns: the line through them draws, and the fit is theirs.
    let rec = open(&analog_file());
    let window = 3_000..3_300;
    let Drawn::Analog { samples, fit, .. } = render(&rec, window.clone(), 200, by(64)) else {
        panic!("not analog")
    };
    let samples = samples.expect("single samples");
    let inside: Vec<_> = (samples.iter())
        .filter(|p| window.contains(&p.tick))
        .collect();
    assert_eq!(inside.len(), 100);
    let lo = inside.iter().map(|p| p.value).fold(f64::INFINITY, f64::min);
    let hi = inside
        .iter()
        .map(|p| p.value)
        .fold(f64::NEG_INFINITY, f64::max);
    assert_eq!(fit, Some((lo, hi)));
}
