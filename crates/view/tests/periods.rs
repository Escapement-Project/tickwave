//! A span's period figures (readouts `period_stats`, `PeriodCounter`): from a count of each
//! distinct period, the figures every period sorted gives, median and fences and all, up to
//! `DISTINCT_AT_MOST` distinct periods; past them a few numbers, with no median. No period spans
//! a gap. The drawn cases are web/test/periods.test.ts's, drawn as it draws them; its fixed cases
//! are testdata/view/periods.json's, read in tables.rs.

use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_view::readouts::{
    DISTINCT_AT_MOST, Measure, PeriodStats, SourceEdges, measure_reading, period_stats,
};

/// The drawn cases' edges and gap ends, and the draw after them, as web/test/periods.test.ts
/// counts its own.
const EDGES: usize = 130_103;
const GAPS: usize = 2_295;
const NEXT: f64 = 0.6011476516723633;

/// web/test/periods.test.ts's generator, in the same doubles.
fn rng(seed: u32) -> impl FnMut() -> f64 {
    let mut s = f64::from(seed);
    move || {
        s = (s * 1_103_515_245.0 + 12_345.0) % 2_147_483_648.0;
        s / 2_147_483_648.0
    }
}

/// `periods` periods' edges, low before the first: a rising edge `between(k)` ticks after the one
/// before, each high for a tick. `between` is called once past the last period, as the web's
/// `clock` calls it, so a generator draws as many numbers.
fn clock(periods: usize, mut between: impl FnMut(usize) -> i64) -> Vec<i64> {
    let mut ticks = Vec::with_capacity(2 * periods + 2);
    let mut t = 100;
    for k in 0..=periods {
        ticks.extend([t, t + 1]);
        t += between(k);
    }
    ticks
}

/// Edges of a source whose ticks are the axis's.
fn on_axis(level: bool, ticks: &[i64], gap_ends: &[(i64, bool)]) -> SourceEdges {
    SourceEdges::new(level, ticks.to_vec(), gap_ends.to_vec(), Ratio::ONE)
}

/// The figures with every period kept and sorted, whatever their count: the oracle the counter
/// is held to below `DISTINCT_AT_MOST` distinct periods, as web/test/sorted-periods.ts is the
/// web's. A period runs from a rising edge to the next with no gap end between them; a gap end
/// sets the level, and the period after it starts a run. `PeriodStats` is built only in the view
/// core, so its fields are written over one period's.
fn sorted_stats(level: bool, ticks: &[i64], gap_ends: &[(i64, bool)]) -> Option<PeriodStats> {
    // Each period, whether a gap came since the period before, and where it starts.
    let mut periods: Vec<(i64, bool, i64)> = Vec::new();
    let (mut high, mut rose, mut gapped) = (level, None, false);
    let mut ends = gap_ends.iter().peekable();
    for &t in ticks {
        while let Some(&&(at, after)) = ends.peek()
            && at <= t
        {
            (high, rose, gapped) = (after, None, true);
            ends.next();
        }
        if !high {
            if let Some(r) = rose {
                periods.push((t - r, gapped, r));
                gapped = false;
            }
            rose = Some(t);
        }
        high = !high;
    }
    let count = periods.len();
    if count == 0 {
        return None;
    }
    let mut sorted: Vec<i64> = periods.iter().map(|p| p.0).collect();
    sorted.sort_unstable();
    // Tukey's fences: Q1 = p[⌊(n − 1)/4⌋], Q3 = p[⌈3(n − 1)/4⌉], IQR at least one tick.
    let q1 = sorted[(count - 1) / 4];
    let q3 = sorted[(3 * (count - 1)).div_ceil(4)];
    let iqr = (q3 - q1).max(1);
    let (lo, hi) = (q1 as f64 - 1.5 * iqr as f64, q3 as f64 + 1.5 * iqr as f64);
    let mut s = period_stats(&on_axis(false, &[0, 1, 2], &[])).expect("one period");
    (s.used, s.runs, s.source_span) = (0, 0, 0);
    let mut in_run = false;
    for &(p, after_gap, _) in &periods {
        in_run &= !after_gap;
        if p as f64 >= lo && p as f64 <= hi {
            s.used += 1;
            s.source_span += p;
            if !in_run {
                s.runs += 1;
            }
            in_run = true;
        } else {
            in_run = false;
        }
    }
    s.count = count as u64;
    s.source_median = Some(sorted[(count - 1) >> 1]);
    (s.source_min, s.source_max) = (sorted[0], sorted[count - 1]);
    let first = |long: i64| periods.iter().find(|p| p.0 == long).expect("it occurs").2;
    (s.source_min_at, s.source_max_at) = (first(s.source_min), first(s.source_max));
    Some(s)
}

