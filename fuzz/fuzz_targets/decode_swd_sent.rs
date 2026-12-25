//! SWD as a structured input sends it, in a pass, from checkpoints and in windows: no panic, one
//! answer, and each transfer of a link that sent only good ones.
#![no_main]

use escapement_tickwave_fuzz::swd::{self, Case};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|case: Case| swd::run(&case));
