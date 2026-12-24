//! A merge that copies its inputs' blocks against one that encodes every channel from its items
//! (`ENCODE_ALL`): the same recording, each channel that can't be copied encoded alone, and where
//! the two files' bytes differ, the first record that does.

use std::io::Cursor;
use std::path::PathBuf;

use escapement_tickwave_format::decode::Index;
use escapement_tickwave_format::encode::encode;
use escapement_tickwave_format::model::{Analog, Break, Digital, Gap, Samples, SourceFormat};
use escapement_tickwave_format::record::{self, Kind, Next};
use escapement_tickwave_format::verify::verify;

use super::*;

struct Quiet;

impl Progress for Quiet {
    fn start(&self, _: Pass<'_>, _: u64) -> Step {
        Arc::new(|_| {})
    }
}

/// `inputs`, each a file and its stem, merged as `settings` say: by copy, or with every channel
/// encoded where `encode_all`. The merge is checked against its inputs as `tickwave verify` does.
fn merged(inputs: &[(Vec<u8>, &str)], settings: &Settings, encode_all: bool) -> Vec<u8> {
    let open = || {
        (inputs.iter())
            .map(|(bytes, stem)| Input::read(Arc::new(bytes.clone()), *stem))
            .collect()
    };
    ENCODE_ALL.set(encode_all);
    let mut out = Cursor::new(Vec::new());
    let m = merge(&open, settings, &Quiet, &mut out);
    ENCODE_ALL.set(false);
    let m = m.unwrap_or_else(|e| panic!("{e}"));
    let out = out.into_inner();
    let against = (inputs.iter())
        .map(|(b, _)| crate::recording::read(Arc::new(b.clone())).unwrap().1)
        .collect();
    verify(&out[..], expected(&m.header, against).unwrap()).unwrap();
    out
}

fn content_id(file: &[u8]) -> ContentId {
    Index::of_file(file).unwrap().footer.header.content_id
}

/// Each channel's frames, by name.
fn frames(file: &[u8]) -> BTreeMap<String, Vec<Vec<u8>>> {
    let index = Index::of_file(file).unwrap();
    (index.footer.header.channels.iter().enumerate())
        .map(|(c, ch)| {
            let f = (index.blocks[c].iter())
                .map(|b| {
                    let at = b.row.offset as usize;
                    file[at..at + b.row.length as usize].to_vec()
                })
                .collect();
            (ch.name.clone(), f)
        })
        .collect()
}

/// The channels of `merged` that hold exactly the frames of an input channel of the same name.
fn copied(merged: &[u8], inputs: &[(Vec<u8>, &str)]) -> Vec<String> {
    let of_inputs: Vec<_> = inputs.iter().map(|(b, _)| frames(b)).collect();
    (frames(merged).into_iter())
        .filter(|(name, f)| of_inputs.iter().any(|i| i.get(name) == Some(f)))
        .map(|(name, _)| name)
        .collect()
}

/// Each record of `file`: its kind and its payload.
fn records(file: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let mut at = escapement_tickwave_format::header::PREAMBLE_LEN;
    let mut out = Vec::new();
    while let Next::Record { kind, payload, len } = record::next(&file[at..], usize::MAX) {
        out.push((kind, payload.to_vec()));
        at += len;
    }
    out
}

/// Where `a` and `b` first differ, by record: its number, and each one's kind and payload length.
fn first_difference(a: &[u8], b: &[u8]) -> Option<String> {
    let (ra, rb) = (records(a), records(b));
    let say = |r: Option<&(u8, Vec<u8>)>| {
        r.map_or("none".into(), |(k, p)| {
            format!("kind {k} of {} bytes", p.len())
        })
    };
    (0..ra.len().max(rb.len()))
        .find(|&i| ra.get(i) != rb.get(i))
        .map(|i| format!("record {i}: {} against {}", say(ra.get(i)), say(rb.get(i))))
}

