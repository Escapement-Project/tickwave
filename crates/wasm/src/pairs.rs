//! The pairs of two channels' edges (`escapement_tickwave_view::pairs`), read a stretch of the span
//! at a time: the page fetches the next stretch's bytes while one is read.

use std::ops::Range;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_view::pairs::{
    self, EdgeKind, LeftOut, Limit, Pair, PairEnd, PairReader, PairUnit,
};
use escapement_tickwave_view::shape::ChannelShape;
use escapement_tickwave_view::{self as view, ChannelKind, Error};
use js_sys::Array;
use wasm_bindgen::prelude::*;

use crate::Recording;
use crate::reads::{both, f64s, object, ticks_of};

static NEVER: AtomicBool = AtomicBool::new(false);

/// The most pairs listed in order of time.
const IN_TIME: usize = 10_000;

/// Pairs as they are read.
#[wasm_bindgen]
pub struct Pairs {
    reader: PairReader,
    /// The recording as the page shapes it; None for as it is.
    shaped: Option<view::Recording>,
    /// The second end's channel too, where it is another.
    channels: Vec<usize>,
    /// Where each stretch starts, and where the last one ends.
    cuts: Vec<i64>,
    /// How many are read.
    read: usize,
    /// The first `IN_TIME` pairs that last so long.
    lasting: Range<i64>,
    first: Vec<Pair>,
    /// The answer as it was last given.
    so_far: Option<pairs::Pairs>,
}

fn kind_of(word: &str) -> Result<EdgeKind, JsError> {
    [EdgeKind::Rise, EdgeKind::Fall, EdgeKind::Edge]
        .into_iter()
        .find(|k| k.word() == word)
        .ok_or_else(|| JsError::new(&format!("{word:?} is no kind of edge")))
}

