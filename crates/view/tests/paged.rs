//! What a view reads of a finished file (FORMAT.md, "Reading"): `open` the trailer and the
//! footer and no page; a query a channel's pages for the span it covers, its directory pages on
//! the way, and the blocks there, each read and decoded once however many of the query's parts
//! take it.

use std::collections::BTreeMap;
use std::ops::{ControlFlow, Range};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_format::decode::{DecodeError, Footer, from_memory};
use escapement_tickwave_format::header::{
    AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, Derived, IntCoding, SourceFormat,
    SourceHeader,
};
use escapement_tickwave_format::index::Entry;
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::samples::Values;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
use escapement_tickwave_view::shape::ChannelShape;
use escapement_tickwave_view::{Bytes, Cache, Error, MarkerQuery, Query, Recording};

mod common;

use common::{Counted, bare, handed};

const V: usize = 0;
const I: usize = 1;
const D: usize = 2;
const P: usize = 3;
/// A sample of V and I every 10 ticks, a block each: 80,000 blocks each, in 20 pages under a
/// directory.
const PAIRS: u64 = 80_000;
/// D an edge every 10 ticks, a block each: 70,001 blocks in 18 pages under a directory.
const EDGES: i64 = 70_000;
const LENGTH: i64 = 800_000;

/// V and I, unsigned 32-bit codes, V's finest overview level 2^4 and I's 2^8, P their product,
/// and D a digital channel at the recording's 2^6.
fn recording() -> Vec<u8> {
    let timebase = Ratio::integer(1_000_000).unwrap();
    let analog = |name: &str, shift| {
        DeclaredChannel::new(
            name.into(),
            DeclaredKind::analog(
                "V".into(),
                Ratio::integer(10).unwrap(),
                AnalogCoding::Int(IntCoding::new(32, false)),
            ),
        )
        .with_source_name(name.to_lowercase())
        .with_overview_shift(Some(shift))
    };
    let d = Declaration::new(
        timebase,
        vec![
            analog("V", 4),
            analog("I", 8),
            DeclaredChannel::new("D".into(), DeclaredKind::digital(false))
                .with_source_name("d".into()),
        ],
        vec![SourceHeader::new(SourceFormat::Other("t".into()), timebase)],
    )
    .with_derived(vec![Derived::multiply("P", "W", "I", "V")])
    .with_overview_shift(6);
    let mut w = Writer::new(
        d,
        WriteOptions::default()
            .with_block_bytes(1)
            .with_promise_with_items(true)
            .with_level(1),
    )
    .unwrap();
    let mut file = w.take_output();
    w.run(V, 0, 0).unwrap();
    w.run(I, 0, 0).unwrap();
    for i in 0..PAIRS {
        // D's edge first where it shares the sample's tick: the encoder's order.
        if (i as i64) < EDGES {
            w.edge(D, 10 * i as i64).unwrap();
        }
        w.sample(V, 3300 + i % 17).unwrap();
        w.sample(I, 1_000_000 + (i * 7919) % 100_000).unwrap();
        if i % 1000 == 0 {
            file.extend(w.take_output());
        }
    }
    file.extend(w.take_output());
    file.extend(&w.finish(LENGTH, &[LENGTH], Finish::default()).unwrap().tail);
    file
}

/// Every page and directory page of the file, each its record's bytes, by channel: from the top
/// index down, read as the format crate reads them.
fn pages(file: &[u8]) -> Vec<(usize, Range<u64>)> {
    let footer = Footer::parse_file(file).unwrap();
    let mut out = Vec::new();
    let span = |e: &Entry| e.offset..e.offset + u64::from(e.length);
    for (o, ch) in footer.channels.iter().enumerate() {
        let tables = ch.blocks.iter().chain(ch.levels.iter().map(|l| &l.1));
        for table in tables {
            for depth in 0..table.levels.len() as u8 {
                for e in table.pages(depth, &mut from_memory(file)).unwrap() {
                    out.push((o, span(&e)));
                }
            }
            table
                .visit(&mut from_memory(file), |at, _| {
                    out.push((o, span(&at.entry)));
                    Ok::<_, DecodeError>(ControlFlow::Continue(()))
                })
                .unwrap();
        }
    }
    out.sort_by_key(|p| p.1.start);
    out.dedup();
    out
}

