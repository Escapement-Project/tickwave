//! A kind's measure taken over an item's span, as an inset takes an annotation's: on a recording
//! of two sources, the measured one ticking half as fast as the axis and starting late, so the
//! span must be placed on the axis, and the figure kept to its source's tick.

#![cfg(feature = "recipe")]

use escapement_tickwave_decode::{Measure, Span, recipe};
use escapement_tickwave_view::cursor::timeline_map;
use escapement_tickwave_view::format::header::{
    Declaration, DeclaredChannel, DeclaredKind, Kept, Shaping, SourceFormat, SourceHeader,
};
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::format::writer::{Finish, WriteOptions, Writer};
use escapement_tickwave_view::{Cache, Recording};
use std::sync::{Arc, atomic::AtomicBool};

/// Where the clock's source's tick 0 lies on the axis.
const ORIGIN: i64 = 1001;
/// Where the clock's source ends, in its ticks.
const END: i64 = 1400;

/// A clock of 20 source ticks, high for 10, rising from 100 to 680; one period of 60; then on
/// again from 740 to 1320. At 1 GS/s on a 2 GS/s axis, a period of 20 ns.
fn rises() -> Vec<i64> {
    let run = |from: i64| (0..30).map(move |k| from + 20 * k);
    run(100).chain(run(740)).collect()
}

/// The clock on a source at 1 GS/s, on a 2 GS/s axis.
fn recording() -> Recording {
    recording_of(2_000_000_000, None)
}

/// The clock on a source at 1 GS/s, stretched by `stretch`, on an axis of `rate` ticks a second.
fn recording_of(rate: u64, stretch: Option<Ratio>) -> Recording {
    // A recording of several sources states each channel's kept span.
    let channel = |name: &str, source: u32, to: i64| {
        DeclaredChannel::new(name.into(), DeclaredKind::digital(false))
            .with_source(source)
            .with_shaping(Shaping::default().with_kept(Some(Kept { from: 0, to })))
    };
    let source = |rate| {
        SourceHeader::new(
            SourceFormat::Other("t".into()),
            Ratio::integer(rate).unwrap(),
        )
    };
    let mut late = source(1_000_000_000);
    late.origin = ORIGIN;
    late.stretch = stretch;
    let length = ORIGIN + 2 * END;
    let d = Declaration::new(
        Ratio::integer(rate).unwrap(),
        vec![channel("clk", 1, END), channel("other", 0, length)],
        vec![source(rate), late],
    )
    .with_overview_shift(6);
    let options = WriteOptions::default().with_block_bytes(64);
    let mut w = Writer::new(d, options).unwrap();
    let mut bytes = w.take_output();
    for r in rises() {
        w.edge(0, r).unwrap();
        w.edge(0, r + 10).unwrap();
    }
    bytes.extend(w.take_output());
    let finish = w.finish(length, &[END, length], Finish::default());
    bytes.extend(&finish.unwrap().tail);
    Recording::open(Arc::new(bytes), Cache::new(1 << 20)).unwrap()
}

#[test]
fn a_measure_reads_the_span_on_the_axis_to_the_sources_tick() {
    let rec = recording();
    let map = timeline_map(&rec, 0).unwrap();
    assert_eq!(map.axis(0), Some(ORIGIN));
    let never = AtomicBool::new(false);
    let read = |what, start, end| {
        let r = recipe::reading(&rec, 0, &map, Span { start, end }, what, &never).unwrap();
        r.map(|r| format!("{} {}", r.value, r.note).replace('\u{a0}', " "))
    };
    let text = |s: &str| Some(s.to_owned());
    // Rises 740 to 1140: 20 periods, 800 axis ticks. Each end of a run is late by less than a
    // source tick, two axis ticks: 50 MHz × 2 / 800 is 125 kHz, so the last digit is 100 kHz's.
    assert_eq!(
        read(Measure::Rate, 735, 1145),
        text("50.0 MHz mean of 20 periods")
    );
    // Both runs: the period of 60 is fenced out, leaving 58 in two runs over 2,320 axis ticks.
    // 50 MHz × 2 × 2 / 2,320 is 86 kHz: the last digit is 10 kHz's.
    assert_eq!(
        read(Measure::Rate, 95, 1325),
        text("50.00 MHz mean of 58 of 59 periods")
    );
    // The mean of 20 periods is uncertain by 2 / 20 of an axis tick, 0.05 ns.
    assert_eq!(
        read(Measure::Period, 735, 1145),
        text("20.00 ns mean of 20 periods")
    );
    // Rise 740 to rise 1140, the fall after it outside: 800 axis ticks, to the source's 1 ns.
    assert_eq!(
        read(Measure::Duration, 735, 1145),
        text("400 ns first edge to last")
    );
    assert_eq!(read(Measure::Duration, 735, 745), None, "one edge");
    assert_eq!(
        read(Measure::Rate, 735, 755),
        text("– no full period"),
        "a rise and a fall"
    );
}

/// Shortened by half, two of the source's ticks share each of the axis's: an edge at an item's last
/// tick, or just before its first, shares the axis tick its end or its start maps to.
#[test]
fn on_a_shortened_source_a_measure_keeps_its_items_edges_and_no_others() {
    let rec = recording_of(1_000_000_000, Ratio::new(1, 2));
    let map = timeline_map(&rec, 0).unwrap();
    let never = AtomicBool::new(false);
    let rises = &rises()[..30];
    for (i, &first) in rises.iter().enumerate() {
        for (j, &last) in rises.iter().enumerate().skip(i + 1) {
            // From the rise, and from the tick after it, where the level is high.
            for (start, periods) in [(first, j - i), (first + 1, j - i - 1)] {
                let end = last + 1;
                assert_eq!(map.axis(last), map.axis(end), "the case");
                let read = |what| {
                    let r = recipe::reading(&rec, 0, &map, Span { start, end }, what, &never);
                    r.unwrap()
                };
                let note = match periods {
                    0 => "no full period".into(),
                    1 => "one period".into(),
                    n => format!("mean of {n} periods"),
                };
                let at = format!("[{start}, {end})");
                assert_eq!(read(Measure::Period).map(|r| r.note), Some(note), "{at}");
                // The first edge from `start` to the rise at `last`, each source tick half a ns.
                let from = if start == first { first } else { first + 10 };
                let want = format!("{}.0\u{a0}ns", (last - from) / 2);
                assert_eq!(read(Measure::Duration).map(|r| r.value), Some(want), "{at}");
            }
        }
    }
}

#[test]
fn a_measure_counts_no_period_across_a_gap() {
    // web/fixtures/middle-gap.tickwave's A: a 10 µs clock from 400 µs, unknown from 600 to 700 µs
    // and high after: rises at 580 and 590 µs, then falls at 705 and rises at 710 and 720 µs. Two
    // periods in two runs, 20 µs, so to the ns. Joined, 705, 715 and 725 µs would rise and a
    // 115 µs period would span the gap: a mean of 4 periods.
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../web/fixtures/middle-gap.tickwave"
    );
    let bytes = std::fs::read(path).unwrap();
    let rec = Recording::open(Arc::new(bytes), Cache::new(1 << 20)).unwrap();
    let map = timeline_map(&rec, 0).unwrap();
    let span = Span {
        start: 580_000,
        end: 730_000,
    };
    let never = AtomicBool::new(false);
    let r = recipe::reading(&rec, 0, &map, span, Measure::Period, &never).unwrap();
    let r = r.map(|r| format!("{} {}", r.value, r.note).replace('\u{a0}', " "));
    assert_eq!(r.as_deref(), Some("10.000 µs mean of 2 periods"));
}
