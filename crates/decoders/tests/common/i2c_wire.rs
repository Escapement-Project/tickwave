//! An I2C bus as its controller and devices drive it, at a clock of four quarters: SCL is low for the
//! first two and high for the others. It shares nothing with the decoder.

use super::{Line, Wires};
use escapement_tickwave_decode::Tick;

pub const SCL: usize = 0;
pub const SDA: usize = 1;

pub struct Bus {
    pub at: Tick,
    pub quarter: Tick,
    /// How long after SCL's fall SDA changes, less than two quarters. At 0 both change at one tick.
    pub after: Tick,
    /// How much longer SCL's next low is.
    pub hold: Tick,
    levels: [bool; 2],
    pub edges: [Vec<Tick>; 2],
}

impl Bus {
    /// Idle until `at`.
    pub fn new(at: Tick, quarter: Tick) -> Self {
        Self {
            at,
            quarter,
            after: quarter / 2,
            hold: 0,
            levels: [true; 2],
            edges: Default::default(),
        }
    }

    /// Puts `line` at `level`, `later` ticks from now.
    pub fn put(&mut self, line: usize, level: bool, later: Tick) {
        if self.levels[line] != level {
            self.edges[line].push(self.at + later);
            self.levels[line] = level;
        }
    }

    /// SDA at `level` and SCL up, from its fall.
    fn rise(&mut self, sda: bool) {
        self.put(SDA, sda, self.after);
        self.at += 2 * self.quarter + std::mem::take(&mut self.hold);
        self.put(SCL, true, 0);
    }

    pub fn bit(&mut self, high: bool) {
        self.rise(high);
        self.at += 2 * self.quarter;
        self.put(SCL, false, 0);
    }

    pub fn bits(&mut self, bits: &[u8]) {
        bits.iter().for_each(|&b| self.bit(b == 1));
    }

    /// A START, repeated where SCL is low. Where it is.
    pub fn start(&mut self) -> Tick {
        if !self.levels[SCL] {
            self.rise(true);
            self.at += 2 * self.quarter;
        }
        self.put(SDA, false, 0);
        let at = self.at;
        self.at += 2 * self.quarter;
        self.put(SCL, false, 0);
        at
    }

    /// A STOP, and the bus free for a clock. Where it is.
    pub fn stop(&mut self) -> Tick {
        self.rise(false);
        self.at += 2 * self.quarter;
        self.put(SDA, true, 0);
        let at = self.at;
        self.at += 4 * self.quarter;
        at
    }

    pub fn byte(&mut self, v: u8, ack: bool) {
        (0..8).rev().for_each(|k| self.bit(v >> k & 1 == 1));
        self.bit(!ack);
    }

    /// Bytes that are all acknowledged.
    pub fn bytes(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|&b| self.byte(b, true));
    }

    /// A 7-bit address that is acknowledged.
    pub fn address(&mut self, address: u8, read: bool) {
        self.byte(address << 1 | u8::from(read), true);
    }

    /// `line` away from its level for `length` ticks from `at`.
    pub fn pulse(&mut self, line: usize, at: Tick, length: Tick) {
        self.edges[line].extend([at, at + length]);
    }

    /// The lines, recorded until `tail` ticks from now.
    pub fn wires(&self, tail: Tick) -> Wires {
        let end = self.at + tail;
        let line = |edges: &Vec<Tick>| {
            let mut edges: Vec<Tick> = edges.iter().copied().filter(|&e| e < end).collect();
            edges.sort_unstable();
            Line {
                initial: true,
                edges,
                gaps: vec![],
            }
        };
        Wires {
            lines: self.edges.iter().map(line).collect(),
            end,
            reversed: false,
        }
    }
}

/// `w` as recorded from its tick `from` on.
pub fn from_tick(w: &Wires, from: Tick) -> Wires {
    let line = |l: &Line| Line {
        initial: l.level_at(from).unwrap(),
        edges: (l.edges.iter())
            .filter(|&&e| e > from)
            .map(|e| e - from)
            .collect(),
        gaps: vec![],
    };
    Wires {
        lines: w.lines.iter().map(line).collect(),
        end: w.end - from,
        reversed: false,
    }
}
