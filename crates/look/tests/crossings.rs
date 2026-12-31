//! The digital channel that two levels give of an analog one, against a loop over every sample.

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_format::encode::{Options, encode};
use escapement_tickwave_format::header::Derived;
use escapement_tickwave_format::model::{
    self, Analog, Break, ChannelData, Grid as Places, Kept, Ratio, Samples, Shaping, Source,
    SourceFormat,
};
use escapement_tickwave_format::samples::Values;
use escapement_tickwave_look::thresholds::Thresholds;
use escapement_tickwave_look::{Crossing, Crossings, Edge, Tails};
use escapement_tickwave_view::columns::{Grid, State};
use escapement_tickwave_view::runs::place_after;
use escapement_tickwave_view::{Cache, Overview, Recording};
use fastrand::Rng;

static NEVER: AtomicBool = AtomicBool::new(false);

/// A channel of samples in volts, over `end` of its source's ticks.
fn channel(
    name: &str,
    period: Ratio,
    breaks: Vec<Break>,
    samples: Vec<f32>,
    end: i64,
) -> model::Channel {
    model::Channel {
        name: name.into(),
        source_name: name.into(),
        source: 0,
        data: ChannelData::Analog(Analog {
            unit: "V".into(),
            first: 0,
            phase: None,
            period,
            count: samples.len() as u64,
            breaks,
            lost_before: 0,
            lost_after: 0,
            significant: None,
            samples: Samples::F32(Box::new(samples.into_iter())),
        }),
        shaping: Shaping::default().with_kept(Some(Kept { from: 0, to: end })),
    }
}

/// V as `samples` have it, W all 0.25 V, X of another source, so that the recording has ticks of its own,
/// and D, V less W.
fn recording(period: Ratio, breaks: &[Break], samples: &[f32], shift: Option<u8>) -> Recording {
    let grid = Places::new(period, None).unwrap();
    let end = grid.sample_tick(0, breaks, samples.len() as u64 - 1) + 3;
    let one = |name, samples| channel(name, period, breaks.to_vec(), samples, end);
    let rate = |hz| Ratio::integer(hz).unwrap();
    let mut other = channel("X", Ratio::ONE, vec![], vec![0.0], 1);
    other.source = 1;
    let recording = model::Recording {
        timebase: rate(3_000_000),
        length: (end * 3 / 4).max(1),
        channels: vec![
            one("V", samples.to_vec()),
            one("W", vec![0.25; samples.len()]),
            other,
        ],
        derived: vec![Derived::subtract("D", "V", "V", "W")],
        sources: [4_000_000, 3_000_000]
            .map(|hz| Source::new(SourceFormat::Vcd, rate(hz)))
            .into(),
    };
    let mut options = Options::default();
    (options.level, options.overview_shift) = (1, shift);
    let file = encode(recording, &options).unwrap();
    Recording::open(Arc::new(file), Cache::new(1 << 24)).unwrap()
}

/// What a loop over the samples says: the level at each tick, and the edges.
struct Told {
    level: Vec<Option<bool>>,
    edges: Vec<Edge>,
    /// Each tick with a sample that reaches a level.
    reached: Vec<i64>,
    /// Whether each tick is in a sample's time: a pause within a tick of the source's can leave one out.
    held: Vec<bool>,
}

impl Told {
    /// The first tick from `tick` on with a sample that reaches a level.
    fn first(&self, tick: i64) -> Option<i64> {
        let first = self.reached.partition_point(|&t| t < tick);
        self.reached.get(first).copied()
    }
}

