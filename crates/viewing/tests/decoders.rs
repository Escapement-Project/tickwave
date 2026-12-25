//! A view's decoders told against its sidecar's.

use std::collections::BTreeMap;

use escapement_tickwave_format::annotations::Analysis;
use escapement_tickwave_viewing::{Decoding, Seen, decoding};
use serde_json::{Value, json};

fn table(id: &str, line: &str, settings: Value) -> Analysis {
    serde_json::from_value(json!({
        "id": id,
        "decoder": "uart",
        "version": 1,
        "label": null,
        "inputs": {"line": line},
        "settings": settings,
    }))
    .unwrap()
}

fn told(shown: &[Analysis], saved: &[Analysis]) -> Decoding {
    decoding(shown, saved, &BTreeMap::new())
}

#[test]
fn a_decoder_as_its_sidecar_has_it_is_saved() {
    let tx = table("tx", "TX", json!({"baud": 57600, "bits": [7, 8]}));
    // A file may write a whole number as a decimal.
    let written = table("tx", "TX", json!({"baud": 57600.0, "bits": [7.0, 8]}));
    for saved in [tx.clone(), written] {
        let told = told(std::slice::from_ref(&tx), &[saved]);
        assert!(told.decoders[0].saved);
        assert_eq!(told.decoders[0].changed, BTreeMap::new());
    }
}

#[test]
fn what_differs_is_given_as_shown_and_as_saved() {
    let shown = table("tx", "RX", json!({"baud": 57600, "parity": "even"}));
    let saved = table("tx", "TX", json!({"baud": 115200, "bits": 7}));
    let told = told(&[shown], &[saved]);
    let seen = |shown: Value, saved: Value| Seen {
        shown: (!shown.is_null()).then_some(shown),
        saved: (!saved.is_null()).then_some(saved),
    };
    assert!(!told.decoders[0].saved);
    assert_eq!(
        told.decoders[0].changed,
        BTreeMap::from([
            ("inputs.line".into(), seen(json!("RX"), json!("TX"))),
            ("settings.baud".into(), seen(json!(57600), json!(115200))),
            ("settings.bits".into(), seen(json!(null), json!(7))),
            ("settings.parity".into(), seen(json!("even"), json!(null))),
        ])
    );
}

#[test]
fn a_decoder_the_sidecar_lacks_isnt_saved_and_has_nothing_to_compare() {
    let told = told(&[table("rx", "RX", json!({}))], &[]);
    assert!(!told.decoders[0].saved);
    assert_eq!(told.decoders[0].changed, BTreeMap::new());
}

#[test]
fn the_recipe_is_the_tables_a_command_takes() {
    let shown = [table("tx", "TX", json!({"baud": 57600}))];
    let recipe = told(&shown, &[]).recipe.unwrap();
    assert!(recipe.contains("[[decode]]"), "{recipe}");
    assert!(recipe.contains("baud = 57600"), "{recipe}");
    assert_eq!(told(&[], &shown).recipe, None);
}

#[test]
fn a_decoder_that_doesnt_run_says_why() {
    let stopped = BTreeMap::from([("tx".to_owned(), "no channel TX".to_owned())]);
    let shown = [table("tx", "TX", json!({})), table("rx", "RX", json!({}))];
    let told = decoding(&shown, &shown, &stopped);
    let why: Vec<_> = (told.decoders.iter())
        .map(|d| d.stopped.as_deref())
        .collect();
    assert_eq!(why, [Some("no channel TX"), None]);
}
