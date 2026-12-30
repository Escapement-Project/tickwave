//! A finished file's markers (FORMAT.md, "Annotations"): read a range at a time from the parts the
//! range meets, their span from the parts table with no part read, and whole on request; and the
//! markers that name a channel this version can't read left out (FORMAT.md, "Unavailable
//! channels").

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_format::annotations::{self, Included};
use escapement_tickwave_format::decode::{DecodeError, Footer};
use escapement_tickwave_format::header::{
    AnalogCoding, ContentId, Declaration, DeclaredChannel, DeclaredKind, Derived, Exact, Header,
    IntCoding, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::index::{Entry, Table, TableWriter};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::parts::PartRow;
use escapement_tickwave_format::record;
use escapement_tickwave_format::writer::{Bundle, Finish, WriteOptions, Writer, generator_file};
use escapement_tickwave_view::{
    AnnotationsRead, Cache, ChannelKind, Drawn, Error, Marker, MarkerQuery, NoteLane, Page,
    PartsRead, Query, Recording,
};

mod common;

use common::{Counted, bare, handed};

impl Counted {
    /// The rows of `rows` whose part's frame was read since the last call.
    fn parts_read(&self, rows: &[PartRow]) -> Vec<usize> {
        let reads = std::mem::take(&mut *self.reads.lock().unwrap());
        (0..rows.len())
            .filter(|&k| reads.iter().any(|r| r.start == rows[k].offset))
            .collect()
    }
}

fn analog(name: &str) -> DeclaredChannel {
    DeclaredChannel::new(
        name.into(),
        DeclaredKind::analog(
            "V".into(),
            Ratio::integer(10).unwrap(),
            AnalogCoding::Int(IntCoding::new(16, false).with_scale(Exact::new(1, 1000))),
        ),
    )
    .with_source_name(name.to_lowercase())
}

fn digital(name: &str) -> DeclaredChannel {
    DeclaredChannel::new(name.into(), DeclaredKind::digital(false))
        .with_source_name(name.to_lowercase())
}

fn declaration(channels: Vec<DeclaredChannel>, derived: Vec<Derived>) -> Declaration {
    let timebase = Ratio::integer(1000).unwrap();
    Declaration::new(
        timebase,
        channels,
        vec![SourceHeader::new(
            SourceFormat::Other("test".into()),
            timebase,
        )],
    )
    .with_derived(derived)
    .with_overview_shift(4)
}

fn object(v: serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
    let serde_json::Value::Object(m) = v else {
        unreachable!()
    };
    m
}

/// A line of about 150 bytes, so a part of 64 KiB holds a few hundred.
fn line(id: &str, start: i64) -> String {
    format!(
        r#"{{"id":"{id}","start":{start},"text":"{}"}}"#,
        "x".repeat(100)
    )
}

/// V's samples from 100 to 190, every 10 ticks, finished at `length`: `marks` the generator
/// `verge`'s annotations, a writer's, or else `files` bundled.
fn written(length: i64, marks: &[i64], files: Option<BTreeMap<String, String>>) -> Vec<u8> {
    let mut w = Writer::new(
        declaration(vec![analog("V")], vec![]),
        WriteOptions::default(),
    )
    .unwrap();
    w.run(0, 100, 0).unwrap();
    for i in 0..10u64 {
        w.sample(0, i).unwrap();
    }
    for &t in marks {
        let m = object(
            serde_json::json!({"id": format!("m/{t}"), "start": t, "text": "x".repeat(100)}),
        );
        w.annotation("verge", m).unwrap();
    }
    let bundle = match files {
        Some(files) => Bundle::Files(files),
        None => Bundle::generated("rec".into()),
    };
    let finish = Finish::default().with_bundle(Some(bundle));
    let mut file = w.take_output();
    file.extend(w.finish(length, &[], finish).unwrap().tail);
    file
}

fn rows(file: &[u8]) -> Vec<PartRow> {
    Footer::parse_file(file)
        .unwrap()
        .part_rows(|at, len| Ok::<_, DecodeError>(file[at as usize..][..len as usize].to_vec()))
        .unwrap()
}

/// The markers that start in `range`, every one.
fn within(rec: &Recording, range: Range<i64>) -> Vec<Marker> {
    rec.markers(range, None, usize::MAX).entries
}

/// A finished file with no annotation bundle has no markers, read whole or by range, and nothing
/// left out.
#[test]
fn a_file_with_no_bundle_has_no_markers() {
    let mut w = Writer::new(
        declaration(vec![analog("V")], vec![]),
        WriteOptions::default(),
    )
    .unwrap();
    w.run(0, 100, 0).unwrap();
    for i in 0..10u64 {
        w.sample(0, i).unwrap();
    }
    let mut file = w.take_output();
    file.extend(w.finish(200, &[], Finish::default()).unwrap().tail);
    let bundle = Footer::parse_file(&file)
        .unwrap()
        .read_bundle(|at, len| Ok::<_, DecodeError>(file[at as usize..][..len as usize].to_vec()))
        .unwrap();
    assert!(bundle.is_none());
    let rec = Recording::open(Arc::new(file), Cache::new(1 << 20)).unwrap();
    rec.load_markers().unwrap();
    assert!(!rec.has_markers());
    assert!(within(&rec, 0..200).is_empty());
    assert!(rec.markers_left_out().is_empty());
}

/// A range's markers come from the parts the range meets and no other, each part read once; the
/// span the markers add to the extent comes from the parts table, no part read. Read whole
/// afterwards, the same markers come with the same cursors.
#[test]
fn a_range_reads_only_the_parts_it_meets_and_the_span_none() {
    let marks: Vec<i64> = (0..3000).map(|i| 100 * i).collect();
    let file = written(300_000, &marks, None);
    let rows = rows(&file);
    assert!(rows.len() >= 5, "{} parts", rows.len());
    let bytes = Counted::new(file);
    let rec = Recording::open(bytes.clone(), Cache::new(64 << 20)).unwrap();
    assert_eq!(rec.extent(), Some(0..299_901));
    assert_eq!(rec.markers_span(), Some(0..299_901));
    assert_eq!(bytes.parts_read(&rows), [] as [usize; 0]);

    let third = rows[2].start..rows[2].end + 1;
    let got = within(&rec, third.clone());
    assert_eq!(bytes.parts_read(&rows), [2]);
    let tried = rec.try_markers(third.clone(), None, usize::MAX).unwrap();
    assert_eq!(tried.entries, got);
    let ticks: Vec<i64> = got.iter().map(|m| m.cursor.tick).collect();
    let want: Vec<i64> = marks
        .iter()
        .copied()
        .filter(|t| third.contains(t))
        .collect();
    assert_eq!(ticks, want);
    // Again: from the cache.
    assert_eq!(within(&rec, third.clone()), got);
    assert_eq!(bytes.parts_read(&rows), [] as [usize; 0]);
    // A range across a part's end reads that part and the next.
    let across = rows[3].end..rows[4].start + 1;
    assert_eq!(within(&rec, across.clone()).len(), 2);
    assert_eq!(bytes.parts_read(&rows), [3, 4]);

    assert_eq!(rec.marker_count(), 3000);
    assert_eq!(within(&rec, third), got);
    assert_eq!(rec.extent(), Some(0..299_901));
}

/// The generators of a hand-written file that includes `rec.b.jsonl` then `rec.a.jsonl`, B's
/// lines spread over two parts.
struct Sidecar {
    file: Vec<u8>,
    rows: Vec<PartRow>,
}

/// `hand`'s annotations, B (generator `beta`) with `b` lines from tick 0 every 10, then `extra`,
/// and A (generator `alpha`) with `a`.
fn sidecar(hand: &str, b: usize, extra: &[String], a: &[String]) -> Sidecar {
    let plain = written(100_000, &[], Some(BTreeMap::new()));
    let footer = Footer::parse_file(&plain).unwrap();
    let id = footer.header.content_id;
    let mut beta: Vec<String> = (0..b)
        .map(|i| line(&format!("x/{i}"), 10 * i as i64))
        .collect();
    beta.extend_from_slice(extra);
    let files = BTreeMap::from([
        (
            "rec.annotations.toml".to_owned(),
            format!(
                "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\ninclude = \
                 [\"rec.b.jsonl\", \"rec.a.jsonl\"]\n{hand}"
            ),
        ),
        (
            "rec.b.jsonl".to_owned(),
            generator_file("beta", None, id, &beta),
        ),
        (
            "rec.a.jsonl".to_owned(),
            generator_file("alpha", None, id, a),
        ),
    ]);
    let file = escapement_tickwave_format::bundle::bundle(&plain, &footer, files, 3).unwrap();
    let rows = rows(&file);
    Sidecar { file, rows }
}

/// ANNOTATIONS.md, "Versions": a bundled generator's file whose first line names a later minor
/// version reads with what this version doesn't know left out of its lines, each line kept, and a
/// note naming what was left out; the same lines under a first line of this version break a rule
/// and are left out, each named.
#[test]
fn a_later_minor_versions_lines_read_without_what_this_version_doesnt_know() {
    let plain = written(100_000, &[], Some(BTreeMap::new()));
    let footer = Footer::parse_file(&plain).unwrap();
    let id = footer.header.content_id;
    let lines = [
        r#"{"id":"x/0","start":10,"confidence":"0.9"}"#,
        r#"{"id":"x/1","start":20,"end":30,"measure":{"channel":"V","what":"skew"}}"#,
    ];
    let bundled = |minor: &str| {
        let head = format!(
            r#"{{"format":"tickwave-annotations/1{minor}","source":"beta","recording_id":"{id}"}}"#
        );
        let files = BTreeMap::from([
            (
                "rec.annotations.toml".to_owned(),
                format!(
                    "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\ninclude = \
                     [\"rec.b.jsonl\"]\n"
                ),
            ),
            (
                "rec.b.jsonl".to_owned(),
                format!("{head}\n{}\n", lines.join("\n")),
            ),
        ]);
        let file = escapement_tickwave_format::bundle::bundle(&plain, &footer, files, 3).unwrap();
        let rec = Recording::open(Arc::new(file), Cache::new(64 << 20)).unwrap();
        rec.load_markers().unwrap();
        let ids: Vec<String> = rec
            .markers(0..100_000, None, 10)
            .entries
            .into_iter()
            .map(|m| m.annotation.id)
            .collect();
        (ids, rec.markers_left_out().to_vec())
    };
    let (ids, left) = bundled(".9");
    assert_eq!(ids, ["beta/x/0", "beta/x/1"]);
    assert_eq!(
        left,
        [
            "rec.b.jsonl: \"tickwave-annotations/1.9\" is newer than this reader, which leaves out \
             annotation.confidence, annotation.measure.what \"skew\""
        ]
    );
    let (ids, left) = bundled("");
    assert!(ids.is_empty(), "{ids:?}");
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(left[0].contains("unknown field `confidence`"), "{left:?}");
    assert!(left[1].contains("unknown variant `skew`"), "{left:?}");
}

/// A hand-written `ref` shows once every part is read, and so does what makes the second of an
/// id left out: a range that reads the part with the second and not the one with the first shows
/// it (FORMAT.md, "Annotations"). The order within a tick is the sidecar's: the hand-written
/// file's, then each generator's in the order it includes them, whatever their names.
#[test]
fn a_ref_and_a_repeated_id_settle_once_every_part_is_read() {
    let hand = "[[annotation]]\nid = \"h\"\nstart = 30\n[[annotation]]\nid = \"r\"\nref = \
                \"beta/x/last\"\nlabel = \"followed\"\n";
    let s = sidecar(
        hand,
        800,
        &[line("x/3", 7990), line("x/last", 7995)],
        &[line("y/0", 30)],
    );
    // B's two parts, then A's.
    assert_eq!(s.rows.len(), 3, "{:?}", s.rows);
    let bytes = Counted::new(s.file);
    let rec = Recording::open(bytes.clone(), Cache::new(64 << 20)).unwrap();

    let second = s.rows[1].start..s.rows[1].end + 1;
    let ids = |ms: &[Marker]| {
        ms.iter()
            .map(|m| m.annotation.id.clone())
            .collect::<Vec<_>>()
    };
    let got = within(&rec, second.clone());
    assert_eq!(bytes.parts_read(&s.rows), [1]);
    let tail = &ids(&got)[got.len() - 2..];
    assert_eq!(tail, ["beta/x/3", "beta/x/last"]);
    // At tick 30: the hand-written annotation, B's line, A's line; read from B's first part and
    // A's.
    let at_30 = within(&rec, 30..31);
    assert_eq!(bytes.parts_read(&s.rows), [0, 2]);
    assert_eq!(ids(&at_30), ["h", "beta/x/3", "alpha/y/0"]);

    rec.load_markers().unwrap();
    let whole = within(&rec, second);
    let tail = &ids(&whole)[whole.len() - 2..];
    assert_eq!(tail, ["r", "beta/x/last"]);
    let r = &whole[whole.len() - 2];
    assert_eq!(
        (r.annotation.start, r.annotation.label.as_deref()),
        (7995, Some("followed"))
    );
    assert_eq!(
        rec.markers_left_out(),
        ["beta/x/3: an id its generator has given already"]
    );
    // What both read has the same cursor in both.
    for m in &got[..got.len() - 2] {
        assert!(whole.contains(m), "{m:?}");
    }
    assert_eq!(within(&rec, 30..31), at_30);
}

/// Read whole, a finished file's markers are the sidecar `Footer::read_sidecar` joins, resolved
/// by `resolve_lenient`: the same annotations in the same order, whatever breaks a rule. A `ref`
/// to an annotation left out is left out by both.
#[test]
fn read_whole_the_markers_are_the_joined_sidecar_resolved() {
    let plain = written(100_000, &[], Some(BTreeMap::new()));
    let footer = Footer::parse_file(&plain).unwrap();
    let id = footer.header.content_id;
    let other: ContentId =
        "blake3:0000000000000000000000000000000000000000000000000000000000000000"
            .parse()
            .unwrap();
    let hand = format!(
        "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\ninclude = \
         [\"rec.b.jsonl\", \"rec.a.jsonl\", \"rec.c.jsonl\"]\n\
         [[annotation]]\nid = \"h1\"\nstart = 5\n\
         [[annotation]]\nid = \"h2\"\nstart = 6\nchannels = [\"Y\"]\n\
         [[annotation]]\nid = \"r1\"\nref = \"beta/x/2\"\n\
         [[annotation]]\nid = \"r2\"\nref = \"nobody/z\"\n\
         [[annotation]]\nid = \"r3\"\nref = \"gamma/z/1\"\n\
         [[annotation]]\nid = \"r4\"\nref = \"beta/x/7\"\n"
    );
    let beta = [
        r#"{"id":"x/1","start":5}"#,
        r#"{"id":"x/2","start":6,"end":9}"#,
        r#"{"id":"x/1","start":7}"#,
        r#"{"id":"x/4","start":8,"colour":"red"}"#,
        r#"{"id":"x/5","start":100005}"#,
        r#"{"id":"x/6","start":99990,"end":100010}"#,
        r#"{"id":"x/7","start":10,"channels":["X"]}"#,
        r#"{"start":11}"#,
        r#"{"id":"x/9","start":100007}"#,
        r#"{"id":"x/9","start":12}"#,
    ];
    let files = BTreeMap::from([
        ("rec.annotations.toml".to_owned(), hand),
        (
            "rec.b.jsonl".to_owned(),
            generator_file("beta", None, id, &beta.map(String::from)),
        ),
        (
            "rec.a.jsonl".to_owned(),
            generator_file("alpha", None, id, &[r#"{"id":"y/1","start":5}"#.into()]),
        ),
        (
            "rec.c.jsonl".to_owned(),
            generator_file("gamma", None, other, &[r#"{"id":"z/1","start":5}"#.into()]),
        ),
    ]);
    let file = escapement_tickwave_format::bundle::bundle(&plain, &footer, files, 3).unwrap();

    let footer = Footer::parse_file(&file).unwrap();
    let sidecar = footer
        .read_sidecar(|at, len| Ok::<_, DecodeError>(file[at as usize..][..len as usize].to_vec()))
        .unwrap()
        .unwrap();
    let hand = &sidecar.files["rec.annotations.toml"];
    let included: Vec<Included<'_>> = sidecar
        .files
        .iter()
        .filter(|(name, _)| name.ends_with(".jsonl"))
        .map(|(name, text)| Included { name, text })
        .collect();
    let resolved = annotations::resolve_lenient(hand, &included, &footer.header, None);
    // r3 names gamma's line, which gamma's first line leaves out: r3 is left out. r4 names
    // beta's x/7, whose channel the recording lacks, and takes it, so it breaks that rule
    // itself. A line left out for the length claims no id: x/9 at 12 stays.
    let why = "annotation 5: ref \"gamma/z/1\" names an annotation left out";
    assert!(
        resolved.problems.iter().any(|p| p == why),
        "{why}: {:#?}",
        resolved.problems
    );
    // In sidecar order; sorted by start, stably.
    let mut want = resolved.annotations;
    want.sort_by_key(|a| a.start);
    let ids: Vec<&str> = want.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "h1",
            "beta/x/1",
            "alpha/y/1",
            "r1",
            "beta/x/2",
            "beta/x/9",
            "beta/x/6"
        ]
    );

    let rec = Recording::open(Arc::new(file), Cache::new(1 << 20)).unwrap();
    rec.load_markers().unwrap();
    let got: Vec<_> = within(&rec, i64::MIN..i64::MAX)
        .into_iter()
        .map(|m| m.annotation)
        .collect();
    assert_eq!(got, want);
    let left = rec.markers_left_out();
    for named in [
        "beta/x/1: an id its generator has given already",
        "beta/x/5: starts at or past the length",
        "colour",
        "no channel \"X\"",
        "no channel \"Y\"",
        "beta/(no id)",
        "ref \"nobody/z\" does not resolve",
        "ref \"gamma/z/1\" does not resolve",
        "ref \"beta/x/7\" does not resolve",
        "rec.c.jsonl: generated for",
    ] {
        assert!(left.iter().any(|l| l.contains(named)), "{named}: {left:#?}");
    }
}

/// V and D require a feature this version doesn't know, and P is over V: all three keep their
/// places and names, shown as unavailable, and the markers that name V or measure D are left out
/// and named, the rest kept (FORMAT.md, "Unavailable channels").
#[test]
fn a_channel_this_version_cant_read_keeps_its_place_and_its_markers_are_left_out() {
    let d = declaration(
        vec![analog("V"), analog("I"), digital("D")],
        vec![Derived::multiply("P", "W", "I", "V")],
    );
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    for c in 0..2 {
        w.run(c, 0, 0).unwrap();
    }
    for i in 0..10u64 {
        w.sample(0, i).unwrap();
        w.sample(1, i + 1).unwrap();
    }
    w.edge(2, 20).unwrap();
    for m in [
        serde_json::json!({"id": "a", "start": 1, "channels": ["I", "V"]}),
        serde_json::json!({"id": "b", "start": 2, "end": 5, "measure": {"channel": "D", "what": "rate"}}),
        serde_json::json!({"id": "c", "start": 3, "channels": ["I"]}),
        serde_json::json!({"id": "d", "start": 4}),
    ] {
        w.annotation("verge", object(m)).unwrap();
    }
    let mut file = w.take_output();
    let finish = Finish::default().with_bundle(Some(Bundle::generated("rec".into())));
    file.extend(w.finish(100, &[100], finish).unwrap().tail);
    let mut header = Footer::parse_file(&file).unwrap().header;
    for c in [0, 2] {
        header.channels[c].requires = vec!["frobs".into()];
    }
    let file = with_header(&file, &header);

    let rec = Recording::open(Arc::new(file), Cache::new(1 << 20)).unwrap();
    let channels = rec.channels();
    let names: Vec<&str> = channels.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["V", "I", "D", "P"]);
    for c in [0, 2, 3] {
        assert_eq!(channels[c].kind, ChannelKind::Unavailable, "{c}");
        let why = channels[c].unavailable.as_deref().unwrap();
        assert!(why.contains("unavailable"), "{c}: {why}");
    }
    assert!(channels[1].unavailable.is_none());
    assert_eq!(rec.channel("I"), Some(1));

    let cancel = AtomicBool::new(false);
    let window = 0..100;
    let q = {
        let mut query = Query::new(window.clone(), 10);
        query.channels = vec![0, 1, 2, 3];
        query.statistics = vec![window];
        query.markers = {
            let mut markers = MarkerQuery::default();
            markers.limit = 10;
            markers
        };
        query
    };
    let a = rec.query(&q, &cancel).unwrap();
    for c in [0, 2, 3] {
        assert!(matches!(a.channels[c], Drawn::Unavailable), "{c}");
    }
    assert!(!matches!(a.channels[1], Drawn::Unavailable));
    let stats = &a.statistics[0].channels;
    assert!(stats[0].is_none() && stats[3].is_none());
    assert_eq!(stats[1].as_ref().unwrap().samples, 10);
    let ids: Vec<&str> = a
        .markers
        .window
        .entries
        .iter()
        .map(|m| m.annotation.id.as_str())
        .collect();
    assert_eq!(ids, ["verge/c", "verge/d"]);
    // A lane with I shown, before every marker is read, leaves out the same two.
    assert_eq!(
        lane(&rec, 0..100, &["I"], 10),
        (vec!["verge/c".to_owned(), "verge/d".to_owned()], 2, None)
    );
    assert_eq!(rec.marker_count(), 2);
    let left = rec.markers_left_out();
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(
        left[0].starts_with("verge/a: names channel \"V\""),
        "{left:?}"
    );
    assert!(
        left[1].starts_with("verge/b: names channel \"D\""),
        "{left:?}"
    );
    let err = rec.mapping(0).unwrap_err().to_string();
    assert!(
        err.contains("channel 0 is unavailable to this version"),
        "{err}"
    );
}

/// `file` with its footer's header replaced by `header`, the top index and the strips kept.
fn with_header(file: &[u8], header: &Header) -> Vec<u8> {
    let t = file.len() - 24;
    let at = u64::from_le_bytes(file[t..t + 8].try_into().unwrap()) as usize;
    let len = u32::from_le_bytes(file[t + 8..t + 12].try_into().unwrap()) as usize;
    let payload = &file[at + 5..at + len - 8];
    let header_len = u32::from_le_bytes(payload[..4].try_into().unwrap()) as usize;
    let json = serde_json::to_vec(header).unwrap();
    let mut new = Vec::new();
    new.extend_from_slice(&(json.len() as u32).to_le_bytes());
    new.extend_from_slice(&payload[4..8]);
    new.extend_from_slice(&json);
    new.extend_from_slice(&payload[8 + header_len..]);
    let mut out = file[..at].to_vec();
    escapement_tickwave_format::record::write_footer(
        &mut out,
        0,
        &new,
        escapement_tickwave_format::header::Preamble::stating(&[], &[]),
    );
    out
}

/// A bundled sidecar of a later minor version gives the markers this version reads of it, and
/// names what it holds that this version doesn't know with what was left out (ANNOTATIONS.md,
/// "Versions").
#[test]
fn a_later_minor_version_gives_the_same_markers_and_names_what_it_left_out() {
    let plain = written(100_000, &[], Some(BTreeMap::new()));
    let footer = Footer::parse_file(&plain).unwrap();
    let id = footer.header.content_id;
    let bundled = |format: &str, extra: &str| {
        let files = BTreeMap::from([
            (
                "rec.annotations.toml".to_owned(),
                format!(
                    "format = \"{format}\"\nrecording_id = \"{id}\"\ninclude = [\"rec.b.jsonl\"]\n\
                     [[annotation]]\nid = \"h\"\nstart = 30\n{extra}"
                ),
            ),
            (
                "rec.b.jsonl".to_owned(),
                generator_file("beta", None, id, &[line("x/0", 10)]),
            ),
        ]);
        let file = escapement_tickwave_format::bundle::bundle(&plain, &footer, files, 3).unwrap();
        let rec = Recording::open(Arc::new(file), Cache::new(1 << 20)).unwrap();
        rec.load_markers().unwrap();
        rec
    };
    let known = bundled("tickwave-annotations/1", "");
    let later = bundled(
        "tickwave-annotations/1.9",
        "[[chart]]\nid = \"rate\"\nseries = \"swd\"\n",
    );
    assert_eq!(within(&later, 0..100_000), within(&known, 0..100_000));
    assert_eq!(within(&later, 0..100_000).len(), 2);
    assert!(known.markers_left_out().is_empty());
    assert_eq!(
        later.markers_left_out(),
        [
            "the TOML file: \"tickwave-annotations/1.9\" is newer than this reader, which leaves \
             out chart"
        ]
    );
}

/// A host's sidecar of a later minor version names what this version leaves out of it as the same
/// files bundled do: a table of the hand-written file's (later.bundle.tickwave's), and a key in a
/// generator file's lines (later-lines.bundle.tickwave's).
#[test]
fn a_hosts_sidecar_leaves_out_what_the_same_files_bundled_leave_out() {
    let plain = written(100_000, &[], Some(BTreeMap::new()));
    let footer = Footer::parse_file(&plain).unwrap();
    let id = footer.header.content_id;
    let hand = |format: &str, extra: &str| {
        format!(
            "format = \"{format}\"\nrecording_id = \"{id}\"\ninclude = [\"rec.b.jsonl\"]\n\
             [[annotation]]\nid = \"h\"\nstart = 30\n{extra}"
        )
    };
    let known = generator_file("beta", None, id, &[line("x/0", 10)]);
    let later_lines = generator_file(
        "beta",
        None,
        id,
        &[r#"{"id":"x/0","start":10,"confidence":"0.9"}"#.to_owned()],
    )
    .replacen("tickwave-annotations/1\"", "tickwave-annotations/1.9\"", 1);
    let cases = [
        (
            hand("tickwave-annotations/1.9", "[[chart]]\nid = \"swd\"\n"),
            known,
            "the TOML file: \"tickwave-annotations/1.9\" is newer than this reader, which leaves \
             out chart",
        ),
        (
            hand("tickwave-annotations/1", ""),
            later_lines,
            "rec.b.jsonl: \"tickwave-annotations/1.9\" is newer than this reader, which leaves out \
             annotation.confidence",
        ),
    ];
    for (hand, generated, want) in cases {
        let files = BTreeMap::from([
            ("rec.annotations.toml".to_owned(), hand.clone()),
            ("rec.b.jsonl".to_owned(), generated.clone()),
        ]);
        let file = escapement_tickwave_format::bundle::bundle(&plain, &footer, files, 3).unwrap();
        let bundled = Recording::open(Arc::new(file), Cache::new(1 << 20)).unwrap();
        bundled.load_markers().unwrap();
        let included = [Included {
            name: "rec.b.jsonl",
            text: &generated,
        }];
        let apart = Recording::open(Arc::new(plain.clone()), Cache::new(1 << 20))
            .unwrap()
            .with_sidecar(&hand, &included)
            .unwrap();
        assert_eq!(bundled.markers_left_out(), [want]);
        assert_eq!(apart.markers_left_out(), bundled.markers_left_out());
        assert_eq!(apart.marker_count(), bundled.marker_count());
    }
}

/// A bundle's hand-written file is its one TOML file (FORMAT.md, "Annotations"). A bundle that
/// holds two says so, and neither gives markers, the first by name no more than the other.
#[test]
fn a_bundle_holding_two_toml_files_says_so_and_gives_neither_ones_markers() {
    let plain = written(100_000, &[], Some(BTreeMap::new()));
    let footer = Footer::parse_file(&plain).unwrap();
    let id = footer.header.content_id;
    let hand = |mark: &str| {
        format!(
            "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\
             [[annotation]]\nid = \"{mark}\"\nstart = 30\n"
        )
    };
    let files = BTreeMap::from([
        ("a.annotations.toml".to_owned(), hand("a")),
        ("rec.annotations.toml".to_owned(), hand("h")),
    ]);
    let file = escapement_tickwave_format::bundle::bundle(&plain, &footer, files, 3).unwrap();
    let rec = Recording::open(Arc::new(file), Cache::new(1 << 20)).unwrap();
    let says = "the annotations: the bundled sidecar holds 2 TOML files, not one";
    assert_eq!(rec.load_markers().unwrap_err().to_string(), says);
    let err = rec
        .try_markers(0..100_000, None, 10)
        .unwrap_err()
        .to_string();
    assert_eq!(err, says);
    assert!(within(&rec, 0..100_000).is_empty());
    assert!(rec.roles().is_err());
}

/// V's samples from 100 to 190, every 10 ticks, and the lanes D and E, finished at `length`
/// with `bundle`'s annotations; `marks` a writer's, of the generator `verge`.
fn three_channels(length: i64, marks: &[serde_json::Value], bundle: Option<Bundle>) -> Vec<u8> {
    let d = declaration(vec![analog("V"), digital("D"), digital("E")], vec![]);
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    w.run(0, 100, 0).unwrap();
    for i in 0..10u64 {
        w.sample(0, i).unwrap();
    }
    for m in marks {
        w.annotation("verge", object(m.clone())).unwrap();
    }
    let finish = Finish::default().with_bundle(bundle);
    let mut file = w.take_output();
    file.extend(w.finish(length, &[length; 2], finish).unwrap().tail);
    file
}

/// What a lane 1,000 wide with three sub-lanes over `window` with `channels` shown lays out, by
/// id, at most `limit` of it; and the page's `total`, and `notes_anywhere`.
fn lane(
    rec: &Recording,
    window: Range<i64>,
    channels: &[&str],
    limit: usize,
) -> (Vec<String>, usize, Option<bool>) {
    let channels = channels.iter().map(|c| c.to_string()).collect();
    let a = answer(rec, window, NoteLane::new(channels, 1000, 3), limit, None);
    let page = &a.markers.window;
    let ids = page.entries.iter().map(|m| m.annotation.id.clone());
    (ids.collect(), page.total, a.markers.notes_anywhere)
}

/// The markers of `rec`'s answer over `window` with `lane` and `limit`, and the first `list` of
/// the list of every marker where it is given.
fn answer(
    rec: &Recording,
    window: Range<i64>,
    lane: NoteLane,
    limit: usize,
    list: Option<usize>,
) -> escapement_tickwave_view::Answer {
    let mut q = Query::new(window, 10);
    q.markers = {
        let mut m = MarkerQuery::default();
        m.limit = limit;
        m.notes = Some(lane);
        m.list = list.map(|n| (None, n));
        m
    };
    rec.query(&q, &AtomicBool::new(false)).unwrap()
}

fn ids(markers: &[Marker]) -> Vec<String> {
    markers.iter().map(|m| m.annotation.id.clone()).collect()
}

/// A lane over a window takes the markers that meet it, a span from before it and one ending at
/// its start included, on the channels shown or every channel, labelled or unpainted; an alias
/// stands for the generated annotation it names. A host's sidecar gives every marker at once, so
/// whether any lies on the channels shown is known.
#[test]
fn a_lane_takes_the_markers_that_meet_the_window_from_a_sidecar() {
    let plain = three_channels(100_000, &[], None);
    let id = Footer::parse_file(&plain).unwrap().header.content_id;
    let hand = format!(
        "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\ninclude = [\"rec.b.jsonl\"]\n\
         [[role]]\nname = \"probe\"\nlabel = \"probe drives\"\n\
         [[annotation]]\nid = \"edge-end\"\nstart = 0\nend = 1000\nlabel = \"Ends where it starts\"\n\
         [[annotation]]\nid = \"before\"\nstart = 100\nend = 2000\nlabel = \"Before\"\nchannels = [\"D\"]\n\
         [[annotation]]\nid = \"point-in\"\nstart = 1200\n\
         [[annotation]]\nid = \"at-end\"\nstart = 1500\nlabel = \"At the end\"\n\
         [[annotation]]\nid = \"after\"\nstart = 1600\nend = 1700\nlabel = \"After\"\n\
         [[annotation]]\nid = \"on-e\"\nstart = 1100\nend = 1300\nlabel = \"On E\"\nchannels = [\"E\"]\n\
         [[annotation]]\nid = \"painted\"\nstart = 1100\nend = 1300\npaint = \"probe\"\n\
         [[annotation]]\nid = \"alias\"\nref = \"beta/g\"\nlabel = \"Alias\"\n"
    );
    let beta = generator_file(
        "beta",
        None,
        id,
        &[r#"{"id":"g","start":1250,"label":"Generated"}"#.to_owned()],
    );
    let included = [Included {
        name: "rec.b.jsonl",
        text: &beta,
    }];
    let rec = Recording::open(Arc::new(plain), Cache::new(1 << 20))
        .unwrap()
        .with_sidecar(&hand, &included)
        .unwrap();
    let window = 1000..1500;
    let (got, total, anywhere) = lane(&rec, window.clone(), &["D"], 100);
    assert_eq!(got, ["edge-end", "before", "point-in", "alias"]);
    assert_eq!(total, 4);
    assert_eq!(anywhere, Some(true));
    // E shown in place of D: the span on D goes, the one on E comes.
    let (got, ..) = lane(&rec, window.clone(), &["E"], 100);
    assert_eq!(got, ["edge-end", "on-e", "point-in", "alias"]);
    // A page of two: the first two in order, and the page says how many there are.
    let (got, total, _) = lane(&rec, window.clone(), &["D"], 2);
    assert_eq!(
        (got, total),
        (vec!["edge-end".to_owned(), "before".to_owned()], 4)
    );
    // Without `notes`, the window's page is the markers that start in it, as before.
    let mut q = Query::new(window, 10);
    q.markers.limit = 100;
    let a = rec.query(&q, &AtomicBool::new(false)).unwrap();
    assert_eq!(
        ids(&a.markers.window.entries),
        ["on-e", "painted", "point-in", "alias", "beta/g"]
    );
    assert_eq!(a.markers.notes_anywhere, None);
}

/// Whether any annotation lies on the channels shown, painting or not, anywhere in the
/// recording: none on E here, wherever the window is.
#[test]
fn a_lane_says_whether_any_annotation_lies_on_the_channels_shown() {
    let plain = three_channels(100_000, &[], None);
    let id = Footer::parse_file(&plain).unwrap().header.content_id;
    let hand = format!(
        "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\
         [[role]]\nname = \"probe\"\nlabel = \"probe drives\"\n\
         [[annotation]]\nid = \"on-d\"\nstart = 50_000\nchannels = [\"D\"]\npaint = \"probe\"\nend = 60_000\n"
    );
    let rec = Recording::open(Arc::new(plain), Cache::new(1 << 20))
        .unwrap()
        .with_sidecar(&hand, &[])
        .unwrap();
    assert_eq!(lane(&rec, 0..100, &["E"], 100), (vec![], 0, Some(false)));
    assert_eq!(
        lane(&rec, 0..100, &["V", "D"], 100),
        (vec![], 0, Some(true))
    );
}

/// A finished file's lane, before every marker is read, reads the parts the window meets: one
/// that starts long before it holds a span that reaches into it. Read whole, the page is the
/// same, and whether any lies on the channels shown is known only then.
#[test]
fn a_lane_reads_a_part_that_meets_the_window_from_before_it() {
    let plain = written(100_000, &[], Some(BTreeMap::new()));
    let footer = Footer::parse_file(&plain).unwrap();
    let id = footer.header.content_id;
    let mut beta = vec![format!(
        r#"{{"id":"long","start":5,"end":7550,"label":"Long","text":"{}"}}"#,
        "x".repeat(100)
    )];
    beta.extend((1..800).map(|i| line(&format!("x/{i}"), 10 * i)));
    let files = BTreeMap::from([
        (
            "rec.annotations.toml".to_owned(),
            format!(
                "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\ninclude = [\"rec.b.jsonl\"]\n"
            ),
        ),
        (
            "rec.b.jsonl".to_owned(),
            generator_file("beta", None, id, &beta),
        ),
    ]);
    let file = escapement_tickwave_format::bundle::bundle(&plain, &footer, files, 3).unwrap();
    let rows = rows(&file);
    assert!(rows.len() >= 2, "{rows:?}");
    let window = 7500..7600;
    assert!(
        rows[0].start < window.start && rows[0].end >= window.start,
        "the first part reaches the window from before it: {rows:?}"
    );
    let bytes = Counted::new(file);
    let rec = Recording::open(bytes.clone(), Cache::new(64 << 20)).unwrap();
    let mut want = vec!["beta/long".to_owned()];
    want.extend((750..760).map(|i| format!("beta/x/{i}")));
    let (got, total, anywhere) = lane(&rec, window.clone(), &[], 100);
    assert_eq!(got, want);
    assert_eq!(total, 11);
    assert_eq!(anywhere, None);
    let read = bytes.parts_read(&rows);
    assert!(read.contains(&0), "the first part read: {read:?}");
    // The markers that start in the window leave the span out.
    assert_eq!(ids(&within(&rec, window.clone()))[..], want[1..]);
    rec.load_markers().unwrap();
    assert_eq!(lane(&rec, window, &[], 100), (want, 11, Some(true)));
}

/// Before every marker is read, a hand-written alias shows nothing and the generated annotation it
/// names shows as itself; read whole, the alias stands for it.
#[test]
fn a_lane_takes_an_alias_for_what_it_names_once_every_marker_is_read() {
    let hand = "[[annotation]]\nid = \"r\"\nref = \"beta/x/3\"\nlabel = \"Named\"\n";
    let s = sidecar(hand, 10, &[], &[]);
    let rec = Recording::open(Arc::new(s.file), Cache::new(64 << 20)).unwrap();
    let (got, ..) = lane(&rec, 25..35, &[], 100);
    assert_eq!(got, ["beta/x/3"]);
    rec.load_markers().unwrap();
    let (got, ..) = lane(&rec, 25..35, &[], 100);
    assert_eq!(got, ["r"]);
}

/// A recording being written gives its writer's markers whole: a span that started before the
/// window reaches into it, and whether any lies on the channels shown is known.
#[test]
fn a_live_lane_takes_a_span_from_before_the_window() {
    use serde_json::json;
    let marks = [
        json!({"id": "s", "start": 100, "end": 900, "label": "Span"}),
        json!({"id": "p", "start": 500, "label": "Point"}),
        json!({"id": "q", "start": 950, "label": "Later", "channels": ["E"]}),
    ];
    let d = declaration(vec![analog("V"), digital("D"), digital("E")], vec![]);
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    let mut file = w.take_output();
    w.run(0, 100, 0).unwrap();
    for i in 0..10u64 {
        w.sample(0, i).unwrap();
    }
    for m in &marks {
        w.annotation("verge", object(m.clone())).unwrap();
    }
    let snapshot = w.snapshot();
    file.extend(w.take_output());
    let rec = Recording::live(snapshot, Arc::new(file), Cache::new(1 << 20)).unwrap();
    assert_eq!(
        lane(&rec, 400..960, &["D"], 100),
        (
            vec!["verge/s".to_owned(), "verge/p".to_owned()],
            2,
            Some(true)
        )
    );
    assert_eq!(
        lane(&rec, 400..960, &["E"], 100),
        (
            vec![
                "verge/s".to_owned(),
                "verge/p".to_owned(),
                "verge/q".to_owned()
            ],
            3,
            Some(true)
        )
    );
}

/// `three_channels`'s recording with the hand-written `annotations` after its sidecar's head.
fn annotated(annotations: &str) -> Recording {
    let plain = three_channels(100_000, &[], None);
    let id = Footer::parse_file(&plain).unwrap().header.content_id;
    let hand =
        format!("format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n{annotations}");
    Recording::open(Arc::new(plain), Cache::new(1 << 20))
        .unwrap()
        .with_sidecar(&hand, &[])
        .unwrap()
}

/// A labelled annotation `id` over `start..end`, or at `start` with no end.
fn note(id: &str, start: i64, end: Option<i64>) -> String {
    let end = end.map_or(String::new(), |e| format!("end = {e}\n"));
    format!("[[annotation]]\nid = \"{id}\"\nstart = {start}\n{end}label = \"{id}\"\n")
}

fn page_ids(page: &Page) -> Vec<String> {
    ids(&page.entries)
}

/// ANNOTATIONS.md, "Fields": a note on a derived channel, in a hand-written file and in a
/// generator's, lies in the lane where that channel shows and not where another does, and paints
/// it, from a sidecar given and from the same one bundled.
#[test]
fn a_note_on_a_derived_channel_shows_and_paints_where_that_channel_does() {
    let d = declaration(
        vec![analog("V"), analog("I")],
        vec![Derived::multiply("P", "W", "V", "I")],
    );
    let written = |bundle: Option<Bundle>| {
        let mut w = Writer::new(d.clone(), WriteOptions::default()).unwrap();
        for c in 0..2 {
            w.run(c, 0, 0).unwrap();
            for i in 0..100u64 {
                w.sample(c, i).unwrap();
            }
        }
        let mut file = w.take_output();
        let finish = Finish::default().with_bundle(bundle);
        file.extend(w.finish(1000, &[], finish).unwrap().tail);
        file
    };
    let plain = written(None);
    let id = Footer::parse_file(&plain).unwrap().header.content_id;
    let hand = format!(
        "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\ninclude = \
         [\"rec.g.jsonl\"]\n[[role]]\nname = \"peak\"\n{}channels = [\"P\"]\npaint = \"peak\"\n",
        note("hand", 100, Some(200))
    );
    let on = |id: &str, channel: &str| {
        format!(r#"{{"id":"{id}","start":300,"end":400,"label":"{id}","channels":["{channel}"]}}"#)
    };
    let lines = [on("p", "P"), on("v", "V")];
    let generated = generator_file("g", None, id, &lines);
    let given = Recording::open(Arc::new(plain), Cache::new(1 << 20))
        .unwrap()
        .with_sidecar(
            &hand,
            &[Included {
                name: "rec.g.jsonl",
                text: &generated,
            }],
        )
        .unwrap();
    let files = BTreeMap::from([
        ("rec.annotations.toml".to_owned(), hand.clone()),
        ("rec.g.jsonl".to_owned(), generated.clone()),
    ]);
    let file = written(Some(Bundle::Files(files)));
    let bundled = Recording::open(Arc::new(file), Cache::new(1 << 20)).unwrap();
    for (rec, what) in [(&given, "given"), (&bundled, "bundled")] {
        assert_eq!(rec.markers_left_out(), [""; 0], "{what}");
        let shown = |channel: &str| {
            let lane = NoteLane::new(vec![channel.into()], 1000, 3);
            page_ids(&answer(rec, 0..1000, lane, 100, None).markers.window)
        };
        assert_eq!(shown("P"), ["hand", "g/p"], "{what}");
        assert_eq!(shown("V"), ["g/v"], "{what}");
        let paints = rec.paints(0..1000).unwrap();
        assert_eq!(paints.len(), 1, "{what}");
        assert_eq!(
            (&paints[0].channels[..], &paints[0].span),
            (&["P".to_owned()][..], &(100..200))
        );
    }
}

/// A sidecar beside a recording with something wrong in it shows the rest, and names what it
/// leaves out, as the same one bundled does (ANNOTATIONS.md, "What a reader leaves out"). One for
/// another recording shows nothing.
#[test]
fn a_sidecar_with_a_problem_shows_the_rest_beside_a_recording_as_in_it() {
    let plain = three_channels(100_000, &[], None);
    let id = Footer::parse_file(&plain).unwrap().header.content_id;
    let head =
        |id: &str| format!("format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n");
    let rest = [
        "include = [\"rec.g.jsonl\"]\n[[role]]\nname = \"r\"\n".to_owned(),
        note("kept", 100, Some(200)),
        "paint = \"r\"\n".into(),
        note("late", 100_000, None),
        "[[overlay]]\nscale = \"shared\"\ntraces = []\n".into(),
        "[view]\nchannels = [\"NOPE\"]\n".into(),
        "[[decode]]\nid = \"d\"\ndecoder = \"swd\"\nversion = 1\ninputs = { A = \"NOPE\" }\n"
            .into(),
    ]
    .concat();
    let hand = head(&id.to_string()) + &rest;
    let line = r#"{"id":"one","start":300,"label":"one"}"#.to_owned();
    let generated = generator_file("g", None, id, &[line]);
    let included = [Included {
        name: "rec.g.jsonl",
        text: &generated,
    }];
    let open = |file: &[u8]| Recording::open(Arc::new(file.to_vec()), Cache::new(1 << 20)).unwrap();
    let beside = open(&plain).with_sidecar(&hand, &included).unwrap();
    let named: Vec<&str> = beside
        .markers_left_out()
        .iter()
        .map(String::as_str)
        .collect();
    for says in ["annotation 2", "overlay 1", "NOPE", "decode \"d\""] {
        assert!(named.iter().any(|l| l.contains(says)), "{says}: {named:?}");
    }
    let lane = NoteLane::new(vec![], 1000, 3);
    let a = answer(&beside, 0..1000, lane, 100, None);
    assert_eq!(page_ids(&a.markers.window), ["kept", "g/one"]);
    assert_eq!(beside.paints(0..1000).unwrap().len(), 1);
    assert_eq!(beside.overlays().unwrap().len(), 0);
    let (tables, why) = beside.analyses().unwrap();
    assert_eq!((tables.len(), why.len()), (0, 1), "{why:?}");
    let whole = beside
        .check_sidecar(&hand, &included)
        .unwrap_err()
        .to_string();
    assert!(
        whole.contains("overlay 1"),
        "the check still fails: {whole}"
    );

    let other = format!("blake3:{}", "ab".repeat(32));
    let refused = open(&plain).with_sidecar(&(head(&other) + &rest), &included);
    let refused = refused.err().unwrap().to_string();
    assert!(refused.contains("but the recording is"), "{refused}");
    let format = hand.replace("annotations/1.3", "annotations/2");
    assert!(open(&plain).with_sidecar(&format, &included).is_err());
}

/// The page is the notes the lane places, in its order: the longer of two that start together
/// first, and a span no sub-lane has room for left out. `total` counts it.
#[test]
fn a_lanes_page_is_the_notes_it_places_in_its_order() {
    // A lane 100 wide over 0..1000: a tenth of a unit a tick. F starts with A and ends later, so
    // it comes first though the sidecar gives it last: F, A and B take the three sub-lanes, and C
    // and D find none free; E, far on, takes the one free longest.
    let sidecar = [
        note("A", 100, Some(500)),
        note("B", 100, Some(500)),
        note("C", 100, Some(500)),
        note("D", 200, Some(600)),
        note("E", 800, None),
        note("F", 100, Some(700)),
    ]
    .concat();
    let rec = annotated(&sidecar);
    let a = answer(&rec, 0..1000, NoteLane::new(vec![], 100, 3), 100, None);
    assert_eq!(page_ids(&a.markers.window), ["F", "A", "B", "E"]);
    assert_eq!(a.markers.window.total, 6);
    // At most `limit` of them, in the same order; no query pages on from them.
    let a = answer(&rec, 0..1000, NoteLane::new(vec![], 100, 3), 2, None);
    assert_eq!(page_ids(&a.markers.window), ["F", "A"]);
    assert_eq!(a.markers.window.total, 6);
    assert_eq!(a.markers.window.next, None);
}

/// A run of spans each narrower than a unit chains in one sub-lane; of those whose place starts in
/// one whole unit, the page keeps the last. A lone point far on is kept.
#[test]
fn a_run_of_spans_narrower_than_a_unit_keeps_the_last_starting_in_each() {
    // 125 wide over 0..1000: an eighth of a unit a tick, so each 3-tick span is 0.375 wide and
    // starts at 0.375 k.
    let mut sidecar: String = (0..20)
        .map(|k| note(&format!("s{k}"), 3 * k, Some(3 * k + 3)))
        .collect();
    sidecar += &note("lone", 900, None);
    let rec = annotated(&sidecar);
    let a = answer(&rec, 0..1000, NoteLane::new(vec![], 125, 1), 1000, None);
    let want = ["s2", "s5", "s7", "s10", "s13", "s15", "s18", "s19", "lone"];
    assert_eq!(page_ids(&a.markers.window), want);
    assert_eq!(a.markers.window.total, 21);
}

/// However many spans narrower than a unit crowd a third of the window, a page holds at most
/// `sub_lanes` × (`width` + 3), and keeps every note that stands alone elsewhere.
#[test]
fn a_flood_of_narrow_spans_keeps_its_page_bounded_and_every_lone_note() {
    let mut sidecar: String = (0..20_000)
        .map(|k| note(&format!("f{k}"), 5 * k / 3, Some(5 * k / 3 + 5)))
        .collect();
    let lone = [
        note("p1", 50_000, None),
        note("s1", 60_000, Some(64_000)),
        note("p2", 80_000, None),
        note("p3", 99_000, None),
    ];
    sidecar += &lone.concat();
    let rec = annotated(&sidecar);
    let (width, sub_lanes) = (50, 3);
    let a = answer(
        &rec,
        0..100_000,
        NoteLane::new(vec![], width, sub_lanes),
        usize::MAX,
        None,
    );
    let page = &a.markers.window;
    assert_eq!(page.total, 20_004);
    assert!(
        page.entries.len() <= sub_lanes * (width as usize + 3),
        "{} on the page",
        page.entries.len()
    );
    let got = page_ids(page);
    for id in ["p1", "s1", "p2", "p3"] {
        assert!(got.iter().any(|g| g == id), "{id} left out");
    }
}

/// The list of every marker is the same whether the window's page is a lane's or not.
#[test]
fn a_lane_leaves_the_list_of_every_marker_as_it_is() {
    let sidecar: String = (0..20)
        .map(|k| note(&format!("s{k}"), 3 * k, Some(3 * k + 3)))
        .collect();
    let rec = annotated(&sidecar);
    let mut q = Query::new(0..1000, 10);
    q.markers.limit = 1000;
    q.markers.list = Some((None, 1000));
    let plain = rec.query(&q, &AtomicBool::new(false)).unwrap().markers;
    let laned = answer(
        &rec,
        0..1000,
        NoteLane::new(vec![], 125, 1),
        1000,
        Some(1000),
    )
    .markers;
    assert_eq!(laned.list, plain.list);
    assert_eq!(laned.list.as_ref().map(|p| p.entries.len()), Some(20));
    assert_ne!(laned.window, plain.window);
}

/// Laid out again by `notes::layout` at the lane's own scale, a lane's page places every note on
/// it: a host draws the whole page.
#[test]
fn a_lanes_page_laid_out_again_places_every_note_on_it() {
    // A lane 100 wide over 0..1000, one sub-lane: a tenth of a unit a tick. q's tick takes 1..5,
    // and z, 4.6..4.7, fits in the half unit's leeway. Were the sub-lane's right to fall back to
    // z's 4.7, w would fit from 4.4; z and w start in unit 4, so the page would keep w and not z,
    // and without z, w finds q's 5 in its way.
    let sidecar = [
        note("q", 30, None),
        note("z", 46, Some(47)),
        note("w", 64, None),
    ]
    .concat();
    let rec = annotated(&sidecar);
    let a = answer(&rec, 0..1000, NoteLane::new(vec![], 100, 1), 100, None);
    let page = &a.markers.window;
    let ins: Vec<escapement_tickwave_view::notes::NoteIn<'_>> = (page.entries.iter())
        .map(|m| escapement_tickwave_view::notes::NoteIn {
            start: m.annotation.start,
            end: m.annotation.end,
            text: "",
            at: None,
        })
        .collect();
    let x_at = |t: i64| t as f64 * (100.0 / 1000.0);
    let out = escapement_tickwave_view::notes::layout(&ins, x_at, 0.0..100.0, 1, |_| 0.0, 8.0);
    assert_eq!(
        out.len(),
        page.entries.len(),
        "{:?} on the page",
        page_ids(page)
    );
}

/// The hand-written file and the generator files a host hands `Recording::annotations`: the first
/// as JSON, each of the others its first line.
struct Handed {
    hand: String,
    files: Vec<(String, String)>,
}

impl Handed {
    /// `annotations` in the hand-written file, and `files` by their names and generators.
    fn new(file: &[u8], annotations: serde_json::Value, files: &[(&str, &str)]) -> Self {
        let id = Footer::parse_file(file).unwrap().header.content_id;
        let include: Vec<&str> = files.iter().map(|f| f.0).collect();
        let hand = serde_json::json!({
            "format": "tickwave-annotations/1", "recording_id": id.to_string(),
            "include": include, "annotation": annotations,
        });
        let first = |source: &str| generator_file(source, None, id, &[]);
        Self {
            hand: hand.to_string(),
            files: (files.iter())
                .map(|&(name, source)| (name.to_owned(), first(source)))
                .collect(),
        }
    }

    fn read<'a>(
        &self,
        rec: &Recording,
        span: Range<i64>,
        read: &'a mut PartsRead,
    ) -> Result<AnnotationsRead<'a>, Error> {
        let included: Vec<Included<'_>> = (self.files.iter())
            .map(|(name, text)| Included { name, text })
            .collect();
        rec.annotations(&self.hand, &included, span, read)
    }
}

const NONE: Range<i64> = 0..0;
const ALL: Range<i64> = i64::MIN..i64::MAX;

fn ids_of(read: &AnnotationsRead<'_>) -> Vec<String> {
    read.list.iter().map(|a| a.id.clone()).collect()
}

/// A host that shows all it has read of a bundled sidecar: each span adds the parts it meets, asked
/// for together and once, and gives every part's lines so far in the sidecar's order, whatever
/// order they came in. A ref, and the hand-written file's own problems, wait for the last part;
/// then the list is the file's markers, read whole.
#[test]
fn a_host_reads_annotations_a_span_at_a_time_and_has_the_sidecar_once_every_part_is_read() {
    let hand = "[[annotation]]\nid = \"h\"\nstart = 30\n[[annotation]]\nid = \"r\"\nref = \
                \"beta/x/last\"\n[[annotation]]\nid = \"n\"\nref = \"beta/none\"\n";
    let broken = r#"{"id":"b","start":7985,"colour":"red"}"#.to_owned();
    let s = sidecar(
        hand,
        800,
        &[broken, line("x/3", 7990), line("x/last", 7995)],
        &[line("y/0", 30), line("y/1", 31)],
    );
    assert_eq!(s.rows.len(), 3, "B's two parts, then A's");
    let given = Handed::new(
        &s.file,
        serde_json::json!([
            {"id": "h", "start": 30}, {"id": "r", "ref": "beta/x/last"},
            {"id": "n", "ref": "beta/none"},
        ]),
        &[("rec.b.jsonl", "beta"), ("rec.a.jsonl", "alpha")],
    );
    let (rec, held) = bare(&s.file);
    let mut read = PartsRead::new(1 << 30);
    // The rows of the parts whose frames `rounds` handed in, after the table's page.
    let parts_in = |rounds: &[Vec<Range<u64>>]| -> Vec<usize> {
        let named = |r: &&PartRow| rounds.iter().flatten().any(|x| x.start == r.offset);
        let at = |r: &PartRow| s.rows.iter().position(|x| x == r).unwrap();
        s.rows.iter().filter(named).map(at).collect()
    };
    let mut ask = |span: Range<i64>| {
        let mut out = None;
        let (got, rounds) = handed(&s.file, &held, || {
            let a = given.read(&rec, span.clone(), &mut read)?;
            out = Some((ids_of(&a), a.problems.clone(), a.complete));
            Ok(())
        });
        got.unwrap();
        (out.unwrap(), rounds)
    };

    // No span: the hand-written file alone, and nothing read.
    let ((ids, problems, complete), rounds) = ask(NONE);
    assert_eq!((ids, problems, complete), (vec!["h".into()], vec![], false));
    assert!(rounds.is_empty(), "{rounds:?}");

    // B's second part alone, whose line the first part gave already shows until that is read.
    let second = s.rows[1].start..s.rows[1].end;
    let ((ids, problems, complete), rounds) = ask(second.clone());
    assert_eq!((rounds.len(), parts_in(&rounds)), (2, vec![1]));
    assert_eq!(ids[0], "h");
    assert_eq!(ids[ids.len() - 2..], ["beta/x/3", "beta/x/last"]);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].starts_with("beta/b: unknown field"));
    assert!(!complete);
    assert!(ask(second).1.is_empty(), "read once");

    // The others, asked for in one round: B's lines come before A's, as the sidecar has them.
    let ((ids, problems, complete), rounds) = ask(30..31);
    assert_eq!((rounds.len(), parts_in(&rounds)), (1, vec![0, 2]));
    assert!(complete);
    assert_eq!(ids[..3], ["h", "r", "beta/x/0"]);
    assert_eq!(
        ids[ids.len() - 3..],
        ["beta/x/last", "alpha/y/0", "alpha/y/1"]
    );
    let whole = Recording::open(Arc::new(s.file.clone()), Cache::new(64 << 20)).unwrap();
    whole.load_markers().unwrap();
    let mut markers = within(&whole, ALL);
    markers.sort_by_key(|m| m.cursor.arrival);
    assert_eq!(ids, ids_of_markers(&markers));
    // The lines' problems in the order of the lines, then the hand-written file's.
    assert!(problems[0].starts_with("beta/b: unknown field"));
    assert_eq!(
        problems[1..],
        [
            "beta/x/3: an id its generator has given already",
            "annotation 3: ref \"beta/none\" does not resolve",
        ]
    );
    let mut left_out = whole.markers_left_out().to_vec();
    left_out.sort();
    let mut sorted = problems;
    sorted.sort();
    assert_eq!(sorted, left_out);
}

fn ids_of_markers(markers: &[Marker]) -> Vec<String> {
    markers.iter().map(|m| m.annotation.id.clone()).collect()
}

/// The parts read serve another hand-written file, as a reader edits it: its annotations, its refs
/// followed, and its generators' files in the order it includes them.
#[test]
fn an_edited_hand_written_file_reads_over_the_parts_already_read() {
    let s = sidecar("", 3, &[], &[line("y/0", 30)]);
    let of = |annotations: serde_json::Value, files: &[(&str, &str)]| {
        Handed::new(&s.file, annotations, files)
    };
    let (b, a) = (("rec.b.jsonl", "beta"), ("rec.a.jsonl", "alpha"));
    let bytes = Counted::new(s.file.clone());
    let rec = Recording::open(bytes.clone(), Cache::new(0)).unwrap();
    let mut read = PartsRead::new(1 << 30);
    let first = of(serde_json::json!([]), &[b, a]);
    let ids = ids_of(&first.read(&rec, ALL, &mut read).unwrap());
    assert_eq!(ids, ["beta/x/0", "beta/x/1", "beta/x/2", "alpha/y/0"]);
    bytes.take();
    let edited = of(serde_json::json!([{"id": "r", "ref": "beta/x/1"}]), &[a, b]);
    let got = edited.read(&rec, NONE, &mut read).unwrap();
    assert_eq!(
        ids_of(&got),
        ["r", "alpha/y/0", "beta/x/0", "beta/x/1", "beta/x/2"]
    );
    assert_eq!((got.list[0].start, got.complete), (10, true));
    assert_eq!(bytes.take(), []);
}

/// A read that fails keeps what was read, and adds nothing: a part that doesn't decode, one whose
/// generator has no file, and parts past what the host keeps, refused before any of them is asked
/// for.
#[test]
fn a_read_of_annotations_that_fails_adds_none() {
    let s = sidecar("", 1200, &[], &[line("y/0", 30)]);
    let files = [("rec.b.jsonl", "beta"), ("rec.a.jsonl", "alpha")];
    let given = Handed::new(&s.file, serde_json::json!([]), &files);
    let mut file = s.file.clone();
    file[s.rows[1].offset as usize + s.rows[1].length as usize / 2] ^= 0x15;
    let rec = Recording::open(Arc::new(file), Cache::new(64 << 20)).unwrap();
    let mut read = PartsRead::new(1 << 30);
    let first = s.rows[0].start..s.rows[0].start + 1;
    let before = ids_of(&given.read(&rec, first.clone(), &mut read).unwrap());
    // Every part, the good ones with the bad.
    assert!(matches!(
        given.read(&rec, ALL, &mut read),
        Err(Error::Decode(_))
    ));
    assert_eq!(ids_of(&given.read(&rec, NONE, &mut read).unwrap()), before);

    let no_file = Handed::new(&s.file, serde_json::json!([]), &files[..1]);
    let whole = Recording::open(Arc::new(s.file.clone()), Cache::new(64 << 20)).unwrap();
    let says = |r: Result<AnnotationsRead<'_>, Error>| match r {
        Err(Error::Annotations(why)) => why,
        r => panic!("{:?}", r.map(|a| ids_of(&a).len())),
    };
    assert_eq!(
        says(no_file.read(&whole, ALL, &mut PartsRead::new(1 << 30))),
        "an annotation part of generator \"alpha\", which has no file in the bundle"
    );
    let two = Handed::new(
        &s.file,
        serde_json::json!([]),
        &[files[0], ("rec.z.jsonl", "beta")],
    );
    assert_eq!(
        says(two.read(&whole, NONE, &mut PartsRead::new(1 << 30))),
        "the annotation bundle holds two files of generator \"beta\""
    );

    // Room for the first part and not for every one.
    let (rec, held) = bare(&s.file);
    let mut read = PartsRead::new(2 * s.rows[0].decoded_length as usize * 3 / 2);
    let mut ask = |span: Range<i64>| {
        handed(&s.file, &held, || {
            Ok(given.read(&rec, span.clone(), &mut read)?.list.len())
        })
    };
    let (got, _) = ask(first.clone());
    let n = got.unwrap();
    assert_eq!(n, before.len());
    let (got, rounds) = ask(ALL);
    let e = got.unwrap_err();
    assert!(matches!(e, Error::Decode(DecodeError::Resource(_))), "{e}");
    assert!(rounds.is_empty(), "the table's page was read: {rounds:?}");
    assert_eq!(ask(NONE).0.unwrap(), n);
}

