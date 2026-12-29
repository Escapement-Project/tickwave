//! The analyses a sidecar runs over its recording (ANNOTATIONS.md, "Decoding"): the hand-written
//! file's `[[decode]]` tables, each held to its fields, to the recording's channels and to the
//! other tables. Nothing here knows a decoder: a reader checks the decoder, its inputs' names and
//! its settings when it binds the analysis.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What the check says of a `[[decode]]` table whose id a generator of the sidecar has as its
/// name.
pub fn generator_named(id: &str) -> String {
    format!("decode {id:?}: a generator in the sidecar has this name")
}

/// A `[[decode]]` table's keys.
pub(crate) const KEYS: [&str; 6] = ["id", "decoder", "version", "label", "inputs", "settings"];

/// The most `[[decode]]` tables a file holds.
pub const ANALYSES_AT_MOST: usize = 64;

/// An analysis as its `[[decode]]` table gives it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Analysis {
    /// Its name, which citations of its items start with.
    pub id: String,
    pub decoder: String,
    /// The decoder's major version.
    pub version: u32,
    /// The name its track shows; None for the decoder's.
    pub label: Option<String>,
    /// What each input reads, by the decoder's name for the input.
    pub inputs: BTreeMap<String, Input>,
    /// The decoder's settings by name, as the file gives them.
    pub settings: serde_json::Map<String, Value>,
}

/// What an analysis's input reads: a channel, or another analysis's output. In JSON, as the file
/// gives it: `"SWCLK"`, or `{"analysis": "swd"}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Input {
    /// A channel of the recording, by its name.
    Channel(String),
    /// Another analysis's output, by its id.
    Analysis { analysis: String },
}

/// A file's `[[decode]]` tables, read.
#[derive(Debug, Default)]
pub(crate) struct Read {
    /// The tables that hold to the rules, in the file's order.
    pub kept: Vec<Analysis>,
    /// The id each table read gives, kept or not, but a generator's name: a `ref` whose first
    /// segment is one of them cites a decoded item. One that starts with a generator's name names
    /// its annotation still, so a table that takes the name loses no alias of the generator's.
    pub declared: BTreeSet<String>,
    /// Those of `declared` that no table kept gives.
    pub left_out: BTreeSet<String>,
    pub problems: Vec<String>,
}

/// Why `id` can't name an analysis, if it can't.
pub(super) fn check_id(id: &str) -> Option<&'static str> {
    if id.is_empty() {
        Some("an empty id")
    } else if id.contains(|c: char| c.is_whitespace() || c == '/' || c == '\\') {
        Some("an id holds no whitespace, '/' or '\\'")
    } else {
        None
    }
}

fn holds_null(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Array(a) => a.iter().any(holds_null),
        Value::Object(o) => o.values().any(holds_null),
        _ => false,
    }
}

/// One table, held to its own fields; every problem, each naming the table by its id, or by its
/// place among the tables, from 1, where it has none.
fn table(v: &Value, place: usize) -> Result<Analysis, Vec<String>> {
    let Some(fields) = v.as_object() else {
        return Err(vec![format!("decode {place} is not a table")]);
    };
    let named = match fields.get("id") {
        Some(Value::String(id)) if check_id(id).is_none() => Some(id.as_str()),
        _ => None,
    };
    let who = match named {
        Some(id) => format!("decode {id:?}"),
        None => format!("decode {place}"),
    };
    let mut problems = Vec::new();
    let mut problem = |what: String| problems.push(format!("{who}: {what}"));
    for key in fields.keys().filter(|k| !KEYS.contains(&k.as_str())) {
        problem(format!(
            "unknown field {key:?}; a [[decode]] table takes id, decoder, version, label, inputs \
             and settings"
        ));
    }
    match fields.get("id") {
        None => problem("has no id".into()),
        Some(Value::String(id)) => {
            if let Some(why) = check_id(id) {
                problem(format!("id {id:?}: {why}"));
            }
        }
        Some(_) => problem("id is not text".into()),
    }
    let decoder = match fields.get("decoder") {
        Some(Value::String(d)) => Some(d.clone()),
        Some(_) => {
            problem("decoder is not text".into());
            None
        }
        None => {
            problem("has no decoder".into());
            None
        }
    };
    let version = match fields.get("version").map(|v| v.as_u64().map(u32::try_from)) {
        Some(Some(Ok(v))) => Some(v),
        Some(_) => {
            problem(format!(
                "version is the decoder's major version, a whole number from 0 to {}",
                u32::MAX
            ));
            None
        }
        None => {
            problem("has no version".into());
            None
        }
    };
    let label = match fields.get("label") {
        None => None,
        Some(Value::String(l)) => Some(l.clone()),
        Some(_) => {
            problem("label is not text".into());
            None
        }
    };
    let mut inputs = BTreeMap::new();
    match fields.get("inputs") {
        Some(Value::Object(given)) => {
            for (name, v) in given {
                let input = match v {
                    Value::String(c) => Some(Input::Channel(c.clone())),
                    Value::Object(o) if o.len() == 1 => match o.get("analysis") {
                        Some(Value::String(a)) => Some(Input::Analysis {
                            analysis: a.clone(),
                        }),
                        _ => None,
                    },
                    _ => None,
                };
                match input {
                    Some(input) => {
                        inputs.insert(name.clone(), input);
                    }
                    None => problem(format!(
                        "input {name:?} is a channel's name or {{ analysis = \"<id>\" }}"
                    )),
                }
            }
        }
        Some(_) => problem("inputs is a table".into()),
        None => problem("has no inputs".into()),
    }
    let settings = match fields.get("settings") {
        None => serde_json::Map::new(),
        Some(Value::Object(s)) => {
            // TOML's nan and inf, which JSON writes as null: a table written again would lose them.
            for (name, _) in s.iter().filter(|(_, v)| holds_null(v)) {
                problem(format!("setting {name:?} holds a number that isn't finite"));
            }
            s.clone()
        }
        Some(_) => {
            problem("settings is a table".into());
            serde_json::Map::new()
        }
    };
    match (named, decoder, version) {
        (Some(id), Some(decoder), Some(version)) if problems.is_empty() => Ok(Analysis {
            id: id.to_owned(),
            decoder,
            version,
            label,
            inputs,
            settings,
        }),
        _ => Err(problems),
    }
}

