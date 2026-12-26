//! `--window`, `--at` and `--around`: every command that has them reads the same thing in them, and
//! refuses the same.

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use common::{uart, vcd};
use serde_json::{Value, json};

fn run(dir: &Path, args: &[&str]) -> (i32, String, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tickwave"));
    let out = command.current_dir(dir).args(args).output().unwrap();
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    (
        out.status.code().unwrap(),
        text(&out.stdout),
        text(&out.stderr),
    )
}

fn says(dir: &Path, args: &[&str]) -> String {
    let (status, out, err) = run(dir, args);
    assert_eq!(status, 0, "{args:?}: {err}");
    out
}

/// `rec.tickwave`, a millisecond of 1 ns ticks, with a sidecar beside it: `boot` from 2000 to 5000,
/// `reset` at 4000, and `ping`, a byte that only a decode finds. `bare/rec.tickwave` has no sidecar,
/// and `bundled.tickwave` carries it.
fn recording() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name);
    let line = uart(b"ping", 20_000, 8681);
    fs::write(path("rec.vcd"), vcd(&[("TX", true, line)], 1_000_000)).unwrap();
    says(
        dir.path(),
        &["convert", "vcd", "rec.vcd", "-o", "rec.tickwave"],
    );
    let info = says(dir.path(), &["info", "--json", "rec.tickwave"]);
    let info: Value = serde_json::from_str(&info).unwrap();
    let id = info["header"]["content_id"].as_str().unwrap();
    let head = format!("format = \"tickwave-annotations/1.1\"\nrecording_id = \"{id}\"\n\n");
    let decode = "[[decode]]\nid = \"serial\"\ndecoder = \"uart\"\nversion = 1\n\
                  inputs = { line = \"top.TX\" }\nsettings = { baud = 115200 }\n\n";
    let notes = "[[annotation]]\nid = \"boot\"\nstart = 2000\nend = 5000\nlabel = \"Boot\"\n\n\
                 [[annotation]]\nid = \"reset\"\nstart = 4000\nlabel = \"Reset\"\n\n\
                 [[annotation]]\nid = \"ping\"\nref = \"serial/byte/20000\"\nlabel = \"p\"\n";
    let other = "[[annotation]]\nid = \"late\"\nstart = 7000\nend = 9000\nlabel = \"Late\"\n";
    let sidecar = format!("{head}{decode}{notes}");
    fs::write(path("rec.annotations.toml"), sidecar).unwrap();
    fs::write(path("other.toml"), format!("{head}{other}")).unwrap();
    fs::write(path("none.toml"), &head).unwrap();
    let made = json!({"format": "tickwave-annotations/1", "recording_id": id, "source": "i2c"});
    let note = json!({"id": "transfer/5", "start": 5, "label": "made"});
    fs::write(path("made.jsonl"), format!("{made}\n{note}\n")).unwrap();
    let includes = head.replacen('\n', "\ninclude = [\"made.jsonl\"]\n", 1);
    fs::write(path("made.toml"), includes).unwrap();
    says(
        dir.path(),
        &["bundle", "rec.tickwave", "-o", "bundled.tickwave"],
    );
    fs::create_dir(path("bare")).unwrap();
    fs::copy(path("rec.tickwave"), path("bare/rec.tickwave")).unwrap();
    dir
}

/// Each command that reads a part of a recording, and what comes after the options.
const COMMANDS: [(&[&str], &[&str]); 5] = [
    (&["look", "--json"], &[]),
    (&["edges", "--json"], &["top.TX"]),
    (&["measure", "--json"], &["top.TX"]),
    (&["export"], &[]),
    (&["render"], &[]),
];

fn ask<'a>(command: (&[&'a str], &[&'a str]), args: &[&'a str], file: &'a str) -> Vec<&'a str> {
    [command.0, args, &[file], command.1].concat()
}

/// The span that `args` ask of `file`, which each command has to agree on: the first three say it, and
/// the others write what they do for those ticks. `render` draws what lies past the recording's
/// ends too, so it's held to the window that `edges` says it cut.
fn span(dir: &Path, args: &[&str], file: &str) -> [i64; 2] {
    let asked = |command| {
        let out = says(dir, &ask(command, args, file));
        let first: Value = serde_json::from_str(out.lines().next().unwrap()).unwrap();
        first["asked"].clone()
    };
    let [look, edges, measure] = [0, 1, 2].map(|k| asked(COMMANDS[k]));
    let window = |of: &Value| (of["span"].clone(), of["window"].clone());
    for other in [&look, &measure] {
        assert_eq!(window(other), window(&edges), "{args:?}");
    }
    let whole = match &edges["window"] {
        Value::Null => &edges["span"],
        window => window,
    };
    let sidecar = args.iter().position(|a| *a == "--sidecar");
    let sidecar = sidecar.map_or(&[][..], |k| &args[k..]);
    for (command, wanted) in [(COMMANDS[3], &edges["span"]), (COMMANDS[4], whole)] {
        let ticks = format!("{}..{}", wanted[0], wanted[1]);
        let mut plain = vec!["--window", &ticks];
        // `export` takes no sidecar it has no use for, and `render` draws the one it's given.
        if command == COMMANDS[4] {
            plain.extend(sidecar);
        }
        let wrote = says(dir, &ask(command, args, file));
        let same = says(dir, &ask(command, &plain, file));
        assert!(wrote == same, "{command:?} {args:?} isn't {ticks}");
    }
    serde_json::from_value(edges["span"].clone()).unwrap()
}

