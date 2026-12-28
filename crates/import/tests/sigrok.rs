mod common;

use std::io::{Cursor, Write};

use common::{Oracle, drain, testdata, verge_csv};
use escapement_tickwave_format::model::{Ratio, SourceFormat};
use escapement_tickwave_import::sigrok::{self, Skipped};
use zip::write::{SimpleFileOptions, ZipWriter};
use zip::{CompressionMethod, ZipArchive};

const FIXTURES: [&str; 6] = [
    "marker",
    "markers-1000",
    "demo-mixed",
    "demo-disabled",
    "demo-analog",
    "demo-logic",
];

/// Every channel, edge and value agrees with what sigrok-cli reads from the same file.
#[test]
fn agrees_with_libsigrok() {
    for name in FIXTURES {
        let oracle = Oracle::load(name);
        let import = sigrok::read(&testdata(&format!("{name}.sr"))).unwrap();
        let recording = import.recording;
        assert_eq!(
            recording.timebase,
            Ratio::integer(oracle.samplerate).unwrap(),
            "{name}"
        );
        let analog_len = oracle.analog.iter().map(|(_, v)| v.len() as i64).max();
        assert_eq!(
            recording.length,
            oracle.logic_samples.max(analog_len.unwrap_or(0)),
            "{name}: length"
        );
        let got = drain(recording);
        let names: Vec<_> = got.digital.iter().map(|d| d.0.as_str()).collect();
        let expected: Vec<_> = oracle.digital.iter().map(|d| d.0.as_str()).collect();
        assert_eq!(names, expected, "{name}: digital channels");
        for ((channel, initial, end, edges), (_, oracle_initial, oracle_edges)) in
            got.digital.iter().zip(&oracle.digital)
        {
            assert_eq!(initial, oracle_initial, "{name} {channel}: initial");
            assert_eq!(*end, oracle.logic_samples, "{name} {channel}: end");
            assert_eq!(edges, oracle_edges, "{name} {channel}: edges");
        }
        let names: Vec<_> = got.analog.iter().map(|a| a.0.as_str()).collect();
        let expected: Vec<_> = oracle.analog.iter().map(|a| a.0.as_str()).collect();
        assert_eq!(names, expected, "{name}: analog channels");
        for ((channel, values), (_, oracle_values)) in got.analog.iter().zip(&oracle.analog) {
            assert_eq!(values.len(), oracle_values.len(), "{name} {channel}: count");
            if let Some(i) = (0..values.len()).find(|&i| values[i] != oracle_values[i]) {
                panic!(
                    "{name} {channel}: sample {i} is {:#010x}, sigrok-cli reads {:#010x}",
                    values[i], oracle_values[i]
                );
            }
        }
    }
}

/// verge's CSV reaches the same capture by another path: values as verge computed them, and DIO
/// levels at each sample.
#[test]
fn agrees_with_verge_csv() {
    for name in ["marker", "markers-1000"] {
        let rows = verge_csv(&format!("{name}.csv"));
        let got = drain(
            sigrok::read(&testdata(&format!("{name}.sr")))
                .unwrap()
                .recording,
        );
        let analog = |unit: &str| &got.analog.iter().find(|a| a.0 == unit).unwrap().1;
        let (volts, milliamps) = (analog("V"), analog("mA"));
        assert_eq!(volts.len(), rows.len(), "{name}: samples");
        for (i, &(mv, na, _)) in rows.iter().enumerate() {
            // verge-probe's src/record.rs: `millivolts as f32 / 1e3`, `nanoamps as f32 / 1e6`.
            assert_eq!(volts[i], (mv as f32 / 1e3).to_bits(), "{name} V at {i}");
            assert_eq!(
                milliamps[i],
                (na as f32 / 1e6).to_bits(),
                "{name} mA at {i}"
            );
        }
        for (pin, channel) in ["DIO0", "DIO1", "DIO2", "DIO3", "DIO_GAP"]
            .iter()
            .enumerate()
        {
            let (_, initial, _, edges) = got.digital.iter().find(|d| d.0 == *channel).unwrap();
            let mut level = *initial;
            let mut edges = edges.iter().peekable();
            let mut differ = Vec::new();
            for (i, row) in rows.iter().enumerate() {
                if edges.next_if_eq(&&(i as i64)).is_some() {
                    level = !level;
                }
                if row.2[pin] != level {
                    differ.push(i);
                }
            }
            // verge's two exports disagree here: the .sr marks the DIO levels unknown at the
            // first sample, the CSV does not. sigrok-cli reads the .sr as this reader does.
            let expected: &[usize] = if (name, *channel) == ("marker", "DIO_GAP") {
                &[0]
            } else {
                &[]
            };
            assert_eq!(
                differ, expected,
                "{name} {channel}: samples that differ from the CSV"
            );
        }
    }
}