/// The analyses an input of `a` reads.
fn upstreams(a: &Analysis) -> impl Iterator<Item = &str> {
    a.inputs.values().filter_map(|i| match i {
        Input::Analysis { analysis } => Some(analysis.as_str()),
        Input::Channel(_) => None,
    })
}

/// The shortest path from `own[from]` back to itself through what each analysis in `own` reads, as
/// their ids, `own[from]`'s at both ends; None where it is on no cycle.
fn cycle(from: usize, own: &[Analysis]) -> Option<Vec<&str>> {
    let place = |id: &str| own.iter().position(|a| a.id == id);
    // Breadth first: each analysis reached, with the place of the one that reads it.
    let mut reached: Vec<(usize, usize)> = vec![(from, from)];
    let mut next = 0;
    while let Some(&(at, _)) = reached.get(next) {
        next += 1;
        for up in upstreams(&own[at]) {
            let Some(up) = place(up) else { continue };
            if up == from {
                let mut path = vec![own[from].id.as_str()];
                let mut back = at;
                while back != from {
                    path.push(&own[back].id);
                    back = reached
                        .iter()
                        .find(|(r, _)| *r == back)
                        .map_or(from, |r| r.1);
                }
                path.push(&own[from].id);
                path.reverse();
                return Some(path);
            }
            if !reached.iter().any(|(r, _)| *r == up) {
                reached.push((up, at));
            }
        }
    }
    None
}

/// `tables`, the hand-written file's `[[decode]]` tables, held to the rules (ANNOTATIONS.md,
/// "Decoding"). `generators` are the names of the sidecar's generators, which no analysis takes,
/// and `channel` says whether the recording has a channel of a name. A table that breaks a rule is
/// left out, and so is each table that reads one left out, near or far: each is a problem naming
/// the table. Tables past `ANALYSES_AT_MOST` are not read, so the searches here are over a few.
pub(crate) fn read(
    tables: &[Value],
    generators: &[String],
    channel: impl Fn(&str) -> bool,
) -> Read {
    let mut problems = Vec::new();
    if tables.len() > ANALYSES_AT_MOST {
        problems.push(format!(
            "the TOML file holds {} [[decode]] tables, more than {ANALYSES_AT_MOST}",
            tables.len()
        ));
    }
    let tables = &tables[..tables.len().min(ANALYSES_AT_MOST)];
    let mut ids = BTreeSet::new();
    for id in tables.iter().filter_map(|t| t.get("id")?.as_str()) {
        ids.insert(id.to_owned());
    }
    // The tables that hold to their own rules, the first of an id given twice.
    let mut own: Vec<Analysis> = Vec::new();
    for (place, t) in tables.iter().enumerate() {
        let a = match table(t, place + 1) {
            Ok(a) => a,
            Err(found) => {
                problems.extend(found);
                continue;
            }
        };
        let who = format!("decode {:?}", a.id);
        let before = problems.len();
        if own.iter().any(|b| b.id == a.id) {
            problems.push(format!("{who}: id is used twice"));
        }
        if generators.contains(&a.id) {
            problems.push(generator_named(&a.id));
        }
        for (name, input) in &a.inputs {
            match input {
                Input::Channel(c) if !channel(c) => {
                    problems.push(format!("{who}: input {name:?}: no channel {c:?}"));
                }
                Input::Analysis { analysis } if !ids.contains(analysis) => {
                    problems.push(format!(
                        "{who}: input {name:?}: no [[decode]] table is {analysis:?}"
                    ));
                }
                _ => {}
            }
        }
        if problems.len() == before {
            own.push(a);
        }
    }
    // Kept: each analysis whose inputs read only analyses kept, so none on a cycle.
    let mut kept = vec![false; own.len()];
    let is_kept = |kept: &[bool], id: &str| own.iter().zip(kept).any(|(a, &k)| k && a.id == id);
    loop {
        let mut more = false;
        for (i, a) in own.iter().enumerate() {
            if !kept[i] && upstreams(a).all(|up| is_kept(&kept, up)) {
                kept[i] = true;
                more = true;
            }
        }
        if !more {
            break;
        }
    }
    for (i, a) in own.iter().enumerate().filter(|&(i, _)| !kept[i]) {
        let who = format!("decode {:?}", a.id);
        problems.push(match cycle(i, &own) {
            Some(path) => format!(
                "{who}: the analyses read each other in a cycle, {}",
                path.join(" reads ")
            ),
            None => {
                let up = upstreams(a)
                    .find(|up| !is_kept(&kept, up))
                    .unwrap_or_default();
                format!("{who}: reads {up:?}, which is left out")
            }
        });
    }
    let kept: Vec<Analysis> = own
        .into_iter()
        .zip(kept)
        .filter_map(|(a, k)| k.then_some(a))
        .collect();
    let mut declared = BTreeSet::new();
    let mut left_out = BTreeSet::new();
    for id in ids.into_iter().filter(|id| !generators.contains(id)) {
        if !kept.iter().any(|a| a.id == id) {
            left_out.insert(id.clone());
        }
        declared.insert(id);
    }
    Read {
        kept,
        declared,
        left_out,
        problems,
    }
}
