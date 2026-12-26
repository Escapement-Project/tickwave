//! The reference decoders' expected output, with each decoder run from a WASM module: the same items
//! on the committed fixtures, and the same bytes of state at each checkpoint.

mod common;
#[path = "../../decoders/tests/expected.rs"]
mod expected;

use escapement_tickwave_decode::recipe::{Entry, Registry};

fn decoders() -> Registry {
    let mut registry = escapement_tickwave_decoders::recipe::registry();
    for e in &mut registry.decoders {
        *e = Entry::new(e.label.clone(), common::through(e.factory.clone()));
    }
    registry
}
