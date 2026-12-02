//! Where a track lays an analysis's items, and which stretches of a wire a decode paints by who
//! drives them: the same in every view that draws a track.

use std::collections::BTreeMap;
use std::ops::Range;

use escapement_tickwave_decode::recipe::Input;
use escapement_tickwave_decode::{Definition, Element, Id, Item, KindId, Schema, Tick};
use escapement_tickwave_view::format::mapping::Mapping;

use crate::Density;

/// The lanes of a track's rows as its items are laid on them, in time order: each item takes the
/// first lane of its kind's row whose last item ends at or before its start, in axis ticks. An
/// instant takes its tick, so two instants at one tick take two lanes. A box is at least a point
/// wide and may reach over the next item's start: only items that overlap in time take another
/// lane.
pub struct Lanes<'r> {
    rows: &'r [Range<usize>],
    /// Where each lane's last item ends.
    ends: Vec<f64>,
}

impl<'r> Lanes<'r> {
    /// The `lanes` of a schema's layout, each kind's row its range of them in `rows`
    /// (`Schema::layout`), none taken yet.
    #[inline]
    pub fn new(lanes: usize, rows: &'r [Range<usize>]) -> Self {
        Self {
            rows,
            ends: vec![f64::NEG_INFINITY; lanes],
        }
    }

    /// The lanes of kind `kind`'s row: the first lane alone for a kind the schema doesn't lay out.
    #[inline]
    pub fn row(&self, kind: KindId) -> Range<usize> {
        (self.rows.get(usize::from(kind.0))).map_or(0..1, Clone::clone)
    }

    /// The lane an item of kind `kind` from `start` to `end` (axis ticks) takes; None where every
    /// lane of its row holds an item it overlaps, which a track marks as overflow.
    #[inline]
    pub fn place(&mut self, kind: KindId, start: f64, end: f64) -> Option<usize> {
        let lane = (self.row(kind)).find(|&l| self.ends.get(l).is_some_and(|&e| e <= start))?;
        self.ends[lane] = end.max(start + 1.0);
        Some(lane)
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
    use escapement_tickwave_decode::{Observation, Span};

    /// The narrowest cell decides, wherever it lies: a write's data whose first cell runs long,
    /// as after a turnaround held, has 31 cells a quarter of it.
    #[test]
    fn the_narrowest_cell_is_the_least_of_them_not_the_first() {
        let cell = |start, end| Element::new(1, Observation::Wire(start), Span { start, end });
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
        let (swd, cjtag, jtag, adi) = (
            swd::definition(),
            cjtag::definition(),
            jtag::definition(),
            adiv5::adi_definition(),
        );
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
