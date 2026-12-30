//! Merging recordings, each expected value worked by hand from FORMAT.md's mapping: every channel
//! keeps its source's ticks, and source tick `k` of channel c of input j lies at merged tick
//! `origin_s + floor((k + offset_c) × m_s)`, the origin `A_j − base + floor(origin × s_j R / R_j)`
//! and `m_s` the source's ticks in merged ticks. Edges and samples are read on the merged axis.

use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::Arc;

use escapement_tickwave_format::annotations;
use escapement_tickwave_format::decode::{BlockChannel, Footer, Index, from_memory};
use escapement_tickwave_format::encode::{Options, encode};
use escapement_tickwave_format::header::{ChannelKind, DerivedHeader, Header, Kept};
use escapement_tickwave_format::model::{
    Analog, Break, Channel, ChannelData, Derived, Digital, Exact, IntCoding, Offset, Ratio,
    Recording, Sample, Samples, Shaping, Source, SourceFormat,
};
use escapement_tickwave_format::verify::verify;
use escapement_tickwave_import::convert::{Pass, Progress, Step};
use escapement_tickwave_import::merge::{
    Anchor, Error, Input, InputSettings, Merged, Note, Place, Settings, expected, merge,
    merged_timebase,
};
use escapement_tickwave_import::recording::read;

struct Quiet;

/// A .tickwave's bytes, its stem, and the sidecar beside it.
type File<'a> = (Vec<u8>, &'a str, Option<BTreeMap<String, String>>);
/// A channel's edges, and an analog channel's samples as (tick, value), by channel.
type Items = (Vec<Vec<i64>>, Vec<Vec<(i64, Sample)>>);
/// A resolved annotation: id, start, end, channels, and whether it keeps a measure.
type Resolved = (String, i64, Option<i64>, Vec<String>, bool);
/// The same with its measure's channel.
type Measured = (String, i64, Option<i64>, Vec<String>, Option<String>);

impl Progress for Quiet {
    fn start(&self, _: Pass<'_>, _: u64) -> Step {
        Arc::new(|_| {})
    }
}

fn digital(name: &str, initial: bool, edges: Vec<i64>, end: i64) -> Channel {
    Channel {
        name: name.into(),
        source_name: name.to_lowercase(),
        source: 0,
        data: ChannelData::Digital(Digital {
            initial,
            end,
            count: edges.len() as u64,
            edges: Box::new(edges.into_iter()),
            gaps: Vec::new(),
        }),
        shaping: Shaping::default(),
    }
}

fn source(format: &str, timebase: Ratio) -> Source {
    Source::new(SourceFormat::Other(format.into()), timebase)
}

/// An analyser at 500 MHz over 1,000 ticks: CLK rises at 100 and falls at 200. Its source states
/// its files, begin and converter, which a merge keeps.
fn analyser() -> Recording {
    let timebase = Ratio::integer(500_000_000).unwrap();
    Recording {
        timebase,
        length: 1_000,
        channels: vec![digital("CLK", false, vec![100, 200], 1_000)],
        derived: Vec::new(),
        sources: vec![Source {
            files: vec!["digital_0.bin".into()],
            begin_s: Some(0.5),
            converter: Some("the analyser's converter".into()),
            ..source("analyser", timebase)
        }],
    }
}

/// A probe at 96 MHz over 300 ticks: its own CLK, high from tick 0, flipping at 10, 20 and 30, and
/// a current I sampled every 3/2 ticks, 200 samples valued 0 to 199.
fn probe() -> Recording {
    let timebase = Ratio::integer(96_000_000).unwrap();
    Recording {
        timebase,
        length: 300,
        channels: vec![
            digital("CLK", true, vec![10, 20, 30], 300),
            Channel {
                name: "I".into(),
                source_name: "i".into(),
                source: 0,
                data: ChannelData::Analog(Analog {
                    unit: "A".into(),
                    first: 0,
                    period: Ratio::new(3, 2).unwrap(),
                    count: 200,
                    breaks: Vec::new(),
                    significant: None,
                    samples: Samples::F32(Box::new((0..200).map(|i| i as f32))),
                    lost_before: 0,
                    lost_after: 0,
                    phase: None,
                }),
                shaping: Shaping::default(),
            },
        ],
        derived: Vec::new(),
        sources: vec![source("probe", timebase)],
    }
}

fn file(recording: Recording) -> Vec<u8> {
    encode(recording, &{
        let mut o = Options::default();
        o.level = 3;
        o
    })
    .unwrap()
}

/// Merges `files`, each a .tickwave with its stem and sidecar, as `settings` say, and checks the
/// merge against them as `tickwave verify` does.
fn run(files: &[File<'_>], settings: &Settings) -> Result<(Vec<u8>, Merged), Error> {
    let open = || -> Result<Vec<Input>, Error> {
        files
            .iter()
            .map(|(bytes, stem, sidecar)| {
                let mut input = Input::read(Arc::new(bytes.clone()), *stem)?;
                if input.bundled.is_none() {
                    input.bundled = sidecar.clone();
                }
                Ok(input)
            })
            .collect()
    };
    let mut out = Cursor::new(Vec::new());
    let merged = merge(&open, settings, &Quiet, &mut out)?;
    let out = out.into_inner();
    let against = files
        .iter()
        .map(|(b, ..)| read(Arc::new(b.clone())).unwrap().1)
        .collect();
    verify(&out[..], expected(&merged.header, against)?)
        .unwrap_or_else(|e| panic!("the merge does not map back to its inputs: {e}"));
    Ok((out, merged))
}

fn settings(inputs: Vec<InputSettings>) -> Settings {
    Settings {
        inputs,
        level: 3,
        ..Settings::default()
    }
}

fn aligned(ticks: &str) -> InputSettings {
    InputSettings {
        align: Some(ticks.into()),
        ..InputSettings::default()
    }
}

/// Each channel's edges, and each analog channel's samples as (tick, value), on the merged axis.
fn items(file: &[u8]) -> (Header, Items) {
    let index = Index::of_file(file).unwrap();
    let head = &index.footer;
    let n = head.header.channels.len();
    let (mut edges, mut samples) = (vec![Vec::new(); n], vec![Vec::new(); n]);
    for c in 0..n {
        for block in index.channel_blocks(file, c).unwrap() {
            match block.data {
                BlockChannel::Digital { edges: e, .. } => edges[c].extend(e),
                BlockChannel::Analog {
                    first_index,
                    values,
                } => {
                    samples[c].extend(values.iter().enumerate().map(|(k, v)| {
                        (head.sample_axis_tick(c, first_index + k as u64).unwrap(), v)
                    }))
                }
            }
        }
    }
    (index.footer.header, (edges, samples))
}

fn kepts(h: &Header) -> Vec<(i64, i64)> {
    h.channels
        .iter()
        .map(|c| {
            let k = c
                .shaping
                .kept
                .expect("a merged channel states its kept span");
            (k.from, k.to)
        })
        .collect()
}

fn digital_of(h: &Header, c: usize) -> (bool, i64, Vec<(i64, i64, bool)>) {
    let ChannelKind::Digital {
        initial, end, gaps, ..
    } = &h.channels[c].data
    else {
        panic!("{} is digital", h.channels[c].name)
    };
    (
        *initial,
        *end,
        gaps.iter().map(|g| (g.from, g.to, g.level)).collect(),
    )
}

fn origins(h: &Header) -> Vec<(i64, Option<i64>)> {
    h.sources.iter().map(|s| (s.origin, s.align)).collect()
}

#[test]
fn two_rates_merge_at_their_least_common_multiple() {
    // 500 MHz = 2^8 5^9 and 96 MHz = 2^11 3 5^6: the multiple is 2^11 3 5^9 = 12 GHz.
    let tb = merged_timebase(&[
        Ratio::integer(500_000_000).unwrap(),
        Ratio::integer(96_000_000).unwrap(),
    ])
    .unwrap();
    assert_eq!(tb, Ratio::integer(12_000_000_000).unwrap());
    // 3/2 and 5/4 have 15/2; 6/4 reduces to 3/2 first.
    assert_eq!(
        merged_timebase(&[Ratio::new(3, 2).unwrap(), Ratio::new(5, 4).unwrap()]).unwrap(),
        Ratio::new(15, 2).unwrap()
    );
    assert_eq!(
        merged_timebase(&[Ratio::new(6, 4).unwrap()]).unwrap(),
        Ratio::new(3, 2).unwrap()
    );
    let err = merged_timebase(&[
        Ratio::integer((1 << 52) + 1).unwrap(),
        Ratio::integer((1 << 52) - 1).unwrap(),
    ])
    .unwrap_err();
    assert!(err.to_string().contains("past 2^53"), "{err}");
    // One rate alone is its own multiple, and is held to 2^53 as well.
    assert_eq!(
        merged_timebase(&[Ratio::integer(1 << 53).unwrap()])
            .unwrap_err()
            .to_string(),
        "the inputs tick 9007199254740992/1: their least common multiple is past 2^53"
    );

    let inputs = [
        (file(analyser()), "analyser", None),
        (file(probe()), "probe", None),
    ];
    let (out, merged) = run(&inputs, &settings(vec![])).unwrap();
    let (h, (edges, samples)) = items(&out);
    assert_eq!(h.timebase, tb);
    let names: Vec<(&str, u32)> = h
        .channels
        .iter()
        .map(|c| (c.name.as_str(), c.source))
        .collect();
    // The probe's CLK takes its stem: the analyser's has the name.
    assert_eq!(names, [("CLK", 0), ("probe/CLK", 1), ("I", 1)]);
    // m of 24 and 125: the analyser's 1,000 ticks are 24,000 merged ones, the probe's 300 are
    // 37,500. Every channel keeps its own source's ticks and is kept whole in them.
    assert_eq!(
        (h.m(0), h.m(1)),
        (
            Some(Ratio::integer(24).unwrap()),
            Some(Ratio::integer(125).unwrap())
        )
    );
    assert_eq!(h.length, 37_500);
    assert_eq!(kepts(&h), [(0, 1_000), (0, 300), (0, 300)]);
    assert_eq!(edges[0], [2_400, 4_800]);
    assert_eq!(edges[1], [1_250, 2_500, 3_750]);
    assert_eq!(digital_of(&h, 0), (false, 1_000, vec![]));
    assert_eq!(digital_of(&h, 1), (true, 300, vec![]));
    // The current keeps its period of 3/2 source ticks. Sample i's place is 1.5 i source ticks
    // exactly, which maps to the axis before any floor: sample 1 at floor(187.5) = 187, not at 125
    // times its place's whole tick; sample 199 at floor(125 x 298.5) = 37,312.
    let ChannelKind::Analog { period, first, .. } = &h.channels[2].data else {
        panic!()
    };
    assert_eq!((*period, *first), (Ratio::new(3, 2).unwrap(), 0));
    assert_eq!(samples[2][1], (187, Sample::F32(1.0)));
    assert_eq!(samples[2][2], (375, Sample::F32(2.0)));
    assert_eq!(samples[2][199], (37_312, Sample::F32(199.0)));
    // Each source is kept whole, its origin and align restated.
    assert_eq!(origins(&h), [(0, None), (0, None)]);
    let a = &h.sources[0];
    assert_eq!(
        (
            a.format.as_str(),
            a.files.as_slice(),
            a.begin_s,
            a.timebase,
            a.converter.as_deref()
        ),
        (
            "analyser",
            &["digital_0.bin".to_owned()][..],
            Some(0.5),
            Ratio::integer(500_000_000).unwrap(),
            Some("the analyser's converter")
        )
    );
    // Another recording than either input, and the same one again.
    for (bytes, ..) in &inputs {
        assert_ne!(
            Footer::parse_file(bytes).unwrap().header.content_id,
            h.content_id
        );
    }
    let (again, _) = run(&inputs, &settings(vec![])).unwrap();
    assert_eq!(again, out);
    assert!(merged.notes.is_empty(), "{:?}", merged.notes);
    // Its statements map back to its inputs.
    let against = inputs
        .iter()
        .map(|(b, ..)| read(Arc::new(b.clone())).unwrap().1)
        .collect();
    let rebuilt = expected(&h, against).unwrap();
    assert_eq!(verify(&out[..], rebuilt).unwrap().content_id, h.content_id);
}

#[test]
fn an_alignment_moves_its_inputs_channels_and_the_start_follows_the_earliest() {
    let inputs = [
        (file(analyser()), "analyser", None),
        (file(probe()), "probe", None),
    ];
    // Later: the probe 1,000 merged ticks on. Its source's origin says so; its channels keep
    // their ticks and spans, and the axis before its start is outside its data.
    let (out, _) = run(
        &inputs,
        &settings(vec![InputSettings::default(), aligned("1000")]),
    )
    .unwrap();
    let (h, (edges, samples)) = items(&out);
    assert_eq!(h.length, 38_500);
    assert_eq!(kepts(&h), [(0, 1_000), (0, 300), (0, 300)]);
    assert_eq!(edges[1], [2_250, 3_500, 4_750]);
    assert_eq!(digital_of(&h, 1), (true, 300, vec![]));
    assert_eq!(samples[2][0].0, 1_000);
    assert_eq!(origins(&h), [(0, None), (1_000, Some(1_000))]);
    // Earlier: the probe 500 merged ticks before the analyser. The recording starts with it, so
    // the analyser's tick 0 lies 500 in.
    let (out, _) = run(
        &inputs,
        &settings(vec![InputSettings::default(), aligned("-500")]),
    )
    .unwrap();
    let (h, (edges, samples)) = items(&out);
    assert_eq!(h.length, 37_500);
    assert_eq!(kepts(&h), [(0, 1_000), (0, 300), (0, 300)]);
    assert_eq!(edges[0], [2_900, 5_300]);
    assert_eq!(digital_of(&h, 0), (false, 1_000, vec![]));
    assert_eq!(edges[1], [1_250, 2_500, 3_750]);
    assert_eq!(samples[2][0].0, 0);
    assert_eq!(origins(&h), [(500, None), (0, Some(-500))]);
    // An alignment as a time at the merged rate: 1 ns is 12 ticks at 12 GHz.
    let (out, _) = run(
        &inputs,
        &settings(vec![InputSettings::default(), aligned("1 ns")]),
    )
    .unwrap();
    assert_eq!(origins(&items(&out).0), [(0, None), (12, Some(12))]);
    // A merge offset of 10 of its own source's ticks earlier on I alone, 1,250 merged ticks: I
    // starts the recording, and both sources' tick 0 lie 1,250 in.
    let s = Settings {
        offsets: vec![("I".into(), "-10".into())],
        ..settings(vec![])
    };
    let (out, _) = run(&inputs, &s).unwrap();
    let (h, (edges, samples)) = items(&out);
    assert_eq!(kepts(&h), [(0, 1_000), (0, 300), (0, 300)]);
    assert_eq!(edges[0], [3_650, 6_050]);
    assert_eq!(samples[2][0].0, 0);
    assert_eq!(h.channels[2].shaping.offset.as_ref().unwrap().ticks, -10);
    assert_eq!(origins(&h), [(1_250, None), (1_250, None)]);
    assert_eq!(h.length, 38_750);
    // The offset is on the source's grid: 1,200 merged ticks are 9.6 of the probe's.
    let s = Settings {
        offsets: vec![("I".into(), "-100 ns".into())],
        ..settings(vec![])
    };
    let err = run(&inputs, &s).err().unwrap().to_string();
    assert_eq!(
        err,
        r#"I: "-100 ns" is -9.600 source ticks, more than 0.01 of a source tick off the grid"#
    );
}

/// A conversion at 500 MHz of D (edges 100, 300, 500, 700) and E (150, 450) over 1,000 ticks,
/// with D moved 10 earlier and E kept from 200 to 800 of the capture's ticks: D starts the
/// recording, so the source's tick 0 lies 10 in, and E is high from 200, after its edge at 150.
fn shaped() -> Vec<u8> {
    use escapement_tickwave_import::convert::{self, Settings as ConvertSettings};
    let timebase = Ratio::integer(500_000_000).unwrap();
    let open = || {
        Ok(Recording {
            timebase,
            length: 1_000,
            channels: vec![
                digital("D", false, vec![100, 300, 500, 700], 1_000),
                digital("E", false, vec![150, 450], 1_000),
            ],
            derived: Vec::new(),
            sources: vec![source("shaped", timebase)],
        })
    };
    let mut out = Cursor::new(Vec::new());
    convert::convert(
        &open,
        &ConvertSettings {
            level: 3,
            offsets: vec![("D".into(), "-10".into())],
            keeps: vec![("E".into(), Some("200".into()), Some("800".into()))],
            ..ConvertSettings::default()
        },
        &Quiet,
        &mut out,
    )
    .unwrap();
    out.into_inner()
}

#[test]
fn offsets_and_keeps_compose_with_an_input_moved_and_cut() {
    let s = shaped();
    let h = Footer::parse_file(&s).unwrap().header;
    assert_eq!(h.sources[0].origin, 10);
    assert_eq!(
        kepts(&h),
        [(0, 1_000), (200, 800)],
        "the input as worked out"
    );
    // At 12 GHz, an m of 24. D moved 2 more of its source's ticks; E kept from 300 to 700 of its
    // input's ticks, inside its own 210..810 there: source ticks 290 to 690.
    let merge_settings = Settings {
        offsets: vec![("D".into(), "2".into())],
        keeps: vec![("E".into(), Some("300".into()), Some("700".into()))],
        ..settings(vec![])
    };
    let (out, _) = run(
        &[(s, "shaped", None), (file(probe()), "probe", None)],
        &merge_settings,
    )
    .unwrap();
    let (h, (edges, _)) = items(&out);
    // D's offset: -10 + 2 = -8 source ticks, its kind kept. The probe starts at 0, so the base
    // is 0.
    let d = &h.channels[0];
    assert_eq!(
        d.shaping.offset,
        Some(Offset::new(-8, Offset::DELAY.into()))
    );
    // D: kept whole; its edges at 240 + 24 (t - 8).
    assert_eq!(kepts(&h)[..2], [(0, 1_000), (290, 690)]);
    assert_eq!(edges[0], [2_448, 7_248, 12_048, 16_848]);
    assert_eq!(digital_of(&h, 0), (false, 1_000, vec![]));
    // E: from its source tick 290, high there since its edge at 150; its edge at 450 lies at
    // 240 + 24 x 450 = 11,040.
    assert_eq!(edges[1], [11_040]);
    assert_eq!(digital_of(&h, 1), (true, 690, vec![]));
    assert!(h.channels[1].shaping.offset.is_none());
    // The source's origin, 24 x 10, after no alignment and a base of 0.
    assert_eq!(origins(&h), [(240, None), (0, None)]);
    assert_eq!(h.length, 37_500);
}

/// A merged input: the analyser and the probe, the probe 1,000 ticks later at 12 GHz and its CLK
/// one more of its own ticks, 125 merged ones.
fn merged_input() -> Vec<u8> {
    let s = Settings {
        offsets: vec![("probe/CLK".into(), "1".into())],
        ..settings(vec![InputSettings::default(), aligned("1000")])
    };
    run(
        &[
            (file(analyser()), "analyser", None),
            (file(probe()), "probe", None),
        ],
        &s,
    )
    .unwrap()
    .0
}

#[test]
fn a_merged_input_joins_its_sources_and_its_offsets_and_aligns_scale_and_add() {
    let m = merged_input();
    let h = Footer::parse_file(&m).unwrap().header;
    assert_eq!(kepts(&h), [(0, 1_000), (0, 300), (0, 300)]);
    // C at 36 GHz: the multiple is 36 GHz, so M's ticks are 3 merged ones. M aligned 900 later,
    // its probe/CLK moved 2 more of its source's ticks.
    let tb = Ratio::integer(36_000_000_000).unwrap();
    let c = Recording {
        timebase: tb,
        length: 3_000,
        channels: vec![digital("X", false, vec![10], 3_000)],
        derived: Vec::new(),
        sources: vec![source("third", tb)],
    };
    let s = Settings {
        offsets: vec![("probe/CLK".into(), "2".into())],
        ..settings(vec![aligned("900")])
    };
    let (out, _) = run(&[(m, "m", None), (file(c), "third", None)], &s).unwrap();
    let (h, (edges, _)) = items(&out);
    assert_eq!(h.timebase, tb);
    let names: Vec<&str> = h.channels.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["CLK", "probe/CLK", "I", "X"]);
    // M's two sources, then C's: origins 3 x origin + 900, aligns 3 x align + 900.
    assert_eq!(
        origins(&h),
        [(900, Some(900)), (3_900, Some(3_900)), (0, None)]
    );
    assert_eq!(
        h.channels.iter().map(|c| c.source).collect::<Vec<_>>(),
        [0, 1, 1, 2]
    );
    // probe/CLK's offset: 1 + 2 = 3 of its source's ticks; the spans stay its own.
    assert_eq!(h.channels[1].shaping.offset.as_ref().unwrap().ticks, 3);
    assert_eq!(kepts(&h), [(0, 1_000), (0, 300), (0, 300), (0, 3_000)]);
    // The probe's m is 36 GHz over 96 MHz, 375: its CLK's edges at 3,900 + 375 (t + 3).
    assert_eq!(h.m(1), Some(Ratio::integer(375).unwrap()));
    assert_eq!(edges[1], [8_775, 12_525, 16_275]);
    assert_eq!(h.length, 117_525);
    // Each source's m follows from the timebases: 36 GHz over 500 MHz is 72.
    assert_eq!(h.m(0), Some(Ratio::integer(72).unwrap()));
}

/// A verge-like input: V and I as integer codes, and P their product.
fn verge(stem_v: &str) -> Recording {
    let timebase = Ratio::integer(96_000_000).unwrap();
    let int = |den| IntCoding::new(32, false).with_scale(Exact::new(1, den));
    let analog = |name: &str, coding: IntCoding, values: Vec<u64>| Channel {
        name: name.into(),
        source_name: name.to_lowercase(),
        source: 0,
        data: ChannelData::Analog(Analog {
            unit: "V".into(),
            first: 0,
            period: Ratio::integer(960).unwrap(),
            count: values.len() as u64,
            breaks: Vec::new(),
            significant: Some(4),
            samples: Samples::U64(coding, Box::new(values.into_iter())),
            lost_before: 0,
            lost_after: 0,
            phase: None,
        }),
        shaping: Shaping::default(),
    };
    Recording {
        timebase,
        length: 9_600,
        channels: vec![
            analog(stem_v, int(1000), vec![3300, 3301, 3302]),
            analog("I", int(1_000_000_000), vec![10, 20, 30]),
        ],
        derived: vec![Derived::multiply("P", "W", "I", stem_v)],
        sources: vec![source("verge-energy", timebase)],
    }
}

