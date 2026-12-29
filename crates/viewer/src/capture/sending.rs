//! What Send gives of the recording (`crate::corner`), and what goes along.

use escapement_tickwave_egui::view::readouts::format_count;

use super::Capture;
use crate::browser::Way;
use crate::source::Source;

/// A link to what the window shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Linked {
    pub to: String,
    /// What the reader has added that it doesn't have.
    pub without: Option<String>,
}

/// What goes along with the recording's file: in words, and whether anything does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Along {
    pub says: String,
    pub any: bool,
}

impl Along {
    fn of(says: impl Into<String>, any: bool) -> Self {
        let says = says.into();
        Self { says, any }
    }
}

impl Capture {
    /// The link to what the window shows, of a recording read by its address; None of one read from a
    /// file.
    pub fn linked(&self) -> Option<Linked> {
        let Source::Url(_) = &self.source else {
            return None;
        };
        let Way::Link(to) = self.to_browser().ok()?.way else {
            return None;
        };
        let document = self.annotating.editing.document();
        let more = match document {
            Some(document) if document.notes_changed() => Some("notes"),
            Some(document) if document.changed() => Some("decoders"),
            _ => (self.folding.lays.unsaved()).then_some("persistence views"),
        };
        let without = more.map(|more| format!("Your {more} don't go along"));
        Some(Linked { to, without })
    }

    /// What goes along with its file, once its notes are read.
    pub fn along(&self) -> Option<Along> {
        self.annotating.editing.document()?;
        let navigation = &self.navigating.navigation;
        if navigation.reading() && navigation.notes().is_empty() {
            return None;
        }
        Some(match navigation.notes().len() {
            0 if self.decoding.running().analyses.is_empty() => {
                Along::of("No notes in it yet", false)
            }
            0 => Along::of("Its decoders go along", true),
            1 => Along::of("Its note goes along", true),
            n => Along::of(
                format!("Its {} notes go along", format_count(n as i64)),
                true,
            ),
        })
    }
}
