use escapement_tickwave_format::decode::{
    BlockChannel, DecodeError, FIRST_READ, Footer, Index, from_memory,
};
use escapement_tickwave_format::encode::{EncodeError, Options, WriteError, encode};
use escapement_tickwave_format::header::AnalogCoding;
use escapement_tickwave_format::model::{
    Analog, Channel, ChannelData, Digital, Ratio, Recording, Sample, Samples, Source, SourceFormat,
};
use escapement_tickwave_format::overview::DigitalBucket;
use escapement_tickwave_format::verify::{VerifyError, verify};

const EDGES_A: [i64; 9] = [1, 2, 3, 100, 101, 200, 5000, 9999, 10000];
/// Ticks 0..=10,000: A's last edge and V's last sample sit on the final tick.
const LENGTH: i64 = 10_001;

/// Sample i of V sits at tick 10 i, so samples share ticks 100 and 200 with A's edges.
fn value(i: u64) -> f32 {
    match i {
        7 => f32::NAN,
        8 => -0.0,
        _ => i as f32 * 0.5 - 3.0,
    }
}

fn recording(edges_a: Vec<i64>, values: Vec<f32>) -> Recording {
    let count = values.len() as u64;
    Recording {
        timebase: Ratio::integer(1_000_000_000).unwrap(),
        length: LENGTH,
        channels: vec![
            Channel {
                name: "A".into(),
                source_name: "a".into(),
                source: 0,
                data: ChannelData::Digital(Digital {
                    initial: true,
                    end: LENGTH,
                    count: edges_a.len() as u64,
                    edges: Box::new(edges_a.into_iter()),
                    gaps: Vec::new(),
                }),
                shaping: Default::default(),
            },
            Channel {
                name: "B".into(),
                source_name: "b".into(),
                source: 0,
                data: ChannelData::Digital(Digital {
                    initial: false,
                    end: 9001,
                    edges: Box::new(std::iter::empty()),
                    count: 0,
                    gaps: Vec::new(),
                }),
                shaping: Default::default(),
            },
            Channel {
                name: "V".into(),
                source_name: "v".into(),
                source: 0,
                data: ChannelData::Analog(Analog {
                    significant: None,
                    unit: "V".into(),
                    first: 0,
                    period: Ratio::integer(10).unwrap(),
                    count,
                    breaks: Vec::new(),
                    lost_before: 0,
                    lost_after: 0,
                    samples: Samples::F32(Box::new(values.into_iter())),
                    phase: None,
                }),
                shaping: Default::default(),
            },
        ],
        derived: Vec::new(),
        sources: vec![Source::new(
            SourceFormat::Other("test".into()),
            Ratio::integer(1_000_000_000).unwrap(),
        )],
    }
}

fn values() -> Vec<f32> {
    (0..1000).map(value).collect()
}

fn small_blocks() -> Options {
    let mut o = Options::default();
    o.block_bytes = 64;
    o
}

#[test]
fn round_trips_through_many_blocks() {
    let file = encode(recording(EDGES_A.to_vec(), values()), &small_blocks()).unwrap();
    verify(&file[..], recording(EDGES_A.to_vec(), values())).unwrap();
    let index = Index::of_file(&file).unwrap();
    assert!(
        index.blocks[2].len() > 20,
        "{} blocks",
        index.blocks[2].len()
    );
    let mut edges: Vec<i64> = Vec::new();
    let mut levels = Vec::new();
    for block in index.channel_blocks(&file, 0).unwrap() {
        let BlockChannel::Digital {
            initial, edges: e, ..
        } = &block.data
        else {
            panic!("A is digital")
        };
        levels.push((block.start, *initial));
        for &t in e {
            assert!(t >= block.start && t < block.end, "{t} in its block");
        }
        edges.extend(e);
    }
    let mut samples = 0;
    for block in index.channel_blocks(&file, 2).unwrap() {
        let BlockChannel::Analog {
            first_index,
            values: v,
        } = &block.data
        else {
            panic!("V is analog")
        };
        assert_eq!(*first_index, samples);
        for (k, x) in v.iter().enumerate() {
            let tick = 10 * (first_index + k as u64) as i64;
            assert!(tick >= block.start && tick < block.end);
            let Sample::F32(x) = x else {
                panic!("V stores f32 values");
            };
            assert_eq!(x.to_bits(), value(first_index + k as u64).to_bits());
        }
        samples += v.len() as u64;
    }
    assert_eq!(edges, EDGES_A);
    assert_eq!(samples, 1000);
    // A starts high and flips at each edge: the level at a block's start is high exactly when
    // an even number of edges came before it.
    for (start, level) in levels {
        let before = EDGES_A.iter().filter(|&&t| t < start).count();
        assert_eq!(level, before % 2 == 0, "block at {start}");
    }
}

