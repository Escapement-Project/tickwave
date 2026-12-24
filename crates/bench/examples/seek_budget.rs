//! How soon a decode view's exact windows are ready, by the host's checkpoint budget: SWD alone,
//! SWD with ADIv5 and MEM-AP on it (`stack`), or cJTAG with JTAG on it. Times are wall-clock, so
//! run it on a quiet machine, on one core (`taskset -c`).
//!
//! - `pass`: the forward pass to its end, from the recording open and the chain set up, with each
//!   analysis tallying what it closes after every step as a view does (`tally=true`), or not.
//!   Then the checkpoints kept within `budget_kib`, 0 keeping none: how many, their bytes, and the
//!   widest gap between two, in observations.
//! - `seek`, after a pass that tallied, except for SWD alone: a 300 µs exact window at 10, 25, 50,
//!   75, 90 and 98 % of the recording, derived beside the pass, timed until no lane will start an
//!   item before its end, which is when a view draws it. `restore_ms` is the checkpoint restored
//!   and the window's chain made, and `from_ticks` how far before the window that checkpoint lies.
//!   The digest is of each lane's items' kinds and spans.
//! - `ahead`, except for SWD alone: a window at 85 % asked for while the pass is at 10 %, so it
//!   starts provisional, with no context. When its wire lane is ready (`tight-budget` only), when
//!   its whole stack is, when the pass reaches it, and when the exact window derived then is ready.
//!
//! `cargo run --release -p escapement-tickwave-bench --example seek_budget -- gen DIR` writes
//! `swd.tickwave`, 60,000 transfers, and `cjtag.tickwave`, 20,000 DR scans, there.
//!
//! `... -- swd|stack|cjtag REC reference|tight-budget [CLOCK DATA]` runs one stack. CLOCK and DATA
//! name its wires where they aren't SWCLK and SWDIO, or TCKC and TMSC.

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use escapement_tickwave_bench::{
    CJTAG_WIRES_HZ, SWD_WIRES_HZ, cjtag_wires, digital_declaration, digital_file, swd_wires,
};
use escapement_tickwave_decode::contract::run;
use escapement_tickwave_decode::{
    AnalysisId, Host, InputSpec, Keeping, Span, Status, Tick, Value, WindowId, name,
    wire::WireSource,
};
use escapement_tickwave_decoders::{adiv5, cjtag, jtag, swd};
use escapement_tickwave_view::{Cache, Recording};

type Error = Box<dyn std::error::Error>;

const USAGE: &str = "usage: seek_budget gen DIR | seek_budget swd|stack|cjtag REC \
                     reference|tight-budget [CLOCK DATA]";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Workload {
    Swd,
    Stack,
    Cjtag,
}

impl Workload {
    fn parse(s: &str) -> Option<Self> {
        match s {
            "swd" => Some(Self::Swd),
            "stack" => Some(Self::Stack),
            "cjtag" => Some(Self::Cjtag),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Swd => "swd",
            Self::Stack => "stack",
            Self::Cjtag => "cjtag",
        }
    }

