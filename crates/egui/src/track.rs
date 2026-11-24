//! A decode track: one analysis's items drawn under a graph, on the graph's time axis.
//!
//! Its rows are reserved from the first frame and keep their height: the rows its schema's kinds
//! declare, each with its lanes, and where asked for, a row of their parts and bits. The gutter
//! holds the analysis's name and the name the schema gives each row. The pointer resting on a box
//! shows its fullest label, start and length. Zoomed out, where items would crowd, it draws how
//! many start in each pixel column from a `Density` ladder instead, so a frame's work follows the
//! columns on screen, not the capture. Conditions (an item closed incomplete, a value unknown,
//! anything the host marks) show at every zoom, and so does the selected item, as an ink tick at
//! its start while the track draws density. Lost input is shaded as the waveform's lost time is,
//! input not decoded yet is hatched, and decoded input with nothing in it is left bare, so the
//! three differ without hue.

use egui::{Align2, Rect, Response, Sense, Shape, Stroke, Ui, Widget, pos2, vec2};
use escapement_tickwave_decode::{
    Closed, Element, Id, Item, KindId, Label, Schema, Span, Status, Tick, Value,
};
use escapement_tickwave_view::columns::Grid;
use escapement_tickwave_view::format::annotations::Role;
use escapement_tickwave_view::format::decode_record as rec;
use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::readouts::format_interval;
use std::collections::BTreeMap;

use crate::graph::{Driven, Shown};
use crate::palette::Palette;

/// A row's height, as a lane's.
pub const ROW: f32 = 24.0;
/// A provisional item's dashed outline: its dashes and the gaps between them, in points.
const DASH: f32 = crate::draw::PROVISIONAL_DASH[0];
const GAP: f32 = crate::draw::PROVISIONAL_DASH[1];
/// Items narrower than this, on average, are drawn as density.
const CROWDED: f32 = 3.0;
/// A sequence's elements get their values once a cell is this wide.
const BIT: f32 = 9.0;
const PAD: f32 = 3.0;
const HATCH: f32 = 6.0;
/// Room in the gutter at either side of its names, and between a track's name and its rows'.
const GUTTER_PAD: f32 = 6.0;
const NAME_GAP: f32 = 12.0;

/// Labels a host gives over those the schema declares, by kind, fullest first: a track draws the
/// first that applies to its item and fits it, else none.
#[derive(Clone, Debug, Default)]
pub struct Labels {
    by_kind: Vec<(KindId, Vec<Label>)>,
}

impl Labels {
    /// `kind`'s labels in place of its schema's.
    pub fn kind(mut self, kind: KindId, labels: Vec<Label>) -> Self {
        self.by_kind.push((kind, labels));
        self
    }

    /// `kind`'s labels: the host's, else `schema`'s.
    fn of<'s>(&'s self, schema: &'s Schema, kind: KindId) -> &'s [Label] {
        (self.by_kind.iter())
            .find(|(k, _)| *k == kind)
            .map_or_else(|| schema.labels(kind), |(_, l)| l.as_slice())
    }
}

/// What a view heads `item` with (`Schema::heading`), from the host's labels for its kind where
/// it gives them, reading the items its links point to among `items`, its analysis's.
pub(crate) fn heading(
    schema: &Schema,
    labels: &Labels,
    items: &BTreeMap<Id, Item>,
    item: &Item,
) -> String {
    let labels = labels.of(schema, item.id.kind);
    schema.heading_from_with(labels, item, &|id| closed(items, id))
}

/// Item `id` of `items` once it has closed: what a label naming a linked item's field reads.
fn closed<'a>(items: &'a BTreeMap<Id, Item>, id: &Id) -> Option<&'a Item> {
    items.get(id).filter(|i| i.status.is_some())
}

/// A tick of an item's timeline as a time on the recording's axis, `timebase`'s ticks a second,
/// to the axis's resolution.
pub(crate) fn time(map: &Mapping, timebase: Ratio, t: Tick) -> String {
    format_interval(map.axis_saturating(t), timebase, map.m())
}

/// The axis time from `from` to `to`, two ticks of an item's timeline.
fn interval(map: &Mapping, timebase: Ratio, from: Tick, to: Tick) -> String {
    let ticks = map.axis_saturating(to) - map.axis_saturating(from);
    format_interval(ticks, timebase, map.m())
}

/// A span's start and length, "1.250 ms for 4.000 µs", or its start alone while it is open.
pub(crate) fn when(map: &Mapping, timebase: Ratio, start: Tick, end: Option<Tick>) -> String {
    match end {
        Some(e) => format!(
            "{} for {}",
            time(map, timebase, start),
            interval(map, timebase, start, e)
        ),
        None => time(map, timebase, start),
    }
}

/// Whether an item is a condition: closed incomplete, or holding a value it could not know.
pub fn condition(item: &Item) -> bool {
    matches!(item.status, Some(Status::Incomplete(_)))
        || (item.fields.iter()).any(|f| matches!(f.value, Value::Unknown { .. }))
}

/// The height a track of `schema` takes, its parts row with `parts`: `Track::height` before there
/// is a track.
pub(crate) fn track_height(schema: &Schema, parts: bool) -> f32 {
    (schema.layout().0 + usize::from(parts)) as f32 * ROW
}

/// Each row its schema names, by the first lane it takes, in lane order.
fn named_rows<'s>(schema: &'s Schema, rows: &[std::ops::Range<usize>]) -> Vec<(usize, &'s str)> {
    let mut named: Vec<(usize, &str)> = (schema.kinds.iter().zip(rows))
        .filter_map(|(k, lanes)| Some((lanes.start, schema.rows.get(k.row)?.as_ref())))
        .collect();
    named.sort_unstable();
    named.dedup();
    named
}

/// The gutter a track of `schema` named `name` takes: its name at the left, then its rows'
/// names. A host drawing tracks under a graph passes the widest to `Graph::gutter`.
pub fn gutter(ui: &Ui, palette: &Palette, name: &str, schema: &Schema) -> f32 {
    let measure = |t: String| {
        let galley = ui
            .painter()
            .layout_no_wrap(t, palette.labels.clone(), palette.ink);
        galley.size().x
    };
    let (_, rows) = schema.layout();
    let widest = (named_rows(schema, &rows).into_iter())
        .map(|(_, n)| measure(n.to_owned()) + NAME_GAP)
        .fold(0.0, f32::max);
    (2.0 * GUTTER_PAD + measure(name.to_owned()) + widest).ceil()
}

/// `condition`, of an item as it closed.
pub fn closed_condition(c: &Closed) -> bool {
    matches!(c.status, Status::Incomplete(_)) || c.unknown
}