/// `file` with its annotation parts written `times` over.
fn parts_repeated(file: &[u8], times: usize) -> Vec<u8> {
    let footer = Footer::parse_file(file).unwrap();
    let rows = rows(file);
    let head = record::PAYLOAD_AT + 4;
    let mut out = file[..rows[0].offset as usize - head].to_vec();
    let mut table: TableWriter<PartRow> = TableWriter::new(0, Table::Parts, false);
    for mut row in std::iter::repeat_n(&rows, times).flatten().copied() {
        let from = row.offset as usize - head;
        row.offset = (out.len() + head) as u64;
        out.extend_from_slice(&file[from..][..head + row.length as usize + record::CHECK_LEN]);
        let mut due = table.push(row);
        while let Some(d) = due {
            let at = out.len() as u64;
            out.extend_from_slice(&d.record);
            due = table.placed(&d, at);
        }
    }
    while let Some(d) = table.finish_next(0) {
        let at = out.len() as u64;
        out.extend_from_slice(&d.record);
        assert!(table.placed(&d, at).is_none());
    }
    let (bundle, len) = footer.bundle.unwrap();
    let (depth, entries) = table.top().unwrap();
    let mut index = (out.len() as u64).to_le_bytes().to_vec();
    index.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&file[bundle as usize..][..len as usize]);
    let payload = &file[footer.trailer.footer_offset as usize + record::PAYLOAD_AT..];
    let u32_at = |at: usize| u32::from_le_bytes(payload[at..at + 4].try_into().unwrap()) as usize;
    let top = record::FOOTER_HEAD_LEN + u32_at(0);
    let strips = top + u32_at(4);
    let old = footer.parts.as_ref().unwrap().levels.last().unwrap().len();
    let channels = top + 12 + 2 + old * Entry::SIZE;
    index.extend([depth, entries.len() as u8]);
    entries.iter().for_each(|e| e.write(&mut index));
    index.extend_from_slice(&payload[channels..strips]);
    let mut header = footer.header.clone();
    header.annotation_parts = Some(table.count());
    let json = serde_json::to_vec(&header).unwrap();
    let end = footer.trailer.footer_len as usize - record::FRAMING;
    let bytes = record::footer_bytes(&json, &index, &payload[strips..end]).unwrap();
    record::write_footer(
        &mut out,
        0,
        &bytes,
        escapement_tickwave_format::header::Preamble::stating(&[], &[]),
    );
    out
}

