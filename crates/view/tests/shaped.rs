//! `Recording::shaped`: a channel read trimmed gives what the recording Save writes with the same
//! moves and trims gives, or refuses. Generated wires with gaps, on sources of one, three and half
//! an axis tick, against that recording, cut here from FORMAT.md, "Moved and trimmed channels";
//! then every committed view fixture, whose trimmed channels' lines are the whole ones clipped. The
//! last test holds the public reads to the lists the others cover, so a new one is put in a list.

mod common;

use std::collections::BTreeSet;
use std::ops::{ControlFlow, Range};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use common::{FIXTURES, fixture, open};
use escapement_tickwave_bench::digital_declaration;
use escapement_tickwave_format::encode::{Options, encode};
use escapement_tickwave_format::mapping::Mapping;
use escapement_tickwave_format::model::{
    Channel, ChannelData, Digital, Gap, Kept, Offset, Ratio, Recording as Model, Shaping, Source,
    SourceFormat,
};
use escapement_tickwave_format::writer::{WriteOptions, Writer};
use escapement_tickwave_view::cursor::{
    AnalogCursor, Budget, DigitalCursor, Groups, Lanes, Merge, Seen, Stretch, Until, timeline_map,
    whole_line,
};
use escapement_tickwave_view::probe::{self, EdgeAt, Known, Pulse};
use escapement_tickwave_view::shape::ChannelShape;
use escapement_tickwave_view::spans::Tick;
use escapement_tickwave_view::{Cache, ChannelKind, Error, Oversample, Query, Recording};

static NEVER: AtomicBool = AtomicBool::new(false);

const FAR: i64 = 1 << 40;

/// Each source's ticks a second, and the axis ticks one of them spans, as a fraction: the axis
/// ticks at 3 MHz, and the last source's clock is stretched to half its length.
const SOURCES: [(u64, (i64, i64)); 3] = [
    (3_000_000, (1, 1)),
    (1_000_000, (3, 1)),
    (3_000_000, (1, 2)),
];
/// The wires' length on the axis.
const LENGTH: i64 = 600;

/// xorshift64*: the same wires every run.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: i64) -> i64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as i64 % n
    }
}

/// A wire by the stretches it is known over, in its source's ticks from tick 0 to `to`.
#[derive(Clone, Debug)]
struct Wire {
    source: usize,
    to: i64,
    known: Vec<Stretch>,
}

/// Source `s`'s ticks over the axis's length, and the axis tick source tick `k` lies at.
fn ticks(s: usize) -> i64 {
    let (n, d) = SOURCES[s].1;
    LENGTH * d / n
}

fn axis(s: usize, k: i64) -> i64 {
    let (n, d) = SOURCES[s].1;
    (k * n).div_euclid(d)
}

fn wire(r: &mut Rng, source: usize) -> Wire {
    let to = ticks(source);
    let mut known = Vec::new();
    // From tick 0, or past a gap from there.
    let mut from = [0, 0, 1 + r.below(to / 6)][r.below(3) as usize];
    for _ in 0..=r.below(4) {
        if from >= to {
            break;
        }
        let end = [to, (from + 1 + r.below(to / 2)).min(to)][r.below(2) as usize];
        // No edge lies at a gap's end.
        let first = from + i64::from(from > 0);
        let last = (r.below(3) == 0).then_some(end - 1);
        let mut edges: Vec<i64> = (0..r.below(25))
            .map(|_| from + r.below(end - from))
            .chain(last)
            .filter(|&e| e >= first)
            .collect();
        edges.sort_unstable();
        known.push(Stretch {
            from,
            to: end,
            level: r.below(2) == 1,
            edges,
        });
        from = end + 1 + r.below(to / 8);
    }
    Wire { source, to, known }
}

