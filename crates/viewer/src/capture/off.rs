//! What can't be done with a capture as it is, and why: the menus and the panel show each of these
//! off, with its reason.

use super::{Capture, Stage};
use crate::annotation_edit::{Document, Editing, HELD, NOTHING_TO_SAVE};
use crate::capture_list::Shaping;
use crate::source::Source;

pub const UNFINISHED: &str = "The recording isn't finished";
pub const UNFINISHED_SIDECAR: &str =
    "The recording isn't finished: open its annotations once it is.";
pub const UNSAVED: &str = "Save it as a recording first";
pub const CAPTURE_SIDECAR: &str = "A capture takes no sidecar: notes on it go in the editor, and \
                                   Save carries them into the recording.";
/// The page hides its editor's control for one.
pub const MERGE_UNEDITED: &str =
    "A merge being made has no annotations to edit: Save it, then edit the recording Save writes.";
pub const NO_SETUP: &str = "A capture you've just opened takes one, before you save it";
const NOTHING_DIFFERS: &str = "Nothing differs from how it was saved";
const NO_CHANNEL: &str = "Choose a channel to display first";
const SAVING: &str = "It's being saved";
const BY_ADDRESS: &str =
    "A recording opened by its address can't be merged: download it, then open the file";
const UNREAD: &str = "The notes are being read";
const UNREADABLE: &str = "The notes couldn't be read: New… in Annotations says why";

/// What the window offers to do with a capture.
#[derive(Clone, Copy, Debug)]
pub enum Offer {
    /// Add another recording, to merge with this one.
    Add,
    /// Take another recording's setup.
    SetUp,
    /// Read another sidecar over it.
    OpenNotes,
    /// Have annotations of the reader's own.
    Annotate,
    /// Give the form a new note.
    NewNote,
    /// Save the notes elsewhere.
    CopyNotes,
    /// Write it in another format.
    Export,
    Picture,
    /// Put the view and the decoders back as they were saved.
    GoBack,
    /// Copy a reference to it for a page.
    Cite,
    /// Open it in the browser.
    Browse,
}

/// What Save writes.
#[derive(Debug, PartialEq, Eq)]
pub enum Saves {
    /// The notes, where they are kept.
    Notes,
    /// A capture, or a merge, as a recording.
    Capture,
}

impl Stage {
    /// Why `offer` can't be done with a capture at this stage, whatever else stands in its way.
    fn off(&self, offer: Offer) -> Option<&'static str> {
        match self {
            Stage::Recording | Stage::Saved(_) => match offer {
                Offer::SetUp => Some(NO_SETUP),
                _ => None,
            },
            Stage::Followed(_) => match offer {
                Offer::Annotate | Offer::NewNote | Offer::Picture | Offer::Cite => None,
                Offer::SetUp => Some(NO_SETUP),
                Offer::OpenNotes => Some(UNFINISHED_SIDECAR),
                Offer::Add | Offer::CopyNotes | Offer::Export | Offer::GoBack | Offer::Browse => {
                    Some(UNFINISHED)
                }
            },
            Stage::Shaped(_) => match offer {
                Offer::Add | Offer::SetUp | Offer::Annotate | Offer::NewNote | Offer::Picture => {
                    None
                }
                Offer::OpenNotes => Some(CAPTURE_SIDECAR),
                Offer::CopyNotes => Some(HELD),
                Offer::Export | Offer::GoBack | Offer::Cite | Offer::Browse => Some(UNSAVED),
            },
            Stage::Merge { .. } => match offer {
                Offer::Add | Offer::Picture => None,
                Offer::SetUp => Some(NO_SETUP),
                Offer::OpenNotes | Offer::Annotate | Offer::NewNote | Offer::CopyNotes => {
                    Some(MERGE_UNEDITED)
                }
                Offer::Export | Offer::GoBack | Offer::Cite | Offer::Browse => Some(UNSAVED),
            },
        }
    }
}

impl Capture {
    /// Why `offer` can't be done now, where it can't.
    pub fn off(&self, offer: Offer) -> Option<&'static str> {
        let notes = self.annotating.editing.document();
        self.stage.off(offer).or_else(|| match offer {
            Offer::Add if matches!(self.source, Source::Url(_)) => Some(BY_ADDRESS),
            Offer::Add => {
                let saving = self.stage.shaping().is_some_and(Shaping::saving);
                saving.then_some(SAVING)
            }
            Offer::NewNote => notes.and_then(Document::occupied),
            Offer::CopyNotes => match (notes, &self.annotating.editing) {
                (Some(notes), _) => notes.occupied(),
                (None, Editing::Failed(_)) => Some(UNREADABLE),
                (None, _) => Some(UNREAD),
            },
            Offer::Export => self.no_rows().then_some(NO_CHANNEL),
            Offer::Picture => self.nothing_shown().then_some(NO_CHANNEL),
            Offer::GoBack => (self.unchanged() && self.before.is_none()).then_some(NOTHING_DIFFERS),
            Offer::SetUp | Offer::OpenNotes | Offer::Annotate | Offer::Cite | Offer::Browse => None,
        })
    }

    /// Why the form can't have annotation `id`, where it can't: what a recording's writer wrote is
    /// in the document once it's finished.
    pub(super) fn unedited(&self, id: &str) -> Option<&'static str> {
        self.off(Offer::Annotate).or_else(|| {
            self.stage.followed()?;
            let document = self.annotating.editing.document()?;
            (!document.has(id)).then_some(UNFINISHED)
        })
    }

    /// What Save writes now, or why it writes nothing.
    pub fn to_save(&self) -> Result<Saves, &'static str> {
        match (self.stage.shaping(), self.annotating.editing.document()) {
            (Some(shaping), _) if shaping.saving() => Err(SAVING),
            (Some(_), _) => Ok(Saves::Capture),
            (None, _) if self.stage.followed().is_some() && self.editing_changed() => {
                Err(UNFINISHED)
            }
            (None, Some(notes)) => notes.unsaved().map_or(Ok(Saves::Notes), Err),
            (None, None) => Err(NOTHING_TO_SAVE),
        }
    }
}
