//! Analog channels in one row (ANNOTATIONS.md, "Overlays") as a reader joins them and takes them apart:
//! what that makes of the sidecar's `[[overlay]]` tables. The web's (`web/src/one-row.ts`) is held to the
//! same table, testdata/view/one-row.json.

use escapement_tickwave_view::format::annotations::{Overlay, OverlayScale, OverlayTrace};
use escapement_tickwave_view::overlay::NEUTRAL;
use serde_json::{Map, Value, json};

use crate::persistence::colour_of;

/// The dashes of a fifth trace and those after it, in line widths: each unlike the others, and unlike
/// those that a view gives the second to the fourth.
pub(crate) const FURTHER: [&[f64]; 6] = [
    &[1.0, 3.0],
    &[6.0, 3.0],
    &[8.0, 2.0, 1.0, 2.0],
    &[2.0, 2.0],
    &[5.0, 1.0, 1.0, 1.0],
    &[10.0, 5.0],
];

/// A change to an `[[overlay]]` table, as the sidecar's editor takes it (`Op::Overlay`).
#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    /// The channels of the table's traces, in order; None for a new table.
    pub of: Option<Vec<String>>,
    pub fields: Map<String, Value>,
}

/// The tables as they are, and each channel's unit, None where it isn't known.
#[derive(Clone, Copy)]
pub struct Rows<'a> {
    pub overlays: &'a [Overlay],
    pub unit: &'a dyn Fn(&str) -> Option<&'a str>,
}

impl Rows<'_> {
    fn holding(&self, channel: &str) -> Option<&Overlay> {
        let holds = |o: &&Overlay| o.traces.iter().any(|t| t.channel == channel);
        self.overlays.iter().find(holds)
    }

    /// The row of channel `from` let go on that of channel `onto`: its traces go after those there.
    pub fn join(&self, from: &str, onto: &str) -> Vec<Edit> {
        let (there, moved) = (self.holding(onto), self.holding(from));
        let same = |a: &Overlay| moved.is_some_and(|b| std::ptr::eq(a, b));
        if from == onto || there.is_some_and(same) {
            return Vec::new();
        }
        let traces = |o: Option<&Overlay>, channel: &str| match o {
            Some(o) => o.traces.iter().map(written).collect(),
            None => vec![alone(channel)],
        };
        let mut all: Vec<Map<String, Value>> = traces(there, onto);
        for mut trace in traces(moved, from) {
            let taken = |dash: &Value| all.iter().any(|t| t.get("dash") == Some(dash));
            // Two of one dash would look alike.
            if trace.get("dash").is_some_and(taken) {
                trace.remove("dash");
            }
            if all.len() > NEUTRAL.len() && !trace.contains_key("dash") {
                let free = FURTHER.map(dashed).into_iter().find(|dash| !taken(dash));
                let dash = free.unwrap_or_else(|| dashed(FURTHER[all.len() % FURTHER.len()]));
                trace.insert("dash".into(), dash);
            }
            all.push(trace);
        }
        let gone = moved.map(|o| Edit {
            of: Some(channels(o)),
            fields: Map::from_iter([("traces".into(), json!([]))]),
        });
        (gone.into_iter())
            .chain([self.changed(there, all)])
            .collect()
    }

    /// `channel` taken out of the row it shares.
    pub fn split(&self, channel: &str) -> Option<Edit> {
        let there = self.holding(channel)?;
        let others = there.traces.iter().filter(|t| t.channel != channel);
        let others: Vec<_> = others.map(written).collect();
        Some(match others.len() {
            0 | 1 => Edit {
                of: Some(channels(there)),
                fields: Map::from_iter([("traces".into(), json!([]))]),
            },
            _ => self.changed(Some(there), others),
        })
    }

    /// The tables `to` in place of those there are: one that is in both stays as it is.
    pub fn replaced(&self, to: &[Overlay]) -> Vec<Edit> {
        let gone = self.overlays.iter().filter(|o| !to.contains(o));
        let new = to.iter().filter(|o| !self.overlays.contains(o));
        let taken_out = gone.map(|o| Edit {
            of: Some(channels(o)),
            fields: Map::from_iter([("traces".into(), json!([]))]),
        });
        let put_in = new.map(|o| {
            let traces: Vec<_> = o.traces.iter().map(written).collect();
            let fields = [
                ("label".into(), json!(o.label)),
                ("scale".into(), json!(o.scale)),
                ("traces".into(), json!(traces)),
            ];
            Edit {
                of: None,
                fields: Map::from_iter(fields),
            }
        });
        taken_out.chain(put_in).collect()
    }

    /// The table `was`, or a new one, with `traces`. One unit is on one scale, and several have one each,
    /// but a row that had a scale for each trace of one unit keeps that.
    fn changed(&self, was: Option<&Overlay>, traces: Vec<Map<String, Value>>) -> Edit {
        let one_unit = |channels: &[&str]| {
            let units: Vec<_> = channels.iter().map(|c| (self.unit)(c)).collect();
            units.iter().all(|u| u.is_some() && *u == units[0])
        };
        let name = |t: &Map<String, Value>| t["channel"].as_str().unwrap_or("").to_owned();
        let now: Vec<String> = traces.iter().map(name).collect();
        let now: Vec<&str> = now.iter().map(String::as_str).collect();
        let kept = was.is_some_and(|o| {
            let had: Vec<&str> = o.traces.iter().map(|t| t.channel.as_str()).collect();
            o.scale == OverlayScale::Own && one_unit(&had)
        });
        let scale = match one_unit(&now) && !kept {
            true => "shared",
            false => "own",
        };
        let fields = [
            ("scale".into(), scale.into()),
            ("traces".into(), json!(traces)),
        ];
        Edit {
            of: was.map(channels),
            fields: Map::from_iter(fields),
        }
    }
}

