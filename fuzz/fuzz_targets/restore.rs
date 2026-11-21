//! Each reference decoder made from arbitrary bytes, then run in its stack: no panic.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| escapement_tickwave_fuzz::restore::run(data));
