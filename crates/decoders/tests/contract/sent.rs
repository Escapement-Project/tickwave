//! Random JTAG, cJTAG, clock and SMBus lines that hold what a probe or a controller sends, so that a
//! decoder gets far into its protocol.

use super::common::cjtag_wire::{Gen, ZBS, command, dr_scan, enter_command_level};
use super::common::i2c_wire::{Bus, SCL, SDA};
use super::common::jtag_wire::{self, IDCODE, Session, bits};
use super::common::spi_wire;
use super::common::{Line, Wires};
use escapement_tickwave_decode::Tick;

/// JTAG's clocks from Run-Test/Idle back to it: scans of a few lengths, and a DAP's accesses beside
/// ICEPick's 6-bit TAP. With `resets` it may go through Test-Logic-Reset, which ends cJTAG's
/// Advanced Protocol.
fn session(r: &mut fastrand::Rng, period: Tick, resets: bool) -> Session {
    let mut s = Session::new(500, period);
    if resets {
        s.tms(&[1, 1, 1, 1, 1, 0]);
    }
    jtag_wire::dap_ir(&mut s, 0xA);
    for _ in 0..r.usize(1..8) {
        match r.u8(0..12) {
            0 if resets => {
                for _ in 0..r.usize(1..40) {
                    s.clock(r.u8(..) < 110, r.bool(), r.bool());
                }
                s.tms(&[1, 1, 1, 1, 1, 0]);
            }
            1 => {
                let n = [1, 31, 64, 65, 128, 129, 256, 257][r.usize(..8)];
                let (i, o): (Vec<bool>, Vec<bool>) = (0..n).map(|_| (r.bool(), r.bool())).unzip();
                s.tms(&[1, 0, 0]);
                s.shift(&i, &o, (r.u8(..) < 60).then(|| r.usize(..n)), None);
                s.tms(&[1, 0]);
            }
            2 => {
                let n = [4, 10, 12][r.usize(..3)];
                s.tms(&[1, 1, 0, 0]);
                s.shift(&bits(r.u64(..), n), &bits(1, n), None, None);
                s.tms(&[1, 0]);
            }
            3 => {
                jtag_wire::dap_ir(&mut s, 0xE);
                jtag_wire::dr_scan(&mut s, 33, IDCODE.into());
            }
            4 => s.tms(&vec![0; r.usize(1..80)]),
            5 => jtag_wire::memory_read(&mut s),
            6 => jtag_wire::dap_ir(&mut s, [0xA, 0xB, 0xB, 0x8][r.usize(..4)]),
            _ => {
                for _ in 0..r.usize(1..5) {
                    let ack = [2, 2, 2, 2, 2, 2, 2, 1, 4][r.usize(..9)];
                    let a = [r.u64(0..4) * 4, 0x8, 0xC, 0xC][r.usize(..4)];
                    let data = [0, 0xF0, 0x2300_0052, 0x2000_0000, r.u32(..)][r.usize(..5)];
                    let result = [0x2477_0011, 0, r.u32(..)][r.usize(..3)];
                    jtag_wire::access(&mut s, r.bool(), a, data.into(), ack, result.into());
                }
            }
        }
    }
    s.end = s.t + r.i64(0..60);
    s
}

/// A session whose target drives TDO late, now and then past the rise it is read at.
pub fn jtag(r: &mut fastrand::Rng) -> Wires {
    let period = r.i64(2..60) * 2;
    let mut w = session(r, period, true).wires();
    let late = [0, r.i64(0..period / 2), r.i64(0..period)][r.usize(..3)];
    w.lines[3].edges.iter_mut().for_each(|e| *e += late);
    w
}

/// A Check Packet, mostly one that continues.
fn check(r: &mut fastrand::Rng, g: &mut Gen) {
    match r.u8(0..5) {
        0 => [false, true, true, false]
            .map(|b| g.bit(b, 0))
            .into_iter()
            .collect(),
        _ => g.check(),
    }
}