fn told(rec: &Recording, c: usize, at: Thresholds) -> Told {
    let runs = rec.runs(c).unwrap();
    let end = rec.known(c).unwrap().end();
    let values: Vec<f64> = match rec.samples(c, i64::MIN..i64::MAX, &NEVER).unwrap().1 {
        Values::F32(v) => v.iter().map(|&x| f64::from(x)).collect(),
        Values::F64(v) => v.to_vec(),
        other => panic!("{other:?}"),
    };
    let mut out = Told {
        level: vec![None; end as usize],
        edges: Vec::new(),
        reached: Vec::new(),
        held: vec![false; end as usize],
    };
    // The level, the last one known with where it stopped being, and the tick it became known in.
    let (mut level, mut last, mut known) = (None, None, None);
    let (mut ended, mut left) = ((0, 0), (0, 0));
    for (i, &x) in (0..).zip(&values) {
        let tick = runs.source_tick(i);
        let pause = runs.breaks.iter().find(|b| b.index == i);
        if pause.is_some() && level.take().is_some() {
            left = ended;
        }
        let next = if x >= at.high {
            Some(true)
        } else if x <= at.low {
            Some(false)
        } else {
            None
        };
        if let Some(high) = next {
            out.reached.push(runs.tick(i));
            // A pause within a tick leaves no time between.
            if level.is_none() && last.is_some() && tick <= left.0 {
                out.level[left.1.min(runs.tick(i)) as usize..runs.tick(i) as usize].fill(last);
            } else if level.is_none() {
                last = None;
            }
            if last.is_none() {
                known = Some(tick);
            } else if last != next && known != Some(tick) {
                let (tick, value) = (runs.tick(i), x);
                out.edges.push(Edge { tick, value, high });
            }
            (level, last) = (next, next);
        }
        let run = runs.grid.run_of(runs.first, runs.breaks, i);
        let next_run = runs.breaks.iter().find(|b| b.index == i + 1);
        let place = runs.grid.place(run, i + 1);
        let place = next_run.map_or(place, |b| place.min(runs.grid.start(*b)));
        let start = next_run.map_or(end, |b| runs.at(runs.grid.start(*b)));
        let until = place_after(&runs, i).min(start).min(end);
        ended = (runs.grid.floor(place).max(tick + 1), until);
        for t in runs.tick(i)..until {
            (out.level[t as usize], out.held[t as usize]) = (level, true);
        }
    }
    out
}

/// A wave that rests at two values for as long as it does, goes over them, stops between them, and has
/// noise, quick pulses and samples that aren't numbers.
fn wave(rng: &mut Rng, count: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(count);
    let slow = [3, 30, 300, 3000][rng.usize(..4)];
    while out.len() < count {
        let long = rng.usize(1..=slow);
        let kind = rng.u8(..8);
        let rest = [-1.0, 0.0, 0.25, 1.0, 1.0][rng.usize(..5)];
        out.extend((0..long).map(|i| match kind {
            0 => rng.f32() * 3.0 - 1.5,
            1 => f32::NAN,
            2 => [-1.0, 1.0][i % 2],
            3 => (i as f32 / 40.0).sin(),
            _ => rest,
        }));
    }
    out.truncate(count);
    out
}

/// Breaks in the samples, each after what was lost or a pause of any length: none, or many buckets.
fn breaks(rng: &mut Rng, period: Ratio, count: u64, some: usize) -> Vec<Break> {
    let grid = Places::new(period, None).unwrap();
    let mut at: Vec<u64> = (0..some).map(|_| rng.u64(1..count)).collect();
    at.sort_unstable();
    at.dedup();
    let mut run = grid.first_run(0, 0);
    let mut out = Vec::new();
    for index in at {
        let lost = [0, 0, rng.u64(1..50)][rng.usize(..3)];
        let from = grid.place(run, index + lost);
        let more = [0, rng.i128(0..20), rng.i128(0..9000)][rng.usize(..3)];
        let (tick, phase) = grid.split(from + more);
        run = Break::new(index, tick, lost);
        run.phase = phase;
        out.push(run);
    }
    out
}

/// What `each` gives of `span`, as the loop has it.
fn check_each(of: &Crossings, want: &Told, span: Range<i64>) {
    let mut level = vec![None; want.level.len()];
    let (mut from, mut now) = (span.start.max(0), None);
    let mut edges = Vec::new();
    let mut last = i64::MIN;
    let mut to = |tick: i64, next| {
        level[from as usize..tick as usize].fill(now);
        (from, now) = (tick, next);
    };
    of.each(&span, &mut |c| {
        let (tick, next) = match c {
            Crossing::Edge(e) => {
                edges.push(e);
                (e.tick, Some(e.high))
            }
            Crossing::Known { tick, high } => (tick, Some(high)),
            Crossing::Unknown { tick } => (tick, None),
        };
        assert!(last <= tick, "{last} before {tick}");
        last = tick;
        to(tick, next);
        Ok(())
    })
    .unwrap();
    let within = want.edges.iter().filter(|e| span.contains(&e.tick));
    let within: Vec<Edge> = within.copied().collect();
    let span = span.start.max(0)..span.end.min(want.level.len() as i64);
    if span.is_empty() {
        return assert_eq!(edges, within, "{span:?}");
    }
    to(span.end, None);
    let mut ticks = span.start as usize..span.end as usize;
    // A pause in one tick of the source's leaves the level known only by the sample after it.
    let held = ticks.clone().rfind(|&t| want.held[t]);
    let unlike =
        ticks.find(|&t| level[t] != want.level[t] && (level[t].is_some() || Some(t) < held));
    assert_eq!(
        unlike,
        None,
        "{span:?}: {:?}",
        unlike.map(|t| (level[t], want.level[t]))
    );
    let unlike = edges.iter().zip(&within).find(|(a, b)| a != b);
    assert_eq!(unlike, None, "{span:?}");
    assert_eq!(edges.len(), within.len(), "{span:?}");
}