#[test]
fn every_command_reads_the_same_span() {
    let dir = recording();
    let all = 1_000_000;
    for (args, wanted) in [
        (&["--window", "2000..5000"][..], [2000, 5000]),
        (&["--window", "2us..5us"], [2000, 5000]),
        (&["--window", " 2 us .. 5 us "], [2000, 5000]),
        (&["--window", "0..5us"], [0, 5000]),
        (&["--window", "+2us..+5us"], [2000, 5000]),
        (&["--window", ".5us..1us"], [500, 1000]),
        // An end left out is the recording's own.
        (&["--window", "2us.."], [2000, all]),
        (&["--window", "..5us"], [0, 5000]),
        (&["--window", ".."], [0, all]),
        // What goes past the recording is cut.
        (&["--window", "-1us..5us"], [0, 5000]),
        (&["--window", "\u{2212}1us..5us"], [0, 5000]),
        (&["--window=-1000..5000"], [0, 5000]),
        (&["--window", "2us..5s"], [2000, all]),
        (&["--window", "2000..9223372036854775807"], [2000, all]),
        (&["--at", "4us"], [4000, 4001]),
        (&["--at", "4000"], [4000, 4001]),
        (&["--at", "4us", "--around", "-1us..2us"], [3000, 6000]),
        (&["--at", "4us", "--around", "-1000..2000"], [3000, 6000]),
        (&["--around", "-1us..2us", "--at", "4000"], [3000, 6000]),
        (&["--at", "4us", "--around", "0..2us"], [4000, 6000]),
        (&["--at", "4us", "--around", "-1us..0"], [3000, 4000]),
        (&["--at", "4us", "--around", "..2us"], [0, 6000]),
        (&["--at", "4us", "--around", "-1us.."], [3000, all]),
        (&["--at", "0", "--around", "-1us..2us"], [0, 2000]),
        (&["--at", "-1us", "--around", "0..3us"], [0, 2000]),
        (&["--window", "@boot"], [2000, 5000]),
        (&["--at", "@boot"], [2000, 2001]),
        (&["--at", "@reset", "--around", "-1us..1us"], [3000, 5000]),
    ] {
        assert_eq!(span(dir.path(), args, "rec.tickwave"), wanted, "{args:?}");
    }
}

/// The note is the one of the sidecar named, else of the one beside the recording, else of the one it
/// bundles.
#[test]
fn a_note_is_found_in_the_sidecar_the_recording_has() {
    let dir = recording();
    let dir = dir.path();
    let boot = ["--window", "@boot"];
    assert_eq!(span(dir, &boot, "bundled.tickwave"), [2000, 5000]);
    let given = ["--window", "@late", "--sidecar", "other.toml"];
    for file in ["rec.tickwave", "bundled.tickwave", "bare/rec.tickwave"] {
        assert_eq!(span(dir, &given, file), [7000, 9000]);
    }
    // One beside a recording goes before the one in it.
    fs::copy(dir.join("other.toml"), dir.join("bundled.annotations.toml")).unwrap();
    assert_eq!(span(dir, &given[..2], "bundled.tickwave"), [7000, 9000]);
}

