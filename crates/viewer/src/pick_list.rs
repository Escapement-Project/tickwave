//! The recordings of a set that holds several, for the reader to choose from.

use crate::source::{self, Hand, Item, Source};

/// A recording of a set, to open with its sidecar's hand-written file.
#[derive(Clone, Debug)]
pub struct Member {
    pub source: Source,
    pub hand: Option<Hand>,
}

/// The recordings of a set to choose from, in the list's order: what the pick list shows, and
/// which one it opened last.
#[derive(Clone, Debug)]
pub struct Set {
    pub members: Vec<Member>,
    pub chosen: Option<usize>,
}

impl Set {
    /// The set's list from `taken`'s members and the included files beside them, `items` the
    /// set's files by place.
    pub fn of(members: &[(usize, Option<usize>)], jsonl: &[usize], items: &[Item]) -> Self {
        let jsonl: Vec<&Item> = jsonl.iter().map(|&j| &items[j]).collect();
        Self {
            members: (members.iter())
                .filter_map(|&(r, h)| {
                    let source = items[r].source()?;
                    let hand = h.and_then(|h| source::hand(&items[h], &jsonl, &source.path()));
                    Some(Member { source, hand })
                })
                .collect(),
            chosen: None,
        }
    }

    /// The list's lead: the web's `pickTitle`.
    pub fn title(&self) -> String {
        format!(
            "There are {} recordings here. Choose one to open:",
            self.members.len()
        )
    }
}
