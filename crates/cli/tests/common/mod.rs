//! What the CLI's tests of `tickwave open` share.

use std::process::{Command, Output};
use std::time::Duration;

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
