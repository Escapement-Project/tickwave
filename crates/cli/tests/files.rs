//! What a command leaves of the files around the one it writes: a link, permissions, whatever lies
//! beside it, another run's file at the same moment, and the old file where it can't write the new
//! one.
#![cfg(unix)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

mod common;

use common::tickwave;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The path of `file` under the repository's root, as an argument.
fn from(file: &str) -> String {
    root().join(file).to_str().unwrap().to_owned()
}

/// Each file and link in `dir` by its name, with what it holds or leads to. Folders are left out.
fn listed(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    (fs::read_dir(dir).unwrap())
        .map(|e| e.unwrap())
        .filter(|e| !e.file_type().unwrap().is_dir())
        .map(|e| {
            let holds = match fs::read_link(e.path()) {
                Ok(to) => to.into_os_string().into_encoded_bytes(),
                Err(_) => fs::read(e.path()).unwrap(),
            };
            (e.file_name().into_string().unwrap(), holds)
        })
        .collect()
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o7777
}

const RECIPE: &str = r#"[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }
"#;

const SWD: &str = "web/fixtures/identify-swd.tickwave";

/// A command that writes `out`: what `out` holds before it, the other files it's given, and its
/// arguments, `DIR` the folder it runs over.
struct Case {
    name: &'static str,
    out: &'static str,
    before: Vec<u8>,
    given: Vec<(&'static str, Vec<u8>)>,
    args: Vec<String>,
    /// The files it writes beside `out`.
    beside: &'static [&'static str],
}

fn cases() -> Vec<Case> {
    let read = |file: &str| fs::read(root().join(file)).unwrap();
    let case = |name, out, args: &[&str]| Case {
        name,
        out,
        before: b"the old file\n".to_vec(),
        given: Vec::new(),
        args: args.iter().map(|a| a.to_string()).collect(),
        beside: &[],
    };
    let (swd, energy) = (from(SWD), from("web/fixtures/energy.tickwave"));
    let vcd = from("testdata/import/demo-logic.vcd");
    let out = "DIR/out.tickwave";
    vec![
        case(
            "convert",
            "out.tickwave",
            &["convert", "vcd", &vcd, "-o", out],
        ),
        case(
            "merge",
            "out.tickwave",
            &[
                "merge",
                &energy,
                &energy,
                "-o",
                out,
                "--channel",
                "1:DIO0=A",
                "--channel",
                "2:DIO0=B",
            ],
        ),
        Case {
            given: vec![(
                "cut.tickwave",
                read("web/fixtures/swd50-cut.tickwave")[..60_000].to_vec(),
            )],
            ..case(
                "repair",
                "out.tickwave",
                &["repair", "DIR/cut.tickwave", "-o", out],
            )
        },
        case("recut", "out.tickwave", &["recut", &swd, "-o", out]),
        case(
            "bundle",
            "out.tickwave",
            &[
                "bundle",
                &swd,
                "--sidecar",
                &from("web/fixtures/persistence.annotations.toml"),
                "-o",
                out,
            ],
        ),
        Case {
            before: read(SWD),
            given: vec![("r.toml", RECIPE.into())],
            ..case(
                "decode --record",
                "out.tickwave",
                &["decode", out, "--recipe", "DIR/r.toml", "--record"],
            )
        },
        Case {
            given: vec![("r.toml", RECIPE.into())],
            ..case(
                "decode --record -o",
                "out.tickwave",
                &[
                    "decode",
                    &swd,
                    "--recipe",
                    "DIR/r.toml",
                    "--record",
                    "-o",
                    out,
                ],
            )
        },
        case("render", "out.svg", &["render", &swd, "-o", "DIR/out.svg"]),
        case("export", "out.vcd", &["export", &swd, "-o", "DIR/out.vcd"]),
        case(
            "export --rate",
            "out.sr",
            &["export", &swd, "--rate", "10M", "-o", "DIR/out.sr"],
        ),
        Case {
            given: [
                "clock.tickwave",
                "clock.annotations.toml",
                "clock-b.annotations.toml",
                "clock.chart.toml",
            ]
            .map(|n| (n, read(&format!("testdata/charts/{n}"))))
            .into(),
            beside: &["clock-period.chart.json"],
            ..case(
                "chart",
                "clock-rate.chart.json",
                &["chart", "DIR/clock.chart.toml"],
            )
        },
    ]
}

