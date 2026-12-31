//! What one analysis draws over a window: its items on their lanes, or how many of them start in
//! each column where they would crowd.

use super::{Columns, Key, joined, parts_of, tick};
use escapement_tickwave_decode::{Id, Item, KindDecl, Tick};
use escapement_tickwave_present::decoding::Lane;
use escapement_tickwave_present::decoding::Running;
use escapement_tickwave_present::wrong::Wrong;
use escapement_tickwave_present::{
    Kept, Lanes, SAID_APART, Said, candidates, condition, driver_paint, heading, hover, label,
    said_in_row, summary_rows,
};
use escapement_tickwave_view::format::model::Ratio;
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;
use std::ops::Range;

/// What an answer draws its analyses over.
pub(super) struct Over<'a> {
    pub window: &'a Range<i64>,
    /// How wide it is drawn, in points.
    pub width: f32,
    pub columns: &'a Columns,
    /// The least width a sequence's cell takes for its value to show, in points.
    pub bit: f64,
    /// Only the row that stands for the decoder, and the errors that happened to nothing in it.
    pub lead: bool,
}

impl Over<'_> {
    /// What analysis `k` of `r` draws, `wrong` what its errors happened to; its items on the lanes
    /// they took in `kept`, where they are in it.
    pub fn lane(&self, r: &Running, k: usize, wrong: &Wrong, kept: &mut Kept) -> Json {
        let lane = &r.lanes[k];
        let src = r.source(k, self.window);
        let axis = |t: Tick| lane.map.axis_saturating(t);
        let lost: Vec<[f64; 2]> = (src.lost.iter())
            .map(|l| [axis(l.start) as f64, axis(l.end) as f64])
            .collect();
        let stopped = src
            .stopped
            .map(|s| json!({"at": axis(s.at) as f64, "said": r.stop_tip(k, s)}));
        let mut out = json!({
            "analysis": k,
            "settled": tick(src.settled).map(|_| axis(src.settled) as f64),
            "lost": lost,
            "stopped": stopped,
            "provisional": src.provisional,
            "skipped": r.skipped.get(lane.root).is_some_and(Option::is_some),
            "waits": r.waits_for(k),
        });
        let drawing = Drawing {
            lane,
            items: src.items,
            wrong,
            is_error: &|i| r.is_error(k, src.items, i),
            settled: src.settled,
            provisional: src.provisional,
            tb: r.recording.timebase(),
            per: (self.window.end - self.window.start) as f64 / f64::from(self.width),
            bit: self.bit,
            parts: !self.lead,
        };
        if src.counted(self.window, self.width) {
            self.counted(&mut out, r, k, &drawing, kept);
            return out;
        }
        let meeting: Vec<&Item> = (src.density)
            .meeting(src.items, &lane.map, self.window, src.settled)
            .filter(|i| !self.lead || drawing.leads(i))
            .collect();
        out["items"] = drawing.laid(&meeting, src.items, kept);
        let said = drawing.said(&meeting);
        if !said.is_empty() {
            out["said"] = Json::Array(said);
        }
        let paint = driver_paint(
            &lane.schema,
            src.items,
            src.density,
            &lane.map,
            self.window,
            self.width,
        );
        let paint: Vec<[f64; 3]> = (paint.into_iter())
            .map(|d| [f64::from(d.role), d.span.start as f64, d.span.end as f64])
            .collect();
        out["paint"] = json!(paint);
        out
    }

    /// A crowded analysis's rows into `out`: those of summary kinds as items, from its summaries,
    /// where few enough meet the window, beside the counts of the others.
    fn counted(
        &self,
        out: &mut Json,
        r: &Running,
        k: usize,
        drawing: &Drawing<'_>,
        kept: &mut Kept,
    ) {
        let (lane, w) = (&r.lanes[k], self.window);
        let src = r.source(k, w);
        let summaries = r.summaries_of(k).map(|s| s.items());
        let drawn = summaries.map(|s| {
            let reach = r.summary_reach(k);
            summary_rows(
                &lane.schema,
                s,
                &reach,
                &lane.map,
                w,
                self.width,
                src.settled,
            )
        });
        let drawn = drawn.unwrap_or_default();
        let (_, rows) = lane.schema.layout();
        let mut answered = vec![];
        for (r, &n) in src.density.rows().iter().enumerate() {
            if drawn.rows.contains(&n) || (self.lead && n != lane.schema.lead) {
                continue;
            }
            let scale = src.density.row_scale(r, self.columns.per);
            let Some((_, lanes)) = (lane.schema.kinds.iter().zip(&rows)).find(|(k, _)| k.row == n)
            else {
                continue;
            };
            let (counts, marked): (Vec<u64>, Vec<u64>) = (0..self.columns.count)
                .map(|c| {
                    let x0 = self.columns.x0 + c as f64 * self.columns.per;
                    let a = x0.floor() as i64;
                    let b = ((x0 + self.columns.per).floor() as i64).max(a + 1);
                    src.density.row_count(r, scale, a, b)
                })
                .unzip();
            // A row with nothing in the window is left out.
            if counts.iter().chain(&marked).any(|&n| n > 0) {
                answered.push(json!({
                    "lane": lanes.start,
                    "lanes": lanes.len(),
                    "counts": counts,
                    "marked": marked,
                }));
            }
        }
        out["density"] = joined(json!({}), [("rows", Json::Array(answered))]);
        if let (false, Some(store)) = (drawn.rows.is_empty(), summaries) {
            let items: Vec<&Item> = (drawn.items.iter().copied())
                .filter(|i| !self.lead || drawing.leads(i))
                .collect();
            out["items"] = drawing.laid(&items, store, kept);
        } else {
            drawing.laid(&[], src.items, kept);
        }
    }
}

