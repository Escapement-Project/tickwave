//! The errors a reader expects, by names that outlast a decode, and what went wrong with an item,
//! by what tells whether it is one of them.

use std::collections::{BTreeMap, BTreeSet};

use escapement_tickwave_decode::{Id, Item, KindId, Tick};
use escapement_tickwave_present::decoding::{Common, Running};
use escapement_tickwave_present::heading;

use super::Phase;

/// Errors a reader expects, which count as none (`DecodeState::expect`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expected {
    /// Those that say this: "No answer from 0x50".
    Words(String),
    /// All of a kind, by its name, of the analysis of this id.
    Kind { analysis: String, kind: String },
}

impl Expected {
    /// The words, or the name of the kind.
    pub(crate) fn says(&self) -> &str {
        match self {
            Self::Words(says) | Self::Kind { kind: says, .. } => says,
        }
    }

    /// `of` by its names. None for what holds no errors.
    pub(crate) fn named(r: &Running, of: &Common) -> Option<Self> {
        match of {
            Common::Words(words) => Some(Self::Words(words.clone())),
            Common::Kind(k, kind) => {
                let lane = r.lanes.get(*k)?;
                Some(Self::Kind {
                    analysis: r.host.name(lane.id).to_owned(),
                    kind: lane.schema.kind(*kind)?.name.to_string(),
                })
            }
            Common::Notes => None,
        }
    }

    /// What it is of `r`. None while its decoder isn't there.
    fn among(&self, r: &Running) -> Option<Common> {
        match self {
            Self::Words(words) => Some(Common::Words(words.clone())),
            Self::Kind { analysis, kind } => {
                let k = (r.lanes.iter()).position(|l| r.host.name(l.id) == analysis)?;
                Some(Common::Kind(k, r.lanes[k].schema.kind_id(kind)?))
            }
        }
    }
}

/// Has the decode expect what `expected` names and nothing else. Whether it expected anything else
/// before.
pub(super) fn settle(phase: &mut Phase, expected: &[Expected]) -> bool {
    let Phase::Running(r) = phase else {
        return false;
    };
    let to: Vec<Common> = expected.iter().filter_map(|e| e.among(r)).collect();
    let had = r.expected().to_vec();
    // Those let go come first: they have the errors looked for from the start.
    let gone = had.iter().filter(|of| !to.contains(of));
    let new = to.iter().filter(|of| !had.contains(of));
    let turned: Vec<(&Common, bool)> = (gone.map(|of| (of, false)))
        .chain(new.map(|of| (of, true)))
        .collect();
    for &(of, on) in &turned {
        r.expect(of.clone(), on);
    }
    !turned.is_empty()
}

/// An error, by what tells whether a reader expects it once the decode holds it no longer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Fault {
    kind: KindId,
    says: String,
    pub expected: bool,
}

impl Fault {
    /// The one `item`, among `items` of lane `k`, is.
    pub fn of(r: &Running, k: usize, items: &BTreeMap<Id, Item>, item: &Item) -> Option<Self> {
        let lane = &r.lanes[k];
        (lane.schema.kind(item.id.kind)).filter(|kind| kind.error)?;
        let says = heading(&lane.schema, &lane.labels, items, item);
        Some(Self::saying(r, k, (item.id.kind, says)))
    }

    /// One of a `kind` that `says` this.
    pub fn saying(r: &Running, k: usize, (kind, says): (KindId, String)) -> Self {
        let (_, expected) = r.expects_saying(k, kind, &says);
        Self {
            kind,
            says,
            expected,
        }
    }

    /// What went wrong with `item`: the error it is, else those that happened to it, two that say
    /// the same once.
    pub fn all(r: &Running, k: usize, items: &BTreeMap<Id, Item>, item: &Item) -> Vec<Self> {
        if let Some(own) = Self::of(r, k, items, item) {
            return vec![own];
        }
        let end = item.end.unwrap_or(Tick::MAX);
        let mut seen = BTreeSet::new();
        (items.values())
            .take_while(|i| i.id.anchor <= end)
            .filter(|i| i.parent == Some(item.id))
            .filter_map(|i| Self::of(r, k, items, i))
            .filter(|f| seen.insert((f.kind, f.says.clone())))
            .collect()
    }

    /// Takes in what a reader expects by now.
    pub fn mark(&mut self, r: &Running, k: usize) {
        self.expected = r.expects_saying(k, self.kind, &self.says).1;
    }

    /// What a reader expects who expects `faults` of lane `k`: with the first that isn't expected
    /// yet, else with the first.
    pub fn common(r: &Running, k: usize, faults: &[Self]) -> Option<Common> {
        let first = faults.iter().min_by_key(|f| f.expected)?;
        Some(r.expects_saying(k, first.kind, &first.says).0)
    }
}