/// The pages of the parts table a span meets are asked for together, then every part they list; and
/// parts that hold more once decoded than the host keeps are refused, though what their rows say
/// they decode to fits.
#[test]
fn every_page_of_the_parts_table_is_asked_for_at_once_and_what_they_list_is_bounded() {
    let s = sidecar("", 1, &[], &[line("y/0", 30)]);
    let file = parts_repeated(&s.file, 2_500);
    assert_eq!(rows(&file).len(), 5_000);
    let files = [("rec.b.jsonl", "beta"), ("rec.a.jsonl", "alpha")];
    let given = Handed::new(&file, serde_json::json!([]), &files);
    let (rec, held) = bare(&file);
    let mut read = PartsRead::new(1 << 30);
    let (got, rounds) = handed(&file, &held, || {
        let a = given.read(&rec, ALL, &mut read)?;
        Ok((ids_of(&a), a.problems.len(), a.complete))
    });
    let ids = vec!["beta/x/0".to_owned(), "alpha/y/0".to_owned()];
    assert_eq!(got.unwrap(), (ids, 4_998, true));
    assert_eq!(rounds.iter().map(Vec::len).collect::<Vec<_>>(), [2, 5_000]);

    let decoded: usize = rows(&file).iter().map(|r| r.decoded_length as usize).sum();
    let whole = Recording::open(Arc::new(file), Cache::new(0)).unwrap();
    let e = (given.read(&whole, ALL, &mut PartsRead::new(2 * decoded + 1_000))).unwrap_err();
    assert!(matches!(e, Error::Decode(DecodeError::Resource(_))), "{e}");
}

