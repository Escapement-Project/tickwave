//! Pairs of edges: which edges pair and which are left out, with ties, gaps and two sources, held to
//! the rule as written, worked out edge by edge; and what a limit, a span and a read in stretches
//! give.

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_format::encode::{Options, encode};
use escapement_tickwave_format::header::Offset;
use escapement_tickwave_format::model::{
    self, Channel, ChannelData, Digital, Gap, Ratio, Shaping, Source, SourceFormat,
};
use escapement_tickwave_view::pairs::{
    EdgeKind, LISTED, Pair, PairEnd, PairReader, PairUnit, Pairs, Past,
};
use escapement_tickwave_view::shape::ChannelShape;
use escapement_tickwave_view::time::parse_time;
use escapement_tickwave_view::{Cache, Recording};

use EdgeKind::{Edge, Fall, Rise};

static NEVER: AtomicBool = AtomicBool::new(false);
const MHZ: Ratio = Ratio::integer(1_000_000).unwrap();

/// A digital channel, low at first, of source `source`.
#[derive(Clone, Debug)]
struct Line {
    source: u32,
    offset: i64,
    edges: Vec<i64>,
    gaps: Vec<Gap>,
    end: i64,
    /// The ticks a shape keeps of it.
    kept: Range<i64>,
}

impl Line {
    fn new(edges: &[i64], end: i64) -> Self {
        Self {
            source: 0,
            offset: 0,
            edges: edges.to_vec(),
            gaps: vec![],
            end,
            kept: 0..end,
        }
    }

    /// The edges it keeps, each with the level after it.
    fn levels(&self) -> Vec<(i64, bool)> {
        let (mut level, mut gaps) = (false, self.gaps.iter().peekable());
        let mut out = vec![];
        for &t in &self.edges {
            while let Some(g) = gaps.next_if(|g| g.to <= t) {
                level = g.level;
            }
            level = !level;
            if self.kept.contains(&t) {
                out.push((t, level));
            }
        }
        out
    }
}

fn source(origin: i64, stretch: Ratio) -> Source {
    let mut s = Source::new(SourceFormat::Other("pairs-test".into()), MHZ);
    (s.origin, s.stretch) = (origin, Some(stretch).filter(|&r| r != Ratio::ONE));
    s
}

fn recorded(lines: &[Line], sources: Vec<Source>, length: i64) -> Recording {
    let channels = lines.iter().enumerate().map(|(c, l)| Channel {
        name: format!("D{c}"),
        source_name: format!("D{c}"),
        source: l.source,
        data: ChannelData::Digital(Digital {
            initial: false,
            end: l.end,
            count: l.edges.len() as u64,
            edges: Box::new(l.edges.clone().into_iter()),
            gaps: l.gaps.clone(),
        }),
        shaping: Shaping::default()
            .with_offset((l.offset != 0).then(|| Offset::new(l.offset, Offset::DELAY.into())))
            .with_kept(Some(model::Kept { from: 0, to: l.end })),
    });
    let mut options = Options::default();
    (options.level, options.block_bytes) = (1, 128);
    let file = encode(
        model::Recording {
            timebase: MHZ,
            length,
            channels: channels.collect(),
            derived: vec![],
            sources,
        },
        &options,
    )
    .unwrap_or_else(|e| panic!("{e}: {lines:?}"));
    Recording::open(Arc::new(file), Cache::new(64 << 20)).unwrap()
}

fn one_source(lines: &[Line], length: i64) -> Recording {
    recorded(lines, vec![source(0, Ratio::ONE)], length)
}

fn end(channel: usize, kind: EdgeKind) -> PairEnd {
    PairEnd { channel, kind }
}

fn all(rec: &Recording, first: PairEnd, second: PairEnd) -> Pairs {
    rec.pairs([first, second], 0..i64::MAX, &NEVER).unwrap()
}

