//! CAN on a bus a structured input drives: frames as a sender gives them, ones cut short by an error
//! flag, and any bits at all, with some of the edges moved. It's held to one answer as
//! [`windows`](crate::windows) holds the others, and to every frame of a bus that sent only good ones.

use crate::windows::{Asks, Chain, one_answer};
use crate::wires;
use arbitrary::{Arbitrary, Result, Unstructured};
use can_wire::{Bus, FD_LENGTHS, Sent, rates};
use escapement_tickwave_decode::{Host, InputSpec, Setting, Span, Status, Tick, Time};
use escapement_tickwave_decoders::can;

/// The sender its tests have, which shares nothing with the decoder.
#[allow(dead_code, reason = "the tests' own use the rest")]
#[path = "../../crates/decoders/tests/common/can_wire.rs"]
mod can_wire;

/// What `can_wire` makes its lines of.
struct Line {
    initial: bool,
    edges: Vec<Tick>,
    gaps: Vec<Span>,
}

struct Wires {
    lines: Vec<Line>,
    end: Tick,
    #[allow(dead_code, reason = "one line has no order")]
    reversed: bool,
}

#[derive(Arbitrary, Debug)]
pub struct FrameIn {
    id: u32,
    flags: u8,
    dlc: u8,
    data: [u8; 8],
}

#[derive(Arbitrary, Debug)]
pub enum Part {
    Frame(FrameIn),
    /// So many of its bits, then an error flag.
    Broken(FrameIn, u8, u8),
    /// Bits at the nominal rate.
    Bits(u32, u8),
    Idle(u8),
}

fn parts(u: &mut Unstructured<'_>) -> Result<Vec<Part>> {
    let n = u.int_in_range(0..=8)?;
    (0..n).map(|_| u.arbitrary()).collect()
}

#[derive(Arbitrary, Debug)]
pub struct Case {
    #[arbitrary(with = parts)]
    parts: Vec<Part>,
    /// Ticks in a bit, and in one at the data rate.
    bit: (u8, u8),
    idle: u8,
    inverted: bool,
    /// Edges to move, each by so many ticks.
    moved: Option<[(u16, i8); 3]>,
    gap: Option<(u16, u8)>,
    pulse: u8,
    /// Where the recording ends, in sixteenths of the bus's time, where that's short of it.
    cut: u8,
    most: u8,
    every: u8,
    starts: [u16; 2],
    len: u8,
    after: u8,
}

fn sent(f: &FrameIn) -> Sent {
    let [extended, fd, remote, switch, passive] = [0, 1, 2, 3, 4].map(|k| f.flags >> k & 1 == 1);
    let (dlc, remote) = (f.dlc % 16, remote && !fd);
    let len = match (fd, remote) {
        (true, _) => FD_LENGTHS[usize::from(dlc)],
        (_, true) => 0,
        _ => usize::from(dlc.min(8)),
    };
    Sent {
        id: f.id >> if extended { 3 } else { 21 },
        extended,
        remote,
        fd,
        switch: fd && switch,
        passive: fd && passive,
        dlc,
        data: f.data.iter().copied().cycle().take(len).collect(),
    }
}

pub fn run(c: &Case) {
    reach(c);
}

/// How many good frames it held the decoder to, and how many items its windows held to the pass's.
pub fn reach(c: &Case) -> [usize; 2] {
    // The fastest rate it takes has 50 ticks a bit. It is no slower at the data rate.
    let nominal = 50.0 + f64::from(c.bit.0);
    let bit = [nominal, (50.0 + f64::from(c.bit.1)).min(nominal)];
    let mut bus = Bus::new(bit, 12.0 + f64::from(c.idle % 16));
    let mut good = c.moved.is_none() && c.gap.is_none() && c.pulse < 200 && c.cut < 240;
    for p in &c.parts {
        match p {
            Part::Frame(f) => bus.send(&sent(f)),
            Part::Broken(f, n, flag) => {
                good = false;
                let f = sent(f);
                let n = usize::from(*n) % f.bits(true).0.len() + 1;
                bus.broken(&f, n, 6.0 + f64::from(flag % 7));
            }
            Part::Bits(bits, n) => {
                good = false;
                let bits: Vec<_> = (0..n % 33)
                    .map(|k| (bits.checked_shr(k.into()).unwrap_or(0) & 1 == 1, false))
                    .collect();
                bus.bits(&bits);
            }
            Part::Idle(n) => bus.idle(f64::from(*n)),
        }
    }
    let made = bus.wires(24.0);
    let mut end = made.end;
    if c.cut >= 240 {
        end = end * Tick::from(c.cut - 239) / 17 + 1;
    }
    let lines = made.lines.into_iter().map(|l| {
        let mut edges = l.edges;
        for &(k, by) in c.moved.iter().flatten() {
            if let Some(k) = usize::from(k).checked_rem(edges.len()) {
                edges[k] = (edges[k] + Tick::from(by) / 2).max(1);
            }
        }
        edges.sort_unstable();
        edges.dedup();
        edges.retain(|&e| e < end);
        let mut gaps = l.gaps;
        gaps.extend(c.gap.map(|(at, len)| {
            let start = Tick::from(at) % end;
            Span {
                start,
                end: start + Tick::from(len) + 1,
            }
        }));
        wires::Line {
            initial: l.initial ^ c.inverted,
            edges,
            gaps,
        }
    });
    let lines: Vec<_> = lines.collect();
    let input = |most| InputSpec::Wire {
        source: Box::new(wires::Wires {
            lines: lines.clone(),
            end,
            reversed: false,
            without: vec![],
            most,
        }),
        local: None,
    };
    let mut settings = rates(bit);
    settings.push(("inverted", Setting::Flag(c.inverted)));
    let pulse = Setting::Time(Time::ns(u64::from(c.pulse.saturating_sub(199) / 2)));
    settings.push(("pulse_at_least", pulse));
    if good {
        let mut h = Host::default();
        let all = vec![Span {
            start: Tick::MIN,
            end: Tick::MAX,
        }];
        let of = can::factory();
        let a = h.add(
            of.definition().name.clone(),
            of,
            input(usize::MAX),
            &settings,
            all,
        );
        let a = a.expect("it binds");
        h.run_until(|_| false).expect("no refusal");
        let whole = |at: Tick| {
            let i = h.store(a).items().values();
            let mut i = i.filter(|i| i.id.kind == can::FRAME && i.status == Some(Status::Complete));
            i.any(|i| i.start == at)
        };
        for sent in &bus.sent {
            assert!(whole(sent.0), "{bit:?} lacks {sent:?}");
        }
    }
    let asks = Asks {
        every: c.every,
        starts: c.starts,
        len: c.len,
        after: c.after,
    };
    let chain = Chain {
        root: (can::factory(), settings),
        stacked: vec![],
    };
    let most = usize::from(c.most) + 1;
    let held = one_answer(
        &chain,
        input(usize::MAX),
        [input(most), input(most)],
        end,
        asks,
    );
    [if good { bus.sent.len() } else { 0 }, held]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the corpus reaches: `cargo test --lib -- --ignored --nocapture can`.
    #[test]
    #[ignore = "reads fuzz/corpus/decode_can"]
    fn can_reach_of_the_corpus() {
        let (mut n, mut all) = (0, [0; 2]);
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/corpus/decode_can");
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
            "{n} cases: {} good frames, {} items in windows",
            all[0], all[1]
        );
    }
}
