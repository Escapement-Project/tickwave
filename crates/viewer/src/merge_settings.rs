//! What a merge's Save takes from the merge's list and the view's shape: each recording's
//! alignment and channels, and the channels' units, moves and kept spans as `tickwave merge` reads
//! them; or why it can't be saved. The Open page saves a merge by the same rule
//! (site/merge-settings.ts), both held to testdata/view/merge-settings.json.

use escapement_tickwave_egui::view::format::model::Ratio;

use crate::capture_words::time_of;

/// A recording being merged.
pub struct MergingInput<'a> {
    /// As the merge names it, unique among the recordings.
    pub name: &'a str,
    /// Its own ticks a second.
    pub timebase: Ratio,
    /// The merged ticks one tick of its own spans: whole, or a fraction where the merged axis is
    /// the fastest rate rather than a multiple of them all.
    pub q: Ratio,
    /// How far the view moves it, in merged ticks.
    pub align: i64,
}

/// A channel's row of the merge's list.
pub struct MergingRow<'a> {
    /// Its name in the merge, which keys its row.
    pub key: &'a str,
    /// Its recording, by its place among them, and its name there.
    pub input: usize,
    pub own: &'a str,
    /// Its unit in the merge where it is analog, empty where it states none; None where it is
    /// digital.
    pub unit: Option<&'a str>,
    /// Its source's ticks a second, and the merged ticks one of them spans; None where the merge
    /// states no sources.
    pub source: Option<(Ratio, Ratio)>,
    /// The row's fields as typed: Take, Name and Unit.
    pub take: bool,
    pub name: &'a str,
    pub typed_unit: &'a str,
    /// The view's move of it, and the span of it kept, in merged ticks.
    pub offset: i64,
    pub keep: Option<(i64, i64)>,
}

/// A recording's settings from the list: its move as a time, None where it doesn't move, and its
/// channels taken, `[name in it, name in the merge]`, in the list's order.
#[derive(Debug, PartialEq, Eq)]
pub struct ChosenInput {
    pub align: Option<String>,
    pub channels: Vec<(String, String)>,
}

/// A merge's settings from its list.
#[derive(Debug, PartialEq, Eq)]
pub struct MergeChoice {
    /// Each recording's, in the recordings' order.
    pub inputs: Vec<ChosenInput>,
    /// `[name, unit]`: an analog channel's unit, where the typed one differs from its own.
    pub units: Vec<(String, String)>,
    /// `[name, time]`: a channel's move, in its source's own ticks, the nearest one.
    pub offsets: Vec<(String, String)>,
    /// `[name, from, to]`: the span of a channel kept, in its recording's own ticks, the nearest.
    pub keeps: Vec<(String, String, String)>,
}

/// `n / d` to the nearest whole number, a half going up, as JavaScript's `Math.round` takes it,
/// held within an `i64`.
fn round(n: i128, d: u64) -> i64 {
    let d = i128::from(d);
    let r = (2 * n + d).div_euclid(2 * d);
    r.clamp(i64::MIN.into(), i64::MAX.into()) as i64
}

/// `ticks` of something whose one tick spans `per` merged ticks, from a count of merged ticks.
fn back(merged: i64, per: Ratio) -> i64 {
    round(i128::from(merged) * i128::from(per.den()), per.num())
}

