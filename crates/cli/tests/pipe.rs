//! tickwave's output read through a pipe by a program that may stop reading early.

use std::path::PathBuf;
use std::process::{Command, Stdio};

#[test]
fn a_reader_that_stops_early_ends_the_output_quietly() {
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures");
    let recording = fixtures.join("identify-swd.tickwave");
    // The committed sidecar includes a generated file a fresh clone lacks: one with nothing to
    // include serves, since any output meets the closed pipe.
    let sidecar = std::env::temp_dir().join(format!(
        "tickwave-pipe-{}.annotations.toml",
        std::process::id()
    ));
    std::fs::write(
        &sidecar,
        "format = \"tickwave-annotations/1\"\n\
         recording_id = \"blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697\"\n\n\
         [[annotation]]\nid = \"start\"\nkind = \"note\"\nstart = \"100 ms\"\nlabel = \"A note\"\n",
    )
    .unwrap();
    let runs: [&[&std::ffi::OsStr]; 8] = [
        &["info".as_ref(), recording.as_ref()],
        &["info".as_ref(), recording.as_ref(), "--json".as_ref()],
        &["edges".as_ref(), recording.as_ref(), "SWCLK".as_ref()],
        &["measure".as_ref(), recording.as_ref(), "SWCLK".as_ref()],
        &[
            "annotations".as_ref(),
            "check".as_ref(),
            recording.as_ref(),
            "--sidecar".as_ref(),
            sidecar.as_ref(),
            "--json".as_ref(),
        ],
        &[
            "decode".as_ref(),
            recording.as_ref(),
            "-d".as_ref(),
            "swd:swclk=SWCLK,swdio=SWDIO".as_ref(),
            "--list".as_ref(),
        ],
        &["export".as_ref(), recording.as_ref()],
        &[
            "export".as_ref(),
            recording.as_ref(),
            "--format".as_ref(),
            "sr".as_ref(),
        ],
    ];
    for args in runs {
        // The reading end closes before tickwave starts, so its first write finds the pipe closed.
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        let out = Command::new(env!("CARGO_BIN_EXE_tickwave"))
            .args(args)
            .stdout(writer)
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?}: {:?}, {stderr}", out.status);
        assert_eq!(stderr, "", "{args:?}");
    }
    std::fs::remove_file(&sidecar).unwrap();
}

/// Nobody reading what goes wrong, as after `2>&1 | head -1`, changes no exit status.
#[test]
fn a_closed_standard_error_changes_no_status() {
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
    let (dump, made, notes) = (at("a.vcd"), at("a.tickwave"), at("bad.toml"));
    let text = "$timescale 1 ns $end\n$scope module t $end\n$var wire 1 a c $end\n\
                $var real 64 ! r $end\n$upscope $end\n$enddefinitions $end\n#0\n0a\nr1.5 !\n\
                #10\n1a\n";
    std::fs::write(&dump, text).unwrap();
    let wrong = "[[annotation]]\nid = \"a b\"\nlabel = \"\"\n".repeat(40);
    std::fs::write(
        &notes,
        format!("format = \"tickwave-annotations/1\"\n{wrong}"),
    )
    .unwrap();
    let swd = "../../web/fixtures/identify-swd.tickwave";
    for (args, status) in [
        // It says what it made, and what it left out.
        (&["convert", "vcd", &dump, "-o", &made][..], 0),
        (&["-v", "convert", "vcd", &dump, "-o", &made], 0),
        (&["annotations", "check", swd, "--sidecar", &notes], 1),
        (&["render", swd, "-o", "/none/x.svg"], 1),
        (&["edges", swd, "NOPE"], 5),
        (&["edges", swd, "SWCLK", "--limit", "few"], 2),
    ] {
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        let run = Command::new(env!("CARGO_BIN_EXE_tickwave"))
            .args(args)
            .stdout(Stdio::null())
            .stderr(writer)
            .status()
            .unwrap();
        assert_eq!(run.code(), Some(status), "{args:?}");
    }
}
