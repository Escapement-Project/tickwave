//! Each decoder in one host with itself, on random wires: windows from the checkpoints a pass keeps,
//! in memory and as data, and a chain that goes on from a checkpoint after every step, give what an
//! unbroken pass does.
//!
//! `FROM` and `TO` give the seeds to run, for a longer run than the suite's.

#[path = "../common/mod.rs"]
mod common;
mod sent;

use common::i2c_wire::{Bus, SCL, SDA};
use common::uart_wire::{N81, Sender};
use common::*;
use escapement_tickwave_decode::recipe::{Entry, Recipe};
use escapement_tickwave_decode::{
    AnalysisId, Bound, Breach, Cut, Definition, Factory, Host, HostOptions, InputSpec, Item,
    Keeping, Out, Setting, Span, Stop, Tick, Time, Wire, WireDecoder, record,
};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_decoders::{adiv5, cjtag, clock, i2c, jtag, jtagdp, sessions, swd, uart};
use escapement_tickwave_format::decode_record;
use escapement_tickwave_view::{Cache, Recording};
use std::sync::Arc;

/// A decoder of a stack, its settings, and the place in the stack of the one it reads, none for the
/// wire's.
struct Layer {
    factory: Factory,
    settings: Vec<(&'static str, Setting)>,
    on: Option<usize>,
}

/// The decoders of a stack, each after the one it reads.
type Stack = Vec<Layer>;

const WHOLE: Span = Span {
    start: Tick::MIN,
    end: Tick::MAX,
};

fn host(w: &Few<Wires>, stack: Stack, keep: Vec<Span>) -> (Host, Vec<AnalysisId>) {
    let mut h = Host::default();
    let mut ids: Vec<AnalysisId> = vec![];
    for l in stack {
        let input = match l.on {
            None => wire(w.clone(), None),
            Some(up) => InputSpec::Upstream(ids[up]),
        };
        let n = l.factory.definition().name.clone();
        let a = h.add(n, l.factory, input, &l.settings, keep.clone());
        let a = a.unwrap();
        ids.push(a);
    }
    (h, ids)
}

fn text(i: &Item, elements: bool) -> String {
    let mut i = i.clone();
    if !elements {
        i.seqs.clear();
    }
    format!("{i:?}")
}

fn items(h: &Host, a: AnalysisId) -> Vec<String> {
    let items = h.store(a).items().values();
    items.map(|i| text(i, true)).collect()
}

fn meets(i: &Item, s: Span) -> bool {
    i.start < s.end && s.start < i.end.map_or(Tick::MAX, |e| e.max(i.start + 1))
}

/// Holds window `s`, run to its end as chain `w` of `h`, to what `pass` gave over the whole.
fn window_agrees(
    h: &mut Host,
    d: &escapement_tickwave_decode::Derived,
    ids: &[AnalysisId],
    s: Span,
    pass: &Host,
) -> usize {
    h.run_until(|h| h.window_settled(d.window)).unwrap();
    let mut n = 0;
    for &a in ids {
        let run = h.window_run(d.window, a).unwrap();
        assert!(run.stopped().is_none());
        let got = run.store().items();
        let whole = pass.store(a).items();
        for (id, i) in whole.iter().filter(|(_, i)| meets(i, s)) {
            let g = got.get(id);
            let g = g.unwrap_or_else(|| panic!("{s:?} from {:?} lacks {i:?}", d.restored));
            // One that ends far past the window is still open in it.
            assert!(
                g.end.is_none() || text(g, false) == text(i, false),
                "{s:?} from {:?}: {g:?}\nwhole: {i:?}",
                d.restored
            );
            n += 1;
        }
        let more = got
            .values()
            .find(|i| meets(i, s) && !whole.contains_key(&i.id));
        assert!(more.is_none(), "{s:?} from {:?}: {more:?}", d.restored);
    }
    h.retire(d.window);
    n
}

/// Runs `seeds` wires of `wire` through the stack `stack` gives, whole, in windows and restored. How
/// many items each of its decoders gave.
fn holds(
    what: &str,
    seeds: u64,
    wire: fn(&mut fastrand::Rng) -> Wires,
    stack: fn(&mut fastrand::Rng) -> Stack,
) -> Vec<usize> {
    let of = |name: &str| std::env::var(name).ok().and_then(|v| v.parse().ok());
    let seeds = of("FROM").unwrap_or(0)..of("TO").unwrap_or(seeds);
    let (mut n, mut in_windows, mut restored) = (vec![], 0, 0);
    for seed in seeds {
        let mut r = fastrand::Rng::with_seed(seed);
        let w = Few {
            of: wire(&mut r),
            most: [1, 5, 17, 60, 256][r.usize(..5)],
        };
        let end = w.of.end;
        let settings = r.u64(..);
        let settings = || fastrand::Rng::with_seed(settings);

        let (mut pass, ids) = host(&w, stack(&mut settings()), vec![WHOLE]);
        let mut steps = 1;
        while pass.step().unwrap() {
            steps += 1;
        }
        n.resize(ids.len(), 0);
        for (n, &a) in n.iter_mut().zip(&ids) {
            assert_eq!(pass.stopped(a), None, "{what}, seed {seed}");
            assert_eq!(pass.left_open(a), (&[][..], 0), "{what}, seed {seed}");
            assert!(pass.finished(a).is_some());
            *n += pass.store(a).items().len();
        }

        // About a dozen checkpoints a wire, in memory and as data.
        let due = |r: &mut fastrand::Rng| r.usize(..steps) < 12;
        // A pass that goes on from each.
        let (mut kept, _) = host(&w, stack(&mut settings()), vec![WHOLE]);
        let mut last = Tick::MIN;
        while kept.step().unwrap() {
            if kept.consumed(ids[0]) > last && due(&mut r) {
                last = kept.consumed(ids[0]);
                let cut = kept.checkpoint(ids[0]).unwrap();
                kept.restore(&cut).unwrap();
                restored += 1;
            }
        }
        for &a in &ids {
            let (whole, on) = (items(&pass, a), items(&kept, a));
            assert!(
                whole == on,
                "{what}, seed {seed}, restored: {}",
                differ(&whole, &on)
            );
        }

        let (mut h, _) = host(&w, stack(&mut settings()), vec![]);
        let every = end / 20 + 1;
        h.keep_checkpoints(ids[0], Keeping::new(every, 1 << 24))
            .unwrap();
        let mut data = vec![];
        while h.step().unwrap() {
            if h.finished(ids[0]).is_none() && due(&mut r) {
                data.push(h.checkpoint_data(ids[0]).unwrap());
            }
        }
        for _ in 0..3 {
            let start = r.i64(0..end.max(2));
            let s = Span {
                start,
                end: start + r.i64(1..end.max(8) / 4 + 2),
            };
            let d = h.derive(ids[0], s).unwrap();
            in_windows += window_agrees(&mut h, &d, &ids, s, &pass);
            let at = data.partition_point(|(consumed, ..)| *consumed <= start);
            if let Some((consumed, observed, cut)) = at.checked_sub(1).map(|k| &data[k]) {
                let cut = h.checkpoint_from_data(ids[0], *consumed, *observed, cut);
                let d = h.derive_from(ids[0], s, &cut.unwrap()).unwrap();
                in_windows += window_agrees(&mut h, &d, &ids, s, &pass);
            }
        }
    }
    println!("{what}: {n:?} items, {in_windows} in windows, {restored} checkpoints gone on from");
    n
}

/// The first few of what only one of two has.
fn differ(a: &[String], b: &[String]) -> String {
    let only = |x: &[String], y: &[String]| {
        let only: Vec<&String> = x.iter().filter(|t| !y.contains(t)).take(2).collect();
        format!("{only:#?}")
    };
    format!(
        "{} and {}\nonly {}\nand {}",
        a.len(),
        b.len(),
        only(a, b),
        only(b, a)
    )
}

/// Edges dropped and added, gaps put anywhere, and the end moved.
fn perturb(r: &mut fastrand::Rng, mut w: Wires) -> Wires {
    let span = w.end.max(1);
    for l in &mut w.lines {
        if r.u8(..) < 64 {
            l.edges.retain(|_| r.u8(..) > 8);
        }
        for _ in 0..r.usize(0..=3) {
            l.edges.push(r.i64(0..=span));
        }
        l.edges.retain(|&e| e > 0);
        l.edges.sort_unstable();
        l.edges.dedup();
        let mut at = 0;
        for _ in 0..r.usize(0..=3) {
            let start = at + r.i64(0..=span / 4 + 1);
            let end = start + r.i64(1..=span / 8 + 2);
            l.gaps.push(Span { start, end });
            at = end + 1;
        }
    }
    if r.bool() {
        w.end = r.i64(1..=span + 10);
    }
    w
}

fn uart_wire(r: &mut fastrand::Rng) -> Wires {
    let mut s = Sender::new(N81, [3.3, 8.68, 40.0][r.usize(..3)], 4.0);
    for _ in 0..r.usize(2..60) {
        s.byte(r.u16(..256));
        s.idle((r.f64() * 20.0 - 10.0).max(0.0));
    }
    let w = s.wires(2.0);
    match r.bool() {
        true => w,
        false => perturb(r, w),
    }
}

/// A debugger's transfers as they come, few of them alike: SELECT over a few APs and banks, CSW of
/// each size and increment, TAR about a 1 KiB boundary, data accesses, IDRs, and transfers that the
/// target doesn't take.
fn transfers(r: &mut fastrand::Rng) -> Vec<T> {
    let mut sent = vec![];
    for _ in 0..r.usize(2..=30) {
        let t = match r.u8(0..12) {
            0 => dp_write(0x8, [0, 0x10, 0xF0, 1, 0x0100_0000][r.usize(..5)]),
            1 => ap_write(0x0, u32::from(r.u8(0..6)) | u32::from(r.u8(0..4)) << 4),
            2 | 3 => ap_write(0x4, 0x2000_0000 + r.u32(0x3E0..0x410)),
            4 | 5 => ap_write(0xC, r.u32(..)),
            6 | 7 => ap_read(0xC, r.u32(..)),
            8 => dp_read(0xC, [0x2477_0011, 0, r.u32(..)][r.usize(..3)]),
            _ => {
                let make = [dp_write, dp_read, ap_write, ap_read][r.usize(..4)];
                make(r.u8(0..4) * 4, r.u32(..))
            }
        };
        let ack = [1, 1, 1, 1, 1, 1, 2, 2, 4, 7, 5][r.usize(..11)];
        // A WAIT is mostly sent again.
        let again = if ack == 2 { r.usize(1..4) } else { 1 };
        sent.extend([T { ack, ..t }].repeat(again));
    }
    sent
}

/// `w` with its clock stretched here and there, and paused now and then.
fn uneven(r: &mut fastrand::Rng, mut w: Wires) -> Wires {
    let mut ticks: Vec<Tick> = w.lines.iter().flat_map(|l| l.edges.clone()).collect();
    ticks.sort_unstable();
    ticks.dedup();
    let mut later = 0;
    let moved: Vec<(Tick, Tick)> = (ticks.iter())
        .map(|&t| {
            later += match r.u8(..) {
                0..2 => r.i64(0..3_000),
                2..12 => r.i64(0..40),
                _ => 0,
            };
            (t, t + later)
        })
        .collect();
    for e in w.lines.iter_mut().flat_map(|l| &mut l.edges) {
        *e = moved[moved.partition_point(|m| m.0 < *e)].1;
    }
    w.end += later;
    w
}

fn swd_wire(r: &mut fastrand::Rng) -> Wires {
    let w = wires(&bits(&transfers(r)).0, r.i64(2..=20));
    spoilt(r, w)
}

/// `of`, a stack's wires, with time stretched here and there, and spoilt.
fn spoilt(r: &mut fastrand::Rng, mut of: Wires) -> Wires {
    if r.bool() {
        of = uneven(r, of);
    }
    match r.bool() {
        true => of,
        false => perturb(r, of),
    }
}

fn layer(factory: Factory, settings: Vec<(&'static str, Setting)>, on: Option<usize>) -> Layer {
    Layer {
        factory,
        settings,
        on,
    }
}

fn ns(n: u64) -> Setting {
    Setting::Time(Time::ns(n))
}

#[test]
fn a_uarts_windows_and_checkpoints_give_what_its_pass_does() {
    holds("UART", 60, uart_wire, |r| {
        let baud = [115_207_373, 303_030_303, 25_000_000][r.usize(..3)];
        let settings = vec![
            ("baud", Setting::Int(baud)),
            ("measure", Setting::Flag(r.u8(..) < 60)),
        ];
        vec![layer(uart::factory(), settings, None)]
    });
}

/// Transfers of 7 and 10-bit addresses, some with their clock held or cut short, and chatter here
/// and there as a line changes or while it doesn't.
fn i2c_wire(r: &mut fastrand::Rng) -> Wires {
    let mut b = Bus::new(100, r.i64(10..200));
    b.after = r.i64(0..2 * b.quarter);
    for _ in 0..r.usize(1..8) {
        b.start();
        match r.u8(0..4) {
            0 => b.bytes(&[0xF0 | r.u8(0..4) << 1, r.u8(..)]),
            1 => b.bytes(&[0xF1 | r.u8(0..4) << 1]),
            _ => b.byte(r.u8(..), r.bool()),
        }
        for _ in 0..r.usize(0..6) {
            if r.u8(..) < 40 {
                b.hold = r.i64(500..5_000);
            }
            b.byte(r.u8(..), r.u8(..) > 40);
        }
        if r.u8(..) < 60 {
            (0..r.usize(1..9)).for_each(|_| b.bit(r.bool()));
        }
        if r.bool() {
            b.stop();
        }
    }
    for _ in 0..r.usize(0..12) {
        let line = [SCL, SDA][r.usize(..2)];
        let at = match r.bool() {
            true => b.edges[line][r.usize(..b.edges[line].len())],
            false => r.i64(1..b.at),
        };
        for k in 1..=r.i64(1..6) {
            b.pulse(line, at + 8 * k, r.i64(0..8));
        }
    }
    let w = b.wires(r.i64(1..500));
    match r.bool() {
        true => w,
        false => perturb(r, w),
    }
}

#[test]
fn i2cs_windows_and_checkpoints_give_what_its_pass_does() {
    let n = holds("I2C", 120, i2c_wire, |r| {
        let settings = vec![("pulse", ns(r.u64(0..30))), ("held", ns(r.u64(100..2_000)))];
        vec![layer(i2c::factory(), settings, None)]
    });
    assert!(n[0] > 2_000, "{n:?}");
}

/// ADIv5 on the decoder at `on`, whose transfers it reads, and MEM-AP on it.
fn adi_and_mem(r: &mut fastrand::Rng, on: usize) -> [Layer; 2] {
    let idrs = [0x2477_0011, adiv5::IDR_NOT_GIVEN];
    let idrs = vec![adiv5::idr(&idrs[..r.usize(..3)])];
    [
        layer(adiv5::adi_factory(), idrs, Some(on)),
        layer(adiv5::mem_factory(), vec![], Some(on + 1)),
    ]
}

#[test]
fn swds_windows_and_checkpoints_give_what_its_pass_does() {
    holds("SWD", 60, swd_wire, |r| {
        let settings = vec![swd::orundetect(r.bool()), swd::turnaround(r.u8(1..=2))];
        let pauses = vec![
            ("pause", ns(r.u64(20..2_000))),
            ("stretch", ns(r.u64(1..30))),
        ];
        let mut stack = vec![layer(swd::factory(), settings, None)];
        stack.extend(adi_and_mem(r, 0));
        stack.push(layer(sessions::factory(), pauses, Some(0)));
        stack
    });
}

#[test]
fn jtags_windows_and_checkpoints_give_what_its_pass_does() {
    let wire = |r: &mut fastrand::Rng| {
        let w = sent::jtag(r);
        spoilt(r, w)
    };
    let n = holds("JTAG", 60, wire, |r| {
        let edges = [
            jtag::TdoEdge::Rise,
            jtag::TdoEdge::Fall,
            jtag::TdoEdge::IrCapture,
        ];
        let chain: &[u8] = [&[4, 6][..], &[4, 6], &[4, 6], &[4], &[]][r.usize(..5)];
        let settings = vec![jtag::tdo_edge(edges[r.usize(..3)]), jtag::chain(chain)];
        let mut stack = vec![
            layer(jtag::factory(), settings, None),
            layer(jtagdp::factory(), vec![], Some(0)),
        ];
        stack.extend(adi_and_mem(r, 1));
        stack
    });
    assert!(n.iter().all(|&n| n > 3), "{n:?}");
}

#[test]
fn cjtags_windows_and_checkpoints_give_what_its_pass_does() {
    let wire = |r: &mut fastrand::Rng| {
        let w = sent::cjtag(r);
        spoilt(r, w)
    };
    let n = holds("cJTAG", 12, wire, |r| {
        let settings = vec![
            cjtag::assume_qualified(r.bool()),
            cjtag::start_up(r.u8(..) < 60),
            cjtag::tdo_at_least(Time::ns([0, 0, 30, 60][r.usize(..4)])),
            cjtag::burst_gap(Time::ns([0, 0, 40][r.usize(..3)])),
        ];
        let chain = vec![jtag::chain(&[4, 6])];
        let mut stack = vec![
            layer(cjtag::factory(), settings, None),
            layer(jtag::factory(), chain, Some(0)),
            layer(jtagdp::factory(), vec![], Some(1)),
        ];
        stack.extend(adi_and_mem(r, 2));
        stack
    });
    assert!(n[..4].iter().all(|&n| n > 10), "{n:?}");
}

#[test]
fn a_clocks_windows_and_checkpoints_give_what_its_pass_does() {
    let wire = |r: &mut fastrand::Rng| {
        let w = sent::clock(r);
        spoilt(r, w)
    };
    holds("Clock", 60, wire, |r| {
        let settings = vec![
            ("pause", ns(r.u64(200..5_000))),
            ("gap", ns(r.u64(20..300))),
        ];
        vec![layer(clock::factory(), settings, None)]
    });
}

const RECIPE: &str = r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "swd" } }

