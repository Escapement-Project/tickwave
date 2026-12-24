//! Times within one channel come from its source's ticks (FORMAT.md, "Sources"), whatever ticks of
//! the axis its edges map to: over channels whose source ticks last more than one axis tick, less
//! than one, so that two share one, or a whole number, and over the same channels moved. The
//! edges and gaps are the test's own, in source ticks, and every reading is held to them.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_format::header::{
    Declaration, DeclaredChannel, DeclaredKind, Kept, Offset, Shaping, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::mapping::{Mapping, axis_ratio};
use escapement_tickwave_format::model::{Gap, Ratio};
use escapement_tickwave_format::snapshot::Snapshot;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
use escapement_tickwave_view::columns::{Edges, State};
use escapement_tickwave_view::cursor::timeline_map;
use escapement_tickwave_view::probe::{
    self, EdgeAt, Known, Pulse, PulseFigures, known_span, pulse_figures,
};
use escapement_tickwave_view::readouts::{Measure, SourceEdges, measure_reading, period_stats};
use escapement_tickwave_view::spans::{Tick, known_spans};
use escapement_tickwave_view::{Bytes, Cache, Drawn, Overview, Query, Recording};

mod common;
use common::open;

static NEVER: AtomicBool = AtomicBool::new(false);

/// A digital channel in its source's ticks.
struct Line {
    /// Low before the first.
    edges: Vec<i64>,
    gaps: Vec<Gap>,
    end: i64,
}

impl Line {
    /// A file of it, channel 0, its source ticking at `rate` and lengthened by `stretch`, on an
    /// axis of `axis` ticks a second, the channel moved `offset` of its ticks, its finest overview
    /// level of `2^shift` ticks.
    fn file(&self, source: Source, offset: i64, shift: u8) -> Vec<u8> {
        self.written(source, offset, shift).0
    }

    /// `file`, and what the writer held after every 20 edges.
    fn written(
        &self,
        (rate, axis, stretch): Source,
        offset: i64,
        shift: u8,
    ) -> (Vec<u8>, Vec<Snapshot>) {
        let whole = |hz| Ratio::integer(hz).unwrap();
        let source = |hz| SourceHeader::new(SourceFormat::Other("test".into()), whole(hz));
        let mut own = source(rate);
        own.stretch = stretch;
        let m = axis_ratio(stretch.unwrap_or(Ratio::ONE), whole(axis), whole(rate)).unwrap();
        let map = Mapping::new(0, offset, m);
        let length = map.axis(self.end).unwrap();
        let channel = |name: &str, source, to, offset: i64| {
            let delay = Offset::new(offset, Offset::DELAY.into());
            let shaping = Shaping::default()
                .with_kept(Some(Kept { from: 0, to }))
                .with_offset((offset != 0).then_some(delay));
            DeclaredChannel::new(name.into(), DeclaredKind::digital(false))
                .with_source(source)
                .with_shaping(shaping)
        };
        // A recording starts where its first channel does: Z, which holds no edge.
        let channels = vec![
            channel("D", 0, self.end, offset),
            channel("Z", 1, length, 0),
        ];
        let d = Declaration::new(whole(axis), channels, vec![own, source(axis)]);
        let d = d.with_overview_shift(shift);
        assert_eq!(d.mapping(0), Some(map));
        let mut w = Writer::new(d, WriteOptions::default().with_block_bytes(64)).unwrap();
        let mut gaps = self.gaps.iter().peekable();
        let (mut out, mut held) = (Vec::new(), Vec::new());
        for (k, &t) in self.edges.iter().enumerate() {
            while let Some(g) = gaps.next_if(|g| g.from <= t) {
                w.gap(0, *g).unwrap();
            }
            w.edge(0, t).unwrap();
            if k % 20 == 19 {
                out.extend(w.take_output());
                held.push(w.snapshot());
            }
        }
        gaps.for_each(|g| w.gap(0, *g).unwrap());
        out.extend(w.take_output());
        let finish = w.finish(length, &[self.end, length], Finish::default());
        out.extend(finish.unwrap().tail);
        (out, held)
    }

