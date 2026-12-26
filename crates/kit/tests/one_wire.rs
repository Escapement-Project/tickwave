//! The 1-Wire decoder of `crates/external/decoders/one-wire` gives, item for item, what one written
//! on the trait does (`by_hand`), whatever happens to the line.

#[path = "by_hand/one_wire.rs"]
#[allow(dead_code)]
mod by_hand;
#[path = "../../external/decoders/one-wire/src/lib.rs"]
mod with_kit;

use escapement_tickwave_decode::{
    Item, Span, Tick,
    testing::{Checks, Line, Wires},
};
use escapement_tickwave_kit::factory;

const US: Tick = 1_000;

/// A bus with a few transactions, most of whose pulses are as they should be.
fn bus(r: &mut fastrand::Rng) -> Wires {
    let mut edges = vec![];
    let mut t = r.i64(1..200) * US;
    let mut low = |t: &mut Tick, us: Tick, rest: Tick| {
        edges.extend([*t, *t + us * US + 7]);
        *t += (us + rest) * US + 100;
    };
    for _ in 0..r.usize(1..6) {
        if r.u8(..8) > 0 {
            low(&mut t, r.i64(480..900), r.i64(15..60));
            if r.u8(..5) > 0 {
                low(&mut t, r.i64(60..240), r.i64(100..500));
            } else {
                t += 600 * US;
            }
        }
        let command = [0x33, 0x55, 0xF0, 0xCC, 0x44][r.usize(..5)];
        let slots = match command {
            0xF0 => 192,
            0x33 | 0x55 => 64 + 8 * r.usize(..3),
            _ => 8 * r.usize(..4),
        };
        // Some stop part-way.
        let slots = if r.u8(..4) == 0 {
            r.usize(..=slots)
        } else {
            slots
        };
        for k in 0..8 + slots {
            let one = if k < 8 {
                command >> k & 1 == 1
            } else {
                r.bool()
            };
            let us = if one { r.i64(1..14) } else { r.i64(16..120) };
            low(&mut t, us, r.i64(2..80));
        }
    }
    let end = if r.bool() {
        t + 2_000 * US
    } else {
        r.i64(1..=t)
    };
    let mut gaps = vec![];
    if r.u8(..3) == 0 {
        let start = r.i64(1..=end);
        gaps.push(Span {
            start,
            end: start + r.i64(1..500 * US),
        });
    }
    let line = Line {
        initial: true,
        edges,
        gaps,
    };
    Wires {
        lines: vec![line],
        end,
        reversed: false,
    }
}

fn alike(mut i: Item) -> String {
    i.fields.sort_by_key(|f| f.field);
    format!("{i:?}")
}

#[test]
fn it_gives_what_one_written_on_the_trait_does() {
    let mut n = [0; 3];
    for seed in 0..600 {
        let w = bus(&mut fastrand::Rng::with_seed(seed));
        let of = |f| Checks::new(f, &[]).reading(17).pass(&w).unwrap().remove(0);
        let by_hand = of(by_hand::factory()).into_iter().map(alike);
        let with_kit = of(factory::<with_kit::OneWire>()).into_iter().map(|i| {
            n[usize::from(i.id.kind.0)] += 1;
            alike(i)
        });
        let (by_hand, with_kit): (Vec<_>, Vec<_>) = (by_hand.collect(), with_kit.collect());
        for (a, b) in by_hand.iter().zip(&with_kit) {
            assert_eq!(a, b, "seed {seed}");
        }
        assert_eq!(by_hand.len(), with_kit.len(), "seed {seed}");
    }
    println!("{n:?} resets, bytes and ROM codes");
    assert!(n.iter().all(|&n| n > 200), "{n:?}");
}

#[test]
fn it_holds_to_the_contract() {
    for seed in 0..60 {
        let w = bus(&mut fastrand::Rng::with_seed(seed));
        let checks = Checks::new(factory::<with_kit::OneWire>(), &[]);
        checks
            .all(&w)
            .unwrap_or_else(|e| panic!("seed {seed}: {e}"));
    }
}
