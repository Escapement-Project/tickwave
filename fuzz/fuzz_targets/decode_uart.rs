//! A UART through the host on a line a structured input builds: no panic, nothing the host stops it
//! for, and no item it has to close.
#![no_main]

use escapement_tickwave_fuzz::wires::{self, Case};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|case: Case| wires::uart(&case));
