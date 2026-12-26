//! The modules under `decoders/`, built, and tickwave's own decoders run from one of them.

#![allow(dead_code)]

use escapement_tickwave_decode::{Factory, recipe::Registry};
use escapement_tickwave_external::add;
use modules::module;
use std::sync::{Arc, LazyLock};

#[path = "build.rs"]
mod modules;

static REFERENCE: LazyLock<Registry> = LazyLock::new(|| {
    let mut registry = Registry::default();
    let hear = Arc::new(|decoder: &str, words: &str| panic!("{decoder} failed: {words}"));
    add(&mut registry, &module("reference", "reference.wasm"), hear).unwrap();
    registry
});

/// Decoder `f` of tickwave's own, run from the module: its name and its schema are `f`'s.
pub fn through(f: Factory) -> Factory {
    let d = f.definition().clone();
    let from = REFERENCE.find(&format!("ref/{}", d.name), d.version);
    let from = from.expect("the module has each of them").factory.clone();
    Factory::by_input(d, move |_| from.clone())
}
