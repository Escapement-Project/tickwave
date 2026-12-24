//! The notes made on a capture and its decoders, carried into the sidecar of the recording Save
//! writes from it, as the Open page carries them (site/carry.ts; testdata/view/carry.json).

use escapement_tickwave_egui::view::readouts::format_interval;
use escapement_tickwave_egui::view::time::{parse_time, to_ticks};
use escapement_tickwave_format::annotations::{Analysis, Input};
use escapement_tickwave_format::edit::{Fields, MeasureField};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::times::Time;

/// A hand-written note on the capture, with its ticks as the file holds them, unmoved.
#[derive(Clone, Debug)]
pub struct Note {
    pub fields: Fields,
    pub start: i64,
    pub end: Option<i64>,
    /// None, or none listed: every channel.
    pub channels: Option<Vec<String>>,
}

/// A capture channel as Save keeps it, all in the capture's ticks.
#[derive(Clone, Debug)]
pub struct Kept {
    /// Its name in the saved recording.
    pub name: String,
    pub moved: i64,
    /// The part of its own data kept, before the move.
    pub from: i64,
    pub to: i64,
}

/// A recording's ticks a second, its tick where its source's tick 0 lies, and the source's own time
/// there, in seconds, 0 where it states none.
#[derive(Clone, Copy, Debug)]
pub struct Axis {
    pub timebase: Ratio,
    pub origin: i64,
    pub begin_s: f64,
}

#[derive(Clone, Debug)]
pub struct Saved {
    /// The capture's channels Save keeps, by their names in the capture.
    pub channels: Vec<(String, Kept)>,
    /// The capture's axis, and the saved recording's with its length.
    pub from: Axis,
    pub to: Axis,
    pub length: i64,
}

