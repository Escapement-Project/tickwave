//! What a page reads of a recording, a span at a time, from the view core. JavaScript asks; where
//! the bytes an answer needs aren't here, the answer is undefined and `missing` names every range
//! it could tell it lacks. JavaScript reads those, hands them in through `hand`, and asks again.
//!
//! One bound (`setCacheBytes`) holds for every recording on the page: most of it for what they
//! decoded, least recently used let go first whichever recording it is of, and the rest for the
//! bytes read, an even share each.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io;
use std::ops::{ControlFlow, Range};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Weak};

use escapement_tickwave_format::decode::{DecodeError, Footer};
use escapement_tickwave_format::header::{AnalogCoding, ChannelKind as HeaderKind};
use escapement_tickwave_format::samples::Values;
use escapement_tickwave_present::figures::{Figure, STARTS, order_names};
use escapement_tickwave_view::columns::{SAMPLES_PER_RUN, fill_runs};
use escapement_tickwave_view::readouts::{PeriodCounter, PeriodStats};
use escapement_tickwave_view::{
    self as view, Cache, ChannelKind, ChannelStatistics, Error, Fetch, Held, Listed, Overview,
};
use escapement_tickwave_words::in_english;
use js_sys::{Array, Float32Array, Float64Array, Object, Reflect, Uint8Array};
use wasm_bindgen::prelude::*;

use crate::Recording;

/// The part of the page's bound kept for bytes read: an eighth. What was decoded and let go of
/// decodes again from them without another read, and so does what an aborted request had read.
const BYTES_PART: usize = 8;

/// The most edges or samples one answer holds. A block holds 4 million in a few bytes, so a small
/// file can claim any number, and past this an answer and the blocks it is made from could take
/// all the memory a module has, which ends it and every recording on the page.
const ITEMS_AT_MOST: u64 = 1 << 26;

/// Nothing raises it: a page aborts a request between its reads.
pub(crate) static NEVER: AtomicBool = AtomicBool::new(false);

/// What the page's recordings share.
struct Page {
    /// The most they keep between them, 0 until `setCacheBytes`.
    bound: Cell<usize>,
    decoded: Cache,
    /// Each open recording's bytes.
    held: RefCell<Vec<Weak<Held>>>,
}

thread_local! {
    static PAGE: Page = Page {
        bound: Cell::new(0),
        decoded: Cache::new(0),
        held: RefCell::new(Vec::new()),
    };
}

impl Page {
    /// Splits the bound between what is decoded and the open recordings' bytes.
    fn share(&self) {
        let bytes = self.bound.get() / BYTES_PART;
        self.decoded.resize(self.bound.get() - bytes);
        let mut held = self.held.borrow_mut();
        held.retain(|h| h.strong_count() > 0);
        let each = bytes / held.len().max(1);
        for h in held.iter().filter_map(Weak::upgrade) {
            h.keep_at_most(each);
        }
    }
}

/// Keeps `bytes` at most of what the page's recordings decoded and read, whichever was used last.
#[wasm_bindgen(js_name = setCacheBytes)]
pub fn set_cache_bytes(bytes: f64) {
    PAGE.with(|p| {
        p.bound.set(bytes as usize);
        p.share();
    });
}

/// A read of bytes not handed in, which no read here makes outside a plan.
struct HandedIn;

impl Fetch for HandedIn {
    fn fetch(&self, offset: u64, _: usize) -> io::Result<Vec<u8>> {
        Err(io::Error::other(format!(
            "the bytes at {offset} were not handed in"
        )))
    }
}

/// The view of a file of `len` bytes that `footer` ends, over the bytes handed in for it.
pub(crate) fn open(footer: Footer, len: u64, max_decoded: usize) -> (view::Recording, Arc<Held>) {
    let held = Arc::new(Held::new(len, Box::new(HandedIn), 0));
    let cache = PAGE.with(|p| {
        p.held.borrow_mut().push(Arc::downgrade(&held));
        p.share();
        p.decoded.another_file()
    });
    let bytes = Arc::clone(&held) as Arc<dyn view::Bytes>;
    let rec = view::Recording::from_footer(footer, bytes, cache, max_decoded);
    (rec, held)
}

pub(crate) fn not_here(e: &Error) -> bool {
    matches!(e, Error::Io(e) if e.kind() == io::ErrorKind::WouldBlock)
}

