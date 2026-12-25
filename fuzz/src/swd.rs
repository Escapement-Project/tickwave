//! SWD as a structured input sends it: transfers, line resets, selection sequences and any bits at
//! all, on a clock that stops at times, begun and ended anywhere, with some bits turned over. It's
//! held to one answer as [`windows`](crate::windows) holds the other decoders, and to each transfer
//! of a link that sent only good ones.

use crate::windows::{Asks, Chain, one_answer};
use crate::wires::{Line, Wires};
use arbitrary::{Arbitrary, Result, Unstructured};
use escapement_tickwave_decode::{Host, InputSpec, Setting, Span, Tick, Time};
use escapement_tickwave_decoders::{adiv5, sessions, swd};

#[derive(Arbitrary, Debug)]
pub struct Transfer {
    /// APnDP, RnW, A2 and A3 in the low bits, then which acknowledge.
    head: u8,
    data: u32,
    /// The idle cycles after it.
    idle: u8,
}

#[derive(Arbitrary, Debug)]
pub enum Part {
    One(Transfer),
    /// The same, so many times WAITed before it's taken.
    Waited(Transfer, u8),
    /// So many ones past 45, then two zeros.
    Reset(u8),
    /// JTAG to SWD, SWD to JTAG, SWD to dormant, or the 128 bits of a selection alert.
    Select(u8),
    Bits(u64, u8),
    /// The clock stops for so many of its periods.
    Pause(u8),
}

fn parts(u: &mut Unstructured<'_>) -> Result<Vec<Part>> {
    let n = u.int_in_range(0..=12)?;
    (0..n).map(|_| u.arbitrary()).collect()
}

#[derive(Arbitrary, Debug)]
pub struct Case {
    #[arbitrary(with = parts)]
    parts: Vec<Part>,
    /// Ticks from a fall to a rise, and from there to a fall.
    halves: (u8, u8),
    setting: u8,
    /// Bits left out at the start and the end.
    skip: u8,
    drop: u8,
    flips: Option<[u16; 2]>,
    gap: Option<(u16, u8, bool)>,
    pulse: u8,
    memory: bool,
    most: u8,
    every: u8,
    starts: [u16; 2],
    len: u8,
    after: u8,
}

/// What's sent a clock at a time, and for how many periods the clock stops before each.
#[derive(Default)]
struct Sent {
    bits: Vec<bool>,
    pauses: Vec<(usize, u8)>,
    /// The transfers, by their first bit.
    transfers: Vec<usize>,
    turn: usize,
    orun: bool,
}

impl Sent {
    fn lsb(&mut self, value: u128, n: u32) {
        self.bits.extend((0..n).map(|k| value >> k & 1 == 1));
    }

    fn transfer(&mut self, t: &Transfer, ack: u8) {
        let [ap, read, a2, a3] = [0, 1, 2, 3].map(|k| t.head >> k & 1 == 1);
        self.transfers.push(self.bits.len());
        let parity = ap ^ read ^ a2 ^ a3;
        self.bits
            .extend([true, ap, read, a2, a3, parity, false, true]);
        let turn = vec![true; self.turn];
        self.bits.extend(&turn);
        self.lsb(ack.into(), 3);
        let data = ack == 1 || self.orun;
        if !(read && data) {
            self.bits.extend(&turn);
        }
        if data {
            self.lsb(t.data.into(), 32);
            self.bits.push(t.data.count_ones() % 2 == 1);
            if read {
                self.bits.extend(&turn);
            }
        }
        self.lsb(0, u32::from(t.idle % 12) + 2);
    }
}

const ALERT: u128 = 0x19BC_0EA2_E3DD_AFE9_8685_2D95_6209_F392;

pub fn run(c: &Case) {
    reach(c);
}

