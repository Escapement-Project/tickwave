//! The decode record's pass with checkpoints a unit or two apart, over JTAG, whose decoder opens
//! its TAP's state before it reads any input: no checkpoint comes before the wire analysis has
//! taken input, and the record is written (DECODE-RECORD.md, "Writing the record").

#![cfg(feature = "recipe")]

use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_decode::record::{self, Options};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_view::{Cache, Recording};
use std::path::Path;
use std::sync::Arc;

fn open(file: &str) -> Arc<Recording> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(file);
    let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    Arc::new(Recording::open(Arc::new(file), Cache::new(16 << 20)).unwrap())
}

const DAP: &str = r#"
[[decode]]
id = "jtag"
decoder = "jtag"
version = 1
inputs = { TCK = "TCK", TMS = "TMS", TDI = "TDI", TDO = "TDO" }
settings = { chain = [4, 6] }

[[decode]]
id = "dp"
decoder = "jtag-dp"
version = 1
inputs = { scans = { analysis = "jtag" } }

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "dp" } }

[[decode]]
id = "mem"
decoder = "mem-ap"
version = 1
inputs = { accesses = { analysis = "adi" } }
"#;

#[test]
fn checkpoints_a_unit_apart_wait_for_the_wires_first_input() {
    let reg = registry();
    let jtag = open("web/fixtures/identify-jtag.tickwave");
    let channels: Vec<String> = jtag.channels().iter().map(|c| c.name.clone()).collect();
    let cases = [
        (
            jtag,
            reg.presets[1].recipe.on_channels(&reg, &channels, |c| c),
        ),
        (
            open("testdata/decoders/jtag-dap.tickwave"),
            Recipe::parse(DAP).unwrap(),
        ),
    ];
    for (rec, recipe) in &cases {
        for spacing in [1, 2] {
            let mut options = Options::default();
            options.spacing = spacing;
            let w = record::write_with(rec, recipe, &reg, options)
                .unwrap_or_else(|e| panic!("spacing {spacing}: {e}"));
            let consumed: Vec<i64> = (w.chains.iter())
                .flat_map(|c| c.checkpoints.iter().map(|k| k.0))
                .collect();
            assert!(!consumed.is_empty(), "spacing {spacing}");
            assert!(consumed.iter().all(|&c| c > i64::MIN));
            assert_eq!(w.stats.left_out, 0, "spacing {spacing}");
        }
    }
}