    /// The level past every edge and gap end that `before` holds of, in order.
    fn level(&self, before: impl Fn(i64) -> bool) -> bool {
        let ends = self.gaps.iter().map(|g| (g.to, Some(g.level)));
        let mut turns: Vec<_> = self.edges.iter().map(|&e| (e, None)).chain(ends).collect();
        turns.sort_unstable();
        (turns.iter().take_while(|x| before(x.0))).fold(false, |high, x| x.1.unwrap_or(!high))
    }

    /// Where the axis shows the data before source tick `to` end: at a gap, at the first source tick
    /// that shares the axis tick the gap starts at, since an edge there isn't shown.
    fn shown_to(&self, map: &Mapping, to: i64) -> i64 {
        let shares = |k: &i64| map.axis(*k) == map.axis(to);
        match to == self.end {
            true => to,
            false => (0..=to).rev().take_while(shares).last().unwrap(),
        }
    }

    /// The figures of the pulse at axis tick `t`, from source ticks alone: the edges on the axis
    /// at or before the tick are before it. None outside its data and in a gap.
    fn figures(&self, map: &Mapping, tb: Ratio, t: i64) -> Option<PulseFigures> {
        // The gap or the data the axis tick lies in, by where its ends map to.
        let on = |k: i64| map.axis(k).unwrap();
        let gap = |g: &Gap| on(g.from) <= t && t < on(g.to);
        if t < on(0) || t >= on(self.end) || self.gaps.iter().any(gap) {
            return None;
        }
        let from = (self.gaps.iter().map(|g| g.to)).filter(|&to| on(to) <= t);
        let to = (self.gaps.iter().map(|g| g.from)).filter(|&from| on(from) > t);
        let known = (from.max().unwrap_or(0), to.min().unwrap_or(self.end));
        let within = |k: &usize| (known.0..known.1).contains(&self.edges[*k]);
        let i = self.edges.partition_point(|&e| on(e) <= t);
        let start = i.checked_sub(1).filter(within);
        // An edge that maps to the tick the span ends at is past it on the axis.
        let shown =
            |k: &usize| *k < self.edges.len() && within(k) && on(self.edges[*k]) < on(known.1);
        let end = Some(i).filter(shown);
        let next = end.map(|k| k + 1).filter(shown);
        // Its edges and ends where the source has them, as if the axis were the source's.
        let own = |t: i64| Tick { axis: t, source: t };
        let at = |k: Option<usize>| k.map_or(EdgeAt::Open, |k| EdgeAt::Tick(own(self.edges[k])));
        let pulse = Pulse {
            level: self.level(|x| on(x) <= t),
            start: at(start),
            end: at(end),
            next: at(next),
        };
        let known = Known {
            start: own(known.0),
            end: own(self.shown_to(map, known.1)),
        };
        Some(pulse_figures(&pulse, tb, known, map.m()))
    }
}

/// A line of `n` edges from 1 to 40 ticks apart, some a tick apart, and a gap about every 30, its
/// level either, with an edge a tick after some and a tick before others. An odd `seed`'s has a gap
/// from its start, an even one's an edge at it.
fn drawn(seed: u64, n: usize) -> Line {
    let mut s = seed;
    let mut draw = |below: u64| {
        s = s.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        ((s >> 33) % below) as i64
    };
    let (mut edges, mut gaps, mut t) = (Vec::new(), Vec::new(), 0);
    if seed % 2 == 1 {
        t = 1 + draw(50);
        gaps.push(Gap {
            from: 0,
            to: t,
            level: draw(2) == 1,
        });
    } else {
        edges.push(0);
    }
    for _ in 0..n {
        t += match draw(3) {
            0 => 1,
            _ => 1 + draw(40),
        };
        edges.push(t);
        if draw(30) == 0 {
            let from = t + 1 + draw(3);
            let to = from + 1 + draw(50);
            gaps.push(Gap {
                from,
                to,
                level: draw(2) == 1,
            });
            t = to;
        }
    }
    Line {
        edges,
        gaps,
        end: t + 5,
    }
}

const GHZ: u64 = 1_000_000_000;

/// A source's rate, its axis's, and its stretch.
type Source = (u64, u64, Option<Ratio>);