#[test]
fn verge_metadata() {
    let import = sigrok::read(&testdata("markers-1000.sr")).unwrap();
    let source = import.recording.sources.into_iter().next().unwrap();
    assert_eq!(source.format, SourceFormat::SigrokSr);
    assert_eq!(source.files, ["markers-1000.sr"]);
    let extra: Vec<_> = source
        .extra
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    assert_eq!(
        extra,
        [
            ("member markers.csv", "309 bytes, not read"),
            ("sigrok version", "0.5.2"),
            ("verge capture origin ns", "500000"),
        ]
    );
    assert!(import.skipped.is_empty(), "{:?}", import.skipped);
}

/// libsigrok's demo driver packs the enabled channels' bits together, but its srzip output names
/// them by channel index. The bits named D5 and D10 never change, and two unnamed bits carry the
/// data; the reader reads the names as libsigrok does and reports the unnamed bits.
#[test]
fn disabled_channels_are_reported() {
    let import = sigrok::read(&testdata("demo-disabled.sr")).unwrap();
    let toggles = |probe: u32| Skipped {
        name: format!("probe{probe}"),
        reason: format!("no probe{probe} key, so libsigrok treats it as disabled; its bit toggles"),
    };
    let zero = |probe: u32| Skipped {
        name: format!("probe{probe}"),
        reason: format!(
            "no probe{probe} key, so libsigrok treats it as disabled; its bit is always 0"
        ),
    };
    let mut expected = vec![toggles(1), toggles(3)];
    expected.extend([4, 5, 7, 8, 9, 10, 12].map(zero));
    assert_eq!(import.skipped, expected);
}

#[test]
fn opens_twice() {
    let path = testdata("demo-mixed.sr");
    let first = drain(sigrok::read(&path).unwrap().recording);
    let second = drain(sigrok::read(&path).unwrap().recording);
    assert_eq!(first.digital, second.digital);
    assert_eq!(first.analog, second.analog);
}

fn archive(members: &[(&str, &[u8])]) -> Vec<u8> {
    packed(members, CompressionMethod::Deflated)
}

