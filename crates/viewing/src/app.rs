//! The app, tickwave-viewer, started with a recording: beside this program, or else on PATH.

use std::ffi::{OsStr, OsString};
use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;

/// The app's program, without its extension.
pub const NAME: &str = "tickwave-viewer";

/// Where a recording opens. What none is given of is as the recording has it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
    /// An annotation's id, or a decoded citation.
    pub at: Option<String>,
    /// `START..END`, both in ticks or both with a unit.
    pub window: Option<String>,
    /// Cursors A and B, or A alone, each in ticks or with a unit.
    pub cursors: Vec<String>,
    /// A persistence view, by its table's id.
    pub persistence: Option<String>,
    /// WASM modules of decoders to load with it.
    pub modules: Vec<PathBuf>,
}

/// The app's program, where there is one: beside this program, or else on PATH. It looks through
/// PATH each time.
pub fn find() -> Option<PathBuf> {
    program(
        NAME,
        std::env::current_exe().ok().as_deref(),
        std::env::var_os("PATH").as_deref(),
    )
}

/// The program `name`, beside the program `this`, or else in a folder of `path`.
pub fn program(name: &str, this: Option<&Path>, path: Option<&OsStr>) -> Option<PathBuf> {
    let beside = this.and_then(Path::parent).map(Path::to_path_buf);
    let on_path = path.into_iter().flat_map(std::env::split_paths);
    (beside.into_iter().chain(on_path))
        .map(|folder| folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
        .find(|program| program.is_file())
}

/// Starts `app` with `recording`, a file or an address, at `place`, and leaves it running. It goes
/// on to a window that is open already, unless a `new_window` is asked for.
pub fn start(
    app: &Path,
    recording: &OsStr,
    sidecar: Option<&OsStr>,
    place: &Place,
    new_window: bool,
) -> io::Result<()> {
    let mut command = Command::new(app);
    command
        .args(args(recording, sidecar, place, new_window))
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    // A window holding a redirected pipe open would keep a caller waiting after this program ends.
    if !io::stderr().is_terminal() {
        command.stderr(Stdio::null());
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Ctrl-C at the terminal this program was started from isn't for the app.
        command.process_group(0);
    }
    let mut app = command.spawn()?;
    // Unix keeps a process that ended until its parent asks.
    thread::Builder::new()
        .name("tickwave app".into())
        .spawn(move || app.wait())
        .map(drop)
}

/// The app's arguments: the options, then `--` and the recording, so that one named like an option
/// stays a recording.
fn args(
    recording: &OsStr,
    sidecar: Option<&OsStr>,
    place: &Place,
    new_window: bool,
) -> Vec<OsString> {
    // Each value in its option's own argument: one that starts with `-`, as `-5us..5us` does, would
    // read as an option.
    let option = |name: &str, value: &OsStr| {
        let mut arg = OsString::from(name);
        arg.push(value);
        arg
    };
    let given = |name, value: &Option<String>| value.as_ref().map(|v| option(name, v.as_ref()));
    let ends = [Some("--".into()), Some(recording.to_owned())];
    [
        new_window.then(|| "--new-window".into()),
        sidecar.map(|s| option("--sidecar=", s)),
        given("--persistence=", &place.persistence),
        given("--at=", &place.at),
        given("--window=", &place.window),
    ]
    .into_iter()
    .chain((place.cursors.iter()).map(|c| Some(option("--cursor=", c.as_ref()))))
    .chain((place.modules.iter()).map(|m| Some(option("--module=", m.as_ref()))))
    .chain(ends)
    .flatten()
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_is_given_every_option() {
        let os = |s: &str| OsString::from(s);
        assert_eq!(
            args(OsStr::new("rec.tickwave"), None, &Place::default(), false),
            [os("--"), os("rec.tickwave")]
        );
        let place = Place {
            at: Some("first-wait".into()),
            window: Some("-5us..5us".into()),
            cursors: vec!["-1us".into(), "2us".into()],
            persistence: Some("rails".into()),
            modules: vec!["one.wasm".into(), "-two.wasm".into()],
        };
        let recording = OsStr::new("https://e.org/r.tickwave");
        let sidecar = OsStr::new("https://e.org/r.annotations.toml");
        assert_eq!(
            args(recording, Some(sidecar), &place, true),
            [
                os("--new-window"),
                os("--sidecar=https://e.org/r.annotations.toml"),
                os("--persistence=rails"),
                os("--at=first-wait"),
                os("--window=-5us..5us"),
                os("--cursor=-1us"),
                os("--cursor=2us"),
                os("--module=one.wasm"),
                os("--module=-two.wasm"),
                os("--"),
                os("https://e.org/r.tickwave"),
            ]
        );
    }

    #[test]
    fn a_program_beside_this_one_comes_before_one_on_path() {
        let dir = tempfile::tempdir().unwrap();
        let name = format!("{NAME}{}", std::env::consts::EXE_SUFFIX);
        let folder = |name: &str| {
            let folder = dir.path().join(name);
            std::fs::create_dir(&folder).unwrap();
            folder
        };
        let (beside, empty, on_path) = (folder("beside"), folder("empty"), folder("path"));
        // A folder of the program's name isn't the program.
        std::fs::create_dir(empty.join(&name)).unwrap();
        let path = std::env::join_paths([&empty, &on_path]).unwrap();
        let this = beside.join("tickwave");
        let looked = || program(NAME, Some(&this), Some(&path));
        assert_eq!(looked(), None);
        std::fs::write(on_path.join(&name), "").unwrap();
        assert_eq!(looked(), Some(on_path.join(&name)));
        std::fs::write(beside.join(&name), "").unwrap();
        assert_eq!(looked(), Some(beside.join(&name)));
    }
}
