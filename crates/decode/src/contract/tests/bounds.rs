//! What a frame may hold, at the host's own bound and with frames that meet it by an edge.

use super::kit::*;
use crate::{
    contract::*,
    output::{CutBy, Tick},
};

const HOLDS: usize = 1 << 16;

/// A frame is a whole transaction, however many clocks: from line 0's fall to its rise.
struct Transactions;

impl WireDecoder for Transactions {
    type State = ();
    type Frame<'a> = (Tick, Tick, usize);

    plain!();

    fn start(&self, _: Option<Tick>) {}

    fn read(&self, (): &(), wire: &mut Wire<'_>) -> Result<Self::Frame<'_>, Stop> {
        let start = wire.fall(0)?.at;
        loop {
            let e = wire.next()?;
            if e.rose(0) {
                return Ok((start, e.at, wire.passed().len()));
            }
        }
    }

    fn take(&self, (): &mut (), (start, end, edges): Self::Frame<'_>, out: &mut Out<'_>) {
        let mut item = out.item(WHOLE_KIND, start);
        item.set(A, Val::Word(edges as u64));
        item.close(end);
    }

    fn cut(&self, (): &mut (), _: Cut, _: &mut Out<'_>) {}
}

/// A clock on line 1 that never stops, a tick to an edge, and line 0 low for as many edges as each
/// `held` says, after as many with it high as it says.
fn clocked(held: &[(usize, usize)]) -> Lines {
    let (mut at, mut clock, mut changes) = (10, false, vec![]);
    let mut run = |changes: &mut Vec<_>, at: &mut Tick, n: usize| {
        for _ in 0..n {
            clock = !clock;
            changes.push((*at, 1, clock));
            *at += 1;
        }
    };
    for &(before, low) in held {
        run(&mut changes, &mut at, before);
        changes.push((at, 0, false));
        run(&mut changes, &mut at, low + 1);
        changes.push((at, 0, true));
        at += 1;
    }
    changes.sort_by_key(|c| (c.0, c.1));
    wire(2, 1, at + 100, changes)
}

/// Fills that end a read near the bound, and the host's own.
fn fills() -> Vec<Ways> {
    let filled = |fill| Ways {
        fill,
        room: 1 << 14,
        ..WHOLE
    };
    let mut ways = [256, 30_000, HOLDS - 1, HOLDS, HOLDS + 1]
        .map(filled)
        .to_vec();
    ways.extend([5000, 40_000].map(|fill| Ways {
        restored: true,
        ..filled(fill)
    }));
    ways
}

#[test]
fn a_frames_edges_are_counted_from_its_first() {
    let lines = clocked(&[
        (30_000, 40_000),
        (30_000, 40_000),
        (100, 10),
        (60_000, 65_000),
    ]);
    let ran = alike(&frames::<Transactions>, &lines, &fills());
    assert_eq!(ran.cuts().len(), 1, "only where the recording ends");
    assert_eq!(ran.first_fields().len(), 4);
}

#[test]
fn a_frame_of_too_many_edges_is_cut_and_the_input_goes_on() {
    // The select is one edge with a clock's, and the deselect one of its own.
    let most = HOLDS - 2;
    let lines = clocked(&[(5, most), (5, most + 1), (5, 20)]);
    let ran = alike(&frames::<Transactions>, &lines, &fills());
    assert_eq!(ran.first_fields(), [&*HOLDS.to_string(), "22"]);
    let [dense, end] = ran.cuts()[..] else {
        panic!("{:?}", ran.cuts());
    };
    assert_eq!((dense.by, end.by), (CutBy::TooDense, CutBy::RecordingEnd));
    // It goes on from the very tick: the edge that was too many is the next one read.
    let k = (ran.told.iter()).position(|t| *t == Told::Cut(dense, second(&lines)));
    assert_eq!(ran.told[k.unwrap() + 1], Told::Begin(dense.at));
}

/// Where line 0 falls the second time.
fn second(lines: &Lines) -> Tick {
    let falls = lines.stretches[0]
        .changes
        .iter()
        .filter(|c| c.1 == 0 && !c.2);
    falls.map(|c| c.0).nth(1).unwrap()
}

#[test]
fn a_ticks_edges_are_shown_together() {
    // The line pulses at one tick, so that two of the frame's edges share it: the last that fit, or
    // one that does and one that doesn't.
    for pulse in [HOLDS - 3, HOLDS - 2, HOLDS - 1] {
        let mut lines = clocked(&[(0, HOLDS + 50), (5, 20)]);
        let changes = &mut lines.stretches[0].changes;
        let (at, _, level) = changes[pulse + 2];
        changes.insert(pulse + 3, (at, 1, !level));
        changes.insert(pulse + 4, (at, 1, level));
        let ran = alike(&frames::<Transactions>, &lines, &fills());
        assert_eq!(ran.first_fields(), ["22"]);
        assert_eq!(ran.cuts()[0].by, CutBy::TooDense);
    }
}

#[test]
fn a_tick_of_too_many_edges_is_passed_over() {
    let changes = |n: usize| {
        let mut changes = vec![(10, 0, false), (15, 1, true)];
        changes.extend((0..n).map(|k| (20, 1, k % 2 == 1)));
        changes.extend([(30, 0, true), (40, 0, false), (50, 0, true)]);
        changes
    };
    let read = |n| {
        alike(
            &frames::<Transactions>,
            &wire(2, 1, 100, changes(n)),
            &fills(),
        )
    };
    let whole = read(HOLDS - 4);
    assert_eq!(whole.first_fields(), [&*(HOLDS - 1).to_string(), "2"]);
    // The tick is lost, and the select with it.
    let over = read(HOLDS + 1);
    assert_eq!(over.first_fields(), ["2"]);
    let cut = Cut {
        at: 20,
        by: CutBy::TooDense,
    };
    assert!(over.told.contains(&Told::Cut(cut, 10)) && over.told.contains(&Told::Begin(21)));
}

/// After line 0 falls, wants to know that the next thousand ticks pass, and what line 1 is then.
struct Later;

impl WireDecoder for Later {
    type State = ();
    type Frame<'a> = Tick;

    plain!();

    fn start(&self, _: Option<Tick>) {}

    fn read(&self, (): &(), wire: &mut Wire<'_>) -> Result<Tick, Stop> {
        let at = wire.fall(0)?.at;
        wire.level_at(1, at + 100)?;
        Ok(at)
    }

    fn take(&self, (): &mut (), at: Tick, out: &mut Out<'_>) {
        out.item(WHOLE_KIND, at).close(at + 100);
    }

    fn cut(&self, (): &mut (), _: Cut, _: &mut Out<'_>) {}
}

/// A frame that holds as many edges as one may, and waits for time and not for another, isn't cut.
#[test]
fn a_full_frame_that_waits_for_time_is_whole() {
    let mut changes = vec![(10, 0, false)];
    changes.extend((1..8).map(|k| (10 + k, 1, k % 2 == 1)));
    changes.extend([(200, 1, false), (210, 0, true), (220, 0, false)]);
    let lines = wire(2, 1, 400, changes);
    let ways: Vec<Ways> = (ways().into_iter())
        .flat_map(|how| {
            [None, Some(30)].map(|creep| Ways {
                creep,
                holds: 8,
                ..how
            })
        })
        .collect();
    let ran = alike(&frames::<Later>, &lines, &ways);
    assert_eq!((ran.items().count(), ran.cuts().len()), (2, 1));
}
