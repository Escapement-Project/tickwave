//! The small traces beside a form's fields, which the query thread reads as those beside a list's
//! rows, each of a channel and a stretch of its own.

use std::ops::Range;
use std::sync::atomic::AtomicBool;

use egui::Id;
use escapement_tickwave_view::{Answer, Query, Recording};

use super::Slot;
use super::aside::{self, Aside, part};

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
    type Read = Vec<Read>;

    fn read(&self, recording: &Recording, cancel: &AtomicBool) -> Option<Vec<Read>> {
        let read = |(id, of): &(Id, Of)| {
            let mut query = Query::new(of.stretch.clone(), of.columns);
            query.channels = vec![of.channel];
            Some((*id, of.clone(), part(|| recording.query(&query, cancel))?))
        };
        self.0.iter().map(read).collect()
    }

    fn aside(slot: &mut Slot) -> &mut Aside<Self> {
        &mut slot.pictures
    }
}
