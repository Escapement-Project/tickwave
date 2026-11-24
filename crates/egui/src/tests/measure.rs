//! Phase 3b's B7 measurements of a decode view over a real recording: ignored tests that print
//! timings and sizes, each reading `TICKWAVE_DECODE_REC` (the recording without a record),
//! `TICKWAVE_RECORD_REC` (its copy with one) and `TICKWAVE_DECODE_RECIPE` as `record.rs`'s timing
//! tests do. Run each alone, in release, pinned to a core:
//!
//!     TICKWAVE_DECODE_REC=REC TICKWAVE_RECORD_REC=DECODED TICKWAVE_DECODE_RECIPE=RECIPE \
//!         taskset -c 0 cargo test --release -p escapement-tickwave-egui --features decode \
//!         --lib tests::measure::NAME -- --ignored --nocapture --exact

use super::record::{MS, Timed, View, cpu_cap, derives, opening_with, pace, peak_rss, whole};
use crate::Window;
use crate::decode::{Asked, DecodeOptions, Phase, Record, Running};
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_decode::{HostOptions, Keeping, Setting, Span, Tick};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_view::{Bytes, Cache, Recording};
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn bound(bytes: &Arc<dyn Bytes>, recipe: &Recipe) -> Running {
    let open = opening_with(Arc::clone(bytes), None);
    Running::bind(&*open, &registry(), recipe, &DecodeOptions::default()).unwrap()
}

fn ask(r: &mut Running, window: &Range<i64>, t: &Timed) {
    let asked = Asked {
        window: window.clone(),
        width: 1920.0,
        per_second: t.per_us * 1e6,
    };
    r.ask(&asked).unwrap();
}

/// Whether each chain `r` derives has its window drawn exact, or was left drawn as counts.
fn settled(r: &Running, window: &Range<i64>) -> bool {
    (0..r.lanes.len()).filter(|&k| derives(r, k)).all(|k| {
        let c = &r.chains[k];
        let exact = (c.drawn.as_ref()).is_some_and(|c| {
            !c.provisional && c.axis.start <= window.start && window.end <= c.axis.end
        });
        exact || (c.pending.is_none() && r.skipped[k].as_ref() == Some(window))
    })
}

/// Steps `r`'s host on this thread, as its worker does, until `window` is settled; the steps.
fn settle(r: &mut Running, window: &Range<i64>) -> u64 {
    let mut steps = 0;
    loop {
        let ran = r.host.step().unwrap();
        r.after_step_for_tests();
        steps += 1;
        if settled(r, window) || !ran {
            return steps;
        }
    }
}