/// How many good transfers it held the decoder to, and how many items its windows held to the
/// pass's.
pub fn reach(c: &Case) -> [usize; 2] {
    // Its turnaround and its data phases are the settings' until a write says otherwise.
    let turn = c.setting % 4 + 1;
    let orun = c.setting & 4 != 0;
    let mut s = Sent {
        turn: turn.into(),
        orun,
        ..Sent::default()
    };
    s.lsb(u128::MAX, 60);
    s.lsb(0, 4);
    let mut good = turn == 1
        && c.skip < 128
        && c.drop < 128
        && c.flips.is_none()
        && c.gap.is_none()
        && c.pulse < 200;
    for p in &c.parts {
        match p {
            Part::One(t) => {
                let ack = [1, 1, 1, 1, 1, 2, 4, 1][usize::from(t.head >> 4 & 7)];
                // What a write to DP 0x4 says of the link is the decoder's to follow, not this sender's.
                good &= t.head & 0b1111 != 0b0100;
                s.transfer(t, ack);
            }
            Part::Waited(t, n) => {
                good &= t.head & 0b1111 != 0b0100;
                (0..n % 4).for_each(|_| s.transfer(t, 2));
                s.transfer(t, 1);
            }
            Part::Reset(n) => {
                s.lsb(u128::MAX, 45 + u32::from(n % 16));
                s.lsb(0, 2);
                good &= n % 16 >= 5;
            }
            Part::Select(k) => {
                good = false;
                match k % 4 {
                    0 => s.lsb(0xE79E, 16),
                    1 => s.lsb(0xE73C, 16),
                    2 => s.lsb(0xE3BC, 16),
                    _ => {
                        s.lsb(0xFF, 8);
                        s.lsb(ALERT, 128);
                    }
                }
            }
            Part::Bits(bits, n) => {
                good = false;
                s.lsb((*bits).into(), u32::from(n % 65));
            }
            Part::Pause(n) => s.pauses.push((s.bits.len(), *n)),
        }
    }
    for k in c.flips.iter().flatten() {
        if let Some(k) = usize::from(*k).checked_rem(s.bits.len()) {
            s.bits[k] ^= true;
        }
    }
    let skip = usize::from(c.skip.saturating_sub(127));
    let upto = (s.bits.len()).saturating_sub(c.drop.saturating_sub(127).into());

    let [low, high] = [c.halves.0, c.halves.1].map(|h| Tick::from(h % 16) + 2);
    let mut clock = Line {
        initial: false,
        edges: vec![],
        gaps: vec![],
    };
    let mut data = clock.clone();
    let (mut at, mut level, mut rises) = (5, false, vec![]);
    let mut pauses = s.pauses.iter().peekable();
    for (k, &bit) in s.bits.iter().enumerate() {
        while let Some((_, n)) = pauses.next_if(|p| p.0 <= k) {
            at += Tick::from(*n) * (low + high);
        }
        if (skip..upto).contains(&k) {
            if bit != level {
                data.edges.push(at);
                level = bit;
            }
            clock.edges.extend([at + low, at + low + high]);
        }
        rises.push(at + low);
        at += low + high;
    }
    let end = at + 40;
    if let Some((from, len, of_clock)) = c.gap {
        let start = Tick::from(from) % end;
        let gap = Span {
            start,
            end: start + Tick::from(len) + 1,
        };
        match of_clock {
            true => clock.gaps.push(gap),
            false => data.gaps.push(gap),
        }
    }
    let lines = vec![clock, data];
    let input = |most| InputSpec::Wire {
        source: Box::new(Wires {
            lines: lines.clone(),
            end,
            reversed: c.setting & 8 != 0,
            without: vec![],
            most,
        }),
        local: None,
    };
    let pulse = Setting::Time(Time::ns(u64::from(c.pulse.saturating_sub(199) / 4)));
    let settings = vec![
        swd::turnaround(turn),
        swd::orundetect(orun),
        ("pulse_at_least", pulse),
    ];
    if good {
        let mut h = Host::default();
        let all = vec![Span {
            start: Tick::MIN,
            end: Tick::MAX,
        }];
        let of = swd::factory();
        let name = of.definition().name.clone();
        let a = h.add(name, of, input(usize::MAX), &settings, all);
        let a = a.expect("it binds");
        h.run_until(|_| false).expect("no refusal");
        let items = h.store(a).items().values();
        let mut got: Vec<Tick> = items
            .filter(|i| i.id.kind == swd::TRANSFER)
            .map(|i| i.id.anchor)
            .collect();
        got.sort_unstable();
        let want: Vec<Tick> = s.transfers.iter().map(|&k| rises[k]).collect();
        assert_eq!(got, want, "the transfers' first rises");
    }
    let asks = Asks {
        every: c.every,
        starts: c.starts,
        len: c.len,
        after: c.after,
    };
    let stacked = match c.memory {
        true => vec![adiv5::adi_factory(), adiv5::mem_factory()],
        false => vec![sessions::factory()],
    };
    let chain = Chain {
        root: (swd::factory(), settings),
        stacked,
    };
    let most = usize::from(c.most) + 1;
    let cut = [input(most), input(most)];
    let held = one_answer(&chain, input(usize::MAX), cut, end, asks);
    [if good { s.transfers.len() } else { 0 }, held]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the corpus reaches: `cargo test --lib -- --ignored --nocapture swd`.
    #[test]
    #[ignore = "reads fuzz/corpus/decode_swd_sent"]
    fn swd_reach_of_the_corpus() {
        let (mut n, mut all) = (0, [0; 2]);
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/corpus/decode_swd_sent");
        for e in std::fs::read_dir(dir).unwrap() {
            let bytes = std::fs::read(e.unwrap().path()).unwrap();
            let Ok(case) = Case::arbitrary(&mut Unstructured::new(&bytes)) else {
                continue;
            };
            let [good, held] = reach(&case);
            n += 1;
            all = [all[0] + good, all[1] + held];
        }
        println!(
            "{n} cases: {} good transfers, {} items in windows",
            all[0], all[1]
        );
    }
}
