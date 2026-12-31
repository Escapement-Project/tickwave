//! What a merge's Save takes from the merge's list and the view's shape: each recording's
//! alignment and channels, and the channels' units, moves and kept spans as `tickwave merge` reads
//! them; or why it can't be saved. The Open page saves a merge by the same rule
//! (site/merge-settings.ts), both held to testdata/view/merge-settings.json.

use escapement_tickwave_egui::two_clocks::Lie;
use escapement_tickwave_egui::view::format::mapping::Mapping;
use escapement_tickwave_egui::view::format::model::Ratio;
use escapement_tickwave_import::merge;

use crate::capture_words::setting_time;
use crate::merge::stretch_setting;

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
    /// How many times as long the view has its ticks, 1 where its clock runs as the others do.
    pub stretch: Ratio,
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

/// A recording's settings from the list: its move as a time and its stretch as a ratio, None where it
/// has none, and its channels taken, `[name in it, name in the merge]`, in the list's order.
#[derive(Debug, PartialEq, Eq)]
pub struct ChosenInput {
    pub align: Option<String>,
    pub stretch: Option<String>,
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

impl MergeChoice {
    /// As the merge takes them, with its defaults for the rest.
    pub fn settings(self) -> merge::Settings {
        merge::Settings {
            inputs: (self.inputs.into_iter())
                .map(|i| merge::InputSettings {
                    align: i.align,
                    stretch: i.stretch,
                    channels: (i.channels.into_iter())
                        .map(|(own, to)| (own, Some(to)))
                        .collect(),
                    ..merge::InputSettings::default()
                })
                .collect(),
            offsets: self.offsets,
            keeps: (self.keeps.into_iter())
                .map(|(name, from, to)| (name, Some(from), Some(to)))
                .collect(),
            units: self.units,
            // `carry` puts those on the first recording there, on the merge that Save wrote.
            hand_written: false,
            ..merge::Settings::default()
        }
    }
}

/// `n / d` to the nearest whole number, a half going up, as JavaScript's `Math.round` takes it,
/// held within an `i64`.
fn round(n: i128, d: i128) -> i64 {
    let r = n.saturating_mul(2).saturating_add(d).div_euclid(2 * d);
    r.clamp(i64::MIN.into(), i64::MAX.into()) as i64
}

/// `ticks` of something whose one tick spans `per` merged ticks, from a count of merged ticks.
fn back(merged: i64, per: Ratio) -> i64 {
    round(i128::from(merged) * i128::from(per.den()), per.num().into())
}

/// Where Save lands the ends of a merged channel's kept span: on its source's ticks, by way of its
/// recording's.
#[derive(Clone, Copy, Debug)]
pub struct Landing {
    /// The merged ticks one tick of its recording spans (`MergingInput::q`), and where they lie as the
    /// view reads them, which has the recording stretched.
    pub q: Ratio,
    pub read: Lie,
    /// Where its source's ticks lie in its recording, and in the merge as the view reads it.
    pub own: Mapping,
    pub merged: Mapping,
}

impl Landing {
    /// The merged tick of the source tick Save cuts at for an end at merged tick `t`: the setting
    /// gives the nearest tick of the recording, and the merge takes the first of the source's
    /// ticks at or past that.
    pub fn at(&self, t: i64) -> i64 {
        self.merged
            .axis_saturating(self.own.first_at(back(self.read.tick(t), self.q)))
    }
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
            Some((own, step)) => {
                let stretch = inputs.get(r.input).map_or(Ratio::ONE, |i| i.stretch);
                let ticks = (i128::from(r.offset) * i128::from(step.den()))
                    .saturating_mul(stretch.den().into());
                let ticks = round(ticks, i128::from(step.num()) * i128::from(stretch.num()));
                offsets.push((to.to_owned(), setting_time(ticks, own)))
            }
            None => offsets.push((to.to_owned(), setting_time(r.offset, timebase))),
        }
        if let (Some((from, until)), Some(input)) = (r.keep, inputs.get(r.input)) {
            let own = |t: i64| setting_time(back(t, input.q), input.timebase);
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
                align: (i.align != 0).then(|| setting_time(i.align, timebase)),
                stretch: stretch_setting(i.stretch),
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

    /// Every row of testdata/view/merge-settings.json: its group's name, its place there, and the
    /// row.
    fn rows() -> Vec<(String, usize, Value)> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../testdata/view/merge-settings.json");
        let table: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let mut out = Vec::new();
        for group in table["tests"].as_array().unwrap() {
            for (i, row) in group["rows"].as_array().unwrap().iter().enumerate() {
                assert_eq!(row["fn"], "merge_settings");
                out.push((group["name"].as_str().unwrap().to_owned(), i, row.clone()));
            }
        }
        out
    }

