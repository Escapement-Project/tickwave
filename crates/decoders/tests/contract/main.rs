//! Each decoder in one host with itself, on random wires: windows from the checkpoints a pass keeps,
//! in memory and as data, and a chain that goes on from a checkpoint after every step, give what an
//! unbroken pass does. And a pass whose input is cut gives nothing as whole that the longer input
//! lacks.
//!
//! `FROM` and `TO` give the seeds to run, for a longer run than the suite's.

#[path = "../common/mod.rs"]
mod common;
mod sent;

use common::can_wire;
use common::i2c_wire::{Bus, SCL, SDA};
use common::spi_wire;
use common::uart_wire::{N81, Sender};
use common::*;
use escapement_tickwave_decode::recipe::{Entry, Recipe};
use escapement_tickwave_decode::{
    AnalysisId, Bound, Breach, Cut, Definition, Factory, Host, HostOptions, InputSpec, Item,
    Keeping, Out, PULSE_AT_LEAST, Setting, Span, Status, Stop, Tick, Time, Wire, WireDecoder,
    record,
};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_decoders::{
    adiv5, can, cjtag, clock, flash, i2c, jtag, jtagdp, sessions, smbus, spi, swd, uart,
};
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

/// The decoder that a test runs in `f`'s place: itself. `crates/external` runs these tests too, with
/// each decoder in a WASM module.
#[allow(dead_code, reason = "there, its own stands for this one")]
pub fn through(f: Factory) -> Factory {
    f
}

