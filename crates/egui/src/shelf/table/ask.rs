//! What the table has a thread of its own read (`Viewer::alone`), a channel at a time.

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_present::figures;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::scale::ValueRange;
use escapement_tickwave_view::shape::ChannelShape;
use escapement_tickwave_view::spans::ChannelPlace;
use escapement_tickwave_view::{Answer, Drawn, Error, Query, Recording};

use super::cells::{Read, Totals, is_wire};
use super::read::{Cursors, at_cursors, stretch, totals};
use super::slopes::{Swings, between};
use crate::shelf::figured::within;
use crate::viewer::{Alone, Viewer, passes};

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
    /// Some of it is to be read again.
    pub unread: bool,
}

impl Default for Whole {
    fn default() -> Self {
        Self {
            range: None,
            gaps: false,
            m: Ratio::ONE,
            unread: false,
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

/// What was read of a channel.
pub(super) struct Given {
    pub channel: usize,
    pub part: Part,
    /// The read failed, and another try may answer it.
    pub unread: bool,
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
    /// How the host moves and trims the channels: what a trim cuts is in no figure.
    pub shape: Arc<[ChannelShape]>,
}

impl Ask {
    pub fn is_empty(&self) -> bool {
        let traces = &self.traces.2;
        [&self.wholes, &self.reads, traces, &self.totals]
            .iter()
            .all(|channels| channels.is_empty())
            && self.swings.is_empty()
    }

    pub fn start(&self, viewer: &Viewer) -> Alone<Given> {
        let ask = self.clone();
        viewer.alone(move |recording, cancel, give| {
            _ = ask.read(recording, cancel, give);
        })
    }

    /// Gives each part as it is read; None once cancelled.
    fn read(&self, recording: &Recording, cancel: &AtomicBool, give: &dyn Fn(Given)) -> Option<()> {
        let (at, falls) = self.of;
        let kept = |c| figures::kept(recording, &self.shape, c);
        let give = |channel: usize, (part, unread): (Part, bool)| {
            give(Given {
                channel,
                part,
                unread,
            });
        };
        for &c in &self.wholes {
            let whole = whole(recording, c, cancel);
            give(c, (Part::Whole(whole), whole.unread));
        }
        for &c in &self.reads {
            let read = kept(c);
            let read = read.and_then(|kept| at_cursors(recording, c, (at, &kept), falls, cancel));
            let read = said(read, |is| Part::Read(is.unwrap_or_else(Read::Failed)))?;
            give(c, read);
        }
        let (over, columns, channels) = &self.traces;
        for &c in channels {
            let mut query = Query::new(over.clone(), *columns);
            query.channels = vec![c];
            let read = recording.query(&query, cancel).map(Box::new);
            give(c, said(read, |is| Part::Trace(is.ok()))?);
        }
        if let Some(span) = stretch(at) {
            for &c in &self.totals {
                let read = kept(c);
                let read = read.and_then(|k| totals(recording, c, &within(&span, &k), cancel));
                give(c, said(read, Part::Totals)?);
            }
            for &(c, values) in &self.swings {
                let over = kept(c).map(|kept| within(&span, &kept));
                let read = over.and_then(|over| between(recording, c, values, &over, cancel));
                give(c, said(read, Part::Swings)?);
            }
        }
        Some(())
    }
}

/// The part that `of` makes of what `read` gives, or of why it gives none, and whether another try
/// may answer it; None once it is cancelled.
fn said<T>(
    read: Result<T, Error>,
    of: impl FnOnce(Result<T, String>) -> Part,
) -> Option<(Part, bool)> {
    if matches!(read, Err(Error::Cancelled)) {
        return None;
    }
    let unread = read.as_ref().is_err_and(passes);
    Some((of(read.map_err(|why| why.to_string())), unread))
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
            unread: known.is_err_and(|why| passes(&why)),
        };
    }
    let mut query = Query::new(0..recording.length().max(1), WHOLE);
    query.channels = vec![channel];
    let answer = recording.query(&query, cancel);
    let range = match answer.as_ref().ok().and_then(|a| a.channels.first()) {
        Some(Drawn::Analog { fit, .. }) => fit.map(|(lo, hi)| ValueRange { lo, hi }),
        _ => None,
    };
    Whole {
        range,
        gaps: false,
        m,
        unread: answer.is_err_and(|why| passes(&why)),
    }
}
