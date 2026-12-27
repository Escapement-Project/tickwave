//! A decode's tracks under the rows, as the web view draws them (web/src/render/decoded.ts): one an
//! analysis, each the lanes its schema's layout gives, and under a wire analysis's, the rows of its
//! items' parts and bits.
//! Where its items crowd the window, each row draws where they start, at the band's opacity for
//! their rate, its conditions marked along its top, and each bits row where the items start whose
//! parts it draws; else each item is a box with the fullest label that fits
//! (`present::first_fitting`), on the lane `present::Lanes` lays it on, and its parts and bits in
//! their bits row. What a track
//! draws is what the web's decode worker answers it (crates/decode-wasm's `Session::answer_of`),
//! from the same calls on `present`, once the decode has run to the recording's end: an image has
//! nothing provisional and nothing left to decode.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use escapement_tickwave_decode::recipe::{self, Recipe, Registry, Stop};
use escapement_tickwave_decode::{ElementType, Item, Schema, SeqId, Tick};
use escapement_tickwave_present::decoding::cite::{Aliased, Cited};
use escapement_tickwave_present::decoding::{
    Asked, BindFailure, DecodeOptions, Lane, Running, Source,
};
use escapement_tickwave_present::{
    Kept, Lanes, candidates, condition, every_cell, first_fitting, part_texts, summary_rows,
};
use escapement_tickwave_view::Recording;
use escapement_tickwave_view::format::annotations::roles::Role;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::shade;

use crate::Error;
use crate::plot::{LABEL_PX, Layout, View, WASH};
use crate::scene::{Item as Drawn, Paint};
use crate::text::{Face, Text, fit_name, least_room};

/// A lane's height, as egui's track's, and a row's that draws nothing over the window: its name's.
pub(crate) const LANE: f64 = 24.0;
const SLIM: f64 = 14.0;
/// The gap above the tracks, under the rows.
pub(crate) const TRACKS_GAP: f64 = 4.0;
/// Room in a box around its label, and above and below it in its lane.
const PAD: f64 = 3.0;
/// The names column's room between a track's name and its rows' names.
const NAME_GAP: f64 = 12.0;
/// How far left of the plot a row drawn in more than one lane has its bracket.
const BRACKET: f64 = 4.0;
/// How far right of the names column's left a track's name starts.
const NAME_LEFT: f64 = 6.0;
/// The opacity of a part's fill in its driver's colour.
const PART: f64 = 0.18;

/// A track as it lays out before its window is decoded: its analysis's name, its lanes, the rows
/// under them that draw its items' parts, each named row by its first lane, each row's lanes, and
/// its decoder's roles, by the place a part names.
pub(crate) struct Spec {
    pub name: String,
    pub lanes: usize,
    /// The names of the rows that draw its items' parts and bits: none for a stacked analysis's.
    bits: Vec<String>,
    /// Which of those draws the items' of each row, by the row's first lane.
    bits_of: BTreeMap<usize, usize>,
    names: Vec<(usize, String)>,
    rows: Vec<Range<usize>>,
    pub roles: Vec<String>,
}

impl Spec {
    fn of(lane: &Lane) -> Self {
        let (lanes, rows) = lane.schema.layout();
        let wire = lane.reads.is_none();
        let bits = lane.schema.bits_rows().filter(|_| wire);
        let of = (lane.schema.kinds.iter().zip(&rows))
            .filter_map(|(k, lanes)| Some((lanes.start, lane.schema.bits_row(k.row)?)));
        Spec {
            name: lane.name.clone(),
            lanes,
            bits: bits.map(str::to_owned).collect(),
            bits_of: of.filter(|_| wire).collect(),
            names: named_rows(&lane.schema, &rows),
            rows: distinct(rows),
            roles: lane.schema.roles.iter().map(|r| r.to_string()).collect(),
        }
    }

    /// Where its lanes lie while it draws `answer`. A view keeps every lane a row may take, so that
    /// nothing moves as the reader pans; a still figure's row takes the lanes that hold an item of
    /// its, one for its counts, and where it draws nothing the room of its name.
    pub fn place(&self, answer: &Answer) -> Place {
        let mut heights = vec![0.0; self.lanes];
        for row in &self.rows {
            heights[row.start] = SLIM;
        }
        let mut bits = vec![SLIM; self.bits.len()];
        let mut drawn = |row: &usize| {
            if let Some(&b) = self.bits_of.get(row) {
                bits[b] = LANE;
            }
        };
        for row in answer.counted.iter().flat_map(|(_, rows)| rows) {
            heights[row.lane] = LANE;
            if row.counts.iter().any(|&n| n > 0) {
                drawn(&row.lane);
            }
        }
        for item in &answer.items {
            heights[item.lane.unwrap_or(item.row)] = LANE;
            if item.lane.is_some() && !item.parts.is_empty() {
                drawn(&item.row);
            }
        }
        let mut height = 0.0;
        let lanes = (heights.into_iter().chain(bits))
            .map(|h| {
                height += h;
                (height - h, h)
            })
            .collect();
        Place { lanes, height }
    }

