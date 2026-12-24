//! A recording's persistence views (ANNOTATIONS.md, "Persistence"), as its sidecar declares them:
//! from its bundle, before any part is read, or from a host's sidecar in its place; their channels
//! by index, a derived one among them; their anchors, each once; and the rows a view lays a table
//! out in.

use std::collections::BTreeMap;
use std::sync::Arc;

use escapement_tickwave_format::annotations::{self, Included, OverlayScale};
use escapement_tickwave_format::decode::{DecodeError, Footer};
use escapement_tickwave_format::header::{
    AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, Derived, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Bundle, Finish, WriteOptions, Writer, generator_head};
use escapement_tickwave_view::persistence::{self, Anchor, Edge, Persistence, Row, SpanOf};
use escapement_tickwave_view::{Cache, Recording};

mod common;

use common::Counted;

const LENGTH: i64 = 1000;

fn channel(name: &str, kind: DeclaredKind) -> DeclaredChannel {
    DeclaredChannel::new(name.into(), kind).with_source_name(name.to_lowercase())
}

/// D and C digital; V1 and V2 in volts and I in amps, analog; and P = I × V1, derived, last: 0
/// to 5 in that order. 1 ms a tick, 1 s long.
fn declaration() -> Declaration {
    let timebase = Ratio::integer(1000).unwrap();
    let analog = |unit: &str| {
        DeclaredKind::analog(unit.into(), Ratio::integer(100).unwrap(), AnalogCoding::F32)
    };
    Declaration::new(
        timebase,
        vec![
            channel("D", DeclaredKind::digital(false)),
            channel("C", DeclaredKind::digital(false)),
            channel("V1", analog("V")),
            channel("V2", analog("V")),
            channel("I", analog("A")),
        ],
        vec![SourceHeader::new(
            SourceFormat::Other("test".into()),
            timebase,
        )],
    )
    .with_derived(vec![Derived::multiply("P", "W", "I", "V1")])
}

/// Three tables and a fourth that breaks a rule, left out: an edge's anchor with a span, a paint
/// filter and traces under two anchors; a kind's anchor over an annotation's span on the derived
/// channel; and a decoded item's anchor. And a generator's file, whose lines go in parts.
fn hand(id: impl std::fmt::Display, minor: &str) -> String {
    format!(
        "format = \"tickwave-annotations/1{minor}\"\nrecording_id = \"{id}\"\n\
         include = [\"rec.dec.jsonl\"]\n\n\
         [[role]]\nname = \"probe\"\n\n\
         [[decode]]\nid = \"wire\"\ndecoder = \"swd\"\nversion = 1\n\
         inputs = {{ SWCLK = \"D\", SWDIO = \"C\" }}\n\n\
         [[annotation]]\nid = \"first\"\nstart = 100\nend = 200\nchannels = [\"D\"]\n\n\
         [[persistence]]\nid = \"eye\"\nlabel = \"The eye\"\nanchor = \"D:rise\"\n\
         around = \"-2ms..8ms\"\nspan = \"100ms..900ms\"\npaint = {{ channel = \"C\", role = \"probe\" }}\n\
         scale = \"shared\"\ntraces = [{{ channel = \"V2\", series = \"verge\" }}, \
         {{ channel = \"C\", anchor = \"D:fall\" }}, {{ channel = \"V1\", dash = [2, 1] }}, \
         {{ channel = \"C\" }}, {{ channel = \"D\", anchor = \"D:rise\" }}]\n\n\
         [[persistence]]\nid = \"writes\"\nanchor = \"#write\"\naround = \"0s..10ms\"\n\
         span = \"@first\"\nscale = \"own\"\ntraces = [{{ channel = \"P\" }}, {{ channel = \"I\" }}]\n\n\
         [[persistence]]\nid = \"broken\"\nanchor = \"V1:rise\"\naround = \"-1ms..1ms\"\n\
         traces = [{{ channel = \"D\" }}]\n\n\
         [[persistence]]\nid = \"transfers\"\nanchor = \"wire/transfer\"\naround = \"-1ms..4ms\"\n\
         traces = [{{ channel = \"C\" }}]\n"
    )
}

fn generated(id: impl std::fmt::Display) -> String {
    let mut jsonl = generator_head("dec", None, id.to_string().parse().unwrap(), &[]) + "\n";
    for i in 0..200 {
        jsonl.push_str(&format!(
            "{{\"id\":\"x/{i}\",\"start\":{i},\"text\":\"{}\"}}\n",
            "x".repeat(400)
        ));
    }
    jsonl
}

