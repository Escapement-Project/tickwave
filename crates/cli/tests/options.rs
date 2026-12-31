//! The bounds the CLI holds its options to, at their edges.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Command;

fn tickwave(args: &[OsString]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_tickwave"))
        .args(args)
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// A conversion says in one line what it made, and what it left out as a warning. `-v`, wherever it
/// stands, gives each line its time and level, and adds the blocks and the content id.
#[test]
fn a_run_says_what_it_made_and_with_v_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let dump = dir.path().join("a.vcd");
    let text = "$timescale 1 ns $end\n$scope module t $end\n$var wire 1 a c $end\n\
                $var real 64 ! r $end\n$upscope $end\n$enddefinitions $end\n#0\n0a\nr1.5 !\n\
                #10\n1a\n";
    std::fs::write(&dump, text).unwrap();
    let run = |n: usize, before: &[&str], after: &[&str]| {
        let out = dir.path().join(format!("{n}.tickwave"));
        let mut args: Vec<OsString> = before.iter().map(Into::into).collect();
        args.extend(["convert".into(), "vcd".into(), dump.clone().into()]);
        args.extend(["-o".into(), out.clone().into()]);
        args.extend(after.iter().map(Into::into));
        let (code, err) = tickwave(&args);
        assert_eq!(code, 0, "{err}");
        (format!("{}: ", out.display()), err)
    };
    let (out, err) = run(0, &[], &[]);
    let lines: Vec<&str> = err.lines().collect();
    assert_eq!(lines.len(), 2, "{err}");
    assert!(lines[0].starts_with("Warning: left out t.r: "), "{err}");
    let made = lines[1].strip_prefix(&out).unwrap();
    assert!(made.starts_with("1 channel, 0.000000011 s, "), "{err}");
    for (n, before, after) in [(1, &["-v"][..], &[][..]), (2, &[], &["--verbose"])] {
        let (out, err) = run(n, before, after);
        for said in [
            " WARN tickwave: left out t.r: ".to_owned(),
            format!(" INFO tickwave: {out}1 channel, "),
            format!("DEBUG tickwave: {out}1 block, blake3:"),
        ] {
            assert!(err.contains(&said), "{said}: {err}");
        }
        assert!(err.lines().all(|line| line.starts_with("20")), "{err}");
    }
}

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `--block-kib` takes up to 2048, the most the writer aims a block at, in each command that writes
/// blocks; 2049 is refused as the command line is read, before anything is written.
#[test]
fn block_kib_takes_up_to_2048() {
    let dir = tempfile::tempdir().unwrap();
    let export = repo().join("testdata/saleae/identify-swd");
    let swd = repo().join("web/fixtures/identify-swd.tickwave");
    let energy = repo().join("web/fixtures/energy.tickwave");
    for kib in ["2048", "2049"] {
        let out = dir.path().join(format!("{kib}.tickwave"));
        let runs: [Vec<OsString>; 3] = [
            vec![
                "convert".into(),
                "saleae".into(),
                export.clone().into(),
                "--channel".into(),
                "digital_3_0=SWCLK".into(),
            ],
            vec!["merge".into(), swd.clone().into(), energy.clone().into()],
            vec!["recut".into(), energy.clone().into()],
        ];
        for mut args in runs {
            let what = args[0].to_string_lossy().into_owned();
            args.extend([
                "--block-kib".into(),
                kib.into(),
                "-o".into(),
                out.clone().into(),
            ]);
            let (code, err) = tickwave(&args);
            if kib == "2048" {
                assert_eq!(code, 0, "{what} --block-kib {kib}: {err}");
                std::fs::remove_file(&out).unwrap();
            } else {
                assert_eq!(code, 2, "{what} --block-kib {kib}: {err}");
                assert!(err.contains("2049 is not in 1..=2048"), "{what}: {err}");
                assert!(!out.exists(), "{what} wrote {}", out.display());
            }
        }
    }
}