    /// Its named rows by first lane, and the rows that draw its items' parts.
    fn named(&self) -> Vec<(usize, &str)> {
        let rows = (self.names.iter()).map(|(lane, name)| (*lane, name.as_str()));
        let bits = self.bits.iter().map(String::as_str);
        rows.chain((self.lanes..).zip(bits)).collect()
    }

    /// The names column it needs: its name, then its rows' names. A bits row's name sits in a lane
    /// of its own, under the name, so it needs no room beside it (decoded.ts's `trackGutter`).
    pub fn gutter(&self, text: &Text) -> f64 {
        let measure = |t: &str| f64::from(text.width(Face::Text500, LABEL_PX as f32, t));
        let rows = (self.names.iter()).fold(0.0, |w: f64, (_, n)| w.max(measure(n) + NAME_GAP));
        let bits = (self.bits.iter()).fold(0.0, |w: f64, n| w.max(measure(n)));
        (measure(&self.name) + rows).max(bits)
    }
}

/// Where a track's lanes lie under its top, each its top and its height, its bits rows' last. A
/// lane it draws nothing in has no height.
pub(crate) struct Place {
    lanes: Vec<(f64, f64)>,
    pub height: f64,
}

/// Each row's lanes once, in order: `rows` is each kind's row's, as `Schema::layout` gives them.
fn distinct(mut rows: Vec<Range<usize>>) -> Vec<Range<usize>> {
    rows.sort_unstable_by_key(|r| r.start);
    rows.dedup();
    rows
}

/// Each row its schema names, by the first lane it takes, in lane order.
fn named_rows(schema: &Schema, rows: &[Range<usize>]) -> Vec<(usize, String)> {
    let mut named: Vec<(usize, String)> = (schema.kinds.iter().zip(rows))
        .filter_map(|(k, lanes)| Some((lanes.start, schema.rows.get(k.row)?.to_string())))
        .collect();
    named.sort_unstable();
    named.dedup();
    named
}

/// A recording's `[[decode]]` tables bound over it, for a render to draw their tracks from
/// (`render_with`): one decode that a caller also finds a decoded item's span in.
pub struct Decode {
    pub(crate) running: Running,
    pub(crate) specs: Vec<Spec>,
}

impl Decode {
    /// Binds `rec`'s `[[decode]]` tables through `registry`, but for those that don't bind
    /// (`left_out`), its forward pass not yet run; None where it has none, or its sidecar doesn't
    /// read. Given the `window` the render draws, the
    /// pass counts its items only there and its own width either side; without it, over the whole
    /// recording. The pass resolves the decoded item `citation` names as it runs, for `item`.
    pub fn bind(
        rec: &Arc<Recording>,
        registry: &Registry,
        window: Option<&Range<i64>>,
        citation: Option<&str>,
    ) -> Result<Option<Self>, Error> {
        let tables = match rec.analyses() {
            Ok((tables, _)) if !tables.is_empty() => tables,
            _ => return Ok(None),
        };
        let recipe = Recipe::from_tables(&tables).map_err(|e| Error::Decode(e.to_string()))?;
        let held = Arc::clone(rec);
        let open = move || -> Result<Arc<Recording>, BindFailure> { Ok(Arc::clone(&held)) };
        // One window: an overview's finest level counts it as the ladder would. A column at the
        // window's edge reaches past it, as do the spans a decode counts to choose how it draws.
        let options = DecodeOptions {
            ladders: false,
            tally_within: window.map(|w| {
                let width = w.end.saturating_sub(w.start);
                w.start.saturating_sub(width)..w.end.saturating_add(width)
            }),
            ..DecodeOptions::default()
        };
        let mut running = Running::bind(&open, registry, &recipe, &options)
            .map_err(|e| Error::Decode(e.to_string()))?;
        if let Some(c) = citation {
            running.watch(c);
        }
        let specs = running.lanes.iter().map(Spec::of).collect();
        Ok(Some(Decode { running, specs }))
    }

    /// Why each analysis that isn't bound was left out: a render draws the rest, and its caller
    /// says these.
    pub fn left_out(&self) -> impl Iterator<Item = &str> {
        self.running.left_out()
    }