/// ANNOTATIONS.md, "Merging": a derived channel's name in a line follows the name the merge gives
/// it, as any channel's does, and a line on every channel names it too. Where the merge leaves the
/// derived channel out, so does the line.
#[test]
fn a_line_on_a_derived_channel_follows_its_name() {
    let sidecar = || {
        let lines = [
            r#"{"id":"on-p","start":10,"channels":["P"]}"#,
            r#"{"id":"on-both","start":20,"channels":["P","V"]}"#,
            r#"{"id":"on-all","start":30}"#,
        ];
        let id = Footer::parse_file(&file(verge("V")))
            .unwrap()
            .header
            .content_id;
        let head =
            format!(r#"{{"format":"tickwave-annotations/1","source":"g","recording_id":"{id}"}}"#);
        let text = format!("{head}\n{}\n", lines.join("\n"));
        Some(std::collections::BTreeMap::from([(
            "rec.g.jsonl".to_owned(),
            text,
        )]))
    };
    let a = file(verge("V"));
    let two = [(a.clone(), "one", sidecar()), (a.clone(), "two", sidecar())];
    let channels = |out: &[u8]| -> Vec<(String, Vec<String>)> {
        let footer = Footer::parse_file(out).unwrap();
        let mut found = Vec::new();
        footer
            .each_generated_line(from_memory(out), |source, line| {
                let line: serde_json::Value = serde_json::from_str(line).unwrap();
                let names = serde_json::from_value(line["channels"].clone()).unwrap();
                let id = line["id"].as_str().unwrap();
                found.push((format!("{source}/{id}"), names));
                Ok::<_, escapement_tickwave_format::decode::DecodeError>(())
            })
            .unwrap();
        found
    };
    let line = |id: &str, names: &[&str]| {
        (
            id.to_owned(),
            names.iter().map(|n| n.to_string()).collect::<Vec<_>>(),
        )
    };
    let one = [
        line("g/on-p", &["P"]),
        line("g/on-both", &["P", "V"]),
        line("g/on-all", &["V", "I", "P"]),
    ];
    let (out, _) = run(&two, &settings(vec![])).unwrap();
    let renamed = [
        line("two-g/on-p", &["two/P"]),
        line("two-g/on-both", &["two/P", "two/V"]),
        line("two-g/on-all", &["two/V", "two/I", "two/P"]),
    ];
    assert_eq!(channels(&out), [&one[..], &renamed].concat());
    // The second's V alone: no P over it.
    let only_v = settings(vec![
        InputSettings::default(),
        InputSettings {
            channels: vec![("V".into(), Some("V2".into()))],
            ..InputSettings::default()
        },
    ]);
    let (out, merged) = run(&two, &only_v).unwrap();
    let kept = [
        line("two-g/on-both", &["V2"]),
        line("two-g/on-all", &["V2"]),
    ];
    assert_eq!(channels(&out), [&one[..], &kept].concat());
    let said: Vec<String> = merged.notes.iter().map(|n| n.to_string()).collect();
    assert!(
        said.contains(
            &"input 2 (two): 1 generated annotation left out: none of their channels is taken"
                .to_owned()
        ),
        "{said:?}"
    );
}

#[test]
fn names_clash_apart_and_derived_channels_follow_their_operands() {
    // Two inputs named alike: the second's default names take its stem, and a third clash on
    // the same stem takes `-2`.
    let a = file(verge("V"));
    let (out, merged) = run(
        &[
            (a.clone(), "verge", None),
            (a.clone(), "verge", None),
            (a.clone(), "verge", None),
        ],
        &settings(vec![]),
    )
    .unwrap();
    let h = Footer::parse_file(&out).unwrap().header;
    let names: Vec<&str> = h.channels.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        names,
        ["V", "I", "verge/V", "verge/I", "verge-2/V", "verge-2/I"]
    );
    // Each input's P carried, its operands renamed with them and its own name made unique.
    let derived: Vec<(&str, [&str; 2])> = h
        .derived
        .iter()
        .map(|d| {
            (
                d.name.as_str(),
                [d.operands[0].as_str(), d.operands[1].as_str()],
            )
        })
        .collect();
    assert_eq!(
        derived,
        [
            ("P", ["I", "V"]),
            ("verge/P", ["verge/I", "verge/V"]),
            ("verge-2/P", ["verge-2/I", "verge-2/V"])
        ]
    );
    assert!(merged.notes.is_empty());
    // Codings come over as the inputs have them.
    assert!(matches!(
        h.channels[2].coding(),
        Some(escapement_tickwave_format::header::AnalogCoding::Int(_))
    ));
    // An explicit name that another channel has is refused.
    let explicit = settings(vec![
        InputSettings::default(),
        InputSettings {
            align: None,
            stretch: None,
            anchor: None,
            derived: Vec::new(),
            channels: vec![
                ("V".into(), Some("I".into())),
                ("I".into(), Some("J".into())),
            ],
        },
    ]);
    let err = run(
        &[(a.clone(), "one", None), (a.clone(), "two", None)],
        &explicit,
    )
    .err()
    .unwrap();
    assert_eq!(
        err.to_string(),
        "input 2 (two): \"I\" is the name of another channel of the merge"
    );
    // P left out: its operand I not taken, then its operands moved apart.
    let only_v = settings(vec![
        InputSettings::default(),
        InputSettings {
            align: None,
            stretch: None,
            anchor: None,
            derived: Vec::new(),
            channels: vec![("V".into(), Some("V2".into()))],
        },
    ]);
    let (out, merged) = run(
        &[(a.clone(), "one", None), (a.clone(), "two", None)],
        &only_v,
    )
    .unwrap();
    assert_eq!(Footer::parse_file(&out).unwrap().header.derived.len(), 1);
    assert_eq!(
        merged
            .notes
            .iter()
            .map(|n| n.to_string())
            .collect::<Vec<_>>(),
        ["input 2 (two): derived channel P left out: its operand I is not taken"]
    );
    let apart = Settings {
        offsets: vec![("two/V".into(), "8".into())],
        ..settings(vec![])
    };
    let (out, merged) = run(
        &[(a.clone(), "one", None), (a.clone(), "two", None)],
        &apart,
    )
    .unwrap();
    assert_eq!(Footer::parse_file(&out).unwrap().header.derived.len(), 1);
    assert_eq!(
        merged
            .notes
            .iter()
            .map(|n| n.to_string())
            .collect::<Vec<_>>(),
        ["input 2 (two): derived channel P left out: its operands I and V are moved or cut apart"]
    );
    // An alignment moves both, and P stays.
    let (out, _) = run(
        &[(a.clone(), "one", None), (a, "two", None)],
        &settings(vec![InputSettings::default(), aligned("100")]),
    )
    .unwrap();
    assert_eq!(Footer::parse_file(&out).unwrap().header.derived.len(), 2);
}

/// A derived channel comes under the name given for it, or not at all, and the annotations naming
/// it follow. A name another channel has, or a channel the input hasn't, is refused.
#[test]
fn a_derived_channel_takes_a_new_name_or_is_left_out() {
    let a = file(verge("V"));
    let two = [(a.clone(), "one", None), (a, "two", None)];
    let given = |derived: &[(&str, Option<&str>)]| {
        let derived = (derived.iter())
            .map(|(own, new)| (own.to_string(), new.map(str::to_owned)))
            .collect();
        let named = InputSettings {
            derived,
            ..InputSettings::default()
        };
        run(&two, &settings(vec![named]))
    };
    let names = |out: &[u8]| -> Vec<String> {
        let header = Footer::parse_file(out).unwrap().header;
        header.derived.iter().map(|d| d.name.clone()).collect()
    };
    let (out, merged) = given(&[("P", Some("Load"))]).unwrap();
    assert_eq!(names(&out), ["Load", "P"]);
    assert!(merged.notes.is_empty());
    let (out, merged) = given(&[("P", None)]).unwrap();
    assert_eq!(names(&out), ["P"]);
    assert!(merged.notes.is_empty(), "left out as asked");
    let refused = |given| match given {
        Err(why) => format!("{why}"),
        Ok(_) => panic!("merged"),
    };
    assert_eq!(
        refused(given(&[("P", Some("I"))])),
        "input 1 (one): \"I\" is the name of another channel of the merge"
    );
    assert_eq!(
        refused(given(&[("Q", None)])),
        "input 1 (one) has no channel \"Q\"; it has [\"P\"]"
    );
    assert_eq!(
        refused(given(&[("P", None), ("P", Some("Q"))])),
        "input 1 (one): channel \"P\" is taken twice"
    );
}