/// Runs `r`'s forward passes to their ends.
fn pass_to_end(r: &mut Running) -> u64 {
    let mut steps = 0;
    while r.host.step().unwrap() {
        r.after_step_for_tests();
        steps += 1;
    }
    r.after_step_for_tests();
    steps
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

/// p50, p10 and p90 of `v`.
fn spread(v: &mut [f64]) -> String {
    if v.is_empty() {
        return "none".into();
    }
    v.sort_by(f64::total_cmp);
    let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
    format!(
        "p50 {:.2} (p10 {:.2}, p90 {:.2})",
        at(0.5),
        at(0.1),
        at(0.9)
    )
}

/// The span on wire lane `root`'s timeline a window asked over `window` derives, as `ask` widens
/// it by its width either side.
fn span_of(r: &Running, root: usize, window: &Range<i64>) -> Span {
    let w = window.end.saturating_sub(window.start).max(1);
    let map = r.lanes[root].map;
    Span {
        start: map.first_at(window.start.saturating_sub(w)),
        end: map.first_at(window.end.saturating_add(w)),
    }
}

/// From asking a window of 400 µs 10%, 50% and 90% into the recording with its record to that
/// window settled, each chain's from the record's latest checkpoint before it: the host stepped on
/// this thread, a fresh view each run (`TICKWAVE_REPS`, 11 where unset), its binding untimed. With
/// each chain's distance from its checkpoint to the window it derives.
#[test]
#[ignore = "prints wall-clock latencies"]
fn derive_at_points() {
    let t = Timed::open();
    cpu_cap();
    let reps: usize = std::env::var("TICKWAVE_REPS").map_or(11, |r| r.parse().unwrap());
    let recipe = Recipe::parse(&t.recipe).unwrap();
    let at: Vec<f64> = std::env::var("TICKWAVE_AT").map_or(vec![0.1, 0.5, 0.9], |a| {
        a.split(',').map(|q| q.parse().unwrap()).collect()
    });
    for q in at {
        let s = (t.length as f64 * q) as i64;
        let window = s..s + t.us(400.0);
        let (mut took, mut steps) = (vec![], vec![]);
        let mut chains = String::new();
        for rep in 0..reps {
            let mut r = bound(&t.with, &recipe);
            let t0 = Instant::now();
            ask(&mut r, &window, &t);
            let n = settle(&mut r, &window);
            took.push(ms(t0.elapsed()));
            steps.push(n as f64);
            if rep == 0 {
                for root in (0..r.lanes.len()).filter(|&k| derives(&r, k)) {
                    let span = span_of(&r, root, &window);
                    let past = (r.chains[root].drawn.as_ref())
                        .and_then(|c| r.host.window_run(c.id, r.lanes[root].id))
                        .map(|w| (w.consumed() - span.end) as f64 / t.per_us / 1e3);
                    let what = match (&r.record, r.skipped[root].is_some()) {
                        (_, true) => "counts".to_owned(),
                        (Record::Read { reading, .. }, false) => {
                            match reading.latest_at(r.lanes[root].id, span.start) {
                                Some(at) => format!(
                                    "{:.0} µs after its checkpoint",
                                    (span.start - at.entry.consumed) as f64 / t.per_us
                                ),
                                None => "from the start".into(),
                            }
                        }
                        _ => "no record".into(),
                    };
                    let past = past.map_or(String::new(), |p| {
                        format!(", run {p:.1} ms past the window's end")
                    });
                    chains += &format!("; {}: {what}{past}", r.lanes[root].name);
                }
            }
        }
        println!(
            "{:>2.0}%: {} ms, steps {}{chains}",
            q * 100.0,
            spread(&mut took),
            spread(&mut steps)
        );
    }
}

/// What deriving a window from the record's checkpoint costs, part by part, at `TICKWAVE_POINTS`
/// windows of 400 µs from 5% to 95% in (20 where unset), for each chain the record gives: the
/// checkpoint's frame read from the file, the frame decompressed and every checkpoint in it
/// decoded, the one checkpoint decoded again and restored, the window chain started from it, and
/// the chain run to settled, with the distance replayed. Then, the forward pass run to its end,
/// the same windows from the checkpoints it kept in memory.
#[test]
#[ignore = "prints wall-clock latencies"]
fn derive_parts() {
    let t = Timed::open();
    cpu_cap();
    let n: usize = std::env::var("TICKWAVE_POINTS").map_or(20, |r| r.parse().unwrap());
    let recipe = Recipe::parse(&t.recipe).unwrap();
    let file = Recording::open(Arc::clone(&t.with), Cache::new(64 << 20)).unwrap();
    let windows: Vec<Range<i64>> = (0..n)
        .map(|i| {
            let q = 0.05 + 0.9 * i as f64 / (n.max(2) - 1) as f64;
            let s = (t.length as f64 * q) as i64;
            s..s + t.us(400.0)
        })
        .collect();
    let mut r = bound(&t.with, &recipe);
    let Record::Read { place, reading, .. } = std::mem::replace(&mut r.record, Record::None) else {
        panic!("no record read")
    };
    let roots: Vec<usize> = (0..r.lanes.len())
        .filter(|&k| r.lanes[k].reads.is_none() && reading.checkpoints(r.lanes[k].id).is_ok())
        .collect();
    for &root in &roots {
        let id = r.lanes[root].id;
        let mut parts: [Vec<f64>; 8] = Default::default();
        let mut in_frame = vec![];
        for window in &windows {
            let span = span_of(&r, root, window);
            let Some(at) = reading.latest_at(id, span.start) else {
                continue;
            };
            let (offset, len) = reading.opened.frame_at(at.frame).unwrap();
            let t0 = Instant::now();
            let frame = file.stored(place.offset + offset, len as usize).unwrap();
            let t1 = Instant::now();
            let cps = reading.opened.checkpoints(at.frame, &frame).unwrap();
            let t2 = Instant::now();
            let cut = reading.checkpoint(&r.host, id, at, &frame).unwrap();
            let t3 = Instant::now();
            let d = r.host.derive_from(id, span, &cut).unwrap();
            let t4 = Instant::now();
            let mut steps = 0u64;
            while !r.host.window_settled(d.window) {
                r.host.step().unwrap();
                steps += 1;
            }
            let t5 = Instant::now();
            let past = (r.host.window_run(d.window, id)).map_or(0, |w| w.consumed() - span.end);
            r.host.retire(d.window);
            in_frame.push(cps.len() as f64);
            parts[7].push(past as f64 / t.per_us / 1e3);
            for (k, v) in [t1 - t0, t2 - t1, t3 - t2, t4 - t3, t5 - t4]
                .into_iter()
                .enumerate()
            {
                parts[k].push(ms(v));
            }
            parts[5].push((span.start - at.entry.consumed) as f64 / t.per_us / 1e3);
            parts[6].push(steps as f64);
        }
        println!("{} from the record:", r.lanes[root].name);
        let names = [
            "frame read (ms)",
            "frame decoded, every checkpoint (ms)",
            "its checkpoint decoded again and restored (ms)",
            "window chain started (ms)",
            "run to settled (ms)",
            "replayed (ms of the recording)",
            "steps",
            "run past the window's end (ms of the recording)",
        ];
        for (name, v) in names.iter().zip(parts.iter_mut()) {
            println!("  {name:48} {}", spread(v));
        }
        println!(
            "  {:48} {}",
            "checkpoints in its frame",
            spread(&mut in_frame)
        );
    }
    if std::env::var("TICKWAVE_RECORD_ONLY").is_ok() {
        return;
    }
    let mut p = bound(&t.without, &recipe);
    let t0 = Instant::now();
    pass_to_end(&mut p);
    println!("forward pass to its end: {:.0} ms", ms(t0.elapsed()));
    for &root in &roots {
        let id = p.lanes[root].id;
        let mut parts: [Vec<f64>; 5] = Default::default();
        for window in &windows {
            let span = span_of(&p, root, window);
            let t0 = Instant::now();
            let d = p.host.derive(id, span).unwrap();
            let t1 = Instant::now();
            let mut steps = 0u64;
            while !p.host.window_settled(d.window) {
                p.host.step().unwrap();
                steps += 1;
            }
            let t2 = Instant::now();
            let past = (p.host.window_run(d.window, id)).map_or(0, |w| w.consumed() - span.end);
            p.host.retire(d.window);
            parts[4].push(past as f64 / t.per_us / 1e3);
            parts[0].push(ms(t1 - t0));
            parts[1].push(ms(t2 - t1));
            let from = d.restored.unwrap_or(Tick::MIN).max(0);
            parts[2].push((span.start - from) as f64 / t.per_us / 1e3);
            parts[3].push(steps as f64);
        }
        let kept = p.host.kept(id).unwrap();
        println!(
            "{} from the pass's checkpoints in memory ({} kept, {} bytes):",
            p.lanes[root].name, kept.count, kept.bytes
        );
        let names = [
            "restored and started (ms)",
            "run to settled (ms)",
            "replayed (ms of the recording)",
            "steps",
            "run past the window's end (ms of the recording)",
        ];
        for (name, v) in names.iter().zip(parts.iter_mut()) {
            println!("  {name:48} {}", spread(v));
        }
    }
}

/// Which chains a view asks to derive at `open_to_drawn`'s zooms, and which it leaves drawn as
/// counts: with the record; without it, at open, before its pass has run; and without it, once its
/// pass has finished.
#[test]
#[ignore = "prints what a view derives"]
fn derives_where_the_pass_counts() {
    let t = Timed::open();
    let recipe = Recipe::parse(&t.recipe).unwrap();
    let at = |q: f64| {
        let s = (t.length as f64 * q) as i64;
        s..s + t.us(400.0)
    };
    let zooms = [
        ("whole", 0..t.length),
        ("1/4", at(0.25)),
        ("1/2", at(0.5)),
        ("3/4", at(0.75)),
    ];
    let said = |r: &mut Running, label: &str| {
        for (name, window) in &zooms {
            ask(r, window, &t);
            let what: Vec<String> = (0..r.lanes.len())
                .filter(|&k| r.lanes[k].reads.is_none())
                .map(|k| {
                    let w = if !derives(r, k) {
                        "given by the record"
                    } else if r.skipped[k].as_ref() == Some(window) {
                        "counts"
                    } else {
                        "derives"
                    };
                    format!("{}: {w}", r.lanes[k].name)
                })
                .collect();
            println!("{label:22} {name:5} {}", what.join(", "));
        }
    };
    said(&mut bound(&t.with, &recipe), "record");
    let mut p = bound(&t.without, &recipe);
    said(&mut bound(&t.without, &recipe), "pass, at open");
    pass_to_end(&mut p);
    said(&mut p, "pass, finished");
}

/// The resident set and the decode's parts, lane by lane, once a window of 400 µs four fifths in
/// is drawn whole, with the record where `TICKWAVE_FROM_RECORD` is 1, else from the pass: each
/// lane's overview and its levels, its tally and estimate, its summaries and its forward store; each
/// chain's checkpoints kept in memory; and each window chain's stores.
#[test]
#[ignore = "prints a view's memory, part by part"]
fn memory_parts() {
    let t = Timed::open();
    let record = std::env::var("TICKWAVE_FROM_RECORD").is_ok_and(|v| v == "1");
    let s = t.length / 5 * 4;
    let window = s..s + t.us(400.0);
    let mut h = t.view(record, window.clone());
    let start = Instant::now();
    let mut next = Instant::now();
    while !whole(h.state(), true) {
        h.step();
        assert!(start.elapsed() < Duration::from_secs(1800), "drawn");
        pace(&mut next);
    }
    let g = h.state().decode.lock();
    let Phase::Running(r) = &g.phase else {
        panic!("running")
    };
    print_parts(r);
    println!("{}", resident());
}

/// The resident set now and its peak.
fn resident() -> String {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let get = |k: &str| {
        (status.lines())
            .find_map(|l| l.strip_prefix(k))
            .map_or("?".into(), |v| v.trim().to_owned())
    };
    format!("resident {}, peak {}", get("VmRSS:"), get("VmHWM:"))
}

fn print_parts(r: &Running) {
    print!("{}", parts(r));
}

/// What each lane of `r` holds, part by part, and the stores of the windows deriving cited items.
fn parts(r: &Running) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    let mut total = 0usize;
    for (k, l) in r.lanes.iter().enumerate() {
        let (overview, levels) = (l.overview.as_ref()).map_or((0, vec![]), |o| o.heap());
        let (tally, tally_levels) = l.tally.heap();
        let estimate = l.estimate.as_ref().map_or(0, |e| e.heap().0);
        let summaries = l.summaries.as_ref().map_or(0, |s| s.bytes());
        let store = r.host.store(l.id).bytes();
        let kept = (l.reads.is_none())
            .then(|| r.host.kept(l.id))
            .flatten()
            .map_or(0, |k| k.bytes);
        let windows: usize = (r.chains.iter())
            .flat_map(|c| [&c.drawn, &c.pending])
            .flatten()
            .filter_map(|c| r.host.window_run(c.id, l.id))
            .map(|run| run.store().bytes())
            .sum();
        let densities: usize = (r.chains.iter())
            .flat_map(|c| [&c.drawn, &c.pending])
            .flatten()
            .filter_map(|c| c.densities.get(k).and_then(Option::as_ref))
            .map(|d| d.heap().0)
            .sum();
        total += overview + tally + estimate + summaries + store + kept + windows + densities;
        let _ = writeln!(
            out,
            "{:14} overview {overview} B, tally {tally} B, estimate {estimate} B, summaries \
             {summaries} B, forward store {store} B, kept checkpoints {kept} B, window stores \
             {windows} B, window densities {densities} B",
            l.name
        );
        let ladder = |levels: &[(u8, usize, usize)]| -> String {
            (levels.iter())
                .map(|(s, b, f)| format!("2^{s}: {b} buckets, {f} filled"))
                .collect::<Vec<_>>()
                .join("; ")
        };
        let marks = |d: Option<&crate::track::Density>| {
            d.map(|d| d.marks())
                .filter(|&(b, _)| b > 0)
                .map(|(b, m)| format!("{m} of {b}"))
        };
        let window_marks: Vec<String> = (r.chains.iter())
            .flat_map(|c| [&c.drawn, &c.pending])
            .flatten()
            .filter_map(|c| marks(c.densities.get(k).and_then(Option::as_ref)))
            .collect();
        let _ = writeln!(
            out,
            "               buckets marking a condition: overview {}, tally {}, windows [{}]",
            marks(l.overview.as_ref()).unwrap_or("none".into()),
            marks(Some(&l.tally)).unwrap_or("none".into()),
            window_marks.join(", ")
        );
        if !levels.is_empty() {
            let _ = writeln!(out, "               overview levels: {}", ladder(&levels));
        }
        if !tally_levels.is_empty() {
            let _ = writeln!(
                out,
                "               tally levels: {}",
                ladder(&tally_levels)
            );
        }
    }
    let cited: usize = (r.cites.iter())
        .filter_map(|c| c.deriving_window())
        .flat_map(|w| {
            r.lanes
                .iter()
                .filter_map(move |l| r.host.window_run(w, l.id))
        })
        .map(|run| run.store().bytes())
        .sum();
    let (mut opened, mut copies, mut entries) = (0usize, 0usize, 0usize);
    if let Record::Read { reading, .. } = &r.record {
        use escapement_tickwave_view::format::decode_record as rec;
        let size = |d: &rec::Density| -> usize {
            (d.counts.iter())
                .map(|c| c.buckets.capacity() * size_of::<(u64, u64)>() + size_of::<rec::Count>())
                .sum()
        };
        for d in reading.opened.density.iter().flatten() {
            opened += size(d);
            entries += d.counts.iter().map(|c| c.buckets.len()).sum::<usize>();
        }
        // A reading that hands out the opened record's own densities holds no copy.
        let opened_holds = |d: &rec::Density| {
            reading
                .opened
                .density
                .iter()
                .flatten()
                .any(|o| std::ptr::eq(o, d))
        };
        copies = (r.lanes.iter())
            .filter_map(|l| reading.density(l.id).ok())
            .filter(|d| !opened_holds(d))
            .map(size)
            .sum();
    }
    let _ = writeln!(
        out,
        "cited windows' stores: {cited} B; the record's densities as opened {opened} B ({entries} \
         buckets), the reading's copies {copies} B; decode parts in all: {} B",
        total + cited + opened + copies
    );
    out
}

