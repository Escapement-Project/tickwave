//! A decoder's definition as data, as one in a WASM module gives it.

use escapement_tickwave_decode::Definition;
use escapement_tickwave_decoders::recipe::registry;
use serde_json::{Value, json};

#[test]
fn every_definition_reads_back_as_it_was_written() {
    for entry in &registry().decoders {
        let d = entry.definition();
        let written = serde_json::to_string(&**d).unwrap();
        let read: Definition = serde_json::from_str(&written).unwrap();
        assert_eq!(format!("{read:?}"), format!("{:?}", **d));
    }
}

/// One written by hand gives what it has. The build is the loader's to give.
#[test]
fn a_definition_may_leave_out_what_it_lacks() {
    let read = |d: Value| serde_json::from_value::<Definition>(d);
    let least = json!({ "name": "a/b", "version": 1, "contract": 2, "schema": { "kinds": [] } });
    let d = read(least.clone()).unwrap();
    assert!(d.wire_input().is_some() && d.ports.is_empty() && !d.judges_pulses);
    let mut builds = least.clone();
    builds["build"] = json!("mine");
    assert_eq!(read(builds).unwrap().build, None);
    for needed in ["name", "version", "contract", "schema"] {
        let mut lacks = least.clone();
        lacks.as_object_mut().unwrap().remove(needed);
        assert!(read(lacks).is_err(), "{needed}");
    }
}
