//! Where along the recording lies what a view is taken at (`Marks`), whatever part of it the view
//! looks at: the marks along the top of its strip.

use std::collections::BTreeMap;
use std::ops::Range;

use escapement_tickwave_present::persistence::Anchor;
use escapement_tickwave_view::Error;
use escapement_tickwave_view::format::annotations::persistence::Edge;
use escapement_tickwave_view::persistence::Persistence;

use crate::viewer::{Alone, Viewer, insist};

/// How many equal parts of the recording are told apart: more than a strip has columns.
const PARTS: i64 = 2048;

/// What marks are of, by which they are found anew: what the view is taken at, as a table's text
/// gives it, and how the recording was read.
type Of = (String, (u64, u64, Vec<(usize, i64)>));

#[derive(Default)]
pub(super) struct Marks {
    of: Option<Of>,
    at: Vec<i64>,
    /// How far a wire was asked for, and the thread that reads it.
    asked: i64,
    reading: Option<Alone<i64>>,
    /// What of a decode's feed was taken: the feed, and how many of its posts.
    fed: (u64, usize),
}

impl Marks {
    pub fn at(&self) -> &[i64] {
        &self.at
    }

    /// Takes in what was found since the last frame of a view at `anchor`, which `table` resolves:
    /// a wire's edges as a thread finds them, the notes of its kind among `spans`, or what a decode
    /// fed the view's fold. That is what the view looks at alone, so it adds to what was found
    /// before the view looked elsewhere.
    pub fn follow(
        &mut self,
        viewer: &Viewer,
        anchor: &Anchor,
        table: Option<&Persistence>,
        spans: &BTreeMap<String, Vec<(i64, i64)>>,
    ) {
        let of = (anchor.to_string(), viewer.read_as());
        if self.of.as_ref() != Some(&of) {
            *self = Self {
                of: Some(of),
                ..Self::default()
            };
        }
        let facts = viewer.facts();
        let per = (facts.length / PARTS).max(1);
        let mut found = Vec::new();
        match anchor {
            Anchor::Edge { channel, edge } => {
                if let Some(reading) = &self.reading {
                    let ended;
                    (found, ended) = reading.take();
                    self.reading.take_if(|_| ended);
                } else if self.asked < facts.length
                    && let Some(c) = facts.channels.iter().position(|c| c.name == *channel)
                {
                    let ask = self.asked..facts.length;
                    self.asked = facts.length;
                    self.reading = Some(edges(viewer, (c, *edge), ask, per));
                }
            }
            Anchor::Kind { kind } => {
                self.at.clear();
                found.extend(
                    spans
                        .get(kind)
                        .into_iter()
                        .flatten()
                        .map(|(start, _)| *start),
                );
            }
            _ => {
                if let Some(table) = table {
                    viewer.fold_fed(table, &mut self.fed, &mut |start| found.push(start));
                }
            }
        }
        if !found.is_empty() {
            self.at.extend(found);
            self.at.sort_unstable();
            self.at.dedup_by_key(|t| *t / per);
        }
    }
}

/// Finds the parts of `within`, `per` long each, that an `edge` of channel `c` lies in: a tick of
/// each, that of the edge itself where it is the only one.
fn edges(viewer: &Viewer, (c, edge): (usize, Edge), within: Range<i64>, per: i64) -> Alone<i64> {
    viewer.alone(move |recording, cancel, give| {
        for from in within.clone().step_by(per as usize) {
            let to = from.saturating_add(per).min(within.end);
            let part = || match recording.edge_count(c, from, to, cancel)? {
                1 => {
                    let (high, ticks) = recording.edges(c, from, to, cancel)?;
                    let ours = edge == Edge::Either || high == (edge == Edge::Fall);
                    Ok(ticks.first().copied().filter(|_| ours))
                }
                // Of two, one is a rise.
                n => Ok((n > 1).then_some(from + (to - from) / 2)),
            };
            match insist(cancel, &|_| {}, part) {
                Ok(at) => at.into_iter().for_each(give),
                Err(Error::Cancelled) => return,
                // What can't be read has no mark.
                Err(_) => {}
            }
        }
    })
}