fn channels(o: &Overlay) -> Vec<String> {
    o.traces.iter().map(|t| t.channel.clone()).collect()
}

fn alone(channel: &str) -> Map<String, Value> {
    Map::from_iter([("channel".into(), channel.into())])
}

/// A trace as its table writes it.
fn written(t: &OverlayTrace) -> Map<String, Value> {
    let mut out = alone(&t.channel);
    if let Some(series) = &t.series {
        out.insert("series".into(), json!(series));
    }
    if let Some(c) = &t.colour {
        out.insert("colour".into(), colour_of(c));
    }
    if let Some(dash) = &t.dash {
        out.insert("dash".into(), dashed(dash));
    }
    out
}

/// `widths` as a file writes them, 2 rather than 2.0.
fn dashed(widths: &[f64]) -> Value {
    let number = |w: &f64| match w.fract() == 0.0 {
        true => json!(*w as i64),
        false => json!(w),
    };
    widths.iter().map(number).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overlays(case: &Value) -> Vec<Overlay> {
        let whole = |trace: &Value| match trace.as_str() {
            Some(name) => json!({"channel": name}),
            None => trace.clone(),
        };
        let of = |o: &Value| {
            let traces: Vec<Value> = o["traces"].as_array().unwrap().iter().map(whole).collect();
            let table = json!({"label": null, "scale": o["scale"], "traces": traces});
            serde_json::from_value(table).unwrap()
        };
        case["overlays"]
            .as_array()
            .unwrap()
            .iter()
            .map(of)
            .collect()
    }

    #[test]
    fn rows_join_and_come_apart_as_the_shared_table_has_it() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/view/one-row.json"
        );
        let table: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        for case in table["cases"].as_array().unwrap() {
            let overlays = overlays(case);
            let rows = Rows {
                overlays: &overlays,
                unit: &|c| case["units"][c].as_str(),
            };
            let edits: Vec<Edit> = match case["join"].as_array() {
                Some(of) => rows.join(of[0].as_str().unwrap(), of[1].as_str().unwrap()),
                None => Vec::from_iter(rows.split(case["split"].as_str().unwrap())),
            };
            let said = edits
                .iter()
                .map(|e| json!({"of": e.of, "fields": e.fields}));
            assert_eq!(said.collect::<Value>(), case["expect"], "{}", case["name"]);
        }
    }

    /// A table that both have stays as it is, the others go, and one that is new has all it says.
    #[test]
    fn tables_give_way_to_others_but_for_those_in_both() {
        let of = |table: Value| -> Overlay { serde_json::from_value(table).unwrap() };
        let [gone, both] = [["A", "B"], ["C", "D"]].map(|[a, b]| {
            let traces = json!([{"channel": a}, {"channel": b}]);
            of(json!({"label": null, "scale": "shared", "traces": traces}))
        });
        let traces =
            json!([{"channel": "B", "series": "verge"}, {"channel": "A", "dash": [2, 1.5]}]);
        let new = json!({"label": "Load", "scale": "own", "traces": traces});
        let rows = Rows {
            overlays: &[gone, both.clone()],
            unit: &|_| None,
        };
        let edits = rows.replaced(&[both, of(new.clone())]);
        let said = edits.iter().map(|e| json!([e.of, e.fields]));
        let expect = json!([[["A", "B"], {"traces": []}], [null, new]]);
        assert_eq!(said.collect::<Value>(), expect);
    }
}