/// `known` clipped to `kept`: each stretch's part in it, from the level just before that starts.
fn clipped(known: &[Stretch], kept: &Range<i64>) -> Vec<Stretch> {
    (known.iter())
        .filter_map(|s| {
            let (from, to) = (s.from.max(kept.start), s.to.min(kept.end));
            let inside = |e: &&i64| (from..to).contains(*e);
            (from < to).then(|| Stretch {
                from,
                to,
                level: s.level ^ (s.edges.iter().filter(|&&e| e < from).count() % 2 == 1),
                edges: s.edges.iter().filter(inside).copied().collect(),
            })
        })
        .collect()
}

/// `known`, from `kept.start`, as a file states it.
fn digital(known: &[Stretch], kept: &Range<i64>) -> Digital {
    let mut gaps = Vec::new();
    let mut at = kept.start;
    for s in known {
        if s.from > at {
            gaps.push(Gap {
                from: at,
                to: s.from,
                level: s.level,
            });
        }
        at = s.to;
    }
    let edges: Vec<i64> = known.iter().flat_map(|s| s.edges.clone()).collect();
    Digital {
        initial: (known.first()).is_some_and(|s| s.from == kept.start && s.level),
        end: at,
        count: edges.len() as u64,
        edges: Box::new(edges.into_iter()),
        gaps,
    }
}

/// `wires`, each cut to its `kept` and moved by its offset, both source ticks, as Save writes
/// them; and where the recording starts on the axis of the wires whole.
fn saved(wires: &[Wire], kept: &[Range<i64>], offsets: &[i64]) -> (Recording, i64) {
    let each = || wires.iter().zip(kept).zip(offsets);
    let start = |((w, k), o): ((&Wire, &Range<i64>), &i64)| axis(w.source, k.start + o);
    let end = |((w, k), o): ((&Wire, &Range<i64>), &i64)| axis(w.source, k.end + o);
    let base = each().map(start).min().unwrap();
    let channels = each()
        .enumerate()
        .map(|(c, ((w, k), &o))| Channel {
            name: format!("W{c}"),
            source_name: format!("w{c}"),
            source: w.source as u32,
            data: ChannelData::Digital(digital(&clipped(&w.known, k), k)),
            shaping: Shaping::default()
                .with_offset((o != 0).then(|| Offset::new(o, Offset::DELAY.into())))
                .with_kept(Some(Kept {
                    from: k.start,
                    to: k.end,
                })),
        })
        .collect();
    let sources = SOURCES.map(|(hz, (_, d))| {
        let test = SourceFormat::Other("test".into());
        let mut s = Source::new(test, Ratio::integer(hz).unwrap());
        s.stretch = (d != 1).then(|| Ratio::new(1, d as u64).unwrap());
        s.origin = -base;
        s
    });
    let model = Model {
        timebase: Ratio::integer(3_000_000).unwrap(),
        length: each().map(end).max().unwrap() - base,
        channels,
        derived: Vec::new(),
        sources: sources.into(),
    };
    // Small blocks, so a channel has several.
    let mut options = Options::default();
    options.block_bytes = 64;
    let file = encode(model, &options).unwrap();
    let rec = Recording::open(Arc::new(file), Cache::new(1 << 20)).unwrap();
    (rec, base)
}

/// `s` with its axis ticks `by` later and its ordinal `first` less.
fn seen(s: Seen, by: i64, first: u64) -> Seen {
    match s {
        Seen::Edge(mut e) => {
            e.axis += by;
            e.ordinal -= first;
            Seen::Edge(e)
        }
        Seen::Known {
            source_tick,
            axis,
            level,
        } => Seen::Known {
            source_tick,
            axis: axis + by,
            level,
        },
        Seen::Unknown { source_tick, axis } => Seen::Unknown {
            source_tick,
            axis: axis + by,
        },
        s => panic!("a digital cursor gives {s:?}"),
    }
}

/// What a cursor says of itself after each batch: the batch, where it reached and took, its level,
/// its next edge and its end.
type Batches = Vec<(Vec<Seen>, i64, usize, Option<bool>, u64, Option<i64>)>;

