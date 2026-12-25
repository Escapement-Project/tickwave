//! Each reference decoder stack, run through the host on seeded random wires: clocked lines with
//! random data, coincident edges, gaps anywhere, empty windows and an end anywhere. Reading never
//! panics, and the host admits every batch, which it checks against every rule.

mod common;

use common::i2c_wire::Bus;
use common::spi_wire;
use common::uart_wire::{Format, PARITIES, Sender, baud};
use common::*;
use escapement_tickwave_decode::{AnalysisId, Host, InputSpec, Setting, Span, Tick, Time};
use escapement_tickwave_decoders::{adiv5, cjtag, clock, i2c, jtag, jtagdp, smbus, spi, swd, uart};
use std::panic::{AssertUnwindSafe, catch_unwind};

const CASES: u64 = 2000;

/// A clock and `data` other lines, on a coarse grid so that edges on different lines often fall
/// at one tick, with the clock's period, phases and stalls random.
fn clocked(r: &mut fastrand::Rng, data: usize) -> Wires {
    let grid = r.i64(1..=4);
    let clocks = r.usize(0..=160);
    let mut lines = vec![Line {
        initial: r.bool(),
        ..Line::default()
    }];
    let mut at = r.i64(0..=20) * grid;
    for _ in 0..clocks {
        at += r.i64(1..=6) * grid;
        lines[0].edges.push(at);
        if r.u8(..) < 8 {
            at += r.i64(10..=200) * grid;
        }
    }
    let span = at + r.i64(1..=40) * grid;
    for _ in 0..data {
        let mut l = Line {
            initial: r.bool(),
            ..Line::default()
        };
        let n = r.usize(0..=clocks.max(1) * 2);
        l.edges = (0..n).map(|_| r.i64(0..=span / grid) * grid).collect();
        l.edges.sort_unstable();
        l.edges.dedup();
        lines.push(l);
    }
    Wires {
        lines,
        end: span,
        reversed: r.bool(),
    }
}

/// Edges dropped and added, gaps put anywhere, and the end moved, so that what was valid is cut
/// anywhere.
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
        let mut gaps = vec![];
        let mut at = 0;
        for _ in 0..r.usize(0..=3) {
            let start = at + r.i64(0..=span / 4 + 1);
            let end = start + r.i64(1..=span / 8 + 2);
            gaps.push(Span { start, end });
            at = end + 1;
        }
        l.gaps = gaps;
    }
    if r.bool() {
        w.end = r.i64(1..=span + 10);
    }
    w
}

/// The ticks of its input the source gives at a time, from one to more than there are, and a local
/// start now and then.
fn reading(r: &mut fastrand::Rng, w: &Wires) -> (usize, Option<Tick>) {
    let most = [1, r.usize(1..=16), r.usize(1..=2000), usize::MAX][r.usize(..4)];
    let local = (r.u8(..) < 40).then(|| r.i64(0..=w.end.max(1) + 100));
    (most, local)
}

/// Runs `cases` random cases from `seed`, each building a host with `build` and running it to
/// the end. A panic or a refused batch names its seed and case.
fn cases(seed: u64, build: impl Fn(&mut fastrand::Rng) -> (Host, Vec<AnalysisId>)) -> Reached {
    let mut r = fastrand::Rng::with_seed(seed);
    let mut reached = Reached::default();
    for case in 0..CASES {
        let mut cr = fastrand::Rng::with_seed(r.u64(..));
        let (mut h, analyses) = build(&mut cr);
        let ran = catch_unwind(AssertUnwindSafe(|| h.run_until(|_| false)));
        let ran = match ran {
            Ok(ran) => ran,
            Err(_) => panic!("seed {seed}, case {case}: a panic"),
        };
        if let Err(why) = ran {
            panic!("seed {seed}, case {case}: refused: {why:?}");
        }
        assert!(
            h.finished(analyses[0]).is_some(),
            "seed {seed}, case {case}: the wire analysis did not finish"
        );
        for (k, &a) in analyses.iter().enumerate() {
            let c = h.store(a).counts;
            reached.items[k] += c.opens;
            reached.incomplete[k] += c.incomplete;
            reached.lost[k] += u64::from(!h.lost(a).is_empty());
            // The host closes what a decoder forgets, and says so.
            assert_eq!(h.stopped(a), None, "seed {seed}, case {case}");
            assert_eq!(h.left_open(a).1, 0, "seed {seed}, case {case}");
        }
    }
    reached
}

