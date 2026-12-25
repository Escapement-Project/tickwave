//! `tickwave merge` and `tickwave verify` run as a user runs them, on the committed fixtures, and
//! `tickwave merge` against testdata/import/merged.json, which import's tests and
//! web/test/convert.test.ts hold `import::merge` and the browser's merge to as well.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use escapement_tickwave_format::decode::{Footer, from_memory};
use serde::Deserialize;

fn tickwave(args: &[&std::ffi::OsStr]) -> (bool, String, String) {
    let out = common::output(Command::new(env!("CARGO_BIN_EXE_tickwave")).args(args));
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn two_fixtures_merge_verify_and_describe_their_sources() {
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures");
    // identify-swd's sidecar includes the SWD decoder's annotations, which web/scripts/generate.ts
    // writes rather than commits: without them there is nothing of identify-swd's to carry.
    let generated = fixtures.join("identify-swd.swd.jsonl");
    if !generated.exists() {
        eprintln!(
            "skipped: {} is missing; run `npm run generate` in web/ first",
            generated.display()
        );
        return;
    }
    let (swd, energy) = (
        fixtures.join("identify-swd.tickwave"),
        fixtures.join("energy.tickwave"),
    );
    let dir = tempfile::tempdir().unwrap();
    let merged = dir.path().join("merged.tickwave");
    let (ok, _, err) = tickwave(&[
        "merge".as_ref(),
        swd.as_ref(),
        energy.as_ref(),
        "-o".as_ref(),
        merged.as_ref(),
        "--align".as_ref(),
        "2=1ms".as_ref(),
        "--level".as_ref(),
        "3".as_ref(),
    ]);
    assert!(ok, "{err}");
    // identify-swd's decoder's annotations come from its sidecar, the energy capture's markers
    // from its bundle, and the merge says how many of each.
    assert!(
        err.contains("input 1 (identify-swd): 687 generated annotations carried"),
        "{err}"
    );
    assert!(
        err.contains("input 2 (energy): 5 generated annotations carried"),
        "{err}"
    );
    let (ok, _, err) = tickwave(&[
        "verify".as_ref(),
        merged.as_ref(),
        "--against".as_ref(),
        swd.as_ref(),
        "--against".as_ref(),
        energy.as_ref(),
    ]);
    assert!(ok, "{err}");
    let (ok, _, err) = tickwave(&[
        "verify".as_ref(),
        merged.as_ref(),
        "--against".as_ref(),
        energy.as_ref(),
        "--against".as_ref(),
        swd.as_ref(),
    ]);
    assert!(!ok);
    assert!(err.contains("another order than the merge's"), "{err}");
    let (ok, out, err) = tickwave(&["info".as_ref(), merged.as_ref()]);
    assert!(ok, "{err}");
    // identify-swd's 1 GHz and the energy capture's 96 MHz: 12 GHz, factors 12 and 125. The
    // energy capture, 1 ms later, has its tick 0 at 12,000,000.
    // Its length, to the finest source's nanosecond.
    assert!(
        out.starts_with("0.523583100 s at 12000000000/1 ticks a second"),
        "{out}"
    );
    assert!(
        out.contains("(12 of the recording's ticks each), its tick 0 at 0"),
        "{out}"
    );
    assert!(
        out.contains(
            "(125 of the recording's ticks each), its tick 0 at 12000000, aligned by 12000000"
        ),
        "{out}"
    );
    // The energy capture's title goes with its source, and its files with the bundle.
    assert!(
        out.contains("\n    from A synthetic energy capture\n"),
        "{out}"
    );
    assert!(
        out.contains("  bundled merged.verge.jsonl, 6 lines"),
        "{out}"
    );
    // A capture is converted first.
    let sr = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/import/demo-logic.sr");
    let (ok, _, err) = tickwave(&[
        "merge".as_ref(),
        sr.as_ref(),
        energy.as_ref(),
        "-o".as_ref(),
        merged.as_ref(),
    ]);
    assert!(!ok);
    assert!(
        err.contains("demo-logic.sr: it isn't a tickwave recording: convert a capture with"),
        "{err}"
    );
    assert_eq!(err.matches("demo-logic.sr").count(), 1, "{err}");
    let (ok, _, err) = tickwave(&[
        "merge".as_ref(),
        swd.as_ref(),
        "-o".as_ref(),
        merged.as_ref(),
    ]);
    assert!(!ok && err.contains("2 values required"), "{err}");
}

/// A merged recording states the spans its channels keep, so one cut off isn't re-cut: `recut`
/// says so in its own words, which differ from repair's.
#[test]
fn a_merged_recording_cut_off_is_not_re_cut() {
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures");
    let dir = tempfile::tempdir().unwrap();
    let merged = dir.path().join("merged.tickwave");
    let (ok, _, err) = tickwave(&[
        "merge".as_ref(),
        fixtures.join("identify-swd.tickwave").as_ref(),
        fixtures.join("identify-jtag.tickwave").as_ref(),
        "-o".as_ref(),
        merged.as_ref(),
        "--level".as_ref(),
        "3".as_ref(),
    ]);
    assert!(ok, "{err}");
    let bytes = std::fs::read(&merged).unwrap();
    let cut = dir.path().join("cut.tickwave");
    std::fs::write(&cut, &bytes[..bytes.len() / 2]).unwrap();
    let recut = dir.path().join("recut.tickwave");
    let (ok, _, err) = tickwave(&[
        "recut".as_ref(),
        cut.as_ref(),
        "-o".as_ref(),
        recut.as_ref(),
    ]);
    assert!(!ok);
    let said = format!(
        "{} is cut off, and it states the spans its channels keep, as a moved, trimmed or merged \
         recording does, so it isn't finished: make it again from its sources",
        cut.display()
    );
    assert!(err.contains(&said), "{err}");
    assert!(!recut.exists());
}

#[derive(Deserialize)]
struct Table {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    inputs: Vec<CaseInput>,
    stem: String,
    args: Vec<String>,
    expect: Facts,
}

#[derive(Deserialize)]
struct CaseInput {
    /// Under the repository's root.
    file: String,
    /// Under web/fixtures.
    sidecar: Vec<String>,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Facts {
    content_id: String,
    title: Option<String>,
    meta: BTreeMap<String, String>,
    sources: Vec<SourceFacts>,
    bundled: Vec<String>,
}

#[derive(Debug, Deserialize, PartialEq)]
struct SourceFacts {
    files: Vec<String>,
    title: Option<String>,
    converter: Option<String>,
    origin: i64,
    align: Option<i64>,
}

fn root(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path)
}

/// The facts the table states of the recording at `path`.
fn facts(path: &Path) -> Facts {
    let bytes = fs::read(path).unwrap();
    let footer = Footer::parse_file(&bytes).unwrap();
    let bundled = (footer.read_sidecar(from_memory(&bytes)).unwrap())
        .map(|s| s.files.into_keys().collect())
        .unwrap_or_default();
    let h = footer.header;
    Facts {
        content_id: h.content_id.to_string(),
        title: h.title,
        meta: h.meta,
        sources: (h.sources.into_iter())
            .map(|s| SourceFacts {
                files: s.files,
                title: s.title,
                converter: (s.converter.as_deref())
                    .map(|c| c.splitn(3, ' ').nth(2).unwrap_or_default().to_owned()),
                origin: s.origin,
                align: s.align,
            })
            .collect(),
        bundled,
    }
}

#[test]
fn every_merged_json_case_merges_to_the_facts_it_pins() {
    let table: Table =
        serde_json::from_str(&fs::read_to_string(root("testdata/import/merged.json")).unwrap())
            .unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let mut wrong = Vec::new();
    let mut skipped = 0;
    'case: for (k, case) in table.cases.iter().enumerate() {
        // Each input in a folder of its own, with its sidecar and nothing else beside it.
        let mut args = vec!["merge".to_owned()];
        for (j, input) in case.inputs.iter().enumerate() {
            let dir = scratch.path().join(format!("{k}/{j}"));
            fs::create_dir_all(&dir).unwrap();
            for name in &input.sidecar {
                let from = root("web/fixtures").join(name);
                // A file web/scripts/generate.ts writes rather than commits.
                if !from.exists() {
                    eprintln!("{}: skipped, {} is missing", case.name, from.display());
                    skipped += 1;
                    continue 'case;
                }
                fs::copy(&from, dir.join(name)).unwrap();
            }
            let from = root(&input.file);
            let to = dir.join(from.file_name().unwrap());
            fs::copy(&from, &to).unwrap();
            args.push(to.to_str().unwrap().to_owned());
        }
        let out = scratch.path().join(format!("{k}/{}.tickwave", case.stem));
        args.extend(["-o".to_owned(), out.to_str().unwrap().to_owned()]);
        args.extend(case.args.iter().cloned());
        let (ok, _, err) = common::tickwave(&args.iter().map(String::as_str).collect::<Vec<_>>());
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
        table.cases.len() - skipped,
        wrong.join("\n")
    );
}
