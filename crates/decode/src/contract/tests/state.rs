//! What a state may hold. What wouldn't be read back is refused where it's written, by name.

use super::{super::state::*, kit::*};
use crate::{contract::*, output::Tick};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Outer {
    ended: Tick,
    inner: Vec<Inner>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Inner {
    count: usize,
    bits: Raw,
}

const FURTHEST: Tick = 1 << 60;
const MOST: usize = 1 << 62;

fn outer(ended: Tick, count: usize) -> Outer {
    let bits = Raw(u64::MAX);
    Outer {
        ended,
        inner: vec![Inner { count: 0, bits }, Inner { count, bits }],
    }
}

#[test]
fn a_state_is_held_to_its_bounds_as_it_is_written_and_as_it_is_read() {
    for fits in [outer(FURTHEST, MOST), outer(-FURTHEST, 0)] {
        let mut bytes = vec![];
        write(&fits, &mut bytes).unwrap();
        assert_eq!(read_all::<Outer>(&bytes), Ok(fits));
    }
    // A u128 has no bound, and twice a tick's distance from 0, doubled again for its sign, is how the
    // first tick of a state is written.
    let unheld = |ended: u128, count: u128| (ended << 2, vec![(count, Raw(u64::MAX))]);
    for (past, crafted, field) in [
        (outer(FURTHEST + 1, 0), unheld((1 << 60) + 1, 0), "`ended`"),
        (outer(0, MOST + 1), unheld(0, (1 << 62) + 1), "`count`"),
    ] {
        let why = write(&past, &mut vec![]).unwrap_err();
        assert!(why.contains(field) && why.contains("`Raw`"), "{why}");
        let mut bytes = vec![];
        write(&crafted, &mut bytes).unwrap();
        assert_eq!(read_all::<Outer>(&bytes), Err(why));
    }
    assert!(write(&outer(Tick::MIN, 0), &mut vec![]).is_err());

    let bits = Raw(0);
    let at = Some(FURTHEST + 1);
    let why = write(&Shape::Named { at, bits }, &mut vec![]).unwrap_err();
    assert!(why.contains("`at`"), "{why}");
    let mut bytes = vec![];
    write(&(3u32, Some(((1u128 << 60) + 1) << 2), bits), &mut bytes).unwrap();
    assert_eq!(read_all::<Shape>(&bytes), Err(why));
}

#[test]
fn a_number_takes_no_more_bits_than_its_type_has() {
    let mut most = [0xFF; 19];
    most[18] = 3;
    assert_eq!(read_all::<u128>(&most), Ok(u128::MAX));
    most[18] = 4;
    assert!(read_all::<u128>(&most).is_err());
    assert!(read_all::<u16>(&[0x80, 0x80, 4]).is_err());
}

#[test]
fn a_refused_state_leaves_no_bytes() {
    let mut bytes = vec![7];
    assert!(write(&(5, outer(FURTHEST + 1, 0)), &mut bytes).is_err());
    assert_eq!(bytes, [7]);
}

/// Five seconds into a recording of nanoseconds, a tick alone takes five bytes. One near the last takes what their distance
/// does, whatever lengths stand between the two.
#[test]
fn a_tick_near_the_last_takes_the_bytes_of_their_distance() {
    let bytes = |state: &Vec<(Tick, Option<Tick>)>| {
        let mut bytes = vec![];
        write(state, &mut bytes).unwrap();
        assert_eq!(
            read_all::<Vec<(Tick, Option<Tick>)>>(&bytes).as_ref(),
            Ok(state)
        );
        bytes.len()
    };
    let far = 5_000_000_000;
    let rises = |length: Option<Tick>| (0..100).map(|k| (far + 31 * k, length)).collect();
    let (count, first) = (1, 5);
    assert_eq!(bytes(&rises(None)), count + first + 99 + 100);
    // A length is written alone, in one byte here, after the one that says it's there.
    assert_eq!(bytes(&rises(Some(12))), count + first + 99 + 200);
    // Each before the one before it, and across 0.
    let back = (0..100).map(|k| (far - 31 * k, None)).collect();
    assert_eq!(bytes(&back), count + first + 99 + 100);
    assert_eq!(
        bytes(&vec![(-20, None), (20, None), (-20, None)]),
        1 + 3 * 2
    );
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum Shape {
    Unit,
    One(Tick),
    Two(i8, u128),
    Named { at: Option<Tick>, bits: Raw },
}

/// One of each thing serde gives a type to write.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Everything {
    flags: [bool; 2],
    small: (i8, i16, i32, u8, u16, u32),
    wide: (i128, u128, u64, Tick),
    real: (f32, f64),
    text: String,
    letter: char,
    unit: (),
    shapes: Vec<Shape>,
    ordered: BTreeMap<Tick, Vec<u8>>,
}

fn anything(r: &mut fastrand::Rng) -> Everything {
    fn tick(r: &mut fastrand::Rng) -> Tick {
        let most = [1, 100, 1 << 33, FURTHEST][r.usize(..4)];
        r.i64(-most..=most)
    }
    let shape = |r: &mut fastrand::Rng| match r.u8(..4) {
        0 => Shape::Unit,
        1 => Shape::One(tick(r)),
        2 => Shape::Two(r.i8(..), r.u128(..)),
        _ => Shape::Named {
            at: r.bool().then(|| tick(r)),
            bits: Raw(r.u64(..)),
        },
    };
    Everything {
        flags: [r.bool(), r.bool()],
        small: (
            r.i8(..),
            r.i16(..),
            r.i32(..),
            r.u8(..),
            r.u16(..),
            r.u32(..),
        ),
        wide: (r.i128(..), r.u128(..), r.u64(..=MOST as u64), tick(r)),
        real: (r.f32(), -r.f64()),
        text: (0..r.usize(..5)).map(|_| r.char(..)).collect(),
        letter: r.char(..),
        unit: (),
        shapes: (0..r.usize(..6)).map(|_| shape(r)).collect(),
        ordered: (0..r.usize(..4)).map(|k| (tick(r), vec![7; k])).collect(),
    }
}

#[test]
fn whatever_a_state_holds_is_read_back_and_changed_bytes_never_panic() {
    let mut r = fastrand::Rng::with_seed(5);
    for _ in 0..2_000 {
        let state = anything(&mut r);
        let mut bytes = vec![];
        write(&state, &mut bytes).unwrap();
        assert_eq!(read_all::<Everything>(&bytes).as_ref(), Ok(&state));
        for _ in 0..8 {
            let mut changed = bytes.clone();
            let at = r.usize(..changed.len());
            changed[at] = r.u8(..);
            changed.truncate(r.usize(at..=changed.len()));
            let _ = read_all::<Everything>(&changed);
        }
    }
}

/// A list says how many it holds. More than the bytes left could hold is refused before any is read.
#[test]
fn a_list_longer_than_its_bytes_is_refused() {
    assert_eq!(read_all::<Vec<u8>>(&[3, 5, 6, 7]), Ok(vec![5, 6, 7]));
    let why = read_all::<Vec<u8>>(&[3, 5, 6]).unwrap_err();
    assert!(why.contains("longer than its bytes"), "{why}");
}

#[test]
fn a_state_is_all_of_its_bytes() {
    let mut bytes = vec![];
    write(&outer(5, 6), &mut bytes).unwrap();
    assert!(read_all::<Outer>(&bytes[..bytes.len() - 1]).is_err());
    bytes.push(0);
    let why = read_all::<Outer>(&bytes).unwrap_err();
    assert!(why.contains("1 bytes past"), "{why}");
}

#[test]
fn a_map_without_an_order_does_not_write_the_same_twice() {
    let squares = || (0..40u32).map(|k| (k, k * k));
    assert_eq!(
        writes_the_same(&squares().collect::<BTreeMap<_, _>>()),
        Ok(())
    );
    assert!(writes_the_same(&squares().collect::<HashMap<_, _>>()).is_err());
}

/// A decoder of every line one may have, all of them high in turn. Its checkpoint holds their levels,
/// which are no number.
#[test]
fn every_line_a_decoder_may_have_is_kept_by_a_checkpoint() {
    struct Bus;
    impl EdgeDecoder for Bus {
        type State = ();

        plain!();

        fn start(&self, _: Option<Tick>) {}

        fn edge(&self, (): &mut (), e: &Edge, out: &mut Out<'_>) {
            let of = |f: &dyn Fn(u8) -> bool| {
                (0..64).fold(0u64, |v, line| v | u64::from(f(line)) << line)
            };
            let mut item = out.item(WHOLE_KIND, e.at);
            item.set(A, Val::Word(of(&|line| e.after(line))));
            item.set(B, Val::Word(of(&|line| e.changed(line))));
            item.close(e.at);
        }

        fn cut(&self, (): &mut (), _: Cut, _: &mut Out<'_>) -> Option<Tick> {
            None
        }

        fn holds(&self, (): &()) -> Option<Tick> {
            None
        }
    }

    let changes = (0..64).map(|line| (10 + Tick::from(line) / 2, line, true));
    let ran = alike(
        &edges::<Bus>,
        &wire(LINES_AT_MOST, 0, 100, changes.collect()),
        &ways(),
    );
    let words: Vec<(u64, u64)> = (ran.items())
        .map(|i| {
            (
                i.fields[0].1.parse().unwrap(),
                i.fields[1].1.parse().unwrap(),
            )
        })
        .collect();
    let want = (0..32).map(|k| (u64::MAX >> (62 - 2 * k), 3 << (2 * k)));
    assert_eq!(words, want.collect::<Vec<_>>());
}
