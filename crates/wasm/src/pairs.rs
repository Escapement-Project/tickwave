//! The pairs of two channels' edges (`escapement_tickwave_view::pairs`), read a stretch of the span
//! at a time: the page fetches the next stretch's bytes while one is read.

use std::cmp::Reverse;
use std::mem::take;
use std::ops::Range;

use escapement_tickwave_view::pairs::{
    self, EdgeKind, LISTED, LeftOut, Limit, Pair, PairEnd, PairReader, PairUnit,
};
use escapement_tickwave_view::shape::ChannelShape;
use escapement_tickwave_view::{self as view, ChannelKind, Error};
use js_sys::Array;
use wasm_bindgen::prelude::*;

use crate::Recording;
use crate::reads::{NEVER, blocks_here, both, f64s, object, ticks_of};

/// The most pairs listed in order of time.
const IN_TIME: usize = 10_000;

/// Which of the pairs that last so long are listed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Order {
    /// The first `IN_TIME` of them.
    Time,
    /// The longest or the shortest `LISTED`.
    Longest,
    Shortest,
}

impl Order {
    fn of(word: &str) -> Result<Self, JsError> {
        match word {
            "time" => Ok(Self::Time),
            "longest" => Ok(Self::Longest),
            "shortest" => Ok(Self::Shortest),
            _ => Err(JsError::new(&format!("{word:?} is no order of pairs"))),
        }
    }

    /// Has `listed` take `pair` in, which comes after those it has.
    fn take(self, listed: &mut Vec<Pair>, pair: Pair) {
        if self != Self::Time || listed.len() < IN_TIME {
            listed.push(pair);
        }
        // Those there is no room for go now and then, not one at a time.
        if self != Self::Time && listed.len() > 2 * LISTED {
            self.settle(listed);
        }
    }

    /// Leaves out of `listed` those there is no room for, and puts the rest in order.
    fn settle(self, listed: &mut Vec<Pair>) {
        match self {
            Self::Time => return,
            Self::Longest => listed.sort_unstable_by_key(|p| (Reverse(p.ticks), p.from)),
            Self::Shortest => listed.sort_unstable_by_key(|p| (p.ticks, p.from)),
        }
        listed.truncate(LISTED);
    }
}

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
    /// The pairs listed: those that last so long, by this order.
    lasting: Range<i64>,
    by: Order,
    listed: Vec<Pair>,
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
    /// it keeps from and to, not numbers where it keeps all. Those listed last from `least` ticks of
    /// their unit to less than `most`: the first of them where `by` is "time", or the "longest" or the
    /// "shortest".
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
        by: &str,
    ) -> Result<Option<Pairs>, JsError> {
        let by = Order::of(by)?;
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
            by,
            listed: vec![],
            so_far: None,
        }))
    }

    /// Whether the bytes of `pairs`' stretch `k` are here, for `readPairs` to read it at once.
    #[wasm_bindgen(js_name = fetchPairs)]
    pub fn fetch_pairs(&self, pairs: &Pairs, k: usize) -> Result<Option<bool>, JsError> {
        self.ask(|v| pairs.stretch_here(v, k).map(|()| true))
    }

    /// Reads the next stretch of `pairs`. Whether it was the last.
    #[wasm_bindgen(js_name = readPairs)]
    pub fn read_pairs(&self, pairs: &mut Pairs) -> Result<Option<bool>, JsError> {
        let (by, mut listed) = (pairs.by, take(&mut pairs.listed));
        let got = self.ask(|v| pairs.further(v, &mut |p| by.take(&mut listed, p)));
        pairs.listed = listed;
        got
    }

    /// The pairs read so far.
    #[wasm_bindgen(
        js_name = pairsSoFar,
        unchecked_return_type = "import('../../../web/src/pairs.ts').PairsRead"
    )]
    pub fn pairs_so_far(&self, pairs: &mut Pairs) -> JsValue {
        let part = pairs.part(1.0);
        let p = match &mut pairs.so_far {
            Some(p) if p.done => p,
            so_far => so_far.insert(pairs.reader.pairs()),
        };
        pairs.by.settle(&mut pairs.listed);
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
            ("first", listed(&pairs.listed)),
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

impl Pairs {
    /// Asks for the blocks of stretch `k`, those that aren't here.
    fn stretch_here(&self, v: &view::Recording, k: usize) -> Result<(), Error> {
        let (Some(&from), Some(&to)) = (self.cuts.get(k), self.cuts.get(k + 1)) else {
            return Ok(());
        };
        let v = self.shaped.as_ref().unwrap_or(v);
        let mut all = Ok(());
        for &c in &self.channels {
            all = both(all, blocks_here(v, c, from, to)).map(|_| ());
        }
        all
    }

    /// Asks for the blocks of the next stretch.
    pub(crate) fn here(&self, v: &view::Recording) -> Result<(), Error> {
        self.stretch_here(v, self.read)
    }

    /// Reads the next stretch, and gives `each` those that last so long. Whether it was the last.
    pub(crate) fn further(
        &mut self,
        v: &view::Recording,
        each: &mut impl FnMut(Pair),
    ) -> Result<bool, Error> {
        let Some(&until) = self.cuts.get(self.read + 1) else {
            return Ok(true);
        };
        let (v, lasting) = (self.shaped.as_ref().unwrap_or(v), &self.lasting);
        let done = (self.reader).read_each(v, until, &NEVER, &mut |p| {
            if lasting.contains(&p.ticks) {
                each(p);
            }
        })?;
        self.read += 1;
        Ok(done)
    }

    pub(crate) fn done(&self) -> bool {
        self.read + 1 >= self.cuts.len()
    }

    /// How much of them is read, from 0 to 1, where `last` is how much of the last stretch is.
    pub(crate) fn part(&self, last: f64) -> f64 {
        (self.read as f64 - 1.0 + last).max(0.0) / (self.cuts.len() - 1) as f64
    }
}

/// A pair as three numbers: its edges' ticks and the time between them.
pub(crate) fn numbers(p: Pair) -> [f64; 3] {
    [p.from as f64, p.to as f64, p.ticks as f64]
}