/// FORMAT.md, "Blocks": each channel's blocks tile the axis on their own, the first from tick 0,
/// each from the end of the one before, the last to the length, and each block holds its own
/// channel's items alone, so a channel with few items has few blocks.
#[test]
fn each_channels_blocks_tile_the_axis_and_hold_only_its_items() {
    let file = encode(recording(EDGES_A.to_vec(), values()), &small_blocks()).unwrap();
    let index = Index::of_file(&file).unwrap();
    for (c, blocks) in index.blocks.iter().enumerate() {
        assert_eq!(blocks[0].start, 0, "channel {c}");
        assert!(
            blocks.windows(2).all(|w| w[0].end == w[1].start),
            "channel {c}"
        );
        assert_eq!(blocks.last().unwrap().end, LENGTH, "channel {c}");
        for (i, b) in index.channel_blocks(&file, c).unwrap().iter().enumerate() {
            assert_eq!(b.channel, c, "channel {c}, block {i}");
        }
    }
    // A's nine edges are 41 bytes of section at most: a block. B, with none, one block. V, 4 KB
    // of samples at 64 bytes a block, many.
    let counts: Vec<usize> = index.blocks.iter().map(Vec::len).collect();
    assert_eq!(counts[..2], [1, 1]);
    assert!(counts[2] > 50, "{counts:?}");
}

#[test]
fn the_overview_matches_the_edges() {
    let options = {
        let mut o = Options::default();
        o.overview_shift = Some(13);
        o
    };
    let file = encode(recording(EDGES_A.to_vec(), values()), &options).unwrap();
    let head = Footer::parse_file(&file).unwrap();
    // 10,001 ticks fit one level of 2^13-tick buckets, A's strip: 0..8191 and 8192..10000.
    assert_eq!(head.channels[0].strip_shift, 13);
    let strip = head.strip(0).unwrap();
    // Bucket 0: high at the start, seven edges (1-3, 100, 101, 200, 5000), high 1 + 1 + 1 + 4,800
    // of its 8,192 ticks: density 1 + 4 x 2 + 3 = 12, duty floor(142,676 / 16,384) = 8.
    // Bucket 1, 8,192..10,001: low, high only at 9,999, two edges: density 5, duty 0.
    let bucket = |density, duty| Some(DigitalBucket { density, duty });
    assert_eq!(strip.data.digital(0), bucket(12, 8));
    assert_eq!(strip.data.digital(1), bucket(5, 0));
}

/// FORMAT.md, "Overview": each channel's finest level puts about 64 of its items in a bucket,
/// the whole number nearest log2(64 t), where t is its axis ticks an item; one with no item
/// takes 62. The recording's shift is the densest's, and a channel states its own where it
/// differs.
#[test]
fn each_channels_finest_level_holds_about_64_of_its_items_a_bucket() {
    let file = encode(recording(EDGES_A.to_vec(), values()), &Options::default()).unwrap();
    let h = Footer::parse_file(&file).unwrap().header;
    // V: a sample every 10 ticks, log2(640) = 9.3. A: 9 edges over 10,001 ticks, log2(71,118)
    // = 16.1. B: no edge.
    assert_eq!(h.overview_shift, 9);
    let shifts: Vec<Option<u8>> = h.channels.iter().map(|c| c.overview_shift).collect();
    assert_eq!(shifts, [Some(16), Some(62), None]);
    assert_eq!(
        (0..3).map(|o| h.shift(o).unwrap()).collect::<Vec<_>>(),
        [16, 62, 9]
    );
}

