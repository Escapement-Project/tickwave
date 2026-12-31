//! What the reader has the window do: by its buttons, a key, or files dropped on it.

use std::path::PathBuf;

use crate::annotation_edit::Elsewhere;
use crate::convert::Adding;
use crate::help::Page;
use crate::tabs::Do;

pub enum Command {
    Open(Next),
    /// To type an address: in the tab where that has nothing open, else in Open an address…'s form.
    Address,
    /// Take names and decoders from a recording….
    Setup,
    /// The notes, or the capture shaped, whichever Save writes now; or the notes, `Elsewhere`.
    Save(Option<Elsewhere>),
    /// Cancel, while a Save runs.
    CancelSave,
    /// Discard the changes.
    Discard,
    /// Stop, while an address opens, or Cancel, while a capture converts.
    Stop,
    /// Back, under what didn't open or a list: to the list, or to the recording open before it.
    Back,
    /// Back to the list, that the recording shown was chosen from.
    List,
    /// Stop repair, while a copy is written.
    StopRepair,
    /// The merge shown to be made again, as the clocks of its recordings are held, or the capture, in the
    /// units typed.
    MakeAgain,
    /// Add, on the form for a channel worked out from a capture's.
    Derive(Adding),
    /// Clear the list, of the recordings opened last.
    Forget,
    /// What the row of tabs, or a key, does with them.
    Tab(Do),
    NewWindow,
    /// The page of Help's window to open, or to shut.
    Help(Page),
    /// The settings to drop down, or to put away.
    Settings,
}

/// What to show in the shown one's place, which asks first where that would lose changes.
pub enum Next {
    Pick,
    Folder,
    Annotations,
    /// The files dropped, a dropped folder's own files in its place, with its name.
    Dropped(Vec<PathBuf>, Option<String>),
    /// The list's recording at this place.
    Member(usize),
    /// One of the recent ones.
    Recent(String),
    /// One of those that come with the program, by its place.
    Example(usize),
    /// The capture the recording shown was saved from, back in its place (Shape again).
    ShapeAgain,
    /// Repair a copy, of the file the last open found cut off, which then opens.
    Repair,
    /// Files to add to merge with the recording shown, or a folder's where `folder`.
    Add {
        folder: bool,
    },
    /// The merge shown without this recording of it, by its place there.
    Remove(usize),
    /// A recording by its address, with its sidecar's: an address or a path.
    Address {
        recording: String,
        sidecar: Option<String>,
    },
}