/// The parts of the items in `window` (axis ticks), each by the role that drives it, its index
/// in the schema's roles as `decoder_roles` gives them: what a graph's `decoded_paint` takes to
/// draw a wire by who drives it. Empty where a track `width` points wide draws the window as
/// density, since its parts are then under a pixel.
pub fn driver_paints(
    schema: &Schema,
    items: &std::collections::BTreeMap<Id, Item>,
    density: &Density,
    map: &Mapping,
    window: &std::ops::Range<i64>,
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

/// The roles a decoder declares, as a graph takes them: named, labelled with their names, with
/// no look of their own, so the host's or the sidecar's look for the name draws them.
pub fn decoder_roles(schema: &Schema) -> Vec<Role> {
    (schema.roles.iter())
        .map(|r| Role {
            name: r.to_string(),
            label: r.to_string(),
            colour: None,
            weight: 0.0,
            dash: None,
        })
        .collect()
}

/// One level of a density ladder: counts of items starting in each bucket of `2^shift` axis
/// ticks, from bucket `first`, and how many of them are conditions. `marked` is empty until a
/// bucket marks one, as few do, and then as long as `counts`.
#[derive(Clone, Debug)]
struct Level {
    shift: u8,
    first: i64,
    counts: Vec<u32>,
    marked: Vec<u32>,
}

impl Level {
    /// Widens the level to hold buckets `lo..=hi`.
    fn cover(&mut self, lo: i64, hi: i64) {
        if lo < self.first {
            let n = (self.first - lo) as usize;
            self.counts.splice(0..0, std::iter::repeat_n(0, n));
            if !self.marked.is_empty() {
                self.marked.splice(0..0, std::iter::repeat_n(0, n));
            }
            self.first = lo;
        }
        let len = (hi - self.first + 1) as usize;
        if len > self.counts.len() {
            self.counts.resize(len, 0);
            if !self.marked.is_empty() {
                self.marked.resize(len, 0);
            }
        }
    }

    /// The conditions bucket `k` marks.
    fn marked_at(&self, k: usize) -> u32 {
        self.marked.get(k).copied().unwrap_or(0)
    }

    /// The conditions buckets `a..b` mark.
    fn marked_in(&self, a: usize, b: usize) -> u64 {
        (self.marked.get(a..b)).map_or(0, |m| m.iter().map(|&x| u64::from(x)).sum())
    }

    /// Sets bucket `k`'s marks to `n`, holding marks first where `n` is the first.
    fn set_marked(&mut self, k: usize, n: u32) {
        if self.marked.is_empty() {
            if n == 0 || k >= self.counts.len() {
                return;
            }
            self.marked = vec![0; self.counts.len()];
        }
        if let Some(m) = self.marked.get_mut(k) {
            *m = n;
        }
    }

    /// Adds `n` marks to bucket `k`.
    fn add_marked(&mut self, k: usize, n: u32) {
        let m = self.marked_at(k).saturating_add(n);
        self.set_marked(k, m);
    }

    /// The level above it: each bucket the sum of two of its own.
    fn above(&self) -> Self {
        let first = self.first >> 1;
        let len = ((self.first + self.counts.len() as i64 - 1) >> 1) - first + 1;
        let mut next = Self {
            shift: self.shift + 1,
            first,
            counts: vec![0; len as usize],
            marked: match self.marked.is_empty() {
                true => vec![],
                false => vec![0; len as usize],
            },
        };
        for (k, &c) in self.counts.iter().enumerate() {
            let j = (((self.first + k as i64) >> 1) - first) as usize;
            next.counts[j] = next.counts[j].saturating_add(c);
        }
        for (k, &m) in self.marked.iter().enumerate() {
            let j = (((self.first + k as i64) >> 1) - first) as usize;
            next.marked[j] = next.marked[j].saturating_add(m);
        }
        next
    }

    fn shrink(&mut self) {
        self.counts.shrink_to_fit();
        self.marked.shrink_to_fit();
    }
}

/// An item a density holds apart, with its span on the axis: a long one, or one open when it was
/// counted. `marked` says whether it was counted as a condition, and `drives` whether it held a
/// field some role drives once closed.
#[derive(Clone, Copy, Debug)]
struct Held {
    id: Id,
    start: i64,
    end: Option<i64>,
    marked: bool,
    drives: bool,
}

/// A closed item shorter than `Density::long` with a field some role drives, and its span on the
/// axis: what `driver_paints` walks, where `meeting` walks every item.
#[derive(Clone, Copy, Debug)]
struct Driving {
    id: Id,
    start: i64,
    end: i64,
}

/// Whether `item` holds a field some role drives over a span of its own.
fn drives(item: &Item) -> bool {
    (item.fields.iter()).any(|f| f.span.is_some() && f.driver.is_some())
}

/// Which items, by anchor, a density has counted.
#[derive(Clone, Copy, Debug, Default)]
enum Counted {
    #[default]
    None,
    Before(Tick),
    All,
}

/// How many items start where, on the axis, at a ladder of bucket sizes: what a zoomed-out
/// track draws. It grows with its store (`grow`), counting each item once, so a frame costs
/// nothing past the columns drawn and a snapshot only what it added. Its counts are of the items
/// that are no part of another. A part lies within its item, so counting it would turn a
/// decoder that emits parts to density sooner than one that doesn't. Conditions are marked
/// wherever they are, parts included.
#[derive(Clone, Debug)]
pub struct Density {
    levels: Vec<Level>,
    /// The first and last start counted, on the axis.
    lo: i64,
    hi: i64,
    /// The longest closed item, in axis ticks.
    longest: i64,
    items: u64,
    /// The items counted that are no part of another.
    top: u64,
    /// Where it is a decode record's overview, the shift of its finest level's buckets, the
    /// record's or coarser where that held more than `FINEST`: it can't say where within one an
    /// item starts, so a window whose columns are narrower is crowded, for a view to derive.
    finest: Option<u8>,
    /// Where a window finds its items: closed ones shorter than `2^(long - 1)` ticks start at
    /// most `reach` before it, and the rest are held in `held`, in id order, so a few long items
    /// do not make every window walk back as far as they reach. `long` only rises: lowering it
    /// would need the spans of short items, which are not kept.
    long: u32,
    reach: i64,
    held: Vec<Held>,
    /// The closed short items counted that hold a driven field, in id order. A field's span lies
    /// within its item's, so these are every item a window's paint can come from, with `held`.
    driving: Vec<Driving>,
    /// Closed items counted, by length class: what `long` is chosen from.
    classes: [u64; 65],
    counted: Counted,
    /// Where it counts starts in buckets, on the axis, where it counts them only there: a window
    /// chain's axis. Every item counted is found by `meeting` wherever it starts.
    within: Option<(i64, i64)>,
    /// The most buckets the finest level holds: `FINEST`, or `WINDOW_FINEST` over a window
    /// chain's axis.
    finest_at_most: usize,
}

/// The most buckets the finest level holds.
const FINEST: usize = 1 << 20;

/// The most buckets the finest level of a window chain's density holds over its axis: 2^17, a few
/// dozen to a column of a wide view of the window the chain was derived for, its axis three
/// windows wide.
const WINDOW_FINEST: usize = 1 << 17;

#[cfg(test)]
impl Density {
    /// The bytes its vectors hold, and for each level its shift, its buckets and how many of them
    /// hold an item: what a measurement of a view's memory reads.
    pub(crate) fn heap(&self) -> (usize, Vec<(u8, usize, usize)>) {
        use std::mem::size_of;
        let levels = (self.levels.iter())
            .map(|l| {
                let filled = l.counts.iter().filter(|&&c| c > 0).count();
                (l.shift, l.counts.len(), filled)
            })
            .collect();
        let bytes = (self.levels.iter())
            .map(|l| (l.counts.capacity() + l.marked.capacity()) * size_of::<u32>())
            .sum::<usize>()
            + self.levels.capacity() * size_of::<Level>()
            + self.held.capacity() * size_of::<Held>()
            + self.driving.capacity() * size_of::<Driving>();
        (bytes, levels)
    }

    /// Its buckets over every level, and how many of them mark a condition.
    pub(crate) fn marks(&self) -> (usize, usize) {
        let buckets = self.levels.iter().map(|l| l.marked.len()).sum();
        let marked = (self.levels.iter())
            .map(|l| l.marked.iter().filter(|&&m| m > 0).count())
            .sum();
        (buckets, marked)
    }
}

/// The most items a density holds apart as long.
const LONG_AT_MOST: u64 = 1 << 16;

/// An item's length class: lengths from `2^(k-1)` up to `2^k` are class `k`.
fn class(len: i64) -> u32 {
    64 - len.max(0).leading_zeros()
}

/// The class from which items are held apart: the one that makes a window's walk least, about the
/// items starting within reach of it plus every held one, with `classes` closed and `open` open
/// over `span` axis ticks.
fn pick_long(classes: &[u64; 65], open: u64, span: u128) -> u32 {
    let n = classes.iter().sum::<u64>() + open;
    let per_tick = n as f64 / span.max(1) as f64;
    let (mut long, mut least, mut above) = (65u32, f64::INFINITY, open);
    for k in (0..=65u32).rev() {
        if k < 65 {
            above += classes[k as usize];
        }
        if above > LONG_AT_MOST {
            break;
        }
        let reach = if k == 0 { 0.0 } else { 2f64.powi(k as i32 - 1) };
        let cost = per_tick * 2.0 * reach + above as f64;
        if cost < least {
            (long, least) = (k, cost);
        }
    }
    long
}

impl Default for Density {
    fn default() -> Self {
        Self {
            levels: vec![],
            lo: 0,
            hi: 0,
            longest: 0,
            items: 0,
            top: 0,
            finest: None,
            long: 0,
            reach: 0,
            held: vec![],
            driving: vec![],
            classes: [0; 65],
            counted: Counted::None,
            within: None,
            finest_at_most: FINEST,
        }
    }
}

impl Density {
    /// The density of a window chain's store, its buckets over the chain's `axis` alone: the
    /// view draws the chain only where its axis meets the window, and the chain's items can start
    /// long before it, as far back as its checkpoint.
    pub fn within(axis: &std::ops::Range<i64>) -> Self {
        Self {
            within: Some((axis.start, axis.end)),
            finest_at_most: WINDOW_FINEST,
            ..Self::default()
        }
    }

    /// Whether it counts an item starting at `start` in its buckets.
    fn holds(&self, start: i64) -> bool {
        self.within.is_none_or(|(a, b)| a <= start && start < b)
    }

    /// The ladder of `items`, placed on the axis by `map`, with `marked` saying which are
    /// conditions. It counts every item there, so `grow` only settles those still open.
    pub fn of(items: &BTreeMap<Id, Item>, map: &Mapping, marked: impl Fn(&Item) -> bool) -> Self {
        let mut d = Self::default();
        d.take(items, map, &marked, std::ops::Bound::Unbounded);
        d
    }

    /// The ladder of a decode record's density overview of an analysis (FORMAT.md, "Density
    /// overview"), with `summaries`, the analysis's summary items, which the overview leaves out,
    /// counted as `of` counts items, placed on the axis by `map`. Its finest level is the
    /// overview's, or coarser where that would hold more than `FINEST` buckets. Its items are the
    /// overview's starts and the summaries: it has no count of parts.
    pub fn overview(record: &rec::Density, summaries: &BTreeMap<Id, Item>, map: &Mapping) -> Self {
        let mut d = Self::default();
        let s = record.shift;
        let at = |j: u64| {
            i64::try_from(j)
                .unwrap_or(i64::MAX)
                .saturating_mul(1i64 << s)
        };
        let axis = |t: Tick| map.axis_saturating(t);
        let buckets = (record.counts.iter()).flat_map(|c| [c.buckets.first(), c.buckets.last()]);
        let starts = summaries.values().map(|i| axis(i.start));
        let mut span = (buckets.flatten().map(|&(j, _)| at(j))).chain(starts);
        let Some(first) = span.next() else {
            d.counted = Counted::All;
            return d;
        };
        let (lo, hi) = span.fold((first, first), |(lo, hi), t| (lo.min(t), hi.max(t)));
        let (mut classes, mut open) = ([0u64; 65], 0);
        for i in summaries.values() {
            match i.end {
                Some(e) => classes[class(axis(e).saturating_sub(axis(i.start))) as usize] += 1,
                None => open += 1,
            }
        }
        d.raise_long(pick_long(&classes, open, hi.saturating_sub(lo) as u128));
        (d.lo, d.hi) = (lo, hi);
        d.widen_from(s);
        let l = &mut d.levels[0];
        for c in &record.counts {
            for &(j, n) in &c.buckets {
                let k = ((at(j) >> l.shift) - l.first) as usize;
                let n = u32::try_from(n).unwrap_or(u32::MAX);
                if k >= l.counts.len() {
                    continue;
                }
                match c.conditions {
                    true => l.add_marked(k, n),
                    false => {
                        l.counts[k] = l.counts[k].saturating_add(n);
                        d.items += u64::from(n);
                        d.top += u64::from(n);
                    }
                }
            }
        }
        for i in summaries.values() {
            d.add(i, &axis, &condition);
        }
        let first = d.levels[0].first;
        d.carry(first, first + d.levels[0].counts.len() as i64 - 1);
        d.held.sort_unstable_by_key(|h| h.id);
        d.counted = Counted::All;
        // Its finest level, which `widen_from` makes coarser than the record's where that one
        // would hold more than `FINEST` buckets.
        d.finest = (!record.counts.is_empty()).then_some(d.levels[0].shift);
        d
    }

    /// Counts the items of `items`, the store it grows with, that it has not counted and whose
    /// anchors lie before `frontier`, and settles those it counted open that have closed since.
    /// `frontier` is the host's start frontier for the analysis: no item starts before it from
    /// then on, and an item's anchor lies at or after its start, so every item anchored before it
    /// is in the store already. One that has left the store uncounted, as an unkept closed item
    /// does, is not counted.
    pub fn grow(
        &mut self,
        items: &BTreeMap<Id, Item>,
        map: &Mapping,
        marked: impl Fn(&Item) -> bool,
        frontier: Tick,
    ) {
        self.take(items, map, &marked, std::ops::Bound::Excluded(frontier));
    }

    fn take(
        &mut self,
        items: &BTreeMap<Id, Item>,
        map: &Mapping,
        marked: &dyn Fn(&Item) -> bool,
        upto: std::ops::Bound<Tick>,
    ) {
        use std::ops::Bound;
        let axis = |t: Tick| map.axis_saturating(t);
        self.settle(items, &axis, marked);
        let from = match self.counted {
            Counted::None => Bound::Unbounded,
            Counted::Before(t) => Bound::Included(Id::new(KindId(0), t)),
            Counted::All => return,
        };
        let to = match upto {
            Bound::Excluded(t) => Bound::Excluded(Id::new(KindId(0), t)),
            _ => Bound::Unbounded,
        };
        if let (Bound::Included(a), Bound::Excluded(b)) = (from, to)
            && b <= a
        {
            return;
        }
        let new = || items.range((from, to)).map(|(_, i)| i);
        // The cut between short and long, over what is counted and what comes now.
        let (mut classes, mut open) = (self.classes, self.open());
        let (mut lo, mut hi) = (self.lo, self.hi);
        let (mut any, mut ranged) = (self.items > 0, !self.levels.is_empty());
        for i in new() {
            let start = axis(i.start);
            if self.holds(start) {
                (lo, hi) = if ranged {
                    (lo.min(start), hi.max(start))
                } else {
                    (start, start)
                };
                ranged = true;
            }
            any = true;
            match i.end {
                Some(e) => classes[class(axis(e).saturating_sub(start)) as usize] += 1,
                None => open += 1,
            }
        }
        if any {
            let span = hi.saturating_sub(lo) as u128;
            self.raise_long(pick_long(&classes, open, span));
            if ranged {
                (self.lo, self.hi) = (lo, hi);
                self.widen();
            }
            // Counted at the finest level, then carried up over the buckets they touched.
            let (mut a, mut b) = (i64::MAX, i64::MIN);
            for i in new() {
                if let Some(at) = self.add(i, &axis, marked) {
                    (a, b) = (a.min(at), b.max(at));
                }
            }
            if a <= b {
                self.carry(a, b);
            }
        }
        self.counted = match upto {
            Bound::Excluded(t) => Counted::Before(t),
            _ => Counted::All,
        };
    }

    /// Counts the items a forward run tallied as they closed (`Host::tally`), each once: the
    /// density of a pass that keeps no items, which a zoomed-out track draws. It finds no items in
    /// a store, so a zoomed-in track takes the density of the store it draws.
    pub fn tally(&mut self, closed: &[Closed], map: &Mapping) {
        if closed.is_empty() {
            return;
        }
        let axis = |t: Tick| map.axis_saturating(t);
        let mut classes = self.classes;
        let (mut lo, mut hi) = (self.lo, self.hi);
        let mut ranged = !self.levels.is_empty();
        for c in closed {
            let start = axis(c.start);
            if self.holds(start) {
                (lo, hi) = if ranged {
                    (lo.min(start), hi.max(start))
                } else {
                    (start, start)
                };
                ranged = true;
            }
            classes[class(axis(c.end).saturating_sub(start)) as usize] += 1;
        }
        let span = hi.saturating_sub(lo) as u128;
        self.raise_long(pick_long(&classes, self.open(), span));
        if ranged {
            (self.lo, self.hi) = (lo, hi);
            self.widen();
        }
        let (mut a, mut b) = (i64::MAX, i64::MIN);
        for c in closed {
            let (start, end) = (axis(c.start), axis(c.end));
            let at = self.add_at(
                c.id,
                start,
                Some(end),
                closed_condition(c),
                c.parent.is_none(),
                false,
            );
            if let Some(at) = at {
                (a, b) = (a.min(at), b.max(at));
            }
        }
        if a <= b {
            self.carry(a, b);
        }
        self.held.sort_unstable_by_key(|h| h.id);
        self.counted = Counted::All;
    }

    /// How many held items are open.
    fn open(&self) -> u64 {
        self.held.iter().filter(|h| h.end.is_none()).count() as u64
    }

    /// Holds items apart from class `long` up, where that is higher than now.
    fn raise_long(&mut self, long: u32) {
        if long <= self.long {
            return;
        }
        self.long = long;
        let mut reach = self.reach;
        let mut now_short = vec![];
        self.held.retain(|h| match h.end {
            Some(e) if class(e.saturating_sub(h.start)) < long => {
                reach = reach.max(e.saturating_sub(h.start));
                if h.drives {
                    now_short.push(Driving {
                        id: h.id,
                        start: h.start,
                        end: e,
                    });
                }
                false
            }
            _ => true,
        });
        self.reach = reach;
        if !now_short.is_empty() {
            self.driving.extend(now_short);
            self.driving.sort_unstable_by_key(|d| d.id);
        }
    }

    /// Counts item `i` at the finest level, which `widen` has made hold it, and returns its
    /// bucket there; the levels above owe a `carry`.
    fn add(
        &mut self,
        i: &Item,
        axis: &impl Fn(Tick) -> i64,
        marked: &dyn Fn(&Item) -> bool,
    ) -> Option<i64> {
        let top = i.parent.is_none();
        let d = i.end.is_some() && drives(i);
        self.add_at(i.id, axis(i.start), i.end.map(axis), marked(i), top, d)
    }

    /// Counts an item starting at `start` (on the axis), closed at `end` or open, as `add` does;
    /// in the buckets' counts only where it is `top`, no part of another, and where it `holds`
    /// the start. `drives` says whether a closed one holds a driven field. Its bucket at the
    /// finest level, where it counted it there.
    fn add_at(
        &mut self,
        id: Id,
        start: i64,
        end: Option<i64>,
        m: bool,
        top: bool,
        drives: bool,
    ) -> Option<i64> {
        self.items += 1;
        self.top += u64::from(top);
        let at = match (self.holds(start), self.levels.first_mut()) {
            (true, Some(l)) => {
                let at = start >> l.shift;
                let k = (at - l.first) as usize;
                if let Some(c) = l.counts.get_mut(k) {
                    *c = c.saturating_add(u32::from(top));
                    if m {
                        l.add_marked(k, 1);
                    }
                }
                Some(at)
            }
            _ => None,
        };
        let held = Held {
            id,
            start,
            end: None,
            marked: m,
            drives,
        };
        match end {
            Some(e) => self.closed(held, e),
            None => self.held.push(held),
        }
        at
    }

    /// Item `h`, counted, closed at `end`: held if long, else within reach.
    fn closed(&mut self, h: Held, end: i64) {
        let len = end.saturating_sub(h.start);
        self.longest = self.longest.max(len);
        self.classes[class(len) as usize] += 1;
        if class(len) < self.long {
            self.reach = self.reach.max(len);
            if h.drives {
                // Counted in id order, past those counted before, but for one counted open that
                // closed since: those are recent, so near the end.
                let d = Driving {
                    id: h.id,
                    start: h.start,
                    end,
                };
                let at = self.driving.partition_point(|x| x.id < d.id);
                self.driving.insert(at, d);
            }
        } else {
            self.held.push(Held {
                end: Some(end),
                ..h
            });
        }
    }

    /// Settles the items it counted open that have closed since: their lengths, and whether they
    /// closed as conditions. One gone from the store closed unkept, its end unknown.
    fn settle(
        &mut self,
        items: &BTreeMap<Id, Item>,
        axis: &impl Fn(Tick) -> i64,
        marked: &dyn Fn(&Item) -> bool,
    ) {
        let open: Vec<Held> = (self.held.iter())
            .filter(|h| h.end.is_none())
            .copied()
            .collect();
        for h in open {
            let item = items.get(&h.id);
            if item.is_some_and(|i| i.end.is_none()) {
                continue;
            }
            self.held.retain(|x| x.id != h.id);
            let Some(i) = item else { continue };
            if !h.marked && marked(i) {
                self.mark(h.start, 1);
            }
            if let Some(e) = i.end {
                let h = Held {
                    drives: drives(i),
                    ..h
                };
                self.closed(h, axis(e));
            }
        }
        self.held.sort_unstable_by_key(|h| h.id);
    }

    /// Widens the ladder to the starts counted, `lo..=hi`: coarser levels on top until one holds
    /// them in two buckets, and the finest dropped while it would hold more than `FINEST`.
    fn widen(&mut self) {
        self.widen_from(0);
    }

    /// As `widen`, the finest level of a ladder not yet built `2^base` axis ticks a bucket.
    fn widen_from(&mut self, base: u8) {
        let (lo, hi) = (self.lo, self.hi);
        let need = |l: &Level| (hi >> l.shift) - (lo >> l.shift) + 1;
        if self.levels.is_empty() {
            self.levels.push(Level {
                shift: base,
                first: lo >> base,
                counts: vec![0],
                marked: vec![],
            });
        }
        while let Some(top) = self.levels.last().filter(|l| need(l) > 2) {
            let next = top.above();
            self.levels.push(next);
        }
        while self.levels.len() > 1 && need(&self.levels[0]) > self.finest_at_most as i64 {
            self.levels.remove(0);
        }
        for l in &mut self.levels {
            l.cover(lo >> l.shift, hi >> l.shift);
        }
    }

    /// Sums the finest level's buckets `a..=b`, changed since, into the levels above.
    fn carry(&mut self, mut a: i64, mut b: i64) {
        for k in 1..self.levels.len() {
            (a, b) = (a >> 1, b >> 1);
            let (below, above) = self.levels.split_at_mut(k);
            let (from, to) = (&below[k - 1], &mut above[0]);
            let at = |j: i64| {
                let i = usize::try_from(j - from.first).ok()?;
                Some((*from.counts.get(i)?, from.marked_at(i)))
            };
            for j in a..=b {
                let (c, m) = [at(2 * j), at(2 * j + 1)]
                    .into_iter()
                    .flatten()
                    .fold((0u32, 0u32), |(c, m), (x, y)| {
                        (c.saturating_add(x), m.saturating_add(y))
                    });
                let i = (j - to.first) as usize;
                if let Some(x) = to.counts.get_mut(i) {
                    *x = c;
                    to.set_marked(i, m);
                }
            }
        }
    }

    /// Adds `marked` conditions to every level at `at`, a start already counted.
    fn mark(&mut self, at: i64, marked: u32) {
        for l in &mut self.levels {
            let k = ((at >> l.shift) - l.first) as usize;
            l.add_marked(k, marked);
        }
    }

    /// Gives back what its vectors hold past their lengths: once it grows no more, as a forward
    /// pass's tally once the pass has finished.
    pub fn shrink(&mut self) {
        for l in &mut self.levels {
            l.shrink();
        }
        self.levels.shrink_to_fit();
        self.held.shrink_to_fit();
        self.driving.shrink_to_fit();
    }

    /// How many items it has counted, parts included where it counted items: an overview counts
    /// none.
    pub fn items(&self) -> u64 {
        self.items
    }

    /// How many items it has counted that are no part of another.
    pub fn top(&self) -> u64 {
        self.top
    }

    /// Whether `window` (axis ticks) over `width` points is too crowded to draw items apart: the
    /// longest a few points wide, or more of them than the width shows apart, parts not counted.
    /// An overview knows no item's length, and holds a window crowded where its columns are at
    /// least its finest buckets wide.
    pub(crate) fn crowded(&self, window: &std::ops::Range<i64>, width: f32) -> bool {
        let (count, _) = self.count(window.start, window.end, 0.0);
        self.coarse(window, width) || count as f32 * CROWDED > width
    }

    /// Whether an overview draws `window` over `width` points as it is: more items than the width
    /// shows apart, in columns at least its finest buckets wide. False of any other density.
    pub(crate) fn draws(&self, window: &std::ops::Range<i64>, width: f32) -> bool {
        let (count, _) = self.count(window.start, window.end, 0.0);
        self.finest.is_some() && self.coarse(window, width) && count as f32 * CROWDED > width
    }

    /// Whether `window` over `width` points has columns too wide to draw items apart in by length:
    /// the longest item a few points wide, or, of an overview, columns at least a finest bucket
    /// wide, which it draws as they are.
    pub(crate) fn coarse(&self, window: &std::ops::Range<i64>, width: f32) -> bool {
        let per = (window.end - window.start) as f64 / f64::from(width);
        match self.finest {
            Some(s) => {
                // A bucket's width, without overflowing whatever the shift.
                let bucket = 1u128.checked_shl(u32::from(s));
                per >= bucket.map_or(f64::INFINITY, |b| b as f64)
            }
            None => (self.longest as f64 / per) < f64::from(CROWDED),
        }
    }

    /// The items of `items` (the store it grows with) that meet `window` (axis ticks), in id
    /// order, an open one reaching `settled`.
    fn meeting<'a>(
        &'a self,
        items: &'a BTreeMap<Id, Item>,
        map: &'a Mapping,
        window: &'a std::ops::Range<i64>,
        settled: Tick,
    ) -> impl Iterator<Item = &'a Item> + 'a {
        let axis = |t: Tick| map.axis_saturating(t);
        let meets = move |start: i64, end: Option<i64>| {
            start < window.end && end.unwrap_or(axis(settled)) >= window.start
        };
        let counted = move |id: &Id| match self.counted {
            Counted::None => false,
            Counted::Before(t) => id.anchor < t,
            Counted::All => true,
        };
        // An item's anchor lies at or after its start and within it, on its timeline: the first
        // that can meet the window starts `reach` before it on the axis.
        let lo = Id::new(
            KindId(0),
            map.first_at(window.start.saturating_sub(self.reach.saturating_add(1))),
        );
        let short = (items.range(lo..).map(|(_, i)| i))
            .take_while(move |i| counted(&i.id))
            .take_while(move |i| axis(i.start) < window.end.saturating_add(self.reach))
            .filter(move |i| {
                let start = axis(i.start);
                let end = i.end.map(axis);
                let short = end.is_some_and(|e| class(e.saturating_sub(start)) < self.long);
                short && meets(start, end)
            });
        // Items not yet counted, past where it has grown to: few, so each is tried.
        let tail = match self.counted {
            Counted::None => Some(items.range(..)),
            Counted::Before(t) => Some(items.range(Id::new(KindId(0), t)..)),
            Counted::All => None,
        };
        let tail = (tail.into_iter().flatten().map(|(_, i)| i))
            .filter(move |i| meets(axis(i.start), i.end.map(axis)));
        let long = (self.held.iter())
            .filter(move |h| meets(h.start, h.end))
            .filter_map(|h| items.get(&h.id));
        Merge {
            a: short.chain(tail).peekable(),
            b: long.peekable(),
        }
    }

    /// The items of `items` that meet `window` and may hold a driven field, in id order, as
    /// `meeting` gives them with `settled` past every tick: the short ones from `driving`, the
    /// held ones and those not yet counted.
    fn driving<'a>(
        &'a self,
        items: &'a BTreeMap<Id, Item>,
        map: &'a Mapping,
        window: &'a std::ops::Range<i64>,
    ) -> impl Iterator<Item = &'a Item> + 'a {
        let axis = |t: Tick| map.axis_saturating(t);
        let meets = move |start: i64, end: Option<i64>| {
            start < window.end && end.unwrap_or(axis(Tick::MAX)) >= window.start
        };
        let lo = Id::new(
            KindId(0),
            map.first_at(window.start.saturating_sub(self.reach.saturating_add(1))),
        );
        let from = self.driving.partition_point(|d| d.id < lo);
        let short = (self.driving[from..].iter())
            .take_while(move |d| d.start < window.end.saturating_add(self.reach))
            .filter(move |d| meets(d.start, Some(d.end)))
            .filter_map(|d| items.get(&d.id));
        let tail = match self.counted {
            Counted::None => Some(items.range(..)),
            Counted::Before(t) => Some(items.range(Id::new(KindId(0), t)..)),
            Counted::All => None,
        };
        let tail = (tail.into_iter().flatten().map(|(_, i)| i))
            .filter(move |i| meets(axis(i.start), i.end.map(axis)));
        let long = (self.held.iter())
            .filter(move |h| meets(h.start, h.end))
            .filter_map(|h| items.get(&h.id));
        Merge {
            a: short.chain(tail).peekable(),
            b: long.peekable(),
        }
    }

    /// Items starting in `[from, to)` and how many are conditions, at the coarsest level whose
    /// buckets are no wider than `per`; with `per` 0, the finest.
    pub(crate) fn count(&self, from: i64, to: i64, per: f64) -> (u64, u64) {
        self.level(per)
            .map_or((0, 0), |at| self.count_at(at, from, to))
    }

    /// The coarsest level whose buckets are no wider than `per`, else the finest; none before a
    /// level is built. It depends on the scale alone, so a frame chooses it once.
    fn level(&self, per: f64) -> Option<usize> {
        (0..self.levels.len())
            .rev()
            .find(|&k| ((1u128 << self.levels[k].shift) as f64) <= per)
            .or((!self.levels.is_empty()).then_some(0))
    }

    /// As `count`, at level `at`.
    fn count_at(&self, at: usize, from: i64, to: i64) -> (u64, u64) {
        let shift = self.levels[at].shift;
        // Buckets `a..b` of that level, by their index from zero. A level's bucket is the sum of
        // two of the level below's, so each level takes the odd one at either end, and the rest
        // the level above holds.
        let (mut a, mut b) = (from >> shift, ((to - 1) >> shift) + 1);
        let (mut c, mut m) = (0u64, 0u64);
        for (k, l) in self.levels[at..].iter().enumerate() {
            (a, b) = (a.max(l.first), b.min(l.first + l.counts.len() as i64));
            if a >= b {
                break;
            }
            let i = |j: i64| (j - l.first) as usize;
            if at + k + 1 == self.levels.len() {
                c += l.counts[i(a)..i(b)]
                    .iter()
                    .map(|&x| u64::from(x))
                    .sum::<u64>();
                m += l.marked_in(i(a), i(b));
                break;
            }
            if a & 1 == 1 {
                c += u64::from(l.counts[i(a)]);
                m += u64::from(l.marked_at(i(a)));
                a += 1;
            }
            if b & 1 == 1 {
                b -= 1;
                c += u64::from(l.counts[i(b)]);
                m += u64::from(l.marked_at(i(b)));
            }
            (a, b) = (a >> 1, b >> 1);
        }
        (c, m)
    }
}

