//! `--keep` without a channel's name, on `tickwave convert` and `merge`, and what `tickwave info`
//! says of a recording cut.

use std::fs;
use std::path::Path;

mod common;

use common::{tickwave, uart, vcd};

fn succeeds(args: &[&str]) -> String {
    let (ok, out, err) = tickwave(args);
    assert!(ok, "{args:?}: {err}");
    out
}

/// A sigrok session of digital and analog channels, 95 ms long at 31.5 kHz.
const MIXED: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../testdata/import/demo-mixed.sr"
);

/// `args` run with `-o` a file in `dir`: its bytes and its path.
fn made(dir: &Path, name: &str, args: &[&str]) -> (Vec<u8>, String) {
    let path = dir.join(name).to_str().unwrap().to_owned();
    succeeds(&[args, &["-o", &path]].concat());
    (fs::read(&path).unwrap(), path)
}

fn channels(recording: &str) -> Vec<String> {
    let info: serde_json::Value =
        serde_json::from_str(&succeeds(&["info", "--json", recording])).unwrap();
    let channels = info["header"]["channels"].as_array().unwrap();
    let name = |c: &serde_json::Value| c["name"].as_str().unwrap().to_owned();
    channels.iter().map(name).collect()
}

/// What `info` says below source `n` of a recording.
fn below_source(recording: &str, n: usize) -> Vec<String> {
    let info = succeeds(&["info", recording]);
    let source = format!("source {n}:");
    let at = info.lines().position(|l| l.contains(&source)).unwrap();
    let lines = info.lines().skip(at + 1);
    let lines = lines.take_while(|l| l.starts_with("    "));
    lines.map(|l| l.trim().to_owned()).collect()
}

/// `--keep NAME=SPAN` for each of `names`, but for `other`, which keeps a span of its own.
fn named(names: &[String], span: &str, other: Option<(&str, &str)>) -> Vec<String> {
    let of = |n: &String| match other {
        Some((name, own)) if n == name => format!("--keep={n}={own}"),
        _ => format!("--keep={n}={span}"),
    };
    names.iter().map(of).collect()
}

/// A cut of the whole file is the cut of each channel by its name, and one that names a channel
/// wins for it.
#[test]
fn a_cut_without_a_name_is_of_every_channel_not_named() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let convert = ["convert", "sigrok", MIXED];
    let (whole, path) = made(dir, "whole.tickwave", &convert);
    let names = channels(&path);
    assert!(names.len() > 8, "{names:?}");
    let one = names[1].as_str();
    for (n, (all, own)) in [
        ("0.2ms..0.6ms", None),
        ("..0.4ms", None),
        ("0.2ms..0.6ms", Some((one, "0.3ms.."))),
    ]
    .into_iter()
    .enumerate()
    {
        let mut given = vec![format!("--keep={all}")];
        given.extend(own.map(|(name, span)| format!("--keep={name}={span}")));
        let each = named(&names, all, own);
        let run = |name: &str, flags: &[String]| {
            let flags: Vec<&str> = flags.iter().map(String::as_str).collect();
            made(dir, name, &[&convert[..], &flags].concat()).0
        };
        let cut = run(&format!("cut{n}.tickwave"), &given);
        assert!(cut != whole);
        assert!(cut == run(&format!("each{n}.tickwave"), &each), "{given:?}");
    }
}

/// On a merge the cut is in each input's own time, however they're aligned: 100 ticks are 3.2 ms of
/// one input here, and 100 ns of the other.
#[test]
fn a_merges_cut_is_in_each_inputs_own_time() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let capture = dir.join("lines.vcd");
    let line = uart(b"ping pong", 20_000, 8681);
    fs::write(&capture, vcd(&[("TX", true, line)], 1_000_000)).unwrap();
    let (_, a) = made(dir, "a.tickwave", &["convert", "sigrok", MIXED]);
    let vcd = ["convert", "vcd", capture.to_str().unwrap()];
    let (_, b) = made(dir, "b.tickwave", &vcd);
    let merge = ["merge", a.as_str(), b.as_str(), "--align", "2=0.1ms"];
    let (_, whole) = made(dir, "whole.tickwave", &merge);
    let names = channels(&whole);
    for (n, (span, of_each)) in [
        (
            "0.1ms..0.6ms",
            ["0.00010 s to 0.00060 s", "0.000100000 s to 0.000600000 s"],
        ),
        (
            "100..500",
            ["0.00317 s to 0.01587 s", "0.000000100 s to 0.000000500 s"],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let each = named(&names, span, None);
        let each: Vec<&str> = each.iter().map(String::as_str).collect();
        let run = |name: &str, flags: &[&str]| made(dir, name, &[&merge[..], flags].concat()).0;
        let name = format!("cut{n}.tickwave");
        let cut = run(&name, &["--keep", span]);
        assert!(cut == run(&format!("each{n}.tickwave"), &each), "{span}");
        for (source, of) in of_each.iter().enumerate() {
            let said = below_source(dir.join(&name).to_str().unwrap(), source);
            assert_eq!(said, [format!("holds {of} of the original")]);
        }
    }
}

/// `info` says which part of the original each source's channels hold, in its own time, and which
/// where they differ; and says nothing of a recording never cut or moved.
#[test]
fn info_says_which_part_of_the_original_a_cut_holds() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let capture = dir.join("lines.vcd");
    let tx = uart(b"ping", 100_000, 8681);
    let rx = uart(b"pong", 600_000, 8681);
    fs::write(
        &capture,
        vcd(&[("TX", true, tx), ("RX", true, rx)], 1_000_000),
    )
    .unwrap();
    let convert = ["convert", "vcd", capture.to_str().unwrap()];
    let holds = |name: &str, flags: &[&str]| {
        let (_, path) = made(dir, name, &[&convert[..], flags].concat());
        below_source(&path, 0)
    };
    assert_eq!(holds("whole.tickwave", &[]), [""; 0]);
    assert_eq!(
        holds("cut.tickwave", &["--keep", "0.25ms..0.9ms"]),
        ["holds 0.000250000 s to 0.000900000 s of the original"]
    );
    assert_eq!(
        holds("end.tickwave", &["--keep", "..0.9ms"]),
        ["holds 0.000000000 s to 0.000900000 s of the original"]
    );
    assert_eq!(
        holds(
            "two.tickwave",
            &["--keep", "0.25ms..", "--keep", "top.RX=0.5ms..0.9ms"]
        ),
        [
            "holds 0.000250000 s to 0.001000000 s of the original: top.TX",
            "holds 0.000500000 s to 0.000900000 s of the original: top.RX"
        ]
    );
}

#[test]
fn a_cut_that_cannot_be_made_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out.tickwave");
    for (flags, why) in [
        (
            &["--keep", "..0.5ms", "--keep", "0.1ms.."][..],
            "a second --keep without a channel's name, 0.1ms..: give one for the whole file",
        ),
        (
            &["--keep", "200ms..300ms"],
            "D0: kept from tick 6300 to 9450, which leaves nothing",
        ),
        (
            &["--keep", "D1"],
            "expected <from>..<to>, or <name>=<from>..<to>, got \"D1\"",
        ),
    ] {
        let args = ["convert", "sigrok", MIXED, "-o", out.to_str().unwrap()];
        let (ok, _, err) = tickwave(&[&args[..], flags].concat());
        assert!(!ok && err.contains(why), "{flags:?}: {err}");
        assert!(!out.exists());
    }
}