#[test]
fn codes_round_trip_exactly() {
    let coding = AnalogCoding::Codes {
        bits: 12,
        scale: 0.5,
        offset: -3.0,
    };
    // Every value is -3 + 0.5 k: codes reproduce them.
    let exact: Vec<f32> = (0..1000).map(|i| (i % 4000) as f32 * 0.5 - 3.0).collect();
    let options = {
        let mut o = small_blocks();
        o.analog = vec![None, None, Some(coding)];
        o
    };
    let file = encode(recording(EDGES_A.to_vec(), exact.clone()), &options).unwrap();
    verify(&file[..], recording(EDGES_A.to_vec(), exact)).unwrap();
}

/// A codes coding's scale reads back as the f64 written, whatever its digits: serde_json parses a
/// number to the nearest f64 only with `float_roundtrip`, and without it this 17-digit scale
/// reads as the f64 one below it, which turns code 48991 into another f32.
#[test]
fn a_codes_scale_reads_back_as_the_f64_written() {
    use escapement_tickwave_format::header::{DeclaredKind, code_value};
    use escapement_tickwave_format::reader::{Event, Reader};
    let scale = f64::from_bits(0x3eec_70e0_1139_1be5);
    assert_eq!(
        serde_json::to_string(&scale).unwrap(),
        "0.000013561686990416373"
    );
    let coding = AnalogCoding::Codes {
        bits: 16,
        scale,
        offset: 0.0,
    };
    assert_ne!(
        code_value(48991, scale, 0.0),
        code_value(48991, f64::from_bits(0x3eec_70e0_1139_1be4), 0.0)
    );
    let values: Vec<f32> = [0, 1, 48991, 65535]
        .into_iter()
        .cycle()
        .take(1000)
        .map(|c| code_value(c, scale, 0.0))
        .collect();
    let options = {
        let mut o = small_blocks();
        o.analog = vec![None, None, Some(coding)];
        o
    };
    let file = encode(recording(EDGES_A.to_vec(), values.clone()), &options).unwrap();
    let footer = Footer::parse_file(&file).unwrap();
    assert_eq!(footer.header.channels[2].coding(), Some(coding));
    let mut r = Reader::default();
    r.feed(&file);
    let Some(Event::Declaration(d)) = r.next_event().unwrap() else {
        panic!("the declaration first")
    };
    assert!(matches!(d.channels[2].data, DeclaredKind::Analog { coding: c, .. } if c == coding));
    verify(&file[..], recording(EDGES_A.to_vec(), values)).unwrap();
}

#[test]
fn refuses_a_value_codes_cannot_hold() {
    let coding = AnalogCoding::Codes {
        bits: 12,
        scale: 0.5,
        offset: -3.0,
    };
    let mut v: Vec<f32> = (0..1000).map(|i| i as f32 * 0.5 - 3.0).collect();
    v[500] += 0.25;
    let options = {
        let mut o = Options::default();
        o.analog = vec![None, None, Some(coding)];
        o
    };
    let err = encode(recording(EDGES_A.to_vec(), v), &options).unwrap_err();
    assert!(
        matches!(
            err,
            EncodeError::Write(WriteError::Coding { index: 500, .. })
        ),
        "{err}"
    );
}

#[test]
fn refuses_edges_out_of_order() {
    let err = encode(recording(vec![5, 3], values()), &Options::default()).unwrap_err();
    assert!(
        matches!(err, EncodeError::Write(WriteError::Order { tick: 3, .. })),
        "{err}"
    );
    let err = encode(recording(vec![5, 5, 4], values()), &Options::default()).unwrap_err();
    assert!(
        matches!(err, EncodeError::Write(WriteError::Order { tick: 4, .. })),
        "{err}"
    );
}

/// Pulses the source stamped with one time: pairs at the first tick, at a sample's tick, at a block's
/// start (300, where small blocks cut), on the last tick, and three edges at one tick.
const EDGES_SHARED: [i64; 17] = [
    1, 1, 2, 3, 3, 3, 100, 100, 101, 200, 300, 300, 5000, 5000, 9999, 10000, 10000,
];