    /// The first analysis whose chain the decode record doesn't give whole, so that `run`
    /// decodes it from the recording's start; None where the record gives every one.
    pub fn from_start(&self) -> Option<&str> {
        let r = &self.running;
        (0..r.lanes.len())
            .find(|&k| !r.held(k))
            .map(|k| r.lanes[k].name.as_str())
    }

    /// Each decoder that broke a rule and was stopped before axis tick `to`, once `run` has run.
    pub fn stops(&self, to: i64) -> Vec<Stop> {
        let r = &self.running;
        let analyses = r.lanes.iter().map(|l| (l.id, l.map));
        let mut stops = recipe::stops(&r.host, analyses, r.recording.timebase(), |_| true);
        stops.retain(|s| s.at < to);
        stops
    }

    /// Runs the forward pass to its end.
    pub fn run(&mut self, cancel: &AtomicBool) -> Result<(), Error> {
        settle(&mut self.running, cancel)
    }

    /// Whether it was bound over `rec`.
    pub(crate) fn over(&self, rec: &Arc<Recording>) -> bool {
        Arc::ptr_eq(&self.running.recording, rec)
    }

    /// The span of the decoded item `id` names, a sidecar's alias of one or the citation `bind`
    /// was given, once `run` has run. Err where the decode found no item, and why.
    pub fn item(&self, id: &str) -> Result<(i64, Option<i64>), String> {
        let c = (self.running.cites.iter())
            .find(|c| c.alias.id == id)
            .ok_or("neither an alias of the sidecar's nor the citation asked for")?;
        match &c.state {
            Cited::Current { marker, .. } => Ok((marker.start, marker.end)),
            Cited::Pending(why) | Cited::Missing(why) => Err(why.clone()),
        }
    }
}

/// Steps the decode until nothing is left to do.
fn settle(running: &mut Running, cancel: &AtomicBool) -> Result<(), Error> {
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::View(escapement_tickwave_view::Error::Cancelled));
        }
        let did = (running.host.step()).map_err(|e| Error::Decode(running.unread_says(&e)))?;
        let moved = running.after_step();
        if !(did || moved) {
            return Ok(());
        }
    }
}

/// Columns a crowded track counts its items in, in axis ticks: a CSS px each over the window, the
/// first from a multiple of their width (plot.ts's `trackColumns`).
#[derive(Clone, Copy, Debug)]
struct Columns {
    x0: f64,
    per: f64,
    count: usize,
}

impl Columns {
    fn over(window: &Range<i64>, width: f64) -> Self {
        let per = (window.end - window.start) as f64 / width.max(1.0);
        let x0 = (window.start as f64 / per).floor() * per;
        Columns {
            x0,
            per,
            count: ((window.end as f64 - x0) / per).ceil().max(0.0) as usize,
        }
    }
}

/// A row of a crowded track: its first lane, and how many of its items start in each column and how
/// many of those are conditions.
struct Counted {
    lane: usize,
    counts: Vec<u64>,
    marked: Vec<u64>,
}

/// An item as its track draws it, in CSS px: its box's left and right, its row's first lane and
/// the lane it takes (None where every lane of its row holds one it overlaps), whether it is a
/// condition, the label that fits it, and its parts.
struct Boxed {
    cut: bool,
    x0: f64,
    x1: f64,
    row: usize,
    lane: Option<usize>,
    condition: bool,
    label: Option<String>,
    parts: Vec<Part>,
}

/// A spanned field in a bits row, in axis ticks: its driver, by its place among its decoder's
/// roles, what it tries to show, fullest first, and its sequence's elements, each its cell and
/// value, where every cell is wide enough to show one.
struct Part {
    start: f64,
    end: f64,
    role: Option<usize>,
    texts: [String; 3],
    elements: Option<Vec<(f64, f64, String)>>,
}

/// What a track draws over the window.
pub(crate) struct Answer {
    /// Where its input was lost, in axis ticks, and all from where its decoder broke a rule and was
    /// stopped.
    lost: Vec<(i64, i64)>,
    /// Crowded: its rows' counts in `columns`.
    counted: Option<(Columns, Vec<Counted>)>,
    items: Vec<Boxed>,
}

impl Decode {
    /// The sidecar's aliases of decoded items, each as the decode resolved it.
    pub(crate) fn aliases(&self) -> Vec<Aliased> {
        self.running.aliased()
    }

    /// What each track draws over `v`'s window: the decode asked for it, as a view asks for the
    /// window it shows, and settled.
    pub(crate) fn answers(
        &mut self,
        v: &View,
        text: &Text,
        cancel: &AtomicBool,
    ) -> Result<Vec<Answer>, Error> {
        let l = v.layout;
        let window = v.window.clone();
        let width = l.right - l.left;
        let tb = self.running.recording.timebase();
        let asked = Asked {
            window: window.clone(),
            width: width as f32,
            per_second: tb.num() as f64 / tb.den() as f64,
        };
        self.running.ask(&asked).map_err(Error::Decode)?;
        settle(&mut self.running, cancel)?;
        let bit = text.bit(Face::Figures, (LABEL_PX - 1.0) as f32);
        Ok((0..self.running.lanes.len())
            .map(|k| self.answer(k, v, text, bit))
            .collect())
    }

