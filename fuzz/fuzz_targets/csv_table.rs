//! A table of known levels and values, written as a CSV file and read back.
#![no_main]

use escapement_tickwave_fuzz::table::Table;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|table: Table| table.check());
