//! What channels did around an item, for the card that shows it: all of them over one stretch of
//! time, and what each did while the item lasted.

use std::ops::Range;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_view::probe::value_at;
use escapement_tickwave_view::{Answer, ChannelKind, Error, Query, Recording};

use super::Slot;
use super::aside::{self, Aside, Tries};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Ask {
    /// What is drawn, in `columns` columns.
    pub stretch: Range<i64>,
    pub columns: u32,
    pub item: Range<i64>,
    pub channels: Vec<usize>,
}

/// What a channel did over the item.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Did {
    /// A wire's level as it began, and its edges until it ended.
    Wire(bool, u64),
    /// An analog channel's least, mean and greatest value.
    Analog(f64, f64, f64),
}

/// The channels of an `Ask`, in its order.
#[derive(Default)]
pub(crate) struct Read {
    pub answer: Option<Answer>,
    /// None where nothing is known of a channel there.
    pub did: Vec<Option<Did>>,
    /// Some of it is to be asked for again.
    pub unread: bool,
}

impl aside::Ask for Ask {
    type Read = Read;

    fn read(&self, recording: &Recording, tries: &Tries<'_>) -> Option<Read> {
        let mut query = Query::new(self.stretch.clone(), self.columns);
        query.channels = self.channels.clone();
        // The sidecar's paint alone, and no note.
        (query.markers.paints, query.markers.limit) = (true, 0);
        let answer = tries.part(|| recording.query(&query, tries.cancel))?;
        let mut unread = answer.is_err();
        let mut did = Vec::with_capacity(self.channels.len());
        for &c in &self.channels {
            let read = tries.part(|| self.did(recording, c, tries.cancel))?;
            unread |= read.is_err();
            did.push(read.ok().flatten().flatten());
        }
        Some(Read {
            answer: answer.ok().flatten(),
            did,
            unread,
        })
    }

    fn aside(slot: &mut Slot) -> &mut Aside<Self> {
        &mut slot.arounds
    }
}

impl Ask {
    fn did(&self, of: &Recording, c: usize, cancel: &AtomicBool) -> Result<Option<Did>, Error> {
        let Range { start, end } = self.item;
        let Some(channel) = of.channels().get(c) else {
            return Ok(None);
        };
        if matches!(channel.kind, ChannelKind::Digital) {
            let (level, _) = of.edges(c, start, start.saturating_add(1), cancel)?;
            let edges = of.edge_count(c, start, end, cancel)?;
            return Ok(Some(Did::Wire(level, edges)));
        }
        let over = of.channel_statistics(c, start..end, cancel)?;
        if let (Some(least), Some(mean), Some(most)) = (over.min, over.mean(), over.max) {
            return Ok(Some(Did::Analog(least, mean, most)));
        }
        // Shorter than the time between two samples.
        let held = value_at(of, c, start, cancel)?;
        Ok(held.map(|v| Did::Analog(v, v, v)))
    }
}
