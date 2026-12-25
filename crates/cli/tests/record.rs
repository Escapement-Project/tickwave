//! `tickwave decode --record`, `--check` and `--full`, `bundle --check`, and `annotations check
//! --decode` with a decode record, as a script runs them on the SWD fixture: their exit statuses
//! and the files they leave.

use std::path::{Path, PathBuf};
use std::process::Command;

use escapement_tickwave_format::decode::{Footer, from_memory};

fn tickwave(args: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_tickwave"))
        .args(args)
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// The exit status of `tickwave` with `args`, the paths given as text.
fn status(args: &[&dyn AsRef<std::ffi::OsStr>]) -> (i32, String) {
    let args: Vec<String> = (args.iter())
        .map(|a| a.as_ref().to_string_lossy().into_owned())
        .collect();
    tickwave(&args.iter().map(String::as_str).collect::<Vec<_>>())
}

const TABLES: &str = r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "swd" } }

[[decode]]
id = "sessions"
decoder = "swd-sessions"
version = 1
inputs = { transfers = { analysis = "swd" } }
settings = { pause = "20 ms" }
"#;

/// The SWD fixture copied, and a sidecar beside it.
struct Fixture {
    _dir: tempfile::TempDir,
    rec: PathBuf,
    sidecar: PathBuf,
    id: String,
}

impl Fixture {
    fn new(body: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let from =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures/identify-swd.tickwave");
        let rec = dir.path().join("identify-swd.tickwave");
        std::fs::copy(from, &rec).unwrap();
        let id = footer(&rec).header.content_id.to_string();
        let f = Fixture {
            rec,
            sidecar: dir.path().join("identify-swd.annotations.toml"),
            _dir: dir,
            id,
        };
        f.sidecar(body);
        f
    }

    /// Writes the sidecar: its format, the recording's id, then `body`.
    fn sidecar(&self, body: &str) {
        let text = format!(
            "format = \"tickwave-annotations/1.1\"\nrecording = \"identify-swd.tickwave\"\n\
             recording_id = \"{}\"\n{body}",
            self.id
        );
        std::fs::write(&self.sidecar, text).unwrap();
    }

    fn path(&self, name: &str) -> PathBuf {
        self.rec.with_file_name(name)
    }

    fn check(&self) -> (i32, String) {
        status(&[
            &"decode",
            &self.rec,
            &"--sidecar",
            &self.sidecar,
            &"--check",
        ])
    }
}

fn footer(path: &Path) -> Footer {
    let bytes = std::fs::read(path).unwrap();
    Footer::parse(&bytes, bytes.len() as u64).unwrap()
}

/// Each record from kind 128 up in the file at `path`, and whether its header states
/// `auxiliary`.
fn auxiliary(path: &Path) -> (Vec<(u64, u8)>, bool) {
    let bytes = std::fs::read(path).unwrap();
    let f = Footer::parse(&bytes, bytes.len() as u64).unwrap();
    (
        f.records_from_128(from_memory(&bytes)).unwrap(),
        f.header.auxiliary.is_some(),
    )
}

