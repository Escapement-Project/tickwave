//! The recording's notes as an article's card of an item has those that lie in it, and how many they
//! are.

use std::collections::BTreeMap;

use escapement_tickwave_view::format::annotations::Annotation;
use escapement_tickwave_view::notes::text;

use crate::decode::{Decode, Look};
use crate::shelf::Note;
use crate::viewer::Viewer;

/// Those of the sidecar's own that the graph lists (`Graph::for_reading`), and its aliases of decoded items.
#[derive(Default)]
pub(super) struct Notes {
    /// How many of its own the sidecar has, once they are counted.
    own: Option<usize>,
    /// The aliases, by their places in the sidecar, each by its id: with where its item lies, once that
    /// is decoded.
    aliases: BTreeMap<usize, (String, Note)>,
    ids: Vec<String>,
    rows: Vec<Note>,
    /// Those on the card of an item, by their places, and what they measure, in words.
    pub on_item: Vec<usize>,
    pub figures: Vec<(usize, String)>,
}

impl Notes {
    /// Takes in what the graph and the decode have read since the last frame.
    pub fn read(&mut self, viewer: &Viewer, decode: Option<&Decode>) {
        let changed = decode.and_then(Decode::take_alias_changes);
        let changed = changed.unwrap_or_default();
        let answer = viewer.answer();
        let list = answer.as_ref().and_then(|a| a.markers.list.as_ref());
        let own = list.map(|list| list.total);
        if changed.is_empty() && (own.is_none() || own == self.own) {
            return;
        }
        for alias in changed {
            let resolved = alias.look == Look::Current;
            let note = noted(&alias.annotation, resolved);
            self.aliases
                .insert(alias.place, (alias.annotation.id, note));
        }
        self.own = own.or(self.own);
        let read = list.map_or(&[][..], |list| &list.entries);
        let read = read
            .iter()
            .map(|m| (m.annotation.id.clone(), noted(&m.annotation, true)));
        (self.ids, self.rows) = read.chain(self.aliases.values().cloned()).unzip();
    }

    /// How many there are, once that is known.
    pub fn count(&self) -> Option<usize> {
        Some(self.own? + self.aliases.len())
    }

    pub fn rows(&self) -> &[Note] {
        &self.rows
    }

    pub fn id(&self, n: usize) -> Option<&str> {
        self.ids.get(n).map(String::as_str)
    }

    /// What note `id` says.
    pub fn words(&self, id: &str) -> String {
        let at = self.ids.iter().position(|own| own == id);
        at.map_or_else(|| id.to_owned(), |at| self.rows[at].words.clone())
    }
}

/// `note` as a card has it, where it is known to lie where it says.
pub(super) fn noted(note: &Annotation, placed: bool) -> Note {
    Note {
        words: text(note),
        at: placed.then(|| note.start..note.end.unwrap_or(note.start)),
        names: note.target.clone(),
        ..Note::default()
    }
}