fn packed(members: &[(&str, &[u8])], method: CompressionMethod) -> Vec<u8> {
    let options = SimpleFileOptions::default().compression_method(method);
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in members {
        zip.start_file(*name, options).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

const META: &str = "[global]\nsigrok version=0.5.2\n\n[device 1]\ncapturefile=logic-1\n\
                    total probes=3\nsamplerate=1 MHz\ntotal analog=1\nprobe1=A\nprobe3=C\n\
                    analog4=V\nunitsize=1\n";

fn floats(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn read(members: &[(&str, &[u8])]) -> Result<sigrok::Import, sigrok::Error> {
    sigrok::read_bytes(archive(members), "test.sr")
}

/// Logic and analog chunks of different lengths, written by hand with expected values by hand.
#[test]
fn chunks_need_not_align() {
    let a = floats(&[0.5, 1.5, -2.0]);
    let b = floats(&[3.25, 0.0]);
    let import = read(&[
        ("version", b"2"),
        ("metadata", META.as_bytes()),
        ("logic-1-1", &[0b000, 0b001]),
        ("logic-1-2", &[0b101, 0b100, 0b001, 0b000]),
        ("analog-1-4-1", &a),
        ("analog-1-4-2", &b),
    ])
    .unwrap();
    assert_eq!(
        import.recording.timebase,
        Ratio::integer(1_000_000).unwrap()
    );
    assert_eq!(import.recording.length, 6);
    let got = drain(import.recording);
    assert_eq!(
        got.digital,
        [
            ("A".to_owned(), false, 6, vec![1, 3, 4, 5]),
            ("C".to_owned(), false, 6, vec![2, 4]),
        ]
    );
    let values: Vec<u32> = [0.5f32, 1.5, -2.0, 3.25, 0.0].map(f32::to_bits).to_vec();
    assert_eq!(got.analog, [("V".to_owned(), values)]);
    assert_eq!(
        import.skipped,
        [Skipped {
            name: "probe2".to_owned(),
            reason: "no probe2 key, so libsigrok treats it as disabled; its bit is always 0"
                .to_owned()
        }]
    );
}

#[test]
fn unchunked_members() {
    let import = read(&[
        ("version", b"1"),
        ("metadata", META.as_bytes()),
        ("logic-1", &[0b011, 0b010, 0b011]),
        ("analog-1-4", &floats(&[1.0])),
    ])
    .unwrap();
    assert_eq!(
        import.skipped,
        [Skipped {
            name: "probe2".to_owned(),
            reason: "no probe2 key, so libsigrok treats it as disabled; its bit is always 1"
                .to_owned()
        }]
    );
    let got = drain(import.recording);
    assert_eq!(
        got.digital,
        [
            ("A".to_owned(), true, 3, vec![1, 2]),
            ("C".to_owned(), false, 3, vec![]),
        ]
    );
}

fn refused(members: &[(&str, &[u8])], expect: &str) {
    match read(members) {
        Ok(_) => panic!("accepted; expected an error containing {expect:?}"),
        Err(e) => assert!(e.to_string().contains(expect), "{e}"),
    }
}

fn with_meta(meta: &str) -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("version", b"2".to_vec()),
        ("metadata", meta.as_bytes().to_vec()),
        ("logic-1-1", vec![0; 4]),
        ("analog-1-4-1", vec![0; 16]),
    ]
}

fn refused_meta(meta: &str, expect: &str) {
    let members = with_meta(meta);
    let members: Vec<(&str, &[u8])> = members.iter().map(|(n, b)| (*n, b.as_slice())).collect();
    refused(&members, expect);
}

#[test]
fn refuses_malformed_files() {
    refused(&[("metadata", META.as_bytes())], "no `version` member");
    refused(
        &[("version", b"3"), ("metadata", META.as_bytes())],
        "version \"3\"",
    );
    refused(&[("version", b"2")], "no `metadata` member");
    refused(
        &[
            ("version", b"2"),
            ("metadata", META.as_bytes()),
            ("logic-1-1", &[0]),
            ("logic-1-3", &[0]),
            ("analog-1-4-1", &floats(&[0.0])),
        ],
        "chunks stop at 1",
    );
    refused(
        &[
            ("version", b"2"),
            ("metadata", META.as_bytes()),
            ("logic-1", &[0]),
            ("logic-1-1", &[0]),
            ("analog-1-4-1", &floats(&[0.0])),
        ],
        "both `logic-1` and chunks",
    );
    refused(
        &[
            ("version", b"2"),
            ("metadata", META.as_bytes()),
            ("logic-1-1", &[0]),
        ],
        "no `analog-1-4` or `analog-1-4-1` member",
    );
    refused(
        &[
            ("version", b"2"),
            ("metadata", META.as_bytes()),
            ("logic-1-1", &[0]),
            ("analog-1-4-1", &[0; 6]),
        ],
        "6 bytes is not a whole number of 4-byte samples",
    );

    refused_meta(
        &META.replace("1 MHz", "1.5 Hz"),
        "not a whole number of hertz",
    );
    refused_meta(&META.replace("1 MHz", "1 mHz"), "refusing the ambiguity");
    refused_meta(&META.replace("samplerate=1 MHz\n", ""), "no samplerate");
    refused_meta(&META.replace("1 MHz", "0 Hz"), "samplerate \"0 Hz\": zero");
    refused_meta(&META.replace("unitsize=1", "unitsize=0"), "unitsize 0");
    refused_meta(
        &META.replace("total probes=3", "total probes=9"),
        "unitsize 1 does not hold 9",
    );
    refused_meta(
        &META.replace("probe3=C", "probe4=C"),
        "probe4, but total probes is 3",
    );
    refused_meta(
        &META.replace("analog4", "analog5"),
        "analog5, but analog channels are",
    );
    refused_meta(&META.replace("probe3=C", "probe3x=C"), "probe3x");
    refused_meta(
        &META.replace("probe3=C", "probe3=C\nprobe3=D"),
        "repeats `probe3`",
    );
    refused_meta(&META.replace("[device 1]", "[device 2]"), "[device 2]");
    refused_meta(&META.replace("probe1=A", "probe1=A\\q"), "invalid escape");
}

#[test]
fn metadata_escapes_follow_gkeyfile() {
    let meta = META.replace("probe1=A", "probe1=\\sA\\\\B #1; \"q\"");
    let members = with_meta(&meta);
    let members: Vec<(&str, &[u8])> = members.iter().map(|(n, b)| (*n, b.as_slice())).collect();
    let got = drain(read(&members).unwrap().recording);
    assert_eq!(got.digital[0].0, " A\\B #1; \"q\"");
}

/// A flipped byte inside a deflated member is caught when the file is opened.
#[test]
fn refuses_corrupted_member() {
    let bytes = std::fs::read(testdata("markers-1000.sr")).unwrap();
    let mut zip = ZipArchive::new(Cursor::new(&bytes)).unwrap();
    let file = zip.by_name("analog-1-7-1").unwrap();
    let at = (file.data_start().unwrap() + file.compressed_size() / 2) as usize;
    drop(file);
    let mut corrupted = bytes.clone();
    corrupted[at] ^= 0x10;
    let error = sigrok::read_bytes(corrupted, "x.sr")
        .err()
        .expect("accepted a corrupted member");
    assert!(error.to_string().contains("analog-1-7-1"), "{error}");
}

/// Members stored as they are read as deflated ones do, over several reads of the file and from one
/// member to the next.
#[test]
fn stored_members_read_as_deflated_ones() {
    let values: Vec<f32> = (0..200_001).map(|n| (n * 7 % 1_001) as f32).collect();
    let (first, second) = values.split_at(150_000);
    let logic: Vec<u8> = (0..200_001_u32).map(|n| (n / 3 % 8) as u8).collect();
    let members = [
        ("version", &b"2"[..]),
        ("metadata", META.as_bytes()),
        ("logic-1-1", &logic),
        ("analog-1-4-1", &floats(first)),
        ("analog-1-4-2", &floats(second)),
    ];
    let read = |method| {
        let import = sigrok::read_bytes(packed(&members, method), "test.sr").unwrap();
        drain(import.recording)
    };
    let stored = read(CompressionMethod::Stored);
    let deflated = read(CompressionMethod::Deflated);
    assert_eq!(stored.digital, deflated.digital);
    assert!(stored.analog == deflated.analog, "other samples");
}

/// A stored member has no deflate stream to fail, so only its CRC catches a flipped byte.
#[test]
fn refuses_stored_member_with_bad_crc() {
    let members = [
        ("version", &b"2"[..]),
        ("metadata", META.as_bytes()),
        ("logic-1-1", &[0x5a; 64]),
        ("analog-1-4-1", &floats(&[1.0])),
    ];
    let mut bytes = packed(&members, CompressionMethod::Stored);
    assert!(sigrok::read_bytes(bytes.clone(), "x.sr").is_ok());
    let at = bytes.windows(64).position(|w| w == [0x5a; 64]).unwrap() + 10;
    bytes[at] ^= 0x01;
    let error = sigrok::read_bytes(bytes, "x.sr")
        .err()
        .expect("accepted a bad CRC");
    assert!(error.to_string().contains("logic-1-1"), "{error}");
}

/// The archive's directory calls a deflated member stored, while the member's own header has it right.
/// It unzips to all its samples, and as stored it is short of them.
#[test]
fn refuses_a_stored_member_of_two_sizes() {
    let mut bytes = std::fs::read(testdata("markers-1000.sr")).unwrap();
    let mut zip = ZipArchive::new(Cursor::new(&bytes)).unwrap();
    let file = zip.by_name("analog-1-7-1").unwrap();
    let entry = file.central_header_start() as usize;
    let (held, size) = (file.compressed_size(), file.size());
    drop(file);
    bytes[entry + 10..entry + 12].fill(0);
    let error = sigrok::read_bytes(bytes, "x.sr")
        .err()
        .expect("accepted a stored member short of its samples");
    let says = format!("`analog-1-7-1`: {held} bytes are stored, but the archive says {size}");
    assert!(error.to_string().contains(&says), "{error}");
}

fn sigrok_cli(args: &[&str]) -> Vec<u8> {
    let out = std::process::Command::new("sigrok-cli")
        .args(args)
        .output()
        .expect("sigrok-cli runs");
    out.stdout
}

/// Each logic channel's levels as sigrok-cli's `-O bits` reads them.
fn sigrok_cli_bits(path: &std::path::Path) -> Vec<(String, Vec<bool>)> {
    let out = sigrok_cli(&["-i", path.to_str().unwrap(), "-O", "bits:width=0"]);
    String::from_utf8(out)
        .unwrap()
        .lines()
        .filter_map(|line| {
            let (name, bits) = line.split_once(':')?;
            if bits.is_empty() || !bits.bytes().all(|b| b == b'0' || b == b'1' || b == b' ') {
                return None;
            }
            Some((
                name.to_owned(),
                bits.bytes()
                    .filter(|&b| b != b' ')
                    .map(|b| b == b'1')
                    .collect(),
            ))
        })
        .collect()
}

/// verge's larger exports, against sigrok-cli and against the CSV beside each. They are outside
/// the repository: `TICKWAVE_MARKER_EVIDENCE` names a folder whose `hardware-final`, `hardware`,
/// `hardware-gui` and `shots` hold them.
#[test]
#[ignore = "reads exports outside the repository and runs sigrok-cli"]
fn verge_exports() {
    let root = common::outside("TICKWAVE_MARKER_EVIDENCE");
    let mut files = Vec::new();
    for dir in ["hardware-final", "hardware", "hardware-gui", "shots"] {
        for entry in std::fs::read_dir(root.join(dir)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "sr") {
                files.push(path);
            }
        }
    }
    files.sort();
    let bar = indicatif::ProgressBar::new(files.len() as u64);
    for path in files {
        let label = path.strip_prefix(&root).unwrap().display().to_string();
        bar.set_message(label.clone());
        let got = drain(sigrok::read(&path).unwrap().recording);
        let bits = sigrok_cli_bits(&path);
        assert_eq!(bits.len(), got.digital.len(), "{label}");
        for ((name, initial, end, edges), (cli_name, levels)) in got.digital.iter().zip(&bits) {
            assert_eq!(name, cli_name, "{label}");
            assert_eq!(*end as usize, levels.len(), "{label} {name}");
            assert_eq!(*initial, levels[0], "{label} {name}");
            let cli_edges: Vec<i64> = (1..levels.len())
                .filter(|&i| levels[i] != levels[i - 1])
                .map(|i| i as i64)
                .collect();
            assert_eq!(*edges, cli_edges, "{label} {name}");
        }
        let csv = path.with_extension("csv");
        let mut note = String::from("no CSV");
        if csv.exists() {
            let rows = verge_csv(csv.to_str().unwrap());
            let analog = |unit: &str| &got.analog.iter().find(|a| a.0 == unit).unwrap().1;
            assert_eq!(analog("V").len(), rows.len(), "{label}");
            for (i, &(mv, na, _)) in rows.iter().enumerate() {
                assert_eq!(analog("V")[i], (mv as f32 / 1e3).to_bits(), "{label} V {i}");
                assert_eq!(
                    analog("mA")[i],
                    (na as f32 / 1e6).to_bits(),
                    "{label} mA {i}"
                );
            }
            let mut differ = Vec::new();
            for (pin, channel) in ["DIO0", "DIO1", "DIO2", "DIO3", "DIO_GAP"]
                .iter()
                .enumerate()
            {
                let Some((_, initial, _, edges)) = got.digital.iter().find(|d| d.0 == *channel)
                else {
                    continue;
                };
                let mut level = *initial;
                let mut edges = edges.iter().peekable();
                for (i, row) in rows.iter().enumerate() {
                    if edges.next_if_eq(&&(i as i64)).is_some() {
                        level = !level;
                    }
                    if row.2[pin] != level {
                        differ.push(format!("{channel}@{i}"));
                    }
                }
            }
            note = format!("CSV values equal; DIO differs at {differ:?}");
        }
        bar.suspend(|| {
            println!(
                "{label}: {} digital, {} analog, {note}",
                got.digital.len(),
                got.analog.len()
            )
        });
        bar.inc(1);
    }
    bar.finish_and_clear();
}