/// Neither a new file's permissions nor those a file has while it's written.
const MODE: u32 = 0o640;

/// A case's folder, `out` in it a link to a file of that name in `kept`, whose mode is `mode`, and
/// beside each a file named `<out>.partial`.
struct Laid {
    dir: tempfile::TempDir,
    kept: PathBuf,
    real: PathBuf,
}

impl Case {
    fn lay(&self, mode: u32) -> Laid {
        let dir = tempfile::tempdir().unwrap();
        let kept = dir.path().join("kept");
        fs::create_dir(&kept).unwrap();
        let real = kept.join(self.out);
        fs::write(&real, &self.before).unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(mode)).unwrap();
        symlink(Path::new("kept").join(self.out), dir.path().join(self.out)).unwrap();
        for folder in [dir.path(), &kept] {
            fs::write(folder.join(format!("{}.partial", self.out)), "someone's\n").unwrap();
        }
        for (file, bytes) in &self.given {
            fs::write(dir.path().join(file), bytes).unwrap();
        }
        Laid { dir, kept, real }
    }
}

impl Laid {
    fn listed(&self) -> [BTreeMap<String, Vec<u8>>; 2] {
        [listed(self.dir.path()), listed(&self.kept)]
    }

    fn run(&self, args: &[String]) -> (bool, String) {
        run_in(self.dir.path(), args)
    }
}

/// `tickwave` with `args`, `DIR` in them the folder `dir`: whether it succeeded, and its errors.
fn run_in(dir: &Path, args: &[String]) -> (bool, String) {
    let at = dir.to_str().unwrap();
    let args: Vec<String> = args.iter().map(|a| a.replace("DIR", at)).collect();
    let (ok, _, err) = tickwave(&args.iter().map(String::as_str).collect::<Vec<_>>());
    (ok, err)
}

