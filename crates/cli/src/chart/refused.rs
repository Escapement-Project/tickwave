//! What a page refuses of a `tickwave-chart/1` file, in its words (web/src/chart/data.ts,
//! `parseChart`), of what a recipe can put in one. testdata/charts/refused.json holds both to the
//! same answers.

use serde_json::Value;

const SCALES: [&str; 2] = ["linear", "log"];
const PATTERNS: [&str; 4] = ["solid", "second-build", "reference", "capture-second"];
const MARKERS: [&str; 5] = [
    "circle",
    "square",
    "diamond",
    "triangle-up",
    "triangle-down",
];
const LOG: &str = "not above 0 on a log scale";

/// Every problem a page finds in `chart`, each led by where it is.
pub fn refused(chart: &Value) -> Vec<String> {
    let mut found = Found(vec![]);
    let (x, y) = (&chart["x"], &chart["y"]);
    found.one_of(&x["scale"], &SCALES, "x.scale");
    found.one_of(&y["scale"], &SCALES, "y.scale");
    let mut values: Vec<f64> = vec![];
    for (i, v) in list(&x["values"]).enumerate() {
        let at = format!("x.values[{i}]");
        let Some(n) = found.decimal(v, &at) else {
            continue;
        };
        if values.last().is_some_and(|last| n <= *last) {
            found.add(&at, "not above the one before");
        }
        if x["scale"] == "log" && n <= 0.0 {
            found.add(&at, LOG);
        }
        values.push(n);
    }
    let [min, max] = ["min", "max"].map(|k| found.decimal(&x[k], &format!("x.{k}")));
    if min.zip(values.first()).is_some_and(|(m, v)| m > *v) {
        found.add("x.min", "above the first setting");
    }
    if max.zip(values.last()).is_some_and(|(m, v)| m < *v) {
        found.add("x.max", "below the last setting");
    }
    if x["scale"] == "log" && min.is_some_and(|m| m <= 0.0) {
        found.add("x.min", LOG);
    }
    found.decimal(&y["max"], "y.max");
    if found
        .decimal(&y["step"], "y.step")
        .is_some_and(|s| s <= 0.0)
    {
        found.add("y.step", "not above 0");
    }
    for (n, s) in list(&chart["series"]).enumerate() {
        found.series(s, &format!("series[{n}]"), y["scale"] == "log");
    }
    let reference = &chart["reference"];
    if !reference.is_null() && reference != "y=x" {
        found.add("reference", &format!("{reference} is not \"y=x\""));
    }
    found.0
}