/// Two iterators of items in id order, merged in id order.
struct Merge<A: Iterator, B: Iterator> {
    a: std::iter::Peekable<A>,
    b: std::iter::Peekable<B>,
}

impl<'a, A: Iterator<Item = &'a Item>, B: Iterator<Item = &'a Item>> Iterator for Merge<A, B> {
    type Item = &'a Item;

    fn next(&mut self) -> Option<&'a Item> {
        match (self.a.peek(), self.b.peek()) {
            (Some(x), Some(y)) if y.id < x.id => self.b.next(),
            (Some(_), _) => self.a.next(),
            (None, _) => self.b.next(),
        }
    }
}

/// An analysis's items under a graph, on the window and plot the graph drew last.
pub struct Track<'a> {
    shown: &'a Shown,
    name: &'a str,
    schema: &'a Schema,
    items: &'a std::collections::BTreeMap<Id, Item>,
    density: &'a Density,
    labels: &'a Labels,
    palette: &'a Palette,
    map: Mapping,
    settled: Tick,
    lost: &'a [Span],
    parts: bool,
    provisional: bool,
    selected: Option<Id>,
    lit: Option<Span>,
    timebase: Option<Ratio>,
    /// The lanes its rows take together, and each kind's range of them.
    lanes: usize,
    rows: Vec<std::ops::Range<usize>>,
}