/// A unitsize past what the logic stream holds: no sample fits, and the stream is refused as it is
/// read. Nothing is sized from the metadata's number.
#[test]
fn a_unitsize_past_the_logic_stream_is_refused() {
    let meta = META.replace("unitsize=1", "unitsize=1000000000");
    refused_meta(
        &meta,
        "4 bytes is not a whole number of 1000000000-byte samples",
    );
}

/// `zip` with member `name`'s uncompressed size stated as `size` in its local header and in the
/// central directory.
fn stating(mut zip: Vec<u8>, name: &str, size: u32) -> Vec<u8> {
    let u16_at = |z: &[u8], at: usize| u16::from_le_bytes([z[at], z[at + 1]]) as usize;
    let u32_at = |z: &[u8], at: usize| u32::from_le_bytes(z[at..at + 4].try_into().unwrap());
    let end = (0..zip.len() - 21)
        .rev()
        .find(|&i| zip[i..i + 4] == [0x50, 0x4b, 0x05, 0x06])
        .unwrap();
    let mut at = u32_at(&zip, end + 16) as usize;
    for _ in 0..u16_at(&zip, end + 10) {
        let n = u16_at(&zip, at + 28);
        if &zip[at + 46..at + 46 + n] == name.as_bytes() {
            let local = u32_at(&zip, at + 42) as usize;
            zip[at + 24..at + 28].copy_from_slice(&size.to_le_bytes());
            zip[local + 22..local + 26].copy_from_slice(&size.to_le_bytes());
        }
        at += 46 + n + u16_at(&zip, at + 30) + u16_at(&zip, at + 32);
    }
    zip
}

