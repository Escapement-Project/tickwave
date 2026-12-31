//! `tickwave convert` against testdata/import/converted.json: every case, converted with the
//! case's arguments, has the content id and the header facts the case pins. import's tests and
//! web/test/convert.test.ts hold `import::capture` and the browser's converter to the same table.

mod common;
#[path = "../../import/tests/common/saleae_v0.rs"]
mod saleae_v0;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use common::tickwave;
use saleae_v0::v1_to_v0;
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
struct Table {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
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
    args: Vec<String>,
    expect: Facts,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Add {
    /// A copy of one of the export's files.
    Copy(String),
    Text(String),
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

fn data(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata")
        .join(path)
}

/// Where a case's capture is on disk: the fixture, or a copy under `scratch` made as the case
/// says.
fn capture(case: &Case, scratch: &Path) -> PathBuf {
    let from = data(&case.source);
    if !case.v0 && case.add.is_empty() {
        return from;
    }
    let dir = scratch.join(&case.name);
    fs::create_dir_all(&dir).unwrap();
    for entry in fs::read_dir(&from).unwrap() {
        let entry = entry.unwrap();
        let bytes = fs::read(entry.path()).unwrap();
        let bytes = if case.v0 { v1_to_v0(&bytes) } else { bytes };
        fs::write(dir.join(entry.file_name()), bytes).unwrap();
    }
    for (name, how) in &case.add {
        match how {
            Add::Copy(of) => fs::copy(dir.join(of), dir.join(name)).map(|_| ()),
            Add::Text(text) => fs::write(dir.join(name), text),
        }
        .unwrap();
    }
    dir
}

/// The facts `tickwave info --json` gives of the recording at `path`, as the table states them.
fn facts(path: &Path) -> Facts {
    let (ok, out, err) = tickwave(&["info", "--json", path.to_str().unwrap()]);
    assert!(ok, "info: {err}");
    let info: Value = serde_json::from_str(&out).unwrap();
    let h = &info["header"];
    let source = &h["sources"][0];
    let text = |v: &Value| v.as_str().map(str::to_owned);
    let converter = source["converter"].as_str().unwrap_or_default();
    Facts {
        content_id: text(&h["content_id"]).unwrap(),
        files: serde_json::from_value(source["files"].clone()).unwrap(),
        title: text(&h["title"]),
        meta: serde_json::from_value(h["meta"].clone()).unwrap_or_default(),
        converter: (converter
            .split_once(" (")
            .map(|(_, s)| s.trim_end_matches(')')))
        .unwrap_or(converter)
        .to_owned(),
        rate: text(&source["rate"]),
        codes: (h["channels"].as_array().unwrap().iter())
            .filter(|c| c["kind"] == "analog")
            .map(|c| {
                let codes = ["codes", "int"].iter().any(|t| c["coding"]["type"] == *t);
                let bits = c["coding"]["bits"].as_u64().map(|b| b as u8);
                (text(&c["name"]).unwrap(), bits.filter(|_| codes))
            })
            .collect(),
    }
}

#[test]
fn every_case_converts_to_the_content_and_facts_converted_json_pins() {
    let table: Table =
        serde_json::from_str(&fs::read_to_string(data("import/converted.json")).unwrap()).unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let mut wrong = Vec::new();
    for case in &table.cases {
        let source = capture(case, scratch.path());
        let out = scratch.path().join(format!("{}.tickwave", case.name));
        let mut args = vec!["convert", case.kind.as_str(), source.to_str().unwrap()];
        args.extend(["-o", out.to_str().unwrap()]);
        args.extend(case.args.iter().map(String::as_str));
        let (ok, _, err) = tickwave(&args);
        if !ok {
            wrong.push(format!("{}: {err}", case.name));
            continue;
        }
        let got = facts(&out);
        if got != case.expect {
            wrong.push(format!(
                "{}: {got:?}, expected {:?}",
                case.name, case.expect
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {} cases differ:\n{}",
        wrong.len(),
        table.cases.len(),
        wrong.join("\n")
    );
}

/// A sensor's volts converted with the amps they stand for, the power from them and a difference:
/// `info` says what each is worked out from, and the recording verifies against its capture.
#[test]
fn channels_worked_out_at_conversion_verify_against_the_capture() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out.tickwave");
    let out = out.to_str().unwrap();
    let capture = data("saleae/session50-cut");
    let capture = capture.to_str().unwrap();
    let (ok, _, err) = tickwave(
        &[
            &["convert", "saleae", capture, "-o", out][..],
            &["--channel", "analog_0=VDD", "--channel", "analog_1=A:B"],
            &["--sensor", "I=A:B:100mV=1mA,0=3mV", "--power", "P=VDD,I"],
            &["--difference", "D=VDD,A:B"],
        ]
        .concat(),
    );
    assert!(ok, "{err}");
    let (_, says, _) = tickwave(&["info", out]);
    let derived: Vec<&str> = (says.lines())
        .filter(|l| l.contains("derived"))
        .map(str::trim)
        .collect();
    assert_eq!(
        derived,
        [
            "I            derived, (A:B − 3/1000) × 1/100 in A",
            "P            derived, VDD × (A:B − 3/1000) × 1/100 in W",
            "D            derived, VDD − A:B in V",
        ]
    );
    let (ok, _, err) = tickwave(&["verify", out, "--against", capture]);
    assert!(ok, "{err}");
}

/// Digital channels worked out from an analog one and from a sensor's: `info` says what each is of,
/// and the recording verifies against its capture, alone and merged, but for them, which the capture
/// doesn't hold. One takes the name that the capture gives the channel it's of.
#[test]
fn a_digital_channel_worked_out_at_conversion_is_not_asked_of_the_capture() {
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
    let [out, other, merged] = ["out", "other", "merged"].map(|f| file(&format!("{f}.tickwave")));
    let capture = data("saleae/session50-cut");
    let capture = capture.to_str().unwrap();
    let (ok, _, err) = tickwave(
        &[
            &["convert", "saleae", capture, "-o", &out][..],
            &["--channel", "analog_1=A:B", "--sensor", "I=A:B:100mV=1mA"],
            &[
                "--digital",
                "analog_1=A:B:800 mV..2V",
                "--digital",
                "On=I:0.01",
            ],
            &["--keep", "10us.."],
        ]
        .concat(),
    );
    assert!(ok, "{err}");
    let (_, says, _) = tickwave(&["info", &out]);
    let digital: Vec<_> = (says.lines().map(str::trim))
        .filter_map(|l| l.split_once(" edges, ")?.1.split_once(", starts"))
        .map(|(of, _)| of)
        .collect();
    assert_eq!(
        digital,
        [
            "from A:B: high from 2 V, low from 0.8 V",
            "from I: high from 0.01 A, low below it",
        ]
    );
    let dump = data("import/demo-logic.vcd");
    for args in [
        &["convert", "vcd", dump.to_str().unwrap(), "-o", &other][..],
        &["merge", &out, &other, "-o", &merged, "--align", "2=0"],
    ] {
        let (ok, _, err) = tickwave(args);
        assert!(ok, "{err}");
    }
    for (file, against) in [
        (&out, &[capture][..]),
        (&merged, &[capture, &other]),
        (&merged, &[&out, &other]),
    ] {
        let mut args = vec!["verify", file];
        args.extend(against.iter().flat_map(|a| ["--against", a]));
        let (ok, _, err) = tickwave(&args);
        assert!(ok, "{args:?}: {err}");
        for of in ["analog_1 is worked out from A:B", "On is worked out from I"] {
            assert_eq!(err.contains(of), against[0] == capture, "{of}: {err}");
        }
    }
}

#[test]
fn a_channel_to_work_out_that_reads_as_none_is_refused_with_its_form() {
    for (flag, given, form) in [
        (
            "--sensor",
            "I=VSENSE",
            "<name>=<channel>:<output>=<reading>",
        ),
        (
            "--sensor",
            "I=VSENSE:100mV",
            "<name>=<channel>:<output>=<reading>",
        ),
        (
            "--sensor",
            "I=VSENSE:100mV=1mA,3mV",
            "<name>=<channel>:<output>=<reading>",
        ),
        (
            "--sensor",
            "I=VSENSE:100mV=1mA,0=",
            "<name>=<channel>:<output>=<reading>",
        ),
        ("--power", "P=VDD", "<name>=<channel>,<channel>"),
        ("--difference", "=DP,DN", "<name>=<channel>,<channel>"),
        ("--digital", "RX=V", "<name>=<channel>:<low>..<high>"),
        ("--digital", "RX=V:0.8V..", "<name>=<channel>:<low>..<high>"),
    ] {
        let (ok, _, err) = tickwave(&["convert", "vcd", "x.vcd", "-o", "y", flag, given]);
        assert!(!ok, "{flag} {given}");
        assert!(err.contains(&format!("expected {form}")), "{given}: {err}");
    }
}

/// A command names the file it couldn't open and says that it isn't there, whatever it was to be.
#[test]
fn a_missing_file_is_named_as_missing() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing");
    let missing = missing.to_str().unwrap();
    let out = dir.path().join("out.tickwave");
    let out = out.to_str().unwrap();
    let swd = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../web/fixtures/identify-swd.tickwave"
    );
    for args in [
        &["convert", "sigrok", missing, "-o", out][..],
        &["convert", "vcd", missing, "-o", out],
        &["merge", swd, missing, "-o", out],
        &["info", missing],
    ] {
        let (ok, _, err) = tickwave(args);
        assert!(!ok, "{args:?}");
        assert_eq!(err.matches(missing).count(), 1, "{args:?}: {err}");
        assert!(err.contains("No such file or directory"), "{args:?}: {err}");
    }
}

/// A sigrok session or a VCD file that can't be read is named, once, with why, to `convert` and as
/// what `verify` checks a recording against.
#[test]
fn a_capture_that_cant_be_read_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
    let (out, made) = (path("out.tickwave"), path("made.tickwave"));
    for (kind, whole, why) in [
        (
            "sigrok",
            "import/demo-logic.sr",
            "not a readable zip archive",
        ),
        (
            "vcd",
            "import/demo-logic.vcd",
            "line 1: \"hello\" before $enddefinitions",
        ),
    ] {
        let broken = path(&format!("broken.{kind}"));
        fs::write(&broken, "hello\n").unwrap();
        let whole = data(whole);
        let (ok, _, err) = tickwave(&["convert", kind, whole.to_str().unwrap(), "-o", &made]);
        assert!(ok, "{err}");
        for args in [
            &["convert", kind, &broken, "-o", &out][..],
            &["verify", &made, "--against", &broken],
        ] {
            let (ok, _, err) = tickwave(args);
            assert!(!ok, "{args:?}");
            let lead = format!("Error: {broken}: {why}");
            assert!(err.starts_with(&lead), "{args:?}: {err}");
            assert_eq!(err.lines().count(), 1, "{args:?}: {err}");
        }
    }
    assert!(!Path::new(&out).exists());
}

/// An export's files that start at different times are said to where a command converts them, and
/// one of them alone isn't. The recording verifies against its export.
#[test]
fn files_that_start_apart_are_told_of() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out.tickwave");
    let out = out.to_str().unwrap();
    let export = data("saleae/two-starts");
    let export = export.to_str().unwrap();
    let says = "Warning: the files start at different times: digital_4_0.bin 30.809 ms after \
                digital_3_0.bin.";
    let ports = ["--channel", "digital_3_0=A", "--channel", "digital_4_0=B"];
    for (args, said) in [
        (
            [&["convert", "saleae", export, "-o", out], &ports[..]].concat(),
            true,
        ),
        (vec!["verify", out, "--against", export], false),
        (vec!["info", export], true),
        (
            [&["convert", "saleae", export, "-o", out], &ports[2..]].concat(),
            false,
        ),
    ] {
        let (ok, _, err) = tickwave(&args);
        assert!(ok, "{args:?}: {err}");
        assert_eq!(err.contains(says), said, "{args:?}: {err}");
    }
}

