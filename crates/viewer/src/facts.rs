//! What a recording is, as the Open page says it at a glance and under "All details"
//! (site/facts.ts): a label and a value a row, both held to testdata/view/facts.json.

use std::collections::BTreeMap;

use escapement_tickwave_egui::view::format::header::{Kept, Offset, RateOrigin, SourceHeader};
use escapement_tickwave_egui::view::format::mapping::{Mapping, axis_ratio};
use escapement_tickwave_egui::view::format::model::Ratio;
use escapement_tickwave_egui::view::readouts::{
    format_brief, format_bytes, format_interval, format_source_interval, format_tick,
};
use escapement_tickwave_egui::view::{ChannelKind, Recording};
use escapement_tickwave_words::{Marked, of, tr, tr_mark, tr_n};
use serde::{Deserialize, Serialize};

/// A recording as the details read it: what the web's `RecordingInfo` holds that `recordingFacts`
/// reads.
#[derive(Clone, Debug, PartialEq)]
pub struct Described {
    /// The file's or the address's name, which stands for a title it lacks.
    pub name: String,
    pub title: Option<String>,
    pub timebase: Ratio,
    pub length: i64,
    pub bytes: Option<u64>,
    pub channels: Vec<Channel>,
    pub sources: Vec<SourceHeader>,
    pub meta: BTreeMap<String, String>,
    pub content_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    pub name: String,
    pub kind: Kind,
    pub offset: Option<Offset>,
    pub kept: Option<Kept>,
    /// Where its source's ticks lie on the axis, for its kept span.
    pub map: Mapping,
    /// Its source's tick in the recording's ticks; None for a channel that names no source, which
    /// reads at the finest source's.
    pub step: Option<Ratio>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Digital,
    Analog { unit: String },
    Unavailable,
}

/// A source's tick in the recording's ticks at `timebase`, its `m`, as the web's `mOf` works it:
/// the source ticking at `rate`, stretched by `stretch`.
fn source_step(timebase: Ratio, stretch: Option<Ratio>, rate: Ratio) -> Option<Ratio> {
    axis_ratio(stretch.unwrap_or(Ratio::ONE), timebase, rate)
}

/// The finest of `sources`' ticks, each its stretch and rate, in the recording's ticks at
/// `timebase`, or the recording's own where it lists none: the web's `readingStep(info)`.
pub fn finest(timebase: Ratio, sources: impl Iterator<Item = (Option<Ratio>, Ratio)>) -> Ratio {
    sources
        .filter_map(|(stretch, rate)| source_step(timebase, stretch, rate))
        .reduce(|a, b| if b.less_than(a) { b } else { a })
        .unwrap_or(Ratio::ONE)
}

