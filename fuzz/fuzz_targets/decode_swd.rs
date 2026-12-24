//! SWD with ADIv5, MEM-AP and its sessions, and a clock on SWCLK, through the host on wires a
//! structured input builds: no panic, no decoder the host stops, no batch it refuses and no item it
//! has to close.
#![no_main]

use escapement_tickwave_fuzz::wires::{self, Case};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|case: Case| wires::swd(&case));
