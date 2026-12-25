//! `Lanes` gives what `Merge` does of one source's channels, at any size of read and of block:
//! changes at one tick, gaps, ticks split over blocks, and reads that stop and go on.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_format::encode::{Options, encode};
use escapement_tickwave_format::model::{
    self, Channel, ChannelData, Digital, Gap, Kept, Ratio, Shaping, Source, SourceFormat,
};
use escapement_tickwave_view::cursor::{
    Budget, DigitalCursor, Groups, Lanes, Merge, Seen, Told, Until,
};
use escapement_tickwave_view::{Cache, Error, Recording};

static NEVER: AtomicBool = AtomicBool::new(false);
const END: i64 = 3_000;

/// Deterministic numbers below `n`.
struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

fn channel(rng: &mut Random, k: usize, source: u32) -> Channel {
    let mut gaps = vec![];
    let mut at = 0;
    while rng.below(3) > 0 {
        let from = at + 1 + rng.below(900) as i64;
        let to = from + 1 + rng.below(60) as i64;
        if to >= END {
            break;
        }
        gaps.push(Gap {
            from,
            to,
            level: rng.below(2) == 1,
        });
        at = to;
    }
    // Edges on few enough ticks that channels often share one; some channels have none.
    let odds = [2, 5, 40, u64::MAX][rng.below(4) as usize];
    let edges: Vec<i64> = (1..END)
        .filter(|t| !gaps.iter().any(|g| (g.from..=g.to).contains(t)))
        .filter(|_| rng.below(odds) == 0)
        .collect();
    Channel {
        name: format!("D{k}"),
        source_name: format!("D{k}"),
        source,
        data: ChannelData::Digital(Digital {
            initial: rng.below(2) == 1,
            end: END,
            count: edges.len() as u64,
            edges: Box::new(edges.into_iter()),
            gaps,
        }),
        shaping: Shaping::default().with_kept(Some(Kept { from: 0, to: END })),
    }
}

/// A recording of so many channels on one source, which may start after the axis does, and one more
/// on another that starts with it.
fn recording(rng: &mut Random, channels: usize) -> Recording {
    let source = |origin| {
        let other = SourceFormat::Other("lanes-test".into());
        let mut s = Source::new(other, Ratio::integer(1000).unwrap());
        s.origin = origin;
        s
    };
    let origin = [0, 7][rng.below(2) as usize];
    let mut options = Options::default();
    options.level = 1;
    options.block_bytes = [64, 128, 1 << 16][rng.below(3) as usize];
    let model = model::Recording {
        timebase: Ratio::integer(1000).unwrap(),
        length: END + origin,
        channels: (0..=channels)
            .map(|k| channel(rng, k, u32::from(k == channels)))
            .collect(),
        derived: vec![],
        sources: vec![source(origin), source(0)],
    };
    let file = encode(model, &options).unwrap();
    Recording::open(Arc::new(file), Cache::new(64 << 20)).unwrap()
}

/// Cursors on the first source's channels.
fn cursors(r: &Recording, from: i64) -> Vec<DigitalCursor> {
    (0..r.channels().len() - 1)
        .map(|c| DigitalCursor::seek_timeline(r, c, from, &Budget::LARGE, &NEVER).unwrap())
        .collect()
}

#[test]
fn lanes_give_what_a_merge_gives_at_any_size_of_read() {
    let mut rng = Random(0x9e37_79b9_7f4a_7c15);
    let (mut told, mut shared) = (0, 0);
    for case in 0..400 {
        let r = recording(&mut rng, 1 + case % 4);
        let from = [0, rng.below(END as u64) as i64][rng.below(2) as usize];
        let mut merge = Merge::new(cursors(&r, from));
        let mut lanes = Lanes::of_plain(&r, &cursors(&r, from)).unwrap();
        let mut at = from;
        while at < END + 20 {
            let most = [1, 2, 3, 64, usize::MAX][rng.below(5) as usize];
            let step = [4, 200, 4_000][rng.below(3) as usize];
            let until = at + 1 + rng.below(step) as i64;
            let budget = Budget {
                items: most,
                ..Budget::LARGE
            };
            let mut groups = Groups::new();
            let end = Until::Source(until);
            let b = merge.next_in(&r, end, &budget, &NEVER, &mut groups);
            let mut expected = vec![];
            for g in groups.iter() {
                let t = merge.timeline(&g).unwrap();
                shared += usize::from(g.seen.len() > 1);
                expected.extend(g.seen.iter().map(|&(p, seen)| match seen {
                    Seen::Edge(e) => (t, p, Told::Change(e.level)),
                    Seen::Known { level, .. } => (t, p, Told::Found(level)),
                    Seen::Unknown { .. } => (t, p, Told::Lost),
                    other => panic!("{other:?}"),
                }));
            }
            let mut got = vec![];
            let tell = |t, k, what| got.push((t, k, what));
            let reached = lanes.next(&r, until, most, &budget, &NEVER, tell).unwrap();
            assert_eq!(got, expected, "case {case}, {at}..{until}, at most {most}");
            assert_eq!(reached, b.unwrap().reached, "case {case}, {at}..{until}");
            for k in 0..r.channels().len() - 1 {
                assert_eq!(lanes.level(k), merge.level(k), "case {case}, channel {k}");
            }
            told += got.len();
            at = reached;
        }
    }
    assert!(told > 100_000 && shared > 10_000, "{told} told, {shared}");
}

#[test]
fn a_cancelled_read_says_so() {
    let r = recording(&mut Random(5), 2);
    let mut lanes = Lanes::of_plain(&r, &cursors(&r, 0)).unwrap();
    let cancel = AtomicBool::new(true);
    let e = lanes.next(&r, END, 10, &Budget::LARGE, &cancel, |_, _, _| {
        panic!("told after a cancel")
    });
    assert!(matches!(e, Err(Error::Cancelled)), "{e:?}");
}
