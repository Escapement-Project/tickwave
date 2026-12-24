//! JTAG, with JTAG-DP and ADIv5 on some chains, through the host on wires a structured input builds:
//! no panic, no decoder the host stops, and no item it has to close.
#![no_main]

use escapement_tickwave_fuzz::wires::{self, Case};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|case: Case| wires::jtag(&case));
