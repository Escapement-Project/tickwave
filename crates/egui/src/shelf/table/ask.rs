//! What the table has a thread of its own read (`Viewer::alone`), a channel at a time.

use std::ops::Range;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::scale::ValueRange;
use escapement_tickwave_view::spans::ChannelPlace;
use escapement_tickwave_view::{Answer, Drawn, Query, Recording};

use super::cells::{Read, Totals, is_wire};
use super::read::{Cursors, at_cursors, stretch, totals, unless_cancelled};
use super::slopes::{Swings, between};
use crate::viewer::{Alone, Viewer};

/// The columns the whole recording is read in for the values an analog channel takes.
const WHOLE: u32 = 256;

/// What figures are of: the cursors, and whether a wire's periods are from fall to fall.
pub(super) type Of = (Cursors, bool);

/// What a channel does over all of the recording.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Whole {
    /// An analog channel's least and greatest value.
    pub range: Option<ValueRange>,
    /// A wire has gaps.
    pub gaps: bool,
    /// How many of the recording's ticks one of the channel's source's lasts.
    pub m: Ratio,
}

impl Default for Whole {
    fn default() -> Self {
        Self {
            range: None,
            gaps: false,
            m: Ratio::ONE,
        }
    }
}

pub(super) enum Part {
    Whole(Whole),
    Read(Read),
    Trace(Option<Box<Answer>>),
    Totals(Result<Totals, String>),
    Swings(Result<Swings, String>),
}

/// What to read, by the channels.
#[derive(Clone, Default)]
pub(super) struct Ask {
    pub of: Of,
    pub wholes: Vec<usize>,
    pub reads: Vec<usize>,
    /// The stretch the traces show, in how many columns, and of which channels.
    pub traces: (Range<i64>, u32, Vec<usize>),
    pub totals: Vec<usize>,
    /// The channels whose rises and falls are timed, each between which two values.
    pub swings: Vec<(usize, [f64; 2])>,
}

impl Ask {
    pub fn is_empty(&self) -> bool {
        let traces = &self.traces.2;
        [&self.wholes, &self.reads, traces, &self.totals]
            .iter()
            .all(|channels| channels.is_empty())
            && self.swings.is_empty()
    }

    pub fn start(&self, viewer: &Viewer) -> Alone<(usize, Part)> {
        let ask = self.clone();
        viewer.alone(move |recording, cancel, give| {
            _ = ask.read(recording, cancel, give);
        })
    }

    /// Gives each part as it is read; None once cancelled.
    fn read(
        &self,
        recording: &Recording,
        cancel: &AtomicBool,
        give: &dyn Fn((usize, Part)),
    ) -> Option<()> {
        let (at, falls) = self.of;
        for &c in &self.wholes {
            give((c, Part::Whole(whole(recording, c, cancel))));
        }
        for &c in &self.reads {
            give((c, Part::Read(at_cursors(recording, c, at, falls, cancel)?)));
        }
        let (over, columns, channels) = &self.traces;
        for &c in channels {
            let mut query = Query::new(over.clone(), *columns);
            query.channels = vec![c];
            give((
                c,
                Part::Trace(recording.query(&query, cancel).ok().map(Box::new)),
            ));
        }
        if let Some(span) = stretch(at) {
            for &c in &self.totals {
                give((c, Part::Totals(totals(recording, c, &span, cancel)?)));
            }
            for &(c, values) in &self.swings {
                let read = between(recording, c, values, &span, cancel);
                give((c, Part::Swings(unless_cancelled(read)?)));
            }
        }
        Some(())
    }
}

fn whole(recording: &Recording, channel: usize, cancel: &AtomicBool) -> Whole {
    let m = recording.mapping(channel).map_or(Ratio::ONE, |map| map.m());
    if recording.channels().get(channel).is_some_and(is_wire) {
        let known = recording.known(channel);
        let gaps = matches!(known, Ok(ChannelPlace::Digital { gaps, .. }) if !gaps.is_empty());
        return Whole {
            range: None,
            gaps,
            m,
        };
    }
    let mut query = Query::new(0..recording.length().max(1), WHOLE);
    query.channels = vec![channel];
    let answer = recording.query(&query, cancel).ok();
    let range = match answer.as_ref().and_then(|a| a.channels.first()) {
        Some(Drawn::Analog { fit, .. }) => fit.map(|(lo, hi)| ValueRange { lo, hi }),
        _ => None,
    };
    Whole {
        range,
        gaps: false,
        m,
    }
}
