//! Which sidecar `tickwave bundle` and `annotations check` take, and how the ways of naming one
//! before `--sidecar` are refused.

use std::fs;
use std::path::Path;
use std::process::Command;

mod common;

use common::{uart, vcd};

/// `tickwave` run in `dir`: its exit status, its output and its lines.
fn run(dir: &Path, args: &[&str]) -> (Option<i32>, String, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tickwave"));
    let out = common::output(command.args(args).current_dir(dir));
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    (out.status.code(), text(&out.stdout), text(&out.stderr))
}

/// A recording `rec.tickwave`, `rec.annotations.toml` beside it with the note `beside`, and
/// `other.toml` with the note `other`.
fn recording() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let line = uart(b"ping", 20_000, 8681);
    fs::write(
        dir.path().join("rec.vcd"),
        vcd(&[("TX", true, line)], 1_000_000),
    )
    .unwrap();
    let convert = ["convert", "vcd", "rec.vcd", "-o", "rec.tickwave"];
    assert_eq!(run(dir.path(), &convert).0, Some(0));
    let (_, info, _) = run(dir.path(), &["info", "--json", "rec.tickwave"]);
    let info: serde_json::Value = serde_json::from_str(&info).unwrap();
    let id = info["header"]["content_id"].as_str().unwrap();
    for (file, note) in [("rec.annotations.toml", "beside"), ("other.toml", "other")] {
        let text = format!(
            "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\n\
             [[annotation]]\nid = \"{note}\"\nstart = 1000\nlabel = \"{note}\"\n"
        );
        fs::write(dir.path().join(file), text).unwrap();
    }
    dir
}

#[test]
fn the_sidecar_beside_the_recording_is_taken_unless_another_is_named() {
    let dir = recording();
    let dir = dir.path();
    let id = |args: &[&str]| {
        let (status, out, err) = run(dir, &[&["annotations", "check", "--json"], args].concat());
        assert_eq!(status, Some(0), "{args:?}: {err}");
        let list: serde_json::Value = serde_json::from_str(&out).unwrap();
        list[0]["id"].as_str().unwrap().to_owned()
    };
    assert_eq!(id(&["rec.tickwave"]), "beside");
    assert_eq!(id(&["rec.tickwave", "--sidecar", "other.toml"]), "other");
    for (sidecar, alike) in [
        (&[][..], "rec.annotations.toml"),
        (&["--sidecar", "other.toml"], "other.toml"),
    ] {
        let bundle = [&["bundle", "rec.tickwave", "-o", "b.tickwave"], sidecar].concat();
        assert_eq!(run(dir, &bundle).0, Some(0), "{bundle:?}");
        for named in ["rec.annotations.toml", "other.toml"] {
            let check = ["bundle", "--check", "b.tickwave", "--sidecar", named];
            let status = if named == alike { 0 } else { 3 };
            assert_eq!(run(dir, &check).0, Some(status), "{bundle:?}, {named}");
        }
    }
}

/// With no sidecar beside the recording, or a capture in its place, each says so and writes nothing.
#[test]
fn a_recording_without_a_sidecar_beside_it_is_refused() {
    let dir = recording();
    let dir = dir.path();
    fs::remove_file(dir.join("rec.annotations.toml")).unwrap();
    for (path, why) in [
        (
            "rec.tickwave",
            "rec.tickwave: it has no sidecar beside it, rec.annotations.toml. Name one with \
             --sidecar <FILE>",
        ),
        (
            "rec.vcd",
            "rec.vcd: this is a VCD file, and a sidecar goes with a recording. Convert it first: \
             tickwave convert vcd rec.vcd -o rec-2.tickwave",
        ),
    ] {
        for command in [
            &["bundle", path, "-o", "b.tickwave"][..],
            &["bundle", path, "--check"],
            &["annotations", "check", path],
        ] {
            let (status, _, err) = run(dir, command);
            assert_eq!(status, Some(1), "{command:?}: {err}");
            assert!(err.contains(why), "{command:?}: {err}");
        }
    }
    assert!(!dir.join("b.tickwave").exists());
}

#[test]
fn a_sidecar_named_without_its_option_is_refused_with_the_option_to_type() {
    let dir = recording();
    let dir = dir.path();
    for command in [
        &[
            "bundle",
            "rec.tickwave",
            "my notes.toml",
            "-o",
            "b.tickwave",
        ][..],
        &["bundle", "--check", "rec.tickwave", "my notes.toml"],
        &["annotations", "check", "rec.tickwave", "my notes.toml"],
        &["open", "rec.tickwave", "--annotations", "my notes.toml"],
    ] {
        let (status, _, err) = run(dir, command);
        assert_eq!(status, Some(2), "{command:?}: {err}");
        let quoted = if cfg!(windows) {
            "\"my notes.toml\""
        } else {
            "'my notes.toml'"
        };
        let wants = format!("the sidecar goes after its option: --sidecar {quoted}");
        assert!(err.contains(&wants), "{command:?}: {err}");
    }
    assert!(!dir.join("b.tickwave").exists());
}
