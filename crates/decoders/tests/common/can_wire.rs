//! A CAN bus as its sender drives it. It keeps its own time in fractions of a tick, works a frame's
//! CRC out by long division over its bits, and shares nothing with the decoder.

use super::{Line, Wires};
use escapement_tickwave_decode::{Setting, Tick};

/// A frame to send.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sent {
    pub id: u32,
    pub extended: bool,
    pub remote: bool,
    pub fd: bool,
    pub switch: bool,
    pub passive: bool,
    /// The length code. A classic frame's may be over 8, for 8 bytes.
    pub dlc: u8,
    pub data: Vec<u8>,
}

pub const FD_LENGTHS: [usize; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 12, 16, 20, 24, 32, 48, 64];

pub fn classic(id: u32, data: &[u8]) -> Sent {
    Sent {
        id,
        dlc: data.len() as u8,
        data: data.to_vec(),
        ..Sent::default()
    }
}

/// An FD frame at both rates. `data` is of a length one holds.
pub fn fd(id: u32, data: &[u8]) -> Sent {
    let dlc = FD_LENGTHS.iter().position(|&n| n == data.len()).unwrap();
    Sent {
        fd: true,
        switch: true,
        dlc: dlc as u8,
        ..classic(id, data)
    }
}

pub fn random(r: &mut fastrand::Rng, with_fd: bool) -> Sent {
    let (fd, extended) = (with_fd && r.bool(), r.bool());
    let dlc = r.u8(..16);
    let remote = !fd && r.u8(..) < 40;
    let len = match (fd, remote) {
        (true, _) => FD_LENGTHS[usize::from(dlc)],
        (_, true) => 0,
        _ => usize::from(dlc.min(8)),
    };
    // Long runs of one level, for the stuffing.
    let byte = |r: &mut fastrand::Rng| [0, 0xFF, 0xF8, 0x07, r.u8(..), r.u8(..)][r.usize(..6)];
    Sent {
        id: r.u32(..) >> if extended { 3 } else { 21 } & [u32::MAX, 0, 0x7C0][r.usize(..3)],
        extended,
        remote,
        fd,
        switch: fd && r.bool(),
        passive: fd && r.bool(),
        dlc,
        data: (0..len).map(|_| byte(r)).collect(),
    }
}

fn push(bits: &mut Vec<bool>, value: u64, n: u32) {
    bits.extend((0..n).rev().map(|k| value >> k & 1 == 1));
}

/// The remainder of `bits` with a CRC's width of zeros after them, over the polynomial whose powers
/// are given, its highest first. `ones` starts the register from a one and zeros.
fn remainder(bits: &[bool], powers: &[usize], ones: bool) -> Vec<bool> {
    let width = powers[0];
    let mut left = bits.to_vec();
    left.resize(bits.len() + width, false);
    // A register begun at a value is that value added to the first bits.
    left[0] ^= ones;
    for k in 0..bits.len() {
        if left[k] {
            powers.iter().for_each(|p| left[k + width - p] ^= true);
        }
    }
    left.split_off(bits.len())
}

/// A bit on the bus, and whether it's at the data rate.
pub type Bit = (bool, bool);

impl Sent {
    /// The frame from its start bit to its end's last, acknowledged where `acked`; and which bit
    /// its CRC delimiter is.
    pub fn bits(&self, acked: bool) -> (Vec<Bit>, usize) {
        let mut b = vec![false];
        if self.extended {
            push(&mut b, (self.id >> 18).into(), 11);
            b.extend([true, true]);
            push(&mut b, (self.id & 0x3_FFFF).into(), 18);
            b.push(self.remote);
        } else {
            push(&mut b, self.id.into(), 11);
            b.extend([self.remote, false]);
        }
        b.push(self.fd);
        let mut brs = None;
        if self.fd {
            b.push(false);
            brs = Some(b.len());
            b.extend([self.switch, self.passive]);
        } else if self.extended {
            b.push(false);
        }
        push(&mut b, self.dlc.into(), 4);
        self.data.iter().for_each(|&d| push(&mut b, d.into(), 8));
        if !self.fd {
            b.extend(remainder(&b, &[15, 14, 10, 8, 7, 4, 3, 0], false));
        }
        // Stuffed, and where the bit rate switch comes among them.
        let (mut out, mut run, mut stuffed, mut fast) = (vec![], 0, 0, None);
        let last = b.len() - 1;
        for (k, &bit) in b.iter().enumerate() {
            run = if out.last() == Some(&bit) { run + 1 } else { 1 };
            out.push(bit);
            if brs == Some(k) && bit {
                fast = Some(out.len() - 1);
            }
            if run == 5 && !(self.fd && k == last) {
                out.push(!bit);
                (run, stuffed) = (1, stuffed + 1);
            }
        }
        if self.fd {
            let gray = [0b000, 0b001, 0b011, 0b010, 0b110, 0b111, 0b101, 0b100][stuffed % 8];
            let mut tail = vec![];
            push(&mut tail, gray, 3);
            tail.push(gray.count_ones() % 2 == 1);
            let powers: &[usize] = match self.data.len() {
                0..=16 => &[17, 16, 14, 13, 11, 6, 4, 3, 1, 0],
                _ => &[21, 20, 13, 11, 7, 4, 3, 0],
            };
            let crc = remainder(&[&out[..], &tail].concat(), powers, true);
            tail.extend(crc);
            for four in tail.chunks(4) {
                out.push(!out.last().unwrap());
                out.extend(four);
            }
        }
        let delimiter = out.len();
        out.extend([true, !acked, true]);
        out.extend([true; 7]);
        let at_data_rate = |k: usize| fast.is_some_and(|f| f < k && k < delimiter);
        let bits = out.into_iter().enumerate();
        (bits.map(|(k, b)| (b, at_data_rate(k))).collect(), delimiter)
    }
}