impl<'a> Track<'a> {
    /// `items` are an analysis's, kept by its store, placed on the axis by `map` (its source's
    /// timeline mapping). `settled` is where decoding has reached; past it the track hatches.
    #[expect(clippy::too_many_arguments, reason = "each is the track's own")]
    pub fn new(
        shown: &'a Shown,
        name: &'a str,
        schema: &'a Schema,
        items: &'a std::collections::BTreeMap<Id, Item>,
        density: &'a Density,
        labels: &'a Labels,
        palette: &'a Palette,
        map: Mapping,
    ) -> Self {
        let (lanes, rows) = schema.layout();
        Self {
            shown,
            name,
            schema,
            items,
            density,
            labels,
            palette,
            map,
            settled: Tick::MAX,
            lost: &[],
            parts: false,
            provisional: false,
            selected: None,
            lit: None,
            timebase: None,
            lanes,
            rows,
        }
    }

    /// Where decoding has reached, on the analysis's timeline.
    pub fn settled(mut self, t: Tick) -> Self {
        self.settled = t;
        self
    }

    /// Where the analysis's input was lost, on its timeline, in order and apart, as a host holds
    /// them.
    pub fn lost(mut self, lost: &'a [Span]) -> Self {
        self.lost = lost;
        self
    }

    /// Whether a second row draws each item's spanned fields and their elements.
    pub fn parts(mut self, on: bool) -> Self {
        self.parts = on;
        self
    }

    /// The item the reader selected, outlined in ink as the focus is. The host keeps it, from
    /// `Track::clicked`.
    pub fn selected(mut self, id: Option<Id>) -> Self {
        self.selected = id;
        self
    }

    /// A span the reader points at elsewhere, on the analysis's timeline (`PanelState::lit`):
    /// washed across every row as the pointer's wash is, edged with hairlines.
    pub fn lit(mut self, span: Option<Span>) -> Self {
        self.lit = span;
        self
    }

    /// The ticks of the recording's axis a second, for the times its hover text gives. Without it
    /// the text gives only the item's label.
    pub fn timebase(mut self, timebase: Ratio) -> Self {
        self.timebase = Some(timebase);
        self
    }

    /// The item a click on the track with `response` landed on this frame, if one did.
    pub fn clicked(response: &Response) -> Option<Id> {
        response
            .ctx
            .data(|d| d.get_temp::<Option<Id>>(response.id))
            .flatten()
    }

    /// Whether the items are a provisional window's, decoded from a local start without earlier
    /// context (`Derived::provisional`). They draw at the palette's `pale` opacity, outlines
    /// dashed, and density over a dashed baseline: unlike input not decoded yet, which hatches.
    pub fn provisional(mut self, on: bool) -> Self {
        self.provisional = on;
        self
    }

    /// The height it takes: a lane's for each lane its schema's rows take, and a row for the parts
    /// where they are drawn. An item past its row's lanes at once draws as an overflow mark.
    pub fn height(&self) -> f32 {
        self.strips() as f32 * ROW
    }

    /// Its lanes, and the parts row where it has one.
    fn strips(&self) -> usize {
        self.lanes + usize::from(self.parts)
    }
}

/// The window's axis ticks across the plot's x range.
struct Scale {
    from: f64,
    per: f64,
    left: f32,
    right: f32,
}

impl Scale {
    fn x(&self, tick: f64) -> f32 {
        self.left + ((tick - self.from) / self.per) as f32
    }
}

impl Widget for Track<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let _span = tracing::debug_span!("track", name = self.name).entered();
        let p = self.palette;
        let height = self.height();
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
        let click = response
            .clicked()
            .then(|| response.interact_pointer_pos())
            .flatten();
        let (mut clicked, mut pointed) = (None, None);
        let plot = Rect::from_min_max(
            pos2(self.shown.plot.start.max(rect.left()), rect.top()),
            pos2(self.shown.plot.end.min(rect.right()), rect.bottom()),
        );
        let painter = ui.painter_at(rect);
        let row = |k: usize| {
            Rect::from_min_size(
                pos2(plot.left(), rect.top() + k as f32 * ROW),
                vec2(plot.width(), ROW),
            )
        };
        // The analysis's name at the gutter's left, and each named row's beside it, as a lane's.
        painter.text(
            pos2(rect.left() + GUTTER_PAD, row(0).center().y),
            Align2::LEFT_CENTER,
            self.name,
            p.labels.clone(),
            p.ink,
        );
        for (lane, name) in named_rows(self.schema, &self.rows) {
            painter.text(
                pos2(plot.left() - GUTTER_PAD, row(lane).center().y),
                Align2::RIGHT_CENTER,
                name,
                p.labels.clone(),
                p.ink_2,
            );
        }
        let w = &self.shown.window;
        if plot.width() < 1.0 || w.end <= w.start {
            return response;
        }
        let s = Scale {
            from: w.start as f64,
            per: (w.end - w.start) as f64 / f64::from(plot.width()),
            left: plot.left(),
            right: plot.right(),
        };
        let axis = |t: Tick| self.map.axis_saturating(t);
        let painter = ui.painter_at(plot);
        let mut shapes = Vec::new();
        // Not decoded yet: hatched, so it differs from decoded and quiet without hue.
        let settled = axis(self.settled);
        if settled < w.end {
            let x0 = s.x(settled as f64).max(plot.left());
            let wash = p.ink_2.gamma_multiply(p.pale * 0.25);
            shapes.push(Shape::rect_filled(
                Rect::from_min_max(pos2(x0, plot.top()), plot.right_bottom()),
                0.0,
                wash,
            ));
            let stroke = Stroke::new(1.0, p.hair);
            let mut x = x0 - plot.height();
            while x < plot.right() {
                shapes.push(Shape::line_segment(
                    [pos2(x, plot.bottom()), pos2(x + plot.height(), plot.top())],
                    stroke,
                ));
                x += HATCH;
            }
        }
        // Crowded where the longest item is a few points wide, or where the window holds more
        // items than its columns could show apart.
        let crowded = self.density.crowded(w, plot.width());
        let lanes: Vec<Rect> = (0..self.lanes).map(row).collect();
        let drawn = shapes.len();
        if crowded {
            let grid = bin_columns(self.shown, &s, ui.pixels_per_point());
            self.density_bins(&s, grid, lanes[0], &mut shapes);
        } else {
            let parts = self.parts.then(|| row(self.lanes));
            (clicked, pointed) = self.items(ui, &s, &lanes, parts, click, &mut shapes);
        }
        if self.provisional {
            let decoded = shapes.split_off(drawn);
            provisional(decoded, p.pale, &mut shapes);
            if crowded {
                let y = lanes[0].bottom() - PAD / 2.0;
                let line = [pos2(plot.left(), y), pos2(plot.right(), y)];
                let stroke = Stroke::new(1.0, p.ink_2.gamma_multiply(p.pale));
                shapes.extend(Shape::dashed_line(&line, stroke, DASH, GAP));
            }
        }
        // After the decoded shapes, so a provisional window's paling leaves it in ink.
        if crowded {
            self.selection_tick(&s, lanes[0], &mut shapes);
        }
        // Lost input, across every row, as the waveform shades its lost time: only the spans the
        // window meets.
        let first = self.lost.partition_point(|l| axis(l.end) <= w.start);
        for l in &self.lost[first..] {
            let (a, b) = (axis(l.start), axis(l.end));
            if a >= w.end {
                break;
            }
            let x0 = s.x(a as f64).max(plot.left());
            let x1 = s.x(b as f64).min(plot.right()).max(x0 + 1.0);
            shapes.push(Shape::rect_filled(
                Rect::from_min_max(pos2(x0, plot.top()), pos2(x1, plot.bottom())),
                0.0,
                p.attention_fill.gamma_multiply(p.shade),
            ));
        }
        if let Some(l) = self.lit {
            let (a, b) = (axis(l.start), axis(l.end));
            if a < w.end && b >= w.start {
                lit(&s, plot, a, b, p, &mut shapes);
            }
        }
        painter.extend(shapes);
        ui.data_mut(|d| d.insert_temp(response.id, clicked));
        match pointed {
            Some(item) => response.on_hover_text_at_pointer(self.hover(item)),
            None => response,
        }
    }
}

/// A lit span from axis tick `a` to `b`: the pointer's wash, edged with hairlines so it reads
/// apart from a selection's.
fn lit(s: &Scale, plot: Rect, a: i64, b: i64, p: &Palette, shapes: &mut Vec<Shape>) {
    let x0 = s.x(a as f64).clamp(plot.left(), plot.right());
    let x1 = s.x(b as f64).clamp(plot.left(), plot.right()).max(x0 + 1.0);
    let band = Rect::from_min_max(pos2(x0, plot.top()), pos2(x1, plot.bottom()));
    shapes.push(Shape::rect_filled(band, 0.0, p.wash));
    let edge = Stroke::new(1.0, p.ink_2);
    for x in [x0, x1] {
        shapes.push(Shape::line_segment(
            [pos2(x, plot.top()), pos2(x, plot.bottom())],
            edge,
        ));
    }
}

