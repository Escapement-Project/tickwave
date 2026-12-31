//! What is on the screen, in the reader's browser: a recording read by its address on tickwave's
//! Open page, by its link ([`page`]), and a file by the `tickwave open` command, which serves it
//! until it is stopped.
//!
//! [`page`]: escapement_tickwave_viewing::page

use std::ffi::{OsStr, OsString};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};

use eframe::egui::Context;
use escapement_tickwave_desktop::Pending;
use escapement_tickwave_viewing::page::At;

/// The most kept of what the command says, in bytes: its end, which says why it stopped.
const SAID: usize = 4 << 10;

/// How what is shown opens in the browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Way {
    /// By its address, on the Open page.
    Link(String),
    Command(Serve),
}

/// The `tickwave` command there is: beside this program, or else on PATH, as `tickwave open` looks
/// for this one.
pub fn command() -> Option<PathBuf> {
    #[cfg(test)]
    return crate::testing::COMMAND.with_borrow(Clone::clone);
    #[cfg(not(test))]
    escapement_tickwave_viewing::app::program(
        "tickwave",
        std::env::current_exe().ok().as_deref(),
        std::env::var_os("PATH").as_deref(),
    )
}

fn option(name: &str, value: &OsStr) -> OsString {
    let mut arg = OsString::from(name);
    arg.push(value);
    arg
}

/// A `tickwave open` to start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Serve {
    pub command: PathBuf,
    pub args: Vec<OsString>,
}

impl Serve {
    /// `command` serving `recording` with the sidecar at `sidecar`, open at `at`.
    pub fn new(command: PathBuf, recording: &Path, sidecar: Option<&Path>, at: &At) -> Self {
        // Each value in its option's own argument, and the recording after `--`: any of them can
        // start with `-`.
        let window = format!("{}..{}", at.window.start, at.window.end);
        let args = [
            Some("open".into()),
            // The command would start this app otherwise.
            Some("--browser".into()),
            sidecar.map(|s| option("--sidecar=", s.as_os_str())),
            (at.cited.as_ref()).map(|cited| option("--at=", cited.as_ref())),
            Some(option("--window=", window.as_ref())),
        ];
        let cursors = at.cursors.iter().flatten();
        let cursors = cursors.map(|tick| option("--cursor=", tick.to_string().as_ref()));
        let args = args.into_iter().flatten().chain(cursors);
        Self {
            command,
            args: args.chain(["--".into(), recording.into()]).collect(),
        }
    }

    /// With the decoders of `modules`, whose files are still there.
    pub fn loading<'a>(mut self, modules: impl Iterator<Item = &'a Path>) -> Self {
        let there = modules.filter(|module| module.is_file());
        let options = there.map(|module| option("--module=", module.as_os_str()));
        self.args.splice(1..1, options);
        self
    }

    pub fn start(self, ctx: &Context) -> io::Result<Served> {
        let mut command = Command::new(&self.command);
        (command.args(&self.args))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            /// This program has no console, so the command would open one.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut served = Served {
            child: command.spawn()?,
            said: None,
        };
        // Read all along, or the command would wait on a full pipe.
        if let Some(mut stderr) = served.child.stderr.take() {
            let said = Pending::spawn(ctx, "tickwave open", move || tail(&mut stderr))?;
            served.said = Some(said);
        }
        Ok(served)
    }
}

/// A `tickwave open` this window started. It goes with the window, and the page it serves with it.
pub struct Served {
    child: Child,
    said: Option<Pending<String>>,
}

impl Served {
    /// How it ended, once it has: why it failed, or without a word where somebody stopped it.
    pub fn ended(&mut self) -> Option<Option<String>> {
        let said = self.said.as_ref()?.poll()?.unwrap_or_default();
        let failed = (self.child.wait().ok())
            .and_then(|status: ExitStatus| status.code())
            .is_some_and(|code| code != 0);
        Some(failed.then(|| reason(&said)))
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        let _ = self.child.kill();
        // Unix keeps a process that ended until its parent asks.
        let _ = self.child.wait();
    }
}

/// Why the command failed, of all it `said`: its error and what caused it, on one line, without
/// what it logged before.
fn reason(said: &str) -> String {
    let at = (said.match_indices("rror: "))
        .find(|(i, _)| matches!(said[..*i].rsplit('\n').next(), Some("E" | "e")));
    let error = at.map_or(said, |(i, found)| &said[i + found.len()..]);
    let mut parts = error.trim().split("\n\n");
    let first = parts.next().unwrap_or_default();
    let causes = parts.find_map(|part| part.strip_prefix("Caused by:"));
    let lines = first.lines().chain(causes.unwrap_or_default().lines());
    let lines: Vec<_> = lines.map(str::trim).filter(|l| !l.is_empty()).collect();
    lines.join(": ")
}

/// The last of what `from` says until it ends.
fn tail(from: &mut impl Read) -> String {
    let (mut said, mut read) = (Vec::new(), [0; 1 << 10]);
    loop {
        match from.read(&mut read) {
            Ok(n @ 1..) => {
                said.extend_from_slice(&read[..n]);
                said.drain(..said.len().saturating_sub(SAID));
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            _ => break,
        }
    }
    String::from_utf8_lossy(&said).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_is_said_on_a_line_without_the_log() {
        let said = "INFO an error: of no account\nError: reading r.tickwave\n\nCaused by:\n    \
                    No such file or directory (os error 2)\n";
        let expect = "reading r.tickwave: No such file or directory (os error 2)";
        assert_eq!(reason(said), expect);
        let said =
            "error: unexpected argument '--at' found\n\n  tip: to pass it\n\nUsage: tickwave";
        assert_eq!(reason(said), "unexpected argument '--at' found");
        assert_eq!(reason("Killed\n"), "Killed");
    }
}
