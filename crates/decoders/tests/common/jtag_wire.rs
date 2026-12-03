//! JTAG sessions as wires, at 1 ns ticks: the clocks of a session, and a DAP's accesses through
//! JTAG-DP on a chain of the DAP, with a 4-bit IR nearest TDO, and ICEPick's 6-bit TAP.

use super::{Line, Wires};
use escapement_tickwave_decode::{Span, Tick};

/// A JTAG session as clocks, each with the tick it starts at and its TMS, TDI and TDO. They change
/// at a clock's start; TCK rises half a period later and falls at its end.
#[derive(Clone, Debug)]
pub struct Session {
    pub t: Tick,
    pub period: Tick,
    pub clocks: Vec<(Tick, [bool; 3])>,
    /// Applied to every line.
    pub gaps: Vec<Span>,
    pub end: Tick,
}

impl Session {
    pub fn new(t: Tick, period: Tick) -> Self {
        Self {
            t,
            period,
            clocks: vec![],
            gaps: vec![],
            end: 0,
        }
    }

    pub fn clock(&mut self, tms: bool, tdi: bool, tdo: bool) {
        self.clocks.push((self.t, [tms, tdi, tdo]));
        self.t += self.period;
    }

    pub fn tms(&mut self, seq: &[u8]) {
        for &b in seq {
            self.clock(b == 1, true, true);
        }
    }

    /// Shifts `tdi` and `tdo`, leaving Shift on the last bit. `pause` leaves after that bit for
    /// Pause, waits there and comes back. `stop` ends without leaving Shift.
    pub fn shift(&mut self, tdi: &[bool], tdo: &[bool], pause: Option<usize>, stop: Option<usize>) {
        let n = stop.unwrap_or(tdi.len());
        for k in 0..n {
            let last = stop.is_none() && k == tdi.len() - 1;
            let p = pause == Some(k);
            self.clock(last || p, tdi[k], tdo[k]);
            if p {
                for _ in 0..20 {
                    self.clock(false, true, true);
                }
                self.clock(true, true, true);
                self.clock(false, true, true);
            }
        }
    }

    pub fn rise(&self, k: usize) -> Tick {
        self.clocks[k].0 + self.period / 2
    }

    /// TCK, TMS, TDI and TDO, all low before the first clock.
    pub fn wires(&self) -> Wires {
        let mut lines = vec![
            Line::default(),
            Line::default(),
            Line::default(),
            Line::default(),
        ];
        let mut level = [false; 4];
        let mut put = |ch: usize, v: bool, at: Tick| {
            if level[ch] != v {
                lines[ch].edges.push(at);
                level[ch] = v;
            }
        };
        for &(t, v) in &self.clocks {
            for (k, &b) in v.iter().enumerate() {
                put(k + 1, b, t);
            }
            put(0, true, t + self.period / 2);
            put(0, false, t + self.period);
        }
        for l in &mut lines {
            l.gaps = self.gaps.clone();
        }
        Wires {
            lines,
            end: self.end,
            reversed: false,
        }
    }
}

pub fn bits(v: u64, n: usize) -> Vec<bool> {
    (0..n).map(|k| v >> k & 1 == 1).collect()
}

pub const IDCODE: u32 = 0x4BA0_0477;

pub fn dr_scan(s: &mut Session, n: usize, tdo: u64) {
    s.tms(&[1, 0, 0]);
    s.shift(&bits(0, n), &bits(tdo, n), None, None);
    s.tms(&[1, 0]);
}

/// One DPACC or APACC scan of the chain above, the DAP's and ICEPick's: the DAP's 35 bits, RnW, A[3:2] and the data, with
/// ICEPick's bypass bit after them; the DAP's capture, ACK then a result, and the bypass bit's.
pub fn access(s: &mut Session, read: bool, a: u64, data: u64, ack: u64, result: u64) {
    let tdi = u64::from(read) | (a >> 2) << 1 | data << 3;
    let tdo = ack | result << 3;
    s.tms(&[1, 0, 0]);
    s.shift(&bits(tdi, 36), &bits(tdo, 36), None, None);
    s.tms(&[1, 0]);
}

/// The DAP's instruction, ICEPick's BYPASS beside it.
pub fn dap_ir(s: &mut Session, ir: u64) {
    s.tms(&[1, 1, 0, 0]);
    s.shift(
        &bits(ir | 0x3F << 4, 10),
        &bits(0b00_0001 << 4 | 0b0001, 10),
        None,
        None,
    );
    s.tms(&[1, 0]);
}

/// A DAP's IDCODE, then AP accesses through JTAG-DP: a write, reads whose results come back a
/// scan later, a WAIT, and a read the recording ends before, on a chain of the DAP and a 6-bit TAP.
pub fn dap_session() -> Session {
    dap_session_then(|_| {})
}

/// `dap_session`, with `more` after its accesses.
pub fn dap_session_then(more: impl FnOnce(&mut Session)) -> Session {
    let mut s = Session::new(5_000, 100);
    s.tms(&[1, 1, 1, 1, 1, 0]);
    dap_ir(&mut s, 0xE);
    dr_scan(&mut s, 33, u64::from(IDCODE));
    dap_ir(&mut s, 0xA);
    access(&mut s, false, 0x8, 0xF0, 0b010, 0);
    dap_ir(&mut s, 0xB);
    access(&mut s, true, 0xC, 0, 0b010, 0);
    dap_ir(&mut s, 0xA);
    access(&mut s, true, 0xC, 0, 0b010, 0x2477_0011);
    access(&mut s, true, 0x4, 0, 0b001, 0xDEAD);
    access(&mut s, true, 0x4, 0, 0b010, 0);
    access(&mut s, true, 0xC, 0, 0b010, 0xF000_0040);
    more(&mut s);
    s.end = s.t + 20;
    s
}

/// After `dap_session`'s IDR read, a memory read through the AP: CSW and TAR written, DRW read
/// and its data from RDBUFF. ADIv5 names each by the class the IDR gave, and MEM-AP takes the
/// address from what CSW and TAR hold.
pub fn memory_read(s: &mut Session) {
    access(s, false, 0x8, 0, 0b010, 0);
    dap_ir(s, 0xB);
    access(s, false, 0x0, 0x2300_0052, 0b010, 0);
    access(s, false, 0x4, 0x2000_0000, 0b010, 0);
    access(s, true, 0xC, 0, 0b010, 0);
    dap_ir(s, 0xA);
    access(s, true, 0xC, 0, 0b010, 0x1234_5678);
}