#[test]
fn round_trips_edges_that_share_a_tick() {
    let options = {
        let mut o = Options::default();
        o.block_bytes = 4;
        o
    };
    let file = encode(recording(EDGES_SHARED.to_vec(), values()), &options).unwrap();
    verify(&file[..], recording(EDGES_SHARED.to_vec(), values())).unwrap();
    let index = Index::of_file(&file).unwrap();
    let mut edges: Vec<i64> = Vec::new();
    let mut pair_starts_a_block = false;
    for block in index.channel_blocks(&file, 0).unwrap() {
        let BlockChannel::Digital {
            initial, edges: e, ..
        } = &block.data
        else {
            panic!()
        };
        let before = EDGES_SHARED.iter().filter(|&&t| t < block.start).count();
        assert_eq!(*initial, before % 2 == 0, "block at {}", block.start);
        pair_starts_a_block |= e.len() >= 2 && e[0] == block.start && e[1] == block.start;
        edges.extend(e);
    }
    assert_eq!(edges, EDGES_SHARED);
    // The case only a block's first interval could hold before: zero, then zero again.
    assert!(pair_starts_a_block);
}

#[test]
fn refuses_an_edge_past_the_channel_end() {
    let err = encode(recording(vec![10_001], values()), &Options::default()).unwrap_err();
    assert!(
        matches!(err, EncodeError::Write(WriteError::Length { .. })),
        "{err}"
    );
    let mut rec = recording(EDGES_A.to_vec(), values());
    if let ChannelData::Digital(d) = &mut rec.channels[1].data {
        (d.edges, d.count) = (Box::new([9001].into_iter()), 1);
    }
    let err = encode(rec, &Options::default()).unwrap_err();
    assert!(
        matches!(
            err,
            EncodeError::Write(WriteError::EdgePastEnd { tick: 9001, .. })
        ),
        "{err}"
    );
}

#[test]
fn refuses_the_wrong_sample_count() {
    let mut v = values();
    v.pop();
    let mut rec = recording(EDGES_A.to_vec(), v);
    if let ChannelData::Analog(a) = &mut rec.channels[2].data {
        a.count = 1000;
    }
    let err = encode(rec, &Options::default()).unwrap_err();
    assert!(
        matches!(err, EncodeError::Count { delivered: 999, .. }),
        "{err}"
    );
}

#[test]
fn verify_catches_a_missing_edge_and_a_changed_sample() {
    let file = encode(recording(EDGES_A.to_vec(), values()), &small_blocks()).unwrap();
    let mut fewer = EDGES_A.to_vec();
    fewer.remove(4);
    let err = verify(&file[..], recording(fewer, values())).unwrap_err();
    assert!(matches!(err, VerifyError::Mismatch(_)), "{err}");
    let mut changed = values();
    changed[8] = 0.0; // was -0.0: equal as floats, different bits
    let err = verify(&file[..], recording(EDGES_A.to_vec(), changed)).unwrap_err();
    assert!(matches!(err, VerifyError::Mismatch(_)), "{err}");
}

/// The footer is read from the file's end in one go, or in two where it is longer than that: what
/// `fetch` can't give comes back as it says it.
#[test]
fn a_footer_is_read_in_two_goes_at_most() {
    for (name, goes) in [("V".to_owned(), 1), ("V".repeat(FIRST_READ), 2)] {
        let mut recording = recording(EDGES_A.to_vec(), values());
        recording.channels[2].name = name;
        let file = encode(recording, &Options::default()).unwrap();
        let mut fetch = from_memory(&file);
        let (mut fetched, len) = (Vec::new(), file.len() as u64);
        let footer = Footer::read(len, |at, n| {
            fetched.push(at);
            fetch(at, n)
        });
        let footer = footer.unwrap();
        assert_eq!(footer.header, Footer::parse_file(&file).unwrap().header);
        assert_eq!(fetched.len(), goes);
        let first = len.saturating_sub(FIRST_READ as u64);
        assert_eq!(fetched[0], first);
        assert_eq!(fetched[goes - 1], first.min(footer.trailer.footer_offset));
    }
    let refused = Footer::read(1 << 20, |_, _| Err(DecodeError::Corrupt("gone".into())));
    assert!(matches!(refused, Err(DecodeError::Corrupt(why)) if why == "gone"));
}