/// An object's entries in the order JavaScript gives them: keys that are array indices first,
/// ascending, then the rest in the order they were written, which a header's sorted map gives.
fn entries(map: &BTreeMap<String, String>) -> Vec<(String, String)> {
    let index = |k: &str| {
        let canonical = k == "0" || (!k.starts_with('0') && k.bytes().all(|b| b.is_ascii_digit()));
        canonical
            .then(|| k.parse::<u32>().ok().filter(|&n| n != u32::MAX))
            .flatten()
    };
    // Each index is a key's alone, so the indices sort unstably; the rest keep the map's order.
    let (mut out, rest): (Vec<_>, Vec<_>) = map.iter().partition(|(k, _)| index(k).is_some());
    out.sort_unstable_by_key(|(k, _)| index(k));
    (out.into_iter().chain(rest))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

fn owned(meta: &BTreeMap<String, String>) -> impl Iterator<Item = (Name, String)> {
    entries(meta).into_iter().map(|(k, v)| (Name::Key(k), v))
}

/// A channel as the details list it: its name, an analog one's unit, how it was moved and where
/// it holds its source's data, its header stating both in its source's ticks, `step` of the
/// recording's each.
fn channel_facts(c: &Channel, timebase: Ratio, step: Ratio) -> String {
    let mut notes: Vec<String> = match &c.kind {
        Kind::Analog { unit } => vec![tr!("analog").into(), unit.clone()],
        Kind::Unavailable => vec![tr!("unavailable to this version").into()],
        Kind::Digital => Vec::new(),
    };
    if let Some(offset) = &c.offset {
        let by = format_source_interval(offset.ticks.saturating_abs(), timebase, step);
        let kind = offset.kind.as_str();
        notes.push(match (offset.ticks > 0, kind) {
            (true, "delay") => tr!("moved {by} later for a known delay", by),
            (false, "delay") => tr!("moved {by} earlier for a known delay", by),
            (true, _) => tr!("moved {by} later ({kind})", by, kind),
            (false, _) => tr!("moved {by} earlier ({kind})", by, kind),
        });
    }
    if let Some(kept) = c.kept {
        let at = |k| format_interval(c.map.axis_saturating(k), timebase, step);
        notes.push(tr!(
            "source data from {from} to {to}",
            from = at(kept.from),
            to = at(kept.to)
        ));
    }
    match notes.is_empty() {
        true => c.name.clone(),
        false => format!("{} ({})", c.name, notes.join(", ")),
    }
}

/// `text`, where it says anything.
fn given(text: &Option<String>) -> Option<String> {
    text.clone().filter(|text| !text.is_empty())
}

/// A source's format by the name its captures go by; another keeps its own.
fn format_name(format: &str) -> &str {
    match format {
        "saleae-binary-0" | "saleae-binary-1" => tr!("a Saleae export"),
        "sigrok-sr" => tr!("a sigrok session"),
        "vcd" => tr!("a value change dump"),
        "csv" => tr!("a CSV table"),
        own => own,
    }
}

impl Described {
    /// The tick its times are read to, in the recording's.
    fn step(&self) -> Ratio {
        let sources = self.sources.iter().map(|s| (s.stretch, s.timebase));
        finest(self.timebase, sources)
    }

    /// Its title, or its file's name where it has none.
    pub fn called(&self) -> &str {
        let title = self.title.as_deref().filter(|t| !t.is_empty());
        title.unwrap_or(&self.name)
    }

    /// The capture its first source was converted from, and how many other sources it has.
    fn converted_from(&self) -> Option<String> {
        let (first, others) = self.sources.split_first()?;
        let mut from = format_name(first.format.as_str()).to_owned();
        if let Some((file, more)) = first.files.split_first() {
            from += &format!(": {file}");
            if !more.is_empty() {
                from = tr_n!(
                    more.len(),
                    "{file} and {n} more",
                    file = from,
                    n = more.len()
                );
            }
        }
        if !others.is_empty() {
            from = tr_n!(
                others.len(),
                "{from}, and {n} other source",
                "{from}, and {n} other sources",
                from,
                n = others.len()
            );
        }
        Some(from)
    }
}

/// A row's label: the viewer's own words, said as they are shown, or a name shown as it is, such
/// as a key of the recording's metadata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Name {
    Ours(Marked),
    Key(String),
}

impl Name {
    pub fn said(&self) -> &str {
        match self {
            Name::Ours(words) => of(*words),
            Name::Key(name) => name,
        }
    }
}

/// What the recording is, at a glance: `notes` is how many it has, in words.
pub fn brief(d: &Described, notes: &str) -> Vec<(Name, String)> {
    let step = d.step();
    let count = |is: fn(&Kind) -> bool| d.channels.iter().filter(|c| is(&c.kind)).count();
    let digital = count(|kind| matches!(kind, Kind::Digital));
    let analog = count(|kind| matches!(kind, Kind::Analog { .. }));
    let unavailable = count(|kind| matches!(kind, Kind::Unavailable));
    let kinds = [
        (digital > 0).then(|| tr_n!(digital, "{n} digital", n = digital)),
        (analog > 0).then(|| tr_n!(analog, "{n} analog", n = analog)),
        (unavailable > 0).then(|| tr_n!(unavailable, "{n} unavailable", n = unavailable)),
    ];
    let kinds: Vec<String> = kinds.into_iter().flatten().collect();
    let or_none = |says: &str, none: &str| match says == none {
        true => tr!("none").to_owned(),
        false => says.to_owned(),
    };
    let mut rows = vec![
        (
            tr_mark!("Length"),
            format_interval(d.length, d.timebase, step),
        ),
        (tr_mark!("Channels"), or_none(&kinds.join(", "), "")),
        (tr_mark!("Notes"), or_none(notes, "0")),
        (tr_mark!("Resolution"), format_tick(d.timebase, step)),
    ];
    let made_by = d.sources.first().and_then(|s| given(&s.converter));
    rows.extend(made_by.map(|by| (tr_mark!("Made by"), by)));
    rows.extend(
        d.converted_from()
            .map(|from| (tr_mark!("Converted from"), from)),
    );
    rows.extend(d.content_id.clone().map(|id| (tr_mark!("Content id"), id)));
    (rows.into_iter())
        .map(|(label, value)| (Name::Ours(label), value))
        .collect()
}