/// The recording, its sidecar of format 1`minor` bundled.
fn written(minor: &str) -> Vec<u8> {
    let write = |files: Option<BTreeMap<String, String>>| {
        let mut w = Writer::new(declaration(), WriteOptions::default()).unwrap();
        w.edge(0, 10).unwrap();
        w.edge(1, 20).unwrap();
        for c in 2..5 {
            w.run(c, 0, 0).unwrap();
            for k in 0..10 {
                w.sample(c, k as f32).unwrap();
            }
        }
        let finish = Finish::default().with_bundle(files.map(Bundle::Files));
        let mut file = w.take_output();
        file.extend(w.finish(LENGTH, &[LENGTH, LENGTH], finish).unwrap().tail);
        file
    };
    let id = Footer::parse_file(&write(None)).unwrap().header.content_id;
    write(Some(BTreeMap::from([
        ("rec.annotations.toml".into(), hand(id, minor)),
        ("rec.dec.jsonl".into(), generated(id)),
    ])))
}

/// Each trace as (channel, its anchor's place, series, dash).
type TraceSeen = (usize, usize, Option<String>, Option<Vec<f64>>);

fn traces(p: &Persistence) -> Vec<TraceSeen> {
    (p.traces().iter())
        .map(|t| {
            (
                t.channel(),
                t.anchor(),
                t.series().map(str::to_owned),
                t.dash().map(<[f64]>::to_vec),
            )
        })
        .collect()
}

#[test]
fn the_tables_read_from_the_bundle_by_channel_index_before_any_part() {
    let file = written(".3");
    let bytes = Counted::new(file.clone());
    let rec = Recording::open(bytes.clone(), Cache::new(1 << 24)).unwrap();
    let parts = Footer::parse_file(&file)
        .unwrap()
        .part_rows(|at, len| Ok::<_, DecodeError>(file[at as usize..][..len as usize].to_vec()))
        .unwrap();
    assert!(!parts.is_empty());
    bytes.reads.lock().unwrap().clear();
    let got = rec.persistences().unwrap();
    let ids: Vec<&str> = got.iter().map(Persistence::id).collect();
    assert_eq!(ids, ["eye", "writes", "transfers"]);
    let read = bytes.reads.lock().unwrap().clone();
    assert!(
        !parts
            .iter()
            .any(|p| read.iter().any(|r| r.start == p.offset)),
        "a part read for the tables"
    );

    let eye = &got[0];
    assert_eq!(eye.label(), Some("The eye"));
    assert_eq!(
        (eye.around(), eye.scale()),
        (-2..8, Some(OverlayScale::Shared))
    );
    assert!(matches!(
        eye.span(),
        Some(SpanOf::Ticks {
            start: 100,
            end: 900,
            ..
        })
    ));
    // C is 1.
    assert_eq!(eye.paint(), Some((1, "probe")));
    // The table's anchor, then the one trace's own that differs from it; a trace after it with
    // none of its own, and the one that gives the table's own again, are under the first.
    assert_eq!(
        eye.anchors(),
        [
            Anchor::Edge {
                channel: 0,
                edge: Edge::Rise
            },
            Anchor::Edge {
                channel: 0,
                edge: Edge::Fall
            }
        ]
    );
    assert_eq!(
        traces(eye),
        [
            (3, 0, Some("verge".into()), None),
            (1, 1, None, None),
            (2, 0, None, Some(vec![2.0, 1.0])),
            (1, 0, None, None),
            (0, 0, None, None),
        ]
    );

    // P, derived, comes after the five stored channels.
    let writes = &got[1];
    assert_eq!(rec.channel("P"), Some(5));
    assert_eq!(writes.anchors(), [Anchor::Kind("write".into())]);
    assert_eq!(traces(writes), [(5, 0, None, None), (4, 0, None, None)]);
    assert!(matches!(writes.span(), Some(SpanOf::Annotation { id, .. }) if id == "first"));
    assert_eq!(
        (writes.label(), writes.paint(), writes.scale()),
        (None, None, Some(OverlayScale::Own))
    );

    let transfers = &got[2];
    assert_eq!(
        transfers.anchors(),
        [Anchor::Decoded {
            analysis: "wire".into(),
            kind: "transfer".into()
        }]
    );
    assert_eq!((transfers.span(), transfers.scale()), (None, None));
}

