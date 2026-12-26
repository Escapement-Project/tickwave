//! A decoder written with `crates/kit` gives from its module what it gives natively, and holds to the
//! contract there. The kit's own tests say that what it gives is right.

#[path = "../decoders/i2c/src/lib.rs"]
mod i2c;
#[path = "common/i2c_wire.rs"]
mod i2c_wire;
#[path = "common/build.rs"]
mod modules;

use escapement_tickwave_decode::{recipe::Registry, testing::Checks};
use escapement_tickwave_external::add;
use escapement_tickwave_kit::factory;
use i2c_wire::Sent;
use std::sync::Arc;

#[test]
fn a_module_gives_what_its_decoder_gives_natively() {
    let mut registry = Registry::default();
    let hear = Arc::new(|decoder: &str, words: &str| panic!("{decoder} failed: {words}"));
    for (name, file) in [("i2c", "i2c.wasm"), ("one-wire", "one_wire.wasm")] {
        add(&mut registry, &modules::module(name, file), hear.clone()).unwrap();
    }
    assert!(registry.find("example/one-wire", 1).is_some());
    let from_module = registry.find("example/i2c", 1).unwrap().factory.clone();
    let from_module = Checks::new(from_module, &[]);
    let native = Checks::new(factory::<i2c::I2c>(), &[]);
    let mut items = 0;
    for seed in 0..100 {
        let w = Sent::random(&mut fastrand::Rng::with_seed(seed)).wires();
        let given = from_module.pass(&w).unwrap();
        let natively = native.pass(&w).unwrap();
        assert_eq!(format!("{given:?}"), format!("{natively:?}"), "seed {seed}");
        items += given[0].len();
        if seed < 20 {
            from_module
                .all(&w)
                .unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        }
    }
    assert!(items > 300, "{items}");
}