/// The batches a cursor sought at `from` gives up to `until`, `items` at a time, their axis ticks
/// `by` later and their ordinals `first` less.
fn batches(
    r: &Recording,
    c: usize,
    from: Until,
    until: Until,
    items: usize,
    (by, first): (i64, u64),
) -> Batches {
    let budget = Budget {
        items,
        ..Budget::LARGE
    };
    let mut cur = match from {
        Until::Axis(t) => DigitalCursor::seek(r, c, t, &budget, &NEVER),
        Until::Source(u) => DigitalCursor::seek_timeline(r, c, u, &budget, &NEVER),
    }
    .unwrap();
    let mut out = vec![(
        vec![],
        0,
        0,
        cur.level(),
        cur.next_ordinal() - first,
        cur.end(),
    )];
    loop {
        let mut got = Vec::new();
        let b = cur.next_in(r, until, &budget, &NEVER, &mut got).unwrap();
        let reached = match until {
            Until::Axis(_) => b.reached + by,
            Until::Source(_) => b.reached,
        };
        let got = got.into_iter().map(|s| seen(s, by, first)).collect();
        let next = cur.next_ordinal() - first;
        out.push((got, reached, b.taken, cur.level(), next, cur.end()));
        if b.reached >= until.limit() {
            return out;
        }
    }
}

/// A merge's group: its tick on its source's timeline and on the axis, and each port's level.
type Grouped = (i64, i64, Vec<(usize, Option<bool>)>);

/// The groups a merge over `ports` gives on their source's timeline, each with its axis tick `by`
/// later.
fn groups(r: &Recording, ports: &[usize], by: i64) -> Vec<Grouped> {
    let budget = Budget {
        items: 7,
        ..Budget::LARGE
    };
    let cursors = (ports.iter())
        .map(|&c| DigitalCursor::seek_timeline(r, c, -FAR, &budget, &NEVER).unwrap())
        .collect();
    let mut merge = Merge::new(cursors);
    let (mut groups, mut out) = (Groups::new(), Vec::new());
    loop {
        groups.clear();
        let b = (merge.next_in(r, Until::Source(FAR), &budget, &NEVER, &mut groups)).unwrap();
        for g in groups.iter() {
            let level = |s: &Seen| match *s {
                Seen::Edge(e) => Some(e.level),
                Seen::Known { level, .. } => Some(level),
                _ => None,
            };
            let at = g.seen.iter().map(|(p, s)| (*p, level(s))).collect();
            out.push((merge.timeline(&g).unwrap(), g.axis() + by, at));
        }
        if b.reached >= FAR {
            return out;
        }
    }
}

/// How often the generated trims met each case, so the sweep is known to cover it.
#[derive(Debug, Default)]
struct Met {
    trimmed: usize,
    starts_in_gap: usize,
    ends_in_gap: usize,
    never_known: usize,
    edge_at_start: usize,
    edge_at_end: usize,
    edge_shares_the_ends_tick: usize,
}

