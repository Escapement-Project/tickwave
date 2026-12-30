//! Where a drag that moves or stretches some of a graph's rows puts an edge of theirs on another row's
//! (`Graph::shaping`), and which two those are.

use escapement_tickwave_view::SpanEdges;

use super::*;
use crate::met::{EdgeOf, Met};

/// The edges drawn of some rows, each row's ascending, with its channel.
pub(super) type Edges = Vec<(usize, Vec<i64>)>;

/// An edge of some rows: its row's place among them, and its own in that row.
type At = (usize, usize);

impl Graph<'_> {
    /// The edges drawn of those of the rows `channels` that `moves` names, and of the others. A row
    /// that the reader leaves out has none.
    pub(super) fn edges_of(
        &self,
        (held, channels): (&Held, &[usize]),
        moves: impl Fn(usize) -> bool,
    ) -> [Edges; 2] {
        let pale = self.left_out();
        let kept = channels.iter().filter(|c| !pale.contains(c));
        let (mine, others): (Vec<usize>, Vec<usize>) = kept.partition(|&&c| moves(c));
        [mine, others].map(|rows| {
            let drawn = |c| Some((c, self.drawn_edges(held, c)?));
            rows.into_iter().filter_map(drawn).collect()
        })
    }

    /// The least further move that lands an edge of the rows that `moves` names, moved `by` ticks more
    /// than they are, on an edge of another of the rows `channels` within `px` points across `view`,
    /// and the two that then meet.
    pub(super) fn lands(
        &self,
        drawn: (&Held, &[usize]),
        moves: impl Fn(usize) -> bool,
        by: i64,
        (view, px): (&View, f64),
    ) -> Option<(i64, Met)> {
        let window = Self::snap_window(view);
        let place = |t: i64| {
            let to = t.saturating_add(by);
            window.contains(&to).then_some(to)
        };
        let (edge, to, met) = self.nearest_edge(drawn, moves, place, px * view.per)?;
        Some((to.saturating_sub(edge).saturating_sub(by), met))
    }

    /// The edge of the rows that `moves` names, each put where `place` has it, that lies nearest an
    /// edge of another of the rows `channels`, within `reach` ticks: where it is now, the edge it's
    /// near, and the two as they meet.
    pub(super) fn nearest_edge(
        &self,
        (held, channels): (&Held, &[usize]),
        moves: impl Fn(usize) -> bool,
        place: impl Fn(i64) -> Option<i64>,
        reach: f64,
    ) -> Option<(i64, i64, Met)> {
        let rows = self.edges_of((held, channels), moves);
        let [moved, onto] = nearest(&rows, place, reach)?;
        let shape = self.shape.as_deref()?;
        let edge = |rows: &Edges, (row, k): At| {
            let (channel, ref ticks) = rows[row];
            let of = EdgeOf {
                channel,
                tick: shape.placing(channel).tick(ticks[k]),
                rises: rises(Self::held_spans(held, channel)?, k)?,
            };
            Some((ticks[k], of))
        };
        let ((edge, moved), (to, onto)) = (edge(&rows[0], moved)?, edge(&rows[1], onto)?);
        Some((edge, to, Met { moved, onto }))
    }

    /// `met` in words, each channel by the name its row has.
    pub(super) fn met_words(&self, facts: &Facts, met: &Met) -> String {
        met.words(|c| shown_name(self.names, facts, c))
    }
}

/// Of the edges of the first of `rows`, each put where `place` has it, the one that lies nearest an
/// edge of the second, within `reach` ticks, and that one. Of edges as near, the first wins.
fn nearest(
    [mine, others]: &[Edges; 2],
    place: impl Fn(i64) -> Option<i64>,
    reach: f64,
) -> Option<[At; 2]> {
    let mut best: Option<(u64, [At; 2])> = None;
    for (row, (_, edges)) in mine.iter().enumerate() {
        for (other, (_, theirs)) in others.iter().enumerate() {
            for (k, &edge) in edges.iter().enumerate() {
                let Some(at) = place(edge) else { continue };
                let from = theirs.partition_point(|&t| t < at).saturating_sub(1);
                for (j, &to) in theirs.iter().enumerate().skip(from).take(2) {
                    let d = to.abs_diff(at);
                    if d as f64 <= reach && best.is_none_or(|(least, _)| d < least) {
                        best = Some((d, [(row, k), (other, j)]));
                    }
                }
            }
        }
    }
    best.map(|(_, two)| two)
}

/// Whether the `k`th edge of `spans` goes up.
fn rises(spans: &[SpanEdges], mut k: usize) -> Option<bool> {
    for span in spans {
        if k < span.ticks.len() {
            return Some(span.level == (k % 2 == 1));
        }
        k -= span.ticks.len();
    }
    None
}
