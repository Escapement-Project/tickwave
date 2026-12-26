//! Every pair of edges, held to what the viewers say of the same capture: the core's `pairs`, which is
//! their "Edge to edge", and its `periods`, which is their reading of a clock.

mod drawn;

use std::ops::Range;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_look::{Lengths, pairs};
use escapement_tickwave_view::pairs::{EdgeKind, Pair, PairEnd};
use escapement_tickwave_view::{Cache, ChannelKind, Recording};
use serde_json::{Value, json};

use EdgeKind::{Edge, Fall, Rise};

static NEVER: AtomicBool = AtomicBool::new(false);

/// A small generator, the same on every run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, n: i64) -> i64 {
        self.0 = (self.0)
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) % n as u64) as i64
    }

    /// A channel of up to 60 edges, some of them after lost samples.
    fn channel(&mut self, ticks: i64) -> Value {
        let (from, edges) = (self.roll(20), 1 + self.roll(60));
        let wave = (0..edges).map(|_| match self.roll(10) {
            0 => {
                let lost = [1 + self.roll(5), 1 + self.roll(40), 1 + self.roll(9)];
                let then = ["low", "high"][self.roll(2) as usize];
                json!({"lost": lost, "then": then})
            }
            _ => json!(1 + self.roll(30)),
        });
        json!({"ticks": ticks, "from": from, "wave": wave.collect::<Vec<_>>()})
    }
}

/// Holds the pairs of `ends` in `span` to the core's. Gives how many pairs there are, edges alone and
/// edges that can't be told.
fn same(rec: &Recording, ends: [PairEnd; 2], span: &Range<i64>, why: &str) -> [u64; 4] {
    let why = format!("{why}: {ends:?} over {span:?}");
    let want = rec.pairs(ends, span.clone(), &NEVER).unwrap();
    let (mut all, mut lengths) = (Vec::new(), Lengths::default());
    let found = pairs(rec, ends, span, &NEVER, |p| {
        lengths.add(p.ticks, p.from);
        all.push(p);
    });
    let found = found.unwrap();
    assert_eq!(found.unit, want.unit, "{why}");
    assert_eq!(found.pairs, want.count, "{why}");
    assert_eq!(found.alone, [0, 1].map(|i| want.alone[i].count), "{why}");
    assert_eq!(found.unsure, want.unsure.count, "{why}");
    assert!(all.is_sorted_by_key(|p| p.from), "{why}");
    let median = lengths.figures().map(|f| f.median);
    assert_eq!(median, want.median.map(|m| m as f64), "{why}");
    all.sort_by_key(|p: &Pair| (p.ticks, p.from));
    all.truncate(want.shortest.len());
    assert_eq!(all, want.shortest, "{why}");
    [found.pairs, found.alone[0], found.alone[1], found.unsure]
}

/// Holds the periods of `channel` in `span` to the core's. Gives how many there are.
fn same_periods(rec: &Recording, channel: usize, span: &Range<i64>, why: &str) -> u64 {
    let rise = PairEnd {
        channel,
        kind: Rise,
    };
    let mut lengths = Lengths::default();
    pairs(rec, [rise; 2], span, &NEVER, |p| {
        lengths.add(p.ticks, p.from)
    })
    .unwrap();
    let want = rec.periods(channel, span.clone(), &NEVER).unwrap().stats;
    let got = lengths.figures();
    assert_eq!(
        got.as_ref()
            .map(|f| (f.count, f.least, f.most, Some(f.median as i64))),
        want.as_ref()
            .map(|s| (s.count, s.source_min, s.source_max, s.source_median)),
        "{why}: channel {channel} over {span:?}"
    );
    got.map_or(0, |f| f.count)
}

#[test]
fn random_captures_pair_as_the_viewers_have_it() {
    let mut dice = Dice(5);
    let (mut seen, mut periods) = ([0; 4], 0);
    for round in 0..300 {
        // One source, or a second with two ticks in each of the first's.
        let ticks = 1 + dice.roll(2);
        let test = json!({"channels": {"A": dice.channel(1), "B": dice.channel(ticks)}});
        let file = Arc::new(drawn::recording(&test));
        let rec = Recording::open(file, Cache::new(1 << 20)).unwrap();
        let from = dice.roll(400);
        for span in [0..rec.length(), from..from + 1 + dice.roll(600)] {
            let why = format!("round {round} of {test}");
            for (a, b) in [(0, 1), (1, 0), (0, 0)] {
                for (first, second) in [(Rise, Rise), (Edge, Fall), (Fall, Edge), (Edge, Edge)] {
                    let end = |channel, kind| PairEnd { channel, kind };
                    let got = same(&rec, [end(a, first), end(b, second)], &span, &why);
                    (0..4).for_each(|i| seen[i] += got[i]);
                }
            }
            periods += same_periods(&rec, 0, &span, &why) + same_periods(&rec, 1, &span, &why);
        }
    }
    assert!(seen.iter().all(|&n| n > 5_000), "{seen:?}");
    assert!(periods > 5_000, "{periods}");
}

/// Recordings of a kind that random ones aren't: real captures, long gaps, and gap lists in pages.
#[test]
fn recordings_pair_as_the_viewers_have_it() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = 0;
    for file in [
        "web/fixtures/identify-swd.tickwave",
        "web/fixtures/identify-jtag.tickwave",
        "web/fixtures/paged-gaps.tickwave",
        "web/fixtures/leading-gap.tickwave",
        "web/fixtures/middle-gap.tickwave",
        "web/fixtures/energy.tickwave",
        "testdata/decoders/swd-wait-runs.tickwave",
    ] {
        let bytes = Arc::new(std::fs::read(root.join(file)).unwrap());
        let rec = Recording::open(bytes, Cache::new(1 << 24)).unwrap();
        let digital = |c: &usize| rec.channels()[*c].kind == ChannelKind::Digital;
        let digital: Vec<usize> = (0..rec.channels().len()).filter(digital).collect();
        let (a, b) = (digital[0], digital[digital.len() - 1]);
        let length = rec.length();
        for span in [0..length, length / 3..length / 2 + 1] {
            for channels in [[a, b], [b, a], [a, a]] {
                for kinds in [[Rise, Edge], [Fall, Fall]] {
                    let ends = [0, 1].map(|i| PairEnd {
                        channel: channels[i],
                        kind: kinds[i],
                    });
                    found += same(&rec, ends, &span, file)[0];
                }
            }
            found += same_periods(&rec, a, &span, file);
        }
    }
    assert!(found > 10_000, "{found}");
}