/// Each way a source's ticks lie on the axis.
fn sources() -> [Source; 9] {
    let stretch = |a, b| Ratio::new(a, b);
    [
        (GHZ, GHZ, None),
        (GHZ / 10, GHZ, None),
        (GHZ, GHZ, stretch(10_001, 10_000)),
        (GHZ, GHZ, stretch(9_999, 10_000)),
        (GHZ, GHZ, stretch(3, 2)),
        (GHZ, GHZ, stretch(2, 3)),
        (GHZ, GHZ, stretch(1, 2)),
        (GHZ / 10, GHZ, stretch(10_001, 10_000)),
        (24_000_000, GHZ, None),
    ]
}

fn mapped(rec: &Recording) -> (Mapping, Ratio) {
    (rec.mapping(0).unwrap(), rec.timebase())
}

/// Every pulse of a channel, read at every tick of the axis, both ways a host reads one: by a
/// search of the recording, and from the edges an answer lists.
#[test]
fn a_pulse_is_as_long_as_its_sources_ticks_say() {
    let mut read = [0; 3];
    for (k, source) in sources().into_iter().enumerate() {
        for offset in [0, 3] {
            let line = drawn(7 + k as u64, 50);
            let rec = open(&line.file(source, offset, 4));
            for rec in [rec.moved(&[(0, 0)]).unwrap(), shifted(&rec)] {
                let (map, tb) = mapped(&rec);
                let m = map.m();
                let name = format!("{source:?}, moved {offset}, {map:?}");
                let answer = rec.query(&whole(&rec, 4096), &NEVER).unwrap();
                let Drawn::Digital { edges, .. } = &answer.channels[0] else {
                    panic!("{name}: not digital")
                };
                let spans = edges.as_deref().expect("few edges");
                // About each of its source's ticks.
                let mut ticks: Vec<i64> = (-1..=line.end + 1)
                    .flat_map(|k| (-1..=1).map(move |d| map.axis(k).unwrap() + d))
                    .collect();
                ticks.sort_unstable();
                ticks.dedup();
                for t in ticks {
                    let whole_name = |f: Option<PulseFigures>| {
                        // "the whole capture" is said by where the axis has the channel's start.
                        f.map(|mut f| {
                            f.width = f.width.replace("the whole capture", "all it records");
                            f
                        })
                    };
                    let want = whole_name(line.figures(&map, tb, t));
                    let got = probe::pulse_at(&rec, 0, t, &NEVER).unwrap();
                    assert_eq!(whole_name(got), want, "{name}: pulse_at {t}");
                    read[usize::from(want.is_some())] += 1;
                    // From the answer's edges, whose spans end where the channel's known ones do.
                    let Some(s) = spans.iter().find(|s| s.span.contains(&t)) else {
                        assert_eq!(want, None, "{name}: no span at {t}");
                        continue;
                    };
                    let e = Edges {
                        level: s.level,
                        ticks: &s.ticks,
                    };
                    let known = s.known(&map);
                    let place = rec.known(0).unwrap();
                    assert_eq!(Some(known), known_span(&place, Some(t)), "{name}: {t}");
                    let (a, b) = (s.span.start, s.span.end);
                    let p = probe::pulse_from_edges(&e, s.source_ticks(map), a, b, known, t);
                    assert!(probe::complete(&p), "{name}: {t}");
                    let got = pulse_figures(&p, tb, known, m);
                    assert_eq!(whole_name(Some(got)), want, "{name}: listed at {t}");
                    // And from no edge in hand, all found by the search.
                    let unread = Pulse {
                        start: EdgeAt::Unread,
                        end: EdgeAt::Unread,
                        next: EdgeAt::Unread,
                        ..p
                    };
                    let found = probe::complete_pulse(&rec, 0, &unread, t, known, &NEVER);
                    assert_eq!(found.unwrap(), p, "{name}: searched at {t}");
                    read[2] += 1;
                }
            }
        }
    }
    assert!(read.iter().all(|&n| n > 300), "{read:?}");
}

/// `rec` with its channel moved one or more of its source's ticks that last a whole number of the
/// axis's, as the convert flow's preview moves one.
fn shifted(rec: &Recording) -> Recording {
    let m = rec.mapping(0).unwrap().m();
    rec.moved(&[(0, m.num() as i64)]).unwrap()
}