/// A channel that isn't there ends every command with 5, whichever option named it, and the message says
/// which there are.
#[test]
fn a_channel_that_is_not_there_exits_with_5_in_every_command() {
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
    let (swd, energy) = (
        "../../web/fixtures/identify-swd.tickwave",
        "../../web/fixtures/energy.tickwave",
    );
    let (recipe, dump) = (file("r.toml"), file("a.vcd"));
    let table = "[[decode]]\nid = \"u\"\ndecoder = \"uart\"\nversion = 1\n\
                 inputs = { line = \"NOPE\" }\nsettings = { baud = 9600 }\n";
    std::fs::write(&recipe, table).unwrap();
    let text = "$timescale 1 ns $end\n$scope module t $end\n$var wire 1 a c $end\n\
                $upscope $end\n$enddefinitions $end\n#0\n0a\n#10\n1a\n";
    std::fs::write(&dump, text).unwrap();
    let (out, svg, vcd) = (file("out.tickwave"), file("out.svg"), file("out.vcd"));
    let convert = ["convert", "vcd", &*dump, "-o", &*out];
    let merge = ["merge", swd, energy, "-o", &*out, "--align", "2=0"];
    let anchored = ["merge", swd, energy, "-o", &*out];
    let picture = ["render", swd, "-o", &*svg];
    let cases: [(&[&str], &[&str]); 22] = [
        (&["look", swd, "NOPE"], &[]),
        (&["edges", swd, "NOPE"], &[]),
        (&["measure", swd, "NOPE"], &[]),
        (&["decode", swd], &["-d", "uart:line=NOPE"]),
        (&["decode", swd], &["--recipe", &recipe]),
        (&picture, &["--channel", "NOPE"]),
        (&picture, &["--lengths", "NOPE"]),
        (&picture, &["-d", "uart:line=NOPE"]),
        (&["export", swd, "-o", &vcd], &["--channel", "NOPE"]),
        (&convert, &["--channel", "NOPE=x"]),
        (&convert, &["--unit", "NOPE=V"]),
        (&convert, &["--offset", "NOPE=1ns"]),
        (&convert, &["--keep", "NOPE=1ns..2ns"]),
        (&convert, &["--sensor", "I=NOPE:1V=1A"]),
        (&convert, &["--digital", "RX=NOPE:1V"]),
        (&merge, &["--channel", "1:NOPE=x"]),
        (&merge, &["--unit", "NOPE=V"]),
        (&merge, &["--offset", "NOPE=1ns"]),
        (&merge, &["--keep", "NOPE=1ns..2ns"]),
        (&anchored, &["--anchor", "NOPE:rise"]),
        (
            &["annotations", "add", swd, "--at", "1", "--label", "x"],
            &["--channel", "NOPE"],
        ),
        (&["edges", swd, "SWCLK"], &["--level-of", "NOPE"]),
    ];
    for (command, with) in cases {
        let args: Vec<OsString> = command.iter().chain(with).map(Into::into).collect();
        let (status, err) = tickwave(&args);
        assert_eq!(status, 5, "{command:?} {with:?}: {err}");
        assert!(err.contains("NOPE"), "{command:?} {with:?}: {err}");
        assert!(!err.contains("exit status"), "{command:?} {with:?}: {err}");
    }
}

/// A time before the start is an option's value as another word too, not an option of its own.
#[test]
fn a_time_with_a_minus_needs_no_equals_sign() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out.tickwave");
    let out = out.to_str().unwrap();
    let dump = repo().join("testdata/import/demo-logic.vcd");
    let dump = dump.to_str().unwrap();
    let made = dir.path().join("made.tickwave");
    let made = made.to_str().unwrap();
    let swd = repo().join("web/fixtures/identify-swd.tickwave");
    let swd = swd.to_str().unwrap();
    let run = |args: &[&str]| tickwave(&args.iter().map(OsString::from).collect::<Vec<_>>());
    assert_eq!(run(&["convert", "vcd", dump, "-o", made]).0, 0);
    let gone = dir.path().join("gone.tickwave");
    let gone = gone.to_str().unwrap();
    for (args, name, span, code) in [
        (
            &["convert", "vcd", dump, "-o", out][..],
            "--keep",
            "-1ms..1ms",
            0,
        ),
        (&["merge", made, swd, "-o", out], "--keep", "-1ms..1ms", 0),
        (
            &["decode", made, "-d", "uart:line=D0,baud=9600"],
            "--from",
            "-1ms",
            0,
        ),
        (
            &["decode", made, "-d", "uart:line=D0,baud=9600"],
            "--to",
            "-1ms",
            1,
        ),
        // Read before it finds no file.
        (&["open", "--browser", gone], "--window", "-1ms..1ms", 1),
        (&["open", "--browser", gone], "--cursor", "-1ms", 1),
    ] {
        let _ = std::fs::remove_file(out);
        let joined = run(&[args, &[&format!("{name}={span}")]].concat());
        assert_eq!(joined.0, code, "{args:?} {}", joined.1);
        let _ = std::fs::remove_file(out);
        assert_eq!(run(&[args, &[name, span]].concat()), joined, "{args:?}");
    }
}
