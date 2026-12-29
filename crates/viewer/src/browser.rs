//! What is on the screen, in the reader's browser: a recording read by its address on tickwave's
//! Open page, by the link that page's Share makes (web/src/link.ts, held to testdata/view/link.json
//! too), and a file by the `tickwave open` command, which serves it until it is stopped.

use std::ffi::{OsStr, OsString};
use std::io::{self, Read};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};

use eframe::egui::Context;
use escapement_tickwave_desktop::Pending;

pub const OPEN_PAGE: &str = "https://escapement-project.github.io/tickwave/open.html";
/// The most kept of what the command says, in bytes: its end, which says why it stopped.
const SAID: usize = 4 << 10;

/// How what is shown opens in the browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Way {
    /// By its address, on the Open page.
    Link(String),
    Command(Serve),
}

/// Where the page opens a recording: over `window`, at the decoded item `cited`, with A and B at
/// `cursors`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct At {
    pub window: Range<i64>,
    pub cited: Option<String>,
    pub cursors: [Option<i64>; 2],
}

/// The Open page with the recording at the address `src`, and its sidecar's `annotations`.
pub fn link(src: &str, annotations: Option<&str>, at: &At) -> String {
    let window = format!("{} {}", at.window.start, at.window.end);
    let cursors = at.cursors.iter().flatten().map(i64::to_string);
    let cursors = cursors.collect::<Vec<_>>().join(" ");
    let named = [
        ("src", Some(src)),
        ("annotations", annotations),
        ("annotation", at.cited.as_deref()),
        ("window", Some(&window)),
        ("cursors", Some(&*cursors).filter(|c| !c.is_empty())),
    ];
    let start = format!("{OPEN_PAGE}?");
    let length = start.len();
    form_urlencoded::Serializer::for_suffix(start, length)
        .extend_pairs(
            named
                .iter()
                .filter_map(|(name, value)| Some((name, (*value)?))),
        )
        .finish()
}

/// The `tickwave` command there is: beside this program, or else on PATH, as `tickwave open` looks
/// for this one.
pub fn command() -> Option<PathBuf> {
    #[cfg(test)]
    return crate::testing::COMMAND.with_borrow(Clone::clone);
    #[cfg(not(test))]
    found(
        std::env::current_exe().ok().as_deref(),
        std::env::var_os("PATH").as_deref(),
    )
}

fn found(app: Option<&Path>, path: Option<&OsStr>) -> Option<PathBuf> {
    let beside = app.and_then(Path::parent).map(Path::to_path_buf);
    let on_path = path.into_iter().flat_map(std::env::split_paths);
    (beside.into_iter().chain(on_path))
        .map(|folder| folder.join(format!("tickwave{}", std::env::consts::EXE_SUFFIX)))
        .find(|command| command.is_file())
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
        let option = |name: &str, value: &OsStr| {
            let mut arg = OsString::from(name);
            arg.push(value);
            arg
        };
        let window = format!("{}..{}", at.window.start, at.window.end);
        let args = [
            Some("open".into()),
            // The command would start this app otherwise.
            Some("--browser".into()),
            sidecar.map(|s| option("--sidecar=", s.as_os_str())),
            (at.cited.as_ref()).map(|cited| option("--at=", cited.as_ref())),
            Some(option("--window=", window.as_ref())),
            Some("--".into()),
            Some(recording.into()),
        ];
        Self {
            command,
            args: args.into_iter().flatten().collect(),
        }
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
    use serde_json::Value;

    use super::*;

    /// Every row of testdata/view/link.json, which the Open page's Share is held to as well.
    #[test]
    fn the_link_is_the_open_pages() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/view/link.json");
        let table: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let mut checked = 0;
        for group in table["tests"].as_array().unwrap() {
            for (i, row) in group["rows"].as_array().unwrap().iter().enumerate() {
                assert_eq!(row["fn"], "link", "[{i}]");
                let a = &row["args"];
                let end = |k: usize| a["window"][k].as_i64().unwrap();
                let at = At {
                    window: end(0)..end(1),
                    cited: a["annotation"].as_str().map(str::to_owned),
                    cursors: std::array::from_fn(|i| a["cursors"][i].as_i64()),
                };
                let link = link(a["src"].as_str().unwrap(), a["annotations"].as_str(), &at);
                let expect = row["expect"].as_str().unwrap();
                assert_eq!(link.strip_prefix(OPEN_PAGE), Some(expect), "[{i}]");
                checked += 1;
            }
        }
        assert!(checked >= 7, "{checked} rows");
    }

    #[test]
    fn the_command_beside_the_app_comes_before_one_on_path() {
        let dir = tempfile::tempdir().unwrap();
        let name = format!("tickwave{}", std::env::consts::EXE_SUFFIX);
        let folder = |name: &str| {
            let folder = dir.path().join(name);
            std::fs::create_dir(&folder).unwrap();
            folder
        };
        let (beside, empty, on_path) = (folder("beside"), folder("empty"), folder("path"));
        // A folder of the command's name isn't the command.
        std::fs::create_dir(empty.join(&name)).unwrap();
        let path = std::env::join_paths([&empty, &on_path]).unwrap();
        let app = beside.join("tickwave-viewer");
        let looked = || found(Some(&app), Some(&path));
        assert_eq!(looked(), None);
        std::fs::write(on_path.join(&name), "").unwrap();
        assert_eq!(looked(), Some(on_path.join(&name)));
        std::fs::write(beside.join(&name), "").unwrap();
        assert_eq!(looked(), Some(beside.join(&name)));
    }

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