/// Frames while jumping to windows of 400 µs spread from a tenth to nine tenths in, each frame's
/// start on the system clock and its length, and whether a chain's drawn window changed in it:
/// what a `perf record -k monotonic` of the process lines its samples up with. With the
/// record, then from the pass once it has finished. `TICKWAVE_PANS` jumps, 30 where unset.
#[test]
#[ignore = "prints each frame's time"]
fn jump_frames() {
    let t = Timed::open();
    cpu_cap();
    let n: usize = std::env::var("TICKWAVE_PANS").map_or(30, |r| r.parse().unwrap());
    let w = t.us(400.0);
    println!(
        "thread {}",
        std::fs::read_link("/proc/thread-self").map_or("?".into(), |p| p.display().to_string())
    );
    for record in [true, false] {
        let first = (t.length / 10)..(t.length / 10 + w);
        let mut h = t.view(record, first.clone());
        let mut next = Instant::now();
        let start = Instant::now();
        while !(whole(h.state(), true) && super::record::finished(&h.state().decode)) {
            h.step();
            assert!(start.elapsed() < Duration::from_secs(900), "decoded");
            pace(&mut next);
        }
        let from = if record { "record" } else { "pass" };
        let drawn_ids = |v: &View| -> Vec<Option<escapement_tickwave_decode::WindowId>> {
            let g = v.decode.lock();
            match &g.phase {
                Phase::Running(r) => r
                    .chains
                    .iter()
                    .map(|c| c.drawn.as_ref().map(|c| c.id))
                    .collect(),
                _ => vec![],
            }
        };
        let pans = std::env::var("TICKWAVE_PAN").is_ok();
        for k in 0..n as i64 {
            // Pans as `pan_to_drawn` makes them, two windows on from a tenth in, where asked.
            let s = match pans {
                true => first.start + 2 * (k + 1) * w,
                false => t.length / 10 + k * (t.length * 8 / 10) / n as i64,
            };
            h.state_mut().state.window = Window::At(s..s + w);
            let t0 = Instant::now();
            loop {
                let before = drawn_ids(h.state());
                let wall = monotonic_ns();
                let lock = Instant::now();
                drop(h.state().decode.lock());
                let lock = lock.elapsed();
                let f = Instant::now();
                h.step();
                let took = f.elapsed();
                let swapped = drawn_ids(h.state()) != before;
                let drawn = whole(h.state(), true);
                println!(
                    "frame {from} jump {k} at {wall} took {:.3} ms, lock wait before {:.3} ms{}{}",
                    ms(took),
                    ms(lock),
                    if swapped { ", swapped" } else { "" },
                    if drawn { ", drawn" } else { "" }
                );
                if drawn {
                    break;
                }
                assert!(t0.elapsed() < Duration::from_secs(900), "jumped");
                pace(&mut next);
            }
        }
    }
}

