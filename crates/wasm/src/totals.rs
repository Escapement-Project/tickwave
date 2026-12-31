//! An analog channel's figures over many stretches of time (`escapement_tickwave_present::figures`):
//! those of a list's rows as they are asked for, and what a whole list comes to, a turn at a time.

use std::ops::Range;

use escapement_tickwave_present::figures::{self, Figure};
use escapement_tickwave_view::pairs::Pair;
use escapement_tickwave_view::{self as view, Error};
use wasm_bindgen::prelude::*;

use crate::Recording;
use crate::pairs::{Pairs, numbers};
use crate::reads::{NEVER, f64s, not_here, object};

/// About how long one call works figures out for, in milliseconds.
const TURN: f64 = 20.0;

/// The most stretches a call looks ahead over for bytes to fetch together, and the most samples it
/// reads for that.
const AHEAD: usize = 64;
const AHEAD_SAMPLES: u64 = 4_000_000;

/// What the stretches are measured by.
struct Measured {
    channel: usize,
    /// How far the page moved the channel, in ticks, and which of its own it is measured over.
    by: i64,
    kept: Range<i64>,
    figure: Figure,
    at_most: u64,
}

impl Measured {
    fn cost(&self, v: &view::Recording, span: &Range<i64>) -> Result<u64, Error> {
        Ok(v.statistics_cost(self.channel, self.own(span))?.read)
    }

    fn over(&self, v: &view::Recording, span: &Range<i64>) -> Result<Option<f64>, Error> {
        (self.figure).over(v, self.channel, self.own(span), self.at_most, &NEVER)
    }

    /// What is kept of `span` where the channel has it.
    fn own(&self, span: &Range<i64>) -> Range<i64> {
        let [from, to] = [span.start, span.end].map(|t| t.saturating_sub(self.by));
        from.max(self.kept.start)..to.min(self.kept.end)
    }

    /// The figures of the first of `spans`, as many as a turn has time for. Where the bytes of the
    /// very first aren't here, those of the ones after it are asked for with them.
    fn turn(
        &self,
        v: &view::Recording,
        mut spans: impl Iterator<Item = Range<i64>>,
    ) -> Result<Vec<Option<f64>>, Error> {
        let until = js_sys::Date::now() + TURN;
        let mut got = vec![];
        for span in &mut spans {
            match self.over(v, &span) {
                Ok(x) => got.push(x),
                Err(e) if not_here(&e) && got.is_empty() => {
                    self.ask_ahead(v, spans)?;
                    return Err(e);
                }
                Err(e) if not_here(&e) => break,
                Err(e) => return Err(e),
            }
            if js_sys::Date::now() >= until {
                break;
            }
        }
        Ok(got)
    }

    fn ask_ahead(
        &self,
        v: &view::Recording,
        spans: impl Iterator<Item = Range<i64>>,
    ) -> Result<(), Error> {
        let mut samples = 0;
        for span in spans.take(AHEAD) {
            let asked = self.cost(v, &span).and_then(|cost| {
                samples += cost;
                match samples <= AHEAD_SAMPLES {
                    true => self.over(v, &span).map(|_| ()),
                    false => Ok(()),
                }
            });
            match asked {
                Err(e) if !not_here(&e) => return Err(e),
                _ if samples > AHEAD_SAMPLES => break,
                _ => {}
            }
        }
        Ok(())
    }
}

/// What a channel comes to over many stretches, as they are gone through.
#[wasm_bindgen]
pub struct Totals {
    of: Measured,
    /// Where the stretches come from, unless they were all given.
    pairs: Option<Pairs>,
    /// Those still to be gone through, from `next` on.
    waiting: Vec<Pair>,
    next: usize,
    all: figures::Totals,
}