/// A unitsize of 1,000,000,000 and a 1-byte logic member whose headers state 1,000,000,000
/// bytes: a size the file states at no cost, so nothing is sized from it, and the member is
/// refused once it is read. Taking the stated size as the stream's, the scan took state for
/// every bit of a sample up front, about 67 GB.
#[test]
fn a_unitsize_a_member_only_states_is_refused_as_it_is_read() {
    let meta = META.replace("unitsize=1", "unitsize=1000000000");
    let zip = archive(&[
        ("version", b"2"),
        ("metadata", meta.as_bytes()),
        ("logic-1-1", &[1]),
        ("analog-1-4-1", &floats(&[1.0])),
    ]);
    let err = sigrok::read_bytes(stating(zip, "logic-1-1", 1_000_000_000), "test.sr")
        .err()
        .expect("refused")
        .to_string();
    assert!(
        err.contains("member `logic-1-1`") && err.contains("1000000000"),
        "{err}"
    );
}

/// One sample of a million bytes: each channel's reader reads the stream a chunk at a time and
/// keeps the byte its bit is in, however wide the sample.
#[test]
fn a_wide_sample_is_read_a_chunk_at_a_time() {
    let meta = META.replace("unitsize=1", "unitsize=1000000");
    let mut sample = vec![0u8; 1_000_000];
    sample[0] = 0b101;
    let floats = floats(&[1.0]);
    let import = read(&[
        ("version", b"2"),
        ("metadata", meta.as_bytes()),
        ("logic-1-1", &sample),
        ("analog-1-4-1", &floats),
    ])
    .unwrap();
    assert_eq!(import.recording.length, 1);
    drain(import.recording);
}

