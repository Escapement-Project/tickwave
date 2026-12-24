//! Each reference decoder stack, run through the host on seeded random wires: clocked lines with
//! random data, coincident edges, gaps anywhere, empty windows and an end anywhere. Reading never
//! panics, and the host admits every batch, which it checks against every rule.

mod common;

use common::uart_wire::{Format, PARITIES, Sender, baud};
use common::*;
use escapement_tickwave_decode::contract::run;
use escapement_tickwave_decode::{AnalysisId, Host, InputSpec, Setting, Span, Tick, name};
use escapement_tickwave_decoders::{adiv5, cjtag, jtag, jtagdp, swd, uart};
use std::panic::{AssertUnwindSafe, catch_unwind};

const CASES: u64 = 2000;

fn all() -> Vec<Span> {
    vec![Span {
        start: Tick::MIN,
        end: Tick::MAX,
    }]
}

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

/// A window from one tick to more than the whole input, and a local start now and then.
fn reading(r: &mut fastrand::Rng, w: &Wires) -> (Tick, Option<Tick>) {
    let window = match r.u8(0..4) {
        0 => 1,
        1 => r.i64(1..=16),
        2 => r.i64(1..=2000),
        _ => 1 << 40,
    };
    let local = (r.u8(..) < 40).then(|| r.i64(0..=w.end.max(1) + 100));
    (window, local)
}

/// For a decoder on the contract, which has no window of its own: the ticks of its input the source
/// gives at a time, from one to more than there are, and a local start now and then.
fn reading_few(r: &mut fastrand::Rng, w: &Wires) -> (usize, Option<Tick>) {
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
            // The host closes what a decoder on the contract forgets, and says so.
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
    w: Wires,
    most: usize,
    local: Option<Tick>,
    turnaround: u8,
    orundetect: bool,
) -> (Host, Vec<AnalysisId>) {
    let mut h = Host::default();
    let s = h
        .add(
            name("swd"),
            swd::definition(),
            InputSpec::Wire {
                source: Box::new(Few { of: w, most }),
                local,
            },
            run::edges::<swd::Swd>().factory,
            &[swd::turnaround(turnaround), swd::orundetect(orundetect)],
            all(),
        )
        .unwrap();
    let a = h
        .add(
            name("adi"),
            adiv5::adi_definition(),
            InputSpec::Upstream(s),
            run::items::<adiv5::Adi>().factory,
            &[],
            all(),
        )
        .unwrap();
    let m = h
        .add(
            name("mem"),
            adiv5::mem_definition(),
            InputSpec::Upstream(a),
            run::items::<adiv5::Mem>().factory,
            &[],
            all(),
        )
        .unwrap();
    (h, vec![s, a, m])
}

fn uart_host(
    w: Wires,
    most: usize,
    local: Option<Tick>,
    settings: &[(&str, Setting)],
) -> (Host, AnalysisId) {
    let mut h = Host::default();
    let u = h
        .add(
            name("uart"),
            uart::definition(),
            InputSpec::Wire {
                source: Box::new(Few { of: w, most }),
                local,
            },
            run::frames::<uart::Uart>().factory,
            settings,
            all(),
        )
        .unwrap();
    (h, u)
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
    let mut h = Host::default();
    let j = h
        .add(
            name("jtag"),
            jtag::definition(),
            InputSpec::Wire {
                source: Box::new(empty(4)),
                local: Some(1_279),
            },
            jtag::Jtag::factory(1_150),
            &[],
            all(),
        )
        .unwrap();
    hosts.push((h, j));
    let mut h = Host::default();
    let c = h
        .add(
            name("cjtag"),
            cjtag::definition(),
            InputSpec::Wire {
                source: Box::new(empty(2)),
                local: Some(65_535),
            },
            cjtag::Cjtag::factory(65_535),
            &[],
            all(),
        )
        .unwrap();
    h.add(
        name("jtag"),
        jtag::definition(),
        InputSpec::Upstream(c),
        jtag::Jtag::factory(1 << 16),
        &[],
        all(),
    )
    .unwrap();
    hosts.push((h, c));
    hosts.push(uart_host(empty(1), 256, Some(1_279), &[]));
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
        let (most, local) = reading_few(r, &w);
        swd_stack(w, most, local, r.u8(1..=4), r.bool())
    });
    assert!(reached.items.iter().all(|&n| n > 0), "{reached:?}");
}