/// All of `rec`'s channel in `columns` columns.
fn whole(rec: &Recording, columns: u32) -> Query {
    let place = rec.known(0).unwrap();
    let mut query = Query::new(place.start()..place.end(), columns);
    query.channels = vec![0];
    query
}

/// A span's periods, and what a `measure` reads there, over spans that start and end anywhere.
#[test]
fn a_spans_periods_and_measures_count_its_sources_ticks() {
    let mut counted = [0; 2];
    let sources = sources().into_iter().flat_map(|s| [(s, 0), (s, 3)]);
    for (k, (source, offset)) in sources.enumerate() {
        let line = drawn(70 + k as u64, 200);
        let rec = open(&line.file(source, offset, 4));
        for rec in [rec.moved(&[(0, 0)]).unwrap(), shifted(&rec)] {
            let (map, tb) = mapped(&rec);
            let on = |k: i64| map.axis(k).unwrap();
            let end = on(line.end);
            for (a, b) in (0..60).map(|i| (i * end / 97, end - i * end / 71)) {
                let name = format!("{source:?}, [{a}, {b}), {map:?}");
                let within = |k: &i64| (a..b).contains(&on(*k));
                let edges: Vec<i64> = line.edges.iter().copied().filter(within).collect();
                let ends = line.gaps.iter().filter(|g| within(&g.to));
                let ends: Vec<(i64, bool)> = ends.map(|g| (g.to, g.level)).collect();
                let level = line.level(|x| on(x) < a);
                // A gap that ends at `a` sets the level there, as the edges read have it.
                let first = ends.first().filter(|e| on(e.0) == a).map_or(level, |e| e.1);
                let want = SourceEdges::new(first, edges, ends, map.m());
                let got = rec.source_edges(0, a..b, &NEVER).unwrap();
                assert_eq!(
                    (&got.ticks, &got.gap_ends),
                    (&want.ticks, &want.gap_ends),
                    "{name}"
                );
                assert_eq!(got.m, want.m, "{name}");
                let stats = period_stats(&want);
                let read = rec.periods(0, a..b, &NEVER).unwrap();
                assert_eq!(read.stats, stats, "{name}");
                for what in [Measure::Rate, Measure::Period, Measure::Duration] {
                    let [got, want] = [&got, &want].map(|e| measure_reading(what, e, tb));
                    assert_eq!(got, want, "{name}: {what:?}");
                    counted[usize::from(want.is_some())] += 1;
                }
            }
        }
    }
    assert!(counted[1] > 2_000, "{counted:?}");
}

/// Over a span of its source's own timeline, as a decoded item has, a channel's edges and gap ends
/// are those at the span's source ticks, however many of those share the axis ticks at its ends.
#[test]
fn a_span_of_its_sources_timeline_holds_that_spans_edges() {
    let mut shared = 0;
    let sources = sources().into_iter().flat_map(|s| [(s, 0), (s, 3)]);
    for (k, (source, offset)) in sources.enumerate() {
        let line = drawn(170 + k as u64, 200);
        let rec = open(&line.file(source, offset, 4));
        for rec in [rec.moved(&[(0, 0)]).unwrap(), shifted(&rec)] {
            let map = mapped(&rec).0;
            let timeline = timeline_map(&rec, 0).unwrap();
            let ends: Vec<i64> = (line.edges.iter().copied())
                .chain(line.gaps.iter().map(|g| g.to))
                .flat_map(|k| [k, k + 1])
                .collect();
            for (i, &a) in ends.iter().enumerate().step_by(5) {
                for &b in ends[i..].iter().step_by(7).filter(|&&b| b > a) {
                    let within = |k: &i64| (a..b).contains(k);
                    let edges: Vec<i64> = line.edges.iter().copied().filter(within).collect();
                    let gaps = line.gaps.iter().filter(|g| within(&g.to));
                    let gaps: Vec<(i64, bool)> = gaps.map(|g| (g.to, g.level)).collect();
                    let span = a + map.offset()..b + map.offset();
                    let name = format!("{source:?}, {span:?}, {map:?}");
                    let got = rec.source_edges_along(0, &timeline, span, &NEVER).unwrap();
                    assert_eq!((&got.ticks, &got.gap_ends), (&edges, &gaps), "{name}");
                    // A gap that ends at `a` sets the level from there itself.
                    if gaps.first().is_none_or(|g| g.0 > a) {
                        assert_eq!(got.level, line.level(|x| x < a), "{name}");
                    }
                    shared += usize::from(map.axis(b - 1) == map.axis(b));
                }
            }
        }
    }
    assert!(shared > 1_000, "{shared}");
}

