//! What Send gives of the recording (`crate::corner`), and what goes along.

use eframe::egui;
use escapement_tickwave_egui::view::readouts::format_count;

use super::Capture;
use crate::annotation_edit::Too;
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
        let without = (self.added()).map(|more| format!("Your {more} don't go along"));
        Some(Linked { to, without })
    }

    /// What the reader has added or changed that isn't saved, in a word: the first there is of these.
    pub(super) fn added(&self) -> Option<&'static str> {
        match self.annotating.editing.document() {
            Some(document) if document.notes_changed() => Some("notes"),
            Some(document) if document.changed() => {
                let decoding = &self.decoding;
                let same = decoding.running() == decoding.saved_recipe();
                Some(match document.shares() {
                    _ if same && decoding.expects_otherwise() => "expected errors",
                    Some(_) if same => "joined rows",
                    _ => "decoders",
                })
            }
            _ => (self.folding.lays.unsaved()).then_some("persistence views"),
        }
    }

    /// What goes along with its file, once its notes are read.
    pub fn along(&self) -> Option<Along> {
        let document = self.annotating.editing.document()?;
        let navigation = &self.navigating.navigation;
        if navigation.reading() && navigation.notes().is_empty() {
            return None;
        }
        let all = navigation.notes().len();
        let without = match self.agents_too() {
            Some(false) => document.agents(),
            _ => 0,
        };
        let count = |n: usize| format_count(n as i64);
        Some(match (all, all.saturating_sub(without)) {
            (0, _) if self.decoding.running().analyses.is_empty() => {
                Along::of("No notes in it yet", false)
            }
            (0, _) => Along::of("Its decoders go along", true),
            (1, 1) => Along::of("Its note goes along", true),
            (1, _) => Along::of("Its note doesn't go along", false),
            (_, 0) => Along::of("None of its notes go along", false),
            (n, left) if left == n => Along::of(format!("Its {} notes go along", count(n)), true),
            (n, left) => {
                let go = if left == 1 { "goes" } else { "go" };
                Along::of(
                    format!("{} of its {} notes {go} along", count(left), count(n)),
                    true,
                )
            }
        })
    }

    /// Whether what is written elsewhere than Save writes has the notes of agents too; None where they
    /// wrote none.
    pub fn agents_too(&self) -> Option<bool> {
        let document = self.annotating.editing.document()?;
        (document.agents() > 0).then(|| document.agents_too())
    }

    /// Whether what was decoded goes along in the recording that Save or a copy writes, where the notes
    /// are read and anything decodes. That of a capture being set up isn't kept, and one that is still
    /// being written has no end to decode to.
    pub fn decoded_too(&self) -> Option<Too> {
        let recorded = self.stage.shaping().is_none() && self.stage.followed().is_none();
        let recipe = &self.decoding.recipe;
        let document = self.annotating.editing.document()?;
        (recorded && !recipe.analyses.is_empty()).then(|| document.decoded_too(recipe))
    }

    pub fn set_decoded_too(&mut self, ctx: &egui::Context, on: bool) {
        if let Some(document) = self.annotating.editing.document_mut() {
            document.set_decoded_too(ctx, on, &self.decoding.recipe);
        }
    }

    pub fn set_agents_too(&mut self, too: bool) {
        if let Some(document) = self.annotating.editing.document_mut() {
            document.set_agents_too(too);
        }
    }
}