/// The records only `a` holds and those only `b` holds, but for those that place others (the
/// index pages, the footer and known-through records), each one a block's: their channels.
/// Panics on any other record only one holds.
fn unshared(a: &[u8], b: &[u8]) -> (Vec<u32>, Vec<u32>) {
    let placing = [Kind::IndexPage, Kind::Footer, Kind::KnownThrough].map(|k| k as u8);
    let kept = |f: &[u8]| -> Vec<_> {
        let mut r: Vec<_> = (records(f).into_iter())
            .filter(|(k, _)| !placing.contains(k))
            .collect();
        r.sort();
        r
    };
    let (ra, rb) = (kept(a), kept(b));
    let only = |x: &[(u8, Vec<u8>)], y: &[(u8, Vec<u8>)]| -> Vec<u32> {
        (x.iter().filter(|r| !y.contains(r)))
            .map(|(k, p)| {
                assert_eq!(*k, Kind::Block as u8, "a record other than a block differs");
                u32::from_le_bytes(p[..4].try_into().unwrap())
            })
            .collect()
    };
    (only(&ra, &rb), only(&rb, &ra))
}

fn fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/fixtures")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn identify_swd_and_energy_copied_are_the_merge_that_encodes() {
    let inputs = [
        (fixture("identify-swd.tickwave"), "identify-swd"),
        (fixture("energy.tickwave"), "energy"),
    ];
    for settings in [
        Settings::default(),
        // The Open page's merge, as merged.json has it: energy a millisecond later, and its
        // DIO0 a microsecond, 96 of its ticks, earlier.
        Settings {
            inputs: vec![
                InputSettings::default(),
                InputSettings {
                    align: Some("1ms".into()),
                    ..InputSettings::default()
                },
            ],
            offsets: vec![("DIO0".into(), "-1us".into())],
            ..Settings::default()
        },
    ] {
        let copy = merged(&inputs, &settings, false);
        let all = merged(&inputs, &settings, true);
        assert_eq!(content_id(&copy), content_id(&all));
        // Energy's V and I have breaks, and its DIO0 a gap, so they are encoded, in this first
        // version. At the inputs' own level and block size, an encoded channel can hold its
        // input's frames too: these are only the channels that hold them.
        assert_eq!(
            copied(&copy, &inputs),
            ["SWCLK", "SWDIO", "range", "under_range"]
        );
        // The copy keeps range and under_range in the 4 and 3 blocks energy holds them in,
        // where the encoder puts each in one; every other record is the same. The copy's first
        // block also comes before the run record that the encoder writes first.
        assert_eq!(
            first_difference(&copy, &all).as_deref(),
            Some("record 6: kind 2 of 1755 bytes against kind 4 of 32 bytes")
        );
        let (range, under_range) = (4, 5);
        assert_eq!(
            unshared(&copy, &all),
            (
                vec![
                    range,
                    range,
                    range,
                    range,
                    under_range,
                    under_range,
                    under_range
                ],
                vec![range, under_range]
            )
        );
    }
}

const BLOCK: usize = 512;

fn digital(name: &str, edges: Vec<i64>, gaps: Vec<Gap>, end: i64) -> Channel {
    Channel {
        name: name.into(),
        source_name: name.to_lowercase(),
        source: 0,
        data: ChannelData::Digital(Digital {
            initial: false,
            end,
            count: edges.len() as u64,
            edges: Box::new(edges.into_iter()),
            gaps,
        }),
        shaping: Shaping::default(),
    }
}

fn analog(name: &str, count: u64, breaks: Vec<Break>) -> Channel {
    Channel {
        name: name.into(),
        source_name: name.to_lowercase(),
        source: 0,
        data: ChannelData::Analog(Analog {
            unit: "V".into(),
            first: 0,
            period: Ratio::integer(10).unwrap(),
            count,
            breaks,
            significant: None,
            samples: Samples::F32(Box::new((0..count).map(|i| (i % 97) as f32))),
            lost_before: 0,
            lost_after: 0,
            phase: None,
        }),
        shaping: Shaping::default(),
    }
}