/// What the cases reached, by analysis: items, items closed incomplete, and cases with lost
/// input, so that a generator that stopped reaching the decoders shows.
#[derive(Debug, Default)]
struct Reached {
    items: [u64; 3],
    incomplete: [u64; 3],
    lost: [u64; 3],
}

fn swd_stack(
    of: Wires,
    most: usize,
    local: Option<Tick>,
    turnaround: u8,
    orundetect: bool,
) -> (Host, Vec<AnalysisId>) {
    let mut h = Host::default();
    let set = [swd::turnaround(turnaround), swd::orundetect(orundetect)];
    let (factory, input) = (swd::factory(), wire(Few { of, most }, local));
    let s = add(&mut h, "swd", factory, input, &set);
    let (factory, input) = (adiv5::adi_factory(), InputSpec::Upstream(s));
    let a = add(&mut h, "adi", factory, input, &[]);
    let (factory, input) = (adiv5::mem_factory(), InputSpec::Upstream(a));
    let m = add(&mut h, "mem", factory, input, &[]);
    (h, vec![s, a, m])
}

fn uart_host(
    of: Wires,
    most: usize,
    local: Option<Tick>,
    settings: &[(&str, Setting)],
) -> (Host, AnalysisId) {
    let mut h = Host::default();
    let (factory, input) = (uart::factory(), wire(Few { of, most }, local));
    let u = add(&mut h, "uart", factory, input, settings);
    (h, u)
}

fn i2c_stack(
    input: InputSpec,
    settings: &[(&str, Setting)],
    smbus: &[(&str, Setting)],
) -> (Host, Vec<AnalysisId>) {
    let mut h = Host::default();
    let i = add(&mut h, "i2c", i2c::factory(), input, settings);
    let (factory, input) = (smbus::factory(), InputSpec::Upstream(i));
    let s = add(&mut h, "smbus", factory, input, smbus);
    (h, vec![i, s])
}

fn spi_host(input: InputSpec, settings: &[(&str, Setting)]) -> (Host, AnalysisId) {
    let mut h = Host::default();
    let a = add(&mut h, "spi", spi::factory(), input, settings);
    (h, a)
}

/// JTAG, and where `dap` JTAG-DP and ADIv5 on it.
fn jtag_stack(
    input: InputSpec,
    settings: &[(&str, Setting)],
    dap: bool,
) -> (Host, Vec<AnalysisId>) {
    let mut h = Host::default();
    let j = add(&mut h, "jtag", jtag::factory(), input, settings);
    if !dap {
        return (h, vec![j]);
    }
    let (factory, input) = (jtagdp::factory(), InputSpec::Upstream(j));
    let dp = add(&mut h, "dp", factory, input, &[]);
    let (factory, input) = (adiv5::adi_factory(), InputSpec::Upstream(dp));
    let a = add(&mut h, "adi", factory, input, &[]);
    (h, vec![j, dp, a])
}

fn cjtag_host(input: InputSpec, settings: &[(&str, Setting)]) -> (Host, Vec<AnalysisId>) {
    let mut h = Host::default();
    let c = add(&mut h, "cjtag", cjtag::factory(), input, settings);
    let (factory, input) = (jtag::factory(), InputSpec::Upstream(c));
    let j = add(&mut h, "jtag", factory, input, &[]);
    (h, vec![c, j])
}

fn clock_host(input: InputSpec, settings: &[(&str, Setting)]) -> (Host, AnalysisId) {
    let mut h = Host::default();
    let c = add(&mut h, "clock", clock::factory(), input, settings);
    (h, c)
}

/// The fuzz targets' first finding: every stack, started locally past the end of its input, closed
/// what it held at the input's end, before it started.
#[test]
fn a_local_start_past_the_end_of_the_input_finishes_cleanly() {
    let empty = |ports| Wires {
        lines: vec![Line::default(); ports],
        end: 1,
        reversed: false,
    };
    let (h, a) = swd_stack(empty(2), 256, Some(9_735), 1, false);
    let mut hosts = vec![(h, a[0])];
    let (h, a) = jtag_stack(wire(empty(4), Some(1_279)), &[], false);
    hosts.push((h, a[0]));
    let (h, a) = cjtag_host(wire(empty(2), Some(65_535)), &[]);
    hosts.push((h, a[0]));
    hosts.push(uart_host(empty(1), 256, Some(1_279), &[]));
    let (h, a) = i2c_stack(wire(empty(2), Some(9_735)), &[], &[]);
    hosts.push((h, a[0]));
    hosts.push(spi_host(wire(empty(10), Some(9_735)), &[]));
    hosts.push(clock_host(wire(empty(1), Some(1_279)), &[]));
    for (mut h, root) in hosts {
        h.run_until(|_| false).unwrap();
        assert!(h.finished(root).is_some());
    }
}