fn times(p: &Pairs) -> Vec<(i64, i64)> {
    let mut all: Vec<(i64, i64)> = p.shortest.iter().map(|p| (p.from, p.to)).collect();
    all.sort_unstable();
    all
}

/// Requests at 100, 200, 300 and 400, the one at 200 unanswered; answers at 50, before any
/// request, 130, 340 and 360, the last a second one; and 400's past the end.
#[test]
fn a_request_pairs_with_the_next_answer_and_the_rest_are_left_out() {
    let request = Line::new(&[100, 110, 200, 210, 300, 310, 400, 410], 500);
    let handler = Line::new(&[50, 60, 130, 140, 340, 350, 360, 370], 500);
    let rec = one_source(&[request, handler], 500);
    let p = all(&rec, end(0, Rise), end(1, Rise));
    assert_eq!(times(&p), [(100, 130), (300, 340)]);
    assert_eq!((p.count, p.median), (2, Some(30)));
    let pair = |from, to, ticks| Pair { from, to, ticks };
    assert_eq!(p.shortest, [pair(100, 130, 30), pair(300, 340, 40)]);
    assert_eq!(p.longest, [pair(300, 340, 40), pair(100, 130, 30)]);
    assert_eq!(p.alone[0].first, [200]);
    assert_eq!(p.alone[1].first, [360]);
    assert_eq!(p.unsure.first, [50, 400]);
    assert!(p.done && p.wider.is_none(), "{:?}", p.wider);
    // Each half of the capture alone: 200's partner may lie past the first's end.
    let half = |span: Range<i64>| {
        let p = rec.pairs([end(0, Rise), end(1, Rise)], span, &NEVER);
        let p = p.unwrap();
        (times(&p), p.alone.map(|a| a.first), p.unsure.first)
    };
    let none = || [vec![], vec![]];
    assert_eq!(half(0..250), (vec![(100, 130)], none(), vec![50, 200]));
    let last = [vec![], vec![360]];
    assert_eq!(half(250..500), (vec![(300, 340)], last, vec![400]));
    let first = [vec![200], vec![]];
    assert_eq!(half(120..320), (vec![], first, vec![130, 300]));
    // From the answer to the next request is the same rule.
    let back = all(&rec, end(1, Rise), end(0, Rise));
    assert_eq!(times(&back), [(50, 100), (130, 200), (360, 400)]);
}

/// Edges at one time: a setup of 0 to the clock's edge there, and a hold of 0 from it.
#[test]
fn two_edges_at_one_time_are_a_pair_of_none_both_ways() {
    let rec = one_source(
        &[Line::new(&[10, 50, 80], 100), Line::new(&[20, 30, 50], 100)],
        100,
    );
    let setup = all(&rec, end(0, Edge), end(1, Rise));
    assert_eq!(times(&setup), [(10, 20), (50, 50)]);
    assert_eq!(setup.shortest[0].ticks, 0);
    let hold = all(&rec, end(1, Rise), end(0, Edge));
    assert_eq!(times(&hold), [(50, 50)]);
    assert_eq!(hold.alone[0].first, [20]);
}

#[test]
fn one_channel_gives_its_widths_and_periods() {
    let rec = one_source(&[Line::new(&[10, 15, 30, 37, 50, 52], 100)], 100);
    let high = all(&rec, end(0, Rise), end(0, Fall));
    assert_eq!(times(&high), [(10, 15), (30, 37), (50, 52)]);
    assert_eq!(high.unsure.count, 0);
    let low = all(&rec, end(0, Fall), end(0, Rise));
    assert_eq!(times(&low), [(15, 30), (37, 50)]);
    // An edge of both kinds ends one pair and begins the next; the last one is in a pair already.
    let periods = all(&rec, end(0, Rise), end(0, Rise));
    assert_eq!(times(&periods), [(10, 30), (30, 50)]);
    assert_eq!((periods.unsure.count, periods.alone[0].count), (0, 0));
    let every = all(&rec, end(0, Edge), end(0, Edge));
    assert_eq!(every.count, 5);
}

