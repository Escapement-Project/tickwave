//! `tickwave export`: what goes in the file, and what it says the format couldn't hold.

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
            "a.csv",
            "-o ends in .csv: give --format, or name the file .vcd or .sr",
        ),
        (
            &["--rate", "50M"],
            "a.vcd",
            "--rate is a session file's: a VCD keeps the recording's own times",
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

/// `clk` as `sigrok-cli` would have captured it from 1 us on, at the rate its edges need.
#[test]
fn a_session_file_has_a_sample_at_every_edge_or_at_the_rate_asked() {
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
    let dump = vcd(&[("clk", false, vec![1200, 1300, 1310, 1900])], 2000);
    fs::write(path("in.vcd"), dump).unwrap();
    let export = |args: &[&str], output: &str| {
        let output = path(output);
        let args = [&["export", &path("in.vcd"), "--window", "1us..2us"], args];
        let (_, err) = succeeds(&[&args.concat()[..], &["-o", &output]].concat());
        let size = fs::metadata(&output).unwrap().len();
        // Past what is said of the conversion.
        let (_, said) = err.split_once("\n").unwrap();
        let (info, _) = succeeds(&["info", &output]);
        (
            said.replace(&output, "FILE")
                .replace(&size.to_string(), "SIZE"),
            info,
        )
    };
    let (said, info) = export(&[], "out.sr");
    assert_eq!(
        said,
        "FILE: 1 channel, 0.000001000 s, 100 samples at 100 MHz, SIZE bytes\n"
    );
    assert!(info.contains("4 edges"), "{info}");
    let (said, info) = export(&["--rate", "12.5M"], "low.sr");
    assert_eq!(
        said,
        "a change between two samples shows at the later one, up to 80 ns late\n\
         between two samples, and so left out: 1 pulse\n\
         FILE: 1 channel, 0.000001000 s, 13 samples at 12.5 MHz, SIZE bytes\n"
    );
    assert!(info.contains("2 edges"), "{info}");
}

#[test]
fn it_says_what_a_session_file_cannot_hold() {
    let energy = repo("web/fixtures/energy.tickwave");
    let (_, err) = succeeds(&["export", &energy, "--format", "sr"]);
    assert_eq!(
        err,
        "Warning: left out P: it is worked out from I and V, not recorded\n\
         samples were lost or not recorded in 7 places: a digital channel holds the level before, \
         or else the one after, and an analog one is NaN\n"
    );
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("a.sr");
    let table = dir.path().join("a.csv");
    fs::write(
        &table,
        "Time [s],V\n0,0.1\n0.000001,0.123456789\n0.000002,3.3\n",
    )
    .unwrap();
    let (_, err) = succeeds(&["export", table.to_str().unwrap(), "--format", "sr"]);
    let said = "\nrounded to a session file's 32-bit floats: 1 analog value\n";
    assert!(err.ends_with(said), "{err}");
    let burst = repo("web/fixtures/burst.tickwave");
    let (ok, _, err) = tickwave(&["export", &burst, "-o", output.to_str().unwrap()]);
    assert!(!ok && !output.exists());
    let said = "burst.tickwave: it takes 1 GHz to have a sample at every edge, and that is 3600.0 GB \
                of samples. Give a lower --rate, such as 1M\n";
    assert!(err.ends_with(said), "{err}");
}
