//! The persistence views over a capture: those its sidecar declares and those the reader sets up, and
//! the one shown in the graph's place.

use escapement_tickwave_words::tr;
use std::sync::Arc;

use escapement_tickwave_egui::view::format::annotations::{self, Persistence};
use escapement_tickwave_egui::{Folded, Lays};

use super::over_foot::OverFoot;
use super::{Capture, bundled};
use crate::annotation_bundle;
use crate::left::Changed;
use crate::navigation::Navigation;

#[derive(Default)]
pub(super) struct Folding {
    /// Boxed, as a capture is moved about by value.
    pub(super) lays: Box<Lays>,
    /// Why the persistence view asked for doesn't show: the sidecar has no such table.
    pub(super) problem: Option<String>,
    /// What the persistence view drew last.
    pub(super) folded: Option<Folded>,
    /// The notes `lays` was given, by their generation.
    noted: u64,
    /// What is said over the foot of the last press.
    pub(super) said: Option<OverFoot>,
}

impl Folding {
    /// The persistence view shown in the graph's place, by its id.
    pub(super) fn shown(&self) -> Option<&str> {
        self.lays.shown()
    }

    /// Takes in the views the sidecar declares now. Where the one shown is gone, the rows show again
    /// and why is said.
    pub(super) fn read(&mut self, filed: Vec<Persistence>) {
        let was = self.shown().map(str::to_owned);
        self.lays.read(filed);
        if self.shown().is_none() {
            self.show_table(was);
        }
    }

    /// Goes on from the views `was` has, over the sidecar's own.
    pub(super) fn carry(&mut self, was: &Self) {
        self.lays.carry(&was.lays);
        self.show_table(was.shown().map(str::to_owned));
    }

    /// Goes on with the views as they were `left`, or else as the sidecar has them.
    pub(super) fn stand(&mut self, left: Option<&Changed<Vec<Persistence>>>) {
        let filed = || self.lays.filed().to_vec();
        let (then, mine) = match left {
            Some(Changed { saved, mine }) => (saved.clone(), mine.clone()),
            None => (filed(), filed()),
        };
        self.lays.resume(then, mine);
    }

    /// Takes in the views that the recording followed has now that it's finished, in `opened`.
    pub(super) fn finish(&mut self, opened: Self) {
        self.read(opened.lays.written());
        self.problem = self.problem.take().or(opened.problem);
    }

    /// Shows the persistence view `id` in the graph's place, or the rows with None; one there isn't
    /// shows the rows, and says so.
    pub(super) fn show_table(&mut self, id: Option<String>) {
        let there = self.lays.show(id.as_deref());
        self.problem = id.filter(|_| !there).map(|id| {
            tr!(
                "Persistence: the sidecar has no [[persistence]] table {name}",
                name = format!("{id:?}")
            )
        });
    }

    /// Takes in the notes there are, where they are others than it has.
    pub(super) fn take_notes(&mut self, navigation: &Navigation) {
        let generation = navigation.generation();
        if std::mem::replace(&mut self.noted, generation) != generation {
            self.lays.noted(navigation.kinds());
        }
    }
}

impl Capture {
    /// Takes in the persistence views that the sidecar the capture opened with declares.
    pub(super) fn read_views(&mut self) {
        let views = self.declared_views();
        self.folding.read(views);
    }

    fn declared_views(&self) -> Vec<Persistence> {
        let any = |r: &escapement_tickwave_egui::view::Recording| {
            r.persistences().is_ok_and(|tables| !tables.is_empty())
        };
        if !self.viewer.recording(any) {
            return Vec::new();
        }
        let sidecar = self.annotating.sidecar.clone();
        let sidecar = sidecar.or_else(|| self.viewer.recording(bundled).map(Arc::new));
        let read = self.source.bytes().ok();
        let footer = read.and_then(|bytes| annotation_bundle::footer(&*bytes).ok());
        let (Some(sidecar), Some(footer)) = (sidecar, footer) else {
            return Vec::new();
        };
        annotations::persistences(&sidecar.hand, &sidecar.included(), &footer.header).0
    }
}

#[cfg(test)]
impl Capture {
    pub fn lays(&mut self) -> &mut Lays {
        &mut self.folding.lays
    }

    /// What the persistence view that shows drew last.
    pub fn folded(&self) -> Option<&Folded> {
        self.folding.folded.as_ref()
    }
}