#[wasm_bindgen]
impl Recording {
    /// Analog or derived channel `channel`'s `figure`, by its place among those that
    /// `statisticsNames` gives, over each of `spans`, two ticks each, from the first on for as many
    /// as one turn takes: NaN where no sample counts, and infinite where it takes more than `at_most`
    /// samples read one by one.
    pub fn figures(
        &self,
        channel: usize,
        figure: usize,
        spans: &[f64],
        at_most: f64,
    ) -> Result<Option<Vec<f64>>, JsError> {
        // The first of them is what it reads as the stretch starts, of one sample alone.
        let one = figure.checked_sub(1).and_then(|k| Figure::ALL.get(k));
        let &figure =
            one.ok_or_else(|| JsError::new(&format!("{figure} is no figure of a stretch")))?;
        let of = Measured {
            channel,
            by: 0,
            kept: i64::MIN..i64::MAX,
            figure,
            at_most: at_most as u64,
        };
        let spans = spans.as_chunks::<2>().0.iter();
        let spans = spans.map(|&[from, to]| from as i64..to as i64);
        let got = self.ask(|v| of.turn(v, spans))?;
        Ok(got.map(|all| all.into_iter().map(|x| x.unwrap_or(f64::NAN)).collect()))
    }

    /// Starts on what `channel`, moved by `by` ticks, comes to over each of `spans`, two ticks each,
    /// or over each of `pairs` that lasts so long: of its own ticks from the first of `kept` to the
    /// second alone, where that isn't empty.
    pub fn totals(
        &self,
        channel: usize,
        by: f64,
        kept: &[f64],
        at_most: f64,
        spans: &[f64],
        pairs: Option<Pairs>,
    ) -> Totals {
        let spans = spans.as_chunks::<2>().0.iter();
        let end = |k: usize, all| kept.get(k).map_or(all, |&t| t as i64);
        Totals {
            of: Measured {
                channel,
                by: by as i64,
                kept: end(0, i64::MIN)..end(1, i64::MAX),
                figure: Figure::Total,
                at_most: at_most as u64,
            },
            pairs,
            waiting: (spans.map(|&[from, to]| Pair {
                from: from as i64,
                to: to as i64,
                ticks: (to - from) as i64,
            }))
            .collect(),
            next: 0,
            all: figures::Totals::default(),
        }
    }

    /// Goes on with `totals` for a turn. Whether that was the last.
    #[wasm_bindgen(js_name = readTotals)]
    pub fn read_totals(&self, totals: &mut Totals) -> Result<Option<bool>, JsError> {
        let t = totals;
        if t.next == t.waiting.len()
            && let Some(pairs) = &mut t.pairs
            && !pairs.done()
        {
            t.waiting.clear();
            t.next = 0;
            let waiting = &mut t.waiting;
            let got = self.ask(|v| {
                pairs.here(v)?;
                pairs.further(v, &mut |p| waiting.push(p))
            })?;
            return Ok(got.map(|_| t.done()));
        }
        let left = &t.waiting[t.next..];
        let got = self.ask(|v| t.of.turn(v, left.iter().map(|p| p.from..p.to)))?;
        let Some(got) = got else { return Ok(None) };
        for (&p, &x) in left.iter().zip(&got) {
            t.all.take(p, x);
        }
        t.next += got.len();
        Ok(Some(t.done()))
    }

    /// What `totals` came to so far, and once all is gone through, the pairs with the most and with
    /// the least.
    #[wasm_bindgen(
        js_name = totalsSoFar,
        unchecked_return_type = "import('../../../web/src/pairs.ts').TotalsRead"
    )]
    pub fn totals_so_far(&self, totals: &mut Totals) -> JsValue {
        let (done, part) = (totals.done(), totals.part());
        let listing = done && totals.pairs.is_some();
        let mut listed = |most| {
            let all = listing.then(|| totals.all.listed(most).flat_map(numbers));
            f64s(&all.into_iter().flatten().collect::<Vec<f64>>())
        };
        let (most, least) = (listed(true), listed(false));
        object([
            ("done", done.into()),
            ("part", part.into()),
            ("sum", totals.all.sum().map_or(JsValue::NULL, JsValue::from)),
            ("most", most),
            ("least", least),
        ])
    }
}

impl Totals {
    fn done(&self) -> bool {
        self.next == self.waiting.len() && self.pairs.as_ref().is_none_or(Pairs::done)
    }

    /// How much of it that is, from 0 to 1.
    fn part(&self) -> f64 {
        let here = match self.waiting.len() {
            0 => 1.0,
            all => self.next as f64 / all as f64,
        };
        match &self.pairs {
            Some(p) => p.part(here),
            None => here,
        }
    }
}
