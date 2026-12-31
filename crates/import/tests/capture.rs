//! `capture` against testdata/import/described.json and converted.json, which web/test/convert.test.ts
//! holds convert-wasm and the CLI to as well, and crates/cli/tests/convert.rs the CLI.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;

use common::saleae_v0::v1_to_v0;
use escapement_tickwave_format::header::{AnalogCoding, ChannelKind};
use escapement_tickwave_import::capture::Capture;
use escapement_tickwave_import::convert::{self, Keep, Pass, Progress, Settings, Step};
use escapement_tickwave_import::derive::Derive;
use escapement_tickwave_import::input::{self, Input};
use escapement_tickwave_import::saleae::SampleRate;
use serde::Deserialize;

/// A capture fixture as a table names it.
#[derive(Deserialize)]
struct Source {
    name: String,
    kind: String,
    /// Under testdata/.
    source: String,
    /// A version 0 copy of the export.
    #[serde(default)]
    v0: bool,
    /// Files put beside the export's.
    #[serde(default)]
    add: Vec<(String, Add)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Add {
    /// A copy of one of the export's files.
    Copy(String),
    Text(String),
}

#[derive(Deserialize)]
struct Described {
    #[serde(flatten)]
    source: Source,
    expect: Offers,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Offers {
    channels: Vec<(String, bool, Option<u64>, Option<String>)>,
    skipped: Vec<(String, String)>,
    #[serde(default)]
    notes: Vec<String>,
    rate_missing: bool,
}

#[derive(Deserialize)]
struct Converted {
    #[serde(flatten)]
    source: Source,
    settings: Asked,
    expect: Facts,
}

/// The Open page's settings (web/src/convert/protocol.ts); one left out takes its default.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Asked {
    channels: Vec<(String, String)>,
    title: Option<String>,
    meta: Vec<(String, String)>,
    level: Option<i32>,
    block_kib: Option<u32>,
    units: Vec<(String, String)>,
    rate: Option<SampleRate>,
    offsets: Vec<(String, String)>,
    keeps: Vec<Keep>,
    derived: Vec<Derive>,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Facts {
    content_id: String,
    files: Vec<String>,
    title: Option<String>,
    meta: BTreeMap<String, String>,
    converter: String,
    rate: Option<String>,
    codes: Vec<(String, Option<u8>)>,
}

fn cases<T: for<'de> Deserialize<'de>>(file: &str) -> Vec<T> {
    #[derive(Deserialize)]
    struct Table<T> {
        cases: Vec<T>,
    }
    let path = data(&format!("import/{file}"));
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let table: Table<T> = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{file}: {e}"));
    table.cases
}

fn data(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata")
        .join(path)
}

/// The capture a case names. A Saleae export's files are named by their names alone, as the Open
/// page names them, so a file's errors read as the page's do.
fn capture(s: &Source) -> Capture {
    let path = data(&s.source);
    let name = || path.file_name().unwrap().to_string_lossy().into_owned();
    match s.kind.as_str() {
        "saleae" => {
            let mut files: BTreeMap<String, Vec<u8>> = (fs::read_dir(&path).unwrap())
                .map(|e| {
                    let e = e.unwrap();
                    let bytes = fs::read(e.path()).unwrap();
                    let bytes = if s.v0 { v1_to_v0(&bytes) } else { bytes };
                    (e.file_name().to_string_lossy().into_owned(), bytes)
                })
                .collect();
            for (added, how) in &s.add {
                let bytes = match how {
                    Add::Copy(of) => files[of].clone(),
                    Add::Text(text) => text.as_bytes().to_vec(),
                };
                files.insert(added.clone(), bytes);
            }
            let files = (files.into_iter())
                .map(|(name, bytes)| (PathBuf::from(name), Arc::new(bytes) as Arc<dyn Input>))
                .collect();
            Capture::Saleae(files)
        }
        "sigrok" => Capture::Sigrok {
            name: name(),
            input: input::map(&path).unwrap(),
        },
        "vcd" => Capture::Vcd {
            name: name(),
            input: input::map(&path).unwrap(),
        },
        "csv" => Capture::Csv {
            name: name(),
            input: input::map(&path).unwrap(),
        },
        kind => panic!("{}: no capture kind {kind:?}", s.name),
    }
}

struct Quiet;

impl Progress for Quiet {
    fn start(&self, _: Pass<'_>, _: u64) -> Step {
        Arc::new(|_| {})
    }
}

/// Each case's mismatch, so one run names every case that differs.
fn report(wrong: Vec<String>, of: usize) {
    assert!(
        wrong.is_empty(),
        "{} of {of} cases differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn every_capture_fixture_offers_what_described_json_says() {
    let cases: Vec<Described> = cases("described.json");
    let mut wrong = Vec::new();
    for case in &cases {
        let d = capture(&case.source).describe().unwrap();
        let offers = Offers {
            channels: (d.channels.into_iter())
                .map(|c| (c.name, c.analog, c.count, c.unit))
                .collect(),
            skipped: d.skipped.into_iter().map(|s| (s.name, s.reason)).collect(),
            notes: d.notes.iter().map(ToString::to_string).collect(),
            rate_missing: d.rate_missing,
        };
        if offers != case.expect {
            wrong.push(format!(
                "{}: {offers:?}, expected {:?}",
                case.source.name, case.expect
            ));
        }
    }
    report(wrong, cases.len());
}

/// What `every` reads converts as the capture does unasked, whichever way that was opened.
#[test]
fn every_channel_reads_as_a_conversion_of_all_reads_it() {
    let id = |converted: Result<convert::Converted, convert::Error>| match converted {
        Ok(c) => c.header.content_id.to_string(),
        Err(e) => e.to_string(),
    };
    let settings = Settings::default();
    let cases: Vec<Described> = cases("described.json");
    let mut wrong = Vec::new();
    for case in &cases {
        let capture = capture(&case.source);
        let named = capture.describe().unwrap().as_named();
        let mut out = Cursor::new(Vec::new());
        let whole = id(capture.convert(&named, None, &settings, &Quiet, &mut out));
        for all in [true, false] {
            let opened = capture.open(all).unwrap();
            let mut out = Cursor::new(Vec::new());
            let read = opened.every(&Quiet);
            let read = id(read.and_then(|e| convert::convert(&e, &settings, &Quiet, &mut out)));
            if read != whole {
                wrong.push(format!("{}: {read}, expected {whole}", case.source.name));
            }
        }
    }
    report(wrong, 2 * cases.len());
}

/// The converter's settings a case asks for.
fn settings(a: &Asked) -> Settings {
    let defaults = Settings::default();
    Settings {
        title: a.title.clone(),
        meta: a.meta.iter().cloned().collect(),
        level: a.level.unwrap_or(defaults.level),
        block_kib: a.block_kib.unwrap_or(defaults.block_kib),
        units: a.units.clone(),
        offsets: a.offsets.clone(),
        keeps: a.keeps.clone(),
        keep_all: Default::default(),
        keeps_begin_s: None,
        derived: a.derived.clone(),
    }
}

#[test]
fn every_case_converts_to_the_facts_converted_json_pins() {
    let cases: Vec<Converted> = cases("converted.json");
    let mut wrong = Vec::new();
    for case in &cases {
        let a = &case.settings;
        let settings = settings(a);
        let mut out = Cursor::new(Vec::new());
        let converted = capture(&case.source)
            .convert(&a.channels, a.rate, &settings, &Quiet, &mut out)
            .unwrap_or_else(|e| panic!("{}: {e}", case.source.name));
        let h = &converted.header;
        let source = &h.sources[0];
        let converter = source.converter.as_deref().unwrap_or_default();
        let facts = Facts {
            content_id: h.content_id.to_string(),
            files: source.files.clone(),
            title: h.title.clone(),
            meta: h.meta.clone(),
            converter: (converter
                .split_once(" (")
                .map(|(_, s)| s.trim_end_matches(')')))
            .unwrap_or(converter)
            .to_owned(),
            rate: source.rate.map(|r| {
                serde_json::to_value(r)
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .to_owned()
            }),
            codes: (h.channels.iter())
                .filter_map(|c| match &c.data {
                    ChannelKind::Analog { coding, .. } => Some((
                        c.name.clone(),
                        match coding {
                            AnalogCoding::Codes { bits, .. } => Some(*bits),
                            AnalogCoding::Int(c) => Some(c.bits),
                            _ => None,
                        },
                    )),
                    _ => None,
                })
                .collect(),
        };
        let mut differs = Vec::new();
        if facts != case.expect {
            differs.push(format!("{facts:?}, expected {:?}", case.expect));
        }
        if converted.codes != case.expect.codes {
            differs.push(format!(
                "the codes found {:?}, expected {:?}",
                converted.codes, case.expect.codes
            ));
        }
        if !differs.is_empty() {
            wrong.push(format!("{}: {}", case.source.name, differs.join("; ")));
        }
    }
    report(wrong, cases.len());
}

/// What `read` gives, `tickwave verify`'s reading of a capture, is what the conversion reads: every
/// case converted from it, read afresh for each pass, has the content id the case pins.
#[test]
fn every_case_read_converts_to_the_content_id_converted_json_pins() {
    let cases: Vec<Converted> = cases("converted.json");
    let mut wrong = Vec::new();
    for case in &cases {
        let a = &case.settings;
        let capture = capture(&case.source);
        let open = || capture.read(&a.channels, a.rate, &Quiet);
        let mut out = Cursor::new(Vec::new());
        let converted = convert::convert(&open, &settings(a), &Quiet, &mut out)
            .unwrap_or_else(|e| panic!("{}: {e}", case.source.name));
        let id = converted.header.content_id.to_string();
        if id != case.expect.content_id {
            wrong.push(format!(
                "{}: {id}, expected {}",
                case.source.name, case.expect.content_id
            ));
        }
    }
    report(wrong, cases.len());
}

/// A note speaks of the channels a conversion takes, a Saleae export's digital ones alone, and says
/// how far apart two starts are in the unit that reads best.
#[test]
fn starts_are_told_apart_of_the_channels_taken() {
    let source = |name: &str, begin: f64, analog: bool| -> (PathBuf, Arc<dyn Input>) {
        let mut b = b"<SALEAE>".to_vec();
        b.extend(1i32.to_le_bytes());
        b.extend(i32::from(analog).to_le_bytes());
        b.extend(1i64.to_le_bytes());
        match analog {
            // Its begin, trigger, rate, downsample and count.
            true => b.extend(
                [begin.to_bits(), 0, 1e9f64.to_bits(), 1, 0]
                    .map(u64::to_le_bytes)
                    .concat(),
            ),
            // Its level, rate, begin, end and count.
            false => {
                b.extend(0u32.to_le_bytes());
                b.extend([1e9f64, begin, begin + 1.0].map(f64::to_le_bytes).concat());
                b.extend(0u64.to_le_bytes());
            }
        }
        (name.into(), Arc::new(b))
    };
    let told = |digital: &[(&str, f64)], taken: &[&str]| -> Vec<String> {
        let files = digital
            .iter()
            .map(|&(name, begin)| source(name, begin, false));
        let analog = source("analog_0.bin", 9.0, true);
        let capture = Capture::Saleae(files.chain([analog]).collect());
        let taken: Vec<_> = taken
            .iter()
            .map(|s| (s.to_string(), s.to_string()))
            .collect();
        capture
            .notes(&capture.describe().unwrap(), &taken)
            .iter()
            .map(ToString::to_string)
            .collect()
    };
    // Named in no order: of several at one time, the first by name.
    let ports = [
        ("digital_4_10.bin", 0.5),
        ("digital_4_2.bin", 0.5),
        ("digital_3_1.bin", 0.0),
        ("digital_0.bin", 0.25),
        ("digital_3_0.bin", 0.0),
    ];
    let all = told(&ports, &[]);
    assert_eq!(all.len(), 1, "{all:?}");
    let says = "digital_4_2.bin 500.000 ms after digital_3_0.bin.";
    assert!(all[0].contains(says), "{all:?}");
    let two = told(&ports, &["digital_3_1", "digital_0"]);
    assert!(
        two[0].contains("digital_0.bin 250.000 ms after digital_3_1.bin."),
        "{two:?}"
    );
    assert!(told(&ports, &["digital_4_2", "digital_4_10", "analog_0"]).is_empty());
    for (later, by) in [(2.5, "2.500 s"), (3.25e-5, "32.500 µs"), (1e-9, "1.000 ns")] {
        let said = told(&[("digital_0.bin", 0.0), ("digital_1.bin", later)], &[]);
        assert!(
            said[0].contains(&format!("digital_1.bin {by} after digital_0.bin.")),
            "{said:?}"
        );
    }
}

/// The channels of a CSV file that end before its table does are told of where a conversion takes
/// them, by the names of their columns.
#[test]
fn a_channel_that_ends_is_told_of_where_it_is_taken() {
    let table = "Time [us],A,B,C\n-1,0,1,0\n0,1,,0\n1.5,,,1\n2,,,0\n";
    let capture = Capture::Csv {
        name: "a.csv".to_owned(),
        input: Arc::new(table.as_bytes().to_vec()),
    };
    let described = capture.describe().unwrap();
    let a = "channel A ends at 1.000 µs: nothing is known of it after that";
    let b = "channel B ends at 0 s: nothing is known of it after that";
    for (taken, said) in [
        (&[][..], &[a, b][..]),
        (&[("B", "A"), ("C", "C")], &[b]),
        (&[("C", "B")], &[]),
    ] {
        let taken: Vec<_> = (taken.iter())
            .map(|&(from, to)| (from.to_owned(), to.to_owned()))
            .collect();
        let notes = capture.notes(&described, &taken);
        assert!(notes.iter().all(|n| n.warns()));
        let notes: Vec<String> = notes.iter().map(ToString::to_string).collect();
        assert_eq!(notes, said, "{taken:?}");
    }
}