/// Each command writing over a file through a link: the file the link leads to is replaced and
/// keeps its permissions, the link stays, and every other file in both folders is as it was, one
/// named `<output>.partial` among them.
#[test]
fn a_command_writes_through_a_link_and_touches_nothing_beside_it() {
    let mut wrong = Vec::new();
    for case in cases() {
        let Case { name, out, .. } = case;
        let laid = case.lay(MODE);
        let before = laid.listed();
        let (ok, err) = laid.run(&case.args);
        assert!(ok, "{name}: {err}");

        let [mut around, mut beside] = laid.listed();
        for written in case.beside {
            assert!(around.remove(*written).is_some(), "{name}: {written}");
        }
        let new = beside.insert(out.to_owned(), case.before.clone()).unwrap();
        let changed = |now: &BTreeMap<_, _>, was: &BTreeMap<String, Vec<u8>>| {
            let names: BTreeSet<_> = now.keys().chain(was.keys()).cloned().collect();
            (names.into_iter())
                .filter(|n| now.get(n) != was.get(n))
                .collect::<Vec<_>>()
        };
        for (folder, names) in [
            ("the link's", changed(&around, &before[0])),
            ("the file's", changed(&beside, &before[1])),
        ] {
            if !names.is_empty() {
                wrong.push(format!("{name}: changed in {folder} folder: {names:?}"));
            }
        }
        // One that updates its recording is told to; the others say what they replace.
        let says = err.matches(": replaced the file that was there").count();
        if says != usize::from(name != "decode --record") {
            wrong.push(format!(
                "{name}: says {says} times that it replaced a file: {err}"
            ));
        }
        if new == case.before {
            wrong.push(format!("{name}: the file the link leads to isn't written"));
        }
        if mode(&laid.real) != MODE {
            wrong.push(format!("{name}: mode {:o}", mode(&laid.real)));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Each command over a read-only file, through a link: refused, and every file stays.
#[test]
fn a_command_refuses_a_file_that_may_not_be_written() {
    for case in cases() {
        let laid = case.lay(0o444);
        // Root writes to it whatever its mode.
        if fs::File::options().write(true).open(&laid.real).is_ok() {
            eprintln!("skipped: this user writes to a file with mode 0444");
            return;
        }
        let before = laid.listed();
        let (ok, err) = laid.run(&case.args);
        assert!(!ok, "{}", case.name);
        let why = "you may not write to it. Make it writable first, or write to another file";
        assert!(err.contains(why), "{}: {err}", case.name);
        assert!(laid.listed() == before, "{}", case.name);
    }
}

/// Each command that reads a file and writes another, told to write over the one it reads, by its
/// name and by a link to it: refused, and the file stays.
#[test]
fn a_command_refuses_to_write_over_a_file_it_reads() {
    let copied = [
        ("a.vcd", "testdata/import/demo-logic.vcd"),
        ("a.sr", "testdata/import/demo-logic.sr"),
        ("a.tickwave", SWD),
        ("b.tickwave", "web/fixtures/energy.tickwave"),
        (
            "a.annotations.toml",
            "web/fixtures/persistence.annotations.toml",
        ),
        (
            "export/digital_3_0.bin",
            "testdata/saleae/identify-swd/digital_3_0.bin",
        ),
    ];
    let cases: [(&str, &[&str]); 12] = [
        ("a.vcd", &["convert", "vcd", "DIR/a.vcd"]),
        ("a.sr", &["convert", "sigrok", "DIR/a.sr"]),
        (
            "export/digital_3_0.bin",
            &[
                "convert",
                "saleae",
                "DIR/export",
                "--channel",
                "digital_3_0=A",
            ],
        ),
        ("b.tickwave", &["merge", "DIR/a.tickwave", "DIR/b.tickwave"]),
        (
            "a.annotations.toml",
            &["merge", "DIR/a.tickwave", "DIR/b.tickwave"],
        ),
        ("cut.tickwave", &["repair", "DIR/cut.tickwave"]),
        ("a.tickwave", &["recut", "DIR/a.tickwave"]),
        (
            "a.annotations.toml",
            &[
                "bundle",
                "DIR/a.tickwave",
                "--sidecar",
                "DIR/a.annotations.toml",
            ],
        ),
        (
            "r.toml",
            &[
                "decode",
                "DIR/a.tickwave",
                "--recipe",
                "DIR/r.toml",
                "--record",
            ],
        ),
        (
            "a.tickwave",
            &["render", "DIR/a.tickwave", "--format", "svg"],
        ),
        (
            "a.tickwave",
            &["export", "DIR/a.tickwave", "--format", "vcd"],
        ),
        (
            "a.annotations.toml",
            &[
                "render",
                "DIR/a.tickwave",
                "--format",
                "svg",
                "--sidecar",
                "DIR/a.annotations.toml",
            ],
        ),
    ];
    for (over, args) in cases {
        for linked in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            fs::create_dir(dir.path().join("export")).unwrap();
            for (name, file) in copied {
                fs::copy(root().join(file), dir.path().join(name)).unwrap();
            }
            let cut = &fs::read(root().join("web/fixtures/swd50-cut.tickwave")).unwrap()[..60_000];
            fs::write(dir.path().join("cut.tickwave"), cut).unwrap();
            fs::write(dir.path().join("r.toml"), RECIPE).unwrap();
            symlink(over, dir.path().join("link")).unwrap();
            let seen = || [listed(dir.path()), listed(&dir.path().join("export"))];
            let before = seen();
            let output = if linked { "link" } else { over };
            let mut args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            args.extend(["-o".into(), format!("DIR/{output}")]);
            let (ok, err) = run_in(dir.path(), &args);
            assert!(!ok, "{args:?}");
            assert!(
                err.contains("this command reads that file"),
                "{args:?}: {err}"
            );
            assert!(seen() == before, "{args:?}");
        }
    }
}

/// `-o /dev/stdout` with standard output appended to a log: refused, saying how to write there, and
/// the log stays.
#[cfg(target_os = "linux")]
#[test]
fn an_output_that_is_a_stream_is_refused_and_keeps_what_it_holds() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("log");
    let (swd, energy) = (from(SWD), from("web/fixtures/energy.tickwave"));
    let hint = ". Leave out -o to write to standard output";
    for (args, hint) in [
        (["render", &swd], hint),
        (["export", &swd], hint),
        (["recut", &energy], ""),
    ] {
        fs::write(&log, "day 1\n").unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_tickwave"))
            .args(args)
            .args(["-o", "/dev/stdout"])
            .stdout(fs::File::options().append(true).open(&log).unwrap())
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr).replace("\n\nCaused by:\n    ", ": ");
        assert!(!out.status.success(), "{args:?}");
        let said = format!("writing /dev/stdout: it's a stream or a device, not a file{hint}\n");
        assert!(err.ends_with(&said), "{args:?}: {err}");
        assert_eq!(fs::read_to_string(&log).unwrap(), "day 1\n", "{args:?}");
        assert_eq!(listed(dir.path()).len(), 1, "{args:?}");
    }
}