/// A run of more than eight bits no probe names is one note, for disabled probes and for bits
/// past the probes alike: each costs the metadata no line, so a note a bit would let a number
/// make the list as long as it liked.
#[test]
fn a_long_run_of_unnamed_bits_is_one_note() {
    let meta = META
        .replace("total probes=3", "total probes=40")
        .replace("probe3=C\n", "")
        .replace("unitsize=1", "unitsize=8")
        .replace("analog4=V", "analog41=V");
    let mut logic = vec![0u8; 16];
    logic[2] = 0b1000; // bit 19, probe 20, set in the first sample only
    logic[8 + 6] = 0b100; // bit 50, past the 40 probes, set in the second
    let import = read(&[
        ("version", b"2"),
        ("metadata", meta.as_bytes()),
        ("logic-1", &logic),
        ("analog-1-41", &floats(&[1.0])),
    ])
    .unwrap();
    assert_eq!(
        import.skipped,
        [
            Skipped {
                name: "probe2 to probe40".to_owned(),
                reason: "no probe2 to probe40 keys, so libsigrok treats them as disabled; some \
                         are set and some clear"
                    .to_owned()
            },
            Skipped {
                name: "bits 40 to 63".to_owned(),
                reason: "beyond the 40 probes the metadata declares, but some are set".to_owned()
            }
        ]
    );
}