/// The pages `reads` touch, by channel.
fn touched(pages: &[(usize, Range<u64>)], reads: &[Range<u64>]) -> Vec<(usize, Range<u64>)> {
    pages
        .iter()
        .filter(|(_, p)| reads.iter().any(|r| r.start < p.end && p.start < r.end))
        .cloned()
        .collect()
}

#[test]
fn open_reads_the_trailer_and_the_footer_and_no_page() {
    let file = recording();
    let footer = Footer::parse_file(&file).unwrap();
    for c in [V, I, D] {
        let table = footer.channels[c].blocks.as_ref().unwrap();
        assert_eq!(table.levels.len(), 2, "channel {c} has a directory");
    }
    let all = pages(&file);
    assert!(all.len() > 30, "{} pages", all.len());
    let bytes = Counted::new(file.clone());
    let rec = Recording::open(bytes.clone(), Cache::new(64 << 20)).unwrap();
    let reads = bytes.take();
    let footer_at = footer.trailer.footer_offset;
    let tail = (file.len() as u64).saturating_sub(32 << 10);
    // The preamble's magic, then the last 32 KiB, which hold the footer here: the last pages
    // before it come with them, and no page before those is read.
    assert!(footer_at > tail, "the footer lies in the last 32 KiB");
    assert_eq!(reads, [0..8, tail..file.len() as u64]);
    let before: Vec<_> = all.iter().filter(|p| p.1.end <= tail).collect();
    assert!(before.len() > 20, "{} pages before the tail", before.len());
    // The extent and the channels come from the footer alone.
    assert_eq!(rec.extent(), Some(0..LENGTH));
    assert_eq!(rec.channels().len(), 4);
    assert_eq!(bytes.take(), []);
}