/// What two reads gave, or why one failed, a refusal before bytes that aren't here. Both were made
/// by then, so `missing` names what either lacks.
pub(crate) fn both<A, B>(a: Result<A, Error>, b: Result<B, Error>) -> Result<(A, B), Error> {
    match (a, b) {
        (Ok(a), Ok(b)) => Ok((a, b)),
        (Err(a), Err(b)) if not_here(&a) => Err(b),
        (Err(e), _) | (_, Err(e)) => Err(e),
    }
}

/// Asks for channel `c`'s blocks over ticks `[from, to)`, every one that isn't here, for a reader
/// that would ask for one after another.
pub(crate) fn blocks_here(v: &view::Recording, c: usize, from: i64, to: i64) -> Result<(), Error> {
    let mut all = Ok(());
    for (offset, len) in v.block_ranges(c, from, to)? {
        all = both(all, v.stored(offset, len as usize)).map(|_| ());
    }
    all
}

/// `[start, end)` widened to whole ticks.
pub(crate) fn whole(start: f64, end: f64) -> Range<i64> {
    start.floor() as i64..end.ceil() as i64
}

/// `[start, end)` widened to whole ticks and held inside `v`, one tick at the least.
fn within(v: &view::Recording, start: f64, end: f64) -> Range<i64> {
    let Range { start, end } = whole(start, end);
    let from = start.clamp(0, (v.length() - 1).max(0));
    from..end.min(v.length()).max(from + 1)
}

/// Channel `c`'s blocks holding any of `ticks`: the ticks each covers, its first item's place among
/// the channel's and how many it holds. Its index pages are asked for together, then walked.
fn blocks_over(
    v: &view::Recording,
    c: usize,
    ticks: Range<i64>,
) -> Result<Vec<(Range<i64>, u64, u32)>, Error> {
    v.block_ranges(c, ticks.start, ticks.end)?;
    let digital = v.channels().get(c).map(|ch| ch.kind) == Some(ChannelKind::Digital);
    let mut blocks = Vec::new();
    v.visit_frames(c, ticks, |b| {
        blocks.push((b.start..b.end, b.first_index, b.row.items(digital)));
        ControlFlow::Continue(())
    })?;
    Ok(blocks)
}

/// Refuses an answer for channel `c` from `n` items where that is more than `at_most`.
fn limited(c: usize, n: u64, at_most: u64) -> Result<(), Error> {
    if n <= at_most {
        return Ok(());
    }
    let why = format!("channel {c}: {n} edges or samples, more than one answer holds ({at_most})");
    Err(DecodeError::Resource(why).into())
}

/// A digital channel's level at a span's start and its edges there, and each one's source tick
/// where the read gives them.
type Edges = (bool, Vec<i64>, Option<Vec<i64>>);

/// Digital channel `c`'s level at `start` and its edges in `[start, end)`, ends that need not be
/// whole ticks nor inside the recording; refused where the span's blocks hold more than `at_most`.
/// `sourced`, each edge's source tick too, where those are not the axis's own.
fn edges(
    v: &view::Recording,
    c: usize,
    start: f64,
    end: f64,
    at_most: u64,
    sourced: bool,
) -> Result<Edges, Error> {
    let within = within(v, start, end);
    let blocks = blocks_over(v, c, within.clone())?;
    limited(c, blocks.iter().map(|b| u64::from(b.2)).sum(), at_most)?;
    // From a whole tick inside the recording: every gap ends inside it too (FORMAT.md, "Gaps"), so
    // edges alone set the level between there and `start`.
    let (level, mut ticks, mut source) = if sourced {
        v.edges_and_source(c, within.start, within.end, &NEVER)?
    } else {
        let (level, ticks) = v.edges(c, within.start, within.end, &NEVER)?;
        (level, ticks, None)
    };
    let kept = ticks.partition_point(|&t| (t as f64) < end);
    let before = ticks.partition_point(|&t| (t as f64) < start).min(kept);
    for list in [Some(&mut ticks), source.as_mut()].into_iter().flatten() {
        list.truncate(kept);
        list.drain(..before);
    }
    Ok((level ^ (before % 2 == 1), ticks, source))
}

/// Analog or derived channel `c`'s samples whose ticks fall in `[start, end)`: the first's index and
/// their values; refused where they are more than `at_most`.
fn samples(
    v: &view::Recording,
    c: usize,
    start: f64,
    end: f64,
    at_most: u64,
) -> Result<(u64, Values), Error> {
    let ticks = start.ceil() as i64..end.ceil() as i64;
    let (from, to) = both(v.index_at(c, ticks.start), v.index_at(c, ticks.end))?;
    limited(c, to.saturating_sub(from), at_most)?;
    v.samples(c, ticks, &NEVER)
}

