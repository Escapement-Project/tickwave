//! The recordings that a window has in its tabs, kept for the next start to open again. One window
//! keeps them at a time, for as long as it's open.

use std::fs::File;
use std::path::{Path, PathBuf};

use escapement_tickwave_desktop as desktop;
use serde::{Deserialize, Serialize};

/// Beside the settings.
pub const TABS: &str = "tickwave-viewer-tabs.json";

/// The tabs that can be opened again, in the row's order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Row {
    pub tabs: Vec<Kept>,
    /// The place of the one in front.
    pub front: usize,
}

/// What opens in a tab again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    /// A path, a folder's or a zip's among them, or an address, as the list of recent ones has it.
    pub at: String,
    /// Its sidecar's path or address, where that isn't the one beside it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidecar: Option<String>,
}

/// The file, and this window's hold on it.
#[derive(Default)]
pub struct Reopened {
    /// Without one, nothing is kept.
    file: Option<PathBuf>,
    /// Locked for as long as this window keeps its tabs there. The system lets go of it however the
    /// program ends.
    held: Option<File>,
    had: Row,
}

impl Reopened {
    /// Takes hold of `file`, where no other window has. What it has is then a window's that has gone.
    pub fn new(file: Option<PathBuf>) -> Self {
        let mut reopened = Self {
            file,
            ..Self::default()
        };
        reopened.hold();
        reopened
    }

    fn hold(&mut self) {
        self.held = self.file.as_deref().and_then(hold);
    }

    /// The tabs of the last window that had hold of the file, where this one has now.
    pub fn row(&self) -> Row {
        let file = self.file.as_deref().filter(|_| self.held.is_some());
        file.and_then(|file| desktop::kept(file).ok())
            .unwrap_or_default()
    }

    /// Keeps `row`, where it has changed and this window has hold of the file.
    pub fn keep(&mut self, row: Row) {
        if self.had == row || self.held.is_none() {
            return;
        }
        if let Some(file) = &self.file {
            // Where it can't be written, the next start opens empty.
            let _ = desktop::keep(file, &row);
        }
        self.had = row;
    }

    /// Keeps `row` as the window closes, where the one that had hold of the file has gone since. An
    /// empty window leaves what that one had.
    pub fn close(&mut self, row: Row) {
        if self.held.is_none() {
            self.hold();
        }
        self.keep(row);
    }
}

/// A lock on a file of its own beside `file`: the one that `desktop::keep` takes is held for a write.
fn hold(file: &Path) -> Option<File> {
    std::fs::create_dir_all(file.parent()?).ok()?;
    let held = File::create(file.with_extension("held")).ok()?;
    held.try_lock().ok()?;
    Some(held)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(names: &[&str], front: usize) -> Row {
        let kept = |name: &&str| Kept {
            at: (*name).into(),
            sidecar: None,
        };
        Row {
            tabs: names.iter().map(kept).collect(),
            front,
        }
    }

    /// One window has hold of the file at a time, and its tabs are there however it ends. One that
    /// closes after it leaves its own, if it has any.
    #[test]
    fn the_last_window_to_close_is_the_one_kept() {
        let dir = tempfile::tempdir().unwrap();
        let window = || Reopened::new(Some(dir.path().join("a").join(TABS)));
        let mut first = window();
        assert_eq!(first.row(), Row::default());
        first.keep(row(&["a", "b"], 1));

        let mut second = window();
        assert_eq!(second.row(), Row::default(), "the first has them open");
        second.keep(row(&["c"], 0));
        second.close(row(&["c"], 0));
        let mut third = window();
        drop(first);
        third.close(Row::default());
        drop(third);
        let mut fourth = window();
        assert_eq!(fourth.row(), row(&["a", "b"], 1));
        let mut fifth = window();
        fourth.keep(Row::default());
        fourth.close(Row::default());
        drop(fourth);
        fifth.close(row(&["d"], 0));
        drop(fifth);
        assert_eq!(window().row(), row(&["d"], 0));
    }

    /// A file that isn't its own, or none, opens nothing.
    #[test]
    fn a_file_that_doesnt_read_opens_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(TABS);
        std::fs::write(&file, "[1, 2").unwrap();
        assert_eq!(Reopened::new(Some(file)).row(), Row::default());
        let mut none = Reopened::new(None);
        none.keep(row(&["a"], 0));
        assert_eq!(none.row(), Row::default());
    }
}