#[test]
fn the_generator_draws_as_the_webs() {
    // The web's first three draws and its 100,000th, as node prints them.
    let mut r = rng(5);
    let draws: Vec<f64> = (0..100_000).map(|_| r()).collect();
    assert_eq!(
        [draws[0], draws[1], draws[2], draws[99_999]],
        [
            0.5693273963406682,
            0.2580902576446533,
            0.8968584537506104,
            0.8354779481887817
        ]
    );
}

#[test]
fn a_spans_figures_from_its_count_of_each_distinct_period_are_the_sorted_periods_figures() {
    let mut r = rng(5);
    let (mut edges, mut gaps) = (0, 0);
    for i in 0..300 {
        let n = (r() * 400.0).floor() as usize;
        // Mostly a clock with jitter, now and then a pause.
        let ticks = clock(n, |_| {
            if r() < 0.05 {
                500 + (r() * 5000.0).floor() as i64
            } else {
                20 + (r() * 4.0).floor() as i64
            }
        });
        // Now and then a gap's end a tick after a fall, its level either.
        let mut ends = Vec::new();
        for k in 0..n {
            if r() < 0.03 {
                ends.push((ticks[2 * k + 1] + 1, r() >= 0.5));
            }
        }
        let level = r() >= 0.5;
        let cut = &ticks[(r() * 3.0).floor() as usize..];
        let (got, want) = (
            period_stats(&on_axis(level, cut, &ends)),
            sorted_stats(level, cut, &ends),
        );
        assert_eq!(got, want, "case {i}");
        edges += cut.len();
        gaps += ends.len();
    }
    // The web's cases, drawn alike: their edges, gap ends and the draw after them, as its test
    // counts them.
    assert_eq!((edges, gaps, r()), (EDGES, GAPS, NEXT));
    // Counts merged batch after batch: a clock of few periods, and one of many distinct ones.
    let few: fn(usize) -> i64 = |k| match k % 100_000 {
        7 => 9_000,
        _ => 20 + (k % 3) as i64,
    };
    let many: fn(usize) -> i64 = |k| 20 + ((k * 7919) % 300_001) as i64;
    for between in [few, many] {
        let ticks = clock(1_000_000, between);
        let want = sorted_stats(false, &ticks, &[]);
        assert_eq!(period_stats(&on_axis(false, &ticks, &[])), want);
        assert_eq!(want.map(|s| s.count), Some(1_000_000));
    }
}

#[test]
fn past_the_distinct_periods_a_readout_counts_period_stats_has_no_median_and_a_reading_says_so() {
    // Period k is 20 + k ticks, so n periods are n distinct ones.
    let distinct = |n: usize| clock(n, |k| 20 + k as i64);
    // At the count, all counted: the sorted figures.
    let ticks = distinct(DISTINCT_AT_MOST);
    let want = sorted_stats(false, &ticks, &[]);
    assert_eq!(period_stats(&on_axis(false, &ticks, &[])), want);
    assert!(want.is_some_and(|s| s.source_median.is_some()));
    // One past it: the count, least, most and every period's sum, one run, and no median.
    let n = DISTINCT_AT_MOST as i64 + 1;
    let ticks = distinct(n as usize);
    let edges = on_axis(false, &ticks, &[]);
    let s = period_stats(&edges).unwrap();
    let sum = 20 * n + n * (n - 1) / 2;
    assert_eq!(
        (
            (s.count, s.source_median, s.source_min, s.source_max),
            (s.used, s.runs, s.source_span)
        ),
        ((n as u64, None, 20, 20 + n - 1), (n as u64, 1, sum))
    );
    let ns = Ratio::integer(1_000_000_000).unwrap();
    let reading = measure_reading(Measure::Period, &edges, ns).unwrap();
    assert_eq!(
        reading.note,
        "mean of 2,097,153 periods: no median, and pauses not set aside, past 2,097,152 distinct \
         periods"
    );
}
