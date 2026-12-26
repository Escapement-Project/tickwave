//! An I2C bus written in memory.

use escapement_tickwave_decode::{
    Tick,
    testing::{Line, Wires},
};

const QUARTER: Tick = 250;

/// What was sent so far. Each step leaves the clock low, but for [`Self::stop`].
pub struct Sent {
    scl: (bool, Vec<Tick>),
    sda: (bool, Vec<Tick>),
    now: Tick,
    end: Option<Tick>,
}

impl Default for Sent {
    fn default() -> Self {
        Self {
            scl: (true, vec![]),
            sda: (true, vec![]),
            now: 4 * QUARTER,
            end: None,
        }
    }
}

fn put(line: &mut (bool, Vec<Tick>), high: bool, at: Tick) {
    if line.0 != high {
        line.0 = high;
        line.1.push(at);
    }
}

impl Sent {
    fn scl(&mut self, high: bool) {
        put(&mut self.scl, high, self.now);
        self.now += QUARTER;
    }

    fn sda(&mut self, high: bool) {
        put(&mut self.sda, high, self.now);
        self.now += QUARTER;
    }

    /// A START, or a repeated one.
    pub fn start(&mut self) {
        self.sda(true);
        self.scl(true);
        self.sda(false);
        self.scl(false);
    }

    pub fn stop(&mut self) {
        self.sda(false);
        self.scl(true);
        self.sda(true);
        self.now += 4 * QUARTER;
    }

    pub fn bits(&mut self, bits: &[bool]) {
        for &high in bits {
            self.sda(high);
            self.scl(true);
            self.scl(false);
        }
    }

    pub fn byte(&mut self, byte: u8, nack: bool) {
        let bits: Vec<_> = (0..8).rev().map(|k| byte >> k & 1 == 1).collect();
        self.bits(&bits);
        self.bits(&[nack]);
    }

    /// A few transfers, some of which stop or start again inside a byte, or never end.
    pub fn random(r: &mut fastrand::Rng) -> Self {
        let mut sent = Self::default();
        for _ in 0..r.usize(1..5) {
            sent.start();
            for _ in 0..r.usize(0..4) {
                sent.byte(r.u8(..), r.bool());
            }
            if r.u8(..4) == 0 {
                let some: Vec<_> = (0..r.usize(1..9)).map(|_| r.bool()).collect();
                sent.bits(&some);
            }
            if r.u8(..3) > 0 {
                sent.stop();
            }
        }
        if r.bool() {
            sent.end = Some(r.i64(1..=sent.now));
        }
        sent
    }

    /// The bus, whose lines are SCL and SDA.
    pub fn wires(self) -> Wires {
        let line = |(_, edges)| Line {
            initial: true,
            edges,
            gaps: vec![],
        };
        Wires {
            lines: vec![line(self.scl), line(self.sda)],
            end: self.end.unwrap_or(self.now),
            reversed: false,
        }
    }
}