/// Two wires a source, trimmed and moved at random, read as the recording Save writes with those
/// trims and moves reads: its mapping, length, ends, edges and lines, cursors from any tick with
/// any budget, and a merge of a source's two.
#[test]
fn a_trimmed_channel_reads_as_the_recording_saved_with_its_trim() {
    let mut r = Rng(0x5EED);
    let mut met = Met::default();
    for case in 0..1_500 {
        let wires: Vec<Wire> = (0..6).map(|c| wire(&mut r, c / 2)).collect();
        let whole: Vec<Range<i64>> = wires.iter().map(|w| 0..w.to).collect();
        let (capture, none) = saved(&wires, &whole, &[0; 6]);
        assert_eq!(none, 0, "the wires start at their tick 0");
        let (mut shape, mut kept, mut offsets) = (Vec::new(), whole.clone(), vec![0; 6]);
        for (c, w) in wires.iter().enumerate() {
            let (n, d) = SOURCES[w.source].1;
            // A move of whole ticks of the source and of the axis.
            offsets[c] = [0, d * (r.below(81) - 40)][r.below(2) as usize];
            let keep = (r.below(4) > 0).then(|| {
                let from = r.below(LENGTH);
                from..from + 1 + r.below(LENGTH - from)
            });
            if let Some(keep) = &keep {
                // The first of the source's ticks at or past each end.
                let first = |t: i64| (t * d + n - 1).div_euclid(n);
                let from = first(keep.start).min(w.to);
                kept[c] = from..first(keep.end).clamp(from, w.to);
            }
            if kept[c].is_empty() {
                // Save refuses a span that keeps nothing.
                kept[c] = whole[c].clone();
                offsets[c] = 0;
                continue;
            }
            shape.push(ChannelShape {
                channel: c,
                by: offsets[c] * n / d,
                keep,
            });
            let k = &kept[c];
            let gap = |t: i64| !w.known.iter().any(|s| s.from < t && t < s.to);
            let edges = || w.known.iter().flat_map(|s| s.edges.iter().copied());
            met.trimmed += usize::from(*k != whole[c]);
            met.starts_in_gap += usize::from(k.start > 0 && gap(k.start));
            met.ends_in_gap += usize::from(k.end < w.to && gap(k.end));
            met.never_known += usize::from(clipped(&w.known, k).is_empty());
            met.edge_at_start += usize::from(k.start > 0 && edges().any(|e| e == k.start));
            met.edge_at_end += usize::from(k.end < w.to && edges().any(|e| e == k.end));
            let twin = clipped(&w.known, k).last().is_some_and(|s| {
                let at = |t: i64| axis(w.source, t);
                *k != whole[c] && s.edges.last().is_some_and(|&e| at(e) == at(s.to))
            });
            met.edge_shares_the_ends_tick += usize::from(twin);
        }
        let shaped = capture.shaped(&shape).unwrap();
        let (file, base) = saved(&wires, &kept, &offsets);
        let trimmed = |c: usize| kept[c] != whole[c];
        if (0..6).any(trimmed) {
            assert_eq!(shaped.length(), file.length() + base, "case {case}: length");
        }
        for (c, w) in wires.iter().enumerate() {
            let what = format!("case {case}, channel {c}, kept {:?} of {w:?}", kept[c]);
            let start = |m: Mapping| Mapping::new(m.origin() + base, m.offset(), m.m());
            assert_eq!(
                shaped.mapping(c).unwrap(),
                start(file.mapping(c).unwrap()),
                "{what}: mapping"
            );
            assert_eq!(
                timeline_map(&shaped, c).unwrap(),
                start(timeline_map(&file, c).unwrap()),
                "{what}: timeline"
            );
            assert_eq!(
                DigitalCursor::bounds(&shaped, c).unwrap(),
                DigitalCursor::bounds(&file, c).unwrap(),
                "{what}: bounds"
            );
            let trim = trimmed(c).then(|| kept[c].clone());
            assert_eq!(shaped.trim(c), trim, "{what}: trim");
            assert_eq!(shaped.edge_total(c), file.edge_total(c), "{what}: edges");
            assert_eq!(
                whole_line(&shaped, c, FAR, &NEVER).unwrap(),
                whole_line(&file, c, FAR, &NEVER).unwrap(),
                "{what}: line"
            );
            // The edges the trim leaves out before what it keeps.
            let edges = w.known.iter().flat_map(|s| s.edges.iter());
            let first = edges.filter(|&&e| e < kept[c].start).count() as u64;
            for _ in 0..4 {
                let (t, items) = (r.below(LENGTH + 100), 1 + r.below(6) as usize);
                let until = t + r.below(LENGTH);
                assert_eq!(
                    batches(
                        &shaped,
                        c,
                        Until::Axis(t + base),
                        Until::Axis(until + base),
                        items,
                        (-base, first)
                    ),
                    batches(&file, c, Until::Axis(t), Until::Axis(until), items, (0, 0)),
                    "{what}: from axis tick {t} to {until}, {items} at a time"
                );
                let u = r.below(3 * LENGTH) - LENGTH / 2;
                let to = u + r.below(LENGTH);
                let on = |r: &Recording, by| {
                    batches(r, c, Until::Source(u), Until::Source(to), items, by)
                };
                assert_eq!(
                    on(&shaped, (-base, first)),
                    on(&file, (0, 0)),
                    "{what}: on the timeline from {u} to {to}, {items} at a time"
                );
            }
        }
        for ports in [[0, 1], [2, 3], [4, 5]] {
            assert_eq!(
                groups(&shaped, &ports, -base),
                groups(&file, &ports, 0),
                "case {case}: {ports:?} merged"
            );
        }
    }
    let Met {
        trimmed,
        starts_in_gap,
        ends_in_gap,
        never_known,
        edge_at_start,
        edge_at_end,
        edge_shares_the_ends_tick,
    } = met;
    assert!(
        trimmed > 4_000
            && [
                starts_in_gap,
                ends_in_gap,
                never_known,
                edge_at_start,
                edge_at_end,
                edge_shares_the_ends_tick
            ]
            .iter()
            .all(|&n| n > 20),
        "{met:?}"
    );
}