/// The edges of stretches of `all` samples, side by side, against the loop's.
fn check_count(rng: &mut Rng, of: &Crossings, want: &Told, all: u64) {
    let cuts = (0..9).map(|_| rng.u64(0..all));
    let mut cuts: Vec<u64> = cuts.chain([0, all - 1, all]).collect();
    cuts.sort_unstable();
    let parts = cuts.windows(2).map(|p| of.count(p[0]..p[1]).unwrap());
    assert_eq!(parts.sum::<u64>(), want.edges.len() as u64, "{cuts:?}");
}

/// The ticks at which `level` is what `is` says.
fn any(level: &[Option<bool>], ticks: &Range<i64>, is: Option<bool>) -> bool {
    let from = ticks.start.clamp(0, level.len() as i64) as usize;
    let to = ticks.end.clamp(from as i64, level.len() as i64) as usize;
    level[from..to].contains(&is)
}

/// A trace over `grid`, held to what each of its columns says. Whether it was drawn from buckets.
fn check_trace(rec: &Recording, c: usize, of: &Crossings, want: &Told, grid: &Grid) -> bool {
    let got = of.trace(grid).unwrap();
    let start = |k: usize| grid.x0 + k as f64 * grid.per;
    let data = 0..want.level.len() as i64;
    let within = |ticks: Range<i64>| {
        let edges = want.edges.iter();
        edges.filter(move |e| ticks.contains(&e.tick))
    };
    let ticks = |k: usize| start(k).ceil() as i64..start(k + 1).ceil() as i64;
    let all = ticks(0).start.max(0)..ticks(grid.count).start.min(data.end);
    let before = (all.start - 1).max(0) as usize;
    let before = want.level[before].filter(|_| all.start > 0 && want.held[before]);
    assert_eq!(got.before, before, "before {all:?}");

    let bucket = match rec.overview(c, all.clone(), grid.per, &NEVER).unwrap() {
        Some(Overview::Analog { bucket, .. }) => bucket,
        _ => 0,
    };
    let cols = &got.columns;
    let samples = rec.index_at(c, all.end).unwrap() - rec.index_at(c, all.start).unwrap();
    let from_buckets = bucket > 0 && samples > grid.count as u64;
    let runs = rec.runs(c).unwrap();
    let starts = runs.breaks.iter().map(|b| runs.at(runs.grid.start(*b)));
    let starts: Vec<i64> = starts.collect();

    let mut listed = vec![false; data.end as usize];
    let mut last = i64::MIN;
    for r in &got.unknown {
        assert!(last < r.start && r.start < r.end, "{:?}", got.unknown);
        last = r.end;
        listed[r.start as usize..r.end as usize].fill(true);
        for t in r.start as usize..r.end as usize {
            assert!(
                want.level[t].is_none() || from_buckets && !want.held[t],
                "{t} in {r:?}"
            );
        }
    }
    // What isn't listed of the time it isn't known is short.
    let mut short = 0;
    for t in all.clone() {
        let left_out = want.level[t as usize].is_none() && !listed[t as usize];
        short = if left_out { short + 1 } else { 0 };
        let at_most = if from_buckets {
            2.0 * grid.per + 2.0 * bucket as f64
        } else {
            0.0
        };
        assert!(f64::from(short) <= at_most, "{t} isn't listed");
    }

    for k in 0..grid.count {
        let within_column = ticks(k).start.max(all.start)..ticks(k).end.min(all.end);
        let state = cols.state[k];
        let has = |r: &Range<i64>, high| any(&want.level, r, Some(high));
        if !from_buckets {
            // Exact: its edges, and the time at each level.
            let edges: Vec<&Edge> = within(within_column.clone()).collect();
            assert_eq!(cols.edges[k], edges.len() as f64, "{k}");
            let (mut known, mut high) = (0.0, 0.0);
            let (mut levels, mut t) = (Vec::new(), start(k).floor() as i64);
            while (t as f64) < start(k + 1) {
                let part = (t as f64 + 1.0).min(start(k + 1)) - (t as f64).max(start(k));
                if all.contains(&t)
                    && let Some(level) = want.level[t as usize]
                {
                    known += part;
                    high += if level { part } else { 0.0 };
                    levels.push(level);
                }
                t += 1;
            }
            assert!(
                (cols.known[k] - known).abs() < 1e-6,
                "{k}: {known} in {:?}",
                cols.known
            );
            assert!(
                (cols.high[k] - high).abs() < 1e-6,
                "{k}: {high} in {:?}",
                cols.high
            );
            levels.dedup();
            let lasts = |tick, high| any(&want.level, &(tick..tick + 1), Some(high));
            let says = match (&edges[..], &levels[..]) {
                ([], []) => State::None,
                ([], [true]) => State::High,
                ([], [false]) => State::Low,
                // Of a level that lasts no tick there's only the edge.
                ([e], _) if !lasts(e.tick - 1, !e.high) || !lasts(e.tick, e.high) => state,
                ([e], [.., last]) if *last == e.high && levels.len() <= 2 => match e.high {
                    true => State::Rise,
                    false => State::Fall,
                },
                _ => State::Busy,
            };
            assert_eq!(state, says, "{k}: {edges:?} {levels:?}");
            if matches!(state, State::Rise | State::Fall) {
                assert_eq!(cols.at[k], (edges[0].tick as f64 - start(k)) / grid.per);
            }
            continue;
        }
        // The buckets that lie in it, at least in part.
        let wide = bucket as f64;
        let near = (start(k) / wide).floor() as i64 * bucket - 1
            ..(start(k + 1) / wide).ceil() as i64 * bucket;
        assert!(
            cols.edges[k] <= within(near.clone()).count() as f64 + 1e-9,
            "{k}"
        );
        match state {
            // Two samples can share a tick, whose level is then the second's.
            State::Busy => assert!(
                has(&near, true) && has(&near, false) || within(near.clone()).next().is_some(),
                "{k} {near:?}"
            ),
            State::None => {
                assert!(
                    !has(&within_column, true) && !has(&within_column, false),
                    "{k}"
                );
            }
            State::Low | State::High => {
                let high = state == State::High;
                let mut rest = within_column.clone();
                let first = (start(k) / wide).floor() as i64 * bucket;
                let about = first - bucket..first + bucket;
                if starts.iter().any(|t| about.contains(t))
                    || k > 0 && cols.state[k - 1] == State::Busy
                {
                    rest.start = want.first(rest.start).map_or(rest.end, |t| t.min(rest.end));
                    // Its first sample to reach a level is in its first bucket, or it says the level.
                    if rest.start >= first + bucket {
                        rest = within_column.clone();
                    }
                }
                // One may reach it for less than a tick.
                let reached = want.first(near.start).is_some_and(|t| t < near.end);
                assert!(has(&near, high) || reached, "{k} {near:?} {state:?}");
                assert!(!has(&rest, !high), "{k} {rest:?} {state:?}");
                assert!(within(rest.start + 1..rest.end).next().is_none(), "{k}");
                assert_eq!(cols.edges[k], 0.0, "{k}");
            }
            State::Rise | State::Fall => panic!("{k}: {state:?} from buckets"),
        }
    }
    from_buckets
}