/// A plain object of `fields`.
pub(crate) fn object<const N: usize>(fields: [(&str, JsValue); N]) -> JsValue {
    object_of(&fields)
}

/// `object`, but for the fields' count: the module has it once.
#[inline(never)]
fn object_of(fields: &[(&str, JsValue)]) -> JsValue {
    let o = Object::new();
    for (key, value) in fields {
        // Setting a property of a plain object doesn't fail.
        let _ = Reflect::set(&o, &(*key).into(), value);
    }
    o.into()
}

/// Ticks as JavaScript's numbers: they stay below 2^53, so a double holds each one exactly.
pub(crate) fn ticks_of(ticks: Vec<i64>) -> JsValue {
    f64s(&ticks.into_iter().map(|t| t as f64).collect::<Vec<f64>>())
}

fn f32s(values: &[f32]) -> JsValue {
    Float32Array::from(values).into()
}

pub(crate) fn f64s(values: &[f64]) -> JsValue {
    Float64Array::from(values).into()
}

/// `values`, which came from 32 bits, in 32 bits again.
fn narrowed(values: &[f64]) -> JsValue {
    f32s(&values.iter().map(|&x| x as f32).collect::<Vec<_>>())
}

/// The smallest and largest of each whole run of `SAMPLES_PER_RUN` of `values`, NaN left out.
fn runs<T: Copy + Into<f64>>(values: &[T]) -> (Vec<f64>, Vec<f64>) {
    let n = values.len() / SAMPLES_PER_RUN;
    let (mut min, mut max) = (vec![0.0; n], vec![0.0; n]);
    fill_runs(values, &mut min, &mut max, 0, n);
    (min, max)
}

/// `Listed` in numbers, four an entry, a gap's `from`, `to`, level and 0 or a break's index, tick,
/// samples lost and phase, all in the channel's source's ticks, and after them where its level is
/// first known, in those too, or its data's end; undefined for none.
fn numbers_of(listed: Option<Listed>) -> JsValue {
    let or_none = |t: Option<i64>| t.map_or(f64::NAN, |t| t as f64);
    let mut out: Vec<f64> = Vec::new();
    match listed {
        Some(Listed::Gaps {
            source_gaps,
            source_start,
            ..
        }) => {
            for g in &source_gaps {
                out.extend([
                    g.from as f64,
                    g.to as f64,
                    f64::from(u8::from(g.level)),
                    0.0,
                ]);
            }
            out.push(or_none(source_start));
        }
        Some(Listed::Breaks { breaks, end, .. }) => {
            for b in &breaks {
                let (index, lost) = (b.index as f64, b.lost as f64);
                out.extend([index, b.tick as f64, lost, f64::from(b.phase)]);
            }
            out.push(or_none(end));
        }
        _ => return JsValue::UNDEFINED,
    }
    f64s(&out)
}

#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r#"
/** The gaps or breaks a span needs of a channel whose list is in pages: four numbers an entry, a
 * gap's from, to, level and 0, or a break's index, tick, samples lost and phase, in its source's
 * ticks; then where the channel's level is first known, in those too, or where its data ends, on
 * the axis; NaN where the span doesn't reach it. */
type ListedNumbers = Float64Array | undefined;
type Floats = Float64Array | Float32Array;
type DigitalBuckets = { kind: "digital"; bucket: number; start: number; density: Uint8Array; duty: Uint8Array; listed: ListedNumbers };
type AnalogBuckets = { kind: "analog"; bucket: number; start: number; min: Floats; max: Floats; listed: ListedNumbers };
"#;

impl Recording {
    /// What `read` gives of the view, or None where it needs bytes that aren't here, which `missing`
    /// then names. Bytes it refuses are let go, so that they are read afresh.
    pub(crate) fn ask<T>(
        &self,
        read: impl FnOnce(&view::Recording) -> Result<T, Error>,
    ) -> Result<Option<T>, JsError> {
        self.held.planning();
        let got = match read(&self.view) {
            Ok(got) => Some(got),
            Err(e) if not_here(&e) => None,
            Err(e) => {
                self.held.refused();
                return Err(JsError::new(&e.to_string()));
            }
        };
        let mut missing = self.held.planned();
        missing.sort_unstable();
        missing.dedup();
        self.missing.replace(missing);
        Ok(got)
    }
}

