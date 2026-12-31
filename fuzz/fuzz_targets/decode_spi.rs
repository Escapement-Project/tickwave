//! SPI and a serial flash's commands on it through the host, on the lines a structured input builds: no
//! panic, nothing the host stops them for, and no item it has to close.
#![no_main]

use escapement_tickwave_fuzz::wires::{self, Case};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|case: Case| wires::spi(&case));
