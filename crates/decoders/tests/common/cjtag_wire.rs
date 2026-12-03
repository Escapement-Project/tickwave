//! A synthetic cJTAG recording's wires, at 1 ns ticks: TAP.7 sequences, and OScan1 sessions each
//! from its own activation.

use super::{Line, Wires};
use escapement_tickwave_decode::{Span, Tick};

// ---- TAP.7 sequences ----------------------------------------------------------------------------

/// TMS bits that make a zero-bit DR scan from Run-Test/Idle back to it.
pub const ZBS: [u8; 5] = [1, 0, 1, 1, 0];

/// A DR scan from Run-Test/Idle that shifts `n` bits, back to Run-Test/Idle.
pub fn dr_scan(n: u32) -> Vec<u8> {
    if n == 0 {
        return ZBS.to_vec();
    }
    let mut v = vec![1, 0, 0];
    v.extend(std::iter::repeat_n(0, n as usize - 1));
    v.extend([1, 1, 0]);
    v
}

/// A command from Run-Test/Idle at control level two: CP1 and CP2.
pub fn command(opcode: u8, operand: u8) -> Vec<u8> {
    let mut v = dr_scan(u32::from(opcode));
    v.extend(dr_scan(u32::from(operand)));
    v
}

/// TMS bits that lock control level two from Run-Test/Idle: two zero-bit scans, a shifting scan.
pub fn enter_command_level() -> Vec<u8> {
    let mut v = ZBS.repeat(2);
    v.extend(dr_scan(1));
    v
}

// ---- A synthetic OScan1 session -----------------------------------------------------------------

/// Builds TCKC and TMSC at 20 MHz with 1 ns ticks. TMSC changes with TCKC low; an escape toggles it
/// with TCKC high.
pub struct Gen {
    pub t: Tick,
    pub line: bool,
    pub edges: [Vec<Tick>; 2],
}

/// The commands the activation sends in OScan1: STMC 4 (SGC = 0), MSC 0, ECL.
pub const ACTIVATION_OSCAN1: [(u8, u8); 3] = [(0, 4), (7, 0), (0, 1)];

impl Gen {
    pub fn line_to(&mut self, v: bool) {
        if self.line != v {
            self.edges[1].push(self.t);
            self.line = v;
        }
    }

    pub fn bit(&mut self, value: bool, toggles: usize) {
        self.t += 10;
        self.line_to(value);
        self.t += 15;
        self.edges[0].push(self.t);
        for _ in 0..toggles {
            self.t += 2;
            let v = !self.line;
            self.line_to(v);
        }
        self.t += 25 - 2 * toggles as Tick;
        let fall = self.t.max(self.edges[0].last().copied().unwrap_or(0) + 1);
        self.edges[0].push(fall);
    }

    /// The activation the project's probe sends: a reset escape; in JScan, control level two,
    /// SREDGE = 1 and STFMT 9, then a check packet; in OScan1, STMC 4, MSC 0 and ECL, each followed
    /// by a scan packet that does not advance the TAP and a check packet.
    pub fn activate_oscan1(&mut self) {
        self.bit(true, 10);
        let mut jscan = vec![1, 1, 1, 1, 1, 0];
        jscan.extend(enter_command_level());
        jscan.extend(command(1, 1));
        jscan.extend(command(3, 9));
        for b in jscan {
            self.bit(b == 1, 0);
        }
        self.check();
        for (opcode, operand) in ACTIVATION_OSCAN1 {
            for b in command(opcode, operand) {
                self.clock_oscan1(b == 1, false, true);
            }
            self.clock_oscan1(false, false, true);
            self.check();
        }
    }

    /// A check packet that continues.
    pub fn check(&mut self) {
        for _ in 0..4 {
            self.bit(false, 0);
        }
    }

    /// One JTAG clock as an OScan1 scan packet: nTDI, TMS, TDO.
    pub fn clock_oscan1(&mut self, tms: bool, tdi: bool, tdo: bool) {
        self.bit(!tdi, 0);
        self.bit(tms, 0);
        self.bit(tdo, 0);
    }
}

pub const IDCODE: u32 = 0x4BA0_0477;
pub const DR_TEXT: &[u8; 32] = b"tickwave over cJTAG, OScan1 sel.";

/// The JTAG clocks of one session from Run-Test/Idle, where the activation leaves the TAPC: IDCODE
/// through IR and DR, a 256-bit DR scan of text, and idle clocks. No Test-Logic-Reset: in the
/// Advanced Protocol it brings back the Standard Protocol (table 11-8).
pub fn session_clocks() -> Vec<(bool, bool, bool)> {
    let mut clocks = vec![];
    let tms = |c: &mut Vec<(bool, bool, bool)>, seq: &[u8]| {
        c.extend(seq.iter().map(|&b| (b == 1, true, true)))
    };
    let shift = |c: &mut Vec<(bool, bool, bool)>, tdi: &[bool], tdo: &[bool]| {
        for k in 0..tdi.len() {
            c.push((k == tdi.len() - 1, tdi[k], tdo[k]));
        }
    };
    let bits = |v: u64, n: usize| -> Vec<bool> { (0..n).map(|k| v >> k & 1 == 1).collect() };
    let text: Vec<bool> = (DR_TEXT.iter())
        .flat_map(|b| (0..8).map(move |k| b >> k & 1 == 1))
        .collect();
    tms(&mut clocks, &[0, 0]);
    tms(&mut clocks, &[1, 1, 0, 0]);
    shift(&mut clocks, &bits(0b1110, 4), &bits(0b0001, 4));
    tms(&mut clocks, &[1, 0, 1, 0, 0]);
    shift(&mut clocks, &bits(0, 32), &bits(IDCODE.into(), 32));
    tms(&mut clocks, &[1, 0, 1, 1, 0, 0]);
    shift(&mut clocks, &bits(0b1010, 4), &bits(0b0001, 4));
    tms(&mut clocks, &[1, 0, 1, 0, 0]);
    let inverted: Vec<bool> = text.iter().map(|b| !b).collect();
    shift(&mut clocks, &text, &inverted);
    tms(&mut clocks, &[1, 0, 0, 0, 0]);
    clocks
}

/// The session `sessions` times over, each from its own activation, with each `(line, from, to)`
/// a gap in TCKC (0) or TMSC (1).
pub fn synth_with(gaps: &[(usize, Tick, Tick)], sessions: usize) -> (Wires, Gen) {
    let mut g = Gen {
        t: 1_000,
        line: false,
        edges: Default::default(),
    };
    let clocks = session_clocks();
    for k in 0..sessions {
        if k > 0 {
            g.t += 1_000;
        }
        g.activate_oscan1();
        for &(m, i, o) in &clocks {
            g.clock_oscan1(m, i, o);
        }
    }
    let mut lines = vec![
        Line {
            edges: g.edges[0].clone(),
            ..Line::default()
        },
        Line {
            edges: g.edges[1].clone(),
            ..Line::default()
        },
    ];
    for &(k, from, to) in gaps {
        lines[k].gaps.push(Span {
            start: from,
            end: to,
        });
    }
    let w = Wires {
        lines,
        end: g.t + 100,
        reversed: false,
    };
    (w, g)
}

pub fn synth() -> Wires {
    synth_with(&[], 1).0
}
