//! An SPI bus as its controller and devices drive it, at a clock of two halves. It shares nothing
//! with the decoder.

use super::{Line, Wires};
use escapement_tickwave_decode::Tick;

pub const SCK: usize = 0;
pub const CS: usize = 1;
/// MOSI and MISO, which are IO0 and IO1, and the lines after them.
pub const IO: usize = 2;

/// The ports a bus of so many data lines leaves without a channel.
pub fn past(lines: u8) -> Vec<u8> {
    (2 + lines..10).collect()
}

pub struct Bus {
    /// Its clock's level at rest and its phase, as modes 0 to 3 number them.
    pub mode: u8,
    pub at: Tick,
    pub half: Tick,
    /// How long after the clock's edge the controller changes its line, and a device its own.
    pub sends: Tick,
    pub answers: Tick,
    /// How much longer the clock's next level is, and the level before a word's first sample.
    pub hold: Tick,
    pub lsb_first: bool,
    levels: Vec<bool>,
    pub edges: Vec<Vec<Tick>>,
}

impl Bus {
    /// Idle until `at`. The select is high, and IO2 and IO3 are as a controller holds them while it uses
    /// one line.
    pub fn new(mode: u8, at: Tick, half: Tick) -> Self {
        let mut levels = vec![false; IO + 8];
        levels[SCK] = mode > 1;
        levels[CS] = true;
        levels[IO + 3] = true;
        Self {
            mode,
            at,
            half,
            sends: 0,
            answers: 0,
            hold: 0,
            lsb_first: false,
            edges: vec![vec![]; levels.len()],
            levels,
        }
    }

    /// Puts `line` at `level`, `later` ticks from now.
    pub fn put(&mut self, line: usize, level: bool, later: Tick) {
        if self.levels[line] != level {
            self.edges[line].push(self.at + later);
            self.levels[line] = level;
        }
    }

    pub fn wait(&mut self, ticks: Tick) {
        self.at += ticks;
    }

    /// The select's start, half a clock before anything else. Where it is.
    pub fn select(&mut self) -> Tick {
        let at = self.at;
        self.put(CS, false, 0);
        at
    }

    /// The select's end, half a clock after the last edge, and the bus free for a clock. Where it is.
    pub fn release(&mut self) -> Tick {
        self.wait(self.half);
        let at = self.at;
        self.put(CS, true, 0);
        self.wait(2 * self.half);
        at
    }

    fn half(&mut self) {
        let long = self.half + std::mem::take(&mut self.hold);
        self.wait(long);
    }

    /// One clock, with each of `lines` at a level for its sample, MISO as late as a device is.
    pub fn clock(&mut self, lines: &[(usize, bool)], device: bool) {
        let rest = self.mode > 1;
        let launch = |b: &mut Self| {
            for &(k, level) in lines {
                let late = if device || k == 1 && lines.len() == 2 {
                    b.answers
                } else {
                    b.sends
                };
                b.put(IO + k, level, late);
            }
        };
        if self.mode.is_multiple_of(2) {
            launch(self);
            self.half();
            self.put(SCK, !rest, 0);
            self.half();
            self.put(SCK, rest, 0);
        } else {
            self.half();
            self.put(SCK, !rest, 0);
            launch(self);
            self.half();
            self.put(SCK, rest, 0);
        }
    }

    /// A word of `bits` bits out on MOSI and one in on MISO.
    pub fn word(&mut self, bits: u32, out: u32, back: u32) {
        self.part(bits, 0..bits, out, back);
    }

    /// Bits `of` of such a word, the first sent being 0.
    pub fn part(&mut self, bits: u32, of: std::ops::Range<u32>, out: u32, back: u32) {
        for n in of {
            let k = if self.lsb_first { n } else { bits - 1 - n };
            self.clock(&[(0, out >> k & 1 == 1), (1, back >> k & 1 == 1)], false);
        }
    }

    pub fn byte(&mut self, out: u8, back: u8) {
        self.word(8, out.into(), back.into());
    }

    /// Bytes out on MOSI, MISO low.
    pub fn bytes(&mut self, out: &[u8]) {
        out.iter().for_each(|&b| self.byte(b, 0));
    }

    /// A byte on the first `on` lines together, the first line's bit the lowest of each clock's.
    pub fn wide(&mut self, on: u32, value: u8, device: bool) {
        for n in (0..8 / on).rev() {
            let held = u32::from(value) >> (n * on);
            let lines: Vec<(usize, bool)> =
                (0..on).map(|k| (k as usize, held >> k & 1 == 1)).collect();
            self.clock(&lines, device);
        }
    }

    /// The lines, recorded until `tail` ticks from now.
    pub fn wires(&self, tail: Tick) -> Wires {
        let end = self.at + tail;
        let line = |(k, edges): (usize, &Vec<Tick>)| {
            let mut edges: Vec<Tick> = edges.iter().copied().filter(|&e| e < end).collect();
            edges.sort_unstable();
            // Its level now, and one change back for each edge.
            let initial = self.levels[k] ^ (self.edges[k].len() % 2 == 1);
            Line {
                initial,
                edges,
                gaps: vec![],
            }
        };
        Wires {
            lines: self.edges.iter().enumerate().map(line).collect(),
            end,
            reversed: false,
        }
    }
}

/// Transactions in every mode and on up to eight lines, with a word cut short, for the checks that
/// compare the decoder with itself.
pub fn mixed(r: &mut fastrand::Rng) -> Wires {
    let mut b = Bus::new(r.u8(..4), 300, r.i64(4..60));
    b.answers = r.i64(0..=b.half / 2);
    for _ in 0..r.usize(3..7) {
        b.select();
        (0..r.usize(1..4)).for_each(|_| b.byte(r.u8(..), r.u8(..)));
        if r.bool() {
            (0..r.usize(1..5)).for_each(|_| b.wide(4, r.u8(..), true));
        }
        if r.u8(..) < 60 {
            b.part(8, 0..r.u32(1..8), 0x35, 0x6A);
        }
        b.release();
        b.wait(b.half * r.i64(1..60));
    }
    b.wires(500)
}
