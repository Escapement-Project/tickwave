//! `tickwave open`'s pass-throughs, in a process of their own: their tests write and run
//! executables, which a fork in another test's thread could otherwise hold open.

use std::process::Command;

mod common;

/// `--native` hands tickwave-viewer `--new-window`, `--sidecar`, `--persistence`, `--at` and
/// `--window`, then `--` and the recording, an address as it is.
#[cfg(unix)]
#[test]
fn native_passes_the_sidecar_place_and_window_on() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, Instant};

    let dir = tempfile::tempdir().unwrap();
    let cli = dir.path().join("tickwave");
    fs::copy(env!("CARGO_BIN_EXE_tickwave"), &cli).unwrap();
    let viewer = dir.path().join("tickwave-viewer");
    // Shell builtins alone, since PATH is empty; `done` says the arguments are all written.
    fs::write(
        &viewer,
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > args\n: > done\n",
    )
    .unwrap();
    fs::set_permissions(&viewer, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(dir.path().join("capture.tickwave"), "").unwrap();
    for (given, passed) in [
        (
            vec![
                "--at",
                "swd/read/377094557",
                "--window",
                "377ms..378 ms",
                "capture.tickwave",
            ],
            vec![
                "--at=swd/read/377094557",
                "--window=377ms..378 ms",
                "--",
                "capture.tickwave",
            ],
        ),
        (
            vec![
                "https://e.org/r.tickwave",
                "--sidecar",
                "https://e.org/r.annotations.toml",
            ],
            vec![
                "--sidecar=https://e.org/r.annotations.toml",
                "--",
                "https://e.org/r.tickwave",
            ],
        ),
        (
            vec!["capture.tickwave", "--persistence", "rails"],
            vec!["--persistence=rails", "--", "capture.tickwave"],
        ),
        (
            vec!["capture.tickwave", "--window=-5us..5us"],
            vec!["--window=-5us..5us", "--", "capture.tickwave"],
        ),
        (
            vec!["capture.tickwave", "--new-window"],
            vec!["--new-window", "--", "capture.tickwave"],
        ),
    ] {
        let _ = fs::remove_file(dir.path().join("done"));
        let output = common::output(
            Command::new(&cli)
                .args(["open", "--native"])
                .args(&given)
                .current_dir(dir.path())
                .env("PATH", ""),
        );
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        let args = loop {
            if dir.path().join("done").exists() {
                break fs::read_to_string(dir.path().join("args")).unwrap();
            }
            assert!(Instant::now() < deadline, "{given:?}: no arguments");
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(args.lines().collect::<Vec<_>>(), passed, "{given:?}");
    }
}

/// The browser mode serves files from this computer: an address is refused, saying where it
/// opens. A window that doesn't read is refused before anything starts.
#[test]
fn the_browser_mode_refuses_an_address_and_a_window_that_doesnt_read() {
    let output = Command::new(env!("CARGO_BIN_EXE_tickwave"))
        .args(["open", "https://e.org/r.tickwave", "--no-browser"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains("open https://e.org/r.tickwave on the Open page, or with --native"),
        "{stderr}"
    );
    for window in ["377ms", "a..b", "1ms..", "..2ms"] {
        let output = Command::new(env!("CARGO_BIN_EXE_tickwave"))
            .args(["open", "--native", "capture.tickwave", "--window", window])
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{window}: {stderr}");
        assert!(stderr.contains("expected START..END"), "{window}: {stderr}");
    }
}