#[test]
fn a_flipped_byte_in_a_block_fails_to_decode() {
    let mut file = encode(recording(EDGES_A.to_vec(), values()), &small_blocks()).unwrap();
    let index = Index::of_file(&file).unwrap();
    let row = index.blocks[2][3].row;
    file[(row.offset + u64::from(row.length) / 2) as usize] ^= 0x10;
    let err = verify(&file[..], recording(EDGES_A.to_vec(), values())).unwrap_err();
    assert!(matches!(err, VerifyError::Decode(_)), "{err}");
}

#[test]
fn a_short_tail_asks_for_the_footer() {
    let file = encode(recording(EDGES_A.to_vec(), values()), &Options::default()).unwrap();
    let len = file.len() as u64;
    assert!(matches!(
        Footer::parse(&file[file.len() - 10..], len),
        Err(DecodeError::NeedFrom(n)) if n == len - 24
    ));
    let footer_at = Footer::parse_file(&file).unwrap().trailer.footer_offset;
    assert!(matches!(
        Footer::parse(&file[footer_at as usize + 1..], len),
        Err(DecodeError::NeedFrom(n)) if n == footer_at
    ));
    let footer = Footer::parse(&file[footer_at as usize..], len).unwrap();
    assert_eq!(footer.header, Footer::parse_file(&file).unwrap().header);
    let not = b"not a recording at all, not even close to one";
    assert!(matches!(
        Footer::parse(not, not.len() as u64),
        Err(DecodeError::Unfinished)
    ));
    assert!(matches!(
        Footer::parse_file(not),
        Err(DecodeError::NotTickwave)
    ));
    assert!(matches!(
        Footer::parse_file(&file[..file.len() - 1]),
        Err(DecodeError::Unfinished)
    ));
}

#[test]
fn the_content_id_ignores_how_the_file_is_cut() {
    let small = encode(recording(EDGES_A.to_vec(), values()), &small_blocks()).unwrap();
    let large = encode(recording(EDGES_A.to_vec(), values()), &Options::default()).unwrap();
    let small = Footer::parse_file(&small).unwrap();
    let large = Footer::parse_file(&large).unwrap();
    assert_ne!(
        small.header.channels[2].blocks,
        large.header.channels[2].blocks
    );
    assert_eq!(small.header.content_id, large.header.content_id);
    let other = encode(recording(vec![1, 2], values()), &Options::default()).unwrap();
    assert_ne!(
        Footer::parse_file(&other).unwrap().header.content_id,
        large.header.content_id
    );
}

#[test]
fn a_bundle_keeps_the_content_and_carries_the_files() {
    use escapement_tickwave_format::bundle::bundle;
    let file = encode(recording(EDGES_A.to_vec(), values()), &small_blocks()).unwrap();
    let files: std::collections::BTreeMap<String, String> = [
        (
            "rec.annotations.toml".to_string(),
            "format = \"tickwave-annotations/1\"\n".to_string(),
        ),
        ("rec.gen.jsonl".to_string(), "{}\n".to_string()),
    ]
    .into();
    let bundled = bundle(&file, &Footer::parse_file(&file).unwrap(), files.clone(), 3).unwrap();
    assert!(bundled.len() > file.len());
    verify(&bundled[..], recording(EDGES_A.to_vec(), values())).unwrap();
    let head = Footer::parse_file(&bundled).unwrap();
    assert_eq!(
        head.read_bundle(from_memory(&bundled)).unwrap(),
        Some(files)
    );
    assert_eq!(
        head.header.content_id,
        Footer::parse_file(&file).unwrap().header.content_id
    );
    // Bundling again replaces the files rather than adding to them.
    let again = bundle(
        &bundled,
        &Footer::parse_file(&bundled).unwrap(),
        [("x.toml".to_string(), String::new())].into(),
        3,
    )
    .unwrap();
    let head = Footer::parse_file(&again).unwrap();
    // In the place of the bundle before, not after it.
    assert_eq!(
        head.bundle.unwrap().0,
        Footer::parse_file(&bundled).unwrap().bundle.unwrap().0
    );
    assert_eq!(
        head.read_bundle(from_memory(&again))
            .unwrap()
            .unwrap()
            .len(),
        1
    );
    verify(&again[..], recording(EDGES_A.to_vec(), values())).unwrap();
}