#[test]
fn ending_a_frame_visit_early_leaves_later_index_pages_unread() {
    let file = recording();
    let bytes = Counted::new(file);
    let rec = Recording::open(bytes.clone(), Cache::new(64 << 20)).unwrap();
    bytes.take();
    let mut frames = 0;
    rec.visit_frames(D, 0..LENGTH, |_| {
        frames += 1;
        if frames == 97 {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    })
    .unwrap();
    assert_eq!(frames, 97);
    assert_eq!(bytes.take().len(), 2, "only the directory and first leaf");
}

/// A reader that fetches hands in what a read lacked and asks it again. Each round names all the
/// read can reach: the directory that lists its pages, then every page its span needs, then every
/// block, however many there are.
#[test]
fn a_read_over_handed_bytes_names_all_it_lacks_at_once() {
    static NEVER: AtomicBool = AtomicBool::new(false);
    let file = recording();
    let whole = common::open(&file);
    let (from, to) = (15, 10 * EDGES - 15);
    // D's first block and its last are left out.
    let blocks = whole.block_ranges(D, from, to).unwrap();
    assert_eq!(blocks.len() as i64, EDGES - 2);
    let lens = |rounds: &[Vec<Range<u64>>]| rounds.iter().map(Vec::len).collect::<Vec<_>>();

    let (rec, held) = bare(&file);
    let (got, rounds) = handed(&file, &held, || rec.block_ranges(D, from, to));
    assert_eq!(got.unwrap(), blocks);
    assert_eq!(lens(&rounds), [1, 18], "a directory page, and D's 18 pages");

    let (rec, held) = bare(&file);
    let (got, rounds) = handed(&file, &held, || rec.edges(D, from, to, &NEVER));
    assert_eq!(got.unwrap(), whole.edges(D, from, to, &NEVER).unwrap());
    assert_eq!(lens(&rounds), [1, 18, blocks.len()]);

    // The pages and the blocks at both of a count's ends together: none between.
    let (rec, held) = bare(&file);
    let (got, rounds) = handed(&file, &held, || rec.edge_count(D, from, to, &NEVER));
    assert_eq!(got.unwrap() as i64, EDGES - 3);
    assert_eq!(lens(&rounds), [1, 2, 2]);

    // P's samples are I's times V's: both operands' at once, a directory page each, the 5 pages
    // of each that hold blocks 20,000 to 40,000, and those blocks.
    let span = 200_000..400_000;
    let (rec, held) = bare(&file);
    let (got, rounds) = handed(&file, &held, || rec.samples(P, span.clone(), &NEVER));
    let (first, Values::F64(values)) = got.unwrap() else {
        panic!("P's values are f64")
    };
    let product = |i: u64| ((1_000_000 + (i * 7919) % 100_000) * (3300 + i % 17)) as f64;
    let want: Vec<f64> = (20_000..40_000).map(product).collect();
    assert_eq!((first, values), (20_000, want));
    assert_eq!(lens(&rounds), [2, 12, 40_000]);

    // V's finest level, 2^4, over the whole recording: its pages, then all its overview blocks.
    // Its coarsest reads nothing.
    let level = |rec: &Recording, at_most| rec.overview(V, 0..LENGTH, at_most, &NEVER);
    let (rec, held) = bare(&file);
    let (got, rounds) = handed(&file, &held, || level(&rec, 16.0));
    assert_eq!(got.unwrap(), level(&whole, 16.0).unwrap());
    let rows = Footer::parse_file(&file).unwrap().channels[V].levels[0]
        .1
        .rows;
    assert_eq!(lens(&rounds), [1, rows as usize]);
    assert!(rows > 5, "{rows} rows");
    let (got, rounds) = handed(&file, &held, || level(&rec, f64::INFINITY));
    assert_eq!(got.unwrap(), level(&whole, f64::INFINITY).unwrap());
    assert_eq!(lens(&rounds), [0; 0]);
}

fn query(window: Range<i64>, columns: u32) -> Query {
    let mut query = Query::new(window.clone(), columns);
    query.statistics = vec![window.clone()];
    query.channels = vec![V, I, P, D];
    query.flags = vec![(V, D)];
    query.strip = Some((P, 64));
    query
}

#[test]
fn a_query_reads_the_pages_of_the_span_it_covers() {
    let file = recording();
    let all = pages(&file);
    let bytes = Counted::new(file.clone());
    let rec = Recording::open(bytes.clone(), Cache::new(64 << 20)).unwrap();
    bytes.take();
    let cancel = AtomicBool::new(false);
    // 2,000 ticks in 100 columns, 20 a column, inside page 3 of each channel's blocks (blocks of
    // 10 ticks, 4,096 a page): I, P and D from their samples and edges, V from its 2^4 level
    // and, for the statistics, its samples.
    let at = 3 * 40_960 + 10_000;
    rec.query(&query(at..at + 2000, 100), &cancel).unwrap();
    let read = touched(&all, &bytes.take());
    let footer = Footer::parse_file(&file).unwrap();
    let page = |c: usize, j: usize| {
        let table = footer.channels[c].blocks.as_ref().unwrap();
        let mut found = None;
        let mut k = 0;
        table
            .visit(&mut from_memory(&file), |at, _| {
                if k == j {
                    found = Some(at.entry.offset..at.entry.offset + u64::from(at.entry.length));
                }
                k += 1;
                Ok::<_, DecodeError>(ControlFlow::Continue(()))
            })
            .unwrap();
        (c, found.unwrap())
    };
    let directory = |c: usize| {
        let e = footer.channels[c].blocks.as_ref().unwrap().levels[1][0];
        (c, e.offset..e.offset + u64::from(e.length))
    };
    // The window and a width either side, 130,880 to 136,880: blocks 13,088 to 13,688 of each,
    // on page 3 (from block 12,288), each through its channel's directory. No other page of
    // blocks.
    let block_pages: Vec<_> = (0..20)
        .map(|j| page(V, j))
        .chain((0..20).map(|j| page(I, j)))
        .chain((0..18).map(|j| page(D, j)))
        .collect();
    let mut read_block_pages: Vec<_> = read
        .iter()
        .filter(|p| block_pages.contains(p))
        .cloned()
        .collect();
    read_block_pages.sort_by_key(|p| p.1.start);
    let mut want = vec![page(V, 3), page(I, 3), page(D, 3)];
    want.sort_by_key(|p| p.1.start);
    assert_eq!(read_block_pages, want);
    for c in [V, I, D] {
        assert!(read.contains(&directory(c)), "channel {c}: {read:?}");
    }
    // Again: the pages are kept.
    rec.query(&query(at + 100..at + 2100, 100), &cancel)
        .unwrap();
    assert_eq!(touched(&all, &bytes.take()), []);
}

#[test]
fn a_query_decodes_each_block_once_whatever_the_cache_keeps() {
    let file = recording();
    let footer = Footer::parse_file(&file).unwrap();
    let frames: Vec<Range<u64>> = {
        let mut f = footer.clone();
        f.load_lists(from_memory(&file)).unwrap();
        (0..3)
            .flat_map(|c| f.block_refs(c, from_memory(&file)).unwrap())
            .map(|b| b.row.offset..b.row.offset + u64::from(b.row.length))
            .collect()
    };
    let bytes = Counted::new(file.clone());
    // A cache that keeps nothing: each part of the query that takes a block would decode it
    // again.
    let rec = Recording::open(bytes.clone(), Cache::new(0)).unwrap();
    let cancel = AtomicBool::new(false);
    let at = 300_000;
    rec.query(&query(at..at + 2000, 100), &cancel).unwrap();
    let reads = bytes.take();
    let mut blocks: Vec<&Range<u64>> = reads.iter().filter(|r| frames.contains(r)).collect();
    let n = blocks.len();
    assert!(n > 50, "{n} block reads");
    blocks.sort_by_key(|r| r.start);
    blocks.dedup();
    assert_eq!(blocks.len(), n, "every block read once");
}

/// Each frame of the file, block or overview block, as (what, channel, level): level None for a
/// block's.
fn frames(file: &[u8]) -> Vec<(Range<u64>, usize, Option<u8>)> {
    let mut footer = Footer::parse_file(file).unwrap();
    footer.load_lists(from_memory(file)).unwrap();
    let mut out = Vec::new();
    for c in 0..3 {
        for b in footer.block_refs(c, from_memory(file)).unwrap() {
            out.push((
                b.row.offset..b.row.offset + u64::from(b.row.length),
                c,
                None,
            ));
        }
    }
    for o in 0..footer.channels.len() {
        for (li, (level, _)) in footer.channels[o].levels.iter().enumerate() {
            for r in footer.level_refs(o, li, from_memory(file)).unwrap() {
                let span = r.row.offset..r.row.offset + u64::from(r.row.length);
                out.push((span, o, Some(level.shift)));
            }
        }
    }
    out
}

/// FORMAT.md, "Reading": each channel takes the coarsest of its own levels no wider than a
/// column, or its items below its finest; a derived channel its own ladder, from the coarser of
/// its operands' finest. V's levels are 2^4 and 2^8 in blocks, I's 2^8, P's its own 2^8, D's 2^6.
#[test]
fn each_channel_takes_its_own_level_for_a_column() {
    let file = recording();
    let frames = frames(&file);
    let bytes = Counted::new(file.clone());
    let cancel = AtomicBool::new(false);
    // What one channel's query of 100 columns of `per` ticks from tick 300,000 reads, the file
    // opened afresh: the channels whose blocks, and the (channel, shift) of the overview blocks.
    let read = |c: usize, per: i64| {
        let rec = Recording::open(bytes.clone(), Cache::new(64 << 20)).unwrap();
        bytes.take();
        let window = 300_000..300_000 + 100 * per;
        let q = {
            let mut query = Query::new(window, 100);
            query.channels = vec![c];
            query
        };
        rec.query(&q, &cancel).unwrap();
        let reads = bytes.take();
        let mut blocks: Vec<usize> = Vec::new();
        let mut levels: Vec<(usize, u8)> = Vec::new();
        for (span, o, level) in &frames {
            if reads.contains(span) {
                match level {
                    None => blocks.push(*o),
                    Some(s) => levels.push((*o, *s)),
                }
            }
        }
        blocks.dedup();
        levels.dedup();
        (blocks, levels)
    };
    // 32 ticks a column: V from its 2^4, I, P and D from their items, P's from V's and I's.
    assert_eq!(read(V, 32), (vec![], vec![(V, 4)]));
    assert_eq!(read(I, 32), (vec![I], vec![]));
    assert_eq!(read(P, 32), (vec![V, I], vec![]));
    assert_eq!(read(D, 32), (vec![D], vec![]));
    // 512: each from its 2^8, D its 2^6; P from its own overview, no block read.
    assert_eq!(read(V, 512), (vec![], vec![(V, 8)]));
    assert_eq!(read(I, 512), (vec![], vec![(I, 8)]));
    assert_eq!(read(P, 512), (vec![], vec![(P, 8)]));
    assert_eq!(read(D, 512), (vec![], vec![(D, 6)]));
}

/// A first draw: the sketch of the whole extent, every channel and the strip, reads nothing past
/// what `open` read, the last 32 KiB here; each analog column's range holds what the exact
/// answer's does, and each digital column the exact one's level or busy where it changes.
#[test]
fn a_first_draw_reads_nothing_past_the_footer_and_holds_the_exact_picture() {
    use escapement_tickwave_view::Drawn;
    use escapement_tickwave_view::columns::State;
    let file = recording();
    let bytes = Counted::new(file.clone());
    let rec = Recording::open(bytes.clone(), Cache::new(64 << 20)).unwrap();
    let opened: u64 = bytes.take().iter().map(|r| r.end - r.start).sum();
    assert!(opened <= 256 << 10, "{opened} bytes");
    let cancel = AtomicBool::new(false);
    let extent = rec.extent().unwrap();
    let q = {
        let mut query = query(extent, 1920);
        query.strip = Some((V, 1920));
        query
    };
    let sketch = rec.sketch(&q, &cancel).unwrap();
    assert_eq!(bytes.take(), []);
    assert!(sketch.statistics.is_empty());
    let exact = rec.query(&q, &cancel).unwrap();
    assert_eq!((&sketch.window, &sketch.grid), (&exact.window, &exact.grid));
    let mut drawn = 0;
    for (i, (s, e)) in sketch.channels.iter().zip(&exact.channels).enumerate() {
        match (s, e) {
            (Drawn::Analog { columns: s, .. }, Drawn::Analog { columns: e, .. }) => {
                for k in 0..e.min.len() {
                    if e.min[k] <= e.max[k] {
                        assert!(
                            s.min[k] <= e.min[k] && s.max[k] >= e.max[k],
                            "{i}, column {k}"
                        );
                        drawn += 1;
                    }
                }
            }
            (Drawn::Digital { columns: s, .. }, Drawn::Digital { columns: e, .. }) => {
                for k in 0..e.state.len() {
                    if e.state[k] != State::None {
                        assert!(
                            s.state[k] == e.state[k] || s.state[k] == State::Busy,
                            "{i}, {k}"
                        );
                        drawn += 1;
                    }
                }
            }
            _ => panic!("channel {i}: different kinds"),
        }
    }
    assert!(drawn > 4 * 1900, "{drawn} columns drawn");
}

/// V's samples from 100 to 190, every 10 ticks, and marks at 3 and 400, finished at 500 with
/// `bundle`. Files given to bundle stand for the marks: a writer that took annotations bundles
/// its own.
fn marked(bundle: escapement_tickwave_format::writer::Bundle) -> Vec<u8> {
    use escapement_tickwave_format::writer::Bundle;
    let takes = matches!(bundle, Bundle::Generated { .. });
    let timebase = Ratio::integer(1000).unwrap();
    let d = Declaration::new(
        timebase,
        vec![
            DeclaredChannel::new(
                "V".into(),
                DeclaredKind::analog("V".into(), Ratio::integer(10).unwrap(), AnalogCoding::F32),
            )
            .with_source_name("v".into()),
        ],
        vec![SourceHeader::new(
            SourceFormat::Other("test".into()),
            timebase,
        )],
    )
    .with_overview_shift(4);
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    let mark = |w: &mut Writer, t: i64| {
        let serde_json::Value::Object(m) = serde_json::json!({"id": format!("m/{t}"), "start": t})
        else {
            unreachable!()
        };
        if takes {
            w.annotation("verge", m).unwrap();
        }
    };
    mark(&mut w, 3);
    w.run(0, 100, 0).unwrap();
    for i in 0..10 {
        w.sample(0, i as f32).unwrap();
    }
    mark(&mut w, 400);
    let mut file = w.take_output();
    let finish = Finish::default().with_bundle(Some(bundle));
    file.extend(w.finish(500, &[], finish).unwrap().tail);
    file
}

fn markers_query() -> Query {
    let mut query = Query::new(0..500, 50);
    query.channels = vec![0];
    query.markers = {
        let mut markers = MarkerQuery::default();
        markers.limit = 10;
        markers
    };
    query
}

/// A bundled sidecar whose lines break a rule: the view leaves those out and names them, and shows
/// the rest (FORMAT.md, "Annotations"), where it once refused every marker. So does the second of
/// an id its generator gave already, the first kept.
#[test]
fn a_bundled_line_that_breaks_a_rule_is_left_out_and_named_and_the_rest_are_markers() {
    use escapement_tickwave_format::writer::{Bundle, generator_file};
    let plain = marked(Bundle::Files(BTreeMap::new()));
    let footer = Footer::parse_file(&plain).unwrap();
    let id = footer.header.content_id;
    let lines = [
        r#"{"id":"m/3","start":3}"#,
        r#"{"colour":"red","id":"m/5","start":5}"#,
        r#"{"id":"m/3","start":7}"#,
        r#"{"channels":["X"],"id":"m/9","start":9}"#,
    ];
    let files = BTreeMap::from([
        (
            "rec.annotations.toml".to_owned(),
            format!(
                "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\ninclude = \
                 [\"rec.verge.jsonl\"]\n"
            ),
        ),
        (
            "rec.verge.jsonl".to_owned(),
            generator_file("verge", None, id, &lines.map(String::from)),
        ),
    ]);
    let file = escapement_tickwave_format::bundle::bundle(&plain, &footer, files, 3).unwrap();
    let rec = Recording::open(Arc::new(file), Cache::new(1 << 20)).unwrap();
    rec.load_markers().unwrap();
    assert_eq!(rec.marker_count(), 1);
    let left = rec.markers_left_out();
    assert_eq!(left.len(), 3, "{left:?}");
    assert_eq!(left[0], "verge/m/3: an id its generator has given already");
    assert!(left[1].contains("unknown field `colour`"), "{left:?}");
    assert!(left[2].contains("no channel \"X\""), "{left:?}");
}

/// A 1.1 sidecar's aliases of decoded items are no markers until a decode resolves them:
/// `decoded_aliases` gives each with its place in sidecar order, bundled or given apart.
#[test]
fn a_sidecars_aliases_of_decoded_items_wait_for_a_decode_in_sidecar_order() {
    use escapement_tickwave_format::writer::Bundle;
    let plain = marked(Bundle::Files(BTreeMap::new()));
    let footer = Footer::parse_file(&plain).unwrap();
    let id = footer.header.content_id;
    let mark = |id: &str, start: i64| format!("\n[[annotation]]\nid = \"{id}\"\nstart = {start}\n");
    let hand = format!(
        "format = \"tickwave-annotations/1.1\"\nrecording_id = \"{id}\"\n\n[[decode]]\nid = \
         \"edges\"\ndecoder = \"clock\"\nversion = 1\ninputs = {{ clock = \"V\" }}\n{}\n\
         [[annotation]]\nid = \"cited\"\nref = \"edges/period/120\"\nlabel = \"a period\"\n{}",
        mark("first", 10),
        mark("last", 20)
    );
    let files = BTreeMap::from([("rec.annotations.toml".to_owned(), hand.clone())]);
    let file = escapement_tickwave_format::bundle::bundle(&plain, &footer, files, 3).unwrap();
    let rec = Recording::open(Arc::new(file), Cache::new(1 << 20)).unwrap();
    let aliases = rec.decoded_aliases().unwrap();
    let cited: Vec<(usize, &str, Option<&str>)> = (aliases.iter())
        .map(|(at, a)| (*at, a.citation.as_str(), a.label.as_deref()))
        .collect();
    assert_eq!(cited, [(1, "edges/period/120", Some("a period"))]);
    assert_eq!(rec.marker_count(), 2, "the two hand-written marks");
    let apart = Recording::open(Arc::new(plain), Cache::new(1 << 20)).unwrap();
    let apart = apart.with_sidecar(&hand, &[]).unwrap();
    assert_eq!(apart.decoded_aliases().unwrap(), aliases);
}

/// A recording is annotated where its sidecar holds a note, or an alias a decode may resolve, and
/// not for a bundle with nothing in it, which a recorder writes before it has any. Generated notes
/// are known from the footer.
#[test]
fn a_recording_is_annotated_where_its_bundle_holds_something_to_show() {
    use escapement_tickwave_format::writer::Bundle;
    let plain = marked(Bundle::Files(BTreeMap::new()));
    let footer = Footer::parse_file(&plain).unwrap();
    let id = footer.header.content_id;
    let opened = |bytes| Recording::open(bytes, Cache::new(1 << 20)).unwrap();
    let with = |body: &str| {
        let hand =
            format!("format = \"tickwave-annotations/1.1\"\nrecording_id = \"{id}\"\n{body}");
        let files = BTreeMap::from([("rec.annotations.toml".to_owned(), hand)]);
        let file = escapement_tickwave_format::bundle::bundle(&plain, &footer, files, 3).unwrap();
        let rec = opened(Arc::new(file));
        assert!(rec.has_markers());
        rec.annotated()
    };
    assert!(!with(""));
    assert!(!with("\n[view]\nchannels = [\"V\"]\n"));
    assert!(with("\n[[annotation]]\nid = \"one\"\nstart = 10\n"));
    assert!(with(
        "\n[[decode]]\nid = \"edges\"\ndecoder = \"clock\"\nversion = 1\ninputs = { clock = \"V\" }\n\n\
         [[annotation]]\nid = \"cited\"\nref = \"edges/period/120\"\n"
    ));
    let generated = Counted::new(marked(Bundle::generated("rec".into())));
    let rec = opened(generated.clone());
    generated.take();
    assert!(rec.annotated());
    assert_eq!(generated.take(), []);
    // One that doesn't resolve may hold notes, lost.
    let files = BTreeMap::from([("rec.verge.jsonl".to_owned(), "{}\n".to_owned())]);
    assert!(opened(Arc::new(marked(Bundle::Files(files)))).annotated());
}

/// The bundle is read once markers are asked for, not by `open` or a sketch; whether there are
/// any is known from the footer.
#[test]
fn a_finished_files_markers_are_read_when_first_asked_for() {
    use escapement_tickwave_format::writer::Bundle;
    let file = marked(Bundle::generated("rec".into()));
    let (at, _) = Footer::parse_file(&file).unwrap().bundle.unwrap();
    let bytes = Counted::new(file.clone());
    let read_bundle = |reads: &[Range<u64>]| reads.iter().filter(|r| r.start == at).count();
    let rec = Recording::open(bytes.clone(), Cache::new(1 << 20)).unwrap();
    let cancel = AtomicBool::new(false);
    assert!(rec.has_markers());
    let sketch = rec.sketch(&markers_query(), &cancel).unwrap();
    assert_eq!(sketch.extent, Some(100..200), "the data's");
    assert_eq!(read_bundle(&bytes.take()), 0);
    let a = rec.query(&markers_query(), &cancel).unwrap();
    assert_eq!(read_bundle(&bytes.take()), 1);
    assert_eq!(a.markers.window.total, 2);
    assert_eq!(a.extent, Some(3..401), "widened by the marks");
    assert_eq!(rec.marker_count(), 2);
    rec.query(&markers_query(), &cancel).unwrap();
    assert_eq!(read_bundle(&bytes.take()), 0);
}

/// A bundle that doesn't resolve leaves the recording open: the queries that ask for markers say
/// why, and the rest answer.
#[test]
fn a_bundle_that_does_not_resolve_fails_only_the_queries_that_ask_for_markers() {
    use escapement_tickwave_format::writer::Bundle;
    let files = BTreeMap::from([("rec.verge.jsonl".to_owned(), "{}\n".to_owned())]);
    let rec = Recording::open(Arc::new(marked(Bundle::Files(files))), Cache::new(1 << 20)).unwrap();
    let cancel = AtomicBool::new(false);
    let err = rec
        .query(&markers_query(), &cancel)
        .unwrap_err()
        .to_string();
    assert_eq!(
        err,
        "the annotations: the bundled sidecar holds 0 TOML files, not one"
    );
    let q = {
        let mut query = markers_query();
        query.markers = MarkerQuery::default();
        query
    };
    assert!(rec.query(&q, &cancel).is_ok());
    assert_eq!(rec.marker_count(), 0);
    assert_eq!(rec.extent(), Some(100..200));
}

/// Reads `bytes`, counting the reads at `slow` and taking 20 ms over each, so that threads asking
/// at once all meet the read in flight.
struct Slow {
    bytes: Vec<u8>,
    slow: u64,
    reads: std::sync::atomic::AtomicUsize,
}

impl Bytes for Slow {
    fn size(&self) -> std::io::Result<u64> {
        Ok(self.bytes.len() as u64)
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        if offset == self.slow {
            self.reads
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let at = offset as usize;
        buf.copy_from_slice(&self.bytes[at..at + buf.len()]);
        Ok(())
    }
}

/// `load_markers` and `try_markers` say why a bundle doesn't resolve on every call, and the
/// markers' other readers give none; `has_markers` says there are markers, lost. Threads that ask
/// at once read the bundle once.
#[test]
fn load_markers_says_why_on_every_call_and_threads_read_the_bundle_once() {
    use escapement_tickwave_format::writer::Bundle;
    let files = BTreeMap::from([("rec.verge.jsonl".to_owned(), "{}\n".to_owned())]);
    let rec = Recording::open(Arc::new(marked(Bundle::Files(files))), Cache::new(1 << 20)).unwrap();
    // Each call says the prefix once, whether it reads the bundle or the cache.
    let says = "the annotations: the bundled sidecar holds 0 TOML files, not one";
    for call in 0..2 {
        let err = rec
            .try_markers(0..i64::MAX, None, 10)
            .unwrap_err()
            .to_string();
        assert_eq!(err, says, "call {call}");
        let err = rec.load_markers().unwrap_err().to_string();
        assert_eq!(err, says, "call {call}");
    }
    assert!(rec.markers(0..i64::MAX, None, 10).entries.is_empty());
    assert_eq!(rec.markers_span(), None);
    assert!(rec.has_markers());
    assert_eq!(rec.marker_count(), 0);
    // A cause of another kind, the bundle record's check broken, says the prefix once too.
    let mut file = marked(Bundle::generated("rec".into()));
    let (at, len) = Footer::parse_file(&file).unwrap().bundle.unwrap();
    file[(at + u64::from(len)) as usize - 1] ^= 1;
    let rec = Recording::open(Arc::new(file), Cache::new(1 << 20)).unwrap();
    let says = "the annotations: the annotation bundle record is not whole";
    for call in 0..2 {
        let err = rec
            .try_markers(0..i64::MAX, None, 10)
            .unwrap_err()
            .to_string();
        assert_eq!(err, says, "call {call}");
        let err = rec.load_markers().unwrap_err().to_string();
        assert_eq!(err, says, "call {call}");
    }
    let file = marked(Bundle::generated("rec".into()));
    let (at, _) = Footer::parse_file(&file).unwrap().bundle.unwrap();
    let bytes = Arc::new(Slow {
        bytes: file,
        slow: at,
        reads: Default::default(),
    });
    let rec = Recording::open(bytes.clone(), Cache::new(1 << 20)).unwrap();
    let start = std::sync::Barrier::new(8);
    std::thread::scope(|s| {
        for k in 0..8 {
            let (rec, start) = (&rec, &start);
            s.spawn(move || {
                start.wait();
                match k % 2 {
                    0 => rec.load_markers().unwrap(),
                    _ => assert_eq!(rec.marker_count(), 2),
                }
            });
        }
    });
    assert_eq!(bytes.reads.load(std::sync::atomic::Ordering::Relaxed), 1);
}

/// Reads `bytes`, each read at `down` failing while `fails`.
struct Down {
    bytes: Vec<u8>,
    down: u64,
    fails: std::sync::atomic::AtomicBool,
}

impl Bytes for Down {
    fn size(&self) -> std::io::Result<u64> {
        Ok(self.bytes.len() as u64)
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        if offset == self.down && self.fails.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(std::io::Error::other("HTTP 503"));
        }
        let at = offset as usize;
        buf.copy_from_slice(&self.bytes[at..at + buf.len()]);
        Ok(())
    }
}

/// A read of the bundle that fails says so as a failed read, not as a sidecar that doesn't read,
/// and the next call makes it again: the markers', and what the sidecar declares, of a recording
/// read moved too.
#[test]
fn a_bundle_whose_read_failed_is_read_again() {
    use escapement_tickwave_format::writer::Bundle;
    let file = marked(Bundle::generated("rec".into()));
    let (down, _) = Footer::parse_file(&file).unwrap().bundle.unwrap();
    let bytes = Arc::new(Down {
        bytes: file,
        down,
        fails: true.into(),
    });
    let rec = Recording::open(bytes.clone(), Cache::new(1 << 20)).unwrap();
    let moved = rec
        .shaped(&[ChannelShape {
            channel: 0,
            by: 1,
            keep: None,
        }])
        .unwrap();
    type Call = fn(&Recording) -> Result<(), Error>;
    let calls: [(&str, Call); 5] = [
        ("load_markers", |r| r.load_markers()),
        ("decoded_aliases", |r| r.decoded_aliases().map(drop)),
        ("try_markers", |r| {
            r.try_markers(0..i64::MAX, None, 10).map(drop)
        }),
        ("generators", |r| r.generators().map(drop)),
        ("persistences", |r| r.persistences().map(drop)),
    ];
    for rec in [&rec, &moved] {
        for (name, call) in calls {
            let why = call(rec).unwrap_err();
            assert!(matches!(why, Error::Io(_)), "{name}: {why:?}");
        }
    }
    bytes
        .fails
        .store(false, std::sync::atomic::Ordering::Relaxed);
    for rec in [&rec, &moved] {
        for (name, call) in calls {
            call(rec).unwrap_or_else(|why| panic!("{name}: {why}"));
        }
        assert_eq!(rec.marker_count(), 2);
    }
}
