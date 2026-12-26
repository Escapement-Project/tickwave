//! `tickwave info`, `decode`, `render` and `export` on a capture: what they give of the recording
//! `tickwave convert` makes of it, with nothing written beside it.

use std::fs;
use std::path::{Path, PathBuf};

mod common;

use common::tickwave;

fn data(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata")
        .join(path)
}

/// A copy of testdata's file or folder `from` in `dir`, as `name`.
fn copied(from: &str, dir: &Path, name: &str) -> String {
    let (from, to) = (data(from), dir.join(name));
    if from.is_dir() {
        fs::create_dir(&to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
        }
    } else {
        fs::copy(from, &to).unwrap();
    }
    to.to_str().unwrap().to_owned()
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = (fs::read_dir(dir).unwrap())
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// The arguments of the `tickwave convert` line `said` ends a line with.
fn line(said: &str) -> Vec<&str> {
    let (_, line) = said.split_once("tickwave convert ").expect(said);
    let words = line.lines().next().unwrap().split(' ');
    ["convert"].into_iter().chain(words).collect()
}

fn succeeds(args: &[&str]) -> (String, String) {
    let (ok, out, err) = tickwave(args);
    assert!(ok, "{args:?}: {err}");
    (out, err)
}

const CLOCK: &str = r#"
[[decode]]
id = "clock"
decoder = "clock"
version = 1
inputs = { clock = "CHANNEL" }
"#;

/// Each kind of capture, one named as another, reads as the recording the `convert` line it is
/// told makes of it does.
#[test]
fn a_capture_reads_as_the_recording_its_convert_line_makes() {
    for (from, name, channel) in [
        ("import/demo-logic.sr", "a.sr", "D1"),
        ("import/demo-logic.vcd", "a.vcd", "libsigrok.D1"),
        ("saleae/identify-swd", "rig.v2", "digital_3_0"),
        ("import/demo-logic.sr", "b.tickwave", "D1"),
        ("import/demo-logic.vcd", "b.sr", "libsigrok.D1"),
        ("import/marker.csv", "c.csv", "dio3"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let capture = copied(from, dir.path(), name);
        let recipe = dir.path().join("recipe.toml");
        fs::write(&recipe, CLOCK.replace("CHANNEL", channel)).unwrap();
        let recipe = recipe.to_str().unwrap();
        let before = names(dir.path());
        let reads: [&[&str]; 5] = [
            &["info", "--json"],
            &["info"],
            &["decode", "--json", "--recipe", recipe],
            &["render", "--channel", channel],
            &["export"],
        ];
        let of = |file: &str| reads.map(|args| succeeds(&[args, &[file]].concat()));
        let converted = of(&capture);
        assert_eq!(names(dir.path()), before, "{name}");
        let said = &converted[0].1;
        assert!(said.contains("not kept"), "{said}");
        let line = line(said);
        succeeds(&line);
        let kept = of(line.last().unwrap());
        for ((args, c), k) in reads.iter().zip(&converted).zip(&kept) {
            assert_eq!(c.0, k.0, "{name}: {args:?}");
            assert!(!c.0.is_empty());
            assert!(!k.1.contains("not kept"), "{}", k.1);
        }
    }
}

/// The line never names a file that is there.
#[test]
fn the_convert_line_replaces_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let capture = copied("import/marker.sr", dir.path(), "a.sr");
    for want in ["a.tickwave", "a-2.tickwave", "a-3.tickwave"] {
        let (_, said) = succeeds(&["info", &capture]);
        let to = PathBuf::from(line(&said).last().unwrap());
        assert_eq!(to, dir.path().join(want));
        fs::write(to, "").unwrap();
    }
}

/// A sidecar written for the recording a capture converts to is taken beside the capture.
#[test]
fn a_sidecar_names_the_recording_a_capture_converts_to() {
    let dir = tempfile::tempdir().unwrap();
    let capture = copied("import/demo-logic.sr", dir.path(), "a.sr");
    let sidecar = dir.path().join("s.toml");
    let (info, _) = succeeds(&["info", "--json", &capture]);
    let info: serde_json::Value = serde_json::from_str(&info).unwrap();
    let id = info["header"]["content_id"].as_str().unwrap();
    let write = |recording: &str| {
        let head = format!(
            "format = \"tickwave-annotations/1.1\"\nrecording = {recording:?}\nrecording_id = {id:?}\n"
        );
        fs::write(&sidecar, head + &CLOCK.replace("CHANNEL", "D1")).unwrap();
        tickwave(&["decode", &capture, "--sidecar", sidecar.to_str().unwrap()])
    };
    let (ok, out, err) = write("a.tickwave");
    assert!(ok && out.starts_with("clock/"), "{out}{err}");
    let (ok, _, err) = write("b.tickwave");
    assert!(!ok && err.contains("b.tickwave"), "{err}");
}

/// A decode record is part of a recording, so a capture is refused with the line that makes one.
#[test]
fn a_decode_record_needs_a_recording() {
    let dir = tempfile::tempdir().unwrap();
    let capture = copied("import/demo-logic.sr", dir.path(), "a.sr");
    for flag in ["--record", "--check"] {
        let (ok, _, err) = tickwave(&["decode", &capture, flag]);
        assert!(!ok);
        assert!(err.contains("this is a sigrok session"), "{err}");
        assert!(err.contains("Convert it first"), "{err}");
        assert_eq!(line(&err)[..2], ["convert", "sigrok"]);
    }
    assert_eq!(names(dir.path()), ["a.sr"]);
}

/// The commands that work on recordings alone say what a capture is, with the line that converts it,
/// and write nothing.
#[test]
fn a_command_on_recordings_says_how_to_convert_a_capture() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out.tickwave");
    let out = out.to_str().unwrap();
    let recording = data("../web/fixtures/swd50-cut.tickwave");
    let recording = recording.to_str().unwrap();
    for (from, name, kind) in [
        ("import/demo-logic.sr", "a.sr", "sigrok"),
        ("saleae/identify-swd", "rig", "saleae"),
    ] {
        let capture = copied(from, dir.path(), name);
        let before = names(dir.path());
        for args in [
            &["verify", &capture][..],
            &["merge", recording, &capture, "-o", out],
            &["recut", &capture, "-o", out],
            &["repair", &capture, "-o", out],
        ] {
            let (ok, _, err) = tickwave(args);
            assert!(!ok, "{args:?}");
            assert!(err.contains("Convert it first"), "{args:?}: {err}");
            assert_eq!(line(&err)[..2], ["convert", kind], "{args:?}");
        }
        assert_eq!(names(dir.path()), before);
    }
}