    fn answer(&self, k: usize, v: &View, text: &Text, bit: f64) -> Answer {
        let r = &self.running;
        let lane = &r.lanes[k];
        let window = v.window;
        let l = v.layout;
        let width = l.right - l.left;
        let src = r.source(k, window);
        let map = lane.map;
        let axis = |t: Tick| map.axis_saturating(t);
        let lost = (src.lost.iter())
            .map(|s| (axis(s.start), axis(s.end)))
            .chain(src.stopped.map(|s| (axis(s.at), i64::MAX)))
            .collect();
        let (n_lanes, rows) = lane.schema.layout();
        let mut laid = Lanes::new(n_lanes, &rows);
        let mut kept = Kept::default();
        let ticks = |item: &Item| {
            let end = item.end.unwrap_or(src.settled);
            (item.id, axis(item.start) as f64, axis(end) as f64)
        };
        let per = (window.end - window.start) as f64 / width;
        let boxed = |item: &Item, store, at: Option<usize>, row: Range<usize>| {
            let (_, start, end) = ticks(item);
            let x0 = v.x(start).max(l.left);
            let x1 = (v.x(end).min(l.right)).max(x0 + 1.0);
            let cut = item.cut.is_some() && v.x(end) <= l.right;
            let mut room = x1 - x0 - 2.0 * PAD;
            if cut {
                room -= f64::from(text.width(Face::Text400, LABEL_PX as f32, "/")) + PAD;
            }
            let label = (room > 0.0)
                .then(|| {
                    let labels = candidates(&lane.schema, &lane.labels, store, item);
                    let width = |s: &String| text.width(Face::Text400, LABEL_PX as f32, s);
                    first_fitting(labels, room as f32, |s| s, width)
                })
                .flatten();
            let mut parts = match lane.reads {
                None => parts_of(&lane.schema, &map, item, per, bit),
                Some(_) => vec![],
            };
            parts.retain(|p| v.x(p.end) >= l.left && v.x(p.start) <= l.right);
            Boxed {
                cut,
                x0,
                x1,
                row: row.start,
                lane: at,
                condition: condition(item),
                label,
                parts,
            }
        };
        if src.counted(window, width as f32) {
            let columns = Columns::over(window, width);
            let summaries = r.summaries_of(k).map(|s| s.items());
            let drawn = summaries.map(|s| {
                let reach = r.summary_reach(k);
                summary_rows(
                    &lane.schema,
                    s,
                    &reach,
                    &map,
                    window,
                    width as f32,
                    src.settled,
                )
            });
            let drawn = drawn.unwrap_or_default();
            let counted = counted(&src, &lane.schema, &rows, &drawn.rows, columns);
            let items = match (drawn.rows.is_empty(), summaries) {
                (false, Some(store)) => {
                    let ticked: Vec<_> = drawn.items.iter().map(|&i| ticks(i)).collect();
                    let at = kept.lay(&mut laid, &ticked, src.provisional).to_vec();
                    (drawn.items.iter().zip(at))
                        .map(|(i, at)| boxed(i, store, at, laid.row(i.id.kind)))
                        .collect()
                }
                _ => vec![],
            };
            return Answer {
                lost,
                counted: Some((columns, counted)),
                items,
            };
        }
        let meeting: Vec<&Item> =
            (src.density.meeting(src.items, &map, window, src.settled)).collect();
        let ticked: Vec<_> = meeting.iter().map(|&i| ticks(i)).collect();
        let at = kept.lay(&mut laid, &ticked, src.provisional).to_vec();
        let items = (meeting.iter().zip(at))
            .map(|(&i, at)| boxed(i, src.items, at, laid.row(i.id.kind)))
            .collect();
        Answer {
            lost,
            counted: None,
            items,
        }
    }
}