/// What an answer writes one analysis's items with.
struct Drawing<'a> {
    lane: &'a Lane,
    items: &'a BTreeMap<Id, Item>,
    wrong: &'a Wrong,
    /// Whether an item is an error that no reader expects.
    is_error: &'a dyn Fn(&Item) -> bool,
    settled: Tick,
    provisional: bool,
    tb: Ratio,
    /// Ticks a point.
    per: f64,
    bit: f64,
    /// Whether an item gives its parts, for the row under it that draws them.
    parts: bool,
}

impl Drawing<'_> {
    /// Whether `item` is on the row that stands for the decoder, or an error that happened to
    /// nothing there.
    fn leads(&self, item: &Item) -> bool {
        let schema = &self.lane.schema;
        schema
            .kind(item.id.kind)
            .is_some_and(|k| k.row == schema.lead)
            || self.apart(item)
    }

    /// Whether `item` is an error that happened to nothing in the row that stands for the decoder.
    fn apart(&self, item: &Item) -> bool {
        // `wrong` reads a store in the order of its ids, and so gives them.
        self.wrong.apart.binary_search(&item.id).is_ok()
    }

    /// `items` on their lanes, linked fields read from `store`.
    fn laid(&self, items: &[&Item], store: &BTreeMap<Id, Item>, kept: &mut Kept) -> Json {
        let axis = |t: Tick| self.lane.map.axis_saturating(t) as f64;
        let (n, rows) = self.lane.schema.layout();
        let mut laid = Lanes::new(n, &rows);
        let ticks = |i: &&Item| (i.id, axis(i.start), axis(i.end.unwrap_or(self.settled)));
        let ticked: Vec<_> = items.iter().map(ticks).collect();
        let at = kept.lay(&mut laid, &ticked, self.provisional);
        (items.iter().zip(at))
            .map(|(i, &at)| self.item(i, store, at, laid.row(i.id.kind)))
            .collect()
    }

    /// What each row says whose items say their text (`KindDecl::text_in_row`), of `items`: the
    /// widest of those, by which the page tells whether they are too narrow for their own words, and
    /// its stretches. Each is by its first and last item, and has where the item of each character
    /// ends, as the page can draw it over less than the window. An error that happened to nothing on
    /// the row that stands for the decoder parts the text there, where that row has nothing at its time.
    fn said(&self, items: &[&Item]) -> Vec<Json> {
        let schema = &self.lane.schema;
        let axis = |t: Tick| self.lane.map.axis_saturating(t) as f64;
        let (_, lanes) = schema.layout();
        let of_text = (schema.kinds.iter().zip(&lanes)).filter(|(k, _)| k.text_in_row);
        let said = |(kind, lanes): (&KindDecl, &Range<usize>)| {
            let ends = |i: &Item| i.end.unwrap_or(self.settled);
            let on = |i: &Item| schema.kind(i.id.kind).is_some_and(|k| k.row == kind.row);
            let taken =
                |e: &Item| (items.iter()).any(|i| on(i) && i.start < ends(e) && e.start < ends(i));
            let parts = |e: &Item| kind.row == schema.lead && self.apart(e) && !taken(e);
            let row: Vec<(&Item, Range<f64>)> = (items.iter())
                .filter(|i| on(i) || parts(i))
                .map(|&i| (i, axis(i.start)..axis(ends(i))))
                .collect();
            let widths = (row.iter())
                .filter(|(i, _)| schema.kind(i.id.kind).is_some_and(|k| k.text_in_row))
                .map(|(_, at)| at.end - at.start);
            let stretch = |s: Said| {
                let ends: Vec<f64> = s.from.iter().map(|&k| row[k].1.end).collect();
                let key = |k: usize| Key::from(row[k].0.id);
                let (first, last) = (key(s.items.start), key(s.items.end - 1));
                json!({"first": first, "last": last, "text": s.text, "ends": ends})
            };
            let said = said_in_row(schema, &row, SAID_APART * self.per);
            json!({
                "row": lanes.start,
                "widest": widths.fold(0.0, f64::max),
                "stretches": said.into_iter().map(stretch).collect::<Vec<_>>(),
            })
        };
        of_text.map(said).collect()
    }

    /// `item` on its lane `at` of `row`, as the track draws it: its labels, linked fields read from
    /// `store`, its parts, and what went wrong with it.
    fn item(
        &self,
        item: &Item,
        store: &BTreeMap<Id, Item>,
        at: Option<usize>,
        row: Range<usize>,
    ) -> Json {
        let Lane {
            schema,
            labels,
            map,
            ..
        } = self.lane;
        let axis = |t: Tick| map.axis_saturating(t) as f64;
        let texts: Vec<String> = candidates(schema, labels, store, item).collect();
        let first = label(schema, labels, store, item);
        let hover = hover(first, map, Some(self.tb), item, self.provisional);
        let parts = match self.lane.reads {
            None if self.parts => parts_of(schema, map, item, self.per, self.bit),
            _ => vec![],
        };
        let scalars = json!({
            "key": Key::from(item.id),
            "start": axis(item.start),
            "end": axis(item.end.unwrap_or(self.settled)),
            "open": item.end.is_none(),
            "cut": item.cut.map(|c| c.code()),
            "lane": at,
            "row": row.start,
            "condition": condition(item),
        });
        let moved = [
            ("labels", Json::from(texts)),
            ("hover", Json::String(hover)),
            ("parts", Json::Array(parts)),
        ];
        let mut out = joined(scalars, moved);
        if let Some(wrong) = self.wrong_with(item, store) {
            out["wrong"] = wrong;
        }
        out
    }

    /// What went wrong with `item`: the error that happened to it, or that it is one. None where
    /// nothing did.
    fn wrong_with(&self, item: &Item, store: &BTreeMap<Id, Item>) -> Option<Json> {
        let Lane { schema, labels, .. } = self.lane;
        let error = (self.wrong.items.get(&item.id)).and_then(|id| self.items.get(id));
        let Some(error) = error else {
            return (self.is_error)(item)
                .then(|| json!({"both": null, "error": [], "apart": self.apart(item)}));
        };
        let of = |items, item| heading(schema, labels, items, item);
        let both = format!("{}: {}", of(store, item), of(self.items, error));
        let error: Vec<String> = candidates(schema, labels, self.items, error).collect();
        Some(json!({"both": both, "error": error, "apart": false}))
    }
}