/// Three setup times: the short one is on the data's fall, so its rises alone don't show it.
#[test]
fn both_edges_of_a_channel_are_told_where_they_make_more_pairs() {
    let data = Line::new(&[10, 29, 50], 100);
    let clock = Line::new(&[20, 25, 30, 35, 60, 65], 100);
    let rec = one_source(&[data, clock], 100);
    let p = all(&rec, end(0, Rise), end(1, Rise));
    assert_eq!((p.count, p.shortest[0].ticks), (2, 10));
    let wider = p.wider.as_ref().unwrap();
    assert_eq!((wider.end, wider.count), (0, 3));
    let (from, to, ticks) = (29, 30, 1);
    assert_eq!(wider.shortest, Pair { from, to, ticks });
    let limit = p.unit.limit(&parse_time("5 us").unwrap(), MHZ);
    assert_eq!(p.past(limit), Some(Past { under: 0, over: 2 }));
    assert_eq!(p.wider_past(limit), Some(Past { under: 1, over: 2 }));
}

/// A pair at the limit is neither under nor over it, and a limit between two ticks parts them.
#[test]
fn a_limit_parts_the_pairs_exactly() {
    let first = Line::new(&[0, 1, 100, 101, 200, 201, 300, 301], 400);
    let second = Line::new(&[9, 10, 110, 111, 210, 211, 311, 312], 400);
    // Each of the source's ticks two thirds of the recording's: 9, 10, 10 and 11 of them.
    let two_thirds = Ratio::new(2, 3).unwrap();
    let rec = recorded(&[first, second], vec![source(0, two_thirds)], 400);
    let p = all(&rec, end(0, Rise), end(1, Rise));
    assert_eq!(p.unit, PairUnit::Source(two_thirds));
    let past = |text: &str| {
        let limit = p.unit.limit(&parse_time(text).unwrap(), MHZ);
        let past = p.past(limit).unwrap();
        (past.under, past.over)
    };
    // 10 of its ticks are 6.6… µs, and 9 are 6 µs exactly.
    assert_eq!(past("6 us"), (0, 3));
    assert_eq!(past("6.6 us"), (1, 3));
    assert_eq!(past("6.7 us"), (3, 1));
    assert_eq!(past("0 us"), (0, 4));
    assert_eq!(past("1 s"), (4, 0));
    assert_eq!(p.unit.format(10, MHZ), "6.7\u{a0}µs");
}

/// Between two sources, a time is the recording's ticks, read to the coarser one's tick.
#[test]
fn two_sources_time_a_pair_to_the_coarser_one() {
    for (num, den, step) in [(2, 3, Ratio::ONE), (3, 2, Ratio::new(3, 2).unwrap())] {
        let stretch = Ratio::new(num, den).unwrap();
        let mut second = Line::new(&[30, 60], 90);
        second.source = 1;
        let sources = vec![source(0, Ratio::ONE), source(0, stretch)];
        let rec = recorded(&[Line::new(&[10, 70], 200), second], sources, 200);
        let p = all(&rec, end(0, Rise), end(1, Rise));
        assert_eq!(p.unit, PairUnit::Axis(step));
        assert_eq!(p.shortest[0].ticks, 30 * num as i64 / den as i64 - 10);
    }
}

