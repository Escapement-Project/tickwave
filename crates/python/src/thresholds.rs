//! An analog channel's edges between two thresholds.
//!
//! The level is high from the sample that reaches `high` until one reaches `low`, and between the
//! two it stays as it was. So it isn't known until a sample reaches either, and that sample makes
//! no edge: at the channel's start, and after samples were lost or the capture paused.

use std::ops::Range;

use escapement_tickwave_view::spans::known_spans;
use escapement_tickwave_view::{Error, Recording};

use crate::edges::Levels;
use crate::samples::{value, walk};

/// Reads analog channel `c`'s edges over `span`. A read of part of a channel gives what the read
/// of all of it gives there: it looks back from `span` for the level the signal came in with.
pub fn read(
    view: &Recording,
    c: usize,
    span: Range<i64>,
    low: f64,
    high: f64,
) -> Result<Levels, Error> {
    let place = view.known(c)?;
    let runs = view.runs(c)?;
    // A NaN reaches neither.
    let reached = |x: f64| (x >= high || x <= low).then_some(x >= high);
    // The level the last of samples `of` to reach a threshold set, from the last step back.
    let settled = |of: Range<u64>| {
        let (mut level, mut to) = (None, of.end);
        while level.is_none() && to > of.start {
            let from = to.saturating_sub(1 << 16).max(of.start);
            walk(view, c, &runs, from..to, |_, values, some| {
                level = (some.rev().find_map(|i| reached(value(values, i)))).or(level);
                Ok(true)
            })?;
            to = from;
        }
        Ok::<_, Error>(level)
    };

    // The samples of the run that covers `tick`.
    let run_at = |tick: i64| {
        let k = (runs.breaks).partition_point(|b| runs.at(runs.grid.start(*b)) <= tick);
        k.checked_sub(1).map_or(0, |k| runs.breaks[k].index)
            ..runs.breaks.get(k).map_or(runs.count, |b| b.index)
    };

    let tick_before = span.start.saturating_sub(1);
    let before = match known_spans(&place, tick_before, span.start)[..] {
        [] => None,
        _ => {
            let run = run_at(tick_before);
            let to = view.index_at(c, span.start)?.clamp(run.start, run.end);
            settled(run.start..to)?
        }
    };
    let mut out = Levels::new(span.clone(), before);
    out.turn(span.start, None);
    for known in known_spans(&place, span.start, span.end) {
        let run = run_at(known.start);
        let from = view.index_at(c, known.start)?.clamp(run.start, run.end);
        let to = view.index_at(c, known.end)?.clamp(from, run.end);

        // It comes in with a level only where the run it is in began before the span.
        let mut level = before.filter(|_| known.start == span.start && run == run_at(tick_before));
        out.turn(known.start, level);
        walk(view, c, &runs, from..to, |first, values, some| {
            for (i, at) in (first..).zip(some) {
                let now = reached(value(values, at));
                if now.is_none() || now == level {
                    continue;
                }
                match level {
                    None => out.turn(runs.tick(i), now),
                    Some(_) => out.edge(runs.tick(i))?,
                }
                level = now;
            }
            Ok(true)
        })?;
        if known.end < span.end {
            out.turn(known.end, None);
        }
    }
    Ok(out)
}