/// What the parts read hold of a later minor version is noted a part at a time, each note once,
/// with what the hand-written file and the first line hold of it.
#[test]
fn notes_name_what_each_part_read_holds_of_a_later_minor_version() {
    let plain = written(100_000, &[], Some(BTreeMap::new()));
    let footer = Footer::parse_file(&plain).unwrap();
    let id = footer.header.content_id;
    let mut lines: Vec<String> = (0..1200).map(|i| line(&format!("x/{i}"), 10 * i)).collect();
    let n = lines.len();
    for (i, key) in [(0, "colour"), (n / 2, "colour"), (n - 1, "shape")] {
        lines[i] = lines[i].replacen('{', &format!("{{\"{key}\":1,"), 1);
    }
    let first = generator_file("beta", None, id, &[]).replacen("ons/1\"", "ons/1.9\"", 1);
    let toml = format!(
        "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\ninclude = [\"rec.b.jsonl\"]\n"
    );
    let files = BTreeMap::from([
        ("rec.annotations.toml".to_owned(), toml),
        (
            "rec.b.jsonl".to_owned(),
            format!("{first}{}\n", lines.join("\n")),
        ),
    ]);
    let file = escapement_tickwave_format::bundle::bundle(&plain, &footer, files, 3).unwrap();
    assert_eq!(rows(&file).len(), 3);
    let mut given = Handed::new(&file, serde_json::json!([]), &[("rec.b.jsonl", "beta")]);
    given.files[0].1 = first;
    let rec = Recording::open(Arc::new(file), Cache::new(64 << 20)).unwrap();
    let mut read = PartsRead::new(1 << 30);
    let says = |key: &str| {
        format!(
            "rec.b.jsonl: \"tickwave-annotations/1.9\" is newer than this reader, which leaves out \
             annotation.{key}"
        )
    };
    assert_eq!(given.read(&rec, NONE, &mut read).unwrap().notes, [""; 0]);
    let start = given.read(&rec, 0..1, &mut read).unwrap().notes;
    assert_eq!(start, [says("colour")]);
    let whole = given.read(&rec, ALL, &mut read).unwrap();
    assert_eq!(whole.notes, [says("colour"), says("shape")]);
    assert_eq!((whole.list.len(), whole.problems.len()), (1200, 0));
}