/// What is neither a recording nor a capture is refused with what it is and what to give.
#[test]
fn what_is_no_capture_is_refused_by_what_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
    fs::write(at("notes.sr"), "some notes").unwrap();
    fs::write(at("empty.vcd"), "").unwrap();
    fs::write(at("bench.dsl"), "PK").unwrap();
    fs::write(at("bench.sal"), "PK").unwrap();
    fs::write(
        at("a.zip"),
        b"PK\x05\x06\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0",
    )
    .unwrap();
    fs::create_dir(at("folder")).unwrap();
    let export = copied("saleae/identify-swd", dir.path(), "rig");
    let one = format!("{export}/digital_3_0.bin");
    for (path, why) in [
        (at("notes.sr"), "no recording, and no capture"),
        (at("empty.vcd"), "no recording, and no capture"),
        (at("a.zip"), "unzip it"),
        (at("folder"), "no Saleae binary export"),
        (at("bench.dsl"), "give the .csv or .vcd file it writes"),
        (at("bench.sal"), "choose the binary format"),
        (one, "give the folder it is in"),
        (at("missing.sr"), "reading"),
    ] {
        let (ok, _, err) = tickwave(&["info", &path]);
        assert!(!ok, "{path}");
        assert!(err.contains(&path) && err.contains(why), "{path}: {err}");
    }
}

/// A VCD's and a CSV's readers take only the channels asked for, and a name neither has is refused
/// with all that are there.
#[test]
fn a_name_the_capture_has_not_is_refused_with_those_it_has() {
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
    let vcd = "$timescale 1 ns $end\n$scope module top $end\n$var wire 1 ! clk $end\n\
               $var wire 1 \" dio $end\n$upscope $end\n$enddefinitions $end\n\
               #0 0! 0\"\n#10 1!\n#20 0! 1\"\n#30\n";
    fs::write(at("a.vcd"), vcd).unwrap();
    fs::write(at("a.csv"), "Time [s],clk,dio\n0,0,0\n1e-6,1,0\n2e-6,0,1\n").unwrap();
    for (kind, has) in [
        ("vcd", r#"["top.clk", "top.dio"]"#),
        ("csv", r#"["clk", "dio"]"#),
    ] {
        let (from, to) = (at(&format!("a.{kind}")), at("a.tickwave"));
        // One that is there beside it changes nothing.
        let there = if kind == "vcd" { "top.dio=B" } else { "dio=B" };
        let args = ["convert", kind, &from, "--channel", there];
        let (ok, _, err) = tickwave(&[&args[..], &["--channel", "CLOCK=A", "-o", &to]].concat());
        assert!(!ok, "{kind}");
        let said = format!("no channel \"CLOCK\"; the source has {has}");
        assert!(err.contains(&said), "{kind}: {err}");
    }
}
