//! Where a track lays an analysis's items, and which stretches of a wire a decode paints by who
//! drives them: the same in every view that draws a track.

use std::collections::BTreeMap;
use std::ops::Range;

use escapement_tickwave_decode::recipe::Input;
use escapement_tickwave_decode::{Definition, Element, Id, Item, KindId, Schema, Tick};
use escapement_tickwave_view::format::mapping::Mapping;

use crate::Density;

/// The lanes of a track's rows as its items are laid on them: each item takes the first lane of
/// its kind's row that holds no item it overlaps, in axis ticks. An instant takes its tick, so two
/// instants at one tick take two lanes. A box is at least a point wide and may reach over the next
/// item's start: only items that overlap in time take another lane.
pub struct Lanes<'r> {
    rows: &'r [Range<usize>],
    /// Where each lane's last item `place` laid ends: it lays them in time order.
    ends: Vec<f64>,
    /// The items `Kept` laid on each lane before those, as the ticks each takes, in time order.
    kept: Vec<Vec<(f64, f64)>>,
}

impl<'r> Lanes<'r> {
    /// The `lanes` of a schema's layout, each kind's row its range of them in `rows`
    /// (`Schema::layout`), none taken yet.
    #[inline]
    pub fn new(lanes: usize, rows: &'r [Range<usize>]) -> Self {
        Self {
            rows,
            ends: vec![f64::NEG_INFINITY; lanes],
            kept: vec![],
        }
    }

    /// The lanes of kind `kind`'s row: the first lane alone for a kind the schema doesn't lay out.
    #[inline]
    pub fn row(&self, kind: KindId) -> Range<usize> {
        (self.rows.get(usize::from(kind.0))).map_or(0..1, Clone::clone)
    }

    /// The lane an item of kind `kind` from `start` to `end` (axis ticks) takes; None where every
    /// lane of its row holds an item it overlaps, which a track marks as overflow. Items are
    /// placed in time order.
    #[inline]
    pub fn place(&mut self, kind: KindId, start: f64, end: f64) -> Option<usize> {
        let end = end.max(start + 1.0);
        let free = |l: usize| self.ends.get(l).is_some_and(|&e| e <= start);
        let lane = match self.kept.is_empty() {
            true => self.row(kind).find(|&l| free(l)),
            // The first item kept on a lane that ends past the start is the only one it may
            // overlap there.
            false => self.row(kind).find(|&l| {
                (self.kept.get(l)).is_some_and(|kept| {
                    let next = kept.partition_point(|&(_, e)| e <= start);
                    free(l) && kept.get(next).is_none_or(|&(s, _)| end <= s)
                })
            }),
        }?;
        self.ends[lane] = end;
        Some(lane)
    }

    /// Lays an item from `start` to `end` (axis ticks) on `lane` ahead of those `place` lays,
    /// where the items kept there before it end by its start; whether it did. Items are kept in
    /// time order.
    fn keep(&mut self, lane: usize, start: f64, end: f64) -> bool {
        if lane >= self.ends.len() {
            return false;
        }
        if self.kept.is_empty() {
            self.kept = vec![Vec::new(); self.ends.len()];
        }
        let kept = &mut self.kept[lane];
        if kept.last().is_some_and(|&(_, e)| e > start) {
            return false;
        }
        kept.push((start, end.max(start + 1.0)));
        true
    }
}

/// The lane each item on a row of more than one lane took when a track last laid its items: so an
/// item keeps its lane while it stays in the window, though the items before it leave. A view keeps
/// one for each analysis it draws.
#[derive(Clone, Debug, Default)]
pub struct Kept {
    /// Each item's start, id and lane, in time order.
    laid: Vec<(f64, Id, usize)>,
    /// The lanes `lay` gives.
    out: Vec<Option<usize>>,
    /// Whether the items laid last were a provisional answer's.
    provisional: bool,
}

