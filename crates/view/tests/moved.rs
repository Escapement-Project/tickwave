//! `Recording::moved`: a moved channel answers every per-channel read at its moved ticks, as the
//! recording unmoved answers it over the span moved back with its ticks moved on, and every other
//! channel reads as unmoved. Every committed view fixture, every channel, moved later, earlier
//! past tick 0 and far later; then every channel at once, which moves the extent, a query's strip
//! and fallbacks; and the markers, which move with their channels where those move alike.

mod common;

use std::collections::BTreeMap;
use std::fmt::Debug;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use common::{FIXTURES, fixture, open, tabled};
use escapement_tickwave_bench::digital_declaration;
use escapement_tickwave_format::annotations::Annotation;
use escapement_tickwave_format::encode::{Options, encode};
use escapement_tickwave_format::header::{
    AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::mapping::Mapping;
use escapement_tickwave_format::model::{
    Channel, ChannelData, Digital, Gap, Kept, Offset, Ratio, Recording as Model, Shaping, Source,
    SourceFormat as Format,
};
use escapement_tickwave_format::writer::{Bundle, Finish, WriteOptions, Writer};
use escapement_tickwave_view::cursor::{
    AnalogCursor, Budget, DigitalCursor, Exact, Groups, Merge, Seen, Until, timeline_map,
    whole_line,
};
use escapement_tickwave_view::probe::{self, EdgeAt, Pulse, known_span};
use escapement_tickwave_view::spans::{ChannelPlace, Tick};
use escapement_tickwave_view::{
    Answer, Bytes, Cache, ChannelKind, Drawn, Error, NoteLane, Oversample, Query, Recording,
    StripAnswer,
};

static NEVER: AtomicBool = AtomicBool::new(false);

/// Later, earlier and past tick 0, and far later.
const MOVES: [i64; 3] = [37, -1_000, 123_456_789];

fn mv(r: &Range<i64>, by: i64) -> Range<i64> {
    r.start + by..r.end + by
}

/// The moved recording's answer and the unmoved one's moved on: equal, or both errors alike.
fn both<T: PartialEq + Debug>(moved: Result<T, Error>, unmoved: Result<T, Error>, what: &str) {
    match (moved, unmoved) {
        (Ok(a), Ok(b)) => assert_eq!(a, b, "{what}"),
        (Err(a), Err(b)) => assert_eq!(a.to_string(), b.to_string(), "{what}"),
        (a, b) => panic!("{what}: moved {a:?}, unmoved {b:?}"),
    }
}

/// Spans of channel `c`'s data: a little either side of its start and of its end, one before
/// it, one tick in its middle, and up to `STRETCH` ticks from a third of the way in. Every read
/// takes these; those that read an index or overviews alone take all of the channel's data too.
fn spans(rec: &Recording, c: usize) -> Vec<Range<i64>> {
    let k = rec.known(c).unwrap();
    let (s, e) = (k.start(), k.end());
    let third = s + (e - s) / 3;
    let mid = s + (e - s) / 2;
    vec![
        s - 10..s + 10,
        e - 10..e + 10,
        s - 100..s - 50,
        mid..mid + 1,
        third..e.min(third + STRETCH),
    ]
}

/// The most ticks a read of every edge or sample in a span takes.
const STRETCH: i64 = 20_000;

/// The most observations a cursor reads at once.
const BUDGET: Budget = Budget {
    items: 4096,
    ..Budget::LARGE
};

/// What `known` says, as plain values: where the data starts and ends, a digital channel's gaps
/// and an analog channel's runs.
#[derive(Debug, PartialEq)]
struct Placed {
    start: i64,
    end: i64,
    gaps: Vec<(i64, i64, bool)>,
    runs: Option<Runs>,
}

/// What `known` says, its ticks moved by `by`.
fn place(p: ChannelPlace<'_>, by: i64) -> Placed {
    match p {
        ChannelPlace::Digital {
            start, end, gaps, ..
        } => Placed {
            start: start + by,
            end: end + by,
            gaps: (gaps.iter())
                .map(|g| (g.from + by, g.to + by, g.level))
                .collect(),
            runs: None,
        },
        ChannelPlace::Analog { runs, end } => Placed {
            start: runs.start() + by,
            end: end + by,
            gaps: Vec::new(),
            runs: Some(Runs {
                first: runs.first,
                grid: format!("{:?}", runs.grid),
                count: runs.count,
                breaks: format!("{:?}", runs.breaks),
                map: moved_map(runs.map, by),
                ticks: (0..runs.count.min(5)).map(|i| runs.tick(i) + by).collect(),
            }),
        },
    }
}

/// An analog channel's runs as plain values.
#[derive(Debug, PartialEq)]
struct Runs {
    first: i64,
    grid: String,
    count: u64,
    breaks: String,
    map: Mapping,
    ticks: Vec<i64>,
}

/// `m` moved `by` ticks, on its source's timeline: every fixture's source ticks with the axis.
fn moved_map(m: Mapping, by: i64) -> Mapping {
    assert_eq!(m.m(), Ratio::ONE, "a fixture ticks at its source's rate");
    Mapping::new(m.origin(), m.offset() + by, m.m())
}

fn moved_exact(e: Exact, by: i64) -> Exact {
    Exact::new(e.num() + i128::from(by) * e.den() as i128, e.den()).unwrap()
}

fn seen(s: Seen, by: i64) -> Seen {
    match s {
        Seen::Edge(mut e) => {
            e.axis += by;
            Seen::Edge(e)
        }
        Seen::Sample(mut x) => {
            x.axis += by;
            Seen::Sample(x)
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
        Seen::Break {
            index,
            place,
            source_tick,
            axis,
            lost,
        } => Seen::Break {
            index,
            place,
            source_tick,
            axis: axis + by,
            lost,
        },
        Seen::Lost {
            from,
            to,
            source_tick,
            axis,
            to_axis,
            count,
        } => Seen::Lost {
            from,
            to,
            source_tick,
            axis: axis + by,
            to_axis: to_axis + by,
            count,
        },
    }
}

/// `moved` is `unmoved` with every tick it holds moved by `by`: the columns alike, the ticks moved.
fn drawn(moved: &Drawn, unmoved: &Drawn, by: i64, what: &str) {
    match (moved, unmoved) {
        (
            Drawn::Digital {
                columns: a,
                gaps: ga,
                edges: ea,
                crowded: ca,
                ..
            },
            Drawn::Digital {
                columns: b,
                gaps: gb,
                edges: eb,
                crowded: cb,
                ..
            },
        ) => {
            assert_eq!(a, b, "{what}: columns");
            let gb: Vec<_> = gb.iter().map(|g| mv(g, by)).collect();
            assert_eq!(ga, &gb, "{what}: gaps");
            let spans = |e: &Option<Vec<escapement_tickwave_view::SpanEdges>>, by: i64| {
                e.as_ref().map(|v| {
                    v.iter()
                        .map(|s| {
                            let ticks: Vec<i64> = s.ticks.iter().map(|t| t + by).collect();
                            (mv(&s.span, by), s.level, ticks)
                        })
                        .collect::<Vec<_>>()
                })
            };
            assert_eq!(spans(ea, 0), spans(eb, by), "{what}: edges");
            assert_eq!(ca, cb, "{what}: crowded");
        }
        (
            Drawn::Analog {
                columns: a,
                samples: sa,
                lost: la,
                fit: fa,
                ..
            },
            Drawn::Analog {
                columns: b,
                samples: sb,
                lost: lb,
                fit: fb,
                ..
            },
        ) => {
            assert_eq!(a, b, "{what}: columns");
            let points = |s: &Option<Vec<escapement_tickwave_view::Point>>, by: i64| {
                s.as_ref().map(|v| {
                    v.iter()
                        .map(|p| {
                            (
                                p.tick + by,
                                p.end + by,
                                p.value.to_bits(),
                                p.flagged,
                                p.joined,
                            )
                        })
                        .collect::<Vec<_>>()
                })
            };
            assert_eq!(points(sa, 0), points(sb, by), "{what}: samples");
            let lb: Vec<_> = lb.iter().map(|l| mv(l, by)).collect();
            assert_eq!(la, &lb, "{what}: lost");
            assert_eq!(fa, fb, "{what}: fit");
        }
        (Drawn::Unavailable, Drawn::Unavailable) => {}
        (a, b) => panic!("{what}: moved {a:?}, unmoved {b:?}"),
    }
}

fn strip(moved: &StripAnswer, unmoved: &StripAnswer, by: i64, what: &str) {
    assert_eq!(moved.extent, mv(&unmoved.extent, by), "{what}: extent");
    assert_eq!(moved.grid.x0, unmoved.grid.x0 + by as f64, "{what}: grid");
    assert_eq!(
        (moved.grid.per, moved.grid.count),
        (unmoved.grid.per, unmoved.grid.count),
        "{what}: grid"
    );
    drawn(&moved.channel, &unmoved.channel, by, what);
    assert_eq!(moved.cut.len(), unmoved.cut.len(), "{what}: cut parts");
    for (a, b) in moved.cut.iter().zip(&unmoved.cut) {
        assert_eq!(a.span, mv(&b.span, by), "{what}: cut");
        drawn(&a.channel, &b.channel, by, &format!("{what}: cut"));
    }
}

/// Every lane, statistic and part of the answer of `moved`'s query, against `unmoved`'s over the
/// window moved back. `all` where every channel moved alike, so the extent did too.
fn answer(moved: &Answer, unmoved: &Answer, by: i64, all: bool, what: &str) {
    assert_eq!(moved.window, mv(&unmoved.window, by), "{what}: window");
    assert_eq!(moved.around, mv(&unmoved.around, by), "{what}: around");
    assert_eq!(moved.grid.x0, unmoved.grid.x0 + by as f64, "{what}: grid");
    assert_eq!(moved.channels.len(), unmoved.channels.len(), "{what}");
    for (i, (a, b)) in moved.channels.iter().zip(&unmoved.channels).enumerate() {
        drawn(a, b, by, &format!("{what}: lane {i}"));
    }
    if all {
        assert_eq!(
            moved.extent,
            unmoved.extent.as_ref().map(|e| mv(e, by)),
            "{what}"
        );
        match (&moved.strip, &unmoved.strip) {
            (Some(a), Some(b)) => strip(a, b, by, &format!("{what}: strip")),
            (None, None) => {}
            (a, b) => panic!("{what}: strip {a:?} against {b:?}"),
        }
        assert_eq!(moved.fallbacks.len(), unmoved.fallbacks.len(), "{what}");
        for (i, (a, b)) in moved.fallbacks.iter().zip(&unmoved.fallbacks).enumerate() {
            strip(a, b, by, &format!("{what}: fallback {i}"));
        }
        for (a, b) in moved.statistics.iter().zip(&unmoved.statistics) {
            assert_eq!(a.interval, mv(&b.interval, by), "{what}: statistics");
            assert_eq!(a.channels, b.channels, "{what}: statistics");
        }
    }
}

/// Every read of channel `c` of `rec` moved by `asked`, against `rec`'s.
fn one_moved(name: &str, rec: &Recording, c: usize, asked: i64) {
    let moved = rec.moved(&[(c, asked)]).unwrap();
    let what = |w: &str| format!("{name} channel {c} moved {asked}: {w}");
    let kind = rec.channels()[c].kind;
    // A channel this version can't read has nothing to move.
    let by = match kind {
        ChannelKind::Unavailable => 0,
        _ => asked,
    };
    // Its place, runs and mapping, and what moves nothing.
    assert_eq!(
        place(moved.known(c).unwrap(), 0),
        place(rec.known(c).unwrap(), by),
        "{}",
        what("known")
    );
    both(
        moved.mapping(c),
        rec.mapping(c).map(|m| moved_map(m, by)),
        &what("mapping"),
    );
    if matches!(kind, ChannelKind::Analog | ChannelKind::Derived { .. }) {
        let runs = |r: &Recording, by: i64| {
            r.runs(c)
                .map(|runs| place(ChannelPlace::Analog { runs, end: 0 }, by).runs)
        };
        both(runs(&moved, 0), runs(rec, by), &what("runs"));
    }
    assert_eq!(
        (
            moved.lost(c),
            moved.lost_before(c),
            moved.lost_after(c),
            moved.gaps(c)
        ),
        (
            rec.lost(c),
            rec.lost_before(c),
            rec.lost_after(c),
            rec.gaps(c)
        ),
        "{}",
        what("lost and gaps")
    );
    let end = rec.known(c).unwrap().end();
    let length = match kind {
        ChannelKind::Unavailable => rec.length(),
        _ => rec.length().max(end + by),
    };
    assert_eq!(moved.length(), length, "{}", what("length"));
    let whole = {
        let k = rec.known(c).unwrap();
        k.start()..k.end()
    };
    for span in spans(rec, c).into_iter().chain([whole.clone()]) {
        let w = |r: &str| what(&format!("{r} over {span:?}"));
        let (a, b) = (span.start, span.end);
        if kind == ChannelKind::Digital {
            both(
                moved.edge_count(c, a + by, b + by, &NEVER),
                rec.edge_count(c, a, b, &NEVER),
                &w("edge count"),
            );
            for forward in [true, false] {
                both(
                    probe::find_edge(&moved, c, a + by, b + by, forward, &NEVER),
                    probe::find_edge(rec, c, a, b, forward, &NEVER).map(|e| e.map(|t| t + by)),
                    &w("find edge"),
                );
            }
            both(
                moved.source_gap_ends(c, mv(&span, by), &NEVER),
                rec.source_gap_ends(c, span.clone(), &NEVER),
                &w("gap ends"),
            );
            both(
                moved.source_edges(c, mv(&span, by), &NEVER),
                rec.source_edges(c, span.clone(), &NEVER),
                &w("source edges"),
            );
        }
        both(
            moved.block_ranges(c, a + by, b + by),
            rec.block_ranges(c, a, b),
            &w("block ranges"),
        );
        let frames = |r: &Recording, s: Range<i64>, by: i64| {
            let mut out = Vec::new();
            r.visit_frames(c, s, |f| {
                out.push((f.start + by, f.end + by, f.first_index));
                std::ops::ControlFlow::Continue(())
            })
            .map(|()| out)
        };
        both(
            frames(&moved, mv(&span, by), 0),
            frames(rec, span.clone(), by),
            &w("frames"),
        );
        if span.end > span.start {
            let mut q = Query::new(span.clone(), 120);
            q.channels = vec![c];
            q.statistics = vec![span.clone()];
            let mut mq = q.clone();
            mq.window = mv(&span, by);
            mq.statistics = vec![mv(&span, by)];
            for sketch in [false, true] {
                let ask = |r: &Recording, q: &Query| match sketch {
                    false => r.query(q, &NEVER),
                    true => r.sketch(q, &NEVER),
                };
                match (ask(&moved, &mq), ask(rec, &q)) {
                    (Ok(m), Ok(u)) => answer(
                        &m,
                        &u,
                        by,
                        false,
                        &w(if sketch { "sketch" } else { "query" }),
                    ),
                    (Err(m), Err(u)) => assert_eq!(m.to_string(), u.to_string()),
                    (m, u) => panic!("{}: moved {m:?}, unmoved {u:?}", w("query")),
                }
            }
        }
        if span == whole {
            continue;
        }
        match kind {
            ChannelKind::Digital => {
                both(
                    moved.edges(c, a + by, b + by, &NEVER),
                    rec.edges(c, a, b, &NEVER)
                        .map(|(l, t)| (l, t.iter().map(|t| t + by).collect())),
                    &w("edges"),
                );
                let periods = |r: &Recording, s: Range<i64>, by: i64| {
                    r.periods(c, s, &NEVER).map(|p| {
                        let gaps: Vec<_> = (p.gaps.iter())
                            .map(|g| (g.from + by, g.to + by, g.level))
                            .collect();
                        (mv(&p.covered, by), format!("{:?}", p.stats), gaps)
                    })
                };
                both(
                    periods(&moved, mv(&span, by), 0),
                    periods(rec, span.clone(), by),
                    &w("periods"),
                );
                both(
                    probe::pulse_at(&moved, c, a + by, &NEVER),
                    probe::pulse_at(rec, c, a, &NEVER),
                    &w("pulse"),
                );
                let unread = Pulse {
                    level: false,
                    start: EdgeAt::Unread,
                    end: EdgeAt::Unread,
                    next: EdgeAt::Unread,
                };
                let edge = |e: EdgeAt| match e {
                    EdgeAt::Tick(t) => EdgeAt::Tick(Tick {
                        axis: t.axis + by,
                        ..t
                    }),
                    other => other,
                };
                let known = |r: &Recording| known_span(&r.known(c).unwrap(), None).unwrap();
                let (known, moved_known) = (known(rec), known(&moved));
                // A move leaves a channel's source ticks as they are.
                assert_eq!(
                    (known.start.source, known.end.source),
                    (moved_known.start.source, moved_known.end.source),
                    "{}",
                    w("known span")
                );
                let mid = a + (b - a) / 2;
                both(
                    probe::complete_pulse(&moved, c, &unread, mid + by, moved_known, &NEVER),
                    probe::complete_pulse(rec, c, &unread, mid, known, &NEVER).map(|p| Pulse {
                        level: p.level,
                        start: edge(p.start),
                        end: edge(p.end),
                        next: edge(p.next),
                    }),
                    &w("complete pulse"),
                );
                cursor(&moved, rec, c, a, b, by, &w("cursor"));
            }
            ChannelKind::Analog | ChannelKind::Derived { .. } => {
                both(moved.index_at(c, a + by), rec.index_at(c, a), &w("index"));
                both(
                    probe::value_at(&moved, c, a + by, &NEVER),
                    probe::value_at(rec, c, a, &NEVER),
                    &w("value"),
                );
                let stats = |r: &Recording, i: Range<i64>| {
                    r.statistics(i, &NEVER)
                        .map(|s| format!("{:?}", s.channels[c]))
                };
                both(
                    stats(&moved, mv(&span, by)),
                    stats(rec, span.clone()),
                    &w("statistics"),
                );
                analog_cursor(&moved, rec, c, a, b, by, &w("cursor"));
            }
            ChannelKind::Unavailable => {}
        }
        let render = |r: &Recording, s: Range<i64>| {
            r.render_columns(c, s, 64, Oversample::Exact, &NEVER, &|_, _| {})
        };
        match (render(&moved, mv(&span, by)), render(rec, span.clone())) {
            (Ok(m), Ok(u)) => drawn(&m, &u, by, &w("render")),
            (Err(m), Err(u)) => assert_eq!(m.to_string(), u.to_string(), "{}", w("render")),
            (m, u) => panic!("{}: moved {m:?}, unmoved {u:?}", w("render")),
        }
    }
    if kind == ChannelKind::Digital {
        timeline(&moved, rec, c, by, &what("cursor"));
    }
    // Every other channel reads as unmoved.
    for other in (0..rec.channels().len()).filter(|&o| o != c) {
        assert_eq!(
            place(moved.known(other).unwrap(), 0),
            place(rec.known(other).unwrap(), 0),
            "{}",
            what(&format!("channel {other} unmoved"))
        );
        if rec.channels()[other].kind == ChannelKind::Digital {
            let k = rec.known(other).unwrap();
            let span = k.start()..k.end().min(k.start() + STRETCH);
            both(
                moved.edges(other, span.start, span.end, &NEVER),
                rec.edges(other, span.start, span.end, &NEVER),
                &what(&format!("channel {other} unmoved: edges")),
            );
        }
    }
    // A move replaces the one before: none moves it back.
    let back = moved.moved(&[]).unwrap();
    assert_eq!(back.length(), rec.length(), "{}", what("moved back"));
    assert_eq!(back.extent(), rec.extent(), "{}", what("moved back"));
    assert_eq!(
        place(back.known(c).unwrap(), 0),
        place(rec.known(c).unwrap(), 0),
        "{}",
        what("moved back")
    );
}

/// A digital cursor on `moved` from `a + by` to `b + by`, against one on `rec` from `a` to `b`.
fn cursor(moved: &Recording, rec: &Recording, c: usize, a: i64, b: i64, by: i64, what: &str) {
    let budget = BUDGET;
    let read = |r: &Recording, from: i64, to: i64| -> Result<_, Error> {
        let mut cur = DigitalCursor::seek(r, c, from, &budget, &NEVER)?;
        let mut out = Vec::new();
        let batch = cur.next(r, to, &budget, &NEVER, &mut out)?;
        let exact: Vec<Exact> = (out.iter())
            .filter_map(|s| match s {
                Seen::Edge(e) => Some(cur.exact(e)),
                _ => None,
            })
            .collect();
        Ok((cur, out, batch.reached, batch.taken, exact))
    };
    match (read(moved, a + by, b + by), read(rec, a, b)) {
        (Ok((mc, mo, mr, mt, me)), Ok((uc, uo, ur, ut, ue))) => {
            let uo: Vec<Seen> = uo.into_iter().map(|s| seen(s, by)).collect();
            assert_eq!(mo, uo, "{what}: seen");
            assert_eq!((mr, mt), (ur + by, ut), "{what}: reached");
            assert_eq!(mc.map(), moved_map(uc.map(), by), "{what}: map");
            let ue: Vec<Exact> = ue.into_iter().map(|e| moved_exact(e, by)).collect();
            assert_eq!(me, ue, "{what}: exact");
            assert_eq!(
                (mc.level(), mc.next_ordinal(), mc.end(), mc.source()),
                (
                    uc.level(),
                    uc.next_ordinal(),
                    uc.end().map(|e| e + by),
                    uc.source()
                ),
                "{what}"
            );
        }
        (Err(m), Err(u)) => assert_eq!(m.to_string(), u.to_string(), "{what}"),
        (m, u) => panic!(
            "{what}: moved {:?}, unmoved {:?}",
            m.map(|x| x.1),
            u.map(|x| x.1)
        ),
    }
}

/// On the source's timeline the channel moves as its offset would: a digital cursor sought
/// there, the channel's whole line, and the mapping from the timeline to the axis, unmoved.
fn timeline(moved: &Recording, rec: &Recording, c: usize, by: i64, what: &str) {
    let budget = BUDGET;
    let timeline = |r: &Recording, by: i64| -> Result<_, Error> {
        let (_, end) = DigitalCursor::bounds(r, c)?;
        let u = (end.unwrap_or(0) - by) / 2 + by;
        let mut cur = DigitalCursor::seek_timeline(r, c, u, &budget, &NEVER)?;
        let mut out = Vec::new();
        cur.next(r, i64::MAX, &budget, &NEVER, &mut out)?;
        Ok((
            out.first()
                .map(|s| (s.source_tick(), s.axis(), cur.timeline(s.source_tick()))),
            end,
        ))
    };
    both(
        timeline(moved, by),
        timeline(rec, 0)
            .map(|(s, end)| (s.map(|(k, t, u)| (k, t + by, u + by)), end.map(|e| e + by))),
        &format!("{what}: timeline"),
    );
    let line = |r: &Recording, by: i64| {
        whole_line(r, c, i64::MAX, &NEVER).map(|l| {
            let l: Vec<_> = (l.into_iter())
                .map(|mut st| {
                    st.from += by;
                    st.to = st.to.saturating_add(by);
                    st.edges.iter_mut().for_each(|e| *e += by);
                    st
                })
                .collect();
            format!("{l:?}")
        })
    };
    both(
        line(moved, 0),
        line(rec, by),
        &format!("{what}: whole line"),
    );
    both(
        timeline_map(moved, c),
        timeline_map(rec, c),
        &format!("{what}: timeline map"),
    );
}

fn analog_cursor(
    moved: &Recording,
    rec: &Recording,
    c: usize,
    a: i64,
    b: i64,
    by: i64,
    what: &str,
) {
    let budget = BUDGET;
    let read = |r: &Recording, from: i64, to: i64| -> Result<_, Error> {
        let mut cur = AnalogCursor::seek(r, c, from, &NEVER)?;
        let mut out = Vec::new();
        let batch = cur.next(r, to, &budget, &NEVER, &mut out)?;
        let exact: Vec<Exact> = (out.iter())
            .filter_map(|s| match s {
                Seen::Sample(x) => Some(cur.exact(x)),
                _ => None,
            })
            .collect();
        Ok((cur.map(), out, batch.reached, exact))
    };
    match (read(moved, a + by, b + by), read(rec, a, b)) {
        (Ok((mm, mo, mr, me)), Ok((um, uo, ur, ue))) => {
            let uo: Vec<Seen> = uo.into_iter().map(|s| seen(s, by)).collect();
            assert_eq!(mo, uo, "{what}: seen");
            assert_eq!(mr, ur + by, "{what}: reached");
            assert_eq!(mm, moved_map(um, by), "{what}: map");
            let ue: Vec<Exact> = ue.into_iter().map(|e| moved_exact(e, by)).collect();
            assert_eq!(me, ue, "{what}: exact");
        }
        (Err(m), Err(u)) => assert_eq!(m.to_string(), u.to_string(), "{what}"),
        (m, u) => panic!(
            "{what}: moved {:?}, unmoved {:?}",
            m.map(|x| x.1),
            u.map(|x| x.1)
        ),
    }
    // On the source's timeline, to the tick where the span ends, the channel's ticks move with
    // it: its observations and the ticks it reached there.
    let on_timeline = |r: &Recording, from: i64, u: i64| -> Result<_, Error> {
        let mut cur = AnalogCursor::seek(r, c, from, &NEVER)?;
        let mut out = Vec::new();
        let batch = cur.next_in(r, Until::Source(u), &budget, &NEVER, &mut out)?;
        let ticks: Vec<i64> = out.iter().map(|s| cur.timeline(s.source_tick())).collect();
        Ok((out, ticks, batch.reached))
    };
    let Ok(map) = rec.mapping(c) else {
        return;
    };
    let u = map.first_at(b) + map.offset();
    match (on_timeline(moved, a + by, u + by), on_timeline(rec, a, u)) {
        (Ok((mo, mt, mr)), Ok((uo, ut, ur))) => {
            let uo: Vec<Seen> = uo.into_iter().map(|s| seen(s, by)).collect();
            assert_eq!(mo, uo, "{what}: seen on the timeline");
            let ut: Vec<i64> = ut.into_iter().map(|t| t + by).collect();
            assert_eq!(mt, ut, "{what}: timeline");
            assert_eq!(mr, ur + by, "{what}: reached on the timeline");
        }
        (Err(m), Err(u)) => assert_eq!(m.to_string(), u.to_string(), "{what}"),
        (m, u) => panic!(
            "{what}: on the timeline, moved {:?}, unmoved {:?}",
            m.map(|x| x.2),
            u.map(|x| x.2)
        ),
    }
}

#[test]
fn a_moved_channel_reads_at_its_moved_ticks_and_the_others_as_they_were() {
    for name in FIXTURES {
        let rec = open(&fixture(name));
        for c in 0..rec.channels().len() {
            for by in MOVES {
                one_moved(name, &rec, c, by);
            }
        }
    }
}

#[test]
fn every_channel_moved_alike_moves_the_extent_the_strip_and_the_fallbacks() {
    let (mut extended, mut whole) = (0, 0);
    for name in FIXTURES {
        let rec = open(&fixture(name));
        // Markers on several channels or none stay: the extent moves whole only without them.
        let all = !rec.has_markers();
        whole += usize::from(all);
        let n = rec.channels().len();
        let readable: Vec<usize> = (0..n)
            .filter(|&c| rec.channels()[c].kind != ChannelKind::Unavailable)
            .collect();
        let analog = readable.iter().copied().find(|&c| {
            matches!(
                rec.channels()[c].kind,
                ChannelKind::Analog | ChannelKind::Derived { .. }
            )
        });
        let digital =
            (readable.iter().copied()).find(|&c| rec.channels()[c].kind == ChannelKind::Digital);
        let Some(extent) = rec.extent() else { continue };
        for by in MOVES {
            let moves: Vec<(usize, i64)> = (0..n).map(|c| (c, by)).collect();
            let moved = rec.moved(&moves).unwrap();
            let what = format!("{name}, every channel moved {by}");
            if all {
                assert_eq!(moved.extent(), Some(mv(&extent, by)), "{what}: extent");
            }
            let width = extent.end - extent.start;
            let window = extent.start + width / 4..extent.start + width / 2;
            let mut q = Query::new(window.clone(), 160);
            q.channels = readable.clone();
            q.flags = analog.zip(digital).into_iter().collect();
            q.strip = readable.first().map(|&c| (c, 300));
            q.fallbacks = readable.iter().map(|&c| (c, 100)).collect();
            q.statistics = vec![window.clone(), extent.clone()];
            let mut mq = q.clone();
            mq.window = mv(&window, by);
            mq.statistics = vec![mv(&window, by), mv(&extent, by)];
            let m = moved.query(&mq, &NEVER).unwrap();
            let u = rec.query(&q, &NEVER).unwrap();
            answer(&m, &u, by, all, &format!("{what}: query"));
            let m = moved.sketch(&mq, &NEVER).unwrap();
            let u = rec.sketch(&q, &NEVER).unwrap();
            answer(&m, &u, by, all, &format!("{what}: sketch"));
            // An extend of a held answer answers as the query does.
            let mut aligned = mq.clone();
            aligned.aligned = true;
            aligned.statistics.clear();
            let held = moved.query(&aligned, &NEVER).unwrap();
            let mut later = aligned.clone();
            later.window = mv(&aligned.window, 1);
            if let Some(e) = moved.extend(&held, &aligned, &later, &NEVER).unwrap() {
                assert_eq!(e, moved.query(&later, &NEVER).unwrap(), "{what}: extend");
                extended += 1;
            }
        }
    }
    assert!(
        whole > 0 && extended > 0,
        "{whole} fixtures moved whole, {extended} extended"
    );
}

#[test]
fn a_channel_past_the_last_is_refused_and_none_moved_reads_as_the_recording() {
    let rec = open(&fixture("identify-swd.tickwave"));
    let n = rec.channels().len();
    assert!(matches!(rec.moved(&[(n, 5)]), Err(Error::NoChannel(c)) if c == n));
    let none = rec.moved(&[]).unwrap();
    assert_eq!((none.length(), none.extent()), (rec.length(), rec.extent()));
    assert_ne!(
        none.identity(),
        rec.identity(),
        "another recording's answers aren't extended"
    );
}

/// A and B, digital, with a generated annotation on A alone, one on both and one on neither,
/// bundled.
fn marked() -> Vec<u8> {
    let d = digital_declaration(&["A", "B"], 1_000_000_000, "test", 4);
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    let mut file = w.take_output();
    for (t, c) in [(100, 0), (150, 1), (200, 0), (250, 1)] {
        w.promise(t).unwrap();
        w.edge(c, t).unwrap();
    }
    let note = |v: serde_json::Value| match v {
        serde_json::Value::Object(m) => m,
        _ => unreachable!(),
    };
    for v in [
        serde_json::json!({"id": "a", "start": 120, "end": 130, "channels": ["A"], "text": "on A"}),
        serde_json::json!({"id": "ab", "start": 140, "channels": ["A", "B"], "text": "on both"}),
        serde_json::json!({"id": "none", "start": 160, "text": "on neither"}),
    ] {
        w.annotation("gen", note(v)).unwrap();
    }
    file.extend(w.take_output());
    let finish = Finish::default().with_bundle(Some(Bundle::generated("rec".into())));
    file.extend(w.finish(1_000, &[1_000, 1_000], finish).unwrap().tail);
    file
}

/// The ids of a page's markers and where each lies.
fn ids(page: &escapement_tickwave_view::Page) -> Vec<(String, i64, Option<i64>)> {
    (page.entries.iter())
        .map(|m| {
            (
                m.annotation.id.clone(),
                m.annotation.start,
                m.annotation.end,
            )
        })
        .collect()
}

#[test]
fn a_marker_moves_with_its_channel_and_one_on_channels_moved_apart_stays() {
    let file = marked();
    let rec = Recording::open(Arc::new(file), Cache::new(16 << 20)).unwrap();
    // A moved later: read by range, before every marker is read, and whole.
    let moved = rec.moved(&[(0, 1_000)]).unwrap();
    assert_eq!(
        ids(&moved.try_markers(1_100..1_200, None, 10).unwrap()),
        [("gen/a".into(), 1_120, Some(1_130))],
        "the marker on A, read by range at its moved place"
    );
    assert_eq!(
        ids(&moved.try_markers(100..200, None, 10).unwrap()),
        [("gen/ab".into(), 140, None), ("gen/none".into(), 160, None)],
        "the markers on both and on neither, where they were"
    );
    let lane = NoteLane::new(vec!["A".into()], 100, 3);
    let notes = moved.try_notes(1_100..1_200, &lane, 10).unwrap();
    assert_eq!(
        ids(&notes),
        [("gen/a".into(), 1_120, Some(1_130))],
        "A's lane"
    );
    assert_eq!(moved.markers_span(), Some(140..1_130));
    assert_eq!(moved.marker_count(), 3);
    let all = moved.markers(i64::MIN..i64::MAX, None, 10);
    assert_eq!(
        ids(&all),
        [
            ("gen/ab".into(), 140, None),
            ("gen/none".into(), 160, None),
            ("gen/a".into(), 1_120, Some(1_130))
        ],
        "in order of where they start"
    );
    let first = all.entries[0].cursor;
    assert_eq!(
        moved.marker_after(first).map(|m| m.annotation.id),
        Some("gen/none".into())
    );
    assert!(moved.extent().is_some_and(|e| e.end >= 1_130));
    // Moved again, the move before is replaced, not added to; none moves it back.
    let again = moved.moved(&[(0, -50)]).unwrap();
    assert_eq!(
        ids(&again.try_markers(60..90, None, 10).unwrap()),
        [("gen/a".into(), 70, Some(80))]
    );
    let back = again.moved(&[]).unwrap();
    assert_eq!(
        ids(&back.markers(i64::MIN..i64::MAX, None, 10)),
        ids(&rec.markers(i64::MIN..i64::MAX, None, 10))
    );
}

/// The notes on A and B, on A alone, on none, and on both with a measure of B.
const ON_TWO: &str = "\
[[annotation]]\nid = \"both\"\nstart = 1000\nend = 2000\nchannels = [\"SWCLK\", \"SWDIO\"]\n\n\
[[annotation]]\nid = \"one\"\nstart = 1500\nchannels = [\"SWCLK\"]\n\n\
[[annotation]]\nid = \"every\"\nstart = 3000\n\n\
[[annotation]]\nid = \"measured\"\nstart = 4000\nend = 5000\nchannels = [\"SWCLK\", \"SWDIO\"]\n\
measure = { channel = \"SWDIO\", what = \"rate\" }\n";

#[test]
fn a_marker_on_several_channels_or_none_moves_where_they_all_move_alike() {
    let rec = open(&fixture("identify-swd.tickwave"));
    let id = rec.content_id().unwrap();
    let head = format!("format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\n");
    let rec = (rec.moved(&[]).unwrap())
        .with_sidecar(&(head + ON_TWO), &[])
        .unwrap();
    let [clk, dio] = ["SWCLK", "SWDIO"].map(|c| rec.channel(c).unwrap());
    let all: Vec<usize> = (0..rec.channels().len()).collect();
    let moves = |by: &[(usize, i64)]| {
        let moved = rec.moved(by).unwrap();
        let page = moved.markers(i64::MIN..i64::MAX, None, 10);
        let start = |id: &str| {
            let mut markers = page.entries.iter();
            markers.find(|m| m.annotation.id == id).unwrap()
        };
        let both = start("both").annotation.clone();
        assert_eq!(both.end, Some(both.start + 1_000));
        ["both", "one", "every", "measured"].map(|id| start(id).annotation.start)
    };
    assert_eq!(moves(&[]), [1_000, 1_500, 3_000, 4_000]);
    let together: Vec<_> = all.iter().map(|&c| (c, 700)).collect();
    assert_eq!(
        moves(&together),
        [1_700, 2_200, 3_700, 4_700],
        "every channel"
    );
    assert_eq!(
        moves(&[(clk, 700)]),
        [1_000, 2_200, 3_000, 4_000],
        "one of the two"
    );
    assert_eq!(
        moves(&[(clk, 700), (dio, -300)]),
        [1_000, 2_200, 3_000, 3_700],
        "the two apart, one of them measured"
    );
    // Where whoever shows it says how far each goes, the channels' moves don't.
    let moved = rec.moved(&[(clk, 700)]).unwrap();
    let by = |a: &Annotation| if a.channels.is_empty() { -2_500 } else { 40 };
    let moved = moved.with_annotations_moved(by).unwrap();
    let page = moved.markers(i64::MIN..i64::MAX, None, 10);
    let at: Vec<_> = (page.entries.iter())
        .map(|m| (&*m.annotation.id, m.annotation.start))
        .collect();
    let now = [
        ("every", 500),
        ("both", 1_040),
        ("one", 1_540),
        ("measured", 4_040),
    ];
    assert_eq!(at, now, "in their order there");
}

#[test]
fn a_hosts_sidecar_moves_with_the_recording() {
    let rec = open(&fixture("identify-swd.tickwave"));
    let id = rec.content_id().unwrap();
    let hand = format!(
        "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\n\
         [[annotation]]\nid = \"clk\"\nkind = \"note\"\nstart = 1000\nend = 2000\nchannels = [\"SWCLK\"]\nlabel = \"clock\"\n\n\
         [[annotation]]\nid = \"both\"\nkind = \"note\"\nstart = 1500\nchannels = [\"SWCLK\", \"SWDIO\"]\nlabel = \"both\"\n\n\
         [[annotation]]\nid = \"all\"\nkind = \"note\"\nstart = 3000\nlabel = \"every channel\"\n"
    );
    let clk = rec.channel("SWCLK").unwrap();
    let expect: [(String, i64, Option<i64>); 3] = [
        ("both".into(), 1_500, None),
        ("all".into(), 3_000, None),
        ("clk".into(), 11_000, Some(12_000)),
    ];
    // Given to the recording, then moved.
    let given = rec.moved(&[]).unwrap().with_sidecar(&hand, &[]).unwrap();
    let moved = given.moved(&[(clk, 10_000)]).unwrap();
    assert_eq!(
        ids(&moved.markers(i64::MIN..i64::MAX, None, 10)),
        expect,
        "moved after"
    );
    // Moved, its markers read, then given.
    let moved = rec.moved(&[(clk, 10_000)]).unwrap();
    assert_eq!(moved.marker_count(), 0, "no bundle");
    let moved = moved.with_sidecar(&hand, &[]).unwrap();
    assert_eq!(
        ids(&moved.markers(i64::MIN..i64::MAX, None, 10)),
        expect,
        "given after"
    );
}

/// testdata/view/shaped.json's recording: CLK, digital, rising at 100 and 300 and falling at 200
/// and 400; V, analog, its samples 0 to 99 every 10 ticks from 0.
fn shaped() -> Recording {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/view/shaped.json");
    let table: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    Recording::open(Arc::new(tabled(&table["recording"])), Cache::new(1 << 20)).unwrap()
}

/// The indices of lane `c`'s samples flagged, of `q` asked of `rec`.
fn flagged(rec: &Recording, q: &Query, c: usize) -> Vec<u64> {
    let a = rec.query(q, &NEVER).unwrap();
    let Some(Drawn::Analog {
        samples: Some(points),
        ..
    }) = a
        .channels
        .iter()
        .zip(&q.channels)
        .find(|x| *x.1 == c)
        .map(|x| x.0)
    else {
        panic!("lane {c} draws no samples");
    };
    let first = rec.index_at(c, points[0].tick).unwrap();
    (points.iter().enumerate())
        .filter(|(_, p)| p.flagged)
        .map(|(i, _)| first + i as u64)
        .collect()
}

/// A flag reads its channel where its own move puts it: V's samples are flagged where CLK is high
/// under them, whichever of the two moved.
#[test]
fn a_flag_reads_its_channel_where_its_own_move_puts_it() {
    let rec = shaped();
    let (clk, v) = (0, 1);
    let ask = |window: Range<i64>| {
        let mut q = Query::new(window, 400);
        q.channels = vec![v];
        q.flags = vec![(v, clk)];
        q
    };
    // Unmoved, CLK is high over [100, 200) and [300, 400): samples 10 to 19 and 30 to 39.
    let high = |a: u64, b: u64| (a..=b).chain(a + 20..=b + 20).collect::<Vec<u64>>();
    assert_eq!(flagged(&rec, &ask(0..1_000), v), high(10, 19));
    // V moved 30 later: sample i sits at 10 i + 30, under CLK's high from i = 7 to 16.
    let later = rec.moved(&[(v, 30)]).unwrap();
    assert_eq!(
        flagged(&later, &ask(0..1_100), v),
        high(7, 16),
        "V moved later"
    );
    // CLK moved 30 earlier instead: high over [70, 170), the same samples.
    let earlier = rec.moved(&[(clk, -30)]).unwrap();
    assert_eq!(
        flagged(&earlier, &ask(-100..1_000), v),
        high(7, 16),
        "CLK moved earlier"
    );
    // Both moved alike: as unmoved.
    let both = rec.moved(&[(v, 30), (clk, 30)]).unwrap();
    assert_eq!(
        flagged(&both, &ask(0..1_100), v),
        high(10, 19),
        "both moved"
    );
}

/// A file a writer still appends to.
struct Growing(Mutex<Vec<u8>>);

impl Bytes for Growing {
    fn size(&self) -> std::io::Result<u64> {
        Ok(self.0.lock().unwrap().len() as u64)
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        let file = self.0.lock().unwrap();
        let at = offset as usize;
        buf.copy_from_slice(&file[at..at + buf.len()]);
        Ok(())
    }
}

/// A live recording moved takes each update moved: its reads and markers are the unmoved
/// recording's updated alike, moved; an answer it held over the data's end extends as a fresh
/// query answers; and a seek past where it is settled names the moved ticks.
#[test]
fn a_live_recording_moved_takes_its_updates_moved() {
    for by in [37, -37] {
        live_moved(by);
    }
}

fn live_moved(by: i64) {
    let d = digital_declaration(&["D", "E"], 1_000_000_000, "test", 2);
    let options = WriteOptions::default()
        .with_block_bytes(64)
        .with_promise_with_items(true);
    let mut w = Writer::new(d, options).unwrap();
    let file = Arc::new(Growing(Mutex::new(w.take_output())));
    // Edges on D every 7 ticks and on E every 11 from `from` to `to`, a gap on D over the tick
    // after the edge past `from + 50`, and a marker on D at `from`.
    let write = |w: &mut Writer, from: i64, to: i64| {
        let gap = from + 50 + (7 - (from + 50) % 7) + 1;
        for t in from..to {
            if t == gap {
                let level = false;
                w.gap(
                    0,
                    Gap {
                        from: t,
                        to: t + 1,
                        level,
                    },
                )
                .unwrap();
            }
            match (t % 7, t % 11) {
                (0, _) => w.edge(0, t).unwrap(),
                (_, 0) => w.edge(1, t).unwrap(),
                _ => {}
            }
        }
        let serde_json::Value::Object(m) = serde_json::json!({"id": format!("at/{from}"), "start": from, "channels": ["D"], "text": "x"})
        else {
            unreachable!()
        };
        w.annotation("gen", m).unwrap();
        w.promise(to).unwrap();
        let snapshot = w.snapshot();
        file.0.lock().unwrap().extend(w.take_output());
        snapshot
    };
    const STEP: i64 = 100;
    let first = write(&mut w, 1, STEP);
    let mut live = Recording::live(first, file.clone(), Cache::new(1 << 20)).unwrap();
    let mut moved = live.moved(&[(0, by)]).unwrap();
    // A window over the data's end, aligned, which each update moves on by a step.
    let over_end = |rec: &Recording| {
        let end = rec.length();
        let mut q = Query::new(end - 150..end, 30);
        q.channels = vec![0, 1];
        q.aligned = true;
        q
    };
    let mut q = over_end(&moved);
    let mut held = moved.query(&q, &NEVER).unwrap();
    let mut extended = 0;
    for step in 1..12 {
        let snapshot = write(&mut w, STEP * step, STEP * (step + 1));
        live.update(snapshot.clone()).unwrap();
        moved.update(snapshot).unwrap();
        let what = format!("moved {by}, after update {step}");
        let k = live.known(0).unwrap();
        let m = moved.known(0).unwrap();
        assert_eq!(place(m, 0), place(k, by), "{what}: known");
        assert_eq!(live.gaps(0) as i64, step + 1, "{what}: a gap each update");
        assert_eq!(
            moved.length(),
            live.length().max(k.end() + by),
            "{what}: length"
        );
        let e = live.edges(0, 0, live.length(), &NEVER).unwrap();
        let shifted = (e.0, e.1.iter().map(|t| t + by).collect::<Vec<_>>());
        assert_eq!(
            moved.edges(0, by, live.length() + by, &NEVER).unwrap(),
            shifted
        );
        assert_eq!(
            moved.edges(1, 0, live.length(), &NEVER).unwrap(),
            live.edges(1, 0, live.length(), &NEVER).unwrap(),
            "{what}: E unmoved"
        );
        let all = |r: &Recording, by: i64| {
            (r.markers(i64::MIN..i64::MAX, None, usize::MAX)
                .entries
                .iter())
            .map(|m| (m.annotation.id.clone(), m.annotation.start + by))
            .collect::<Vec<_>>()
        };
        assert_eq!(all(&moved, 0), all(&live, by), "{what}: markers");
        assert_eq!(
            all(&moved, 0).len() as i64,
            step + 1,
            "{what}: a marker each update"
        );
        // A seek past where D is settled: the moved recording's ticks.
        let past = moved.length() + 1_000;
        let budget = Budget::LARGE;
        match (
            DigitalCursor::seek(&moved, 0, past, &budget, &NEVER),
            DigitalCursor::seek(&live, 0, past - by, &budget, &NEVER),
        ) {
            (
                Err(Error::Unsettled { at, settled, .. }),
                Err(Error::Unsettled {
                    at: at_unmoved,
                    settled: settled_unmoved,
                    ..
                }),
            ) => assert_eq!(
                (at, settled),
                (at_unmoved + by, settled_unmoved + by),
                "{what}"
            ),
            (m, u) => panic!("{what}: moved {:?}, unmoved {:?}", m.is_ok(), u.is_ok()),
        }
        // The window over the data's end, and the answer held extended to it, as a fresh query.
        let later = over_end(&moved);
        if let Some(a) = moved.extend(&held, &q, &later, &NEVER).unwrap() {
            assert_eq!(a, moved.query(&later, &NEVER).unwrap(), "{what}: extend");
            extended += 1;
        }
        q = later;
        held = moved.query(&q, &NEVER).unwrap();
    }
    assert!(extended > 0, "moved {by}: no answer extended");
}

/// A merge over channels moved alike groups their observations at their moved exact times.
#[test]
fn a_merge_over_moved_channels_groups_at_their_moved_times() {
    let rec = open(&fixture("identify-swd.tickwave"));
    let ports = 0..rec.channels().len();
    // The first 500 groups, wherever they lie.
    let until = rec.length();
    let budget = Budget {
        items: 500,
        ..Budget::LARGE
    };
    let groups = |r: &Recording, from: i64, until: i64| {
        let cursors = (ports.clone())
            .map(|c| DigitalCursor::seek(r, c, from, &budget, &NEVER).unwrap())
            .collect();
        let mut merge = Merge::new(cursors);
        let mut out = Groups::new();
        let b = merge.next(r, until, &budget, &NEVER, &mut out).unwrap();
        let groups: Vec<(Exact, Vec<(usize, Seen)>)> =
            out.iter().map(|g| (g.at, g.seen.to_vec())).collect();
        (b, groups)
    };
    let (ub, unmoved) = groups(&rec, 0, until);
    assert_eq!(unmoved.len(), 500, "groups to the budget");
    for by in MOVES {
        let all: Vec<(usize, i64)> = ports.clone().map(|c| (c, by)).collect();
        let moved = rec.moved(&all).unwrap();
        let (mb, got) = groups(&moved, by, until + by);
        let want: Vec<(Exact, Vec<(usize, Seen)>)> = (unmoved.iter())
            .map(|(at, seen)| {
                let s = seen.iter().map(|&(p, s)| (p, self::seen(s, by))).collect();
                (moved_exact(*at, by), s)
            })
            .collect();
        assert_eq!(got, want, "moved {by}: groups");
        assert_eq!(
            (mb.taken, mb.reached),
            (ub.taken, ub.reached + by),
            "moved {by}: batch"
        );
    }
}

/// Digital channel `name` of source `source`, its `edges` in its source's ticks, kept from its
/// tick 0 to `end`, and moved by `offset` of its source's ticks.
fn digital(name: &str, source: u32, edges: Vec<i64>, end: i64, offset: i64) -> Channel {
    Channel {
        name: name.into(),
        source_name: name.to_lowercase(),
        source,
        data: ChannelData::Digital(Digital {
            initial: false,
            end,
            count: edges.len() as u64,
            edges: Box::new(edges.into_iter()),
            gaps: Vec::new(),
        }),
        shaping: Shaping::default()
            .with_offset((offset != 0).then(|| Offset::new(offset, Offset::DELAY.into())))
            .with_kept(Some(Kept { from: 0, to: end })),
    }
}

/// Two sources' digital channels, each kept from its source's tick 0 to its end as a recording
/// of several sources states: X ticking at the axis's 3 MHz, its channels A and B, and Y at
/// 1 MHz, three axis ticks a tick, its channels C and D. Each channel moved by `offsets`, in its
/// source's ticks, and Y aligned by `align` axis ticks, as Save writes moves; the recording starts
/// where the earliest channel does, which lies `base` axis ticks from the capture's tick 0.
fn two_sources(offsets: [i64; 4], align: i64) -> (Vec<u8>, i64) {
    let x: Vec<i64> = (10..2_900).step_by(7).collect();
    let c: Vec<i64> = (3..990).step_by(5).collect();
    let wires: [(&str, u32, Vec<i64>, i64); 4] = [
        ("A", 0, x, 3_000),
        ("B", 0, vec![33, 90, 400, 401, 1_200, 2_500, 2_998], 3_000),
        ("C", 1, c, 1_000),
        ("D", 1, vec![7, 50, 51, 300, 998], 1_000),
    ];
    let m = [1, 3];
    let shift = [0, align];
    // Where each channel starts and ends on the axis before the recording's start is moved to 0.
    let start = |k: usize| shift[wires[k].1 as usize] + m[wires[k].1 as usize] * offsets[k];
    let base = (0..4).map(start).min().unwrap();
    let length = (0..4)
        .map(|k| start(k) + m[wires[k].1 as usize] * wires[k].3)
        .max()
        .unwrap()
        - base;
    let channels = (wires.iter().zip(offsets))
        .map(|((name, source, edges, end), offset)| {
            digital(name, *source, edges.clone(), *end, offset)
        })
        .collect();
    let sources = [3_000_000, 1_000_000]
        .into_iter()
        .zip(shift)
        .map(|(hz, s)| {
            let mut source = Source::new(Format::Other("test".into()), Ratio::integer(hz).unwrap());
            source.origin = s - base;
            source
        });
    let model = Model {
        timebase: Ratio::integer(3_000_000).unwrap(),
        length,
        channels,
        derived: Vec::new(),
        sources: sources.collect(),
    };
    (encode(model, &Options::default()).unwrap(), base)
}

/// A group's tick on its source's timeline, its exact time and its observations by port.
type OnTimeline = (i64, Exact, Vec<(usize, Seen)>);

/// The groups a merge over `ports` gives on their source's timeline, from its start, a few at a
/// time as a wire source reads them: each group's tick there, and its exact time and observations
/// moved `by` along the axis.
fn on_timeline(r: &Recording, ports: &[usize], by: i64) -> Result<Vec<OnTimeline>, Error> {
    const FAR: i64 = 1 << 40;
    let budget = Budget {
        items: 64,
        ..Budget::LARGE
    };
    let cursors = (ports.iter())
        .map(|&c| DigitalCursor::seek_timeline(r, c, -FAR, &budget, &NEVER))
        .collect::<Result<Vec<_>, _>>()?;
    let mut merge = Merge::new(cursors);
    let (mut groups, mut out) = (Groups::new(), Vec::new());
    loop {
        groups.clear();
        let b = merge.next_in(r, Until::Source(FAR), &budget, &NEVER, &mut groups)?;
        for g in groups.iter() {
            let s = g.seen.iter().map(|&(p, s)| (p, seen(s, by))).collect();
            out.push((merge.timeline(&g).unwrap(), moved_exact(g.at, by), s));
        }
        if b.reached >= FAR || b.taken == 0 {
            return Ok(out);
        }
    }
}

/// A capture's channels moved through `moved` read on their source's timeline as the recording
/// Save writes with those moves reads: the same mapping but for the recording's start, the same
/// timeline, ends and groups, each group at the same exact time but for the start. A move of
/// whole ticks of a channel's source goes on the timeline, as Save's offset does. A source's
/// common part of a tick, Y's alignment, goes in its origin, as Save's alignment does, with the
/// least of its channels' moves: where that one has a move of its own, the timeline lies that
/// many of Y's ticks later than Save's. Channels of one source moved apart by part of its tick
/// share no timeline, which a bound on it refuses.
#[test]
fn channels_moved_read_on_their_timeline_as_the_recording_saved_with_their_moves() {
    let (capture, none) = two_sources([0; 4], 0);
    assert_eq!(none, 0, "the capture starts at its tick 0");
    let capture = open(&capture);
    // Each channel's offset in its source's ticks, Y's alignment in axis ticks, and how many of
    // Y's ticks its timeline lies past Save's.
    let cases: [(&str, [i64; 4], i64, i64); 8] = [
        ("A apart", [5, 0, 0, 0], 0, 0),
        ("A and B alike", [5, 5, 0, 0], 0, 0),
        ("A before tick 0", [-40, 0, 0, 0], 0, 0),
        ("A past B's end", [3_500, 0, 0, 0], 0, 0),
        ("both far later", [123_456, 123_456, 0, 0], 0, 0),
        ("C apart by two of Y's ticks", [0, 0, 2, 0], 0, 0),
        ("Y aligned off its grid, C apart", [0, 0, 2, 0], 4, 0),
        (
            "Y aligned off its grid, D before tick 0",
            [0, 0, 0, -30],
            4,
            30,
        ),
    ];
    let m = [1, 1, 3, 3];
    for (what, offsets, align, later) in cases {
        let (saved, base) = two_sources(offsets, align);
        let saved = open(&saved);
        let moves: Vec<(usize, i64)> = (0..4)
            .map(|k| (k, if k < 2 { 0 } else { align } + m[k] * offsets[k]))
            .collect();
        let moved = capture.moved(&moves).unwrap();
        // The recording Save writes starts where the earliest moved channel does, and Y's
        // timeline lies `later` of its ticks before the moved one's.
        let later = |c: usize| if c < 2 { 0 } else { later };
        let start = |c: usize, map: Mapping| {
            let k = later(c);
            Mapping::new(map.origin() + base - m[c] * k, map.offset() + k, map.m())
        };
        // A timeline's mapping has no offset of its own.
        let timeline = |c: usize, map: Mapping| {
            let map = start(c, map);
            Mapping::new(map.origin(), 0, map.m())
        };
        for c in 0..4 {
            assert_eq!(
                moved.mapping(c).unwrap(),
                start(c, saved.mapping(c).unwrap()),
                "{what}: channel {c}'s mapping"
            );
            assert_eq!(
                timeline_map(&moved, c).unwrap(),
                timeline(c, timeline_map(&saved, c).unwrap()),
                "{what}: channel {c}'s timeline"
            );
            let (source, end) = DigitalCursor::bounds(&saved, c).unwrap();
            assert_eq!(
                DigitalCursor::bounds(&moved, c).unwrap(),
                (source, end.map(|e| e + later(c))),
                "{what}: channel {c}'s end on its timeline"
            );
        }
        for ports in [[0, 1], [2, 3]] {
            let got = on_timeline(&moved, &ports, -base).unwrap();
            let want = on_timeline(&saved, &ports, 0).unwrap();
            let want: Vec<_> = (want.into_iter())
                .map(|(u, at, seen)| (u + later(ports[0]), at, seen))
                .collect();
            assert!(!want.is_empty(), "{what}: {ports:?} read nothing");
            assert_eq!(got, want, "{what}: {ports:?}");
        }
    }
    // C moved apart from D by one of the axis's ticks, a third of its source's.
    let apart = capture.moved(&[(2, 1)]).unwrap();
    let r = on_timeline(&apart, &[2, 3], 0);
    assert!(
        matches!(r, Err(Error::Timeline)),
        "a third of a tick apart: {r:?}"
    );
}

/// A move of whole ticks of a channel's source goes on its timeline only where its offset holds
/// that many: a source stretched to half an axis tick a tick gives two of its ticks an axis tick.
#[test]
fn a_move_past_what_an_offset_holds_goes_by_the_origin() {
    let hz = Ratio::integer(1_000_000).unwrap();
    let mut source = Source::new(Format::Other("test".into()), hz);
    source.stretch = Some(Ratio::new(1, 2).unwrap());
    let channel = |name: &str| digital(name, 0, vec![10, 11, 400], 2_000, 0);
    let model = Model {
        timebase: hz,
        length: 1_000,
        channels: vec![channel("A"), channel("B")],
        derived: Vec::new(),
        sources: vec![source],
    };
    let rec = open(&encode(model, &Options::default()).unwrap());
    let half = Ratio::new(1, 2).unwrap();
    assert_eq!(rec.mapping(0).unwrap(), Mapping::new(0, 0, half));
    // 2 axis ticks are 4 of the source's; 2^62 are 2^63, past an i64.
    let far = 1 << 62;
    for (d, want) in [
        (2, Mapping::new(0, 4, half)),
        (far, Mapping::new(far, 0, half)),
    ] {
        let moved = rec.moved(&[(0, d)]).unwrap();
        assert_eq!(moved.mapping(0).unwrap(), want, "moved {d}");
        let (_, end) = DigitalCursor::bounds(&moved, 0).unwrap();
        assert_eq!(
            end,
            Some(2_000 + want.offset()),
            "moved {d}: the end on the timeline"
        );
        let mut cur = DigitalCursor::seek_timeline(&moved, 0, 0, &BUDGET, &NEVER).unwrap();
        let mut out = Vec::new();
        cur.next(&moved, i64::MAX, &BUDGET, &NEVER, &mut out)
            .unwrap();
        let first = out.iter().find_map(|s| match s {
            Seen::Edge(e) => Some((e.source_tick, e.axis, cur.timeline(e.source_tick))),
            _ => None,
        });
        assert_eq!(
            first,
            Some((10, 5 + d, 10 + want.offset())),
            "moved {d}: the first edge"
        );
    }
}

/// The samples lost before the first and after the last widen the extent where their channel's
/// move puts them.
#[test]
fn the_samples_lost_at_either_end_move_with_their_channel() {
    let timebase = Ratio::integer(1000).unwrap();
    let v = DeclaredChannel::new(
        "V".into(),
        DeclaredKind::analog("V".into(), Ratio::integer(10).unwrap(), AnalogCoding::F64),
    )
    .with_source_name("v".into());
    let source = SourceHeader::new(SourceFormat::Other("test".into()), timebase);
    let d = Declaration::new(timebase, vec![v], vec![source]);
    let mut w = Writer::new(d, WriteOptions::default().with_promise_with_items(true)).unwrap();
    // A run at 30 with 3 lost before it, its 40 samples to 420, and 5 lost after the last.
    w.run(0, 30, 3).unwrap();
    for k in 0..40 {
        w.sample(0, f64::from(k)).unwrap();
    }
    let mut file = w.take_output();
    let finish = Finish::default().with_lost_after(BTreeMap::from([(0, 5)]));
    file.extend(w.finish(500, &[], finish).unwrap().tail);
    let rec = Recording::open(Arc::new(file), Cache::new(1 << 20)).unwrap();
    // The 3 lost sit from 0, and the 5 after the last sample's time, which ends at 430, end at
    // 480: past the data, 30 to 430, either side.
    assert_eq!(rec.extent(), Some(0..480));
    assert_eq!(rec.moved(&[(0, 100)]).unwrap().extent(), Some(100..580));
    assert_eq!(rec.moved(&[(0, -100)]).unwrap().extent(), Some(-100..380));
}