#[test]
fn codes_are_stored_in_byte_planes() {
    use escapement_tickwave_format::decode::inflate;
    let coding = AnalogCoding::Codes {
        bits: 16,
        scale: 1.0,
        offset: 0.0,
    };
    let rec = Recording {
        timebase: Ratio::integer(1_000_000_000).unwrap(),
        length: 3,
        channels: vec![Channel {
            name: "V".into(),
            source_name: "v".into(),
            source: 0,
            data: ChannelData::Analog(Analog {
                significant: None,
                unit: "V".into(),
                first: 0,
                period: Ratio::integer(1).unwrap(),
                count: 3,
                breaks: Vec::new(),
                lost_before: 0,
                lost_after: 0,
                samples: Samples::F32(Box::new(
                    [0x0102 as f32, 0x0304 as f32, 0x0506 as f32].into_iter(),
                )),
                phase: None,
            }),
            shaping: Default::default(),
        }],
        derived: Vec::new(),
        sources: vec![Source::new(
            SourceFormat::Other("test".into()),
            Ratio::integer(1_000_000_000).unwrap(),
        )],
    };
    let options = {
        let mut o = Options::default();
        o.analog = vec![Some(coding)];
        o
    };
    let file = encode(rec, &options).unwrap();
    let index = Index::of_file(&file).unwrap();
    let row = index.blocks[0][0].row;
    let raw = inflate(
        &file[row.offset as usize..][..row.length as usize],
        row.decoded_length as usize,
    )
    .unwrap();
    // The low bytes 02 04 06, then the high bytes 01 03 05.
    assert_eq!(raw, [0x02, 0x04, 0x06, 0x01, 0x03, 0x05]);
}

#[test]
fn a_newer_minor_version_is_not_bundled() {
    use escapement_tickwave_format::bundle::bundle;
    use escapement_tickwave_format::header::MINOR;
    let mut file = encode(recording(EDGES_A.to_vec(), values()), &small_blocks()).unwrap();
    // The trailer's minor version, after the footer's offset and length and the major version.
    let at = file.len() - 24 + 14;
    file[at..at + 2].copy_from_slice(&(MINOR + 1).to_le_bytes());
    let head = Footer::parse_file(&file).unwrap();
    let err = bundle(&file, &head, Default::default(), 3).expect_err("refused");
    assert!(
        err.to_string()
            .contains(&format!("newer than this tool's 1.{MINOR}")),
        "{err}"
    );
}

#[test]
fn the_rates_origin_and_the_trigger_survive_encoding_and_bundling() {
    use escapement_tickwave_format::bundle::bundle;
    use escapement_tickwave_format::model::RateOrigin;
    use std::collections::BTreeMap;
    let mut rec = recording(EDGES_A.to_vec(), values());
    rec.sources[0].rate = Some(RateOrigin::Inferred);
    rec.sources[0].trigger_s = Some(-2.5e-6);
    let file = encode(rec, &Options::default()).unwrap();
    let head = Footer::parse_file(&file).unwrap();
    assert_eq!(head.trailer.minor, 0);
    let json = serde_json::to_string(&head.header).unwrap();
    assert!(
        json.contains(r#""trigger_s":-2.5e-6,"rate":"inferred""#),
        "{json}"
    );
    let bundled = bundle(&file, &head, BTreeMap::new(), 3).unwrap();
    let again = Footer::parse_file(&bundled).unwrap();
    assert_eq!(again.header.sources[0].rate, Some(RateOrigin::Inferred));
    assert_eq!(again.header.sources[0].trigger_s, Some(-2.5e-6));
}
