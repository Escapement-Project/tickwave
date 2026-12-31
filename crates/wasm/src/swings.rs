//! How long an analog channel's rises and falls take between two levels: read by
//! `escapement_tickwave_present::levels`, timed by `escapement_tickwave_look::swings`.

use escapement_tickwave_look::{Back, Lengths, Swings, swings};
use escapement_tickwave_present::levels::{Level, Levels, Value};
use escapement_tickwave_view::Error;
use js_sys::{Array, Function};
use wasm_bindgen::prelude::*;

use crate::Recording;
use crate::reads::{NEVER, blocks_here, both, object, whole};

/// What there is to say of a channel over a span.
enum Timed {
    /// It takes more samples than were asked for: how many.
    TooMany(u64),
    /// There is nothing to time between.
    Not(&'static str),
    Between([Value; 2], Box<Swings>),
}

/// The level that a field has as `says`.
fn level(says: &str, unit: &str) -> Option<Level> {
    Level::typed_by(says, unit, &Level::Share(0.0), number)
}

/// As `str::parse` reads a level's decimals. That one and its table would add 18 kB to the module.
fn number(text: &str) -> Option<f64> {
    let read = JsValue::from_str(text).unchecked_into_f64();
    // JavaScript reads no text at all as 0.
    (!text.is_empty() && !read.is_nan()).then_some(read)
}

#[wasm_bindgen]
impl Recording {
    /// The level typed as `text` for channel `channel`, in the place of the one that reads `shown`,
    /// as it reads itself, and its value where it is one; undefined where it is none.
    #[wasm_bindgen(
        unchecked_return_type = "import('../../../web/src/source.ts').Level | undefined"
    )]
    pub fn level(&self, channel: usize, text: &str, shown: &str) -> Option<JsValue> {
        let unit = &self.view.channels().get(channel)?.unit;
        let typed = Level::typed_by(text, unit, &level(shown, unit)?, number)?;
        let value = match &typed {
            Level::Value(v) => v.value.into(),
            Level::Share(_) => JsValue::NULL,
        };
        Some(object([("says", typed.says().into()), ("value", value)]))
    }

    /// How analog channel `channel` goes between two levels, `a` and `b` as `level` gives them,
    /// over `[start, end)`, widened to whole ticks. Where that takes more than `at_most` samples it
    /// reads none.
    #[wasm_bindgen(
        unchecked_return_type = "import('../../../web/src/source.ts').Swings | undefined"
    )]
    #[allow(clippy::too_many_arguments)]
    pub fn swings(
        &self,
        channel: usize,
        a: &str,
        b: &str,
        start: f64,
        end: f64,
        at_most: f64,
        says: &Function,
    ) -> Result<JsValue, JsError> {
        let span = whole(start, end);
        let says = |v: f64| says.call1(&JsValue::NULL, &v.into()).ok()?.as_string();
        let got = self.ask(|v| {
            let c = (v.channels().get(channel)).ok_or(Error::NoChannel(channel))?;
            let held = v.statistics_cost(channel, span.clone())?.held;
            if held as f64 > at_most {
                return Ok(Timed::TooMany(held));
            }
            let blocks = blocks_here(v, channel, span.start, span.end);
            let statistics = v.channel_statistics(channel, span.clone(), &NEVER);
            let (statistics, ()) = both(statistics, blocks)?;
            let range = statistics.min.zip(statistics.max).map(|(a, b)| [a, b]);
            let levels = [a, b].map(|says| level(says, &c.unit).unwrap_or(Level::Share(f64::NAN)));
            Ok(match Levels(levels).on_by(range, &c.unit, number, &says) {
                Err(why) => Timed::Not(why),
                Ok(values) => {
                    let between = values.each_ref().map(|v| v.value);
                    let timed = swings(v, channel, between, &span, &NEVER)?;
                    Timed::Between(values, Box::new(timed))
                }
            })
        })?;
        let null = JsValue::NULL;
        let answer =
            |samples: u64, why: JsValue, levels: JsValue, ways: JsValue, left: [u64; 2]| {
                object([
                    ("samples", (samples as f64).into()),
                    ("why", why),
                    ("levels", levels),
                    ("ways", ways),
                    ("open", (left[0] as f64).into()),
                    ("across", (left[1] as f64).into()),
                ])
            };
        Ok(match got {
            None => JsValue::UNDEFINED,
            Some(Timed::TooMany(n)) => answer(n, null.clone(), null.clone(), null, [0; 2]),
            Some(Timed::Not(why)) => answer(0, why.into(), null.clone(), null, [0; 2]),
            Some(Timed::Between(levels, s)) => {
                let levels = levels.iter().map(value).collect::<Array>();
                let ways = [(&s.rises, &s.low_and_back), (&s.falls, &s.high_and_back)];
                let ways = ways.map(|(lengths, back)| way(lengths, back));
                let ways = ways.iter().collect::<Array>();
                answer(
                    s.samples,
                    null,
                    levels.into(),
                    ways.into(),
                    [s.open, s.across],
                )
            }
        })
    }
}

fn value(v: &Value) -> JsValue {
    object([("value", v.value.into()), ("says", (&v.says).into())])
}

/// The rises that were timed and those that turned back, or the falls.
fn way(lengths: &Lengths, back: &Back) -> JsValue {
    let at = |tick: Option<i64>| tick.map_or(JsValue::NULL, |t| (t as f64).into());
    let figures = lengths.figures();
    let count = figures.as_ref().map_or(0, |f| f.count);
    let three = figures.map(|f| [f.least, f.median.round() as i64, f.most]);
    let three = three.map_or(JsValue::NULL, |three| {
        let one = |lasts: i64| {
            object([
                ("lasts", (lasts as f64).into()),
                ("at", at(lengths.first_of(lasts))),
            ])
        };
        three.into_iter().map(one).collect::<Array>().into()
    });
    let farthest = back.farthest.map_or(JsValue::NULL, |(value, tick)| {
        object([("value", value.into()), ("at", at(Some(tick)))])
    });
    let turned = back.lengths.figures().map_or(0, |f| f.count);
    object([
        ("count", (count as f64).into()),
        ("figures", three),
        ("back", (turned as f64).into()),
        ("farthest", farthest),
    ])
}
