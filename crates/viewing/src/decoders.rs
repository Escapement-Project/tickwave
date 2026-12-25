//! The decoders a view runs, against those its sidecar has.

use std::collections::BTreeMap;

use escapement_tickwave_format::annotations::{Analysis, recipe_text};
use serde_json::Value;

use crate::answer::{Decoder, Seen};

/// What an answer says of a view's decoders.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Decoding {
    pub decoders: Vec<Decoder>,
    /// Their `[[decode]]` tables, as a recipe file.
    pub recipe: Option<String>,
}

/// `shown` as a view runs them, told against `saved`, the tables of its sidecar as last saved.
/// `stopped` gives why one doesn't run, by its id.
pub fn decoding(
    shown: &[Analysis],
    saved: &[Analysis],
    stopped: &BTreeMap<String, String>,
) -> Decoding {
    let decoders = shown.iter().map(|analysis| {
        let was = saved.iter().find(|a| a.id == analysis.id);
        let changed = was.map(|was| changed(analysis, was));
        Decoder {
            id: analysis.id.clone(),
            decoder: analysis.decoder.clone(),
            saved: changed.as_ref().is_some_and(BTreeMap::is_empty),
            changed: changed.unwrap_or_default(),
            stopped: stopped.get(&analysis.id).cloned(),
        }
    });
    Decoding {
        decoders: decoders.collect(),
        recipe: (!shown.is_empty())
            .then(|| recipe_text(shown).ok())
            .flatten(),
    }
}

/// The keys `shown` and `saved` differ at. A setting's or an input's is the name in its table.
fn changed(shown: &Analysis, saved: &Analysis) -> BTreeMap<String, Seen> {
    let (shown, saved) = (keys(shown), keys(saved));
    let names = shown.keys().chain(saved.keys());
    names
        .filter(|&name| match (shown.get(name), saved.get(name)) {
            (Some(shown), Some(saved)) => !same(shown, saved),
            _ => true,
        })
        .map(|name| {
            let seen = Seen {
                shown: shown.get(name).cloned(),
                saved: saved.get(name).cloned(),
            };
            (name.clone(), seen)
        })
        .collect()
}

/// Whether two settings are one value: a file's `57600.0` is the 57600 a view writes.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x == y || x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y))
        }
        _ => a == b,
    }
}

/// An analysis's table, flat: `decoder`, `version`, `label`, `inputs.<name>` and
/// `settings.<name>`.
fn keys(analysis: &Analysis) -> BTreeMap<String, Value> {
    let mut keys = BTreeMap::from([
        ("decoder".to_owned(), Value::from(analysis.decoder.as_str())),
        ("version".to_owned(), Value::from(analysis.version)),
    ]);
    if let Some(label) = &analysis.label {
        keys.insert("label".into(), label.as_str().into());
    }
    for (name, input) in &analysis.inputs {
        if let Ok(input) = serde_json::to_value(input) {
            keys.insert(format!("inputs.{name}"), input);
        }
    }
    for (name, value) in &analysis.settings {
        keys.insert(format!("settings.{name}"), value.clone());
    }
    keys
}