/// A CSV file's channel that ends before the table does is told of once, where a command converts
/// it, and one that has its changes alone isn't. The recording verifies against its table, and
/// against another only where that one leaves every channel the same.
#[test]
fn a_csv_channel_that_ends_is_told_of() {
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
    let (table, out) = (path("t.csv"), path("out.tickwave"));
    // A has its changes alone, and B ends at 2 ms.
    let text = "Time [ms],A,B\n0,0,0\n1,,1\n2,1,0\n500,,\n1000,,\n";
    fs::write(&table, text).unwrap();
    let says = "Warning: channel B ends at 2.000 ms: nothing is known of it after that\n";
    let convert = ["convert", "csv", &table, "-o", &out];
    for (args, times) in [
        (vec!["info", &table], 1),
        ([&convert[..], &["--channel", "A=B"]].concat(), 0),
        ([&convert[..], &["--channel", "B=EN"]].concat(), 1),
        (convert.to_vec(), 1),
        (vec!["verify", &out, "--against", &table], 0),
    ] {
        let (ok, _, err) = tickwave(&args);
        assert!(ok, "{args:?}: {err}");
        assert_eq!(err.matches(says).count(), times, "{args:?}: {err}");
        assert_eq!(err.matches(" ends at ").count(), times, "{args:?}: {err}");
    }
    let other = path("other.csv");
    for (last, same) in [("1000,1,", true), ("1000,0,", false), ("1000,,0", false)] {
        fs::write(&other, text.replace("1000,,", last)).unwrap();
        let (ok, _, err) = tickwave(&["verify", &out, "--against", &other]);
        assert_eq!(ok, same, "{last}: {err}");
        let differs = err.contains("does not match its source");
        assert_eq!(differs, !same, "{last}: {err}");
    }
}
