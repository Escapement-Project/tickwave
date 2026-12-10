//! The stepper's rules, as the web view's (`web/src/annotations.ts`), both held to
//! testdata/view/steps.json: the kinds to choose from, one kind's annotations in the order the
//! stepper goes through them, where a step goes, the annotation that names a selected decoded item,
//! and the count. A list is the annotations in sidecar order, the aliases a decode resolves spliced
//! in at their places, a pending one as a point at its anchor.

use std::borrow::Borrow;
use std::collections::HashSet;
use std::ops::Range;

use escapement_tickwave_egui::Step;
use escapement_tickwave_egui::view::format::annotations::Annotation;
use escapement_tickwave_egui::view::readouts::format_count;

/// What the stepper reads of an annotation.
#[derive(Clone, Debug)]
pub struct Mark {
    pub id: String,
    pub kind: Option<String>,
    /// The `ref`: the generated annotation, or decoded item, this one names.
    pub target: Option<String>,
    pub start: i64,
    pub end: Option<i64>,
}

impl From<&Annotation> for Mark {
    fn from(a: &Annotation) -> Self {
        Self {
            id: a.id.clone(),
            kind: a.kind.clone(),
            target: a.target.clone(),
            start: a.start,
            end: a.end,
        }
    }
}

/// The kinds of `list`, each once where it first comes; then, where a decoded item is selected,
/// its kind, which the stepper steps through apart.
pub fn kinds<M: Borrow<Mark>>(list: &[M], item: Option<&str>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out: Vec<String> = (list.iter())
        .filter_map(|m| m.borrow().kind.as_deref())
        .filter(|k| seen.insert(*k))
        .map(str::to_owned)
        .collect();
    out.extend(item.map(str::to_owned));
    out
}

/// The places in `list` of the annotations of `kind`, in the order the stepper goes through them:
/// by start, the longer first, a point as long as nothing, then in sidecar order. A generated
/// annotation a hand-written one names (`ref`) is left out: it steps as the hand-written one.
pub fn of_kind<M: Borrow<Mark>>(list: &[M], kind: &str) -> Vec<usize> {
    let named: HashSet<&str> = (list.iter())
        .filter_map(|m| m.borrow().target.as_deref())
        .collect();
    let mut out: Vec<usize> = (0..list.len())
        .filter(|&i| {
            let m = list[i].borrow();
            m.kind.as_deref() == Some(kind) && !named.contains(m.id.as_str())
        })
        .collect();
    out.sort_by_key(|&i| {
        let m = list[i].borrow();
        (m.start, std::cmp::Reverse(m.end.unwrap_or(m.start)))
    });
    out
}

/// Where `step` goes in `steps` (from `of_kind`), `mark` giving the list's annotation at a place:
/// from place `at`; from none, next to the first that starts in `view` or after it and previous to
/// the last that starts before its end, so from the whole recording the first and the last. Held at
/// the ends; None where `steps` is empty.
pub fn step<'a>(
    mark: impl Fn(usize) -> &'a Mark,
    steps: &[usize],
    at: Option<usize>,
    view: &Range<i64>,
    step: Step,
) -> Option<usize> {
    let last = steps.len().checked_sub(1)?;
    let to = match (at, step) {
        (Some(at), Step::Next) => at + 1,
        (Some(at), Step::Previous) => at.saturating_sub(1),
        // `steps` goes by start, so the first at or after a tick is where those before it end.
        (None, Step::Next) => steps.partition_point(|&i| mark(i).start < view.start),
        (None, Step::Previous) => {
            let before = steps.partition_point(|&i| mark(i).start < view.end);
            before.saturating_sub(1)
        }
    };
    Some(to.min(last))
}

/// The place in `steps` of the annotation that names a selected decoded item, `mark` giving the
/// list's annotation at a place: its `ref` the item's citation, or its span the item's.
pub fn named<'a>(
    mark: impl Fn(usize) -> &'a Mark,
    steps: &[usize],
    citation: &str,
    span: &Range<i64>,
) -> Option<usize> {
    steps.iter().position(|&i| {
        let m = mark(i);
        m.target.as_deref() == Some(citation) || (m.start == span.start && m.end == Some(span.end))
    })
}

/// The count: "3 of 16" at place `at`, "– of 16" at none, thousands separated.
pub fn count(at: Option<usize>, total: usize) -> String {
    let place = at.map_or_else(|| "\u{2013}".into(), |p| format_count(p as i64 + 1));
    format!("{place} of {}", format_count(total as i64))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn mark(v: &Value) -> Mark {
        let text = |k: &str| v[k].as_str().map(str::to_owned);
        Mark {
            id: text("id").unwrap(),
            kind: text("kind"),
            target: text("ref"),
            start: v["start"].as_i64().unwrap(),
            end: v["end"].as_i64(),
        }
    }

    /// A row's call, its answer as the table writes it.
    fn call(name: &str, args: &Value) -> Value {
        let list: Vec<Mark> = (args["list"].as_array().into_iter().flatten())
            .map(mark)
            .collect();
        let kind = args["kind"].as_str().unwrap_or_default();
        let place = |v: &Value| v.as_u64().map(|p| p as usize);
        match name {
            "kinds" => json!(kinds(&list, args["item"].as_str())),
            "of_kind" => {
                let ids: Vec<&str> = (of_kind(&list, kind).into_iter())
                    .map(|i| list[i].id.as_str())
                    .collect();
                json!(ids)
            }
            "step" => {
                let view = args["view"][0].as_i64().unwrap()..args["view"][1].as_i64().unwrap();
                let way = match args["by"].as_i64() {
                    Some(1) => Step::Next,
                    _ => Step::Previous,
                };
                let steps = of_kind(&list, kind);
                json!(step(|i| &list[i], &steps, place(&args["at"]), &view, way))
            }
            "named" => {
                let item = &args["item"];
                let span = item["start"].as_i64().unwrap()..item["end"].as_i64().unwrap();
                let steps = of_kind(&list, kind);
                json!(named(
                    |i| &list[i],
                    &steps,
                    item["citation"].as_str().unwrap(),
                    &span
                ))
            }
            "count" => json!(count(
                place(&args["at"]),
                args["total"].as_u64().unwrap() as usize
            )),
            other => panic!("steps.json has no fn {other}"),
        }
    }

    /// The stepper's rules as testdata/view/steps.json gives them, which the web's are held to too.
    /// Answers are compared whole: a list, a place, a count's words.
    #[test]
    fn the_stepper_steps_as_the_shared_table_says() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/view/steps.json"
        );
        let table: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let (mut failures, mut rows) = (vec![], 0);
        for group in table["tests"].as_array().unwrap() {
            let name = group["name"].as_str().unwrap();
            for (i, row) in group["rows"].as_array().unwrap().iter().enumerate() {
                rows += 1;
                let got = call(row["fn"].as_str().unwrap(), &row["args"]);
                if got != row["expect"] {
                    failures.push(format!("{name} [{i}]: {got}, expected {}", row["expect"]));
                }
            }
        }
        assert!(rows > 0, "no rows");
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}