/// How many of each row's items start in each of `columns`, and how many of those are conditions,
/// but for the rows numbered in `apart`, which draw their items; a row with nothing in the window
/// left out.
fn counted(
    src: &Source<'_>,
    schema: &Schema,
    rows: &[Range<usize>],
    apart: &[usize],
    columns: Columns,
) -> Vec<Counted> {
    let d = src.density;
    let mut out = vec![];
    for (r, &n) in d.rows().iter().enumerate() {
        if apart.contains(&n) {
            continue;
        }
        let scale = d.row_scale(r, columns.per);
        let Some((_, lanes)) = (schema.kinds.iter().zip(rows)).find(|(k, _)| k.row == n) else {
            continue;
        };
        let (mut counts, mut marked) = (vec![], vec![]);
        for c in 0..columns.count {
            let x0 = columns.x0 + c as f64 * columns.per;
            let a = x0.floor() as i64;
            let b = ((x0 + columns.per).floor() as i64).max(a + 1);
            let (n, m) = d.row_count(r, scale, a, b);
            counts.push(n);
            marked.push(m);
        }
        if counts.iter().chain(&marked).any(|&n| n > 0) {
            out.push(Counted {
                lane: lanes.start,
                counts,
                marked,
            });
        }
    }
    out
}

/// `item`'s spanned fields as a bits row draws them, `per` ticks a CSS px: a sequence's elements
/// where every cell is at least `bit` CSS px wide (decode-wasm's `parts_of`).
fn parts_of(
    schema: &Schema,
    map: &escapement_tickwave_view::format::mapping::Mapping,
    item: &Item,
    per: f64,
    bit: f64,
) -> Vec<Part> {
    let axis = |t: Tick| map.axis_saturating(t) as f64;
    let kind = schema.kind(item.id.kind);
    (item.fields.iter())
        .filter_map(|f| {
            let span = f.span?;
            let role = (f.driver)
                .map(|d| usize::from(d.0))
                .filter(|&d| d < schema.roles.len());
            let name = kind.and_then(|k| k.fields.get(usize::from(f.field.0)).map(|d| &d.name));
            let seq = kind.and_then(|k| {
                (k.sequences.iter().enumerate())
                    .find(|(_, q)| Some(&q.name) == name)
                    .map(|(i, q)| (SeqId(i as u16), &q.element))
            });
            let elements = seq.map_or(&[][..], |(q, _)| item.seq(q));
            let of = seq.map_or(&ElementType::Bit, |(_, of)| of);
            let cell = bit * f64::from(of.digits(elements));
            let shown = every_cell(elements, map, |w| w / per >= cell).then(|| {
                (elements.iter())
                    .map(|e| (axis(e.cell.start), axis(e.cell.end), of.figure(e.value)))
                    .collect()
            });
            Some(Part {
                start: axis(span.start),
                end: axis(span.end),
                role,
                texts: part_texts(schema, item, f),
                elements: shown,
            })
        })
        .collect()
}

/// The sidecar's roles, then each role of `specs`' decoders it doesn't declare, in their order
/// (plot.ts's `#rolesWithDecoded`): the roles a part's colour is looked up among.
pub(crate) fn roles(declared: Vec<Role>, specs: &[Spec]) -> Vec<Role> {
    let mut roles = declared;
    for name in specs.iter().flat_map(|s| &s.roles) {
        if !roles.iter().any(|r| &r.name == name) {
            roles.push(Role {
                name: name.clone(),
                label: name.clone(),
                colour: None,
                weight: 0.0,
                dash: None,
            });
        }
    }
    roles
}

/// Track `spec` at `(top, height)`, drawing `answer`: its names in the names column, and over the
/// plot its counts or its items, and its lost input washed across every row. `driver` gives a
/// decoder role's paint, by its place among the spec's roles.
#[expect(
    clippy::too_many_arguments,
    reason = "a track's place, its spec and answer, and the list it adds to"
)]
pub(crate) fn draw(
    text: &Text,
    v: &View,
    (top, height): (f64, f64),
    spec: &Spec,
    answer: &Answer,
    driver: &dyn Fn(usize) -> Option<Paint>,
    timebase: Ratio,
    s: f64,
    out: &mut Vec<Drawn>,
) {
    let l = v.layout;
    let place = spec.place(answer);
    names(text, l, top, spec, &place, s, out);
    let mut drawn = Vec::new();
    if let Some((columns, rows)) = &answer.counted {
        density(
            v, top, spec, &place, *columns, rows, timebase, s, &mut drawn,
        );
    }
    items(
        text,
        v,
        top,
        spec,
        &place,
        &answer.items,
        driver,
        s,
        &mut drawn,
    );
    for &(from, to) in &answer.lost {
        let x0 = v.x(from as f64).max(l.left);
        let x1 = v.x(to as f64).min(l.right);
        if x1 > x0 {
            drawn.push(Drawn::Rect {
                x: x0 * s,
                y: top * s,
                w: (x1 - x0).max(1.0) * s,
                h: height * s,
                paint: Paint::Role("ink"),
                alpha: WASH,
            });
        }
    }
    if !drawn.is_empty() {
        out.push(Drawn::Clip {
            rects: vec![(l.left * s, top * s, (l.right - l.left) * s, height * s)],
            items: drawn,
        });
    }
}