fn list(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

/// The problems found so far.
struct Found(Vec<String>);

impl Found {
    fn add(&mut self, at: &str, what: &str) {
        self.0.push(format!("{at}: {what}"));
    }

    fn one_of(&mut self, v: &Value, options: &[&str], at: &str) {
        if !v.is_null() && !options.iter().any(|o| v == o) {
            self.add(at, &format!("{v} is not one of {}", options.join(", ")));
        }
    }

    /// `v`'s number, as a page places it; None where there's none, or where it isn't a decimal,
    /// which is a problem.
    fn decimal(&mut self, v: &Value, at: &str) -> Option<f64> {
        if v.is_null() {
            return None;
        }
        let digits = |d: &str| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit());
        let number = v.as_str().filter(|s| {
            let s = s.strip_prefix('-').unwrap_or(s);
            let (whole, fraction) = s.split_once('.').unwrap_or((s, "0"));
            digits(whole) && digits(fraction)
        });
        let number = number.and_then(|s| s.parse().ok());
        if number.is_none() {
            self.add(at, &format!("{v} is not a decimal string"));
        }
        number
    }

    /// Series `s`'s text under `key`; None where it has none, a problem where it's `required`, or
    /// where it isn't text, always one.
    fn text<'a>(&mut self, s: &'a Value, key: &str, at: &str, required: bool) -> Option<&'a str> {
        match &s[key] {
            Value::Null if required => self.add(at, &format!("no {key}")),
            Value::Null => {}
            Value::String(text) => return Some(text),
            _ => self.add(&format!("{at}.{key}"), "not a string"),
        }
        None
    }

    fn series(&mut self, s: &Value, at: &str, log: bool) {
        let id = self.text(s, "id", at, true);
        let plain = |c: char| c.is_ascii_alphanumeric();
        if let Some(id) = id
            && !(id.starts_with(plain) && id.chars().all(|c| plain(c) || "._-".contains(c)))
        {
            let what = format!("{} is not letters, digits, \".\", \"_\" and \"-\"", s["id"]);
            self.add(&format!("{at}.id"), &what);
        }
        self.text(s, "name", at, true);
        let colour = self.text(s, "colour", at, true);
        if colour.is_some_and(|c| !c.is_empty() && !series_token(c)) {
            let what = format!("{} is not a series token name", s["colour"]);
            self.add(&format!("{at}.colour"), &what);
        }
        if !s["fails"].is_null() && s["fails"] != "mark" {
            let what = format!("{} is not \"mark\"", s["fails"]);
            self.add(&format!("{at}.fails"), &what);
        }
        for (i, p) in list(&s["points"]).enumerate() {
            self.point(p, &format!("{at}.points[{i}]"), log);
        }
        self.text(s, "short", at, false);
        self.one_of(&s["pattern"], &PATTERNS, &format!("{at}.pattern"));
        self.one_of(&s["marker"], &MARKERS, &format!("{at}.marker"));
    }

    fn point(&mut self, p: &Value, at: &str, log: bool) {
        let value = self.decimal(&p["value"], &format!("{at}.value"));
        if log && value.is_some_and(|v| v <= 0.0) {
            self.add(&format!("{at}.value"), LOG);
        }
        if !p["verdict"].is_null() && p["verdict"] != "wrong" {
            let what = format!("{} is not \"wrong\"", p["verdict"]);
            self.add(&format!("{at}.verdict"), &what);
        }
        let partial = &p["partial"];
        if !partial.is_null() {
            let runs = |k: &str| partial[k].as_u64();
            if (runs("failed").zip(runs("of")))
                .is_some_and(|(failed, of)| failed >= 1 && failed < of)
            {
                self.decimal(&partial["value"], &format!("{at}.partial.value"));
            } else {
                self.add(
                    &format!("{at}.partial"),
                    "not { failed, of, value } with 1 <= failed < of",
                );
            }
        }
        for (i, end) in list(&p["range"]).enumerate() {
            self.decimal(end, &format!("{at}.range[{i}]"));
        }
    }
}

/// Whether `name` can follow `--series-` in a page's colours (web/src/tokens.ts).
fn series_token(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_lowercase())
        && (name.chars())
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// web/test/chart-recipe.test.ts holds the page's parser to the same table.
    #[test]
    fn a_chart_a_page_refuses_is_refused_in_its_words() {
        let table: Value =
            serde_json::from_str(include_str!("../../../../testdata/charts/refused.json")).unwrap();
        assert_eq!(refused(&table["chart"]), Vec::<String>::new());
        for case in list(&table["cases"]) {
            let mut chart = table["chart"].clone();
            for (at, value) in case["set"].as_object().unwrap() {
                let (parent, key) = at.rsplit_once('/').unwrap();
                match chart.pointer_mut(parent).unwrap() {
                    Value::Array(list) => list[key.parse::<usize>().unwrap()] = value.clone(),
                    Value::Object(o) if value.is_null() => drop(o.remove(key)),
                    Value::Object(o) => drop(o.insert(key.to_owned(), value.clone())),
                    other => panic!("{at}: {other} holds nothing"),
                }
            }
            assert_eq!(
                Value::from(refused(&chart)),
                case["problems"],
                "{}",
                case["set"]
            );
        }
    }
}
