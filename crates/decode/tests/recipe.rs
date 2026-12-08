//! A recipe's analyses as `[[decode]]` tables: what `Recipe::to_tables` writes, and that the
//! fixture recipes read back as the tables they came from.

#![cfg(feature = "recipe")]

use std::path::PathBuf;
use std::sync::Arc;

use escapement_tickwave_decode::recipe::{Analysis, Input, Recipe};
use escapement_tickwave_decode::{Decimal, Name, Setting, Time};
use escapement_tickwave_view::format::annotations;
use escapement_tickwave_view::{Cache, Recording};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn an_analysis_is_written_as_its_table() {
    let recipe = Recipe {
        analyses: vec![
            Analysis {
                id: "wire".into(),
                decoder: "clock".into(),
                version: 1,
                label: Some("Clock".into()),
                inputs: vec![
                    ("TMS".into(), Input::Channel("TMS".into())),
                    ("TCK".into(), Input::Channel("TCK".into())),
                ],
                settings: vec![
                    ("flag".into(), Setting::Flag(true)),
                    ("whole".into(), Setting::Int(-3)),
                    ("edge".into(), Setting::Name(Name::Borrowed("rising"))),
                    ("chain".into(), Setting::List(vec![4, 6])),
                    ("pause".into(), Setting::Time(Time::ms(20))),
                    (
                        "share".into(),
                        Setting::Decimal(Decimal::new(250, 2).unwrap()),
                    ),
                    ("half".into(), Setting::Decimal(Decimal::new(5, 1).unwrap())),
                ],
            },
            Analysis {
                id: "jtag".into(),
                decoder: "jtag".into(),
                version: 2,
                label: None,
                inputs: vec![("clocks".into(), Input::Analysis("wire".into()))],
                settings: vec![],
            },
        ],
    };
    // Worked by hand: 2.50 has its trailing zero dropped, so 25 tenths, written as 2.5; a time
    // in the largest unit that writes it whole.
    let expected = annotations::recipe(
        r#"
[[decode]]
id = "wire"
decoder = "clock"
version = 1
label = "Clock"
inputs = { TCK = "TCK", TMS = "TMS" }
settings = { flag = true, whole = -3, edge = "rising", chain = [4, 6], pause = "20 ms", share = 2.5, half = 0.5 }

[[decode]]
id = "jtag"
decoder = "jtag"
version = 2
inputs = { clocks = { analysis = "wire" } }
"#,
    )
    .unwrap();
    assert_eq!(recipe.to_tables(), expected);
}

#[test]
fn a_whole_number_decimal_is_written_as_a_whole_number() {
    let a = Analysis {
        id: "wire".into(),
        decoder: "clock".into(),
        version: 1,
        label: None,
        inputs: vec![],
        settings: vec![(
            "share".into(),
            Setting::Decimal(Decimal::new(2, 0).unwrap()),
        )],
    };
    let table = a.to_table();
    assert_eq!(table.settings["share"].as_i64(), Some(2));
    // It reads back as a whole number, not a decimal: the one setting the round trip changes.
    let back = Analysis::from_table(&table).unwrap();
    assert_eq!(back.settings, vec![("share".into(), Setting::Int(2))]);
}

/// The tables of every fixture recipe: the decoders' presets, the web's recipe files, and those
/// the fixture recordings `web/scripts/generate.ts` has written bundle.
fn fixture_tables() -> Vec<(String, Vec<annotations::Analysis>)> {
    let mut paths: Vec<String> = Vec::new();
    for (dir, ext) in [
        ("crates/decoders/recipes", "toml"),
        ("web/fixtures", "toml"),
        ("web/fixtures", "tickwave"),
        ("testdata/decoders", "tickwave"),
    ] {
        for entry in std::fs::read_dir(root().join(dir)).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            if name.ends_with(&format!(".{ext}")) {
                paths.push(format!("{dir}/{name}"));
            }
        }
    }
    paths.sort();
    let mut out = Vec::new();
    for path in paths {
        let bytes = std::fs::read(root().join(&path)).unwrap();
        let tables = if path.ends_with(".toml") {
            let text = String::from_utf8(bytes).unwrap();
            // A sidecar's TOML holds more than tables; a recipe holds only them.
            match annotations::recipe(&text) {
                Ok(t) => t,
                Err(_) => continue,
            }
        } else {
            let Ok(r) = Recording::open(Arc::new(bytes), Cache::new(64 << 20)) else {
                continue;
            };
            let Ok((t, _)) = r.analyses() else {
                continue;
            };
            t
        };
        if !tables.is_empty() {
            out.push((path, tables));
        }
    }
    out
}

#[test]
fn every_fixture_recipe_reads_back_as_its_tables() {
    let fixtures = fixture_tables();
    let presets = fixtures.iter().filter(|(p, _)| p.starts_with("crates/"));
    assert_eq!(presets.count(), 5, "the decoders' presets");
    for (path, tables) in &fixtures {
        let recipe = Recipe::from_tables(tables).unwrap_or_else(|e| panic!("{path}: {e}"));
        assert_eq!(&recipe.to_tables(), tables, "{path}");
    }
}