/// The columns a density bins in, those meeting `shown`'s window: the lanes' where the graph drew
/// them at this scale, so a bin lies under the column it counts; else a point wide from the
/// window's start. An answer for another scale is drawn stretched until the next comes, and its
/// columns would bin too coarsely or too finely.
fn bin_columns(shown: &Shown, s: &Scale, pixels_per_point: f32) -> Grid {
    let w = &shown.window;
    let pixel = s.per / f64::from(pixels_per_point);
    let (x0, per) = match shown.grid {
        Some(g) if (0.5..=2.0).contains(&(g.per / pixel)) => (g.x0, g.per),
        _ => (s.from, s.per),
    };
    let first = ((w.start as f64 - x0) / per).floor();
    let last = ((w.end as f64 - x0) / per).ceil();
    Grid {
        x0: x0 + first * per,
        per,
        count: (last - first).max(0.0) as usize,
    }
}

impl Track<'_> {
    /// Each of `grid`'s columns' count of items starting in it, as a bar whose height grows with
    /// the count's logarithm, and a mark at the top where any is a condition.
    fn density_bins(&self, s: &Scale, grid: Grid, row: Rect, shapes: &mut Vec<Shape>) {
        let p = self.palette;
        let Some(level) = self.density.level(grid.per) else {
            return;
        };
        let mut bins = Vec::with_capacity(grid.count);
        let mut most = 1u64;
        for k in 0..grid.count {
            let (x0, x1) = (
                grid.x0 + k as f64 * grid.per,
                grid.x0 + (k + 1) as f64 * grid.per,
            );
            let a = x0.floor() as i64;
            let b = (x1.floor() as i64).max(a + 1);
            let (c, m) = self.density.count_at(level, a, b);
            most = most.max(c);
            bins.push((x0, x1, a, b, c, m));
        }
        let scale = (most as f32 + 1.0).log2();
        let lost = |a: i64, b: i64| {
            (self.lost.iter()).any(|l| {
                let (la, lb) = (
                    self.map.axis_saturating(l.start),
                    self.map.axis_saturating(l.end),
                );
                la < b && a < lb
            })
        };
        for &(x0, x1, a, b, c, m) in &bins {
            if c == 0 && m == 0 {
                continue;
            }
            let x = s.x(x0).max(s.left);
            let x1 = s.x(x1).min(s.right).max(x);
            let h = ((c as f32 + 1.0).log2() / scale * (row.height() - 2.0 * PAD)).max(1.0);
            let ink = match lost(a, b) {
                true => p.ink_2.gamma_multiply(p.pale),
                false => p.ink_2,
            };
            // A part that is a condition marks the column it starts in, which may hold no item
            // of the top row.
            if c > 0 {
                shapes.push(Shape::rect_filled(
                    Rect::from_min_max(
                        pos2(x, row.bottom() - PAD - h),
                        pos2(x1, row.bottom() - PAD),
                    ),
                    0.0,
                    ink,
                ));
            }
            if m > 0 {
                shapes.push(Shape::rect_filled(
                    Rect::from_min_max(pos2(x, row.top()), pos2(x1, row.top() + PAD)),
                    0.0,
                    p.attention_ink,
                ));
            }
        }
    }

    /// The selected item's start, where the window holds it, as an ink tick across the density's
    /// row, so the selection stays in sight at every zoom. Where the track holds no item of its
    /// id, at its anchor, which lies at or after its start.
    fn selection_tick(&self, s: &Scale, row: Rect, shapes: &mut Vec<Shape>) {
        let Some(id) = self.selected else {
            return;
        };
        let at = self.items.get(&id).map_or(id.anchor, |i| i.start);
        let t = self.map.axis_saturating(at);
        if !self.shown.window.contains(&t) {
            return;
        }
        let x = s.x(t as f64);
        shapes.push(Shape::line_segment(
            [pos2(x, row.top()), pos2(x, row.bottom())],
            Stroke::new(2.0, self.palette.ink),
        ));
    }

    /// The items the window meets: boxes with the fullest label that fits, conditions outlined
    /// in the attention ink, and in the parts row their spanned fields and elements. The item
    /// drawn under `click`, a point clicked this frame, if any, and the one under the pointer.
    fn items(
        &self,
        ui: &Ui,
        s: &Scale,
        lanes: &[Rect],
        parts: Option<Rect>,
        click: Option<egui::Pos2>,
        shapes: &mut Vec<Shape>,
    ) -> (Option<Id>, Option<&Item>) {
        let (mut clicked, mut pointed) = (None, None);
        let p = self.palette;
        let w = &self.shown.window;
        let axis = |t: Tick| self.map.axis_saturating(t) as f64;
        let pointer = ui.input(|i| i.pointer.hover_pos());
        let least = Least::new(ui);
        // Where each lane's last item ends, in axis ticks, an instant taking its tick. A box is
        // at least a point wide and may reach over the next item's start: only items that
        // overlap in time take another lane.
        let mut ends = vec![f64::NEG_INFINITY; lanes.len()];
        let meeting = self.density.meeting(self.items, &self.map, w, self.settled);
        for item in meeting {
            let start = axis(item.start);
            let end = axis(item.end.unwrap_or(self.settled));
            let (x0, x1) = (s.x(start).max(s.left), s.x(end).min(s.right));
            let x1 = x1.max(x0 + 1.0);
            let row = (self.rows.get(usize::from(item.id.kind.0))).map_or(0..1, Clone::clone);
            let Some(lane) = row.clone().find(|&l| ends[l] <= start) else {
                // Every lane of its row holds an item it overlaps: an overflow mark over the
                // first lane instead of a box.
                let top = lanes[row.start].top();
                shapes.push(Shape::line_segment(
                    [pos2(x0, top), pos2(x0, top + PAD)],
                    Stroke::new(1.0, p.attention_ink),
                ));
                continue;
            };
            ends[lane] = end.max(start + 1.0);
            let row = lanes[lane];
            let r = Rect::from_min_max(pos2(x0, row.top() + PAD), pos2(x1, row.bottom() - PAD));
            if pointer.is_some_and(|q| r.contains(q)) {
                shapes.push(Shape::rect_filled(r, 2.0, p.wash));
                pointed = Some(item);
            }
            if click.is_some_and(|q| r.contains(q)) {
                clicked = Some(item.id);
            }
            let marked = condition(item);
            let stroke = match (self.selected == Some(item.id), marked) {
                (true, _) => Stroke::new(2.0, p.ink),
                (false, true) => Stroke::new(1.0, p.attention_ink),
                (false, false) => Stroke::new(1.0, p.ink_2),
            };
            shapes.push(Shape::rect_stroke(r, 2.0, stroke, egui::StrokeKind::Inside));
            let room = r.width() - 2.0 * PAD;
            // A box narrower than any glyph holds no label: none is formatted or laid out.
            let holds = least.holds(room, &p.labels);
            let labels = self.labels.of(self.schema, item.id.kind);
            let find = |id: &Id| closed(self.items, id);
            let tried = (labels.iter()).filter(|l| holds && l.applies_with(item, &find));
            for t in tried {
                let text = self.schema.label_text_with(t, item, &find);
                if text.is_empty() {
                    continue;
                }
                let galley = ui.painter().layout_no_wrap(text, p.labels.clone(), p.ink);
                if galley.size().x <= room {
                    let at = pos2(r.left() + PAD, r.center().y - galley.size().y / 2.0);
                    shapes.push(Shape::galley(at, galley, p.ink));
                    break;
                }
            }
            if let Some(prow) = parts {
                self.parts_of(ui, s, item, prow, &least, shapes);
            }
        }
        (clicked, pointed)
    }

    /// An item's spanned fields, each its stretch with its value where it fits; where its
    /// sequence's cells are wide enough, their elements instead. A stretch with less room than
    /// the figures' narrowest glyph holds no text.
    fn parts_of(
        &self,
        ui: &Ui,
        s: &Scale,
        item: &Item,
        row: Rect,
        least: &Least<'_>,
        shapes: &mut Vec<Shape>,
    ) {
        let p = self.palette;
        let axis = |t: Tick| self.map.axis_saturating(t) as f64;
        let kind = self.schema.kind(item.id.kind);
        let rule = Stroke::new(1.0, p.hair);
        for f in &item.fields {
            let Some(span) = f.span else { continue };
            let (x0, x1) = (s.x(axis(span.start)), s.x(axis(span.end)));
            if x1 < s.left || x0 > s.right {
                continue;
            }
            let r = Rect::from_min_max(
                pos2(x0.max(s.left), row.top() + PAD),
                pos2(x1.min(s.right), row.bottom() - PAD),
            );
            let role = f
                .driver
                .and_then(|d| self.schema.roles.get(usize::from(d.0)))
                .and_then(|name| p.roles.get(name.as_ref()))
                .and_then(|look| look.colour);
            if let Some(c) = role {
                shapes.push(Shape::rect_filled(r, 0.0, c.gamma_multiply(p.part)));
            }
            shapes.push(Shape::rect_stroke(r, 1.0, rule, egui::StrokeKind::Inside));
            // The sequence named as the field holds its bits.
            let name = kind.and_then(|k| k.fields.get(usize::from(f.field.0)).map(|d| &d.name));
            let seq = kind.and_then(|k| {
                (k.sequences.iter())
                    .position(|q| Some(&q.name) == name)
                    .map(|i| escapement_tickwave_decode::SeqId(i as u16))
            });
            let elements: &[Element] = seq.map_or(&[], |q| item.seq(q));
            let cell = elements
                .first()
                .map_or(0.0, |e| s.x(axis(e.cell.end)) - s.x(axis(e.cell.start)));
            if cell >= BIT {
                for e in elements {
                    let (a, b) = (s.x(axis(e.cell.start)), s.x(axis(e.cell.end)));
                    if b < s.left || a > s.right {
                        continue;
                    }
                    shapes.push(Shape::line_segment(
                        [
                            pos2(a, row.bottom() - PAD - 4.0),
                            pos2(a, row.bottom() - PAD),
                        ],
                        rule,
                    ));
                    let galley =
                        ui.painter()
                            .layout_no_wrap(e.value.to_string(), p.figures.clone(), p.ink);
                    let at = pos2(
                        (a + b) / 2.0 - galley.size().x / 2.0,
                        row.center().y - galley.size().y / 2.0,
                    );
                    shapes.push(Shape::galley(at, galley, p.ink));
                }
                continue;
            }
            if !least.holds(r.width() - 2.0 * PAD, &p.figures) {
                continue;
            }
            // Its value where that fits, else its field's name, else the short name its field
            // declares or the name's first three letters, else nothing.
            let value = self.schema.value_text(item.id.kind, f.field, &f.value);
            let field = name.map_or(String::new(), |n| n.to_string());
            let decl = kind.and_then(|k| k.fields.get(usize::from(f.field.0)));
            let short = (decl.and_then(|d| d.short.as_ref()))
                .map_or_else(|| field.chars().take(3).collect(), |s| s.to_string());
            for text in [value, field, short] {
                if text.is_empty() {
                    continue;
                }
                let galley = ui
                    .painter()
                    .layout_no_wrap(text, p.figures.clone(), p.ink_2);
                if galley.size().x <= r.width() - 2.0 * PAD {
                    let at = pos2(r.left() + PAD, r.center().y - galley.size().y / 2.0);
                    shapes.push(Shape::galley(at, galley, p.ink_2));
                    break;
                }
            }
        }
    }
}

impl Track<'_> {
    /// What resting the pointer on `item` shows: the first of its labels that applies
    /// (`Schema::label_from`), then its start and duration.
    fn hover(&self, item: &Item) -> String {
        let labels = self.labels.of(self.schema, item.id.kind);
        let label = (self.schema).label_from_with(labels, item, &|id| closed(self.items, id));
        match self.timebase {
            Some(tb) => format!("{label}\n{}", when(&self.map, tb, item.start, item.end)),
            None => label,
        }
    }
}

/// Whether a room holds any text: none is narrower than its font's narrowest glyph. That is
/// measured for each font at most once a frame, and only for a room narrower than the font's size,
/// which holds the narrowest glyph of any font.
struct Least<'u> {
    ui: &'u Ui,
    fonts: std::cell::RefCell<Vec<(egui::FontId, f32)>>,
}