/// Each checkpoint frame of the record read from the file cold, its pages dropped from the page
/// cache first (`dd iflag=nocache`), and again warm: what a view's derive reads under the decode
/// lock, which the frame that asked holds.
#[test]
#[ignore = "prints wall-clock latencies"]
fn frame_reads() {
    let path = std::env::var("TICKWAVE_RECORD_REC").unwrap();
    let t = Timed::open();
    let recipe = Recipe::parse(&t.recipe).unwrap();
    let r = bound(&t.with, &recipe);
    let Record::Read { place, reading, .. } = &r.record else {
        panic!("no record read")
    };
    let file: Arc<dyn Bytes> = Arc::new(std::fs::File::open(&path).unwrap());
    let rec = Recording::open(file, Cache::new(64 << 20)).unwrap();
    let frames: Vec<(u64, u32)> = (0..).map_while(|k| reading.opened.frame_at(k)).collect();
    let step = (frames.len() / 40).max(1);
    let (mut cold, mut warm, mut sizes) = (vec![], vec![], vec![]);
    for &(offset, len) in frames.iter().step_by(step) {
        let dropped = std::process::Command::new("dd")
            .args([
                format!("if={path}"),
                "iflag=nocache".into(),
                "count=0".into(),
                "status=none".into(),
            ])
            .status()
            .unwrap();
        assert!(dropped.success());
        let t0 = Instant::now();
        rec.stored(place.offset + offset, len as usize).unwrap();
        cold.push(ms(t0.elapsed()));
        let t0 = Instant::now();
        rec.stored(place.offset + offset, len as usize).unwrap();
        warm.push(ms(t0.elapsed()));
        sizes.push(len as f64 / 1024.0);
    }
    println!(
        "{} frames, {} read: compressed {} KiB; cold {} ms; warm {} ms",
        frames.len(),
        cold.len(),
        spread(&mut sizes),
        spread(&mut cold),
        spread(&mut warm)
    );
}