[[decode]]
id = "sessions"
decoder = "swd-sessions"
version = 1
inputs = { transfers = { analysis = "swd" } }
"#;

/// Any window derives from the checkpoints of a chain's record as the pass has it.
#[test]
fn a_records_checkpoints_give_what_its_pass_does() {
    let sent: Vec<T> = (0..400u32)
        .map(|k| match k % 3 {
            0 => ap_write(0x4, k),
            1 => ap_read(0xC, k),
            _ => dp_read(0xC, k),
        })
        .collect();
    let mut w = wires(&bits(&sent).0, 20);
    let gap = Span {
        start: w.end / 2,
        end: w.end / 2 + 5_000,
    };
    w.lines.iter_mut().for_each(|l| l.gaps.push(gap));
    let file = tickwave_file(&w, &["SWCLK", "SWDIO"]);
    let rec = Arc::new(Recording::open(Arc::new(file), Cache::new(16 << 20)).unwrap());
    let recipe = Recipe::parse(RECIPE).unwrap();
    let mut options = record::Options::default();
    options.spacing = 1 << 11;
    let write = || record::write_with(&rec, &recipe, &registry(), options).unwrap();
    let written = write();
    assert_eq!(written.record, write().record, "the same each time");
    let checkpoints = &written.chains[0].checkpoints;
    assert!(checkpoints.len() > 10, "{}", checkpoints.len());
    assert_eq!(written.stats.left_out, 0);

    let bound = |keep| {
        let bound = recipe.bind(&registry(), &rec, keep, HostOptions::default());
        bound.unwrap().host
    };
    let mut pass = bound(&[WHOLE]);
    pass.run_until(|_| false).unwrap();
    let mut h = bound(&[]);
    let ids: Vec<AnalysisId> = ["swd", "adi", "sessions"]
        .map(|n| h.index(n).unwrap())
        .to_vec();
    let mut n = 0;
    for (k, (consumed, observed, bytes)) in checkpoints.iter().enumerate() {
        let data = decode_record::decode_checkpoint(bytes, *consumed).unwrap();
        let cut = h
            .checkpoint_from_data(ids[0], *consumed, *observed, &data)
            .unwrap();
        for ahead in [0, 700, 9_000] {
            let start = consumed + ahead;
            let s = Span {
                start,
                end: start + 2_000,
            };
            let d = h.derive_from(ids[0], s, &cut).unwrap();
            n += window_agrees(&mut h, &d, &ids, s, &pass);
        }
        assert!(k == 0 || *consumed > checkpoints[k - 1].0);
    }
    assert!(n > 100, "{n}");
}