#[test]
fn every_command_refuses_the_same_and_says_why() {
    let dir = recording();
    let both = "both in ticks or both with a unit";
    for (args, status, why) in [
        (&["--window", "5us"][..], 2, "expected START..END"),
        (&["--window", "1..2ms"], 2, both),
        (&["--window", "-1..2ms"], 2, both),
        (&["--window", "1..x"], 2, both),
        (&["--window", "--1..5"], 2, both),
        (&["--window", "+-1us..5us"], 2, both),
        (&["--window", "0..5 parsecs"], 2, both),
        (&["--window", "0...5ms"], 2, "a time below 1 takes its 0"),
        (&["--window", "0..99999999999999999999"], 2, both),
        (&["--window", "@"], 2, "named by its id"),
        (&["--at", "@"], 2, "named by its id"),
        (&["--at", "soon"], 2, "expected a time"),
        (&["--at", "1us..2us"], 2, "expected a time"),
        (&["--at", ""], 2, "expected a time"),
        (&["--at", "4us", "--around", "1us..2us"], 2, "give it a -"),
        (
            &["--at", "4us", "--around", "-2us..-1us"],
            2,
            "it ends before --at",
        ),
        (
            &["--at", "4us", "--around", "2us"],
            2,
            "expected -BEFORE..AFTER",
        ),
        (&["--around", "-1us..1us"], 2, "--at <TIME|@ID>"),
        (
            &["--at", "4us", "--window", "0..1"],
            2,
            "cannot be used with",
        ),
        (&["--window", "5us..2us"], 1, "it ends before it starts"),
        (&["--window", "5us..5us"], 1, "the window holds no time"),
        (
            &["--at", "4us", "--around", "0..0"],
            1,
            "the window holds no time",
        ),
        (&["--window", "0.1ns..0.2ns"], 1, "the window holds no time"),
        (
            &["--window", "2s..3s"],
            1,
            "It runs from 0 to 0.001000000 s",
        ),
        (&["--window", "2s.."], 1, "none of the recording is in it"),
        (&["--window", "..-1us"], 1, "none of the recording is in it"),
        (&["--at", "1ms"], 1, "none of the recording is in it"),
        (&["--at", "-1ns"], 1, "none of the recording is in it"),
        (
            &["--window", "9007199254740993..9007199254740995"],
            1,
            "none of the recording is in it",
        ),
        (&["--at", "9999999999999s"], 1, "a time too long to count"),
        (
            &["--at", "@boto"],
            5,
            "no note \"boto\"; the nearest are [\"boot\"]",
        ),
        (&["--window", "@Q"], 5, "it has [\"boot\", \"reset\"]"),
        (
            &["--at", "@boot", "--sidecar", "none.toml"],
            5,
            "none.toml: no note \"boot\"; it has none",
        ),
        (
            &["--at", "@ping"],
            6,
            "names a decoded item, serial/byte/20000",
        ),
        (
            &["--at", "@i2c/transfer/6", "--sidecar", "made.toml"],
            5,
            "the nearest are [\"i2c/transfer/5\"]",
        ),
        (
            &["--window", "@i2c/transfer/78750"],
            6,
            "It reads as a decoded item's id, and only a decode finds where that is",
        ),
        (
            &["--window", "@reset"],
            1,
            "is one place, at 0.000004000 s, and has no end. To see what's around it: --at @reset \
             --around -1000..1000",
        ),
    ] {
        for command in COMMANDS {
            let args = ask(command, args, "rec.tickwave");
            let (code, out, err) = run(dir.path(), &args);
            assert_eq!(code, status, "{args:?}: {err}");
            assert!(err.contains(why), "{args:?}: {err}");
            assert_eq!(out, "", "{args:?}");
        }
    }
    for command in COMMANDS {
        let args = ask(command, &["--at", "@boot"], "bare/rec.tickwave");
        let (code, _, err) = run(dir.path(), &args);
        assert_eq!(code, 5, "{args:?}: {err}");
        assert!(err.contains("--sidecar <FILE>"), "{args:?}: {err}");
        let args = ask(command, &["--at", "@uart/byte/20000"], "bare/rec.tickwave");
        let (code, _, err) = run(dir.path(), &args);
        assert_eq!(code, 6, "{args:?}: {err}");
    }
    // `render` draws the sidecar's notes. The others have no other use for it.
    for command in &COMMANDS[..4] {
        let args = ask(*command, &["--sidecar", "other.toml"], "rec.tickwave");
        let (code, _, err) = run(dir.path(), &args);
        assert_eq!(code, 1, "{args:?}: {err}");
        assert!(err.contains("neither --window nor --at has one"), "{err}");
    }
}

/// The text says so too, of a window that has all of the recording in it as of one that has a part.
#[test]
fn a_window_that_goes_past_the_recording_is_said_to() {
    let dir = recording();
    let cut = "which is all the recording has of the window";
    for (window, goes_past) in [("2us..5s", true), ("-1us..5s", true), ("2us..5us", false)] {
        for command in [&["look"][..], &["edges"], &["measure"]] {
            let on = if command == ["look"] {
                &[][..]
            } else {
                &["top.TX"]
            };
            let args = [command, &["--window", window, "rec.tickwave"], on].concat();
            let said = says(dir.path(), &args);
            assert_eq!(said.contains(cut), goes_past, "{args:?}: {said}");
        }
        let args = [
            "export",
            "rec.tickwave",
            "-o",
            "cut.vcd",
            "--window",
            window,
        ];
        let (code, _, err) = run(dir.path(), &args);
        assert_eq!((code, err.contains(cut)), (0, goes_past), "{window}: {err}");
    }
}

/// `decode` holds a stretch to the recording as the others do.
#[test]
fn a_stretch_outside_the_recording_is_refused_by_decode() {
    let dir = recording();
    let decode = |args: &[&str]| {
        let all = [
            &[
                "decode",
                "rec.tickwave",
                "-d",
                "uart:line=top.TX,baud=115200",
                "--json",
            ],
            args,
        ];
        run(dir.path(), &all.concat())
    };
    for args in [
        &["--from", "2ms", "--to", "3ms"][..],
        &["--from", "1000000"],
        &["--to", "0"],
        &["--from=-5", "--to=-1"],
    ] {
        let (code, out, err) = decode(args);
        assert_eq!((code, &*out), (1, ""), "{args:?}: {err}");
        let why = "none of the recording is in it. It runs from 0 to 0.001000000 s";
        assert!(err.contains(why), "{args:?}: {err}");
    }
    for args in [
        &["--from", "999999"][..],
        &["--to", "1"],
        &["--from=-1ms", "--to", "9s"],
    ] {
        let (code, _, err) = decode(args);
        assert_eq!(code, 0, "{args:?}: {err}");
    }
}