/// A bus from idle, with a bit's length in ticks at each rate.
pub struct Bus {
    pub bit: [f64; 2],
    /// Where in a bit its nodes sample it, at each rate.
    pub point: [f64; 2],
    pub at: f64,
    pub high: bool,
    pub edges: Vec<Tick>,
    /// Each frame sent, by its start bit's edge.
    pub sent: Vec<(Tick, Sent)>,
}

impl Bus {
    /// Idle for `idle` bits first.
    pub fn new(bit: [f64; 2], idle: f64) -> Self {
        Self {
            bit,
            point: [0.75; 2],
            at: idle * bit[0],
            high: true,
            edges: vec![],
            sent: vec![],
        }
    }

    pub fn now(&self) -> Tick {
        self.at.ceil() as Tick
    }

    pub fn hold(&mut self, high: bool, bits: f64) {
        if high != self.high {
            self.edges.push(self.now());
            self.high = high;
        }
        self.at += bits * self.bit[0];
    }

    /// Bits of a frame. The one the rate changes in runs at one up to its sample point.
    pub fn bits(&mut self, bits: &[Bit]) {
        for (k, &(high, fast)) in bits.iter().enumerate() {
            let next = bits.get(k + 1).map_or(fast, |b| b.1);
            // The last bit before the data rate is BRS, and the CRC delimiter the first after it.
            let (from, to) = match (k > 0 && bits[k - 1].1 && !fast, !fast && next) {
                (true, _) => (1, 0),
                (_, true) => (0, 1),
                _ => (usize::from(fast), usize::from(fast)),
            };
            let len = self.point[from] * self.bit[from] + (1.0 - self.point[to]) * self.bit[to];
            self.hold(high, len / self.bit[0]);
        }
    }

    /// A frame acknowledged, and the least pause after it.
    pub fn send(&mut self, f: &Sent) {
        self.sent.push((self.now(), f.clone()));
        self.bits(&f.bits(true).0);
        self.hold(true, 3.0);
    }

    pub fn idle(&mut self, bits: f64) {
        self.hold(true, bits);
    }

    /// The first `n` bits of a frame, then an error flag of `flag` bits and the 11 after it.
    pub fn broken(&mut self, f: &Sent, n: usize, flag: f64) {
        self.bits(&f.bits(true).0[..n]);
        self.hold(false, flag);
        self.hold(true, 11.0);
    }

    /// The line, recorded for `tail` bits more, or to as many before where it is negative.
    pub fn wires(&self, tail: f64) -> Wires {
        let end = (self.at + tail * self.bit[0]).ceil() as Tick;
        Wires {
            lines: vec![Line {
                initial: true,
                edges: self.edges.iter().copied().filter(|&e| e < end).collect(),
                gaps: vec![],
            }],
            end,
            reversed: false,
        }
    }
}

/// The settings that read a bus of these bits, in nanoseconds, at the default sample points.
pub fn rates(bit: [f64; 2]) -> Vec<(&'static str, Setting)> {
    let rate = |ns: f64| Setting::Int((1e9 / ns).round() as i64);
    vec![("bitrate", rate(bit[0])), ("data_bitrate", rate(bit[1]))]
}