#[test]
fn jtag_never_panics_and_never_breaks_a_rule() {
    let reached = cases(0x1a_0002, |r| {
        let w = clocked(r, 3);
        let w = if r.bool() { perturb(r, w) } else { w };
        let (window, local) = reading(r, &w);
        let has_tdo = r.bool();
        let edge = [
            jtag::TdoEdge::Rise,
            jtag::TdoEdge::Fall,
            jtag::TdoEdge::IrCapture,
        ][r.usize(..3)];
        // Short chains, which random IR scans fit now and then; with a 4-bit TAP nearest TDO,
        // JTAG-DP and ADIv5 stacked on it.
        let chain: &[u8] = [&[][..], &[1], &[2, 1], &[1, 1, 1], &[4], &[4, 1]][r.usize(..6)];
        let mut h = Host::default();
        let j = h
            .add(
                name("jtag"),
                jtag::definition(),
                InputSpec::Wire {
                    source: if has_tdo {
                        Box::new(w)
                    } else {
                        Box::new(Without {
                            wires: w,
                            port: jtag::TDO,
                        })
                    },
                    local,
                },
                jtag::Jtag::factory(window),
                &[jtag::tdo_edge(edge), jtag::chain(chain)],
                all(),
            )
            .unwrap();
        if chain.first() != Some(&4) {
            return (h, vec![j]);
        }
        let dp = h
            .add(
                name("jtag-dp"),
                jtagdp::definition(),
                InputSpec::Upstream(j),
                jtagdp::JtagDp::factory(),
                &[],
                all(),
            )
            .unwrap();
        let adi = h
            .add(
                name("adiv5"),
                adiv5::turns::adi_definition(),
                InputSpec::Upstream(dp),
                adiv5::turns::Adi::factory(),
                &[],
                all(),
            )
            .unwrap();
        (h, vec![j, dp, adi])
    });
    assert!(reached.items[0] > 0, "{reached:?}");
}

#[test]
fn cjtag_with_jtag_over_it_never_panics_and_never_breaks_a_rule() {
    let reached = cases(0xc1_0003, |r| {
        let w = clocked(r, 1);
        let w = if r.bool() { perturb(r, w) } else { w };
        let (window, local) = reading(r, &w);
        let mut h = Host::default();
        let c = h
            .add(
                name("cjtag"),
                cjtag::definition(),
                InputSpec::Wire {
                    source: Box::new(w),
                    local,
                },
                cjtag::Cjtag::factory(window),
                &[cjtag::assume_qualified(r.bool()), cjtag::start_up(r.bool())],
                all(),
            )
            .unwrap();
        let mut analyses = vec![c];
        if r.u8(..) < 200 {
            let j = h
                .add(
                    name("jtag"),
                    jtag::definition(),
                    InputSpec::Upstream(c),
                    jtag::Jtag::factory(1 << 16),
                    &[],
                    all(),
                )
                .unwrap();
            analyses.push(j);
        }
        (h, analyses)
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
            _ if bit < 1.0 => Setting::Int(1_000_000_000),
            _ => baud(bit),
        };
        let mut settings = f.settings(rate);
        settings.push(("measure", Setting::Flag(r.u8(0..4) == 0)));
        let (most, local) = reading_few(r, &w);
        let (h, u) = uart_host(w, most, local, &settings);
        (h, vec![u])
    });
    assert!(reached.items[0] > 0, "{reached:?}");
}
