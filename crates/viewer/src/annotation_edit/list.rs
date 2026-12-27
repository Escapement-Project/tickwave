//! Every annotation of the document, those written by hand and the generated ones, as the form and
//! the panel find them.

use std::collections::{HashMap, HashSet};

use escapement_tickwave_format::annotations::{self, Annotation, Included};
use escapement_tickwave_format::edit::Fields;
use escapement_tickwave_format::header::Header;

use super::form::Shows;

/// A row of the list: hand-written, by its place in the file, or generated, by its place among
/// the generated annotations.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Of {
    Hand(usize),
    Generated(usize),
}

impl Of {
    pub fn shows(self) -> Shows {
        match self {
            Of::Hand(i) => Shows::Own(i),
            Of::Generated(k) => Shows::Generated(k),
        }
    }
}

/// One annotation of the sidecar.
pub struct Row {
    pub id: String,
    pub of: Of,
}

/// Every annotation in sidecar order, the hand-written file's then each generator's, and the kinds
/// they name. Built on a worker with each change.
#[derive(Default)]
pub struct List {
    pub rows: Vec<Row>,
    /// The first row of each id.
    pub by_id: HashMap<String, usize>,
    /// The generated annotations, in the rows' order: what the form shows of one, read-only, and
    /// what an alias of one takes as hints.
    pub generated: Vec<Annotation>,
    /// Each kind the annotations name, once, in sidecar order: the Kind field's popup.
    pub kinds: Vec<String>,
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
        let (own, generated): (Vec<Annotation>, Vec<Annotation>) =
            annotations.into_iter().partition(|a| a.source.is_none());
        let own: HashMap<&str, &Annotation> = own.iter().map(|a| (a.id.as_str(), a)).collect();
        let mut list = Self::default();
        let mut seen = HashSet::new();
        let mut kind = |k: Option<&str>| {
            if let Some(k) = k.filter(|k| !k.is_empty())
                && seen.insert(k.to_owned())
            {
                list.kinds.push(k.to_owned());
            }
        };
        for (i, f) in entries.iter().enumerate() {
            let id = f.id.clone().unwrap_or_default();
            let a = own.get(id.as_str());
            kind(a.map_or(f.kind.as_deref(), |a| a.kind.as_deref()));
            list.rows.push(Row {
                of: Of::Hand(i),
                id,
            });
        }
        for (k, a) in generated.iter().enumerate() {
            kind(a.kind.as_deref());
            list.rows.push(Row {
                id: a.id.clone(),
                of: Of::Generated(k),
            });
        }
        for (k, row) in list.rows.iter().enumerate() {
            list.by_id.entry(row.id.clone()).or_insert(k);
        }
        Self { generated, ..list }
    }

    /// The row `picked` names.
    pub fn find(&self, picked: &Picked) -> Option<usize> {
        (self.rows.iter())
            .position(|r| r.id == picked.id && matches!(r.of, Of::Generated(_)) == picked.generated)
    }

    /// The generated annotation of full id `id`.
    pub fn generated(&self, id: &str) -> Option<&Annotation> {
        self.generated.iter().find(|a| a.id == id)
    }
}

/// An annotation picked from the list or the lane: by id, and whether it is generated, as the
/// list has it again after a change.
#[derive(Clone, Debug, PartialEq)]
pub struct Picked {
    pub id: String,
    pub generated: bool,
    /// Picked from the list: the plot shows it as the form takes it. A lane click shows it already.
    pub show: bool,
}