#[wasm_bindgen]
impl Recording {
    /// Keeps the file's bytes from `offset`, as a read gave them, while they fit the recording's
    /// share of the page's bound.
    pub fn keep(&self, offset: f64, bytes: &[u8]) {
        self.held.add(offset as u64, bytes.to_vec());
    }

    /// Hands in the file's bytes from `offset` for the next call that reads: it finds them whatever
    /// the bound, which holds again once it returns.
    pub fn hand(&self, offset: f64, bytes: &[u8]) {
        self.held.planning();
        self.held.add(offset as u64, bytes.to_vec());
    }

    /// Whether bytes `[from, to)` are here.
    pub fn holds(&self, from: f64, to: f64) -> bool {
        self.held.holds(from as u64, (to - from) as u64)
    }

    /// Digital channel `channel`'s level at `start`, and its edges in `[start, end)`, each one's
    /// source tick beside them where two of those can share an axis tick.
    #[wasm_bindgen(
        unchecked_return_type = "{ level: 0 | 1; ticks: Float64Array; sourceTicks: Float64Array | undefined; listed: ListedNumbers } | undefined"
    )]
    pub fn edges(&self, channel: usize, start: f64, end: f64) -> Result<JsValue, JsError> {
        let map = self.footer.mapping(channel);
        let shares = map.is_some_and(|m| m.shares_ticks());
        let got = self.ask(|v| {
            both(
                edges(v, channel, start, end, ITEMS_AT_MOST, shares),
                v.listed(channel, whole(start, end)),
            )
        })?;
        Ok(
            got.map_or(JsValue::UNDEFINED, |((level, ticks, source), listed)| {
                object([
                    ("level", u8::from(level).into()),
                    ("ticks", ticks_of(ticks)),
                    ("sourceTicks", source.map_or(JsValue::UNDEFINED, ticks_of)),
                    ("listed", numbers_of(listed)),
                ])
            }),
        )
    }

    /// Analog or derived channel `channel`'s samples whose ticks fall in `[start, end)`: the index
    /// of the first, their values, in 32 bits where the channel stores those or codes, and each
    /// whole run of 64's smallest and largest.
    #[wasm_bindgen(
        unchecked_return_type = "{ first: number; values: Floats; runs: { min: Floats; max: Floats }; listed: ListedNumbers } | undefined"
    )]
    pub fn samples(&self, channel: usize, start: f64, end: f64) -> Result<JsValue, JsError> {
        let got = self.ask(|v| {
            both(
                samples(v, channel, start, end, ITEMS_AT_MOST),
                v.listed(channel, whole(start, end)),
            )
        })?;
        let Some(((first, values), listed)) = got else {
            return Ok(JsValue::UNDEFINED);
        };
        // Worked out here, off the page's thread, so a draw never builds the runs.
        let (values, (min, max)) = match &values {
            Values::F32(v) => {
                let (min, max) = runs(v);
                (f32s(v), (narrowed(&min), narrowed(&max)))
            }
            Values::F64(v) => {
                let (min, max) = runs(v);
                (f64s(v), (f64s(&min), f64s(&max)))
            }
            _ => return Err(JsError::new("samples are not as a view gives them")),
        };
        Ok(object([
            ("first", (first as f64).into()),
            ("values", values),
            ("runs", object([("min", min), ("max", max)])),
            ("listed", numbers_of(listed)),
        ]))
    }

    /// Channel `channel`'s buckets over `[start, end)` at the coarsest level of its overview whose
    /// buckets are no larger than `max_bucket` ticks, an analog one's in 32 bits where it stores
    /// those or codes; null where even its finest level's are larger. With no limit it is the first
    /// draw's, the coarsest level, from what the footer holds alone: it carries nothing listed.
    #[wasm_bindgen(unchecked_return_type = "DigitalBuckets | AnalogBuckets | null | undefined")]
    pub fn overview(
        &self,
        channel: usize,
        start: f64,
        end: f64,
        max_bucket: f64,
    ) -> Result<JsValue, JsError> {
        let span = whole(start, end);
        let got = self.ask(|v| {
            let read = v.overview(channel, span.clone(), max_bucket, &NEVER);
            let listed = match read {
                Ok(None) => Ok(None),
                _ if max_bucket.is_infinite() => Ok(None),
                _ => v.listed(channel, span),
            };
            both(read, listed)
        })?;
        let Some((read, listed)) = got else {
            return Ok(JsValue::UNDEFINED);
        };
        let coding = (self.footer.header.channels.get(channel)).and_then(|c| c.coding());
        let narrow = matches!(coding, Some(AnalogCoding::F32 | AnalogCoding::Codes { .. }));
        let floats = |v: &[f64]| if narrow { narrowed(v) } else { f64s(v) };
        let bytes = |v: &[u8]| -> JsValue { Uint8Array::from(v).into() };
        let (kind, bucket, start, [a, b]) = match &read {
            Some(Overview::Digital {
                bucket,
                start,
                density,
                duty,
                ..
            }) => (
                "digital",
                bucket,
                start,
                [("density", bytes(density)), ("duty", bytes(duty))],
            ),
            Some(Overview::Analog {
                bucket,
                start,
                min,
                max,
                ..
            }) => (
                "analog",
                bucket,
                start,
                [("min", floats(min)), ("max", floats(max))],
            ),
            _ => return Ok(JsValue::NULL),
        };
        Ok(object([
            ("kind", kind.into()),
            ("bucket", (*bucket as f64).into()),
            ("start", (*start as f64).into()),
            a,
            b,
            ("listed", numbers_of(listed)),
        ]))
    }

    /// How many edges digital channel `channel` has in `[start, end)`, from its index and the
    /// blocks that hold the span's ends.
    #[wasm_bindgen(js_name = edgeCount)]
    pub fn edge_count(&self, channel: usize, start: f64, end: f64) -> Result<Option<f64>, JsError> {
        let (from, to) = (start.ceil() as i64, end.ceil() as i64);
        let got = self.ask(|v| v.edge_count(channel, from, to, &NEVER))?;
        Ok(got.map(|n| n as f64))
    }

    /// What a readout's line calls analog or derived channel `channel`'s statistics, in the line's
    /// order, and its integral's unit; the figures a list has a choice of beside its rows, and the two
    /// orders by the last of them; undefined for any other channel.
    #[wasm_bindgen(
        js_name = statisticsNames,
        unchecked_return_type = "{ names: string[]; unit: string; figures: string[]; orders: [string, string] } | undefined"
    )]
    pub fn statistics_names(&self, channel: usize) -> JsValue {
        let channels = self.view.channels();
        let Some(c) = channels
            .get(channel)
            .filter(|c| matches!(c.kind, ChannelKind::Analog | ChannelKind::Derived { .. }))
        else {
            return JsValue::UNDEFINED;
        };
        let (names, unit) = view::statistics_names(&c.unit);
        // In English, for the page to say: a table that it copies has them so.
        let (words, orders) = in_english(|| {
            let words = Figure::ALL.map(|f| f.word(&c.unit));
            (words, order_names(&c.unit))
        });
        let figures = [STARTS.english()].into_iter().chain(words);
        let list = |all: &mut dyn Iterator<Item = JsValue>| all.collect::<Array>().into();
        object([
            ("names", list(&mut names.into_iter().map(JsValue::from))),
            ("unit", unit.into()),
            ("figures", list(&mut figures.map(JsValue::from))),
            ("orders", list(&mut orders.into_iter().map(JsValue::from))),
        ])
    }

    /// Analog or derived channel `channel`'s statistics over `[start, end)`, widened to whole
    /// ticks: how many samples count, their least, mean and greatest, null where none does, and
    /// their integral over time, in the unit times seconds. Where that takes more than `at_most`
    /// samples read one by one it reads none, and gives how many samples the span holds, and null
    /// for the rest.
    #[wasm_bindgen(
        unchecked_return_type = "{ samples: number; min: number | null; mean: number | null; max: number | null; integral: number | null } | undefined"
    )]
    pub fn statistics(
        &self,
        channel: usize,
        start: f64,
        end: f64,
        at_most: f64,
    ) -> Result<JsValue, JsError> {
        let span = whole(start, end);
        let got = self.ask(|v| {
            let cost = v.statistics_cost(channel, span.clone())?;
            if cost.read as f64 > at_most {
                return Ok((cost.held, None));
            }
            let s = v.channel_statistics(channel, span, &NEVER)?;
            Ok((s.samples, Some(s)))
        })?;
        let Some((samples, s)) = got else {
            return Ok(JsValue::UNDEFINED);
        };
        let or_null = |x: Option<f64>| x.map_or(JsValue::NULL, JsValue::from);
        let s = s.as_ref();
        Ok(object([
            ("samples", (samples as f64).into()),
            ("min", or_null(s.and_then(|s| s.min))),
            ("mean", or_null(s.and_then(ChannelStatistics::mean))),
            ("max", or_null(s.and_then(|s| s.max))),
            (
                "integral",
                or_null(s.map(|s| s.integral(self.view.timebase()))),
            ),
        ]))
    }

    /// Starts working out digital channel `channel`'s cycles from rise to rise, or with `falls`
    /// from fall to fall: how many of those edges lie in `[start, end)`, and the periods between
    /// those in `[start, closing)`. Its blocks go in groups of at most `group_edges` edges by their
    /// first edges' places (a block alone may hold more), with the ends of its gaps. Past
    /// `distinct_at_most` distinct periods it keeps no counts.
    #[allow(clippy::too_many_arguments)]
    pub fn cycles(
        &self,
        channel: usize,
        start: f64,
        end: f64,
        closing: f64,
        falls: bool,
        group_edges: f64,
        distinct_at_most: usize,
    ) -> Result<Option<Cycles>, JsError> {
        let edges = match self.footer.header.channels.get(channel).map(|c| &c.data) {
            Some(HeaderKind::Digital { edges, .. }) => *edges,
            _ => 0,
        };
        let got = self.ask(|v| {
            let ends =
                v.source_gap_ends(channel, start.ceil() as i64..closing.ceil() as i64, &NEVER);
            both(blocks_over(v, channel, within(v, start, closing)), ends)
        })?;
        Ok(got.map(|(blocks, ends)| {
            let mut groups: Vec<Range<f64>> = Vec::new();
            // The place of the group's first edge.
            let mut first = 0;
            for (k, (ticks, index, _)) in blocks.iter().enumerate() {
                let after = blocks.get(k + 1).map_or(edges, |b| b.1);
                let ticks = ticks.start as f64..ticks.end as f64;
                match groups.last_mut() {
                    Some(g) if after.saturating_sub(first) as f64 <= group_edges => {
                        g.end = ticks.end;
                    }
                    _ => {
                        first = *index;
                        groups.push(ticks);
                    }
                }
            }
            if let Some(g) = groups.first_mut() {
                g.start = start;
            }
            if let Some(g) = groups.last_mut() {
                g.end = closing;
            }
            Cycles {
                channel,
                end,
                falls,
                groups,
                ends,
                distinct_at_most,
                ready: VecDeque::new(),
                counter: None,
                starts: 0,
                rises: false,
                ended: 0,
                again: false,
            }
        }))
    }

    /// Reads group `group` of `cycles`' blocks, for `count` to take after those read before it.
    #[wasm_bindgen(js_name = readCycles)]
    pub fn read_cycles(&self, cycles: &mut Cycles, group: usize) -> Result<Option<bool>, JsError> {
        let Range { start, end } = (cycles.groups.get(group).cloned())
            .ok_or_else(|| JsError::new(&format!("no group {group}")))?;
        let got = self.ask(|v| edges(v, cycles.channel, start, end, ITEMS_AT_MOST, true))?;
        Ok(got.map(|(level, ticks, source)| {
            let within = ticks.partition_point(|&t| (t as f64) < cycles.end);
            let ticks = source.unwrap_or(ticks);
            cycles.ready.push_back(Group {
                level,
                past: ticks.get(within).copied(),
                ticks,
            });
            true
        }))
    }
}