/// A window derived while the forward pass runs, with the host's default `window_turns` (4) and
/// with `usize::MAX`, as a view binds where a record's head reads: the pass run to 40% in, then a
/// window of 400 µs 20% in (from a checkpoint the pass kept) and one 70% in (ahead of the pass,
/// provisional) derived, each to settled. The time, the steps, and how far the pass moved
/// meanwhile, for the first wire analysis's chain.
#[test]
#[ignore = "prints wall-clock latencies"]
fn window_turns() {
    let t = Timed::open();
    cpu_cap();
    let recipe = Recipe::parse(&t.recipe).unwrap();
    for turns in [4, usize::MAX] {
        let rec = Arc::new(Recording::open(Arc::clone(&t.without), Cache::new(64 << 20)).unwrap());
        let window = escapement_tickwave_decode::recipe::window(&rec);
        let mut options = HostOptions::default();
        options.window_turns = turns;
        let mut b = recipe
            .bind(&registry(), &rec, window, &[], options)
            .unwrap();
        let root = b.analyses[0].id;
        let map = b.analyses[0].map;
        b.host.set_keep(root, vec![]);
        let keeping = Keeping::new(Tick::MAX, 64 << 20).with_events(100_000);
        b.host.keep_checkpoints(root, keeping).unwrap();
        let to = map.first_at(t.length / 10 * 4);
        while b.host.consumed(root) < to && b.host.step().unwrap() {}
        for q in [0.2, 0.7] {
            let s = (t.length as f64 * q) as i64;
            let w = t.us(400.0);
            let span = Span {
                start: map.first_at(s - w),
                end: map.first_at(s + 2 * w),
            };
            let before = b.host.consumed(root);
            let t0 = Instant::now();
            let d = b.host.derive(root, span).unwrap();
            let mut steps = 0u64;
            while !b.host.window_settled(d.window) {
                b.host.step().unwrap();
                steps += 1;
            }
            let took = t0.elapsed();
            let moved = (b.host.consumed(root) - before) as f64 / t.per_us / 1e3;
            b.host.retire(d.window);
            println!(
                "window_turns {turns}: {:.0}% in, {}: {:.2} ms, {steps} steps, the pass moved \
                 {moved:.1} ms of the recording meanwhile",
                q * 100.0,
                if d.provisional {
                    "provisional"
                } else {
                    "from a kept checkpoint"
                },
                ms(took)
            );
        }
    }
}

/// A setting changed on the first chain, its pass run to its end, then set back, as B5b's timed
/// test does: the resident set and the decode's parts before the change, once the pass has
/// finished, at once after setting back, and once the record's windows are drawn again.
/// `TICKWAVE_CHANGED_RECIPE` names the recipe with the setting changed.
#[test]
#[ignore = "prints a view's memory, part by part"]
fn set_back_parts() {
    let t = Timed::open();
    let recipe = Recipe::parse(&t.recipe).unwrap();
    let changed = Recipe::parse(
        &std::fs::read_to_string(std::env::var("TICKWAVE_CHANGED_RECIPE").unwrap()).unwrap(),
    )
    .unwrap();
    let k_recipe = (recipe.analyses.iter().zip(&changed.analyses))
        .position(|(a, b)| a.settings != b.settings)
        .expect("a setting changed");
    let s = t.length / 10 * 9;
    let window = s..s + t.us(400.0);
    let mut r = bound(&t.with, &recipe);
    ask(&mut r, &window, &t);
    settle(&mut r, &window);
    let phase = |r: &Running, what: &str| {
        println!("== {what}: {}", resident());
        print_parts(r);
    };
    phase(&r, "with the record, the window drawn");
    let set = |r: &mut Running, to: &Recipe| {
        let id = &to.analyses[k_recipe].id;
        let k = (r.lanes.iter())
            .position(|l| r.host.name(l.id) == id)
            .unwrap();
        let settings: Vec<(String, Setting)> = to.analyses[k_recipe].settings.clone();
        r.rebind(k, &settings).unwrap();
        let root = r.lanes[k].root;
        r.reread(to, &[root]);
    };
    set(&mut r, &changed);
    pass_to_end(&mut r);
    phase(&r, "the setting changed, its pass finished");
    let t0 = Instant::now();
    set(&mut r, &recipe);
    let reread = t0.elapsed();
    phase(&r, &format!("set back, at once ({:.1} ms)", ms(reread)));
    ask(&mut r, &(window.start + 10 * MS..window.end + 10 * MS), &t);
    settle(&mut r, &(window.start + 10 * MS..window.end + 10 * MS));
    phase(
        &r,
        &format!(
            "set back, a window drawn again ({:.1} ms in)",
            ms(t0.elapsed())
        ),
    );
    println!("peak {}", peak_rss());
}

/// The decode record's pass over the recording without a record, as `tickwave decode --record`
/// runs it: its time and its counts, quiet points declined among them.
#[test]
#[ignore = "prints a wall-clock time"]
fn record_pass() {
    let t = Timed::open();
    cpu_cap();
    let recipe = Recipe::parse(&t.recipe).unwrap();
    let rec = Arc::new(Recording::open(Arc::clone(&t.without), Cache::new(64 << 20)).unwrap());
    let t0 = Instant::now();
    let w = escapement_tickwave_decode::record::write(&rec, &recipe, &registry()).unwrap();
    println!(
        "record pass: {:.0} ms, {:?}, {} bytes",
        ms(t0.elapsed()),
        w.stats,
        w.record.len()
    );
}