    /// What `merge_settings` gives the row's arguments.
    fn chosen(a: &Value) -> Result<MergeChoice, String> {
        let inputs: Vec<MergingInput> = (a["inputs"].as_array().unwrap().iter())
            .map(|i| MergingInput {
                name: i["name"].as_str().unwrap(),
                timebase: ratio(&i["timebase"]),
                q: ratio(&i["q"]),
                align: i["align"].as_i64().unwrap(),
                stretch: i.get("stretch").map_or(Ratio::ONE, ratio),
            })
            .collect();
        let rows: Vec<MergingRow> = (a["rows"].as_array().unwrap().iter())
            .map(|r| MergingRow {
                key: r["key"].as_str().unwrap(),
                input: r["input"].as_u64().unwrap() as usize,
                own: r["own"].as_str().unwrap(),
                unit: r["unit"].as_str(),
                source: (!r["source"].is_null())
                    .then(|| (ratio(&r["source"]["timebase"]), ratio(&r["source"]["step"]))),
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
        merge_settings(&inputs, ratio(&a["timebase"]), &rows)
    }

    /// Every row of testdata/view/merge-settings.json, which site/merge-settings.ts is held to
    /// too.
    #[test]
    fn a_merge_saves_what_the_open_page_saves() {
        let rows = rows();
        let mut failures = Vec::new();
        for (group, i, row) in &rows {
            let got = match chosen(&row["args"]) {
                Ok(c) => json!({
                    "inputs": (c.inputs.iter())
                        .map(|i| json!({"align": i.align, "stretch": i.stretch, "channels": i.channels}))
                        .collect::<Vec<_>>(),
                    "units": c.units,
                    "offsets": c.offsets,
                    "keeps": c.keeps,
                }),
                Err(say) => json!(say),
            };
            if got != row["expect"] {
                failures.push(format!("{group} [{i}]: {got}"));
            }
        }
        assert!(rows.len() >= 25, "{} rows", rows.len());
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// Each row's settings, where its recordings are web/fixtures' (`name (2)` a second copy) and
    /// hold its channels, given to import's merge of those recordings: the merge, which holds a
    /// move to within 0.01 of its source's tick and an alignment to within 0.01 of the merged
    /// one, takes every one, at the row's merged timebase.
    #[test]
    fn the_merge_takes_every_rows_settings() {
        let (mut merged, mut failures) = (0, Vec::new());
        for (group, i, row) in rows() {
            let a = &row["args"];
            let Ok(choice) = chosen(a) else {
                continue;
            };
            let files: Vec<(PathBuf, String)> = (a["inputs"].as_array().unwrap().iter())
                .map(|i| {
                    let name = i["name"].as_str().unwrap();
                    let file = name.strip_suffix(" (2)").unwrap_or(name);
                    let stem = file.strip_suffix(".tickwave").unwrap_or(file).to_owned();
                    (crate::testing::fixture(file), stem)
                })
                .collect();
            if files.iter().any(|(f, _)| !f.exists()) {
                continue;
            }
            let open = || -> Result<Vec<merge::Input>, merge::Error> {
                (files.iter())
                    .map(|(f, stem)| {
                        let bytes = std::fs::read(f).unwrap();
                        merge::Input::read(std::sync::Arc::new(bytes), stem.clone())
                    })
                    .collect()
            };
            let held = (choice.inputs.iter().zip(open().unwrap())).all(|(i, input)| {
                let r = &input.recording;
                let names: Vec<&str> = (r.channels.iter().map(|c| c.name.as_str()))
                    .chain(r.derived.iter().map(|d| d.name.as_str()))
                    .collect();
                i.channels
                    .iter()
                    .all(|(own, _)| names.contains(&own.as_str()))
            });
            if !held {
                continue;
            }
            let settings = merge::Settings {
                level: 1,
                stem: "m".into(),
                ..choice.settings()
            };
            let mut out = std::io::Cursor::new(Vec::new());
            match merge::merge(&open, &settings, &Quiet, &mut out) {
                Ok(m) if m.header.timebase == ratio(&a["timebase"]) => merged += 1,
                Ok(m) => failures.push(format!("{group} [{i}]: at {:?}", m.header.timebase)),
                Err(e) => failures.push(format!("{group} [{i}]: {e}")),
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
        assert!(merged >= 14, "{merged} rows merged");
    }

    struct Quiet;

    impl escapement_tickwave_import::convert::Progress for Quiet {
        fn start(
            &self,
            _: escapement_tickwave_import::convert::Pass<'_>,
            _: u64,
        ) -> escapement_tickwave_import::convert::Step {
            std::sync::Arc::new(|_| {})
        }
    }
}
