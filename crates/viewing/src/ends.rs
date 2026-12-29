//! The socket's two ends, as this system has them: where viewers listen, one place for each user, the
//! same for every program of theirs; a listener's door, an asker's connection; and why there is none.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

#[cfg_attr(unix, path = "ends/unix.rs")]
#[cfg_attr(windows, path = "ends/windows.rs")]
mod system;

pub(crate) use system::{Connected, Door, Knocker, Stream, doors, may_ask};

/// The most askers answered at once. One more waits its turn.
pub const ASKERS: usize = 4;

/// Where viewers listen, the first choice first.
///
/// On Unix these are folders, found from the user's id and the system's record of their home, not
/// from the environment: a program started with another `TMPDIR` or `HOME`, as an agent's sandbox
/// starts one, must look where the viewers are. On Windows it's the start of a pipe's name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Places(Vec<PathBuf>);

/// What a viewer hears at a door. The doors stand in the same places, each kind by names of its own,
/// so that who looks for one kind finds none of the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Way {
    /// A question of what the viewer shows ([`crate::ask`]).
    Viewing,
    /// A recording to open ([`crate::open`]).
    Open,
}

impl Places {
    /// The places of the user this program runs as.
    pub fn of_user() -> Self {
        Self(system::places())
    }

    /// `folder` alone, for a test: nothing listens or is asked anywhere else. On Windows only its
    /// name counts.
    pub fn only(folder: &Path) -> Self {
        Self(vec![folder.to_owned()])
    }

    /// The places as a line names them.
    pub fn listed(&self) -> String {
        let places: Vec<_> = self.0.iter().map(|p| p.display().to_string()).collect();
        places.join(" and ")
    }
}

/// This program may not look, so it can't say whether a viewer is open.
#[derive(Debug)]
pub struct CantLook {
    /// What was refused.
    pub what: String,
    /// It was refused leave, as a sandbox refuses it, and didn't fail another way.
    pub refused: bool,
}

impl fmt::Display for CantLook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.what)
    }
}

impl std::error::Error for CantLook {}

impl CantLook {
    pub(crate) fn new(doing: &str, error: &io::Error) -> Self {
        Self {
            what: format!("{doing}: {error}"),
            refused: error.kind() == io::ErrorKind::PermissionDenied,
        }
    }
}

/// Why a viewer can't listen.
#[derive(Debug)]
pub struct CantListen(pub(crate) String);

impl fmt::Display for CantListen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CantListen {}