impl Kept {
    /// Lays `items`, each its id, start and end in axis ticks, in time order: first each one laid
    /// last time, on the lane it took then where no item kept before it overlaps it there; then the
    /// others, in order, each on the first lane of its row that holds no item it overlaps, the kept
    /// ones included. Each item's lane, in the order given, None where every lane of its row holds
    /// one it overlaps. What it lays on rows of more than one lane is what the next call keeps.
    /// The items on rows of one lane may be left out and laid with `Lanes::place` as they come,
    /// before or after: no lane is kept there, and no other row's items share theirs.
    /// `provisional` says whether they are a provisional answer's: where that differs from the
    /// last call, nothing is kept, as the lanes redraw pale or solid then.
    pub fn lay(
        &mut self,
        lanes: &mut Lanes<'_>,
        items: &[(Id, f64, f64)],
        provisional: bool,
    ) -> &[Option<usize>] {
        if provisional != self.provisional {
            self.laid.clear();
            self.provisional = provisional;
        }
        self.out.clear();
        if lanes.rows.iter().all(|r| r.len() < 2) {
            // No row of more than one lane: nothing to keep.
            self.laid.clear();
            let placed = items
                .iter()
                .map(|&(id, start, end)| lanes.place(id.kind, start, end));
            self.out.extend(placed);
            return &self.out;
        }
        self.out.resize(items.len(), None);
        if !self.laid.is_empty() {
            // Both in time order: the last call's items are walked alongside, each found among
            // those that start where it does.
            let mut k = 0;
            for (i, &(id, start, end)) in items.iter().enumerate() {
                let row = lanes.row(id.kind);
                if row.len() < 2 {
                    continue;
                }
                while self.laid.get(k).is_some_and(|&(s, _, _)| s < start) {
                    k += 1;
                }
                let at = self.laid[k..].iter().take_while(|&&(s, _, _)| s == start);
                let Some(&(_, _, lane)) = at.into_iter().find(|&&(_, was, _)| was == id) else {
                    continue;
                };
                if row.contains(&lane) && lanes.keep(lane, start, end) {
                    self.out[i] = Some(lane);
                }
            }
        }
        for (i, &(id, start, end)) in items.iter().enumerate() {
            if self.out[i].is_none() {
                self.out[i] = lanes.place(id.kind, start, end);
            }
        }
        self.laid.clear();
        for (&(id, start, _), &lane) in items.iter().zip(&self.out) {
            if let Some(lane) = lane.filter(|_| lanes.row(id.kind).len() > 1) {
                self.laid.push((start, id, lane));
            }
        }
        &self.out
    }

    /// Each item laid on a row of more than one lane last time, and its lane.
    pub fn laid(&self) -> impl Iterator<Item = (Id, usize)> + '_ {
        self.laid.iter().map(|&(_, id, lane)| (id, lane))
    }
}

/// Each row of more than one lane, named or not, by its lanes, in lane order: `rows` is each
/// kind's row's lanes, as `Schema::layout` gives them. A track brackets these in its names column.
pub fn spans(rows: &[Range<usize>]) -> Vec<Range<usize>> {
    // As pairs, whose sort the decode module holds already; sorting ranges by their start would
    // add a sort of its own.
    let mut spans: Vec<(usize, usize)> = (rows.iter())
        .filter(|l| l.len() > 1)
        .map(|l| (l.start, l.end))
        .collect();
    spans.sort_unstable();
    spans.dedup();
    spans.into_iter().map(|(start, end)| start..end).collect()
}

/// Whether each of a sequence's cells, by its width on the axis, `fits`: its values fit in its
/// cells only where every one holds its digit, as every cell is drawn at once. It stops at the
/// first that doesn't, so a part too narrow for its digits costs a cell or two. False for no
/// cells.
pub fn every_cell(elements: &[Element], map: &Mapping, fits: impl Fn(f64) -> bool) -> bool {
    let axis = |t: Tick| map.axis_saturating(t) as f64;
    !elements.is_empty() && (elements.iter()).all(|e| fits(axis(e.cell.end) - axis(e.cell.start)))
}

/// The channels a decode paints by who drives them, each with the analysis whose items paint it,
/// by its place among `analyses`: those bound to a shared port of an analysis that reads the
/// wire. `analyses` gives each one's definition and the inputs its table binds.
pub fn painted<'a>(
    analyses: impl IntoIterator<Item = (&'a Definition, &'a [(String, Input)])>,
) -> Vec<(String, usize)> {
    let mut out = vec![];
    for (k, (def, inputs)) in analyses.into_iter().enumerate() {
        for port in def.ports.iter().filter(|p| p.shared) {
            let bound = inputs.iter().find(|(name, _)| port.name == name.as_str());
            if let Some((_, Input::Channel(c))) = bound {
                out.push((c.clone(), k));
            }
        }
    }
    out
}

