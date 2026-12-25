//! The reference decoders in windows and from checkpoints, short pulses left out or not: no panic,
//! and what the pass gives.
#![no_main]

use escapement_tickwave_fuzz::windows;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| windows::run(data));
