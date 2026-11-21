//! tickwave's protocol decoding for the browser. For now one call, which runs a recipe's forward
//! pass over a recording held whole in memory, to measure the module's size and speed.

use escapement_tickwave_decode::recipe::{self, Recipe};
use escapement_tickwave_decode::{HostOptions, Span, Tick};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_view::{Cache, Recording};
use js_sys::{Array, Object, Reflect};
use std::sync::Arc;
use wasm_bindgen::prelude::*;

/// What the decoded blocks may hold, in bytes, as a view's cache.
const CACHE: usize = 64 << 20;

/// A forward pass's outcome: the host's steps, and each analysis's name, the items it closed and
/// the items kept.
#[derive(Debug)]
pub struct Pass {
    pub steps: u64,
    pub analyses: Vec<(String, u64, usize)>,
}

/// Runs `recipe`'s analyses over the recording in `bytes` to its end, its wire ports given the
/// recording's channels as a form would give them. Keeps every whole item when `keep`, as a view
/// showing the whole recording would, and none otherwise.
pub fn run(bytes: Vec<u8>, recipe: &str, keep: bool) -> Result<Pass, String> {
    let s = |e: &dyn std::fmt::Display| e.to_string();
    let rec = Arc::new(Recording::open(Arc::new(bytes), Cache::new(CACHE)).map_err(|e| s(&e))?);
    let channels: Vec<String> = rec.channels().iter().map(|c| c.name.clone()).collect();
    let registry = registry();
    let recipe = Recipe::parse(recipe)
        .map_err(|e| s(&e))?
        .on_channels(&registry, &channels);
    let all = [Span {
        start: Tick::MIN,
        end: Tick::MAX,
    }];
    let keep: &[Span] = if keep { &all } else { &[] };
    let window = recipe::window(&rec);
    let mut bound = recipe
        .bind(&registry, &rec, window, keep, HostOptions::default())
        .map_err(|e| s(&e))?;
    let mut steps = 0;
    while bound.host.step().map_err(|e| s(&e))? {
        steps += 1;
    }
    let analyses = (bound.analyses.iter())
        .map(|b| {
            let store = bound.host.store(b.id);
            let name = bound.host.name(b.id).to_owned();
            (name, store.counts.closes, store.items().len())
        })
        .collect();
    Ok(Pass { steps, analyses })
}

/// `run` for a page: `{ steps, analyses: [{ name, closed, kept }] }`.
#[wasm_bindgen]
pub fn forward(bytes: Vec<u8>, recipe: &str, keep: bool) -> Result<Object, JsError> {
    let pass = run(bytes, recipe, keep).map_err(|e| JsError::new(&e))?;
    let analyses = Array::new();
    for (name, closed, kept) in &pass.analyses {
        let a = Object::new();
        set(&a, "name", &name.into())?;
        set(&a, "closed", &(*closed as f64).into())?;
        set(&a, "kept", &(*kept as f64).into())?;
        analyses.push(&a);
    }
    let out = Object::new();
    set(&out, "steps", &(pass.steps as f64).into())?;
    set(&out, "analyses", &analyses)?;
    Ok(out)
}

fn set(o: &Object, k: &str, v: &JsValue) -> Result<(), JsError> {
    Reflect::set(o, &k.into(), v)
        .map(drop)
        .map_err(|_| JsError::new("could not set a result's field"))
}