#[test]
fn swd_with_adiv5_and_mem_ap_never_panics_and_never_breaks_a_rule() {
    let reached = cases(0x5d_0001, |r| {
        let w = if r.bool() {
            clocked(r, 1)
        } else {
            let transfers: Vec<T> = (0..r.usize(0..=12))
                .map(|_| {
                    let addr = r.u8(0..4) * 4;
                    let data = r.u32(..);
                    match r.u8(0..4) {
                        0 => dp_write(addr, data),
                        1 => dp_read(addr, data),
                        2 => ap_write(addr, data),
                        _ => ap_read(addr, data),
                    }
                })
                .collect();
            let (bits, _) = bits(&transfers);
            let period = r.i64(2..=20);
            perturb(r, wires(&bits, period))
        };
        let (most, local) = reading(r, &w);
        swd_stack(w, most, local, r.u8(1..=4), r.bool())
    });
    assert!(reached.items.iter().all(|&n| n > 0), "{reached:?}");
}

#[test]
fn jtag_never_panics_and_never_breaks_a_rule() {
    let reached = cases(0x1a_0002, |r| {
        let w = clocked(r, 3);
        let w = if r.bool() { perturb(r, w) } else { w };
        let (most, local) = reading(r, &w);
        let edge = [
            jtag::TdoEdge::Rise,
            jtag::TdoEdge::Fall,
            jtag::TdoEdge::IrCapture,
        ][r.usize(..3)];
        // Short chains, which random IR scans fit now and then; with a 4-bit TAP nearest TDO,
        // JTAG-DP and ADIv5 stacked on it.
        let chain: &[u8] = [&[][..], &[1], &[2, 1], &[1, 1, 1], &[4], &[4, 1]][r.usize(..6)];
        let settings = [jtag::tdo_edge(edge), jtag::chain(chain)];
        let input = match r.bool() {
            true => wire(Few { of: w, most }, local),
            false => {
                let (wires, ports) = (w, vec![jtag::TDO]);
                let of = Without { wires, ports };
                wire(Few { of, most }, local)
            }
        };
        jtag_stack(input, &settings, chain.first() == Some(&4))
    });
    assert!(reached.items[0] > 0, "{reached:?}");
}

#[test]
fn cjtag_with_jtag_over_it_never_panics_and_never_breaks_a_rule() {
    let reached = cases(0xc1_0003, |r| {
        let w = clocked(r, 1);
        let w = if r.bool() { perturb(r, w) } else { w };
        let (most, local) = reading(r, &w);
        let settings = [cjtag::assume_qualified(r.bool()), cjtag::start_up(r.bool())];
        cjtag_host(wire(Few { of: w, most }, local), &settings)
    });
    assert!(reached.items[..2].iter().all(|&n| n > 0), "{reached:?}");
}

#[test]
fn uart_never_panics_and_never_breaks_a_rule() {
    let reached = cases(0x0a_0004, |r| {
        let f = Format {
            data: r.u32(5..=9),
            parity: PARITIES[r.usize(..5)],
            stop: ["1", "1.5", "2"][r.usize(..3)],
            msb_first: r.bool(),
            inverted: r.bool(),
        };
        let bit = [0.7, 1.7, 3.3, 8.68, 40.0][r.usize(..5)];
        let w = if r.bool() {
            clocked(r, 0)
        } else {
            let mut s = Sender::new(f, bit, r.f64() * 12.0);
            for _ in 0..r.usize(0..=80) {
                s.byte(r.u16(..1 << f.data));
                s.idle((r.f64() * 20.0 - 10.0).max(0.0));
            }
            perturb(r, s.wires(2.0))
        };
        let rate = match r.u8(0..8) {
            0 => Setting::Int(1),
            // The fastest it takes.
            _ if bit < 2.0 => Setting::Int(500_000_000),
            _ => baud(bit),
        };
        let mut settings = f.settings(rate);
        settings.push(("measure", Setting::Flag(r.u8(0..4) == 0)));
        let (most, local) = reading(r, &w);
        let (h, u) = uart_host(w, most, local, &settings);
        (h, vec![u])
    });
    assert!(reached.items[0] > 0, "{reached:?}");
}