/// More pairs than an answer lists: the shortest and the longest are, the earliest of equal ones.
#[test]
fn only_so_many_pairs_are_listed() {
    let n = LISTED as i64 + 200;
    let first: Vec<i64> = (0..n).flat_map(|k| [k * 100, k * 100 + 1]).collect();
    let second: Vec<i64> = (0..n)
        .flat_map(|k| [k * 100 + 10 + k % 3, k * 100 + 20])
        .collect();
    let rec = one_source(
        &[Line::new(&first, n * 100), Line::new(&second, n * 100)],
        n * 100,
    );
    let p = all(&rec, end(0, Rise), end(1, Rise));
    assert_eq!(p.count, n as u64);
    assert_eq!((p.shortest.len(), p.longest.len()), (LISTED, LISTED));
    let of = |sign: i64| {
        let mut all: Vec<(i64, i64)> = (0..n).map(|k| (sign * (10 + k % 3), k * 100)).collect();
        all.sort_unstable();
        all.truncate(LISTED);
        all
    };
    let listed = |sign: i64, l: &[Pair]| -> Vec<(i64, i64)> {
        l.iter().map(|p| (sign * p.ticks, p.from)).collect()
    };
    assert_eq!(listed(1, &p.shortest), of(1));
    assert_eq!(listed(-1, &p.longest), of(-1));
}

/// A small generator, the same on every run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, n: u64) -> i64 {
        self.0 = (self.0)
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) % n) as i64
    }
}

/// One edge of the rule's kinds: its exact time as a fraction, its axis tick, its place on its
/// source's timeline, and which of the kinds it is.
#[derive(Clone, Copy, Debug)]
struct Event {
    at: (i128, i128),
    axis: i64,
    timeline: i64,
    kinds: [bool; 2],
}

fn cmp(a: (i128, i128), b: (i128, i128)) -> std::cmp::Ordering {
    (a.0 * b.1).cmp(&(b.0 * a.1))
}

/// Every pair in order, the edges left out at each end, those that can't be told, and how many edges
/// there are of each kind.
type Told = (Vec<(i64, i64, i64)>, [Vec<i64>; 2], Vec<i64>, [u64; 2]);

/// The rule as written, over every edge: each edge looks at the one before it and the one after.
fn by_the_rule(lines: &[Line], sources: &[Source], ends: [PairEnd; 2], span: &Range<i64>) -> Told {
    let exact = |l: &Line, k: i64| {
        let s = &sources[l.source as usize];
        // One of the source's ticks lasts `n / d` of the recording's.
        let (m, rate) = (s.stretch.unwrap_or(Ratio::ONE), s.timebase);
        let n = i128::from(m.num()) * i128::from(MHZ.num()) * i128::from(rate.den());
        let d = i128::from(m.den()) * i128::from(rate.num());
        (i128::from(s.origin) * d + i128::from(k + l.offset) * n, d)
    };
    let mut events: Vec<Event> = vec![];
    let mut unknown = vec![];
    let used = match ends[0].channel == ends[1].channel {
        true => vec![ends[0].channel],
        false => vec![ends[0].channel, ends[1].channel],
    };
    for &c in &used {
        let l = &lines[c];
        for (k, level) in l.levels() {
            let takes = |e: PairEnd| {
                e.channel == c
                    && match e.kind {
                        Rise => level,
                        Fall => !level,
                        Edge => true,
                    }
            };
            let at = exact(l, k);
            let axis = at.0.div_euclid(at.1) as i64;
            let kinds = ends.map(takes);
            if kinds != [false, false] && span.contains(&axis) {
                let timeline = k + l.offset;
                events.push(Event {
                    at,
                    axis,
                    timeline,
                    kinds,
                });
            }
        }
        // Before its data starts, in its gaps, and past its end.
        unknown.push((None, Some(exact(l, l.kept.start))));
        let gaps = l.gaps.iter();
        unknown.extend(gaps.map(|g| (Some(exact(l, g.from)), Some(exact(l, g.to)))));
        unknown.push((Some(exact(l, l.kept.end)), None));
    }
    // At one time, the first kind's edge is the earlier.
    events.sort_by(|a, b| cmp(a.at, b.at).then(b.kinds[0].cmp(&a.kinds[0])));
    let sure = |a: &Event, b: &Event| {
        !unknown.iter().any(|&(from, to)| {
            from.is_none_or(|from| cmp(from, b.at).is_le())
                && to.is_none_or(|to| cmp(to, a.at).is_gt())
        })
    };
    let shared = lines[ends[0].channel].source == lines[ends[1].channel].source;
    let (mut pairs, mut alone, mut unsure) = (vec![], [vec![], vec![]], vec![]);
    let paired = |a: &Event, b: &Event| a.kinds[0] && b.kinds[1] && sure(a, b);
    for (i, e) in events.iter().enumerate() {
        let before = i.checked_sub(1).map(|i| &events[i]);
        let after = events.get(i + 1);
        if let Some(b) = before.filter(|b| paired(b, e)) {
            let ticks = match shared {
                true => e.timeline - b.timeline,
                false => e.axis - b.axis,
            };
            pairs.push((ticks, b.axis, e.axis));
        } else if after.is_some_and(|a| paired(e, a)) {
        } else if e.kinds[0] {
            match after.is_some_and(|a| sure(e, a)) {
                true => alone[0].push(e.axis),
                false => unsure.push(e.axis),
            }
        } else {
            match before.is_some_and(|b| sure(b, e)) {
                true => alone[1].push(e.axis),
                false => unsure.push(e.axis),
            }
        }
    }
    let edges = [0, 1].map(|k| events.iter().filter(|e| e.kinds[k]).count() as u64);
    (pairs, alone, unsure, edges)
}

