//! What the table reads of a channel: at the cursors, over the stretch between them, and where in
//! it a figure is. None of these is quick for sure, and all of them stop once cancelled.

use std::ops::Range;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_view::probe::{pulse_at, value_at};
use escapement_tickwave_view::{Error, Recording};

use super::cells::{Goes, Read, Totals, is_wire};
use super::cycles::between;

/// Cursor A, and B where that stands elsewhere.
pub(super) type Cursors = (i64, Option<i64>);

/// The stretch between two cursors, whichever is first.
pub(super) fn stretch((a, b): Cursors) -> Option<Range<i64>> {
    b.map(|b| a.min(b)..a.max(b))
}

/// What `channel`, of which `kept` is left, reads at the cursors, or a wire between them, its periods
/// from fall to fall where `falls`.
pub(super) fn at_cursors(
    recording: &Recording,
    channel: usize,
    (at, kept): (Cursors, &Range<i64>),
    falls: bool,
    cancel: &AtomicBool,
) -> Result<Read, Error> {
    if !recording.channels().get(channel).is_some_and(is_wire) {
        let ends = [Some(at.0), at.1].into_iter().flatten();
        let values = ends.map(|tick| match kept.contains(&tick) {
            true => value_at(recording, channel, tick, cancel),
            false => Ok(None),
        });
        return Ok(Read::Values(values.collect::<Result<_, _>>()?));
    }
    Ok(match stretch(at) {
        Some(span) => Read::Between(between(recording, channel, (&span, kept), falls, cancel)?),
        None if !kept.contains(&at.0) => Read::Pulse(None),
        None => Read::Pulse(pulse_at(recording, channel, at.0, cancel)?.map(Box::new)),
    })
}

/// The statistics of analog `channel` over `span`.
pub(super) fn totals(
    recording: &Recording,
    channel: usize,
    span: &Range<i64>,
    cancel: &AtomicBool,
) -> Result<Totals, Error> {
    let read = recording.channel_statistics(channel, span.clone(), cancel);
    read.map(|s| Totals::of(&s, recording.timebase()))
}

/// The first tick of `span` at which analog `channel` reads `value`, which is what `goes` says of
/// it there. Halved until one tick is left, so that only the overview and a few samples are read.
pub(super) fn first_at(
    recording: &Recording,
    channel: usize,
    (span, value, goes): (&Range<i64>, f64, Goes),
    cancel: &AtomicBool,
) -> Result<Option<i64>, Error> {
    let has = |span: Range<i64>| {
        let of = totals(recording, channel, &span, cancel)?;
        Ok::<_, Error>(of.end(goes) == Some(value))
    };
    let Range { mut start, mut end } = *span;
    while end - start > 1 {
        let middle = start + (end - start) / 2;
        match has(start..middle)? {
            true => end = middle,
            false => start = middle,
        }
    }
    Ok(has(start..end)?.then_some(start))
}
