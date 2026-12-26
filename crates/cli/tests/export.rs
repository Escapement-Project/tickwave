//! `tickwave export`: what goes in the file, and what it says a VCD couldn't hold.

use std::fs;
use std::path::PathBuf;

mod common;

use common::{tickwave, vcd};

fn repo(path: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path);
    path.to_str().unwrap().to_owned()
}

fn succeeds(args: &[&str]) -> (String, String) {
    let (ok, out, err) = tickwave(args);
    assert!(ok, "{args:?}: {err}");
    (out, err)
}

/// The channels in the order asked, over the window asked, on the recording's times.
#[test]
fn a_window_and_channels_are_written_as_asked() {
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
    let dump = vcd(
        &[
            ("a", false, vec![100, 300]),
            ("b", true, vec![200, 900]),
            ("c", true, vec![]),
        ],
        1000,
    );
    fs::write(path("in.vcd"), dump).unwrap();
    let args = [
        "export",
        &path("in.vcd"),
        "--channel",
        "top.b",
        "--channel",
        "top.a",
        "--window",
        "0.25us..950ns",
    ];
    let (text, _) = succeeds(&args);
    let (version, text) = text.split_once('\n').unwrap();
    assert_eq!(
        version,
        concat!("$version tickwave ", env!("CARGO_PKG_VERSION"), " $end")
    );
    assert_eq!(
        text,
        "$timescale 1 ns $end\n\
         $scope module top $end\n\
         $var wire 1 ! b $end\n\
         $var wire 1 \" a $end\n\
         $upscope $end\n\
         $enddefinitions $end\n\
         #250\n$dumpvars\n0!\n1\"\n$end\n\
         #300\n0\"\n\
         #900\n1!\n\
         #950\n"
    );
    let (_, err) = succeeds(&[&args[..], &["-o", &path("out.vcd")]].concat());
    let written = fs::read_to_string(path("out.vcd")).unwrap();
    assert_eq!(written, format!("{version}\n{text}"));
    let said = format!(
        "{}: 2 channels, 0.000000700 s, timescale 1 ns, {} bytes\n",
        path("out.vcd"),
        written.len()
    );
    assert!(err.ends_with(&said), "{err}");
}

#[test]
fn it_says_what_a_vcd_cannot_hold() {
    let (_, err) = succeeds(&["export", &repo("web/fixtures/energy.tickwave")]);
    assert_eq!(
        err,
        "Warning: left out P: it is worked out from I and V, not recorded\n\
         times are rounded to 1 fs, by 0.334 fs at most: no timescale of a VCD holds the \
         recording's ticks\n"
    );

    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
    let saleae = repo("testdata/saleae/identify-swd");
    let named = path("named.tickwave");
    succeeds(&[
        "convert",
        "saleae",
        &saleae,
        "--channel",
        "digital_3_0=SW CLK",
        "-o",
        &named,
    ]);
    let (text, err) = succeeds(&["export", &named]);
    assert_eq!(
        err,
        "\"SW CLK\" is \"SW_CLK\" in the VCD, whose names can't hold it\n"
    );
    assert!(text.contains(" SW_CLK $end\n"));
}

#[test]
fn what_it_cannot_write_is_refused_and_leaves_no_file() {
    let dir = tempfile::tempdir().unwrap();
    let energy = repo("web/fixtures/energy.tickwave");
    let refused = |args: &[&str], output: &str| {
        let output = dir.path().join(output);
        let (ok, _, err) = tickwave(
            &[
                &["export", &energy],
                args,
                &["-o", output.to_str().unwrap()],
            ]
            .concat(),
        );
        assert!(!ok, "{args:?}");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0, "{args:?}");
        err.replace("\n\nCaused by:\n    ", ": ")
    };
    for (args, output, said) in [
        (
            &[][..],
            "a.sr",
            "-o ends in .sr: give --format, or name the file .vcd",
        ),
        (
            &["--window", "5..5"],
            "a.vcd",
            "--window 5..5: the window holds no time",
        ),
        (
            &["--window", "1s..2s"],
            "a.vcd",
            "--window: none of the recording is in it",
        ),
        (
            &["--channel", "X"],
            "a.vcd",
            "energy.tickwave: no channel \"X\"; the recording has [\"V\",",
        ),
        (
            &["--channel", "P"],
            "a.vcd",
            "energy.tickwave: there is no channel to write; P: it is",
        ),
    ] {
        let err = refused(args, output);
        assert!(err.contains(said), "{args:?}: {err}");
    }
}