fn thresholds(rng: &mut Rng) -> Thresholds {
    let (a, b) = match rng.u8(..4) {
        0 => (0.5, 0.5),
        1 => (1.0, 0.25),
        _ => (rng.f64() * 2.4 - 1.2, rng.f64() * 2.4 - 1.2),
    };
    Thresholds {
        low: a.min(b),
        high: a.max(b),
    }
}

#[test]
fn a_trace_says_what_a_loop_over_the_samples_does() {
    let mut rng = Rng::with_seed(0x7ace);
    let mut drawn = [0u32; 2];
    for case in 0..150 {
        let count = rng.usize(1..4000);
        let (num, den) = [(1, 1), (7, 1), (5, 2), (10, 3), (13, 5)][rng.usize(..5)];
        let period = Ratio::new(num, den).unwrap();
        let some = [0, 0, 1, 5, 60][rng.usize(..5)] * usize::from(count > 1);
        let breaks = breaks(&mut rng, period, count as u64, some);
        let shift = rng.u8(1..7);
        let rec = recording(period, &breaks, &wave(&mut rng, count), Some(shift));
        let tails = Tails::default();
        for c in [0, 3, 0, 3] {
            let at = thresholds(&mut rng);
            let want = told(&rec, c, at);
            let of = Crossings::new(&rec, c, at, &tails, &NEVER).unwrap();
            let end = want.level.len() as i64;
            let say = |span: &dyn std::fmt::Debug| {
                eprintln!("case {case}, channel {c}, {at:?}, {period:?}, shift {shift}, {span:?}");
            };
            check_each(&of, &want, i64::MIN..i64::MAX);
            check_count(&mut rng, &of, &want, count as u64);
            let runs = rec.runs(c).unwrap();
            for _ in 0..8 {
                let from = match rng.choice(&breaks) {
                    Some(b) if rng.bool() => runs.at(runs.grid.start(*b)),
                    _ => rng.i64(-20..end),
                };
                let span = from..from + rng.i64(1..=end);
                say(&span);
                check_each(&of, &want, span);
                let per = [0.1, 1.0, 2.5, 7.0 / 3.0, 16.0, 33.3, 64.0, 250.0][rng.usize(..8)];
                let x0 = rng.i64(-20..end) as f64;
                let grid = Grid {
                    x0,
                    per,
                    count: rng.usize(1..100),
                };
                say(&grid);
                drawn[usize::from(check_trace(&rec, c, &of, &want, &grid))] += 1;
            }
        }
    }
    assert!(drawn.iter().all(|&n| n > 500), "{drawn:?}");
}