/// A Selection Sequence after its escape or alert, and its Check Packet.
fn selection(r: &mut fastrand::Rng, g: &mut Gen) {
    let (oac, ec) = ([12, 12, 8, 0, 6][r.usize(..5)], r.u32(..16));
    let format = [9, 9, 13, 14, 2, 20][r.usize(..6)];
    let bits = oac | ec << 4 | format << 27;
    for k in 0..if ec & 8 == 0 { 32 } else { 8 } {
        g.bit(bits >> k & 1 == 1, 0);
    }
    check(r, g);
}

/// cJTAG's sessions, each from its activation: JTAG's clocks as Scan Packets, control levels with
/// commands and their CR scans, directives, selections, alerts, and escapes anywhere.
pub fn cjtag(r: &mut fastrand::Rng) -> Wires {
    let mut g = Gen {
        t: 500,
        line: false,
        edges: Default::default(),
    };
    let jscan = |g: &mut Gen, tms: &[u8]| tms.iter().for_each(|&b| g.bit(b == 1, 0));
    let packets = |g: &mut Gen, tms: &[u8]| {
        tms.iter()
            .for_each(|&b| g.clock_oscan1(b == 1, false, true))
    };
    for _ in 0..r.usize(2..8) {
        match r.u8(0..12) {
            0..4 => {
                g.activate_oscan1();
                for (_, [tms, tdi, tdo]) in session(r, 2, false).clocks {
                    g.clock_oscan1(tms, tdi, tdo);
                }
            }
            4 | 5 => {
                g.bit(true, 10);
                jscan(&mut g, &[1, 1, 1, 1, 1, 0]);
                jscan(&mut g, &ZBS.repeat(r.usize(1..9)));
                jscan(&mut g, &dr_scan(1));
                for _ in 0..r.usize(0..5) {
                    let (op, arg) = (r.u8(0..18), r.u8(0..32));
                    jscan(&mut g, &command(op, arg));
                    if (8..11).contains(&op) {
                        jscan(&mut g, &dr_scan(32));
                    }
                }
                let format = [9, 10, 13, 14, 1, 20][r.usize(..6)];
                jscan(&mut g, &command(3, format));
                check(r, &mut g);
            }
            // With Scan Selection Directives enabled: their TDI bits, TMS low.
            6 => {
                g.activate_oscan1();
                packets(&mut g, &enter_command_level());
                for (op, arg) in [(6, 0), (9, 2), (0, 17), (0, 1)] {
                    packets(&mut g, &command(op, arg));
                    g.clock_oscan1(false, false, true);
                    g.check();
                    if op == 9 {
                        packets(&mut g, &dr_scan(32));
                    }
                }
                for _ in 0..r.usize(1..5) {
                    g.clock_oscan1(false, false, true);
                    for _ in 0..[3, 7, 38][r.usize(..3)] {
                        g.clock_oscan1(r.u8(..) < 4, r.bool(), true);
                    }
                }
            }
            7 => {
                g.bit(false, 6);
                selection(r, &mut g);
            }
            8 => g.bit(false, 4),
            9 => {
                g.bit(true, 4);
                (0..9).for_each(|_| g.bit(true, 0));
                let alert: u128 = 0x19BC_0EA2_E3DD_AFE9_8685_2D95_6209_F392;
                (0..128).for_each(|k| g.bit(alert >> k & 1 == 1, 0));
                (0..4).for_each(|_| g.bit(false, 0));
                selection(r, &mut g);
            }
            10 => g.t += r.i64(0..4_000),
            _ => {
                for _ in 0..r.usize(1..60) {
                    let toggles = if r.u8(..) < 6 { r.usize(1..10) } else { 0 };
                    g.bit(r.bool(), toggles);
                }
            }
        }
    }
    let line = |edges: &[Tick]| Line {
        edges: edges.to_vec(),
        ..Line::default()
    };
    Wires {
        lines: g.edges.iter().map(|e| line(e)).collect(),
        end: g.t + r.i64(0..100),
        reversed: false,
    }
}

