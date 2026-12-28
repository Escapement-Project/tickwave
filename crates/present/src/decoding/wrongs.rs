//! What the errors of a decode happened to, kept for a view that asks at every frame.

use std::collections::BTreeMap;

use escapement_tickwave_decode::{AnalysisId, Revision, Store};

use super::{Common, Running};
use crate::wrong::{Wrong, wrong};

/// What the errors of each analysis happened to on the row that stands for it, as last read.
#[derive(Clone, Debug, Default)]
pub struct Wrongs(BTreeMap<AnalysisId, Read>);

#[derive(Clone, Debug)]
struct Read {
    /// The store it was read from, and the errors expected then.
    of: (Revision, Vec<Common>),
    wrong: Wrong,
}

impl Wrongs {
    /// Those of lane `k` of `r` by its items in `store`: read again once that changes, or what a
    /// reader expects does.
    pub fn of(&mut self, r: &Running, k: usize, store: &Store) -> &Wrong {
        let (now, expected) = (store.revision(), r.expected());
        let lane = &r.lanes[k];
        let held = self.0.get(&lane.id);
        if held.is_none_or(|h| h.of.0 != now || h.of.1 != expected) {
            let items = store.items();
            let wrong = match lane.schema.kinds.iter().any(|kind| kind.error) {
                true => wrong(&lane.schema, items, lane.schema.lead, |i| {
                    r.is_error(k, items, i)
                }),
                false => Wrong::default(),
            };
            let of = (now, expected.to_vec());
            // Those of an analysis left out go.
            self.0.retain(|id, _| r.lanes.iter().any(|l| l.id == *id));
            self.0.insert(lane.id, Read { of, wrong });
        }
        &self.0[&lane.id].wrong
    }
}
