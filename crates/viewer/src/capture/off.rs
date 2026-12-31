//! What can't be done with a capture as it is, and why: the sheet its name drops down and the
//! shelf show each of these off, with its reason.

use escapement_tickwave_words::{Marked, tr_mark};

use super::{Capture, Stage};
use crate::annotation_edit::{Document, Editing, HELD, NOTHING_TO_SAVE};
use crate::source::Source;

pub const UNFINISHED: Marked = tr_mark!("The recording isn't finished");
pub const UNFINISHED_SIDECAR: Marked =
    tr_mark!("The recording isn't finished: open its annotations once it is.");
pub const UNSAVED: Marked = tr_mark!("Save it as a recording first");
pub const CAPTURE_SIDECAR: Marked = tr_mark!(
    "A capture takes no sidecar: notes on it go in the editor, and \
     Save carries them into the recording."
);
/// The page hides its editor's control for one.
pub const MERGE_UNEDITED: Marked = tr_mark!(
    "A merge being made has its notes as they are: Save it, then edit the recording Save writes."
);
pub const NO_SETUP: Marked = tr_mark!("A capture you've just opened takes one, before you save it");
const NOTHING_DIFFERS: Marked = tr_mark!("Nothing differs from how it was saved");
const TRIM_FIRST: Marked = tr_mark!("Before you save it, the scissors beside A and B do this");
const SET_A_AND_B: Marked = tr_mark!("Set A and B first: drag along the time axis");
const FROM_ITS_FILE: Marked =
    tr_mark!("A stretch is saved from a recording's file: download this one, then open it");
const NO_CHANNEL: Marked = tr_mark!("Choose a channel to display first");
pub const SAVING: Marked = tr_mark!("It's being saved");
pub const OPENING: Marked = tr_mark!("Something is still opening");
const IN_A_VIEW: Marked = tr_mark!("Go back to the timeline first");
pub const BY_ADDRESS: Marked =
    tr_mark!("A recording opened by its address can't be merged: download it, then open the file");
pub(super) const WRITING: Marked = tr_mark!("Add the note you're writing first, or drop it");
pub const UNREAD: Marked = tr_mark!("The notes are being read");
const UNREADABLE: Marked = tr_mark!("The notes couldn't be read: a new note says why");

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
    /// Write a new note.
    NewNote,
    /// Save the notes elsewhere.
    CopyNotes,
    /// Put what isn't saved back.
    Discard,
    /// Save the stretch from A to B as a recording.
    Trim,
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
    fn off(&self, offer: Offer) -> Option<Marked> {
        match self {
            Stage::Recording | Stage::Saved(_) => match offer {
                Offer::SetUp => Some(NO_SETUP),
                _ => None,
            },
            Stage::Reworked(_) => match offer {
                Offer::SetUp => Some(NO_SETUP),
                Offer::Add | Offer::OpenNotes | Offer::GoBack | Offer::Cite | Offer::Browse => {
                    Some(UNSAVED)
                }
                _ => None,
            },
            Stage::Followed(_) => match offer {
                Offer::Annotate
                | Offer::NewNote
                | Offer::Discard
                | Offer::Picture
                | Offer::Cite => None,
                Offer::SetUp => Some(NO_SETUP),
                Offer::OpenNotes => Some(UNFINISHED_SIDECAR),
                Offer::Add
                | Offer::CopyNotes
                | Offer::Trim
                | Offer::Export
                | Offer::GoBack
                | Offer::Browse => Some(UNFINISHED),
            },
            Stage::Shaped(list) if list.merged().is_some() => match offer {
                Offer::Add | Offer::Picture => None,
                Offer::SetUp => Some(NO_SETUP),
                Offer::OpenNotes
                | Offer::Annotate
                | Offer::NewNote
                | Offer::CopyNotes
                | Offer::Discard => Some(MERGE_UNEDITED),
                Offer::Trim => Some(TRIM_FIRST),
                Offer::Export | Offer::GoBack | Offer::Cite | Offer::Browse => Some(UNSAVED),
            },
            Stage::Shaped(_) => match offer {
                Offer::Add | Offer::SetUp | Offer::Annotate | Offer::NewNote | Offer::Picture => {
                    None
                }
                Offer::OpenNotes => Some(CAPTURE_SIDECAR),
                Offer::CopyNotes | Offer::Discard => Some(HELD),
                Offer::Trim => Some(TRIM_FIRST),
                Offer::Export | Offer::GoBack | Offer::Cite | Offer::Browse => Some(UNSAVED),
            },
        }
    }
}

impl Capture {
    /// Why `offer` can't be done now, where it can't.
    pub fn off(&self, offer: Offer) -> Option<Marked> {
        let notes = self.annotating.editing.document();
        self.stage.off(offer).or_else(|| match offer {
            Offer::Add if matches!(self.source, Source::Url(_)) => Some(BY_ADDRESS),
            Offer::Add => self.saving().then_some(SAVING),
            // What Save writes has the notes there were as it began.
            Offer::NewNote if self.saving() => Some(SAVING),
            Offer::NewNote if self.folding.shown().is_some() => Some(IN_A_VIEW),
            Offer::NewNote => notes.and_then(Document::occupied),
            Offer::Trim if matches!(self.source, Source::Url(_)) => Some(FROM_ITS_FILE),
            Offer::Trim if self.stretch().is_none() => Some(SET_A_AND_B),
            Offer::CopyNotes | Offer::Trim if self.unfinished() => Some(WRITING),
            Offer::CopyNotes | Offer::Trim | Offer::Discard => {
                match (notes, &self.annotating.editing) {
                    (Some(notes), _) => notes.occupied(),
                    (None, Editing::Failed(_)) => Some(UNREADABLE),
                    (None, _) => Some(UNREAD),
                }
            }
            Offer::Export => self.rows.none().then_some(NO_CHANNEL),
            Offer::Picture => self.nothing_shown().then_some(NO_CHANNEL),
            Offer::GoBack => (self.unchanged() && self.before.is_none()).then_some(NOTHING_DIFFERS),
            Offer::SetUp | Offer::OpenNotes | Offer::Annotate | Offer::Cite | Offer::Browse => None,
        })
    }

    /// Why annotation `id` can't be changed or named, where it can't: what a recording's writer wrote is
    /// in the document once it's finished.
    pub(super) fn unedited(&self, id: &str) -> Option<Marked> {
        let off = self.off(Offer::Annotate);
        (off.or(self.saving().then_some(SAVING))).or_else(|| {
            self.stage.followed()?;
            let document = self.annotating.editing.document()?;
            (!document.has(id)).then_some(UNFINISHED)
        })
    }

    /// What Save writes now, or why it writes nothing.
    pub fn to_save(&self) -> Result<Saves, Marked> {
        match (&self.stage, self.annotating.editing.document()) {
            _ if self.saving() => Err(SAVING),
            _ if self.unfinished() => Err(WRITING),
            (Stage::Shaped(_), _) => Ok(Saves::Capture),
            (Stage::Followed(_), _) if self.editing_changed() => Err(UNFINISHED),
            (Stage::Reworked(_), notes) => match notes.and_then(Document::occupied) {
                Some(why) => Err(why),
                None => Ok(Saves::Notes),
            },
            (_, notes) => match notes.map_or(Some(NOTHING_TO_SAVE), Document::unsaved) {
                Some(NOTHING_TO_SAVE) if self.opens_otherwise() => Ok(Saves::Notes),
                Some(why) => Err(why),
                None => Ok(Saves::Notes),
            },
        }
    }
}