/// The recording's details, a label and a value a row.
pub fn rows(d: &Described) -> Vec<(Name, String)> {
    let step = d.step();
    let channels: Vec<String> = (d.channels.iter())
        .map(|c| channel_facts(c, d.timebase, c.step.unwrap_or(step)))
        .collect();
    let mut rows = vec![
        (Name::Ours(tr_mark!("Recording")), d.called().to_owned()),
        (
            Name::Ours(tr_mark!("Length")),
            format_interval(d.length, d.timebase, step),
        ),
        (
            Name::Ours(tr_mark!("One tick")),
            format_tick(d.timebase, step),
        ),
        (Name::Ours(tr_mark!("Channels")), channels.join(", ")),
    ];
    if let Some(bytes) = d.bytes {
        rows.push((Name::Ours(tr_mark!("Size")), format_bytes(bytes)));
    }
    for s in &d.sources {
        let from: Vec<String> = (given(&s.title).into_iter())
            .chain([s.format.as_str().to_owned()])
            .chain(s.files.iter().cloned())
            .filter(|part| !part.is_empty())
            .collect();
        rows.push((Name::Ours(tr_mark!("From")), from.join(", ")));
        // A capture trimmed at its start: its own time where the recording's 0 is, by its own clock.
        let m = (s.origin < 0).then(|| source_step(d.timebase, s.stretch, s.timebase));
        if let Some(m) = m.flatten() {
            let into = Mapping::new(s.origin, 0, m).first_at(0);
            let into = format_interval(into, s.timebase, Ratio::ONE);
            rows.push((
                Name::Ours(tr_mark!("Starts")),
                tr!("{time} into the capture", time = into),
            ));
        }
        // A merged recording's source keeps the metadata of the recording it came from.
        rows.extend(owned(&s.meta));
        match s.rate {
            Some(RateOrigin::Inferred) => rows.push((
                Name::Ours(tr_mark!("Sample rate")),
                tr!("inferred from the edges").into(),
            )),
            Some(RateOrigin::Given) => rows.push((
                Name::Ours(tr_mark!("Sample rate")),
                tr!("given when it was converted").into(),
            )),
            None => {}
        }
        if let Some(converter) = given(&s.converter) {
            rows.push((Name::Ours(tr_mark!("Converted by")), converter));
        }
    }
    rows.extend(owned(&d.meta));
    if let Some(id) = &d.content_id {
        rows.push((Name::Ours(tr_mark!("Content id")), id.clone()));
    }
    rows
}

/// How long a recording is and how many channels it has, as the lists of recordings say it.
#[derive(Serialize, Deserialize)]
pub struct Brief {
    length: String,
    channels: usize,
}

impl Brief {
    pub fn of(r: &Recording) -> Self {
        let sources = r.sources().iter().map(|s| (s.stretch, s.timebase));
        Self {
            length: format_brief(r.length(), r.timebase(), finest(r.timebase(), sources)),
            channels: r.channels().len(),
        }
    }

    pub fn says(&self) -> String {
        tr_n!(
            self.channels,
            "{length}, {n} channel",
            "{length}, {n} channels",
            length = self.length,
            n = self.channels
        )
    }
}

