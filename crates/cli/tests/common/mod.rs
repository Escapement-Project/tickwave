//! What the CLI's tests share: running `tickwave`, and running a program the tests write.

#![allow(dead_code)]

use std::process::{Command, Output};
use std::time::Duration;

/// `tickwave` run with `args`: whether it succeeded, and its output and its errors.
pub fn tickwave(args: &[&str]) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_tickwave"))
        .args(args)
        .output()
        .unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// `command`'s output, run again while the system refuses its program as busy ("Text file
/// busy"): a file a test writes and then runs is held open by any child another test's thread
/// forks meanwhile, until that child's exec.
pub fn output(command: &mut Command) -> Output {
    loop {
        match command.output() {
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                std::thread::sleep(Duration::from_millis(20))
            }
            run => return run.unwrap(),
        }
    }
}
