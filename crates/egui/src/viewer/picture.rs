//! The small traces beside a form's fields, which the query thread reads as those beside a list's
//! rows, each of a channel and a stretch of its own.

use std::ops::Range;

use egui::Id;
use escapement_tickwave_view::{Answer, Query, Recording};

use super::Slot;
use super::aside::{self, Aside, Tries};

/// One trace: `channel` over `stretch`, in `columns` columns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Of {
    pub channel: usize,
    pub stretch: Range<i64>,
    pub columns: u32,
}

/// The trace of a form's field that was read: None where it didn't.
pub(crate) type Read = (Id, Of, Option<Answer>);

/// The traces of a form, read together.
pub(crate) struct Ask(pub Vec<(Id, Of)>);

impl aside::Ask for Ask {
    /// Without those that are to be asked for again.
    type Read = Vec<Read>;

    fn read(&self, recording: &Recording, tries: &Tries<'_>) -> Option<Vec<Read>> {
        let mut read = Vec::with_capacity(self.0.len());
        for (id, of) in &self.0 {
            let mut query = Query::new(of.stretch.clone(), of.columns);
            query.channels = vec![of.channel];
            if let Ok(answer) = tries.part(|| recording.query(&query, tries.cancel))? {
                read.push((*id, of.clone(), answer));
            }
        }
        Some(read)
    }

    fn aside(slot: &mut Slot) -> &mut Aside<Self> {
        &mut slot.pictures
    }
}
