//! How a result is matched against a shared table's row, as testdata/view/README.md says. The
//! data layer's table runner includes it, and so does egui's seek test.

use serde_json::Value;

/// A number as the tables write it: a JSON number, or "Infinity", "-Infinity" or "NaN".
pub fn f(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap(),
        Value::String(s) if s == "Infinity" => f64::INFINITY,
        Value::String(s) if s == "-Infinity" => f64::NEG_INFINITY,
        Value::String(s) if s == "NaN" => f64::NAN,
        other => panic!("not a number: {other}"),
    }
}

/// `actual` holds what `expect` states, numbers equal or within `close`. An object expected of
/// an object names the keys checked; one expected of an array names its indices.
pub fn check(actual: &Value, expect: &Value, close: Option<f64>, at: &str, out: &mut Vec<String>) {
    let numeric = |v: &Value| {
        v.is_number()
            || matches!(v, Value::String(s) if ["Infinity", "-Infinity", "NaN"].contains(&s.as_str()))
    };
    match (actual, expect) {
        (a, e) if numeric(e) && numeric(a) => {
            let (a, e) = (f(a), f(e));
            let same = match close {
                Some(tolerance) => (a - e).abs() < tolerance,
                // As the web's deepStrictEqual: NaN is NaN, and −0 is not +0.
                None => a.to_bits() == e.to_bits() || (a.is_nan() && e.is_nan()),
            };
            if !same {
                out.push(format!("{at}: {a:?}, expected {e:?}"));
            }
        }
        (Value::Array(a), Value::Array(e)) => {
            if a.len() != e.len() {
                out.push(format!(
                    "{at}: {} items, expected {}: {actual}",
                    a.len(),
                    e.len()
                ));
                return;
            }
            for (i, (a, e)) in a.iter().zip(e).enumerate() {
                check(a, e, close, &format!("{at}[{i}]"), out);
            }
        }
        (Value::Array(a), Value::Object(e)) => {
            for (k, e) in e {
                match k.parse::<usize>().ok().and_then(|i| a.get(i)) {
                    Some(a) => check(a, e, close, &format!("{at}[{k}]"), out),
                    None => out.push(format!("{at}: no item {k}")),
                }
            }
        }
        (Value::Object(a), Value::Object(e)) => {
            for (k, e) in e {
                match a.get(k) {
                    Some(a) => check(a, e, close, &format!("{at}.{k}"), out),
                    None => out.push(format!("{at}: no {k} in {actual}")),
                }
            }
        }
        (a, e) if a == e => {}
        (a, e) => out.push(format!("{at}: {a}, expected {e}")),
    }
}
