use std::process::Command;

mod common;

#[test]
fn native_rejects_browser_options() {
    for (flag, value) in [
        ("--port", Some("0")),
        ("--no-browser", None),
        ("--browser", None),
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
    fs::write(dir.path().join(recording), "").unwrap();
    let run = || {
        common::output(
            Command::new(&cli)
                .args(["open", "--native", "--"])
                .arg(recording)
                .current_dir(dir.path())
                .env("PATH", &bin),
        )
    };
    let missing = run();
    assert_eq!(missing.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&missing.stderr);
    assert!(
        stderr.contains("was not found beside tickwave or on PATH"),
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

/// Said neither way, it's the app that opens where it's installed and has a screen, and the page
/// where it isn't, has none, or is asked for: that says the file is no recording, or that the program is
/// built without it.
#[cfg(target_os = "linux")]
#[test]
fn the_app_opens_where_there_is_one_to_see() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let cli = dir.path().join("tickwave");
    fs::copy(env!("CARGO_BIN_EXE_tickwave"), &cli).unwrap();
    fs::write(dir.path().join("a.tickwave"), "").unwrap();
    let run = |args: &[&str], env: &[(&str, &str)]| {
        let mut command = Command::new(&cli);
        command.arg("open").args(args).current_dir(dir.path());
        for name in ["DISPLAY", "WAYLAND_DISPLAY", "SSH_CONNECTION"] {
            command.env_remove(name);
        }
        let out = common::output(command.env("PATH", "").envs(env.iter().copied()));
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        (out.status.code(), said)
    };
    let page = |(code, said): (Option<i32>, String)| {
        assert_eq!(code, Some(1), "{said}");
        assert!(
            said.contains("this is no recording") || said.contains("without the browser viewer"),
            "{said}"
        );
    };
    let screen = [("WAYLAND_DISPLAY", "wayland-0")];
    page(run(&["a.tickwave"], &screen));

    let app = dir.path().join("tickwave-viewer");
    fs::write(&app, "#!/bin/sh\n").unwrap();
    fs::set_permissions(&app, fs::Permissions::from_mode(0o755)).unwrap();
    for screen in [("WAYLAND_DISPLAY", "wayland-0"), ("DISPLAY", ":0")] {
        assert_eq!(run(&["a.tickwave"], &[screen]), (Some(0), String::new()));
    }
    let far = "https://e.org/r.tickwave";
    assert_eq!(run(&[far], &screen), (Some(0), String::new()));
    // What it isn't there to open is said here, and not in a window of its own.
    let (code, said) = run(&["gone.tickwave"], &screen);
    assert!(
        code == Some(1) && said.contains("reading gone.tickwave"),
        "{said}"
    );

    page(run(&["a.tickwave"], &[]));
    page(run(&["a.tickwave"], &[("DISPLAY", "")]));
    page(run(
        &["a.tickwave"],
        &[screen[0], ("SSH_CONNECTION", "10.0.0.2 1 10.0.0.1 22")],
    ));
    for asked in [&["--browser"][..], &["--no-browser"], &["--port", "0"]] {
        page(run(&[asked, &["a.tickwave"]].concat(), &screen));
    }
    assert_eq!(
        run(&["--native", "a.tickwave"], &[]),
        (Some(0), String::new())
    );
    assert_eq!(
        run(&["--new-window", "a.tickwave"], &[]),
        (Some(0), String::new())
    );
    let (code, said) = run(&[far], &[]);
    assert!(
        code == Some(1) && said.contains("on the Open page"),
        "{said}"
    );
}