/// A crowded pixel's time and its share high are its edges' own times, from an answer that lists
/// the edges and from one whose columns alone hold them. The times are worked here in whole parts
/// of an axis tick, one for each of the denominator of `m`.
#[test]
fn a_crowded_pixels_share_high_takes_its_edges_at_their_own_times() {
    let mut read = [0; 2];
    for (k, source) in sources().into_iter().enumerate() {
        let line = drawn(700 + k as u64, 900);
        // No level as fine as a column, so an answer reads the edges.
        let rec = open(&line.file(source, 3, 30));
        let map = rec.mapping(0).unwrap();
        let (num, den) = (i128::from(map.m().num()), i128::from(map.m().den()));
        let on = |k: i64| map.axis(k).unwrap();
        // Source tick `k`'s time, and the level from there on, at each edge and gap end.
        let time = |k: i64| (i128::from(k) + 3) * num;
        // Ticks [a, b)'s known time and how much of it is high, in parts.
        let exact = |a: i64, b: i64| {
            let (mut known, mut high) = (0, 0);
            let ends = line.gaps.iter().map(|g| g.to);
            let starts = line.gaps.iter().map(|g| g.from);
            for (from, to) in std::iter::once(0).chain(ends).zip(starts.chain([line.end])) {
                // The span's own ends where the pixel reaches past them, else the pixel's.
                let (s, e) = (a.max(on(from)), b.min(on(to)));
                if e <= s {
                    continue;
                }
                let start = if a <= on(from) {
                    time(from)
                } else {
                    i128::from(a) * den
                };
                let end = if b > on(to) {
                    time(line.shown_to(&map, to))
                } else {
                    i128::from(b) * den
                };
                known += end - start;
                let inside = |t: &&i64| from < **t && **t < to && (s..e).contains(&on(**t));
                let mut at = start;
                let before = |x: i64| x <= from || on(x) < s;
                let mut level = line.level(before);
                for &t in line.edges.iter().filter(inside) {
                    high += if level { time(t) - at } else { 0 };
                    (at, level) = (time(t), !level);
                }
                high += if level { end - at } else { 0 };
            }
            (high as f64 / den as f64, known as f64 / den as f64)
        };
        for columns in [40, 250, 1_000] {
            let answer = rec.query(&whole(&rec, columns), &NEVER).unwrap();
            let g = answer.grid;
            let Drawn::Digital {
                columns: c, edges, ..
            } = &answer.channels[0]
            else {
                panic!("not digital")
            };
            for k in (0..g.count).filter(|&k| c.state[k] == State::Busy) {
                let (t0, t1) = (g.x0 + k as f64 * g.per, g.x0 + (k + 1) as f64 * g.per);
                let name = format!("{source:?}, {columns} columns, [{t0}, {t1})");
                let near = |got: f64, want: f64, what: &str| {
                    assert!(
                        (got - want).abs() < 1e-6,
                        "{name}: {what} {got}, not {want}"
                    );
                };
                let want = exact(t0.ceil() as i64, t1.ceil() as i64);
                match edges {
                    // One span holds the pixel, or its gap ends it.
                    Some(spans) => {
                        let mut sum = (0.0, 0.0);
                        for s in spans.iter().filter(|s| (s.span.start as f64) < t1) {
                            let e = Edges {
                                level: s.level,
                                ticks: &s.ticks,
                            };
                            let (known, source) = (s.known(&map), s.source_ticks(map));
                            if t0 < s.span.end as f64 {
                                let d = probe::dense_from_edges(&e, source, t0, t1, known);
                                let (high, known) = d.exact.unwrap();
                                assert_eq!(d.ticks, known, "{name}");
                                sum = (sum.0 + high, sum.1 + known);
                            }
                        }
                        near(sum.0, want.0, "listed high");
                        near(sum.1, want.1, "listed known");
                        read[0] += 1;
                    }
                    // A whole `m`'s columns count from their own ends, which need not be whole.
                    None if den > 1 => {
                        near(c.high[k], want.0, "high");
                        near(c.known[k], want.1, "known");
                        read[1] += 1;
                    }
                    None => {}
                }
            }
        }
    }
    assert!(read.iter().all(|&n| n > 200), "{read:?}");
}

