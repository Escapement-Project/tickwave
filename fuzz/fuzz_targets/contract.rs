//! Decoders on `contract` that play a program, their input cut into reads, restored from
//! checkpoints and from ones with bytes changed: no panic, and one answer.
#![no_main]

use escapement_tickwave_fuzz::contract::{self, Case};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|case: Case| contract::run(&case));