/// Escapement's `check.py` cases: what makes a record stale, and what leaves it current.
#[test]
fn check_finds_the_record_stale_where_a_bound_table_differs_and_current_where_none_does() {
    let f = Fixture::new(TABLES);
    assert_eq!(f.check().0, 3, "no record yet");
    let (code, err) = status(&[&"decode", &f.rec, &"--sidecar", &f.sidecar, &"--record"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(f.check().0, 0);
    let full = status(&[
        &"decode",
        &f.rec,
        &"--sidecar",
        &f.sidecar,
        &"--check",
        &"--full",
    ]);
    assert_eq!(full.0, 0, "{}", full.1);
    let clock = "\n[[decode]]\nid = \"clock\"\ndecoder = \"clock\"\nversion = 1\n\
                 inputs = { clock = \"SWCLK\" }\n";
    let (head, sessions) = TABLES.split_at(TABLES.find("\n[[decode]]\nid = \"sessions\"").unwrap());
    let (swd, adi) = head.split_at(head.find("\n[[decode]]\nid = \"adi\"").unwrap());
    let cases: [(&str, String, i32); 11] = [
        ("a table added", format!("{TABLES}{clock}"), 3),
        ("a table removed", head.to_owned(), 3),
        (
            "another decoder",
            TABLES
                .replace("decoder = \"swd-sessions\"", "decoder = \"adiv5\"")
                .replace("settings = { pause = \"20 ms\" }\n", ""),
            3,
        ),
        (
            "other inputs",
            TABLES.replace(
                "{ SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }",
                "{ SWCLK = \"SWDIO\", SWDIO = \"SWCLK\" }",
            ),
            3,
        ),
        ("another setting", TABLES.replace("20 ms", "30 ms"), 3),
        (
            "the tables in another order",
            format!("{sessions}{adi}{swd}"),
            0,
        ),
        (
            "a label",
            TABLES.replace(
                "decoder = \"adiv5\"",
                "decoder = \"adiv5\"\nlabel = \"ADI\"",
            ),
            0,
        ),
        (
            "the setting spelt otherwise",
            TABLES.replace("20 ms", "20000 us"),
            0,
        ),
        (
            "the setting at its default left out",
            TABLES.replace("settings = { pause = \"20 ms\" }\n", ""),
            0,
        ),
        (
            "two tables of one id",
            TABLES.replace("id = \"sessions\"", "id = \"adi\""),
            1,
        ),
        (
            "a major this version has no decoder of",
            TABLES.replace(
                "decoder = \"swd-sessions\"\nversion = 1",
                "decoder = \"swd-sessions\"\nversion = 2",
            ),
            1,
        ),
    ];
    for (what, tables, want) in cases {
        f.sidecar(&tables);
        let (code, err) = f.check();
        assert_eq!(code, want, "{what}: {err}");
        if what.starts_with("a major") {
            let named = "sessions: no decoder swd-sessions of major version 2; this tickwave has \
                         major 1";
            assert!(err.contains(named), "{err}");
        }
        if want == 3 {
            assert!(err.contains("stale"), "{what}: {err}");
        }
    }
    // A chain of its own removed: the clock, whose summaries alone are in the record.
    f.sidecar(&format!("{TABLES}{clock}"));
    let (code, err) = status(&[&"decode", &f.rec, &"--sidecar", &f.sidecar, &"--record"]);
    assert_eq!((code, f.check().0), (0, 0), "{err}");
    f.sidecar(TABLES);
    let (code, err) = f.check();
    assert_eq!(code, 3, "the clock removed: {err}");
    assert!(err.contains("\"clock\""), "{err}");
}

#[test]
fn a_recipe_of_two_tables_of_one_id_fails_its_own_check_not_the_records() {
    let f = Fixture::new(TABLES);
    let recipe = f.path("twice.toml");
    std::fs::write(&recipe, TABLES.replace("id = \"sessions\"", "id = \"adi\"")).unwrap();
    let (code, err) = status(&[&"decode", &f.rec, &"--recipe", &recipe, &"--check"]);
    assert_eq!(code, 1, "{err}");
}

#[test]
fn writing_or_checking_a_record_conflicts_with_choosing_items_to_count() {
    let f = Fixture::new(TABLES);
    for extra in [
        &["--record", "--kinds", "transfer"][..],
        &["--record", "--json"],
        &["--check", "--from", "1ms"],
        &["--check", "--full", "--to", "1ms"],
        &["--record", "--check"],
        &["--full"],
        &["-o", "x.tickwave"],
    ] {
        let mut args = vec!["decode", f.rec.to_str().unwrap()];
        args.extend(extra);
        assert_eq!(tickwave(&args).0, 2, "{extra:?}");
    }
    let s = f.sidecar.to_str().unwrap();
    let both = [
        "decode",
        f.rec.to_str().unwrap(),
        "--sidecar",
        s,
        "--recipe",
        s,
    ];
    assert_eq!(tickwave(&both).0, 2);
}

/// A bundled recording decoded with its bundled tables: `bundle --check` leaves the record out,
/// and tells a changed sidecar, or one that fails its check, from an unchanged one.
#[test]
fn bundle_check_compares_a_recording_with_its_bundle_but_for_its_decode_record() {
    let alias = "\n[[annotation]]\nid = \"wait\"\nref = \"swd/wait/379057159\"\nlabel = \"WAIT\"\n";
    let f = Fixture::new(&format!("{TABLES}{alias}"));
    let bundled = f.path("identify-swd.bundle.tickwave");
    assert_eq!(
        status(&[&"bundle", &f.rec, &"--sidecar", &f.sidecar, &"-o", &bundled]).0,
        0
    );
    let check = || status(&[&"bundle", &"--check", &bundled, &"--sidecar", &f.sidecar]);
    assert_eq!(check().0, 0);
    let (code, err) = status(&[&"decode", &bundled, &"--record"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(auxiliary(&bundled).0.len(), 1);
    let (code, err) = check();
    assert_eq!(code, 0, "alike but for the record: {err}");
    f.sidecar(&format!("{TABLES}{}", alias.replace("WAIT", "a WAIT")));
    let (code, err) = check();
    assert_eq!(code, 3, "{err}");
    assert!(err.contains("in its records"), "{err}");
    f.sidecar(&format!("{TABLES}{alias}{alias}"));
    assert_eq!(check().0, 1, "an id twice");
    assert_eq!(
        status(&[&"bundle", &f.rec, &"--sidecar", &f.sidecar]).0,
        2,
        "-o or --check"
    );
}

/// One annotation is "1 annotation" where `bundle` and `annotations check` count it, and two are
/// "2 annotations".
#[test]
fn bundle_and_check_count_one_annotation_in_the_singular() {
    let note = |id: &str| {
        format!("\n[[annotation]]\nid = \"{id}\"\nstart = 377000000\nlabel = \"a point\"\n")
    };
    for (body, said) in [
        (note("a"), "1 annotation\n"),
        (note("a") + &note("b"), "2 annotations\n"),
    ] {
        let f = Fixture::new(&body);
        let bundled = f.path("identify-swd.bundle.tickwave");
        let (code, err) = status(&[&"bundle", &f.rec, &"--sidecar", &f.sidecar, &"-o", &bundled]);
        assert_eq!(code, 0, "{err}");
        assert!(
            err.ends_with(&format!("identify-swd.tickwave with {said}")),
            "{err}"
        );
        let (code, err) = status(&[&"annotations", &"check", &f.rec, &"--sidecar", &f.sidecar]);
        assert_eq!(code, 0, "{err}");
        let counted = said.trim_end();
        assert!(err.contains(&format!(": {counted}, ")), "{err}");
    }
}

/// One analysis is "1 analysis" where `decode --record` and `--check` count them, and three are
/// "3 analyses".
#[test]
fn record_and_check_count_one_analysis_in_the_singular() {
    let swd = TABLES.split("\n\n").next().unwrap();
    for (tables, said) in [(swd, "1 analysis"), (TABLES, "3 analyses")] {
        let f = Fixture::new(tables);
        let (code, err) = status(&[&"decode", &f.rec, &"--sidecar", &f.sidecar, &"--record"]);
        assert_eq!(code, 0, "{err}");
        assert!(err.contains(&format!("decode record of {said}, ")), "{err}");
        let (code, err) = f.check();
        assert_eq!(code, 0, "{err}");
        assert!(err.contains(&format!("current for {said}\n")), "{err}");
    }
}

/// Bundling, re-cutting, repairing and merging a decoded recording drop its record.
#[test]
fn every_tool_that_writes_the_recording_again_drops_the_record() {
    let f = Fixture::new(TABLES);
    let plain = f.path("plain.tickwave");
    std::fs::copy(&f.rec, &plain).unwrap();
    let (code, err) = status(&[&"decode", &f.rec, &"--sidecar", &f.sidecar, &"--record"]);
    assert_eq!(code, 0, "{err}");
    let at = footer(&plain).trailer.footer_offset;
    assert_eq!(auxiliary(&f.rec), (vec![(at, 192)], true));
    let bundled = f.path("bundled.tickwave");
    let recut = f.path("recut.tickwave");
    let merged = f.path("merged.tickwave");
    let repaired = f.path("repaired.tickwave");
    let cut = f.path("cut.tickwave");
    let bytes = std::fs::read(&f.rec).unwrap();
    std::fs::write(
        &cut,
        &bytes[..footer(&f.rec).trailer.footer_offset as usize],
    )
    .unwrap();
    for args in [
        vec![
            &"bundle" as &dyn AsRef<std::ffi::OsStr>,
            &f.rec,
            &"--sidecar",
            &f.sidecar,
            &"-o",
            &bundled,
        ],
        vec![&"recut", &f.rec, &"-o", &recut],
        vec![&"merge", &f.rec, &plain, &"-o", &merged],
        vec![&"repair", &cut, &"-o", &repaired],
    ] {
        let (code, err) = status(&args);
        assert_eq!(code, 0, "{err}");
    }
    for out in [&bundled, &recut, &merged, &repaired] {
        assert_eq!(auxiliary(out), (vec![], false), "{}", out.display());
    }
    // Bundling keeps every byte before the record.
    let at = at as usize;
    assert_eq!(std::fs::read(&bundled).unwrap()[..at], bytes[..at]);
}

/// `annotations check --decode` takes the alias from a current record, and reports a missing
/// or stale one as its only problem.
#[test]
fn annotations_check_resolves_from_a_current_record_and_reports_a_missing_or_stale_one() {
    let alias = "\n[[annotation]]\nid = \"wait\"\nref = \"swd/wait/379057159\"\n";
    let f = Fixture::new(&format!("{TABLES}{alias}"));
    let check = || {
        status(&[
            &"annotations",
            &"check",
            &f.rec,
            &"--sidecar",
            &f.sidecar,
            &"--decode",
        ])
    };
    let (code, err) = check();
    assert_eq!(code, 3, "{err}");
    assert!(err.contains("no decode record"), "{err}");
    let (code, err) = status(&[&"decode", &f.rec, &"--sidecar", &f.sidecar, &"--record"]);
    assert_eq!(code, 0, "{err}");
    let (code, err) = check();
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("from the decode record"), "{err}");
    f.sidecar(&format!("{}{alias}", TABLES.replace("20 ms", "30 ms")));
    let (code, err) = check();
    assert_eq!(code, 3, "{err}");
    assert!(err.contains("stale decode record"), "{err}");
}

/// `annotations check --full`, which decodes as `--decode` does, compares the alias from a
/// current record with a pass from the start; without a record it exits as `--decode` does.
#[test]
fn annotations_check_full_compares_a_current_records_item_with_a_pass_from_the_start() {
    let alias = "\n[[annotation]]\nid = \"wait\"\nref = \"swd/wait/379057159\"\n";
    let f = Fixture::new(&format!("{TABLES}{alias}"));
    let full = || {
        status(&[
            &"annotations",
            &"check",
            &f.rec,
            &"--sidecar",
            &f.sidecar,
            &"--full",
        ])
    };
    let (code, err) = full();
    assert_eq!(code, 3, "{err}");
    assert!(err.contains("no decode record"), "{err}");
    assert!(!err.contains("compared"), "nothing to compare: {err}");
    let (code, err) = status(&[&"decode", &f.rec, &"--sidecar", &f.sidecar, &"--record"]);
    assert_eq!(code, 0, "{err}");
    let (code, err) = full();
    assert_eq!(code, 0, "{err}");
    assert!(
        err.contains("by a pass from the start, and compared them"),
        "{err}"
    );
}

/// A recorder's file, its parts among its data: bundling writes it again, and `bundle --check`
/// compares that copy, written to a file of its own, with the recording. A copy bundled twice
/// carries the sidecar as it is. (Bundled once, it doesn't: bundling the re-cut copy again gives
/// other bytes, as it did at 03ef134.)
#[test]
fn bundle_check_compares_a_recorders_file_with_the_copy_bundling_writes_again() {
    use escapement_tickwave_format::writer::generator_file;
    let dir = tempfile::tempdir().unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures/energy.tickwave");
    let rec = dir.path().join("energy.tickwave");
    std::fs::copy(fixture, &rec).unwrap();
    let id = footer(&rec).header.content_id;
    let hand = format!(
        "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\
         include = [\"energy.notes.jsonl\"]\n"
    );
    let notes = generator_file("notes", None, id, &[r#"{"id":"n/1","start":100}"#.into()]);
    let sidecar = dir.path().join("energy.annotations.toml");
    std::fs::write(&sidecar, hand).unwrap();
    std::fs::write(dir.path().join("energy.notes.jsonl"), notes).unwrap();
    let (code, err) = status(&[&"bundle", &"--check", &rec, &"--sidecar", &sidecar]);
    assert_eq!(code, 3, "{err}");
    assert!(err.contains("in its records"), "{err}");
    let (once, twice) = (
        dir.path().join("once.tickwave"),
        dir.path().join("twice.tickwave"),
    );
    assert_eq!(
        status(&[&"bundle", &rec, &"--sidecar", &sidecar, &"-o", &once]).0,
        0
    );
    assert_eq!(
        status(&[&"bundle", &once, &"--sidecar", &sidecar, &"-o", &twice]).0,
        0
    );
    let (code, err) = status(&[&"bundle", &"--check", &twice, &"--sidecar", &sidecar]);
    assert_eq!(code, 0, "{err}");
}

#[test]
fn a_cut_session_keeps_its_citation_values_and_record() {
    const CITE: &str = "sessions/session/377095057";
    let f = Fixture::new(&format!(
        "{}\n[[annotation]]\nid=\"tail\"\nref=\"{CITE}\"\n",
        TABLES.replace("20 ms", "20 s")
    ));
    let run = |cmd: &[&str], flags: &[&str]| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_tickwave"));
        c.args(cmd).arg(&f.rec).arg("--sidecar").arg(&f.sidecar);
        let out = c.args(flags).output().unwrap();
        let err = String::from_utf8(out.stderr).unwrap();
        assert!(out.status.success(), "{err}");
        assert!(!err.contains("Warning"), "{err}");
        (out.stdout, err)
    };
    run(&["decode"], &["--record"]);
    run(&["decode"], &["--check", "--full"]);
    let check = ["annotations", "check"];
    let (_, msg) = run(&check, &["--decode", "--cite", CITE]);
    assert!(
        msg.ends_with("resolved 1 alias of a decoded item and 1 citation from the decode record\n"),
        "{msg}"
    );
    let (json, _) = run(&check, &["--decode", "--json"]);
    let rows: serde_json::Value = serde_json::from_slice(&json).unwrap();
    let row = &rows[0];
    assert_eq!(row["kind"], "session");
    assert_eq!(row["id"], "tail");
    assert_eq!(
        row["values"],
        serde_json::json!({"acks":"159 OK, 16 WAIT","bad_acks":"0","faults":"0","no_acks":"0","parities":"0","read_data":"1.0 MHz","request":"1.0 MHz","transfers":"175","waits":"16","write_data":"1.0 MHz"})
    );
    let (json, _) = run(&["decode"], &["--json", "--kinds", "sessions/session"]);
    let item: serde_json::Value = serde_json::from_slice(&json).unwrap();
    assert_eq!(item["citation"], CITE);
    assert_eq!(item["end"], 389759129);
    assert_eq!(item["cut"], "recording-end");
}

/// `render --persistence` decodes where the table needs it, for an anchor of decoded items, and not
/// for a span a hand-written annotation names.
#[test]
fn a_render_decodes_for_a_decoded_anchor_and_not_for_a_hand_written_span() {
    let f = Fixture::new("");
    let text = format!(
        "format = \"tickwave-annotations/1.3\"\nrecording = \"identify-swd.tickwave\"\n\
         recording_id = \"{}\"\n{TABLES}\n[[annotation]]\nid = \"hand\"\nstart = 0\n\
         end = 100000000\n\n[[persistence]]\nid = \"reads\"\nanchor = \"swd/transfer\"\n\
         around = \"-1us..12us\"\ntraces = [{{ channel = \"SWDIO\" }}]\n\n[[persistence]]\n\
         id = \"rises\"\nanchor = \"SWCLK:rise\"\nspan = \"@hand\"\naround = \"-1us..2us\"\n\
         traces = [{{ channel = \"SWCLK\" }}]\n",
        f.id
    );
    std::fs::write(&f.sidecar, text).unwrap();
    let render = |id: &str| {
        let out = f.path(&format!("{id}.svg"));
        let (code, err) = status(&[
            &"render",
            &f.rec,
            &"--sidecar",
            &f.sidecar,
            &"--persistence",
            &id,
            &"-o",
            &out,
        ]);
        assert_eq!(code, 0, "{err}");
        (std::fs::read_to_string(out).unwrap(), err)
    };
    let (svg, err) = render("reads");
    assert!(err.contains("decoding SWD from the start"), "{err}");
    assert!(svg.contains(" occurrences"), "{svg:.400}");
    let (_, err) = render("rises");
    assert!(!err.contains("from the start"), "{err}");
}

/// A check of a persistence view that needs the decode says it decoded for that view, without a
/// word of aliases or citations it wasn't asked for; from the record once there is one.
#[test]
fn a_check_says_which_persistence_views_it_decoded_for() {
    let f = Fixture::new("");
    let text = format!(
        "format = \"tickwave-annotations/1.3\"\nrecording = \"identify-swd.tickwave\"\n\
         recording_id = \"{}\"\n{TABLES}\n[[persistence]]\nid = \"reads\"\n\
         anchor = \"swd/transfer\"\naround = \"-1us..12us\"\ntraces = [{{ channel = \"SWDIO\" }}]\n",
        f.id
    );
    std::fs::write(&f.sidecar, text).unwrap();
    let check = || {
        status(&[
            &"annotations",
            &"check",
            &f.rec,
            &"--sidecar",
            &f.sidecar,
            &"--persistence",
            &"reads",
        ])
    };
    // Without a record: decoded, and the missing record its one problem.
    let (code, err) = check();
    assert_eq!(code, 3, "{err}");
    assert!(
        err.contains("decoded the recording for persistence view \"reads\"\n"),
        "{err}"
    );
    assert!(!err.contains("aliases of decoded items"), "{err}");
    assert_eq!(
        status(&[&"decode", &f.rec, &"--sidecar", &f.sidecar, &"--record"]).0,
        0
    );
    let (code, err) = check();
    assert_eq!(code, 0, "{err}");
    assert!(
        err.contains("read the decode record for persistence view \"reads\"\n"),
        "{err}"
    );
}
