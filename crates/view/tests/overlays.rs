//! A recording's overlays (ANNOTATIONS.md, "Overlays"), as its sidecar declares them: from its
//! bundle, before any part is read, or from a host's sidecar in its place; their channels by
//! index, a derived one among them; and the rows a view lays out for them.

use std::collections::BTreeMap;

use escapement_tickwave_format::annotations::{Included, OverlayScale};
use escapement_tickwave_format::decode::{DecodeError, Footer};
use escapement_tickwave_format::header::{
    AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, Derived, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Bundle, Finish, WriteOptions, Writer, generator_head};
use escapement_tickwave_view::overlay::{self, RowOf};
use escapement_tickwave_view::{Cache, Recording};

mod common;

use common::Counted;

const LENGTH: i64 = 1000;

fn channel(name: &str, kind: DeclaredKind) -> DeclaredChannel {
    DeclaredChannel::new(name.into(), kind).with_source_name(name.to_lowercase())
}

/// D digital; V1 and V2 in volts and I in amps, analog; and P = I × V1, derived, last.
fn declaration() -> Declaration {
    let timebase = Ratio::integer(1000).unwrap();
    let analog = |unit: &str| {
        DeclaredKind::analog(unit.into(), Ratio::integer(100).unwrap(), AnalogCoding::F32)
    };
    Declaration::new(
        timebase,
        vec![
            channel("D", DeclaredKind::digital(false)),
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

/// Two overlays, the second naming the derived channel and P first; a third that breaks a rule,
/// left out; and a generator's file, whose lines go in parts.
fn hand(id: impl std::fmt::Display, minor: &str) -> String {
    format!(
        "format = \"tickwave-annotations/1{minor}\"\nrecording_id = \"{id}\"\n\
         include = [\"rec.dec.jsonl\"]\n\n\
         [[overlay]]\nlabel = \"Rails\"\nscale = \"shared\"\n\
         traces = [{{ channel = \"V2\", series = \"verge\" }}, {{ channel = \"V1\", dash = [2, 1] }}]\n\n\
         [[overlay]]\nscale = \"own\"\ntraces = [{{ channel = \"P\" }}, {{ channel = \"I\" }}]\n\n\
         [[overlay]]\nscale = \"own\"\ntraces = [{{ channel = \"D\" }}, {{ channel = \"I\" }}]\n"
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
        for c in 1..4 {
            w.run(c, 0, 0).unwrap();
            for k in 0..10 {
                w.sample(c, k as f32).unwrap();
            }
        }
        let finish = Finish::default().with_bundle(files.map(Bundle::Files));
        let mut file = w.take_output();
        file.extend(w.finish(LENGTH, &[LENGTH], finish).unwrap().tail);
        file
    };
    let id = Footer::parse_file(&write(None)).unwrap().header.content_id;
    write(Some(BTreeMap::from([
        ("rec.annotations.toml".into(), hand(id, minor)),
        ("rec.dec.jsonl".into(), generated(id)),
    ])))
}

/// Each overlay as (label, scale, each trace's channel, series and dash).
type Seen = (
    Option<String>,
    OverlayScale,
    Vec<(usize, Option<String>, Option<Vec<f64>>)>,
);

fn seen(o: &overlay::Overlay) -> Seen {
    let traces = (o.traces().iter())
        .map(|t| {
            (
                t.channel(),
                t.series().map(str::to_owned),
                t.dash().map(<[f64]>::to_vec),
            )
        })
        .collect();
    (o.label().map(str::to_owned), o.scale(), traces)
}

#[test]
fn the_overlays_read_from_the_bundle_by_channel_index_before_any_part() {
    let file = written(".2");
    let bytes = Counted::new(file.clone());
    let rec = Recording::open(bytes.clone(), Cache::new(1 << 24)).unwrap();
    let parts = Footer::parse_file(&file)
        .unwrap()
        .part_rows(|at, len| Ok::<_, DecodeError>(file[at as usize..][..len as usize].to_vec()))
        .unwrap();
    assert!(!parts.is_empty());
    bytes.reads.lock().unwrap().clear();
    let got = rec.overlays().unwrap();
    // V2 is 2 and V1 1; P, derived, comes after the four stored channels.
    assert_eq!(rec.channel("P"), Some(4));
    assert_eq!(
        got.iter().map(seen).collect::<Vec<_>>(),
        [
            (
                Some("Rails".into()),
                OverlayScale::Shared,
                vec![
                    (2, Some("verge".into()), None),
                    (1, None, Some(vec![2.0, 1.0]))
                ]
            ),
            (
                None,
                OverlayScale::Own,
                vec![(4, None, None), (3, None, None)]
            ),
        ]
    );
    let read = bytes.reads.lock().unwrap().clone();
    assert!(
        !parts
            .iter()
            .any(|p| read.iter().any(|r| r.start == p.offset)),
        "a part read for the overlays"
    );
    // The rows a view of every channel lays out: Rails at V1's place, the other at I's.
    let all: Vec<usize> = (0..rec.channels().len()).collect();
    assert_eq!(
        overlay::rows(&all, got.iter().map(overlay::Overlay::channels), &[]),
        [
            RowOf::Channel(0),
            RowOf::Overlay {
                overlay: 0,
                traces: vec![0, 1]
            },
            RowOf::Overlay {
                overlay: 1,
                traces: vec![0, 1]
            },
        ]
    );
}

#[test]
fn a_hosts_sidecar_gives_its_overlays_in_place_of_the_bundles() {
    let file = written(".2");
    let id = Footer::parse_file(&file).unwrap().header.content_id;
    let own = format!(
        "format = \"tickwave-annotations/1.2\"\nrecording_id = \"{id}\"\n\n\
         [[overlay]]\nscale = \"own\"\ntraces = [{{ channel = \"I\" }}, {{ channel = \"V1\" }}]\n"
    );
    let rec = common::open(&file)
        .with_sidecar(&own, &[] as &[Included<'_>])
        .unwrap();
    assert_eq!(
        rec.overlays().unwrap().iter().map(seen).collect::<Vec<_>>(),
        [(
            None,
            OverlayScale::Own,
            vec![(3, None, None), (1, None, None)]
        )]
    );
    // A host's sidecar with none takes the bundle's away.
    let none = format!("format = \"tickwave-annotations/1.2\"\nrecording_id = \"{id}\"\n");
    let rec = common::open(&file)
        .with_sidecar(&none, &[] as &[Included<'_>])
        .unwrap();
    assert_eq!(rec.overlays().unwrap(), []);
    // One that breaks a rule is left out and named, as a bundle's is.
    let broken = own.replace("\"V1\"", "\"D\"");
    let rec = common::open(&file)
        .with_sidecar(&broken, &[] as &[Included<'_>])
        .unwrap();
    assert_eq!(rec.overlays().unwrap(), []);
    let named = rec.markers_left_out();
    assert!(
        named.len() == 1
            && named[0].contains("overlay 1: \"D\" is not an analog or derived channel"),
        "{named:?}"
    );
}

#[test]
fn a_sidecar_of_minor_version_1_holds_none() {
    let rec = common::open(&written(".1"));
    assert_eq!(rec.overlays().unwrap(), []);
}

/// A dashed band's columns are those whose middles a dash holds: 2 on and 1 off from 0 keeps two
/// columns of every three. Over dashes shorter than a column, a zero dash or gap, and patterns
/// that aren't dashes, each column is as testing its middle against every run says.
#[test]
fn a_dashed_bands_columns_are_those_whose_middles_a_dash_holds() {
    let kept = overlay::dash_columns(7, &[2.0, 1.0]);
    assert_eq!(kept, [true, true, false, true, true, false, true]);
    let patterns: [&[f64]; 8] = [
        &[2.0, 1.0],
        &[3.5, 1.25, 0.5, 2.0],
        &[0.4, 0.3],
        &[0.0, 2.0, 3.0, 1.0],
        &[1.0, 0.0],
        &[],
        &[-1.0, 2.0],
        &[f64::NAN, 1.0],
    ];
    for pattern in patterns {
        for columns in [0, 1, 7, 64, 1000] {
            let runs = overlay::dash_runs(0.0, columns as f64, pattern, std::iter::empty());
            let every: Vec<bool> = (0..columns)
                .map(|x| {
                    let mid = x as f64 + 0.5;
                    runs.iter().any(|&(a, b)| a <= mid && mid < b)
                })
                .collect();
            let kept = overlay::dash_columns(columns, pattern);
            assert_eq!(kept, every, "{pattern:?} over {columns}");
        }
    }
}
