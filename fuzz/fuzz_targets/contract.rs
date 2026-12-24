//! Decoders on `contract` that play a program, their input cut into reads, restored from
//! checkpoints and from ones with bytes changed, while the host derives windows, seeks and starts
//! its pass again: no panic, one answer, and no bound passed.
#![no_main]

use escapement_tickwave_fuzz::contract::{self, Case};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|case: Case| contract::run(&case));
