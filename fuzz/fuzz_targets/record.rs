//! A decode record's payload, or one of its checkpoints, from arbitrary bytes, read and used over
//! a recording: no panic.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| escapement_tickwave_fuzz::decode_record::run(data));