    fn wires(self) -> [&'static str; 2] {
        match self {
            Self::Swd | Self::Stack => ["SWCLK", "SWDIO"],
            Self::Cjtag => ["TCKC", "TMSC"],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Profile {
    Reference,
    TightBudget,
}

impl Profile {
    /// Each run's checkpoint budget in KiB, and whether it tallies.
    fn runs(self) -> &'static [(usize, bool)] {
        match self {
            Self::Reference => &[
                (0, false),
                (65536, true),
                (0, true),
                (1024, true),
                (8192, true),
            ],
            Self::TightBudget => &[(65536, true), (0, true), (1024, true), (64, true)],
        }
    }
}

fn generate(dir: &Path) -> Result<(), Error> {
    std::fs::create_dir_all(dir)?;
    let swd = dir.join("swd.tickwave");
    write(&swd, ["SWCLK", "SWDIO"], SWD_WIRES_HZ, swd_wires(60_000))?;
    let cjtag = dir.join("cjtag.tickwave");
    write(
        &cjtag,
        ["TCKC", "TMSC"],
        CJTAG_WIRES_HZ,
        cjtag_wires(20_000),
    )
}

fn write(
    path: &Path,
    names: [&str; 2],
    hz: u64,
    (lines, end): ([Vec<i64>; 2], i64),
) -> Result<(), Error> {
    let d = digital_declaration(&names, hz, "bench", 8);
    std::fs::write(path, digital_file(d, &lines, end))?;
    let edges: usize = lines.iter().map(Vec::len).sum();
    println!("gen {path:?} rate={hz} end={end} edges={edges}");
    Ok(())
}

/// `kind`'s analyses over `wires` of `rec`, the wire analysis first, keeping checkpoints within
/// `budget` bytes, none for 0, as a view keeps them.
fn stack(
    rec: &Arc<Recording>,
    kind: Workload,
    wires: [&str; 2],
    budget: usize,
    tally: bool,
) -> Result<(Host, Vec<AnalysisId>), Error> {
    let mut h = Host::default();
    let channels = (wires.iter())
        .map(|&n| rec.channel(n).ok_or_else(|| format!("no channel {n}")))
        .collect::<Result<_, _>>()?;
    let wire = InputSpec::Wire {
        source: Box::new(WireSource::new(rec.clone(), channels)?),
        local: None,
    };
    let mut lanes = Vec::new();
    if kind == Workload::Cjtag {
        let c = h.add(
            name("cjtag"),
            cjtag::definition(),
            wire,
            cjtag::Cjtag::factory(1 << 16),
            &[cjtag::assume_qualified(true)],
            vec![],
        )?;
        let j = h.add(
            name("jtag"),
            jtag::definition(),
            InputSpec::Upstream(c),
            jtag::Jtag::factory(1 << 16),
            &[],
            vec![],
        )?;
        lanes.extend([c, j]);
    } else {
        let s = h.add(
            name("swd"),
            swd::definition(),
            wire,
            run::edges::<swd::Swd>().factory,
            &[],
            vec![],
        )?;
        lanes.push(s);
        if kind == Workload::Stack {
            let a = h.add(
                name("adi"),
                adiv5::adi_definition(),
                InputSpec::Upstream(s),
                run::items::<adiv5::Adi>().factory,
                &[],
                vec![],
            )?;
            let m = h.add(
                name("mem"),
                adiv5::mem_definition(),
                InputSpec::Upstream(a),
                run::items::<adiv5::Mem>().factory,
                &[],
                vec![],
            )?;
            lanes.extend([a, m]);
        }
    }
    if budget > 0 {
        h.keep_checkpoints(
            lanes[0],
            Keeping::new(Tick::MAX, budget).with_events(100_000),
        )?;
    }
    if tally {
        for &lane in &lanes {
            h.tally(lane);
        }
    }
    Ok((h, lanes))
}

fn open(path: &Path) -> Result<Arc<Recording>, Error> {
    let file = Arc::new(std::fs::File::open(path)?);
    Ok(Arc::new(Recording::open(file, Cache::new(64 << 20))?))
}

/// A step of the host, each lane's tally taken after it where `tally`, as a view takes them.
fn step(h: &mut Host, lanes: &[AnalysisId], tally: bool) -> Result<bool, Error> {
    let ran = h.step()?;
    if tally {
        for &a in lanes {
            std::hint::black_box(h.closed(a));
        }
    }
    Ok(ran)
}

/// Steps until no lane of window `id` will start an item before `end`, or each has finished.
fn settle(h: &mut Host, lanes: &[AnalysisId], id: WindowId, end: Tick) -> Result<(), Error> {
    while !lanes.iter().all(|&a| {
        h.window_run(id, a)
            .is_some_and(|r| r.finished().is_some() || r.start_frontier() >= end)
    }) {
        if !step(h, lanes, true)? {
            return Err("the host stopped short of a window".into());
        }
    }
    Ok(())
}

fn elapsed(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

/// A lane's items: (kind, start, end), sorted.
type Keys = Vec<(u16, Tick, Option<Tick>)>;

/// Each lane's item count in window `id`, its items incomplete or holding an unknown field, and
/// its items' kinds and spans.
fn output(h: &Host, lanes: &[AnalysisId], id: WindowId) -> (Vec<usize>, Vec<usize>, Vec<Keys>) {
    let (mut counts, mut unknown, mut keys) = (vec![], vec![], vec![]);
    for &a in lanes {
        let run = h.window_run(id, a).expect("the window is live");
        let items = run.store().items();
        counts.push(items.len());
        let doubtful = (items.values())
            .filter(|i| {
                i.status.is_some_and(|s| s != Status::Complete)
                    || (i.fields.iter()).any(|f| matches!(f.value, Value::Unknown { .. }))
            })
            .count();
        unknown.push(doubtful);
        let mut spans: Keys = (items.values())
            .map(|i| (i.id.kind.0, i.start, i.end))
            .collect();
        spans.sort();
        keys.push(spans);
    }
    (counts, unknown, keys)
}

/// FNV-1a over `keys` laid out in bytes: each lane's count, then each item's kind, start, and
/// end where it has one, little-endian. The same digest from every build.
fn digest(keys: &[Keys]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut put = |bytes: &[u8]| {
        for &b in bytes {
            hash = (hash ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for lane in keys {
        put(&(lane.len() as u64).to_le_bytes());
        for &(kind, start, end) in lane {
            put(&kind.to_le_bytes());
            put(&start.to_le_bytes());
            match end {
                Some(end) => {
                    put(&[1]);
                    put(&end.to_le_bytes());
                }
                None => put(&[0]),
            }
        }
    }
    hash
}

fn run(path: &Path, kind: Workload, wires: [&str; 2], profile: Profile) -> Result<(), Error> {
    let setup = kind.name();
    for &(budget_kib, tally) in profile.runs() {
        let rec = open(path)?;
        let per_s = rec.timebase().num() as f64 / rec.timebase().den() as f64;
        let length = rec.length();
        let width = (per_s * 0.0003) as Tick;
        let (mut h, lanes) = stack(&rec, kind, wires, budget_kib << 10, tally)?;
        let root = lanes[0];
        let start = Instant::now();
        while step(&mut h, &lanes, tally)? {}
        let ms = elapsed(start);
        let counts: Vec<u64> = lanes.iter().map(|&a| h.store(a).counts.closes).collect();
        let kept = h.kept(root);
        let (n, used, widest) = kept.map_or((0, 0, 0), |k| (k.count, k.bytes, k.widest_observed));
        println!(
            "pass {setup} budget_kib={budget_kib} tally={tally} ms={ms:.3} observations={} \
             counts={counts:?} checkpoints={n} bytes={used} widest={widest} length_s={:.6}",
            h.observed(root),
            length as f64 / per_s
        );
        if !tally || kind == Workload::Swd {
            continue;
        }
        for pct in [10, 25, 50, 75, 90, 98] {
            let s = Span {
                start: length * pct / 100,
                end: length * pct / 100 + width,
            };
            let at = Instant::now();
            let d = h.derive(root, s)?;
            if d.provisional {
                return Err(format!("the window at {pct} % is provisional after the pass").into());
            }
            let restore_ms = elapsed(at);
            settle(&mut h, &lanes, d.window, s.end)?;
            let drawn_ms = elapsed(at);
            let (counts, unknown, keys) = output(&h, &lanes, d.window);
            println!(
                "seek {setup} budget_kib={budget_kib} pct={pct} restore_ms={restore_ms:.3} \
                 drawn_ms={drawn_ms:.3} from_ticks={:?} items={counts:?} unknown={unknown:?} \
                 digest={:x}",
                d.restored.map(|t| s.start - t),
                digest(&keys)
            );
            h.retire(d.window);
        }
    }
    if kind == Workload::Swd {
        return Ok(());
    }
    let rec = open(path)?;
    let per_s = rec.timebase().num() as f64 / rec.timebase().den() as f64;
    let length = rec.length();
    let w = Span {
        start: length * 85 / 100,
        end: length * 85 / 100 + (per_s * 0.0003) as Tick,
    };
    let (mut h, lanes) = stack(&rec, kind, wires, 64 << 20, true)?;
    let root = lanes[0];
    let from_open = Instant::now();
    while h.consumed(root) < length / 10 {
        if !step(&mut h, &lanes, true)? {
            return Err("the pass ended short of 10 %".into());
        }
    }
    let asked = Instant::now();
    let d = h.derive(root, w)?;
    if !d.provisional {
        return Err("the window ahead of the pass is exact".into());
    }
    let root_ready_ms = if profile == Profile::TightBudget {
        settle(&mut h, &lanes[..1], d.window, w.end)?;
        Some(elapsed(asked))
    } else {
        None
    };
    settle(&mut h, &lanes, d.window, w.end)?;
    let provisional_ms = elapsed(asked);
    let (provisional, p_unknown, _) = output(&h, &lanes, d.window);
    while h.consumed(root) < w.end && h.finished(root).is_none() {
        if !step(&mut h, &lanes, true)? {
            return Err("the pass stopped short of the window".into());
        }
    }
    let caught_ms = elapsed(asked);
    let exact = h.derive(root, w)?;
    if exact.provisional {
        return Err("the window behind the pass is provisional".into());
    }
    settle(&mut h, &lanes, exact.window, w.end)?;
    let exact_ms = elapsed(asked);
    let (counts, unknown, _) = output(&h, &lanes, exact.window);
    h.retire(d.window);
    h.retire(exact.window);
    while step(&mut h, &lanes, true)? {}
    println!(
        "ahead {setup} root_ready_ms={root_ready_ms:?} provisional_ms={provisional_ms:.3} \
         caught_ms={caught_ms:.3} exact_ms={exact_ms:.3} full_from_open_ms={:.3} \
         provisional={provisional:?} p_unknown={p_unknown:?} exact={counts:?} unknown={unknown:?}",
        elapsed(from_open)
    );
    Ok(())
}

fn main() -> Result<(), Error> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["gen", dir] => generate(Path::new(dir)),
        [kind, rec, profile, wires @ ..] if matches!(wires.len(), 0 | 2) => {
            let kind = Workload::parse(kind).ok_or(USAGE)?;
            let profile = match *profile {
                "reference" => Profile::Reference,
                "tight-budget" => Profile::TightBudget,
                _ => return Err(USAGE.into()),
            };
            let wires = match wires {
                [clock, data] => [*clock, *data],
                _ => kind.wires(),
            };
            run(Path::new(rec), kind, wires, profile)
        }
        _ => Err(USAGE.into()),
    }
}