/// A long channel with few breaks and more samples than are read whole, most of them quiet.
fn long(rng: &mut Rng) -> (Ratio, Vec<Break>, Vec<f32>) {
    let count = rng.usize(150_000..400_000);
    let mut samples = Vec::with_capacity(count);
    while samples.len() < count {
        let quiet = rng.usize(1..60_000);
        let rest = [-1.0, 0.1, 1.0][rng.usize(..3)];
        samples.extend((0..quiet).map(|_| rest + rng.f32() * 0.1));
        let busy = rng.usize(1..3000);
        samples.extend(wave(rng, busy));
    }
    samples.truncate(count);
    let some = [0, 3, 40][rng.usize(..3)];
    let breaks = breaks(rng, Ratio::ONE, count as u64, some);
    (Ratio::ONE, breaks, samples)
}

#[test]
fn a_long_channel_has_the_edges_a_loop_over_its_samples_finds() {
    let mut rng = Rng::with_seed(0x10_49);
    for case in 0..12 {
        let (period, breaks, samples) = long(&mut rng);
        let rec = recording(period, &breaks, &samples, None);
        let (c, tails) = ([0, 3][case % 2], Tails::default());
        let at = thresholds(&mut rng);
        eprintln!(
            "case {case}, {at:?}, {} samples, {} breaks",
            samples.len(),
            breaks.len()
        );
        let want = told(&rec, c, at);
        let of = Crossings::new(&rec, c, at, &tails, &NEVER).unwrap();
        check_each(&of, &want, i64::MIN..i64::MAX);

        let end = want.level.len() as i64 + 1;
        check_count(&mut rng, &of, &want, samples.len() as u64);
        for _ in 0..200 {
            let (tick, within) = (rng.i64(0..end), [3, 300, 100_000][rng.usize(..3)]);
            let away = |e: &Edge| e.tick.abs_diff(tick);
            let near = want.edges.iter().filter(|e| away(e) <= within as u64);
            let near = near.min_by_key(|e| away(e)).copied();
            assert_eq!(of.nearest(tick, within).unwrap(), near, "{tick}, {within}");
        }
        for _ in 0..20 {
            let grid = Grid {
                x0: rng.i64(-20..end) as f64,
                per: [48.0, 64.0, 77.7, 500.0, 3000.0][rng.usize(..5)],
                count: rng.usize(1..2000),
            };
            check_trace(&rec, c, &of, &want, &grid);
        }
    }
}