/// The C library's clock and allocator figures, through glibc on Linux: musl has no `mallinfo2`.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod glibc {
    #[repr(C)]
    struct Timespec {
        sec: i64,
        nsec: i64,
    }

    /// glibc's `struct mallinfo2`.
    #[repr(C)]
    struct MallInfo2 {
        arena: usize,
        ordblks: usize,
        smblks: usize,
        hblks: usize,
        hblkhd: usize,
        usmblks: usize,
        fsmblks: usize,
        uordblks: usize,
        fordblks: usize,
        keepcost: usize,
    }

    unsafe extern "C" {
        fn clock_gettime(clock: i32, at: *mut Timespec) -> i32;
        fn mallinfo2() -> MallInfo2;
    }

    /// CLOCK_MONOTONIC now, in ns: the clock `perf record -k monotonic` stamps samples with.
    pub(super) fn monotonic_ns() -> i128 {
        let mut at = Timespec { sec: 0, nsec: 0 };
        // SAFETY: `at` is a valid timespec to write; 1 is CLOCK_MONOTONIC on Linux.
        unsafe { clock_gettime(1, &mut at) };
        i128::from(at.sec) * 1_000_000_000 + i128::from(at.nsec)
    }

    /// What the allocator holds: in use, free within its heap, and mapped apart, in kB.
    pub(super) fn heap_now() -> String {
        // SAFETY: mallinfo2 takes nothing and returns a plain struct by value.
        let m = unsafe { mallinfo2() };
        format!(
            "heap in use {} kB, free in the heap {} kB, mapped apart {} kB",
            (m.uordblks + m.hblkhd) / 1024,
            m.fordblks / 1024,
            m.hblkhd / 1024
        )
    }
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
use glibc::{heap_now, monotonic_ns};

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn heap_now() -> String {
    "no heap figures without glibc on Linux".into()
}

/// Without glibc on Linux, 0: a frame log that lines up with no perf record.
#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn monotonic_ns() -> i128 {
    0
}

/// B5b's `cited_to_current` again, its parts read at each phase: opened with the record and the
/// hand-written file `TICKWAVE_CITE_SIDECAR` names, the setting `TICKWAVE_CHANGED_RECIPE` changes
/// given until no cited item is pending, then set back. Through the set-back, the resident set
/// each frame, and the parts at the frame it peaks.
#[test]
#[ignore = "prints the resident set and the parts of a decode"]
fn set_back_view() {
    use super::cite::{counted, of_view};
    use crate::decode::cite::Cited;
    use escapement_tickwave_view::format::annotations::Citation;
    let var = |n: &str| std::env::var(n).unwrap_or_else(|_| panic!("{n} unset"));
    let bytes: Arc<dyn Bytes> = Arc::new(std::fs::File::open(var("TICKWAVE_RECORD_REC")).unwrap());
    let hand = std::fs::read_to_string(var("TICKWAVE_CITE_SIDECAR")).unwrap();
    let text = std::fs::read_to_string(var("TICKWAVE_DECODE_RECIPE")).unwrap();
    let changed_text = std::fs::read_to_string(var("TICKWAVE_CHANGED_RECIPE")).unwrap();
    let (recipe, changed) = (
        Recipe::parse(&text).unwrap(),
        Recipe::parse(&changed_text).unwrap(),
    );
    let k_recipe = (recipe.analyses.iter().zip(&changed.analyses))
        .position(|(a, b)| a.settings != b.settings)
        .expect("a setting changed");
    let rec = Recording::open(Arc::clone(&bytes), Cache::new(64 << 20)).unwrap();
    let rec = rec.with_sidecar(&hand, &[]).unwrap();
    let aliases = rec.decoded_aliases().unwrap();
    let first = Citation::parse(&aliases[0].1.citation).unwrap().anchor;
    let per_us = rec.timebase().num() as f64 / rec.timebase().den() as f64 / 1e6;
    let half = (200.0 * per_us) as i64;
    let channels: Vec<String> = (recipe.analyses[0].inputs.iter())
        .filter_map(|(_, i)| match i {
            escapement_tickwave_decode::recipe::Input::Channel(c) => Some(c.clone()),
            escapement_tickwave_decode::recipe::Input::Analysis(_) => None,
        })
        .filter(|c| rec.channel(c).is_some())
        .collect();
    let channels: Vec<&str> = channels.iter().map(String::as_str).collect();
    drop(rec);
    cpu_cap();
    let vm = |k: &str| -> u64 {
        let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        (status.lines())
            .find_map(|l| l.strip_prefix(k))
            .and_then(|v| v.trim().trim_end_matches(" kB").parse().ok())
            .unwrap_or(0)
    };
    let parts_now = |h: &egui_kittest::Harness<'_, View>| -> String {
        let g = h.state().decode.lock();
        match &g.phase {
            Phase::Running(r) => parts(r),
            _ => "not running\n".into(),
        }
    };
    let run = |h: &mut egui_kittest::Harness<'_, View>,
               what: &str,
               done: &dyn Fn(&[Cited]) -> bool,
               series: bool| {
        let _ = std::fs::write("/proc/self/clear_refs", "5");
        let from = vm("VmRSS:");
        let start = Instant::now();
        let mut next = Instant::now();
        let (mut top, mut at_top) = (from, String::new());
        let mut frames = vec![];
        let states = loop {
            h.step();
            let rss = vm("VmRSS:");
            if series {
                frames.push((ms(start.elapsed()), rss));
                if rss > top {
                    top = rss;
                    at_top = format!(
                        "{:.1} ms in, resident {rss} kB\n{}",
                        ms(start.elapsed()),
                        parts_now(h)
                    );
                }
            }
            if let Some(s) = of_view(h.state())
                && done(&s)
            {
                break s;
            }
            assert!(start.elapsed() < Duration::from_secs(1800), "{what}");
            pace(&mut next);
        };
        println!(
            "== {what}: {:.2} ms; {}; resident from {from} kB to {} kB, peak {} kB; {}; the pass {}",
            ms(start.elapsed()),
            counted(&states),
            vm("VmRSS:"),
            vm("VmHWM:"),
            heap_now(),
            if super::record::finished(&h.state().decode) {
                "finished"
            } else {
                "under way"
            },
        );
        if series {
            let line: Vec<String> = (frames.iter())
                .map(|(t, r)| format!("{t:.0} ms {r}"))
                .collect();
            println!("resident each frame (kB): {}", line.join(", "));
            if !at_top.is_empty() {
                print!("at its peak, {at_top}");
            }
        }
        print!("{}", parts_now(h));
    };
    let all_current = |s: &[Cited]| s.iter().all(|s| matches!(s, Cited::Current { .. }));
    let from_record =
        |s: &[Cited]| (s.iter()).all(|s| matches!(s, Cited::Current { record: true, .. }));
    let none_pending = |s: &[Cited]| !s.iter().any(|s| matches!(s, Cited::Pending(_)));
    let mut h = super::record::view_with(
        bytes,
        Some(hand),
        &text,
        &channels,
        first - half..first + half,
        1920.0,
    );
    run(
        &mut h,
        "open to every cited item current",
        &all_current,
        false,
    );
    let set = |h: &mut egui_kittest::Harness<'_, View>, to: &Recipe| {
        {
            let mut g = h.state().decode.lock();
            let Phase::Running(r) = &mut g.phase else {
                panic!("running")
            };
            let id = &to.analyses[k_recipe].id;
            let k = (r.lanes.iter())
                .position(|l| r.host.name(l.id) == id)
                .unwrap();
            let settings: Vec<(String, Setting)> = to.analyses[k_recipe].settings.clone();
            r.rebind(k, &settings).unwrap();
            let root = r.lanes[k].root;
            r.reread(to, &[root]);
        }
        h.state().decode.wake();
    };
    set(&mut h, &changed);
    run(
        &mut h,
        "a setting changed, to none pending",
        &none_pending,
        false,
    );
    let (before, heap_before) = (vm("VmRSS:"), heap_now());
    let t0 = Instant::now();
    {
        let mut g = h.state().decode.lock();
        let Phase::Running(r) = &mut g.phase else {
            panic!("running")
        };
        let id = &recipe.analyses[k_recipe].id;
        let k = (r.lanes.iter())
            .position(|l| r.host.name(l.id) == id)
            .unwrap();
        let settings: Vec<(String, Setting)> = recipe.analyses[k_recipe].settings.clone();
        r.rebind(k, &settings).unwrap();
        println!(
            "set back, rebound ({:.1} ms): resident {} kB; {}",
            ms(t0.elapsed()),
            vm("VmRSS:"),
            heap_now()
        );
        let root = r.lanes[k].root;
        r.reread(&recipe, &[root]);
    }
    h.state().decode.wake();
    println!(
        "== set back, before a frame ({:.1} ms): resident from {before} kB to {} kB; {heap_before}, then {}",
        ms(t0.elapsed()),
        vm("VmRSS:"),
        heap_now()
    );
    print!("{}", parts_now(&h));
    run(
        &mut h,
        "set back, to every one current from the record",
        &from_record,
        true,
    );
}

