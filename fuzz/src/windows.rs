//! The reference decoders in windows: a stack on wires a structured input builds, which gives the
//! same whatever its reads and wherever it goes on from a checkpoint, and has in a window what it
//! has there in a pass, short pulses left out or not.
//!
//! An input is a head of `HEAD` bytes, then a decoder target's.

use crate::contract::{came_to, holds_the_passs};
use crate::wires::{self, CHAINS, Case};
use arbitrary::{Arbitrary, Unstructured};
use escapement_tickwave_decode::{
    AnalysisId, Factory, Host, HostOptions, InputSpec, Keeping, Setting, Span, Tick, Time,
};
use escapement_tickwave_decoders::{adiv5, cjtag, clock, i2c, jtag, jtagdp, sessions, swd, uart};

pub const HEAD: usize = 9;

/// How a host is asked for windows of what it decodes.
#[derive(Clone, Copy, Debug)]
pub struct Asks {
    /// Checkpoints so many ticks apart.
    pub every: u8,
    /// The windows' starts and length, the first asked for after so many steps.
    pub starts: [u16; 2],
    pub len: u8,
    pub after: u8,
}

pub type Settings = Vec<(&'static str, Setting)>;

/// A decoder of the wire, and those stacked on it in turn, each on the one before.
pub struct Chain {
    pub root: (Factory, Settings),
    pub stacked: Vec<Factory>,
}

fn host(chain: &Chain, input: InputSpec, keep: Vec<Span>) -> (Host, Vec<AnalysisId>) {
    let mut h = Host::new(HostOptions::default());
    let (factory, settings) = &chain.root;
    let name = factory.definition().name.clone();
    let a = h.add(name, factory.clone(), input, settings, keep.clone());
    let mut ids = vec![a.expect("it binds")];
    for f in &chain.stacked {
        let on = InputSpec::Upstream(ids[ids.len() - 1]);
        let a = h.add(
            f.definition().name.clone(),
            f.clone(),
            on,
            &[],
            keep.clone(),
        );
        ids.push(a.expect("it binds"));
    }
    (h, ids)
}

/// Holds `chain` to one answer: in one pass on `whole`, and on `cut`, the same lines read less at a
/// time, from its own checkpoints and in windows. The lines end by `end`.
pub fn one_answer(
    chain: &Chain,
    whole: InputSpec,
    cut: [InputSpec; 2],
    end: Tick,
    asks: Asks,
) -> usize {
    let mut held = 0;
    let all = vec![Span {
        start: Tick::MIN,
        end: Tick::MAX,
    }];
    let (mut pass, ids) = host(chain, whole, all.clone());
    pass.run_until(|_| false).expect("no refusal");
    for &a in &ids {
        assert_eq!(pass.stopped(a), None);
        assert_eq!(pass.left_open(a).1, 0, "items left open");
    }
    let root = ids[0];
    let [again, windows] = cut;

    let (mut h, _) = host(chain, again, all);
    let (mut last, mut restores) = (Tick::MIN, 0);
    for step in 1u32.. {
        if !h.step().expect("no refusal") {
            break;
        }
        if step % (u32::from(asks.every % 16) + 1) == 0 && h.consumed(root) > last && restores < 48
        {
            restores += 1;
            last = h.consumed(root);
            let at = h.checkpoint(root).expect("a state that's read back");
            h.restore(&at).expect("its own checkpoint");
        }
    }
    for &a in &ids {
        assert_eq!(came_to(&pass, a), came_to(&h, a), "{}", pass.name(a));
    }

    let (mut h, _) = host(chain, windows, vec![]);
    let keeping = Keeping::new(Tick::from(asks.every) + 8, 1 << 18);
    h.keep_checkpoints(root, keeping).expect("it's a wire's");
    let window = |start: u16| {
        // At times past the end, by up to a tenth of it.
        let start = Tick::from(start) % (end + end / 10 + 1);
        Span {
            start,
            end: start + Tick::from(asks.len) * 4 + 1,
        }
    };
    for _ in 0..asks.after {
        if !h.step().expect("no refusal") {
            break;
        }
    }
    for (k, start) in asks.starts.into_iter().enumerate() {
        if k == 1 {
            h.run_until(|_| false).expect("no refusal");
        }
        let window = window(start);
        let d = h.derive(root, window).expect("a source that forks");
        h.run_until(|h| h.window_settled(d.window))
            .expect("no refusal");
        if !d.provisional {
            held += holds_the_passs(&h, d.window, window, &pass, &ids);
        }
        h.retire(d.window);
    }
    held
}

pub fn run(data: &[u8]) {
    reach(data);
}

/// How many items its windows held to the pass's.
pub fn reach(data: &[u8]) -> usize {
    let Some((head, rest)) = data.split_at_checked(HEAD) else {
        return 0;
    };
    let Ok(case) = Case::arbitrary(&mut Unstructured::new(rest)) else {
        return 0;
    };
    let two = |k: usize| u16::from_le_bytes([head[k], head[k + 1]]);
    let asks = Asks {
        every: head[2],
        starts: [two(3), two(5)],
        len: head[7],
        after: head[8],
    };
    let ns = |n: u8| Setting::Time(Time::ns(u64::from(n)));
    let set = case.setting;
    let (chain, ports, without) = match head[0] % 6 {
        0 | 1 => {
            let settings = vec![swd::turnaround(set % 4 + 1), swd::orundetect(set & 4 != 0)];
            let stacked = match head[0] % 6 {
                0 => vec![adiv5::adi_factory(), adiv5::mem_factory()],
                _ => vec![sessions::factory()],
            };
            let root = (swd::factory(), settings);
            (Chain { root, stacked }, 2, vec![])
        }
        2 => {
            let edges = [
                jtag::TdoEdge::Rise,
                jtag::TdoEdge::Fall,
                jtag::TdoEdge::IrCapture,
            ];
            let of = CHAINS[usize::from(set >> 4) % CHAINS.len()];
            let settings = vec![
                jtag::tdo_edge(edges[usize::from(set >> 1) % 3]),
                jtag::chain(of),
            ];
            let stacked = match of.first() {
                Some(4) => vec![jtagdp::factory(), adiv5::adi_factory()],
                _ => vec![],
            };
            let root = (jtag::factory(), settings);
            (
                Chain { root, stacked },
                4,
                if set & 1 == 0 {
                    vec![jtag::TDO]
                } else {
                    vec![]
                },
            )
        }
        3 => {
            let settings = vec![
                cjtag::assume_qualified(set & 1 != 0),
                cjtag::start_up(set & 2 != 0),
            ];
            let stacked = vec![jtag::factory()];
            let root = (cjtag::factory(), settings);
            (Chain { root, stacked }, 2, vec![])
        }
        4 => {
            let settings = vec![("pulse", ns(set % 16)), ("held", ns(set))];
            let root = (i2c::factory(), settings);
            let stacked = vec![];
            (Chain { root, stacked }, 2, vec![])
        }
        _ => {
            let root = match set & 1 {
                0 => (
                    clock::factory(),
                    vec![("pause", ns(set)), ("gap", ns(set / 4))],
                ),
                _ => (
                    uart::factory(),
                    vec![
                        ("measure", Setting::Flag(set & 2 != 0)),
                        ("baud", Setting::Int(115_200_000)),
                    ],
                ),
            };
            let stacked = vec![];
            (Chain { root, stacked }, 1, vec![])
        }
    };
    let mut chain = chain;
    // Half of the time none is too short. I2C judges them itself, by its own setting.
    let pulse = head[1].saturating_sub(128) / 8;
    if !chain.root.0.definition().judges_pulses {
        chain.root.1.push(("pulse_at_least", ns(pulse)));
    }
    let mut whole = case;
    let few = whole.window;
    whole.window = 0;
    let of_all = wires::wires(&whole, ports, without.clone());
    // Few enough ticks a read costs the UART's rate measuring far more than it finds.
    whole.window = few % 64 + 1;
    let cut = [
        wires::wires(&whole, ports, without.clone()),
        wires::wires(&whole, ports, without),
    ];
    one_answer(&chain, of_all, cut, Tick::from(whole.end) + 1, asks)
}

#[cfg(test)]
mod tests {
    /// What the corpus reaches: `cargo test --lib -- --ignored --nocapture windows`.
    #[test]
    #[ignore = "reads fuzz/corpus/decode_windows"]
    fn windows_reach_of_the_corpus() {
        let (mut n, mut held) = ([0; 6], [0; 6]);
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/corpus/decode_windows");
        for e in std::fs::read_dir(dir).unwrap() {
            let bytes = std::fs::read(e.unwrap().path()).unwrap();
            let which = usize::from(bytes.first().copied().unwrap_or(0)) % 6;
            n[which] += 1;
            held[which] += super::reach(&bytes);
        }
        println!("cases by stack {n:?}, items windows held {held:?}");
    }
}