/// Edges at irregular ticks from `from`, `n` of them: intervals of 3 to 60 ticks.
fn edges(from: i64, n: usize) -> Vec<i64> {
    let mut t = from;
    (0..n)
        .map(|i| {
            t += 3 + (i as i64 * 37 % 58);
            t
        })
        .collect()
}

/// A recording at `rate` of `channels`, its blocks `BLOCK` bytes at level 3.
fn file(rate: u64, length: i64, channels: Vec<Channel>) -> Vec<u8> {
    let timebase = Ratio::integer(rate).unwrap();
    let recording = Recording {
        timebase,
        length,
        channels,
        derived: Vec::new(),
        sources: vec![Source::new(SourceFormat::Other("test".into()), timebase)],
    };
    encode(recording, &{
        let mut o = Options::default();
        o.level = 3;
        o.block_bytes = BLOCK;
        o
    })
    .unwrap()
}

/// At level 1 and with 64 KiB blocks, so a channel encoded holds other frames than its input's.
fn settings(inputs: Vec<InputSettings>) -> Settings {
    Settings {
        inputs,
        level: 1,
        block_kib: 64,
        ..Settings::default()
    }
}

/// `inputs` merged as `settings` say, by copy, has the content id of their merge with every
/// channel encoded, and the channels it copies are `expect`.
#[track_caller]
fn copies(inputs: &[(Vec<u8>, &str)], settings: &Settings, expect: &[&str]) {
    let copy = merged(inputs, settings, false);
    assert_eq!(
        content_id(&copy),
        content_id(&merged(inputs, settings, true))
    );
    assert_eq!(copied(&copy, inputs), expect);
}

/// `file`, each channel stating the span it keeps.
fn kept(channels: Vec<(Channel, i64, i64)>) -> Vec<u8> {
    let length = channels.iter().map(|&(_, _, to)| to).max().unwrap();
    let channels = (channels.into_iter())
        .map(|(mut c, from, to)| {
            c.shaping = Shaping::default().with_kept(Some(Kept { from, to }));
            c
        })
        .collect();
    file(1_000_000, length, channels)
}

/// A trim between two slow samples keeps a channel with none: its one block is empty, and starts no
/// run.
#[test]
fn an_analog_channel_with_no_sample_is_copied() {
    let x = kept(vec![
        (digital("A", edges(0, 500), Vec::new(), 40_000), 0, 40_000),
        (analog("V", 0, Vec::new()), 1_200, 1_800),
    ]);
    let y = file(
        1_000_000,
        900,
        vec![digital("C", edges(9, 10), Vec::new(), 900)],
    );
    let inputs = [(x, "x"), (y, "y")];
    copies(&inputs, &settings(Vec::new()), &["A", "C", "V"]);
    // V alone, before C: the merge starts at its 1,200, and its source's tick 0 lies before that.
    let v = InputSettings {
        channels: vec![("V".into(), None)],
        ..InputSettings::default()
    };
    let c = InputSettings {
        align: Some("1300".into()),
        ..InputSettings::default()
    };
    copies(&inputs, &settings(vec![v, c]), &["C", "V"]);
}

/// V's samples fill its first block, which closes past the last of them, and its last block is
/// empty. The merge ends before that block starts, so it holds the first alone.
#[test]
fn an_empty_block_past_the_merges_end_is_left_out() {
    let x = kept(vec![
        (digital("A", edges(0, 2_000), Vec::new(), 90_000), 0, 90_000),
        (analog("V", 128, Vec::new()), 0, 1_280),
    ]);
    let y = file(
        1_000_000,
        900,
        vec![digital("C", edges(9, 10), Vec::new(), 900)],
    );
    let index = Index::of_file(&x).unwrap();
    let starts: Vec<i64> = index.blocks[1].iter().map(|b| b.start).collect();
    assert!(starts.len() == 2 && starts[1] > 1_280, "{starts:?}");
    let s = Settings {
        keeps: vec![("A".into(), None, Some("1000".into()))],
        ..settings(Vec::new())
    };
    let inputs = [(x, "x"), (y, "y")];
    let copy = merged(&inputs, &s, false);
    assert_eq!(content_id(&copy), content_id(&merged(&inputs, &s, true)));
    assert_eq!(Index::of_file(&copy).unwrap().footer.header.length, 1_280);
    assert_eq!(frames(&copy)["V"], frames(&inputs[0].0)["V"][..1]);
}