/// `final_four_fifths_in` without its reference: that test binds a `Running` of its own to read
/// the record's summaries before the view opens, and the allocator keeps what it freed. From the
/// record where `TICKWAVE_FROM_RECORD` is 1, else from the pass, to the window drawn whole; the
/// peak resident set, the heap, and the parts at the end.
#[test]
#[ignore = "prints the peak resident set"]
fn four_fifths_peak() {
    let t = Timed::open();
    cpu_cap();
    let record = std::env::var("TICKWAVE_FROM_RECORD").is_ok_and(|v| v == "1");
    let s = t.length / 5 * 4;
    let window = s..s + t.us(400.0);
    let start = Instant::now();
    let mut h = t.view(record, window.clone());
    let mut next = Instant::now();
    loop {
        h.step();
        if whole(h.state(), true) {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(1800), "drawn");
        pace(&mut next);
    }
    println!(
        "four fifths in from the {}: {:.2} ms to drawn; {}; {}",
        if record { "record" } else { "pass" },
        ms(start.elapsed()),
        resident(),
        heap_now()
    );
    let g = h.state().decode.lock();
    if let Phase::Running(r) = &g.phase {
        print!("{}", parts(r));
    }
}

/// What another checkpoint spacing would cost: the record `tickwave decode --record` writes over
/// `TICKWAVE_DECODE_REC` with checkpoints every `TICKWAVE_SPACING` units, its size and counts, and
/// the recording with it placed written to `TICKWAVE_SPACED_OUT`, for `derive_at_points` and
/// `derive_parts` to read as `TICKWAVE_RECORD_REC`.
#[test]
#[ignore = "writes a decoded copy of a recording"]
fn spacing_trade() {
    use escapement_tickwave_decode::record;
    use escapement_tickwave_format::auxiliary::place_decode_record;
    use escapement_tickwave_format::decode::{Footer, from_memory};
    let var = |n: &str| std::env::var(n).unwrap_or_else(|_| panic!("{n} unset"));
    let spacing: u64 = var("TICKWAVE_SPACING").parse().unwrap();
    let file = std::fs::read(var("TICKWAVE_DECODE_REC")).unwrap();
    let recipe =
        Recipe::parse(&std::fs::read_to_string(var("TICKWAVE_DECODE_RECIPE")).unwrap()).unwrap();
    let bytes: Arc<dyn Bytes> = Arc::new(file.clone());
    let rec = Arc::new(Recording::open(bytes, Cache::new(64 << 20)).unwrap());
    let t0 = Instant::now();
    let mut options = record::Options::default();
    options.spacing = spacing;
    let w = record::write_with(&rec, &recipe, &registry(), options).unwrap();
    let took = t0.elapsed();
    let footer = Footer::parse(&file, file.len() as u64).unwrap();
    let at = footer.trailer.footer_offset as usize;
    let footer_record = &file[at..at + footer.trailer.footer_len as usize];
    let placed =
        place_decode_record(footer_record, &footer, Some(&w.record), from_memory(&file)).unwrap();
    let out = [&file[..placed.keep as usize], &placed.tail[..]].concat();
    std::fs::write(var("TICKWAVE_SPACED_OUT"), &out).unwrap();
    let frames: usize = w.head.frames.len();
    println!(
        "spacing {spacing}: record {} B, {:.2}% of the file's {} B; {} checkpoints in {frames} \
         frames; {:?}; the pass {:.0} ms",
        w.record.len(),
        w.record.len() as f64 / out.len() as f64 * 100.0,
        out.len(),
        w.stats.checkpoints,
        w.stats,
        ms(took)
    );
}