/// An alias of a decoded item is given with the index it takes in the list as far as it is read: an
/// annotation left out before it, such as a ref that waits for a part, takes no place.
#[test]
fn an_aliass_place_counts_the_annotations_read_before_it() {
    let s = sidecar("", 3, &[], &[line("y/0", 30)]);
    let annotations = serde_json::json!([
        {"id": "r", "ref": "beta/x/1"}, {"id": "first", "ref": "wire/transfer/5"},
        {"id": "h", "start": 5}, {"id": "second", "ref": "wire/transfer/6"},
    ]);
    let files = [("rec.b.jsonl", "beta"), ("rec.a.jsonl", "alpha")];
    let mut given = Handed::new(&s.file, annotations, &files);
    let mut hand: serde_json::Value = serde_json::from_str(&given.hand).unwrap();
    hand["format"] = "tickwave-annotations/1.1".into();
    hand["decode"] = serde_json::json!([
        {"id": "wire", "decoder": "swd", "version": 1, "inputs": {"SWCLK": "V", "SWDIO": "V"}},
    ]);
    given.hand = hand.to_string();
    let rec = Recording::open(Arc::new(s.file), Cache::new(1 << 20)).unwrap();
    let mut read = PartsRead::new(1 << 30);
    let mut places = |span| {
        let a = given.read(&rec, span, &mut read).unwrap();
        let of = |(at, p): &(usize, annotations::Pending)| (*at, p.id.clone());
        a.pending.iter().map(of).collect::<Vec<_>>()
    };
    assert_eq!(places(NONE), [(0, "first".into()), (2, "second".into())]);
    assert_eq!(places(ALL), [(1, "first".into()), (3, "second".into())]);
}

