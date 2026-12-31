//! An analog channel's edges between two thresholds.

use std::ops::Range;

use escapement_tickwave_look::thresholds::Thresholds;
use escapement_tickwave_look::{Crossing, Crossings, Tails};
use escapement_tickwave_view::{Error, Recording};

use crate::edges::Levels;
use crate::held::NEVER;

/// Reads analog channel `c`'s edges over `span`. A read of part of a channel gives what the read
/// of all of it gives there.
pub fn read(view: &Recording, c: usize, span: Range<i64>, at: Thresholds) -> Result<Levels, Error> {
    let tails = Tails::default();
    let crossings = Crossings::new(view, c, at, &tails, &NEVER)?;
    let mut out = Levels::new(span.clone(), crossings.comes_in(span.start)?);
    out.turn(span.start, None);
    crossings.each(&span, &mut |c| {
        match c {
            Crossing::Edge(e) => out.edge(e.tick)?,
            Crossing::Known { tick, high } => out.turn(tick, Some(high)),
            Crossing::Unknown { tick } => out.turn(tick, None),
        }
        Ok(())
    })?;
    Ok(out)
}