fn host(w: &Few<Wires>, stack: Stack, keep: Vec<Span>) -> (Host, Vec<AnalysisId>) {
    let mut h = Host::default();
    let mut ids: Vec<AnalysisId> = vec![];
    for l in stack {
        let input = match l.on {
            None => wire(w.clone(), None),
            Some(up) => InputSpec::Upstream(ids[up]),
        };
        let n = l.factory.definition().name.clone();
        let a = h.add(
            n,
            crate::through(l.factory),
            input,
            &l.settings,
            keep.clone(),
        );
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

/// The seeds to run, `seeds` where `FROM` and `TO` don't say.
fn seeds_of(seeds: std::ops::Range<u64>) -> std::ops::Range<u64> {
    let of = |name: &str| std::env::var(name).ok().and_then(|v| v.parse().ok());
    of("FROM").unwrap_or(seeds.start)..of("TO").unwrap_or(seeds.end)
}

/// Runs `seeds` wires of `wire` through the stack `stack` gives, whole, in windows and restored, and
/// a third as many more with short pulses put in and ignored. How many items each of its decoders gave
/// of the first.
fn holds(
    what: &str,
    seeds: u64,
    wire: fn(&mut fastrand::Rng) -> Wires,
    stack: fn(&mut fastrand::Rng) -> Stack,
) -> Vec<usize> {
    let n = holds_each(what, 0..seeds, 0, wire, stack);
    let ignoring = format!("{what}, short pulses ignored");
    let more = seeds..seeds + seeds.div_ceil(3);
    holds_each(&ignoring, more, 6, wire, stack);
    n
}

/// `holds`, each wire with pulses put in where `least` isn't 0, and those shorter than some ticks up
/// to so many ignored.
fn holds_each(
    what: &str,
    seeds: std::ops::Range<u64>,
    least: Tick,
    wire: fn(&mut fastrand::Rng) -> Wires,
    stack: fn(&mut fastrand::Rng) -> Stack,
) -> Vec<usize> {
    let seeds = seeds_of(seeds);
    let (mut n, mut in_windows, mut restored) = (vec![], 0, 0);
    for seed in seeds {
        let mut r = fastrand::Rng::with_seed(seed);
        let (mut of, mut ignored) = (wire(&mut r), None);
        if least > 0 {
            let least = r.i64(2..=least);
            of = pulsed(&mut r, of, least);
            ignored = Some((PULSE_AT_LEAST, ns(least as u64)));
        }
        let w = Few {
            of,
            most: [1, 5, 17, 60, 256][r.usize(..5)],
        };
        let end = w.of.end;
        let settings = r.u64(..);
        let stack = || {
            let mut stack = stack(&mut fastrand::Rng::with_seed(settings));
            // One that judges its pulses itself has the setting its stack gives it.
            if !stack[0].factory.definition().judges_pulses {
                stack[0].settings.extend(ignored.clone());
            }
            stack
        };

        let (mut pass, ids) = host(&w, stack(), vec![WHOLE]);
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
        let (mut kept, _) = host(&w, stack(), vec![WHOLE]);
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

        let (mut h, _) = host(&w, stack(), vec![]);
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
            if let Some((consumed, edges, cut)) = at.checked_sub(1).map(|k| &data[k]) {
                let cut = h.checkpoint_from_data(ids[0], *consumed, *edges, cut);
                let d = h.derive_from(ids[0], s, &cut.unwrap()).unwrap();
                in_windows += window_agrees(&mut h, &d, &ids, s, &pass);
            }
        }
    }
    println!("{what}: {n:?} items, {in_windows} in windows, {restored} checkpoints gone on from");
    n
}

/// Cuts `seeds` wires of `wire` short, each at a few places, by the recording's end and by a gap, and
/// runs them through the stack `stack` gives. An item given as whole must be one the longer input
/// gives too, but for one from where the decoder is `in_doubt`. A summary is of the input so far, so
/// its kinds are left out.
fn cut_short(
    what: &str,
    seeds: u64,
    wire: fn(&mut fastrand::Rng) -> Wires,
    stack: fn(&mut fastrand::Rng) -> Stack,
    in_doubt: fn(&Wires, Tick) -> Option<Tick>,
) {
    let mut whole_ones = 0;
    for seed in seeds_of(0..seeds) {
        let mut r = fastrand::Rng::with_seed(seed);
        let w = Few {
            of: wire(&mut r),
            most: 256,
        };
        let edges = w.of.lines.iter().flat_map(|l| l.edges.iter().copied());
        let changes: Vec<Tick> = edges.filter(|&e| e + 2 < w.of.end).collect();
        if changes.is_empty() {
            continue;
        }
        let settings = r.u64(..);
        let run = |w: &Few<Wires>| {
            let stack = stack(&mut fastrand::Rng::with_seed(settings));
            let (mut h, ids) = host(w, stack, vec![WHOLE]);
            h.run_until(|_| false).unwrap();
            (h, ids)
        };
        let (pass, ids) = run(&w);
        for k in 0..8 {
            let at = changes[r.usize(..changes.len())] + r.i64(0..3);
            let mut short = w.clone();
            short.of.end = at;
            if k % 2 == 1 {
                // The gap lasts to the end, but for a tick in which nothing happens.
                for l in &mut short.of.lines {
                    l.edges.retain(|&e| e < at);
                    l.gaps.retain(|g| g.start < at);
                    match l.gaps.iter_mut().find(|g| g.end >= at) {
                        Some(g) => g.end = at + 10,
                        None => l.gaps.push(Span {
                            start: at,
                            end: at + 10,
                        }),
                    }
                }
                short.of.end = at + 11;
            }
            let (early, _) = run(&short);
            let doubt = in_doubt(&w.of, at).unwrap_or(Tick::MAX);
            for &a in &ids {
                let (schema, whole) = (&early.definition(a).schema, pass.store(a).items());
                let claimed = early.store(a).items().values().filter(|i| {
                    let summary = schema.kind(i.id.kind).is_some_and(|k| k.summary);
                    i.status == Some(Status::Complete)
                        && i.cut.is_none()
                        && !summary
                        && i.start < doubt
                });
                for i in claimed {
                    whole_ones += 1;
                    let by = ["the end", "a gap"][k % 2];
                    assert!(
                        whole.contains_key(&i.id),
                        "{what}, seed {seed}, cut at {at} by {by}: {i:?}"
                    );
                }
            }
        }
    }
    assert!(whole_ones > 100, "{what}: {whole_ones}");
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

/// Lines put away from their level for fewer than `least` ticks here and there.
fn pulsed(r: &mut fastrand::Rng, mut w: Wires, least: Tick) -> Wires {
    for l in &mut w.lines {
        for _ in 0..r.usize(0..=20) {
            let at = r.i64(1..=w.end.max(1));
            l.edges.extend([at, at + r.i64(1..least)]);
        }
        l.edges.sort_unstable();
        // Two at one tick are none.
        let mut once: Vec<Tick> = vec![];
        for &e in &l.edges {
            if once.pop_if(|last| *last == e).is_none() {
                once.push(e);
            }
        }
        l.edges = once;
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

/// Frames of both formats, broken ones and flags among them, at a few ticks a bit or many.
fn can_bus(r: &mut fastrand::Rng) -> Wires {
    let bit = [[2000.0, 500.0], [400.0, 57.0], [100.0, 50.0]][r.usize(..3)];
    let mut bus = can_wire::Bus::new(bit, 12.0);
    for _ in 0..r.usize(2..25) {
        let f = can_wire::random(r, true);
        match r.u8(0..10) {
            0 => bus.broken(&f, r.usize(1..40), r.f64() * 13.0),
            1 => {
                bus.send(&f);
                bus.at -= r.f64() * 3.0 * bit[0];
                bus.hold(false, 6.0);
                bus.idle(r.f64() * 14.0);
            }
            2 => bus.bits(&f.bits(false).0),
            _ => bus.send(&f),
        }
        bus.idle([0.0, 0.0, r.f64() * 20.0][r.usize(..3)]);
    }
    let w = bus.wires(2.0);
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
    let b = bits(&transfers(r)).0;
    // Half start where the session does, and half somewhere in its first transfers.
    let from = if r.bool() {
        0
    } else {
        r.usize(..100.min(b.len()))
    };
    let w = wires(&b[from..], r.i64(2..=20));
    spoilt(r, w)
}

/// Where SWD can still take a transfer cut from the input's last stretch for another, with more of it:
/// the stretch's start, where it has few of the clock's rises. A first transfer in doubt begins among
/// its first 52, and two more follow it, each after 50 idle bits at most.
fn swd_in_doubt(w: &Wires, cut: Tick) -> Option<Tick> {
    let gaps = w.lines.iter().flat_map(|l| &l.gaps);
    let from = gaps.map(|g| g.end).filter(|&t| t < cut).max().unwrap_or(0);
    let edges = w.lines[0].edges.iter();
    let rises = edges.filter(|&&e| from <= e && e < cut).count() / 2;
    (rises <= 4 * 52 + 2 * 50).then_some(from)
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

fn can_layers(r: &mut fastrand::Rng) -> Stack {
    let bit = [[2000.0, 500.0], [400.0, 57.0], [100.0, 50.0]][r.usize(..3)];
    vec![layer(can::factory(), can_wire::rates(bit), None)]
}

#[test]
fn cans_windows_and_checkpoints_give_what_its_pass_does() {
    let n = holds("CAN", 60, can_bus, can_layers);
    assert!(n[0] > 500, "{n:?}");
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

#[test]
fn spis_windows_and_checkpoints_give_what_its_pass_does() {
    let wire = |r: &mut fastrand::Rng| {
        let w = spi_wire::mixed(r);
        match r.bool() {
            true => w,
            false => perturb(r, w),
        }
    };
    let n = holds("SPI", 120, wire, |r| {
        let name = |n: &str| Setting::Name(n.to_owned().into());
        let mode = ["measured", "measured", "0", "1", "2", "3"][r.usize(..6)];
        let together = ["measured", "flash commands", "always"][r.usize(..3)];
        let settings = vec![
            ("mode", name(mode)),
            ("bits", Setting::Int([8, 8, 16, 32][r.usize(..4)])),
            ("active_high", Setting::Flag(r.u8(..4) == 0)),
            ("together", name(together)),
        ];
        // Flash commands have 8 bits.
        let settings = match together {
            "flash commands" => settings.into_iter().filter(|s| s.0 != "bits").collect(),
            _ => settings,
        };
        vec![layer(spi::factory(), settings, None)]
    });
    assert!(n[0] > 2_000, "{n:?}");
}

/// A flash's traffic, a third of it with edges dropped and added.
fn flash_wire(r: &mut fastrand::Rng) -> Wires {
    let w = sent::flash(r);
    match r.u8(0..3) {
        0 => perturb(r, w),
        _ => w,
    }
}

#[test]
fn a_flashs_windows_and_checkpoints_give_what_its_pass_does() {
    let n = holds("flash", 120, flash_wire, |r| {
        let name = |of: &str| Setting::Name(of.to_owned().into());
        let address = name(["by the commands", "3 bytes", "4 bytes"][r.usize(..3)]);
        let together = vec![("together", name("flash commands"))];
        vec![
            layer(spi::factory(), together, None),
            layer(flash::factory(), vec![("address", address)], Some(0)),
        ]
    });
    assert!(n[1] > 800, "{n:?}");
}

/// SMBus messages, a third of them with edges dropped and added.
fn smbus_wire(r: &mut fastrand::Rng) -> Wires {
    let w = sent::smbus(r);
    match r.u8(..3) {
        0 => perturb(r, w),
        _ => w,
    }
}

#[test]
fn smbuss_windows_and_checkpoints_give_what_its_pass_does() {
    let n = holds("SMBus", 120, smbus_wire, |r| {
        let name = |of: &[&'static str], k: usize| Setting::Name(of[k].into());
        let pec = name(&["not said", "none", "listed", "all"], r.usize(..4));
        let blocks = name(&["not said", "none", "listed"], r.usize(..3));
        let settings = vec![
            ("pec", pec),
            ("pec_devices", Setting::List(vec![0x0B])),
            ("blocks", blocks),
            ("block_commands", Setting::List((0x0B00..0x0B80).collect())),
        ];
        vec![
            layer(i2c::factory(), vec![], None),
            layer(smbus::factory(), settings, Some(0)),
        ]
    });
    assert!(n[1] > 800, "{n:?}");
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

/// SWD, ADIv5 and MEM-AP on it, and its sessions.
fn swd_layers(r: &mut fastrand::Rng) -> Stack {
    let settings = vec![swd::orundetect(r.bool()), swd::turnaround(r.u8(1..=2))];
    let pauses = vec![
        ("pause", ns(r.u64(20..2_000))),
        ("stretch", ns(r.u64(1..30))),
    ];
    let mut stack = vec![layer(swd::factory(), settings, None)];
    stack.extend(adi_and_mem(r, 0));
    stack.push(layer(sessions::factory(), pauses, Some(0)));
    stack
}

#[test]
fn swds_windows_and_checkpoints_give_what_its_pass_does() {
    holds("SWD", 60, swd_wire, swd_layers);
}

/// JTAG, its Debug Port, ADIv5 and MEM-AP.
fn jtag_layers(r: &mut fastrand::Rng) -> Stack {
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
}

#[test]
fn jtags_windows_and_checkpoints_give_what_its_pass_does() {
    let wire = |r: &mut fastrand::Rng| {
        let w = sent::jtag(r);
        spoilt(r, w)
    };
    let n = holds("JTAG", 60, wire, jtag_layers);
    assert!(n.iter().all(|&n| n > 3), "{n:?}");
}

/// cJTAG with JTAG's stack on it.
fn cjtag_layers(r: &mut fastrand::Rng) -> Stack {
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
}

#[test]
fn cjtags_windows_and_checkpoints_give_what_its_pass_does() {
    let wire = |r: &mut fastrand::Rng| {
        let w = sent::cjtag(r);
        spoilt(r, w)
    };
    let n = holds("cJTAG", 12, wire, cjtag_layers);
    assert!(n[..4].iter().all(|&n| n > 10), "{n:?}");
}

#[test]
fn an_input_cut_short_gives_nothing_as_whole_that_the_longer_one_lacks() {
    // At the rate given: one measured from less of the line can be another.
    cut_short(
        "UART",
        60,
        uart_wire,
        |r| {
            let baud = [115_207_373, 303_030_303, 25_000_000][r.usize(..3)];
            vec![layer(
                uart::factory(),
                vec![("baud", Setting::Int(baud))],
                None,
            )]
        },
        |_, _| None,
    );
    cut_short("SWD", 60, swd_wire, swd_layers, swd_in_doubt);
    cut_short("CAN", 60, can_bus, can_layers, |_, _| None);
    let wire = |r: &mut fastrand::Rng| {
        let w = sent::jtag(r);
        spoilt(r, w)
    };
    cut_short("JTAG", 60, wire, jtag_layers, |_, _| None);
    let wire = |r: &mut fastrand::Rng| {
        let w = sent::cjtag(r);
        spoilt(r, w)
    };
    cut_short("cJTAG", 6, wire, cjtag_layers, |_, _| None);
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
    a_record_gives_its_pass(None);
}

/// So it is with short pulses ignored, which the record's settings say.
#[test]
fn a_record_with_short_pulses_ignored_gives_what_its_pass_does() {
    a_record_gives_its_pass(Some(3));
}

fn a_record_gives_its_pass(least: Option<Tick>) {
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
    if let Some(least) = least {
        w = pulsed(&mut fastrand::Rng::with_seed(3), w, least);
        let kept = |e: &Tick| !(gap.start..=gap.end).contains(e);
        w.lines.iter_mut().for_each(|l| l.edges.retain(kept));
    }
    w.lines.iter_mut().for_each(|l| l.gaps.push(gap));
    let file = tickwave_file(&w, &["SWCLK", "SWDIO"]);
    let rec = Arc::new(Recording::open(Arc::new(file), Cache::new(16 << 20)).unwrap());
    let mut recipe = Recipe::parse(RECIPE).unwrap();
    if let Some(least) = least {
        let ignored = (PULSE_AT_LEAST.to_owned(), ns(least as u64));
        recipe.analyses[0].settings.push(ignored);
    }
    let mut options = record::Options::default();
    options.spacing = 1 << 11;
    let write = || record::write_with(&rec, &recipe, &registry(), options).unwrap();
    let written = write();
    assert_eq!(written.record, write().record, "the same each time");
    let said = |n: &str| {
        (written.head.analyses[0].settings.iter()).find_map(|s| (s.0 == n).then_some(&s.1))
    };
    let ignored = least.map(decode_record::Setting::Time);
    assert_eq!(
        said(PULSE_AT_LEAST),
        ignored.as_ref(),
        "held only where given"
    );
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
    for (k, (consumed, edges, bytes)) in checkpoints.iter().enumerate() {
        let data = decode_record::decode_checkpoint(bytes, *consumed).unwrap();
        let cut = h
            .checkpoint_from_data(ids[0], *consumed, *edges, &data)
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

    fn bind(_: &Bound) -> Result<Self, escapement_tickwave_decode::Refusal> {
        Ok(Self)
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
