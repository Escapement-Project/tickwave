//! The small traces beside a list's rows, which the query thread reads between a frame's queries.

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_present::figures::kept;
use escapement_tickwave_view::columns::State;
use escapement_tickwave_view::probe::value_at;
use escapement_tickwave_view::readouts::format_value;
use escapement_tickwave_view::shape::ChannelShape;
use escapement_tickwave_view::{Answer, ChannelInfo, Drawn, Error, Query, Recording, Resolution};

use super::Slot;
use super::aside::{self, Aside, Tries};
use super::passes;

/// The columns the whole recording is read in for the values its channel takes.
const WHOLE: u32 = 256;

/// The rows whose traces are read together: what `channel` did over each span, and its value at the
/// tick beside it, each trace in `columns` columns.
pub(crate) struct Ask {
    pub channel: usize,
    /// The channel's least and greatest value are asked too.
    pub whole: bool,
    pub rows: Vec<(i64, Range<i64>)>,
    pub columns: u32,
    /// How the host moves and trims the channels: where that keeps nothing of `channel` it has no value.
    pub shape: Arc<[ChannelShape]>,
}

/// One row's trace, and what the channel was at its tick: None where it isn't known there, or the
/// trace didn't read.
#[derive(Default)]
pub(crate) struct Small {
    pub answer: Option<Answer>,
    pub value: Option<Value>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Value {
    Level(bool),
    Of(f64),
}

/// The traces of an `Ask`, each by its row's tick, without what is to be asked for again.
pub(crate) struct Smalls {
    /// The least and greatest value, where they were asked for: None in it for a channel without.
    pub whole: Option<Option<(f64, f64)>>,
    pub rows: Vec<(i64, Small)>,
}

impl aside::Ask for Ask {
    type Read = Smalls;

    fn read(&self, recording: &Recording, tries: &Tries<'_>) -> Option<Smalls> {
        let mut whole = None;
        if self.whole {
            let over = self.over(0..recording.length().max(1), WHOLE);
            let answer = tries.part(|| recording.query(&over, tries.cancel))?;
            whole = (answer.ok()).map(|a| match a.as_ref().and_then(|a| a.channels.first()) {
                Some(Drawn::Analog { fit, .. }) => *fit,
                _ => None,
            });
        }
        let mut rows = Vec::with_capacity(self.rows.len());
        let Ok(kept) = tries.part(|| kept(recording, &self.shape, self.channel))? else {
            return Some(Smalls { whole, rows });
        };
        let kept = kept.unwrap_or_default();
        for (at, span) in &self.rows {
            let row = || self.row(recording, *at, span.clone(), tries.cancel);
            if let Ok(small) = tries.part(row)? {
                let mut small = small.unwrap_or_default();
                small.value = small.value.filter(|_| kept.contains(at));
                rows.push((*at, small));
            }
        }
        Some(Smalls { whole, rows })
    }

    fn aside(slot: &mut Slot) -> &mut Aside<Self> {
        &mut slot.smalls
    }
}

impl Ask {
    fn over(&self, window: Range<i64>, columns: u32) -> Query {
        let mut query = Query::new(window, columns);
        query.channels = vec![self.channel];
        query
    }

    fn row(
        &self,
        recording: &Recording,
        at: i64,
        span: Range<i64>,
        cancel: &AtomicBool,
    ) -> Result<Small, Error> {
        let answer = recording.query(&self.over(span, self.columns), cancel)?;
        let value = match answer.channels.first() {
            Some(Drawn::Digital { .. }) => match level(&answer, at) {
                At::Level(level) => Some(Value::Level(level)),
                At::Edges => {
                    known(recording.edges(self.channel, at, at.saturating_add(1), cancel))?
                        .map(|(before, edges)| Value::Level(before ^ (edges.len() % 2 == 1)))
                }
                At::Nothing => None,
            },
            Some(Drawn::Analog { .. }) => known(value_at(recording, self.channel, at, cancel))?
                .flatten()
                .map(Value::Of),
            _ => None,
        };
        let answer = Some(answer);
        Ok(Small { answer, value })
    }
}

/// What was read, None where it can't be; an error where another try may answer it.
fn known<T>(read: Result<T, Error>) -> Result<Option<T>, Error> {
    match read {
        Err(why) if passes(&why) || matches!(why, Error::Cancelled) => Err(why),
        read => Ok(read.ok()),
    }
}

/// What a trace's column over a tick says of the level there.
enum At {
    Level(bool),
    /// Edges in it, before the tick or after.
    Edges,
    Nothing,
}

fn level(answer: &Answer, at: i64) -> At {
    let state = match answer.channels.first() {
        Some(Drawn::Digital { columns, .. }) => columns.state.get(answer.grid.column(at)),
        _ => None,
    };
    match state {
        Some(State::High) => At::Level(true),
        Some(State::Low) => At::Level(false),
        Some(State::Busy | State::Rise | State::Fall) => At::Edges,
        Some(State::None) | None => At::Nothing,
    }
}

/// Value `v` of the analog `channel`, to the digits it carries.
pub(crate) fn valued(channel: &ChannelInfo, v: f64) -> Option<String> {
    let step = channel.resolution.map(Resolution::step);
    let digits = channel.significant.map(u32::from);
    format_value(v, step, &channel.unit, digits)
}