/// Random channels, on one source or two, moved, trimmed, with gaps: every rule over them, over the whole
/// capture and a part of it, read at once and in stretches, gives what the rule as written does.
#[test]
fn random_captures_pair_as_the_rule_says() {
    let seen = pair_random_captures(7, 150, 1, &[(2, 3), (4, 3), (3, 2)]);
    // Every case came up often: pairs, both kinds alone, unsure ones, and pairs at one time.
    assert!(seen.iter().all(|&n| n > 1000), "{seen:?}");
}

/// The same between captures of different rates, as a merge has them: a second source whose ticks
/// are 5 and 12 of the first's, stretched by a hair and by much.
#[test]
fn random_captures_of_two_rates_pair_as_the_rule_says() {
    let stretches = [(2, 3), (4, 3), (3, 2), (3, 5), (1001, 1000), (7, 5)];
    for slower in [5, 12] {
        let seen = pair_random_captures(slower, 60, slower, &stretches);
        assert!(seen.iter().all(|&n| n > 100), "{slower}: {seen:?}");
    }
}

/// `rounds` random captures from `seed`, a second source's ticks `slower` times the first's and
/// stretched by one of `stretches`, each held to the rule. How many pairs came up, edges alone at
/// each end, unsure ones, and pairs at one time.
fn pair_random_captures(seed: u64, rounds: u32, slower: u64, stretches: &[(u64, u64)]) -> [u64; 5] {
    let mut d = Dice(seed);
    let mut seen = [0u64; 5];
    // How much longer the axis is where the second source's ticks are longer.
    let longer = slower as i64;
    for round in 0..rounds {
        let two = round % 3 == 0;
        let (n, by) = stretches[d.roll(stretches.len() as u64) as usize];
        let stretch = Ratio::new(n, by).unwrap();
        let mut sources = vec![source(0, Ratio::ONE)];
        if two {
            let mut second = source(d.roll(5), stretch);
            second.timebase = Ratio::new(MHZ.num(), slower).unwrap().lowest();
            sources.push(second);
        }
        let line = |d: &mut Dice, source: u32, offset: i64| {
            let (mut edges, mut gaps, mut t) = (vec![], vec![], 1 + d.roll(9));
            for _ in 0..d.roll(40) {
                edges.push(t);
                t += 1 + d.roll(6);
                if d.roll(12) == 0 {
                    let to = t + 1 + d.roll(8);
                    let level = d.roll(2) == 0;
                    gaps.push(Gap { from: t, to, level });
                    t = to + 1 + d.roll(3);
                }
            }
            let end = t + d.roll(9);
            Line {
                source,
                offset,
                edges,
                gaps,
                end,
                kept: 0..end,
            }
        };
        // One channel starts at the axis's tick 0, as every recording's first does.
        let offset = d.roll(4);
        let mut lines = [line(&mut d, 0, 0), line(&mut d, u32::from(two), offset)];
        let mut rec = recorded(&lines, sources.clone(), 600 * longer);
        if round % 3 == 1 {
            // Moved and trimmed as it is read, as a capture being shaped is.
            let l = &mut lines[1];
            let from = d.roll((l.end as u64 / 2).max(1));
            l.kept = from..from + 1 + d.roll((l.end - from) as u64);
            let (keep, by) = (
                l.kept.start + l.offset..l.kept.end + l.offset,
                d.roll(40) - 20,
            );
            l.offset += by;
            let (channel, keep) = (1, Some(keep));
            rec = rec.shaped(&[ChannelShape { channel, by, keep }]).unwrap();
        }
        for &(a, b) in &[(0, 1), (1, 0), (0, 0)] {
            for first in [Rise, Fall, Edge] {
                for second in [Rise, Fall, Edge] {
                    let ends = [end(a, first), end(b, second)];
                    let from = d.roll(60 * slower);
                    for span in [i64::MIN..i64::MAX, from..from + d.roll(90 * slower)] {
                        let (in_order, alone, unsure, edges) =
                            by_the_rule(&lines, &sources, ends, &span);
                        let mut pairs = in_order.clone();
                        pairs.sort_unstable();
                        let key = |p: &Pair| (p.ticks, p.from, p.to);
                        let said = |p: Pairs| {
                            assert_eq!(p.edges, edges);
                            let listed: Vec<_> = p.shortest.iter().map(key).collect();
                            assert_eq!(p.count, listed.len() as u64);
                            let median = pairs.get(pairs.len().saturating_sub(1) / 2);
                            assert_eq!(p.median, median.map(|m| m.0));
                            (listed, p.alone.map(|a| a.first), p.unsure.first)
                        };
                        let why = format!("round {round}, {ends:?} over {span:?} of {lines:?}");
                        let whole = rec.pairs(ends, span.clone(), &NEVER).unwrap();
                        let wider = whole.wider.as_ref().map(|w| (w.end, w.count));
                        assert_eq!(
                            said(whole),
                            (pairs.clone(), alone.clone(), unsure.clone()),
                            "{why}"
                        );
                        let mut reader = PairReader::new(&rec, ends, span.clone(), &NEVER).unwrap();
                        let mut to = span.start.max(-20);
                        let mut each = vec![];
                        let mut take = |p: Pair| each.push(key(&p));
                        while !reader.read_each(&rec, to, &NEVER, &mut take).unwrap() {
                            to += 1 + d.roll(20 * slower);
                            to = if to > 700 * longer { i64::MAX } else { to };
                        }
                        assert_eq!(each, in_order, "{why}, each");
                        let stretches = reader.pairs();
                        assert_eq!(
                            said(stretches),
                            (pairs.clone(), alone.clone(), unsure.clone()),
                            "{why}, in stretches"
                        );
                        // Both edges of an end, where that makes more pairs than either end does.
                        let more = (0..2).filter(|&e| ends[e].kind != Edge).map(|e| {
                            let mut wide = ends;
                            wide[e].kind = Edge;
                            by_the_rule(&lines, &sources, wide, &span).0.len() as u64
                        });
                        let most = more.max().filter(|&m| m > pairs.len() as u64);
                        assert_eq!(wider.map(|w| w.1), most, "{why}");
                        let counts = [pairs.len(), alone[0].len(), alone[1].len(), unsure.len()];
                        for (s, n) in seen.iter_mut().zip(counts) {
                            *s += n as u64;
                        }
                        seen[4] += pairs.iter().filter(|p| p.0 == 0).count() as u64;
                    }
                }
            }
        }
    }
    seen
}
