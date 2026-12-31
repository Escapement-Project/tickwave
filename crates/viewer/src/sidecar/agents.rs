//! The notes of agents that the reader takes out of the files a sidecar includes, or puts back in them.

use std::sync::Arc;

use escapement_tickwave_import::sidecar::{TakenNote, put_note, take_note};

/// Them, in the order that was done.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Agents(Vec<(Way, Arc<TakenNote>)>);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    Out,
    Back,
}

impl Agents {
    /// The note `id` taken out of `files`; None where none of them has it.
    pub fn taken(files: &mut [(String, String)], id: &str) -> Option<Self> {
        let note = Arc::new(take_note(files, id)?);
        Some(Self(vec![(Way::Out, note)]))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The notes taken out, by their ids.
    pub fn out(&self) -> impl Iterator<Item = &str> {
        let out = self.0.iter().filter(|(way, _)| *way == Way::Out);
        out.map(|(_, note)| note.id.as_str())
    }

    /// What takes this back.
    pub fn back(&self) -> Self {
        let turned = |(way, note): &(Way, Arc<TakenNote>)| match way {
            Way::Out => (Way::Back, Arc::clone(note)),
            Way::Back => (Way::Out, Arc::clone(note)),
        };
        Self(self.0.iter().rev().map(turned).collect())
    }

    /// This and then `next`: a note taken out and put back is as it was.
    pub fn then(mut self, next: Self) -> Self {
        for (way, note) in next.0 {
            match self.0.iter().rposition(|(_, had)| had.id == note.id) {
                Some(had) if self.0[had].0 != way => drop(self.0.remove(had)),
                Some(_) => {}
                None => self.0.push((way, note)),
            }
        }
        self
    }

    /// `files` with it done.
    pub fn in_files(&self, files: &mut [(String, String)]) {
        for (way, note) in &self.0 {
            match way {
                Way::Out => drop(take_note(files, &note.id)),
                Way::Back => put_note(files, note),
            }
        }
    }
}