fn is_trimmed<T>(read: Result<T, Error>, c: usize, what: &str) {
    match read {
        Err(Error::Trimmed(at)) => assert_eq!(at, c, "{what}"),
        Err(e) => panic!("{what}: {e}"),
        Ok(_) => panic!("{what}: not refused"),
    }
}

/// The reads `Recording::shaped` refuses of a trimmed channel, by name, each asked of channel `c`
/// of `r` over `span`: an answer would show what the trim leaves out.
fn refused(r: &Recording, c: usize, span: &Range<i64>, what: &str) {
    let (a, b) = (span.start, span.end);
    let no = |read: &str| format!("{what}: {read}");
    let mut q = Query::new(span.clone(), 50);
    q.channels = vec![c];
    is_trimmed(r.known(c), c, &no("known"));
    is_trimmed(r.listed(c, span.clone()), c, &no("listed"));
    is_trimmed(
        r.overview(c, span.clone(), 1e300, &NEVER),
        c,
        &no("overview"),
    );
    is_trimmed(r.query(&q, &NEVER), c, &no("query"));
    is_trimmed(r.sketch(&q, &NEVER), c, &no("sketch"));
    let render = r.render_columns(c, span.clone(), 9, Oversample::Exact, &NEVER, &|_, _| {});
    is_trimmed(render, c, &no("render_columns"));
    assert_eq!(
        (r.gaps(c), r.lost(c), r.lost_before(c), r.lost_after(c)),
        (0, 0, 0, 0),
        "{what}: counts its queries refuse"
    );
    if r.channels()[c].kind == ChannelKind::Digital {
        let cursor = DigitalCursor::seek(r, c, a, &Budget::LARGE, &NEVER).unwrap();
        assert!(Lanes::of_plain(r, &[cursor]).is_none(), "{what}: lanes");
        is_trimmed(r.edges(c, a, b, &NEVER), c, &no("edges"));
        is_trimmed(r.edge_count(c, a, b, &NEVER), c, &no("edge_count"));
        is_trimmed(r.periods(c, span.clone(), &NEVER), c, &no("periods"));
        let ends = r.source_gap_ends(c, span.clone(), &NEVER);
        is_trimmed(ends, c, &no("source_gap_ends"));
        let edges = r.source_edges(c, span.clone(), &NEVER);
        is_trimmed(edges, c, &no("source_edges"));
        let whole = Mapping::IDENTITY;
        let along = r.source_edges_along(c, &whole, span.clone(), &NEVER);
        is_trimmed(along, c, &no("source_edges_along"));
        let both = r.edges_and_source(c, a, b, &NEVER);
        is_trimmed(both, c, &no("edges_and_source"));
        is_trimmed(probe::pulse_at(r, c, a, &NEVER), c, &no("pulse_at"));
        for forward in [true, false] {
            let found = probe::find_edge(r, c, a, b, forward, &NEVER);
            is_trimmed(found, c, &no("find_edge"));
        }
        let unread = Pulse {
            level: false,
            start: EdgeAt::Unread,
            end: EdgeAt::Unread,
            next: EdgeAt::Unread,
        };
        let at = |t: i64| Tick { axis: t, source: t };
        let known = Known {
            start: at(a),
            end: at(b),
        };
        let pulse = probe::complete_pulse(r, c, &unread, (a + b) / 2, known, &NEVER);
        is_trimmed(pulse, c, &no("complete_pulse"));
    } else {
        is_trimmed(r.runs(c), c, &no("runs"));
        is_trimmed(r.index_at(c, a), c, &no("index_at"));
        let each = r.each_sample(c, 0, 9, &NEVER, |_, _, _| Ok(()));
        is_trimmed(each, c, &no("each_sample"));
        is_trimmed(r.samples(c, span.clone(), &NEVER), c, &no("samples"));
        is_trimmed(probe::value_at(r, c, a, &NEVER), c, &no("value_at"));
        let own = r.channel_statistics(c, span.clone(), &NEVER);
        is_trimmed(own, c, &no("channel_statistics"));
        let cost = r.statistics_cost(c, span.clone());
        is_trimmed(cost, c, &no("statistics_cost"));
        if !matches!(r.channels()[c].kind, ChannelKind::Derived { .. }) {
            is_trimmed(AnalogCursor::seek(r, c, a, &NEVER), c, &no("AnalogCursor"));
        }
    }
}