/// A group of a channel's blocks: the level it starts at, its edges, and the first of them that
/// only closes a period.
struct Group {
    level: bool,
    ticks: Vec<i64>,
    past: Option<i64>,
}

/// A digital channel's cycles over a span as they are worked out, its edges never joined: each
/// group read (`Recording.readCycles`), then counted, in order; `passed` once every one is; and
/// where that asks for it, each again.
#[wasm_bindgen]
pub struct Cycles {
    channel: usize,
    end: f64,
    falls: bool,
    groups: Vec<Range<f64>>,
    ends: Vec<(i64, bool)>,
    distinct_at_most: usize,
    /// The groups read and not counted yet, in the channel's source's ticks, as `ends` are.
    ready: VecDeque<Group>,
    counter: Option<PeriodCounter>,
    /// How many edges a cycle starts at the first pass has met, and whether the next is one.
    starts: usize,
    rises: bool,
    /// How many of `ends` this pass has counted.
    ended: usize,
    again: bool,
}

#[wasm_bindgen]
impl Cycles {
    #[wasm_bindgen(getter)]
    pub fn groups(&self) -> usize {
        self.groups.len()
    }

    /// Counts the first group read and not counted.
    pub fn count(&mut self) {
        let Some(Group { level, ticks, past }) = self.ready.pop_front() else {
            return;
        };
        // Counted from fall to fall, a channel is one the other way up.
        let turned = |level: bool| level != self.falls;
        let distinct = self.distinct_at_most;
        let rises = &mut self.rises;
        let counter = (self.counter).get_or_insert_with(|| {
            *rises = !turned(level);
            PeriodCounter::new(turned(level), distinct)
        });
        let past = past.unwrap_or(i64::MAX);
        let mut rest = &ticks[..];
        while let Some(&last) = rest.last() {
            // The edges up to the next gap's end, then that end.
            let gap = self.ends.get(self.ended).filter(|g| g.0 <= last);
            let (before, after) =
                rest.split_at(gap.map_or(rest.len(), |g| rest.partition_point(|&t| t < g.0)));
            if self.again {
                before.iter().for_each(|&t| counter.again(t));
            } else {
                before.iter().for_each(|&t| counter.edge(t));
                // Every other edge rises, from the first where that does.
                let within = before.partition_point(|&t| t < past);
                self.starts += (within + usize::from(*rises)) / 2;
                *rises ^= before.len() % 2 == 1;
            }
            if let Some(&(_, level)) = gap {
                counter.gap(turned(level));
                *rises = !turned(level);
                self.ended += 1;
            }
            rest = after;
        }
    }