pub use escapement_tickwave_view::roles::Driven;

/// The spanned fields of the items in `window` (axis ticks) that a role drives, each by its role:
/// how a wire is painted by who drives it. Empty where a track `width` points wide draws the
/// window as density, since its parts are then under a point.
#[inline]
pub fn driver_paint(
    schema: &Schema,
    items: &BTreeMap<Id, Item>,
    density: &Density,
    map: &Mapping,
    window: &Range<i64>,
    width: f32,
) -> Vec<Driven> {
    let mut out = Vec::new();
    if density.crowded(window, width) {
        return out;
    }
    let axis = |t: Tick| map.axis_saturating(t);
    for item in density.driving(items, map, window) {
        for f in &item.fields {
            let (Some(span), Some(d)) = (f.span, f.driver) else {
                continue;
            };
            if usize::from(d.0) >= schema.roles.len() {
                continue;
            }
            let span = axis(span.start)..axis(span.end);
            if span.end <= window.start || span.start >= window.end {
                continue;
            }
            out.push(Driven { role: d.0, span });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_starting_where_a_lanes_last_ends_takes_that_lane_and_one_a_tick_sooner_the_next() {
        let rows = [0..2, 2..3];
        let mut lanes = Lanes::new(3, &rows);
        let k = KindId(0);
        assert_eq!(lanes.place(k, 10.0, 20.0), Some(0));
        assert_eq!(
            lanes.place(k, 20.0, 30.0),
            Some(0),
            "at the end: the same lane"
        );
        assert_eq!(
            lanes.place(k, 29.0, 35.0),
            Some(1),
            "a tick sooner: the next"
        );
        assert_eq!(lanes.place(k, 29.5, 40.0), None, "both lanes overlapped");
        assert_eq!(
            lanes.place(KindId(1), 31.0, 40.0),
            Some(2),
            "another row's lanes"
        );
        assert_eq!(
            lanes.place(KindId(9), 50.0, 60.0),
            Some(0),
            "unlaid out: the first lane"
        );
    }

    #[test]
    fn an_instant_takes_its_tick() {
        let row = 0..2;
        let mut lanes = Lanes::new(2, std::slice::from_ref(&row));
        let k = KindId(0);
        assert_eq!(lanes.place(k, 10.0, 10.0), Some(0));
        assert_eq!(
            lanes.place(k, 10.0, 10.0),
            Some(1),
            "a second instant at the tick"
        );
        assert_eq!(lanes.place(k, 11.0, 11.0), Some(0), "the next tick");
    }
}

#[cfg(test)]
mod kept {
    use super::*;

    /// Items 10 ticks long, 9 apart, so each meets the next as cJTAG's frames do: the `n`th from
    /// `first` on, by its id, start and end.
    fn meeting(first: i64, n: i64) -> Vec<(Id, f64, f64)> {
        (first..first + n)
            .map(|i| {
                (
                    Id::new(KindId(0), i * 9),
                    (i * 9) as f64,
                    (i * 9 + 10) as f64,
                )
            })
            .collect()
    }

    /// Lays `items` on a row of two lanes with `kept`, an exact answer's.
    fn lay(kept: &mut Kept, items: &[(Id, f64, f64)]) -> Vec<Option<usize>> {
        lay_as(kept, items, false)
    }

    /// Lays `items` on a row of two lanes with `kept`, a provisional answer's or not.
    fn lay_as(kept: &mut Kept, items: &[(Id, f64, f64)], provisional: bool) -> Vec<Option<usize>> {
        let row = 0..2;
        let lanes = &mut Lanes::new(2, std::slice::from_ref(&row));
        kept.lay(lanes, items, provisional).to_vec()
    }

    #[test]
    fn an_item_whose_earlier_neighbour_leaves_the_window_keeps_its_lane() {
        let mut kept = Kept::default();
        assert_eq!(lay(&mut kept, &meeting(0, 4)), [0, 1, 0, 1].map(Some));
        assert_eq!(
            lay(&mut Kept::default(), &meeting(1, 3)),
            [0, 1, 0].map(Some),
            "laid afresh, the first in the window takes the first lane"
        );
        assert_eq!(lay(&mut kept, &meeting(1, 3)), [1, 0, 1].map(Some));
    }

    #[test]
    fn one_coming_in_at_the_left_takes_the_other_lane() {
        let mut kept = Kept::default();
        assert_eq!(lay(&mut kept, &meeting(1, 3)), [0, 1, 0].map(Some));
        assert_eq!(lay(&mut kept, &meeting(0, 3)), [1, 0, 1].map(Some));
    }

    /// An open item grown over the next: the next takes the first lane free, as laid afresh.
    #[test]
    fn a_kept_item_whose_lane_is_no_longer_free_takes_the_first_free_one() {
        let mut kept = Kept::default();
        let (x, y) = (Id::new(KindId(0), 0), Id::new(KindId(0), 6));
        assert_eq!(
            lay(&mut kept, &[(x, 0.0, 5.0), (y, 6.0, 10.0)]),
            [Some(0), Some(0)]
        );
        assert_eq!(
            lay(&mut kept, &[(x, 0.0, 8.0), (y, 6.0, 10.0)]),
            [Some(0), Some(1)]
        );
    }

    /// An answer turning from provisional to exact, or back, is laid afresh: its lanes redraw
    /// then. One that stays either keeps its lanes.
    #[test]
    fn an_answer_turning_provisional_or_exact_is_laid_afresh() {
        let mut kept = Kept::default();
        assert_eq!(
            lay_as(&mut kept, &meeting(0, 4), true),
            [0, 1, 0, 1].map(Some)
        );
        let kept_lanes = [1, 0, 1].map(Some);
        assert_eq!(
            lay_as(&mut kept, &meeting(1, 3), true),
            kept_lanes,
            "provisional, kept"
        );
        let afresh = [0, 1, 0].map(Some);
        assert_eq!(
            lay_as(&mut kept, &meeting(1, 3), false),
            afresh,
            "turned exact"
        );
        assert_eq!(
            lay_as(&mut kept, &meeting(2, 2), false),
            [1, 0].map(Some),
            "exact, kept"
        );
        let back = lay_as(&mut kept, &meeting(2, 2), true);
        assert_eq!(back, [0, 1].map(Some), "turned provisional again");
    }

    /// Only the last call's items are kept: a window with none of them in common lays afresh.
    #[test]
    fn a_window_with_no_item_in_common_with_the_last_is_laid_afresh() {
        let mut kept = Kept::default();
        lay(&mut kept, &meeting(0, 4));
        lay(&mut kept, &meeting(10, 2));
        assert_eq!(lay(&mut kept, &meeting(1, 3)), [0, 1, 0].map(Some));
    }
}

#[cfg(test)]
mod rows {
    use super::*;

    /// Each row of more than one lane once, in lane order, however many kinds share it; a row of
    /// one lane not.
    #[test]
    fn spans_are_the_rows_of_more_than_one_lane() {
        // Kinds 2 and 4 share lanes 1 to 3, kind 1 takes 5 and 6; kinds 0 and 3 a lane each.
        let rows = [0..1, 5..7, 1..4, 4..5, 1..4];
        assert_eq!(spans(&rows), [1..4, 5..7]);
        assert_eq!(spans(&[0..1, 1..2]), []);
    }
}

#[cfg(test)]
mod cells {
    use super::*;
    use escapement_tickwave_decode::Span;

    /// The narrowest cell decides, wherever it lies: a write's data whose first cell runs long,
    /// as after a turnaround held, has 31 cells a quarter of it.
    #[test]
    fn the_narrowest_cell_is_the_least_of_them_not_the_first() {
        let cell = |start, end| Element {
            at: start,
            cell: Span { start, end },
            value: 1,
        };
        let cells: Vec<Element> = std::iter::once(cell(0, 80))
            .chain((0..31).map(|i| cell(80 + i * 20, 100 + i * 20)))
            .collect();
        let at_least = |least: f64| every_cell(&cells, &Mapping::IDENTITY, |w| w >= least);
        assert!(at_least(20.0));
        assert!(!at_least(20.5), "the first cell holds it, the others don't");
        assert!(!every_cell(&[], &Mapping::IDENTITY, |_| true), "no cells");
    }
}

#[cfg(test)]
mod paint {
    use super::*;
    use escapement_tickwave_decode::{FieldDecl, FieldId, FieldType, KindDecl, Role, Span, Value};

    /// A thousand items a tick apart, each a field driven by role 0 over its tick.
    fn driven() -> (Schema, BTreeMap<Id, Item>) {
        let schema = Schema::new(vec![
            KindDecl::new("x").with_fields(vec![FieldDecl::new("b", FieldType::Bool)]),
        ])
        .with_roles(["probe"]);
        let items = (0..1000)
            .map(|t| {
                let mut item = Item::new(Id::new(KindId(0), t * 10), t * 10);
                item.end = Some(t * 10 + 5);
                let mut f = escapement_tickwave_decode::Field::new(FieldId(0), Value::Bool(true));
                (f.span, f.driver) = (
                    Some(Span {
                        start: t * 10,
                        end: t * 10 + 5,
                    }),
                    Some(Role(0)),
                );
                item.fields = vec![f];
                (item.id, item)
            })
            .collect();
        (schema, items)
    }

    /// Where a track draws the window as density, its parts are under a point: no paint.
    #[test]
    fn a_crowded_window_paints_nothing_and_one_drawn_apart_its_driven_fields() {
        let (schema, items) = driven();
        let map = Mapping::IDENTITY;
        let density = Density::of(&schema, &items, &map, |_| false);
        let window = 0..10_000;
        assert_eq!(
            driver_paint(&schema, &items, &density, &map, &window, 200.0),
            []
        );
        let paint = driver_paint(&schema, &items, &density, &map, &window, 100_000.0);
        assert_eq!(paint.len(), 1000);
        assert_eq!(
            paint[0],
            Driven {
                role: 0,
                span: 0..5
            }
        );
    }
}

#[cfg(test)]
mod channels {
    use super::*;
    use escapement_tickwave_decoders::{adiv5, cjtag, jtag, swd};

    fn wire(ports: &[(&str, &str)]) -> Vec<(String, Input)> {
        (ports.iter())
            .map(|&(p, c)| (p.to_owned(), Input::Channel(c.to_owned())))
            .collect()
    }

    /// SWD paints the channel on SWDIO and cJTAG the one on TMSC, by whatever name; JTAG, whose
    /// lines each have one driver, paints none; and an analysis stacked on another, none, nor a
    /// shared port bound to another analysis's output.
    #[test]
    fn a_decode_paints_the_channels_on_its_wire_analyses_shared_ports() {
        let decoders = [
            swd::factory(),
            cjtag::factory(),
            jtag::factory(),
            adiv5::adi_factory(),
        ];
        let [swd, cjtag, jtag, adi] = decoders.map(|f| f.definition().clone());
        let swd_in = wire(&[("SWCLK", "CLK"), ("SWDIO", "DATA")]);
        let cjtag_in = wire(&[("TCKC", "TCKC"), ("TMSC", "TMSC")]);
        let jtag_in = wire(&[
            ("TCK", "TCK"),
            ("TMS", "TMS"),
            ("TDI", "TDI"),
            ("TDO", "TDO"),
        ]);
        let analysis = |port: &str, of: &str| (port.to_owned(), Input::Analysis(of.to_owned()));
        let stacked = [analysis("clocks", "cjtag")];
        let reads = [analysis("transfers", "swd")];
        let swd_on = [analysis("SWCLK", "cjtag"), analysis("SWDIO", "cjtag")];
        let analyses = [
            (&*jtag, &jtag_in[..]),
            (&*swd, &swd_in[..]),
            (&*adi, &reads[..]),
            (&*cjtag, &cjtag_in[..]),
            (&*jtag, &stacked[..]),
            (&*swd, &swd_on[..]),
        ];
        assert_eq!(
            painted(analyses),
            [("DATA".to_owned(), 1), ("TMSC".to_owned(), 3)]
        );
    }
}
