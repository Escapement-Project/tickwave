//! A UART's sender. It keeps its own time in fractions of a tick and rounds each edge up to one, as
//! an instrument samples it, and shares nothing with the decoder.

use super::{Line, Wires};
use escapement_tickwave_decode::{Decimal, Setting, Tick};

/// What a sender sends besides its rate, as the settings name it.
#[derive(Clone, Copy, Debug)]
pub struct Format {
    pub data: u32,
    pub parity: &'static str,
    pub stop: &'static str,
    pub msb_first: bool,
    pub inverted: bool,
}

pub const PARITIES: [&str; 5] = ["none", "even", "odd", "mark", "space"];

pub const N81: Format = Format {
    data: 8,
    parity: "none",
    stop: "1",
    msb_first: false,
    inverted: false,
};

impl Format {
    pub fn settings(&self, baud: Setting) -> Vec<(&'static str, Setting)> {
        vec![
            ("baud", baud),
            ("data", Setting::Int(self.data.into())),
            ("parity", Setting::Name(self.parity.into())),
            ("stop", Setting::Name(self.stop.into())),
            ("msb_first", Setting::Flag(self.msb_first)),
            ("inverted", Setting::Flag(self.inverted)),
        ]
    }

    fn stop_bits(&self) -> f64 {
        self.stop.parse().unwrap()
    }

    /// A frame's length in bits.
    pub fn bits(&self) -> f64 {
        1.0 + f64::from(self.data) + f64::from(self.parity != "none") + self.stop_bits()
    }
}

/// A line one end sends on, `bit` ticks a bit, from high.
pub struct Sender {
    pub f: Format,
    pub bit: f64,
    pub at: f64,
    pub high: bool,
    pub edges: Vec<Tick>,
    /// Each byte sent, by its start bit's edge.
    pub sent: Vec<(Tick, u16)>,
}

impl Sender {
    /// Idle for `idle` bits first.
    pub fn new(f: Format, bit: f64, idle: f64) -> Self {
        Self {
            f,
            bit,
            at: idle * bit,
            high: true,
            edges: vec![],
            sent: vec![],
        }
    }

    pub fn hold(&mut self, high: bool, bits: f64) {
        if high != self.high {
            self.edges.push(self.at.ceil() as Tick);
            self.high = high;
        }
        self.at += bits * self.bit;
    }

    /// A start bit, the data and its parity bit, flipped where `flip`, with no stop bit.
    pub fn unstopped(&mut self, v: u16, flip: bool) {
        self.sent.push((self.at.ceil() as Tick, v));
        self.hold(false, 1.0);
        for k in 0..self.f.data {
            let k = if self.f.msb_first {
                self.f.data - 1 - k
            } else {
                k
            };
            self.hold(v >> k & 1 == 1, 1.0);
        }
        let ones = v.count_ones() % 2 == 1;
        match self.f.parity {
            "even" => self.hold(ones ^ flip, 1.0),
            "odd" => self.hold(!ones ^ flip, 1.0),
            "mark" => self.hold(!flip, 1.0),
            "space" => self.hold(flip, 1.0),
            _ => {}
        }
    }

    pub fn byte(&mut self, v: u16) {
        self.unstopped(v, false);
        self.hold(true, self.f.stop_bits());
    }

    pub fn text(&mut self, text: &str) {
        text.bytes().for_each(|b| self.byte(b.into()));
    }

    pub fn idle(&mut self, bits: f64) {
        self.hold(true, bits);
    }

    /// The line, recorded for `tail` bits more, or to as many before where it is negative.
    pub fn wires(&self, tail: f64) -> Wires {
        let end = (self.at + tail * self.bit).ceil() as Tick;
        Wires {
            lines: vec![Line {
                initial: !self.f.inverted,
                edges: self.edges.iter().copied().filter(|&e| e < end).collect(),
                gaps: vec![],
            }],
            end,
            reversed: false,
        }
    }
}

/// The rate of `bit` ticks a bit, as the setting takes it.
pub fn baud(bit: f64) -> Setting {
    Setting::Decimal(Decimal::new((1e11 / bit).round() as i64, 2).unwrap())
}

/// `w` as recorded from its tick `from` on.
pub fn from_tick(w: &Wires, from: Tick) -> Wires {
    let l = &w.lines[0];
    let before = l.edges.partition_point(|&e| e <= from);
    Wires {
        lines: vec![Line {
            initial: l.initial ^ (before % 2 == 1),
            edges: l.edges[before..].iter().map(|e| e - from).collect(),
            gaps: vec![],
        }],
        end: w.end - from,
        reversed: false,
    }
}