/// V, kept from 600 of its 1,000 ticks, in two blocks, the first of them empty and up to 500, beside
/// E, kept whole: tickwave's writer leaves no such block, and another's may.
fn late_start() -> Vec<u8> {
    let late = |count| {
        let mut v = analog("V", count, Vec::new());
        if let ChannelData::Analog(a) = &mut v.data {
            a.first = 600;
        }
        v
    };
    let [empty, samples] = [0, 3].map(|n| {
        let f = file(1_000_000, 1_000, vec![late(n)]);
        let length = Index::of_file(&f).unwrap().blocks[0][0].row.decoded_length;
        (frames(&f)["V"][0].clone(), length)
    });
    let timebase = Ratio::integer(1_000_000).unwrap();
    let recording = Recording {
        timebase,
        length: 1_000,
        channels: [
            (late(3), 600),
            (digital("E", vec![5], Vec::new(), 1_000), 0),
        ]
        .map(|(mut c, from)| {
            c.shaping = Shaping::default().with_kept(Some(Kept { from, to: 1_000 }));
            c
        })
        .into(),
        derived: Vec::new(),
        sources: vec![Source::new(SourceFormat::Other("test".into()), timebase)],
    };
    let blocks = [(0..500, empty), (500..1_000, samples)];
    let blocks: CopiedBlocks = Arc::new(move |b| {
        let (span, (frame, length)) = blocks.get(b)?.clone();
        Some(Ok(CopiedBlock::new(span, frame.into(), length)))
    });
    let mut o = Options::default();
    o.copied = vec![(0, blocks)];
    encode(recording, &o).unwrap()
}

/// An empty block before a channel's first sample starts no run: the block with the sample does.
/// Where the merge takes V alone and starts at its 600, that block ends before it, and is left out.
#[test]
fn an_empty_block_before_the_first_sample_starts_no_run() {
    let x = late_start();
    let blocks = &Index::of_file(&x).unwrap().blocks[0];
    assert_eq!(blocks.iter().map(|b| b.start).collect::<Vec<_>>(), [0, 500]);
    let y = file(
        1_000_000,
        900,
        vec![digital("C", edges(9, 10), Vec::new(), 900)],
    );
    let inputs = [(x, "x"), (y, "y")];
    copies(&inputs, &settings(Vec::new()), &["C", "E", "V"]);
    let v = InputSettings {
        channels: vec![("V".into(), None)],
        ..InputSettings::default()
    };
    let c = InputSettings {
        align: Some("700".into()),
        ..InputSettings::default()
    };
    let s = settings(vec![v, c]);
    let copy = merged(&inputs, &s, false);
    assert_eq!(content_id(&copy), content_id(&merged(&inputs, &s, true)));
    assert_eq!(frames(&copy)["V"], frames(&inputs[0].0)["V"][1..]);
}