/// A derive from the record at `TICKWAVE_AT` (fractions, 0.1, 0.5 and 0.9 where unset), its time
/// split: `ask` (the checkpoint fetched, restored and its window chain started), the host's
/// steps, and the view's work after them (tallies, densities grown, a drawn chain swapped in).
/// `TICKWAVE_REPS` runs a point, 11 where unset; medians.
#[test]
#[ignore = "prints wall-clock times"]
fn derive_split() {
    let t = Timed::open();
    cpu_cap();
    let reps: usize = std::env::var("TICKWAVE_REPS").map_or(11, |r| r.parse().unwrap());
    let recipe = Recipe::parse(&t.recipe).unwrap();
    let at: Vec<f64> = std::env::var("TICKWAVE_AT").map_or(vec![0.1, 0.5, 0.9], |a| {
        a.split(',').map(|q| q.parse().unwrap()).collect()
    });
    for q in at {
        let s = (t.length as f64 * q) as i64;
        let window = s..s + t.us(400.0);
        let (mut asks, mut stepping, mut after, mut whole) = (vec![], vec![], vec![], vec![]);
        let mut steps = 0;
        for _ in 0..reps {
            let mut r = bound(&t.with, &recipe);
            let t0 = Instant::now();
            ask(&mut r, &window, &t);
            asks.push(ms(t0.elapsed()));
            let (mut st, mut af) = (Duration::ZERO, Duration::ZERO);
            steps = 0;
            loop {
                let a = Instant::now();
                let ran = r.host.step().unwrap();
                let b = Instant::now();
                r.after_step_for_tests();
                (st, af) = (st + (b - a), af + b.elapsed());
                steps += 1;
                if settled(&r, &window) || !ran {
                    break;
                }
            }
            stepping.push(ms(st));
            after.push(ms(af));
            whole.push(ms(t0.elapsed()));
        }
        println!(
            "{:.0}%: in all {}; ask {}; host steps {}; after the steps {}; {steps} steps",
            q * 100.0,
            spread(&mut whole),
            spread(&mut asks),
            spread(&mut stepping),
            spread(&mut after)
        );
    }
}

/// What a derive from the record replays at `TICKWAVE_AT` (fractions, 0.5 and 0.9 where unset):
/// for each wire chain, from its checkpoint to the end of the span it derives, each input
/// channel's edges, in all and per ms of the recording.
#[test]
#[ignore = "prints counts of a real recording's edges"]
fn replayed_edges() {
    use escapement_tickwave_view::cursor::{Budget, DigitalCursor, Seen};
    let t = Timed::open();
    let recipe = Recipe::parse(&t.recipe).unwrap();
    let r = bound(&t.with, &recipe);
    let Record::Read { reading, .. } = &r.record else {
        panic!("no record read")
    };
    let rec = Recording::open(Arc::clone(&t.without), Cache::new(64 << 20)).unwrap();
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let at: Vec<f64> = std::env::var("TICKWAVE_AT").map_or(vec![0.5, 0.9], |a| {
        a.split(',').map(|q| q.parse().unwrap()).collect()
    });
    for q in at {
        let s = (t.length as f64 * q) as i64;
        let window = s..s + t.us(400.0);
        for root in (0..r.lanes.len()).filter(|&k| super::record::derives(&r, k)) {
            let span = span_of(&r, root, &window);
            let Some(from) = reading.latest_at(r.lanes[root].id, span.start) else {
                continue;
            };
            let map = r.lanes[root].map;
            let (a, b) = (
                map.axis_saturating(from.entry.consumed),
                map.axis_saturating(span.end),
            );
            let ms_of = (b - a) as f64 / t.per_us / 1e3;
            let mut counts = vec![];
            for name in &t.channels {
                let Some(c) = rec.channel(name) else { continue };
                let mut cur = DigitalCursor::seek(&rec, c, a, &Budget::LARGE, &cancel).unwrap();
                let (mut n, mut out) = (0usize, vec![]);
                loop {
                    out.clear();
                    let got = cur
                        .next(&rec, b, &Budget::LARGE, &cancel, &mut out)
                        .unwrap();
                    n += out.iter().filter(|s| matches!(s, Seen::Edge(_))).count();
                    if got.taken == 0 || got.reached >= b {
                        break;
                    }
                }
                counts.push(format!("{name} {n} ({:.0}/ms)", n as f64 / ms_of.max(1e-9)));
            }
            println!(
                "{:.0}% {}: {:.2} ms replayed; {}",
                q * 100.0,
                r.lanes[root].name,
                ms_of,
                counts.join(", ")
            );
        }
    }
}
