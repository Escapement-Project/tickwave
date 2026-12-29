//! Every annotation of the document, those written by hand and the generated ones, by its id.

use std::collections::HashMap;

use escapement_tickwave_format::annotations::{self, Annotation, Included};
use escapement_tickwave_format::edit::Fields;
use escapement_tickwave_format::header::Header;
use escapement_tickwave_import::sidecar;

/// Built on a worker with each change.
#[derive(Default)]
pub struct List {
    /// The first of each id, "" for one that has none: the hand-written file's annotations count
    /// from 0 in its order, and then each generator's.
    places: HashMap<String, usize>,
    /// The generated ones, for a note that names one.
    pub generated: Vec<Annotation>,
    /// How many of those agents wrote.
    pub agents: usize,
}

impl List {
    /// The list of a sidecar as it was read, leaving out what breaks a rule.
    pub fn read(
        entries: &[Fields],
        hand: &str,
        included: &[Included<'_>],
        header: &Header,
    ) -> Self {
        let resolved = annotations::resolve_lenient(hand, included, header, None);
        Self::build(entries, resolved.annotations)
    }

    /// `entries` the hand-written file's annotations, `annotations` the sidecar resolved.
    pub fn build(entries: &[Fields], annotations: Vec<Annotation>) -> Self {
        #[cfg(test)]
        assert!(
            !crate::testing::on_frame(),
            "the list built on the frame's thread"
        );
        let generated: Vec<Annotation> =
            (annotations.into_iter().filter(|a| a.source.is_some())).collect();
        let own = entries.iter().map(|f| f.id.as_deref().unwrap_or(""));
        let mut places = HashMap::new();
        for (at, id) in own
            .chain(generated.iter().map(|a| a.id.as_str()))
            .enumerate()
        {
            places.entry(id.to_owned()).or_insert(at);
        }
        let agents = generated.iter().filter(|a| Self::is_agents(a)).count();
        Self {
            places,
            generated,
            agents,
        }
    }

    /// Whether an agent wrote `note`.
    pub fn is_agents(note: &Annotation) -> bool {
        note.source.as_deref().is_some_and(sidecar::is_agents)
    }

    pub fn place(&self, id: &str) -> Option<usize> {
        self.places.get(id).copied()
    }
}