/// Each digital trace takes a row of its own in the table's order, and every other trace one row
/// at the place of the first of them.
#[test]
fn a_tables_rows_are_its_digital_traces_and_one_row_of_the_rest() {
    let rec = common::open(&written(".3"));
    let got = rec.persistences().unwrap();
    let digital = |c: usize| c < 2;
    // V2, C, V1, C, D: the analog row first, at V2's place, V1 joining it past C's row.
    assert_eq!(
        persistence::rows(&got[0], digital, |_| false),
        [
            Row::Analog { traces: vec![0, 2] },
            Row::Digital { trace: 1 },
            Row::Digital { trace: 3 },
            Row::Digital { trace: 4 },
        ]
    );
    assert_eq!(
        persistence::rows(&got[2], digital, |_| false),
        [Row::Digital { trace: 0 }]
    );
    // D, V1, C, I: the analog row at V1's place, I joining it after C's row.
    let id = Footer::parse_file(&written(".3"))
        .unwrap()
        .header
        .content_id;
    let own = format!(
        "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n\
         [[persistence]]\nid = \"mixed\"\nanchor = \"D:edge\"\naround = \"-1ms..1ms\"\nscale = \"own\"\n\
         traces = [{{ channel = \"D\" }}, {{ channel = \"V1\" }}, {{ channel = \"C\" }}, {{ channel = \"I\" }}]\n"
    );
    let rec = common::open(&written(".3"))
        .with_sidecar(&own, &[] as &[Included<'_>])
        .unwrap();
    let mixed = rec.persistences().unwrap();
    assert_eq!(
        persistence::rows(&mixed[0], digital, |_| false),
        [
            Row::Digital { trace: 0 },
            Row::Analog { traces: vec![1, 3] },
            Row::Digital { trace: 2 },
        ]
    );
}

#[test]
fn a_hosts_sidecar_gives_its_tables_in_place_of_the_bundles() {
    let file = written(".3");
    let id = Footer::parse_file(&file).unwrap().header.content_id;
    let own = format!(
        "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n\
         [[persistence]]\nid = \"own\"\nanchor = \"C:fall\"\naround = \"-1ms..1ms\"\n\
         traces = [{{ channel = \"V1\" }}]\n"
    );
    let rec = common::open(&file)
        .with_sidecar(&own, &[] as &[Included<'_>])
        .unwrap();
    let got = rec.persistences().unwrap();
    assert_eq!(got.iter().map(Persistence::id).collect::<Vec<_>>(), ["own"]);
    assert_eq!(
        got[0].anchors(),
        [Anchor::Edge {
            channel: 1,
            edge: Edge::Fall
        }]
    );
    assert_eq!(traces(&got[0]), [(2, 0, None, None)]);
    // A host's sidecar with none takes the bundle's away.
    let none = format!("format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n");
    let rec = common::open(&file)
        .with_sidecar(&none, &[] as &[Included<'_>])
        .unwrap();
    assert_eq!(rec.persistences().unwrap(), []);
    // One that breaks a rule is left out and named, as a bundle's is.
    let broken = own.replace("C:fall", "V1:fall");
    let rec = common::open(&file)
        .with_sidecar(&broken, &[] as &[Included<'_>])
        .unwrap();
    assert_eq!(rec.persistences().unwrap(), []);
    let named = rec.markers_left_out();
    assert!(
        named.len() == 1
            && named[0].contains("persistence 1 (\"own\"): anchor \"V1:fall\": \"V1\" is analog"),
        "{named:?}"
    );
}

#[test]
fn a_sidecar_of_minor_version_2_holds_none() {
    let rec = common::open(&written(".2"));
    assert_eq!(rec.persistences().unwrap(), []);
}

/// A host that reads its sidecar apart gives its tables alone (`with_persistences`), in place of
/// the bundle's. Of `with_sidecar` and `with_persistences`, the one called last gives the tables,
/// whatever the order. A table naming a channel this recording lacks is left out, and a recording
/// still being written takes neither.
#[test]
fn tables_given_alone_replace_those_declared_before_and_the_last_given_win() {
    let file = written(".3");
    let header = Footer::parse_file(&file).unwrap().header;
    let id = header.content_id;
    let text = |body: &str| {
        format!("format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n{body}")
    };
    let given = text(
        "[[persistence]]\nid = \"given\"\nanchor = \"C:rise\"\naround = \"-1ms..1ms\"\n\
         traces = [{ channel = \"D\" }]\n",
    );
    let (given, problems) = annotations::persistences(&given, &[], &header);
    assert!(problems.is_empty(), "{problems:?}");
    let own = text(
        "[[persistence]]\nid = \"own\"\nanchor = \"C:fall\"\naround = \"-1ms..1ms\"\n\
         traces = [{ channel = \"V1\" }]\n",
    );
    let ids = |rec: &Recording| -> Vec<String> {
        (rec.persistences().unwrap().iter())
            .map(|p| p.id().to_owned())
            .collect()
    };
    let none: [&str; 0] = [];

    let alone = common::open(&file)
        .with_persistences(given.clone())
        .unwrap();
    assert_eq!(ids(&alone), ["given"]);
    let got = alone.persistences().unwrap();
    assert_eq!(
        got[0].anchors(),
        [Anchor::Edge {
            channel: 1,
            edge: Edge::Rise
        }]
    );
    assert_eq!(traces(&got[0]), [(0, 0, None, None)]);

    let after = (common::open(&file).with_sidecar(&own, &[] as &[Included<'_>]))
        .unwrap()
        .with_persistences(given.clone())
        .unwrap();
    assert_eq!(ids(&after), ["given"]);
    let before = (common::open(&file).with_persistences(given.clone()))
        .unwrap()
        .with_sidecar(&own, &[] as &[Included<'_>])
        .unwrap();
    assert_eq!(ids(&before), ["own"]);
    let twice = (common::open(&file).with_persistences(given.clone()))
        .unwrap()
        .with_persistences(vec![])
        .unwrap();
    assert_eq!(ids(&twice), none);

    // One written for another recording, whose channel Q this one lacks.
    let mut other = given.clone();
    other[0].traces[0].channel = "Q".into();
    let rec = common::open(&file).with_persistences(other).unwrap();
    assert_eq!(ids(&rec), none);

    let live = || {
        let mut w = Writer::new(declaration(), WriteOptions::default()).unwrap();
        let mut bytes = w.take_output();
        let snapshot = w.snapshot();
        bytes.extend(w.take_output());
        Recording::live(snapshot, Arc::new(bytes), Cache::new(1 << 20)).unwrap()
    };
    let refused = live().with_persistences(given).err().expect("refused");
    let sidecar = (live().with_sidecar(&own, &[] as &[Included<'_>]))
        .err()
        .expect("refused");
    assert_eq!(refused.to_string(), sidecar.to_string());
    assert!(
        refused.to_string().contains("still being written"),
        "{refused}"
    );
}

/// An id names its annotation's extent, hand-written or a generator's line by its full id; a
/// point's is its tick alone. An id no annotation has names none.
#[test]
fn an_id_names_its_annotations_extent_and_a_point_its_tick_alone() {
    let rec = common::open(&written(".3"));
    let named = |id: &str| persistence::named_span(&rec, id).unwrap();
    assert_eq!(named("first"), Some(100..200));
    assert_eq!(named("dec/x/5"), Some(5..6));
    assert_eq!(named("x/5"), None, "a generated line by its full id alone");
    assert_eq!(named("dec/x/199"), Some(199..200));
    assert_eq!(named("nothing"), None);

    // Past the first page of markers the search reads, 4,096: 5,000 annotations, the last found.
    let file = written(".3");
    let id = Footer::parse_file(&file).unwrap().header.content_id;
    let mut hand = format!("format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n");
    for k in 0..5000 {
        hand += &format!("\n[[annotation]]\nid = \"a{k}\"\nstart = {}\n", k % 1000);
    }
    let rec = common::open(&file).with_sidecar(&hand, &[]).unwrap();
    assert_eq!(
        persistence::named_span(&rec, "a4999").unwrap(),
        Some(999..1000)
    );
}

/// A table needs the decoders for an anchor of decoded items, for a paint filter where the
/// sidecar has an analysis that may drive it, and for a span naming an alias of a decoded item;
/// not for an edge's anchor, a paint filter with no analysis, or a span naming an annotation.
#[test]
fn a_table_decodes_where_an_anchor_its_paint_or_its_span_needs_the_decoders() {
    let file = written(".3");
    let decodes = |rec: &Recording, id: &str| {
        let tables = rec.persistences().unwrap();
        let t = tables.iter().find(|t| t.id() == id).unwrap();
        t.decodes(rec).unwrap()
    };
    let bundled = common::open(&file);
    // `eye` paints C, which the bundle's `wire` reads; `writes` spans `@first`, an annotation.
    assert!(decodes(&bundled, "eye"));
    assert!(!decodes(&bundled, "writes"));
    assert!(decodes(&bundled, "transfers"));

    let id = Footer::parse_file(&file).unwrap().header.content_id;
    let sidecar = |decode: bool, body: &str| {
        let wire = "[[decode]]\nid = \"wire\"\ndecoder = \"swd\"\nversion = 1\n\
                    inputs = { SWCLK = \"D\", SWDIO = \"C\" }\n\n\
                    [[annotation]]\nid = \"read\"\nref = \"wire/transfer/5\"\n\n";
        let hand = format!(
            "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n\
             [[role]]\nname = \"probe\"\n\n{}{body}",
            if decode { wire } else { "" }
        );
        common::open(&file).with_sidecar(&hand, &[]).unwrap()
    };
    let table = |id: &str, more: &str| {
        format!(
            "[[persistence]]\nid = \"{id}\"\nanchor = \"D:rise\"\naround = \"-1ms..1ms\"\n{more}\
             traces = [{{ channel = \"D\" }}]\n\n"
        )
    };
    let painted = table("painted", "paint = { channel = \"C\", role = \"probe\" }\n");
    let none = sidecar(false, &painted);
    assert!(!decodes(&none, "painted"), "no analysis to drive the paint");
    let body = [table("edge", ""), table("alias", "span = \"@read\"\n")].concat();
    let wire = sidecar(true, &body);
    assert!(!decodes(&wire, "edge"));
    assert!(decodes(&wire, "alias"));
}

/// An alias of a generated annotation is an annotation of its kind, paints, and has a span
/// (ANNOTATIONS.md, "Persistence"): a bundle's counts whether or not its markers were read first,
/// as a sidecar's beside the recording does.
#[test]
fn an_alias_counts_paints_and_names_a_span_in_a_bundle_as_beside() {
    let file = |files: Option<BTreeMap<String, String>>| {
        let mut w = Writer::new(declaration(), WriteOptions::default()).unwrap();
        w.edge(0, 10).unwrap();
        let finish = Finish::default().with_bundle(files.map(Bundle::Files));
        let mut file = w.take_output();
        file.extend(w.finish(LENGTH, &[LENGTH, LENGTH], finish).unwrap().tail);
        file
    };
    let plain = file(None);
    let id = Footer::parse_file(&plain).unwrap().header.content_id;
    let hand = format!(
        "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\
         include = [\"rec.dec.jsonl\"]\n\n[[role]]\nname = \"probe\"\n\n\
         [[annotation]]\nid = \"named\"\nref = \"dec/one\"\nkind = \"marked\"\npaint = \"probe\"\n\n\
         [[persistence]]\nid = \"eye\"\nanchor = \"#marked\"\naround = \"-1ms..1ms\"\n\
         span = \"@named\"\npaint = {{ channel = \"C\", role = \"probe\" }}\n\
         traces = [{{ channel = \"D\" }}]\n"
    );
    let line = r#"{"id":"one","start":300,"end":400,"kind":"read","channels":["C"]}"#;
    let head = generator_head("dec", None, id, &[]);
    let generated = format!("{head}\n{line}\n");
    let bundled = file(Some(BTreeMap::from([
        ("rec.annotations.toml".into(), hand.clone()),
        ("rec.dec.jsonl".into(), generated.clone()),
    ])));
    let beside = (common::open(&plain).with_sidecar(
        &hand,
        &[Included {
            name: "rec.dec.jsonl",
            text: &generated,
        }],
    ))
    .unwrap();
    let read = common::open(&bundled);
    read.load_markers().unwrap();
    // A recording for each question, as the first to ask reads the markers for the next.
    let (one, other) = (common::open(&bundled), common::open(&bundled));
    for (spans, given, what) in [
        (&beside, &beside, "beside"),
        (&read, &read, "bundled, its markers read"),
        (&one, &other, "bundled"),
    ] {
        let span = persistence::named_span(spans, "named").unwrap();
        assert_eq!(span, Some(300..400), "{what}");
        let p = given.persistences().unwrap().remove(0);
        let given = persistence::annotation_given(given, &p, 300..400).unwrap();
        assert_eq!(given.occurrences, [(0, vec![300])], "{what}");
        let painted: Vec<_> = (given.paint.iter()).map(|x| (&x.span, &*x.role)).collect();
        assert_eq!(painted, [(&(300..400), "probe")], "{what}");
    }
}
