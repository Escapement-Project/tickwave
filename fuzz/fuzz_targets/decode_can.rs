//! CAN on a bus a structured input drives, in a pass, from checkpoints and in windows: no panic, one
//! answer, and every frame of a bus that sent only good ones.
#![no_main]

use escapement_tickwave_fuzz::can::{self, Case};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|case: Case| can::run(&case));