/// A persistence view's span can name any annotation, a generated one's that no `ref` names
/// included. One that names none is a problem, once every part is read.
#[test]
fn a_persistence_span_names_a_generated_annotation_that_no_ref_does() {
    let s = sidecar("", 3, &[], &[line("y/0", 30)]);
    let files = [("rec.b.jsonl", "beta"), ("rec.a.jsonl", "alpha")];
    let mut given = Handed::new(&s.file, serde_json::json!([]), &files);
    let mut hand: serde_json::Value = serde_json::from_str(&given.hand).unwrap();
    hand["format"] = "tickwave-annotations/1.3".into();
    let over = |id: &str, span: &str| {
        serde_json::json!({
            "id": id, "anchor": "#read", "around": "-1ms..1ms", "span": span,
            "traces": [{"channel": "V"}],
        })
    };
    hand["persistence"] = serde_json::json!([over("p", "@beta/x/1"), over("q", "@beta/none")]);
    given.hand = hand.to_string();
    let rec = Recording::open(Arc::new(s.file), Cache::new(1 << 20)).unwrap();
    let mut read = PartsRead::new(1 << 30);
    let mut says = |span| given.read(&rec, span, &mut read).unwrap().problems;
    assert_eq!(says(NONE), [""; 0]);
    let whole = says(ALL);
    assert_eq!(whole.len(), 1, "{whole:?}");
    assert!(whole[0].contains("beta/none"), "{whole:?}");
}
