//! The digital channel that two levels give of an analog one, as `escapement_tickwave_look` reads it
//! for the form that makes one.

use escapement_tickwave_look::thresholds::Thresholds;
use escapement_tickwave_look::{Crossings, rests};
use escapement_tickwave_view::Error;
use escapement_tickwave_view::columns::Grid;
use js_sys::Uint8Array;
use wasm_bindgen::prelude::*;

use crate::Recording;
use crate::reads::{NEVER, f64s, object, ticks_of};

#[wasm_bindgen]
impl Recording {
    /// The two values that analog channel `channel` rests at, and the levels to start on between them
    /// where a scale tells values `apart`; null where it has one value alone.
    #[wasm_bindgen(
        unchecked_return_type = "import('../../../web/src/source.ts').Rests | null | undefined"
    )]
    pub fn rests(&self, channel: usize, apart: f64) -> Result<JsValue, JsError> {
        let got = self.ask(|v| rests(v, channel, &NEVER))?;
        Ok(answer(got.map(|rests| {
            rests.map(|rests| {
                let at = Thresholds::between(rests, apart);
                object([
                    ("rests", f64s(&rests)),
                    ("low", at.low.into()),
                    ("high", at.high.into()),
                ])
            })
        })))
    }

    /// The trace that levels `low` and `high` give of analog channel `channel` over `count` columns of
    /// `per` ticks from `x0`.
    #[wasm_bindgen(
        js_name = crossingTrace,
        unchecked_return_type = "import('../../../web/src/source.ts').CrossingTrace | undefined"
    )]
    pub fn crossing_trace(
        &self,
        channel: usize,
        low: f64,
        high: f64,
        x0: f64,
        per: f64,
        count: usize,
    ) -> Result<JsValue, JsError> {
        let grid = Grid { x0, per, count };
        let got = self.crossings(channel, low, high, |c| c.trace(&grid))?;
        Ok(got.map_or(JsValue::UNDEFINED, |trace| {
            let columns = trace.columns;
            let state: Vec<u8> = columns.state.iter().map(|&s| s as u8).collect();
            let unknown = trace.unknown.into_iter().flat_map(|u| [u.start, u.end]);
            object([
                ("state", Uint8Array::from(&*state).into()),
                ("at", f64s(&columns.at)),
                ("edges", f64s(&columns.edges)),
                ("high", f64s(&columns.high)),
                ("known", f64s(&columns.known)),
                ("before", trace.before.map_or(JsValue::NULL, JsValue::from)),
                ("unknown", ticks_of(unknown.collect())),
            ])
        }))
    }

    /// The edge they give nearest to `tick`, at most `within` ticks from it; null where there's none.
    #[wasm_bindgen(
        js_name = crossingNear,
        unchecked_return_type = "import('../../../web/src/source.ts').Crossing | null | undefined"
    )]
    pub fn crossing_near(
        &self,
        channel: usize,
        low: f64,
        high: f64,
        tick: f64,
        within: f64,
    ) -> Result<JsValue, JsError> {
        let near = |c: &Crossings<'_>| c.nearest(tick.round() as i64, within.ceil() as i64);
        let got = self.crossings(channel, low, high, near)?;
        Ok(answer(got.map(|edge| {
            edge.map(|e| {
                object([
                    ("tick", (e.tick as f64).into()),
                    ("value", e.value.into()),
                    ("high", e.high.into()),
                ])
            })
        })))
    }

    /// How many edges samples `[from, to)` make. Those of stretches side by side add up to the whole's.
    #[wasm_bindgen(js_name = crossingCount)]
    pub fn crossing_count(
        &self,
        channel: usize,
        low: f64,
        high: f64,
        from: f64,
        to: f64,
    ) -> Result<Option<f64>, JsError> {
        let got = self.crossings(channel, low, high, |c| c.count(from as u64..to as u64))?;
        Ok(got.map(|n| n as f64))
    }
}

impl Recording {
    fn crossings<T>(
        &self,
        channel: usize,
        low: f64,
        high: f64,
        read: impl FnOnce(&Crossings<'_>) -> Result<T, Error>,
    ) -> Result<Option<T>, JsError> {
        let at = Thresholds { low, high };
        self.ask(|v| read(&Crossings::new(v, channel, at, &self.tails, &NEVER)?))
    }
}

/// Undefined where bytes are lacking, and null for nothing.
fn answer(got: Option<Option<JsValue>>) -> JsValue {
    got.map_or(JsValue::UNDEFINED, |got| got.unwrap_or(JsValue::NULL))
}
