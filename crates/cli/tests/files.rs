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

/// Each command writing over a file through a link: the file the link leads to is replaced and
/// keeps its permissions, the link stays, and every other file in both folders is as it was, one
/// named `<output>.partial` among them.
#[test]
fn a_command_writes_through_a_link_and_touches_nothing_beside_it() {
    let mut wrong = Vec::new();
    for case in cases() {
        let Case { name, out, .. } = case;
        let dir = tempfile::tempdir().unwrap();
        let kept = dir.path().join("kept");
        fs::create_dir(&kept).unwrap();
        let real = kept.join(out);
        fs::write(&real, &case.before).unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(MODE)).unwrap();
        symlink(Path::new("kept").join(out), dir.path().join(out)).unwrap();
        for folder in [dir.path(), &kept] {
            fs::write(folder.join(format!("{out}.partial")), "someone's\n").unwrap();
        }
        for (file, bytes) in &case.given {
            fs::write(dir.path().join(file), bytes).unwrap();
        }
        let before = [listed(dir.path()), listed(&kept)];
        let at = dir.path().to_str().unwrap();
        let args: Vec<String> = case.args.iter().map(|a| a.replace("DIR", at)).collect();
        let (ok, _, err) = tickwave(&args.iter().map(String::as_str).collect::<Vec<_>>());
        assert!(ok, "{name}: {err}");

        let [mut around, mut beside] = [listed(dir.path()), listed(&kept)];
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
        if new == case.before {
            wrong.push(format!("{name}: the file the link leads to isn't written"));
        }
        if mode(&real) != MODE {
            wrong.push(format!("{name}: mode {:o}", mode(&real)));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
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