/// The blocks of channel `c` meeting `span`, each its place in the file and its ticks.
fn frames(r: &Recording, c: usize, span: Range<i64>) -> Vec<(u64, i64, i64)> {
    let mut out = Vec::new();
    r.visit_frames(c, span, |f| {
        out.push((f.row.offset, f.start, f.end));
        ControlFlow::Continue(())
    })
    .unwrap();
    out
}

/// Each channel of every fixture kept over its middle: what follows the trim gives that part of
/// the channel whole, every other read of it, and of a channel derived from it, refuses, and every
/// other channel reads as it did.
#[test]
fn every_fixtures_channel_follows_its_trim_or_refuses() {
    let (mut digital, mut lines, mut derived, mut fewer) = (0, 0, 0, 0);
    for name in FIXTURES {
        let rec = open(&fixture(name));
        let kinds: Vec<ChannelKind> = rec.channels().iter().map(|c| c.kind).collect();
        for (c, kind) in kinds.iter().enumerate() {
            let what = format!("{name}, channel {c}");
            let k = rec.known(c).unwrap();
            let third = (k.end() - k.start()) / 3;
            let keep = k.start() + third..k.end() - third;
            let shape = [ChannelShape {
                channel: c,
                by: 0,
                keep: Some(keep.clone()),
            }];
            let r = rec.shaped(&shape).unwrap();
            if !matches!(kind, ChannelKind::Digital | ChannelKind::Analog) {
                // Nothing of its own to trim.
                assert_eq!(r.length(), rec.length(), "{what}");
                assert_eq!(r.extent(), rec.extent(), "{what}");
                continue;
            }
            refused(&r, c, &keep, &what);
            for (d, kind) in kinds.iter().enumerate() {
                match kind {
                    _ if d == c => {}
                    ChannelKind::Derived { operands: (a, b) } if *a == c || *b == c => {
                        derived += 1;
                        refused(&r, d, &keep, &format!("{what}: {d} derived from it"));
                    }
                    ChannelKind::Unavailable => {}
                    _ => {
                        let mut q = Query::new(keep.clone(), 50);
                        q.channels = vec![d];
                        let lane = |r: &Recording| r.query(&q, &NEVER).unwrap().channels;
                        assert_eq!(lane(&r), lane(&rec), "{what}: channel {d}");
                    }
                }
            }
            let stats = r.statistics(keep.clone(), &NEVER);
            match kind {
                ChannelKind::Analog => is_trimmed(stats, c, &format!("{what}: statistics")),
                _ => assert_eq!(
                    stats.unwrap(),
                    rec.statistics(keep.clone(), &NEVER).unwrap()
                ),
            }
            assert_eq!(r.mapping(c).unwrap(), rec.mapping(c).unwrap(), "{what}");
            // An untrimmed channel lasts to the length, and this is one of several.
            let end = if kinds.len() > 1 {
                rec.length()
            } else {
                keep.end
            };
            assert_eq!(r.length(), end, "{what}: length");
            // The blocks that meet what is kept, whatever is asked.
            let all = i64::MIN / 2..i64::MAX / 2;
            assert_eq!(
                frames(&r, c, all.clone()),
                frames(&rec, c, keep.clone()),
                "{what}: frames"
            );
            let ranges: Vec<(u64, u32)> = rec.block_ranges(c, keep.start, keep.end).unwrap();
            assert_eq!(r.block_ranges(c, all.start, all.end).unwrap(), ranges);
            assert!(frames(&r, c, 0..keep.start).is_empty(), "{what}: before it");
            assert!(
                frames(&r, c, keep.end..all.end).is_empty(),
                "{what}: past it"
            );
            fewer += usize::from(ranges.len() < frames(&rec, c, all).len());
            if *kind == ChannelKind::Digital {
                digital += 1;
                let edges = rec.edge_count(c, keep.start, keep.end, &NEVER).unwrap();
                assert_eq!(r.edge_total(c), Some(edges), "{what}: edges");
                assert_eq!(r.edge_total(c), Some(edges), "{what}: edges, asked again");
            }
            // A line of every edge, where they are few enough to hold.
            let held = *kind == ChannelKind::Digital && rec.edge_total(c) < Some(1 << 20);
            let line = |r: &Recording| whole_line(r, c, i64::MAX, &NEVER).unwrap();
            if held {
                lines += 1;
                let map = rec.mapping(c).unwrap();
                let kept = map.first_at(keep.start)..map.first_at(keep.end);
                let (got, want) = (line(&r), clipped(&line(&rec), &kept));
                assert!(got == want, "{what}: {} stretches", got.len());
            }
            // The recording it was made from, over the same cache, reads as it did.
            let back = r.shaped(&[]).unwrap();
            let k = |r: &Recording| {
                let k = r.known(c).unwrap();
                (k.start(), k.end())
            };
            assert_eq!(k(&back), k(&rec), "{what}: untrimmed again");
            if held {
                assert!(line(&back) == line(&rec), "{what}: untrimmed again");
            }
        }
    }
    assert!(
        digital > 5 && lines > 5 && derived > 0 && fewer > 5,
        "{digital} digital channels, {lines} by their lines, {derived} derived refused, {fewer} with blocks left out"
    );
}