/// The track's name at the names column's left, as much of it as fits the room its first lane's
/// row name leaves, and each row's name beside the plot, as much as fits the column; where the
/// room left can't show the track's name, that row's name gives way (decoded.ts's `trackName`).
/// And each row drawn in more than one lane bracketed down its lanes beside the plot.
fn names(
    text: &Text,
    l: &Layout,
    top: f64,
    spec: &Spec,
    place: &Place,
    s: f64,
    out: &mut Vec<Drawn>,
) {
    let measure = |t: &str| text.width(Face::Text500, LABEL_PX as f32, t);
    let column = (l.left - 12.0) as f32;
    let named = spec.named();
    let mut rows: Vec<(usize, Option<String>, f32)> = (named.iter())
        .map(|&(lane, name)| (lane, fit_name(name, column, measure), column))
        .collect();
    let first = rows.iter().position(|r| r.0 == 0);
    let first_name = first.and_then(|k| rows[k].1.clone());
    let mut room = match &first_name {
        Some(n) => column - measure(n).min(column) - NAME_GAP as f32,
        None => column,
    };
    let mut label = fit_name(&spec.name, room, measure);
    let least = least_room(&spec.name, measure);
    if let (None, Some(k), true) = (&label, first, first_name.is_some() && least <= column) {
        room = least;
        label = fit_name(&spec.name, room, measure);
        let left = column - room - NAME_GAP as f32;
        rows[k] = (0, fit_name(named[k].1, left, measure), left);
    }
    let mut put = |x: f64, lane: usize, name: String, width: f32, paint| {
        let squeeze = (measure(&name) > width).then_some(f64::from(width) * s);
        text.draw(Face::Text500, &name);
        let (y, height) = place.lanes[lane];
        out.push(Drawn::Text {
            x: x * s,
            y: (top + y + height / 2.0 + 4.0) * s,
            face: Face::Text500,
            size: LABEL_PX * s,
            paint,
            text: name,
            squeeze,
        });
    };
    if let Some(label) = label {
        put(NAME_LEFT, 0, label, room, Paint::Role("ink"));
    }
    for (lane, name, width) in rows {
        if let Some(name) = name {
            let x = l.left - 6.0 - f64::from(measure(&name).min(width));
            put(x, lane, name, width, Paint::Role("ink-2"));
        }
    }
    for row in &spec.rows {
        let drawn: Vec<(f64, f64)> = (place.lanes[row.clone()].iter().copied())
            .filter(|lane| lane.1 > 0.0)
            .collect();
        let [first, .., last] = drawn[..] else {
            continue;
        };
        let (a, b) = (top + first.0 + PAD, top + last.0 + last.1 - PAD);
        let x = l.left - BRACKET;
        for (x, y, w, h) in [
            (x, a, 1.0, b - a),
            (x, a, BRACKET - 1.0, 1.0),
            (x, b - 1.0, BRACKET - 1.0, 1.0),
        ] {
            out.push(Drawn::Rect {
                x: x * s,
                y: y * s,
                w: w * s,
                h: h * s,
                paint: Paint::Role("ink-2"),
                alpha: 1.0,
            });
        }
    }
}

/// Where each counted row's items start: each column where any does filled to the row's height at
/// the band's opacity for their rate, and a mark along the row's top where any is a condition; and
/// in each bits row, where the items start whose parts it draws.
#[expect(
    clippy::too_many_arguments,
    reason = "a track's place, its counts, and the list it adds to"
)]
fn density(
    v: &View,
    top: f64,
    spec: &Spec,
    place: &Place,
    c: Columns,
    rows: &[Counted],
    timebase: Ratio,
    s: f64,
    out: &mut Vec<Drawn>,
) {
    let l = v.layout;
    let span = |i: usize| {
        let x0 = v.x(c.x0 + i as f64 * c.per);
        let x1 = v.x(c.x0 + (i + 1) as f64 * c.per).max(x0 + 1.0);
        (x1 >= l.left && x0 <= l.right).then_some((x0, x1))
    };
    let fill = |n: u64, (x0, x1): (f64, f64), top: f64, out: &mut Vec<Drawn>| {
        out.push(Drawn::Rect {
            x: x0 * s,
            y: (top + PAD) * s,
            w: (x1 - x0) * s,
            h: (LANE - 2.0 * PAD) * s,
            paint: Paint::Role("ink"),
            alpha: shade::band(shade::rate(n as f64, c.per, timebase)),
        });
    };
    let mut parts = vec![vec![0u64; c.count]; spec.bits.len()];
    for r in rows {
        let row_top = top + place.lanes[r.lane].0;
        let bits = spec.bits_of.get(&r.lane).copied();
        for (i, (&n, &m)) in r.counts.iter().zip(&r.marked).enumerate() {
            if let Some(p) = bits.and_then(|b| parts[b].get_mut(i)) {
                *p += n;
            }
            if n == 0 && m == 0 {
                continue;
            }
            let Some(x) = span(i) else {
                continue;
            };
            if n > 0 {
                fill(n, x, row_top, out);
            }
            if m > 0 {
                out.push(Drawn::Rect {
                    x: x.0 * s,
                    y: row_top * s,
                    w: (x.1 - x.0) * s,
                    h: PAD * s,
                    paint: Paint::Role("attention-ink"),
                    alpha: 1.0,
                });
            }
        }
    }
    for (b, counts) in parts.iter().enumerate() {
        let parts_top = top + place.lanes[spec.lanes + b].0;
        for (i, &n) in counts.iter().enumerate() {
            if let Some(x) = span(i).filter(|_| n > 0) {
                fill(n, x, parts_top, out);
            }
        }
    }
}