impl<'u> Least<'u> {
    fn new(ui: &'u Ui) -> Self {
        Self {
            ui,
            fonts: Default::default(),
        }
    }

    fn holds(&self, room: f32, font: &egui::FontId) -> bool {
        if room >= font.size {
            return true;
        }
        let mut fonts = self.fonts.borrow_mut();
        let least = match fonts.iter().find(|(f, _)| f == font) {
            Some(&(_, w)) => w,
            None => {
                let w = narrowest(self.ui, font);
                fonts.push((font.clone(), w));
                w
            }
        };
        room >= least
    }
}

/// The width of the narrowest of the glyphs ASCII text is narrowest in, in `font`: a label is
/// trimmed, so none is narrower.
fn narrowest(ui: &Ui, font: &egui::FontId) -> f32 {
    ui.fonts_mut(|f| {
        ['.', ',', '\'', 'i', 'l', '!', '|', ':']
            .into_iter()
            .map(|c| f.glyph_width(font, c))
            .fold(f32::INFINITY, f32::min)
    })
}

/// `decoded`, a track's items or density, into `out` as a provisional window's: each outline
/// dashed, and every colour at opacity `pale`.
fn provisional(decoded: Vec<Shape>, pale: f32, out: &mut Vec<Shape>) {
    for shape in decoded {
        match shape {
            Shape::Rect(r) => {
                let fill = r.fill.gamma_multiply(pale);
                if fill.a() > 0 {
                    out.push(Shape::rect_filled(r.rect, r.corner_radius, fill));
                }
                if r.stroke.width > 0.0 {
                    let q = r.rect;
                    let path = [
                        q.left_top(),
                        q.right_top(),
                        q.right_bottom(),
                        q.left_bottom(),
                        q.left_top(),
                    ];
                    let stroke = Stroke::new(r.stroke.width, r.stroke.color.gamma_multiply(pale));
                    out.extend(Shape::dashed_line(&path, stroke, DASH, GAP));
                }
            }
            Shape::LineSegment { points, stroke } => {
                let stroke = Stroke::new(stroke.width, stroke.color.gamma_multiply(pale));
                out.push(Shape::line_segment(points, stroke));
            }
            Shape::Text(mut t) => {
                t.opacity_factor *= pale;
                out.push(Shape::Text(t));
            }
            other => out.push(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A density bins in the lanes' columns where the graph drew them at this scale, across the
    /// whole window though the answer held covers less; at another scale, or with none, in the
    /// plot's points from the window's start.
    #[test]
    fn a_density_bins_in_the_lanes_columns_drawn_at_its_scale_else_in_points() {
        let s = Scale {
            from: 1000.0,
            per: 10.0,
            left: 0.0,
            right: 100.0,
        };
        let mut shown = Shown::new(1000..2000, 0.0..100.0);
        let grid = |x0: f64, per: f64, count: usize| Grid { x0, per, count };
        let points = grid(1000.0, 10.0, 100);
        assert_eq!(bin_columns(&shown, &s, 1.0), points);
        // The lanes' columns, 5 ticks off the window's start and drawn over part of it.
        let lanes = |per: f64| Some(grid(1005.0, per, 20));
        shown.grid = lanes(10.0);
        assert_eq!(bin_columns(&shown, &s, 1.0), grid(995.0, 10.0, 101));
        // At two pixels a point, columns half a point wide.
        shown.grid = lanes(5.0);
        assert_eq!(bin_columns(&shown, &s, 2.0), grid(1000.0, 5.0, 200));
        // Half and twice a pixel, a scale's rounding, still the lanes'.
        assert_eq!(bin_columns(&shown, &s, 1.0), grid(1000.0, 5.0, 200));
        shown.grid = lanes(20.0);
        assert_eq!(bin_columns(&shown, &s, 1.0), grid(985.0, 20.0, 51));
        // An answer for a scale further off: points.
        for per in [4.9, 20.5, 80.0] {
            shown.grid = lanes(per);
            assert_eq!(bin_columns(&shown, &s, 1.0), points, "{per}");
        }
    }

    /// A decode record's overview counts its starts and conditions at its finest shift, and its
    /// summaries as items: a window over columns at least a bucket wide, crowded by count, it
    /// draws as it is; over narrower ones, or with few enough items to draw apart, it doesn't,
    /// and holds a coarse window crowded whatever its count.
    #[test]
    fn an_overview_draws_a_crowded_window_down_to_its_finest_buckets() {
        let count = |kind, conditions, buckets: Vec<(u64, u64)>| rec::Count {
            kind,
            conditions,
            buckets,
        };
        // Buckets of 2^10 ticks: 300 starts in bucket 5, 2 conditions there, and a start at 40.
        let record = rec::Density {
            shift: 10,
            counts: vec![
                count(0, false, vec![(5, 200), (40, 1)]),
                count(0, true, vec![(5, 2)]),
                count(1, false, vec![(5, 100)]),
            ],
        };
        let mut summary = Item::new(Id::new(KindId(2), 7_000), 7_000);
        summary.end = Some(9_000);
        summary.status = Some(Status::Complete);
        let summaries = BTreeMap::from([(summary.id, summary)]);
        let d = Density::overview(&record, &summaries, &Mapping::IDENTITY);
        assert_eq!((d.items(), d.top()), (302, 302));
        assert_eq!(d.count(5 << 10, 6 << 10, 0.0), (300, 2));
        assert_eq!(d.count(0, 41 << 10, f64::from(1u32 << 12)), (302, 2));
        assert_eq!(
            d.count(7_000, 7_001, 0.0),
            (1, 0),
            "the summary, in its bucket"
        );
        let bucket = 5 << 10..6 << 10;
        // 300 in a bucket: crowded over 100 points; over a bucket a point, drawn as it is.
        let wide = 0..100 << 10;
        assert!(d.draws(&wide, 100.0) && d.crowded(&wide, 100.0));
        // Columns narrower than a bucket: crowded, and not drawn as it is, for a chain to derive.
        assert!(!d.draws(&bucket, 100.0) && d.crowded(&bucket, 100.0));
        // Few enough to draw apart, over columns two buckets wide: not drawn as it is, for a
        // chain to derive, and crowded for its columns alone; over columns narrower, not crowded.
        let far = 30 << 10..230 << 10;
        assert!(!d.draws(&far, 100.0) && d.crowded(&far, 100.0));
        assert!(!d.crowded(&(30 << 10..50 << 10), 100.0));
        // A tally is never an overview.
        let mut t = Density::default();
        t.tally(&[], &Mapping::IDENTITY);
        assert!(!t.draws(&wide, 100.0));
    }

    /// A record's finest level spanning more than `FINEST` buckets at its shift is held a level
    /// coarser, two buckets a bucket: the overview draws only columns at least that coarser
    /// bucket wide, and leaves narrower ones, though wider than the record's, to a chain.
    #[test]
    fn an_overview_coarser_than_its_records_finest_level_draws_only_its_own_buckets() {
        // 300 starts in bucket 0 and one in bucket 2^20 + 1, a tick a bucket: 2^20 + 2 buckets.
        let record = rec::Density {
            shift: 0,
            counts: vec![rec::Count {
                kind: 0,
                conditions: false,
                buckets: vec![(0, 300), ((1 << 20) + 1, 1)],
            }],
        };
        let d = Density::overview(&record, &BTreeMap::new(), &Mapping::IDENTITY);
        assert_eq!(
            d.levels[0].shift, 1,
            "the record's level holds more than FINEST"
        );
        assert_eq!(d.count(0, 2, 0.0), (300, 0));
        // Columns of 1.5 ticks: wider than the record's buckets, narrower than its own.
        assert!(
            !d.draws(&(0..150), 100.0),
            "drawn though its buckets are wider than a column"
        );
        assert!(d.crowded(&(0..150), 100.0));
        // Columns of 2 ticks, its buckets' width: drawn as it is.
        assert!(d.draws(&(0..200), 100.0));
    }

    /// `count` summed bucket by bucket at the level it picks.
    fn flat(d: &Density, from: i64, to: i64, per: f64) -> (u64, u64) {
        let Some(l) = (d.levels.iter())
            .rev()
            .find(|l| ((1u128 << l.shift) as f64) <= per)
            .or(d.levels.first())
        else {
            return (0, 0);
        };
        let a = ((from >> l.shift) - l.first).max(0) as usize;
        let b = ((((to - 1) >> l.shift) - l.first + 1).max(0) as usize).min(l.counts.len());
        if a >= b {
            return (0, 0);
        }
        let c = l.counts[a..b].iter().map(|&x| u64::from(x)).sum();
        let m = l.marked_in(a, b);
        (c, m)
    }

    /// Items starting in time order, some long and some closing incomplete, opened and closed in
    /// batches as a forward pass would, with a density grown after each to the start frontier.
    /// The store keeps `keep`. Each snapshot is the density, the store's items and the frontier.
    #[expect(clippy::type_complexity, reason = "a test's tuple")]
    fn grown(
        seed: u64,
        keep: Span,
    ) -> (
        escapement_tickwave_decode::Store,
        Density,
        Vec<(Density, BTreeMap<Id, Item>, Tick)>,
    ) {
        use escapement_tickwave_decode::{Cause, Op, Store};
        let mut rng = seed;
        let mut next = |n: u64| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng % n
        };
        let map = Mapping::new(
            0,
            0,
            escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
        );
        // (start, end, incomplete, anchor), by start; one in five anchored inside it.
        let mut items = vec![];
        let mut t = -2_000_000i64;
        for _ in 0..4_000 {
            t += 1 + next(1_000) as i64;
            let len = match next(50) {
                0 => 200_000 + next(2_000_000) as i64,
                _ => 1 + next(800) as i64,
            };
            let anchor = if next(5) == 0 {
                t + next(len as u64) as i64
            } else {
                t
            };
            items.push((t, t + len, next(7) == 0, anchor));
        }
        // The first long and anchored near its end, so it is counted after items starting later.
        if let Some(first) = items.first_mut() {
            *first = (first.0, first.0 + 1_000_000, false, first.0 + 999_000);
        }
        let mut store = Store::with_keep(vec![keep]);
        let mut d = Density::default();
        let mut snapshots = vec![];
        let (mut opened, mut closed) = (0, vec![false; items.len()]);
        while opened < items.len() || closed.iter().any(|c| !c) {
            // Open up to the next few starts, then close everything ending before the last.
            let upto = (opened + 1 + next(60) as usize).min(items.len());
            let now = items.get(upto).map_or(i64::MAX, |i| i.0);
            let mut ops = vec![];
            for (k, &(start, _, _, anchor)) in items.iter().enumerate().take(upto).skip(opened) {
                let id = Id::new(KindId((k % 3) as u16), anchor);
                ops.push(Op::Open {
                    id,
                    parent: None,
                    start,
                });
            }
            opened = upto;
            for (k, &(_, end, bad, anchor)) in items.iter().enumerate().take(opened) {
                if !closed[k] && end <= now {
                    let id = Id::new(KindId((k % 3) as u16), anchor);
                    let status = if bad {
                        Status::Incomplete(Cause(0))
                    } else {
                        Status::Complete
                    };
                    ops.push(Op::Close { id, end, status });
                    closed[k] = true;
                }
            }
            store.apply_batch(&ops, 1 << 20).unwrap();
            // A host's frontier can lag where the items are: no new one starts before it. At no
            // lag, the next item is anchored at the frontier itself.
            let lag = if next(3) == 0 { 0 } else { next(5_000) as i64 };
            let frontier = now.saturating_sub(lag);
            d.grow(store.items(), &map, condition, frontier);
            snapshots.push((d.clone(), store.items().clone(), frontier));
        }
        (store, d, snapshots)
    }

    fn all() -> Span {
        Span {
            start: Tick::MIN,
            end: Tick::MAX,
        }
    }

    /// The paint of every item of `items` that `of` gives, as `driver_paints` writes it.
    fn paint_of<'a>(
        schema: &Schema,
        of: impl Iterator<Item = &'a Item>,
        map: &Mapping,
        w: &std::ops::Range<i64>,
    ) -> Vec<Driven> {
        let axis = |t: Tick| map.axis_saturating(t);
        let mut out = vec![];
        for item in of {
            for f in &item.fields {
                let (Some(span), Some(d)) = (f.span, f.driver) else {
                    continue;
                };
                let span = axis(span.start)..axis(span.end);
                if usize::from(d.0) < schema.roles.len() && span.end > w.start && span.start < w.end
                {
                    out.push(Driven { role: d.0, span });
                }
            }
        }
        out
    }

    /// A store growing as a host's does, its items driven over fields set as they open or later,
    /// some long, some with a part that is driven itself; and the paint `driver_paints` takes at
    /// each snapshot is the paint of every item the window meets, in id order, as walking each
    /// of them gives it. Once with the frontier always behind, so long items turn short as more
    /// are counted, and once at no lag a third of the time.
    #[test]
    fn the_paint_from_the_driven_items_is_the_paint_of_every_item() {
        paint_of_every_item(false);
        paint_of_every_item(true);
    }

    fn paint_of_every_item(no_lag: bool) {
        use escapement_tickwave_decode::{FieldId, Op, Role, Store};
        let mut rng = 0xd71e_u64;
        let mut next = |n: u64| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng % n
        };
        let map = Mapping::new(
            0,
            0,
            escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
        );
        let schema = Schema::new(vec![]).with_roles(["probe", "target"]);
        let driven = |id, field, start, end, role| Op::Set {
            id,
            field: FieldId(field),
            value: Value::Phase,
            span: Some(Span { start, end }),
            driver: Some(Role(role)),
        };
        // (start, end, anchor, driven when it opens, driven when it closes, with a driven part)
        let mut items = vec![];
        let mut t = 0i64;
        for _ in 0..3_000 {
            // Apart by more than an anchor can lie past its start, so no two ids meet.
            t += 11 + next(400) as i64;
            let len = match next(40) {
                0 => 100_000 + next(400_000) as i64,
                _ => 10 + next(600) as i64,
            };
            let anchor = t + if next(4) == 0 { next(10) as i64 } else { 0 };
            items.push((t, t + len, anchor, next(3) == 0, next(3) == 0, next(5) == 0));
        }
        let mut store = Store::with_keep(vec![all()]);
        let mut d = Density::default();
        let (mut opened, mut closed) = (0, vec![false; items.len()]);
        let mut now = 0;
        let mut checked = 0;
        while closed.iter().any(|c| !c) {
            now += 1 + next(20_000) as i64;
            let mut ops = vec![];
            let upto = items.partition_point(|i| i.0 < now);
            let opening = items.iter().enumerate().take(upto).skip(opened);
            for (k, &(start, end, anchor, at_open, _, part)) in opening {
                let id = Id::new(KindId(0), anchor);
                ops.push(Op::Open {
                    id,
                    parent: None,
                    start,
                });
                if at_open {
                    ops.push(driven(id, 0, start, start + 5, (k % 2) as u16));
                }
                if part {
                    let p = Id::new(KindId(1), start);
                    ops.push(Op::Open {
                        id: p,
                        parent: Some(id),
                        start,
                    });
                    ops.push(driven(p, 0, start, (start + 4).min(end), 1));
                    ops.push(Op::Close {
                        id: p,
                        end: (start + 4).min(end),
                        status: Status::Complete,
                    });
                }
            }
            opened = upto;
            for (&(_, end, anchor, _, at_close, _), closed) in
                items.iter().zip(&mut closed).take(opened)
            {
                if !*closed && end <= now {
                    let id = Id::new(KindId(0), anchor);
                    if at_close {
                        ops.push(driven(id, 1, end - 3, end, 0));
                    }
                    ops.push(Op::Close {
                        id,
                        end,
                        status: Status::Complete,
                    });
                    *closed = true;
                }
            }
            store.apply_batch(&ops, 1 << 20).unwrap();
            // At no lag, a short item still open is counted, and closes after later ones are.
            let lag = if no_lag && next(3) == 0 {
                0
            } else {
                next(30_000) as i64
            };
            let frontier = now.saturating_sub(lag);
            d.grow(store.items(), &map, condition, frontier);
            for _ in 0..8 {
                let from = next(now.max(1) as u64 + 50_000) as i64 - 20_000;
                let w = from..from + 1 + next(60_000) as i64;
                let got = driver_paints(&schema, store.items(), &d, &map, &w, 1e12);
                // Before an item is counted every window is crowded, and draws no paint.
                if d.crowded(&w, 1e12) {
                    assert!(got.is_empty());
                    continue;
                }
                let walked = paint_of(
                    &schema,
                    d.meeting(store.items(), &map, &w, Tick::MAX),
                    &map,
                    &w,
                );
                let every = (store.items().values())
                    .filter(|i| i.start < w.end && i.end.unwrap_or(Tick::MAX) >= w.start);
                assert_eq!(got, walked, "{w:?} at {now}, frontier {frontier}");
                assert_eq!(got, paint_of(&schema, every, &map, &w), "{w:?} at {now}");
                checked += usize::from(!got.is_empty());
            }
        }
        assert!(checked > 100, "windows that hold paint: {checked}");
        assert!(d.driving.len() > 1_000, "{}", d.driving.len());
        assert!(
            d.held.iter().any(|h| h.drives),
            "a long driven item is held"
        );
    }

    /// A window chain's density counts starts over its axis alone, however far before it the
    /// chain's items start, its finest level as fine as `WINDOW_FINEST` buckets over the axis
    /// allow. Over the axis it counts what lies there exactly, at that level's buckets, and finds
    /// every item that meets a window inside it, those starting before the axis too.
    #[test]
    fn a_window_density_counts_over_its_axis_alone() {
        let map = Mapping::new(
            0,
            0,
            escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
        );
        let (store, _, _) = grown(0x5ea1, all());
        let items = store.items();
        // 600,000 ticks of the store's 2,000,000 of starts.
        let axis = -1_000_000..-400_000;
        let mut d = Density::within(&axis);
        d.grow(items, &map, condition, Tick::MAX);
        assert_eq!(
            d.levels[0].shift, 3,
            "75,000 buckets of 8 ticks, where 2^17 buckets of 4 can't span the axis"
        );
        let top_starting = |from: i64, to: i64| {
            (items.values())
                .filter(|i| i.parent.is_none() && from <= i.start && i.start < to)
                .count() as u64
        };
        let mut rng = 0x51ed_u64;
        let mut next = |n: u64| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng % n
        };
        for _ in 0..300 {
            let from = axis.start + 8 * next(70_000) as i64;
            let to = (from + 8 * (1 + next(5_000) as i64)).min(axis.end);
            assert_eq!(
                d.count(from, to, 0.0).0,
                top_starting(from, to),
                "{from}..{to}"
            );
            let window = from..to;
            let found: Vec<Id> = d
                .meeting(items, &map, &window, Tick::MAX)
                .map(|i| i.id)
                .collect();
            let meets: Vec<Id> = (items.values())
                .filter(|i| i.start < to && i.end.unwrap_or(Tick::MAX) >= from)
                .map(|i| i.id)
                .collect();
            assert_eq!(found, meets, "{from}..{to}");
        }
    }

    /// A density tallied from a pass that keeps nothing, batch by batch in the order items close,
    /// counts as one built from a store that kept them all.
    #[test]
    fn a_tallied_density_counts_as_one_built_from_the_kept_items() {
        let map = Mapping::new(
            0,
            0,
            escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
        );
        let (store, _, _) = grown(0x7a11, all());
        let built = Density::of(store.items(), &map, condition);
        let mut closed: Vec<Closed> = store.items().values().filter_map(Closed::of).collect();
        closed.sort_by_key(|c| (c.end, c.id));
        let mut tallied = Density::default();
        let mut rng = 0x9e37_u64;
        let mut next = |n: u64| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng % n
        };
        let mut rest = &closed[..];
        while !rest.is_empty() {
            let (batch, more) = rest.split_at((1 + next(90) as usize).min(rest.len()));
            tallied.tally(batch, &map);
            rest = more;
        }
        assert_eq!(tallied.items(), built.items());
        assert_eq!(tallied.longest, built.longest);
        for _ in 0..400 {
            let from = -2_100_000 + next(4_500_000) as i64;
            let to = from + 1 + next(3_000_000) as i64;
            let per = [0.0, 1.0, 37.0, 4096.0, 1e9][next(5) as usize];
            assert_eq!(tallied.count(from, to, per), built.count(from, to, per));
            let w = from..to;
            assert_eq!(tallied.crowded(&w, 800.0), built.crowded(&w, 800.0));
        }
        let marked = closed.iter().filter(|c| closed_condition(c)).count() as u64;
        assert!(marked > 0);
        assert_eq!(tallied.count(i64::MIN / 2, i64::MAX / 2, 1e18).1, marked);
    }

    #[test]
    fn a_density_grown_with_its_store_counts_as_one_built_at_the_end() {
        let map = Mapping::new(
            0,
            0,
            escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
        );
        let (store, grown, _) = grown(0x5eed, all());
        let built = Density::of(store.items(), &map, condition);
        assert_eq!(grown.items(), built.items());
        assert_eq!(grown.items(), store.items().len() as u64);
        assert_eq!(grown.longest, built.longest);
        // The long items, 200,000 ticks and more, held apart; the short ones within reach.
        assert!(grown.reach <= 800, "{}", grown.reach);
        let long = (store.items().values())
            .filter(|i| i.end.unwrap() - i.start >= 200_000)
            .count();
        assert_eq!(grown.held.len(), long);
        let mut rng = 0x1234_u64;
        let mut next = |n: u64| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng % n
        };
        for _ in 0..400 {
            let from = -2_100_000 + next(4_500_000) as i64;
            let to = from + 1 + next(3_000_000) as i64;
            let per = [0.0, 1.0, 37.0, 4096.0, 1e9][next(5) as usize];
            assert_eq!(grown.count(from, to, per), built.count(from, to, per));
            let w = from..to;
            let ids = |d: &Density| -> Vec<Id> {
                d.meeting(store.items(), &map, &w, Tick::MAX)
                    .map(|i| i.id)
                    .collect()
            };
            assert_eq!(ids(&grown), ids(&built), "{w:?}");
        }
    }

    #[test]
    fn a_growing_density_finds_every_item_and_counts_every_counted_one_at_each_snapshot() {
        let map = Mapping::new(
            0,
            0,
            escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
        );
        let (_, _, snapshots) = grown(0xfeed, all());
        let mut rng = 0x77_u64;
        let mut next = |n: u64| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng % n
        };
        assert!(snapshots.len() > 50);
        for (d, items, frontier) in snapshots.iter().step_by(5) {
            let levels = &d.levels;
            assert!(levels[0].counts.len() <= FINEST && levels.last().unwrap().counts.len() <= 2);
            assert!(levels.windows(2).all(|l| l[1].shift == l[0].shift + 1));
            // Counted: the items anchored before the frontier, as a density built over them.
            let counted: BTreeMap<Id, Item> = (items.iter())
                .filter(|(id, _)| id.anchor < *frontier)
                .map(|(id, i)| (*id, i.clone()))
                .collect();
            let built = Density::of(&counted, &map, condition);
            assert_eq!(d.items(), built.items());
            for _ in 0..40 {
                let from = -2_100_000 + next(4_500_000) as i64;
                let w = from..from + 1 + next(400_000) as i64;
                let per = [0.0, 1.0, 37.0, 4096.0, 1e9][next(5) as usize];
                assert_eq!(
                    d.count(w.start, w.end, per),
                    built.count(w.start, w.end, per)
                );
                // And at the finest level, against the counted items' starts bucket by bucket.
                let s = d.levels[0].shift;
                let (a, b) = (w.start >> s, (w.end - 1) >> s);
                let inside = (counted.values()).filter(|i| (a..=b).contains(&(i.start >> s)));
                let marked = inside.clone().filter(|i| condition(i)).count() as u64;
                assert_eq!(
                    d.count(w.start, w.end, 0.0),
                    (inside.count() as u64, marked)
                );
                // Found: every item the window meets, an open one reaching past it.
                let want: Vec<Id> = (items.values())
                    .filter(|i| i.start < w.end && i.end.unwrap_or(Tick::MAX) >= w.start)
                    .map(|i| i.id)
                    .collect();
                let got: Vec<Id> = (d.meeting(items, &map, &w, Tick::MAX))
                    .map(|i| i.id)
                    .collect();
                assert_eq!(got, want, "{w:?} at {frontier}");
            }
        }
    }

    #[test]
    fn a_growing_density_over_a_store_that_keeps_a_span_finds_only_what_it_keeps() {
        let map = Mapping::new(
            0,
            0,
            escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
        );
        let keep = Span {
            start: -500_000,
            end: 500_000,
        };
        let (store, d, _) = grown(0xabcd, keep);
        let w = -3_000_000..3_000_000;
        let found: Vec<Id> = (d.meeting(store.items(), &map, &w, Tick::MAX))
            .map(|i| i.id)
            .collect();
        let kept: Vec<Id> = store.items().keys().copied().collect();
        assert_eq!(found, kept);
    }

    #[test]
    fn the_cut_between_short_and_long_rises_as_long_items_become_common() {
        use escapement_tickwave_decode::{Op, Store};
        let map = Mapping::new(
            0,
            0,
            escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
        );
        let mut store = Store::with_keep(vec![all()]);
        let put = |store: &mut Store, k: i64, len: i64| {
            let (id, start) = (Id::new(KindId(0), k * 100), k * 100);
            let ops = [
                Op::Open {
                    id,
                    parent: None,
                    start,
                },
                Op::Close {
                    id,
                    end: start + len,
                    status: Status::Complete,
                },
            ];
            store.apply_batch(&ops, 8).unwrap();
        };
        // A few items 3,000 ticks long among short ones: held apart.
        for k in 0..25 {
            put(&mut store, k, if k % 5 == 0 { 3_000 } else { 1 + k % 10 });
        }
        let mut d = Density::default();
        d.grow(store.items(), &map, condition, 2_500);
        let long = d.long;
        assert_eq!(d.held.len(), 5);
        // Then two thousand more of them: holding them all apart would cost more than reaching.
        for k in 25..2_025 {
            put(&mut store, k, 3_000);
        }
        d.grow(store.items(), &map, condition, Tick::MAX);
        assert!(d.long > long && d.held.is_empty() && d.reach >= 3_000);
        for from in (-5_000..210_000).step_by(1_700) {
            let w = from..from + 900;
            let want: Vec<Id> = (store.items().values())
                .filter(|i| i.start < w.end && i.end.unwrap() >= w.start)
                .map(|i| i.id)
                .collect();
            let got: Vec<Id> = (d.meeting(store.items(), &map, &w, Tick::MAX))
                .map(|i| i.id)
                .collect();
            assert_eq!(got, want, "{w:?}");
        }
    }

    /// On a timeline that is not the axis, as an aligned source's or one slower than the axis's,
    /// a window finds every item it meets on the axis.
    #[test]
    fn a_density_finds_what_a_window_meets_on_a_timeline_that_is_not_the_axis() {
        use escapement_tickwave_decode::{Op, Store};
        use escapement_tickwave_view::format::model::Ratio;
        let mut store = Store::with_keep(vec![all()]);
        for k in 0..1_000 {
            let (id, start) = (Id::new(KindId(0), k * 100), k * 100);
            let ops = [
                Op::Open {
                    id,
                    parent: None,
                    start,
                },
                Op::Close {
                    id,
                    end: start + 40,
                    status: Status::Complete,
                },
            ];
            store.apply_batch(&ops, 8).unwrap();
        }
        let m = |n| Ratio::integer(n).unwrap();
        for map in [
            Mapping::new(1_000_000, 0, m(1)),
            Mapping::new(0, 0, m(2)),
            Mapping::new(-300, 50, m(3)),
        ] {
            let mut d = Density::default();
            d.grow(store.items(), &map, condition, Tick::MAX);
            let axis = |t| map.axis_saturating(t);
            for at in (0..100_000).step_by(7_919) {
                let w = axis(at)..axis(at) + 500;
                let want: Vec<Id> = (store.items().values())
                    .filter(|i| axis(i.start) < w.end && axis(i.end.unwrap()) >= w.start)
                    .map(|i| i.id)
                    .collect();
                let got: Vec<Id> = (d.meeting(store.items(), &map, &w, Tick::MAX))
                    .map(|i| i.id)
                    .collect();
                assert!(!want.is_empty());
                assert_eq!(got, want, "{w:?}");
            }
        }
    }

    #[test]
    fn a_count_through_the_levels_is_the_sum_of_its_buckets() {
        let mut rng = 0x5eed_u64;
        let mut next = |n: u64| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng % n
        };
        let map = Mapping::new(
            0,
            0,
            escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
        );
        for origin in [0i64, -3_000_000, -1_500_017] {
            let all = Span {
                start: Tick::MIN,
                end: Tick::MAX,
            };
            let mut store = escapement_tickwave_decode::Store::with_keep(vec![all]);
            for _ in 0..5_000 {
                let start = origin + next(4_000_000) as i64;
                let id = Id::new(KindId(next(2) as u16), start);
                if store.items().contains_key(&id) {
                    continue;
                }
                let status = match next(5) {
                    0 => Status::Incomplete(escapement_tickwave_decode::Cause(0)),
                    _ => Status::Complete,
                };
                let end = start + 1 + next(1000) as i64;
                let ops = [
                    escapement_tickwave_decode::Op::Open {
                        id,
                        parent: None,
                        start,
                    },
                    escapement_tickwave_decode::Op::Close { id, end, status },
                ];
                store.apply_batch(&ops, 8).unwrap();
            }
            let d = Density::of(store.items(), &map, condition);
            for _ in 0..400 {
                let from = origin - 100_000 + next(4_200_000) as i64;
                let to = from + 1 + next(4_000_000) as i64;
                let per = [0.0, 1.0, 37.0, 4096.0, 1e9][next(5) as usize];
                assert_eq!(
                    d.count(from, to, per),
                    flat(&d, from, to, per),
                    "{from}..{to} at {per}"
                );
            }
        }
    }

    /// `n` transfers 100 ticks apart, each 80 long with a field the probe drives; where `parts`,
    /// each with four parts of 15 ticks inside it, every third transfer's last part closing
    /// incomplete.
    fn transfers(n: i64, parts: bool) -> BTreeMap<Id, Item> {
        use escapement_tickwave_decode::{Cause, FieldId, Op, Role, Store};
        let mut store = Store::with_keep(vec![all()]);
        for k in 0..n {
            let start = 100 * k;
            let id = Id::new(KindId(0), start);
            let mut ops = vec![
                Op::Open {
                    id,
                    parent: None,
                    start,
                },
                Op::Set {
                    id,
                    field: FieldId(0),
                    value: Value::Phase,
                    span: Some(Span {
                        start,
                        end: start + 40,
                    }),
                    driver: Some(Role(0)),
                },
            ];
            for j in (0..4).filter(|_| parts) {
                let at = start + 20 * j;
                let part = Id::new(KindId(1), at);
                let status = match (j, k % 3) {
                    (3, 0) => Status::Incomplete(Cause(0)),
                    _ => Status::Complete,
                };
                ops.push(Op::Open {
                    id: part,
                    parent: Some(id),
                    start: at,
                });
                ops.push(Op::Close {
                    id: part,
                    end: at + 15,
                    status,
                });
            }
            ops.push(Op::Close {
                id,
                end: start + 80,
                status: Status::Complete,
            });
            store.apply_batch(&ops, 8).unwrap();
        }
        store.items().clone()
    }

    /// A decoder that gives its items parts turns to density at the same zoom as one that gives
    /// none: its parts lie within its items, so the top row is no fuller. Its parts' conditions
    /// still mark the columns they start in.
    #[test]
    fn parts_do_not_make_a_track_crowded_sooner() {
        let map = Mapping::new(
            0,
            0,
            escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
        );
        let n = 2_000;
        let (plain, parted) = (transfers(n, false), transfers(n, true));
        assert_eq!(parted.len() as i64, 5 * n);
        let built = Density::of(&parted, &map, condition);
        let mut tallied = Density::default();
        let mut closed: Vec<Closed> = parted.values().filter_map(Closed::of).collect();
        closed.sort_by_key(|c| (c.end, c.id));
        tallied.tally(&closed, &map);
        let alone = Density::of(&plain, &map, condition);
        assert_eq!((built.items(), alone.items()), (5 * n as u64, n as u64));
        // Windows of 100 to 200,000 ticks over 800 points: from 8 transfers to all of them.
        let (mut sparse, mut crowded) = (0, 0);
        for span in [
            100, 1_000, 10_000, 20_000, 24_000, 26_000, 40_000, 80_000, 200_000,
        ] {
            let w = 1_000..1_000 + span;
            let want = alone.crowded(&w, 800.0);
            assert_eq!(built.crowded(&w, 800.0), want, "{span} ticks");
            assert_eq!(tallied.crowded(&w, 800.0), want, "{span} ticks, tallied");
            (sparse, crowded) = (sparse + u32::from(!want), crowded + u32::from(want));
            assert_eq!(
                built.count(w.start, w.end, 0.0).0,
                alone.count(w.start, w.end, 0.0).0
            );
        }
        assert!(sparse > 0 && crowded > 0, "the sweep crosses the switch");
        // 200 transfers of 3.2 points each take 600 of 800 points: drawn apart, with their
        // paint, though with their parts they would be 1,000 items.
        let w = 0..20_000;
        let schema = Schema::new(vec![]).with_roles(["probe"]);
        let paint = driver_paints(&schema, &parted, &built, &map, &w, 800.0);
        assert_eq!(paint.len(), 200);
        let marked = (0..n).filter(|k| k % 3 == 0).count() as u64;
        assert_eq!(
            built.count(i64::MIN / 2, i64::MAX / 2, 1e18),
            (n as u64, marked)
        );
        assert_eq!(
            tallied.count(i64::MIN / 2, i64::MAX / 2, 1e18),
            (n as u64, marked)
        );
    }

    /// Zoomed out, a part that is a condition marks the column it starts in, though no item of
    /// the top row starts there.
    #[test]
    fn a_parts_condition_marks_its_column_without_a_bar() {
        use escapement_tickwave_decode::{Cause, Op, Store};
        // An item of 2,000 ticks, and its part closing incomplete at 1,900: at 1,000 ticks a
        // column, in the columns after the item's.
        let mut store = Store::with_keep(vec![all()]);
        let (id, part) = (Id::new(KindId(0), 0), Id::new(KindId(1), 1_900));
        let ops = [
            Op::Open {
                id,
                parent: None,
                start: 0,
            },
            Op::Open {
                id: part,
                parent: Some(id),
                start: 1_900,
            },
            Op::Close {
                id: part,
                end: 1_950,
                status: Status::Incomplete(Cause(0)),
            },
            Op::Close {
                id,
                end: 2_000,
                status: Status::Complete,
            },
        ];
        store.apply_batch(&ops, 8).unwrap();
        let schema = Schema::new(vec![
            escapement_tickwave_decode::KindDecl::new("item"),
            escapement_tickwave_decode::KindDecl::new("part").with_parents(["item"]),
        ]);
        let map = Mapping::new(
            0,
            0,
            escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
        );
        let density = Density::of(store.items(), &map, condition);
        let shown = Shown::new(0..100_000, 0.0..100.0);
        let (labels, palette) = (
            Labels::default(),
            Palette::from_visuals(&egui::Visuals::default()),
        );
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 100.0))),
            ..egui::RawInput::default()
        };
        let mut out = egui::Context::default().run_ui(input, |ui| {
            let track = Track::new(
                &shown,
                "t",
                &schema,
                store.items(),
                &density,
                &labels,
                &palette,
                map,
            );
            ui.add(track);
        });
        out.textures_delta.clear();
        fn walk(s: &Shape, ink: egui::Color32, marks: &mut Vec<Rect>, bars: &mut Vec<Rect>) {
            match s {
                Shape::Vec(v) => v.iter().for_each(|s| walk(s, ink, marks, bars)),
                Shape::Rect(r) if r.fill == ink => bars.push(r.rect),
                Shape::Rect(r) if r.stroke.width == 0.0 && r.rect.height() <= PAD => {
                    marks.push(r.rect)
                }
                _ => {}
            }
        }
        let (mut marks, mut bars) = (vec![], vec![]);
        for c in &out.shapes {
            walk(&c.shape, palette.ink_2, &mut marks, &mut bars);
        }
        // The columns whose ticks meet the bucket the part starts in, all after the item's.
        assert_eq!(bars.len(), 1, "the item's column: {bars:?}");
        assert!(!marks.is_empty(), "the part's columns");
        let after = |m: &Rect| m.left() >= bars[0].right();
        assert!(marks.iter().all(after), "{marks:?} after {bars:?}");
    }
}