/// A trim that keeps all of a channel trims nothing; a channel past the last is refused; and a
/// trim that keeps no tick of the channel's, or lies past it, keeps nothing and reads.
#[test]
fn a_trim_at_or_past_the_channels_ends() {
    let rec = open(&fixture("identify-swd.tickwave"));
    let shaped = |keep: Range<i64>| {
        let keep = Some(keep);
        let (channel, by) = (0, 0);
        rec.shaped(&[ChannelShape { channel, by, keep }]).unwrap()
    };
    for keep in [
        0..rec.length(),
        -500..rec.length() + 500,
        i64::MIN..i64::MAX,
    ] {
        let r = shaped(keep.clone());
        assert!(r.known(0).is_ok(), "{keep:?} trims nothing");
        assert_eq!(r.length(), rec.length(), "{keep:?}");
    }
    let past = rec.channels().len();
    let shape = ChannelShape {
        channel: past,
        by: 0,
        keep: Some(0..5),
    };
    assert!(matches!(rec.shaped(&[shape]), Err(Error::NoChannel(c)) if c == past));
    for (keep, at) in [
        (700..700, 700),
        (
            Range {
                start: 900,
                end: 200,
            },
            900,
        ),
        (-90..-20, 0),
        (i64::MAX - 1..i64::MAX, rec.length()),
    ] {
        let r = shaped(keep.clone());
        assert_eq!(r.edge_total(0), Some(0), "{keep:?}");
        assert_eq!(
            DigitalCursor::bounds(&r, 0).unwrap().1,
            Some(at),
            "{keep:?}"
        );
        assert_eq!(
            whole_line(&r, 0, FAR, &NEVER).unwrap(),
            [Stretch {
                from: at,
                to: at,
                level: false,
                edges: vec![],
            }],
            "{keep:?}"
        );
    }
}