/// The items laid out: boxes outlined in the second ink, a condition in the attention ink, with
/// the label fitted to each; an item no lane holds an overflow mark over its row's first lane; and
/// in their bits rows their spanned fields, filled in their drivers' colours, with their values or
/// bits. Fills first, then outlines, then text, as the web view batches them.
#[expect(
    clippy::too_many_arguments,
    reason = "a track's place, its items, and the list it adds to"
)]
fn items(
    text: &Text,
    v: &View,
    top: f64,
    spec: &Spec,
    place: &Place,
    items: &[Boxed],
    driver: &dyn Fn(usize) -> Option<Paint>,
    s: f64,
    out: &mut Vec<Drawn>,
) {
    let l = v.layout;
    let (mut fills, mut outlines, mut texts) = (vec![], vec![], vec![]);
    let outline = |x: f64, y: f64, w: f64, h: f64, paint| {
        // Inside the rect, as a canvas strokes it inset by half its width.
        let (x0, y0) = ((x + 0.5) * s, (y + 0.5) * s);
        let (w, h) = ((w - 1.0).max(0.0) * s, (h - 1.0).max(0.0) * s);
        match w > 0.0 && h > 0.0 {
            true => Drawn::Outline {
                x: x0,
                y: y0,
                w,
                h,
                width: s,
                paint,
            },
            // A canvas strokes a rect of no width as a line; SVG draws no such rect.
            false => Drawn::Path {
                runs: vec![vec![(x0, y0), (x0 + w, y0 + h)]],
                width: s,
                paint,
                dash: None,
            },
        }
    };
    let mut put = |face: Face, size: f64, x: f64, y: f64, t: String, paint| {
        text.draw(face, &t);
        texts.push(Drawn::Text {
            x: x * s,
            y: y * s,
            face,
            size: size * s,
            paint,
            text: t,
            squeeze: None,
        });
    };
    let figures = LABEL_PX - 1.0;
    for item in items {
        let Some(lane) = item.lane else {
            fills.push(Drawn::Rect {
                x: item.x0.round() * s,
                y: (top + place.lanes[item.row].0) * s,
                w: s,
                h: PAD * s,
                paint: Paint::Role("attention-ink"),
                alpha: 1.0,
            });
            continue;
        };
        let y0 = top + place.lanes[lane].0 + PAD;
        let y1 = y0 + LANE - 2.0 * PAD;
        let ink = match item.condition {
            true => Paint::Role("attention-ink"),
            false => Paint::Role("ink-2"),
        };
        if item.cut {
            let (left, right) = ((item.x0 + 0.5) * s, (item.x1 - 0.5) * s);
            let (top, bottom) = ((y0 + 0.5) * s, (y1 - 0.5) * s);
            let mid = (y0 + y1) / 2.;
            outlines.push(Drawn::Path {
                runs: vec![vec![
                    (right, (mid - PAD) * s),
                    (right, top),
                    (left, top),
                    (left, bottom),
                    (right, bottom),
                    (right, (mid + PAD) * s),
                ]],
                width: s,
                paint: ink,
                dash: None,
            });
            let w = f64::from(text.width(Face::Text400, LABEL_PX as f32, "/"));
            if w <= item.x1 - item.x0 - 2. * PAD {
                put(
                    Face::Text400,
                    LABEL_PX,
                    item.x1 - PAD - w,
                    mid + 4.,
                    "/".into(),
                    Paint::Role("ink"),
                );
            }
        } else {
            outlines.push(outline(item.x0, y0, item.x1 - item.x0, y1 - y0, ink));
        }
        if let Some(label) = &item.label {
            let y = (y0 + y1) / 2.0 + 4.0;
            put(
                Face::Text400,
                LABEL_PX,
                item.x0 + PAD,
                y,
                label.clone(),
                Paint::Role("ink"),
            );
        }
        let Some(&bits) = spec.bits_of.get(&item.row) else {
            continue;
        };
        let y0 = top + place.lanes[spec.lanes + bits].0 + PAD;
        let y1 = y0 + LANE - 2.0 * PAD;
        for part in &item.parts {
            let (x0, x1) = (v.x(part.start).max(l.left), v.x(part.end).min(l.right));
            if let Some(paint) = part.role.and_then(driver) {
                fills.push(Drawn::Rect {
                    x: x0 * s,
                    y: y0 * s,
                    w: (x1 - x0) * s,
                    h: (y1 - y0) * s,
                    paint,
                    alpha: PART,
                });
            }
            outlines.push(outline(x0, y0, x1 - x0, y1 - y0, Paint::Role("ink-2")));
            let mid = (y0 + y1) / 2.0 + 4.0;
            if let Some(elements) = &part.elements {
                // Its bits: each cell's start ticked, its value in the cell's middle.
                for (start, end, value) in elements {
                    let (ea, eb) = (v.x(*start), v.x(*end));
                    if eb < l.left || ea > l.right {
                        continue;
                    }
                    fills.push(Drawn::Rect {
                        x: ea.round() * s,
                        y: (y1 - 4.0) * s,
                        w: s,
                        h: 4.0 * s,
                        paint: Paint::Role("ink"),
                        alpha: 1.0,
                    });
                    let w = f64::from(text.width(Face::Figures, figures as f32, value));
                    let x = (ea + eb) / 2.0 - w / 2.0;
                    put(
                        Face::Figures,
                        figures,
                        x,
                        mid,
                        value.clone(),
                        Paint::Role("ink"),
                    );
                }
                continue;
            }
            let room = x1 - x0 - 2.0 * PAD;
            if room <= 0.0 {
                continue;
            }
            let width = |t: &String| text.width(Face::Figures, figures as f32, t);
            let shown = part.texts.iter().filter(|t| !t.is_empty()).cloned();
            if let Some(t) = first_fitting(shown, room as f32, |t| t, width) {
                put(
                    Face::Figures,
                    figures,
                    x0 + PAD,
                    mid,
                    t,
                    Paint::Role("ink-2"),
                );
            }
        }
    }
    out.extend(fills);
    out.extend(outlines);
    out.extend(texts);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plot::layout;

    /// An item every lane of its row is taken from (`present::Lanes::place` gives it none): a mark
    /// a px wide and `PAD` deep over its row's first lane, in the attention ink, and no box. No
    /// fixture here crowds a row so, so the item is given.
    #[test]
    fn an_item_no_lane_holds_is_marked_over_its_rows_first_lane() {
        let text = Text::default();
        let l = layout(400.0, 40.0, 0.0, &[], &[3.0 * LANE]);
        let window = 0..1000;
        let v = View {
            layout: &l,
            window: &window,
        };
        let spec = Spec {
            name: "T".into(),
            lanes: 2,
            bits: vec![],
            bits_of: BTreeMap::new(),
            names: vec![(0, "r".into())],
            rows: std::iter::once(0..2).collect(),
            roles: vec![],
        };
        let boxed = |lane| Boxed {
            cut: false,
            x0: 100.4,
            x1: 150.0,
            row: 0,
            lane,
            condition: false,
            label: None,
            parts: vec![],
        };
        let (top, s) = (l.tracks[0].0, 2.0);
        let answer = Answer {
            lost: vec![],
            counted: None,
            items: vec![boxed(Some(1)), boxed(None)],
        };
        let mut out = vec![];
        items(
            &text,
            &v,
            top,
            &spec,
            &spec.place(&answer),
            &answer.items,
            &|_| None,
            s,
            &mut out,
        );
        // The mark first, as fills come before outlines: at x 100 px, the row's top, 1 px by 3.
        assert_eq!(
            out[0],
            Drawn::Rect {
                x: 200.0,
                y: top * s,
                w: 2.0,
                h: 6.0,
                paint: Paint::Role("attention-ink"),
                alpha: 1.0,
            }
        );
        // Then the laid item's box, on its lane, the second; nothing more for the other.
        assert_eq!(out.len(), 2, "{out:?}");
        let Drawn::Outline { y, paint, .. } = &out[1] else {
            panic!("{out:?}");
        };
        assert_eq!(
            (*y, *paint),
            ((top + LANE + PAD + 0.5) * s, Paint::Role("ink-2"))
        );
    }
}