impl Saved {
    fn kept(&self, channel: &str) -> Option<&Kept> {
        (self.channels.iter()).find_map(|(c, k)| (c == channel).then_some(k))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Carried {
    /// The notes for the saved recording's hand-written file, in their order.
    pub fields: Vec<Fields>,
    /// The decoders for its `[[decode]]` tables, reading the channels' new names, in their order.
    pub decode: Vec<Analysis>,
    /// Notes carried that lie outside what Save keeps of their channels.
    pub outside: usize,
    /// Left out: notes wholly outside the saved recording, notes on channels Save leaves out,
    /// notes naming a decoded item, and decoders reading a channel left out or a decoder that went.
    pub past: usize,
    pub unkept: usize,
    pub aliases: usize,
    pub decoders: usize,
}

/// Ticks `t` of timebase `from` as ticks of timebase `to`, exactly, rounded to the nearest with
/// halves away from zero. A tick past what the arithmetic holds is held at i64's ends.
pub fn rescale(t: i64, from: Ratio, to: Ratio) -> i64 {
    if from == to {
        return t;
    }
    let n = i128::from(t)
        .checked_mul(i128::from(to.num()))
        .and_then(|n| n.checked_mul(i128::from(from.den())));
    let d = i128::from(to.den()).checked_mul(i128::from(from.num()));
    let (Some(n), Some(d)) = (n, d) else {
        return if t < 0 { i64::MIN } else { i64::MAX };
    };
    let q = (2 * n.unsigned_abs() + d.unsigned_abs()) / (2 * d.unsigned_abs());
    let q = i128::try_from(q).unwrap_or(i128::MAX);
    let q = if n < 0 { -q } else { q };
    i64::try_from(q).unwrap_or(if q < 0 { i64::MIN } else { i64::MAX })
}

/// A time as the page's `timeText` writes it: a decimal with a unit where one reads back as the
/// same tick, else the tick count.
pub fn time_value(tick: i64, timebase: Ratio) -> Time {
    let text = format_interval(tick, timebase, Ratio::ONE).replace('\u{a0}', " ");
    let back = parse_time(&text).and_then(|spec| to_ticks(&spec, timebase));
    match back == Some(tick) {
        true => Time::Text(text),
        false => Time::Ticks(tick),
    }
}

/// `notes` and `tables` as the saved recording's sidecar holds them. A note on one channel moves
/// with it, and one on no channel or several keeps its time. Its channels take their new names, a
/// measure on a channel left out goes, and a span reaching past either end of the recording ends
/// there. A decoder stays while every channel it reads is kept and every decoder it reads stays.
pub fn carry(notes: &[Note], tables: &[Analysis], saved: &Saved) -> Carried {
    let (from, to) = (saved.from, saved.to);
    let ticks = |d: i64| rescale(d, from.timebase, to.timebase);
    // How many ticks after the saved recording's source tick 0 the capture's lies: Save starts a
    // Saleae export later without the channel that began first.
    let shift = ((from.begin_s - to.begin_s) * to.timebase.num() as f64 / to.timebase.den() as f64)
        .round() as i64;
    // The same source time: the capture's tick less its origin, at the saved recording's rate.
    let tick = |t: i64| {
        ticks(t.saturating_sub(from.origin))
            .saturating_add(shift)
            .saturating_add(to.origin)
    };
    let mut out = Carried::default();
    for n in notes {
        if n.fields.target.is_some() {
            out.aliases += 1;
            continue;
        }
        let on = n.channels.as_ref().filter(|c| !c.is_empty());
        let kept: Option<Vec<&Kept>> =
            on.map(|on| on.iter().filter_map(|c| saved.kept(c)).collect());
        if kept.as_ref().is_some_and(Vec::is_empty) {
            out.unkept += 1;
            continue;
        }
        let own = match (on, &kept) {
            (Some(on), Some(kept)) if on.len() == 1 => Some(kept[0]),
            _ => None,
        };
        let at = |t: i64| tick(t).saturating_add(own.map_or(0, |k| ticks(k.moved)));
        let mut start = at(n.start);
        let mut end = n.end.map(at);
        let past = match end {
            None => start < 0 || start >= saved.length,
            Some(end) => end <= 0 || start >= saved.length,
        };
        if past {
            out.past += 1;
            continue;
        }
        start = start.max(0);
        end = end.map(|end| end.min(saved.length));
        let last = end.unwrap_or(start.saturating_add(1));
        let span = |k: &Kept| {
            let d = ticks(k.moved);
            (tick(k.from).saturating_add(d), tick(k.to).saturating_add(d))
        };
        let inside = match &kept {
            Some(kept) => kept.iter().any(|k| {
                let (a, b) = span(k);
                start < b && last > a
            }),
            None => saved.channels.iter().any(|(_, k)| {
                let (a, b) = span(k);
                start < b && last > a
            }),
        };
        if !inside {
            out.outside += 1;
        }
        let f = &n.fields;
        let measure = (f.measure.as_ref()).and_then(|m| {
            saved.kept(&m.channel).map(|k| MeasureField {
                channel: k.name.clone(),
                what: m.what.clone(),
            })
        });
        out.fields.push(Fields {
            id: f.id.clone(),
            start: Some(time_value(start, to.timebase)),
            end: end.map(|end| time_value(end, to.timebase)),
            channels: kept.map(|kept| kept.iter().map(|k| k.name.clone()).collect()),
            label: f.label.clone(),
            kind: f.kind.clone(),
            text: f.text.clone(),
            paint: f.paint.clone(),
            measure,
            target: None,
        });
    }
    // Until nothing more goes: a decoder reading one that went goes too, wherever it is listed.
    let mut staying: Vec<&str> = tables.iter().map(|t| t.id.as_str()).collect();
    loop {
        let next: Vec<&str> = (tables.iter())
            .filter(|t| staying.contains(&t.id.as_str()))
            .filter(|t| {
                t.inputs.values().all(|i| match i {
                    Input::Channel(c) => saved.kept(c).is_some(),
                    Input::Analysis { analysis } => staying.contains(&analysis.as_str()),
                })
            })
            .map(|t| t.id.as_str())
            .collect();
        let changed = next.len() != staying.len();
        staying = next;
        if !changed {
            break;
        }
    }
    out.decode = (tables.iter())
        .filter(|t| staying.contains(&t.id.as_str()))
        .map(|t| {
            let mut t = t.clone();
            for input in t.inputs.values_mut() {
                if let Input::Channel(c) = input
                    && let Some(k) = saved.kept(c)
                {
                    *c = k.name.clone();
                }
            }
            t
        })
        .collect();
    out.decoders = tables.len() - out.decode.len();
    out
}

/// What Save says of the notes and decoders it carried, or None where there were none: into a new
/// sidecar, or for Save with its sidecar, `bundled`, into the sidecar it saved in the recording.
pub fn carried_text(c: &Carried, bundled: bool) -> Option<String> {
    let count = |k: usize, one: &str| format!("{k} {one}{}", if k == 1 { "" } else { "s" });
    let held: Vec<String> = [
        (!c.fields.is_empty()).then(|| count(c.fields.len(), "note")),
        (!c.decode.is_empty()).then(|| count(c.decode.len(), "decoder")),
    ]
    .into_iter()
    .flatten()
    .collect();
    let mut said = Vec::new();
    if !held.is_empty() {
        let outside = match c.outside {
            0 => String::new(),
            k => format!(", {k} outside what was kept"),
        };
        let sidecar = match bundled {
            true => "The sidecar saved in the recording",
            false => "The new sidecar",
        };
        said.push(format!(
            "{sidecar} holds {} from the capture{outside}.",
            held.join(" and ")
        ));
    }
    let left: Vec<String> = [
        (c.past > 0).then(|| format!("{} outside the recording", count(c.past, "note"))),
        (c.unkept > 0).then(|| format!("{} on channels not kept", count(c.unkept, "note"))),
        (c.aliases > 0).then(|| format!("{} naming a decoded item", count(c.aliases, "note"))),
        (c.decoders > 0).then(|| format!("{} on channels not kept", count(c.decoders, "decoder"))),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !left.is_empty() {
        said.push(format!("Left out: {}.", left.join(", ")));
    }
    (!said.is_empty()).then(|| said.join(" "))
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    fn ratio(v: &Value) -> Ratio {
        Ratio::new(v["num"].as_u64().unwrap(), v["den"].as_u64().unwrap()).unwrap()
    }

    fn axis(v: &Value) -> Axis {
        Axis {
            timebase: ratio(&v["timebase"]),
            origin: v["origin"].as_i64().unwrap(),
            begin_s: v["beginS"].as_f64().unwrap(),
        }
    }

    fn table() -> Value {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/view/carry.json"
        );
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    /// Every case of testdata/view/carry.json, which the page's carry.test.ts reads too: the notes
    /// and decoders carried, whole, the counts, and what Save, or Save with its sidecar, says.
    #[test]
    fn notes_carry_as_the_page_carries_them() {
        let table = table();
        let cases = table["cases"].as_array().unwrap();
        assert!(cases.len() >= 6, "{} cases", cases.len());
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let notes: Vec<Note> = (case["notes"].as_array().unwrap().iter())
                .map(|n| Note {
                    fields: serde_json::from_value(n["fields"].clone()).unwrap(),
                    start: n["start"].as_i64().unwrap(),
                    end: n["end"].as_i64(),
                    channels: serde_json::from_value(n["channels"].clone()).unwrap(),
                })
                .collect();
            let tables: Vec<Analysis> = serde_json::from_value(case["tables"].clone()).unwrap();
            let s = &case["saved"];
            let saved = Saved {
                channels: (s["channels"].as_array().unwrap().iter())
                    .map(|c| {
                        let k = &c[1];
                        (
                            c[0].as_str().unwrap().to_owned(),
                            Kept {
                                name: k["name"].as_str().unwrap().to_owned(),
                                moved: k["moved"].as_i64().unwrap(),
                                from: k["from"].as_i64().unwrap(),
                                to: k["to"].as_i64().unwrap(),
                            },
                        )
                    })
                    .collect(),
                from: axis(&s["from"]),
                to: axis(&s["to"]),
                length: s["to"]["length"].as_i64().unwrap(),
            };
            let carried = carry(&notes, &tables, &saved);
            let e = &case["expect"];
            let expected = Carried {
                fields: serde_json::from_value(e["fields"].clone()).unwrap(),
                decode: serde_json::from_value(e["decode"].clone()).unwrap(),
                outside: e["outside"].as_u64().unwrap() as usize,
                past: e["past"].as_u64().unwrap() as usize,
                unkept: e["unkept"].as_u64().unwrap() as usize,
                aliases: e["aliases"].as_u64().unwrap() as usize,
                decoders: e["decoders"].as_u64().unwrap() as usize,
            };
            assert_eq!(carried, expected, "{name}");
            let bundled = case["bundled"].as_bool().unwrap_or(false);
            assert_eq!(
                carried_text(&carried, bundled).as_deref(),
                e["said"].as_str(),
                "{name}"
            );
        }
    }

    #[test]
    fn a_tick_at_another_rate_is_the_nearest_exactly() {
        let table = table();
        let rows = table["rescale"].as_array().unwrap();
        assert!(rows.len() >= 3);
        for r in rows {
            let got = rescale(
                r["tick"].as_i64().unwrap(),
                ratio(&r["from"]),
                ratio(&r["to"]),
            );
            assert_eq!(Some(got), r["expect"].as_i64(), "{r}");
        }
    }
}