    /// Ends a pass over the groups. Whether another over them is wanted.
    pub fn passed(&mut self) -> bool {
        let Some(counter) = &mut self.counter else {
            return false;
        };
        for &(_, level) in &self.ends[self.ended..] {
            counter.gap(level != self.falls);
        }
        self.ended = 0;
        self.again = !self.again && counter.fences();
        self.again
    }

    /// The figures, once `passed` wants no more: `periods` null where the span holds none.
    #[wasm_bindgen(
        unchecked_return_type = "{ starts: number; shortestAt: number | null; longestAt: number | null; periods: { count: number; sourceMedian: number | null; sourceMin: number; sourceMax: number; used: number; runs: number; sourceSpan: number } | null }"
    )]
    pub fn stats(&self) -> JsValue {
        let stats = self.counter.as_ref().and_then(PeriodCounter::stats);
        let at = |of: fn(&PeriodStats) -> i64| match &stats {
            Some(s) => (of(s) as f64).into(),
            None => JsValue::NULL,
        };
        let (shortest_at, longest_at) = (at(|s| s.source_min_at), at(|s| s.source_max_at));
        let periods = stats.map_or(JsValue::NULL, |s: PeriodStats| {
            let median = s.source_median.map_or(JsValue::NULL, |m| (m as f64).into());
            object([
                ("count", (s.count as f64).into()),
                ("sourceMedian", median),
                ("sourceMin", (s.source_min as f64).into()),
                ("sourceMax", (s.source_max as f64).into()),
                ("used", (s.used as f64).into()),
                ("runs", (s.runs as f64).into()),
                ("sourceSpan", (s.source_span as f64).into()),
            ])
        });
        object([
            ("starts", (self.starts as f64).into()),
            ("shortestAt", shortest_at),
            ("longestAt", longest_at),
            ("periods", periods),
        ])
    }
}