/// `r` as the details read it, `name` its file's or address's and `bytes` its size where known.
/// A derived channel reads as its first operand does where that one was moved or trimmed, as the
/// web's reader gives it; a channel this version can't read, as no more than its name.
pub fn describe(r: &Recording, name: &str, bytes: Option<u64>) -> Described {
    let channel = |c: usize| {
        let info = &r.channels()[c];
        let (kind, shaped) = match info.kind {
            ChannelKind::Digital => (Kind::Digital, Some(c)),
            ChannelKind::Analog => (
                Kind::Analog {
                    unit: info.unit.clone(),
                },
                Some(c),
            ),
            ChannelKind::Derived { operands } => (
                Kind::Analog {
                    unit: info.unit.clone(),
                },
                Some(operands.0),
            ),
            ChannelKind::Unavailable => (Kind::Unavailable, None),
        };
        let shaping = shaped.and_then(|s| r.shaping(s));
        let map = shaped.and_then(|s| r.mapping(s).ok());
        Channel {
            name: info.name.clone(),
            kind,
            offset: shaping.and_then(|s| s.offset.clone()),
            kept: shaping.and_then(|s| s.kept),
            map: map.unwrap_or(Mapping::IDENTITY),
            step: map.map(|m| m.m()),
        }
    };
    Described {
        name: name.to_owned(),
        title: r.title().map(str::to_owned),
        timebase: r.timebase(),
        length: r.length(),
        bytes,
        channels: (0..r.channels().len()).map(channel).collect(),
        sources: r.sources().to_vec(),
        meta: r.meta().clone(),
        content_id: r.content_id().map(|id| id.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use escapement_tickwave_egui::view::Cache;
    use escapement_tickwave_egui::view::format::header::SourceFormat;
    use serde_json::Value;

    use super::*;
    use crate::testing::fixture;

    fn ratio(v: &Value) -> Ratio {
        Ratio::new(v[0].as_u64().unwrap(), v[1].as_u64().unwrap()).unwrap()
    }

    fn text(v: &Value) -> Option<String> {
        v.as_str().map(str::to_owned)
    }

    fn map_of(v: &Value) -> BTreeMap<String, String> {
        (v.as_object().into_iter().flatten())
            .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned()))
            .collect()
    }

    /// A row's description, as the web's test makes a `RecordingInfo` of it.
    fn described(a: &Value) -> Described {
        let timebase = ratio(&a["timebase"]);
        let sources: Vec<SourceHeader> = (a["sources"].as_array().unwrap().iter())
            .map(|s| {
                let mut h = SourceHeader::new(
                    SourceFormat::from(s["format"].as_str().unwrap().to_owned()),
                    ratio(&s["timebase"]),
                );
                h.files = (s["files"].as_array().into_iter().flatten())
                    .map(|f| f.as_str().unwrap().to_owned())
                    .collect();
                h.origin = s["origin"].as_i64().unwrap_or(0);
                h.stretch = (!s["stretch"].is_null()).then(|| ratio(&s["stretch"]));
                h.title = text(&s["title"]);
                h.meta = map_of(&s["meta"]);
                h.rate = match s["rate"].as_str() {
                    Some("inferred") => Some(RateOrigin::Inferred),
                    Some("given") => Some(RateOrigin::Given),
                    _ => None,
                };
                h.converter = text(&s["converter"]);
                h
            })
            .collect();
        let channels = (a["channels"].as_array().unwrap().iter())
            .map(|c| Channel {
                name: c["name"].as_str().unwrap().to_owned(),
                kind: match c["kind"].as_str().unwrap() {
                    "digital" => Kind::Digital,
                    "analog" => Kind::Analog {
                        unit: c["unit"].as_str().unwrap().to_owned(),
                    },
                    "unavailable" => Kind::Unavailable,
                    other => panic!("no kind {other}"),
                },
                offset: (!c["offset"].is_null()).then(|| {
                    Offset::new(
                        c["offset"]["ticks"].as_i64().unwrap(),
                        c["offset"]["kind"].as_str().unwrap().to_owned(),
                    )
                }),
                kept: (!c["kept"].is_null()).then(|| Kept {
                    from: c["kept"]["from"].as_i64().unwrap(),
                    to: c["kept"]["to"].as_i64().unwrap(),
                }),
                map: match &c["map"] {
                    Value::Null => Mapping::IDENTITY,
                    m => Mapping::new(
                        m["origin"].as_i64().unwrap(),
                        m["offset"].as_i64().unwrap(),
                        ratio(&m["m"]),
                    ),
                },
                step: c["source"]
                    .as_u64()
                    .map(|s| &sources[s as usize])
                    .and_then(|s| source_step(timebase, s.stretch, s.timebase)),
            })
            .collect();
        Described {
            name: a["name"].as_str().unwrap().to_owned(),
            title: text(&a["title"]),
            timebase,
            length: a["length"].as_i64().unwrap(),
            bytes: a["bytes"].as_u64(),
            channels,
            sources,
            meta: map_of(&a["meta"]),
            content_id: text(&a["content_id"]),
        }
    }

    fn english(rows: Vec<(Name, String)>) -> Vec<(String, String)> {
        (rows.into_iter())
            .map(|(label, value)| match label {
                Name::Ours(words) => (words.english().to_owned(), value),
                Name::Key(name) => (name, value),
            })
            .collect()
    }

    /// The fixture's details as the viewer reads it: opened from its file, its size the file's.
    fn of_fixture(name: &str) -> Vec<(String, String)> {
        let file = std::fs::File::open(fixture(name)).unwrap();
        let size = file.metadata().unwrap().len();
        let r = Recording::open(Arc::new(file), Cache::new(1 << 20)).unwrap();
        english(rows(&describe(&r, name, Some(size))))
    }

    /// Every row of testdata/view/facts.json, which site/facts.ts is held to too.
    #[test]
    fn the_details_are_the_open_pages() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/view/facts.json");
        let table: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let mut failures = Vec::new();
        let mut checked = 0;
        for group in table["tests"].as_array().unwrap() {
            for (i, row) in group["rows"].as_array().unwrap().iter().enumerate() {
                let a = &row["args"];
                let got = match row["fn"].as_str().unwrap() {
                    "brief" => english(brief(&described(&a["info"]), a["notes"].as_str().unwrap())),
                    "facts" => english(rows(&described(&a["info"]))),
                    "facts_of" => of_fixture(a["fixture"].as_str().unwrap()),
                    other => panic!("facts.json has no {other}"),
                };
                let expect: Vec<(String, String)> = (row["expect"].as_array().unwrap().iter())
                    .map(|r| (text(&r[0]).unwrap(), text(&r[1]).unwrap()))
                    .collect();
                if got != expect {
                    failures.push(format!(
                        "{} [{i}]:\n  got    {got:?}\n  expect {expect:?}",
                        group["name"].as_str().unwrap()
                    ));
                }
                checked += 1;
            }
        }
        assert!(checked >= 16, "{checked} rows");
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// A derived channel lists its first operand's move and kept span, as the web's reader copies
    /// them into it: P = I × V, both moved 3 µs later (a product's operands move together), I
    /// keeping 0 to 800 of its source's ticks and V 0 to 1,000. At 1 MHz, I's kept span lies from
    /// 0 + 3 to 800 + 3 axis ticks. D starts the recording, unmoved.
    #[test]
    fn a_derived_channel_lists_its_first_operands_move() {
        use escapement_tickwave_format::header::{
            AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, Derived, Shaping,
        };
        use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
        let timebase = Ratio::integer(1_000_000).unwrap();
        let analog = |name: &str, shaping| {
            DeclaredChannel::new(
                name.into(),
                DeclaredKind::analog("V".into(), Ratio::integer(10).unwrap(), AnalogCoding::F32),
            )
            .with_shaping(shaping)
        };
        let moved = |to| {
            Shaping::default()
                .with_offset(Some(Offset::new(3, Offset::DELAY.into())))
                .with_kept(Some(Kept { from: 0, to }))
        };
        let d = Declaration::new(
            timebase,
            vec![
                analog("I", moved(800)),
                analog("V", moved(1_000)),
                DeclaredChannel::new("D".into(), DeclaredKind::digital(false))
                    .with_shaping(Shaping::default().with_kept(Some(Kept { from: 0, to: 1_000 }))),
            ],
            vec![SourceHeader::new(
                SourceFormat::Other("test".into()),
                timebase,
            )],
        )
        .with_derived(vec![Derived::multiply("P", "W", "I", "V")]);
        let mut w = Writer::new(d, WriteOptions::default()).unwrap();
        let mut file = w.take_output();
        file.extend(w.finish(1_003, &[1_000], Finish::default()).unwrap().tail);
        let r = Recording::open(Arc::new(file), Cache::new(1 << 20)).unwrap();
        let details = rows(&describe(&r, "p.tickwave", None));
        let n = "\u{a0}";
        assert_eq!(
            details[3].1,
            format!(
                "I (analog, V, moved 3{n}µs later for a known delay, source data from 3{n}µs to \
                 803{n}µs), V (analog, V, moved 3{n}µs later for a known delay, source data from \
                 3{n}µs to 1.003{n}ms), D (source data from 0{n}µs to 1.000{n}ms), P (analog, W, \
                 moved 3{n}µs later for a known delay, source data from 3{n}µs to 803{n}µs)"
            )
        );
    }

    /// A derived channel's first operand is the one the web's reader copies the move from: energy's
    /// P is I × V, its operands named in that order.
    #[test]
    fn a_derived_channel_reads_as_its_first_operand() {
        let file = std::fs::File::open(fixture("energy.tickwave")).unwrap();
        let r = Recording::open(Arc::new(file), Cache::new(1 << 20)).unwrap();
        let p = r.channel("P").unwrap();
        let ChannelKind::Derived { operands } = r.channels()[p].kind else {
            panic!("P is derived");
        };
        assert_eq!(operands.0, r.channel("I").unwrap());
    }
}
