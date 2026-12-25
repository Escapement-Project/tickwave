//! A CSV file, and every item it gives.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(sheet) = escapement_tickwave_import::csv::Sheet::read(&data.to_vec(), "f.csv", None) {
        escapement_tickwave_fuzz::drain(sheet.recording());
    }
});