/// A recording still being written takes its gaps a snapshot at a time, each known span between
/// two of them the finished recording's.
#[test]
fn a_recording_being_written_has_its_gaps_ends_in_its_sources_ticks() {
    let mut compared = 0;
    for (k, source) in sources().into_iter().enumerate() {
        let line = drawn(7_000 + k as u64, 400);
        let (file, held) = line.written(source, 3, 4);
        let finished = open(&file);
        let bytes: Arc<dyn Bytes> = Arc::new(file);
        let mut held = held.into_iter();
        let cache = Cache::new(1 << 20);
        let mut live = Recording::live(held.next().unwrap(), bytes, cache).unwrap();
        for snapshot in held {
            live.update(snapshot).unwrap();
            let (now, whole) = (live.known(0).unwrap(), finished.known(0).unwrap());
            for span in known_spans(&now, 0, i64::MAX) {
                let at = |c| known_span(c, Some(span.start)).unwrap();
                let (got, want) = (at(&now), at(&whole));
                assert_eq!(got.start, want.start, "{source:?}");
                if span.end < now.end() {
                    assert_eq!(got.end, want.end, "{source:?}");
                    compared += 1;
                }
            }
            // Its last edge is within what it knows, whichever tick of the axis that ends at.
            let end = known_span(&now, None).unwrap().end;
            let (_, _, own) = live.edges_and_source(0, 0, live.length(), &NEVER).unwrap();
            assert!(own.unwrap().last().unwrap() < &end.source, "{source:?}");
        }
    }
    assert!(compared > 500, "{compared} spans");
}

/// A crowded pixel's share high from an overview holds the exact one, each edge at its own time,
/// where that lies between two ticks of the axis: a duty has it at the tick before.
#[test]
fn an_overviews_share_high_holds_its_edges_own_times() {
    let mut read = 0;
    for (k, source) in sources().into_iter().enumerate() {
        // Edges 1 to 6 ticks apart: many to a bucket of 16 of the axis's.
        let mut t = 0;
        let edges: Vec<i64> = (0..4_000)
            .map(|i: i64| {
                t += 1 + (i * i + k as i64) % 6;
                t
            })
            .collect();
        let line = Line {
            end: t + 5,
            edges,
            gaps: vec![],
        };
        let rec = open(&line.file(source, 3, 4));
        let map = rec.mapping(0).unwrap();
        let den = i128::from(map.m().den());
        let time = |k: i64| (i128::from(k) + 3) * i128::from(map.m().num());
        for columns in [60, 170, 400] {
            let answer = rec.query(&whole(&rec, columns), &NEVER).unwrap();
            let Drawn::Digital { crowded, .. } = &answer.channels[0] else {
                panic!("not digital")
            };
            let per = answer.grid.per;
            let Some(Overview::Digital { bucket, .. }) =
                rec.overview(0, 0..1, per, &NEVER).unwrap()
            else {
                continue;
            };
            for (k, d) in crowded.iter() {
                let Some((least, most)) = d.share else {
                    continue;
                };
                let t0 = answer.grid.x0 + k as f64 * per;
                let from = i128::from((t0 as i64).div_euclid(bucket) * bucket) * den;
                let to = from + d.ticks as i128 * den;
                let turns = (line.edges.iter().map(|&k| time(k))).chain([to]);
                let (mut high, mut at, mut level) = (0, from, false);
                for x in turns {
                    let x = x.clamp(from, to);
                    high += if level { x - at } else { 0 };
                    (at, level) = (x, !level);
                }
                let share = high as f64 / (to - from) as f64;
                assert!(
                    least - 1e-9 <= share && share <= most + 1e-9,
                    "{source:?}, column {k} of {columns}: {share} outside {least} to {most}"
                );
                read += 1;
            }
        }
    }
    assert!(read > 500, "{read}");
}
