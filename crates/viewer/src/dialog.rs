//! The desktop's file dialogs, and what each one's answer is for.

use std::path::PathBuf;

use escapement_tickwave_desktop::{Pending, Stopped};

use crate::picture::Taken;
use crate::source::Source;

/// The names Open… and Add… offer: a recording, its sidecar's files, a capture's, and a zip of
/// them.
pub const OPENS: [&str; 10] = [
    "tickwave", "toml", "jsonl", "zip", "sr", "vcd", "csv", "bin", "sal", "dsl",
];

/// A file dialog that is open.
pub struct Dialog {
    pub wants: Wants,
    pub picked: Picked,
}

/// What a file dialog asks for.
pub enum Wants {
    /// Files to open, as many as the reader picks, or where `add`, to merge with the recording
    /// shown.
    Files { add: bool },
    /// A folder whose own files to open, or to add.
    Folder { add: bool },
    /// Annotations for this capture.
    Annotations(Source),
    /// Where to write an export.
    Export(Contents),
    /// Where to write a repaired copy of the recording here.
    Repair(PathBuf),
    /// Where the export's form writes.
    ExportForm,
    /// Where Save writes the shaped capture.
    Save,
    /// A recording whose setup the capture shaped takes.
    Setup,
    /// A WASM module of decoders to load.
    Module,
}

/// What an export writes.
pub enum Contents {
    /// Decoded rows or lines.
    Text(String),
    /// The plot, in the kind of file that the name chosen says.
    Picture(Box<Taken>),
}

/// The answer to come: none where the reader cancels.
pub enum Picked {
    One(Pending<Option<PathBuf>>),
    Several(Pending<Option<Vec<PathBuf>>>),
}

impl Picked {
    pub fn poll(&self) -> Option<Result<Option<Vec<PathBuf>>, Stopped>> {
        match self {
            Self::One(picked) => {
                (picked.poll()).map(|answer| answer.map(|one| one.map(|p| vec![p])))
            }
            Self::Several(picked) => picked.poll(),
        }
    }
}