#[wasm_bindgen]
impl Recording {
    /// Starts reading the pairs from each `first_kind` edge of channel `first` to the next
    /// `second_kind` edge of channel `second` in `[start, end)`, stretches of about `edges` edges at
    /// a time. `shape` is the page's own, four numbers a channel: its index, its move, and the ticks
    /// it keeps from and to, not numbers where it keeps all. Those listed in order of time last
    /// from `least` ticks of their unit to less than `most`.
    #[expect(
        clippy::too_many_arguments,
        reason = "JavaScript passes each as a number or a word"
    )]
    pub fn pairs(
        &self,
        first: usize,
        first_kind: &str,
        second: usize,
        second_kind: &str,
        start: f64,
        end: f64,
        shape: &[f64],
        edges: f64,
        least: f64,
        most: f64,
    ) -> Result<Option<Pairs>, JsError> {
        let ends = [(first, first_kind), (second, second_kind)];
        let [a, b] = ends.map(|(channel, kind)| {
            Ok::<_, JsError>(PairEnd {
                channel,
                kind: kind_of(kind)?,
            })
        });
        let ends: [PairEnd; 2] = [a?, b?];
        let shapes: Vec<ChannelShape> = (shape.as_chunks::<4>().0.iter())
            .map(|&[channel, by, from, to]| ChannelShape {
                channel: channel as usize,
                by: by as i64,
                keep: (!from.is_nan()).then_some(from as i64..to as i64),
            })
            .collect();
        let channels = if first == second {
            vec![first]
        } else {
            vec![first, second]
        };
        let span = start.ceil() as i64..end.ceil() as i64;
        let got = self.ask(|v| {
            let shaped = match shapes.is_empty() {
                true => None,
                false => Some(v.shaped(&shapes)?),
            };
            let v = shaped.as_ref().unwrap_or(v);
            let digital =
                |c: usize| v.channels().get(c).map(|c| c.kind) == Some(ChannelKind::Digital);
            if let Some(&c) = channels.iter().find(|&&c| !digital(c)) {
                return Err(Error::NoChannel(c));
            }
            let reader = PairReader::new(v, ends, span.clone(), &NEVER)?;
            let cuts = reader.stretches(v, edges as u64)?;
            Ok((reader, shaped, cuts))
        })?;
        Ok(got.map(|(reader, shaped, cuts)| Pairs {
            reader,
            shaped,
            channels,
            cuts,
            read: 0,
            lasting: least as i64..most as i64,
            first: vec![],
            so_far: None,
        }))
    }

    /// Whether the bytes of `pairs`' stretch `k` are here, for `readPairs` to read it at once.
    #[wasm_bindgen(js_name = fetchPairs)]
    pub fn fetch_pairs(&self, pairs: &Pairs, k: usize) -> Result<Option<bool>, JsError> {
        let (Some(&from), Some(&to)) = (pairs.cuts.get(k), pairs.cuts.get(k + 1)) else {
            return Ok(Some(true));
        };
        self.ask(|v| {
            let v = pairs.shaped.as_ref().unwrap_or(v);
            let mut all = Ok(true);
            for &c in &pairs.channels {
                let blocks = v.block_ranges(c, from, to).and_then(|ranges| {
                    let mut got = Ok(true);
                    for (offset, len) in ranges {
                        got = both(got, v.stored(offset, len as usize)).map(|_| true);
                    }
                    got
                });
                all = both(all, blocks).map(|_| true);
            }
            all
        })
    }

    /// Reads the next stretch of `pairs`. Whether it was the last.
    #[wasm_bindgen(js_name = readPairs)]
    pub fn read_pairs(&self, pairs: &mut Pairs) -> Result<Option<bool>, JsError> {
        let Some(&until) = pairs.cuts.get(pairs.read + 1) else {
            return Ok(Some(true));
        };
        let (reader, shaped, first) = (&mut pairs.reader, &pairs.shaped, &mut pairs.first);
        let lasting = &pairs.lasting;
        let got = self.ask(|v| {
            let v = shaped.as_ref().unwrap_or(v);
            reader.read_each(v, until, &NEVER, &mut |p| {
                if first.len() < IN_TIME && lasting.contains(&p.ticks) {
                    first.push(p);
                }
            })
        })?;
        if got.is_some() {
            pairs.read += 1;
        }
        Ok(got)
    }

    /// The pairs read so far.
    #[wasm_bindgen(
        js_name = pairsSoFar,
        unchecked_return_type = "import('../../../web/src/pairs.ts').PairsRead"
    )]
    pub fn pairs_so_far(&self, pairs: &mut Pairs) -> JsValue {
        let part = pairs.read as f64 / (pairs.cuts.len() - 1) as f64;
        let p = match &mut pairs.so_far {
            Some(p) if p.done => p,
            so_far => so_far.insert(pairs.reader.pairs()),
        };
        let listed = |l: &[Pair]| f64s(&l.iter().flat_map(|p| numbers(*p)).collect::<Vec<f64>>());
        let left = |l: &LeftOut| {
            object([
                ("count", (l.count as f64).into()),
                ("first", ticks_of(l.first.clone())),
            ])
        };
        let (own, m) = match p.unit {
            PairUnit::Source(m) => (true, m),
            PairUnit::Axis(step) => (false, step),
        };
        let unit = [
            ("own", own.into()),
            ("num", (m.num() as f64).into()),
            ("den", (m.den() as f64).into()),
        ];
        let wider = p.wider.as_ref().map_or(JsValue::NULL, |w| {
            object([
                ("end", (w.end as f64).into()),
                ("count", (w.count as f64).into()),
                ("shortest", f64s(&numbers(w.shortest))),
            ])
        });
        object([
            ("done", p.done.into()),
            ("part", part.into()),
            ("count", (p.count as f64).into()),
            (
                "median",
                p.median.map_or(JsValue::NULL, |m| (m as f64).into()),
            ),
            ("unit", object(unit)),
            ("shortest", listed(&p.shortest)),
            ("longest", listed(&p.longest)),
            ("first", listed(&pairs.first)),
            ("alone", p.alone.iter().map(left).collect::<Array>().into()),
            ("unsure", left(&p.unsure)),
            ("wider", wider),
        ])
    }

    /// How many of the pairs last given are under and over a limit between whole ticks `floor` and
    /// `ceil` of their unit, or on one; null where too many different times are kept to tell.
    #[wasm_bindgen(
        js_name = pairsPast,
        unchecked_return_type = "import('../../../web/src/pairs.ts').PairsPast | null"
    )]
    pub fn pairs_past(&self, pairs: &Pairs, floor: f64, ceil: f64) -> JsValue {
        let limit = Limit {
            floor: floor as i64,
            ceil: ceil as i64,
        };
        let so_far = pairs.so_far.as_ref();
        let Some((p, past)) = so_far.and_then(|p| Some((p, p.past(limit)?))) else {
            return JsValue::NULL;
        };
        let wider = p.wider_past(limit);
        object([
            ("under", (past.under as f64).into()),
            ("over", (past.over as f64).into()),
            (
                "wider",
                wider.map_or(JsValue::NULL, |w| (w.under as f64).into()),
            ),
        ])
    }

    /// How many of the pairs last given are shorter than each of `times`, ticks of their unit; null
    /// as `pairsPast` is.
    #[wasm_bindgen(
        js_name = pairsUnder,
        unchecked_return_type = "Float64Array | null"
    )]
    pub fn pairs_under(&self, pairs: &Pairs, times: &[f64]) -> JsValue {
        let under = |t: f64| {
            let (floor, ceil) = (t as i64, t as i64);
            let past = pairs.so_far.as_ref()?.past(Limit { floor, ceil })?;
            Some(past.under as f64)
        };
        let all: Option<Vec<f64>> = times.iter().map(|&t| under(t)).collect();
        all.map_or(JsValue::NULL, |all| f64s(&all))
    }
}

/// A pair as three numbers: its edges' ticks and the time between them.
fn numbers(p: Pair) -> [f64; 3] {
    [p.from as f64, p.to as f64, p.ticks as f64]
}