#[cfg(test)]
mod tests {
    use escapement_tickwave_format::header::{
        Declaration, DeclaredChannel, DeclaredKind, Kept, Shaping, SourceFormat, SourceHeader,
    };
    use escapement_tickwave_format::model::{Gap, Ratio};
    use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};

    use super::*;

    fn open(file: Vec<u8>) -> view::Recording {
        view::Recording::open(Arc::new(file), Cache::new(1 << 20)).unwrap()
    }

    fn fixture(name: &str) -> view::Recording {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures");
        open(std::fs::read(path.join(name)).unwrap())
    }

    /// D over 50 ticks, low at first: an edge at 10, not known from 20 to 25 and low after, and
    /// edges at 30 and at the last tick, 49.
    fn gapped() -> view::Recording {
        let timebase = Ratio::integer(1000).unwrap();
        let channel = DeclaredChannel::new("D".into(), DeclaredKind::digital(false))
            .with_source_name("d".into());
        let source = SourceHeader::new(SourceFormat::Other("test".into()), timebase);
        let declaration = Declaration::new(timebase, vec![channel], vec![source]);
        let mut w = Writer::new(declaration, WriteOptions::default()).unwrap();
        let gap = Gap {
            from: 20,
            to: 25,
            level: false,
        };
        w.edge(0, 10).unwrap();
        w.gap(0, gap).unwrap();
        w.edge(0, 30).unwrap();
        w.edge(0, 49).unwrap();
        let mut file = w.take_output();
        file.extend(w.finish(50, &[50], Finish::default()).unwrap().tail);
        open(file)
    }

    #[test]
    fn a_spans_ends_need_be_neither_whole_nor_inside_the_recording() {
        let v = gapped();
        let at = |start, end| {
            let (level, ticks, _) = edges(&v, 0, start, end, 100, false).unwrap();
            (level, ticks)
        };
        // An edge at or past the start is in the span, one at its end is not.
        assert_eq!(at(10.0, 30.0), (false, vec![10]));
        assert_eq!(at(10.5, 30.5), (true, vec![30]));
        assert_eq!(at(-7.25, 10.0), (false, vec![]));
        assert_eq!(at(10.0, 10.0), (false, vec![]));
        assert_eq!(at(10.25, 10.75), (true, vec![]));
        // The gap's end sets the level, once the span starts at or past it.
        assert_eq!(at(24.5, 25.5), (true, vec![]));
        assert_eq!(at(25.0, 31.0), (false, vec![30]));
        // From past the last tick, what the edge there left.
        assert_eq!(at(49.0, 60.0), (true, vec![49]));
        assert_eq!(at(49.5, 60.0), (false, vec![]));
        assert_eq!(at(1e300, f64::INFINITY), (false, vec![]));
    }

    /// D's source ticks last 9/10 of an axis tick: 10 at 9, 11 at 9 too, 20 at 18, 31 at 27.
    #[test]
    fn a_spans_source_ticks_are_cut_as_its_edges_are() {
        let ticks = |hz| Ratio::integer(hz).unwrap();
        let mut source = SourceHeader::new(SourceFormat::Other("test".into()), ticks(1000));
        source.stretch = Ratio::new(9, 10);
        let kept = Shaping::default().with_kept(Some(Kept { from: 0, to: 50 }));
        let channel = DeclaredChannel::new("D".into(), DeclaredKind::digital(false))
            .with_source_name("d".into())
            .with_shaping(kept);
        let declaration = Declaration::new(ticks(1000), vec![channel], vec![source]);
        let mut w = Writer::new(declaration, WriteOptions::default()).unwrap();
        for t in [10, 11, 20, 31] {
            w.edge(0, t).unwrap();
        }
        let mut file = w.take_output();
        file.extend(w.finish(45, &[50], Finish::default()).unwrap().tail);
        let v = open(file);
        let at = |start, end| edges(&v, 0, start, end, 100, true).unwrap();
        let read = |level, on_axis: &[i64], source: &[i64]| {
            (level, on_axis.to_vec(), Some(source.to_vec()))
        };
        assert_eq!(
            at(0.0, 45.0),
            read(false, &[9, 9, 18, 27], &[10, 11, 20, 31])
        );
        assert_eq!(at(9.5, 27.0), read(false, &[18], &[20]));
        assert_eq!(at(8.5, 9.5), read(false, &[9, 9], &[10, 11]));
        // Read without them, as a channel is whose ticks `mapping` works back.
        assert_eq!(edges(&v, 0, 9.5, 27.0, 100, false).unwrap().2, None);
    }

    #[test]
    fn an_answer_past_the_most_it_holds_is_refused_before_it_is_read() {
        let refused = |e: Error, n: u64, most: u64| {
            let want = format!("{n} edges or samples, more than one answer holds ({most})");
            assert!(e.to_string().ends_with(&want), "{e}");
        };
        let swd = fixture("identify-swd.tickwave");
        let end = swd.length() as f64;
        assert_eq!(
            edges(&swd, 0, 0.0, end, 15_286, false).unwrap().1.len(),
            15_286
        );
        refused(
            edges(&swd, 0, 0.0, end, 15_285, false).unwrap_err(),
            15_286,
            15_285,
        );
        // V's 2,600 samples, and P's, which are as many.
        let energy = fixture("energy.tickwave");
        let end = energy.length() as f64;
        for c in [0, 5] {
            assert_eq!(samples(&energy, c, 0.0, end, 2_600).unwrap().1.len(), 2_600);
            refused(
                samples(&energy, c, 0.0, end, 2_599).unwrap_err(),
                2_600,
                2_599,
            );
            assert_eq!(samples(&energy, c, 0.0, 9_600.0, 10).unwrap().1.len(), 10);
        }
    }
}