/// The settings `rows`, in the list's order, give a merge of `inputs` at `timebase`, merged ticks a
/// second; or what is wrong with them.
pub fn merge_settings(
    inputs: &[MergingInput],
    timebase: Ratio,
    rows: &[MergingRow],
) -> Result<MergeChoice, String> {
    let mut channels: Vec<Vec<(String, String)>> = inputs.iter().map(|_| Vec::new()).collect();
    let mut names: Vec<String> = Vec::new();
    let (mut units, mut offsets, mut keeps) = (Vec::new(), Vec::new(), Vec::new());
    for r in rows.iter().filter(|r| r.take) {
        let to = r.name.trim();
        if to.is_empty() {
            return Err(format!("Give {} a name.", r.key));
        }
        let Some(taken) = channels.get_mut(r.input) else {
            continue;
        };
        taken.push((r.own.to_owned(), to.to_owned()));
        names.push(to.to_owned());
        let u = r.typed_unit.trim();
        if r.unit.is_some_and(|own| !u.is_empty() && u != own) {
            units.push((to.to_owned(), u.to_owned()));
        }
        match r.source {
            _ if r.offset == 0 => {}
            Some((own, step)) => offsets.push((to.to_owned(), time_of(back(r.offset, step), own))),
            None => offsets.push((to.to_owned(), time_of(r.offset, timebase))),
        }
        if let (Some((from, until)), Some(input)) = (r.keep, inputs.get(r.input)) {
            let own = |t: i64| time_of(back(t, input.q), input.timebase);
            keeps.push((to.to_owned(), own(from), own(until)));
        }
    }
    if let Some(empty) = channels.iter().position(Vec::is_empty) {
        return Err(format!(
            "Take at least one channel of {}, or remove it.",
            inputs[empty].name
        ));
    }
    let twice = (names.iter().enumerate()).find(|(i, n)| names[..*i].contains(n));
    if let Some((_, twice)) = twice {
        return Err(format!(
            "Two channels are named {twice}: each needs its own name."
        ));
    }
    Ok(MergeChoice {
        inputs: (inputs.iter().zip(channels))
            .map(|(i, channels)| ChosenInput {
                align: (i.align != 0).then(|| time_of(i.align, timebase)),
                channels,
            })
            .collect(),
        units,
        offsets,
        keeps,
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use serde_json::{Value, json};

    use super::*;

    fn ratio(v: &Value) -> Ratio {
        Ratio::new(v[0].as_u64().unwrap(), v[1].as_u64().unwrap()).unwrap()
    }

    /// Every row of testdata/view/merge-settings.json, which site/merge-settings.ts is held to
    /// too.
    #[test]
    fn a_merge_saves_what_the_open_page_saves() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../testdata/view/merge-settings.json");
        let table: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let (mut checked, mut failures) = (0, Vec::new());
        for group in table["tests"].as_array().unwrap() {
            for (i, row) in group["rows"].as_array().unwrap().iter().enumerate() {
                assert_eq!(row["fn"], "merge_settings");
                let a = &row["args"];
                let inputs: Vec<MergingInput> = (a["inputs"].as_array().unwrap().iter())
                    .map(|i| MergingInput {
                        name: i["name"].as_str().unwrap(),
                        timebase: ratio(&i["timebase"]),
                        q: ratio(&i["q"]),
                        align: i["align"].as_i64().unwrap(),
                    })
                    .collect();
                let rows: Vec<MergingRow> = (a["rows"].as_array().unwrap().iter())
                    .map(|r| MergingRow {
                        key: r["key"].as_str().unwrap(),
                        input: r["input"].as_u64().unwrap() as usize,
                        own: r["own"].as_str().unwrap(),
                        unit: r["unit"].as_str(),
                        source: (!r["source"].is_null()).then(|| {
                            (ratio(&r["source"]["timebase"]), ratio(&r["source"]["step"]))
                        }),
                        take: r["take"].as_bool().unwrap(),
                        name: r["name"].as_str().unwrap(),
                        typed_unit: r["typed_unit"].as_str().unwrap(),
                        offset: r["offset"].as_i64().unwrap(),
                        keep: (!r["keep"].is_null()).then(|| {
                            (
                                r["keep"][0].as_i64().unwrap(),
                                r["keep"][1].as_i64().unwrap(),
                            )
                        }),
                    })
                    .collect();
                let got = match merge_settings(&inputs, ratio(&a["timebase"]), &rows) {
                    Ok(c) => json!({
                        "inputs": (c.inputs.iter())
                            .map(|i| json!({"align": i.align, "channels": i.channels}))
                            .collect::<Vec<_>>(),
                        "units": c.units,
                        "offsets": c.offsets,
                        "keeps": c.keeps,
                    }),
                    Err(say) => json!(say),
                };
                if got != row["expect"] {
                    failures.push(format!("{} [{i}]: {got}", group["name"]));
                }
                checked += 1;
            }
        }
        assert!(checked >= 17, "{checked} rows");
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}