/// A named pipe nobody reads, as an output: refused at once, not waited on.
#[test]
fn an_output_that_is_a_pipe_is_refused_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let pipe = dir.path().join("pipe");
    let made = Command::new("mkfifo").arg(&pipe).status();
    assert!(made.unwrap().success());
    let mut run = Command::new(env!("CARGO_BIN_EXE_tickwave"))
        .args(["recut", &from(SWD), "-o", pipe.to_str().unwrap()])
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Far longer than a refusal takes, and only to end a run that waits.
    for _ in 0..1000 {
        if run.try_wait().unwrap().is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let waited = run.try_wait().unwrap().is_none();
    run.kill().unwrap();
    let err = run.wait_with_output().unwrap().stderr;
    assert!(!waited, "it waits on the pipe");
    let err = String::from_utf8_lossy(&err);
    assert!(
        err.contains("it's a stream or a device, not a file"),
        "{err}"
    );
}

/// A recording takes a sidecar in place, by its own name or by a link.
#[test]
fn a_recording_is_bundled_in_place() {
    let sidecar = from("web/fixtures/persistence.annotations.toml");
    for output in ["identify-swd.tickwave", "link"] {
        let dir = tempfile::tempdir().unwrap();
        let [rec, output] = ["identify-swd.tickwave", output].map(|n| dir.path().join(n));
        fs::copy(root().join(SWD), &rec).unwrap();
        symlink("identify-swd.tickwave", dir.path().join("link")).unwrap();
        let [rec, output] = [&rec, &output].map(|p| p.to_str().unwrap());
        for args in [
            &["bundle", rec, "--sidecar", &sidecar, "-o", output][..],
            &["bundle", rec, "--sidecar", &sidecar, "--check"],
        ] {
            let (ok, _, err) = tickwave(args);
            assert!(ok, "{args:?}: {err}");
        }
        assert!(dir.path().join("link").is_symlink());
        assert_eq!(listed(dir.path()).len(), 2);
    }
}