/// A recording still being written takes moves and refuses a trim.
#[test]
fn a_live_recording_refuses_a_trim() {
    let d = digital_declaration(&["D"], 1_000_000_000, "test", 2);
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    w.edge(0, 40).unwrap();
    w.promise(100).unwrap();
    let snapshot = w.snapshot();
    let live = Recording::live(snapshot, Arc::new(w.take_output()), Cache::new(1 << 20)).unwrap();
    let shape = |keep| ChannelShape {
        channel: 0,
        by: 7,
        keep,
    };
    assert!(live.shaped(&[shape(None)]).is_ok());
    let trimmed = live.shaped(&[shape(Some(10..50))]);
    assert!(matches!(trimmed, Err(Error::TrimLive)));
}

/// The public reads the tests above and in pairs.rs hold to a trim, and those `refused` asks.
const FOLLOW: &str = "bounds seek seek_timeline next next_in whole_line timeline_map mapping length \
                      edge_total visit_frames block_ranges trim shaped moved pairs new read read_each \
                      stretches";
const REFUSE: &str = "known listed overview query sketch render_columns gaps lost lost_before lost_after edges \
                      edge_count periods edges_and_source source_edges source_edges_along source_gap_ends pulse_at find_edge complete_pulse runs index_at \
                      each_sample samples value_at statistics channel_statistics statistics_cost extent of_plain";
/// Reads that give nothing a trim leaves out: what the file or its sidecar states, its bytes, and
/// those that take an answer, a cursor or a table whose own reads follow or refuse.
const APART: &str = "open from_footer live update with_sidecar with_persistences with_analyses \
                     with_annotations_moved check_sidecar bundled_sidecar timebase channels channel sources title meta shaping \
                     marker_count markers_left_out load_markers decoded_aliases has_markers annotated \
                     content_id decode_place block_pages stored identity markers marker_after \
                     try_markers try_notes notes_anywhere annotations generators analyses roles \
                     stored_view overlays persistences paints markers_span extend sample step \
                     decodes annotation_given named_span";

/// Every public function of the view that reads a recording is in one of the lists: a new one is
/// put in the list its answer over a trimmed channel belongs to, and in the test that holds it.
#[test]
fn every_public_read_is_held_to_a_trim() {
    fn sources(dir: &Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            match path.is_dir() {
                true => sources(&path, out),
                false => out.push(std::fs::read_to_string(path).unwrap()),
            }
        }
    }
    let mut files = Vec::new();
    sources(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    let mut found = BTreeSet::new();
    for file in &files {
        let mut of_recording = false;
        for (at, line) in file.match_indices('\n').map(|(i, _)| (i, &file[i + 1..])) {
            let line = line.split('\n').next().unwrap_or("");
            match line {
                "impl Recording {" => of_recording = true,
                "}" => of_recording = false,
                _ => {}
            }
            let Some(rest) = line.trim_start().strip_prefix("pub fn ") else {
                continue;
            };
            // Its parameters, over as many lines as they take.
            let whole = &file[at + 1..];
            let signature = &whole[..whole.find(['{', ';']).unwrap_or(whole.len())];
            if of_recording || signature.contains(": &Recording") {
                let end = rest.find(['(', '<']).unwrap();
                found.insert(rest[..end].to_owned());
            }
        }
    }
    let listed: Vec<&str> = [FOLLOW, REFUSE, APART]
        .iter()
        .flat_map(|l| l.split_whitespace())
        .collect();
    let set: BTreeSet<String> = listed.iter().map(|&n| n.to_owned()).collect();
    assert_eq!(set.len(), listed.len(), "a read is in one list");
    let missing: Vec<_> = found.difference(&set).collect();
    let gone: Vec<_> = set.difference(&found).collect();
    assert!(missing.is_empty(), "in no list: {missing:?}");
    assert!(gone.is_empty(), "listed, and no longer a read: {gone:?}");
}
