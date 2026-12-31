//! The looks a role can take that a reader adds on a note's form (ANNOTATIONS.md, "Roles"). The web's
//! (`web/src/new-role.ts`) is held to the same table, testdata/view/new-role.json.

use escapement_tickwave_view::format::annotations::{Colour, Role};
use escapement_tickwave_view::overlay::{NEUTRAL, TOKEN_LINE};
use escapement_tickwave_words::{Marked, tr_mark};

use crate::one_row::FURTHER;

/// One of them.
#[derive(Clone, Debug, PartialEq)]
pub struct NewLook {
    /// What its colour is called.
    pub called: Marked,
    pub colour: Colour,
    /// (dash, gap) pairs in line widths; None for a solid line.
    pub dash: Option<Vec<f64>>,
}

/// The data colours of site/tokens.css, by day and by night: `--series-verge`, `--series-nxp` and
/// `--series-context`.
const COLOURS: [(Marked, &str, &str); 3] = [
    (tr_mark!("green"), "#0f8a6c", "#1aa384"),
    (tr_mark!("blue"), "#2a78d6", "#3987e5"),
    (tr_mark!("grey"), "#47525c", "#aab5be"),
];

/// `all` with those that are `taken` last.
fn last<T>(all: impl Iterator<Item = T>, taken: impl Fn(&T) -> bool) -> Vec<T> {
    let (mut taken, free): (Vec<T>, Vec<T>) = all.partition(taken);
    let mut all = free;
    all.append(&mut taken);
    all
}

/// The looks for a role beside `roles`: a line pattern of its own each, so that no two need their hue
/// to be told apart, in the colours by turns. What a role there has comes last, of either.
pub fn looks(roles: &[Role]) -> Vec<NewLook> {
    let colours = COLOURS.iter().map(|&(called, day, night)| {
        let (day, night) = (day.to_owned(), night.to_owned());
        (called, Colour { day, night })
    });
    let has = |colour: &Colour| roles.iter().any(|r| r.colour.as_ref() == Some(colour));
    let turns = last(colours, |(_, colour)| has(colour));
    // Those of the traces in one row.
    let neutral = NEUTRAL.map(|n| Some(n.fallback.iter().map(|px| px / TOKEN_LINE).collect()));
    let further = FURTHER.iter().map(|dash| Some(dash.to_vec()));
    let dashes = std::iter::once(None).chain(neutral).chain(further);
    let dashes = last(dashes, |dash: &Option<Vec<f64>>| {
        roles.iter().any(|r| r.dash == *dash)
    });
    (dashes.into_iter().zip(turns.iter().cycle()))
        .map(|(dash, (called, colour))| NewLook {
            called: *called,
            colour: colour.clone(),
            dash,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn the_looks_are_the_shared_tables() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/view/new-role.json"
        );
        let table: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let faces = |of: &Value| Colour {
            day: of["day"].as_str().unwrap().into(),
            night: of["night"].as_str().unwrap().into(),
        };
        let colours = table["colours"].as_array().unwrap();
        let there = COLOURS.map(
            |(called, day, night)| json!({"called": called.english(), "day": day, "night": night}),
        );
        assert_eq!(*colours, there);
        let role = |r: &Value| Role {
            name: r["name"].as_str().unwrap().into(),
            label: String::new(),
            colour: match &r["colour"] {
                Value::Null => None,
                Value::String(called) => colours.iter().find(|c| c["called"] == *called).map(faces),
                own => Some(faces(own)),
            },
            weight: 0.0,
            dash: serde_json::from_value(r["dash"].clone()).unwrap(),
        };
        for case in table["looks"].as_array().unwrap() {
            let roles: Vec<Role> = case["roles"].as_array().unwrap().iter().map(role).collect();
            let looks = looks(&roles);
            let said: Vec<(&str, Option<Vec<f64>>)> = looks
                .iter()
                .map(|l| (l.called.english(), l.dash.clone()))
                .collect();
            let expect = case["expect"].as_array().unwrap().iter().map(|l| {
                let dash = serde_json::from_value(l["dash"].clone()).unwrap();
                (l["called"].as_str().unwrap(), dash)
            });
            assert_eq!(said, expect.collect::<Vec<_>>(), "{}", case["name"]);
        }
    }
}