/// `tickwave` run six times at once with `args`: each must succeed.
fn six_at_once(args: &[&str]) {
    let runs: Vec<_> = (0..6)
        .map(|_| {
            Command::new(env!("CARGO_BIN_EXE_tickwave"))
                .args(args)
                .stderr(Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect();
    for run in runs {
        let out = run.wait_with_output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?}: {err}");
    }
}

/// Runs of `decode --record` over one recording at once, and of `recut` to one name: what stays is
/// one run's whole file, alone.
#[test]
fn runs_that_write_one_file_at_once_all_succeed() {
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
    fs::write(path("r.toml"), RECIPE).unwrap();
    let (rec, copy) = (path("rec.tickwave"), path("copy.tickwave"));
    let (swd, recipe) = (from(SWD), path("r.toml"));
    for _ in 0..5 {
        // Without the record the last round wrote, as a run that finds it there writes nothing.
        fs::copy(&swd, &rec).unwrap();
        six_at_once(&["decode", &rec, "--recipe", &recipe, "--record"]);
        six_at_once(&["recut", &swd, "-o", &copy, "--level", "1"]);
    }
    let (ok, _, err) = tickwave(&["decode", &rec, "--recipe", &recipe, "--check"]);
    assert!(ok, "{err}");
    let (ok, _, err) = tickwave(&["verify", &copy]);
    assert!(ok, "{err}");
    let left: Vec<String> = listed(dir.path()).into_keys().collect();
    assert_eq!(left, ["copy.tickwave", "r.toml", "rec.tickwave"]);
}

/// A recording that may be written, in a folder that may not: the error says that the folder is
/// why, and the recording stays as it was.
#[test]
fn a_recording_in_a_folder_that_takes_no_file_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("shut");
    fs::create_dir(&folder).unwrap();
    let rec = folder.join("rec.tickwave");
    fs::copy(root().join(SWD), &rec).unwrap();
    let recipe = dir.path().join("r.toml");
    fs::write(&recipe, RECIPE).unwrap();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
    // Root writes there whatever its mode.
    if fs::write(folder.join("probe"), "").is_ok() {
        eprintln!("skipped: this user writes to a folder with mode 0555");
        return;
    }
    let [rec, recipe] = [&rec, &recipe].map(|p| p.to_str().unwrap());
    let (ok, _, err) = tickwave(&["decode", rec, "--recipe", recipe, "--record"]);
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!ok);
    let why = format!(
        "it can't be replaced: its new contents go in a new file beside it first, and the folder \
         {} takes none: Permission denied (os error 13)",
        folder.display()
    );
    for said in [&format!("writing {rec}\n"), &why] {
        assert!(err.contains(said), "{err}");
    }
    assert!(fs::read(rec).unwrap() == fs::read(root().join(SWD)).unwrap());
}

/// `-o -`: `render` and `export` write to standard output, as they do without -o. Every other
/// command refuses it, saying how to name such a file, and none makes a file called `-`.
#[test]
fn a_dash_is_standard_output_or_refused() {
    let read = |file: &str| fs::read(root().join(file)).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let cut = &read("web/fixtures/swd50-cut.tickwave")[..60_000];
    fs::write(dir.path().join("cut.tickwave"), cut).unwrap();
    fs::write(dir.path().join("r.toml"), RECIPE).unwrap();
    let before = listed(dir.path());
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_tickwave"))
            .args(args)
            .current_dir(dir.path())
            .output()
            .unwrap()
    };
    let (swd, energy) = (from(SWD), from("web/fixtures/energy.tickwave"));
    for (command, recording, format) in [
        ("render", &swd, "svg"),
        ("render", &swd, "png"),
        ("export", &swd, "vcd"),
        ("export", &energy, "sr"),
    ] {
        let args = [command, recording, "--format", format];
        let (bare, dash) = (run(&args), run(&[&args[..], &["-o", "-"]].concat()));
        assert!(dash.status.success(), "{format}: {dash:?}");
        assert!(
            !bare.stdout.is_empty() && dash.stdout == bare.stdout,
            "{format}"
        );
    }
    let sidecar = from("web/fixtures/persistence.annotations.toml");
    let export = from("testdata/saleae/identify-swd");
    for args in [
        &["convert", "vcd", &from("testdata/import/demo-logic.vcd")][..],
        &["convert", "sigrok", &from("testdata/import/demo-logic.sr")],
        &["convert", "saleae", &export, "--channel", "digital_3_0=A"],
        &["merge", &swd, &energy],
        &["bundle", &swd, "--sidecar", &sidecar],
        &["repair", "cut.tickwave"],
        &["recut", &swd],
        &["decode", &swd, "--recipe", "r.toml", "--record"],
    ] {
        let out = run(&[args, &["-o", "-"]].concat());
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{args:?}: {err}");
        assert!(out.stdout.is_empty(), "{args:?}");
        let why = "Error: -o -: this command doesn't write to standard output";
        assert!(err.starts_with(why), "{args:?}: {err}");
    }
    assert!(listed(dir.path()) == before);
    let named = run(&["recut", &swd, "-o", "./-"]);
    assert!(named.status.success(), "{named:?}");
    assert!(dir.path().join("-").is_file());
}