#[test]
fn i2c_with_smbus_never_panics_and_never_breaks_a_rule() {
    let reached = cases(0x12_0006, |r| {
        let w = if r.bool() {
            clocked(r, 1)
        } else {
            let mut b = Bus::new(r.i64(1..50), r.i64(1..=20));
            b.after = r.i64(0..=2 * b.quarter);
            for _ in 0..r.usize(0..=6) {
                b.start();
                // Any byte, or a host's or an alert's address, or a small count.
                let any = [r.u8(..), 0x10, 0x19, 1][r.usize(..4)];
                b.byte(any, r.bool());
                (0..r.usize(0..=4)).for_each(|_| b.byte([r.u8(..), 2][r.usize(..2)], r.bool()));
                (0..r.usize(0..=8) / 4).for_each(|_| b.bit(r.bool()));
                if r.bool() {
                    b.stop();
                }
            }
            perturb(r, b.wires(20))
        };
        let (most, local) = reading(r, &w);
        let ns = |t: u64| Setting::Time(Time::ns(t));
        let settings = [("pulse", ns(r.u64(0..12))), ("held", ns(r.u64(0..100)))];
        let pec = ["not said", "none", "listed", "all"][r.usize(..4)];
        let pec = [("pec", Setting::Name(pec.into()))];
        i2c_stack(wire(Few { of: w, most }, local), &settings, &pec)
    });
    assert!(reached.items[0] > 20_000, "{reached:?}");
    assert!(reached.items[1] > 2_000, "{reached:?}");
    assert!(reached.incomplete[0] > 1_000, "{reached:?}");
    assert!(reached.lost[0] > 500, "{reached:?}");
}

/// On 2, 4 and 8 lines, or one of two, with a select and without, whatever its settings.
#[test]
fn spi_never_panics_and_never_breaks_a_rule() {
    let reached = cases(0x59_0007, |r| {
        let lines = [2, 2, 4, 8][r.usize(..4)];
        let w = match r.u8(..4) {
            0 => clocked(r, 9),
            _ => {
                let w = spi_wire::mixed(r);
                perturb(r, w)
            }
        };
        let mut left = spi_wire::past(lines);
        if r.bool() {
            left.push(spi_wire::CS as u8);
        }
        let one = lines == 2 && r.u8(..4) == 0;
        if one {
            left.push([spi::MOSI, spi::MISO][r.usize(..2)]);
        }
        let name = |n: &str| Setting::Name(n.to_owned().into());
        let together = match one {
            true => "measured",
            false => ["measured", "flash commands", "always"][r.usize(..3)],
        };
        // Whole on any of the lines, and any size where words come on one.
        let bits = match (together, lines) {
            ("flash commands", _) => 8,
            ("measured", 2) => r.i64(4..=32),
            _ => 8 * r.i64(1..=4),
        };
        let settings = [
            ("mode", name(["measured", "0", "1", "2", "3"][r.usize(..5)])),
            ("bits", Setting::Int(bits)),
            ("lsb_first", Setting::Flag(r.bool())),
            ("active_high", Setting::Flag(r.u8(..4) == 0)),
            ("together", name(together)),
        ];
        let (most, local) = reading(r, &w);
        let source = Few {
            of: Without {
                wires: w,
                ports: left,
            },
            most,
        };
        let (h, a) = spi_host(wire(source, local), &settings);
        (h, vec![a])
    });
    assert!(reached.items[0] > 20_000, "{reached:?}");
    assert!(reached.incomplete[0] > 1_000, "{reached:?}");
}

#[test]
fn a_clock_never_panics_and_never_breaks_a_rule() {
    let reached = cases(0xc1_0005, |r| {
        let w = clocked(r, 0);
        let w = if r.bool() { perturb(r, w) } else { w };
        let (most, local) = reading(r, &w);
        let ns = |t: u64| Setting::Time(Time::ns(t));
        let settings = [("pause", ns(r.u64(1..200))), ("gap", ns(r.u64(1..20)))];
        let (h, c) = clock_host(wire(Few { of: w, most }, local), &settings);
        (h, vec![c])
    });
    assert!(reached.items[0] > 0, "{reached:?}");
}
