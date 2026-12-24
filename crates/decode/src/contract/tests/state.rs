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
    for (past, field) in [
        (outer(FURTHEST + 1, 0), "`ended`"),
        (outer(Tick::MIN, 0), "`ended`"),
        (outer(0, MOST + 1), "`count`"),
    ] {
        let why = write(&past, &mut vec![]).unwrap_err();
        assert!(why.contains(field) && why.contains("`Raw`"), "{why}");
        let bytes = postcard::to_allocvec(&past).unwrap();
        assert_eq!(read_all::<Outer>(&bytes), Err(why));
    }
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