/// `zip` with each central directory entry passed to `edit` with the zip, as the entry's offset.
fn each_entry(mut zip: Vec<u8>, mut edit: impl FnMut(&mut Vec<u8>, usize)) -> Vec<u8> {
    let u16_at = |z: &[u8], at: usize| u16::from_le_bytes([z[at], z[at + 1]]) as usize;
    let u32_at = |z: &[u8], at: usize| u32::from_le_bytes(z[at..at + 4].try_into().unwrap());
    let end = (0..zip.len() - 21)
        .rev()
        .find(|&i| zip[i..i + 4] == [0x50, 0x4b, 0x05, 0x06])
        .unwrap();
    let mut at = u32_at(&zip, end + 16) as usize;
    for _ in 0..u16_at(&zip, end + 10) {
        edit(&mut zip, at);
        at += 46 + u16_at(&zip, at + 28) + u16_at(&zip, at + 30) + u16_at(&zip, at + 32);
    }
    zip
}

/// An archive another reader could read otherwise is refused, as the zip crate's header
/// consistency check refused it: two members named alike, a member its local header names
/// otherwise, two entries sharing a member's bytes, a member running into the directory, and a
/// local header its directory leaves out.
/// The same archive, untouched, reads.
#[test]
fn an_archive_readers_could_read_otherwise_is_refused() {
    let members = [
        ("version", &b"2"[..]),
        ("metadata", META.as_bytes()),
        ("logic-1-1", &[1, 0, 1, 0]),
        ("analog-1-4-1", &floats(&[1.0])),
        ("abcdefgh", b"x"),
        ("ijklmnop", b"y"),
    ];
    let zip = archive(&members);
    assert!(sigrok::read_bytes(zip.clone(), "test.sr").is_ok());
    let refused = |zip: Vec<u8>, says: &str| match sigrok::read_bytes(zip, "test.sr") {
        Ok(_) => panic!("accepted; expected {says:?}"),
        Err(e) => assert_eq!(e.to_string(), format!("not a readable zip archive: {says}")),
    };
    let name = |zip: &[u8], at: usize| zip[at + 46..at + 54].to_vec();
    let same_name = each_entry(zip.clone(), |zip, at| {
        if name(zip, at) == b"ijklmnop" {
            zip[at + 46..at + 54].copy_from_slice(b"abcdefgh");
        }
    });
    refused(same_name, "two members share a name");
    let renamed = each_entry(zip.clone(), |zip, at| {
        if name(zip, at) == b"ijklmnop" {
            zip[at + 46..at + 54].copy_from_slice(b"qrstuvwx");
        }
    });
    refused(renamed, "a member's local header names it otherwise");
    let mut first = None;
    let shared = each_entry(zip.clone(), |zip, at| {
        if name(zip, at) == b"abcdefgh" {
            first = Some(zip[at + 42..at + 46].to_vec());
        } else if name(zip, at) == b"ijklmnop" {
            zip[at + 42..at + 46].copy_from_slice(first.as_ref().unwrap());
        }
    });
    refused(shared, "a member's local header names it otherwise");
    let mut first = None;
    let twin = each_entry(zip.clone(), |zip, at| {
        if name(zip, at) == b"abcdefgh" {
            first = Some(zip[at + 42..at + 46].to_vec());
        } else if name(zip, at) == b"ijklmnop" {
            zip[at + 42..at + 46].copy_from_slice(first.as_ref().unwrap());
            zip[at + 46..at + 54].copy_from_slice(b"abcdefgh");
        }
    });
    refused(twin, "two members share a name");
    // The longer one's directory lies further in than its end record is looked for.
    let padding = [&[("padding", &[0; 100_000][..])], &members[..]].concat();
    for zip in [zip.clone(), packed(&padding, CompressionMethod::Stored)] {
        let into_directory = each_entry(zip, |zip, at| {
            if name(zip, at) == b"ijklmnop" {
                let size = u32::from_le_bytes(zip[at + 20..at + 24].try_into().unwrap()) + 40;
                zip[at + 20..at + 24].copy_from_slice(&size.to_le_bytes());
            }
        });
        refused(into_directory, "members overlap");
    }
    let mut unlisted = b"PK\x03\x04".to_vec();
    unlisted.extend([0; 26]);
    unlisted.extend(&zip);
    refused(
        unlisted,
        "it holds a local file header its directory leaves out",
    );
}