/// Stops at its third edge.
struct Stops;

impl WireDecoder for Stops {
    type State = u64;
    type Frame<'a> = ();

    fn definition() -> Definition {
        (**swd::factory().definition()).clone()
    }

    fn bind(_: &Bound) -> Self {
        Self
    }

    fn start(&self, _: Option<Tick>) -> u64 {
        0
    }

    fn read(&self, n: &u64, wire: &mut Wire<'_>) -> Result<(), Stop> {
        let e = wire.next()?;
        match n {
            2 => wire.level_at(0, e.at - 1_000_000).map(drop),
            _ => Ok(()),
        }
    }

    fn take(&self, n: &mut u64, (): (), _: &mut Out<'_>) {
        *n += 1;
    }

    fn cut(&self, _: &mut u64, _: Cut, _: &mut Out<'_>) {}
}

#[test]
fn no_record_is_written_of_a_decoder_that_stops() {
    let w = wires(&bits(&[dp_read(0, 0)]).0, 20);
    let file = tickwave_file(&w, &["SWCLK", "SWDIO"]);
    let rec = Arc::new(Recording::open(Arc::new(file), Cache::new(1 << 20)).unwrap());
    let mut registry = registry();
    registry.decoders[0] = Entry::new("SWD", Factory::frames::<Stops>());
    let e = record::write(&rec, &Recipe::parse(RECIPE).unwrap(), &registry);
    let Err(record::WriteError::Stopped(stop)) = e else {
        panic!("{:?}", e.map(|w| w.stats));
    };
    let third = {
        let mut edges: Vec<Tick> = w.lines.iter().flat_map(|l| l.edges.clone()).collect();
        edges.sort();
        edges.dedup();
        edges[2]
    };
    assert_eq!((&*stop.analysis, stop.at), ("swd", third));
    assert_eq!(stop.reason, Breach::Astray.into());
    let says = stop.to_string();
    assert!(says.starts_with(&format!("swd stopped at tick {third}, ")));
}