#[test]
fn every_refusal_says_plainly_what_it_refuses() {
    let a = || (file(analyser()), "analyser", None);
    let p = || (file(probe()), "probe", None);
    let refused =
        |files: &[File<'_>], s: &Settings| run(files, s).err().expect("refused").to_string();
    assert_eq!(
        refused(&[a()], &settings(vec![])),
        "a merge takes at least two recordings; 1 given"
    );
    assert_eq!(
        refused(&[a(), p()], &settings(vec![InputSettings::default(); 3])),
        "settings for input 3, but 2 inputs"
    );
    let take = |channels: Vec<(&str, Option<&str>)>| InputSettings {
        align: None,
        stretch: None,
        anchor: None,
        derived: Vec::new(),
        channels: channels
            .into_iter()
            .map(|(n, m)| (n.to_owned(), m.map(str::to_owned)))
            .collect(),
    };
    assert_eq!(
        refused(&[a(), p()], &settings(vec![take(vec![("X", None)])])),
        "input 1 (analyser) has no channel \"X\"; it has [\"CLK\"]"
    );
    assert_eq!(
        refused(
            &[a(), p()],
            &settings(vec![take(vec![("CLK", None), ("CLK", Some("C2"))])])
        ),
        "input 1 (analyser): channel \"CLK\" is taken twice"
    );
    // A merged input whose probe source would keep nothing.
    assert_eq!(
        refused(
            &[(merged_input(), "m", None), p()],
            &settings(vec![take(vec![("CLK", None)])])
        ),
        "input 1 (m): its source 1 (probe) keeps no channel; take at least one of its channels"
    );
    let with = |f: &dyn Fn(&mut Settings)| {
        let mut s = settings(vec![]);
        f(&mut s);
        s
    };
    assert_eq!(
        refused(
            &[a(), p()],
            &with(&|s| s.offsets = vec![("Y".into(), "1".into())])
        ),
        "an offset for \"Y\": the merge has no channel by that name; it has [\"CLK\", \"probe/CLK\", \"I\"]"
    );
    assert_eq!(
        refused(
            &[a(), p()],
            &with(&|s| s.offsets = vec![("I".into(), "1".into()), ("I".into(), "2".into())])
        ),
        "\"I\" is given an offset twice"
    );
    assert_eq!(
        refused(
            &[a(), p()],
            &with(&|s| s.units = vec![("CLK".into(), "V".into())])
        ),
        "a unit for CLK: it is digital"
    );
    // An offset is in the channel's source's ticks: 1 ns at 96 MHz is 0.096 of one.
    assert_eq!(
        refused(
            &[a(), p()],
            &with(&|s| s.offsets = vec![("I".into(), "1 ns".into())])
        ),
        "I: \"1 ns\" is 0.096 source ticks, more than 0.01 of a source tick off the grid"
    );
    assert_eq!(
        refused(
            &[a(), p()],
            &with(&|s| s.offsets = vec![("I".into(), "1 parsec".into())])
        ),
        "I: \"1 parsec\": unknown unit \"parsec\""
    );
    assert_eq!(
        refused(
            &[a(), p()],
            &with(&|s| s.offsets = vec![("I".into(), "9007199254740992".into())])
        ),
        "I: 9007199254740992 ticks is past 2^53"
    );
    assert_eq!(
        refused(
            &[a(), p()],
            &with(&|s| s.keeps = vec![("CLK".into(), Some("500".into()), Some("400".into()))])
        ),
        "CLK: kept from tick 500 to 400: its from must come before its to"
    );
    assert_eq!(
        refused(
            &[a(), p()],
            &with(&|s| s.keeps = vec![("CLK".into(), Some("2000".into()), None)])
        ),
        "CLK: kept from tick 2000 to the end, which leaves nothing of the ticks its input holds, 0 to 1000"
    );
    // Rates whose multiple is past 2^53.
    let rate = |n: u64| {
        let tb = Ratio::integer(n).unwrap();
        (
            file(Recording {
                timebase: tb,
                length: 10,
                channels: vec![digital("A", false, vec![], 10)],
                derived: Vec::new(),
                sources: vec![source("r", tb)],
            }),
            "r",
            None,
        )
    };
    // Rates whose multiple is past 2^53 merge at the fastest of them, the slower's ticks a ratio
    // of its.
    let (out, _) = run(
        &[rate((1 << 52) - 1), rate((1 << 52) + 1)],
        &settings(vec![]),
    )
    .unwrap();
    let h = Footer::parse_file(&out).unwrap().header;
    assert_eq!(h.timebase, Ratio::integer((1 << 52) + 1).unwrap());
    assert_eq!(
        (h.m(0), h.m(1)),
        (Ratio::new((1 << 52) + 1, (1 << 52) - 1), Some(Ratio::ONE))
    );
    // A break at the place of the sample before it: samples at places 0 and 1.5, the run after
    // starting at tick 1 and phase 1/2, so at 1.5 too. Each channel keeps its source's places, so
    // a merge at twice the rate keeps the break on its sample before, at merged tick 3. At a
    // period of 1, samples at 0 and 1 and the run at 1: merged tick 2.
    for (period, phase, merged) in [(Ratio::new(3, 2).unwrap(), 1, 3), (Ratio::ONE, 0, 2)] {
        let tb = Ratio::integer(1_000).unwrap();
        let broken = Recording {
            timebase: tb,
            length: 10,
            channels: vec![Channel {
                name: "W".into(),
                source_name: "w".into(),
                source: 0,
                data: ChannelData::Analog(Analog {
                    unit: String::new(),
                    first: 0,
                    period,
                    count: 3,
                    breaks: vec![Break {
                        index: 2,
                        tick: 1,
                        lost: 0,
                        phase,
                    }],
                    significant: None,
                    samples: Samples::F32(Box::new([0.0, 1.0, 2.0].into_iter())),
                    lost_before: 0,
                    lost_after: 0,
                    phase: None,
                }),
                shaping: Shaping::default(),
            }],
            derived: Vec::new(),
            sources: vec![source("w", tb)],
        };
        let (out, _) = run(&[(file(broken), "w", None), rate(2_000)], &settings(vec![])).unwrap();
        let (h, (_, samples)) = items(&out);
        let ChannelKind::Analog { breaks, .. } = &h.channels[0].data else {
            panic!()
        };
        assert_eq!(
            breaks.iter().map(|b| (b.index, b.tick)).collect::<Vec<_>>(),
            [(2, 1)],
            "{period:?}"
        );
        assert_eq!(
            samples[0].iter().map(|(t, _)| *t).collect::<Vec<_>>(),
            [0, merged, merged],
            "{period:?}"
        );
    }
    // A 1 Hz input beside a 2^20 Hz one: each of its ticks is 2^20 merged ones, and its period
    // of 2^40 stays in its own ticks, 2^60 merged ticks apart.
    let slow = |period: u64| {
        let tb = Ratio::ONE;
        file(Recording {
            timebase: tb,
            length: 10,
            channels: vec![Channel {
                name: "S".into(),
                source_name: "s".into(),
                source: 0,
                data: ChannelData::Analog(Analog {
                    unit: String::new(),
                    first: 0,
                    period: Ratio::integer(period).unwrap(),
                    count: 1,
                    breaks: Vec::new(),
                    significant: None,
                    samples: Samples::F32(Box::new([0.0].into_iter())),
                    lost_before: 0,
                    lost_after: 0,
                    phase: None,
                }),
                shaping: Shaping::default(),
            }],
            derived: Vec::new(),
            sources: vec![source("slow", tb)],
        })
    };
    let (out, _) = run(
        &[(slow(1 << 40), "slow", None), rate(1 << 20)],
        &settings(vec![]),
    )
    .unwrap();
    let h = Footer::parse_file(&out).unwrap().header;
    let ChannelKind::Analog { period, .. } = &h.channels[0].data else {
        panic!()
    };
    assert_eq!(
        (*period, h.m(0)),
        (Ratio::integer(1 << 40).unwrap(), Ratio::integer(1 << 20))
    );
    // A rate of 2^30 Hz beside one of 1/2^30 Hz: their multiple is 2^30 Hz, within 2^53, but each
    // of the slow input's ticks is 2^60 merged ticks.
    let tiny = Ratio::new(1, 1 << 30).unwrap();
    let crawl = file(Recording {
        timebase: tiny,
        length: 10,
        channels: vec![digital("C", false, vec![], 10)],
        derived: Vec::new(),
        sources: vec![source("crawl", tiny)],
    });
    assert_eq!(
        refused(&[rate(1 << 30), (crawl, "crawl", None)], &settings(vec![])),
        "input 2: a tick of it, or of a source of it, would be a ratio of merged ticks with a term past 2^53"
    );
    // A merge offset that puts I's end past 2^53, at 12 GHz and then at the fastest rate, 500
    // MHz, where the probe's tick is 125/24 merged ones: floor(9,007,199,254,740,300 x 125 / 24).
    assert_eq!(
        refused(
            &[a(), p()],
            &with(&|s| s.offsets = vec![("I".into(), "9007199254740000".into())])
        ),
        "the merged recording would run to tick 46912496118439062, past 2^53"
    );
}

/// A 1 kHz recording of one digital channel S over 10 ticks, with nothing in it but what its
/// header states: S's offset of `ticks` of `kind`, and its source's align. The source's origin is
/// `-ticks`, so that S starts the recording.
fn declared(kind: &str, ticks: i64, align: Option<i64>) -> Vec<u8> {
    use escapement_tickwave_format::header::{
        Declaration, DeclaredChannel, DeclaredKind, SourceHeader,
    };
    use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
    let tb = Ratio::integer(1_000).unwrap();
    let declaration = Declaration::new(
        tb,
        vec![
            DeclaredChannel::new("S".into(), DeclaredKind::digital(false))
                .with_source_name("s".into())
                .with_shaping(
                    Shaping::default()
                        .with_offset(Some(Offset::new(ticks, kind.into())))
                        .with_kept(Some(Kept { from: 0, to: 10 })),
                ),
        ],
        vec![{
            let mut s = SourceHeader::new(SourceFormat::Other("s".into()), tb);
            (s.origin, s.align) = (-ticks, align);
            s
        }],
    )
    .with_overview_shift(4);
    let mut w = Writer::new(declaration, WriteOptions::default()).unwrap();
    let mut out = w.take_output();
    out.extend(w.finish(10, &[10], Finish::default()).unwrap().tail);
    out
}

#[test]
fn an_offset_of_another_kind_than_delay_takes_no_merge_offset() {
    let skewed = |kind: &str| declared(kind, 2, None);
    let s = Settings {
        offsets: vec![("S".into(), "1".into())],
        ..settings(vec![])
    };
    let err = run(
        &[(skewed("skew"), "s", None), (file(analyser()), "a", None)],
        &s,
    )
    .err()
    .unwrap();
    assert_eq!(
        err.to_string(),
        "S: its input states a \"skew\" offset, which the merge's own offset can't add to"
    );
    // A kind it doesn't move keeps, in its source's ticks as it was.
    let (out, _) = run(
        &[(skewed("skew"), "s", None), (file(analyser()), "a", None)],
        &settings(vec![]),
    )
    .unwrap();
    let h = Footer::parse_file(&out).unwrap().header;
    assert_eq!(
        h.channels[0].shaping.offset,
        Some(Offset::new(2, "skew".into()))
    );
}

#[test]
fn ticks_past_2_53_on_the_way_to_the_merged_recording_are_refused() {
    let refused =
        |files: &[File<'_>], s: &Settings| run(files, s).err().expect("refused").to_string();
    let a = || (file(analyser()), "analyser", None);
    // Beside the analyser, each of S's ticks is 500,000 merged ones: its source's origin of
    // -2^50, or an align of 2^50, is past 2^53 merged ticks. S's offset of 2^50 stays in its
    // source's ticks.
    assert_eq!(
        refused(
            &[(declared("delay", 1 << 50, None), "s", None), a()],
            &settings(vec![])
        ),
        "input 1's source 0's origin: -562949953421312000000 ticks is past 2^53"
    );
    assert_eq!(
        refused(
            &[(declared("delay", 2, Some(1 << 50)), "s", None), a()],
            &settings(vec![])
        ),
        "input 1's source 0's align: 562949953421312000000 ticks is past 2^53"
    );
    // Its input offset and the merge's add to 2^53 source ticks.
    let s = Settings {
        offsets: vec![("S".into(), "4503599627370496".into())],
        ..settings(vec![])
    };
    assert_eq!(
        refused(&[(declared("delay", 1 << 52, None), "s", None), a()], &s),
        "S's offset: 9007199254740992 ticks is past 2^53"
    );
    // The analyser's CLK moved almost 2^53 earlier and the probe aligned almost 2^53 later: CLK
    // starts the recording, so the probe lies twice that in.
    let s = Settings {
        offsets: vec![("CLK".into(), "-9007199254740000".into())],
        ..settings(vec![InputSettings::default(), aligned("9007199254740000")])
    };
    assert_eq!(
        refused(&[a(), (file(probe()), "probe", None)], &s),
        "input 2's move: 18014398509480000 ticks is past 2^53"
    );
    // The check: a header merged from S with an offset of 2, origin -2 and no align, given an S
    // whose origin is -2^50 or align 2^50, recovers 500,000 x 2^50 or so. The header states
    // the offset itself.
    let small = declared("delay", 2, None);
    let (out, _) = run(&[(small, "s", None), a()], &settings(vec![])).unwrap();
    let h = Footer::parse_file(&out).unwrap().header;
    let against = |s: Vec<u8>| -> Vec<Recording> {
        [s, file(analyser())]
            .iter()
            .map(|b| read(Arc::new(b.clone())).unwrap().1)
            .collect()
    };
    let check = |s: Vec<u8>| expected(&h, against(s)).err().unwrap().to_string();
    assert_eq!(
        check(declared("delay", 1 << 50, None)),
        "input 1's move: 562949953421311000000 ticks is past 2^53"
    );
    assert_eq!(
        check(declared("delay", 2, Some(1 << 50))),
        "input 1's align: -562949953421312000000 ticks is past 2^53"
    );
    // And a recording ticking 1/2^47 Hz given where a merge at 2^13 Hz had one at 1 Hz: the lcm
    // still holds, but each of its ticks would be 2^60 merged ticks.
    let at = |tb: Ratio| {
        file(Recording {
            timebase: tb,
            length: 10,
            channels: vec![digital("C", false, vec![], 10)],
            derived: Vec::new(),
            sources: vec![source("c", tb)],
        })
    };
    let fast = at(Ratio::integer(1 << 13).unwrap());
    let (out, _) = run(
        &[(fast.clone(), "fast", None), (at(Ratio::ONE), "slow", None)],
        &settings(vec![]),
    )
    .unwrap();
    let h = Footer::parse_file(&out).unwrap().header;
    let against = [fast, at(Ratio::new(1, 1 << 47).unwrap())]
        .iter()
        .map(|b| read(Arc::new(b.clone())).unwrap().1)
        .collect();
    assert_eq!(
        expected(&h, against).err().unwrap().to_string(),
        "input 2: a tick of it, or of a source of it, would be a ratio of merged ticks with a term past 2^53"
    );
}

/// A merged recording's header naming a channel of a kind this version doesn't know, as a later
/// version may write, is refused when checked against its inputs: what the channel holds can't
/// follow from them as this version reads them.
#[test]
fn a_channel_of_a_kind_this_version_doesnt_know_is_refused_against_the_inputs() {
    let (a, b) = (file(analyser()), file(probe()));
    let (out, _) = run(
        &[(a.clone(), "analyser", None), (b.clone(), "probe", None)],
        &settings(vec![]),
    )
    .unwrap();
    let mut h = Footer::parse_file(&out).unwrap().header;
    let against = || {
        [&a, &b]
            .iter()
            .map(|f| read(Arc::new((*f).clone())).unwrap().1)
            .collect()
    };
    expected(&h, against()).unwrap();
    let name = h.channels[0].name.clone();
    h.channels[0].data = ChannelKind::Other {
        kind: "events".into(),
    };
    assert_eq!(
        expected(&h, against()).err().unwrap().to_string(),
        format!("channel {name} is of kind events, which this version doesn't know")
    );
}

/// A sidecar bundled as a recorder bundles it: generator `dec`'s annotations, at the input's
/// ticks, as the writer writes them, then `text_lines` (a time with a unit, say), and `hand`, more
/// of the hand-written file.
fn bundle_of(
    recording: Recording,
    lines: &[serde_json::Value],
    text_lines: &[&str],
    hand: Option<&str>,
) -> Vec<u8> {
    let bytes = encode(recording, &{
        let mut o = Options::default();
        o.level = 3;
        o
    })
    .unwrap();
    let footer = Footer::parse_file(&bytes).unwrap();
    let files = sidecar_of(footer.header.content_id, lines, text_lines, hand);
    escapement_tickwave_format::bundle::bundle(&bytes, &footer, files, 3).unwrap()
}

/// Generator `dec`'s file and a hand-written file that includes it, for the recording `id`:
/// `lines` as the writer writes them, then `text_lines`, and `hand`, more of the hand-written file.
fn sidecar_of(
    id: escapement_tickwave_format::header::ContentId,
    lines: &[serde_json::Value],
    text_lines: &[&str],
    hand: Option<&str>,
) -> BTreeMap<String, String> {
    let mut jsonl = escapement_tickwave_format::writer::generator_file(
        "dec",
        None,
        id,
        &lines.iter().map(|l| l.to_string()).collect::<Vec<_>>(),
    );
    for line in text_lines {
        jsonl.push_str(line);
        jsonl.push('\n');
    }
    let mut toml = format!(
        "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\ninclude = [\"in.dec.jsonl\"]\n"
    );
    if let Some(hand) = hand {
        toml.push_str(hand);
    }
    BTreeMap::from([
        ("in.annotations.toml".to_owned(), toml),
        ("in.dec.jsonl".to_owned(), jsonl),
    ])
}

/// The annotation files `file` bundles, each generator file's lines joined from its parts.
fn bundled(file: &[u8]) -> Option<BTreeMap<String, String>> {
    Footer::parse_file(file)
        .unwrap()
        .read_sidecar(from_memory(file))
        .unwrap()
        .map(|s| s.files)
}

#[test]
fn generated_annotations_come_over_mapped_and_hand_written_ones_are_counted() {
    use serde_json::json;
    let a = bundle_of(
        analyser(),
        &[json!({"id": "edge/100", "kind": "edge", "start": 100, "end": 200, "channels": ["CLK"]})],
        &[],
        None,
    );
    let p = bundle_of(
        probe(),
        &[
            // Every channel of the probe: its CLK and I under their merged names.
            json!({"id": "all/10", "start": 10}),
            json!({"id": "two/20", "start": 20, "end": 30, "channels": ["CLK", "I"],
                   "measure": {"channel": "CLK", "what": "rate"}}),
            // On a channel the merge leaves out, and a measure on it.
            json!({"id": "clk/40", "start": 40, "channels": ["CLK"]}),
            json!({"id": "i/50", "start": 50, "end": 60, "channels": ["I"],
                   "measure": {"channel": "CLK", "what": "rate"}}),
        ],
        // A time with a unit at the probe's rate: 125 ns is 12 of its ticks.
        &[r#"{"id": "late/12", "start": "125 ns", "channels": ["I"]}"#],
        Some(
            "\n[[annotation]]\nid = \"by-hand\"\nstart = 5\n\n[[annotation]]\nid = \"also\"\nstart = 6\n\
             \n[[decode]]\nid = \"a\"\n\n[[decode]]\nid = \"b\"\n\n[[persistence]]\nid = \"eye\"\n",
        ),
    );
    // The probe takes only I, aligned 1,000 later.
    let s = Settings {
        stem: "merged".into(),
        ..settings(vec![
            InputSettings::default(),
            InputSettings {
                align: Some("1000".into()),
                stretch: None,
                anchor: None,
                derived: Vec::new(),
                channels: vec![("I".into(), None)],
            },
        ])
    };
    let (out, merged) = run(&[(a, "analyser", None), (p, "my probe", None)], &s).unwrap();
    let h = Footer::parse_file(&out).unwrap().header;
    let files = bundled(&out).expect("bundled");
    assert_eq!(
        files.keys().collect::<Vec<_>>(),
        [
            "merged.annotations.toml",
            "merged.dec.jsonl",
            "merged.my_probe-dec.jsonl"
        ]
    );
    let included: Vec<_> = files
        .iter()
        .filter(|(n, _)| n.ends_with(".jsonl"))
        .map(|(name, text)| escapement_tickwave_format::annotations::Included { name, text })
        .collect();
    let resolved = escapement_tickwave_format::annotations::resolve(
        &files["merged.annotations.toml"],
        &included,
        &h,
        Some("merged.tickwave"),
    )
    .unwrap()
    .annotations;
    let got: Vec<Resolved> = resolved
        .iter()
        .map(|a| {
            (
                a.id.clone(),
                a.start,
                a.end,
                a.channels.clone(),
                a.measure.is_some(),
            )
        })
        .collect();
    let s = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    // The analyser's at 24 t; the probe's at 125 t + 1,000, its generator renamed, whitespace in
    // its stem as `_`.
    assert_eq!(
        got,
        [
            (
                "dec/edge/100".into(),
                2_400,
                Some(4_800),
                s(&["CLK"]),
                false
            ),
            ("my_probe-dec/all/10".into(), 2_250, None, s(&["I"]), false),
            (
                "my_probe-dec/two/20".into(),
                3_500,
                Some(4_750),
                s(&["I"]),
                false
            ),
            (
                "my_probe-dec/i/50".into(),
                7_250,
                Some(8_500),
                s(&["I"]),
                false
            ),
            ("my_probe-dec/late/12".into(), 2_500, None, s(&["I"]), false),
        ]
    );
    let notes: Vec<String> = merged.notes.iter().map(|n| n.to_string()).collect();
    // Its files in name order: the hand-written one, then the generator's.
    assert_eq!(
        notes,
        [
            "input 1 (analyser): 1 generated annotation carried",
            "input 2 (my probe): 2 hand-written annotations left out, since their times are the input's",
            "input 2 (my probe): 2 decoders, 1 persistence view left out: add what you need to the merge again",
            "input 2: generator dec renamed my_probe-dec, since an earlier input's has its name",
            "input 2 (my probe): 4 generated annotations carried",
            "input 2 (my probe): 1 generated annotation left out: none of their channels is taken",
        ]
    );
    // Without annotations to carry, nothing is bundled.
    let (out, _) = run(
        &[
            (file(analyser()), "analyser", None),
            (file(probe()), "probe", None),
        ],
        &settings(vec![]),
    )
    .unwrap();
    assert!(bundled(&out).is_none());
}

/// Each annotation the bundle of `file`, whose header is `h`, resolves to.
fn resolved_in(file: &[u8], h: &Header) -> Vec<Measured> {
    let files = bundled(file).expect("bundled");
    let toml = files
        .keys()
        .find(|n| n.ends_with(".annotations.toml"))
        .unwrap();
    let included: Vec<_> = files
        .iter()
        .filter(|(n, _)| n.ends_with(".jsonl"))
        .map(|(name, text)| escapement_tickwave_format::annotations::Included { name, text })
        .collect();
    escapement_tickwave_format::annotations::resolve(&files[toml], &included, h, None)
        .unwrap()
        .annotations
        .into_iter()
        .map(|a| {
            (
                a.id,
                a.start,
                a.end,
                a.channels,
                a.measure.map(|m| m.channel),
            )
        })
        .collect()
}

#[test]
fn annotations_follow_renamed_channels_and_what_stays_behind_is_noted() {
    use serde_json::json;
    let a = bundle_of(
        analyser(),
        &[json!({"id": "a/100", "start": 100})],
        &[],
        None,
    );
    // The probe's CLK, with a measure on it, and two lines that don't read: no JSON, and a time
    // in an unknown unit. No part holds such a line, so they come in a sidecar beside it.
    let p = file(probe());
    let beside = sidecar_of(
        Footer::parse_file(&p).unwrap().header.content_id,
        &[
            json!({"id": "c/10", "start": 10, "end": 20, "channels": ["CLK"],
                 "measure": {"channel": "CLK", "what": "rate"}}),
        ],
        &["not json", r#"{"id": "far", "start": "1 parsec"}"#],
        None,
    );
    // The probe twice under one stem: its CLK is probe/CLK, then probe-2/CLK, and its generator
    // probe-dec, then probe-2-dec.
    let (out, merged) = run(
        &[
            (a, "analyser", None),
            (p.clone(), "probe", Some(beside.clone())),
            (p.clone(), "probe", Some(beside)),
        ],
        &settings(vec![]),
    )
    .unwrap();
    let h = Footer::parse_file(&out).unwrap().header;
    let s = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    // In the order of the generators' first annotations, which the merge takes input by input.
    assert_eq!(
        resolved_in(&out, &h),
        [
            ("dec/a/100".into(), 2_400, None, s(&["CLK"]), None),
            (
                "probe-dec/c/10".into(),
                1_250,
                Some(2_500),
                s(&["probe/CLK"]),
                Some("probe/CLK".into())
            ),
            (
                "probe-2-dec/c/10".into(),
                1_250,
                Some(2_500),
                s(&["probe-2/CLK"]),
                Some("probe-2/CLK".into())
            ),
        ]
    );
    let notes: Vec<String> = merged.notes.iter().map(|n| n.to_string()).collect();
    assert_eq!(
        notes,
        [
            "input 1 (analyser): 1 generated annotation carried",
            "input 2: generator dec renamed probe-dec, since an earlier input's has its name",
            "input 2 (probe): 1 generated annotation carried",
            "input 2 (probe): 2 generated annotations left out for breaking ANNOTATIONS.md's rules: \
             dec/(no id): expected ident at line 1 column 2; dec/far: start: \"1 parsec\": unknown \
             unit \"parsec\"",
            "input 3: generator dec renamed probe-2-dec, since an earlier input's has its name",
            "input 3 (probe): 1 generated annotation carried",
            "input 3 (probe): 2 generated annotations left out for breaking ANNOTATIONS.md's rules: \
             dec/(no id): expected ident at line 1 column 2; dec/far: start: \"1 parsec\": unknown \
             unit \"parsec\"",
        ]
    );

    // The probe kept to its first 100 ticks, so the analyser's end, 24,000, ends the recording:
    // a span from the probe's 150 to 250 ends there, and a point at 250 lies past it. A point at
    // 2^60 lies past the probe's own end, 300, and a span to there ends at it. No part holds a tick
    // past 2^53, so the lines come in a sidecar beside it.
    let p = file(probe());
    let beside = sidecar_of(
        Footer::parse_file(&p).unwrap().header.content_id,
        &[
            json!({"id": "span/150", "start": 150, "end": 250}),
            json!({"id": "point/250", "start": 250}),
        ],
        &[
            r#"{"id": "far/2-60", "start": 1152921504606846976}"#,
            r#"{"id": "long/160", "start": 160, "end": 1152921504606846976}"#,
        ],
        None,
    );
    let s_keep = Settings {
        keeps: vec![
            ("probe/CLK".into(), None, Some("100".into())),
            ("I".into(), None, Some("100".into())),
        ],
        ..settings(vec![])
    };
    let (out, merged) = run(
        &[
            (file(analyser()), "analyser", None),
            (p, "probe", Some(beside)),
        ],
        &s_keep,
    )
    .unwrap();
    let h = Footer::parse_file(&out).unwrap().header;
    assert_eq!(h.length, 24_000);
    assert_eq!(
        resolved_in(&out, &h),
        [
            (
                "dec/span/150".into(),
                18_750,
                Some(24_000),
                s(&["probe/CLK", "I"]),
                None
            ),
            (
                "dec/long/160".into(),
                20_000,
                Some(24_000),
                s(&["probe/CLK", "I"]),
                None
            )
        ]
    );
    let notes: Vec<String> = merged.notes.iter().map(|n| n.to_string()).collect();
    assert_eq!(
        notes,
        [
            "input 2 (probe): 2 generated annotations carried",
            "input 2 (probe): 1 generated annotation left out: they lie past the merged recording's end",
            "input 2 (probe): 1 generated annotation left out for breaking ANNOTATIONS.md's rules: \
             dec/far/2-60: starts at or past the length, 300"
        ]
    );

    // A sidecar's generator file read past blank lines before its head, and a file whose head is
    // of another format, which is no generator's and no hand-written file either.
    let files = bundled(&bundle_of(
        analyser(),
        &[json!({"id": "e/100", "start": 100, "channels": ["CLK"]})],
        &[],
        None,
    ))
    .unwrap();
    let dec = &files["in.dec.jsonl"];
    let (head, rest) = dec.split_once('\n').unwrap();
    let with_head = |edit: &dyn Fn(&mut serde_json::Value)| {
        let mut head: serde_json::Value = serde_json::from_str(head).unwrap();
        edit(&mut head);
        format!("{head}\n{rest}")
    };
    let mut sidecar = files.clone();
    sidecar.insert(
        "in.blank.jsonl".into(),
        format!("\n  \n{}", with_head(&|h| h["source"] = "blank".into())),
    );
    sidecar.insert(
        "in.other.jsonl".into(),
        with_head(&|h| {
            h["source"] = "other".into();
            h["format"] = "tickwave-annotations/9".into();
        }),
    );
    let (out, merged) = run(
        &[
            (file(analyser()), "analyser", Some(sidecar)),
            (file(probe()), "probe", None),
        ],
        &settings(vec![]),
    )
    .unwrap();
    let h = Footer::parse_file(&out).unwrap().header;
    let ids: Vec<String> = resolved_in(&out, &h).into_iter().map(|a| a.0).collect();
    assert_eq!(ids, ["blank/e/100", "dec/e/100"]);
    let notes: Vec<String> = merged.notes.iter().map(|n| n.to_string()).collect();
    assert_eq!(
        notes,
        [
            "input 1 (analyser): its sidecar's in.other.jsonl does not read, and is left out",
            "input 1 (analyser): 2 generated annotations carried",
        ]
    );
}

#[test]
fn a_sidecar_given_beside_an_input_comes_over_as_a_bundled_one_does() {
    use serde_json::json;
    let input = bundle_of(
        analyser(),
        &[json!({"id": "edge/100", "start": 100, "channels": ["CLK"]})],
        &[],
        None,
    );
    let files = bundled(&input).unwrap();
    let (out, _) = run(
        &[
            (file(analyser()), "analyser", Some(files)),
            (file(probe()), "probe", None),
        ],
        &settings(vec![]),
    )
    .unwrap();
    let files = bundled(&out).unwrap();
    let jsonl = &files["merged.dec.jsonl"];
    assert!(jsonl.contains(r#""start":2400"#), "{jsonl}");
}

#[test]
fn expected_refuses_inputs_that_do_not_fit_the_header() {
    let inputs = [
        (file(analyser()), "analyser", None),
        (file(probe()), "probe", None),
    ];
    let (out, _) = run(
        &inputs,
        &settings(vec![InputSettings::default(), aligned("1000")]),
    )
    .unwrap();
    let h = Footer::parse_file(&out).unwrap().header;
    let recordings = || -> Vec<Recording> {
        inputs
            .iter()
            .map(|(b, ..)| read(Arc::new(b.clone())).unwrap().1)
            .collect()
    };
    // The inputs swapped: the order check names both.
    let mut swapped = recordings();
    swapped.swap(0, 1);
    let err = expected(&h, swapped).err().unwrap();
    assert_eq!(
        err.to_string(),
        "input 1's source 0 is probe [], but the merged recording's source 0 is analyser \
         [digital_0.bin], its tick 0 at 0.5 s: the recordings are given in another order than \
         the merge's, or another recording"
    );
    // Two inputs alike but for when their capture began: swapped, only begin_s tells them apart.
    let later = || {
        let mut r = analyser();
        r.sources[0].begin_s = Some(0.7);
        r
    };
    let twins = [file(analyser()), file(later())];
    let (out2, _) = run(
        &[
            (twins[0].clone(), "early", None),
            (twins[1].clone(), "late", None),
        ],
        &settings(vec![]),
    )
    .unwrap();
    let h2 = Footer::parse_file(&out2).unwrap().header;
    let swapped: Vec<Recording> = twins
        .iter()
        .rev()
        .map(|b| read(Arc::new(b.clone())).unwrap().1)
        .collect();
    assert_eq!(
        expected(&h2, swapped).err().unwrap().to_string(),
        "input 1's source 0 is analyser [digital_0.bin], its tick 0 at 0.7 s, but the merged \
         recording's source 0 is analyser [digital_0.bin], its tick 0 at 0.5 s: the recordings \
         are given in another order than the merge's, or another recording"
    );
    let mut one = recordings();
    one.pop();
    assert_eq!(
        expected(&h, one).err().unwrap().to_string(),
        "the recordings given hold 1 sources, and the merged recording 2"
    );
    // The header changed: an origin, an align, a kept span.
    let changed = |edit: &dyn Fn(&mut Header)| {
        let mut h = h.clone();
        edit(&mut h);
        expected(&h, recordings()).err().map(|e| e.to_string())
    };
    // The probe's origin a tick later, or its align a tick less: each rebuilds, since any merged
    // tick is a place for a source's tick 0, but not to what the file states.
    for edit in [
        &(|h: &mut Header| h.sources[1].origin = 1_001) as &dyn Fn(&mut Header),
        &|h: &mut Header| h.sources[1].align = Some(999),
    ] {
        let mut edited = h.clone();
        edit(&mut edited);
        let rebuilt = expected(&edited, recordings()).unwrap();
        assert_eq!(
            verify(&out[..], rebuilt).unwrap_err().to_string(),
            "source 1: the format, timebase, origin, align or stretch differs"
        );
    }
    assert_eq!(
        changed(&|h| h.channels[1].source_name = "nothing".into()),
        Some("channel probe/CLK: input 2 has no channel \"nothing\" of its source 0".into())
    );
    assert_eq!(
        changed(&|h| h.timebase = Ratio::integer(24_000_000_000).unwrap()),
        Some("the merged recording ticks 24000000000/1, neither 12000000000/1, the least common multiple of the recordings' rates, nor 500000000/1, the fastest of them".into())
    );
    // The fastest rate is a merge's other axis: the check takes it, and rebuilds a recording
    // the file does not hold.
    let mut fastest = h.clone();
    fastest.timebase = Ratio::integer(500_000_000).unwrap();
    assert!(verify(&out[..], expected(&fastest, recordings()).unwrap()).is_err());
    // A kept span moved by a source tick rebuilds, but not to what the file holds.
    let mut moved = h.clone();
    moved.channels[1].shaping.kept = Some(Kept { from: 1, to: 300 });
    let rebuilt = expected(&moved, recordings()).unwrap();
    assert_eq!(
        verify(&out[..], rebuilt).unwrap_err().to_string(),
        "channel probe/CLK: the offset, the kept span or the levels differ"
    );
}

#[test]
fn a_merged_file_with_an_edge_moved_does_not_verify() {
    let inputs = [
        (file(analyser()), "analyser", None),
        (file(probe()), "probe", None),
    ];
    let (out, _) = run(&inputs, &settings(vec![])).unwrap();
    let (header, mut recording) = read(Arc::new(out.clone())).unwrap();
    // The same header's statements, CLK's second edge one of its source's ticks later.
    if let ChannelData::Digital(d) = &mut recording.channels[0].data {
        let edges = std::mem::replace(&mut d.edges, Box::new(std::iter::empty()));
        d.edges = Box::new(edges.map(|t| if t == 200 { 201 } else { t }));
    }
    let tampered = encode(recording, &{
        let mut o = Options::default();
        o.level = 3;
        o.analog = header.channels.iter().map(|c| c.coding()).collect();
        o
    })
    .unwrap();
    let against = inputs
        .iter()
        .map(|(b, ..)| read(Arc::new(b.clone())).unwrap().1)
        .collect();
    let h = Footer::parse_file(&tampered).unwrap().header;
    let err = verify(&tampered[..], expected(&h, against).unwrap()).unwrap_err();
    assert_eq!(
        err.to_string(),
        "channel CLK: edge at source tick 201 differs"
    );
}

#[test]
fn a_keep_is_in_its_inputs_time_inside_its_own_span_and_on_its_samples_grid() {
    let inputs = || {
        [
            (file(analyser()), "analyser", None),
            (file(probe()), "probe", None),
        ]
    };
    // 0.2 us at the analyser's 500 MHz is 100 of its ticks, not 0.2 us at 12 GHz.
    let s = Settings {
        keeps: vec![("CLK".into(), Some("0.2us".into()), None)],
        ..settings(vec![])
    };
    let (out, _) = run(&inputs(), &s).unwrap();
    assert_eq!(kepts(&items(&out).0)[0], (100, 1_000));
    // A keep reaching past the channel's end keeps to its end: the analyser's 1,000 ticks.
    let s = Settings {
        keeps: vec![("CLK".into(), Some("500".into()), Some("5000".into()))],
        ..settings(vec![])
    };
    let (out, _) = run(&inputs(), &s).unwrap();
    let h = items(&out).0;
    assert_eq!(kepts(&h)[0], (500, 1_000));
    assert_eq!(digital_of(&h, 0).1, 1_000);
    // I kept from tick 1: sample 1, at its place 1.5, is the first kept, and keeps its place:
    // the cut starts the run at tick 1 and phase 1/2, and nothing moves forward.
    let s = Settings {
        keeps: vec![("I".into(), Some("1".into()), None)],
        ..settings(vec![])
    };
    let (out, _) = run(&inputs(), &s).unwrap();
    let (h, (_, samples)) = items(&out);
    assert_eq!(kepts(&h)[2], (1, 300));
    assert_eq!(samples[2][0], (187, Sample::F32(1.0)));
    let ChannelKind::Analog { first, phase, .. } = &h.channels[2].data else {
        panic!()
    };
    assert_eq!((*first, *phase), (1, Ratio::new(1, 2)));
    // A keep reaching before an input channel's own span keeps only its span: E is its
    // input's from 210, its source's from 200.
    let s = Settings {
        keeps: vec![("E".into(), Some("100".into()), None)],
        ..settings(vec![])
    };
    let (out, _) = run(
        &[(shaped(), "shaped", None), (file(probe()), "probe", None)],
        &s,
    )
    .unwrap();
    assert_eq!(kepts(&items(&out).0)[1], (200, 800));
}

/// An input at the analyser's rate over 100 ticks: V has a sample every 10 ticks from 30, 4 of
/// them, with 3 lost before the first, at 0, 10 and 20, and 3 after the last, at 70, 80 and 90.
/// D is digital. Each states `kept` where one is given for V.
fn lossy(kept: Option<Kept>) -> Vec<u8> {
    let timebase = Ratio::integer(500_000_000).unwrap();
    let mut d = digital("D", false, vec![], 100);
    d.shaping = Shaping::default().with_kept(kept.map(|_| Kept { from: 0, to: 100 }));
    file(Recording {
        timebase,
        length: 100,
        channels: vec![
            d,
            Channel {
                name: "V".into(),
                source_name: "v".into(),
                source: 0,
                data: ChannelData::Analog(Analog {
                    unit: "V".into(),
                    first: 30,
                    period: Ratio::integer(10).unwrap(),
                    count: 4,
                    breaks: Vec::new(),
                    significant: None,
                    samples: Samples::F32(Box::new((0..4).map(|i| i as f32))),
                    lost_before: 3,
                    lost_after: 3,
                    phase: None,
                }),
                shaping: Shaping::default().with_kept(kept),
            },
        ],
        derived: Vec::new(),
        sources: vec![source("lossy", timebase)],
    })
}

/// A merge that starts at a channel's cut states only the lost samples in its span, whether the
/// merge cut the channel or its input states a span the losses reach out of.
#[test]
fn a_merge_states_the_lost_samples_in_a_channels_span() {
    let v_only = InputSettings {
        channels: vec![("V".into(), None)],
        ..InputSettings::default()
    };
    let clk = ("CLK".into(), Some("50".into()), None);
    for (kept, keeps) in [
        (
            None,
            vec![
                clk.clone(),
                ("V".into(), Some("5".into()), Some("85".into())),
            ],
        ),
        (Some(Kept { from: 5, to: 85 }), vec![clk]),
    ] {
        let s = Settings {
            keeps,
            ..settings(vec![InputSettings::default(), v_only.clone()])
        };
        let inputs = [
            (file(analyser()), "analyser", None),
            (lossy(kept), "lossy", None),
        ];
        let (out, _) = run(&inputs, &s).unwrap_or_else(|e| panic!("{kept:?}: {e}"));
        let (h, (_, samples)) = items(&out);
        assert_eq!(kepts(&h), [(50, 1_000), (5, 85)], "{kept:?}");
        let ChannelKind::Analog {
            lost_before,
            lost_after,
            ..
        } = &h.channels[1].data
        else {
            panic!()
        };
        assert_eq!((*lost_before, *lost_after), (2, 1), "{kept:?}");
        // The merged recording starts at V's tick 5.
        let at: Vec<i64> = samples[1].iter().map(|s| s.0).collect();
        assert_eq!(at, [25, 35, 45, 55], "{kept:?}");
    }
}

#[test]
fn an_input_keeps_its_edges_at_its_tick_0_moved_or_not() {
    let pulse = || {
        let tb = Ratio::integer(96_000_000).unwrap();
        Recording {
            timebase: tb,
            length: 100,
            channels: vec![digital("P", false, vec![0, 0, 40], 100)],
            derived: Vec::new(),
            sources: vec![source("pulse", tb)],
        }
    };
    let inputs = [
        (file(pulse()), "pulse", None),
        (file(analyser()), "analyser", None),
    ];
    let (out, _) = run(&inputs, &settings(vec![])).unwrap();
    let (h, (edges, _)) = items(&out);
    assert_eq!(edges[0], [0, 0, 5_000]);
    assert_eq!(digital_of(&h, 0), (false, 100, vec![]));
    // Aligned 10 later: the axis before the source's tick 0 is outside its data, so the pulse
    // at that tick stays, 10 in.
    let (out, _) = run(&inputs, &settings(vec![aligned("10")])).unwrap();
    let (h, (edges, _)) = items(&out);
    assert_eq!(edges[0], [10, 10, 5_010]);
    assert_eq!(digital_of(&h, 0), (false, 100, vec![]));
    assert_eq!(origins(&h), [(10, Some(10)), (0, None)]);
}

#[test]
fn gaps_and_breaks_keep_their_source_ticks_and_map_with_their_source() {
    use escapement_tickwave_format::model::Gap;
    // At 500 MHz beside the probe, an m of 24. G rises at 100, is unknown from 200 to 400 and
    // high after, and falls at 600. The probe's I loses three samples: sample 100 starts a run at
    // tick 151, past place 150, where the first of them would sit after sample 99 at 148.5.
    let tb = Ratio::integer(500_000_000).unwrap();
    let gappy = Recording {
        timebase: tb,
        length: 1_000,
        channels: vec![Channel {
            data: ChannelData::Digital(Digital {
                initial: false,
                end: 1_000,
                edges: Box::new([100, 600].into_iter()),
                count: 2,
                gaps: vec![Gap {
                    from: 200,
                    to: 400,
                    level: true,
                }],
            }),
            ..digital("G", false, vec![], 1_000)
        }],
        derived: Vec::new(),
        sources: vec![source("gappy", tb)],
    };
    let mut paused = probe();
    if let ChannelData::Analog(a) = &mut paused.channels[1].data {
        a.breaks = vec![Break {
            index: 100,
            tick: 151,
            lost: 3,
            phase: 0,
        }];
    }
    let inputs = [(file(gappy), "gappy", None), (file(paused), "paused", None)];
    let (out, _) = run(&inputs, &settings(vec![])).unwrap();
    let (h, (edges, samples)) = items(&out);
    assert_eq!(edges[0], [2_400, 14_400]);
    assert_eq!(digital_of(&h, 0), (false, 1_000, vec![(200, 400, true)]));
    // The break stays at source tick 151, 125 x 151 on the axis; sample 101 at its place, 152.5,
    // floor(125 x 152.5) on the axis.
    let ChannelKind::Analog { breaks, .. } = &h.channels[2].data else {
        panic!()
    };
    assert_eq!(
        breaks
            .iter()
            .map(|b| (b.index, b.tick, b.lost))
            .collect::<Vec<_>>(),
        [(100, 151, 3)]
    );
    assert_eq!(samples[2][100].0, 18_875);
    assert_eq!(samples[2][101].0, 19_062);
    // G kept from 300, inside its gap: the gap starts at the channel's start, so its initial is
    // false, and ends at 400.
    let s = Settings {
        keeps: vec![("G".into(), Some("300".into()), None)],
        ..settings(vec![])
    };
    let (out, _) = run(&inputs, &s).unwrap();
    let (h, (edges, _)) = items(&out);
    assert_eq!(kepts(&h)[0], (300, 1_000));
    assert_eq!(edges[0], [14_400]);
    assert_eq!(digital_of(&h, 0), (false, 1_000, vec![(300, 400, true)]));
}

#[test]
fn a_period_stays_in_its_sources_ticks() {
    // The probe beside a 192 MHz input: each of its ticks is 2 merged ones, and its period
    // stays 3/2 of them.
    let tb = Ratio::integer(192_000_000).unwrap();
    let fast = Recording {
        timebase: tb,
        length: 10,
        channels: vec![digital("F", false, vec![], 10)],
        derived: Vec::new(),
        sources: vec![source("fast", tb)],
    };
    let (out, _) = run(
        &[(file(probe()), "probe", None), (file(fast), "fast", None)],
        &settings(vec![]),
    )
    .unwrap();
    let ChannelKind::Analog { period, .. } = &items(&out).0.channels[1].data else {
        panic!()
    };
    assert_eq!((period.num(), period.den()), (3, 2));
}

#[test]
fn a_unit_is_a_claim_the_check_takes_from_the_header() {
    let s = Settings {
        units: vec![("I".into(), "mA".into())],
        ..settings(vec![])
    };
    let (out, _) = run(
        &[
            (file(analyser()), "analyser", None),
            (file(probe()), "probe", None),
        ],
        &s,
    )
    .unwrap();
    let ChannelKind::Analog { unit, .. } = &items(&out).0.channels[2].data else {
        panic!()
    };
    assert_eq!(unit, "mA");
}

#[test]
fn generated_annotations_before_the_merged_start_are_left_out_or_start_there() {
    use serde_json::json;
    let a = bundle_of(
        analyser(),
        &[
            json!({"id": "point/100", "start": 100}),
            json!({"id": "span/100", "start": 100, "end": 300}),
            // Ends where the recording starts: a span is [start, end), so it holds none of it.
            json!({"id": "touch/100", "start": 100, "end": 200}),
        ],
        &[],
        None,
    );
    // The analyser cut from 200 of its ticks, the probe aligned far later: the analyser's tick
    // 200 starts the recording, so its tick 100 is merged tick -2,400.
    let s = Settings {
        keeps: vec![("CLK".into(), Some("200".into()), None)],
        ..settings(vec![InputSettings::default(), aligned("100000")])
    };
    let (out, merged) = run(&[(a, "analyser", None), (file(probe()), "probe", None)], &s).unwrap();
    let files = bundled(&out).unwrap();
    let jsonl = &files["merged.dec.jsonl"];
    let lines: Vec<&str> = jsonl.lines().skip(1).collect();
    assert_eq!(lines.len(), 1, "{jsonl}");
    // The span from 100 to 300 runs from -2,400 to 2,400: it starts at 0.
    assert!(
        lines[0].contains(r#""end":2400"#) && lines[0].contains(r#""start":0"#),
        "{jsonl}"
    );
    assert_eq!(
        merged
            .notes
            .iter()
            .map(|n| n.to_string())
            .collect::<Vec<_>>(),
        [
            "input 1 (analyser): 1 generated annotation carried",
            "input 1 (analyser): 2 generated annotations left out: they lie before the merged recording's start"
        ]
    );
}

/// CLK at `rate` over 400,000 ticks, 300 pulses of 40 ticks, the first rising at 2,000 and each
/// 997 after the one before it, `trimmed`.
fn trimmed_pulses(rate: u64) -> Vec<u8> {
    let edges = (0..300).flat_map(|i| [2_000 + 997 * i, 2_040 + 997 * i]);
    trimmed(rate, &[("CLK", edges.collect())])
}

/// Digital channels at `rate` over 400,000 ticks, converted with only their ticks from 1,234 kept:
/// tick 0 of their source lies 1,234 before the recording's.
fn trimmed(rate: u64, channels: &[(&str, Vec<i64>)]) -> Vec<u8> {
    use escapement_tickwave_import::convert::{self, Settings as ConvertSettings};
    let timebase = Ratio::integer(rate).unwrap();
    let open = || {
        Ok(Recording {
            timebase,
            length: 400_000,
            channels: (channels.iter())
                .map(|(name, edges)| digital(name, false, edges.clone(), 400_000))
                .collect(),
            derived: Vec::new(),
            sources: vec![source("pulses", timebase)],
        })
    };
    let mut out = Cursor::new(Vec::new());
    convert::convert(
        &open,
        &ConvertSettings {
            level: 3,
            keeps: (channels.iter())
                .map(|&(name, _)| (name.into(), Some("1234".into()), None))
                .collect(),
            ..ConvertSettings::default()
        },
        &Quiet,
        &mut out,
    )
    .unwrap();
    out.into_inner()
}

/// MARK, a rise at 10, at `rate`.
fn mark(rate: u64) -> Vec<u8> {
    let timebase = Ratio::integer(rate).unwrap();
    file(Recording {
        timebase,
        length: 1_000,
        channels: vec![digital("MARK", false, vec![10], 1_000)],
        derived: Vec::new(),
        sources: vec![source("mark", timebase)],
    })
}

/// `file` with a sidecar beside it that holds generator `dec`'s `lines`.
fn beside(file: Vec<u8>, stem: &'static str, lines: &[serde_json::Value]) -> File<'static> {
    let id = Footer::parse_file(&file).unwrap().header.content_id;
    (file, stem, Some(sidecar_of(id, lines, &[], None)))
}

/// The merged axis's floors put an edge up to a tick from where its input's axis would: a span from
/// a pulse's rise to one tick past its fall holds both, and nothing else, wherever they land.
#[test]
fn an_annotation_on_one_channel_stays_on_the_edges_it_marks() {
    use serde_json::json;
    // On the input's axis, 1,234 before its source's ticks.
    let pulses: Vec<_> = (0..300)
        .map(|i| {
            let (start, end) = (766 + 997 * i, 807 + 997 * i);
            json!({"id": format!("pulse/{i}"), "start": start, "end": end, "channels": ["CLK"],
                   "measure": {"channel": "CLK", "what": "duration"}})
        })
        .collect();
    let of = |rate, other, stretch: &str, offsets: &[(&str, &str)]| {
        let s = Settings {
            offsets: (offsets.iter())
                .map(|&(c, t)| (c.into(), t.into()))
                .collect(),
            ..settings(vec![stretched(stretch)])
        };
        let files = [
            beside(trimmed_pulses(rate), "pulses", &pulses),
            (mark(other), "mark", None),
        ];
        let (out, _) = run(&files, &s).unwrap();
        let (h, (edges, _)) = items(&out);
        let spans: Vec<(i64, i64)> = (resolved_in(&out, &h).into_iter())
            .map(|(_, start, end, ..)| (start, end.unwrap()))
            .collect();
        assert_eq!((spans.len(), edges[0].len()), (300, 600));
        for (i, &(start, end)) in spans.iter().enumerate() {
            let held: Vec<i64> = (edges[0].iter().copied())
                .filter(|e| (start..end).contains(e))
                .collect();
            assert_eq!(
                held,
                edges[0][2 * i..2 * i + 2],
                "pulse {i} at {start}..{end}"
            );
            assert_eq!(start, held[0], "pulse {i}");
        }
        (spans[0], edges[0][..2].to_vec())
    };
    // The source's tick 0 at floor(−1,234 × 1.00002) = −1,235, and its tick 1,234 at −1, which
    // starts the merge: so tick 2,000 lies at −1,234 + 2,000.
    let mhz = 1_000_000;
    let at = of(mhz, mhz, "+20ppm", &[]);
    assert_eq!(at, ((766, 807), vec![766, 806]));
    // Moved 40 of its ticks later, a span goes with its channel. MARK starts the merge, so the
    // source's tick 0 is back at −1,235: tick 2,000 lies at −1,235 + 2,040.
    let at = of(mhz, mhz, "+20ppm", &[("CLK", "40")]);
    assert_eq!(at, ((805, 846), vec![805, 845]));
    of(mhz, mhz, "-1000ppm", &[]);
    // Two source ticks share a merged one: the tick past the fall can be the fall's own.
    of(mhz, mhz, "2/3", &[]);
    // At the fastest of two rates with no common multiple below 2^53.
    of(96_000_019, 1_000_000_000, "1/1", &[]);
    of(96_000_019, 1_000_000_000, "+20ppm", &[]);
}

#[test]
fn a_time_between_two_of_its_channels_ticks_stays_between_them() {
    use serde_json::json;
    // The merged input ticks at 12 GHz, and its probe/CLK, 125 of its ticks a source tick, falls,
    // rises and falls at 2,375, 3,625 and 4,875. Beside a rate with no common multiple with it, the
    // merge ticks at 999,999,937 Hz, a twelfth of the input's: those edges lie at 83 + floor((k +
    // 1) × 10.4166…) for k of 10, 20 and 30.
    let clk = |id: &str, start: i64, end: Option<i64>| json!({"id": id, "start": start, "end": end, "channels": ["probe/CLK"]});
    let mut lines = vec![
        clk("two", 2_375, Some(3_626)),
        clk("after-the-first", 2_376, Some(4_876)),
        clk("before-the-last", 3_625, Some(4_875)),
        clk("half-way", 3_000, Some(4_250)),
        clk("nothing", 3_000, Some(3_000)),
    ];
    lines.push(json!({"id": "last", "start": 4_875, "channels": ["probe/CLK"]}));
    let files = [
        beside(merged_input(), "m", &lines),
        (mark(999_999_937), "mark", None),
    ];
    let (out, _) = run(&files, &settings(vec![])).unwrap();
    let (h, (edges, _)) = items(&out);
    assert_eq!(edges[1], [197, 301, 405]);
    let got: Vec<_> = (resolved_in(&out, &h).into_iter())
        .map(|(id, start, end, ..)| (id, start, end))
        .collect();
    let want = |id: &str, start, end| (format!("dec/{id}"), start, end);
    // 3,000 is its source's tick 15 exactly, at 83 + floor(16 × 10.4166…) = 249, and 4,250 its 25,
    // at 83 + 270.
    assert_eq!(
        got,
        [
            want("two", 197, Some(302)),
            want("after-the-first", 198, Some(406)),
            want("before-the-last", 301, Some(405)),
            want("half-way", 249, Some(353)),
            want("nothing", 249, Some(249)),
            want("last", 405, None),
        ]
    );
    // A at 1 GHz and B at 1.5 GHz merge at 3 GHz, 2 ticks to one of B's. Merged again at 1.5 GHz and
    // half as long, two of B's ticks share a merged one: B's 100 and its rise at 101 lie at 50. A
    // time between the two, at 201, can't go past the later one's.
    let ghz = |hz: u64, edges: Vec<i64>, name: &str| {
        let timebase = Ratio::integer(hz).unwrap();
        file(Recording {
            timebase,
            length: 1_000,
            channels: vec![digital(name, false, edges, 1_000)],
            derived: Vec::new(),
            sources: vec![source(name, timebase)],
        })
    };
    let (a, b) = (
        ghz(1_000_000_000, vec![10], "A"),
        ghz(1_500_000_000, vec![101, 200], "B"),
    );
    let (m, _) = run(&[(a, "a", None), (b, "b", None)], &settings(vec![])).unwrap();
    let line = json!({"id": "rise", "start": 201, "end": 203, "channels": ["B"]});
    let files = [beside(m, "m", &[line]), (mark(999_999_937), "mark", None)];
    let (out, _) = run(&files, &settings(vec![stretched("1/2")])).unwrap();
    let (h, (edges, _)) = items(&out);
    assert_eq!(edges[1], [50, 100]);
    let got = resolved_in(&out, &h);
    assert_eq!((got[0].1, got[0].2), (50, Some(51)));
}

/// An annotation's start and end, and its measure's channel, in a merge.
type Span = (i64, Option<i64>, Option<String>);

#[test]
fn an_annotation_on_several_channels_or_none_goes_by_the_one_it_measures_or_a_move_they_share() {
    use serde_json::json;
    // CLK is high from 2,000 to 2,040 of its source's ticks and DIO from 2,010 to 2,050. On their
    // recording's axis, 1,234 before that, the span from CLK's rise to one tick past DIO's fall.
    let pair = || {
        let edges = [("CLK", vec![2_000, 2_040]), ("DIO", vec![2_010, 2_050])];
        trimmed(1_000_000, &edges)
    };
    let both = json!(["CLK", "DIO"]);
    let line = |id: &str, more: serde_json::Value| {
        let mut l = json!({"id": id, "start": 766, "end": 817});
        l.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        l
    };
    let measure = |c: &str| json!({"channel": c, "what": "duration"});
    let lines = [
        line("both", json!({ "channels": both })),
        line("none", json!({})),
        line("empty", json!({"channels": []})),
        line("clk", json!({"channels": both, "measure": measure("CLK")})),
        line("dio", json!({"channels": both, "measure": measure("DIO")})),
        line("unlisted", json!({"measure": measure("CLK")})),
    ];
    let of = |channels: &[&str], moved: &[&str]| -> Vec<Span> {
        let s = Settings {
            offsets: (moved.iter()).map(|&c| (c.into(), "40".into())).collect(),
            ..settings(vec![InputSettings {
                channels: channels.iter().map(|&c| (c.into(), None)).collect(),
                ..stretched("+20ppm")
            }])
        };
        let files = [
            beside(pair(), "pair", &lines),
            (mark(1_000_000), "mark", None),
        ];
        let (out, _) = run(&files, &s).unwrap();
        let (h, _) = items(&out);
        (resolved_in(&out, &h).into_iter())
            .map(|(_, start, end, _, measure)| (start, end, measure))
            .collect()
    };
    // DIO starts the merge, so the source's tick 0 lies at −1,234: 2,000 at 766 and 2,051 at 817.
    // The merge moves CLK 40 later: only a span that measures it goes along.
    let still = (766, Some(817));
    let moved = (806, Some(857));
    let span = |(start, end), measure: Option<&str>| (start, end, measure.map(str::to_owned));
    assert_eq!(
        of(&["CLK", "DIO"], &["CLK"]),
        [
            span(still, None),
            span(still, None),
            span(still, None),
            span(moved, Some("CLK")),
            span(still, Some("DIO")),
            span(moved, Some("CLK")),
        ]
    );
    // Both moved, every line goes along, and MARK starts the merge, a tick earlier.
    let alone = (805, Some(856));
    let along: Vec<_> = (of(&["CLK", "DIO"], &["CLK", "DIO"]).into_iter())
        .map(|(start, end, _)| (start, end))
        .collect();
    assert_eq!(along, [alone; 6]);
    // CLK alone taken, every line is on it.
    assert_eq!(
        of(&["CLK"], &["CLK"]),
        [
            span(alone, None),
            span(alone, None),
            span(alone, None),
            span(alone, Some("CLK")),
            span(alone, None),
            span(alone, Some("CLK")),
        ]
    );
}

/// The merged input's two instruments land on a coarser axis each by its own floors: CLK's edges at
/// 2,400 and 4,800 of the input's ticks at 199 and 399, and probe/CLK's at 2,375, 3,625 and 4,875
/// at 197, 301 and 405.
#[test]
fn an_annotation_across_sources_holds_the_edges_it_held_of_each() {
    use serde_json::json;
    let both = json!(["CLK", "probe/CLK"]);
    let lines = [
        json!({"id": "from-the-probe", "start": 2_375, "end": 4_801, "channels": both}),
        json!({"id": "to-the-probe", "start": 2_400, "end": 4_876, "channels": both}),
        json!({"id": "last", "start": 4_875}),
        json!({"id": "last-measured", "start": 4_875, "end": 4_900, "channels": both,
               "measure": {"channel": "CLK", "what": "duration"}}),
    ];
    let files = [
        beside(merged_input(), "m", &lines),
        (mark(999_999_937), "mark", None),
    ];
    let (out, _) = run(&files, &settings(vec![])).unwrap();
    let (h, (edges, _)) = items(&out);
    assert_eq!(edges[0], [199, 399]);
    assert_eq!(edges[1], [197, 301, 405]);
    let got: Vec<_> = (resolved_in(&out, &h).into_iter())
        .map(|(_, start, end, ..)| (start, end))
        .collect();
    // 2,375 lies 23 past CLK's source tick 98, at 195, and 4,801 one past its 200th. By CLK alone,
    // 4,875 lies past its tick 203, at 405, and 4,900 past its 204, at 407.
    assert_eq!(
        got,
        [
            (196, Some(400)),
            (199, Some(406)),
            (405, None),
            (406, Some(408)),
        ]
    );
}

/// Whoever carries more into a merge, such as an input's hand-written notes, learns where its times and
/// what it cites of a decoder went.
#[test]
fn a_merge_says_where_the_times_of_each_input_went() {
    let inputs = [
        (file(analyser()), "analyser", None),
        (file(probe()), "probe", None),
    ];
    // The probe 500 merged ticks earlier, its CLK alone taken, and that 10 of its own ticks later.
    let s = Settings {
        offsets: vec![("P".into(), "10".into())],
        keeps: vec![("P".into(), Some("20".into()), None)],
        ..settings(vec![
            InputSettings::default(),
            InputSettings {
                channels: vec![("CLK".into(), Some("P".into()))],
                ..aligned("-500")
            },
        ])
    };
    let (out, merged) = run(&inputs, &s).unwrap();
    assert_eq!(items(&out).1.0, [vec![2_400, 4_800], vec![3_250, 4_500]]);
    let [Some(analyser), Some(probe)] = &merged.places[..] else {
        panic!("both have a clock");
    };
    let on = |name: &'static str| std::iter::once(name);
    let falls = analyser.at(on("CLK"), None, (100, Some(200)));
    assert_eq!(falls, Place::At(2_400, Some(4_800)));
    // On its last edge.
    assert_eq!(
        probe.at(on("CLK"), None, (30, None)),
        Place::At(4_500, None)
    );
    let every = std::iter::empty();
    assert_eq!(probe.at(every, None, (30, None)), Place::At(4_500, None));
    assert_eq!(probe.at(on("I"), None, (30, None)), Place::NoChannel);
    assert_eq!(analyser.at(on("CLK"), None, (1_600, None)), Place::After);

    let recipe = "[[decode]]\nid = \"ticks\"\ndecoder = \"clock\"\nversion = 1\n\
                  inputs = { clock = \"CLK\" }\n\n\
                  [[decode]]\nid = \"left\"\ndecoder = \"clock\"\nversion = 1\n\
                  inputs = { clock = \"I\" }\n";
    let analyses = annotations::recipe(recipe).unwrap();
    let cites = |cited| probe.cites(&analyses, cited);
    assert_eq!(cites("ticks/period/20"), Some(true));
    assert_eq!(cites("ticks/period/19"), Some(false), "before what P keeps");
    assert_eq!(
        cites("left/period/20"),
        Some(false),
        "of a channel left out"
    );
    assert_eq!(cites("agent/odd"), None);
}

#[test]
fn an_annotation_anchor_lands_where_the_merge_carries_its_start() {
    use serde_json::json;
    // On the coarser axis, probe/CLK's edge at 4,875 lies at 405, and by CLK's ticks the same time
    // at 406. MARK's rise, input 2's anchor, lands with it.
    let both = ["CLK", "probe/CLK"];
    let landed = |measure: Option<&str>, taken: &[&str]| {
        let mut line = json!({"id": "at", "start": 4_875, "end": 4_876, "channels": both});
        if let Some(m) = measure {
            line["measure"] = json!({"channel": m, "what": "duration"});
        }
        let inputs = vec![
            InputSettings {
                channels: taken.iter().map(|&c| (c.into(), None)).collect(),
                ..anchored(Anchor::Annotation {
                    start: 4_875,
                    channels: both.map(Into::into).to_vec(),
                    measure: measure.map(Into::into),
                })
            },
            anchored(edge("MARK", true, None)),
        ];
        let files = [
            beside(merged_input(), "m", &[line]),
            (mark(999_999_937), "mark", None),
        ];
        let (out, _) = run(&files, &settings(inputs)).unwrap();
        let (h, (edges, _)) = items(&out);
        (resolved_in(&out, &h)[0].1, edges[edges.len() - 1][0])
    };
    let every = ["CLK", "probe/CLK", "I"];
    assert_eq!(landed(None, &every), (405, 405));
    assert_eq!(landed(Some("CLK"), &every), (406, 406));
    // The merge takes only CLK of the annotation's channels.
    assert_eq!(landed(None, &["CLK", "I"]), (406, 406));
    // It takes none of them: an annotation not carried still lies by its own channel, the probe's I.
    let on_i = Anchor::Annotation {
        start: 4_875,
        channels: vec!["I".into()],
        measure: None,
    };
    let inputs = vec![
        InputSettings {
            channels: vec![("CLK".into(), None), ("probe/CLK".into(), None)],
            ..anchored(on_i)
        },
        anchored(edge("MARK", true, None)),
    ];
    let files = [
        (merged_input(), "m", None),
        (mark(999_999_937), "mark", None),
    ];
    let (out, _) = run(&files, &settings(inputs)).unwrap();
    assert_eq!(items(&out).1.0[2], [405]);
}

#[test]
fn an_annotation_anchor_lands_the_edge_it_marks() {
    // The pulses' first rise, at 766 on their input's axis: stretched, 765 before any move, where
    // floor(766 × 1.00002) is 766.
    let on = |start, channels: &[&str]| Anchor::Annotation {
        start,
        channels: channels.iter().map(|&c| c.into()).collect(),
        measure: None,
    };
    let merged = |anchor| {
        let inputs = vec![
            anchored(on(10, &["MARK"])),
            InputSettings {
                stretch: Some("+20ppm".into()),
                ..anchored(anchor)
            },
        ];
        let files = [
            (mark(1_000_000), "mark", None),
            (trimmed_pulses(1_000_000), "pulses", None),
        ];
        let (out, _) = run(&files, &settings(inputs)).unwrap();
        let (_, (edges, _)) = items(&out);
        edges[1][0] - edges[0][0]
    };
    assert_eq!(merged(on(766, &["CLK"])), 0);
    assert_eq!(merged(on(766, &[])), 0);
}

#[test]
fn expected_refuses_a_header_its_inputs_do_not_give() {
    // Two channels of one source under one source name: which is which can't be told.
    let tb = Ratio::integer(1_000).unwrap();
    let mut twins = Recording {
        timebase: tb,
        length: 10,
        channels: vec![
            digital("A", false, vec![], 10),
            digital("B", false, vec![], 10),
        ],
        derived: Vec::new(),
        sources: vec![source("twins", tb)],
    };
    twins.channels[1].source_name = "a".into();
    let err = run(
        &[
            (file(twins), "twins", None),
            (file(analyser()), "analyser", None),
        ],
        &settings(vec![]),
    )
    .err()
    .unwrap();
    assert_eq!(
        err.to_string(),
        "channel A: input 1 has more than one channel \"a\" of its source 0"
    );
    // A merged input's two sources moved apart.
    let m = merged_input();
    let tb = Ratio::integer(12_000_000_000).unwrap();
    let c_bytes = file(Recording {
        timebase: tb,
        length: 10,
        channels: vec![digital("X", false, vec![], 10)],
        derived: Vec::new(),
        sources: vec![source("third", tb)],
    });
    let (out, _) = run(
        &[(m.clone(), "m", None), (c_bytes.clone(), "third", None)],
        &settings(vec![]),
    )
    .unwrap();
    let h = Footer::parse_file(&out).unwrap().header;
    let recordings = |files: &[&Vec<u8>]| -> Vec<Recording> {
        files
            .iter()
            .map(|b| read(Arc::new((*b).clone())).unwrap().1)
            .collect()
    };
    let mut apart = h.clone();
    apart.sources[1].origin += 1;
    assert_eq!(
        expected(&apart, recordings(&[&m, &c_bytes]))
            .err()
            .unwrap()
            .to_string(),
        "input 1: its sources' origins or aligns state different moves, (0, 0) and (1, 0)"
    );
    // No kept span; a derived channel no input states; a derived channel's operands apart.
    let mut bare = h.clone();
    bare.channels[0].shaping.kept = None;
    assert_eq!(
        expected(&bare, recordings(&[&m, &c_bytes]))
            .err()
            .unwrap()
            .to_string(),
        "channel CLK states no kept span, which a merged recording states on every channel"
    );
    let mut extra = h.clone();
    extra.derived.push(DerivedHeader {
        name: "Q".into(),
        unit: "W".into(),
        op: escapement_tickwave_format::header::Op::Multiply,
        operands: vec!["I".into(), "I".into()],
        params: Default::default(),
        requires: Vec::new(),
        significant: None,
        overview_blocks: Vec::new(),
    });
    assert_eq!(
        expected(&extra, recordings(&[&m, &c_bytes]))
            .err()
            .unwrap()
            .to_string(),
        "derived channel Q: its input states no product of its channels I and I in \"W\""
    );
    let v = file(verge("V"));
    // P in another unit, and P over one input's I and the other's V: neither input states it.
    let (out, _) = run(
        &[(v.clone(), "one", None), (v.clone(), "two", None)],
        &settings(vec![]),
    )
    .unwrap();
    let both = Footer::parse_file(&out).unwrap().header;
    let mut unit = both.clone();
    unit.derived[0].unit = "mW".into();
    assert_eq!(
        expected(&unit, recordings(&[&v, &v]))
            .err()
            .unwrap()
            .to_string(),
        "derived channel P: its input states no product of its channels I and V in \"mW\""
    );
    let mut across = both.clone();
    across.derived[0].operands = vec!["I".into(), "two/V".into()];
    assert_eq!(
        expected(&across, recordings(&[&v, &v]))
            .err()
            .unwrap()
            .to_string(),
        "derived channel P: its input states no product of its channels I and two/V in \"W\""
    );
    let (out, _) = run(
        &[(v.clone(), "v", None), (file(analyser()), "a", None)],
        &settings(vec![]),
    )
    .unwrap();
    let mut h = Footer::parse_file(&out).unwrap().header;
    h.channels[0].shaping.offset = Some(Offset::new(125, Offset::DELAY.into()));
    let k = h.channels[0].shaping.kept.unwrap();
    h.channels[0].shaping.kept = Some(Kept {
        from: k.from + 125,
        to: k.to + 125,
    });
    assert_eq!(
        expected(&h, recordings(&[&v, &file(analyser())]))
            .err()
            .unwrap()
            .to_string(),
        "derived channel P: its operands I and V are moved or cut apart"
    );
}

#[test]
fn each_inputs_title_and_meta_go_with_its_sources_and_a_merged_inputs_keep_their_own() {
    let titled = |recording: Recording, title: &str, meta: &[(&str, &str)]| {
        encode(recording, &{
            let mut o = Options::default();
            o.level = 3;
            o.title = Some(title.into());
            o.meta = meta.iter().map(|&(k, v)| (k.into(), v.into())).collect();
            o
        })
        .unwrap()
    };
    let a = titled(analyser(), "wire", &[("leads", "long"), ("probe", "verge")]);
    let b = titled(probe(), "energy", &[]);
    let (m, _) = run(
        &[(a, "analyser", None), (b, "probe", None)],
        &settings(Vec::new()),
    )
    .unwrap();
    let h = Footer::parse_file(&m).unwrap().header;
    // The merged recording's own title and meta are the merge's: none asked for.
    assert_eq!((h.title.as_deref(), h.meta.len()), (None, 0));
    let of = |h: &Header| {
        h.sources
            .iter()
            .map(|s| {
                let meta: Vec<String> = s.meta.iter().map(|(k, v)| format!("{k}={v}")).collect();
                (s.title.clone(), meta)
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        of(&h),
        [
            (
                Some("wire".into()),
                vec!["leads=long".into(), "probe=verge".into()]
            ),
            (Some("energy".into()), vec![]),
        ]
    );
    // Merged again under a title of its own, beside a third: its sources keep theirs.
    let tb = Ratio::integer(1_000).unwrap();
    let c = Recording {
        timebase: tb,
        length: 10,
        channels: vec![digital("X", false, vec![1], 10)],
        derived: Vec::new(),
        sources: vec![source("third", tb)],
    };
    let m = {
        let mut head = Footer::parse_file(&m).unwrap();
        head.header.title = Some("both".into());
        escapement_tickwave_format::bundle::bundle(&m, &head, Default::default(), 3).unwrap()
    };
    let (again, _) = run(
        &[(m, "both", None), (titled(c, "third", &[]), "third", None)],
        &settings(Vec::new()),
    )
    .unwrap();
    let h = Footer::parse_file(&again).unwrap().header;
    assert_eq!(
        of(&h).into_iter().map(|(t, _)| t).collect::<Vec<_>>(),
        [
            Some("wire".into()),
            Some("energy".into()),
            Some("third".into())
        ]
    );
    // A recording merged with no title or meta still has none, whatever the merge's own are.
    let (m, _) = run(
        &[
            (file(analyser()), "analyser", None),
            (titled(probe(), "energy", &[]), "probe", None),
        ],
        &Settings {
            title: Some("both".into()),
            meta: [("bench".into(), "2".into())].into(),
            ..settings(Vec::new())
        },
    )
    .unwrap();
    let third = Recording {
        timebase: tb,
        length: 10,
        channels: vec![digital("X", false, vec![1], 10)],
        derived: Vec::new(),
        sources: vec![source("third", tb)],
    };
    let (again, _) = run(
        &[(m, "both", None), (file(third), "third", None)],
        &settings(Vec::new()),
    )
    .unwrap();
    assert_eq!(
        of(&Footer::parse_file(&again).unwrap().header),
        [
            (None, vec![]),
            (Some("energy".into()), vec![]),
            (None, vec![])
        ]
    );
}

/// 10 s at 96,000,019 Hz beside 10 s at 50 MHz: at the least common multiple the merge would run
/// past 2^53 ticks, so it ticks at the faster rate, and an alignment is held to those ticks alone.
#[test]
fn an_alignment_is_held_to_the_rate_the_merge_ticks_at() {
    let long = |rate: u64, name: &str| {
        let timebase = Ratio::integer(rate).unwrap();
        let length = 10 * rate as i64;
        file(Recording {
            timebase,
            length,
            channels: vec![digital(name, false, vec![rate as i64], length)],
            derived: Vec::new(),
            sources: vec![source(name, timebase)],
        })
    };
    let inputs = [
        (long(96_000_019, "A"), "a", None),
        (long(50_000_000, "B"), "b", None),
    ];
    let align = |to| {
        run(
            &inputs,
            &settings(vec![InputSettings::default(), aligned(to)]),
        )
    };
    // 1234.0034… ticks of 96,000,019 Hz.
    let (_, merged) = align("12.8542us").unwrap();
    let h = &merged.header;
    assert_eq!(h.timebase, Ratio::integer(96_000_019).unwrap());
    assert_eq!(origins(h), [(0, None), (1_234, Some(1_234))]);
    // 1234.56 of them.
    let err = align("12.86us").err().unwrap().to_string();
    assert!(err.contains("is 1234.560 merged ticks"), "{err}");
    // Where the multiple fits, its ticks are the grid.
    let inputs = [
        (file(analyser()), "analyser", None),
        (file(probe()), "probe", None),
    ];
    let s = settings(vec![InputSettings::default(), aligned("0.05ns")]);
    let err = run(&inputs, &s).err().unwrap().to_string();
    assert!(err.contains("is 0.600 merged ticks"), "{err}");
}

/// A merged tick under 1/100 of the fastest source's is finer than any instrument there could tell:
/// an alignment off those ticks goes to the nearest.
#[test]
fn an_alignment_goes_to_the_nearest_of_ticks_too_fine_to_tell_apart() {
    let of = |rate: u64, length: i64, name: &str| {
        let timebase = Ratio::integer(rate).unwrap();
        file(Recording {
            timebase,
            length,
            channels: vec![digital(name, false, vec![1], length)],
            derived: Vec::new(),
            sources: vec![source(name, timebase)],
        })
    };
    let align = |a: (u64, i64), b: (u64, i64), to: &str| {
        let inputs = [
            (of(a.0, a.1, "A"), "a", None),
            (of(b.0, b.1, "B"), "b", None),
        ];
        run(
            &inputs,
            &settings(vec![InputSettings::default(), aligned(to)]),
        )
        .map(|(_, m)| (m.header.timebase.num(), origins(&m.header)[1]))
        .map_err(|e| e.to_string())
    };
    // 0.1 s at 96,000,019 Hz and at 50 MHz merge at 4,800,000,950,000,000 Hz, where the time is at
    // 61,700,172,211.49.
    let (a, b) = ((96_000_019, 9_600_000), (50_000_000, 5_000_000));
    let at = 61_700_172_211;
    assert_eq!(
        align(a, b, "12.8542us"),
        Ok((4_800_000_950_000_000, (at, Some(at))))
    );
    // 101 and 102 Hz merge at 102 times 101 Hz, and 100 and 101 Hz at 100 times the faster, which
    // is a grid still.
    assert_eq!(
        align((102, 10), (101, 10), "0.05ms"),
        Ok((10_302, (1, Some(1))))
    );
    let err = align((101, 10), (100, 10), "0.05ms").unwrap_err();
    assert!(err.contains("is 0.505 merged ticks"), "{err}");
}

/// A sample every 7/2 ticks, at 0 and 3.5, then one lost, from 7 to 10.5: the recording, 10 ticks
/// long, holds it, since its end maps to 10.
#[test]
fn a_merge_keeps_a_loss_that_ends_a_fraction_past_an_input() {
    let recording = |name: &str, rate: u64, lost_after: u64| {
        let timebase = Ratio::integer(rate).unwrap();
        file(Recording {
            timebase,
            length: 10,
            channels: vec![Channel {
                name: name.into(),
                source_name: name.into(),
                source: 0,
                data: ChannelData::Analog(Analog {
                    unit: "V".into(),
                    first: 0,
                    period: Ratio::new(7, 2).unwrap(),
                    count: 2,
                    breaks: Vec::new(),
                    significant: None,
                    samples: Samples::F32(Box::new([5.0f32, 6.0].into_iter())),
                    lost_before: 0,
                    lost_after,
                    phase: None,
                }),
                shaping: Shaping::default(),
            }],
            derived: Vec::new(),
            sources: vec![source(name, timebase)],
        })
    };
    let lost = |h: &Header| match &h.channels[0].data {
        ChannelKind::Analog { lost_after, .. } => *lost_after,
        _ => panic!("A is analog"),
    };
    let with = |a: Vec<u8>, rate: u64, s: &Settings| {
        let b = recording("B", rate, 0);
        let (out, merged) = run(&[(a, "a", None), (b, "b", None)], s).unwrap();
        (out, merged.header)
    };
    let (m, h) = with(recording("A", 1_000, 1), 1_000, &settings(Vec::new()));
    assert_eq!((lost(&h), kepts(&h)[0], h.length), (1, (0, 10), 10));
    // Merged again, at 3 kHz: three merged ticks to one, and the loss ends at 31.5.
    let (_, h) = with(m, 3_000, &settings(Vec::new()));
    assert_eq!((lost(&h), kepts(&h)[0], h.length), (1, (0, 10), 31));
    let cut = |from: Option<&str>, to: Option<&str>| Settings {
        keeps: vec![("A".into(), from.map(Into::into), to.map(Into::into))],
        ..settings(Vec::new())
    };
    // Cut inside it, the channel holds none whole.
    let (_, h) = with(recording("A", 1_000, 1), 1_000, &cut(None, Some("9")));
    assert_eq!((lost(&h), kepts(&h)[0], h.length), (0, (0, 9), 10));
    // Cut at its start alone, it ends where the source did, and the loss with it. And again, on the
    // finer axis.
    let (m, h) = with(recording("A", 1_000, 1), 1_000, &cut(Some("3"), None));
    assert_eq!((lost(&h), kepts(&h)[0], h.length), (1, (3, 10), 10));
    let (_, h) = with(m, 3_000, &settings(Vec::new()));
    assert_eq!((lost(&h), kepts(&h)[0], h.length), (1, (3, 10), 31));
}

/// Stretched by 999/1000, source ticks 2,000 and 2,001 share merged tick 1,998: the merge ends past
/// it, so what lies at 2,000, the input's last tick, stays.
#[test]
fn a_shrunk_inputs_last_tick_lies_inside_the_merge() {
    let tb = Ratio::integer(1_000).unwrap();
    let ends = |edges: Vec<i64>, gaps: Vec<(i64, i64, bool)>| {
        let mut a = digital("A", true, edges, 2_001);
        if let ChannelData::Digital(d) = &mut a.data {
            d.gaps = gaps.into_iter().map(Into::into).collect();
        }
        file(Recording {
            timebase: tb,
            length: 2_001,
            channels: vec![a],
            derived: Vec::new(),
            sources: vec![source("a", tb)],
        })
    };
    let shrunk = settings(vec![stretched("999/1000")]);
    let inputs = |a: Vec<u8>| [(a, "a", None), (mark(1_000), "mark", None)];
    let (out, merged) = run(&inputs(ends(vec![2_000], vec![])), &shrunk).unwrap();
    assert_eq!(merged.header.length, 1_999);
    assert_eq!(items(&out).1.0[0], [1_998]);
    // A gap up to it is still a gap, not a level known to the end.
    let gap = (900, 2_000, false);
    let (_, merged) = run(&inputs(ends(vec![], vec![gap])), &shrunk).unwrap();
    assert_eq!(merged.header.length, 1_999);
    assert_eq!(digital_of(&merged.header, 0), (true, 2_001, vec![gap]));
    // An analog channel's last sample can lie past its last whole tick: by 4/5, the one at 1,251.5
    // lies at 1,001, where 1,252 does too, and the tick 1,251 at 1,000.
    let v = file(Recording {
        timebase: tb,
        length: 1_252,
        channels: vec![Channel {
            name: "V".into(),
            source_name: "v".into(),
            source: 0,
            data: ChannelData::Analog(Analog {
                unit: "V".into(),
                first: 0,
                period: Ratio::ONE,
                count: 1_252,
                breaks: Vec::new(),
                significant: None,
                samples: Samples::F32(Box::new((0..1_252).map(|i| i as f32))),
                lost_before: 0,
                lost_after: 0,
                phase: Ratio::new(1, 2),
            }),
            shaping: Shaping::default(),
        }],
        derived: Vec::new(),
        sources: vec![source("v", tb)],
    });
    let (out, merged) = run(&inputs(v), &settings(vec![stretched("4/5")])).unwrap();
    assert_eq!(merged.header.length, 1_002);
    assert_eq!(items(&out).1.1[0].last().map(|&(t, _)| t), Some(1_001));
    // A merge made before ended at 1,998, where nothing lay at 2,000. It still follows from its
    // inputs.
    let files = inputs(ends(vec![5], vec![]));
    let (_, merged) = run(&files, &shrunk).unwrap();
    let mut before = merged.header.clone();
    before.length = 1_998;
    let against = files.map(|(b, ..)| read(Arc::new(b)).unwrap().1).into();
    assert_eq!(expected(&before, against).unwrap().length, 1_998);
}

fn stretched(stretch: &str) -> InputSettings {
    InputSettings {
        stretch: Some(stretch.into()),
        ..InputSettings::default()
    }
}

#[test]
fn a_stretch_scales_an_inputs_ticks_and_its_sources_state_it() {
    let inputs = [
        (file(analyser()), "analyser", None),
        (file(probe()), "probe", None),
    ];
    // 1,000 ppm slow: each of the probe's ticks is 125 x 1.001 = 1001/8 merged ticks, and its
    // CLK's edges at 10, 20 and 30 lie at their places floored: 1,251.25, 2,502.5, 3,753.75.
    let (out, _) = run(
        &inputs,
        &settings(vec![InputSettings::default(), stretched("+1000ppm")]),
    )
    .unwrap();
    let (h, (edges, samples)) = items(&out);
    assert_eq!(h.sources[1].stretch, Ratio::new(1001, 1000));
    assert_eq!(h.sources[0].stretch, None);
    assert_eq!((h.m(0), h.m(1)), (Ratio::integer(24), Ratio::new(1001, 8)));
    assert_eq!(edges[0], [2_400, 4_800]);
    assert_eq!(edges[1], [1_251, 2_502, 3_753]);
    // I's sample 199 at its place, source tick 298.5: 37,349.0625.
    assert_eq!(samples[2][199].0, 37_349);
    // The probe's end, 300, at 37,537.5.
    assert_eq!(h.length, 37_537);
    let against = inputs
        .iter()
        .map(|(b, ..)| read(Arc::new(b.clone())).unwrap().1)
        .collect();
    let rebuilt = expected(&h, against).unwrap();
    assert_eq!(verify(&out[..], rebuilt).unwrap().content_id, h.content_id);
    // The same stretch as a ratio is the same recording; 1,000 ppm fast is another.
    let (again, _) = run(
        &inputs,
        &settings(vec![InputSettings::default(), stretched("1001/1000")]),
    )
    .unwrap();
    assert_eq!(again, out);
    let (fast, _) = run(
        &inputs,
        &settings(vec![InputSettings::default(), stretched("-1000ppm")]),
    )
    .unwrap();
    let (h_fast, (edges, _)) = items(&fast);
    assert_eq!(h_fast.m(1), Ratio::new(999, 8));
    assert_eq!(edges[1], [1_248, 2_497, 3_746]);
    // A stretched merge stretched again: each source's stretch is the product of both.
    let third = || {
        let tb = Ratio::integer(12_000_000_000).unwrap();
        file(Recording {
            timebase: tb,
            length: 100,
            channels: vec![digital("X", false, vec![10], 100)],
            derived: Vec::new(),
            sources: vec![source("third", tb)],
        })
    };
    let (twice, _) = run(
        &[(out, "m", None), (third(), "third", None)],
        &settings(vec![stretched("+1000ppm")]),
    )
    .unwrap();
    let h = Footer::parse_file(&twice).unwrap().header;
    assert_eq!(
        h.sources.iter().map(|s| s.stretch).collect::<Vec<_>>(),
        [
            Ratio::new(1001, 1000),
            Ratio::new(1_002_001, 1_000_000),
            None
        ]
    );
    // A merged input's origins and aligns restate as floor(x x s): the probe's 1,000 at
    // 1,000.999.
    let (m, _) = run(
        &[(merged_input(), "m", None), (third(), "third", None)],
        &settings(vec![stretched("+999ppm")]),
    )
    .unwrap();
    assert_eq!(
        origins(&Footer::parse_file(&m).unwrap().header),
        [(0, None), (1_000, Some(1_000)), (0, None)]
    );
}

#[test]
fn two_marks_give_an_inputs_move_and_its_stretch() {
    let inputs = [
        (file(analyser()), "analyser", None),
        (file(probe()), "probe", None),
    ];
    let placed = |marks: &str| {
        let (out, _) = run(
            &inputs,
            &settings(vec![InputSettings::default(), aligned(marks)]),
        )
        .unwrap();
        let h = Footer::parse_file(&out).unwrap().header;
        (out, h.sources[1].stretch, h.sources[1].origin)
    };
    // Each mark's probe time is good to one 96 MHz tick and its merged time to one 12 GHz tick, and
    // the stretch is the simplest ratio those allow; the expected values are worked in Python's
    // Fraction. The probe's time 0 at 0.25 us and its 1 s at 1.00100025 s allow 1.001 ± 1.05e-8: a
    // stretch of 1001/1000, and its tick 0 at 0.25 us, 3,000 merged ticks.
    let (out, ..) = placed("0@0.25us,1s@1.00100025s");
    let (h, (edges, _)) = items(&out);
    assert_eq!(h.sources[1].stretch, Ratio::new(1001, 1000));
    assert_eq!(origins(&h), [(0, None), (3_000, Some(3_000))]);
    assert_eq!(edges[1], [4_251, 5_502, 6_753]);
    // The same line through two other marks: its 1 s at 1.00100025 s and its 2 s at 2.00200025 s.
    // Its tick 0 is the first mark's merged time less its own, stretched.
    let (again, ..) = placed("1s@1.00100025s,2s@2.00200025s");
    assert_eq!(origins(&items(&again).0), [(0, None), (3_000, Some(3_000))]);
    assert!(again == out);
    // The simplest ratio within the error. On the line of 2001/1999, 21.019485 ms apart, the marks
    // allow 1.0010000002 to 1.0010010003: 2001/1999, between the simpler 1001/1000, 2.2e-10 below,
    // and 1000/999, 7.2e-10 above, each nearer an end than one merged tick moves it (4.0e-9). And
    // not the nearest: 1 ms apart on the first line, they allow 1.0009895 to 1.0010105, and 991/990
    // (1.0010101) lies 4.1e-7 inside the end, where 990/989 lies 6.1e-7 past it; the exact
    // 1001/1000 is not the simplest. Its tick 0 is still 0.25 us in.
    assert_eq!(
        placed("0@0.25us,21.019485ms@21.040765ms").1,
        Ratio::new(2001, 1999)
    );
    let (_, s, origin) = placed("0@0.25us,1ms@1.00125ms");
    assert_eq!((s, origin), (Ratio::new(991, 990), 3_000));
    // A merged input's marks are good to its coarsest source's tick, the probe's at 96 MHz, not to
    // its own at 12 GHz or to its analyser's at 500 MHz: the same marks give 991/990 as the probe's
    // own do, where those ticks would give 1001/1000 and 999/998.
    let (both, _) = run(&inputs, &settings(vec![InputSettings::default(); 2])).unwrap();
    let (merged, _) = run(
        &[(file(analyser()), "analyser", None), (both, "both", None)],
        &settings(vec![
            InputSettings::default(),
            aligned("0@0.25us,1ms@1.00125ms"),
        ]),
    )
    .unwrap();
    let h = Footer::parse_file(&merged).unwrap().header;
    let stretches: Vec<_> = h.sources.iter().map(|s| s.stretch).collect();
    assert_eq!(
        stretches,
        [None, Ratio::new(991, 990), Ratio::new(991, 990)]
    );
    // Marks to the picosecond nine seconds apart, whose cross products pass 128 bits unreduced:
    // 1.0001000000598 ± 1.15e-9 gives 10001/10000, and its tick 0 at
    // (0.750000123 − 0.001234567891 × 1.0001) s × 12 GHz = 8,985,185,179.83 merged ticks.
    let (_, s, origin) = placed("1234567891ps@750000123ns,9123456789123ps@9873134567ns");
    assert_eq!((s, origin), (Ratio::new(10_001, 10_000), 8_985_185_180));
    // What the marks can't give.
    let refused = |input: InputSettings| {
        run(&inputs, &settings(vec![InputSettings::default(), input]))
            .err()
            .expect("refused")
            .to_string()
    };
    assert_eq!(
        refused(InputSettings {
            stretch: Some("2/1".into()),
            ..aligned("0@0,1ms@2ms")
        }),
        "input 2 is given a stretch and two marks, which give one each"
    );
    assert_eq!(
        refused(aligned("0@1ms,1ms@0")),
        "input 2's alignment: the marks must lie apart, and in the same order, in both times"
    );
    assert_eq!(
        refused(aligned("0@1ms,0@2ms")),
        "input 2's alignment: the marks must lie apart, and in the same order, in both times"
    );
    // Under one probe tick apart in its time, or one merged tick in the merged time.
    for marks in ["0@0,10ns@10ns", "0@0,1ms@0.08ns"] {
        assert_eq!(
            refused(aligned(marks)),
            "input 2's alignment: the marks lie too far apart, or too close, to give a stretch",
            "{marks}"
        );
    }
    // Marks 10^21 s apart allow 1.000123456789 ± 1.05e-29, and the simplest ratio there,
    // 300877918586492 / 300840777750067, makes an m past 2^53.
    assert_eq!(
        refused(aligned(
            "0@0,1000000000000000000000s@1000123456789012345678.91s"
        )),
        "input 2's alignment: the marks lie so far apart that no stretch within their error has \
         terms below 2^53"
    );
    assert_eq!(
        refused(aligned("1000@2000,9ms@8ms")),
        "input 2's alignment: \"1000\": a mark's time takes a unit, as 1.5ms@2.25ms"
    );
    assert_eq!(
        refused(aligned("0,1ms@2ms")),
        "input 2's alignment: \"0\": a mark is the input's time and the merged time, as 1.5ms@2.25ms"
    );
    assert_eq!(
        refused(stretched("fast")),
        "input 2's stretch: \"fast\": a stretch is a ratio a/b, or a change such as +20ppm"
    );
    assert_eq!(
        refused(stretched("-1000000ppm")),
        "input 2's stretch: \"-1000000ppm\": a stretch is a ratio a/b, or a change such as +20ppm"
    );
    assert_eq!(
        refused(stretched("0/5")),
        "input 2's stretch: \"0/5\": a stretch is a ratio a/b, or a change such as +20ppm"
    );
}

/// A header `verify --against` checks that names one input channel twice, or calls a cut digital
/// one analog: each is refused, rather than taken a second time, or cut without the count the
/// header states for a digital channel.
#[test]
fn expected_refuses_a_header_naming_an_input_channel_twice_or_as_another_kind() {
    let inputs = [
        (file(analyser()), "analyser", None),
        (file(probe()), "probe", None),
    ];
    let (out, _) = run(&inputs, &settings(vec![])).unwrap();
    let h = Footer::parse_file(&out).unwrap().header;
    let recordings = || -> Vec<Recording> {
        inputs
            .iter()
            .map(|(b, ..)| read(Arc::new(b.clone())).unwrap().1)
            .collect()
    };
    let mut twice = h.clone();
    let mut again = twice.channels[0].clone();
    again.name = "CLK again".into();
    twice.channels.push(again);
    assert_eq!(
        expected(&twice, recordings()).err().map(|e| e.to_string()),
        Some(
            "input 1 (analyser [digital_0.bin], its tick 0 at 0.5 s): channel \"CLK\" is taken \
             twice"
                .into()
        )
    );
    let mut analog = h.clone();
    let c = &mut analog.channels[0];
    let Some(Kept { from, to }) = c.shaping.kept else {
        panic!("a merged channel states its kept span")
    };
    c.shaping.kept = Some(Kept { from: from + 1, to });
    c.data = ChannelKind::Analog {
        unit: "V".into(),
        first: from + 1,
        period: Ratio::ONE,
        count: 0,
        breaks: Vec::new(),
        coding: escapement_tickwave_format::header::AnalogCoding::F32,
        significant: None,
        break_count: None,
        lost_before: 0,
        lost_after: 0,
        phase: None,
    };
    let (name, own) = (c.name.clone(), c.source_name.clone());
    assert_eq!(
        expected(&analog, recordings()).err().map(|e| e.to_string()),
        Some(format!(
            "channel {name}: input 1 has no channel {own:?} of its source 0"
        ))
    );
}

/// Recordings with no channel and no source: a merge has no rate to tick at and no channel to
/// start at, and refuses them, as `verify --against` does a header of them.
#[test]
fn recordings_with_no_source_are_refused_rather_than_merged() {
    let empty = || Recording {
        timebase: Ratio::ONE,
        length: 1,
        channels: Vec::new(),
        derived: Vec::new(),
        sources: Vec::new(),
    };
    let inputs = [(file(empty()), "a", None), (file(empty()), "b", None)];
    let refused = |n| Some(format!("none of the {n} recordings holds a channel"));
    let err = run(&inputs, &settings(vec![])).err().map(|e| e.to_string());
    assert_eq!(err, refused(2));
    let h = Footer::parse_file(&file(empty())).unwrap().header;
    let three = (0..3)
        .map(|_| read(Arc::new(file(empty()))).unwrap().1)
        .collect();
    let err = expected(&h, three).err().map(|e| e.to_string());
    assert_eq!(err, refused(3));
}

/// A bundled line that reads but breaks a rule ANNOTATIONS.md gives a generator's line, a field
/// it doesn't have: the writer would refuse it, so the merge leaves it out and says so.
#[test]
fn a_bundled_line_breaking_a_rule_is_left_out_of_a_merge() {
    use serde_json::json;
    let a = bundle_of(
        analyser(),
        &[json!({"id": "a/100", "start": 100})],
        &[r#"{"id": "odd", "start": 10, "colour": "red"}"#],
        None,
    );
    let (out, merged) = run(
        &[(a, "analyser", None), (file(probe()), "probe", None)],
        &settings(vec![]),
    )
    .unwrap();
    let h = Footer::parse_file(&out).unwrap().header;
    let ids: Vec<String> = resolved_in(&out, &h).into_iter().map(|r| r.0).collect();
    assert_eq!(ids, ["dec/a/100"]);
    let notes: Vec<String> = merged.notes.iter().map(|n| n.to_string()).collect();
    assert!(
        notes[1].starts_with(
            "input 1 (analyser): 1 generated annotation left out for breaking ANNOTATIONS.md's rules: \
             dec/odd: unknown field `colour`, expected"
        ),
        "{notes:?}"
    );
}

/// A line of a sidecar beside an input whose object names a key twice, `values` included: a parse
/// into a map would keep the last, so the merge leaves the line out and says so.
#[test]
fn a_line_naming_a_key_twice_is_left_out_of_a_merge() {
    use serde_json::json;
    let bytes = file(analyser());
    let id = Footer::parse_file(&bytes).unwrap().header.content_id;
    let sidecar = sidecar_of(
        id,
        &[json!({"id": "a/100", "start": 100})],
        &[r#"{"id": "twice", "start": 10, "values": {"n": "1", "n": "2"}}"#],
        None,
    );
    let (out, merged) = run(
        &[
            (bytes, "analyser", Some(sidecar)),
            (file(probe()), "probe", None),
        ],
        &settings(vec![]),
    )
    .unwrap();
    let h = Footer::parse_file(&out).unwrap().header;
    let ids: Vec<String> = resolved_in(&out, &h).into_iter().map(|r| r.0).collect();
    assert_eq!(ids, ["dec/a/100"]);
    let notes: Vec<String> = merged.notes.iter().map(|n| n.to_string()).collect();
    assert_eq!(
        notes[1],
        "input 1 (analyser): 1 generated annotation left out for breaking ANNOTATIONS.md's rules: \
         dec/twice: names key \"n\" twice"
    );
}

/// ANNOTATIONS.md, "Versions" and "Merging": a generator's file of a later minor version comes
/// over whole. Its first line keeps its format, its `version` and the keys this version doesn't
/// know, with the merge's `source` and `recording_id`; its lines keep a key or a `measure` this
/// version doesn't know, which the merge names. The merged sidecar resolves as the input's does.
/// At this minor version such a line breaks a rule and is left out
/// (`a_bundled_line_breaking_a_rule_is_left_out_of_a_merge`).
#[test]
fn a_later_minor_versions_generator_file_comes_over_whole() {
    let bytes = file(analyser());
    let footer = Footer::parse_file(&bytes).unwrap();
    let id = footer.header.content_id;
    let head = |id: &dyn std::fmt::Display| {
        format!(
            r#"{{"format":"tickwave-annotations/1.9","source":"dec","version":"9f3c2e1","recording_id":"{id}","role":[{{"name":"probe","shade":1}}],"palette":"warm"}}"#
        )
    };
    let lines = [
        r#"{"id":"a/100","start":100,"channels":["CLK"],"confidence":"0.9"}"#,
        r#"{"id":"a/200","start":200,"end":300,"measure":{"channel":"CLK","what":"skew"}}"#,
    ];
    let mut files = sidecar_of(id, &[], &[], None);
    files.insert(
        "in.dec.jsonl".into(),
        format!("{}\n{}\n", head(&id), lines.join("\n")),
    );
    let a = escapement_tickwave_format::bundle::bundle(&bytes, &footer, files, 3).unwrap();
    let (out, merged) = run(
        &[(a, "analyser", None), (file(probe()), "probe", None)],
        &settings(vec![]),
    )
    .unwrap();
    let h = Footer::parse_file(&out).unwrap().header;
    let files = bundled(&out).unwrap();
    let text = &files["merged.dec.jsonl"];
    let mut got = text.lines();
    assert_eq!(got.next(), Some(head(&h.content_id).as_str()));
    let got: Vec<serde_json::Value> = got.map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(got.len(), 2);
    assert_eq!(got[0]["confidence"], "0.9");
    assert_eq!(got[1]["measure"]["what"], "skew");
    let notes: Vec<String> = merged.notes.iter().map(|n| n.to_string()).collect();
    assert!(
        notes.contains(
            &"input 1 (analyser): generator dec's annotations carried what this version doesn't \
              know, annotation.confidence, annotation.measure.what \"skew\""
                .to_owned()
        ),
        "{notes:?}"
    );
    let ids: Vec<String> = resolved_in(&out, &h).into_iter().map(|r| r.0).collect();
    assert_eq!(ids, ["dec/a/100", "dec/a/200"]);
}

/// The passes a conversion or a merge starts, in order.
#[derive(Default)]
struct Passes(std::sync::Mutex<Vec<String>>);

impl Progress for Passes {
    fn start(&self, pass: Pass<'_>, _: u64) -> Step {
        self.0.lock().unwrap().push(format!("{pass:?}"));
        Arc::new(|_| {})
    }
}

#[test]
fn a_conversion_and_a_merge_check_nothing_they_wrote_and_a_merge_opens_its_inputs_once() {
    let passes = Passes::default();
    let mut out = Cursor::new(Vec::new());
    let conversion = escapement_tickwave_import::convert::Settings {
        level: 3,
        ..Default::default()
    };
    escapement_tickwave_import::convert::convert(&|| Ok(probe()), &conversion, &passes, &mut out)
        .unwrap();
    assert_eq!(passes.0.into_inner().unwrap(), ["Codes(\"I\")", "Encode"]);

    let files = [file(analyser()), file(probe())];
    let opened = std::cell::Cell::new(0);
    let open = || -> Result<Vec<Input>, Error> {
        opened.set(opened.get() + 1);
        files
            .iter()
            .zip(["analyser", "probe"])
            .map(|(b, stem)| Input::read(Arc::new(b.clone()), stem))
            .collect()
    };
    let passes = Passes::default();
    let mut out = Cursor::new(Vec::new());
    merge(&open, &settings(vec![]), &passes, &mut out).unwrap();
    assert_eq!(
        (opened.get(), passes.0.into_inner().unwrap()),
        (1, vec!["Encode".to_owned()])
    );
}

/// The probe's file with its I's one block damaged, its frame's last byte flipped (part of the
/// content checksum), and that frame's span in the file.
fn damaged_probe() -> (Vec<u8>, std::ops::Range<u64>) {
    let mut bytes = file(probe());
    let index = Index::of_file(&bytes).unwrap();
    assert_eq!(index.blocks[1].len(), 1);
    let row = index.blocks[1][0].row;
    let frame = row.offset..row.offset + u64::from(row.length);
    bytes[frame.end as usize - 1] ^= 0xff;
    (bytes, frame)
}

/// A recording's bytes as an input that keeps the spans read from it.
struct Watched {
    bytes: Vec<u8>,
    reads: std::sync::Mutex<Vec<std::ops::Range<u64>>>,
}

impl escapement_tickwave_import::input::Input for Watched {
    fn size(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) {
        self.reads
            .lock()
            .unwrap()
            .push(offset..offset + buf.len() as u64);
        buf.copy_from_slice(&self.bytes[offset as usize..][..buf.len()]);
    }
}

#[test]
fn a_merge_reads_no_channel_it_leaves_out_and_refuses_a_damaged_one_it_takes_before_writing() {
    let (damaged, frame) = damaged_probe();
    let analyser = file(analyser());
    let merge_taking = |channels: Vec<(String, Option<String>)>| {
        let watched = Arc::new(Watched {
            bytes: damaged.clone(),
            reads: Default::default(),
        });
        let open = || -> Result<Vec<Input>, Error> {
            Ok(vec![
                Input::read(Arc::new(analyser.clone()), "analyser")?,
                Input::read(watched.clone(), "probe")?,
            ])
        };
        let probe = InputSettings {
            channels,
            ..InputSettings::default()
        };
        let mut out = Cursor::new(Vec::new());
        let merged = merge(
            &open,
            &settings(vec![InputSettings::default(), probe]),
            &Quiet,
            &mut out,
        );
        let reads = watched.reads.lock().unwrap().clone();
        (merged, out.into_inner(), reads)
    };
    // The probe's CLK alone: its I's block is never fetched. The footer's read of the file's last
    // 32 KiB, which ends at its end, holds the whole of a file this small.
    let size = damaged.len() as u64;
    let (merged, out, reads) = merge_taking(vec![("CLK".into(), Some("PCLK".into()))]);
    let names: Vec<String> = merged
        .unwrap()
        .header
        .channels
        .into_iter()
        .map(|c| c.name)
        .collect();
    assert_eq!(names, ["CLK", "PCLK"]);
    assert!(!out.is_empty());
    assert!(
        reads
            .iter()
            .filter(|r| r.end != size)
            .all(|r| r.end <= frame.start || frame.end <= r.start),
        "{frame:?} read: {reads:?}"
    );
    // Every channel: refused as the damaged block it is, before a byte is written.
    let (merged, out, _) = merge_taking(Vec::new());
    let err = merged.err().expect("refused");
    assert!(matches!(err, Error::Read(_)), "{err}");
    assert_eq!(out.len(), 0);
}

#[test]
fn a_channel_read_without_its_check_ends_at_a_damaged_block() {
    use escapement_tickwave_import::recording;
    let (damaged, _) = damaged_probe();
    assert!(read(Arc::new(damaged.clone())).is_err());
    let opened = recording::open(Arc::new(damaged)).unwrap();
    opened.check.channel(0).unwrap();
    assert!(opened.check.channel(1).is_err());
    let ChannelData::Analog(i) = opened.recording.channels.into_iter().nth(1).unwrap().data else {
        panic!("the probe's I is analog")
    };
    assert_eq!((i.count, i.samples.into_samples().count()), (200, 0));
}

/// `bundle_of`, its generator's first line declaring `roles` (JSON).
fn bundle_with_roles(recording: Recording, roles: &str) -> Vec<u8> {
    let bytes = encode(recording, &{
        let mut o = Options::default();
        o.level = 3;
        o
    })
    .unwrap();
    let footer = Footer::parse_file(&bytes).unwrap();
    let line = serde_json::json!({"id": "edge/100", "start": 100, "end": 200, "paint": "probe"});
    let mut files = sidecar_of(footer.header.content_id, &[line], &[], None);
    let roles: Vec<serde_json::Value> = serde_json::from_str(roles).unwrap();
    let jsonl = files.get_mut("in.dec.jsonl").unwrap();
    let rest = jsonl.split_once('\n').unwrap().1.to_owned();
    *jsonl = escapement_tickwave_format::writer::generator_head(
        "dec",
        None,
        footer.header.content_id,
        &roles,
    ) + "\n"
        + &rest;
    escapement_tickwave_format::bundle::bundle(&bytes, &footer, files, 3).unwrap()
}

#[test]
fn a_generators_roles_come_over_with_it_and_two_inputs_must_declare_a_role_alike() {
    let roles = r#"[{"name": "probe", "label": "probe drives"}, {"name": "target", "weight": 1}]"#;
    let a = bundle_with_roles(analyser(), roles);
    // The same declarations, fields in another order and a label left at its default.
    let p = bundle_with_roles(
        probe(),
        r#"[{"label": "probe drives", "name": "probe"}, {"weight": 1, "name": "target", "label": "target"}]"#,
    );
    let (out, _) = run(
        &[(a, "analyser", None), (p, "probe", None)],
        &settings(vec![]),
    )
    .unwrap();
    let files = bundled(&out).expect("bundled");
    let included: Vec<_> = files
        .iter()
        .filter(|(n, _)| n.ends_with(".jsonl"))
        .map(|(name, text)| escapement_tickwave_format::annotations::Included { name, text })
        .collect();
    let toml = files.keys().find(|n| n.ends_with(".toml")).unwrap();
    let (got, problems) = escapement_tickwave_format::annotations::roles(&files[toml], &included);
    assert_eq!(problems, Vec::<String>::new());
    let names: Vec<(&str, &str, f64)> = got
        .iter()
        .map(|r| (r.name.as_str(), r.label.as_str(), r.weight))
        .collect();
    assert_eq!(
        names,
        [("probe", "probe drives", 0.0), ("target", "target", 1.0)]
    );
    // Both generators' files declare them.
    for (name, text) in files.iter().filter(|(n, _)| n.ends_with(".jsonl")) {
        assert!(
            text.lines().next().unwrap().contains(r#""role":[{"#),
            "{name}: {text}"
        );
    }
    // Declared differently: the merge says which and where.
    let a = bundle_with_roles(analyser(), roles);
    let p = bundle_with_roles(
        probe(),
        r#"[{"name": "probe", "label": "probe drives", "weight": 2}]"#,
    );
    let Err(Error::Roles(why)) = run(
        &[(a, "analyser", None), (p, "probe", None)],
        &settings(vec![]),
    ) else {
        panic!("merged");
    };
    assert_eq!(
        why,
        "role \"probe\": input 1 (analyser): in.dec.jsonl and input 2 (probe): in.dec.jsonl declare it differently (weight)"
    );
}

/// The marker line as a run at `rate` Hz sees it over 3,000 ticks, named `name`: high for 20 ticks
/// every 100 from tick 100, and once more, from `pulse`, for 30 ticks between two of those.
fn marker_run(name: &str, rate: u64, pulse: i64) -> Recording {
    let timebase = Ratio::integer(rate).unwrap();
    let mut edges: Vec<i64> = (1..30).flat_map(|k| [100 * k, 100 * k + 20]).collect();
    edges.extend([pulse, pulse + 30]);
    edges.sort_unstable();
    Recording {
        timebase,
        length: 3_000,
        channels: vec![digital(name, false, edges, 3_000)],
        derived: Vec::new(),
        sources: vec![source("marker", timebase)],
    }
}

/// `marker_run`'s `digital 3.0` at 500 MHz with its pulse at 2,751, converted moved 40 ticks later,
/// as a probe's delay is, beside an unmoved EN: so on its own axis its edges lie 40 ticks after
/// their source ticks.
fn delayed_marker() -> Vec<u8> {
    use escapement_tickwave_import::convert::{self, Settings as ConvertSettings};
    let open = || {
        let mut r = marker_run("digital 3.0", 500_000_000, 2_751);
        r.channels.push(digital("EN", false, vec![], 3_000));
        Ok(r)
    };
    let mut out = Cursor::new(Vec::new());
    convert::convert(
        &open,
        &ConvertSettings {
            level: 3,
            offsets: vec![("digital 3.0".into(), "40".into())],
            ..ConvertSettings::default()
        },
        &Quiet,
        &mut out,
    )
    .unwrap();
    out.into_inner()
}

fn edge(channel: &str, rise: bool, from: Option<&str>) -> Anchor {
    Anchor::Edge {
        channel: channel.into(),
        rise,
        from: from.map(Into::into),
    }
}

fn anchored(anchor: Anchor) -> InputSettings {
    InputSettings {
        anchor: Some(anchor),
        ..InputSettings::default()
    }
}

#[test]
fn an_edge_anchor_reads_its_channel_at_the_last_colon_and_its_time_after_it() {
    assert_eq!(
        Anchor::edge("M:0:rise@1.6ms"),
        Ok(edge("M:0", true, Some("1.6ms")))
    );
    assert_eq!(
        Anchor::edge("digital 3.0:fall"),
        Ok(edge("digital 3.0", false, None))
    );
    assert_eq!(Anchor::edge("M:rise:fall"), Ok(edge("M:rise", false, None)));
    for wrong in ["M", "M:up", ":rise", "M:rise@"] {
        assert_eq!(
            Anchor::edge(wrong),
            Err(format!(
                "{wrong:?}: an edge is <channel>:rise or <channel>:fall, then @<time> where it has \
                 one"
            )),
        );
    }
    assert!(Anchor::edge("M:rise@soon").is_err());
}

#[test]
fn anchors_land_on_input_1s_to_the_tick_at_rates_that_differ_and_a_stretch() {
    // 96 MHz, 500 MHz and 3 MHz merge at 12 GHz, 125, 24 and 4,000 merged ticks a tick of each.
    // Each anchor is its run's pulse, looked for from past the periodic pulse before it: a's from
    // 1,221, b's from 5.49 us, its 2,745, and c's from 1,630.
    let files = [
        (file(marker_run("DIO3", 96_000_000, 1_250)), "a", None),
        (
            file(marker_run("digital 3.0", 500_000_000, 2_751)),
            "b",
            None,
        ),
        (file(marker_run("M:0", 3_000_000, 1_650)), "c", None),
    ];
    let (out, merged) = run(
        &files,
        &settings(vec![
            anchored(edge("DIO3", true, Some("1221"))),
            InputSettings {
                stretch: Some("+1000ppm".into()),
                ..anchored(edge("digital 3.0", true, Some("5.49us")))
            },
            anchored(edge("M:0", true, Some("1630"))),
        ]),
    )
    .unwrap();
    // a's pulse at 1,250 × 125 = 156,250. b's, stretched, at floor(2,751 × 24 × 1.001) =
    // floor(66,090.024), so b moves by 90,160; c's at 1,650 × 4,000 = 6,600,000, so c moves
    // 6,443,750 earlier, and starts the merged recording.
    assert_eq!(
        origins(&merged.header),
        [
            (6_443_750, None),
            (6_533_910, Some(90_160)),
            (0, Some(-6_443_750))
        ]
    );
    let (_, (edges, _)) = items(&out);
    for e in &edges {
        assert!(e.contains(&6_600_000), "{e:?}");
    }
}

#[test]
fn an_anchors_time_is_in_its_inputs_own_time_where_its_edges_lie() {
    // b's pulse, at its source's 2,751, lies at its own 2,791: the first rise from its own 5.58 us,
    // 2,790. From its source's 2,790 it would be the periodic one at 2,800, and from 5.58 us of the
    // merged recording's ticks one near its start.
    let a = || (file(marker_run("DIO3", 96_000_000, 1_250)), "a", None);
    let b = || (delayed_marker(), "b", None);
    let (out, merged) = run(
        &[a(), b()],
        &settings(vec![
            anchored(edge("DIO3", true, Some("1221"))),
            anchored(edge("digital 3.0", true, Some("5.58us"))),
        ]),
    )
    .unwrap();
    // 1,250 × 125 = 156,250, and 2,791 × 24 = 66,984: b moves by 89,266.
    assert_eq!(origins(&merged.header), [(0, None), (89_266, Some(89_266))]);
    let (_, (edges, _)) = items(&out);
    assert!(edges[0].contains(&156_250) && edges[1].contains(&156_250));
    // Without a time, the first such edge: a's at 100, b's at its own 140. 100 × 125 = 12,500, and
    // 140 × 24 = 3,360.
    let (_, merged) = run(
        &[a(), b()],
        &settings(vec![
            anchored(edge("DIO3", true, None)),
            anchored(edge("digital 3.0", true, None)),
        ]),
    )
    .unwrap();
    assert_eq!(origins(&merged.header), [(0, None), (9_140, Some(9_140))]);
}

#[test]
fn an_anchor_names_its_inputs_channel_as_the_input_does_taken_or_not() {
    let a = || (file(marker_run("DIO3", 96_000_000, 1_250)), "a", None);
    let first = || anchored(edge("DIO3", true, Some("1221")));
    // Taken under another name: 2,751 × 24 = 66,024, so b moves by 90,226.
    let b = || {
        (
            file(marker_run("digital 3.0", 500_000_000, 2_751)),
            "b",
            None,
        )
    };
    let renamed = |anchor| InputSettings {
        channels: vec![("digital 3.0".into(), Some("B".into()))],
        ..anchored(anchor)
    };
    let (_, merged) = run(
        &[a(), b()],
        &settings(vec![
            first(),
            renamed(edge("digital 3.0", true, Some("5.49us"))),
        ]),
    )
    .unwrap();
    assert_eq!(origins(&merged.header), [(0, None), (90_226, Some(90_226))]);
    let err = run(
        &[a(), b()],
        &settings(vec![first(), renamed(edge("B", true, None))]),
    )
    .err()
    .expect("refused");
    assert_eq!(
        err.to_string(),
        "input 2 (b): its anchor B:rise: it has no channel \"B\"; it has [\"digital 3.0\"]"
    );
    // Not taken at all: the delayed marker's EN alone, placed by its marker's pulse.
    let (_, merged) = run(
        &[a(), (delayed_marker(), "b", None)],
        &settings(vec![
            first(),
            InputSettings {
                channels: vec![("EN".into(), None)],
                ..anchored(edge("digital 3.0", true, Some("5.58us")))
            },
        ]),
    )
    .unwrap();
    assert_eq!(origins(&merged.header), [(0, None), (89_266, Some(89_266))]);
}

#[test]
fn an_edge_rises_or_falls_from_its_channels_level_and_one_an_input_lacks_is_refused() {
    let a = || (file(marker_run("DIO3", 96_000_000, 1_250)), "a", None);
    let p = || (file(probe()), "probe", None);
    // Both at 96 MHz. The probe's CLK is high from its start: it falls at 10 and 30, and rises at
    // 20. a's marker rises at 100 and falls at 120.
    for (rise, moved) in [(true, 80), (false, 110)] {
        let (_, merged) = run(
            &[a(), p()],
            &settings(vec![
                anchored(edge("DIO3", rise, None)),
                anchored(edge("CLK", rise, None)),
            ]),
        )
        .unwrap();
        assert_eq!(origins(&merged.header), [(0, None), (moved, Some(moved))]);
    }
    let first = || anchored(edge("DIO3", true, None));
    let refused = |files: &[File<'_>], inputs| {
        run(files, &settings(inputs))
            .err()
            .expect("refused")
            .to_string()
    };
    assert_eq!(
        refused(&[a(), p()], vec![first(), anchored(edge("X", true, None))]),
        "input 2 (probe): its anchor X:rise: it has no channel \"X\"; it has [\"CLK\", \"I\"]"
    );
    assert_eq!(
        refused(&[a(), p()], vec![first(), anchored(edge("I", false, None))]),
        "input 2 (probe): its anchor I:fall: \"I\" is analog, and an edge is a digital channel's"
    );
    assert_eq!(
        refused(
            &[a(), (file(verge("V")), "verge", None)],
            vec![first(), anchored(edge("P", true, None))]
        ),
        "input 2 (verge): its anchor P:rise: \"P\" is a derived channel, and an edge is a digital \
         channel's"
    );
    assert_eq!(
        refused(
            &[a(), p()],
            vec![first(), anchored(edge("CLK", true, Some("21")))]
        ),
        "input 2 (probe): its anchor CLK:rise@21: \"CLK\" has no rising edge at or after 21"
    );
    let once = Recording {
        channels: vec![digital("U", false, vec![50], 300)],
        ..probe()
    };
    assert_eq!(
        refused(
            &[a(), (file(once), "once", None)],
            vec![first(), anchored(edge("U", false, None))]
        ),
        "input 2 (once): its anchor U:fall: \"U\" has no falling edge"
    );
    assert_eq!(
        refused(
            &[a(), p()],
            vec![
                first(),
                InputSettings {
                    align: Some("5".into()),
                    ..anchored(edge("CLK", true, None))
                }
            ]
        ),
        "input 2 (probe) is given an anchor and an alignment, which each place it"
    );
    assert_eq!(
        refused(
            &[a(), p()],
            vec![InputSettings::default(), anchored(edge("CLK", true, None))]
        ),
        "input 2 (probe) is given an anchor, and input 1 none: an anchored input moves so its \
         anchor lands on input 1's"
    );
}

#[test]
fn an_anchor_in_a_merged_input_lies_where_its_source_puts_its_edge() {
    // The merged input ticks at 12 GHz: the probe's source has its tick 0 at 1,000, and its CLK,
    // high from its start, rises at 20 and is moved 1 later. With a third recording at 36 GHz, a
    // tick of the merged input is 3 merged ticks and one of the probe 375; stretched by 1.001, they
    // are 3.003 and 375.375. So the rise lies at floor(1,000 × 3.003) + floor(21 × 375.375) =
    // 3,003 + 7,882 = 10,885, and X's, at 10, moves by 10,875.
    let tb = Ratio::integer(36_000_000_000).unwrap();
    let c = Recording {
        timebase: tb,
        length: 3_000,
        channels: vec![digital("X", false, vec![10], 3_000)],
        derived: Vec::new(),
        sources: vec![source("third", tb)],
    };
    let (out, merged) = run(
        &[(merged_input(), "m", None), (file(c), "third", None)],
        &settings(vec![
            InputSettings {
                stretch: Some("+1000ppm".into()),
                ..anchored(edge("probe/CLK", true, None))
            },
            anchored(edge("X", true, None)),
        ]),
    )
    .unwrap();
    assert_eq!(
        origins(&merged.header),
        [(0, None), (3_003, Some(3_003)), (10_875, Some(10_875))]
    );
    let (h, (edges, _)) = items(&out);
    let names: Vec<&str> = h.channels.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["CLK", "probe/CLK", "I", "X"]);
    assert!(
        edges[1].contains(&10_885) && edges[3] == [10_885],
        "{edges:?}"
    );
}

#[test]
fn an_anchor_is_found_in_its_inputs_own_time_whatever_the_merge_moves_its_channel_by() {
    let a = || (file(marker_run("DIO3", 96_000_000, 1_250)), "a", None);
    let b = || {
        (
            file(marker_run("digital 3.0", 500_000_000, 2_751)),
            "b",
            None,
        )
    };
    let anchors = || {
        settings(vec![
            anchored(edge("DIO3", true, Some("1221"))),
            anchored(edge("digital 3.0", true, Some("5.49us"))),
        ])
    };
    // b's channel moved 5 of its ticks later, 120 merged ones: b still moves by 156,250 − 2,751 ×
    // 24 = 90,226, and its pulse lies 120 after a's.
    let (out, merged) = run(
        &[a(), b()],
        &Settings {
            offsets: vec![("digital 3.0".into(), "5".into())],
            ..anchors()
        },
    )
    .unwrap();
    assert_eq!(origins(&merged.header), [(0, None), (90_226, Some(90_226))]);
    let (_, (edges, _)) = items(&out);
    assert!(edges[0].contains(&156_250) && edges[1].contains(&156_370));
    assert!(!edges[1].contains(&156_250), "{edges:?}");
}

/// Two runs of `verge`, each carrying a line of generator `dec`, whose first line gives its
/// version, on one of its channels.
fn carrying() -> [File<'static>; 2] {
    use serde_json::json;
    let carry = |channel: &str, start: i64| {
        let bytes = file(verge("V"));
        let footer = Footer::parse_file(&bytes).unwrap();
        let id = footer.header.content_id;
        let line = json!({"id": format!("on/{start}"), "start": start, "channels": [channel]});
        let jsonl = escapement_tickwave_format::writer::generator_file(
            "dec",
            Some("9f3c2e1"),
            id,
            &[line.to_string()],
        );
        let hand = format!(
            "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\ninclude = [\"in.dec.jsonl\"]\n"
        );
        let files = BTreeMap::from([
            ("in.annotations.toml".to_owned(), hand),
            ("in.dec.jsonl".to_owned(), jsonl),
        ]);
        escapement_tickwave_format::bundle::bundle(&bytes, &footer, files, 3).unwrap()
    };
    [(carry("V", 0), "a", None), (carry("I", 10), "b", None)]
}

#[test]
fn overlay_puts_the_whole_sidecar_beside_the_merge_and_bundles_nothing() {
    let overlaid = Settings {
        stem: "m".into(),
        overlay: true,
        ..settings(vec![])
    };
    let (out, merged) = run(&carrying(), &overlaid).unwrap();
    assert_eq!(bundled(&out), None);
    let files = merged.sidecar.expect("the sidecar, to go beside the merge");
    let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
    // The second input's generator takes its stem, as a bundle names it.
    assert_eq!(
        names,
        ["m.annotations.toml", "m.dec.jsonl", "m.b-dec.jsonl"]
    );
    let id = merged.header.content_id;
    assert_eq!(
        files[0].1,
        format!(
            "format = \"tickwave-annotations/1.2\"\nrecording_id = \"{id}\"\ninclude = \
             [\"m.dec.jsonl\", \"m.b-dec.jsonl\"]\n\n\
             [[overlay]]\nlabel = \"V\"\nscale = \"shared\"\ntraces = [\n  {{ channel = \"V\" }},\n  \
             {{ channel = \"b/V\" }},\n]\n\n\
             [[overlay]]\nlabel = \"I\"\nscale = \"shared\"\ntraces = [\n  {{ channel = \"I\" }},\n  \
             {{ channel = \"b/I\" }},\n]\n\n\
             [[overlay]]\nlabel = \"P\"\nscale = \"shared\"\ntraces = [\n  {{ channel = \"P\" }},\n  \
             {{ channel = \"b/P\" }},\n]\n"
        )
    );
    // The same merge without the overlay: the same recording, and the generator files it bundles
    // are those beside, byte for byte.
    let (plain, without) = run(
        &carrying(),
        &Settings {
            overlay: false,
            ..overlaid
        },
    )
    .unwrap();
    assert_eq!(without.header.content_id, id);
    assert!(without.sidecar.is_none());
    let in_bundle = bundled(&plain).expect("bundled without the overlay");
    for (name, text) in &files[1..] {
        assert_eq!(in_bundle.get(name), Some(text), "{name}");
        assert!(text.starts_with("{\"format\":\"tickwave-annotations/1\",\"source\":"));
        assert!(text.contains(&format!(
            "\"version\":\"9f3c2e1\",\"recording_id\":\"{id}\""
        )));
    }
    assert!(
        in_bundle["m.annotations.toml"].contains("include = [\"m.dec.jsonl\", \"m.b-dec.jsonl\"]")
    );
    // The sidecar checks against the merged recording, and holds both annotations.
    let included: Vec<escapement_tickwave_format::annotations::Included<'_>> = (files[1..].iter())
        .map(|(name, text)| escapement_tickwave_format::annotations::Included { name, text })
        .collect();
    let checked = escapement_tickwave_format::annotations::resolve(
        &files[0].1,
        &included,
        &merged.header,
        None,
    )
    .unwrap();
    let ids: Vec<&str> = checked.annotations.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, ["dec/on/0", "b-dec/on/10"]);
}

#[test]
fn overlay_with_no_name_shared_bundles_as_without_it_and_says_so() {
    use serde_json::json;
    let line = json!({"id": "edge/100", "start": 100, "channels": ["CLK"]});
    let files = [
        (bundle_of(analyser(), &[line], &[], None), "analyser", None),
        (file(probe()), "probe", None),
    ];
    let s = Settings {
        overlay: true,
        ..settings(vec![])
    };
    // CLK is digital in both, and only the probe has I.
    let (out, merged) = run(&files, &s).unwrap();
    assert!(merged.sidecar.is_none());
    assert!(
        merged.notes.contains(&Note::NoOverlays),
        "{:?}",
        merged.notes
    );
    let (plain, _) = run(&files, &settings(vec![])).unwrap();
    assert_eq!(bundled(&out), bundled(&plain));
    assert!(bundled(&out).is_some());
}

/// A recording at verge's rate holding one analog channel for each of `channels`, a name and a
/// unit.
fn analog_only(channels: &[(&str, &str)]) -> Recording {
    let timebase = Ratio::integer(96_000_000).unwrap();
    let analog = |&(name, unit): &(&str, &str)| Channel {
        name: name.into(),
        source_name: name.to_lowercase(),
        source: 0,
        data: ChannelData::Analog(Analog {
            unit: unit.into(),
            first: 0,
            period: Ratio::integer(960).unwrap(),
            count: 3,
            breaks: Vec::new(),
            significant: None,
            samples: Samples::F32(Box::new([1.0, 2.0, 3.0].into_iter())),
            lost_before: 0,
            lost_after: 0,
            phase: None,
        }),
        shaping: Shaping::default(),
    };
    Recording {
        timebase,
        length: 9_600,
        channels: channels.iter().map(analog).collect(),
        derived: Vec::new(),
        sources: vec![source("meter", timebase)],
    }
}

#[test]
fn an_overlay_holds_a_stored_and_a_derived_channel_of_one_name_in_input_order() {
    // a's P is derived and named before b's stored P, which becomes b/P. In the merge, b's
    // channels come before any derived one.
    let inputs = || {
        [
            (file(verge("V")), "a", None),
            (file(analog_only(&[("Q", "A"), ("P", "W")])), "b", None),
            (file(analog_only(&[("Q", "mA")])), "c", None),
        ]
    };
    let overlaid = Settings {
        stem: "m".into(),
        overlay: true,
        ..settings(vec![])
    };
    let (out, merged) = run(&inputs(), &overlaid).unwrap();
    let h = Footer::parse_file(&out).unwrap().header;
    let names: Vec<&str> = (h.channels.iter().map(|c| c.name.as_str()))
        .chain(h.derived.iter().map(|d| d.name.as_str()))
        .collect();
    assert_eq!(names, ["V", "I", "Q", "b/P", "c/Q", "P"]);
    // The tables come in the order of each name's first channel in the merge, Q's before P's;
    // each table's traces in input order, a's derived P before b's stored one.
    let files = merged.sidecar.expect("the sidecar, to go beside the merge");
    assert_eq!(files.len(), 1);
    assert_eq!(
        files[0].1,
        format!(
            "format = \"tickwave-annotations/1.2\"\nrecording_id = \"{}\"\n\n\
             [[overlay]]\nlabel = \"Q\"\nscale = \"own\"\ntraces = [\n  {{ channel = \"Q\" }},\n  \
             {{ channel = \"c/Q\" }},\n]\n\n\
             [[overlay]]\nlabel = \"P\"\nscale = \"shared\"\ntraces = [\n  {{ channel = \"P\" }},\n  \
             {{ channel = \"b/P\" }},\n]\n",
            merged.header.content_id
        )
    );
    assert!(merged.notes.is_empty(), "{:?}", merged.notes);
    // With a's V moved, its P is left out of the merge, and so out of P's table, which then has
    // one trace and goes.
    let apart = Settings {
        offsets: vec![("V".into(), "8".into())],
        ..overlaid
    };
    let (_, merged) = run(&inputs(), &apart).unwrap();
    let hand = &merged.sidecar.expect("Q's table")[0].1;
    assert!(hand.contains("label = \"Q\""), "{hand}");
    assert!(!hand.contains("label = \"P\""), "{hand}");
    assert_eq!(
        (merged.notes.iter().map(|n| n.to_string())).collect::<Vec<_>>(),
        ["input 1 (a): derived channel P left out: its operands I and V are moved or cut apart"]
    );
}

#[test]
fn an_overlay_past_the_fourth_trace_dashes_and_a_sidecar_holds_64() {
    use escapement_tickwave_format::annotations::{overlays::LABEL_BYTES, resolve};
    let overlaid = Settings {
        stem: "m".into(),
        overlay: true,
        ..settings(vec![])
    };
    // Each is a sidecar the checker takes.
    let checks = |merged: &Merged| {
        let hand = &merged.sidecar.as_ref().expect("a sidecar")[0].1;
        assert_eq!(resolve(hand, &[], &merged.header, None).err(), None);
        hand.clone()
    };
    // I in 68 inputs: from the fifth trace, dots further apart for each, at most 64 line widths.
    let stems: Vec<String> = (0..68).map(|n| format!("r{n}")).collect();
    let inputs: Vec<File<'_>> = (stems.iter())
        .map(|stem| (file(analog_only(&[("I", "A")])), stem.as_str(), None))
        .collect();
    let hand = checks(&run(&inputs, &overlaid).unwrap().1);
    assert!(
        hand.contains(
            "traces = [\n  { channel = \"I\" },\n  { channel = \"r1/I\" },\n  { channel = \
             \"r2/I\" },\n  { channel = \"r3/I\" },\n  { channel = \"r4/I\", dash = [1, 2] },\n  \
             { channel = \"r5/I\", dash = [1, 3] },\n"
        ),
        "{hand}"
    );
    assert!(
        hand.ends_with(
            "  { channel = \"r65/I\", dash = [1, 63] },\n  { channel = \"r66/I\", dash = [1, 64] \
             },\n  { channel = \"r67/I\", dash = [1, 64] },\n]\n"
        ),
        "{hand}"
    );
    // 65 names two inputs share: the first 64 are overlaid, and the rest noted.
    let names: Vec<String> = (0..65).map(|n| format!("A{n}")).collect();
    let many = || {
        let channels: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "V")).collect();
        file(analog_only(&channels))
    };
    let (_, merged) = run(&[(many(), "x", None), (many(), "y", None)], &overlaid).unwrap();
    let hand = checks(&merged);
    assert_eq!(hand.matches("[[overlay]]").count(), 64);
    assert!(hand.contains("label = \"A63\"") && !hand.contains("\"A64\""));
    assert_eq!(merged.notes, [Note::OverlaysLeftOut { shared: 65 }]);
    // A name longer than a label may be: its table goes without one.
    let long = "L".repeat(LABEL_BYTES + 1);
    let one = || file(analog_only(&[(&long, "V")]));
    let (_, merged) = run(&[(one(), "x", None), (one(), "y", None)], &overlaid).unwrap();
    let hand = checks(&merged);
    assert!(
        hand.contains("\n[[overlay]]\nscale = \"shared\"\n"),
        "{hand}"
    );
}

/// A sidecar's files by name: a hand-written file of minor version `minor` for the recording `id`
/// that includes `generators`' files in the order given, with `more` after; each generator's file
/// `<name>.jsonl`, its first line holding `keys` too, and its lines.
fn sidecar_with(
    id: &str,
    minor: &str,
    more: &str,
    generators: &[(&str, serde_json::Value, &[&str])],
) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    let mut include = Vec::new();
    for (source, keys, lines) in generators {
        let mut head = serde_json::json!({
            "format": "tickwave-annotations/1", "source": source, "recording_id": id,
        });
        for (key, value) in keys.as_object().unwrap() {
            head[key] = value.clone();
        }
        let name = format!("{source}.jsonl");
        files.insert(
            name.clone(),
            [&[&*head.to_string()], *lines].concat().join("\n") + "\n",
        );
        include.push(name);
    }
    let hand = format!(
        "format = \"tickwave-annotations/1{minor}\"\nrecording_id = \"{id}\"\ninclude = \
         {include:?}\n{more}"
    );
    files.insert("in.annotations.toml".into(), hand);
    files
}

/// `bytes` with `sidecar` bundled, or beside it.
fn holding(
    bytes: Vec<u8>,
    stem: &str,
    sidecar: BTreeMap<String, String>,
    bundle: bool,
) -> File<'_> {
    if !bundle {
        return (bytes, stem, Some(sidecar));
    }
    let footer = Footer::parse_file(&bytes).unwrap();
    let bundled = escapement_tickwave_format::bundle::bundle(&bytes, &footer, sidecar, 3).unwrap();
    (bundled, stem, None)
}

fn id_of(bytes: &[u8]) -> String {
    let header = Footer::parse_file(bytes).unwrap().header;
    header.content_id.to_string()
}

/// A merge's sidecar, bundled or to go beside it, held to every check: its annotations, and its
/// roles in order.
fn checked(
    out: &[u8],
    merged: &Merged,
) -> (
    Vec<escapement_tickwave_format::annotations::Annotation>,
    Vec<escapement_tickwave_format::annotations::Role>,
) {
    use escapement_tickwave_format::annotations::{Included, hand_written, resolve, roles};
    let beside = merged.sidecar.clone().map(BTreeMap::from_iter);
    let Some(files) = beside.or_else(|| bundled(out)) else {
        return Default::default();
    };
    let hand = hand_written(files.keys().map(String::as_str)).unwrap();
    let included: Vec<Included<'_>> = (files.iter().filter(|(name, _)| *name != hand))
        .map(|(name, text)| Included { name, text })
        .collect();
    let checked = resolve(&files[hand], &included, &merged.header, None)
        .unwrap_or_else(|problems| panic!("{problems:#?}\n{files:#?}"));
    (checked.annotations, roles(&files[hand], &included).0)
}

fn said(merged: &Merged) -> Vec<String> {
    merged.notes.iter().map(|n| n.to_string()).collect()
}

/// ANNOTATIONS.md, "Merging": a sidecar made for another recording is left out whole, and a
/// generator's file made for one by itself, each named with both ids. The recordings still merge.
#[test]
fn a_sidecar_made_for_another_recording_is_left_out_of_a_merge() {
    use serde_json::json;
    let other = format!("blake3:{}", "7".repeat(64));
    let line: &[&str] = &[r#"{"id":"x","start":100,"end":200}"#];
    for bundle in [false, true] {
        let a = file(analyser());
        let id = id_of(&a);
        let merge = |sidecar| {
            let files = [
                holding(a.clone(), "a", sidecar, bundle),
                (file(probe()), "probe", None),
            ];
            let (out, merged) = run(&files, &settings(vec![])).unwrap();
            let ids = checked(&out, &merged).0.into_iter().map(|a| a.id);
            (ids.collect::<Vec<_>>(), said(&merged))
        };
        // Its generator's file says this recording, but the sidecar is the hand-written file's.
        let mut stale = sidecar_with(&id, "", "", &[("gen", json!({}), line)]);
        let hand = stale.get_mut("in.annotations.toml").unwrap();
        *hand = hand.replace(&id, &other) + "\n[[annotation]]\nid = \"mine\"\nstart = 1\n";
        assert_eq!(
            merge(stale),
            (
                vec![],
                vec![format!(
                    "input 1 (a): its sidecar is left out: in.annotations.toml was made for \
                     {other}, but the recording is {id}"
                )]
            )
        );
        let one = [
            ("old", json!({"recording_id": other}), line),
            ("new", json!({}), line),
        ];
        assert_eq!(
            merge(sidecar_with(&id, "", "", &one)),
            (
                vec!["new/x".to_owned()],
                vec![
                    format!(
                        "input 1 (a): its sidecar's old.jsonl is left out: it was made for \
                         {other}, but the recording is {id}"
                    ),
                    "input 1 (a): 1 generated annotation carried".to_owned()
                ]
            )
        );
    }
}

/// ANNOTATIONS.md, "Merging": a line that breaks a rule against its input's recording is left out
/// and named, though the merge's names, ticks and length would let it pass. What a merge takes of
/// a sidecar is the same from beside and from a bundle.
#[test]
fn a_line_that_breaks_a_rule_in_its_input_is_left_out_and_named() {
    use serde_json::json;
    let lines = [
        r#"{"id":"text","start":10,"end":60,"channels":"CLK"}"#,
        r#"{"id":"nope","start":10,"end":60,"channels":["CLK","NOPE"]}"#,
        // The merge runs to 1,500 of the analyser's ticks: `past` and `over` fit it.
        r#"{"id":"past","start":1000}"#,
        r#"{"id":"over","start":900,"end":1200}"#,
        r#"{"id":"measured","start":10,"measure":{"channel":"CLK","what":"rate"}}"#,
        // A line past the end gives no id, and any other does.
        r#"{"id":"past","start":20}"#,
        r#"{"id":"nope","start":30}"#,
        r#"{"id":"point","start":40,"end":50}"#,
    ];
    let a = file(analyser());
    let mut got = Vec::new();
    for bundle in [false, true] {
        let sidecar = sidecar_with(&id_of(&a), "", "", &[("gen", json!({}), &lines)]);
        let files = [
            holding(a.clone(), "a", sidecar, bundle),
            (file(probe()), "probe", None),
        ];
        let (out, merged) = run(&files, &settings(vec![])).unwrap();
        assert_eq!(merged.header.length, 37_500);
        let spans: Vec<(String, i64, Option<i64>)> = (checked(&out, &merged).0.into_iter())
            .map(|a| (a.id, a.start, a.end))
            .collect();
        assert_eq!(
            spans,
            [
                ("gen/over".to_owned(), 21_600, Some(24_000)),
                ("gen/past".to_owned(), 480, None),
                ("gen/point".to_owned(), 960, Some(1_200)),
            ]
        );
        let notes = said(&merged);
        let (start, named) = notes[1].split_once("rules: ").unwrap();
        assert_eq!(
            start,
            "input 1 (a): 5 generated annotations left out for breaking ANNOTATIONS.md's "
        );
        let mut named: Vec<&str> = named.split("; ").collect();
        named.sort_unstable();
        assert_eq!(
            named,
            [
                "gen/measured: measure needs a span, not a point",
                "gen/nope: an id its generator has given already",
                "gen/nope: no channel \"NOPE\"",
                "gen/past: starts at or past the length, 1000",
                "gen/text: invalid type: string \"CLK\", expected a sequence at line 1 column 49",
            ]
        );
        got.push(out);
    }
    assert!(
        got[0] == got[1],
        "a merge differs from beside and from a bundle"
    );
}

/// A line whose `end` is null breaks a rule, as no part holds one: a merge leaves it out and names
/// it. It comes in a sidecar beside its recording.
#[test]
fn a_line_with_a_null_end_is_left_out_and_named() {
    let a = file(analyser());
    let line: &[&str] = &[r#"{"id":"1","start":10,"end":null}"#];
    let sidecar = sidecar_with(&id_of(&a), "", "", &[("gen", serde_json::json!({}), line)]);
    let files = [(a, "a", Some(sidecar)), (file(probe()), "b", None)];
    let (_, merged) = run(&files, &settings(vec![])).unwrap();
    let notes = said(&merged);
    assert!(
        notes[0].starts_with("input 1 (a): 1 generated annotation left out")
            && notes[0].contains("gen/1: "),
        "{notes:?}"
    );
}

/// A note names the first eight lines left out, and counts the rest.
#[test]
fn a_note_names_the_first_lines_left_out() {
    let lines: Vec<String> = (0..10)
        .map(|i| format!(r#"{{"id":"{i}","start":1000}}"#))
        .collect();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let a = file(analyser());
    let sidecar = sidecar_with(&id_of(&a), "", "", &[("g", serde_json::json!({}), &lines)]);
    let files = [(a, "a", Some(sidecar)), (file(probe()), "probe", None)];
    let (_, merged) = run(&files, &settings(vec![])).unwrap();
    let notes = said(&merged);
    let last = "g/7: starts at or past the length, 1000; and 2 more";
    assert!(
        notes[0].contains("10 generated") && notes[0].ends_with(last),
        "{notes:?}"
    );
}

/// ANNOTATIONS.md, "Merging": the generators keep `include`'s order, and each role a carried line
/// paints with comes along from the file that declares it, in the sidecar's order.
#[test]
fn a_merge_carries_the_roles_its_lines_paint_with_in_the_sidecars_order() {
    use serde_json::json;
    let paints =
        |id: &str, role: &str| format!(r#"{{"id":"{id}","start":10,"end":60,"paint":"{role}"}}"#);
    let (probe_line, mark, neither) = (
        paints("1", "probe"),
        paints("2", "mark"),
        paints("3", "neither"),
    );
    let hand = "\n[[role]]\nname = \"unused\"\n\n[[role]]\nname = \"neither\"\n\n[[role]]\nname = \
                \"probe\"\nweight = 2\n";
    let wire: &[&str] = &[&probe_line, &neither];
    let marks: &[&str] = &[&mark];
    // Its one line lies past the recording's end, so only its roles are any use.
    let gone: &[&str] = &[r#"{"id":"4","start":1000000000}"#];
    let role = |names: &[&str]| -> serde_json::Value {
        let tables: Vec<_> = names.iter().map(|n| json!({"name": n})).collect();
        json!({"role": tables})
    };
    let cases = [
        // From the hand-written file, but not the one no line paints with.
        (
            hand,
            vec![("wire", json!({}), wire), ("marks", role(&["mark"]), marks)],
            &["wire/1", "wire/3", "marks/2"][..],
            &["neither", "probe", "mark"][..],
            r#""role":[{"name":"neither"},{"name":"probe","weight":2},{"name":"mark"}]"#,
        ),
        // From a generator's file the merge carries no line of.
        (
            "",
            vec![
                ("wire", role(&["neither"]), wire),
                ("gone", role(&["unused", "probe"]), gone),
            ],
            &["wire/1", "wire/3"],
            &["neither", "probe"],
            r#""role":[{"name":"neither"},{"name":"probe"}]"#,
        ),
        // Declared alike in both, in another order: the first of them takes the trace's colour.
        (
            "\n[[role]]\nname = \"neither\"\n\n[[role]]\nname = \"probe\"\n",
            vec![("wire", role(&["probe", "neither"]), wire)],
            &["wire/1", "wire/3"],
            &["neither", "probe"],
            r#""role":[{"name":"neither"},{"name":"probe"}]"#,
        ),
        // Its generators' own, each where it was.
        (
            "",
            vec![
                ("wire", role(&["probe", "neither", "unused"]), wire),
                ("marks", role(&["mark"]), marks),
            ],
            &["wire/1", "wire/3", "marks/2"],
            &["probe", "neither", "unused", "mark"],
            r#""role":[{"name":"probe"},{"name":"neither"},{"name":"unused"}]"#,
        ),
    ];
    for (hand, generators, ids, roles, declared) in cases {
        for (bundle, overlay) in [(false, false), (true, false), (false, true)] {
            let a = file(verge("V"));
            let sidecar = sidecar_with(&id_of(&a), "", hand, &generators);
            let files = [
                holding(a, "a", sidecar, bundle),
                (file(verge("V")), "b", None),
            ];
            let s = Settings {
                stem: "m".into(),
                overlay,
                ..settings(vec![])
            };
            let (out, merged) = run(&files, &s).unwrap();
            let (annotations, got) = checked(&out, &merged);
            let got: Vec<&str> = got.iter().map(|r| r.name.as_str()).collect();
            assert_eq!(got, roles);
            let got: Vec<&str> = annotations.iter().map(|a| a.id.as_str()).collect();
            assert_eq!(got, ids);
            let files = (merged.sidecar.map(BTreeMap::from_iter))
                .or_else(|| bundled(&out))
                .unwrap();
            let first = files["m.wire.jsonl"].lines().next().unwrap();
            assert!(first.contains(declared), "{first}");
        }
    }
}

/// Two inputs' hand-written files that declare one role differently stop the merge where lines of
/// both paint with it, as two generators' do.
#[test]
fn hand_written_roles_two_inputs_declare_differently_stop_a_merge() {
    let of = |recording: Recording, stem, colour: &str, line: &str| {
        let bytes = file(recording);
        let hand = format!("\n[[role]]\nname = \"probe\"\ncolour = \"{colour}\"\n");
        let generators: &[(&str, _, &[&str])] = &[("gen", serde_json::json!({}), &[line])];
        let sidecar = sidecar_with(&id_of(&bytes), "", &hand, generators);
        (bytes, stem, Some(sidecar))
    };
    let painted = r#"{"id":"1","start":10,"end":60,"paint":"probe"}"#;
    let merge = |line| {
        let a = of(analyser(), "a", "#ff0000", painted);
        let b = of(probe(), "b", "#00ff00", line);
        run(&[a, b], &settings(vec![])).map(|(out, merged)| checked(&out, &merged).1.len())
    };
    let Err(Error::Roles(why)) = merge(painted) else {
        panic!("merged");
    };
    assert_eq!(
        why,
        "role \"probe\": input 1 (a): in.annotations.toml and input 2 (b): in.annotations.toml \
         declare it differently (colour)"
    );
    assert_eq!(merge(r#"{"id":"1","start":10}"#).unwrap(), 1);
}

/// A role keeps the key this version doesn't know, whether the hand-written file or a generator's is
/// of the later minor version that allows it, in a first line that names that version.
#[test]
fn a_role_of_a_later_minor_version_comes_over_whole() {
    use serde_json::json;
    let paints = |role: &str| format!(r#"{{"id":"{role}","start":10,"end":60,"paint":"{role}"}}"#);
    let (probe_line, neither) = (paints("probe"), paints("neither"));
    let lines: &[&str] = &[&probe_line, &neither];
    let hand = "\n[[role]]\nname = \"neither\"\n\n[[role]]\nname = \"probe\"\n";
    let its_own = json!({
        "format": "tickwave-annotations/1.9", "role": [{"name": "probe", "shade": 1}],
    });
    for (minor, hand, keys) in [
        (".9", format!("{hand}shade = 1\n"), json!({})),
        ("", hand.to_owned(), its_own),
    ] {
        let a = file(analyser());
        let sidecar = sidecar_with(&id_of(&a), minor, &hand, &[("gen", keys, lines)]);
        let files = [(a, "a", Some(sidecar)), (file(probe()), "b", None)];
        let (out, merged) = run(&files, &settings(vec![])).unwrap();
        let roles = checked(&out, &merged).1.into_iter().map(|r| r.name);
        assert_eq!(roles.collect::<Vec<_>>(), ["neither", "probe"]);
        let files = bundled(&out).unwrap();
        let first = files["merged.gen.jsonl"].lines().next().unwrap();
        for part in [
            r#""format":"tickwave-annotations/1.9""#,
            r#""role":[{"name":"neither"},{"name":"probe","shade":1}]"#,
        ] {
            assert!(first.contains(part), "{first}");
        }
    }
}

/// A role as the random sidecars declare it, alike in every file.
fn pooled_role(name: &str) -> serde_json::Value {
    use serde_json::json;
    match name {
        "probe" => json!({"name": name, "label": "probe drives", "colour": ["#8a8a8a", "#5c5c5c"]}),
        "target" => json!({"name": name, "weight": 2}),
        "neither" => json!({"name": name, "dash": [2, 1]}),
        _ => json!({"name": name}),
    }
}

/// A sidecar that checks, of up to four generators whose files the hand-written one includes in
/// any order, for the recording `id` of `length` ticks at 96 MHz: its channels V and I, and D where
/// it has `digital`.
fn random_sidecar(
    rng: &mut fastrand::Rng,
    id: &str,
    length: i64,
    channels: &[&str],
    digital: Option<&str>,
) -> BTreeMap<String, String> {
    use serde_json::{Value, json};
    const ROLES: [&str; 6] = ["probe", "target", "neither", "a", "b", "c"];
    let some = |rng: &mut fastrand::Rng, of: &[&str]| {
        let mut of = of.to_vec();
        rng.shuffle(&mut of);
        of.truncate(rng.usize(0..=of.len()));
        of.into_iter().map(str::to_owned).collect::<Vec<_>>()
    };
    let hand_roles = some(rng, &ROLES);
    let mut sources = some(rng, &["wire", "marks", "a-9", "zed"]);
    if sources.is_empty() {
        sources.push("wire".into());
    }
    let own: Vec<Vec<String>> = sources.iter().map(|_| some(rng, &ROLES[..4])).collect();
    let declared: Vec<&String> = own.iter().flatten().chain(&hand_roles).collect();
    let files: Vec<(Value, Vec<String>)> = own
        .iter()
        .map(|own| {
            let lines = (0..rng.usize(0..6)).map(|i| {
                let start = rng.i64(0..length);
                let mut line = json!({"id": i.to_string(), "start": start});
                if rng.bool() {
                    line["start"] = format!("{} us", start as f64 / 96.0).into();
                }
                let end = rng.bool().then(|| rng.i64(start..=length));
                if let Some(end) = end {
                    line["end"] = end.into();
                }
                match rng.u8(0..4) {
                    0 => {}
                    1 => line["channels"] = json!([]),
                    2 => line["channels"] = Value::Null,
                    _ => line["channels"] = some(rng, channels).into(),
                }
                if let (Some(d), true, true) = (digital, end.is_some(), rng.bool()) {
                    line["measure"] = json!({"channel": d, "what": "rate"});
                }
                if let (Some(role), true) = (rng.choice(&declared), rng.bool()) {
                    line["paint"] = role.as_str().into();
                }
                if rng.bool() {
                    line["values"] = json!({"n": "1.5 V"});
                }
                line.to_string()
            });
            let lines = lines.collect();
            let mut roles: Vec<Value> = own.iter().map(|name| pooled_role(name)).collect();
            // A default spelt out is the same declaration.
            if let Some(role) = roles.iter_mut().find(|r| r.get("label").is_none()) {
                role["label"] = role["name"].clone();
            }
            let keys = match roles.is_empty() {
                true => json!({}),
                false => json!({"role": roles}),
            };
            (keys, lines)
        })
        .collect();
    let mut hand = String::new();
    for name in &hand_roles {
        hand += "\n[[role]]\n";
        for (key, value) in pooled_role(name).as_object().unwrap() {
            hand += &format!("{key} = {value}\n");
        }
    }
    if rng.bool() {
        hand += "\n[[annotation]]\nid = \"mine\"\nstart = 1\n";
    }
    let lines: Vec<Vec<&str>> = (files.iter())
        .map(|(_, lines)| lines.iter().map(String::as_str).collect())
        .collect();
    let generators: Vec<(&str, Value, &[&str])> = (sources.iter().zip(&files).zip(&lines))
        .map(|((source, (keys, _)), lines)| (source.as_str(), keys.clone(), &lines[..]))
        .collect();
    sidecar_with(id, "", &hand, &generators)
}

/// The merge of sidecars that check is a sidecar that checks, in their order: each input's
/// annotations as its own check lists them, and each role they paint with as it declares it.
/// Beside its recording or bundled in it, a sidecar gives the same merge.
#[test]
fn a_merge_of_random_sidecars_that_check_gives_one_that_checks() {
    use escapement_tickwave_format::annotations::{Included, Role, resolve, roles};
    let (mut painted, mut moved) = (0, 0);
    for seed in 0..100 {
        let mut rng = fastrand::Rng::with_seed(seed);
        let recordings = [
            (file(probe()), &["CLK", "I"][..], Some("CLK")),
            (file(verge("V")), &["V", "I"], None),
        ];
        let mut sidecars = Vec::new();
        let (mut ids, mut names): (Vec<String>, Vec<Role>) = Default::default();
        for ((bytes, channels, digital), stem) in recordings.iter().zip(["a b", "c\\d"]) {
            let header = Footer::parse_file(bytes).unwrap().header;
            let id = header.content_id.to_string();
            let sidecar = random_sidecar(&mut rng, &id, header.length, channels, *digital);
            let included: Vec<Included<'_>> = (sidecar.iter())
                .filter(|(name, _)| name.ends_with(".jsonl"))
                .map(|(name, text)| Included { name, text })
                .collect();
            let hand = &sidecar["in.annotations.toml"];
            let checked = resolve(hand, &included, &header, None)
                .unwrap_or_else(|problems| panic!("seed {seed}: {problems:#?}\n{sidecar:#?}"));
            let annotations: Vec<_> = (checked.annotations.into_iter())
                .filter(|a| a.source.is_some())
                .collect();
            // A generator both have takes the second's stem, in which no name holds a backslash.
            let taken: Vec<String> = (sidecars.first().into_iter())
                .flat_map(|first: &BTreeMap<String, String>| first.keys())
                .filter_map(|name| Some(name.strip_suffix(".jsonl")?.to_owned()))
                .collect();
            let as_merged = |id: &str| {
                let source = id.split('/').next().unwrap();
                match taken.iter().any(|t| t == source) {
                    true => format!("{}-{id}", stem.replace([' ', '\\'], "_")),
                    false => id.to_owned(),
                }
            };
            ids.extend(annotations.iter().map(|a| as_merged(&a.id)));
            let (all, _) = roles(hand, &included);
            let carried = |role: &Role| {
                let own = |inc: &Included<'_>| {
                    let source = inc.name.strip_suffix(".jsonl").unwrap();
                    (annotations.iter()).any(|a| a.source.as_deref() == Some(source))
                        && escapement_tickwave_format::annotations::generator_roles(inc.text)
                            .iter()
                            .any(|r| r["name"] == role.name)
                };
                let paints = annotations
                    .iter()
                    .any(|a| a.paint.as_ref() == Some(&role.name));
                painted += usize::from(paints);
                moved += usize::from(paints && !included.iter().any(own));
                paints || included.iter().any(own)
            };
            let along: Vec<Role> = all.into_iter().filter(carried).collect();
            for role in along {
                if !names.contains(&role) {
                    names.push(role);
                }
            }
            sidecars.push(sidecar);
        }
        let overlay = rng.bool();
        let s = Settings {
            overlay,
            ..settings(vec![])
        };
        let merges = [false, true].map(|bundle| {
            let files: Vec<File<'_>> = (recordings.iter().zip(&sidecars).zip(["a b", "c\\d"]))
                .map(|(((bytes, ..), sidecar), stem)| {
                    holding(bytes.clone(), stem, sidecar.clone(), bundle)
                })
                .collect();
            let (out, merged) = run(&files, &s).unwrap();
            let (annotations, roles) = checked(&out, &merged);
            let sidecar = merged.sidecar;
            let got: Vec<String> = annotations.into_iter().map(|a| a.id).collect();
            assert_eq!(
                got, ids,
                "seed {seed}, bundled {bundle}: {:?}",
                merged.notes
            );
            assert_eq!(
                roles,
                names,
                "seed {seed}, bundled {bundle}: {sidecars:#?} gave {:#?}",
                sidecar
                    .clone()
                    .map(BTreeMap::from_iter)
                    .or_else(|| bundled(&out))
            );
            (out, sidecar)
        });
        assert!(
            merges[0] == merges[1],
            "seed {seed}: beside and bundled differ"
        );
    }
    // The cases a merge has to do something for do come up.
    assert!(
        painted > 100 && moved > 20,
        "{painted} painted, {moved} moved"
    );
}
