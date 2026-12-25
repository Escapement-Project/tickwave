//! What the commands say they leave out of a recording's annotations, and a derived channel's name
//! in a sidecar taken by each (ANNOTATIONS.md, "Fields"), as a script runs them.

use std::path::{Path, PathBuf};

mod common;

use common::tickwave;

/// energy.tickwave, whose P is derived, in a folder of its own, and its content id.
fn energy() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures/energy.tickwave");
    std::fs::copy(fixture, dir.path().join("r.tickwave")).unwrap();
    let recording = dir.path().join("r.tickwave");
    let (_, out, _) = tickwave(&["info", "--json", recording.to_str().unwrap()]);
    let info: serde_json::Value = serde_json::from_str(&out).unwrap();
    let id = info["header"]["content_id"].as_str().unwrap().to_owned();
    (dir, id)
}

fn sidecar(dir: &Path, name: &str, id: &str, rest: &str) -> PathBuf {
    let path = dir.join(name);
    let head = format!("format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n");
    std::fs::write(&path, head + rest).unwrap();
    path
}

/// `tickwave` run with `args`, a name with a dot in `dir`, and what it said.
fn run(dir: &Path, args: &[&str]) -> (bool, String, String) {
    let args: Vec<String> = (args.iter())
        .map(|a| match a.ends_with(".tickwave") || a.ends_with(".toml") {
            true => dir.join(a).to_str().unwrap().to_owned(),
            false => (*a).to_owned(),
        })
        .collect();
    tickwave(&args.iter().map(String::as_str).collect::<Vec<_>>())
}

fn note(id: &str, rest: &str) -> String {
    format!("[[annotation]]\nid = \"{id}\"\nstart = 1000\nend = 9000\nlabel = \"{id}\"\n{rest}")
}

/// A note on P: checked, bundled, drawn where P is and not where V alone is, and carried by a
/// re-cut.
#[test]
fn every_command_takes_a_note_on_a_derived_channel() {
    let (dir, id) = energy();
    let dir = dir.path();
    sidecar(
        dir,
        "r.annotations.toml",
        &id,
        &note("peak", "channels = [\"P\"]\n"),
    );
    let ran = |args: &[&str]| {
        let (ok, out, said) = run(dir, args);
        assert!(ok, "{args:?}: {said}");
        // The fixture bundles a recorder's own annotations, which `bundle` names.
        let names = args[0] == "bundle";
        assert_eq!(said.contains("left out"), names, "{args:?}: {said}");
        out
    };
    let checked = ran(&[
        "annotations",
        "check",
        "r.tickwave",
        "--sidecar",
        "r.annotations.toml",
        "--json",
    ]);
    let checked: serde_json::Value = serde_json::from_str(&checked).unwrap();
    assert_eq!(checked[0]["channels"], serde_json::json!(["P"]));
    ran(&[
        "bundle",
        "r.tickwave",
        "--sidecar",
        "r.annotations.toml",
        "-o",
        "b.tickwave",
    ]);
    ran(&["recut", "b.tickwave", "-o", "c.tickwave"]);
    for recording in ["b.tickwave", "c.tickwave"] {
        for (channel, drawn) in [("P", true), ("V", false)] {
            let svg = ran(&["render", recording, "--channel", channel]);
            assert_eq!(svg.contains(">peak<"), drawn, "{recording}, {channel}");
        }
        ran(&["render", recording, "--annotation", "peak"]);
    }
}

/// `bundle` names the annotations the recording held that its new sidecar doesn't, and says
/// nothing where it holds them all.
#[test]
fn bundle_names_the_annotations_it_replaces() {
    let (dir, id) = energy();
    let dir = dir.path();
    // The fixture bundles a recorder's own: another sidecar in their place names each.
    let notes = |names: &[&str]| names.iter().map(|n| note(n, "")).collect::<String>();
    sidecar(dir, "one.toml", &id, &notes(&["a", "b", "c"]));
    let (ok, _, said) = run(
        dir,
        &[
            "bundle",
            "r.tickwave",
            "--sidecar",
            "one.toml",
            "-o",
            "1.tickwave",
        ],
    );
    assert!(ok, "{said}");
    assert!(said.contains("doesn't: verge/"), "{said}");
    sidecar(dir, "two.toml", &id, &notes(&["b", "d"]));
    let (ok, _, said) = run(
        dir,
        &[
            "bundle",
            "1.tickwave",
            "--sidecar",
            "two.toml",
            "-o",
            "2.tickwave",
        ],
    );
    assert!(ok, "{said}");
    assert!(said.contains("two.toml doesn't: a, c\n"), "{said}");
    let (ok, _, said) = run(
        dir,
        &[
            "bundle",
            "2.tickwave",
            "--sidecar",
            "two.toml",
            "-o",
            "3.tickwave",
        ],
    );
    assert!(ok && !said.contains("left out"), "{said}");
    // More than a line holds.
    let many: Vec<String> = (0..12).map(|i| format!("n{i}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    sidecar(dir, "many.toml", &id, &notes(&many));
    assert!(
        run(
            dir,
            &[
                "bundle",
                "r.tickwave",
                "--sidecar",
                "many.toml",
                "-o",
                "4.tickwave"
            ]
        )
        .0
    );
    let (_, _, said) = run(
        dir,
        &[
            "bundle",
            "4.tickwave",
            "--sidecar",
            "two.toml",
            "-o",
            "5.tickwave",
        ],
    );
    assert!(
        said.contains("doesn't: n0, n1, n2, n3, n4, n5, n6, n7 and 4 more\n"),
        "{said}"
    );
}

/// A recording cut off inside its footer, its bundle whole: `repair` and `recut` say what its
/// hand-written file held, and `recut` writes no file beside its copy.
#[test]
fn repair_and_recut_name_the_hand_written_notes_a_cut_off_recording_bundled() {
    let (dir, id) = energy();
    let dir = dir.path();
    sidecar(
        dir,
        "r.annotations.toml",
        &id,
        &note("mine", "[view]\nchannels = [\"P\"]\n"),
    );
    assert!(
        run(
            dir,
            &[
                "bundle",
                "r.tickwave",
                "--sidecar",
                "r.annotations.toml",
                "-o",
                "b.tickwave"
            ]
        )
        .0
    );
    let whole = std::fs::read(dir.join("b.tickwave")).unwrap();
    std::fs::write(dir.join("cut.tickwave"), &whole[..whole.len() - 30]).unwrap();
    for command in ["repair", "recut"] {
        let (ok, _, said) = run(dir, &[command, "cut.tickwave", "-o", "whole.tickwave"]);
        assert!(ok, "{command}: {said}");
        assert!(
            said.contains("left out what the bundled hand-written file holds: mine, [view]\n"),
            "{command}: {said}"
        );
        let (_, _, said) = run(dir, &[command, "cut.tickwave", "-o", "whole.tickwave"]);
        assert!(!said.contains(".jsonl"), "{command}: {said}");
    }
}
