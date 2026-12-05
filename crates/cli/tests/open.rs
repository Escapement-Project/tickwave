use std::process::Command;

#[test]
fn native_rejects_browser_options() {
    for (flag, value) in [
        ("--annotations", Some("notes.toml")),
        ("--port", Some("0")),
        ("--no-browser", None),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_tickwave"))
            .args(["open", "--native", "capture.tickwave", flag])
            .args(value)
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{stderr}");
        assert!(stderr.contains("cannot be used with"), "{stderr}");
        assert!(
            stderr.contains(flag) && stderr.contains("--native"),
            "{stderr}"
        );
    }
}

#[cfg(unix)]
#[test]
fn native_looks_beside_cli_then_on_path_and_forwards_the_os_path() {
    use std::ffi::OsStr;
    use std::fs;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, Instant};

    let dir = tempfile::tempdir().unwrap();
    let cli = dir.path().join("tickwave");
    let bin = dir.path().join("bin");
    fs::copy(env!("CARGO_BIN_EXE_tickwave"), &cli).unwrap();
    fs::create_dir(&bin).unwrap();

    let recording = OsStr::from_bytes(b"-capture \xce\xa9 \xff.tickwave");
    let run = || {
        Command::new(&cli)
            .args(["open", "--native", "--"])
            .arg(recording)
            .current_dir(dir.path())
            .env("PATH", &bin)
            .output()
            .unwrap()
    };
    let missing = run();
    assert_eq!(missing.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&missing.stderr);
    assert!(
        stderr.contains("was not found beside tickwave or on PATH"),
        "{stderr}"
    );
    assert!(
        stderr.contains("cargo build --locked --release"),
        "{stderr}"
    );

    let beside = dir.path().join("tickwave-viewer");
    for (program, marker) in [
        (bin.join("tickwave-viewer"), "from-path"),
        (beside, "beside-cli"),
    ] {
        let args_file = dir.path().join(marker);
        fs::write(
            &program,
            format!(
                "#!/bin/sh\n[ \"$#\" = 2 ] && [ \"$1\" = -- ] && printf '%s' \"$2\" > {marker}\n"
            ),
        )
        .unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();

        let output = run();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if fs::read(&args_file)
                .as_deref()
                .is_ok_and(|args| args == recording.as_bytes())
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "wrong or missing arguments from {marker}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
