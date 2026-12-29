//! The persistence views on a recording or a capture, as Save writes them into the sidecar.

use escapement_tickwave_format::annotations::persistence::{Anchor, Persistence, SpanOf};
use escapement_tickwave_format::annotations::{self, Included};
use escapement_tickwave_format::edit::{self, Op};
use escapement_tickwave_format::header::Header;
use escapement_tickwave_present::persistence::{Filed, written};
use serde_json::Value;

use super::{Axis, Opens, rescale, window_in};

const KEPT: &str = "It keeps your persistence views.";

/// Every view the sidecar is to have, by the names in the file Save writes.
#[derive(Clone, Debug, PartialEq)]
pub struct Laid {
    pub tables: Vec<Persistence>,
    /// The axis their times are on.
    pub on: Axis,
    /// How many are left out, as Save leaves out what they are of.
    pub left_out: usize,
}

impl Laid {
    /// These over a recording `length` ticks long whose axis is `to`.
    pub fn over(&self, to: Axis, length: i64) -> Vec<Persistence> {
        let tables = self.tables.iter();
        tables.map(|t| moved(t, self.on, to, length)).collect()
    }
}

/// `table`, whose times are on `from`, over a recording `length` ticks long whose axis is `to`. The
/// part it looks at is what of that the recording holds, or all of it where that's nothing.
fn moved(table: &Persistence, from: Axis, to: Axis, length: i64) -> Persistence {
    let mut table = table.clone();
    let ticks = |t: i64| rescale(t, from.timebase, to.timebase);
    let (start, end) = table.around;
    table.around = (ticks(start).min(0), ticks(end).max(1));
    if let Some(SpanOf::Ticks { start, end }) = table.span {
        table.span = window_in(&(start..end), from, to, length).map(|w| SpanOf::Ticks {
            start: w.start,
            end: w.end,
        });
    }
    table
}

/// `table` with each channel called as `channel` names it, where that keeps all it is taken by, and
/// `decoder` keeps the one of an item; without the rows whose channel goes. None where none is left.
pub fn named(
    table: &Persistence,
    channel: impl Fn(&str) -> Option<String>,
    decoder: impl Fn(&str) -> bool,
) -> Option<Persistence> {
    let anchor = |at: &Anchor| match at {
        Anchor::Edge { channel: c, edge } => Some(Anchor::Edge {
            channel: channel(c)?,
            edge: *edge,
        }),
        Anchor::Decoded { analysis, .. } => decoder(analysis).then(|| at.clone()),
        _ => Some(at.clone()),
    };
    let mut table = table.clone();
    table.anchor = anchor(&table.anchor)?;
    if let Some(paint) = &mut table.paint {
        paint.channel = channel(&paint.channel)?;
    }
    table.traces = (table.traces.into_iter())
        .filter_map(|mut t| {
            t.channel = channel(&t.channel)?;
            t.anchor = match &t.anchor {
                Some(own) => Some(anchor(own)?),
                None => None,
            };
            Some(t)
        })
        .collect();
    (!table.traces.is_empty()).then_some(table)
}

/// Each `[[persistence]]` table's id, in the order of `hand`.
fn ids(hand: &str) -> Vec<Option<String>> {
    let read = annotations::hand_keys(hand).unwrap_or_default();
    let tables = read.get("persistence").and_then(Value::as_array);
    let id = |t: &Value| Some(t.get("id")?.as_str()?.to_owned());
    tables.into_iter().flatten().map(id).collect()
}

impl Opens {
    /// `hand`, the sidecar of the recording `header` describes, with the persistence views there are
    /// now in place of its own, and what Save says of that.
    pub fn laid_in(
        &self,
        hand: &str,
        included: &[Included<'_>],
        header: &Header,
    ) -> Result<(String, Option<String>), String> {
        let Some(laid) = &self.laid else {
            return Ok((hand.to_owned(), None));
        };
        let tables = laid.over(Axis::of(header.timebase, &header.sources), header.length);
        let filed = Filed {
            ids: ids(hand),
            kept: annotations::persistences(hand, included, header).0,
        };
        let left_out = match laid.left_out {
            0 => None,
            1 => Some("Left out: 1 persistence view of what isn't kept.".to_owned()),
            n => Some(format!(
                "Left out: {n} persistence views of what isn't kept."
            )),
        };
        let Some(out) = written(&tables, &filed, header.timebase)? else {
            return Ok((hand.to_owned(), left_out));
        };
        let hand = edit::edit(hand, &Op::Persistence { tables: out }).map_err(|e| e.to_string())?;
        let kept = (!tables.is_empty()).then(|| KEPT.to_owned());
        let said: Vec<String> = kept.into_iter().chain(left_out).collect();
        Ok((hand, (!said.is_empty()).then(|| said.join(" "))))
    }

    /// As `laid_in`, of a sidecar written with the recording: where the views can't go into it, it's
    /// `hand` as it was, and Save says why.
    pub fn laid_or_said(
        &self,
        hand: String,
        included: &[Included<'_>],
        header: &Header,
    ) -> (String, Option<String>) {
        let laid = self.laid_in(&hand, included, header).and_then(|laid| {
            annotations::resolve(&laid.0, included, header, None)
                .map(|_| laid)
                .map_err(|why| why.join("; "))
        });
        laid.unwrap_or_else(|why| {
            let said = format!("The persistence views couldn't be kept: {why}");
            (hand, Some(said))
        })
    }
}
