//! What the reader has the window do: by its menus and buttons, a key, or files dropped on it.

use std::path::PathBuf;

pub enum Next {
    Pick,
    Folder,
    Annotations,
    /// The files dropped, a dropped folder's own files in its place, with its name.
    Dropped(Vec<PathBuf>, Option<String>),
    /// The pick list's recording at this place.
    Member(usize),
    /// One of the recent ones.
    Recent(String),
    /// The capture the recording shown was saved from, back in its place (Shape again).
    ShapeAgain,
    /// Repair a copy… of the file the last open found cut off, which then opens.
    Repair,
    /// Files to add to merge with the recording shown, or a folder's where `folder`.
    Add {
        folder: bool,
    },
    /// A recording by its address, with its sidecar's: an address or a path.
    Address {
        recording: String,
        sidecar: Option<String>,
    },
}