/// A command that writes a new file says nothing of replacing one, and `repair` names each
/// generator's file it replaces beside its output.
#[test]
fn a_command_says_what_it_replaced_and_no_more() {
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
    let whole = fs::read(root().join("web/fixtures/energy.tickwave")).unwrap();
    fs::write(path("cut.tickwave"), &whole[..whole.len() - 1]).unwrap();
    for replaced in [0, 2] {
        let (ok, _, err) = tickwave(&["repair", &path("cut.tickwave"), "-o", &path("a.tickwave")]);
        assert!(ok, "{err}");
        assert_eq!(
            err.matches(": replaced the file").count(),
            replaced,
            "{err}"
        );
    }
}

/// A command told to end while it writes: it ends by that signal, as a program that does nothing
/// about it, and leaves the old file and nothing beside it. One started with the signal ignored goes
/// on.
#[test]
fn an_interrupted_command_leaves_no_unfinished_file() {
    use std::os::unix::process::{CommandExt, ExitStatusExt};
    let pause = || std::thread::sleep(std::time::Duration::from_millis(20));
    for (signal, number, ignored) in [
        ("INT", 2, false),
        ("TERM", 15, false),
        ("HUP", 1, false),
        ("INT", 2, true),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
        // An input that starts as a recording and never comes holds the command where it has begun to
        // write its output. Held open here, it has no end for the command to read.
        let made = Command::new("mkfifo").arg(path("input")).status();
        assert!(made.unwrap().success());
        let both = fs::File::options()
            .read(true)
            .write(true)
            .open(path("input"));
        let mut input = both.unwrap();
        std::io::Write::write_all(&mut input, &escapement_tickwave_format::header::MAGIC).unwrap();
        fs::write(path("out"), "the old file\n").unwrap();
        let names = || -> Vec<String> {
            let mut names: Vec<_> = (fs::read_dir(dir.path()).unwrap())
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        };
        let mut run = Command::new(env!("CARGO_BIN_EXE_tickwave"));
        run.args(["recut", &path("input"), "-o", &path("out")]);
        // Set for each, as a test run started in the background is itself given some to ignore.
        let set = move || {
            for each in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
                let to = match ignored && each == number {
                    true => libc::SIG_IGN,
                    false => libc::SIG_DFL,
                };
                // SAFETY: neither runs code of this program's when a signal comes.
                unsafe { libc::signal(each, to) };
            }
            Ok(())
        };
        // SAFETY: `signal` may be called between a fork and what it runs.
        unsafe { run.pre_exec(set) };
        let mut run = run.spawn().unwrap();
        // The check before the work makes a file and removes it: the one that stays is the output.
        let unfinished = || names().into_iter().find(|n| n.ends_with(".partial"));
        let mut last = None;
        for _ in 0..500 {
            let now = unfinished();
            if now.is_some() && now == last {
                break;
            }
            last = now;
            pause();
        }
        assert!(last.is_some(), "{signal}: it began no output");
        let send = |signal: &str| {
            let sent = Command::new("kill")
                .args([&format!("-{signal}"), &run.id().to_string()])
                .status();
            assert!(sent.unwrap().success());
        };
        send(signal);
        if ignored {
            for _ in 0..10 {
                pause();
            }
            assert_eq!(unfinished(), last, "{signal}: ignored, it stops the work");
            send("TERM");
        }
        let status = run.wait().unwrap();
        let ended = if ignored { 15 } else { number };
        assert_eq!(status.signal(), Some(ended), "{signal}: {status}");
        assert_eq!(names(), ["input", "out"], "{signal}");
        assert_eq!(fs::read(path("out")).unwrap(), b"the old file\n");
    }
}