#[test]
fn a_channel_that_cant_be_copied_is_encoded_alone() {
    const LENGTH: i64 = 100_000;
    let x = || {
        file(
            1_000_000,
            LENGTH,
            vec![
                digital("A", edges(0, 2_000), Vec::new(), LENGTH),
                digital("B", edges(5, 2_000), Vec::new(), LENGTH),
                analog("V", 3_000, Vec::new()),
            ],
        )
    };
    let y = || {
        file(
            1_000_000,
            LENGTH,
            vec![
                digital("C", edges(9, 2_000), Vec::new(), LENGTH),
                analog("W", 3_000, Vec::new()),
            ],
        )
    };
    let both = [(x(), "x"), (y(), "y")];
    // Nothing in the way: every channel copies, input 2 moved a whole number of ticks or not.
    copies(&both, &settings(Vec::new()), &["A", "B", "C", "V", "W"]);
    let moved = |t: &str| InputSettings {
        align: Some(t.into()),
        ..InputSettings::default()
    };
    copies(
        &both,
        &settings(vec![InputSettings::default(), moved("7")]),
        &["A", "B", "C", "V", "W"],
    );
    // A cut: B alone is encoded.
    let cut = Settings {
        keeps: vec![("B".into(), Some("100".into()), None)],
        ..settings(Vec::new())
    };
    copies(&both, &cut, &["A", "C", "V", "W"]);
    // A stretch, at a whole q: input 2's channels are encoded.
    let stretched = InputSettings {
        stretch: Some("2/1".into()),
        ..InputSettings::default()
    };
    copies(
        &both,
        &settings(vec![InputSettings::default(), stretched]),
        &["A", "B", "V"],
    );
    // A channel moved by its own offset: a whole number of its input's ticks, so it copies.
    let offset = Settings {
        offsets: vec![("B".into(), "3".into())],
        ..settings(Vec::new())
    };
    copies(&both, &offset, &["A", "B", "C", "V", "W"]);
    // A gap and a break: those channels are encoded, in this first version.
    let gapped = file(
        1_000_000,
        LENGTH,
        vec![
            digital(
                "G",
                edges(0, 2_000),
                vec![Gap {
                    from: 70_000,
                    to: 70_500,
                    level: false,
                }],
                LENGTH,
            ),
            analog(
                "R",
                3_000,
                vec![Break {
                    index: 2_000,
                    tick: 25_000,
                    lost: 3,
                    phase: 0,
                }],
            ),
        ],
    );
    copies(
        &[(x(), "x"), (gapped, "g")],
        &settings(Vec::new()),
        &["A", "B", "V"],
    );
}

#[test]
fn rates_whose_multiple_passes_2_53_copy_the_fastest_and_encode_the_rest() {
    const LENGTH: i64 = 100_000;
    // 3^33 and 2^52 ticks a second: the axis ticks at the faster, so F's ticks are whole merged
    // ones and S's aren't.
    let fast = || {
        file(
            3u64.pow(33),
            LENGTH,
            vec![digital("F", edges(0, 2_000), Vec::new(), LENGTH)],
        )
    };
    let slow = || {
        file(
            1 << 52,
            LENGTH,
            vec![digital("S", edges(0, 2_000), Vec::new(), LENGTH)],
        )
    };
    copies(
        &[(fast(), "fast"), (slow(), "slow")],
        &settings(Vec::new()),
        &["F"],
    );
    // 2^52 and 3 x 2^50: their multiple, 3 x 2^52, passes 2^53 too, and a tick of the slower is
    // 4/3 of the faster's, a ratio of small terms.
    let at = |rate: u64, name: &str| {
        file(
            rate,
            LENGTH,
            vec![digital(name, edges(0, 2_000), Vec::new(), LENGTH)],
        )
    };
    copies(
        &[(at(1 << 52, "G"), "g"), (at(3 << 50, "H"), "h")],
        &settings(Vec::new()),
        &["G"],
    );
    // That merge is an input whose S ticks 3^33 / 2^52 of its own: with a third input at its
    // rate, it copies, unless the merge moves S by a tick of S's source, which isn't a whole
    // number of the input's.
    // Made at level 3 with 1 KiB blocks, so the outer merge's own S frames, at level 1 and
    // 64 KiB, can't pass for a copy of these.
    let inner = Settings {
        level: 3,
        block_kib: 1,
        ..Settings::default()
    };
    let m = merged(&[(fast(), "fast"), (slow(), "slow")], &inner, false);
    let third = || {
        file(
            3u64.pow(33),
            LENGTH,
            vec![digital("T", edges(4, 2_000), Vec::new(), LENGTH)],
        )
    };
    let inputs = [(m, "m"), (third(), "third")];
    copies(&inputs, &settings(Vec::new()), &["F", "S", "T"]);
    let moved = |name: &str| Settings {
        offsets: vec![(name.into(), "1".into())],
        ..settings(Vec::new())
    };
    copies(&inputs, &moved("S"), &["F", "T"]);
    copies(&inputs, &moved("F"), &["F", "S", "T"]);
}
