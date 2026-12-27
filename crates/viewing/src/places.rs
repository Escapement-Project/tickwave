//! Where viewers listen: one place for each user, the same for every program of theirs.

use std::path::{Path, PathBuf};

/// Where viewers listen, the first choice first.
///
/// On Unix these are folders, found from the user's id and the system's record of their home, not
/// from the environment: a program started with another `TMPDIR` or `HOME`, as an agent's sandbox
/// starts one, must look where the viewers are. On Windows it's the start of a pipe's name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Places(pub(crate) Vec<PathBuf>);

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
        Self(crate::ends::places())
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