/// Bursts of a few period lengths, some of which jitter, with gaps and pauses between.
pub fn clock(r: &mut fastrand::Rng) -> Wires {
    let mut edges = vec![];
    let mut t = r.i64(1..500);
    let base = r.i64(4..60);
    for _ in 0..r.usize(1..12) {
        let period = if r.bool() { base } else { base + r.i64(-2..3) };
        for _ in 0..[r.usize(1..12), r.usize(20..90), r.usize(60..300)][r.usize(..3)] {
            edges.extend([t, t + period / 2]);
            t += period + if r.u8(..) < 40 { r.i64(-1..2) } else { 0 };
        }
        t += [r.i64(10..400), r.i64(100..8_000)][r.usize(..2)];
    }
    let line = Line {
        edges,
        ..Line::default()
    };
    Wires {
        lines: vec![line],
        end: t,
        reversed: false,
    }
}

/// What a driver does with a serial flash: writes enabled or not, polled or not, some of them cut
/// inside a byte, reads on one line and on four, and commands that aren't its.
pub fn flash(r: &mut fastrand::Rng) -> Wires {
    let mut b = spi_wire::Bus::new(0, 300, r.i64(4..60));
    for _ in 0..r.usize(2..14) {
        let code = [
            0x06, 0x06, 0x05, 0x05, 0x02, 0x20, 0x21, 0xD8, 0xC7, 0x01, 0x03, 0x0B, 0x9F, 0xAB,
            0xB7, 0xE9, 0x35, 0x38, 0x99, 0xEB, 0x6B, 0x32, 0x5F,
        ][r.usize(..23)];
        let wide = matches!(code, 0xEB | 0x6B | 0x32);
        b.select();
        b.byte(code, 0xFF);
        let head = match code {
            0x02 | 0x03 | 0x0B | 0x6B | 0x32 | 0x20 | 0x21 | 0xD8 => 3 + r.usize(..2),
            _ => 0,
        };
        (0..head).for_each(|_| b.byte(r.u8(..), 0xFF));
        let more = match code {
            0x06 | 0xC7 | 0xB7 | 0xE9 | 0x99 | 0x20 | 0x21 | 0xD8 => 0,
            0x05 => r.usize(1..4),
            _ => [0, 1, 3, 12, 40][r.usize(..5)],
        };
        for _ in 0..more {
            let back = if code == 0x05 { r.u8(..4) } else { r.u8(..) };
            if wide {
                b.wide(4, back, true);
            } else {
                b.byte(r.u8(..), back);
            }
        }
        if r.u8(..) < 30 {
            b.part(8, 0..r.u32(1..8), 0x35, 0x6A);
        }
        b.release();
        b.wait(b.half * [2, 40, 3_000][r.usize(..3)]);
    }
    b.wires(500)
}

/// SMBus messages of every kind to a few devices, with and without a PEC, some refused, stretched,
/// timed out or left with no STOP.
pub fn smbus(r: &mut fastrand::Rng) -> Wires {
    let mut b = Bus::new(100, r.i64(100..4_000));
    for _ in 0..r.usize(1..7) {
        let address = [0x08, 0x0C, 0x0B, 0x0B, 0x0B, 0x61][r.usize(..6)];
        let reads = [(false, false), (true, true), (false, true)][r.usize(..3)];
        for read in if reads.0 == reads.1 {
            vec![reads.0]
        } else {
            vec![false, true]
        } {
            b.start();
            b.byte(address << 1 | u8::from(read), r.u8(..) > 20);
            let n = [0, 1, 2, 3, 3, 4, 5, 9, 40][r.usize(..9)];
            for k in 0..n {
                if r.u8(..) < 20 {
                    b.hold = [60_000, 6_000_000, 11_000_000, 26_000_000][r.usize(..4)];
                }
                // A count, where one would be.
                let v = match k == usize::from(!read) && r.bool() {
                    true => (n - k - 1) as u8,
                    false => r.u8(..),
                };
                let acks = if read { k + 1 < n } else { true };
                b.byte(v, acks ^ (r.u8(..) < 10));
            }
            if r.u8(..) < 30 {
                b.hold = [60_000, 26_000_000][r.usize(..2)];
            }
        }
        match r.u8(..8) {
            0 => {}
            // The bus left free: the next START comes long after SCL's rise.
            1 => {
                b.put(SDA, true, b.quarter);
                b.at += 60_000;
                b.put(SCL, true, 0);
                b.at += 70_000;
            }
            _ => {
                b.stop();
            }
        }
    }
    b.wires(r.i64(1..100_000))
}
